//! Mode Planner — uses a lightweight LLM call to understand user intent
//! and generate contextually relevant questions/analysis.
//!
//! This replaces pure rule-based inference with a "pre-flight" LLM call
//! that costs ~200-500 tokens but produces much better results.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::infrastructure::llm_client::LLMClient;
use super::modes::{DocType, FlowAnalysis, Slot, ExpansionStrategy, FlowSection, ExpansionNote, InputType};

/// LLM-generated plan for Genesis mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenesisIntent {
    pub doc_type: String,
    pub theme_summary: String,
    pub questions: Vec<PlannedQuestion>,
    pub style_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedQuestion {
    pub key: String,
    pub question: String,
    pub options: Vec<String>,
    pub required: bool,
}

/// LLM-generated analysis for Flow mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowIntent {
    pub recommended_format: String,
    pub confidence_reason: String,
    pub key_points: Vec<String>,
    pub structure: Vec<FlowSectionPlan>,
    pub expansion_plan: Vec<ExpansionPlan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowSectionPlan {
    pub title: String,
    pub source_points: Vec<usize>,
    pub strategy: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpansionPlan {
    pub original: String,
    pub action: String,
    pub reason: String,
}

const GENESIS_PLANNER_PROMPT: &str = r#"你是一个文档创作规划器。用户给了一句灵感，你需要：

1. 判断最适合的文档类型（pptx / docx / xlsx）
2. 概括用户的核心主题（一句话）
3. 设计 3-5 个逐步深入的问题，帮用户完善这个想法
4. 如果能推断出风格偏好，给一个 style_hint

要求：
- 问题要从宏观到微观
- 每个问题提供 2-4 个选项供快速选择
- 问题应该结合用户的具体灵感，不要太泛
- 第一个问题最重要（确认方向），标记 required=true
- 最后一个问题可以是可选的（锦上添花）

以 JSON 格式输出，格式如下：
{"doc_type": "pptx", "theme_summary": "...", "questions": [{"key": "...", "question": "...", "options": ["A", "B", "C"], "required": true}], "style_hint": "dark"}
"#;

const FLOW_PLANNER_PROMPT: &str = r#"你是一个内容分析器。用户给了零散的想法/笔记，你需要：

1. 推荐最适合的文档格式（pptx / docx / xlsx）并说明理由
2. 提取核心要点（保持用户原话，不改写）
3. 设计文档结构（章节/页面划分）
4. 为每个片段制定扩写策略：
   - preserve: 原文详细，直接保留
   - transition: 补充过渡语衔接
   - expand: 内容简短，需展开
   - table: 结构化为表格
   - title: 概括为标题

以 JSON 格式输出：
{"recommended_format": "pptx", "confidence_reason": "...", "key_points": ["..."], "structure": [{"title": "...", "source_points": [0,1], "strategy": "expand"}], "expansion_plan": [{"original": "用户原文", "action": "expand", "reason": "..."}]}
"#;

/// Use LLM to plan the Genesis mode (understand spark, generate questions).
/// Falls back to rule-based if LLM fails.
pub async fn plan_genesis(spark: &str, llm: &LLMClient) -> (DocType, Vec<Slot>, Option<String>) {
    let prompt = format!(
        "{}\n\n用户灵感：「{}」\n\n请输出 JSON：",
        GENESIS_PLANNER_PROMPT, spark
    );

    match call_planner::<GenesisIntent>(llm, &prompt).await {
        Ok(intent) => {
            let doc_type = match intent.doc_type.as_str() {
                "pptx" | "PPT" | "ppt" => DocType::Pptx,
                "xlsx" | "Excel" | "excel" => DocType::Xlsx,
                _ => DocType::Docx,
            };

            let slots: Vec<Slot> = intent
                .questions
                .into_iter()
                .map(|q| Slot {
                    key: q.key,
                    question: q.question,
                    options: q.options,
                    answer: None,
                    is_required: q.required,
                })
                .collect();

            debug!(
                doc_type = ?doc_type,
                slots = slots.len(),
                "Genesis planner: LLM plan generated"
            );
            (doc_type, slots, intent.style_hint)
        }
        Err(e) => {
            warn!("Genesis planner LLM failed: {}, falling back to rules", e);
            let doc_type = super::modes::infer_doc_type_rules(spark);
            let slots = super::modes::generate_slots_rules(doc_type, spark);
            (doc_type, slots, None)
        }
    }
}

/// Use LLM to analyze flow input.
/// Falls back to rule-based if LLM fails.
pub async fn plan_flow(raw_input: &str, llm: &LLMClient) -> FlowAnalysis {
    let prompt = format!(
        "{}\n\n用户输入：\n```\n{}\n```\n\n请输出 JSON：",
        FLOW_PLANNER_PROMPT, raw_input
    );

    match call_planner::<FlowIntent>(llm, &prompt).await {
        Ok(intent) => {
            let recommended_format = match intent.recommended_format.as_str() {
                "pptx" | "PPT" | "ppt" => DocType::Pptx,
                "xlsx" | "Excel" | "excel" => DocType::Xlsx,
                _ => DocType::Docx,
            };

            let structure: Vec<FlowSection> = intent
                .structure
                .into_iter()
                .map(|s| FlowSection {
                    title: s.title,
                    source_fragments: s.source_points,
                    expansion_strategy: parse_expansion_strategy(&s.strategy),
                })
                .collect();

            let expansion_notes: Vec<ExpansionNote> = intent
                .expansion_plan
                .into_iter()
                .enumerate()
                .map(|(i, ep)| ExpansionNote {
                    fragment_idx: i,
                    original: ep.original,
                    action: parse_expansion_strategy(&ep.action),
                    reason: ep.reason,
                })
                .collect();

            debug!(
                format = ?recommended_format,
                points = intent.key_points.len(),
                "Flow planner: LLM analysis complete"
            );

            FlowAnalysis {
                input_type: InputType::Mixed,
                key_points: intent.key_points,
                recommended_format,
                confidence: 0.85,
                structure,
                expansion_notes,
            }
        }
        Err(e) => {
            warn!("Flow planner LLM failed: {}, falling back to rules", e);
            super::modes::analyze_flow_input(raw_input)
        }
    }
}

fn parse_expansion_strategy(s: &str) -> ExpansionStrategy {
    match s.to_lowercase().as_str() {
        "preserve" | "preserveverbatim" => ExpansionStrategy::PreserveVerbatim,
        "transition" | "addtransitions" => ExpansionStrategy::AddTransitions,
        "expand" | "expandwithdetails" => ExpansionStrategy::ExpandWithDetails,
        "table" | "structureastable" => ExpansionStrategy::StructureAsTable,
        "title" | "summarizeastitle" => ExpansionStrategy::SummarizeAsTitle,
        _ => ExpansionStrategy::AddTransitions,
    }
}

/// Make a lightweight LLM call and parse JSON response.
async fn call_planner<T: serde::de::DeserializeOwned>(llm: &LLMClient, prompt: &str) -> Result<T> {
    use vibe_protocol::domain::{Message, Role};

    let messages = vec![Message {
        role: Role::User,
        content: Some(prompt.to_string()),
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
        if let crate::infrastructure::llm_client::SSEEvent::TextDelta(t) = event {
            full_text.push_str(&t);
        }
    }

    handle.await??;

    // Extract JSON from response (handle markdown code blocks)
    let json_str = extract_json(&full_text)?;
    let result: T = serde_json::from_str(&json_str)?;
    Ok(result)
}

/// Extract JSON from LLM response, handling ```json ... ``` wrappers.
fn extract_json(text: &str) -> Result<String> {
    let trimmed = text.trim();

    // Try direct parse first
    if trimmed.starts_with('{') {
        return Ok(trimmed.to_string());
    }

    // Try extracting from code block
    if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            return Ok(trimmed[start..=end].to_string());
        }
    }

    anyhow::bail!("No JSON found in LLM response")
}
