//! Pane terminal operations: refresh task, resize, shell restart, and title.
//!
//! Split from `pane/types/pane.rs` to bring that file under 500 lines.
//! Contains the `Pane` impl blocks for long-running async operations and
//! terminal management helpers that don't fit in the struct definition file.

use std::sync::Arc;

use tokio::runtime::Runtime;

use crate::config::Config;
use crate::tab::{build_shell_env, spawn_refresh_task};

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
        if self.user_named {
            return self.title.clone();
        }
        if let Ok(term) = self.terminal.try_read() {
            let osc_title = term.get_title();
            if !osc_title.is_empty() {
                return osc_title;
            }
            if let Some(cwd) = term.shell_integration_cwd() {
                // Abbreviate home directory to ~
                let abbreviated = if let Some(home) = dirs::home_dir() {
                    cwd.replace(&home.to_string_lossy().to_string(), "~")
                } else {
                    cwd
                };
                // Use just the last component for brevity
                if let Some(last) = abbreviated.rsplit('/').next()
                    && !last.is_empty()
                {
                    return last.to_string();
                }
                return abbreviated;
            }
        }
        format!("Pane {}", self.id)
    }

    /// Start the refresh polling task for this pane
    pub fn start_refresh_task(
        &mut self,
        runtime: Arc<Runtime>,
        window: Arc<winit::window::Window>,
        active_fps: u32,
        inactive_fps: u32,
    ) {
        self.refresh_task = Some(spawn_refresh_task(
            &runtime,
            Arc::clone(&self.terminal),
            Arc::clone(&self.is_active),
            window,
            active_fps,
            inactive_fps,
        ));
    }

    /// Stop the refresh polling task
    pub fn stop_refresh_task(&mut self) {
        if let Some(handle) = self.refresh_task.take() {
            handle.abort();
        }
    }

    /// Resize the terminal to match the pane bounds.
    ///
    /// Returns whether a real resize fired (dimensions changed). Records the
    /// resize onto the pane's own session logger, so an armed per-pane
    /// recording carries `r` events — the mux layout reflow
    /// (`update_layout_from_tmux`) sizes daemon leaves through here.
    pub fn resize_terminal(&self, cols: usize, rows: usize) -> bool {
        let mut resized = false;
        if let Ok(mut term) = self.terminal.try_write()
            && term.dimensions() != (cols, rows)
        {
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
        if let Ok(mut term) = self.terminal.try_write() {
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
        resized
    }
}
