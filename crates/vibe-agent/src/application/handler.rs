use anyhow::Result;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};
use tracing::{debug, error, info, warn};
use vibe_ipc::IpcTransport;
use vibe_protocol::agent::*;
use vibe_protocol::domain::{Message, Role};
use vibe_protocol::rpc::{RpcRequest, RpcResponse};

use crate::agent_ipc::{spawn_reader_demux, AgentIpc};
use crate::domain::conversation::Conversation;
use crate::infrastructure::llm_client::LLMClient;
use crate::services::agent_loop::{self, AgentConfig, AskUserWaiter, TurnController};
use crate::services::dream;
use crate::services::memory::MemoryStore;
use crate::services::modes::CreativeMode;
use crate::services::tool_registry;

/// Idle conversations older than 30 minutes are evicted to free memory.
const IDLE_EVICT_SECS: u64 = 30 * 60;
const MAX_CONVERSATIONS: usize = 50;

type SharedConversations = Arc<Mutex<HashMap<String, Conversation>>>;
type SharedMemory = Arc<Mutex<MemoryStore>>;

pub struct RequestHandler {
    conversations: SharedConversations,
    config: AgentConfig,
    ask_waiter: Arc<AskUserWaiter>,
    memory: SharedMemory,
    turn_ctl: TurnController,
}

