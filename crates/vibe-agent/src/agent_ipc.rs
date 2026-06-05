//! Agent-side IPC: split read/write + multiplex responses for tool RPC.
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, Mutex};
use tracing::{debug, error, info, warn};
use vibe_ipc::{IpcReader, SharedIpcWriter};
use vibe_protocol::rpc::{RpcRequest, RpcResponse};

pub type PendingResponses = Arc<Mutex<HashMap<String, oneshot::Sender<RpcResponse>>>>;

#[derive(Clone)]
pub struct AgentIpc {
    writer: SharedIpcWriter,
    pending: PendingResponses,
}

impl AgentIpc {
    pub fn new(writer: SharedIpcWriter) -> Self {
        Self {
            writer,
            pending: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn writer(&self) -> SharedIpcWriter {
        Arc::clone(&self.writer)
    }

    pub fn pending_responses(&self) -> PendingResponses {
        Arc::clone(&self.pending)
    }

    pub async fn send(&self, msg: &impl serde::Serialize) -> Result<()> {
        debug!("[trace] agent_ipc: send notify/request");
        self.writer.send(msg).await
    }

    /// Gateway RPC (tool calls) — register pending response, send request, await reply.
    pub async fn call(&self, method: &str, params: serde_json::Value) -> Result<RpcResponse> {
        let req = RpcRequest::call(method, params);
        let id = req
            .id
            .clone()
            .context("RPC call missing request id")?;
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id.clone(), tx);
        info!(method, req_id = %id, "agent_ipc: sending RPC call");
        self.writer.send(&req).await?;

        match tokio::time::timeout(Duration::from_secs(30), rx).await {
            Ok(Ok(resp)) => {
                info!(method, req_id = %id, "agent_ipc: RPC response received");
                Ok(resp)
            }
            Ok(Err(_)) => {
                self.pending.lock().await.remove(&id);
                anyhow::bail!("RPC response channel closed for {}", id)
            }
            Err(_) => {
                self.pending.lock().await.remove(&id);
                anyhow::bail!("Tool RPC timed out (30s): {}", method)
            }
        }
    }
}

/// Read loop: demux gateway requests vs RPC responses.
pub fn spawn_reader_demux(
    mut reader: IpcReader,
    req_tx: mpsc::Sender<RpcRequest>,
    pending: PendingResponses,
) {
    tokio::spawn(async move {
        loop {
            let value = match reader.recv_raw().await {
                Ok(v) => v,
                Err(e) => {
                    error!("agent_ipc: reader closed: {}", e);
                    break;
                }
            };

            if value.get("method").is_some() {
                match serde_json::from_value::<RpcRequest>(value) {
                    Ok(req) => {
                        debug!(method = %req.method, "agent_ipc: inbound request");
                        if req_tx.send(req).await.is_err() {
                            break;
                        }
                    }
                    Err(e) => warn!("agent_ipc: bad request frame: {}", e),
                }
            } else if let Some(id) = value.get("id").and_then(|v| v.as_str()).map(str::to_string) {
                match serde_json::from_value::<RpcResponse>(value) {
                    Ok(resp) => {
                        debug!(req_id = %id, "agent_ipc: inbound RPC response");
                        if let Some(tx) = pending.lock().await.remove(&id) {
                            let _ = tx.send(resp);
                        } else {
                            warn!(req_id = %id, "agent_ipc: orphan RPC response");
                        }
                    }
                    Err(e) => warn!("agent_ipc: bad response frame: {}", e),
                }
            } else {
                warn!("agent_ipc: unknown IPC frame");
            }
        }
    });
}
