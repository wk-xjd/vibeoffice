//! Protocol layer tests — verify serialization round-trips for all RPC types

use serde_json::json;
use vibe_protocol::agent::*;
use vibe_protocol::domain::*;
use vibe_protocol::executor::*;
use vibe_protocol::preview::*;
use vibe_protocol::rpc::*;

#[test]
fn rpc_request_serialize_roundtrip() {
    let req = RpcRequest {
        jsonrpc: "2.0".to_string(),
        method: "agent.chat".to_string(),
        params: json!({"session_id": "s1", "message": "hello"}),
        id: Some("uuid-test-42".to_string()),
    };

    let serialized = serde_json::to_string(&req).unwrap();
    let deserialized: RpcRequest = serde_json::from_str(&serialized).unwrap();

    assert_eq!(deserialized.method, "agent.chat");
    assert_eq!(deserialized.id, Some("uuid-test-42".to_string()));
    assert_eq!(deserialized.params["session_id"], "s1");
}

#[test]
fn rpc_request_call_generates_uuid() {
    let req = RpcRequest::call("test.method", json!({}));
    assert!(req.id.is_some());
    // UUID v4 format: 8-4-4-4-12 hex chars
    let id = req.id.unwrap();
    assert!(id.contains('-'), "Expected UUID format, got: {}", id);
}

#[test]
fn rpc_response_success() {
    let resp = RpcResponse::success("resp-1".to_string(), json!({"status": "ok"}));
    let serialized = serde_json::to_string(&resp).unwrap();
    let deserialized: RpcResponse = serde_json::from_str(&serialized).unwrap();

    assert_eq!(deserialized.id, "resp-1");
    assert!(deserialized.result.is_some());
    assert!(deserialized.error.is_none());
    assert_eq!(deserialized.result.unwrap()["status"], "ok");
}

#[test]
fn rpc_response_error() {
    let resp = RpcResponse::error("resp-2".to_string(), -32601, "Method not found".to_string());
    let serialized = serde_json::to_string(&resp).unwrap();
    let deserialized: RpcResponse = serde_json::from_str(&serialized).unwrap();

    assert_eq!(deserialized.id, "resp-2");
    assert!(deserialized.result.is_none());
    let err = deserialized.error.unwrap();
    assert_eq!(err.code, -32601);
    assert_eq!(err.message, "Method not found");
}

#[test]
fn rpc_notification_has_no_id() {
    let notif = RpcRequest::notify("agent.notify.done", json!({}));
    assert!(notif.id.is_none());

    let serialized = serde_json::to_string(&notif).unwrap();
    assert!(!serialized.contains("\"id\""));
}

#[test]
fn chat_params_deserialize() {
    let raw = json!({
        "session_id": "session-123",
        "message": "帮我修改标题",
    });
    let params: ChatParams = serde_json::from_value(raw).unwrap();
    assert_eq!(params.session_id, "session-123");
    assert_eq!(params.message, "帮我修改标题");
    assert!(params.context.is_none());
}

#[test]
fn chat_params_with_context() {
    let raw = json!({
        "session_id": "s1",
        "message": "改成红色",
        "context": {
            "mode": "format",
            "file": "test.pptx",
            "element_path": "/slide[1]/shape[1]/text",
            "current_properties": {"font-color": "#000000"}
        }
    });
    let params: ChatParams = serde_json::from_value(raw).unwrap();
    assert_eq!(params.context.as_ref().unwrap().mode, "format");
    assert_eq!(params.context.as_ref().unwrap().file.as_deref(), Some("test.pptx"));
}

#[test]
fn office_exec_params() {
    let raw = json!({"args": ["set", "test.pptx", "/slide[1]/shape[1]", "--prop", "font-size=24pt"]});
    let params: OfficeExecParams = serde_json::from_value(raw).unwrap();
    assert_eq!(params.args.len(), 5);
    assert_eq!(params.args[0], "set");
}

#[test]
fn file_operations_params() {
    let read: FileReadParams = serde_json::from_value(json!({"path": "/tmp/a.txt", "max_lines": 50})).unwrap();
    assert_eq!(read.path, "/tmp/a.txt");
    assert_eq!(read.max_lines, 50);

    let write: FileWriteParams = serde_json::from_value(json!({"path": "/tmp/b.txt", "content": "hello"})).unwrap();
    assert_eq!(write.content, "hello");

    let edit: FileEditParams = serde_json::from_value(json!({
        "path": "/tmp/c.txt",
        "old_string": "old",
        "new_string": "new"
    })).unwrap();
    assert_eq!(edit.old_string, "old");
}

#[test]
fn render_params() {
    let raw = json!({"file": "doc.pptx", "page": 3});
    let params: RenderParams = serde_json::from_value(raw).unwrap();
    assert_eq!(params.file, "doc.pptx");
    assert_eq!(params.page, 3);
}

#[test]
fn element_info_serialize() {
    let elem = ElementInfo {
        path: "/slide[1]/shape[1]/text".to_string(),
        element_type: ElemType::Text,
        editable: true,
        bbox: Some(BBox { x: 10.0, y: 20.0, width: 100.0, height: 50.0 }),
        current_value: Some("Hello".to_string()),
        properties: [("font-size".to_string(), "24pt".to_string())].into(),
    };

    let json = serde_json::to_value(&elem).unwrap();
    assert_eq!(json["element_type"], "text");
    assert_eq!(json["editable"], true);
    assert_eq!(json["bbox"]["x"], 10.0);
    assert_eq!(json["properties"]["font-size"], "24pt");
}

#[test]
fn tool_call_matches_openai_format() {
    let tc = ToolCall {
        id: "call_abc123".to_string(),
        call_type: "function".to_string(),
        function: FunctionCall {
            name: "officecli".to_string(),
            arguments: r#"{"args": ["get", "file.pptx"]}"#.to_string(),
        },
    };

    let json = serde_json::to_value(&tc).unwrap();
    assert_eq!(json["type"], "function");
    assert_eq!(json["function"]["name"], "officecli");
}

#[test]
fn tool_def_matches_openai_format() {
    let td = ToolDef {
        tool_type: "function".to_string(),
        function: FunctionDef {
            name: "read_file".to_string(),
            description: "Read a file".to_string(),
            parameters: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        },
    };

    let json = serde_json::to_value(&td).unwrap();
    assert_eq!(json["type"], "function");
    assert_eq!(json["function"]["name"], "read_file");
    assert_eq!(json["function"]["parameters"]["type"], "object");
}

#[test]
fn message_serialize_all_roles() {
    for role in [Role::System, Role::User, Role::Assistant, Role::Tool] {
        let msg = Message {
            role: role.clone(),
            content: Some("test".to_string()),
            tool_calls: None,
            tool_call_id: None,
            name: None,
        };
        let json = serde_json::to_value(&msg).unwrap();
        let role_str = json["role"].as_str().unwrap();
        assert!(["system", "user", "assistant", "tool"].contains(&role_str));
    }
}
