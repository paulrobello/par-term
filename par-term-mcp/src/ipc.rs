//! IPC file path resolution and file helpers.
//!
//! Resolves platform-appropriate paths for config-update and screenshot IPC
//! files, and provides atomic write / restricted-permission helpers used by
//! both the MCP tool handlers and external consumers (e.g. the ACP harness).

pub use crate::error::IpcError;
use crate::{
    CONFIG_UPDATE_FILENAME, CONFIG_UPDATE_PATH_ENV, SCREENSHOT_REQUEST_FILENAME,
    SCREENSHOT_REQUEST_PATH_ENV, SCREENSHOT_RESPONSE_FILENAME, SCREENSHOT_RESPONSE_PATH_ENV,
    SHADER_DIAGNOSTICS_REQUEST_FILENAME, SHADER_DIAGNOSTICS_REQUEST_PATH_ENV,
    SHADER_DIAGNOSTICS_RESPONSE_FILENAME, SHADER_DIAGNOSTICS_RESPONSE_PATH_ENV,
};
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Platform-aware restricted file creation
// ---------------------------------------------------------------------------

/// Open (or create/truncate) a file for writing with owner-only permissions
/// (0o600) on Unix, or default permissions on other platforms.
///
/// # Errors
///
/// Returns the underlying [`std::io::Error`] if the file cannot be opened —
/// for example a missing parent directory or a permission denial.
pub fn open_restricted_write(path: &Path) -> Result<std::fs::File, std::io::Error> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

// ---------------------------------------------------------------------------
// IPC file permission helpers
// ---------------------------------------------------------------------------

/// Set restrictive permissions (owner read/write only) on an IPC file.
///
/// On Unix systems this sets mode 0o600 so that only the file owner can
/// read or write. On non-Unix platforms this is a no-op.
///
/// Prefer `open_restricted_write` for new files to avoid a world-readable
/// race between creation and permission fixup. This helper is retained for
/// fixing permissions on pre-existing files.
///
/// # Errors
///
/// Returns [`IpcError::SetPermissions`] if the permission change fails (Unix
/// only) — for example because `path` does not exist.
#[allow(dead_code)] // No in-crate caller since open_restricted_write took over new-file creation; retained for pre-existing files
pub fn set_ipc_file_permissions(path: &Path) -> Result<(), IpcError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(path, perms).map_err(|source| IpcError::SetPermissions {
            path: path.to_path_buf(),
            source,
        })?;
    }
    #[cfg(not(unix))]
    {
        let _ = path; // suppress unused warning
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// IPC path resolution
// ---------------------------------------------------------------------------

/// Resolve the path where config updates should be written.
///
/// Checks `PAR_TERM_CONFIG_UPDATE_PATH` env var first, then falls back to
/// `~/.config/par-term/.config-update.json`.
pub fn config_update_path() -> PathBuf {
    resolve_ipc_path(CONFIG_UPDATE_PATH_ENV, CONFIG_UPDATE_FILENAME)
}

/// Resolve the path where screenshot requests should be written.
pub fn screenshot_request_path() -> PathBuf {
    resolve_ipc_path(SCREENSHOT_REQUEST_PATH_ENV, SCREENSHOT_REQUEST_FILENAME)
}

/// Resolve the path where screenshot responses should be written.
pub fn screenshot_response_path() -> PathBuf {
    resolve_ipc_path(SCREENSHOT_RESPONSE_PATH_ENV, SCREENSHOT_RESPONSE_FILENAME)
}

/// Resolve the path where shader diagnostics requests should be written.
pub fn shader_diagnostics_request_path() -> PathBuf {
    resolve_ipc_path(
        SHADER_DIAGNOSTICS_REQUEST_PATH_ENV,
        SHADER_DIAGNOSTICS_REQUEST_FILENAME,
    )
}

/// Resolve the path where shader diagnostics responses should be written.
pub fn shader_diagnostics_response_path() -> PathBuf {
    resolve_ipc_path(
        SHADER_DIAGNOSTICS_RESPONSE_PATH_ENV,
        SHADER_DIAGNOSTICS_RESPONSE_FILENAME,
    )
}

/// Resolve a path from env var or default filename under the par-term config dir.
///
/// Uses the same directory logic as `Config::config_dir()` in par-term-config
/// so IPC files are co-located with the app config regardless of platform:
/// - Windows: `%APPDATA%\par-term\`
/// - macOS/Linux: `~/.config/par-term/`
pub fn resolve_ipc_path(env_var: &str, default_filename: &str) -> PathBuf {
    if let Ok(path) = std::env::var(env_var) {
        return PathBuf::from(path);
    }

    // Mirror Config::config_dir() from par-term-config to ensure the same path.
    #[cfg(target_os = "windows")]
    let config_dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("par-term");

    #[cfg(not(target_os = "windows"))]
    let config_dir = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config")
        .join("par-term");

    config_dir.join(default_filename)
}

// ---------------------------------------------------------------------------
// Bounded reads (SEC-018)
// ---------------------------------------------------------------------------

/// Maximum size accepted for an IPC request or response file (SEC-018).
///
/// Requests are tiny JSON objects and responses are one screenshot at most;
/// anything near this bound is hostile or corrupt. Reads stop at
/// `limit + 1` bytes so oversize is detected and the file is rejected whole.
pub const MAX_IPC_FILE_BYTES: usize = 16 * 1024 * 1024;

/// Read a UTF-8 file bounded at `limit + 1` bytes.
///
/// # Errors
///
/// Returns [`IpcError::TooLarge`] when the file is longer than `limit`
/// bytes and the underlying [`std::io::Error`] when it cannot be read.
pub fn read_bounded(path: &Path, limit: usize) -> Result<String, IpcError> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| IpcError::ReadResponse {
        path: path.to_path_buf(),
        source: e,
    })?;
    let mut buf = Vec::new();
    std::io::Read::by_ref(&mut file)
        .take((limit + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| IpcError::ReadResponse {
            path: path.to_path_buf(),
            source: e,
        })?;
    if buf.len() > limit {
        return Err(IpcError::TooLarge {
            path: path.to_path_buf(),
            limit,
        });
    }
    String::from_utf8(buf).map_err(|e| IpcError::ReadResponse {
        path: path.to_path_buf(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
    })
}

// ---------------------------------------------------------------------------
// Atomic write helper
// ---------------------------------------------------------------------------

/// Atomically write a JSON payload to a path.
///
/// Creates parent directories if needed, writes to a `.json.tmp` temp file
/// with restricted permissions, then renames into place.
///
/// # Errors
///
/// Returns [`IpcError::CreateDir`], [`IpcError::Serialize`],
/// [`IpcError::WriteTemp`], or [`IpcError::Rename`] for the step that failed.
/// On a rename failure the temp file is removed before returning.
pub fn write_json_atomic<T: Serialize>(payload: &T, path: &Path) -> Result<(), IpcError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| IpcError::CreateDir {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let temp_path = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(payload).map_err(IpcError::Serialize)?;
    // Create temp file with restricted permissions from creation (0o600 on Unix)
    open_restricted_write(&temp_path)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|source| IpcError::WriteTemp {
            path: temp_path.clone(),
            source,
        })?;
    std::fs::rename(&temp_path, path).map_err(|source| {
        let _ = std::fs::remove_file(&temp_path);
        IpcError::Rename {
            path: path.to_path_buf(),
            source,
        }
    })?;

    Ok(())
}

