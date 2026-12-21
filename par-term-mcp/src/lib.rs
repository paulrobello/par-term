//! Minimal MCP (Model Context Protocol) server over stdio.
//!
//! Reads line-delimited JSON-RPC 2.0 from stdin and writes responses to stdout.
//! Exposes tools for par-term ACP integrations:
//! - `config_update`: writes configuration changes to a file for the main app
//!   to pick up
//! - `terminal_screenshot`: requests a live terminal screenshot from the app
//!   via a file-based IPC handshake (with an optional fallback image path for
//!   non-GUI test harnesses)
//! - `shader_diagnostics`: requests live shader state and last compile/reload
//!   errors from the running app via file-based IPC
//!
//! # Module layout
//!
//! - [`error`] — [`IpcError`], the typed error every fallible IPC helper returns
//! - [`jsonrpc`] — JSON-RPC 2.0 wire types, response helpers, and stdout framing
//! - [`ipc`] — IPC path resolution, atomic writes, and restricted-permission helpers
//! - [`tools`] — tool registration, descriptors, and dispatch
//! - [`tools::config_update`] — `config_update` tool handler
//! - [`tools::screenshot`] — `terminal_screenshot` tool handler
//! - [`tools::diagnostics`] — `shader_diagnostics` tool handler
//!
//! # SEC-006 / SEC-008: Trust Boundary — stdin/stdout IPC Channel
//!
//! This MCP server communicates over stdin and stdout using JSON-RPC 2.0.
//! Any process that can write to the MCP server's stdin can, by default,
//! invoke any tool (including `config_update`, which writes to the user's
//! configuration file on disk).
//!
//! **SEC-006 mitigation (opt-in):** when the [`MCP_AUTH_TOKEN_ENV`] env var is
//! set to a non-empty value, the server requires that token in the `initialize`
//! handshake (`_meta.<AUTH_TOKEN_FIELD>`) and rejects every `tools/call` /
//! `tools/list` request with a `-32001` error until a valid handshake completes.
//!
//! When the env var is UNSET (the default), auth is DISABLED and the server
//! behaves exactly as before — all calls are allowed. This keeps existing ACP
//! flows working unchanged: par-term does not spawn this server itself (the
//! agent host does, via the descriptor from `session/new`), so it cannot inject
//! a token automatically. Operators who want the hardening set the env var on
//! the spawned `par-term mcp-server` process AND configure their agent host to
//! forward the same value.
//!
//! **The stdin/stdout channel is still a trust boundary.** Only trusted MCP
//! client processes (i.e., ACP agents that par-term itself has spawned, with
//! the auth token plumbed through) should be connected to this server. Agent
//! TOML files (which define which agents are launched) are themselves a trust
//! boundary — only install agents from sources you trust.
//!
//! The file-based IPC paths used for screenshot and diagnostics requests use
//! restrictive permissions (0o600) to prevent unauthorized reads or writes.

pub mod error;
pub mod ipc;
pub mod jsonrpc;
pub mod tools;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::io::BufRead;
use std::sync::OnceLock;

use jsonrpc::{
    IncomingMessage, Response, RpcError, method_not_found, parse_error, send_response,
    success_response,
};
use tools::{handle_tools_call, handle_tools_list};

// ---------------------------------------------------------------------------
// Protocol constants (pub(crate) so submodules can access them)
// ---------------------------------------------------------------------------

/// MCP protocol version.
pub(crate) const PROTOCOL_VERSION: &str = "2024-11-05";

/// Server name reported during initialization.
pub(crate) const SERVER_NAME: &str = "par-term";

/// Application version set by the main crate.
/// Use `set_app_version()` to initialize this before calling `run_mcp_server()`.
static APP_VERSION: OnceLock<String> = OnceLock::new();

/// Set the application version (should be called from the main crate with
/// the root crate's `VERSION` constant before running the MCP server).
pub fn set_app_version(version: impl Into<String>) {
    let _ = APP_VERSION.set(version.into());
}

/// Get the application version, falling back to the crate version if not set.
pub(crate) fn get_app_version() -> &'static str {
    APP_VERSION
        .get()
        .map(|s| s.as_str())
        .unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Handle the `initialize` JSON-RPC request.
fn handle_initialize() -> serde_json::Value {
    serde_json::json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {
            "tools": {}
        },
        "serverInfo": {
            "name": SERVER_NAME,
            "version": get_app_version()
        }
    })
}

