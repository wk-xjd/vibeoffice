use anyhow::{Context, Result};
use std::path::Path;

/// File system operations
pub struct FileOps;

impl FileOps {
    pub async fn read_file(path: &str, max_lines: usize) -> Result<String> {
        let path = path.to_string();
        tokio::task::spawn_blocking(move || {
            let content = std::fs::read_to_string(&path)
                .with_context(|| format!("Failed to read file: {}", path))?;

            if max_lines > 0 {
                let lines: Vec<&str> = content.lines().take(max_lines).collect();
                Ok(lines.join("\n"))
            } else {
                Ok(content)
            }
        })
        .await?
    }

    pub async fn write_file(path: &str, content: &str) -> Result<()> {
        let path = path.to_string();
        let content = content.to_string();
        tokio::task::spawn_blocking(move || {
            if let Some(parent) = Path::new(&path).parent() {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("Failed to create parent dir for: {}", path))?;
            }
            std::fs::write(&path, &content)
                .with_context(|| format!("Failed to write file: {}", path))?;
            Ok(())
        })
        .await?
    }

    pub async fn edit_file(path: &str, old_string: &str, new_string: &str) -> Result<String> {
        let path = path.to_string();
        let old = old_string.to_string();
        let new = new_string.to_string();

        tokio::task::spawn_blocking(move || {
            let content = std::fs::read_to_string(&path)
                .with_context(|| format!("Failed to read file for edit: {}", path))?;

            if !content.contains(&old) {
                anyhow::bail!("old_string not found in file: {}", path);
            }

            let count = content.matches(&old).count();
            if count > 1 {
                anyhow::bail!(
                    "old_string found {} times in file (must be unique): {}",
                    count,
                    path
                );
            }

            let new_content = content.replacen(&old, &new, 1);
            std::fs::write(&path, &new_content)
                .with_context(|| format!("Failed to write edited file: {}", path))?;

            Ok(format!("Edited {} (replaced 1 occurrence)", path))
        })
        .await?
    }
}
