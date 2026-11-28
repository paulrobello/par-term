use crate::error::{Result, TerminalError};
use crate::scrollback_metadata::ScrollbackMetadata;
use par_term_config::Theme;
use par_term_emu_core_rust::graphics::BudgetStore;
use par_term_emu_core_rust::pty_session::PtySession;
use par_term_emu_core_rust::terminal::{Terminal, TriggerEngine};
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;

/// One refusal by the core's unified untrusted-output memory budget (ENH-062),
/// drained from a terminal: which store hit the budget and how many bytes the
/// refused/evicted allocation accounted for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetRefusal {
    /// Which store the refused allocation targeted
    pub store: BudgetStore,
    /// Bytes the refused/evicted allocation accounted for
    pub bytes: usize,
}

// Re-export clipboard types for use in other modules
pub use par_term_emu_core_rust::terminal::{ClipboardEntry, ClipboardSlot};

pub mod clipboard;
pub mod graphics;
pub mod hyperlinks;
mod input_queue;
pub(crate) mod marker_tracking;
pub mod notification_poll;
pub(crate) mod observers;
pub(crate) mod processes;
pub(crate) mod progress;
pub mod rendering;
pub mod scrollback;
pub mod shell_lifecycle;
pub mod snapshot;
pub mod spawn;
pub(crate) mod terminal_config;
pub(crate) mod tmux_control;
pub(crate) mod triggers;

// Re-export coprocess_env from spawn so existing callers keep working
pub use shell_lifecycle::ShellLifecycleEvent;
pub use spawn::coprocess_env;

/// Terminal manager that wraps the PTY session
pub struct TerminalManager {
    /// The underlying PTY session
    pub(crate) pty_session: Arc<Mutex<PtySession>>,
    /// Terminal dimensions (cols, rows)
    pub(crate) dimensions: (usize, usize),
    /// Color theme for ANSI colors
    pub(crate) theme: Theme,
    /// Scrollback metadata for shell integration markers
    pub(crate) scrollback_metadata: ScrollbackMetadata,
    /// Shell lifecycle marker state machine (OSC 133 tracking).
    pub(crate) marker_tracker: marker_tracking::MarkerTracker,
    /// Graphic IDs and their first-seen timestamps.
    ///
    /// Used by [`graphics::invalidate_overwritten_graphics`] to enforce a
    /// time-based grace period: graphics are immune to dirty-row invalidation
    /// for a short window after first appearing, which survives tmux's
    /// post-command pane redraw without false positives.
    known_graphic_times: Mutex<std::collections::HashMap<u64, std::time::Instant>>,
    /// Scrollback length observed on the previous frame.
    ///
    /// Used by [`graphics::invalidate_overwritten_graphics`] to detect when
    /// the terminal has scrolled.  During scroll the core library repositions
    /// graphics via `adjust_for_scroll_up_with_scrollback()` and marks all
    /// rows dirty — those dirty rows must NOT trigger graphic invalidation.
    prev_scrollback_len: Mutex<usize>,
    /// Cached soft-wrap flags for the most recently rendered viewport.
    pub(crate) wrap_flags_cache: Mutex<Option<(usize, usize, Vec<bool>)>>,
    /// How many write calls pushed bytes INTO this PTY (keystrokes, pastes,
    /// feature writes). The mux-by-default first-tab migration reads it as
    /// a conservative "this shell has been used" sentinel: any nonzero
    /// count keeps the tab local.
    pty_write_calls: std::sync::atomic::AtomicU64,
    input_queue: input_queue::InputQueue,
    /// Generation at which the overwritten-graphics sweep last RAN (ARC-001).
    ///
    /// The per-frame snapshot sweeps only when the generation moved, and
    /// advances this only when the sweep actually acquired the lock — a sweep
    /// that lost the lock retries next frame instead of being deferred to the
    /// next content change.
    last_swept_generation: std::sync::atomic::AtomicU64,
    /// Set whenever input may have queued a notification or a budget
    /// refusal, and cleared by the poll that drained them. The poll returns
    /// before taking the terminal lock while this is clear.
    ///
    /// The core reader sets nothing here: its update generation is an atomic
    /// in the session, so the poll reads that directly. This latch covers the
    /// paths that feed input without a reader (`process_data` and
    /// `process_mux_output`), where that generation only moves under `mux`.
    notification_input_pending: std::sync::atomic::AtomicBool,
    /// Core update generation at the last poll that took the terminal lock.
    last_notification_poll_generation: std::sync::atomic::AtomicU64,
    /// Whether the core event subscription has been narrowed to budget
    /// refusals. It is set once; the old poll re-set it on every iteration.
    budget_subscription_set: std::sync::atomic::AtomicBool,
}

