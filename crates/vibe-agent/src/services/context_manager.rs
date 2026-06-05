//! 5-step graduated context preprocessing pipeline (severity-increasing).
//!
//! Modeled after Claude's approach:
//!   1. applyToolResultBudget — per-tool output truncation
//!   2. snipCompact          — snip large JSON/code/HTML blocks
//!   3. microCompact          — head+tail compress old tool outputs
//!   4. contextCollapse       — LLM summarize old conversation
//!   5. autoCompact           — hard trim, keep recent only
//!
//! Each step checks whether total context size is within budget.
//! If a step brings context within budget, subsequent steps are skipped.

use tracing::debug;
use vibe_protocol::domain::{Message, Role};

use crate::util::truncate_chars;

// ═══════════════════════════════════════════
// Budget thresholds (chars, roughly 1 char ≈ 0.5-1.5 tokens for CJK)
// ═══════════════════════════════════════════

const TARGET_BUDGET: usize = 60_000;
const SNIP_THRESHOLD: usize = 80_000;
const MICRO_THRESHOLD: usize = 70_000;
const COLLAPSE_MSG_THRESHOLD: usize = 40;
const AUTOCOMPACT_MSG_THRESHOLD: usize = 50;

const MICRO_COMPACT_KEEP_RECENT: usize = 10;
const MICRO_COMPACT_HEAD: usize = 500;
const MICRO_COMPACT_TAIL: usize = 300;

const KEEP_RECENT_MESSAGES: usize = 20;

const SNIP_BLOCK_MIN_SIZE: usize = 600;
const SNIP_KEEP_HEAD: usize = 200;
const SNIP_KEEP_TAIL: usize = 100;

// ═══════════════════════════════════════════
// Pipeline result — tracks what steps were applied
// ═══════════════════════════════════════════

#[derive(Debug, Default)]
pub struct PipelineResult {
    pub initial_chars: usize,
    pub final_chars: usize,
    pub steps_applied: Vec<&'static str>,
    pub needs_llm_collapse: bool,
}

// ═══════════════════════════════════════════
// Main pipeline entry point
// ═══════════════════════════════════════════

/// Run the full 5-step graduated pipeline.
/// Steps 1-3 and 5 are synchronous.
/// Step 4 (contextCollapse) is flagged — caller handles async LLM call.
pub fn run_pipeline(messages: &mut Vec<Message>) -> PipelineResult {
    let mut result = PipelineResult {
        initial_chars: estimate_total_chars(messages),
        ..Default::default()
    };

    // Step 0: Normalize messages (structural cleanup, always runs)
    normalize_messages(messages);
    result.steps_applied.push("normalize");

    // Step 1: applyToolResultBudget (always runs — it's per-message, low cost)
    apply_tool_result_budget(messages);
    result.steps_applied.push("applyToolResultBudget");

    let chars = estimate_total_chars(messages);
    if chars <= TARGET_BUDGET {
        result.final_chars = chars;
        return result;
    }

    // Step 2: snipCompact — cut large JSON/code/HTML blocks
    if chars > SNIP_THRESHOLD {
        snip_compact(messages);
        result.steps_applied.push("snipCompact");

        let chars = estimate_total_chars(messages);
        if chars <= TARGET_BUDGET {
            result.final_chars = chars;
            return result;
        }
    }

    // Step 3: microCompact — head+tail on older tool outputs
    if chars > MICRO_THRESHOLD {
        micro_compact(messages);
        result.steps_applied.push("microCompact");

        let chars = estimate_total_chars(messages);
        if chars <= TARGET_BUDGET {
            result.final_chars = chars;
            return result;
        }
    }

    // Step 4: contextCollapse — flag for async LLM summarization
    let non_system_count = messages.iter().filter(|m| m.role != Role::System).count();
    if non_system_count > COLLAPSE_MSG_THRESHOLD {
        result.needs_llm_collapse = true;
        result.steps_applied.push("contextCollapse(flagged)");
    }

    // Step 5: autoCompact — hard trim
    if non_system_count > AUTOCOMPACT_MSG_THRESHOLD {
        auto_compact(messages);
        result.steps_applied.push("autoCompact");
    }

    result.final_chars = estimate_total_chars(messages);
    result
}

// ═══════════════════════════════════════════
// Step 0: Normalize — structural message cleanup
// ═══════════════════════════════════════════

