use anyhow::{Context, Result};
use std::process::{Command, Stdio};
use tracing::debug;

/// Calls OfficeCLI `view html` to render a document page
pub struct OfficeCLIRenderer {
    binary_path: String,
}

impl OfficeCLIRenderer {
    pub fn new(binary_path: String) -> Self {
        Self { binary_path }
    }

    /// Render a document to HTML using OfficeCLI
    pub async fn render(&self, file: &str, page: usize) -> Result<String> {
        let binary = self.binary_path.clone();
        let file = file.to_string();

        tokio::task::spawn_blocking(move || {
            let output = Command::new(&binary)
                .args(["view", &file, "html", "--page", &page.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .with_context(|| format!("Failed to run officecli view html for: {}", file))?;

            if output.status.success() {
                let html = String::from_utf8_lossy(&output.stdout).into_owned();
                debug!(file = %file, page = page, html_len = html.len(), "Rendered page");
                Ok(html)
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                anyhow::bail!("officecli view html failed: {}", stderr)
            }
        })
        .await?
    }

    /// Get total page count for a document via OfficeCLI
    pub async fn get_total_pages(&self, file: &str) -> Result<usize> {
        let binary = self.binary_path.clone();
        let file = file.to_string();

        tokio::task::spawn_blocking(move || {
            let output = Command::new(&binary)
                .args(["view", &file, "outline", "--json"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .with_context(|| format!("Failed to get page count for: {}", file))?;

            if output.status.success() {
                let json_str = String::from_utf8_lossy(&output.stdout);
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&json_str) {
                    // OfficeCLI outline --json typically has a "pages" or "slides" count
                    if let Some(count) = json.get("total_pages").and_then(|v| v.as_u64())
                        .or_else(|| json.get("pages").and_then(|v| v.as_u64()))
                        .or_else(|| json.get("slide_count").and_then(|v| v.as_u64()))
                        .or_else(|| json.get("children").and_then(|v| v.as_array()).map(|a| a.len() as u64))
                    {
                        return Ok(count as usize);
                    }
                }
                Ok(1)
            } else {
                debug!(file = %file, "Could not detect total pages, defaulting to 1");
                Ok(1)
            }
        })
        .await?
    }
}
