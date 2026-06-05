//! Creative modes — Genesis and Flow.
//!
//! These are NOT just prompt fragments. Each mode has a real execution engine
//! that controls the Agent loop's behavior: what tools to call, when to ask
//! questions, how to structure output.

use serde::{Deserialize, Serialize};
use crate::util::truncate_chars;
#[allow(unused_imports)]
use tracing::debug;

// ═══════════════════════════════════════════
// Mode Enum
// ═══════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CreativeMode {
    Normal,
    Genesis(GenesisEngine),
    Flow,
}

impl Default for CreativeMode {
    fn default() -> Self {
        Self::Normal
    }
}

// ═══════════════════════════════════════════
// Genesis Engine — State Machine
// ═══════════════════════════════════════════

/// Genesis is a stateful guided-creation flow.
/// It drives the Agent through phases: Seed → Probe → Plan → Build → Present.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GenesisEngine {
    pub phase: GenesisPhase,
    pub doc_type: Option<DocType>,
    pub slots: Vec<Slot>,
    pub plan: Option<CreationPlan>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum GenesisPhase {
    /// Waiting for the initial spark from user.
    Seed,
    /// Probing: asking fill-in-the-blank questions one at a time.
    Probe { current_slot: usize },
    /// Planning: compiling all gathered info into a creation plan.
    Plan,
    /// Building: executing the creation plan via tools.
    Build,
    /// Presenting: showing the result with concrete details.
    Present,
}

/// A "slot" is a piece of information we need from the user.
/// Each slot has a key, a question template, options, and the collected answer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Slot {
    pub key: String,
    pub question: String,
    pub options: Vec<String>,
    pub answer: Option<String>,
    pub is_required: bool,
}

