//! Pane terminal operations: refresh task, resize, shell restart, and title.
//!
//! Split from `pane/types/pane.rs` to bring that file under 500 lines.
//! Contains the `Pane` impl blocks for long-running async operations and
//! terminal management helpers that don't fit in the struct definition file.

use std::sync::Arc;

use tokio::runtime::Runtime;

use crate::config::Config;
use crate::tab::{build_shell_env, start_refresh_handle, stop_refresh_handle};

use super::pane::Pane;

impl Pane {
    /// Respawn the shell in this pane
    ///
    /// This resets the terminal state and spawns a new process: the one the
    /// pane was started with ([`Pane::launch`]: a profile's command or SSH
    /// connection, a split's command), else the configured shell. Used by
    /// Restart Pane and the `shell_exit_action` restart variants.
    pub fn respawn_shell(&mut self, config: &Config) -> anyhow::Result<()> {
        // Clear restart state
        self.restart_state = None;
        self.exit_notified = false;

        if let Some(launch) = self.launch.clone() {
            let work_dir = self
                .get_cwd()
                .or_else(|| self.working_directory.clone())
                .or_else(|| config.shell.working_directory.clone());
            if let Ok(mut term) = self.terminal.try_write() {
                term.process_data(b"\x1b[2J\x1b[H");
                term.spawn_custom_shell_with_dir(
                    &launch.program,
                    launch.args.as_deref(),
                    work_dir.as_deref(),
                    launch.env(config).as_ref(),
                )?;
                log::info!("Restarted '{}' in pane {}", launch.program, self.id);
            }
            return Ok(());
        }

        // Determine the shell command to use
        #[allow(unused_mut)] // mut is needed on Unix for login shell modification
        let (shell_cmd, mut shell_args) = if let Some(ref custom) = config.shell.custom_shell {
            (custom.clone(), config.shell.shell_args.clone())
        } else {
            #[cfg(target_os = "windows")]
            {
                ("powershell.exe".to_string(), None)
            }
            #[cfg(not(target_os = "windows"))]
            {
                (
                    std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string()),
                    None,
                )
            }
        };

        // On Unix-like systems, spawn as login shell if configured
        #[cfg(not(target_os = "windows"))]
        if config.shell.login_shell {
            let args = shell_args.get_or_insert_with(Vec::new);
            if !args.iter().any(|a| a == "-l" || a == "--login") {
                args.insert(0, "-l".to_string());
            }
        }

        // Determine working directory (use current CWD if available, else config)
        let work_dir = self
            .get_cwd()
            .or_else(|| self.working_directory.clone())
            .or_else(|| config.shell.working_directory.clone());

        let shell_args_deref = shell_args.as_deref();
        let shell_env = build_shell_env(config.shell.shell_env.as_ref());

        // Respawn the shell
        if let Ok(mut term) = self.terminal.try_write() {
            // Clear the screen before respawning (using VT escape sequence)
            // This clears screen and moves cursor to home position
            term.process_data(b"\x1b[2J\x1b[H");

            // Spawn new shell
            term.spawn_custom_shell_with_dir(
                &shell_cmd,
                shell_args_deref,
                work_dir.as_deref(),
                shell_env.as_ref(),
            )?;

            log::info!("Respawned shell in pane {}", self.id);
        }

