//! "Dream" — post-session experience extraction.
//!
//! After an agent turn completes, the dream module scans the conversation
//! for patterns worth remembering: user preferences, tool pitfalls,
//! frequently used paths, and learned knowledge.
//!
//! Two extraction modes:
//! 1. `dream()` — rule-based, zero cost (always runs)
//! 2. `dream_with_llm()` — LLM-assisted deep extraction (~300-500 tokens)
//!    Falls back to rule-based on failure.

use serde::{Deserialize, Serialize};
use crate::util::{id_prefix, truncate_chars};
use tracing::{debug, info, warn};
use vibe_protocol::domain::{Message, Role};

use crate::infrastructure::llm_client::{LLMClient, SSEEvent};
use super::memory::{MemoryCategory, MemoryStore};

/// Run the dream phase: scan a completed conversation and extract memories.
pub fn dream(messages: &[Message], memory: &mut MemoryStore) {
    extract_style_preferences(messages, memory);
    extract_tool_pitfalls(messages, memory);
    extract_file_patterns(messages, memory);
    extract_doc_type_preferences(messages, memory);
    debug!("Dream phase complete, {} memories total", memory.memories.len());
}

/// Detect user's style preferences from conversations.
/// Pattern: user mentions "dark", "light", "深色", "浅色" etc.
fn extract_style_preferences(messages: &[Message], memory: &mut MemoryStore) {
    let style_keywords: Vec<(&str, &str)> = vec![
        ("深色", "用户偏好深色/暗色风格"),
        ("浅色", "用户偏好浅色/明亮风格"),
        ("暖色", "用户偏好暖色调风格"),
        ("极简", "用户偏好极简/简约风格"),
        ("科技", "用户偏好科技/现代风格"),
        ("商务", "用户偏好商务/专业风格"),
        ("dark", "用户偏好深色/暗色风格"),
        ("light", "用户偏好浅色/明亮风格"),
        ("minimal", "用户偏好极简/简约风格"),
    ];

    for msg in messages {
        if msg.role != Role::User {
            continue;
        }
        let content = msg.content.as_deref().unwrap_or("");
        let lower = content.to_lowercase();

        for (keyword, preference) in &style_keywords {
            if lower.contains(*keyword) {
                memory.add(
                    MemoryCategory::Preference,
                    preference.to_string(),
                    0.6,
                );
            }
        }
    }
}

/// Detect tool execution errors and extract pitfall patterns.
/// Pattern: tool call fails → LLM retries with different params.
fn extract_tool_pitfalls(messages: &[Message], memory: &mut MemoryStore) {
    let mut i = 0;
    while i < messages.len() {
        let msg = &messages[i];
        if msg.role == Role::Tool {
            if let Some(content) = &msg.content {
                let is_error = content.contains("error")
                    || content.contains("Error")
                    || content.contains("failed")
                    || content.contains("失败")
                    || content.contains("not found");

                if is_error {
                    let tool_name = msg.name.as_deref().unwrap_or("unknown");
                    let error_snippet = truncate_chars(content, 120);

                    // Check if the next message is a retry (assistant with same tool)
                    let was_retried = messages.get(i + 1).map_or(false, |next| {
                        next.role == Role::Assistant
                            && next
                                .tool_calls
                                .as_ref()
                                .map_or(false, |tcs| tcs.iter().any(|tc| tc.function.name == tool_name))
                    });

                    if was_retried {
                        memory.add(
                            MemoryCategory::Pitfall,
                            format!(
                                "{}工具常见错误: {} → 需要自动重试",
                                tool_name, error_snippet
                            ),
                            0.5,
                        );
                    }
                }
            }
        }
        i += 1;
    }
}

