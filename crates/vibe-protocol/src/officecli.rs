//! Human-readable summaries for officecli invocations.

use serde_json::Value;

fn action_label(action: &str) -> &str {
    match action {
        "create" => "创建",
        "add" => "添加",
        "set" => "修改",
        "remove" => "删除",
        "batch" => "批量操作",
        "edit" => "编辑",
        "read" => "读取",
        "view" => "查看",
        "info" => "查看信息",
        "open" => "打开",
        "close" => "关闭",
        "refresh" => "刷新",
        "validate" => "验证",
        "get" => "获取元素",
        "query" => "查询",
        "move" => "移动",
        "swap" => "交换",
        "import" => "导入",
        "dump" => "导出",
        "load_skill" => "加载技能",
        other => other,
    }
}

pub fn basename(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn target_file(args: &[String]) -> Option<String> {
    args.get(1)
        .filter(|s| !s.starts_with('-'))
        .map(|s| basename(s))
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(max).collect::<String>())
    }
}

/// Summarize officecli argv, e.g. `["create", "a.pptx"]` → "创建 a.pptx".
pub fn summarize_argv(args: &[String]) -> String {
    if args.is_empty() {
        return "officecli".to_string();
    }

    let action = args[0].as_str();
    let label = action_label(action);
    let file = target_file(args);

    match action {
        "batch" => {
            let steps = args.get(2).and_then(|s| {
                serde_json::from_str::<Vec<Value>>(s)
                    .ok()
                    .map(|v| v.len())
            });
            match (file, steps) {
                (Some(f), Some(n)) => format!("{} {} ({} 步)", label, f, n),
                (Some(f), None) => format!("{} {}", label, f),
                (None, Some(n)) => format!("{} ({} 步)", label, n),
                (None, None) => label.to_string(),
            }
        }
        "create" | "view" | "info" | "validate" | "open" | "close" | "refresh" => {
            if let Some(f) = file {
                format!("{} {}", label, f)
            } else {
                label.to_string()
            }
        }
        "add" | "set" | "remove" | "get" | "query" | "move" | "swap" | "edit" => {
            let path = args.get(2).map(|s| truncate_chars(s, 40)).unwrap_or_default();
            match file {
                Some(f) if path.is_empty() => format!("{} {}", label, f),
                Some(f) => format!("{} {} → {}", label, f, path),
                None => label.to_string(),
            }
        }
        _ => match file {
            Some(f) => format!("{} {}", label, f),
            None => format!("{} {:?}", label, args),
        },
    }
}

/// Summarize pdf tool args: `{ action, file, params }`.
pub fn summarize_pdf_args(value: &Value) -> String {
    let action = value.get("action").and_then(|v| v.as_str()).unwrap_or("操作");
    let label = match action {
        "info" => "查看 PDF 信息",
        "extract_text" => "提取 PDF 文本",
        "edit_text" => "编辑 PDF 文本",
        "reorder" => "重排 PDF 页面",
        "delete_pages" => "删除 PDF 页面",
        "merge" => "合并 PDF",
        "split" => "拆分 PDF",
        "add_watermark" => "添加 PDF 水印",
        other => other,
    };
    let file = value
        .get("file")
        .and_then(|v| v.as_str())
        .map(basename)
        .unwrap_or_default();
    if file.is_empty() {
        label.to_string()
    } else {
        format!("{label} {file}")
    }
}

/// Extract target document path from tool-call JSON args (full path, not basename).
pub fn extract_file_from_args(value: &Value) -> Option<String> {
    if let Some(arr) = value.get("args").and_then(|v| v.as_array()) {
        let argv: Vec<String> = arr
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        if let Some(path) = argv.get(1).filter(|s| !s.starts_with('-')) {
            return Some(path.clone());
        }
    }
    value
        .get("file")
        .or_else(|| value.get("path"))
        .and_then(|v| v.as_str())
        .map(String::from)
}

/// Summarize tool-call JSON args (`{args:[...]}` or legacy `{action,file}`).
pub fn summarize_tool_args(value: &Value) -> String {
    if let Some(arr) = value.get("args").and_then(|v| v.as_array()) {
        let argv: Vec<String> = arr
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        return summarize_argv(&argv);
    }

    let action = value
        .get("action")
        .and_then(|v| v.as_str())
        .unwrap_or("操作");
    let label = action_label(action);
    let file = value
        .get("file")
        .or_else(|| value.get("path"))
        .and_then(|v| v.as_str())
        .map(basename);
    match file {
        Some(f) => format!("{} {}", label, f),
        None => label.to_string(),
    }
}

/// One-line result summary for logs / UI.
pub fn summarize_output(output: &str, max_chars: usize) -> String {
    let text = if let Ok(v) = serde_json::from_str::<Value>(output) {
        v.get("output")
            .and_then(|o| o.as_str())
            .unwrap_or(output)
            .to_string()
    } else {
        output.to_string()
    };

    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();

    if line.is_empty() {
        "完成".to_string()
    } else {
        truncate_chars(line, max_chars)
    }
}
