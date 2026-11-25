//! Settings UI for par-term terminal emulator.
//!
//! This crate provides an egui-based settings interface for configuring
//! terminal options at runtime. It is designed to be decoupled from the
//! main terminal implementation through trait interfaces.
//!
//! # ARC-010 — Crate Size Note
//!
//! This crate is ~28,644 lines across ~100 files, making it the largest sub-crate
//! and a compile-time bottleneck. Planned decomposition (deferred — multi-sprint effort):
//!
//!   1. Extract shader editor sub-crate (~5K lines): `par-term-shader-ui`
//!      - shader_editor, shader_dialogs, shader_utils, cursor_shader_editor
//!      - background_tab/shader_settings, background_tab/shader_channel_settings
//!
//!   2. Extract automation UI sub-crate (~3K lines): `par-term-automation-ui`
//!      - automation_tab/*, scripts_tab/*
//!

use par_term_config::{Config, Profile};

/// Callback type for detecting modified bundled shaders.
pub type ShaderDetectModifiedFn = fn() -> Result<Vec<String>, String>;

/// Callback type for running shader lint/readability analysis from Settings.
pub type ShaderLintFn = fn(&std::path::Path, Option<f32>, Option<f32>) -> Result<String, String>;

// Trait interfaces for decoupling from main crate
mod traits;
pub use traits::*;

// Window arrangements (pure data types)
pub mod arrangements;
pub use arrangements::{
    ArrangementId, ArrangementManager, MonitorInfo, TabSnapshot, WindowArrangement, WindowSnapshot,
};

// Shell detection utility
pub mod shell_detection;

// Profile management modal UI
pub mod profile_modal_ui;
pub use profile_modal_ui::{ProfileModalAction, ProfileModalUI};

// Nerd Font integration (font loading + icon presets)
pub mod nerd_font;

// Reorganized settings tabs
pub mod actions_tab;
pub mod advanced_tab;
pub mod ai_inspector_tab;
pub mod appearance_tab;
pub mod automation_tab;
pub mod color_helpers;
#[cfg(test)]
mod consistency_tests;
#[cfg(test)]
mod coverage_tests;
pub mod delete_confirm;
pub mod dependent;
#[cfg(test)]
mod dependent_tests;
#[cfg(test)]
mod docs_tests;
pub mod effects_tab;
pub mod input_tab;
pub mod integrations_tab;
pub mod layout;
#[cfg(test)]
mod layout_tests;
pub mod list_editor;
pub mod live_binding;
#[cfg(test)]
mod nav_tests;
pub mod notifications_tab;
#[cfg(test)]
mod overflow_tests;
pub mod profiles_tab;
pub mod quick_settings;
pub mod reset;
pub mod saved_immediately;
pub mod scripts_tab;
pub mod search;
pub mod section;
pub mod sessions_tab;
pub mod sidebar;
pub mod snippets_tab;
pub mod ssh_tab;
pub mod status_bar_tab;
pub mod terminal_tab;
pub mod units;
pub mod window_tab;

// Internal implementation modules (no longer exposed as standalone tabs)
pub(crate) mod arrangements_tab;
pub use arrangements_tab::ArrangementsTabState;
pub(crate) mod badge_tab;
pub(crate) mod progress_bar_tab;

// Background tab is still needed by effects_tab for delegation
pub mod background_tab;

// Shader editor components (used by background_tab)
mod cursor_shader_editor;
mod shader_dialogs;
mod shader_editor;
mod shader_utils;

// SettingsUI struct and impl
mod settings_ui;
pub use settings_ui::{
    Banner, BannerKind, ClosePromptChoice, Deferred, SettingsUI, collapsed_sections_to_persist,
    configs_equal, deferred_badge,
};

pub use sidebar::{SettingsNav, SettingsTab};

// Re-export types that settings consumers need
pub use par_term_config::{
    self as config, BackgroundImageMode as BgMode, CursorShaderMetadataCache as CursorShaderCache,
    ProfileManager, ProfileSource, ShaderMetadataCache as ShaderCache, Theme, VsyncMode,
};

/// Result of shader editor actions
#[derive(Debug, Clone)]
pub struct ShaderEditorResult {
    /// New shader source code to compile and apply
    pub source: String,
}

/// Result of cursor shader editor actions
#[derive(Debug, Clone)]
pub struct CursorShaderEditorResult {
    /// New cursor shader source code to compile and apply
    pub source: String,
}

/// Result of processing a settings window event.
///
/// This enum bridges the settings UI crate with the main application.
/// The main application processes these actions after events are handled
/// by the settings window.
#[derive(Debug, Clone)]
pub enum SettingsWindowAction {
    /// No action needed
    None,
    /// Close the settings window
    Close,
    /// Apply config changes to terminal windows (live update)
    ApplyConfig(Config),
    /// Save config to disk
    SaveConfig(Config),
    /// Apply background shader from editor
    ApplyShader(ShaderEditorResult),
    /// Apply cursor shader from editor
    ApplyCursorShader(CursorShaderEditorResult),
    /// Send a test notification to verify permissions
    TestNotification,
    /// Save profiles from inline editor to all windows
    SaveProfiles(Vec<Profile>),
    /// Start a coprocess by config index on the active tab
    StartCoprocess(usize),
    /// Stop a coprocess by config index on the active tab
    StopCoprocess(usize),
    /// Start a script by config index on the active tab
    StartScript(usize),
    /// Stop a script by config index on the active tab
    StopScript(usize),
    /// Open the debug log file in the system's default editor/viewer
    OpenLogFile,
    /// Save the current window layout as an arrangement
    SaveArrangement(String),
    /// Restore a saved window arrangement
    RestoreArrangement(ArrangementId),
    /// Delete a saved window arrangement
    DeleteArrangement(ArrangementId),
    /// Rename a saved window arrangement
    RenameArrangement(ArrangementId, String),
    /// Move a saved window arrangement one position up in the list
    MoveArrangementUp(ArrangementId),
    /// Move a saved window arrangement one position down in the list
    MoveArrangementDown(ArrangementId),
    /// Replace a saved window arrangement with the current window layout
    ReplaceArrangement(ArrangementId),
    /// User requested an immediate update check
    ForceUpdateCheck,
    /// User requested to install the available update
    InstallUpdate(String),
    /// Flash pane indices on the terminal window
    IdentifyPanes,
    /// Install shell integration for the detected shell
    InstallShellIntegration,
    /// Uninstall shell integration from all shells
    UninstallShellIntegration,
    /// Assistant prompt library changed; terminal windows should reload prompt menus
    AssistantPromptsChanged,
}

