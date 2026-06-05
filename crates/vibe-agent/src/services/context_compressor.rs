//! LLM-assisted context compression.
//!
//! Before `trim_messages` discards old messages, this module summarizes them
//! into a compact "compressed summary" using a lightweight LLM call (~300-600 tokens).
//! The summary preserves semantic information that rule-based trimming would lose.

use anyhow::Result;
use tracing::{debug, info, warn};
use vibe_protocol::domain::{Message, Role};

use crate::infrastructure::llm_client::{LLMClient, SSEEvent};
use crate::util::truncate_chars;

const COMPRESS_THRESHOLD: usize = 40;
const KEEP_RECENT: usize = 20;
const MAX_COMPRESS_INPUT_CHARS: usize = 8000;

const COMPRESS_PROMPT: &str = r#"你是一个对话压缩器。将下面的对话历史压缩为一段简洁的上下文摘要。

要求：
1. 保留所有关键决策和结果（用户选了什么、生成了什么文件、用了什么风格）
2. 保留所有失败和重试经过（什么操作失败了、怎么修复的）
3. 保留当前文档状态（文件名、路径、已完成的修改）
4. 保留用户的明确偏好和约束
5. 丢弃寒暄、重复确认、中间过程的细节
6. 使用简洁的列表格式

输出格式（纯文本，不要 JSON）：
[决策] ...
[操作] ...
[状态] ...
[偏好] ...
[注意] ...（失败/重试/特殊情况）
"#;

/// Compress old messages into a summary string using LLM.
/// Returns `None` if compression is not needed or LLM fails.
pub async fn compress_if_needed(
    messages: &[Message],
    existing_summary: Option<&str>,
    llm: &LLMClient,
) -> Option<String> {
    let non_system: Vec<&Message> = messages.iter().filter(|m| m.role != Role::System).collect();

    if non_system.len() < COMPRESS_THRESHOLD {
        return None;
    }

    let to_compress_count = non_system.len().saturating_sub(KEEP_RECENT);
    if to_compress_count < 5 {
        return None;
    }

    let old_messages = &non_system[..to_compress_count];
    let conversation_text = format_messages_for_compression(old_messages, existing_summary);

    match call_compressor(llm, &conversation_text).await {
        Ok(summary) => {
            debug!(
                compressed_msgs = to_compress_count,
                summary_len = summary.len(),
                "LLM compression successful"
            );
            Some(summary)
        }
        Err(e) => {
            warn!("LLM compression failed: {}, skipping", e);
            // Fallback: build a rule-based summary from key messages
            Some(rule_based_summary(old_messages, existing_summary))
        }
    }
}

fn format_messages_for_compression(
    messages: &[&Message],
    existing_summary: Option<&str>,
) -> String {
    let mut text = String::new();

    if let Some(prev) = existing_summary {
        text.push_str("【之前的压缩摘要】\n");
        text.push_str(prev);
        text.push_str("\n\n【新增对话】\n");
    }

    for msg in messages {
        let role_label = match msg.role {
            Role::User => "用户",
            Role::Assistant => "助手",
            Role::Tool => "工具",
            Role::System => continue,
        };

        if let Some(content) = &msg.content {
            text.push_str(&format!("[{}] {}\n", role_label, truncate_chars(content, 300)));
        }

        if let Some(tool_calls) = &msg.tool_calls {
            for tc in tool_calls {
                text.push_str(&format!(
                    "[助手→工具] {}({})\n",
                    tc.function.name,
                    truncate_chars(&tc.function.arguments, 100),
                ));
            }
        }

        if text.len() > MAX_COMPRESS_INPUT_CHARS {
            text.push_str("\n...[对话过长，已截断]\n");
            break;
        }
    }

    text
}

/// Rule-based fallback when LLM compression fails.
fn rule_based_summary(messages: &[&Message], existing_summary: Option<&str>) -> String {
    let mut lines = Vec::new();

    if let Some(prev) = existing_summary {
        lines.push(prev.to_string());
        lines.push("---".to_string());
    }

    // Extract user requests
    let user_msgs: Vec<&str> = messages
        .iter()
        .filter(|m| m.role == Role::User)
        .filter_map(|m| m.content.as_deref())
        .collect();

    if !user_msgs.is_empty() {
        lines.push("[用户请求]".to_string());
        for msg in user_msgs.iter().take(5) {
            lines.push(format!("- {}", truncate_chars(msg, 80)));
        }
    }

    // Extract tool call summaries
    let tool_actions: Vec<String> = messages
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .filter_map(|m| m.tool_calls.as_ref())
        .flat_map(|tcs| {
            tcs.iter().map(|tc| {
                format!("{}({})", tc.function.name, truncate_chars(&tc.function.arguments, 60))
            })
        })
        .collect();

    if !tool_actions.is_empty() {
        lines.push("[执行操作]".to_string());
        for action in tool_actions.iter().take(10) {
            lines.push(format!("- {}", action));
        }
    }

    // Extract errors
    let errors: Vec<&str> = messages
        .iter()
        .filter(|m| m.role == Role::Tool)
        .filter_map(|m| m.content.as_deref())
        .filter(|c| c.contains("error") || c.contains("Error") || c.contains("失败"))
        .collect();

    if !errors.is_empty() {
        lines.push("[错误记录]".to_string());
        for err in errors.iter().take(5) {
            lines.push(format!("- {}", truncate_chars(err, 100)));
        }
    }

    lines.join("\n")
}

