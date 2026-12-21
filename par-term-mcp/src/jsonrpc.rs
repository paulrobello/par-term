//! JSON-RPC 2.0 wire types and response helpers.
//!
//! This module contains the minimal set of types needed to implement a
//! JSON-RPC 2.0 server over stdio: incoming message deserialization,
//! outgoing response serialization, and the standard error constructors.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::value::RawValue;
use std::io::Write;

// ---------------------------------------------------------------------------
// Wire types
// ---------------------------------------------------------------------------

/// An incoming JSON-RPC 2.0 message from the client.
#[derive(Debug, Deserialize)]
pub struct IncomingMessage {
    /// Protocol version string; `"2.0"` per spec, not checked by the server.
    #[allow(dead_code)] // Deserialized from JSON-RPC protocol; required by spec
    pub jsonrpc: String,
    /// Request id, kept as the raw JSON text so the echo is byte-faithful
    /// even for numbers serde_json would otherwise reformat (a 23-digit
    /// integer must not come back as `1e+23`). `None` marks a notification,
    /// which gets no response.
    #[serde(default)]
    pub id: Option<Box<RawValue>>,
    /// Method name. Messages without one are ignored.
    #[serde(default)]
    pub method: Option<String>,
    /// Method parameters, passed through to the handler unchanged.
    #[serde(default)]
    pub params: Option<Value>,
}

/// An outgoing JSON-RPC 2.0 response.
///
/// Exactly one of `result` and `error` is set.
#[derive(Debug, Serialize)]
pub struct Response {
    /// Always `"2.0"`.
    pub jsonrpc: &'static str,
    /// Method result on success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Error object on failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
    /// The id of the request being answered (`null` for a parse error),
    /// echoed as the raw JSON text the client sent.
    pub id: Box<RawValue>,
}

/// A JSON-RPC 2.0 error object.
#[derive(Debug, Serialize)]
pub struct RpcError {
    /// Error code: `-32700` parse error, `-32601` method not found, and
    /// `-32001` authentication required (SEC-006, server-defined).
    pub code: i64,
    /// Human-readable error description.
    pub message: String,
    /// Optional structured detail; unused by this server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

// ---------------------------------------------------------------------------
// Response constructors
// ---------------------------------------------------------------------------

/// Wrap a [`Value`] id as raw JSON text.
///
/// Exact for the literal ids callers build here (`1`, `"abc"`, `null`);
/// the raw path from a parsed request goes through [`IncomingMessage`]
/// instead, which never round-trips through a lossy `Value`.
pub fn id_from_value(value: &Value) -> Box<RawValue> {
    RawValue::from_string(value.to_string())
        .unwrap_or_else(|_| RawValue::from_string("null".to_string()).expect("static null"))
}

/// Build a success response.
pub fn success_response(id: Box<RawValue>, result: Value) -> Response {
    Response {
        jsonrpc: "2.0",
        result: Some(result),
        error: None,
        id,
    }
}

/// Build a method-not-found error response.
pub fn method_not_found(id: Box<RawValue>, method: &str) -> Response {
    Response {
        jsonrpc: "2.0",
        result: None,
        error: Some(RpcError {
            code: -32601,
            message: format!("Method not found: {method}"),
            data: None,
        }),
        id,
    }
}

/// Build a parse error response.
pub fn parse_error() -> Response {
    Response {
        jsonrpc: "2.0",
        result: None,
        error: Some(RpcError {
            code: -32700,
            message: "Parse error".to_string(),
            data: None,
        }),
        id: id_from_value(&Value::Null),
    }
}

// ---------------------------------------------------------------------------
// I/O helper
// ---------------------------------------------------------------------------

/// Send a JSON-RPC response to a writer as a single newline-terminated line.
pub fn send_response(stdout: &mut impl Write, response: &Response) {
    match serde_json::to_string(response) {
        Ok(json) => {
            if let Err(e) = writeln!(stdout, "{json}") {
                eprintln!("[mcp-server] Failed to write response: {e}");
            }
            if let Err(e) = stdout.flush() {
                eprintln!("[mcp-server] Failed to flush stdout: {e}");
            }
        }
        Err(e) => {
            eprintln!("[mcp-server] Failed to serialize response: {e}");
        }
    }
}

#[cfg(test)]
mod pt037_tests {
    use super::*;

    /// PT-037: a 23-digit integer id is echoed exactly, not reformatted as
    /// `1e+23` by an f64 round-trip.
    #[test]
    fn pt037_huge_integer_id_is_echoed_exactly() {
        let raw = r#"{"jsonrpc":"2.0","id":99999999999999999999999,"method":"tools/list"}"#;
        let msg: IncomingMessage = serde_json::from_str(raw).unwrap();
        let id = msg.id.expect("request id");
        let resp = success_response(id, serde_json::json!({"tools": []}));
        let text = serde_json::to_string(&resp).unwrap();
        assert!(
            text.contains(r#""id":99999999999999999999999"#),
            "response was: {text}"
        );
        assert!(!text.contains("1e+23"), "response was: {text}");
    }

    /// PT-037: negative zero echoes as `-0`, not `-0.0`.
    #[test]
    fn pt037_negative_zero_id_is_echoed_exactly() {
        let msg: IncomingMessage =
            serde_json::from_str(r#"{"jsonrpc":"2.0","id":-0,"method":"tools/list"}"#).unwrap();
        let id = msg.id.expect("request id");
        let resp = success_response(id, serde_json::json!({}));
        let text = serde_json::to_string(&resp).unwrap();
        assert!(text.contains(r#""id":-0"#), "response was: {text}");
        assert!(!text.contains("-0.0"), "response was: {text}");
    }

    /// String ids still echo with their quotes; a notification (no id)
    /// yields None.
    #[test]
    fn pt037_string_id_and_notification_round_trip() {
        let msg: IncomingMessage =
            serde_json::from_str(r#"{"jsonrpc":"2.0","id":"abc","method":"m"}"#).unwrap();
        let id = msg.id.expect("request id");
        assert_eq!(id.get(), r#""abc""#);

        let note: IncomingMessage =
            serde_json::from_str(r#"{"jsonrpc":"2.0","method":"m"}"#).unwrap();
        assert!(note.id.is_none());
    }
}
