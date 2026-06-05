use anyhow::{Context, Result};
use std::process::{Command, Stdio};
use tracing::{debug, info, warn};
use vibe_protocol::officecli::summarize_argv;

/// Manages OfficeCLI subprocess execution
pub struct CLIPool {
    binary_path: String,
}

impl CLIPool {
    pub fn new(binary_path: String) -> Self {
        Self { binary_path }
    }

    /// Execute an OfficeCLI command (cold start - new process each time)
    pub async fn execute(&self, args: Vec<String>) -> Result<String> {
        let binary = self.binary_path.clone();
        let args_clone = args.clone();
        let binary_for_err = binary.clone();

        let summary = summarize_argv(&args);
        info!(binary = %binary, summary = %summary, args = ?args, "[officecli] run");
        let output = tokio::task::spawn_blocking(move || {
            Command::new(&binary)
                .args(&args_clone)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .env("OFFICECLI_BATCH_ALLOW_STDIN_REDIRECT", "1")
                .output()
        })
        .await?
        .with_context(|| {
            format!(
                "Failed to execute officecli at '{}' with args: {:?}",
                binary_for_err, args
            )
        })?;

        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            debug!(summary = %summary, output_len = stdout.len(), "[officecli] ok");
            Ok(stdout)
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            warn!(summary = %summary, stderr = %stderr, "[officecli] failed");
            // Return stdout even on failure (some commands write output + non-zero exit)
            if !stdout.is_empty() {
                anyhow::bail!("OfficeCLI error: {}\nOutput: {}", stderr, stdout);
            }
            anyhow::bail!("OfficeCLI error: {}", stderr);
        }
    }

    /// Execute a sequence of commands (e.g., open + set)
    pub async fn execute_sequence(&self, commands: Vec<Vec<String>>) -> Result<String> {
        let mut last_output = String::new();
        for cmd in commands {
            last_output = self.execute(cmd).await?;
        }
        Ok(last_output)
    }
}
