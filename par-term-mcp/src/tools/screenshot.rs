//! Handler for the `terminal_screenshot` MCP tool.
//!
//! Requests a live terminal screenshot from the running par-term app via a
//! file-based IPC handshake, with an optional static fallback image path for
//! non-GUI test harnesses.

use crate::ipc::{
    IpcError, config_update_path, open_restricted_write, screenshot_request_path,
    screenshot_response_path, try_read_screenshot_response, write_json_atomic,
};
use crate::{SCREENSHOT_FALLBACK_PATH_ENV, TerminalScreenshotRequest};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Execute the `terminal_screenshot` tool.
pub fn handle_terminal_screenshot(params: &Value) -> Value {
    // MCP tools/call always includes "arguments", but this tool takes none.
    if let Some(arguments) = params.get("arguments")
        && !arguments.is_object()
    {
        return super::tool_error("'arguments' must be an object");
    }

    if let Ok(fallback) = std::env::var(SCREENSHOT_FALLBACK_PATH_ENV)
        && !fallback.trim().is_empty()
    {
        let path = PathBuf::from(fallback.trim());
        // SEC-003: the env-var fallback path is `fs::read` + base64-returned
        // with no validation; without this gate, pointing it at
        // `~/.ssh/id_rsa` would exfiltrate any readable file as "image" data.
        // Require the canonicalized path to live under the system temp dir
        // or the par-term app data dir.
        if let Err(e) = validate_fallback_path(&path) {
            return super::tool_error(&e.to_string());
        }
        return image_tool_result_from_file(&path);
    }

    let request_path = screenshot_request_path();
    let response_path = screenshot_response_path();

    let request_id = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let request = TerminalScreenshotRequest {
        request_id: request_id.clone(),
    };

    if let Err(e) = write_json_atomic(&request, &request_path) {
        return super::tool_error(&format!("Failed to write screenshot request: {e}"));
    }

    // PT-036: the wait is bounded well under one second. The old 15 s wait
    // stalled agent batches when no app was connected, and the request file
    // then stayed behind as a stale artifact.
    let timeout = Duration::from_millis(800);
    let poll_interval = Duration::from_millis(50);
    let start = Instant::now();
    while start.elapsed() < timeout {
        match try_read_screenshot_response(&response_path) {
            Ok(Some(response)) if response.request_id == request_id => {
                // Clear response file after consuming; use restricted permissions
                // from creation (0o600 on Unix) to avoid a world-readable race.
                let _ = open_restricted_write(&response_path);
                if !response.ok {
                    return super::tool_error(
                        response
                            .error
                            .as_deref()
                            .unwrap_or("Screenshot capture failed"),
                    );
                }
                let mime_type = response
                    .mime_type
                    .unwrap_or_else(|| "image/png".to_string());
                let data_base64 = match response.data_base64 {
                    Some(data) if !data.is_empty() => data,
                    _ => return super::tool_error("Screenshot response missing image data"),
                };
                let width = response.width.unwrap_or(0);
                let height = response.height.unwrap_or(0);
                return serde_json::json!({
                    "content": [
                        {
                            "type": "image",
                            "mimeType": mime_type,
                            "data": data_base64,
                        },
                        {
                            "type": "text",
                            "text": format!("Captured terminal screenshot ({}x{}).", width, height),
                        }
                    ]
                });
            }
            Ok(Some(_other_response)) => {
                // Stale response for a different request ID; keep waiting.
            }
            Ok(None) => {}
            Err(e) => {
                return super::tool_error(&format!("Screenshot response unusable: {e}"));
            }
        }
        std::thread::sleep(poll_interval);
    }

    // PT-036: remove our request so no stale .screenshot-request.json is
    // left behind for a later session to misread.
    let _ = std::fs::remove_file(&request_path);
    super::tool_error(
        "Timed out waiting for a par-term app screenshot response (is a par-term \
         app running with this MCP server attached?)",
    )
}

