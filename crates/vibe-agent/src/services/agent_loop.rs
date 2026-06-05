use anyhow::Result;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tokio::sync::{mpsc, oneshot, Mutex};
use tracing::{debug, error, info, warn};
use crate::agent_ipc::AgentIpc;
use vibe_ipc::SharedIpcWriter;
use vibe_protocol::agent::*;
use vibe_protocol::domain::{FunctionCall, Message, Role, ToolCall};
use vibe_protocol::officecli::{extract_file_from_args, summarize_output, summarize_pdf_args, summarize_tool_args};
use vibe_protocol::rpc::RpcRequest;

use crate::domain::conversation::Conversation;
use crate::infrastructure::llm_client::{LLMClient, SSEEvent};
use crate::services::constraints::{self, ConstraintConfig, TurnConstraints, Verdict};
use crate::services::context_compressor;
use crate::services::context_manager;
use crate::services::mode_planner;
use crate::services::modes;
use crate::services::tool_defs;
use crate::services::memory::{MemoryCategory, MemoryStore};
use crate::services::tool_registry::ToolRegistry;
use crate::util::{id_prefix, truncate_chars};

#[derive(Clone)]
pub struct AgentConfig {
    pub llm_base_url: String,
    pub llm_api_key: String,
    pub llm_model: String,
    pub max_tool_rounds: usize,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            llm_base_url: String::new(),
            llm_api_key: String::new(),
            llm_model: "glm-4-flash".to_string(),
            max_tool_rounds: 20,
        }
    }
}

/// Shared state for pending ask_user replies with interrupt support.
/// The agent loop parks on a oneshot receiver; the handler can reply or interrupt.
pub struct AskUserWaiter {
    pending: Mutex<Option<(String, oneshot::Sender<String>)>>,
}

/// Special prefix for interrupted replies — agent loop checks this to abort.
pub const INTERRUPT_SENTINEL: &str = "<<INTERRUPTED>>";

/// Tracks active agent turns so stop / new chat can cancel in-flight LLM work.
#[derive(Clone, Default)]
pub struct TurnController {
    generation: Arc<AtomicU64>,
}

