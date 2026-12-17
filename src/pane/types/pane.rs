//! `Pane` — a single terminal pane with its own PTY session and display state.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use tokio::runtime::Runtime;
use tokio::sync::RwLock;
use tokio::task::JoinHandle;

use crate::config::Config;
use crate::pane::bell::BellState;
use crate::pane::mouse::MouseState;
use crate::pane::render_cache::RenderCache;
use crate::scroll_state::ScrollState;
use crate::session_logger::{SharedSessionLogger, create_shared_logger};
use crate::tab::{
    apply_login_shell_flag, build_shell_env, configure_terminal_from_config, get_shell_command,
};
use crate::ui_constants::VISUAL_BELL_FLASH_DURATION_MS;
use par_term_terminal::TerminalManager;

use super::bounds::PaneBounds;
use super::common::{PaneBackground, PaneId, RestartState};
use super::launch::LaunchCommand;

/// A single terminal pane with its own state
///
/// # RwLock Strategy
///
/// `terminal` uses `tokio::sync::RwLock` for the same reason as `Tab::terminal`:
/// `TerminalManager` is shared between the async PTY reader task and the sync winit
/// event loop.
///
/// Access rules:
/// - **From async tasks**: `terminal.read().await` or `terminal.write().await`
/// - **From the sync event loop**: `terminal.try_read()` or `terminal.try_write()` for polling;
///   `terminal.blocking_write()` for infrequent user-initiated operations only.
pub struct Pane {
    /// Unique identifier for this pane
    pub id: PaneId,
    /// The terminal session for this pane.
    ///
    /// Uses `tokio::sync::RwLock`. From sync contexts use `.try_read()` or `.try_write()` for
    /// non-blocking access or `.blocking_write()` for user-initiated operations.
    pub terminal: Arc<RwLock<TerminalManager>>,
    /// Scroll state for this pane
    pub scroll_state: ScrollState,
    /// Mouse state for this pane
    pub mouse: MouseState,
    /// Bell state for this pane
    pub bell: BellState,
    /// Render cache for this pane
    pub cache: RenderCache,
    /// Async task for refresh polling
    pub refresh_task: Option<JoinHandle<()>>,
    /// Working directory when pane was created
    pub working_directory: Option<String>,
    /// Last time terminal output (activity) was detected
    pub last_activity_time: std::time::Instant,
    /// Last terminal update generation seen
    pub last_seen_generation: u64,
    /// Last activity time for anti-idle keep-alive
    pub anti_idle_last_activity: std::time::Instant,
    /// Last terminal generation recorded for anti-idle tracking
    pub anti_idle_last_generation: u64,
    /// Whether silence notification has been sent for current idle period
    pub silence_notified: bool,
    /// Whether exit notification has been sent for this pane
    pub exit_notified: bool,
    /// Session logger for automatic session recording
    pub session_logger: SharedSessionLogger,
    /// Current bounds of this pane (updated on layout calculation)
    pub bounds: PaneBounds,
    /// Per-pane background settings (overrides global config if image_path is set)
    pub background: PaneBackground,
    /// Last-known title from OSC sequences or CWD fallback (empty if never set)
    pub title: String,
    /// True when pane still has its default/fallback title
    pub has_default_title: bool,
    /// True when the user named this pane (Rename Pane): auto-title updates
    /// from OSC/CWD skip it, mirroring `Tab::user_named` for tabs. For mux
    /// panes the daemon's `-T` user title is the source of truth and this
    /// flag re-marks on reattach.
    pub user_named: bool,
    /// State for shell restart behavior (None = shell running or closed normally)
    pub restart_state: Option<RestartState>,
    /// Excluded from its tab's broadcast (UX.md V5 per-pane opt-out, I21).
    pub broadcast_excluded: bool,
    /// The program this pane was started with, rerun by a restart (A9).
    /// `None` = the configured shell, resolved again at restart time.
    pub launch: Option<LaunchCommand>,
    /// Whether the parent tab is active (shared with tab for refresh throttling)
    pub is_active: Arc<AtomicBool>,
    /// When true, Drop impl skips cleanup (terminal Arcs are dropped on background threads)
    pub(crate) shutdown_fast: bool,
    /// Last cell dimensions pushed to the core via `set_cell_dimensions`.
    ///
    /// ARC-001: the per-frame layout pass used to push these every frame —
    /// each call takes the blocking core locks — so the pane caches the last
    /// value and only calls the terminal when it actually changed. A `Cell`
    /// because the resize paths hold `&self`.
    pub(crate) last_cell_dims: std::cell::Cell<Option<(u32, u32)>>,
    /// A resize that lost the terminal lock parks here and is retried
    /// once per rendered frame (`apply_pending_resize`) until it lands.
    /// The sync loop never blocks, but a skipped resize is not cosmetic
    /// for a daemon-backed pane: the daemon has already resized its PTY
    /// and the child redraws at the new size, which a stale local grid
    /// clips at its old bounds (the blank right/bottom edge a resize
    /// leaves behind until the next resize wins the lock).
    pub(crate) pending_resize: std::cell::Cell<Option<(usize, usize)>>,
}