/// Maximum size accepted for a fallback screenshot image file (SEC-018).
const MAX_FALLBACK_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// Build an MCP image tool result from an existing image file.
///
/// SEC-018: the file size is checked before reading; anything larger than
/// [`MAX_FALLBACK_IMAGE_BYTES`] is refused instead of being loaded (and
/// base64-doubled) into memory.
pub fn image_tool_result_from_file(path: &std::path::Path) -> Value {
    let size = match std::fs::metadata(path) {
        Ok(m) => m.len(),
        Err(e) => {
            return super::tool_error(&format!(
                "Failed to stat fallback screenshot {}: {e}",
                path.display()
            ));
        }
    };
    if size > MAX_FALLBACK_IMAGE_BYTES {
        return super::tool_error(&format!(
            "Fallback screenshot {} is {} bytes, over the {}-byte limit",
            path.display(),
            size,
            MAX_FALLBACK_IMAGE_BYTES
        ));
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            return super::tool_error(&format!(
                "Failed to read fallback screenshot {}: {e}",
                path.display()
            ));
        }
    };
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    serde_json::json!({
        "content": [
            {
                "type": "image",
                "mimeType": "image/png",
                "data": data
            },
            {
                "type": "text",
                "text": format!("Provided fallback terminal screenshot from {}.", path.display())
            }
        ]
    })
}

/// Allowed root directories for the screenshot fallback path (SEC-003).
///
/// The fallback path is read and base64-returned to the caller; without an
/// allowlist it would exfiltrate any readable file (e.g. `~/.ssh/id_rsa`).
/// Allowed roots are the system temp directory (where the ACP harness writes
/// test screenshots) and the par-term app data directory (where the GUI app
/// writes IPC files).
fn fallback_path_allowed_roots() -> Vec<PathBuf> {
    let mut roots = vec![std::env::temp_dir()];
    if let Some(parent) = screenshot_response_path().parent() {
        roots.push(parent.to_path_buf());
    }
    if let Some(parent) = config_update_path().parent() {
        roots.push(parent.to_path_buf());
    }
    roots
}

/// Validate that the fallback screenshot path is under an allowlisted root
/// (SEC-003). Canonicalizes the path (resolving symlinks) and requires it to
/// start with one of [`fallback_path_allowed_roots`].
fn validate_fallback_path(path: &Path) -> Result<(), IpcError> {
    let canonical = path
        .canonicalize()
        .map_err(|source| IpcError::FallbackPathUnresolved {
            path: path.to_path_buf(),
            source,
        })?;
    for root in fallback_path_allowed_roots() {
        // The root itself may not exist on this system; only compare against
        // canonicalizable roots. If a root doesn't canonicalize, fall back to
        // its lexical form so a missing dir doesn't weaken the allowlist.
        let canonical_root = root.canonicalize().unwrap_or(root);
        if canonical.starts_with(&canonical_root) {
            return Ok(());
        }
    }
    Err(IpcError::FallbackPathOutsideRoots { path: canonical })
}

#[cfg(test)]
mod pt036_tests {
    use super::*;
    use serial_test::{parallel, serial};

    /// PT-036: with no app answering, the tool replies within ~1 s and does
    /// not leave the request file behind. Env-var paths isolate the run from
    /// the real `~/.config/par-term` IPC files.
    #[test]
    #[serial]
    fn pt036_timeout_is_bounded_and_request_file_removed() {
        let dir = tempfile::tempdir().unwrap();
        let req = dir.path().join("shot-req.json");
        let resp = dir.path().join("shot-resp.json");
        // SAFETY: `#[serial]` guarantees no concurrent test reads these keys.
        unsafe {
            std::env::set_var(crate::SCREENSHOT_REQUEST_PATH_ENV, &req);
            std::env::set_var(crate::SCREENSHOT_RESPONSE_PATH_ENV, &resp);
        }

        let start = std::time::Instant::now();
        let result = handle_terminal_screenshot(&serde_json::json!({}));
        let elapsed = start.elapsed();

        // SAFETY: see set_var above.
        unsafe {
            std::env::remove_var(crate::SCREENSHOT_REQUEST_PATH_ENV);
            std::env::remove_var(crate::SCREENSHOT_RESPONSE_PATH_ENV);
        }

        assert_eq!(result["isError"], true);
        assert!(
            elapsed < Duration::from_millis(1500),
            "screenshot wait took {elapsed:?}, expected under 1.5 s"
        );
        assert!(
            !req.exists(),
            "stale request file left behind after timeout"
        );
    }

    /// PT-036 (parallel variant): the fallback path never touches IPC files.
    #[test]
    #[parallel]
    fn pt036_fallback_path_ignores_ipc_files() {
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("img.png");
        std::fs::write(&img, b"\x89PNG\r\n\x1a\n").unwrap();
        let result = image_tool_result_from_file(&img);
        assert!(result.get("isError").is_none());
    }
}
