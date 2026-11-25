//! Config file watcher setup and polling for WindowState.
//!
//! Handles live config reload (YAML changes), config update channel polling,
//! and MCP screenshot request polling.

use crate::app::window_state::WindowState;
use crate::config::Config;
use par_term_mcp::ipc::{MAX_IPC_FILE_BYTES, read_bounded};
use par_term_mcp::{
    SCREENSHOT_REQUEST_FILENAME, SCREENSHOT_RESPONSE_FILENAME, SHADER_DIAGNOSTICS_REQUEST_FILENAME,
    SHADER_DIAGNOSTICS_RESPONSE_FILENAME, ShaderDiagnostics, ShaderDiagnosticsEntry,
    ShaderDiagnosticsRequest, ShaderDiagnosticsResponse,
};

/// Minimum interval between MCP screenshot request arrivals (SEC-004). The
/// per-request approval is the consent gate; this bounds how often the
/// approval dialog can be raised and a capture performed.
const SCREENSHOT_MIN_INTERVAL_SECS: u64 = 1;

/// Serialize `response` and atomically replace `path` (tmp file + rename).
///
/// Used for the MCP screenshot and shader-diagnostics response files.
///
/// # Security (SEC-005)
///
/// `SECURITY.md` promises that Unix IPC files are created with mode `0600`
/// at open time. These responses carry terminal pixels, so the staging file
/// is created through `par_term_mcp::ipc::open_restricted_write` (0600 at
/// creation) under a unique per-write name — the old fixed `.json.tmp` name
/// was predictable and, under a normal umask, world-readable. The final
/// rename replaces the target path atomically rather than writing through
/// it, so a symlink planted at `path` is replaced, not followed.
pub(super) fn write_response_file<T: serde::Serialize>(path: &std::path::Path, response: &T) {
    let Ok(bytes) = serde_json::to_vec_pretty(response) else {
        log::error!(
            "CONFIG: failed to serialize response for {}",
            path.display()
        );
        return;
    };
    write_response_bytes(path, &bytes);
}

/// Atomically replace `path` with pre-serialized bytes through the same
/// restricted staging path as [`write_response_file`].
///
/// Used by the screenshot encode worker handoff: the payload is serialized
/// off the event loop and written here as bytes (SEC-004).
pub(super) fn write_response_bytes(path: &std::path::Path, bytes: &[u8]) {
    let unique = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let tmp = path.with_extension(format!("json.{unique}.tmp"));
    let write = || -> std::io::Result<()> {
        let mut f = par_term_mcp::ipc::open_restricted_write(&tmp)?;
        use std::io::Write as _;
        f.write_all(bytes)?;
        f.sync_all().ok();
        std::fs::rename(&tmp, path)
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&tmp);
        log::error!("CONFIG: failed to write response {}: {}", path.display(), e);
    }
}

impl WindowState {
    /// Initialize the watcher for `.config-update.json` (MCP server config updates).
    ///
    /// The MCP server (spawned by the ACP agent) writes config updates to this
    /// file. We watch it, apply the updates in-memory, and delete it.
    pub(crate) fn init_config_update_watcher(&mut self) {
        let update_path = Config::config_dir().join(".config-update.json");

        // Create the file if it doesn't exist so the watcher can start
        ensure_watch_file(&update_path);

        match crate::config::watcher::ConfigWatcher::new(&update_path, 200) {
            Ok(watcher) => {
                debug_info!("CONFIG", "Config-update watcher initialized");
                self.watcher_state.config_update_watcher = Some(watcher);
            }
            Err(e) => {
                debug_info!(
                    "CONFIG",
                    "Failed to initialize config-update watcher: {}",
                    e
                );
            }
        }
    }

    /// Initialize the watcher for `.screenshot-request.json` (MCP screenshot tool).
    ///
    /// The MCP server writes screenshot requests to this file. We watch it,
    /// capture the current renderer output, write a response to
    /// `.screenshot-response.json`, and clear the request file.
    pub(crate) fn init_screenshot_request_watcher(&mut self) {
        let request_path = Config::config_dir().join(SCREENSHOT_REQUEST_FILENAME);

        ensure_watch_file(&request_path);

        let response_path = Config::config_dir().join(SCREENSHOT_RESPONSE_FILENAME);
        ensure_watch_file(&response_path);

        match crate::config::watcher::ConfigWatcher::new(&request_path, 100) {
            Ok(watcher) => {
                debug_info!("CONFIG", "Screenshot-request watcher initialized");
                self.watcher_state.screenshot_request_watcher = Some(watcher);
            }
            Err(e) => {
                debug_info!(
                    "CONFIG",
                    "Failed to initialize screenshot-request watcher: {}",
                    e
                );
            }
        }
    }