impl TerminalManager {
    /// Create a new terminal manager with the specified dimensions
    ///
    /// Uses a default scrollback of 10,000 lines. No shell is spawned yet; call
    /// one of the `spawn_*` methods afterwards.
    ///
    /// # Errors
    ///
    /// Never returns `Err` — constructing the session allocates only. The
    /// `Result` is kept so the constructor can start failing without a breaking
    /// signature change.
    pub fn new(cols: usize, rows: usize) -> Result<Self> {
        Self::new_with_scrollback(cols, rows, 10000)
    }

    /// Create a new terminal manager with specified dimensions and scrollback size
    ///
    /// # Errors
    ///
    /// Never returns `Err` — see [`Self::new`].
    pub fn new_with_scrollback(cols: usize, rows: usize, scrollback_size: usize) -> Result<Self> {
        log::info!(
            "Creating terminal with dimensions: {}x{}, scrollback: {}",
            cols,
            rows,
            scrollback_size
        );

        let pty_session = PtySession::new(cols, rows, scrollback_size);
        // Core audit SEC-005 flipped OSC 7 cwd tracking to opt-in; par-term's
        // profile auto-switch and semantic-history cwd consumers predate that
        // flip and opt back in at creation, the same embedder adaptation the
        // core's own mux documents for its pane spawn.
        pty_session.with_terminal_mut(|t| t.set_accept_osc7(true));
        let pty_session = Arc::new(Mutex::new(pty_session));

        Ok(Self {
            pty_session,
            dimensions: (cols, rows),
            theme: Theme::default(),
            scrollback_metadata: ScrollbackMetadata::new(),
            marker_tracker: marker_tracking::MarkerTracker::new(),
            known_graphic_times: Mutex::new(std::collections::HashMap::new()),
            prev_scrollback_len: Mutex::new(0),
            wrap_flags_cache: Mutex::new(None),
            pty_write_calls: std::sync::atomic::AtomicU64::new(0),
            input_queue: Default::default(),
            last_swept_generation: std::sync::atomic::AtomicU64::new(0),
            notification_input_pending: std::sync::atomic::AtomicBool::new(false),
            // One less than the core's starting generation, so the first poll
            // is never skipped.
            last_notification_poll_generation: std::sync::atomic::AtomicU64::new(u64::MAX),
            budget_subscription_set: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Set the color theme
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    /// How many write calls pushed bytes into this PTY — the conservative
    /// "this shell has been used" sentinel the mux-by-default first-tab
    /// migration checks before replacing the tab: any nonzero count keeps
    /// the tab local. Keystrokes, pastes, and feature writes (snippets,
    /// keep-alives, initial text) all count; resizes and emulator-side
    /// processing do not.
    pub fn pty_write_count(&self) -> u64 {
        self.pty_write_calls
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Set cell dimensions in pixels for sixel graphics scroll calculations
    pub fn set_cell_dimensions(&self, width: u32, height: u32) {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.set_cell_dimensions(width, height);
    }

    /// Get the terminal content as a string
    ///
    /// # Errors
    ///
    /// Never returns `Err` — the content is read straight out of the in-memory
    /// screen buffer.
    pub fn content(&self) -> Result<String> {
        let pty = self.pty_session.lock();
        Ok(pty.content())
    }

    /// The child's exit code once it has exited (`None` while running or if
    /// no process was ever spawned). Signal deaths surface as a non-zero
    /// code — portable-pty reports 1 for them — so any death this returns
    /// `Some(non-zero)` for is crash-triage material.
    pub fn exit_code_if_dead(&self) -> Option<i32> {
        let mut pty = self.pty_session.lock();
        pty.try_wait().ok().flatten()
    }

    /// Resize the terminal
    ///
    /// # Errors
    ///
    /// Returns an error if the PTY resize ioctl fails — typically because the
    /// PTY has already been closed. `self.dimensions` is only updated on
    /// success.
    pub fn resize(&mut self, cols: usize, rows: usize) -> Result<()> {
        log::info!("Resizing terminal to: {}x{}", cols, rows);

        let mut pty = self.pty_session.lock();
        pty.resize(cols as u16, rows as u16)
            .map_err(TerminalError::Resize)?;

        self.dimensions = (cols, rows);
        Ok(())
    }

    /// Resize the terminal with pixel dimensions
    ///
    /// # Errors
    ///
    /// Returns an error if the PTY resize ioctl fails — typically because the
    /// PTY has already been closed. `self.dimensions` is only updated on
    /// success.
    pub fn resize_with_pixels(
        &mut self,
        cols: usize,
        rows: usize,
        width_px: usize,
        height_px: usize,
    ) -> Result<()> {
        log::info!(
            "Resizing terminal to: {}x{} ({}x{} pixels)",
            cols,
            rows,
            width_px,
            height_px
        );

        let mut pty = self.pty_session.lock();
        pty.resize_with_pixels(cols as u16, rows as u16, width_px as u16, height_px as u16)
            .map_err(TerminalError::Resize)?;

        self.dimensions = (cols, rows);
        Ok(())
    }

    /// Set pixel dimensions for XTWINOPS CSI 14 t query support
    ///
    /// Records the size for reporting only; it does not resize the PTY. Use
    /// [`Self::resize_with_pixels`] for that.
    ///
    /// # Errors
    ///
    /// Never returns `Err` — this only stores the values on the terminal.
    pub fn set_pixel_size(&mut self, width_px: usize, height_px: usize) -> Result<()> {
        let pty = self.pty_session.lock();
        let term_arc = pty.terminal();
        let mut term = term_arc.write();
        term.set_pixel_size(width_px, height_px);
        Ok(())
    }

    /// Get the current terminal dimensions
    pub fn dimensions(&self) -> (usize, usize) {
        self.dimensions
    }

    /// Get a clone of the underlying terminal for direct access
    pub fn terminal(&self) -> Arc<RwLock<Terminal>> {
        let pty = self.pty_session.lock();
        pty.terminal()
    }

    /// Check if the PTY is still running
    pub fn is_running(&self) -> bool {
        let pty = self.pty_session.lock();
        pty.is_running()
    }

    /// OS-confirmed liveness: the reader's flag first, then the child handle.
    ///
    /// A pane's child can die without the reader flag ever flipping (an
    /// abrupt kill can leave the master read erroring in a way the reader
    /// does not treat as fatal), so a poller that only watches the flag never
    /// sees the death. Asks the OS while the flag claims alive.
    pub fn poll_liveness(&self) -> bool {
        let mut pty = self.pty_session.lock();
        pty.poll_running()
    }

    /// Kill the PTY process
    ///
    /// # Errors
    ///
    /// Returns an error if no shell has been spawned on this PTY yet, or if
    /// signalling the child process fails.
    pub fn kill(&mut self) -> Result<()> {
        let mut pty = self.pty_session.lock();
        pty.kill().map_err(TerminalError::Kill)
    }

    /// Get the current bell event count
    pub fn bell_count(&self) -> u64 {
        let pty = self.pty_session.lock();
        pty.bell_count()
    }

    /// Take all pending OSC 9/777 notifications
    pub fn take_notifications(&self) -> Vec<par_term_emu_core_rust::terminal::Notification> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.take_notifications()
    }

    /// Check if there are pending OSC 9/777 notifications
    pub fn has_notifications(&self) -> bool {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.has_notifications()
    }

    /// Take a screenshot of the terminal and save to file
    ///
    /// `format` is matched case-insensitively against `png`, `jpeg`/`jpg`, and
    /// `svg`; an unrecognised value logs a warning and falls back to PNG rather
    /// than failing.
    ///
    /// # Errors
    ///
    /// Returns an error if rendering the screenshot or writing it to `path`
    /// fails — for example a missing parent directory or a permission denial.
    pub fn screenshot_to_file(
        &self,
        path: &std::path::Path,
        format: &str,
        scrollback_lines: usize,
    ) -> Result<()> {
        use par_term_emu_core_rust::screenshot::{ImageFormat, ScreenshotConfig};

        log::info!(
            "Taking screenshot to: {} (format: {}, scrollback: {})",
            path.display(),
            format,
            scrollback_lines
        );

        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();

        let image_format = match format.to_lowercase().as_str() {
            "png" => ImageFormat::Png,
            "jpeg" | "jpg" => ImageFormat::Jpeg,
            "svg" => ImageFormat::Svg,
            _ => {
                log::warn!("Unknown format '{}', defaulting to PNG", format);
                ImageFormat::Png
            }
        };

        let config = ScreenshotConfig {
            format: image_format,
            ..Default::default()
        };

        par_term_emu_core_rust::screenshot::save_terminal(&term, path, config, scrollback_lines)
            .map_err(TerminalError::Screenshot)?;

        log::info!("Screenshot saved successfully");
        Ok(())
    }

    /// Export the entire buffer (scrollback + visible screen) as plain text.
    ///
    /// Trailing spaces are trimmed per line and wrapped lines are joined without
    /// an intervening newline. Used by the "Select All" command to copy the full
    /// terminal contents rather than only the visible viewport.
    pub fn export_text(&self) -> String {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.read();
        term.export_text()
    }

    /// Add a marker to the recording
    pub fn record_marker(&self, label: String) {
        log::debug!("Recording marker: {}", label);
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.record_marker(label);
    }

    /// Export recording to file (asciicast or JSON format)
    ///
    /// `format` is matched case-insensitively; `json` selects the JSON encoder
    /// and anything else falls back to asciicast rather than failing.
    ///
    /// # Errors
    ///
    /// Returns an error if writing `path` fails — for example a missing parent
    /// directory or a permission denial. Serializing the recording itself
    /// cannot fail.
    pub fn export_recording_to_file(
        &self,
        session: &par_term_emu_core_rust::terminal::RecordingSession,
        path: &std::path::Path,
        format: &str,
    ) -> Result<()> {
        log::info!("Exporting recording to {}: {}", format, path.display());
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();

        let content = match format.to_lowercase().as_str() {
            "json" => term.export_json(session),
            "asciicast-v3" => term.export_asciicast_v3(session),
            _ => term.export_asciicast(session),
        };

        std::fs::write(path, content).map_err(TerminalError::recording_export(path))?;
        log::info!("Recording exported successfully");
        Ok(())
    }

    /// Serialize a recording session as asciicast v3 via this manager's
    /// terminal. The core lib's graphics store is crate-internal there, so
    /// this is the public route callers outside `par-term-terminal` use to
    /// reach the graphics-aware v3 export.
    pub fn export_session_asciicast_v3(
        &self,
        session: &par_term_emu_core_rust::terminal::RecordingSession,
    ) -> String {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.export_asciicast_v3(session)
    }

    /// Get current working directory from shell integration (OSC 7)
    pub fn shell_integration_cwd(&self) -> Option<String> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.shell_integration().cwd().map(String::from)
    }

    /// Get last command exit code from shell integration (OSC 133)
    pub fn shell_integration_exit_code(&self) -> Option<i32> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.shell_integration().exit_code()
    }

    /// Get current command from shell integration
    pub fn shell_integration_command(&self) -> Option<String> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.shell_integration().command().map(String::from)
    }

