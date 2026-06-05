//! Gateway module — spawns and manages child processes (agent, executor, preview).
//! New Tauri commands route through IPC to the appropriate child process.
//!
//! Features:
//! - Child process lifecycle (spawn, health check, restart)
//! - Notification forwarding from child → frontend (via Tauri events)
//! - Circuit breaker integration: auto-restart on persistent failures

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::process::Child;
use tokio::sync::Mutex;
use tracing::{debug, error, info, warn};
use tauri::{AppHandle, Emitter};
use vibe_ipc::IpcClient;
use vibe_protocol::agent;
use vibe_protocol::executor;
use vibe_protocol::preview;
use vibe_protocol::rpc::RpcRequest;
use vibe_protocol::rpc::RpcResponse;

/// Name used to identify each child process
type ProcessName = &'static str;

/// Per-process state kept by the gateway
struct ProcessSlot {
    client: IpcClient,
    child: Child,
    socket_path: PathBuf,
    binary_path: PathBuf,
}

/// Manages connections to child processes
pub struct ProcessManager {
    slots: Arc<Mutex<HashMap<ProcessName, ProcessSlot>>>,
    binaries_dir: Arc<Mutex<Option<PathBuf>>>,
    officecli_path: Arc<Mutex<Option<PathBuf>>>,
    app_handle: Arc<Mutex<Option<AppHandle>>>,
}

