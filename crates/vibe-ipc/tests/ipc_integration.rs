//! IPC layer integration tests — verify transport, server, and client work together

use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::time::timeout;
use vibe_ipc::{IpcClient, IpcServer, IpcTransport};
use vibe_protocol::rpc::{RpcRequest, RpcResponse};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Helper: create a unique temporary socket path
fn tmp_socket() -> String {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = format!(
        "/tmp/vibe-test-{}-{}.sock",
        std::process::id(),
        n
    );
    // Pre-clean
    let _ = std::fs::remove_file(&path);
    path
}

#[tokio::test]
async fn transport_send_recv_roundtrip() {
    let socket_path = tmp_socket();
    let _cleanup = CleanupSocket(socket_path.clone());

    // Server side
    let server = IpcServer::bind(&socket_path).await.unwrap();

    // Client side connects
    let client_handle = tokio::spawn({
        let path = socket_path.clone();
        async move { IpcTransport::connect(&path).await.unwrap() }
    });

    let mut server_transport = server.accept().await.unwrap();
    let mut client_transport = client_handle.await.unwrap();

    // Client sends a request
    let req = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: "test.ping".to_string(),
        params: json!({"hello": "world"}),
        id: Some(1),
    };
    client_transport.send(&req).await.unwrap();

    // Server receives it
    let received: RpcRequest = server_transport.recv().await.unwrap();
    assert_eq!(received.method, "test.ping");
    assert_eq!(received.params["hello"], "world");

    // Server sends response
    let resp = RpcResponse::success(1, json!({"pong": true}));
    server_transport.send(&resp).await.unwrap();

    // Client receives response
    let received_resp: RpcResponse = client_transport.recv().await.unwrap();
    assert_eq!(received_resp.id, 1);
    assert_eq!(received_resp.result.unwrap()["pong"], true);
}

#[tokio::test]
async fn client_request_response_flow() {
    let socket_path = tmp_socket();
    let _cleanup = CleanupSocket(socket_path.clone());

    let server = IpcServer::bind(&socket_path).await.unwrap();

    // Spawn a mock child process that responds to requests
    let server_handle = tokio::spawn(async move {
        let mut transport = server.accept().await.unwrap();

        // Receive request and respond
        let req: RpcRequest = transport.recv().await.unwrap();
        assert_eq!(req.method, "executor.office");

        let resp = RpcResponse::success(
            req.id.unwrap(),
            json!({"success": true, "output": "done"}),
        );
        transport.send(&resp).await.unwrap();

        // Receive second request (notification check)
        let req2: RpcRequest = transport.recv().await.unwrap();
        assert_eq!(req2.method, "lifecycle.ping");
        let resp2 = RpcResponse::success(req2.id.unwrap(), json!({"status": "ok"}));
        transport.send(&resp2).await.unwrap();
    });

    // Give server time to bind
    tokio::time::sleep(Duration::from_millis(50)).await;

    // Connect as client
    let (client, _notifications, _proxy) = IpcClient::connect(&socket_path).await.unwrap();

    // Send request and wait for response
    let req = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: "executor.office".to_string(),
        params: json!({"args": ["get", "test.pptx"]}),
        id: Some(1),
    };

    let resp = timeout(Duration::from_secs(5), client.request(req))
        .await
        .expect("request timed out")
        .unwrap();

    assert!(resp.result.is_some());
    assert_eq!(resp.result.as_ref().unwrap()["success"], true);

    // Second request
    let ping = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: "lifecycle.ping".to_string(),
        params: json!({}),
        id: Some(2),
    };
    let resp2 = timeout(Duration::from_secs(5), client.request(ping))
        .await
        .expect("ping timed out")
        .unwrap();
    assert_eq!(resp2.result.unwrap()["status"], "ok");

    server_handle.await.unwrap();
}

#[tokio::test]
async fn notification_from_child_to_gateway() {
    let socket_path = tmp_socket();
    let _cleanup = CleanupSocket(socket_path.clone());

    let server = IpcServer::bind(&socket_path).await.unwrap();

    // Mock child: send notifications (like agent streaming text)
    let server_handle = tokio::spawn(async move {
        let mut transport = server.accept().await.unwrap();

        // Wait for initial request
        let req: RpcRequest = transport.recv().await.unwrap();
        let resp = RpcResponse::success(req.id.unwrap(), json!({"ack": true}));
        transport.send(&resp).await.unwrap();

        // Send notifications back
        let notif1 = RpcRequest::notify("agent.notify.stream_text", json!({"content": "Hello"}));
        transport.send(&notif1).await.unwrap();

        let notif2 = RpcRequest::notify("agent.notify.stream_text", json!({"content": " world"}));
        transport.send(&notif2).await.unwrap();

        let done = RpcRequest::notify("agent.notify.done", json!({}));
        transport.send(&done).await.unwrap();
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    let (client, mut notifications, _proxy) = IpcClient::connect(&socket_path).await.unwrap();

    // Send initial request
    let req = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: "agent.chat".to_string(),
        params: json!({"session_id": "s1", "message": "hi"}),
        id: Some(1),
    };
    let _resp = timeout(Duration::from_secs(5), client.request(req))
        .await
        .unwrap()
        .unwrap();

    // Receive notifications
    let n1 = timeout(Duration::from_secs(2), notifications.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(n1.method, "agent.notify.stream_text");
    assert_eq!(n1.params["content"], "Hello");

    let n2 = timeout(Duration::from_secs(2), notifications.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(n2.params["content"], " world");

    let n3 = timeout(Duration::from_secs(2), notifications.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(n3.method, "agent.notify.done");

    server_handle.await.unwrap();
}

#[tokio::test]
async fn multiple_concurrent_requests() {
    let socket_path = tmp_socket();
    let _cleanup = CleanupSocket(socket_path.clone());

    let server = IpcServer::bind(&socket_path).await.unwrap();

    // Mock child that handles requests with a small delay
    let server_handle = tokio::spawn(async move {
        let mut transport = server.accept().await.unwrap();

        for _ in 0..3 {
            let req: RpcRequest = transport.recv().await.unwrap();
            tokio::time::sleep(Duration::from_millis(10)).await;
            let resp = RpcResponse::success(
                req.id.unwrap(),
                json!({"echo": req.params["data"]}),
            );
            transport.send(&resp).await.unwrap();
        }
    });

    tokio::time::sleep(Duration::from_millis(50)).await;
    let (client, _notif, _proxy) = IpcClient::connect(&socket_path).await.unwrap();

    // Send 3 requests sequentially (client uses single transport under mutex)
    for i in 1..=3u64 {
        let req = RpcRequest {
            jsonrpc: "2.0".to_string(),
            method: "test.echo".to_string(),
            params: json!({"data": i}),
            id: Some(i),
        };
        let resp = timeout(Duration::from_secs(5), client.request(req))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(resp.result.unwrap()["echo"], i);
    }

    server_handle.await.unwrap();
}

/// RAII guard to clean up socket files
struct CleanupSocket(String);
impl Drop for CleanupSocket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