        Ok(())
    }

    /// Write a restart prompt message to the terminal
    pub fn write_restart_prompt(&self) {
        if let Ok(term) = self.terminal.try_read() {
            // Write the prompt message directly to terminal display
            let message = "\r\n[Process exited. Press Enter to restart...]\r\n";
            term.process_data(message.as_bytes());
        }
    }

    /// Get the title for this pane (user-set name, else OSC or CWD)
    pub fn get_title(&self) -> String {
        let (osc_title, cwd) = if self.user_named {
            (String::new(), None)
        } else if let Ok(term) = self.terminal.try_read() {
            (term.get_title(), term.shell_integration_cwd())
        } else {
            (String::new(), None)
        };
        resolve_pane_title(
            self.user_named,
            &self.title,
            &osc_title,
            cwd.as_deref(),
            dirs::home_dir().as_deref(),
            self.id,
        )
    }

    /// Start the refresh polling task for this pane
    pub fn start_refresh_task(
        &mut self,
        runtime: Arc<Runtime>,
        window: Arc<winit::window::Window>,
        active_fps: u32,
        inactive_fps: u32,
    ) {
        start_refresh_handle(
            &mut self.refresh_task,
            &runtime,
            Arc::clone(&self.terminal),
            Arc::clone(&self.is_active),
            window,
            active_fps,
            inactive_fps,
        );
    }

    /// Stop the refresh polling task
    pub fn stop_refresh_task(&mut self) {
        stop_refresh_handle(&mut self.refresh_task);
    }

    /// Resize the terminal to match the pane bounds.
    ///
    /// Returns whether a real resize fired (dimensions changed). Records the
    /// resize onto the pane's own session logger, so an armed per-pane
    /// recording carries `r` events — the mux layout reflow
    /// (`update_layout_from_tmux`) sizes daemon leaves through here.
    pub fn resize_terminal(&self, cols: usize, rows: usize) -> bool {
        let mut resized = false;
        match self.terminal.try_write() {
            Ok(mut term) => {
                self.pending_resize.set(None);
                if term.dimensions() != (cols, rows) {
                    // The core reflows the grid BEFORE the PTY ioctl/SIGWINCH, so a
                    // failed resize leaves the grid at the new size while the child
                    // keeps drawing old-width lines the TUI never rewrites — exactly
                    // the persistent pane-corruption shape of card 01a198054b5d.
                    // Surface the failure instead of swallowing it.
                    if let Err(e) = term.resize(cols, rows) {
                        log::warn!(
                            "Pane {} resize to {}x{} failed: {e} — PTY child may still hold the old size",
                            self.id,
                            cols,
                            rows
                        );
                    }
                    resized = true;
                    crate::session_logger::record_slot_resize(&self.session_logger, cols, rows);
                }
            }
            Err(_) => {
                // Park for the per-frame retry: a skipped resize is not
                // cosmetic for a daemon-backed pane, whose PTY is already
                // the new size while this stale local grid clips the
                // child's redraw at the old bounds.
                self.pending_resize.set(Some((cols, rows)));
            }
        }
        resized
    }

    /// Resize the terminal and update cell pixel dimensions.
    ///
    /// Unlike `resize_terminal`, this also calls `set_cell_dimensions` so that
    /// the core library tracks `scroll_offset_rows` in display-cell units rather
    /// than its internal default (2 px per row).  Must be called whenever the
    /// display cell size is known (e.g., on every layout pass).
    pub fn resize_terminal_with_cell_dims(
        &self,
        cols: usize,
        rows: usize,
        cell_width: u32,
        cell_height: u32,
    ) -> bool {
        let mut resized = false;
        match self.terminal.try_write() {
            Ok(mut term) => {
                self.pending_resize.set(None);
                // ARC-001: set_cell_dimensions takes the blocking core locks, so it
                // runs only when the dimensions actually changed.
                if self.last_cell_dims.get() != Some((cell_width, cell_height)) {
                    term.set_cell_dimensions(cell_width, cell_height);
                    self.last_cell_dims.set(Some((cell_width, cell_height)));
                }
                if term.dimensions() != (cols, rows) {
                    if let Err(e) = term.resize(cols, rows) {
                        log::warn!(
                            "Pane {} resize (cell-dims) to {}x{} failed: {e} — PTY child may still hold the old size",
                            self.id,
                            cols,
                            rows
                        );
                    }
                    resized = true;
                    crate::session_logger::record_slot_resize(&self.session_logger, cols, rows);
                }
            }
            Err(_) => {
                // Park for the per-frame retry: see `resize_terminal`.
                self.pending_resize.set(Some((cols, rows)));
            }
        }
        resized
    }

    /// Apply a resize parked by a contended attempt (see the pane's
    /// `pending_resize`): a skipped resize is not cosmetic for a
    /// daemon-backed pane, whose PTY is already the new size while the
    /// stale local grid clips the child's redraw. One `try_write` per
    /// rendered frame bounds the cost; `resize_terminal` re-parks on
    /// another miss and clears the slot on success.
    pub(crate) fn apply_pending_resize(&self) {
        if let Some((cols, rows)) = self.pending_resize.get() {
            self.resize_terminal(cols, rows);
        }
    }
}