impl TurnController {
    pub fn new() -> Self {
        Self {
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Start a new turn, invalidating any previous in-flight turn.
    pub fn begin_turn(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Cancel all in-flight turns (stop button).
    pub fn cancel_all(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    pub fn is_stale(&self, turn_id: u64) -> bool {
        self.generation.load(Ordering::SeqCst) != turn_id
    }
}

impl AskUserWaiter {
    pub fn new() -> Self {
        Self {
            pending: Mutex::new(None),
        }
    }

    /// Park the agent loop until the user replies (or is interrupted).
    pub async fn wait(&self, req_id: &str) -> String {
        let (tx, rx) = oneshot::channel();
        *self.pending.lock().await = Some((req_id.to_string(), tx));
        rx.await.unwrap_or_else(|_| INTERRUPT_SENTINEL.to_string())
    }

    /// Resume the agent loop with the user's reply.
    pub async fn reply(&self, req_id: &str, reply: String) -> bool {
        let mut guard = self.pending.lock().await;
        if let Some((pending_id, _)) = guard.as_ref() {
            if pending_id == req_id {
                if let Some((_, tx)) = guard.take() {
                    return tx.send(reply).is_ok();
                }
            }
        }
        false
    }

    /// Force-interrupt the pending ask_user, causing the agent loop to abort.
    /// Returns true if there was a pending wait to interrupt.
    pub async fn interrupt(&self) -> bool {
        let mut guard = self.pending.lock().await;
        if let Some((_, tx)) = guard.take() {
            let _ = tx.send(INTERRUPT_SENTINEL.to_string());
            info!("ask_user interrupted by new user message");
            return true;
        }
        false
    }

    /// Check if there's a pending ask_user wait.
    pub async fn has_pending(&self) -> bool {
        self.pending.lock().await.is_some()
    }
}

async fn emit_done(ipc: &AgentIpc) {
    let notif = RpcRequest::notify(NOTIFY_DONE, serde_json::json!({}));
    if let Err(e) = ipc.send(&notif).await {
        warn!("emit_done failed: {}", e);
    }
}

/// Notify frontend of failure and always end the turn (stops loading spinner).
pub async fn emit_error_and_done(ipc: &AgentIpc, message: &str) {
    warn!(message, "[trace] emit_error_and_done");
    let notif = RpcRequest::notify(
        NOTIFY_ERROR,
        serde_json::json!({"message": message}),
    );
    if let Err(e) = ipc.send(&notif).await {
        warn!("emit_error failed: {}", e);
    }
    emit_done(ipc).await;
}

async fn bail_if_cancelled(
    ipc: &AgentIpc,
    turn_id: u64,
    turn_ctl: &TurnController,
) -> Result<bool> {
    if turn_ctl.is_stale(turn_id) {
        info!(turn_id, "Agent turn cancelled");
        emit_done(ipc).await;
        return Ok(true);
    }
    Ok(false)
}

/// Push a progress notification to the frontend (best-effort, won't block >3s).
async fn emit_progress(
    ipc: &AgentIpc,
    step: u32,
    total: u32,
    description: &str,
) {
    info!(step, total, description, "[trace] emit_progress");
    let notif = RpcRequest::notify(
        NOTIFY_PROGRESS,
        serde_json::json!({
            "step": step,
            "total": total,
            "description": description,
        }),
    );
    let ipc = ipc.clone();
    match tokio::time::timeout(
        std::time::Duration::from_secs(3),
        ipc.send(&notif),
    )
    .await
    {
        Ok(Err(e)) => warn!(step, "[trace] emit_progress send failed: {}", e),
        Err(_) => warn!(step, "[trace] emit_progress timed out (IPC blocked?)"),
        Ok(Ok(())) => {}
    }
}

/// Rotate status text while waiting for the first LLM token.
async fn llm_wait_heartbeat(
    writer: SharedIpcWriter,
    step: u32,
    total: u32,
    stop: Arc<AtomicBool>,
) {
    const MESSAGES: &[&str] = &[
        "正在理解你的问题...",
        "正在组织回复思路...",
        "模型思考中，请稍候...",
        "仍在等待模型响应...",
    ];
    let mut tick = 0u32;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let msg = MESSAGES[(tick as usize) % MESSAGES.len()];
        let notif = RpcRequest::notify(
            NOTIFY_PROGRESS,
            serde_json::json!({
                "step": step,
                "total": total,
                "description": msg,
            }),
        );
        let _ = writer.send(&notif).await;
        tick += 1;
    }
}

async fn emit_reasoning(
    ipc: &AgentIpc,
    content: &str,
) {
    if content.is_empty() {
        return;
    }
    let notif = RpcRequest::notify(
        NOTIFY_REASONING,
        serde_json::json!({ "content": content }),
    );
    if let Err(e) = ipc.send(&notif).await {
        warn!("[trace] emit_reasoning send failed: {}", e);
    }
}

/// Best-effort extraction of a string value from partial JSON tool arguments.
fn extract_partial_json_string(json: &str, key: &str) -> Option<String> {
    let pattern = format!("\"{}\":\"", key);
    let start = json.find(&pattern)? + pattern.len();
    let rest = &json[start..];
    let mut out = String::new();
    let mut escape = false;
    for ch in rest.chars() {
        if escape {
            out.push(ch);
            escape = false;
            continue;
        }
        if ch == '\\' {
            escape = true;
            continue;
        }
        if ch == '"' {
            break;
        }
        out.push(ch);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Run one full agent turn with proper tool execution and context management.
pub async fn run_agent_turn(
    conversation: &mut Conversation,
    config: &AgentConfig,
    ipc: AgentIpc,
    registry: &ToolRegistry,
    ask_waiter: &AskUserWaiter,
    memory: &mut MemoryStore,
    turn_id: u64,
    turn_ctl: &TurnController,
) -> Result<()> {
    info!(turn_id, session = %conversation.id, "[trace] run_agent_turn: start");

    if bail_if_cancelled(&ipc, turn_id, turn_ctl).await? {
        return Ok(());
    }

    let total_steps = config.max_tool_rounds as u32;
    info!(turn_id, "[trace] run_agent_turn: emit progress (prepare context)");
    emit_progress(
        &ipc,
        0,
        total_steps,
        "正在整理上下文与记忆...",
    )
    .await;

    // Pre-process: mode-specific logic runs BEFORE LLM
    let mode_injection = pre_process_mode(conversation, config).await;

    let tools = registry.all_tools();

    let op_log = context_manager::extract_operation_log(&conversation.messages, 30);
    let mut domain_contexts = registry.system_context_fragments();

    // Inject creative mode prompt + engine state context
    if let Some(mode_ctx) = modes::mode_system_context(&conversation.mode) {
        domain_contexts.push(mode_ctx);
    }

    let system_prompt = tool_defs::build_system_prompt(
        &domain_contexts,
        &op_log,
        conversation.skill.as_deref(),
        None,
        conversation.memory_context.as_deref(),
    );

    let mut messages = vec![Message {
        role: Role::System,
        content: Some(system_prompt),
        tool_calls: None,
        tool_call_id: None,
        name: None,
    }];

    // Recall relevant sections from compressed summary based on current topic
    if let Some(summary) = &conversation.compressed_summary {
        let current_topic = conversation.messages.last()
            .and_then(|m| if m.role == Role::User { m.content.as_deref() } else { None })
            .unwrap_or("");

        let recalled = context_compressor::recall_summary(summary, current_topic);
        if let Some(relevant) = recalled {
            messages.push(Message {
                role: Role::System,
                content: Some(format!("--- 之前对话的相关上下文 ---\n{}", relevant)),
                tool_calls: None,
                tool_call_id: None,
                name: None,
            });
        }
    }

    messages.extend(conversation.messages.clone());

    // Inject mode-specific context as a system-like message
    if let Some(injection) = mode_injection {
        messages.push(Message {
            role: Role::System,
            content: Some(injection),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        });
    }

    // Run 5-step graduated context pipeline (steps 1-3, 5 are sync)
    let pipeline_result = context_manager::run_pipeline(&mut messages);
    debug!(
        initial = pipeline_result.initial_chars,
        final_chars = pipeline_result.final_chars,
        steps = ?pipeline_result.steps_applied,
        "Context pipeline complete"
    );

    emit_progress(&ipc, 0, total_steps, "正在连接模型...").await;

    // Step 4 (contextCollapse): async LLM summarization if pipeline flagged it
    if pipeline_result.needs_llm_collapse {
        emit_progress(&ipc, 0, total_steps, "正在压缩历史对话...").await;
        let compress_llm = LLMClient::new(
            config.llm_base_url.clone(),
            config.llm_api_key.clone(),
            config.llm_model.clone(),
        );
        if let Some(summary) = context_compressor::compress_if_needed(
            &messages,
            conversation.compressed_summary.as_deref(),
            &compress_llm,
        ).await {
            conversation.compressed_summary = Some(summary);
        }
    }

    let constraint_config = ConstraintConfig {
        max_tool_calls: config.max_tool_rounds,
        ..Default::default()
    };
    let mut turn_constraints = TurnConstraints::new(constraint_config);

    for round in 0..config.max_tool_rounds {
        if bail_if_cancelled(&ipc, turn_id, turn_ctl).await? {
            return Ok(());
        }

        // Karpathy constraint: pre-round budget check
        match turn_constraints.pre_round_check() {
            Verdict::Stop(reason) => {
                warn!("Constraint stop: {}", reason);
                let hint = format!(
                    "[约束停止] {} — {}",
                    reason,
                    turn_constraints.budget_hint()
                );
                let notif = RpcRequest::notify(
                    NOTIFY_STREAM_TEXT,
                    serde_json::json!({"content": hint}),
                );
                ipc.send(&notif).await?;
                break;
            }
            Verdict::ThinkFirst(suggestion) => {
                debug!("Constraint suggests think-first: {}", suggestion);
            }
            Verdict::Proceed => {}
        }

        info!(round, msg_count = messages.len(), "[trace] Starting LLM round");

        let step = (round + 1) as u32;

        let (event_tx, mut event_rx) = mpsc::channel::<SSEEvent>(256);

        let llm_clone = LLMClient::new(
            config.llm_base_url.clone(),
            config.llm_api_key.clone(),
            config.llm_model.clone(),
        );
        let messages_clone = messages.clone();
        let tools_clone = tools.clone();

        info!(round, "[trace] spawning LLM stream task");
        let stream_handle = tokio::spawn(async move {
            let result = llm_clone
                .stream_chat(&messages_clone, &tools_clone, event_tx)
                .await;
            info!(round, ok = result.is_ok(), "[trace] LLM stream task finished");
            result
        });

        emit_progress(
            &ipc,
            step,
            total_steps,
            if round == 0 {
                "正在等待模型首次响应..."
            } else {
                "正在思考下一步..."
            },
        )
        .await;

        let heartbeat_stop = Arc::new(AtomicBool::new(false));
        let hb_writer = ipc.writer();
        let stop = Arc::clone(&heartbeat_stop);
        let heartbeat = tokio::spawn(async move {
            llm_wait_heartbeat(hb_writer, step, total_steps, stop).await;
        });

        let mut assistant_text = String::new();
        let mut tool_calls: Vec<ToolCall> = Vec::new();
        let mut current_tool_args: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut streamed_thought_len: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let mut got_first_token = false;

        loop {
            if bail_if_cancelled(&ipc, turn_id, turn_ctl).await? {
                heartbeat_stop.store(true, Ordering::Relaxed);
                heartbeat.abort();
                stream_handle.abort();
                return Ok(());
            }

            let event = match tokio::time::timeout(
                std::time::Duration::from_millis(500),
                event_rx.recv(),
            )
            .await
            {
                Ok(Some(ev)) => ev,
                Ok(None) => break,
                Err(_) => continue,
            };

            if !got_first_token {
                match &event {
                    SSEEvent::TextDelta(text) if !text.is_empty() => {
                        got_first_token = true;
                        info!(round, "[trace] first token (text)");
                        heartbeat_stop.store(true, Ordering::Relaxed);
                    }
                    SSEEvent::ReasoningDelta(text) if !text.is_empty() => {
                        got_first_token = true;
                        info!(round, "[trace] first token (reasoning)");
                        heartbeat_stop.store(true, Ordering::Relaxed);
                    }
                    SSEEvent::ToolCallStart { .. } => {
                        got_first_token = true;
                        info!(round, "[trace] first token (tool_call)");
                        heartbeat_stop.store(true, Ordering::Relaxed);
                    }
                    _ => {}
                }
            }

            match event {
                SSEEvent::ReasoningDelta(text) => {
                    emit_reasoning(&ipc, &text).await;
                }
                SSEEvent::TextDelta(text) => {
                    assistant_text.push_str(&text);
                    let notif = RpcRequest::notify(
                        NOTIFY_STREAM_TEXT,
                        serde_json::json!({"content": text}),
                    );
                    ipc.send(&notif).await?;
                }
                SSEEvent::ToolCallStart { id, name } => {
                    current_tool_args.insert(id.clone(), String::new());
                    tool_calls.push(ToolCall {
                        id: id.clone(),
                        call_type: "function".to_string(),
                        function: FunctionCall {
                            name: name.clone(),
                            arguments: String::new(),
                        },
                    });
                    let notif = RpcRequest::notify(
                        NOTIFY_TOOL_CALL,
                        serde_json::json!({"tool_name": name, "call_id": id, "args": {}}),
                    );
                    ipc.send(&notif).await?;
                }
                SSEEvent::ToolCallDelta { id, args_chunk } => {
                    if let Some(args) = current_tool_args.get_mut(&id) {
                        args.push_str(&args_chunk);
                    }
                    let tool_name = tool_calls
                        .iter()
                        .find(|t| t.id == id)
                        .map(|t| t.function.name.as_str())
                        .unwrap_or("");
                    if tool_name == "think" {
                        if let Some(args) = current_tool_args.get(&id) {
                            if let Some(thought) = extract_partial_json_string(args, "thought") {
                                let prev = streamed_thought_len.get(&id).copied().unwrap_or(0);
                                if thought.len() > prev {
                                    emit_reasoning(&ipc, &thought[prev..]).await;
                                    streamed_thought_len.insert(id.clone(), thought.len());
                                }
                            }
                        }
                    }
                }
                SSEEvent::ToolCallEnd { id, name, args } => {
                    if let Some(tc) = tool_calls.iter_mut().find(|t| t.id == id) {
                        tc.function.arguments = args.clone();
                    }
                    let args_json = serde_json::from_str(&args).unwrap_or_else(|_| {
                        serde_json::json!({ "raw": args })
                    });
                    let notif = RpcRequest::notify(
                        NOTIFY_TOOL_CALL,
                        serde_json::json!({
                            "tool_name": name,
                            "call_id": id,
                            "args": args_json,
                            "update": true,
                        }),
                    );
                    ipc.send(&notif).await?;

                    if name == "think" {
                        if let Some(thought) = args_json.get("thought").and_then(|v| v.as_str()) {
                            let prev = streamed_thought_len.get(&id).copied().unwrap_or(0);
                            if thought.len() > prev {
                                emit_reasoning(&ipc, &thought[prev..]).await;
                            }
                            let preview = if thought.chars().count() > 80 {
                                format!("{}...", thought.chars().take(80).collect::<String>())
                            } else {
                                thought.to_string()
                            };
                            emit_progress(
                                &ipc,
                                step,
                                total_steps,
                                &format!("思考: {}", preview),
                            )
                            .await;
                        }
                        if let Some(next) = args_json.get("next_action").and_then(|v| v.as_str()) {
                            if !next.is_empty() {
                                emit_reasoning(&ipc, &format!("\n\n→ {}", next)).await;
                            }
                        }
                    }
                }
                SSEEvent::Done => break,
            }
        }

        heartbeat_stop.store(true, Ordering::Relaxed);
        heartbeat.abort();

        if let Err(e) = stream_handle.await? {
            error!("LLM stream error: {}", e);
            return Err(e);
        }

        // Karpathy constraint: track LLM output tokens
        turn_constraints.record_llm_tokens(constraints::estimate_tokens(&assistant_text));

        let assistant_msg = Message {
            role: Role::Assistant,
            content: if assistant_text.is_empty() {
                None
            } else {
                Some(assistant_text.clone())
            },
            tool_calls: if tool_calls.is_empty() {
                None
            } else {
                Some(tool_calls.clone())
            },
            tool_call_id: None,
            name: None,
        };
        messages.push(assistant_msg.clone());
        conversation.add_message(assistant_msg);

        if tool_calls.is_empty() {
            break;
        }

        // Emit progress before executing tools
        {
            let desc = tool_calls
                .iter()
                .map(|tc| describe_tool_call(&tc.function.name, &tc.function.arguments))
                .collect::<Vec<_>>()
                .join(" → ");
            emit_progress(&ipc, step, total_steps, &desc).await;
        }

        for tc in &tool_calls {
            // Karpathy constraint: check if this tool call is allowed
            match turn_constraints.check_tool_call(&tc.function.name) {
                Verdict::ThinkFirst(suggestion) => {
                    warn!("Observe-first constraint: {}", suggestion);
                }
                Verdict::Stop(reason) => {
                    warn!("Tool blocked by constraint: {}", reason);
                    continue;
                }
                Verdict::Proceed => {}
            }

            let (output, success) =
                execute_tool(tc, &ipc, registry, ask_waiter, memory).await;

            if tc.function.name == "ask_user" && success {
                emit_progress(&ipc, step, total_steps, "已收到回复，继续处理...").await;
            }

            // Track constraints
            let output_tokens = constraints::estimate_tokens(&output);
            turn_constraints.record_tool_call(&tc.function.name, output_tokens);
            if success {
                turn_constraints.record_success(&tc.function.name);
            } else {
                turn_constraints.record_error(&tc.function.name);
            }

            // Truncate output before storing
            let truncated = context_manager::truncate_tool_output(
                &tc.function.name,
                &output,
                &tc.function.arguments,
            );

            // Notify frontend
            {
                let mut payload = serde_json::json!({
                    "tool_name": tc.function.name,
                    "call_id": tc.id,
                    "output": truncated,
                    "success": success,
                });
                if tc.function.name == "officecli" || tc.function.name == "office" {
                    let tool_args: serde_json::Value = serde_json::from_str(&tc.function.arguments)
                        .unwrap_or_else(|_| serde_json::json!({}));
                    let action_summary = summarize_tool_args(&tool_args);
                    let result_summary = if success {
                        summarize_output(&output, 100)
                    } else {
                        summarize_output(&output, 120)
                    };
                    info!(
                        action = %action_summary,
                        result = %result_summary,
                        success,
                        "[officecli] done"
                    );
                    payload["summary"] = serde_json::json!(format!(
                        "{} → {}",
                        action_summary,
                        result_summary
                    ));
                    if let Some(file) = extract_file_from_args(&tool_args) {
                        payload["file"] = serde_json::json!(file);
                    }
                } else if tc.function.name == "pdf" {
                    let tool_args: serde_json::Value = serde_json::from_str(&tc.function.arguments)
                        .unwrap_or_else(|_| serde_json::json!({}));
                    let action_summary = summarize_pdf_args(&tool_args);
                    let result_summary = if success {
                        summarize_output(&output, 100)
                    } else {
                        summarize_output(&output, 120)
                    };
                    info!(
                        action = %action_summary,
                        result = %result_summary,
                        success,
                        "[pdf] done"
                    );
                    payload["summary"] = serde_json::json!(format!(
                        "{} → {}",
                        action_summary,
                        result_summary
                    ));
                    if let Some(file) = tool_args.get("file").and_then(|v| v.as_str()) {
                        payload["file"] = serde_json::json!(file);
                    }
                }
                let notif = RpcRequest::notify(NOTIFY_TOOL_RESULT, payload);
                ipc.send(&notif).await?;
            }

            let tool_msg = Message {
                role: Role::Tool,
                content: Some(truncated),
                tool_calls: None,
                tool_call_id: Some(tc.id.clone()),
                name: Some(tc.function.name.clone()),
            };
            messages.push(tool_msg.clone());
            conversation.add_message(tool_msg);
        }

        // Apply microCompact after each round
        context_manager::micro_compact(&mut messages);
        tool_calls.clear();
    }

    let done = RpcRequest::notify(NOTIFY_DONE, serde_json::json!({}));
    ipc.send(&done).await?;

    info!(turn_id, "[trace] Agent turn completed");
    Ok(())
}

fn describe_tool_call(tool_name: &str, arguments: &str) -> String {
    let args: serde_json::Value =
        serde_json::from_str(arguments).unwrap_or_else(|_| serde_json::json!({}));
    match tool_name {
        "think" => {
            let thought = args["thought"].as_str().unwrap_or("");
            if thought.is_empty() {
                "规划中".to_string()
            } else if thought.chars().count() > 40 {
                format!(
                    "规划: {}...",
                    thought.chars().take(40).collect::<String>()
                )
            } else {
                format!("规划: {}", thought)
            }
        }
        "officecli" | "office" => summarize_tool_args(&args),
        "pdf" => summarize_pdf_args(&args),
        "ask_user" => "等待你的确认".to_string(),
        other => other.to_string(),
    }
}

/// Execute a single tool call, routing through the registry.
async fn execute_tool(
    tc: &ToolCall,
    ipc: &AgentIpc,
    registry: &ToolRegistry,
    ask_waiter: &AskUserWaiter,
    memory: &mut MemoryStore,
) -> (String, bool) {
    let args: serde_json::Value = serde_json::from_str(&tc.function.arguments)
        .unwrap_or_else(|_| serde_json::json!({}));
    let tool_name = &tc.function.name;
    info!(tool = %tool_name, call_id = %tc.id, "[trace] execute_tool start");

    if tool_name == "officecli" || tool_name == "office" {
        let summary = summarize_tool_args(&args);
        info!(summary = %summary, args = ?args.get("args"), "[officecli] start");
    } else if tool_name == "pdf" {
        let summary = summarize_pdf_args(&args);
        info!(summary = %summary, file = ?args.get("file"), "[pdf] start");
    }

    // Signal tools: handled in-agent
    if registry.is_signal(tool_name) {
        return match tool_name.as_str() {
            "ask_user" => handle_ask_user(&args, ipc, ask_waiter).await,
            "think" => handle_think(&args),
            "manage_memory" => handle_manage_memory(&args, memory),
            _ => (format!("Unknown signal tool: {}", tool_name), false),
        };
    }

    // Routed tools: forward to gateway via IPC request-response
    if let Some(method) = registry.resolve_route(tool_name) {
        match ipc.call(method, args.clone()).await {
            Ok(resp) => {
                if let Some(result) = resp.result {
                    let output = result
                        .as_str()
                        .map(String::from)
                        .unwrap_or_else(|| serde_json::to_string(&result).unwrap_or_default());
                    info!(tool = %tool_name, "[trace] execute_tool done (ok)");
                    (output, true)
                } else if let Some(err) = resp.error {
                    warn!(tool = %tool_name, err = %err.message, "[trace] execute_tool RPC error");
                    (err.message, false)
                } else {
                    ("No result returned".into(), false)
                }
            }
            Err(e) => {
                warn!(tool = %tool_name, err = %e, "[trace] execute_tool failed");
                (e.to_string(), false)
            }
        }
    } else {
        (format!("No route for tool: {}", tool_name), false)
    }
}

async fn handle_ask_user(
    args: &serde_json::Value,
    ipc: &AgentIpc,
    ask_waiter: &AskUserWaiter,
) -> (String, bool) {
    let question = args["question"].as_str().unwrap_or("").to_string();
    let options: Vec<String> = args["options"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let req_id = uuid::Uuid::new_v4().to_string();

    // Notify frontend to show question UI
    let notif = RpcRequest::notify(
        NOTIFY_ASK_USER,
        serde_json::json!({
            "req_id": req_id,
            "question": question,
            "options": options,
        }),
    );
    info!(req_id = %req_id, question = %question, "[trace] ask_user: notifying frontend");
    if let Err(e) = ipc.send(&notif).await {
        return (format!("Failed to send ask_user: {}", e), false);
    }

    info!(req_id = %req_id, "[trace] ask_user: waiting for user reply");
    let reply = ask_waiter.wait(&req_id).await;
    if reply.starts_with(INTERRUPT_SENTINEL) {
        ("[中断] 用户发送了新消息，当前提问已取消。".to_string(), false)
    } else {
        (format!("用户回复: {}", reply), true)
    }
}

fn handle_think(args: &serde_json::Value) -> (String, bool) {
    let thought = args["thought"].as_str().unwrap_or("");
    let next = args["next_action"].as_str().unwrap_or("");
    (
        format!(
            "[思考完成] {}\n下一步: {}",
            truncate_chars(thought, 200),
            next
        ),
        true,
    )
}

fn handle_manage_memory(args: &serde_json::Value, memory: &mut MemoryStore) -> (String, bool) {
    let action = args["action"].as_str().unwrap_or("");

    match action {
        "list" => {
            let category = args["category"].as_str().and_then(parse_category);
            let items = memory.list(category.as_ref());
            if items.is_empty() {
                ("当前没有记忆。".to_string(), true)
            } else {
                let lines: Vec<String> = items
                    .iter()
                    .map(|m| {
                        format!(
                            "[{}] {} (置信度:{:.0}%, 使用:{}次, ID:{})",
                            m.category,
                            m.content,
                            m.confidence * 100.0,
                            m.use_count,
                            id_prefix(&m.id, 8)
                        )
                    })
                    .collect();
                (format!("共 {} 条记忆:\n{}", items.len(), lines.join("\n")), true)
            }
        }
        "add" => {
            let content = args["content"].as_str().unwrap_or("").to_string();
            if content.is_empty() {
                return ("错误: content 不能为空".to_string(), false);
            }
            let category = args["category"]
                .as_str()
                .and_then(parse_category)
                .unwrap_or(MemoryCategory::Knowledge);
            let confidence = args["confidence"].as_f64().unwrap_or(0.8) as f32;
            memory.add(category, content.clone(), confidence);
            (format!("已记住: {}", content), true)
        }
        "remove" => {
            let id = args["id"].as_str().unwrap_or("");
            if id.is_empty() {
                return ("错误: 需要 id 参数".to_string(), false);
            }
            let full_id = memory
                .list(None)
                .iter()
                .find(|m| m.id.starts_with(id))
                .map(|m| m.id.clone());
            match full_id {
                Some(fid) => {
                    memory.remove(&fid);
                    ("已删除该记忆。".to_string(), true)
                }
                None => (format!("未找到 ID 以 {} 开头的记忆", id), false),
            }
        }
        "clear" => {
            let category = args["category"].as_str().and_then(parse_category);
            let removed = memory.clear(category.as_ref());
            (format!("已清除 {} 条记忆。", removed), true)
        }
        "add_rule" => {
            let content = args["content"].as_str().unwrap_or("").to_string();
            if content.is_empty() {
                return ("错误: content 不能为空".to_string(), false);
            }
            memory.add_rule(content.clone());
            (format!("已添加规则: {}", content), true)
        }
        "list_rules" => {
            let rules = memory.list_rules();
            if rules.is_empty() {
                ("当前没有用户规则。".to_string(), true)
            } else {
                let lines: Vec<String> = rules
                    .iter()
                    .map(|m| format!("- {} (ID:{})", m.content, id_prefix(&m.id, 8)))
                    .collect();
                (format!("共 {} 条规则:\n{}", rules.len(), lines.join("\n")), true)
            }
        }
        _ => (format!("未知操作: {}", action), false),
    }
}

fn parse_category(s: &str) -> Option<MemoryCategory> {
    match s {
        "preference" => Some(MemoryCategory::Preference),
        "tool_pattern" => Some(MemoryCategory::ToolPattern),
        "pitfall" => Some(MemoryCategory::Pitfall),
        "shortcut" => Some(MemoryCategory::Shortcut),
        "knowledge" => Some(MemoryCategory::Knowledge),
        _ => None,
    }
}

// ═══════════════════════════════════════════
// Mode Pre/Post Processing — controls agent loop behavior
// ═══════════════════════════════════════════

/// Pre-process: runs BEFORE the main LLM call.
/// Returns an optional context injection message based on mode state.
/// Genesis Seed phase uses a lightweight LLM call for intent understanding.
async fn pre_process_mode(conversation: &mut Conversation, config: &AgentConfig) -> Option<String> {
    let user_msg = conversation
        .messages
        .last()
        .and_then(|m| {
            if m.role == Role::User {
                m.content.clone()
            } else {
                None
            }
        })
        .unwrap_or_default();

    match &mut conversation.mode {
        modes::CreativeMode::Normal => None,

        modes::CreativeMode::Genesis(engine) => {
            match &engine.phase {
                modes::GenesisPhase::Seed => {
                    // Use LLM planner for better understanding
                    let llm = LLMClient::new(
                        config.llm_base_url.clone(),
                        config.llm_api_key.clone(),
                        config.llm_model.clone(),
                    );
                    let (doc_type, slots, style_hint) =
                        mode_planner::plan_genesis(&user_msg, &llm).await;
                    engine.seed_received_with_plan(doc_type, slots, style_hint);
                    let ctx = engine.state_context();
                    if let Some(slot) = engine.current_question() {
                        Some(format!(
                            "{}\n\n【当前指令】请用 ask_user 工具提问：\n问题：{}\n选项：{:?}\n\n注意：只问这一个问题，不要问其他的。",
                            ctx, slot.question, slot.options
                        ))
                    } else {
                        Some(ctx)
                    }
                }
                modes::GenesisPhase::Probe { .. } => {
                    // User's reply is the answer to current slot
                    if user_msg == "直接生成" || user_msg == "直接做" {
                        engine.skip_to_plan();
                        let plan = engine.compile_plan();
                        Some(format!(
                            "{}\n\n【当前指令】用户要求直接生成。创作方案已编译：\n\
                             文件: {}\n风格: {}\n\
                             请用 think 工具确认方案，然后用 officecli 执行。",
                            engine.state_context(),
                            plan.filename,
                            plan.style.as_deref().unwrap_or("默认"),
                        ))
                    } else {
                        engine.record_answer(user_msg);

                        if let Some(slot) = engine.current_question() {
                            Some(format!(
                                "{}\n\n【当前指令】请用 ask_user 工具提问：\n问题：{}\n选项：{:?}",
                                engine.state_context(), slot.question, slot.options
                            ))
                        } else {
                            // All slots filled → compile plan
                            let plan = engine.compile_plan();
                            Some(format!(
                                "{}\n\n【当前指令】所有信息已收集。创作方案：\n\
                                 文件: {}\n风格: {}\n结构: {} 个部分\n\
                                 {}\n\n\
                                 请用 think 工具细化方案，然后用 officecli create + batch 生成文档。",
                                engine.state_context(),
                                plan.filename,
                                plan.style.as_deref().unwrap_or("默认"),
                                plan.structure.len(),
                                plan.batch_commands_hint,
                            ))
                        }
                    }
                }
                modes::GenesisPhase::Plan => {
                    let ctx = engine.state_context();
                    Some(format!(
                        "{}\n\n【当前指令】方案已编译，请用 officecli 执行创建。",
                        ctx
                    ))
                }
                modes::GenesisPhase::Build => {
                    engine.build_complete();
                    Some(
                        "【当前指令】文档已生成。请向用户具体汇报：\n\
                         - 生成了什么文件（文件名）\n\
                         - 每页/每章包含什么内容\n\
                         - 使用了什么风格\n\
                         禁止空话。".to_string()
                    )
                }
                modes::GenesisPhase::Present => None,
            }
        }

        modes::CreativeMode::Flow => {
            if user_msg.is_empty() {
                return None;
            }
            // Use LLM planner for deeper content analysis
            let llm = LLMClient::new(
                config.llm_base_url.clone(),
                config.llm_api_key.clone(),
                config.llm_model.clone(),
            );
            let analysis = mode_planner::plan_flow(&user_msg, &llm).await;
            let analysis_ctx = modes::flow_analysis_context(&analysis);

            Some(format!(
                "{}\n\n【当前指令】系统已分析用户输入：\n\
                 - 提取了 {} 个核心要点\n\
                 - 推荐格式: {:?} (置信度 {:.0}%)\n\
                 - 规划了 {} 个章节/页面\n\
                 - {} 条扩写计划\n\n\
                 {}请按以下步骤执行：\n\
                 1. 用 think 确认分析结果是否合理\n\
                 2. {} \n\
                 3. 用 officecli create + batch 生成文档\n\
                 4. 具体汇报每个部分的内容（哪些原文、哪些 AI 补充）",
                analysis_ctx,
                analysis.key_points.len(),
                analysis.recommended_format,
                analysis.confidence * 100.0,
                analysis.structure.len(),
                analysis.expansion_notes.len(),
                if analysis.confidence < 0.7 {
                    "置信度较低，"
                } else { "" },
                if analysis.confidence < 0.7 {
                    "用 ask_user 确认格式选择"
                } else {
                    "置信度足够高，直接进入生成"
                },
            ))
        }
    }
}