    /// Get hostname from shell integration (OSC 7)
    pub fn shell_integration_hostname(&self) -> Option<String> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.shell_integration().hostname().map(String::from)
    }

    /// Get username from shell integration (OSC 7)
    pub fn shell_integration_username(&self) -> Option<String> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.shell_integration().username().map(String::from)
    }

    /// Poll CWD change events from terminal
    pub fn poll_cwd_events(&self) -> Vec<par_term_emu_core_rust::terminal::CwdChange> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.poll_cwd_events()
    }

    /// Poll trigger action results from the core terminal.
    pub fn poll_action_results(&self) -> Vec<par_term_emu_core_rust::terminal::ActionResult> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        TriggerEngine::poll_action_results(&mut term)
    }

    // === File Transfer Methods ===

    /// Returns payload-free summaries of all in-progress transfers and the
    /// completed ring (SEC-010). The core builds these without copying any
    /// `data` payload, so polling no longer memcpy's in-flight buffers.
    pub fn transfer_summaries(
        &self,
    ) -> par_term_emu_core_rust::terminal::file_transfer::TransferSummaries {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.transfer_summaries()
    }

    /// Removes and returns a completed transfer by its id, or `None` if not found.
    pub fn take_completed_transfer(
        &self,
        id: u64,
    ) -> Option<par_term_emu_core_rust::terminal::file_transfer::FileTransfer> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.take_completed_transfer(id)
    }

    /// Cancels an active file transfer. Returns `true` if the transfer was found and cancelled.
    pub fn cancel_file_transfer(&self, id: u64) -> bool {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.cancel_file_transfer(id)
    }

    /// Sends a chunk of data for an in-progress upload transfer.
    pub fn send_upload_data(&self, data: &[u8]) {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.send_upload_data(data);
    }

    /// Cancels the current in-progress upload.
    pub fn cancel_upload(&self) {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.cancel_upload();
    }

    /// Polls for pending upload path requests from the terminal (e.g. zmodem ZRQINIT).
    pub fn poll_upload_requests(&self) -> Vec<String> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.poll_upload_requests()
    }

    /// Returns user-defined session variables set by shell integration sequences.
    pub fn custom_session_variables(&self) -> std::collections::HashMap<String, String> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.session_variables().custom.clone()
    }

    /// Returns shell integration statistics (prompt counts, CWD changes, etc.).
    pub fn shell_integration_stats(
        &self,
    ) -> par_term_emu_core_rust::terminal::ShellIntegrationStats {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.get_shell_integration_stats()
    }

    /// Get cursor position
    pub fn cursor_position(&self) -> (usize, usize) {
        let pty = self.pty_session.lock();
        pty.cursor_position()
    }

    /// Get cursor style from terminal for rendering
    pub fn cursor_style(&self) -> par_term_emu_core_rust::cursor::CursorStyle {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.cursor().style()
    }

    /// Set cursor style for the terminal
    pub fn set_cursor_style(&mut self, style: par_term_emu_core_rust::cursor::CursorStyle) {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.set_cursor_style(style);
    }

    /// Check if cursor is visible
    pub fn is_cursor_visible(&self) -> bool {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.cursor().visible
    }

    /// Check if mouse tracking is enabled
    pub fn is_mouse_tracking_enabled(&self) -> bool {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        !matches!(
            term.mouse_mode(),
            par_term_emu_core_rust::mouse::MouseMode::Off
        )
    }

    /// Whether the application enabled focus tracking (DECSET 1004) — the
    /// gate for focus-in/out delivery, and for routing those sequences to
    /// a mux pane's daemon instead of a PTY-less mirror.
    pub fn focus_tracking_enabled(&self) -> bool {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        terminal.read().focus_tracking()
    }

    /// Send focus event to PTY if the application has enabled focus tracking (DECSET 1004).
    /// Returns true if the event was sent.
    pub fn report_focus_change(&self, focused: bool) -> bool {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        let data = if focused {
            term.report_focus_in()
        } else {
            term.report_focus_out()
        };
        if !data.is_empty() {
            drop(term);
            drop(terminal);
            drop(pty);
            // Write the focus event sequence to PTY
            if let Err(e) = self.write(&data) {
                log::error!("Failed to write focus event to PTY: {}", e);
                return false;
            }
            true
        } else {
            false
        }
    }

    /// Check if alternate screen is active
    pub fn is_alt_screen_active(&self) -> bool {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.is_alt_screen_active()
    }

    /// Get the modifyOtherKeys mode
    pub fn modify_other_keys_mode(&self) -> u8 {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.modify_other_keys_mode()
    }

    /// Check if application cursor key mode (DECCKM) is enabled.
    pub fn application_cursor(&self) -> bool {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.application_cursor()
    }

    /// Get the terminal title set by OSC 0, 1, or 2 sequences
    pub fn get_title(&self) -> String {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.title().to_string()
    }

    /// Get the current shell integration marker state
    pub fn shell_integration_marker(
        &self,
    ) -> Option<par_term_emu_core_rust::shell_integration::ShellIntegrationMarker> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        term.shell_integration().marker()
    }

    /// Check if a command is currently running based on shell integration
    pub fn is_command_running(&self) -> bool {
        use par_term_emu_core_rust::shell_integration::ShellIntegrationMarker;

        matches!(
            self.shell_integration_marker(),
            Some(ShellIntegrationMarker::CommandExecuted)
        )
    }

    /// Get the name of the currently running command (first word only)
    pub fn get_running_command_name(&self) -> Option<String> {
        if !self.is_command_running() {
            return None;
        }

        self.shell_integration_command().and_then(|cmd| {
            let first_word = cmd.split_whitespace().next()?;
            let name = std::path::Path::new(first_word)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(first_word);
            Some(name.to_string())
        })
    }

    /// Return the PID of the spawned shell/process, if available.
    pub fn get_shell_pid(&self) -> Option<u32> {
        self.pty_session.lock().child_pid()
    }

    /// Check if mouse motion events should be reported
    pub fn should_report_mouse_motion(&self, button_pressed: bool) -> bool {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();

        match term.mouse_mode() {
            par_term_emu_core_rust::mouse::MouseMode::AnyEvent => true,
            par_term_emu_core_rust::mouse::MouseMode::ButtonEvent => button_pressed,
            _ => false,
        }
    }

    /// Send a mouse event to the terminal and get the encoded bytes
    pub fn encode_mouse_event(
        &self,
        button: u8,
        col: usize,
        row: usize,
        pressed: bool,
        modifiers: u8,
    ) -> Vec<u8> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();

        let mouse_event =
            par_term_emu_core_rust::mouse::MouseEvent::new(button, col, row, pressed, modifiers);
        term.report_mouse(mouse_event)
    }

    /// Get the current generation number for dirty tracking
    pub fn update_generation(&self) -> u64 {
        let pty = self.pty_session.lock();
        pty.update_generation()
    }
}