impl Pane {
    /// Create a new pane with a terminal session
    pub fn new(
        id: PaneId,
        config: &Config,
        _runtime: Arc<Runtime>,
        working_directory: Option<String>,
    ) -> anyhow::Result<Self> {
        // Create terminal with scrollback from config
        let mut terminal = TerminalManager::new_with_scrollback(
            config.cols,
            config.rows,
            config.scrollback.scrollback_lines,
        )?;

        // Apply common terminal configuration (theme, clipboard limits, cursor style, unicode)
        configure_terminal_from_config(&mut terminal, config);

        // Determine working directory
        let work_dir = working_directory
            .as_deref()
            .or(config.shell.working_directory.as_deref());

        // Get shell command and apply login shell flag
        #[allow(unused_mut)] // mut is needed on Unix for login shell modification
        let (shell_cmd, mut shell_args) = get_shell_command(config);
        apply_login_shell_flag(&mut shell_args, config);

        let shell_args_deref = shell_args.as_deref();
        let shell_env = build_shell_env(config.shell.shell_env.as_ref());
        terminal.spawn_custom_shell_with_dir(
            &shell_cmd,
            shell_args_deref,
            work_dir,
            shell_env.as_ref(),
        )?;

        // Create shared session logger
        let session_logger = create_shared_logger();

        let terminal = Arc::new(RwLock::new(terminal));

        Ok(Self {
            id,
            terminal,
            scroll_state: ScrollState::new(),
            mouse: MouseState::new(),
            bell: BellState::new(),
            cache: RenderCache::new(),
            refresh_task: None,
            working_directory: working_directory.or_else(|| config.shell.working_directory.clone()),
            last_activity_time: std::time::Instant::now(),
            last_seen_generation: 0,
            anti_idle_last_activity: std::time::Instant::now(),
            anti_idle_last_generation: 0,
            silence_notified: false,
            exit_notified: false,
            session_logger,
            bounds: PaneBounds::default(),
            title: String::new(),
            has_default_title: true,
            user_named: false,
            background: PaneBackground::new(),
            restart_state: None,
            broadcast_excluded: false,
            launch: None,
            is_active: Arc::new(AtomicBool::new(false)),
            shutdown_fast: false,
            last_cell_dims: std::cell::Cell::new(None),
            pending_resize: std::cell::Cell::new(None),
        })
    }

    /// Create a pane that launches `command args` instead of the configured login shell.
    ///
    /// Identical to `Pane::new()` except the PTY is started with the given command.
    /// All other fields (scroll state, cache, refresh task, etc.) are the same as `new()`.
    pub fn new_with_command(
        id: PaneId,
        config: &Config,
        runtime: Arc<Runtime>,
        working_directory: Option<String>,
        command: String,
        args: Vec<String>,
    ) -> anyhow::Result<Self> {
        Self::new_with_launch(
            id,
            config,
            runtime,
            working_directory,
            LaunchCommand::new(command, args),
        )
    }

    /// Create a pane running `launch`, remembered so a restart reruns it.
    pub fn new_with_launch(
        id: PaneId,
        config: &Config,
        _runtime: Arc<Runtime>,
        working_directory: Option<String>,
        launch: LaunchCommand,
    ) -> anyhow::Result<Self> {
        // Create terminal with scrollback from config
        let mut terminal = TerminalManager::new_with_scrollback(
            config.cols,
            config.rows,
            config.scrollback.scrollback_lines,
        )?;

        // Apply common terminal configuration (theme, clipboard limits, cursor style, unicode)
        configure_terminal_from_config(&mut terminal, config);

        // Determine working directory
        let work_dir = working_directory
            .as_deref()
            .or(config.shell.working_directory.as_deref());

        terminal.spawn_custom_shell_with_dir(
            &launch.program,
            launch.args.as_deref(),
            work_dir,
            launch.env(config).as_ref(),
        )?;

        let mut pane = Self::new_wrapping_terminal(
            id,
            Arc::new(RwLock::new(terminal)),
            working_directory.or_else(|| config.shell.working_directory.clone()),
            Arc::new(AtomicBool::new(false)),
        );
        pane.launch = Some(launch);
        Ok(pane)
    }

