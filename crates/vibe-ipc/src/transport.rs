use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::Mutex;
use tracing::debug;

/// Bidirectional newline-delimited JSON transport over Unix socket
pub struct IpcTransport {
    reader: BufReader<tokio::io::ReadHalf<UnixStream>>,
    writer: tokio::io::WriteHalf<UnixStream>,
}

/// Read half — use from a single receive loop task.
pub struct IpcReader {
    reader: BufReader<tokio::io::ReadHalf<UnixStream>>,
}

/// Write half — safe to share across tasks (mutex on writer only).
pub struct IpcWriter {
    inner: Mutex<tokio::io::WriteHalf<UnixStream>>,
}

pub type SharedIpcWriter = Arc<IpcWriter>;

impl IpcTransport {
    pub fn from_stream(stream: UnixStream) -> Self {
        let (read_half, write_half) = tokio::io::split(stream);
        Self {
            reader: BufReader::new(read_half),
            writer: write_half,
        }
    }

    pub async fn connect(socket_path: &str) -> Result<Self> {
        let stream = UnixStream::connect(socket_path)
            .await
            .with_context(|| format!("Failed to connect to socket: {}", socket_path))?;
        Ok(Self::from_stream(stream))
    }

    /// Split into independent read/write halves to avoid recv/send deadlocks.
    pub fn split(self) -> (IpcReader, IpcWriter) {
        (
            IpcReader { reader: self.reader },
            IpcWriter {
                inner: Mutex::new(self.writer),
            },
        )
    }

    pub async fn send<T: Serialize>(&mut self, msg: &T) -> Result<()> {
        let json = serde_json::to_string(msg)?;
        debug!(len = json.len(), "[trace] IPC send");
        self.writer.write_all(json.as_bytes()).await?;
        self.writer.write_all(b"\n").await?;
        self.writer.flush().await?;
        Ok(())
    }

    pub async fn recv<T: DeserializeOwned>(&mut self) -> Result<T> {
        let mut line = String::new();
        let bytes_read = self.reader.read_line(&mut line).await?;
        if bytes_read == 0 {
            anyhow::bail!("Connection closed by peer");
        }
        debug!(len = bytes_read, "[trace] IPC recv");
        let msg = serde_json::from_str(&line)
            .with_context(|| format!("Failed to parse IPC message: {}", line.trim()))?;
        Ok(msg)
    }
}

impl IpcReader {
    pub async fn recv_raw(&mut self) -> Result<serde_json::Value> {
        let mut line = String::new();
        let bytes_read = self.reader.read_line(&mut line).await?;
        if bytes_read == 0 {
            anyhow::bail!("Connection closed by peer");
        }
        debug!(len = bytes_read, "[trace] IPC recv");
        serde_json::from_str(&line)
            .with_context(|| format!("Failed to parse IPC message: {}", line.trim()))
    }

    pub async fn recv<T: DeserializeOwned>(&mut self) -> Result<T> {
        let mut line = String::new();
        let bytes_read = self.reader.read_line(&mut line).await?;
        if bytes_read == 0 {
            anyhow::bail!("Connection closed by peer");
        }
        debug!(len = bytes_read, "[trace] IPC recv");
        let msg = serde_json::from_str(&line)
            .with_context(|| format!("Failed to parse IPC message: {}", line.trim()))?;
        Ok(msg)
    }
}

impl IpcWriter {
    pub async fn send<T: Serialize>(&self, msg: &T) -> Result<()> {
        let json = serde_json::to_string(msg)?;
        debug!(len = json.len(), "[trace] IPC send");
        let mut writer = self.inner.lock().await;
        writer.write_all(json.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;
        Ok(())
    }
}