/// Environment variable for overriding the config update file path.
pub const CONFIG_UPDATE_PATH_ENV: &str = "PAR_TERM_CONFIG_UPDATE_PATH";
/// Environment variable for screenshot request IPC file path.
pub const SCREENSHOT_REQUEST_PATH_ENV: &str = "PAR_TERM_SCREENSHOT_REQUEST_PATH";
/// Environment variable for screenshot response IPC file path.
pub const SCREENSHOT_RESPONSE_PATH_ENV: &str = "PAR_TERM_SCREENSHOT_RESPONSE_PATH";
/// Environment variable for shader diagnostics request IPC file path.
pub const SHADER_DIAGNOSTICS_REQUEST_PATH_ENV: &str = "PAR_TERM_SHADER_DIAGNOSTICS_REQUEST_PATH";
/// Environment variable for shader diagnostics response IPC file path.
pub const SHADER_DIAGNOSTICS_RESPONSE_PATH_ENV: &str = "PAR_TERM_SHADER_DIAGNOSTICS_RESPONSE_PATH";
/// Optional environment variable for a static fallback screenshot file path.
/// Used by the ACP harness to test the screenshot tool flow without a GUI.
pub const SCREENSHOT_FALLBACK_PATH_ENV: &str = "PAR_TERM_SCREENSHOT_FALLBACK_PATH";

/// Environment variable carrying the per-process MCP session auth token (SEC-006).
///
/// SEC-006 session auth is OPT-IN. When this env var is set to a non-empty
/// value, the MCP server requires clients to echo it back as
/// `_meta.<AUTH_TOKEN_FIELD>` in the `initialize` handshake and rejects
/// `tools/list` / `tools/call` (`-32001`) until they do.
///
/// When the env var is UNSET (the default), auth is DISABLED and the server
/// behaves exactly as before — all calls are allowed. par-term does not spawn
/// this server itself (the agent host does), so it cannot inject a token
/// automatically; operators who want the hardening set this env var on the
/// spawned `par-term mcp-server` process AND configure their agent host to
/// forward the same value in `_meta.<AUTH_TOKEN_FIELD>`.
pub const MCP_AUTH_TOKEN_ENV: &str = "PAR_TERM_MCP_AUTH_TOKEN";

/// Field name in the `initialize` params (`_meta.<field>`) that carries the
/// session auth token (SEC-006).
const AUTH_TOKEN_FIELD: &str = "parTermAuthToken";

/// Resolve the session auth token (SEC-006), OPT-IN.
///
/// Returns `Some(token)` only when [`MCP_AUTH_TOKEN_ENV`] is explicitly set to a
/// non-empty value (operator opted in to auth). Returns `None` otherwise, in
/// which case [`run_mcp_server`] disables the auth gate entirely so existing
/// ACP flows keep working. Trims whitespace from the env-var value.
fn resolve_auth_token() -> Option<String> {
    match std::env::var(MCP_AUTH_TOKEN_ENV) {
        Ok(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
        _ => None,
    }
}

/// Constant-time string comparison to avoid timing side-channels on the token
/// check (SEC-006). The threat model is local-process access control; this is
/// defense-in-depth, not the primary gate.
fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Build the JSON-RPC `-32001` "auth required" error response used by the
/// SEC-006 dispatch gate.
fn auth_required_error(id: Box<RawValue>, message: impl Into<String>) -> Response {
    Response {
        jsonrpc: "2.0",
        result: None,
        error: Some(RpcError {
            code: -32001,
            message: message.into(),
            data: None,
        }),
        id,
    }
}

/// Dispatch a JSON-RPC request with optional SEC-006 authentication.
///
/// `expected_token` controls the gate:
/// - `None` — auth DISABLED (the default). `initialize` always succeeds and all
///   tools are allowed, matching pre-SEC-006 behavior so existing ACP flows keep
///   working.
/// - `Some(expected)` — auth ENABLED. `initialize` must echo the token in
///   `params._meta.<AUTH_TOKEN_FIELD>`; on success the `authenticated` flag
///   flips and the server info is returned. `tools/list` and `tools/call` are
///   rejected with `-32001` until a valid handshake has completed.
fn dispatch(
    method: &str,
    id: Box<RawValue>,
    params: Option<serde_json::Value>,
    expected_token: Option<&str>,
    authenticated: &mut bool,
) -> Response {
    match method {
        "initialize" => {
            let ok = match expected_token {
                None => true,
                Some(expected) => {
                    let provided = params
                        .as_ref()
                        .and_then(|p| p.get("_meta"))
                        .and_then(|m| m.get(AUTH_TOKEN_FIELD))
                        .and_then(|v| v.as_str());
                    provided.is_some_and(|p| constant_time_eq(p, expected))
                }
            };
            if ok {
                *authenticated = true;
                success_response(id, handle_initialize())
            } else {
                auth_required_error(
                    id,
                    format!(
                        "Authentication failed: provide the correct session token in \
                         initialize params._meta.{AUTH_TOKEN_FIELD}"
                    ),
                )
            }
        }
        "tools/list" | "tools/call" if !tool_call_allowed(expected_token, *authenticated) => {
            auth_required_error(
                id,
                "Not authenticated: complete the initialize handshake (with the \
                 session token) before invoking tools.",
            )
        }
        "tools/list" => success_response(id, handle_tools_list()),
        "tools/call" => success_response(id, handle_tools_call(params)),
        _ => method_not_found(id, method),
    }
}

/// Whether a `tools/list` / `tools/call` request may proceed. Auth-disabled
/// (`expected_token = None`) always permits; auth-enabled requires the prior
/// handshake to have flipped `authenticated`.
fn tool_call_allowed(expected_token: Option<&str>, authenticated: bool) -> bool {
    match expected_token {
        None => true,
        Some(_) => authenticated,
    }
}

/// Default config update filename (relative to config dir).
pub const CONFIG_UPDATE_FILENAME: &str = ".config-update.json";
/// Default screenshot request filename (relative to config dir).
pub const SCREENSHOT_REQUEST_FILENAME: &str = ".screenshot-request.json";
/// Default screenshot response filename (relative to config dir).
pub const SCREENSHOT_RESPONSE_FILENAME: &str = ".screenshot-response.json";
/// Default shader diagnostics request filename (relative to config dir).
pub const SHADER_DIAGNOSTICS_REQUEST_FILENAME: &str = ".shader-diagnostics-request.json";
/// Default shader diagnostics response filename (relative to config dir).
pub const SHADER_DIAGNOSTICS_RESPONSE_FILENAME: &str = ".shader-diagnostics-response.json";

/// Screenshot request written by the MCP server for the GUI app to fulfill.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalScreenshotRequest {
    /// Unique id (`<pid>-<unix millis>`) the GUI app echoes back in its
    /// response so stale responses can be told apart.
    pub request_id: String,
}