    /// Create a primary pane that wraps an already-running terminal session.
    ///
    /// Unlike [`Pane::new`], this constructor does **not** spawn a new shell.
    /// It shares the caller's `Arc<RwLock<TerminalManager>>` directly, so the
    /// pane's terminal is the same session that `Tab::terminal` points to.
    ///
    /// Used by `Tab::new_internal` to always initialise a `PaneManager` with a
    /// single primary pane at tab creation, removing the need for tab-level
    /// `scroll_state`, `mouse`, `bell`, and `cache` fallback fields (R-32).
    ///
    /// # Arguments
    /// * `id` — Pane identifier (typically `1`)
    /// * `terminal` — Shared `Arc` cloned from the owning `Tab::terminal`
    /// * `working_directory` — Optional CWD exposed via [`Pane::get_cwd`]
    /// * `is_active` — Shared atomic flag cloned from the owning `Tab::is_active`
    pub fn new_wrapping_terminal(
        id: PaneId,
        terminal: Arc<RwLock<TerminalManager>>,
        working_directory: Option<String>,
        is_active: Arc<AtomicBool>,
    ) -> Self {
        let session_logger = create_shared_logger();

        Self {
            id,
            terminal,
            scroll_state: ScrollState::new(),
            mouse: MouseState::new(),
            bell: BellState::new(),
            cache: RenderCache::new(),
            refresh_task: None,
            working_directory,
            last_activity_time: std::time::Instant::now(),
            last_seen_generation: 0,
            anti_idle_last_activity: std::time::Instant::now(),
            anti_idle_last_generation: 0,
            silence_notified: false,
            exit_notified: false,
            session_logger,
            bounds: PaneBounds::default(),
            title: String::new(),
            has_default_title: true,
            user_named: false,
            background: PaneBackground::new(),
            restart_state: None,
            broadcast_excluded: false,
            launch: None,
            is_active,
            shutdown_fast: false,
            last_cell_dims: std::cell::Cell::new(None),
            pending_resize: std::cell::Cell::new(None),
        }
    }

    /// Create a new pane for tmux integration (no shell spawned)
    ///
    /// This creates a terminal that receives output from tmux control mode
    /// rather than a local PTY.
    pub fn new_for_tmux(
        id: PaneId,
        config: &Config,
        _runtime: Arc<Runtime>,
    ) -> anyhow::Result<Self> {
        // Create terminal with scrollback from config but don't spawn a shell
        let mut terminal = TerminalManager::new_with_scrollback(
            config.cols,
            config.rows,
            config.scrollback.scrollback_lines,
        )?;

        // Apply common terminal configuration (theme, clipboard limits, cursor style, unicode)
        configure_terminal_from_config(&mut terminal, config);

        // Mirrors are created after `Tab::new_internal`'s one-shot trigger
        // sync (a layout change can arrive at any time), and daemon output
        // is scanned on this terminal — without installing the registry
        // here, mux panes match against an empty trigger set forever.
        terminal.sync_triggers(&config.automation.triggers);

        // Don't spawn any shell - tmux provides the output
        // Create shared session logger
        let session_logger = create_shared_logger();

        let terminal = Arc::new(RwLock::new(terminal));

        Ok(Self {
            id,
            terminal,
            scroll_state: ScrollState::new(),
            mouse: MouseState::new(),
            bell: BellState::new(),
            cache: RenderCache::new(),
            refresh_task: None,
            working_directory: None,
            last_activity_time: std::time::Instant::now(),
            last_seen_generation: 0,
            anti_idle_last_activity: std::time::Instant::now(),
            anti_idle_last_generation: 0,
            silence_notified: false,
            exit_notified: false,
            session_logger,
            bounds: PaneBounds::default(),
            title: String::new(),
            has_default_title: true,
            user_named: false,
            background: PaneBackground::new(),
            restart_state: None,
            broadcast_excluded: false,
            launch: None,
            is_active: Arc::new(AtomicBool::new(false)),
            shutdown_fast: false,
            last_cell_dims: std::cell::Cell::new(None),
            pending_resize: std::cell::Cell::new(None),
        })
    }

    /// Check if the visual bell is currently active
    pub fn is_bell_active(&self) -> bool {
        if let Some(flash_start) = self.bell.visual_flash {
            flash_start.elapsed().as_millis() < VISUAL_BELL_FLASH_DURATION_MS
        } else {
            false
        }
    }

    /// Check if the terminal in this pane is still running
    pub fn is_running(&self) -> bool {
        if let Ok(term) = self.terminal.try_read() {
            let running = term.is_running();
            if !running {
                crate::debug_info!(
                    "PANE_EXIT",
                    "Pane {} terminal detected as NOT running (shell exited)",
                    self.id
                );
            }
            running
        } else {
            true // Assume running if locked
        }
    }

