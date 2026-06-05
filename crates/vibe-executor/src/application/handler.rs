use anyhow::Result;
use tracing::{debug, error, info};
use vibe_protocol::officecli::{summarize_argv, summarize_output};
use vibe_ipc::IpcTransport;
use vibe_protocol::executor::*;
use vibe_protocol::rpc::{RpcRequest, RpcResponse};

use crate::domain::document_session::DocumentSession;
use crate::infrastructure::cli_pool::CLIPool;
use crate::infrastructure::file_ops::FileOps;

/// Handles incoming JSON-RPC requests from the gateway
pub struct RequestHandler {
    session: DocumentSession,
    cli_pool: CLIPool,
}

impl RequestHandler {
    pub fn new(officecli_path: String) -> Self {
        Self {
            cli_pool: CLIPool::new(officecli_path.clone()),
            session: DocumentSession::new(officecli_path),
        }
    }

    pub async fn run(mut self, mut transport: IpcTransport) -> Result<()> {
        info!("Executor request handler started");

        loop {
            let req: RpcRequest = match transport.recv().await {
                Ok(r) => r,
                Err(e) => {
                    error!("Failed to receive request: {}", e);
                    break;
                }
            };

            debug!(method = %req.method, "Received request");

            if req.method == "lifecycle.shutdown" {
                info!("Shutdown requested");
                break;
            }

            let response = self.handle_request(&req).await;

            if let Some(id) = req.id {
                let rpc_resp = match response {
                    Ok(result) => RpcResponse::success(id, result),
                    Err(e) => RpcResponse::error(id, -32000, e.to_string()),
                };
                if let Err(e) = transport.send(&rpc_resp).await {
                    error!("Failed to send response: {}", e);
                    break;
                }
            }
        }

        Ok(())
    }

    async fn handle_request(&mut self, req: &RpcRequest) -> Result<serde_json::Value> {
        match req.method.as_str() {
            METHOD_EXEC_OFFICE => {
                let params: OfficeExecParams = serde_json::from_value(req.params.clone())?;
                self.handle_office(params).await
            }
            METHOD_FILE_READ => {
                let params: FileReadParams = serde_json::from_value(req.params.clone())?;
                self.handle_file_read(params).await
            }
            METHOD_FILE_WRITE => {
                let params: FileWriteParams = serde_json::from_value(req.params.clone())?;
                self.handle_file_write(params).await
            }
            METHOD_FILE_EDIT => {
                let params: FileEditParams = serde_json::from_value(req.params.clone())?;
                self.handle_file_edit(params).await
            }
            METHOD_PDF => {
                let params: PdfParams = serde_json::from_value(req.params.clone())?;
                self.handle_pdf(params).await
            }
            "lifecycle.ping" => Ok(serde_json::json!({"status": "ok"})),
            _ => anyhow::bail!("Unknown method: {}", req.method),
        }
    }

    async fn handle_office(&mut self, params: OfficeExecParams) -> Result<serde_json::Value> {
        let summary = summarize_argv(&params.args);
        info!(summary = %summary, args = ?params.args, "[officecli] execute");

        // Auto-manage resident file if the command targets a file
        let file = Self::extract_target_file(&params.args);
        if let Some(file) = &file {
            let prep_commands = self.session.ensure_resident(file);
            if !prep_commands.is_empty() {
                self.cli_pool.execute_sequence(prep_commands).await?;
            }
        }

        let output = self.cli_pool.execute(params.args).await?;
        let result_line = summarize_output(&output, 120);
        info!(summary = %summary, result = %result_line, "[officecli] success");
        Ok(serde_json::json!({
            "success": true,
            "output": output,
        }))
    }

    async fn handle_file_read(&self, params: FileReadParams) -> Result<serde_json::Value> {
        let content = FileOps::read_file(&params.path, params.max_lines).await?;
        Ok(serde_json::json!({
            "success": true,
            "output": content,
        }))
    }

    async fn handle_file_write(&self, params: FileWriteParams) -> Result<serde_json::Value> {
        FileOps::write_file(&params.path, &params.content).await?;
        Ok(serde_json::json!({
            "success": true,
            "output": format!("Written to {}", params.path),
        }))
    }

    async fn handle_file_edit(&self, params: FileEditParams) -> Result<serde_json::Value> {
        let output =
            FileOps::edit_file(&params.path, &params.old_string, &params.new_string).await?;
        Ok(serde_json::json!({
            "success": true,
            "output": output,
        }))
    }

    async fn handle_pdf(&self, params: PdfParams) -> Result<serde_json::Value> {
        let file_name = std::path::Path::new(&params.file)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| params.file.clone());
        info!(
            action = %params.action,
            file = %file_name,
            "[pdf] execute"
        );
        let output = crate::infrastructure::pdf_ops::exec(
            &params.action,
            &params.file,
            params.params,
        )
        .map_err(anyhow::Error::msg)?;
        let preview = vibe_protocol::officecli::summarize_output(&output, 100);
        info!(
            action = %params.action,
            file = %file_name,
            result = %preview,
            "[pdf] success"
        );
        Ok(serde_json::json!({
            "success": true,
            "output": output,
        }))
    }

    /// Heuristic: extract the target file from CLI args.
    /// OfficeCLI format: <action> <file> [path] [options...]
    fn extract_target_file(args: &[String]) -> Option<String> {
        if args.len() >= 2 {
            let action = &args[0];
            let file = &args[1];
            // Actions that target a file
            let file_actions = [
                "get", "set", "add", "remove", "view", "query", "move", "swap", "open", "close",
            ];
            if file_actions.contains(&action.as_str()) && !file.starts_with('-') {
                return Some(file.clone());
            }
        }
        None
    }
}