// ═══════════════════════════════════════════
// Summary recall: inject only relevant sections
// ═══════════════════════════════════════════

const SECTION_MARKERS: &[&str] = &["[决策]", "[操作]", "[状态]", "[偏好]", "[注意]",
                                     "[用户请求]", "[执行操作]", "[错误记录]"];
const MIN_RELEVANCE: f32 = 0.1;
/// Later sections in the summary represent more recent context — boost them.
const RECENCY_BOOST_PER_SECTION: f32 = 0.05;

/// Recall only the relevant sections from compressed_summary based on current topic.
/// Scoring: keyword_overlap + category_boost + position_recency_boost.
/// Returns `None` if nothing passes the relevance threshold.
pub fn recall_summary(summary: &str, current_topic: &str) -> Option<String> {
    let sections = split_into_sections(summary);

    if sections.is_empty() {
        return Some(summary.to_string());
    }

    let topic_lower = current_topic.to_lowercase();
    let topic_tokens: std::collections::HashSet<&str> = topic_lower
        .split(|c: char| c.is_whitespace() || c == '，' || c == '。' || c == '/' || c == ':')
        .filter(|s| s.len() >= 2)
        .collect();

    if topic_tokens.is_empty() {
        return Some(summary.to_string());
    }

    let total = sections.len();
    let mut scored: Vec<(String, String, f32)> = sections
        .iter()
        .enumerate()
        .map(|(idx, (header, body))| {
            let body_lower = body.to_lowercase();
            let body_tokens: std::collections::HashSet<&str> = body_lower
                .split(|c: char| c.is_whitespace() || c == '，' || c == '。' || c == '/' || c == ':')
                .filter(|s| s.len() >= 2)
                .collect();

            let overlap = if body_tokens.is_empty() {
                0.0
            } else {
                let hits = topic_tokens.intersection(&body_tokens).count();
                hits as f32 / topic_tokens.len() as f32
            };

            // Category boost: [状态] and [注意] always matter
            let cat_boost = if header.starts_with("[状态]") || header.starts_with("[注意]") {
                0.3
            } else {
                0.0
            };

            // Position recency: section N of total gets (N/total) * boost
            let recency = if total > 1 {
                (idx as f32 / (total - 1) as f32) * RECENCY_BOOST_PER_SECTION * total as f32
            } else {
                0.0
            };

            let score = (overlap + cat_boost + recency).min(1.0);
            (header.to_string(), body.to_string(), score)
        })
        .filter(|(_, _, score)| *score >= MIN_RELEVANCE)
        .collect();

    if scored.is_empty() {
        return None;
    }

    scored.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

    let result: Vec<String> = scored
        .iter()
        .map(|(header, body, _)| format!("{}\n{}", header, body))
        .collect();

    info!(
        total_sections = total,
        recalled = result.len(),
        "Summary recall filtered"
    );

    Some(result.join("\n"))
}

/// Split summary text into (header, body) pairs on section markers.
fn split_into_sections(summary: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let mut remaining = summary;

    while !remaining.is_empty() {
        let next_marker = SECTION_MARKERS
            .iter()
            .filter_map(|m| remaining.find(m).map(|pos| (pos, *m)))
            .min_by_key(|(pos, _)| *pos);

        match next_marker {
            Some((0, marker)) => {
                let after_marker = &remaining[marker.len()..];
                let body_end = SECTION_MARKERS
                    .iter()
                    .filter_map(|m| after_marker.find(m))
                    .min()
                    .unwrap_or(after_marker.len());

                let body = after_marker[..body_end].trim();
                result.push((marker.to_string(), body.to_string()));
                remaining = &after_marker[body_end..];
            }
            Some((pos, _)) => {
                remaining = &remaining[pos..];
            }
            None => break,
        }
    }

    result
}

// ═══════════════════════════════════════════
// LLM compression call
// ═══════════════════════════════════════════

async fn call_compressor(llm: &LLMClient, conversation_text: &str) -> Result<String> {
    let prompt = format!(
        "{}\n\n--- 对话历史 ---\n{}\n\n请输出压缩摘要：",
        COMPRESS_PROMPT, conversation_text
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

    let trimmed = full_text.trim().to_string();
    if trimmed.is_empty() {
        anyhow::bail!("Empty compression result");
    }

    Ok(trimmed)
}