// ---------------------------------------------------------------------------
// Screenshot response reader
// ---------------------------------------------------------------------------

/// Read and parse a screenshot response file, returning `None` for empty files.
///
/// A missing file is also `Ok(None)`: the GUI app has not answered yet.
///
/// # Errors
///
/// Returns [`IpcError::ReadResponse`] if the file exists but cannot be read,
/// or [`IpcError::ParseResponse`] if its contents are not a valid
/// [`crate::TerminalScreenshotResponse`].
pub fn try_read_screenshot_response(
    path: &Path,
) -> Result<Option<crate::TerminalScreenshotResponse>, IpcError> {
    try_read_json_response(path)
}

/// Read and parse a shader diagnostics response file, returning `None` for empty files.
///
/// A missing file is also `Ok(None)`: the GUI app has not answered yet.
///
/// # Errors
///
/// Returns [`IpcError::ReadResponse`] if the file exists but cannot be read,
/// or [`IpcError::ParseResponse`] if its contents are not a valid
/// [`crate::ShaderDiagnosticsResponse`].
pub fn try_read_shader_diagnostics_response(
    path: &Path,
) -> Result<Option<crate::ShaderDiagnosticsResponse>, IpcError> {
    try_read_json_response(path)
}

fn try_read_json_response<T>(path: &Path) -> Result<Option<T>, IpcError>
where
    T: serde::de::DeserializeOwned,
{
    let content = match read_bounded(path, MAX_IPC_FILE_BYTES) {
        Ok(c) => c,
        Err(IpcError::ReadResponse { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            return Ok(None);
        }
        Err(IpcError::TooLarge { path, limit }) => {
            log::warn!(
                "SEC-018: rejecting oversized IPC response file {} (>{limit} bytes)",
                path.display()
            );
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    if content.trim().is_empty() {
        return Ok(None);
    }
    let resp = serde_json::from_str::<T>(&content).map_err(|source| IpcError::ParseResponse {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(Some(resp))
}

#[cfg(test)]
mod sec018_tests {
    use super::*;

    /// SEC-018: a file inside the limit reads back whole.
    #[test]
    fn read_bounded_accepts_files_within_the_limit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("small.json");
        std::fs::write(&path, r#"{"ok":true}"#).expect("write");
        let content = read_bounded(&path, MAX_IPC_FILE_BYTES).expect("read");
        assert_eq!(content, r#"{"ok":true}"#);
    }

    /// SEC-018: reading stops at limit + 1 bytes and the file is rejected
    /// whole rather than silently truncated.
    #[test]
    fn read_bounded_rejects_oversized_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("big.json");
        let limit = 1024;
        std::fs::write(&path, vec![b'a'; limit + 1]).expect("write");
        match read_bounded(&path, limit) {
            Err(IpcError::TooLarge {
                limit: reported, ..
            }) => assert_eq!(reported, limit),
            other => panic!("expected TooLarge, got {:?}", other.map(|_| ())),
        }
        // Exactly the limit is accepted.
        std::fs::write(&path, vec![b'a'; limit]).expect("write");
        assert!(read_bounded(&path, limit).is_ok());
    }

    /// SEC-018: a missing file reports NotFound so callers can treat it as
    /// "no answer yet".
    #[test]
    fn read_bounded_reports_missing_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("absent.json");
        let err = read_bounded(&path, 1024).expect_err("missing file");
        match err {
            IpcError::ReadResponse { source, .. } => {
                assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
            }
            other => panic!("expected ReadResponse, got {other}"),
        }
    }
}