/// Normalize messages for LLM API compatibility:
/// - Remove empty messages (no content, no tool_calls)
/// - Consolidate consecutive System messages
/// - Fix orphan Tool messages (tool_call_id without matching assistant)
/// - Merge consecutive same-role User/Assistant messages
fn normalize_messages(messages: &mut Vec<Message>) {
    // Pass 1: Remove truly empty messages
    messages.retain(|m| {
        let has_content = m.content.as_ref().map_or(false, |c| !c.trim().is_empty());
        let has_tool_calls = m.tool_calls.as_ref().map_or(false, |tc| !tc.is_empty());
        let has_tool_call_id = m.tool_call_id.is_some();
        has_content || has_tool_calls || has_tool_call_id
    });

    // Pass 2: Collect valid assistant tool_call IDs
    let valid_tool_call_ids: std::collections::HashSet<String> = messages
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .filter_map(|m| m.tool_calls.as_ref())
        .flat_map(|tcs| tcs.iter().map(|tc| tc.id.clone()))
        .collect();

    // Pass 3: Fix orphan Tool messages
    for msg in messages.iter_mut() {
        if msg.role == Role::Tool {
            if let Some(ref tc_id) = msg.tool_call_id {
                if !valid_tool_call_ids.contains(tc_id) {
                    msg.tool_call_id = None;
                    msg.role = Role::System;
                    if let Some(ref content) = msg.content {
                        msg.content = Some(format!("[工具结果] {}", content));
                    }
                }
            }
        }
    }

    // Pass 4: Consolidate consecutive System messages (except first)
    let mut i = 1;
    while i < messages.len() {
        if messages[i].role == Role::System && i > 0 && messages[i - 1].role == Role::System {
            let content = messages[i].content.take().unwrap_or_default();
            if let Some(ref mut prev) = messages[i - 1].content {
                prev.push('\n');
                prev.push_str(&content);
            }
            messages.remove(i);
        } else {
            i += 1;
        }
    }

    // Pass 5: Merge consecutive User or Assistant messages
    let mut i = 1;
    while i < messages.len() {
        let same_role = messages[i].role == messages[i - 1].role;
        let is_user_or_assistant = messages[i].role == Role::User || messages[i].role == Role::Assistant;
        let no_tool_calls = messages[i].tool_calls.is_none() && messages[i - 1].tool_calls.is_none();

        if same_role && is_user_or_assistant && no_tool_calls {
            let content = messages[i].content.take().unwrap_or_default();
            if let Some(ref mut prev) = messages[i - 1].content {
                prev.push('\n');
                prev.push_str(&content);
            }
            messages.remove(i);
        } else {
            i += 1;
        }
    }

    debug!(msg_count = messages.len(), "Messages normalized");
}

// ═══════════════════════════════════════════
// Step 1: applyToolResultBudget
// ═══════════════════════════════════════════

fn max_output_chars(tool_name: &str, action: Option<&str>) -> usize {
    match (tool_name, action) {
        ("officecli", Some("view")) => 12000,
        ("officecli", Some("help")) | ("officecli", Some("load_skill")) => 12000,
        ("officecli", Some("get")) | ("officecli", Some("query")) => 10000,
        ("officecli", Some("validate")) => 10000,
        ("officecli", _) => 4000,
        ("read_file", _) => 12000,
        ("pdf", _) => 8000,
        _ => 8000,
    }
}

/// Step 1: Truncate each tool output to its per-tool budget.
fn apply_tool_result_budget(messages: &mut [Message]) {
    for msg in messages.iter_mut() {
        if msg.role != Role::Tool {
            continue;
        }
        let tool_name = msg.name.as_deref().unwrap_or("");
        let max = max_output_chars(tool_name, None);

        if let Some(content) = &msg.content {
            if content.len() > max {
                let head = &content[..MICRO_COMPACT_HEAD.min(content.len())];
                let tail_start = content.len().saturating_sub(MICRO_COMPACT_TAIL);
                let tail = &content[tail_start..];
                msg.content = Some(format!(
                    "{}... [budget截断，原文{}字符] ...{}",
                    head,
                    content.len(),
                    tail
                ));
            }
        }
    }
}

/// Standalone version for inline use during tool execution.
pub fn truncate_tool_output(tool_name: &str, output: &str, args_json: &str) -> String {
    let action = serde_json::from_str::<serde_json::Value>(args_json)
        .ok()
        .and_then(|v| {
            v.get("args")
                .and_then(|a| a.as_array())
                .and_then(|arr| arr.first())
                .and_then(|s| s.as_str().map(String::from))
        });

    let max = max_output_chars(tool_name, action.as_deref());
    if output.len() <= max {
        return output.to_string();
    }

    let head = &output[..MICRO_COMPACT_HEAD.min(output.len())];
    let tail_start = output.len().saturating_sub(MICRO_COMPACT_TAIL);
    let tail = &output[tail_start..];
    format!(
        "{}... [已截断，原文 {} 字符] ...{}",
        head,
        output.len(),
        tail
    )
}

