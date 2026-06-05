use anyhow::{Context, Result};
use tokio::net::UnixListener;
use tracing::info;

use crate::transport::IpcTransport;

/// IPC server that child processes bind to, waiting for gateway connection
pub struct IpcServer {
    listener: UnixListener,
    socket_path: String,
}

impl IpcServer {
    pub async fn bind(socket_path: &str) -> Result<Self> {
        // Remove stale socket file if it exists
        let _ = std::fs::remove_file(socket_path);

        let listener = UnixListener::bind(socket_path)
            .with_context(|| format!("Failed to bind socket: {}", socket_path))?;

        info!(path = socket_path, "IPC server listening");
        Ok(Self {
            listener,
            socket_path: socket_path.to_string(),
        })
    }

    pub async fn accept(&self) -> Result<IpcTransport> {
        let (stream, _addr) = self.listener.accept().await?;
        info!(socket = %self.socket_path, "Client connected");
        Ok(IpcTransport::from_stream(stream))
    }

    pub fn socket_path(&self) -> &str {
        &self.socket_path
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket_path);
    }
}
