use std::collections::HashMap;
use std::time::SystemTime;
use vibe_protocol::domain::ElementInfo;

/// Aggregate root: manages preview rendering state for a document
pub struct PreviewSession {
    pub file: String,
    pub pages: Vec<RenderedPage>,
    pub current_page: usize,
}

pub struct RenderedPage {
    pub page_num: usize,
    pub html: String,
    pub elements: Vec<ElementInfo>,
    pub rendered_at: std::time::Instant,
    pub source_mtime: SystemTime,
}

impl PreviewSession {
    pub fn new(file: String) -> Self {
        Self {
            file,
            pages: Vec::new(),
            current_page: 1,
        }
    }

    pub fn get_page(&self, page: usize) -> Option<&RenderedPage> {
        self.pages.iter().find(|p| p.page_num == page)
    }

    pub fn set_page(&mut self, page: RenderedPage) {
        if let Some(existing) = self.pages.iter_mut().find(|p| p.page_num == page.page_num) {
            *existing = page;
        } else {
            self.pages.push(page);
        }
    }

    /// Compute the CLI commands needed to apply a text edit
    pub fn compute_edit_commands(
        &self,
        element_path: &str,
        new_value: &str,
    ) -> Vec<Vec<String>> {
        vec![vec![
            "set".into(),
            self.file.clone(),
            element_path.into(),
            "--prop".into(),
            format!("text={}", new_value),
        ]]
    }

    /// Compute the CLI commands needed to apply format changes
    pub fn compute_format_commands(
        &self,
        element_path: &str,
        properties: &HashMap<String, String>,
    ) -> Vec<Vec<String>> {
        let mut args = vec![
            "set".into(),
            self.file.clone(),
            element_path.into(),
        ];
        for (key, value) in properties {
            args.push("--prop".into());
            args.push(format!("{}={}", key, value));
        }
        vec![args]
    }
}
