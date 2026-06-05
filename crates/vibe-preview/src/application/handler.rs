use anyhow::Result;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;
use tracing::{debug, error, info, warn};
use vibe_ipc::IpcTransport;
use vibe_protocol::domain::RenderResult;
use vibe_protocol::preview::*;
use vibe_protocol::rpc::{RpcRequest, RpcResponse};

use crate::domain::preview_session::{PreviewSession, RenderedPage};
use crate::infrastructure::cache::CacheManager;
use crate::infrastructure::file_watcher::FileWatcher;
use crate::infrastructure::html_parser::HtmlParser;
use crate::infrastructure::officecli_renderer::OfficeCLIRenderer;

/// Handles incoming JSON-RPC requests from the gateway
pub struct RequestHandler {
    renderer: OfficeCLIRenderer,
    cache: CacheManager,
    session: Option<PreviewSession>,
    watcher: Option<FileWatcher>,
}

impl RequestHandler {
    pub fn new(officecli_path: String) -> Self {
        Self {
            renderer: OfficeCLIRenderer::new(officecli_path),
            cache: CacheManager::new(),
            session: None,
            watcher: None,
        }
    }

    pub async fn run(mut self, mut transport: IpcTransport) -> Result<()> {
        info!("Preview request handler started");

        let transport = Arc::new(Mutex::new(transport));
        let recv_transport = Arc::clone(&transport);

        loop {
            let req: RpcRequest = {
                let mut t = recv_transport.lock().await;
                match t.recv().await {
                    Ok(r) => r,
                    Err(e) => {
                        error!("Failed to receive request: {}", e);
                        break;
                    }
                }
            };

            debug!(method = %req.method, "Received request");

            let response = self.handle_request(&req).await;

            if let Some(id) = req.id {
                let rpc_resp = match response {
                    Ok(result) => RpcResponse::success(id, result),
                    Err(e) => RpcResponse::error(id, -32000, e.to_string()),
                };
                let mut t = transport.lock().await;
                if let Err(e) = t.send(&rpc_resp).await {
                    error!("Failed to send response: {}", e);
                    break;
                }
            }

            // Poll file watcher and send notification if file changed
            if let Some(ref mut watcher) = self.watcher {
                while let Ok(changed_path) = watcher.try_next_change() {
                    if let Some(ref session) = self.session {
                        debug!(file = %changed_path, "File changed, auto-refreshing");
                        match self
                            .renderer
                            .render(&session.file, session.current_page)
                            .await
                        {
                            Ok(raw_html) => {
                                let annotated = HtmlParser::parse_and_annotate(&raw_html);
                                if let Ok(cache_key) = self.cache.write(
                                    &session.file,
                                    session.current_page,
                                    &annotated.html,
                                ) {
                                    let total_pages = self
                                        .renderer
                                        .get_total_pages(&session.file)
                                        .await
                                        .unwrap_or(1);
                                    let notif = RpcRequest::notify(
                                        NOTIFY_RENDERED,
                                        serde_json::json!({
                                            "cache_key": cache_key,
                                            "elements": annotated.elements,
                                            "page": session.current_page,
                                            "total_pages": total_pages,
                                        }),
                                    );
                                    let mut t = transport.lock().await;
                                    if let Err(e) = t.send(&notif).await {
                                        warn!("Failed to send refresh notification: {}", e);
                                    }
                                }
                            }
                            Err(e) => {
                                warn!("Auto-refresh render failed: {}", e);
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    async fn handle_request(&mut self, req: &RpcRequest) -> Result<serde_json::Value> {
        match req.method.as_str() {
            METHOD_RENDER => {
                let params: RenderParams = serde_json::from_value(req.params.clone())?;
                self.handle_render(params).await
            }
            METHOD_SELECT => {
                let params: SelectParams = serde_json::from_value(req.params.clone())?;
                self.handle_select(params)
            }
            METHOD_EDIT => {
                let params: EditParams = serde_json::from_value(req.params.clone())?;
                self.handle_edit(params)
            }
            METHOD_FORMAT => {
                let params: FormatParams = serde_json::from_value(req.params.clone())?;
                self.handle_format(params)
            }
            "lifecycle.ping" => Ok(serde_json::json!({"status": "ok"})),
            "lifecycle.shutdown" => {
                info!("Shutdown requested");
                std::process::exit(0);
            }
            _ => anyhow::bail!("Unknown method: {}", req.method),
        }
    }

    async fn handle_render(&mut self, params: RenderParams) -> Result<serde_json::Value> {
        // Render document page via OfficeCLI
        let raw_html = self.renderer.render(&params.file, params.page).await?;

        // Parse and annotate with interactive attributes
        let annotated = HtmlParser::parse_and_annotate(&raw_html);

        // Start file watcher if this is a new file
        let need_new_watcher = match &self.session {
            Some(s) => s.file != params.file,
            None => true,
        };
        if need_new_watcher {
            match FileWatcher::watch(&params.file) {
                Ok(w) => {
                    self.watcher = Some(w);
                    debug!(file = %params.file, "File watcher started");
                }
                Err(e) => {
                    warn!("Failed to start file watcher: {}", e);
                }
            }
        }

        // Update session state
        let session = self
            .session
            .get_or_insert_with(|| PreviewSession::new(params.file.clone()));

        if session.file != params.file {
            *session = PreviewSession::new(params.file.clone());
        }

        session.set_page(RenderedPage {
            page_num: params.page,
            html: annotated.html.clone(),
            elements: annotated.elements.clone(),
            rendered_at: Instant::now(),
            source_mtime: std::fs::metadata(&params.file)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH),
        });

        // Write HTML to file cache — only pass cache_key through IPC
        let cache_key = self.cache.write(&params.file, params.page, &annotated.html)?;

        let total_pages = self.renderer.get_total_pages(&params.file).await.unwrap_or(1);

        let result = RenderResult {
            cache_key,
            elements: annotated.elements,
            page: params.page,
            total_pages,
        };

        Ok(serde_json::to_value(result)?)
    }

    fn handle_select(&self, params: SelectParams) -> Result<serde_json::Value> {
        if let Some(session) = &self.session {
            for page in &session.pages {
                if let Some(elem) = page.elements.iter().find(|e| e.path == params.path) {
                    return Ok(serde_json::to_value(elem)?);
                }
            }
        }
        anyhow::bail!("Element not found: {}", params.path)
    }

    fn handle_edit(&self, params: EditParams) -> Result<serde_json::Value> {
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No active preview session"))?;

        let commands = session.compute_edit_commands(&params.path, &params.new_value);
        Ok(serde_json::to_value(commands)?)
    }

    fn handle_format(&self, params: FormatParams) -> Result<serde_json::Value> {
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No active preview session"))?;

        let commands = session.compute_format_commands(&params.path, &params.properties);
        Ok(serde_json::to_value(commands)?)
    }
}
