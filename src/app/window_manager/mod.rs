//! Multi-window manager for the terminal emulator
//!
//! This module contains `WindowManager`, which coordinates multiple terminal windows,
//! handles the native menu system, and manages shared resources.
//!
//! The implementation is split across sub-modules for clarity:
//! - `cli_timer`             — timing-based CLI options (exit-after, screenshot, command send)
//! - `update_checker`        — periodic/forced update checks and desktop notifications
//! - `window_close`          — window teardown and resource reaping
//! - `window_lifecycle`      — window creation and monitor positioning
//! - `window_session`        — session save/restore and arranged-window creation
//! - `menu_actions`          — native menu event dispatch
//! - `menu_sync`             — menu rebuild on binding changes and live menu state (UX.md MN2/MN3)
//! - `settings_actions`     — settings window open/close, event routing, and live config propagation (R-27)
//! - `coprocess`             — coprocess start/stop and state sync to settings UI
//! - `scripting`             — script start/stop and state sync to settings UI
//! - `arrangements`          — save/restore/manage window arrangements
//! - `config_propagation`    — apply config changes from settings to all windows
//! - `config_renderer_apply` — renderer-specific settings application (split from config_propagation)

mod arrangements;
mod cli_timer;
mod config_propagation;
mod config_renderer_apply;
mod coprocess;
mod menu_actions;
mod menu_sync;
#[cfg(test)]
mod menu_sync_tests;
mod profile_windows;
mod scripting;
mod settings_actions;
mod settings_persistence;
mod tree_picker;
#[cfg(all(test, feature = "mux", unix))]
mod tree_picker_tests;
mod update_checker;
mod window_close;
mod window_lifecycle;
mod window_session;
mod window_switch;

use crate::app::window_state::WindowState;
use crate::arrangements::ArrangementManager;
use crate::cli::RuntimeOptions;
use crate::config::Config;
use crate::menu::MenuManager;
use crate::settings_window::SettingsWindow;
use arc_swap::ArcSwap;
use par_term_update::update_checker::{UpdateCheckResult, UpdateChecker};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Instant;
use tokio::runtime::Runtime;
use winit::window::WindowId;

/// Destination for a `move_tab` operation.
///
/// `NewWindow` → spawn a fresh par-term window and insert the transferred tab as its only tab.
/// `ExistingWindow(WindowId)` → append the transferred tab to an already-open window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoveDestination {
    NewWindow,
    ExistingWindow(WindowId),
}

/// A request to move a tab, stashed on `WindowState::overlay_state` from the
/// per-window action handler and drained by `WindowManager::about_to_wait`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MoveTabRequest {
    pub(crate) tab_id: crate::tab::TabId,
    pub(crate) destination: MoveDestination,
}

/// Manages multiple terminal windows and shared resources
pub(crate) struct WindowManager {
    /// Per-window state indexed by window ID
    pub(crate) windows: HashMap<WindowId, WindowState>,
    move_tab_labels: Vec<(WindowId, usize, String)>,
    pub(crate) workflow_proxy:
        Option<super::input_events::snippet_actions::workflow::WorkflowProxy>,
    /// Native menu manager
    pub(crate) menu: Option<MenuManager>,
    /// Shared configuration (QA-001: ArcSwap for atomic config swaps across windows)
    pub(crate) config: ArcSwap<Config>,
    /// Shared async runtime
    pub(crate) runtime: Arc<Runtime>,
    /// Flag to indicate if app should exit
    pub(crate) should_exit: bool,
    /// Set once a quit-time session capture has written the full
    /// multi-window state (TW2) — suppresses close_window's
    /// last-window save, which would otherwise overwrite the file with
    /// only the final survivor of the teardown.
    pub(crate) session_saved_for_quit: bool,
    /// The launch-time par-mux auto-attach (UX.md M15) has run.
    pub(crate) mux_auto_attach_done: bool,
    /// Counter for generating unique window IDs during creation
    pending_window_count: usize,
    /// Separate settings window (if open)
    pub(crate) settings_window: Option<SettingsWindow>,
    /// Tab, pages, and search the settings window last showed, restored
    /// when it reopens (UX.md B54)
    pub(crate) settings_nav: Option<par_term_settings_ui::SettingsNav>,
    /// ARC-022: one process-wide watcher for config.yaml, serving every
    /// window; created here, and re-created by `write_config` when config.yaml
    /// appears for the first time. The own-write echo guard lives in
    /// `par_term_config::watcher`, where every config writer records its text.
    pub(crate) config_watcher: Option<par_term_config::watcher::ConfigWatcher>,
    /// Runtime options from CLI
    pub(crate) runtime_options: RuntimeOptions,
    /// When the app started (for timing-based CLI options)
    pub(crate) start_time: Option<Instant>,
    /// Whether the command has been sent
    pub(crate) command_sent: bool,
    /// Whether the screenshot has been taken
    pub(crate) screenshot_taken: bool,
    /// Update checker for checking GitHub releases. `Arc` so the blocking
    /// `check_now` can run off the main thread via `runtime.spawn_blocking`.
    pub(crate) update_checker: Arc<UpdateChecker>,
    /// Time of next scheduled update check
    pub(crate) next_update_check: Option<Instant>,
    /// Last update check result (for display in settings)
    pub(crate) last_update_result: Option<UpdateCheckResult>,
    /// Delivers update-check results produced off the main thread.
    pub(crate) update_check_tx: mpsc::Sender<update_checker::UpdateCheckOutcome>,
    /// Drained on the main thread each frame to apply completed checks.
    pub(crate) update_check_rx: mpsc::Receiver<update_checker::UpdateCheckOutcome>,
    /// Saved window arrangement manager
    pub(crate) arrangement_manager: ArrangementManager,
    /// ARC-013: the process-wide local-agent roster scan coordinator — one
    /// scan per interval serves every window's roster.
    #[cfg(feature = "mux")]
    pub(crate) roster_scan:
        crate::app::tmux_handler::notifications::local_roster::RosterScanCoordinator,
    /// Whether auto-restore has been attempted this session
    pub(crate) auto_restore_done: bool,
    /// Dynamic profile manager for fetching remote profiles
    pub(crate) dynamic_profile_manager: crate::profile::DynamicProfileManager,
    /// Scripted `--ui-test` run state: per-step records + report destination.
    pub(crate) ui_test: crate::app::ui_test::UiTestRun,
}