impl Drop for TerminalManager {
    fn drop(&mut self) {
        self.input_queue.invalidate();
        log::info!("Shutting down terminal manager");

        if let Some(mut pty) = self.pty_session.try_lock() {
            if pty.is_running() {
                log::info!("Killing PTY process during shutdown");
                if let Err(e) = pty.kill() {
                    log::warn!("Failed to kill PTY process: {:?}", e);
                }
            }
        } else {
            log::warn!("Could not acquire PTY lock during terminal manager shutdown");
        }

        log::info!("Terminal manager shutdown complete");
    }
}

#[cfg(test)]
mod budget_event_tests {
    use super::*;
    use par_term_emu_core_rust::graphics::BudgetStore;

    /// An over-budget declared transfer refused by the core surfaces exactly
    /// once through `take_budget_events`, and the drain empties the queue.
    #[test]
    fn refused_transfer_surfaces_once_through_take_budget_events() {
        let manager = TerminalManager::new(80, 24).unwrap();
        let oversize = 300 * 1024 * 1024usize;
        let wire = format!("\x1b]1337;MultipartFile=inline=1;size={oversize};name=YQ==\x07");
        manager.process_data(wire.as_bytes());

        let refusals = manager.take_budget_events();
        assert_eq!(refusals.len(), 1, "one refusal expected, got {refusals:?}");
        assert_eq!(refusals[0].store, BudgetStore::Multipart);
        assert_eq!(refusals[0].bytes, oversize);

        assert!(
            manager.take_budget_events().is_empty(),
            "the refusal must be drained by the first take"
        );
    }

    /// Ordinary shell output must not surface as a budget refusal.
    #[test]
    fn ordinary_output_emits_no_budget_events() {
        let manager = TerminalManager::new(80, 24).unwrap();
        manager.process_data(b"plain shell output\r\n");
        assert!(manager.take_budget_events().is_empty());
    }
}