/// Extract frequently used file paths.
/// Pattern: same file appears in multiple tool calls.
fn extract_file_patterns(messages: &[Message], memory: &mut MemoryStore) {
    let mut file_counts: std::collections::HashMap<String, u32> = std::collections::HashMap::new();

    for msg in messages {
        if msg.role != Role::Assistant {
            continue;
        }
        if let Some(tool_calls) = &msg.tool_calls {
            for tc in tool_calls {
                if tc.function.name == "officecli" {
                    if let Ok(args) = serde_json::from_str::<serde_json::Value>(&tc.function.arguments) {
                        if let Some(arr) = args.get("args").and_then(|a| a.as_array()) {
                            if let Some(file) = arr.get(1).and_then(|v| v.as_str()) {
                                if !file.is_empty() && !file.starts_with('-') {
                                    *file_counts.entry(file.to_string()).or_default() += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    for (file, count) in &file_counts {
        if *count >= 3 {
            memory.add(
                MemoryCategory::Shortcut,
                format!("用户常操作文件: {}", file),
                0.6,
            );
        }
    }
}

/// Detect user's document type preferences.
/// Pattern: user consistently creates certain types of documents.
fn extract_doc_type_preferences(messages: &[Message], memory: &mut MemoryStore) {
    let mut doc_types: std::collections::HashMap<String, u32> = std::collections::HashMap::new();

    for msg in messages {
        if msg.role != Role::User {
            continue;
        }
        let content = msg.content.as_deref().unwrap_or("").to_lowercase();

        let types = [
            ("ppt", "PPT/幻灯片"),
            ("pptx", "PPT/幻灯片"),
            ("幻灯片", "PPT/幻灯片"),
            ("演示", "PPT/幻灯片"),
            ("excel", "Excel/表格"),
            ("xlsx", "Excel/表格"),
            ("表格", "Excel/表格"),
            ("word", "Word/文档"),
            ("docx", "Word/文档"),
            ("文档", "Word/文档"),
            ("报告", "Word/文档"),
            ("pdf", "PDF"),
        ];

        for (keyword, doc_type) in &types {
            if content.contains(*keyword) {
                *doc_types.entry(doc_type.to_string()).or_default() += 1;
            }
        }
    }

    if let Some((top_type, count)) = doc_types.iter().max_by_key(|(_, c)| *c) {
        if *count >= 2 {
            memory.add(
                MemoryCategory::Preference,
                format!("用户常创建 {} 类型文档", top_type),
                0.5,
            );
        }
    }
}

// ═══════════════════════════════════════════
// LLM-Assisted Dream
// ═══════════════════════════════════════════

const DREAM_PROMPT: &str = r#"你是一个经验提炼器。分析下面的对话，提取值得记住的经验和模式。

提取类别：
1. preference — 用户的偏好（风格、格式、语言、习惯）
2. tool_pattern — 工具使用中发现的有效模式（什么参数组合好用）
3. pitfall — 踩过的坑和解决方案（什么操作会失败、怎么修复）
4. shortcut — 常用路径/文件/命令的快捷方式
5. knowledge — 从交互中学到的领域知识

要求：
- 只提取有价值的、可复用的经验，不要记录一次性事实
- 每条经验用一句话概括，要具体不要泛泛
- confidence 0.5-0.9：明确的用0.8+，推测的用0.5-0.6
- 最多输出 8 条

以 JSON 数组格式输出：
[{"category": "preference", "content": "...", "confidence": 0.8}]
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DreamExtract {
    category: String,
    content: String,
    confidence: f32,
}

/// LLM-assisted dream: deep experience extraction with structured output.
/// Falls back to rule-based `dream()` on failure.
pub async fn dream_with_llm(messages: &[Message], memory: &mut MemoryStore, llm: &LLMClient) {
    // Always run rule-based first (zero cost, catches obvious patterns)
    dream(messages, memory);

    // Skip LLM dream if conversation is too short
    let non_system_count = messages.iter().filter(|m| m.role != Role::System).count();
    if non_system_count < 6 {
        debug!("Conversation too short for LLM dream ({}), skipping", non_system_count);
        return;
    }

    let conversation_text = format_for_dream(messages);

    match call_dream_llm(llm, &conversation_text).await {
        Ok(extracts) => {
            let valid_count = extracts.len();
            for extract in extracts {
                let category = match extract.category.as_str() {
                    "preference" => MemoryCategory::Preference,
                    "tool_pattern" => MemoryCategory::ToolPattern,
                    "pitfall" => MemoryCategory::Pitfall,
                    "shortcut" => MemoryCategory::Shortcut,
                    "knowledge" => MemoryCategory::Knowledge,
                    _ => MemoryCategory::Knowledge,
                };
                memory.add(category, extract.content, extract.confidence);
            }
            info!(extracts = valid_count, "LLM dream extraction complete");
        }
        Err(e) => {
            warn!("LLM dream failed: {}, rule-based already ran", e);
        }
    }

    // Periodically consolidate semantically duplicate memories
    consolidate_memories_if_due(memory, llm).await;
}

fn format_for_dream(messages: &[Message]) -> String {
    let mut text = String::new();
    let recent: Vec<&Message> = messages
        .iter()
        .filter(|m| m.role != Role::System)
        .collect();

    // Take last 30 messages to keep prompt size reasonable
    let start = recent.len().saturating_sub(30);
    for msg in &recent[start..] {
        let role_label = match msg.role {
            Role::User => "U",
            Role::Assistant => "A",
            Role::Tool => "T",
            Role::System => continue,
        };
        if let Some(content) = &msg.content {
            let short = truncate_chars(content, 200);
            text.push_str(&format!("[{}] {}\n", role_label, short));
        }
        if let Some(tcs) = &msg.tool_calls {
            for tc in tcs {
                text.push_str(&format!(
                    "[A→{}] {}\n",
                    tc.function.name,
                    truncate_chars(&tc.function.arguments, 80),
                ));
            }
        }
    }
    text
}

async fn call_dream_llm(llm: &LLMClient, conversation_text: &str) -> anyhow::Result<Vec<DreamExtract>> {
    let prompt = format!(
        "{}\n\n--- 对话 ---\n{}\n\n请输出 JSON 数组：",
        DREAM_PROMPT, conversation_text
    );

    let messages = vec![Message {
        role: Role::User,
        content: Some(prompt),
        tool_calls: None,
        tool_call_id: None,
        name: None,
    }];

    let (event_tx, mut event_rx) = tokio::sync::mpsc::channel(256);

    let llm_clone = LLMClient::new(
        llm.base_url().to_string(),
        llm.api_key().to_string(),
        llm.model().to_string(),
    );

    let handle = tokio::spawn(async move {
        llm_clone.stream_chat(&messages, &[], event_tx).await
    });

    let mut full_text = String::new();
    while let Some(event) = event_rx.recv().await {
        if let SSEEvent::TextDelta(t) = event {
            full_text.push_str(&t);
        }
    }

    handle.await??;

    // Extract JSON array from response
    let trimmed = full_text.trim();
    let json_str = if trimmed.starts_with('[') {
        trimmed.to_string()
    } else if let Some(start) = trimmed.find('[') {
        if let Some(end) = trimmed.rfind(']') {
            trimmed[start..=end].to_string()
        } else {
            anyhow::bail!("No closing bracket in dream response");
        }
    } else {
        anyhow::bail!("No JSON array in dream response");
    };

    let extracts: Vec<DreamExtract> = serde_json::from_str(&json_str)?;
    Ok(extracts)
}

// ═══════════════════════════════════════════
// Memory consolidation: LLM-assisted merge of semantically duplicate memories
// ═══════════════════════════════════════════

/// Interval between consolidation runs (in number of dream calls).
/// Consolidation runs every N-th dream_with_llm invocation.
const CONSOLIDATE_EVERY: u32 = 5;

static CONSOLIDATE_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const CONSOLIDATE_PROMPT: &str = r#"你是一个记忆管理器。审查以下 Agent 长期记忆列表，找出语义重复或冲突的条目。

规则：
1. 语义相同但用词不同的条目 → 合并为一条，保留更精确的表述
2. 互相矛盾的偏好 → 以最近使用的为准（last_used 更大的），删除旧的
3. 过于宽泛的条目（如"用户喜欢好看的文档"）→ 标记删除
4. 每条保留的记忆输出 action: "keep" | "merge_into" | "delete"

输出 JSON 数组：
[{"id": "原始ID", "action": "keep|merge_into|delete", "merge_target": "合并到哪个ID（仅 merge_into）", "merged_content": "合并后内容（仅 merge_into 的 target）"}]

只输出需要变更的条目（action != "keep"的）。如果没有需要变更的，输出空数组 []。
"#;

/// Periodically consolidate semantically duplicate memories using LLM.
/// Called after dream_with_llm; runs every CONSOLIDATE_EVERY calls.
pub async fn consolidate_memories_if_due(memory: &mut MemoryStore, llm: &LLMClient) {
    let count = CONSOLIDATE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if count % CONSOLIDATE_EVERY != 0 || memory.memories.len() < 20 {
        return;
    }

    info!(memory_count = memory.memories.len(), "Starting memory consolidation");

    let memory_list = format_memories_for_consolidation(memory);
    match call_consolidation_llm(llm, &memory_list).await {
        Ok(actions) => apply_consolidation_actions(memory, &actions),
        Err(e) => warn!("Memory consolidation failed: {}", e),
    }
}

fn format_memories_for_consolidation(memory: &MemoryStore) -> String {
    let mut text = String::new();
    for m in &memory.memories {
        text.push_str(&format!(
            "ID:{} | cat:{} | conf:{:.2} | used:{} | last:{} | {}\n",
            id_prefix(&m.id, 8), m.category, m.confidence, m.use_count, m.last_used, m.content
        ));
    }
    text
}

#[derive(Deserialize)]
struct ConsolidationAction {
    id: String,
    action: String,
    #[serde(default)]
    merge_target: Option<String>,
    #[serde(default)]
    merged_content: Option<String>,
}

fn apply_consolidation_actions(memory: &mut MemoryStore, actions: &[ConsolidationAction]) {
    let mut deleted = 0;
    let mut merged = 0;

    for action in actions {
        let full_id = memory.memories.iter()
            .find(|m| m.id.starts_with(&action.id))
            .map(|m| m.id.clone());

        match action.action.as_str() {
            "delete" => {
                if let Some(fid) = full_id {
                    memory.remove(&fid);
                    deleted += 1;
                }
            }
            "merge_into" => {
                if let Some(fid) = full_id {
                    memory.remove(&fid);
                    deleted += 1;
                }
                // Update the target with merged content
                if let (Some(target_prefix), Some(content)) = (&action.merge_target, &action.merged_content) {
                    if let Some(target) = memory.memories.iter_mut()
                        .find(|m| m.id.starts_with(target_prefix)) {
                        target.content = content.clone();
                        target.use_count += 1;
                        merged += 1;
                    }
                }
            }
            _ => {} // "keep" or unknown — skip
        }
    }

    if deleted > 0 || merged > 0 {
        memory.save();
        info!(deleted = deleted, merged = merged, "Memory consolidation complete");
    }
}

async fn call_consolidation_llm(llm: &LLMClient, memory_list: &str) -> anyhow::Result<Vec<ConsolidationAction>> {
    let prompt = format!(
        "{}\n\n--- 当前记忆列表 ---\n{}\n\n请输出变更 JSON 数组：",
        CONSOLIDATE_PROMPT, memory_list
    );

    let messages = vec![Message {
        role: Role::User,
        content: Some(prompt),
        tool_calls: None,
        tool_call_id: None,
        name: None,
    }];

    let (event_tx, mut event_rx) = tokio::sync::mpsc::channel(256);
    let llm_clone = LLMClient::new(
        llm.base_url().to_string(),
        llm.api_key().to_string(),
        llm.model().to_string(),
    );

    let handle = tokio::spawn(async move {
        llm_clone.stream_chat(&messages, &[], event_tx).await
    });

    let mut full_text = String::new();
    while let Some(event) = event_rx.recv().await {
        if let SSEEvent::TextDelta(t) = event {
            full_text.push_str(&t);
        }
    }

    handle.await??;

    let trimmed = full_text.trim();
    let json_str = if trimmed.starts_with('[') {
        trimmed.to_string()
    } else if let Some(start) = trimmed.find('[') {
        if let Some(end) = trimmed.rfind(']') {
            trimmed[start..=end].to_string()
        } else {
            anyhow::bail!("No closing bracket in consolidation response");
        }
    } else {
        anyhow::bail!("No JSON array in consolidation response");
    };

    let actions: Vec<ConsolidationAction> = serde_json::from_str(&json_str)?;
    Ok(actions)
}
