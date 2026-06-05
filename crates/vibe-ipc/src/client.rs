use anyhow::{Context, Result};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::{mpsc, oneshot, Mutex};
use tracing::{debug, error, trace, warn};
use vibe_protocol::rpc::{RpcRequest, RpcResponse};

type PendingRequest = oneshot::Sender<RpcResponse>;

/// Circuit breaker state for IPC client
#[derive(Debug, Clone)]
pub enum CircuitState {
    /// Normal operation — requests pass through
    Closed,
    /// Tripped — rejecting requests, waiting for cooldown
    Open { opened_at: Instant },
    /// Testing — allowing one probe request
    HalfOpen,
}

impl CircuitState {
    pub fn is_open(&self) -> bool {
        matches!(self, CircuitState::Open { .. })
    }
}

/// Configuration for the circuit breaker
pub struct CircuitConfig {
    /// Number of consecutive failures before opening (default: 3)
    pub failure_threshold: u32,
    /// Time to wait before transitioning from Open to HalfOpen (default: 10s)
    pub cooldown: Duration,
}

impl Default for CircuitConfig {
    fn default() -> Self {
        Self {
            failure_threshold: 3,
            cooldown: Duration::from_secs(10),
        }
    }
}

/// IPC client used by the gateway to communicate with child processes.
/// Uses split read/write streams to avoid mutex contention.
/// Includes request timeout and circuit breaker.
pub struct IpcClient {
    writer: Arc<Mutex<tokio::io::WriteHalf<UnixStream>>>,
    pending: Arc<Mutex<std::collections::HashMap<String, PendingRequest>>>,
    timeout: Duration,
    failures: Arc<std::sync::atomic::AtomicU32>,
    circuit_state: Arc<Mutex<CircuitState>>,
    circuit_config: CircuitConfig,
}

impl IpcClient {
    /// Connect to a child process socket and start the receive loop.
    /// Returns the client and a receiver for incoming notifications.
    pub async fn connect(
        socket_path: &str,
    ) -> Result<(
        Self,
        mpsc::UnboundedReceiver<RpcRequest>,
        mpsc::UnboundedReceiver<RpcRequest>,
    )> {
        Self::connect_with_timeout(socket_path, Duration::from_secs(30)).await
    }