impl WindowManager {
    /// Create a new window manager
    pub fn new(config: Config, runtime: Arc<Runtime>, runtime_options: RuntimeOptions) -> Self {
        // Load saved arrangements
        let arrangement_manager = match crate::arrangements::storage::load_arrangements() {
            Ok(manager) => manager,
            Err(e) => {
                log::warn!("Failed to load arrangements: {}", e);
                ArrangementManager::new()
            }
        };

        let mut dynamic_profile_manager = crate::profile::DynamicProfileManager::new();
        if !config.dynamic_profile_sources.is_empty() {
            // Propagate the global `allow_http_profiles` flag into each source so
            // `fetch_profiles_inner` can enforce or relax the HTTPS requirement.
            let mut sources = config.dynamic_profile_sources.clone();
            for src in &mut sources {
                src.allow_http = config.security.allow_http_profiles;
            }
            dynamic_profile_manager.start(&sources, &runtime);
        }

        // Channel for delivering off-thread update-check results back to the
        // main thread (see `check_for_updates`).
        let (update_check_tx, update_check_rx) = mpsc::channel();

        // Captured before `runtime_options` moves into the struct below.
        let ui_test_report_path = runtime_options.ui_test_report.clone();

        Self {
            windows: HashMap::new(),
            move_tab_labels: Vec::new(),
            workflow_proxy: None,
            menu: None,
            config: ArcSwap::from(Arc::new(config)),
            runtime,
            should_exit: false,
            session_saved_for_quit: false,
            mux_auto_attach_done: false,
            pending_window_count: 0,
            settings_window: None,
            settings_nav: None,
            config_watcher: Self::new_config_watcher(),
            runtime_options,
            start_time: None,
            command_sent: false,
            screenshot_taken: false,
            update_checker: Arc::new(UpdateChecker::new(env!("CARGO_PKG_VERSION"))),
            next_update_check: None,
            last_update_result: None,
            update_check_tx,
            update_check_rx,
            arrangement_manager,
            auto_restore_done: false,
            #[cfg(feature = "mux")]
            roster_scan:
                crate::app::tmux_handler::notifications::local_roster::RosterScanCoordinator::new(),
            dynamic_profile_manager,
            ui_test: crate::app::ui_test::UiTestRun {
                report_path: ui_test_report_path,
                records: Vec::new(),
                failed: 0,
                passed: 0,
                captured: std::collections::HashMap::new(),
            },
        }
    }

    /// Get the ID of the currently focused window.
    /// Returns the window with `is_focused == true`, or falls back to the first window if none is focused.
    pub fn get_focused_window_id(&self) -> Option<WindowId> {
        // Find the window that has focus
        for (window_id, window_state) in &self.windows {
            if window_state.focus_state.is_focused {
                return Some(*window_id);
            }
        }
        // Fallback: return the first window if no window claims focus
        self.windows.keys().next().copied()
    }

    /// Get the currently focused window's state.
    ///
    /// Prefer this over `self.windows.values().next()`: `windows` is a `HashMap`,
    /// so iteration order is unspecified and "first entry" picks an arbitrary
    /// window once more than one is open.
    pub fn focused_window(&self) -> Option<&WindowState> {
        let window_id = self.get_focused_window_id()?;
        self.windows.get(&window_id)
    }

    /// Mutable counterpart of [`Self::focused_window`].
    pub fn focused_window_mut(&mut self) -> Option<&mut WindowState> {
        let window_id = self.get_focused_window_id()?;
        self.windows.get_mut(&window_id)
    }
}