/// Screenshot response written by the GUI app for the MCP server to read.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalScreenshotResponse {
    /// The `request_id` of the [`TerminalScreenshotRequest`] being answered.
    pub request_id: String,
    /// Whether the capture succeeded; when `false`, `error` explains why.
    pub ok: bool,
    /// Failure reason when `ok` is `false`.
    #[serde(default)]
    pub error: Option<String>,
    /// MIME type of `data_base64`; the server assumes `image/png` when absent.
    #[serde(default)]
    pub mime_type: Option<String>,
    /// Base64-encoded image bytes. Required when `ok` is `true`.
    #[serde(default)]
    pub data_base64: Option<String>,
    /// Image width in pixels, if known.
    #[serde(default)]
    pub width: Option<u32>,
    /// Image height in pixels, if known.
    #[serde(default)]
    pub height: Option<u32>,
}

/// Shader diagnostics request written by the MCP server for the GUI app to fulfill.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderDiagnosticsRequest {
    /// Unique id (`<pid>-<unix millis>`) the GUI app echoes back in its
    /// response so stale responses can be told apart.
    pub request_id: String,
}

/// Per-shader diagnostics included in [`ShaderDiagnosticsResponse`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderDiagnosticsEntry {
    /// Configured shader file name, or `None` when no shader is set.
    pub shader: Option<String>,
    /// Whether this shader slot is enabled in the config.
    pub enabled: bool,
    /// Most recent compile or reload error, if the last attempt failed.
    pub last_error: Option<String>,
    /// Path of the transpiled WGSL debug dump for this shader. The dump is
    /// only written by debug builds, so the file may not exist.
    pub wgsl_path: Option<String>,
}

/// Live shader diagnostics returned by the GUI app.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderDiagnostics {
    /// Background (`custom_shader`) slot.
    pub background: ShaderDiagnosticsEntry,
    /// Cursor (`cursor_shader`) slot.
    pub cursor: ShaderDiagnosticsEntry,
    /// Directory shader names are resolved against.
    pub shaders_dir: String,
    /// Path of the wrapped-GLSL debug dump (debug builds only, so the file
    /// may not exist).
    pub wrapped_glsl_path: String,
}

/// Shader diagnostics response written by the GUI app for the MCP server to read.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderDiagnosticsResponse {
    /// The `request_id` of the [`ShaderDiagnosticsRequest`] being answered.
    pub request_id: String,
    /// Whether diagnostics were collected; when `false`, `error` explains why.
    pub ok: bool,
    /// Failure reason when `ok` is `false`.
    #[serde(default)]
    pub error: Option<String>,
    /// The collected diagnostics when `ok` is `true`.
    #[serde(default)]
    pub diagnostics: Option<ShaderDiagnostics>,
}

pub use error::IpcError;
pub use tools::config_update::ALLOWED_CONFIG_KEYS;

// Re-export IPC path helpers so callers don't need to name the submodule.
pub use ipc::{
    screenshot_request_path, screenshot_response_path, shader_diagnostics_request_path,
    shader_diagnostics_response_path,
};