    /// Initialize the watcher for `.shader-diagnostics-request.json` (MCP shader diagnostics tool).
    ///
    /// The MCP server writes diagnostics requests to this file. We watch it,
    /// collect live shader state, write a response to
    /// `.shader-diagnostics-response.json`, and clear the request file.
    pub(crate) fn init_shader_diagnostics_request_watcher(&mut self) {
        let request_path = Config::config_dir().join(SHADER_DIAGNOSTICS_REQUEST_FILENAME);

        ensure_watch_file(&request_path);

        let response_path = Config::config_dir().join(SHADER_DIAGNOSTICS_RESPONSE_FILENAME);
        ensure_watch_file(&response_path);

        match crate::config::watcher::ConfigWatcher::new(&request_path, 100) {
            Ok(watcher) => {
                debug_info!("CONFIG", "Shader-diagnostics-request watcher initialized");
                self.watcher_state.shader_diagnostics_request_watcher = Some(watcher);
            }
            Err(e) => {
                debug_info!(
                    "CONFIG",
                    "Failed to initialize shader-diagnostics-request watcher: {}",
                    e
                );
            }
        }
    }

    /// Check for pending config update file changes (from MCP server).
    ///
    /// When the MCP server writes `.config-update.json`, this reads it,
    /// applies the updates in-memory, saves to disk, and removes the file.
    pub(crate) fn check_config_update_file(&mut self) {
        let Some(watcher) = &self.watcher_state.config_update_watcher else {
            return;
        };
        if watcher.try_recv().is_none() {
            return;
        }

        let update_path = Config::config_dir().join(".config-update.json");
        let content = match read_bounded(&update_path, MAX_IPC_FILE_BYTES) {
            Ok(c) if c.trim().is_empty() => return,
            Ok(c) => c,
            Err(e) => {
                log::warn!("CONFIG: failed to read config-update file: {e}");
                return;
            }
        };

        match serde_json::from_str::<std::collections::HashMap<String, serde_json::Value>>(&content)
        {
            Ok(updates) => {
                log::info!(
                    "CONFIG: applying MCP config update ({} keys): {:?}",
                    updates.len(),
                    updates
                );
                if let Err(e) = self.apply_agent_config_updates(&updates) {
                    log::error!("CONFIG: MCP config update failed: {e}");
                } else {
                    self.render_loop.config_changed_by_agent = true;
                }
                self.focus_state.needs_redraw = true;
            }
            Err(e) => {
                log::error!("CONFIG: invalid JSON in config-update file: {e}");
            }
        }

        // Clear the file so we don't re-process it
        clear_watch_file(&update_path);
    }

    /// Check for pending screenshot request file changes (from MCP server).
    ///
    /// # Security (SEC-004)
    ///
    /// The setting and this arrival path authorize nothing by themselves:
    /// `ai_inspector_agent_screenshot_access` is only a precondition, and a
    /// passing request is registered for a per-request approval dialog bound
    /// to its exact id (`agent_screenshot`). Refusals here are explicit
    /// responses, never silent drops. The lifecycle (approval decision,
    /// replacement/withdrawal, encode result) is advanced by
    /// `poll_screenshot_request`, called first so an occupied slot's state
    /// is current before new arrivals are judged.
    pub(crate) fn check_screenshot_request_file(&mut self) {
        self.poll_screenshot_request();
        let Some(watcher) = &self.watcher_state.screenshot_request_watcher else {
            return;
        };
        if watcher.try_recv().is_none() {
            return;
        }
        let request_path = Config::config_dir().join(SCREENSHOT_REQUEST_FILENAME);
        let Some(request) = super::agent_screenshot::read_request(&request_path) else {
            return;
        };
        // One request at a time: a second arrival while an approval is open
        // or a capture is running is refused explicitly (SEC-004), and the
        // pending request fails closed at its next lifecycle poll because
        // this arrival replaced the request file's contents.
        if self.agent_state.screenshot_request.is_some() {
            self.finish_screenshot_request(
                &request,
                Some("Another screenshot request is awaiting approval."),
            );
            return;
        }
        let now = std::time::Instant::now();
        let reason = if !self
            .config
            .load()
            .ai_inspector
            .ai_inspector_agent_screenshot_access
        {
            Some(
                "Screenshot access is disabled by the user (Settings > Assistant & Agents > Permissions).",
            )
        } else if self
            .focus_state
            .screenshot_last_capture
            .is_some_and(|last| now.duration_since(last).as_secs() < SCREENSHOT_MIN_INTERVAL_SECS)
        {
            Some("Too many screenshot requests; retry after a moment.")
        } else {
            None
        };
        if let Some(reason) = reason {
            self.finish_screenshot_request(&request, Some(reason));
        } else {
            self.focus_state.screenshot_last_capture = Some(now);
            self.request_screenshot_approval(request);
        }
    }