/// Lightweight information about a saved arrangement (used by trait interface).
#[derive(Debug, Clone)]
pub struct ArrangementInfo {
    /// Unique identifier
    pub id: ArrangementId,
    /// Display name
    pub name: String,
    /// Number of windows in the arrangement
    pub window_count: usize,
}

/// Result of a plugin git operation (add / update fetch / apply / remove),
/// produced on the background thread and polled by the Plugins section.
#[derive(Debug, Clone)]
pub enum PluginGitOutcome {
    /// Operation finished; the line is shown in the Plugins section.
    Done(String),
    /// A fetched update awaiting review: the section shows the diff and an
    /// Apply button before anything fast-forwards.
    UpdateReady {
        /// Plugin id the preview belongs to.
        id: String,
        /// Fetched head, current head, and the diff between them.
        preview: par_term_scripting::plugin_git::UpdatePreview,
    },
}

/// Result of a shader installation operation.
#[derive(Debug, Clone)]
pub struct ShaderInstallResult {
    /// Number of shaders installed
    pub installed: usize,
    /// Number of shaders skipped (unchanged)
    pub skipped: usize,
    /// Number of obsolete shaders removed
    pub removed: usize,
    /// The release the files were compared against (QA-024), shown in the
    /// status line so a skip-only result names what was compared. `None`
    /// when the release listing carried no tag.
    pub release_tag: Option<String>,
}

/// Result of a shader uninstallation operation.
#[derive(Debug, Clone)]
pub struct ShaderUninstallResult {
    /// Number of shaders removed
    pub removed: usize,
    /// Number of modified shaders kept
    pub kept: usize,
    /// Whether confirmation is needed for modified files
    pub needs_confirmation: bool,
}

/// Result of shell integration installation.
#[derive(Debug, Clone)]
pub struct ShellIntegrationInstallResult {
    /// Shell type that was configured
    pub shell: String,
    /// Path to the integration script
    pub script_path: String,
    /// RC file that was modified
    pub rc_file: String,
    /// Whether a shell restart is needed
    pub needs_restart: bool,
}

/// Result of shell integration uninstallation.
#[derive(Debug, Clone)]
pub struct ShellIntegrationUninstallResult {
    /// Whether rc files were cleaned
    pub cleaned: bool,
    /// Whether manual intervention is needed
    pub needs_manual: bool,
    /// Number of integration scripts removed
    pub scripts_removed: usize,
}

/// Result of a self-update operation.
#[derive(Debug, Clone)]
pub struct UpdateResult {
    /// Old version before the update
    pub old_version: String,
    /// New version after the update
    pub new_version: String,
    /// Path where the binary was installed
    pub install_path: String,
    /// Whether a restart is needed
    pub needs_restart: bool,
}

/// Installation type detected for the running binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallationType {
    /// Installed via Homebrew
    Homebrew,
    /// Installed via `cargo install`
    CargoInstall,
    /// Running from a macOS .app bundle
    MacOSBundle,
    /// Standalone binary
    StandaloneBinary,
}

/// Result of an update check.
#[derive(Debug, Clone)]
pub enum UpdateCheckResult {
    /// No update available, up to date
    UpToDate,
    /// An update is available
    UpdateAvailable(UpdateCheckInfo),
    /// Update checking is disabled
    Disabled,
    /// Check was skipped (cooldown not elapsed)
    Skipped,
    /// Error occurred during check
    Error(String),
}

/// Information about an available update.
#[derive(Debug, Clone)]
pub struct UpdateCheckInfo {
    /// Version string (e.g., "0.16.0")
    pub version: String,
    /// Release notes/changelog
    pub release_notes: Option<String>,
    /// URL to release page
    pub release_url: String,
    /// When the release was published
    pub published_at: Option<String>,
}

/// Format a timestamp string for display in the UI.
pub fn format_timestamp(timestamp: &str) -> String {
    // Parse as Timestamp (plain RFC3339 offsets like chrono's "+00:00" are
    // accepted; ZonedDateTime::parse would demand a [tz] annotation and fail
    // on every chrono-era stored string). Timestamp renders in UTC, matching
    // what chrono showed for the app's stored UTC stamps.
    match timestamp.parse::<jiff::Timestamp>() {
        Ok(ts) => ts.strftime("%Y-%m-%d %H:%M").to_string(),
        Err(_) => timestamp.to_string(),
    }
}

/// Get the path to the debug log file.
///
/// Must stay in sync with the writer in the root crate (`src/debug.rs`), which
/// resolves the same `std::env::temp_dir()` location — `$TMPDIR` on macOS
/// (a `/var/folders/…` path), `/tmp` on Linux, `%TEMP%` on Windows.
pub fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("par_term_debug.log")
}
