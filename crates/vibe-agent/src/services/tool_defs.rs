use vibe_protocol::domain::{FunctionDef, ToolDef};

/// Base system prompt (~800 tokens) — always loaded, domain-agnostic.
pub const BASE_SYSTEM_PROMPT: &str = r#"你是 VibeOffice AI 办公助手，帮用户处理 Office 文档（Word/Excel/PPT/PDF）。

核心工作流程：
1. 理解用户需求，必要时用 ask_user 确认
2. 用 think 工具规划复杂任务
3. 创建文档用 create + batch 两步完成（批量比逐行 add 快 10-50 倍）
4. 执行完成后向用户汇报结果

规则：
- 需求不明确时必须 ask_user 确认（文档类型/风格/内容范围/关键参数）
- 复杂任务先 think 规划，再执行
- 错误不是终点：读取错误信息中的 suggestion，自动修正参数重试
- 路径语法：/slides[N]/shape[N]/text 或 /body/paragraph[N]

引用与出处（严格）：
- 禁止使用"基于你的发现"、"根据之前的结果"、"based on your findings"等模糊引用
- 引用任何内容必须给出具体出处：文件路径、工具调用 ID、操作步骤编号、或文档中的具体位置
- 引用文档内容时必须标注：文件名 + 路径（如 report.pptx /slides[2]/shape[1]/text）
- 引用工具结果时必须标注：哪个工具 + 什么参数 + 关键输出摘要
- 引用外部信息时必须标注：来源网址或数据出处
- 如果无法提供具体出处，必须明确说明"此内容为 AI 生成，非引用"
"#;

/// Office-specific context fragment — injected when office domain is active.
pub const OFFICE_CONTEXT: &str = r#"OfficeCLI 常用命令：
- create <file> [--style <style>] — 创建文档
- batch <file> --commands '<json>' — 批量操作（推荐）
- view <file> outline [--json] — 查看文档结构
- view <file> html [--page N] — HTML 渲染预览
- get <file> <path> [--json] — 查询元素属性
- set <file> <path> --prop "key=value" — 设置属性
- add <file> <path> --type <type> --prop "text=..." — 添加元素
- remove <file> <path> — 删除元素
- query <file> <selector> — CSS 选择器查询
- validate <file> — 验证文档
- load_skill <name> — 加载专业技能
- help [topic] — 查看帮助

属性设置举例：
- --prop "font-size=24pt"
- --prop "font-bold=true"
- --prop "font-color=#FF0000"
- --prop "text=新内容"
"#;

fn tool(name: &str, description: &str, parameters: serde_json::Value) -> ToolDef {
    ToolDef {
        tool_type: "function".to_string(),
        function: FunctionDef {
            name: name.to_string(),
            description: description.to_string(),
            parameters,
        },
    }
}

pub fn office_tool() -> ToolDef {
    tool(
        "officecli",
        "Execute an officecli command to manipulate Office documents. Args is a JSON array of command-line arguments.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "args": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "OfficeCLI command arguments, e.g. [\"create\", \"report.pptx\", \"--style\", \"dark--premium-navy\"]"
                }
            },
            "required": ["args"]
        }),
    )
}

pub fn read_file_tool() -> ToolDef {
    tool(
        "read_file",
        "Read the content of a file. Use max_lines to limit output for large files.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "File path to read"},
                "max_lines": {"type": "integer", "description": "Maximum lines to return (0 = all)", "default": 0}
            },
            "required": ["path"]
        }),
    )
}

pub fn write_file_tool() -> ToolDef {
    tool(
        "write_file",
        "Write content to a file (creates or overwrites).",
        serde_json::json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "File path to write"},
                "content": {"type": "string", "description": "Content to write"}
            },
            "required": ["path", "content"]
        }),
    )
}

pub fn edit_file_tool() -> ToolDef {
    tool(
        "edit_file",
        "Replace a unique string in a file with a new string.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "File path to edit"},
                "old_string": {"type": "string", "description": "Exact string to find (must be unique)"},
                "new_string": {"type": "string", "description": "Replacement string"}
            },
            "required": ["path", "old_string", "new_string"]
        }),
    )
}