    /// Check for pending shader diagnostics request file changes (from MCP server).
    ///
    /// When the MCP server writes `.shader-diagnostics-request.json`, this captures
    /// active shader state and writes a response to `.shader-diagnostics-response.json`.
    pub(crate) fn check_shader_diagnostics_request_file(&mut self) {
        let Some(watcher) = &self.watcher_state.shader_diagnostics_request_watcher else {
            return;
        };
        if watcher.try_recv().is_none() {
            return;
        }

        let request_path = Config::config_dir().join(SHADER_DIAGNOSTICS_REQUEST_FILENAME);
        let response_path = Config::config_dir().join(SHADER_DIAGNOSTICS_RESPONSE_FILENAME);

        let content = match read_bounded(&request_path, MAX_IPC_FILE_BYTES) {
            Ok(c) if c.trim().is_empty() => return,
            Ok(c) => c,
            Err(e) => {
                log::warn!("ACP shader diagnostics: failed to read request file: {e}");
                return;
            }
        };

        let request = match serde_json::from_str::<ShaderDiagnosticsRequest>(&content) {
            Ok(req) => req,
            Err(e) => {
                log::error!("ACP shader diagnostics: invalid JSON in request file: {e}");
                clear_watch_file(&request_path);
                return;
            }
        };

        let response = self.capture_shader_diagnostics_mcp_response(&request.request_id);

        write_response_file(&response_path, &response);

        // Clear request file so it is processed only once.
        clear_watch_file(&request_path);
    }

    fn capture_shader_diagnostics_mcp_response(
        &self,
        request_id: &str,
    ) -> ShaderDiagnosticsResponse {
        ShaderDiagnosticsResponse {
            request_id: request_id.to_string(),
            ok: true,
            error: None,
            diagnostics: Some(ShaderDiagnostics {
                background: ShaderDiagnosticsEntry {
                    shader: self.config.load().shader.custom_shader.clone(),
                    enabled: self.config.load().shader.custom_shader_enabled,
                    last_error: self.shader_state.background_shader_last_error.clone(),
                    wgsl_path: self
                        .config
                        .load()
                        .shader
                        .custom_shader
                        .as_ref()
                        .map(|name| shader_debug_wgsl_path(name)),
                },
                cursor: ShaderDiagnosticsEntry {
                    shader: self.config.load().shader.cursor_shader.clone(),
                    enabled: self.config.load().shader.cursor_shader_enabled,
                    last_error: self.shader_state.cursor_shader_last_error.clone(),
                    wgsl_path: self
                        .config
                        .load()
                        .shader
                        .cursor_shader
                        .as_ref()
                        .map(|name| shader_debug_wgsl_path(name)),
                },
                shaders_dir: Config::shaders_dir().display().to_string(),
                wrapped_glsl_path: par_term_render::shader_debug::wrapped_glsl_path()
                    .display()
                    .to_string(),
            }),
        }
    }
}

fn shader_debug_wgsl_path(shader_name: &str) -> String {
    par_term_render::shader_debug::transpiled_wgsl_path(shader_name)
        .display()
        .to_string()
}

/// Create an empty watch file (and its directory) so a watcher can attach.
///
/// The file is created owner-only at open time (SEC-005), matching the
/// `SECURITY.md` IPC-file guarantee.
///
/// A failure here surfaces later only as a watcher-init failure, so the
/// root cause is logged at the point it happens.
fn ensure_watch_file(path: &std::path::Path) {
    if path.exists() {
        return;
    }
    if let Some(parent) = path.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        log::warn!(
            "CONFIG: failed to create watch directory {}: {e}",
            parent.display()
        );
    }
    if let Err(e) = par_term_mcp::ipc::open_restricted_write(path) {
        log::warn!(
            "CONFIG: failed to create watch file {}: {e}",
            path.display()
        );
    }
}

/// Truncate a processed request file, keeping it owner-only. If this fails
/// the request stays on disk and is processed again on the next change
/// notification.
pub(super) fn clear_watch_file(path: &std::path::Path) {
    if let Err(e) = par_term_mcp::ipc::open_restricted_write(path) {
        log::warn!(
            "CONFIG: failed to clear processed request file {}: {e}",
            path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SEC-005: GUI-written IPC responses must be staged owner-only and land
    /// owner-only on Unix.
    #[cfg(unix)]
    #[test]
    fn ipc_response_files_are_owner_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(".screenshot-response.json");
        let response = serde_json::json!({"request_id": "sec005", "ok": true});
        write_response_file(&path, &response);

        let contents = std::fs::read_to_string(&path).expect("read back");
        assert!(contents.contains("sec005"));

        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "response file must be 0600");

        // No staging leftovers with the predictable name.
        let staged = path.with_extension("json.tmp");
        assert!(
            !staged.exists(),
            "the old predictable staging name must not be used"
        );
    }

    /// SEC-005: watch files are created owner-only at open time.
    #[cfg(unix)]
    #[test]
    fn watch_files_are_owner_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(".watch-target.json");
        ensure_watch_file(&path);
        assert!(path.exists());

        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "watch file must be 0600");

        clear_watch_file(&path);
        let mode = std::fs::metadata(&path)
            .expect("metadata after clear")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "clearing must keep the file 0600");
        let content = std::fs::read_to_string(&path).expect("read after clear");
        assert!(content.is_empty(), "clear must truncate");
    }
}