// ═══════════════════════════════════════════
// Step 2: snipCompact
// ═══════════════════════════════════════════

/// Step 2: Snip large embedded blocks (JSON objects, code fences, HTML, repeated lines).
/// Replaces them with summary markers preserving structure hints.
fn snip_compact(messages: &mut Vec<Message>) {
    for msg in messages.iter_mut() {
        if let Some(content) = &msg.content {
            if content.len() < SNIP_BLOCK_MIN_SIZE {
                continue;
            }
            let snipped = snip_large_blocks(content);
            if snipped.len() < content.len() {
                debug!(
                    role = ?msg.role,
                    before = content.len(),
                    after = snipped.len(),
                    "snipCompact applied"
                );
                msg.content = Some(snipped);
            }
        }
    }
}

fn snip_large_blocks(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut pos = 0;

    while pos < text.len() {
        // Detect JSON blocks: { ... } spanning many lines
        if let Some(end) = find_json_block(text, pos) {
            let block = &text[pos..end];
            if block.len() > SNIP_BLOCK_MIN_SIZE {
                let line_count = block.chars().filter(|c| *c == '\n').count();
                let head = &block[..SNIP_KEEP_HEAD.min(block.len())];
                let tail_start = block.len().saturating_sub(SNIP_KEEP_TAIL);
                let tail = &block[tail_start..];
                result.push_str(&format!(
                    "{}...[snip: {}行JSON, {}字符]...{}",
                    head, line_count, block.len(), tail
                ));
                pos = end;
                continue;
            }
        }

        // Detect code fences: ```...```
        if text[pos..].starts_with("```") {
            if let Some(fence_end) = text[pos + 3..].find("```") {
                let block = &text[pos..pos + 3 + fence_end + 3];
                if block.len() > SNIP_BLOCK_MIN_SIZE {
                    let lang = block.lines().next().unwrap_or("").trim_start_matches('`').trim();
                    let line_count = block.chars().filter(|c| *c == '\n').count();
                    result.push_str(&format!(
                        "```{}\n...[snip: {}行代码, {}字符]\n```",
                        lang, line_count, block.len()
                    ));
                    pos += block.len();
                    continue;
                }
            }
        }

        // Detect repeated consecutive lines (>5 similar lines)
        if let Some(repeat_end) = find_repeated_lines(text, pos) {
            let block = &text[pos..repeat_end];
            let line_count = block.chars().filter(|c| *c == '\n').count();
            if line_count > 5 {
                let first_line = block.lines().next().unwrap_or("");
                result.push_str(&format!(
                    "{}...[snip: {}行重复内容]\n",
                    first_line, line_count
                ));
                pos = repeat_end;
                continue;
            }
        }

        // Default: copy character
        if let Some(ch) = text[pos..].chars().next() {
            result.push(ch);
            pos += ch.len_utf8();
        } else {
            break;
        }
    }

    result
}