/// The pane title rule: the user-set name, else the OSC title, else the last
/// component of the working directory, else `Pane <id>`.
///
/// A pure function of values the frame snapshot carries, so the render path
/// can build a title without a terminal lock (ARC-017). `home` abbreviates the
/// working directory to `~` before its last component is taken.
pub(crate) fn resolve_pane_title(
    user_named: bool,
    name: &str,
    osc_title: &str,
    cwd: Option<&str>,
    home: Option<&std::path::Path>,
    id: crate::pane::PaneId,
) -> String {
    if user_named {
        return name.to_string();
    }
    if !osc_title.is_empty() {
        return osc_title.to_string();
    }
    if let Some(cwd) = cwd {
        let home = home.map(|p| p.to_string_lossy().into_owned());
        let abbreviated = match home {
            Some(home) if !home.is_empty() => cwd.replace(&home, "~"),
            _ => cwd.to_string(),
        };
        // Use just the last component for brevity
        return match abbreviated.rsplit('/').next() {
            Some(last) if !last.is_empty() => last.to_string(),
            _ => abbreviated,
        };
    }
    format!("Pane {id}")
}

/// A pane's decorated title, kept across frames (ARC-017).
///
/// Decorating allocates and formats on every frame although its inputs change
/// rarely, so the last input set is kept beside the result and the result is
/// reused while they are equal.
#[derive(Default)]
pub(crate) struct PaneTitleCache {
    input: Option<(
        String,
        bool,
        Option<usize>,
        Option<crate::tab::pane_badges::AgentAttention>,
    )>,
    title: String,
}

impl PaneTitleCache {
    /// The decorated title for a pane whose source title is `title`. `zoomed`,
    /// `number` and `agent` are this frame's layout values.
    pub(crate) fn title(
        &mut self,
        title: &str,
        zoomed: bool,
        number: Option<usize>,
        agent: Option<crate::tab::pane_badges::AgentAttention>,
    ) -> &str {
        if self.input.as_ref().is_none_or(|(kept, z, n, a)| {
            kept.as_str() != title || *z != zoomed || *n != number || *a != agent
        }) {
            self.title = crate::tab::pane_badges::decorate_pane_title_with_agent(
                title.to_string(),
                zoomed,
                number,
                agent,
            );
            self.input = Some((title.to_string(), zoomed, number, agent));
        }
        &self.title
    }
}

#[cfg(test)]
mod tests {
    use super::{PaneTitleCache, resolve_pane_title};
    use crate::tab::pane_badges::AgentAttention;

    /// A resize that loses the `try_write` (the renderer's own per-frame
    /// lock, the core PTY reader holding the core locks under it, any
    /// other UI-side writer) must not be lost: the sync loop parks it and
    /// a later `apply_pending_resize` lands it. The reported blank-edge
    /// shape — the daemon resizes its PTY, the child redraws at the new
    /// size, and a stale local grid clips the redraw at the old bounds
    /// until the next resize event wins the lock — needs exactly this
    /// retry to self-heal.
    #[test]
    fn a_contended_resize_parks_and_lands_when_the_lock_frees() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        let terminal = par_term_terminal::TerminalManager::new_with_scrollback(80, 24, 100)
            .expect("stub terminal");
        let pane = super::super::Pane::new_wrapping_terminal(
            1,
            Arc::new(tokio::sync::RwLock::new(terminal)),
            None,
            Arc::new(AtomicBool::new(false)),
        );

