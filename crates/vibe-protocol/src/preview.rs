use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// === Method names ===

pub const METHOD_RENDER: &str = "preview.render";
pub const METHOD_SELECT: &str = "preview.select_element";
pub const METHOD_EDIT: &str = "preview.compute_edit";
pub const METHOD_FORMAT: &str = "preview.compute_format";

// Preview -> Gateway notifications
pub const NOTIFY_RENDERED: &str = "preview.notify.rendered";

// === Request params ===

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderParams {
    pub file: String,
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_width")]
    pub width: u32,
}

fn default_page() -> usize {
    1
}

fn default_width() -> u32 {
    1200
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectParams {
    pub file: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditParams {
    pub file: String,
    pub path: String,
    pub new_value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormatParams {
    pub file: String,
    pub path: String,
    pub properties: HashMap<String, String>,
}