    /// Get the current working directory of this pane's shell
    pub fn get_cwd(&self) -> Option<String> {
        if let Ok(term) = self.terminal.try_read() {
            term.shell_integration_cwd()
        } else {
            self.working_directory.clone()
        }
    }

    /// Set per-pane background settings (overrides global config)
    pub fn set_background(&mut self, background: PaneBackground) {
        self.background = background;
    }

    /// Get per-pane background settings
    pub fn background(&self) -> &PaneBackground {
        &self.background
    }

    /// Set a per-pane background image (overrides global config)
    pub fn set_background_image(&mut self, path: Option<String>) {
        self.background.image_path = path;
    }

    /// Get the per-pane background image path (if set)
    pub fn get_background_image(&self) -> Option<&str> {
        self.background.image_path.as_deref()
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        if self.shutdown_fast {
            log::info!(
                "Fast-dropping pane {} (cleanup handled externally)",
                self.id
            );
            return;
        }

        log::info!("Dropping pane {}", self.id);

        // Stop session logging first
        if let Some(ref mut logger) = *self.session_logger.lock() {
            match logger.stop() {
                Ok(path) => {
                    log::info!("Session log saved to: {:?}", path);
                }
                Err(e) => {
                    log::warn!("Failed to stop session logging: {}", e);
                }
            }
        }

        self.stop_refresh_task();

        // `JoinHandle::abort` is asynchronous, so the refresh task may still hold a
        // read guard on `terminal` for the duration of one `update_generation()`
        // call.  Losing the race means the shell is never killed, so retry briefly
        // instead of sleeping unconditionally — an uncontended drop acquires the
        // write lock on the first attempt and pays nothing.  Sequential pane closes
        // happen inside a single `RedrawRequested`, so a fixed per-pane delay is
        // multiplied by the pane count.
        const KILL_LOCK_ATTEMPTS: u32 = 20;
        const KILL_LOCK_RETRY: std::time::Duration = std::time::Duration::from_millis(1);

        let mut acquired = false;
        for _ in 0..KILL_LOCK_ATTEMPTS {
            if let Ok(mut term) = self.terminal.try_write() {
                if term.is_running() {
                    log::info!("Killing terminal for pane {}", self.id);
                    if let Err(e) = term.kill() {
                        log::warn!("Failed to kill terminal for pane {}: {}", self.id, e);
                    }
                }
                acquired = true;
                break;
            }
            std::thread::sleep(KILL_LOCK_RETRY);
        }

        if !acquired {
            log::warn!(
                "Pane {}: terminal write lock unavailable at drop; shell may outlive the pane",
                self.id
            );
        }
    }
}

/// Locking-discipline accessors for `Pane::terminal` (ARC-109, audit
/// 2026-11-27). They encode the try-vs-blocking policy documented in
/// `docs/architecture/MUTEX_PATTERNS.md` and on [`Pane::terminal`] so the
/// intent is visible at the call site instead of an inline
/// `try_read()`/`blocking_read()`.
impl Pane {
    /// Non-blocking read access to this pane's `TerminalManager` from the
    /// sync winit event loop. Returns `None` on contention (expected when an
    /// async task holds the lock) so the caller skips and retries next frame.
    ///
    /// # try_lock rationale
    /// Called from the sync event loop, never inside an async runtime thread.
    #[inline]
    pub(crate) fn try_with_terminal<R>(&self, f: impl FnOnce(&TerminalManager) -> R) -> Option<R> {
        // try_lock: intentional — sync event loop; skip on contention.
        self.terminal.try_read().ok().map(|guard| f(&guard))
    }

    /// Non-blocking write access to this pane's `TerminalManager` from the
    /// sync winit event loop. Returns `None` on contention so the caller
    /// skips and retries next frame.
    #[inline]
    pub(crate) fn try_with_terminal_mut<R>(
        &self,
        f: impl FnOnce(&mut TerminalManager) -> R,
    ) -> Option<R> {
        // try_lock: intentional — sync event loop; skip on contention.
        self.terminal
            .try_write()
            .ok()
            .map(|mut guard| f(&mut guard))
    }

    /// Blocking read access for user-initiated operations that must not be
    /// dropped (send this text, resize, kill). Only for the winit main
    /// thread; an async task must use `.read().await`/`.write().await`
    /// instead — `blocking_read` panics inside a runtime context.
    #[inline]
    pub(crate) fn blocking_with_terminal<R>(&self, f: impl FnOnce(&TerminalManager) -> R) -> R {
        let guard = self.terminal.blocking_read();
        f(&guard)
    }
}