        // Hold the terminal lock the way a renderer pass would.
        let guard = pane.terminal.blocking_write();
        assert!(
            !pane.resize_terminal(100, 30),
            "the contended resize reports no resize"
        );
        assert_eq!(
            pane.pending_resize.get(),
            Some((100, 30)),
            "the resize parked"
        );
        drop(guard);

        // The next rendered frame applies it; the slot clears.
        pane.apply_pending_resize();
        assert_eq!(
            pane.terminal.blocking_read().dimensions(),
            (100, 30),
            "the parked resize landed"
        );
        assert_eq!(pane.pending_resize.get(), None, "the parking slot cleared");
    }

    /// ARC-017: the decorated pane title is rebuilt only when one of its
    /// inputs changes. Break it catches: an unchanged pane allocating a new
    /// title every frame, or a changed input (title, number, zoom, agent)
    /// reusing the stale one.
    #[test]
    fn pane_title_cache_reuses_unchanged_titles_and_rebuilds_on_any_input_change() {
        let mut cache = PaneTitleCache::default();

        let zoom_badge = "\u{f065}";
        let blocked = "\u{f111}";
        let first = cache.title("vim", false, Some(2), None);
        assert_eq!(first, "2: vim");
        assert!(std::ptr::eq(
            first,
            cache.title("vim", false, Some(2), None)
        ));

        assert_eq!(
            cache.title("vim", true, Some(2), None),
            format!("{zoom_badge} 2: vim")
        );
        assert_eq!(cache.title("vim", false, None, None), "vim");
        assert_eq!(
            cache.title("vim", false, Some(2), Some(AgentAttention::Blocked)),
            format!("{blocked} 2: vim")
        );
        assert_eq!(cache.title("emacs", false, Some(2), None), "2: emacs");
    }

    /// ARC-017: the pane title rule, as a pure function of the values the
    /// frame snapshot already carries, so the render path needs no extra
    /// terminal lock to build it. Break it catches: a source winning that
    /// should not (a stale OSC title over a user name, a cwd over a title),
    /// a wrong abbreviation, or the wrong fallback.
    #[test]
    fn resolve_pane_title_prefers_name_then_osc_title_then_cwd_then_id() {
        let home = Some(std::path::Path::new("/Users/someone"));
        // A user-set name wins over everything the terminal reports.
        assert_eq!(
            resolve_pane_title(true, "editor", "", Some("/tmp"), home, 7),
            "editor"
        );
        // OSC title beats the directory.
        assert_eq!(
            resolve_pane_title(false, "", "vim ~/notes", Some("/tmp"), home, 7),
            "vim ~/notes"
        );
        // An empty OSC title falls through to the directory's last component.
        assert_eq!(
            resolve_pane_title(false, "", "", Some("/tmp/projects/app"), home, 7),
            "app"
        );
        // The last component is used even when the home prefix is abbreviated.
        assert_eq!(
            resolve_pane_title(false, "", "", Some("/Users/someone/projects"), home, 7),
            "projects"
        );
        // The directory itself is the root, so there is no last component to shorten to.
        assert_eq!(resolve_pane_title(false, "", "", Some("/"), home, 7), "/");
        // Nothing reported: the id is the fallback.
        assert_eq!(resolve_pane_title(false, "", "", None, home, 7), "Pane 7");
        // A trailing slash leaves an empty last component, so the whole
        // abbreviated path is shown. Existing behaviour, recorded as is.
        assert_eq!(
            resolve_pane_title(false, "", "", Some("/srv/www/"), home, 7),
            "/srv/www/"
        );
        // The home directory itself abbreviates to "~".
        assert_eq!(
            resolve_pane_title(false, "", "", Some("/Users/someone"), home, 7),
            "~"
        );
    }
}