    /// Connect with a custom request timeout.
    /// Returns `(client, notification_rx, proxy_rx)` where `proxy_rx` carries
    /// inbound RPC requests from the child (e.g. agent forwarding tool calls).
    pub async fn connect_with_timeout(
        socket_path: &str,
        timeout: Duration,
    ) -> Result<(
        Self,
        mpsc::UnboundedReceiver<RpcRequest>,
        mpsc::UnboundedReceiver<RpcRequest>,
    )> {
        let stream = UnixStream::connect(socket_path)
            .await
            .with_context(|| format!("Failed to connect to socket: {}", socket_path))?;

        let (read_half, write_half) = tokio::io::split(stream);
        let writer = Arc::new(Mutex::new(write_half));
        let pending: Arc<Mutex<std::collections::HashMap<String, PendingRequest>>> =
            Arc::new(Mutex::new(std::collections::HashMap::new()));

        let (notification_tx, notification_rx) = mpsc::unbounded_channel();
        let (proxy_tx, proxy_rx) = mpsc::unbounded_channel();

        // Spawn receive loop on the read half (no mutex needed for this)
        let recv_pending = pending.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(read_half);
            let mut line = String::new();

            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) => {
                        debug!("IPC connection closed by peer");
                        break;
                    }
                    Ok(_) => {
                        trace!(len = line.len(), "IPC client recv");
                        let value: serde_json::Value = match serde_json::from_str(&line) {
                            Ok(v) => v,
                            Err(e) => {
                                warn!("Failed to parse IPC message: {}", e);
                                continue;
                            }
                        };

                        if value.get("method").is_some() {
                            match serde_json::from_value::<RpcRequest>(value) {
                                Ok(req) => {
                                    if req.is_notification() {
                                        if notification_tx.send(req).is_err() {
                                            break;
                                        }
                                    } else if proxy_tx.send(req).is_err() {
                                        break;
                                    }
                                }
                                Err(e) => {
                                    warn!("Failed to parse request frame: {}", e);
                                }
                            }
                        } else if let Some(id) =
                            value.get("id").and_then(|v| v.as_str()).map(String::from)
                        {
                            match serde_json::from_value::<RpcResponse>(value) {
                                Ok(resp) => {
                                    let mut p = recv_pending.lock().await;
                                    if let Some(tx) = p.remove(&id) {
                                        let _ = tx.send(resp);
                                    }
                                }
                                Err(e) => {
                                    warn!("Failed to parse response: {}", e);
                                }
                            }
                        }
                    }
                    Err(e) => {
                        error!("IPC read error: {}", e);
                        break;
                    }
                }
            }
            debug!("IPC client receive loop ended");
        });

        Ok((
            Self {
                writer,
                pending,
                timeout,
                failures: Arc::new(std::sync::atomic::AtomicU32::new(0)),
                circuit_state: Arc::new(Mutex::new(CircuitState::Closed)),
                circuit_config: CircuitConfig::default(),
            },
            notification_rx,
            proxy_rx,
        ))
    }

    /// Check the current circuit breaker state and potentially transition from Open to HalfOpen
    async fn check_circuit(&self) -> Result<()> {
        let mut state = self.circuit_state.lock().await;
        match &*state {
            CircuitState::Closed => Ok(()),
            CircuitState::Open { opened_at } => {
                if opened_at.elapsed() >= self.circuit_config.cooldown {
                    debug!("Circuit breaker: Open → HalfOpen (cooldown elapsed)");
                    *state = CircuitState::HalfOpen;
                    Ok(())
                } else {
                    Err(anyhow::anyhow!(
                        "Circuit breaker is OPEN — rejecting request (cooldown: {:.1}s remaining)",
                        (self.circuit_config.cooldown - opened_at.elapsed()).as_secs_f32()
                    ))
                }
            }
            CircuitState::HalfOpen => {
                // Allow one probe request through
                Ok(())
            }
        }
    }

    /// Record a success — reset failure counter, close circuit if HalfOpen
    async fn record_success(&self) {
        self.failures.store(0, std::sync::atomic::Ordering::Relaxed);
        let mut state = self.circuit_state.lock().await;
        if matches!(*state, CircuitState::HalfOpen) {
            debug!("Circuit breaker: HalfOpen → Closed (probe succeeded)");
            *state = CircuitState::Closed;
        }
    }

    /// Record a failure — increment counter, open circuit if threshold reached
    async fn record_failure(&self) {
        let count = self.failures.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let mut state = self.circuit_state.lock().await;
        match &*state {
            CircuitState::HalfOpen => {
                debug!("Circuit breaker: HalfOpen → Open (probe failed)");
                *state = CircuitState::Open {
                    opened_at: Instant::now(),
                };
            }
            CircuitState::Closed if count >= self.circuit_config.failure_threshold => {
                debug!(
                    "Circuit breaker: Closed → Open ({} consecutive failures)",
                    count
                );
                *state = CircuitState::Open {
                    opened_at: Instant::now(),
                };
            }
            _ => {}
        }
    }

    /// Send a request and wait for the response (with timeout and circuit breaker)
    pub async fn request(&self, req: RpcRequest) -> Result<RpcResponse> {
        self.request_with_timeout(req, self.timeout).await
    }

    /// Send a request with a custom timeout
    pub async fn request_with_timeout(
        &self,
        req: RpcRequest,
        timeout: Duration,
    ) -> Result<RpcResponse> {
        // Check circuit breaker
        self.check_circuit().await?;

        let id = req
            .id
            .clone()
            .expect("request must have an id (use call(), not notify())");
        let (tx, rx) = oneshot::channel();

        {
            let mut p = self.pending.lock().await;
            p.insert(id.clone(), tx);
        }

        // Send request
        {
            let json = serde_json::to_string(&req)?;
            let mut w = self.writer.lock().await;
            w.write_all(json.as_bytes()).await?;
            w.write_all(b"\n").await?;
            w.flush().await?;
        }

        // Wait with timeout
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(resp)) => {
                self.record_success().await;
                Ok(resp)
            }
            Ok(Err(_)) => {
                // Channel dropped — connection lost
                self.record_failure().await;
                // Clean up pending entry
                let mut p = self.pending.lock().await;
                p.remove(&id);
                Err(anyhow::anyhow!("Response channel dropped — connection lost"))
            }
            Err(_) => {
                // Timeout
                self.record_failure().await;
                // Clean up pending entry
                let mut p = self.pending.lock().await;
                p.remove(&id);
                Err(anyhow::anyhow!(
                    "Request timed out after {:.1}s (method: {})",
                    timeout.as_secs_f32(),
                    req.method
                ))
            }
        }
    }

    /// Send a notification (no response expected, bypasses circuit breaker)
    pub async fn notify(&self, req: RpcRequest) -> Result<()> {
        let json = serde_json::to_string(&req)?;
        let mut w = self.writer.lock().await;
        w.write_all(json.as_bytes()).await?;
        w.write_all(b"\n").await?;
        w.flush().await?;
        Ok(())
    }

    /// Send a JSON-RPC response to the connected child (for gateway proxy replies).
    pub async fn respond(&self, resp: RpcResponse) -> Result<()> {
        let json = serde_json::to_string(&resp)?;
        let mut w = self.writer.lock().await;
        w.write_all(json.as_bytes()).await?;
        w.write_all(b"\n").await?;
        w.flush().await?;
        Ok(())
    }

    /// Get the current circuit breaker state
    pub async fn circuit_state(&self) -> CircuitState {
        // Check if Open should transition to HalfOpen
        let mut state = self.circuit_state.lock().await;
        if let CircuitState::Open { opened_at } = &*state {
            if opened_at.elapsed() >= self.circuit_config.cooldown {
                *state = CircuitState::HalfOpen;
            }
        }
        (*state).clone()
    }

    /// Reset the circuit breaker to Closed state (used after process restart)
    pub async fn reset_circuit(&self) {
        self.failures.store(0, std::sync::atomic::Ordering::Relaxed);
        let mut state = self.circuit_state.lock().await;
        *state = CircuitState::Closed;
        debug!("Circuit breaker reset to Closed");
    }
}