impl RequestHandler {
    pub fn new() -> Self {
        let config = AgentConfig {
            llm_base_url: std::env::var("VIBE_LLM_BASE_URL")
                .unwrap_or_else(|_| "https://token-plan-cn.xiaomimimo.com/v1".to_string()),
            llm_api_key: std::env::var("VIBE_LLM_API_KEY").unwrap_or_default(),
            llm_model: std::env::var("VIBE_LLM_MODEL")
                .unwrap_or_else(|_| "mimo-v2.5-pro".to_string()),
            max_tool_rounds: 20,
        };

        let memory_dir = std::env::var("VIBE_DATA_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir().join("vibeoffice"));
        let memory = MemoryStore::open(&memory_dir);

        Self {
            conversations: Arc::new(Mutex::new(HashMap::new())),
            config,
            ask_waiter: Arc::new(AskUserWaiter::new()),
            memory: Arc::new(Mutex::new(memory)),
            turn_ctl: TurnController::new(),
        }
    }

    pub async fn run(self, transport: IpcTransport) -> Result<()> {
        info!("Agent request handler started");

        let registry = tool_registry::build_default_registry();
        info!(
            domains = ?registry.domain_names(),
            tools = registry.all_tools().len(),
            "Tool registry initialized"
        );

        let (reader, ipc_writer) = transport.split();
        let ipc = AgentIpc::new(Arc::new(ipc_writer));
        let (req_tx, mut req_rx) = mpsc::channel::<RpcRequest>(32);
        spawn_reader_demux(reader, req_tx, ipc.pending_responses());

        let registry = Arc::new(registry);

        while let Some(req) = req_rx.recv().await {
            debug!(method = %req.method, "Received request");

            match req.method.as_str() {
                METHOD_CHAT => {
                    let params: ChatParams = serde_json::from_value(req.params.clone())?;
                    let turn_id = self.turn_ctl.begin_turn();
                    info!(
                        turn_id,
                        session = %params.session_id,
                        model = %params.llm_model,
                        "handle_chat: queued"
                    );

                    if let Some(id) = req.id {
                        let resp =
                            RpcResponse::success(id, serde_json::json!({"status": "processing"}));
                        ipc.send(&resp).await?;
                    }

                    let conversations = Arc::clone(&self.conversations);
                    let config = self.config.clone();
                    let ask_waiter = Arc::clone(&self.ask_waiter);
                    let memory = Arc::clone(&self.memory);
                    let ipc = ipc.clone();
                    let registry = Arc::clone(&registry);
                    let turn_ctl = self.turn_ctl.clone();

                    let ipc_task = ipc.clone();
                    tokio::spawn(async move {
                        let ipc_worker = ipc_task.clone();
                        let ipc_fallback = ipc_task.clone();
                        let worker = tokio::spawn(async move {
                            handle_chat(
                                conversations,
                                &config,
                                ask_waiter,
                                memory,
                                ipc_worker,
                                &registry,
                                params,
                                turn_id,
                                &turn_ctl,
                            )
                            .await
                        });

                        match worker.await {
                            Ok(Ok(())) => {}
                            Ok(Err(e)) => {
                                let mut msg = e.to_string();
                                if msg.contains("Broken pipe") {
                                    warn!("Chat interrupted (gateway disconnected): {}", msg);
                                    msg = "连接已断开（可能因开发模式热重载），请重新发送消息".to_string();
                                } else {
                                    error!("Chat handling failed: {}", msg);
                                }
                                agent_loop::emit_error_and_done(
                                    &ipc_fallback,
                                    &msg,
                                )
                                .await;
                            }
                            Err(join_err) => {
                                let msg = if join_err.is_panic() {
                                    "Agent 执行异常（内部错误），请重试".to_string()
                                } else {
                                    format!("Agent 任务异常: {}", join_err)
                                };
                                error!("{}", msg);
                                agent_loop::emit_error_and_done(&ipc_fallback, &msg).await;
                            }
                        }
                    });
                }
                METHOD_STOP => {
                    info!("Stop requested");
                    self.turn_ctl.cancel_all();
                    if self.ask_waiter.has_pending().await {
                        self.ask_waiter.interrupt().await;
                    }
                    let notif = RpcRequest::notify(NOTIFY_DONE, serde_json::json!({}));
                    ipc.send(&notif).await?;
                }
                METHOD_USER_REPLY => {
                    let params: UserReplyParams = serde_json::from_value(req.params.clone())?;
                    info!(
                        req_id = %params.req_id,
                        reply_len = params.reply.len(),
                        "[trace] handle_user_reply received"
                    );
                    self.handle_user_reply(params).await;
                }
                "agent.set_mode" => {
                    let session_id = req.params["session_id"].as_str().unwrap_or("").to_string();
                    let mode_str = req.params["mode"].as_str().unwrap_or("normal");
                    let mode = match mode_str {
                        "genesis" => {
                            CreativeMode::Genesis(crate::services::modes::GenesisEngine::new())
                        }
                        "flow" => CreativeMode::Flow,
                        _ => CreativeMode::Normal,
                    };
                    {
                        let mut convs = self.conversations.lock().await;
                        let conv = convs
                            .entry(session_id.clone())
                            .or_insert_with(|| Conversation::new(session_id.clone()));
                        info!(session = session_id, mode = ?mode, "Creative mode changed");
                        conv.mode = mode;
                    }
                    if let Some(id) = req.id {
                        let resp =
                            RpcResponse::success(id, serde_json::json!({"mode": mode_str}));
                        ipc.send(&resp).await?;
                    }
                }
                "agent.manage_memory" => {
                    let action = req.params["action"].as_str().unwrap_or("");
                    let result = {
                        let mut mem = self.memory.lock().await;
                        match action {
                            "list" => {
                                let items: Vec<serde_json::Value> = mem
                                    .list(None)
                                    .iter()
                                    .map(|m| {
                                        serde_json::json!({
                                            "id": m.id,
                                            "category": format!("{}", m.category),
                                            "content": m.content,
                                            "confidence": m.confidence,
                                            "use_count": m.use_count,
                                        })
                                    })
                                    .collect();
                                serde_json::json!({"memories": items})
                            }
                            "add_rule" => {
                                let content =
                                    req.params["content"].as_str().unwrap_or("").to_string();
                                mem.add_rule(content);
                                serde_json::json!({"ok": true})
                            }
                            "remove" => {
                                let id = req.params["id"].as_str().unwrap_or("");
                                let removed = mem.remove(id);
                                serde_json::json!({"removed": removed})
                            }
                            "clear" => {
                                let removed = mem.clear(None);
                                serde_json::json!({"removed": removed})
                            }
                            "list_rules" => {
                                let rules: Vec<serde_json::Value> = mem
                                    .list_rules()
                                    .iter()
                                    .map(|m| {
                                        serde_json::json!({
                                            "id": m.id,
                                            "content": m.content,
                                        })
                                    })
                                    .collect();
                                serde_json::json!({"rules": rules})
                            }
                            _ => serde_json::json!({"error": "unknown action"}),
                        }
                    };
                    if let Some(id) = req.id {
                        let resp = RpcResponse::success(id, result);
                        ipc.send(&resp).await?;
                    }
                }
                "lifecycle.ping" => {
                    if let Some(id) = req.id {
                        let resp =
                            RpcResponse::success(id, serde_json::json!({"status": "ok"}));
                        ipc.send(&resp).await?;
                    }
                }
                "lifecycle.shutdown" => {
                    info!("Shutdown requested");
                    break;
                }
                _ => {
                    if let Some(id) = req.id {
                        let resp = RpcResponse::error(
                            id,
                            -32601,
                            format!("Unknown method: {}", req.method),
                        );
                        ipc.send(&resp).await?;
                    }
                }
            }
        }

        Ok(())
    }

    async fn handle_user_reply(&self, params: UserReplyParams) {
        if self.ask_waiter.reply(&params.req_id, params.reply).await {
            info!(req_id = %params.req_id, "User reply delivered to agent loop");
        } else {
            warn!(req_id = %params.req_id, "No pending ask_user for this req_id");
        }
    }
}

fn evict_idle_conversations(conversations: &mut HashMap<String, Conversation>) {
    let before = conversations.len();
    conversations.retain(|_, c| c.idle_secs() < IDLE_EVICT_SECS);

    if conversations.len() > MAX_CONVERSATIONS {
        let mut by_idle: Vec<(String, u64)> = conversations
            .iter()
            .map(|(id, c)| (id.clone(), c.idle_secs()))
            .collect();
        by_idle.sort_by(|a, b| b.1.cmp(&a.1));

        let to_remove = conversations.len() - MAX_CONVERSATIONS;
        for (id, _) in by_idle.iter().take(to_remove) {
            conversations.remove(id);
        }
    }

    let evicted = before - conversations.len();
    if evicted > 0 {
        info!(evicted = evicted, remaining = conversations.len(), "Evicted idle conversations");
    }
}

async fn handle_chat(
    conversations: SharedConversations,
    config: &AgentConfig,
    ask_waiter: Arc<AskUserWaiter>,
    memory: SharedMemory,
    ipc: AgentIpc,
    registry: &tool_registry::ToolRegistry,
    params: ChatParams,
    turn_id: u64,
    turn_ctl: &TurnController,
) -> Result<()> {
    info!(turn_id, session = %params.session_id, "handle_chat: start");

    let mut config = config.clone();
    if !params.llm_base_url.is_empty() {
        config.llm_base_url = params.llm_base_url.clone();
    }
    if !params.llm_api_key.is_empty() {
        config.llm_api_key = params.llm_api_key.clone();
    }
    if !params.llm_model.is_empty() {
        config.llm_model = params.llm_model.clone();
    }
    info!(
        turn_id,
        base_url = %config.llm_base_url,
        model = %config.llm_model,
        api_key_len = config.llm_api_key.len(),
        "handle_chat: llm config"
    );

    if config.llm_api_key.trim().is_empty() {
        warn!(turn_id, "LLM API key missing");
        agent_loop::emit_error_and_done(
            &ipc,
            "请先在设置中配置 LLM API Key，然后再发送消息。",
        )
        .await;
        return Ok(());
    }

    if ask_waiter.has_pending().await {
        ask_waiter.interrupt().await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    {
        info!(turn_id, "handle_chat: append user message");
        let mut convs = conversations.lock().await;
        evict_idle_conversations(&mut convs);

        let conv = convs
            .entry(params.session_id.clone())
            .or_insert_with(|| Conversation::new(params.session_id.clone()));

        conv.add_message(Message {
            role: Role::User,
            content: Some(params.message),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        });

        let current_topic = conv.messages.last().and_then(|m| {
            if m.role == Role::User {
                m.content.as_deref()
            } else {
                None
            }
        });
        let mem = memory.lock().await;
        conv.memory_context = mem.to_system_context_for(current_topic);
    }

    let turn_result = {
        let mut conv = {
            let convs = conversations.lock().await;
            convs.get(&params.session_id).unwrap().clone()
        };
        let mut mem = memory.lock().await;
        info!(turn_id, "handle_chat: run_agent_turn begin");
        let result = agent_loop::run_agent_turn(
            &mut conv,
            &config,
            ipc.clone(),
            registry,
            &ask_waiter,
            &mut mem,
            turn_id,
            turn_ctl,
        )
        .await;
        info!(turn_id, ok = result.is_ok(), "handle_chat: run_agent_turn end");
        {
            let mut convs = conversations.lock().await;
            if let Some(stored) = convs.get_mut(&params.session_id) {
                *stored = conv;
            }
        }
        result
    };

    if turn_ctl.is_stale(turn_id) {
        info!(turn_id, "handle_chat: turn stale, skip dream");
        return Ok(());
    }

    if let Err(e) = turn_result {
        return Err(e);
    }

    // Dream is best-effort — run in background so failures never affect the user turn.
    {
        let convs = conversations.lock().await;
        if let Some(conv) = convs.get(&params.session_id) {
            let dream_messages = conv.messages.clone();
            let dream_config = config.clone();
            let dream_memory = Arc::clone(&memory);
            tokio::spawn(async move {
                let worker = tokio::spawn(async move {
                    let dream_llm = LLMClient::new(
                        dream_config.llm_base_url,
                        dream_config.llm_api_key,
                        dream_config.llm_model,
                    );
                    let mut mem = dream_memory.lock().await;
                    dream::dream_with_llm(&dream_messages, &mut mem, &dream_llm).await;
                });
                if let Err(join_err) = worker.await {
                    warn!("Dream phase panicked or failed: {}", join_err);
                }
            });
        }
    }

    info!(turn_id, "handle_chat: done");
    Ok(())
}
