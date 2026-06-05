use serde::{Deserialize, Serialize};

// === Method names ===

pub const METHOD_EXEC_OFFICE: &str = "executor.office";
pub const METHOD_FILE_READ: &str = "executor.file_read";
pub const METHOD_FILE_WRITE: &str = "executor.file_write";
pub const METHOD_FILE_EDIT: &str = "executor.file_edit";
pub const METHOD_PDF: &str = "executor.pdf";

// === Request params ===

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficeExecParams {
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub officecli_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileReadParams {
    pub path: String,
    #[serde(default = "default_max_lines")]
    pub max_lines: usize,
}

fn default_max_lines() -> usize {
    500
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileWriteParams {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEditParams {
    pub path: String,
    pub old_string: String,
    pub new_string: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfParams {
    pub action: String,
    pub file: String,
    #[serde(default)]
    pub params: serde_json::Value,
}
