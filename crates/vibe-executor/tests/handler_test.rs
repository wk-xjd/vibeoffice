//! Executor handler tests — verify request routing and file operations

use serde_json::json;
use std::time::Duration;
use tokio::time::timeout;
use vibe_ipc::{IpcServer, IpcTransport};
use vibe_protocol::executor::*;
use vibe_protocol::rpc::{RpcRequest, RpcResponse};

fn tmp_socket() -> String {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos();
    format!("/tmp/vibe-executor-test-{}-{}.sock", std::process::id(), ts)
}

#[tokio::test]
async fn file_read_through_handler() {
    let socket_path = tmp_socket();
    let _cleanup = CleanupSocket(socket_path.clone());

    // Create a test file
    let test_file = format!("/tmp/vibe-test-read-{}.txt", std::process::id());
    std::fs::write(&test_file, "line1\nline2\nline3\n").unwrap();
    let _file_cleanup = CleanupFile(test_file.clone());

    // Start executor subprocess in-process (import handler directly)
    let server = IpcServer::bind(&socket_path).await.unwrap();

    let handler_task = tokio::spawn({
        let test_file = test_file.clone();
        async move {
            let transport = server.accept().await.unwrap();
            let handler =
                vibe_executor::application::handler::RequestHandler::new("echo".to_string());
            handler.run(transport).await.unwrap();
        }
    });

    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut client = IpcTransport::connect(&socket_path).await.unwrap();

    // Send file_read request
    let req = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: METHOD_FILE_READ.to_string(),
        params: json!({"path": test_file, "max_lines": 2}),
        id: Some(1),
    };
    client.send(&req).await.unwrap();

    let resp: RpcResponse = timeout(Duration::from_secs(5), client.recv())
        .await
        .unwrap()
        .unwrap();

    assert!(resp.error.is_none(), "Got error: {:?}", resp.error);
    let result = resp.result.unwrap();
    assert_eq!(result["success"], true);
    assert!(result["output"].as_str().unwrap().contains("line1"));
    assert!(result["output"].as_str().unwrap().contains("line2"));
    // max_lines = 2, so line3 should not appear
    assert!(!result["output"].as_str().unwrap().contains("line3"));

    // Shutdown
    let shutdown = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: "lifecycle.shutdown".to_string(),
        params: json!({}),
        id: Some(99),
    };
    client.send(&shutdown).await.unwrap();

    // Handler will exit due to shutdown
    let _ = tokio::time::timeout(Duration::from_secs(2), handler_task).await;
}

#[tokio::test]
async fn file_write_and_edit() {
    let socket_path = tmp_socket();
    let _cleanup = CleanupSocket(socket_path.clone());

    let test_file = format!("/tmp/vibe-test-edit-{}.txt", std::process::id());
    let _file_cleanup = CleanupFile(test_file.clone());

    let server = IpcServer::bind(&socket_path).await.unwrap();

    let handler_task = tokio::spawn(async move {
        let transport = server.accept().await.unwrap();
        let handler =
            vibe_executor::application::handler::RequestHandler::new("echo".to_string());
        handler.run(transport).await.unwrap();
    });

    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut client = IpcTransport::connect(&socket_path).await.unwrap();

    // Write file
    let write_req = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: METHOD_FILE_WRITE.to_string(),
        params: json!({"path": &test_file, "content": "hello old world"}),
        id: Some(1),
    };
    client.send(&write_req).await.unwrap();
    let resp: RpcResponse = timeout(Duration::from_secs(5), client.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(resp.error.is_none());

    // Edit file
    let edit_req = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: METHOD_FILE_EDIT.to_string(),
        params: json!({
            "path": &test_file,
            "old_string": "old world",
            "new_string": "new world"
        }),
        id: Some(2),
    };
    client.send(&edit_req).await.unwrap();
    let resp2: RpcResponse = timeout(Duration::from_secs(5), client.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(resp2.error.is_none());

    // Verify file content
    let content = std::fs::read_to_string(&test_file).unwrap();
    assert_eq!(content, "hello new world");

    // Shutdown
    let shutdown = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: "lifecycle.shutdown".to_string(),
        params: json!({}),
        id: Some(99),
    };
    client.send(&shutdown).await.unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(2), handler_task).await;
}

#[tokio::test]
async fn ping_returns_ok() {
    let socket_path = tmp_socket();
    let _cleanup = CleanupSocket(socket_path.clone());

    let server = IpcServer::bind(&socket_path).await.unwrap();

    let handler_task = tokio::spawn(async move {
        let transport = server.accept().await.unwrap();
        let handler =
            vibe_executor::application::handler::RequestHandler::new("echo".to_string());
        handler.run(transport).await.unwrap();
    });

    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut client = IpcTransport::connect(&socket_path).await.unwrap();

    let ping = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: "lifecycle.ping".to_string(),
        params: json!({}),
        id: Some(1),
    };
    client.send(&ping).await.unwrap();
    let resp: RpcResponse = timeout(Duration::from_secs(5), client.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resp.result.unwrap()["status"], "ok");

    let shutdown = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: "lifecycle.shutdown".to_string(),
        params: json!({}),
        id: Some(99),
    };
    client.send(&shutdown).await.unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(2), handler_task).await;
}

struct CleanupSocket(String);
impl Drop for CleanupSocket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct CleanupFile(String);
impl Drop for CleanupFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