fn find_json_block(text: &str, start: usize) -> Option<usize> {
    if !text[start..].starts_with('{') {
        return None;
    }
    let mut depth = 0;
    let mut in_string = false;
    let mut escape = false;

    for (i, ch) in text[start..].char_indices() {
        if escape {
            escape = false;
            continue;
        }
        match ch {
            '\\' if in_string => escape = true,
            '"' => in_string = !in_string,
            '{' if !in_string => depth += 1,
            '}' if !in_string => {
                depth -= 1;
                if depth == 0 {
                    return Some(start + i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_repeated_lines(text: &str, start: usize) -> Option<usize> {
    let remaining = &text[start..];
    let lines: Vec<&str> = remaining.lines().take(20).collect();
    if lines.len() < 6 {
        return None;
    }

    let first = lines[0].trim();
    if first.len() < 5 {
        return None;
    }

    let similar_prefix_len = first.len().min(20);
    let prefix = &first[..similar_prefix_len];

    let mut consecutive = 0;
    for line in &lines {
        if line.trim().starts_with(prefix) {
            consecutive += 1;
        } else {
            break;
        }
    }

    if consecutive >= 6 {
        let mut end = start;
        for _ in 0..consecutive {
            if let Some(nl) = text[end..].find('\n') {
                end += nl + 1;
            } else {
                end = text.len();
                break;
            }
        }
        Some(end)
    } else {
        None
    }
}

// ═══════════════════════════════════════════
// Step 3: microCompact
// ═══════════════════════════════════════════

/// Step 3: Head+tail compress older tool outputs, keep recent N verbatim.
pub fn micro_compact(messages: &mut Vec<Message>) {
    let tool_msg_indices: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.role == Role::Tool)
        .map(|(i, _)| i)
        .collect();

    if tool_msg_indices.len() <= MICRO_COMPACT_KEEP_RECENT {
        return;
    }

    let cutoff = tool_msg_indices.len() - MICRO_COMPACT_KEEP_RECENT;
    for &idx in &tool_msg_indices[..cutoff] {
        if let Some(content) = &messages[idx].content {
            if content.len() > MICRO_COMPACT_HEAD + MICRO_COMPACT_TAIL + 50 {
                let head = &content[..MICRO_COMPACT_HEAD.min(content.len())];
                let tail_start = content.len().saturating_sub(MICRO_COMPACT_TAIL);
                let tail = &content[tail_start..];
                messages[idx].content = Some(format!(
                    "{}... [micro压缩，原文 {} 字符] ...{}",
                    head,
                    content.len(),
                    tail
                ));
            }
        }
    }
}

// ═══════════════════════════════════════════
// Step 4: contextCollapse (async, handled by caller via flag)
// ═══════════════════════════════════════════
// See context_compressor.rs — the pipeline flags `needs_llm_collapse`
// and the caller (agent_loop) performs the async LLM call.

// ═══════════════════════════════════════════
// Step 5: autoCompact
// ═══════════════════════════════════════════

/// Step 5: Hard trim — keep system messages + most recent N non-system messages.
fn auto_compact(messages: &mut Vec<Message>) {
    let system_msgs: Vec<Message> = messages
        .iter()
        .filter(|m| m.role == Role::System)
        .cloned()
        .collect();

    let non_system: Vec<Message> = messages
        .iter()
        .filter(|m| m.role != Role::System)
        .cloned()
        .collect();

    let keep_start = non_system.len().saturating_sub(KEEP_RECENT_MESSAGES);
    let kept = &non_system[keep_start..];

    messages.clear();
    messages.extend(system_msgs);
    messages.extend_from_slice(kept);

    debug!(kept = kept.len(), "autoCompact: hard trimmed messages");
}

// ═══════════════════════════════════════════
// Utilities
// ═══════════════════════════════════════════

/// Estimate total chars across all messages.
pub fn estimate_total_chars(messages: &[Message]) -> usize {
    messages.iter().map(|m| {
        let content_len = m.content.as_ref().map_or(0, |c| c.len());
        let tool_calls_len = m.tool_calls.as_ref().map_or(0, |tcs| {
            tcs.iter().map(|tc| tc.function.name.len() + tc.function.arguments.len()).sum()
        });
        content_len + tool_calls_len
    }).sum()
}

/// Build the list of recent document operations for injection into system context.
pub fn extract_operation_log(messages: &[Message], max_entries: usize) -> Vec<String> {
    let mut ops: Vec<String> = Vec::new();

    for (i, msg) in messages.iter().enumerate() {
        if msg.role != Role::Assistant {
            continue;
        }
        if let Some(tool_calls) = &msg.tool_calls {
            for tc in tool_calls {
                if tc.function.name != "officecli" {
                    continue;
                }
                let args: serde_json::Value =
                    serde_json::from_str(&tc.function.arguments).unwrap_or_default();
                let args_arr = args
                    .get("args")
                    .and_then(|a| a.as_array())
                    .cloned()
                    .unwrap_or_default();
                let action = args_arr
                    .first()
                    .and_then(|v| v.as_str())
                    .unwrap_or("?");
                let file = args_arr
                    .get(1)
                    .and_then(|v| v.as_str())
                    .unwrap_or("?");

                let result_summary = messages
                    .get(i + 1..)
                    .and_then(|rest| {
                        rest.iter().find(|m| {
                            m.role == Role::Tool && m.tool_call_id.as_deref() == Some(&tc.id)
                        })
                    })
                    .and_then(|m| m.content.as_deref())
                    .map(|c| truncate_chars(c, 80))
                    .unwrap_or_else(|| "?".into());

                ops.push(format!("{} {} → {}", action, file, result_summary));
            }
        }
    }

    if ops.len() > max_entries {
        ops.drain(..ops.len() - max_entries);
    }
    ops
}

#[allow(dead_code)]
pub fn trim_messages(messages: &mut Vec<Message>) {
    if messages.len() > AUTOCOMPACT_MSG_THRESHOLD {
        auto_compact(messages);
    }
}
