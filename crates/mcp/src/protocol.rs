//! JSON-RPC 2.0, as MCP speaks it.
//!
//! Deliberately small: `initialize`, `tools/list`, `tools/call`. The transport
//! frames these — stdio, localhost HTTP, or a WebSocket from a Worker — and
//! this module neither knows nor cares which.
//!
//! Errors carry a code **and a message that says what was wrong**. An agent
//! that gets `-32602 invalid params` learns nothing; one that gets `node 7 has
//! no property "fil" — did you mean "fill"?` fixes itself on the next call,
//! which is the difference between a tool surface an agent can use and one it
//! thrashes against.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The protocol revision this surface implements.
pub const PROTOCOL_VERSION: &str = "2026-07-28";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub jsonrpc: String,
    /// Absent for a notification, which expects no reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Response {
    #[must_use]
    pub fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_owned(),
            id,
            result: Some(result),
            error: None,
        }
    }

    #[must_use]
    pub fn err(id: Value, error: RpcError) -> Self {
        Self {
            jsonrpc: "2.0".to_owned(),
            id,
            result: None,
            error: Some(error),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcError {
    /// The method does not exist.
    #[must_use]
    pub fn unknown_method(method: &str) -> Self {
        Self {
            code: -32601,
            message: format!("unknown method `{method}`"),
            data: None,
        }
    }

    /// The parameters were wrong, and the message says how.
    #[must_use]
    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: -32602,
            message: message.into(),
            data: None,
        }
    }

    #[must_use]
    pub fn parse_error(message: impl Into<String>) -> Self {
        Self {
            code: -32700,
            message: message.into(),
            data: None,
        }
    }

    /// The call was well formed and the tool refused it. Carries the tool's
    /// own structured reason, so an agent can branch on it.
    #[must_use]
    pub fn tool_failed(message: impl Into<String>, data: Value) -> Self {
        Self {
            code: -32000,
            message: message.into(),
            data: Some(data),
        }
    }
}

/// What `initialize` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    #[serde(rename = "protocolVersion")]
    pub protocol_version: String,
    pub capabilities: Capabilities,
    #[serde(rename = "serverInfo")]
    pub server: Implementation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub tools: ToolsCapability,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolsCapability {
    /// The tool list is fixed at compile time, so it never changes under a
    /// client and there is nothing to subscribe to.
    #[serde(rename = "listChanged")]
    pub list_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Implementation {
    pub name: String,
    pub version: String,
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{Request, Response, RpcError};
    use serde_json::json;

    #[test]
    fn a_request_round_trips() {
        let text = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        let request: Request = serde_json::from_str(text).expect("parses");
        assert_eq!(request.method, "tools/list");
        assert_eq!(request.id, Some(json!(1)));
        assert!(request.params.is_none());
    }

    #[test]
    fn a_notification_has_no_id() {
        let request: Request =
            serde_json::from_str(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .expect("parses");
        assert_eq!(request.id, None);
    }

    #[test]
    fn an_error_response_carries_no_result_key_at_all() {
        let text = serde_json::to_string(&Response::err(
            json!(1),
            RpcError::invalid_params("node is required"),
        ))
        .expect("serialises");
        // A `"result": null` beside an error is ambiguous, and some clients
        // read it as a successful call returning nothing.
        assert!(!text.contains("\"result\""), "{text}");
        assert!(text.contains("node is required"));
    }

    #[test]
    fn errors_say_what_was_wrong_rather_than_that_something_was() {
        let err = RpcError::invalid_params("`node` must be an integer, got a string");
        assert!(err.message.contains("got a string"));
        assert_eq!(RpcError::unknown_method("tools/frobnicate").code, -32601);
        assert!(
            RpcError::unknown_method("tools/frobnicate")
                .message
                .contains("frobnicate")
        );
    }
}