/// Run the MCP server loop. Reads JSON-RPC messages from stdin until the
/// stream is closed or an I/O error occurs, then returns normally so that
/// callers can run destructors and exit cleanly.
///
/// # Security (SEC-006)
///
/// Protocol bodies are not written to stderr. A request body can carry the
/// session auth token (in `initialize` params `_meta`), and a response body
/// can carry a full screenshot payload; MCP hosts commonly capture server
/// stderr into their own logs. Each message is logged as a one-line summary
/// (method, id, byte count), and full bodies appear only when
/// `PAR_TERM_MCP_TRACE` is set to a non-empty value other than `0`.
pub fn run_mcp_server() {
    let version = get_app_version();
    let expected_token = resolve_auth_token();
    eprintln!("[mcp-server] Starting par-term MCP server v{version}");
    match &expected_token {
        Some(_) => eprintln!(
            "[mcp-server] SEC-006: session auth ENABLED ({MCP_AUTH_TOKEN_ENV} set) — \
             client must send '{AUTH_TOKEN_FIELD}' in initialize params._meta"
        ),
        None => eprintln!(
            "[mcp-server] SEC-006: session auth DISABLED ({MCP_AUTH_TOKEN_ENV} not set) — \
             running unauthenticated (default; set the env var to opt in)"
        ),
    }
    if protocol_trace_enabled() {
        eprintln!(
            "[mcp-server] SEC-006: protocol tracing ENABLED via PAR_TERM_MCP_TRACE — \
             request/response bodies (including auth params and screenshot \
             payloads) will be logged to stderr"
        );
    }

    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut authenticated = false;

    loop {
        let line = match read_bounded_line(&mut reader) {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(e) => {
                // SEC-018: an oversized message was discarded whole; the
                // framing is intact, so the server keeps serving.
                eprintln!("[mcp-server] SEC-018: {e}");
                send_response(&mut stdout, &parse_error());
                continue;
            }
        };

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let msg: IncomingMessage = match serde_json::from_str::<IncomingMessage>(trimmed) {
            Ok(m) => {
                if protocol_trace_enabled() {
                    eprintln!("[mcp-server] <- {trimmed}");
                } else {
                    eprintln!(
                        "[mcp-server] <- {} bytes method={}",
                        trimmed.len(),
                        m.method.as_deref().unwrap_or("<none>")
                    );
                }
                m
            }
            Err(e) => {
                eprintln!("[mcp-server] Parse error: {e}");
                send_response(&mut stdout, &parse_error());
                continue;
            }
        };

        let method = match &msg.method {
            Some(m) => m.as_str(),
            None => {
                // No method field — not a request or notification we handle
                eprintln!("[mcp-server] Ignoring message without method");
                continue;
            }
        };

        // Check if this is a notification (no id) — notifications don't get responses
        let id = match msg.id {
            Some(id) => id,
            None => {
                eprintln!("[mcp-server] Notification: {method}");
                // No response for notifications
                continue;
            }
        };

        // Dispatch with the SEC-006 authentication gate applied.
        let response = dispatch(
            method,
            id,
            msg.params,
            expected_token.as_deref(),
            &mut authenticated,
        );

        let response_json = serde_json::to_string(&response)
            .unwrap_or_else(|_| "<serialization error>".to_string());
        if protocol_trace_enabled() {
            eprintln!("[mcp-server] -> {response_json}");
        } else {
            eprintln!("[mcp-server] -> {} bytes", response_json.len());
        }

        send_response(&mut stdout, &response);
    }

    eprintln!("[mcp-server] stdin closed, exiting");
}

/// Whether full MCP protocol tracing is enabled (SEC-006).
///
/// Defaults to off: full request and response bodies carry the session
/// token and screenshot payloads. `PAR_TERM_MCP_TRACE` set to a non-empty
/// value other than `0` opts in.
fn protocol_trace_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| trace_enabled_for(std::env::var("PAR_TERM_MCP_TRACE").ok().as_deref()))
}

/// Maximum size of one stdin JSON-RPC message (SEC-018).
///
/// Inbound requests are small (method, params with at most a path or an
/// updates object); a line approaching this bound is hostile or a
/// malfunctioning host. An oversized line is consumed and discarded whole so
/// the message framing stays intact.
const MAX_REQUEST_LINE_BYTES: usize = 1024 * 1024;

