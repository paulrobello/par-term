//! Watcher and observer handles for the window manager.
//!
//! Extracted from `WindowState` as part of the God Object decomposition (ARC-001).

use crate::config::watcher::ConfigWatcher;

/// State for file and request watchers.
///
/// The config.yaml watcher is process-wide on `WindowManager` (ARC-022);
/// these are the per-window MCP request/response protocol files.
#[derive(Default)]
pub(crate) struct WatcherState {
    /// Watcher for `.config-update.json` written by the MCP server
    pub(crate) config_update_watcher: Option<ConfigWatcher>,
    /// Watcher for `.screenshot-request.json` written by the MCP server
    pub(crate) screenshot_request_watcher: Option<ConfigWatcher>,
    /// Watcher for `.shader-diagnostics-request.json` written by the MCP server
    pub(crate) shader_diagnostics_request_watcher: Option<ConfigWatcher>,
}