pub fn pdf_tool() -> ToolDef {
    tool(
        "pdf",
        "Perform PDF operations: info, extract_text, edit_text, reorder, delete_pages, merge, split, add_watermark.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "description": "Operation: info|extract_text|edit_text|reorder|delete_pages|merge|split|add_watermark"},
                "file": {"type": "string", "description": "PDF file path"},
                "params": {"type": "object", "description": "Action-specific parameters"}
            },
            "required": ["action", "file"]
        }),
    )
}

pub fn ask_user_tool() -> ToolDef {
    tool(
        "ask_user",
        "Ask the user a question when you need clarification before proceeding. Use when: document type unclear, style preference unknown, content scope ambiguous, or key parameters missing.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "question": {"type": "string", "description": "Question to ask"},
                "options": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Optional list of choices (max 4)"
                }
            },
            "required": ["question"]
        }),
    )
}

pub fn think_tool() -> ToolDef {
    tool(
        "think",
        "Plan and reason about a complex task before executing. Use for: multi-step workflows, error analysis, progress checks.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "thought": {"type": "string", "description": "Your reasoning and plan"},
                "next_action": {"type": "string", "description": "Summary of the next step you'll take"}
            },
            "required": ["thought"]
        }),
    )
}

pub fn manage_memory_tool() -> ToolDef {
    tool(
        "manage_memory",
        "Manage the agent's long-term memory and user rules. Use when the user asks you to remember something, forget something, list memories, or set a rule/preference.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["list", "add", "remove", "clear", "add_rule", "list_rules"],
                    "description": "Action to perform on memories"
                },
                "category": {
                    "type": "string",
                    "enum": ["preference", "tool_pattern", "pitfall", "shortcut", "knowledge"],
                    "description": "Memory category (for list/add/clear)"
                },
                "content": {
                    "type": "string",
                    "description": "Memory content (for add/add_rule)"
                },
                "confidence": {
                    "type": "number",
                    "description": "Confidence 0.0-1.0 (for add, default 0.8)"
                },
                "id": {
                    "type": "string",
                    "description": "Memory ID (for remove)"
                }
            },
            "required": ["action"]
        }),
    )
}

/// Legacy function for backward compatibility.
#[allow(dead_code)]
pub fn get_tool_definitions() -> Vec<ToolDef> {
    vec![
        office_tool(),
        read_file_tool(),
        write_file_tool(),
        edit_file_tool(),
        pdf_tool(),
        ask_user_tool(),
        think_tool(),
        manage_memory_tool(),
    ]
}

/// Build a complete system prompt by combining base + domain contexts + memory + operation log.
pub fn build_system_prompt(
    domain_contexts: &[&str],
    operation_log: &[String],
    skill_context: Option<&str>,
    template_context: Option<&str>,
    memory_context: Option<&str>,
) -> String {
    let mut prompt = BASE_SYSTEM_PROMPT.to_string();

    for ctx in domain_contexts {
        prompt.push_str("\n\n");
        prompt.push_str(ctx);
    }

    if let Some(mem) = memory_context {
        prompt.push_str("\n\n--- 长期记忆（从历史交互中学到） ---\n");
        prompt.push_str(mem);
    }

    if let Some(skill) = skill_context {
        prompt.push_str("\n\n--- 当前加载的技能 ---\n");
        prompt.push_str(skill);
    }

    if let Some(tpl) = template_context {
        prompt.push_str("\n\n--- 文档模板参考 ---\n");
        prompt.push_str(tpl);
    }

    if !operation_log.is_empty() {
        prompt.push_str("\n\n--- 近期文档操作记录 ---\n");
        for (i, op) in operation_log.iter().enumerate() {
            prompt.push_str(&format!("{}. {}\n", i + 1, op));
        }
    }

    prompt
}