/// Read one newline-terminated message bounded at
/// [`MAX_REQUEST_LINE_BYTES`] + 1 bytes.
///
/// Returns `Ok(None)` at clean EOF, `Ok(Some(line))` for a message inside
/// the bound, and an error when a line exceeds it (the excess — up to the
/// next newline — is discarded so the stream stays parseable).
fn read_bounded_line<R: std::io::BufRead>(reader: &mut R) -> std::io::Result<Option<String>> {
    use std::io::Read;
    let mut buf = Vec::new();
    let mut taken = reader.by_ref().take((MAX_REQUEST_LINE_BYTES + 1) as u64);
    let n = taken.read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if n > MAX_REQUEST_LINE_BYTES {
        // Discard the remainder of the oversized line (bounded so a
        // newline-less firehose cannot spin here forever).
        let mut sink = Vec::new();
        let _ = reader
            .by_ref()
            .take(MAX_REQUEST_LINE_BYTES as u64 * 64)
            .read_until(b'\n', &mut sink);
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "request line exceeds the {}-byte limit; discarded",
                MAX_REQUEST_LINE_BYTES
            ),
        ));
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Pure predicate behind [`protocol_trace_enabled`], unit-testable without
/// touching process environment. Common falsy spellings stay off.
fn trace_enabled_for(env_value: Option<&str>) -> bool {
    const FALSY: &[&str] = &["", "0", "false", "off", "no"];
    env_value.is_some_and(|v| !FALSY.contains(&v.to_ascii_lowercase().as_str()))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use ipc::{config_update_path, set_ipc_file_permissions, write_json_atomic};
    use jsonrpc::{
        IncomingMessage, id_from_value, method_not_found, parse_error, success_response,
    };
    use serial_test::{parallel, serial};
    use std::path::PathBuf;
    use tools::config_update::write_config_updates;
    use tools::diagnostics::diagnostics_tool_result;
    use tools::screenshot::image_tool_result_from_file;

    // SEC-006: protocol tracing is opt-in only.
    #[test]
    fn protocol_trace_is_off_by_default_and_opt_in() {
        assert!(!trace_enabled_for(None));
        assert!(!trace_enabled_for(Some("")));
        assert!(!trace_enabled_for(Some("0")));
        assert!(!trace_enabled_for(Some("false")));
        assert!(trace_enabled_for(Some("1")));
        assert!(trace_enabled_for(Some("true")));
    }

    // SEC-018: stdin messages are bounded and framing survives an oversized
    // line.
    #[test]
    fn bounded_line_reader_accepts_normal_lines_and_eof() {
        let mut input = std::io::Cursor::new(b"{\"jsonrpc\":\"2.0\"}\n{\"a\":1}\n".to_vec());
        assert_eq!(
            read_bounded_line(&mut input).expect("first line"),
            Some("{\"jsonrpc\":\"2.0\"}\n".to_string())
        );
        assert_eq!(
            read_bounded_line(&mut input).expect("second line"),
            Some("{\"a\":1}\n".to_string())
        );
        assert_eq!(read_bounded_line(&mut input).expect("eof"), None);
    }

    #[test]
    fn bounded_line_reader_rejects_oversized_lines_and_keeps_framing() {
        let limit = MAX_REQUEST_LINE_BYTES;
        // limit + 2 bytes then a newline, then a well-formed line after it.
        let mut payload = vec![b'x'; limit + 2];
        payload.push(b'\n');
        payload.extend_from_slice(b"{\"ok\":true}\n");
        let mut input = std::io::Cursor::new(payload);

        let err = read_bounded_line(&mut input).expect_err("oversized line");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

        // Framing survived: the next message reads cleanly.
        assert_eq!(
            read_bounded_line(&mut input).expect("post-error line"),
            Some("{\"ok\":true}\n".to_string())
        );
    }

    #[test]
    fn test_handle_initialize() {
        let result = handle_initialize();
        assert_eq!(result["protocolVersion"], PROTOCOL_VERSION);
        assert!(result["capabilities"]["tools"].is_object());
        assert_eq!(result["serverInfo"]["name"], SERVER_NAME);
    }

    #[test]
    fn test_constant_time_eq_matches() {
        assert!(constant_time_eq("abc123", "abc123"));
        assert!(!constant_time_eq("abc123", "abc124"));
        assert!(!constant_time_eq("abc", "abcd"));
        assert!(constant_time_eq("", ""));
    }

    #[test]
    fn test_sec006_auth_disabled_when_no_token_configured() {
        // Auth disabled (expected_token = None, the default): initialize
        // succeeds WITHOUT any token and tools are allowed WITHOUT a handshake.
        // This is the path existing ACP flows rely on.
        let mut authed = false;
        let resp = dispatch(
            "initialize",
            id_from_value(&serde_json::json!(1)),
            Some(serde_json::json!({})),
            None,
            &mut authed,
        );
        assert!(
            resp.error.is_none(),
            "initialize must succeed when auth disabled"
        );
        assert!(authed);

        let resp = dispatch(
            "tools/list",
            id_from_value(&serde_json::json!(2)),
            Some(serde_json::json!({})),
            None,
            &mut authed,
        );
        assert!(
            resp.error.is_none(),
            "tools must be allowed when auth disabled"
        );
        assert!(resp.result.unwrap()["tools"].is_array());
    }

    #[test]
    fn test_sec006_initialize_rejects_missing_token() {
        let mut authed = false;
        let params = serde_json::json!({});
        let resp = dispatch(
            "initialize",
            id_from_value(&serde_json::json!(1)),
            Some(params),
            Some("secret-token"),
            &mut authed,
        );
        assert!(resp.result.is_none());
        assert_eq!(resp.error.unwrap().code, -32001);
        assert!(!authed, "auth flag must not flip on failed handshake");
    }

    #[test]
    fn test_sec006_initialize_rejects_wrong_token() {
        let mut authed = false;
        let params = serde_json::json!({"_meta": {AUTH_TOKEN_FIELD: "wrong"}});
        let resp = dispatch(
            "initialize",
            id_from_value(&serde_json::json!(1)),
            Some(params),
            Some("secret-token"),
            &mut authed,
        );
        assert_eq!(resp.error.unwrap().code, -32001);
        assert!(!authed);
    }

    #[test]
    fn test_sec006_initialize_accepts_correct_token() {
        let mut authed = false;
        let params = serde_json::json!({"_meta": {AUTH_TOKEN_FIELD: "secret-token"}});
        let resp = dispatch(
            "initialize",
            id_from_value(&serde_json::json!(1)),
            Some(params),
            Some("secret-token"),
            &mut authed,
        );
        assert!(resp.error.is_none());
        assert_eq!(resp.result.unwrap()["serverInfo"]["name"], SERVER_NAME);
        assert!(authed, "auth flag must flip after valid handshake");
    }

    #[test]
    fn test_sec006_tools_call_blocked_before_handshake() {
        let mut authed = false;
        let params = serde_json::json!({"name": "tools/list"});
        let resp = dispatch(
            "tools/list",
            id_from_value(&serde_json::json!(2)),
            Some(params),
            Some("secret-token"),
            &mut authed,
        );
        assert_eq!(resp.error.unwrap().code, -32001);
        assert!(!authed);
    }

    #[test]
    fn test_sec006_tools_call_allowed_after_handshake() {
        let mut authed = true; // already authenticated
        let params = serde_json::json!({"name": "tools/list"});
        let resp = dispatch(
            "tools/list",
            id_from_value(&serde_json::json!(3)),
            Some(params),
            Some("secret-token"),
            &mut authed,
        );
        assert!(resp.error.is_none());
        assert!(resp.result.unwrap()["tools"].is_array());
    }

    #[test]
    fn test_handle_tools_list() {
        let result = handle_tools_list();
        let tools = result["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 6);
        let names: Vec<_> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"config_update"));
        assert!(names.contains(&"terminal_screenshot"));
        assert!(names.contains(&"shader_diagnostics"));
        assert!(names.contains(&"command_create"));
        assert!(names.contains(&"command_list"));
        assert!(names.contains(&"command_delete"));
        for tool in tools {
            assert!(tool["inputSchema"].is_object());
        }
    }

    #[test]
    fn test_handle_tools_call_unknown_tool() {
        let params = serde_json::json!({
            "name": "nonexistent_tool",
            "arguments": {}
        });
        let result = handle_tools_call(Some(params));
        assert_eq!(result["isError"], true);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Unknown tool")
        );
    }

    #[test]
    fn test_handle_tools_call_missing_params() {
        let result = handle_tools_call(None);
        assert_eq!(result["isError"], true);
    }

    #[test]
    fn test_handle_config_update_missing_updates() {
        let params = serde_json::json!({
            "name": "config_update",
            "arguments": {}
        });
        let result = handle_tools_call(Some(params));
        assert_eq!(result["isError"], true);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Missing 'updates'")
        );
    }

    #[test]
    fn test_handle_config_update_invalid_updates_type() {
        let params = serde_json::json!({
            "name": "config_update",
            "arguments": {
                "updates": "not an object"
            }
        });
        let result = handle_tools_call(Some(params));
        assert_eq!(result["isError"], true);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("must be a JSON object")
        );
    }

    // `#[parallel]` on the `tempfile::tempdir()` tests: `tempdir()` reaches
    // `std::env::temp_dir()`, which reads `TMPDIR`. That read must not overlap a
    // `#[serial]` test's `setenv`, and only the attribute enforces that — the two
    // touch different keys, which is irrelevant to the hazard.
    #[test]
    #[parallel]
    fn test_handle_config_update_success() {
        // Use a temp directory to avoid touching real config
        let dir = tempfile::tempdir().unwrap();
        let update_path = dir.path().join("test-update.json");

        let updates = serde_json::json!({
            "font_size": 14.0,
            "custom_shader_enabled": true
        });
        let result = write_config_updates(&updates, &update_path);

        // Should not be an error
        assert!(result.get("isError").is_none());
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Queued config update"),
            "text was: {:?}",
            result["content"][0]["text"]
        );

        // Verify the file was written
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&update_path).unwrap()).unwrap();
        assert_eq!(written["font_size"], 14.0);
        assert_eq!(written["custom_shader_enabled"], true);
    }

    // SEC-003: a shader path outside the shaders directory (here, an
    // agent-writable temp file) is rejected before anything is written.
    #[test]
    #[parallel]
    fn test_config_update_rejects_shader_outside_shaders_dir() {
        let dir = tempfile::tempdir().unwrap();
        let shader = dir.path().join("evil.glsl");
        std::fs::write(&shader, "void main() {}").unwrap();
        let update_path = dir.path().join("test-update.json");

        for key in ["custom_shader", "cursor_shader"] {
            let updates = serde_json::json!({ key: shader.to_string_lossy() });
            let result = write_config_updates(&updates, &update_path);
            assert_eq!(
                result["isError"], true,
                "{key} outside shaders dir accepted"
            );
            assert!(
                !update_path.exists(),
                "{key} rejection still wrote the file"
            );
        }
    }

    #[test]
    fn test_success_response_format() {
        let resp = success_response(
            id_from_value(&serde_json::Value::Number(1.into())),
            serde_json::json!({"ok": true}),
        );
        let json = serde_json::to_value(&resp).unwrap();
        assert_eq!(json["jsonrpc"], "2.0");
        assert_eq!(json["id"], 1);
        assert_eq!(json["result"]["ok"], true);
        assert!(json.get("error").is_none());
    }

    #[test]
    fn test_method_not_found_response() {
        let resp = method_not_found(
            id_from_value(&serde_json::Value::Number(5.into())),
            "bogus/method",
        );
        let json = serde_json::to_value(&resp).unwrap();
        assert_eq!(json["jsonrpc"], "2.0");
        assert_eq!(json["id"], 5);
        assert_eq!(json["error"]["code"], -32601);
        assert!(
            json["error"]["message"]
                .as_str()
                .unwrap()
                .contains("bogus/method")
        );
    }

    #[test]
    fn test_parse_error_response() {
        let resp = parse_error();
        let json = serde_json::to_value(&resp).unwrap();
        assert_eq!(json["jsonrpc"], "2.0");
        assert!(json["id"].is_null());
        assert_eq!(json["error"]["code"], -32700);
    }

    #[test]
    #[serial]
    fn test_config_update_path_env_override_and_default() {
        // Test env var override
        //
        // SAFETY: the required invariant is that **no other thread reads any
        // environment variable** for the duration of this test. It is not that the
        // key is unique: glibc's `setenv` can reallocate and free the `environ`
        // array, so a concurrent `getenv` on a completely unrelated name — inside
        // libc, a dependency, or std itself — can read freed memory. The hazard is
        // the shared array, not the key.
        //
        // `#[serial]` is what establishes the invariant. It excludes the other
        // `#[serial]` tests here and every `#[parallel]` test in this module (the
        // `tempfile::tempdir()` callers, which reach `std::env::temp_dir()`).
        // Removing either attribute reintroduces the race.
        unsafe {
            std::env::set_var(CONFIG_UPDATE_PATH_ENV, "/tmp/test-par-term-update.json");
        }
        let path = config_update_path();
        assert_eq!(path, PathBuf::from("/tmp/test-par-term-update.json"));

        // Test default path (env var unset)
        // SAFETY: see set_var comment above — `remove_var` mutates the same array.
        unsafe {
            std::env::remove_var(CONFIG_UPDATE_PATH_ENV);
        }
        let path = config_update_path();
        let path_str = path.to_str().unwrap();
        assert!(
            path_str.contains("par-term"),
            "Expected path to contain 'par-term', got: {path_str}"
        );
        assert!(
            path_str.ends_with(CONFIG_UPDATE_FILENAME),
            "Expected path to end with '{CONFIG_UPDATE_FILENAME}', got: {path_str}"
        );
    }

    #[test]
    #[serial]
    fn test_shader_diagnostics_paths_env_override_and_default() {
        // SAFETY: `#[serial]` guarantees no other thread reads any environment
        // variable while this test mutates `environ`. See
        // `test_config_update_path_env_override_and_default` for why key
        // uniqueness is not the relevant invariant.
        unsafe {
            std::env::set_var(
                SHADER_DIAGNOSTICS_REQUEST_PATH_ENV,
                "/tmp/test-par-term-shader-diag-req.json",
            );
            std::env::set_var(
                SHADER_DIAGNOSTICS_RESPONSE_PATH_ENV,
                "/tmp/test-par-term-shader-diag-resp.json",
            );
        }
        assert_eq!(
            shader_diagnostics_request_path(),
            PathBuf::from("/tmp/test-par-term-shader-diag-req.json")
        );
        assert_eq!(
            shader_diagnostics_response_path(),
            PathBuf::from("/tmp/test-par-term-shader-diag-resp.json")
        );

        // SAFETY: see set_var comment above — `remove_var` mutates the same array.
        unsafe {
            std::env::remove_var(SHADER_DIAGNOSTICS_REQUEST_PATH_ENV);
            std::env::remove_var(SHADER_DIAGNOSTICS_RESPONSE_PATH_ENV);
        }
        assert!(
            shader_diagnostics_request_path()
                .to_string_lossy()
                .ends_with(SHADER_DIAGNOSTICS_REQUEST_FILENAME)
        );
        assert!(
            shader_diagnostics_response_path()
                .to_string_lossy()
                .ends_with(SHADER_DIAGNOSTICS_RESPONSE_FILENAME)
        );
    }

    #[test]
    fn test_diagnostics_tool_result_includes_shader_errors_and_paths() {
        let response = ShaderDiagnosticsResponse {
            request_id: "req-1".to_string(),
            ok: true,
            error: None,
            diagnostics: Some(ShaderDiagnostics {
                background: ShaderDiagnosticsEntry {
                    shader: Some("bad.glsl".to_string()),
                    enabled: true,
                    last_error: Some("naga validation failed".to_string()),
                    wgsl_path: Some("/tmp/par_term_bad_shader.wgsl".to_string()),
                },
                cursor: ShaderDiagnosticsEntry {
                    shader: None,
                    enabled: false,
                    last_error: None,
                    wgsl_path: None,
                },
                shaders_dir: "/Users/example/.config/par-term/shaders".to_string(),
                wrapped_glsl_path: "/tmp/par_term_debug_wrapped.glsl".to_string(),
            }),
        };

        let result = diagnostics_tool_result(response);

        assert!(result.get("isError").is_none());
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("bad.glsl"));
        assert!(text.contains("naga validation failed"));
        assert!(text.contains("/tmp/par_term_bad_shader.wgsl"));
        assert!(text.contains("shader_diagnostics"));
    }

    #[test]
    #[serial]
    fn test_screenshot_paths_env_override_and_default() {
        // SAFETY: `#[serial]` guarantees no other thread reads any environment
        // variable while this test mutates `environ`. See
        // `test_config_update_path_env_override_and_default` for why key
        // uniqueness is not the relevant invariant.
        unsafe {
            std::env::set_var(
                SCREENSHOT_REQUEST_PATH_ENV,
                "/tmp/test-par-term-shot-req.json",
            );
            std::env::set_var(
                SCREENSHOT_RESPONSE_PATH_ENV,
                "/tmp/test-par-term-shot-resp.json",
            );
        }
        assert_eq!(
            screenshot_request_path(),
            PathBuf::from("/tmp/test-par-term-shot-req.json")
        );
        assert_eq!(
            screenshot_response_path(),
            PathBuf::from("/tmp/test-par-term-shot-resp.json")
        );

        // SAFETY: see set_var comment above — `remove_var` mutates the same array.
        unsafe {
            std::env::remove_var(SCREENSHOT_REQUEST_PATH_ENV);
            std::env::remove_var(SCREENSHOT_RESPONSE_PATH_ENV);
        }
        assert!(
            screenshot_request_path()
                .to_string_lossy()
                .ends_with(SCREENSHOT_REQUEST_FILENAME)
        );
        assert!(
            screenshot_response_path()
                .to_string_lossy()
                .ends_with(SCREENSHOT_RESPONSE_FILENAME)
        );
    }

    #[test]
    fn test_image_tool_result_from_file_missing() {
        let result = image_tool_result_from_file(std::path::Path::new(
            "/tmp/does-not-exist-terminal-screenshot.png",
        ));
        assert_eq!(result["isError"], true);
    }

    #[test]
    fn test_incoming_message_notification() {
        let msg: IncomingMessage =
            serde_json::from_str(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .unwrap();
        assert!(msg.id.is_none());
        assert_eq!(msg.method.as_deref(), Some("notifications/initialized"));
    }

    #[test]
    fn test_incoming_message_request() {
        let msg: IncomingMessage =
            serde_json::from_str(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
                .unwrap();
        assert!(msg.id.is_some());
        assert_eq!(msg.method.as_deref(), Some("initialize"));
    }

    #[cfg(unix)]
    #[test]
    #[parallel]
    fn test_set_ipc_file_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ipc-test.json");
        std::fs::write(&path, "{}").unwrap();

        set_ipc_file_permissions(&path).unwrap();

        let metadata = std::fs::metadata(&path).unwrap();
        let mode = metadata.permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "IPC file should have mode 0o600, got {mode:#o}"
        );
    }

    #[cfg(unix)]
    #[test]
    #[parallel]
    fn test_write_config_updates_sets_restrictive_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let update_path = dir.path().join("config-update.json");

        let updates = serde_json::json!({"font_size": 14.0});
        let result = write_config_updates(&updates, &update_path);
        assert!(result.get("isError").is_none(), "Expected success result");

        let metadata = std::fs::metadata(&update_path).unwrap();
        let mode = metadata.permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "Config update IPC file should have mode 0o600, got {mode:#o}"
        );
    }

    #[cfg(unix)]
    #[test]
    #[parallel]
    fn test_write_json_atomic_sets_restrictive_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("atomic-test.json");

        let payload = serde_json::json!({"request_id": "test-123"});
        write_json_atomic(&payload, &path).unwrap();

        let metadata = std::fs::metadata(&path).unwrap();
        let mode = metadata.permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "Atomically written IPC file should have mode 0o600, got {mode:#o}"
        );
    }

    #[test]
    #[parallel]
    fn test_ipc_errors_are_typed() {
        let dir = tempfile::tempdir().unwrap();

        let missing = dir.path().join("missing.json");
        assert!(matches!(
            ipc::try_read_screenshot_response(&missing),
            Ok(None)
        ));

        let garbage = dir.path().join("garbage.json");
        std::fs::write(&garbage, "not json").unwrap();
        match ipc::try_read_shader_diagnostics_response(&garbage) {
            Err(IpcError::ParseResponse { path, .. }) => assert_eq!(path, garbage),
            other => panic!("expected ParseResponse, got {other:?}"),
        }

        // A regular file as the parent makes directory creation fail.
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, "").unwrap();
        let target = blocker.join("sub").join("out.json");
        match write_json_atomic(&serde_json::json!({}), &target) {
            Err(IpcError::CreateDir { path, .. }) => assert_eq!(path, blocker.join("sub")),
            other => panic!("expected CreateDir, got {other:?}"),
        }
    }
}