/// The compiled creation plan, assembled from collected slots.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CreationPlan {
    pub doc_type: DocType,
    pub filename: String,
    pub style: Option<String>,
    pub structure: Vec<PlanSection>,
    pub batch_commands_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlanSection {
    pub title: String,
    pub content_hint: String,
    pub slot_sources: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum DocType {
    Pptx,
    Docx,
    Xlsx,
}

impl GenesisEngine {
    pub fn new() -> Self {
        Self {
            phase: GenesisPhase::Seed,
            doc_type: None,
            slots: Vec::new(),
            plan: None,
        }
    }

    /// After receiving the initial spark, determine doc type and generate slots.
    /// Uses LLM for better understanding when available, falls back to rules.
    pub fn seed_received_with_plan(
        &mut self,
        doc_type: DocType,
        slots: Vec<Slot>,
        style_hint: Option<String>,
    ) {
        self.doc_type = Some(doc_type);
        self.slots = slots;
        if let Some(hint) = style_hint {
            if self.plan.is_none() {
                self.plan = None; // style_hint stored separately for compile_plan
            }
            // Store as a pseudo-slot for later use
            self.slots.push(Slot {
                key: "style_hint".into(),
                question: String::new(),
                options: vec![],
                answer: Some(hint),
                is_required: false,
            });
        }
        self.phase = GenesisPhase::Probe { current_slot: 0 };
        debug!(
            doc_type = ?self.doc_type,
            slot_count = self.slots.len(),
            "Genesis: seed processed (LLM-planned), entering probe phase"
        );
    }

    /// Fallback: use pure rules when LLM is unavailable.
    #[allow(dead_code)]
    pub fn seed_received_rules(&mut self, spark: &str) {
        self.doc_type = Some(infer_doc_type_rules(spark));
        self.slots = generate_slots_rules(self.doc_type.unwrap(), spark);
        self.phase = GenesisPhase::Probe { current_slot: 0 };
        debug!(
            doc_type = ?self.doc_type,
            slot_count = self.slots.len(),
            "Genesis: seed processed (rules), entering probe phase"
        );
    }

    /// Get the current slot to ask about (None = all slots filled).
    pub fn current_question(&self) -> Option<&Slot> {
        if let GenesisPhase::Probe { current_slot } = &self.phase {
            self.slots.get(*current_slot)
        } else {
            None
        }
    }

    /// Record an answer for the current slot and advance.
    pub fn record_answer(&mut self, answer: String) {
        if let GenesisPhase::Probe { current_slot } = &mut self.phase {
            if let Some(slot) = self.slots.get_mut(*current_slot) {
                slot.answer = Some(if answer.trim().is_empty() || answer == "跳过" || answer == "默认" {
                    slot.options.first().cloned().unwrap_or_else(|| "默认".into())
                } else {
                    answer
                });
            }
            *current_slot += 1;

            if *current_slot >= self.slots.len() {
                self.phase = GenesisPhase::Plan;
                debug!("Genesis: all slots filled, entering plan phase");
            }
        }
    }

    /// Skip remaining questions and go straight to planning.
    pub fn skip_to_plan(&mut self) {
        for slot in &mut self.slots {
            if slot.answer.is_none() {
                slot.answer = Some(slot.options.first().cloned().unwrap_or_else(|| "默认".into()));
            }
        }
        self.phase = GenesisPhase::Plan;
        debug!("Genesis: skipped to plan phase");
    }

    /// Compile collected slots into a creation plan.
    pub fn compile_plan(&mut self) -> CreationPlan {
        let doc_type = self.doc_type.unwrap_or(DocType::Pptx);
        let collected: Vec<(&str, &str)> = self
            .slots
            .iter()
            .filter_map(|s| s.answer.as_deref().map(|a| (s.key.as_str(), a)))
            .collect();

        let plan = compile_creation_plan(doc_type, &collected);
        self.plan = Some(plan.clone());
        self.phase = GenesisPhase::Build;
        debug!("Genesis: plan compiled, entering build phase");
        plan
    }

    /// Mark build as complete, enter presentation phase.
    pub fn build_complete(&mut self) {
        self.phase = GenesisPhase::Present;
    }

    /// Build a context string summarizing current Genesis state for LLM.
    pub fn state_context(&self) -> String {
        let mut ctx = String::new();
        ctx.push_str(&format!("【创世模式 - {}】\n", match &self.phase {
            GenesisPhase::Seed => "等待灵感",
            GenesisPhase::Probe { .. } => "信息收集中",
            GenesisPhase::Plan => "编译创作方案",
            GenesisPhase::Build => "生成文档中",
            GenesisPhase::Present => "展示结果",
        }));

        if let Some(dt) = &self.doc_type {
            ctx.push_str(&format!("文档类型: {:?}\n", dt));
        }

        let filled = self.slots.iter().filter(|s| s.answer.is_some()).count();
        let total = self.slots.len();
        if total > 0 {
            ctx.push_str(&format!("进度: {}/{} 个问题已回答\n", filled, total));
        }

        for slot in &self.slots {
            if let Some(ans) = &slot.answer {
                ctx.push_str(&format!("- {}: {}\n", slot.key, ans));
            }
        }

        if let Some(plan) = &self.plan {
            ctx.push_str(&format!("\n创作方案:\n文件: {}\n", plan.filename));
            if let Some(style) = &plan.style {
                ctx.push_str(&format!("风格: {}\n", style));
            }
            for (i, sec) in plan.structure.iter().enumerate() {
                ctx.push_str(&format!("  {}. {} — {}\n", i + 1, sec.title, sec.content_hint));
            }
        }

        ctx
    }
}

// ═══════════════════════════════════════════
// Flow Engine — Content Analysis + Format Matching
// ═══════════════════════════════════════════

/// Flow mode analysis result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowAnalysis {
    pub input_type: InputType,
    pub key_points: Vec<String>,
    pub recommended_format: DocType,
    pub confidence: f32,
    pub structure: Vec<FlowSection>,
    pub expansion_notes: Vec<ExpansionNote>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InputType {
    BulletPoints,
    ScatteredPhrases,
    ParagraphDraft,
    DataListing,
    Mixed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowSection {
    pub title: String,
    pub source_fragments: Vec<usize>,
    pub expansion_strategy: ExpansionStrategy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ExpansionStrategy {
    PreserveVerbatim,
    AddTransitions,
    ExpandWithDetails,
    StructureAsTable,
    SummarizeAsTitle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpansionNote {
    pub fragment_idx: usize,
    pub original: String,
    pub action: ExpansionStrategy,
    pub reason: String,
}

/// Analyze user's scattered input and produce a structured analysis.
pub fn analyze_flow_input(raw_input: &str) -> FlowAnalysis {
    let lines = split_into_fragments(raw_input);
    let input_type = classify_input(&lines);
    let key_points = extract_key_points(&lines);
    let (recommended_format, confidence) = match_format(&lines, &input_type);
    let structure = build_structure(&key_points, &lines, recommended_format);
    let expansion_notes = plan_expansion(&lines, &structure);

    FlowAnalysis {
        input_type,
        key_points,
        recommended_format,
        confidence,
        structure,
        expansion_notes,
    }
}

/// Build a context string from FlowAnalysis for LLM.
pub fn flow_analysis_context(analysis: &FlowAnalysis) -> String {
    let mut ctx = String::new();
    ctx.push_str("【心流模式 - 分析结果】\n");
    ctx.push_str(&format!(
        "输入类型: {:?}\n推荐格式: {:?} (置信度: {:.0}%)\n",
        analysis.input_type, analysis.recommended_format, analysis.confidence * 100.0
    ));

    ctx.push_str("\n核心要点:\n");
    for (i, point) in analysis.key_points.iter().enumerate() {
        ctx.push_str(&format!("  {}. {}\n", i + 1, point));
    }

    ctx.push_str("\n建议结构:\n");
    for (i, sec) in analysis.structure.iter().enumerate() {
        ctx.push_str(&format!(
            "  {}. {} [{:?}]\n",
            i + 1, sec.title, sec.expansion_strategy
        ));
    }

    ctx.push_str("\n扩写计划:\n");
    for note in &analysis.expansion_notes {
        ctx.push_str(&format!(
            "  - 「{}」 → {:?} ({})\n",
            truncate_chars(&note.original, 30),
            note.action,
            note.reason
        ));
    }

    ctx
}

// ═══════════════════════════════════════════
// Mode System Prompt (supplements, not replaces the logic)
// ═══════════════════════════════════════════

pub const GENESIS_SYSTEM_PROMPT: &str = r#"你现在处于【创世模式】。

系统已自动分析用户灵感并生成了问题列表。你的职责：
1. 在 Probe 阶段：用 ask_user 逐个提问（系统会告诉你当前问哪个）
2. 在 Plan 阶段：用 think 整理创作方案（系统已编译了初步方案，你需要细化）
3. 在 Build 阶段：用 officecli batch 一步生成文档
4. 在 Present 阶段：向用户具体汇报（文件名、页数、每页/章节内容）

关键约束：
- 每次 ask_user 只问 1 个问题
- 用户说"跳过"→ 用默认值；"直接生成"→ 跳到 Plan
- 汇报禁止空话，必须列出具体文件名、路径、每个部分的内容
"#;

pub const FLOW_SYSTEM_PROMPT: &str = r#"你现在处于【心流模式】。

系统已自动分析用户输入，提取了要点、匹配了格式、规划了扩写策略。你的职责：
1. 用 think 确认系统分析结果是否合理（要点是否完整、格式是否最佳）
2. 如果分析置信度 < 70%，用 ask_user 确认格式选择
3. 用 officecli batch 一步生成完整文档
4. 汇报时逐条说明：哪些是用户原文保留、哪些是 AI 扩写、为什么这样组织

关键约束：
- 扩写不改变用户原意
- 补充的过渡/细节要标注为 [AI 补充]
- 不过度扩写：宁可精炼也不注水
"#;

/// Get system prompt fragment for the mode.
pub fn mode_system_context(mode: &CreativeMode) -> Option<&'static str> {
    match mode {
        CreativeMode::Normal => None,
        CreativeMode::Genesis(_) => Some(GENESIS_SYSTEM_PROMPT),
        CreativeMode::Flow => Some(FLOW_SYSTEM_PROMPT),
    }
}

#[allow(dead_code)]
pub fn mode_display_name(mode: &CreativeMode) -> &'static str {
    match mode {
        CreativeMode::Normal => "普通模式",
        CreativeMode::Genesis(_) => "创世模式",
        CreativeMode::Flow => "心流模式",
    }
}

// ═══════════════════════════════════════════
// Internal: Genesis slot generation
// ═══════════════════════════════════════════

pub fn infer_doc_type_rules(spark: &str) -> DocType {
    let lower = spark.to_lowercase();
    let ppt_signals = ["ppt", "演示", "幻灯片", "slides", "展示", "汇报", "presentation"];
    let excel_signals = ["excel", "表格", "数据", "预算", "统计", "费用", "xlsx", "sheet"];
    let word_signals = ["word", "文档", "报告", "方案", "总结", "docx", "论文", "文章"];

    let ppt_score: usize = ppt_signals.iter().filter(|s| lower.contains(*s)).count();
    let excel_score: usize = excel_signals.iter().filter(|s| lower.contains(*s)).count();
    let word_score: usize = word_signals.iter().filter(|s| lower.contains(*s)).count();

    if ppt_score >= excel_score && ppt_score >= word_score { DocType::Pptx }
    else if excel_score >= word_score { DocType::Xlsx }
    else { DocType::Docx }
}

pub fn generate_slots_rules(doc_type: DocType, spark: &str) -> Vec<Slot> {
    match doc_type {
        DocType::Pptx => vec![
            Slot {
                key: "主题与受众".into(),
                question: format!("你提到了「{}」，这个演示的核心主题是什么？给谁看的？",
                    truncate_chars(spark, 20)),
                options: vec!["团队内部汇报".into(), "客户提案".into(), "培训/教学".into(), "个人展示".into()],
                answer: None,
                is_required: true,
            },
            Slot {
                key: "规模与风格".into(),
                question: "大概需要几页？想要什么视觉风格？".into(),
                options: vec!["5-8页·简约商务".into(), "10-15页·科技感".into(), "8-12页·创意活泼".into(), "15+页·正式报告".into()],
                answer: None,
                is_required: true,
            },
            Slot {
                key: "核心观点".into(),
                question: "核心观点有哪些？（列举 3-5 个关键点即可，不需要完整句子）".into(),
                options: vec!["我说几个关键词".into(), "帮我想".into()],
                answer: None,
                is_required: true,
            },
            Slot {
                key: "数据与素材".into(),
                question: "有没有必须包含的数据、图表或案例？".into(),
                options: vec!["有数据要展示".into(), "纯文字即可".into(), "需要图表但数据我后面补".into()],
                answer: None,
                is_required: false,
            },
            Slot {
                key: "首尾设计".into(),
                question: "开头和结尾想要什么效果？".into(),
                options: vec!["开头有冲击力的标题页+结尾 Thank You".into(), "开头目录+结尾总结".into(), "默认就好".into()],
                answer: None,
                is_required: false,
            },
        ],
        DocType::Docx => vec![
            Slot {
                key: "文档目的".into(),
                question: format!("你提到了「{}」，这篇文档的目的是什么？",
                    truncate_chars(spark, 20)),
                options: vec!["工作报告".into(), "技术方案".into(), "会议纪要".into(), "研究文章".into()],
                answer: None,
                is_required: true,
            },
            Slot {
                key: "读者与正式度".into(),
                question: "主要读者是谁？需要多正式？".into(),
                options: vec!["上级/领导·正式".into(), "同事·半正式".into(), "客户·商务".into(), "个人·随意".into()],
                answer: None,
                is_required: true,
            },
            Slot {
                key: "章节结构".into(),
                question: "核心章节有哪些？（列举即可）".into(),
                options: vec!["背景+现状+方案+计划".into(), "摘要+正文+结论".into(), "帮我规划".into()],
                answer: None,
                is_required: true,
            },
            Slot {
                key: "重点内容".into(),
                question: "有没有关键数据或结论需要特别突出？".into(),
                options: vec!["有关键数据".into(), "有核心结论".into(), "暂时没有".into()],
                answer: None,
                is_required: false,
            },
        ],
        DocType::Xlsx => vec![
            Slot {
                key: "表格用途".into(),
                question: format!("你提到了「{}」，这个表格要分析/记录什么？",
                    truncate_chars(spark, 20)),
                options: vec!["数据分析".into(), "项目跟踪".into(), "预算管理".into(), "数据记录".into()],
                answer: None,
                is_required: true,
            },
            Slot {
                key: "列/字段".into(),
                question: "需要哪些列/字段？".into(),
                options: vec!["帮我设计".into(), "我来列举".into()],
                answer: None,
                is_required: true,
            },
            Slot {
                key: "计算需求".into(),
                question: "有没有计算规则或公式需求？（求和、占比、同比等）".into(),
                options: vec!["需要汇总统计".into(), "需要占比/百分比".into(), "纯数据记录".into()],
                answer: None,
                is_required: false,
            },
        ],
    }
}

fn compile_creation_plan(doc_type: DocType, collected: &[(&str, &str)]) -> CreationPlan {
    let ext = match doc_type {
        DocType::Pptx => "pptx",
        DocType::Docx => "docx",
        DocType::Xlsx => "xlsx",
    };

    let topic = collected.iter()
        .find(|(k, _)| k.contains("主题") || k.contains("目的") || k.contains("用途"))
        .map(|(_, v)| *v)
        .unwrap_or("untitled");

    let filename = format!("{}.{}", sanitize_filename(topic), ext);

    let style = collected.iter()
        .find(|(k, _)| k.contains("风格") || k.contains("规模"))
        .and_then(|(_, v)| {
            let v_lower = v.to_lowercase();
            if v_lower.contains("商务") { Some("dark--premium-navy".to_string()) }
            else if v_lower.contains("科技") { Some("dark--neon-tech".to_string()) }
            else if v_lower.contains("创意") { Some("light--playful".to_string()) }
            else if v_lower.contains("简约") { Some("light--minimal".to_string()) }
            else { None }
        });

    let structure: Vec<PlanSection> = collected.iter().map(|(key, val)| {
        PlanSection {
            title: key.to_string(),
            content_hint: val.to_string(),
            slot_sources: vec![key.to_string()],
        }
    }).collect();

    let batch_hint = format!(
        "使用 officecli create {} 创建后，用 batch 命令填充以下 {} 个部分的内容",
        filename, structure.len()
    );

    CreationPlan {
        doc_type,
        filename,
        style,
        structure,
        batch_commands_hint: batch_hint,
    }
}

// ═══════════════════════════════════════════
// Internal: Flow analysis engine
// ═══════════════════════════════════════════

fn split_into_fragments(input: &str) -> Vec<String> {
    input
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(|l| {
            // Strip bullet markers
            let l = l.trim_start_matches(|c: char| c == '-' || c == '•' || c == '*' || c == '·');
            let l = l.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '、');
            l.trim().to_string()
        })
        .filter(|l| !l.is_empty())
        .collect()
}

fn classify_input(fragments: &[String]) -> InputType {
    if fragments.is_empty() {
        return InputType::ScatteredPhrases;
    }

    let avg_len: f32 = fragments.iter().map(|f| f.len() as f32).sum::<f32>() / fragments.len() as f32;
    let has_numbers = fragments.iter().any(|f| f.chars().any(|c| c.is_ascii_digit()));

    if avg_len > 80.0 {
        InputType::ParagraphDraft
    } else if has_numbers && fragments.len() > 2 {
        InputType::DataListing
    } else if fragments.len() > 3 && avg_len < 30.0 {
        InputType::BulletPoints
    } else {
        InputType::ScatteredPhrases
    }
}

fn extract_key_points(fragments: &[String]) -> Vec<String> {
    // Deduplicate and keep unique fragments as key points.
    let mut seen = std::collections::HashSet::new();
    fragments
        .iter()
        .filter(|f| {
            let key = f.to_lowercase();
            if seen.contains(&key) { false } else { seen.insert(key); true }
        })
        .take(10)
        .cloned()
        .collect()
}

fn match_format(fragments: &[String], input_type: &InputType) -> (DocType, f32) {
    let all_text = fragments.join(" ").to_lowercase();

    let ppt_signals = ["展示", "汇报", "给", "看", "slides", "presentation", "演示"];
    let excel_signals = ["预算", "费用", "统计", "百分比", "同比", "数据", "表格"];
    let word_signals = ["报告", "总结", "方案", "记录", "备忘", "笔记", "文章"];

    let ppt_score: f32 = ppt_signals.iter().filter(|s| all_text.contains(*s)).count() as f32;
    let excel_score: f32 = excel_signals.iter().filter(|s| all_text.contains(*s)).count() as f32;
    let word_score: f32 = word_signals.iter().filter(|s| all_text.contains(*s)).count() as f32;

    // Input type also influences the decision
    let (ppt_boost, excel_boost, word_boost) = match input_type {
        InputType::BulletPoints => (1.0, 0.0, 0.5),
        InputType::DataListing => (0.0, 2.0, 0.0),
        InputType::ParagraphDraft => (0.0, 0.0, 1.5),
        InputType::ScatteredPhrases => (0.5, 0.0, 0.5),
        InputType::Mixed => (0.3, 0.3, 0.3),
    };

    let ppt_total = ppt_score + ppt_boost;
    let excel_total = excel_score + excel_boost;
    let word_total = word_score + word_boost;
    let max_score = ppt_total.max(excel_total).max(word_total);
    let total = ppt_total + excel_total + word_total;

    let confidence = if total > 0.0 { max_score / total } else { 0.33 };

    let format = if ppt_total >= excel_total && ppt_total >= word_total {
        DocType::Pptx
    } else if excel_total >= word_total {
        DocType::Xlsx
    } else {
        DocType::Docx
    };

    (format, confidence.min(0.95))
}

fn build_structure(key_points: &[String], _fragments: &[String], doc_type: DocType) -> Vec<FlowSection> {
    match doc_type {
        DocType::Pptx => {
            let mut sections = vec![FlowSection {
                title: "封面".into(),
                source_fragments: vec![],
                expansion_strategy: ExpansionStrategy::SummarizeAsTitle,
            }];
            for (i, _point) in key_points.iter().enumerate() {
                sections.push(FlowSection {
                    title: format!("第 {} 页", i + 2),
                    source_fragments: vec![i],
                    expansion_strategy: if key_points[i].len() > 50 {
                        ExpansionStrategy::PreserveVerbatim
                    } else {
                        ExpansionStrategy::ExpandWithDetails
                    },
                });
            }
            sections.push(FlowSection {
                title: "总结".into(),
                source_fragments: (0..key_points.len()).collect(),
                expansion_strategy: ExpansionStrategy::SummarizeAsTitle,
            });
            sections
        }
        DocType::Docx => {
            let mut sections = Vec::new();
            let chunk_size = (key_points.len() / 3).max(1);
            let chunks: Vec<&[String]> = key_points.chunks(chunk_size).collect();
            let titles = ["引言", "正文", "结论"];
            for (i, chunk) in chunks.iter().enumerate().take(3) {
                sections.push(FlowSection {
                    title: titles.get(i).unwrap_or(&"补充").to_string(),
                    source_fragments: (i * chunk_size..i * chunk_size + chunk.len()).collect(),
                    expansion_strategy: ExpansionStrategy::AddTransitions,
                });
            }
            sections
        }
        DocType::Xlsx => {
            vec![FlowSection {
                title: "数据表".into(),
                source_fragments: (0..key_points.len()).collect(),
                expansion_strategy: ExpansionStrategy::StructureAsTable,
            }]
        }
    }
}

fn plan_expansion(fragments: &[String], structure: &[FlowSection]) -> Vec<ExpansionNote> {
    let mut notes = Vec::new();
    for section in structure {
        for &idx in &section.source_fragments {
            if let Some(frag) = fragments.get(idx) {
                let (action, reason) = if frag.len() > 80 {
                    (ExpansionStrategy::PreserveVerbatim, "原文足够详细，保留原样")
                } else if frag.len() > 30 {
                    (ExpansionStrategy::AddTransitions, "补充过渡语句衔接上下文")
                } else {
                    (ExpansionStrategy::ExpandWithDetails, "内容较简短，需要展开细节")
                };
                notes.push(ExpansionNote {
                    fragment_idx: idx,
                    original: frag.clone(),
                    action,
                    reason: reason.into(),
                });
            }
        }
    }
    notes
}

fn sanitize_filename(s: &str) -> String {
    let clean: String = s
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c > '\u{4E00}')
        .take(20)
        .collect();
    if clean.is_empty() { "untitled".into() } else { clean }
}