impl ProcessManager {
    pub fn new() -> Self {
        Self {
            slots: Arc::new(Mutex::new(HashMap::new())),
            binaries_dir: Arc::new(Mutex::new(None)),
            officecli_path: Arc::new(Mutex::new(None)),
            app_handle: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn set_app_handle(&self, handle: AppHandle) {
        *self.app_handle.lock().await = Some(handle);
    }

    pub async fn set_officecli_path(&self, path: PathBuf) {
        info!(path = %path.display(), "OfficeCLI path configured for child processes");
        *self.officecli_path.lock().await = Some(path);
    }

    /// Spawn all child processes and establish IPC connections
    pub async fn spawn_all(&self, binaries_dir: &PathBuf) -> anyhow::Result<()> {
        // Store for later restarts
        *self.binaries_dir.lock().await = Some(binaries_dir.clone());

        let pid = std::process::id();
        let tmp = std::env::temp_dir();

        let processes: Vec<(ProcessName, PathBuf)> = vec![
            ("executor", binaries_dir.join("vibe-executor")),
            ("agent", binaries_dir.join("vibe-agent")),
            ("preview", binaries_dir.join("vibe-preview")),
        ];

        for (name, binary) in &processes {
            let socket_path = tmp.join(format!("vibe-{}-{}.sock", name, pid));
            match self.spawn_and_connect(name, binary, &socket_path).await {
                Ok(()) => info!("{} process connected", name),
                Err(e) => {
                    error!("Failed to spawn {} process: {}", name, e);
                    return Err(e);
                }
            }
        }

        Ok(())
    }

    /// Spawn a single child process, connect IPC, and store the slot
    async fn spawn_and_connect(
        &self,
        name: ProcessName,
        binary: &PathBuf,
        socket_path: &PathBuf,
    ) -> anyhow::Result<()> {
        // Clean up stale socket
        let _ = std::fs::remove_file(socket_path);

        let mut cmd = tokio::process::Command::new(binary);
        info!(process = name, binary = %binary.display(), "Spawning child process");
        cmd.arg("--socket")
            .arg(socket_path.to_str().unwrap())
            .stdin(std::process::Stdio::piped());

        if name == "executor" || name == "preview" {
            if let Some(oc) = self.officecli_path.lock().await.clone() {
                cmd.arg("--officecli-path").arg(oc);
            } else {
                warn!(
                    process = name,
                    "officecli path not set — child will fall back to PATH"
                );
            }
        }

        let child = cmd
            .spawn()
            .map_err(|e| anyhow::anyhow!("Failed to spawn {:?}: {}", binary, e))?;

        // Wait for socket to appear
        for _ in 0..50 {
            if socket_path.exists() {
                break;
            }
            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        }

        if !socket_path.exists() {
            anyhow::bail!(
                "Child process {:?} did not create socket within 5s",
                binary
            );
        }

        let (client, notification_rx, mut proxy_rx) =
            IpcClient::connect(socket_path.to_str().unwrap()).await?;

        let mut slots = self.slots.lock().await;
        slots.insert(
            name,
            ProcessSlot {
                client,
                child,
                socket_path: socket_path.clone(),
                binary_path: binary.clone(),
            },
        );

        drop(slots);

        if name == "agent" {
            let slots = Arc::clone(&self.slots);
            tokio::spawn(async move {
                while let Some(req) = proxy_rx.recv().await {
                    handle_agent_proxy(slots.clone(), req).await;
                }
                debug!("Agent proxy loop ended");
            });
        }

        self.forward_notifications(name, notification_rx);

        Ok(())
    }

    /// Forward notifications from a child process to the Tauri frontend via events.
    fn forward_notifications(
        &self,
        process_name: ProcessName,
        mut rx: tokio::sync::mpsc::UnboundedReceiver<RpcRequest>,
    ) {
        let app_handle = Arc::clone(&self.app_handle);
        tokio::spawn(async move {
            while let Some(notif) = rx.recv().await {
                debug!(
                    process = process_name,
                    method = %notif.method,
                    "Forwarding notification"
                );
                let handle_guard = app_handle.lock().await;
                if let Some(ref handle) = *handle_guard {
                    let event_name = notification_method_to_event(&notif.method);
                    if let Err(e) = handle.emit(&event_name, notif.params.clone()) {
                        warn!("Failed to emit {}: {}", event_name, e);
                    }
                } else {
                    warn!("AppHandle not set, dropping notification: {}", notif.method);
                }
                drop(handle_guard);
            }
            debug!(process = process_name, "Notification forwarding ended");
        });
    }

    /// Restart a specific child process
    pub async fn restart_process(&self, name: ProcessName) -> anyhow::Result<()> {
        info!("Restarting {} process...", name);

        let mut slots = self.slots.lock().await;
        let mut slot = slots
            .remove(name)
            .ok_or_else(|| anyhow::anyhow!("Process {} not found", name))?;

        // Kill old process
        let _ = slot.child.kill().await;
        let _ = slot.child.wait().await; // reap zombie

        // Small delay to let socket cleanup
        tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;

        let binary_path = slot.binary_path.clone();
        let socket_path = slot.socket_path.clone();
        drop(slots);

        // Re-spawn and connect
        self.spawn_and_connect(name, &binary_path, &socket_path)
            .await?;

        // Reset circuit breaker
        let slots = self.slots.lock().await;
        if let Some(new_slot) = slots.get(name) {
            new_slot.client.reset_circuit().await;
        }

        info!("{} process restarted successfully", name);
        Ok(())
    }

    /// Health check: ping all child processes, restart any that fail
    pub async fn health_check(&self) {
        let names: Vec<ProcessName> = {
            let slots = self.slots.lock().await;
            slots.keys().copied().collect()
        };

        for name in names {
            if let Err(e) = self.call_process(name, "lifecycle.ping", serde_json::json!({})).await {
                warn!("Health check failed for {}: {} — triggering restart", name, e);
                if let Err(re) = self.restart_process(name).await {
                    error!("Failed to restart {}: {}", name, re);
                }
            }
        }
    }

    // ─── Proxy methods ───

    pub async fn executor_exec(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.call_process("executor", method, params).await
    }

    pub async fn agent_exec(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.call_process("agent", method, params).await
    }

    pub async fn preview_exec(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.call_process("preview", method, params).await
    }

    async fn call_process(
        &self,
        name: ProcessName,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let slots = self.slots.lock().await;
        let slot = slots
            .get(name)
            .ok_or_else(|| format!("Process {} not started", name))?;

        // Check circuit breaker state — auto-restart if Open
        let circuit = slot.client.circuit_state().await;
        if circuit.is_open() {
            drop(slots);
            warn!("Circuit breaker OPEN for {} — auto-restarting", name);
            self.restart_process(name)
                .await
                .map_err(|e| format!("Auto-restart failed: {}", e))?;
            // Re-acquire slot after restart
            let slots = self.slots.lock().await;
            let slot = slots
                .get(name)
                .ok_or_else(|| format!("Process {} not found after restart", name))?;

            let req = RpcRequest::call(method, params);
            let resp = slot.client.request(req).await.map_err(|e| e.to_string())?;
            return if let Some(result) = resp.result {
                Ok(result)
            } else if let Some(err) = resp.error {
                Err(err.message)
            } else {
                Ok(serde_json::Value::Null)
            };
        }

        let req = RpcRequest::call(method, params);
        let resp = slot.client.request(req).await.map_err(|e| e.to_string())?;

        if let Some(result) = resp.result {
            Ok(result)
        } else if let Some(err) = resp.error {
            Err(err.message)
        } else {
            Ok(serde_json::Value::Null)
        }
    }

    pub async fn shutdown_all(&self) {
        let names: Vec<ProcessName> = {
            let slots = self.slots.lock().await;
            slots.keys().copied().collect()
        };

        for name in names {
            let _ = self
                .call_process(name, "lifecycle.shutdown", serde_json::json!({}))
                .await;
        }

        // Kill any remaining processes
        let mut slots = self.slots.lock().await;
        for (name, mut slot) in slots.drain() {
            let _ = slot.child.kill().await;
            info!("{} process killed", name);
        }
    }
}

/// Agent forwards tool RPCs (executor.* / preview.*) through the gateway socket.
async fn handle_agent_proxy(
    slots: Arc<Mutex<HashMap<ProcessName, ProcessSlot>>>,
    req: RpcRequest,
) {
    let Some(id) = req.id else {
        warn!(method = %req.method, "Agent proxy request missing id");
        return;
    };
    info!(method = %req.method, req_id = %id, "Proxying agent RPC");

    let result = proxy_child_request(&slots, &req.method, req.params).await;
    let resp = match result {
        Ok(value) => RpcResponse::success(id.clone(), value),
        Err(message) => RpcResponse::error(id.clone(), -32000, message),
    };

    let slots = slots.lock().await;
    if let Some(slot) = slots.get("agent") {
        if let Err(e) = slot.client.respond(resp).await {
            warn!(req_id = %id, "Failed to send proxy response to agent: {}", e);
        }
    } else {
        warn!(req_id = %id, "Agent slot missing when sending proxy response");
    }
}

async fn proxy_child_request(
    slots: &Arc<Mutex<HashMap<ProcessName, ProcessSlot>>>,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let process = method
        .split('.')
        .next()
        .ok_or_else(|| format!("Invalid method: {method}"))?;
    let target = match process {
        "executor" => "executor",
        "preview" => "preview",
        _ => return Err(format!("Cannot proxy method: {method}")),
    };

    let slots = slots.lock().await;
    let slot = slots
        .get(target)
        .ok_or_else(|| format!("Process {target} not started"))?;
    let req = RpcRequest::call(method, params);
    let resp = slot.client.request(req).await.map_err(|e| e.to_string())?;

    if let Some(result) = resp.result {
        Ok(result)
    } else if let Some(err) = resp.error {
        Err(err.message)
    } else {
        Ok(serde_json::Value::Null)
    }
}

/// Map JSON-RPC notification method names to Tauri event names that the frontend listens on.
fn notification_method_to_event(method: &str) -> String {
    match method {
        "agent.notify.stream_text" => "agent:stream_text".into(),
        "agent.notify.tool_call" => "agent:tool_start".into(),
        "agent.notify.tool_result" => "agent:tool_result".into(),
        "agent.notify.ask_user" => "agent:ask_user".into(),
        "agent.notify.done" => "agent:done".into(),
        "agent.notify.error" => "agent:error".into(),
        "agent.notify.progress" => "agent:progress".into(),
        "agent.notify.reasoning" => "agent:reasoning".into(),
        "preview.notify.rendered" => "preview:rendered".into(),
        "preview.notify.element_props" => "preview:element_props".into(),
        "preview.notify.format_applied" => "preview:format_applied".into(),
        "preview.notify.edit_saved" => "preview:edit_saved".into(),
        other => other.replace('.', ":"),
    }
}

// ═══════════════════════════════════════════
// Tauri Commands (new multi-process gateway)
// ═══════════════════════════════════════════

#[tauri::command]
pub async fn agent_chat(
    pm: tauri::State<'_, ProcessManager>,
    session_id: String,
    message: String,
    llm_base_url: Option<String>,
    llm_api_key: Option<String>,
    llm_model: Option<String>,
) -> Result<(), String> {
    let mut params = serde_json::json!({
        "session_id": session_id,
        "message": message,
    });
    if let Some(url) = llm_base_url {
        params["llm_base_url"] = serde_json::json!(url);
    }
    if let Some(key) = llm_api_key {
        params["llm_api_key"] = serde_json::json!(key);
    }
    if let Some(model) = llm_model {
        params["llm_model"] = serde_json::json!(model);
    }
    pm.agent_exec(agent::METHOD_CHAT, params).await?;
    Ok(())
}

#[tauri::command]
pub async fn agent_stop(pm: tauri::State<'_, ProcessManager>) -> Result<(), String> {
    let params = serde_json::json!({});
    pm.agent_exec(agent::METHOD_STOP, params).await?;
    Ok(())
}

#[tauri::command]
pub async fn agent_reply(
    pm: tauri::State<'_, ProcessManager>,
    req_id: String,
    reply: String,
) -> Result<(), String> {
    let params = serde_json::json!({
        "req_id": req_id,
        "reply": reply,
    });
    pm.agent_exec(agent::METHOD_USER_REPLY, params).await?;
    Ok(())
}

#[tauri::command]
pub async fn agent_set_mode(
    pm: tauri::State<'_, ProcessManager>,
    session_id: String,
    mode: String,
) -> Result<(), String> {
    let params = serde_json::json!({
        "session_id": session_id,
        "mode": mode,
    });
    pm.agent_exec("agent.set_mode", params).await?;
    Ok(())
}

#[tauri::command]
pub async fn preview_open(
    pm: tauri::State<'_, ProcessManager>,
    file: String,
) -> Result<serde_json::Value, String> {
    let params = serde_json::json!({
        "file": file,
        "page": 1,
    });
    pm.preview_exec(preview::METHOD_RENDER, params).await
}

#[tauri::command]
pub async fn preview_close(_pm: tauri::State<'_, ProcessManager>) -> Result<(), String> {
    Ok(())
}

#[tauri::command]
pub async fn preview_page(
    pm: tauri::State<'_, ProcessManager>,
    file: String,
    page: u32,
) -> Result<serde_json::Value, String> {
    let params = serde_json::json!({ "file": file, "page": page });
    pm.preview_exec(preview::METHOD_RENDER, params).await
}

#[tauri::command]
pub async fn preview_edit(
    pm: tauri::State<'_, ProcessManager>,
    _file: String,
    path: String,
    value: String,
) -> Result<(), String> {
    let params = serde_json::json!({
        "path": path,
        "new_value": value,
    });
    let commands = pm.preview_exec(preview::METHOD_EDIT, params).await?;

    // Forward edit commands to executor
    if let Some(cmds) = commands.as_array() {
        for cmd in cmds {
            if let Some(args) = cmd.as_array() {
                let str_args: Vec<String> = args
                    .iter()
                    .filter_map(|a| a.as_str().map(String::from))
                    .collect();
                pm.executor_exec(
                    executor::METHOD_EXEC_OFFICE,
                    serde_json::json!({ "args": str_args }),
                )
                .await?;
            }
        }
    }

    Ok(())
}

#[tauri::command]
pub async fn preview_ai_format(
    pm: tauri::State<'_, ProcessManager>,
    _file: String,
    path: String,
    _instruction: String,
    current_props: std::collections::HashMap<String, String>,
) -> Result<(), String> {
    let params = serde_json::json!({
        "path": path,
        "properties": current_props,
    });
    let commands = pm.preview_exec(preview::METHOD_FORMAT, params).await?;

    // Forward format commands to executor
    if let Some(cmds) = commands.as_array() {
        for cmd in cmds {
            if let Some(args) = cmd.as_array() {
                let str_args: Vec<String> = args
                    .iter()
                    .filter_map(|a| a.as_str().map(String::from))
                    .collect();
                pm.executor_exec(
                    executor::METHOD_EXEC_OFFICE,
                    serde_json::json!({ "args": str_args }),
                )
                .await?;
            }
        }
    }

    Ok(())
}

#[tauri::command]
pub async fn preview_select(
    pm: tauri::State<'_, ProcessManager>,
    _file: String,
    path: String,
) -> Result<serde_json::Value, String> {
    let params = serde_json::json!({ "path": path });
    pm.preview_exec(preview::METHOD_SELECT, params).await
}

#[tauri::command]
pub async fn preview_refresh(pm: tauri::State<'_, ProcessManager>) -> Result<(), String> {
    // Re-render current page
    let params = serde_json::json!({ "page": 1 });
    pm.preview_exec(preview::METHOD_RENDER, params).await?;
    Ok(())
}
