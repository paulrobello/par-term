use super::TerminalManager;
use crate::error::{Result, TerminalError};
use par_term_emu_core_rust::terminal::TriggerEngine;

/// Resolve the user's login shell PATH and return environment variables for coprocess spawning.
///
/// On macOS (and other Unix), app bundles have a minimal PATH that doesn't include
/// user-installed paths like `/opt/homebrew/bin`, `/usr/local/bin`, etc.
/// This function runs the user's login shell once to resolve the full PATH,
/// caches the result, and returns it as a HashMap suitable for `CoprocessConfig.env`.
pub fn coprocess_env() -> std::collections::HashMap<String, String> {
    use std::sync::OnceLock;
    static CACHED_PATH: OnceLock<Option<String>> = OnceLock::new();

    let resolved_path = CACHED_PATH.get_or_init(|| {
        #[cfg(unix)]
        {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
            match std::process::Command::new(&shell)
                .args(["-lc", "printf '%s' \"$PATH\""])
                .output()
            {
                Ok(output) if output.status.success() => {
                    let path = String::from_utf8_lossy(&output.stdout).to_string();
                    if !path.is_empty() {
                        log::debug!("Resolved login shell PATH: {}", path);
                        Some(path)
                    } else {
                        log::warn!("Login shell returned empty PATH");
                        None
                    }
                }
                Ok(output) => {
                    log::warn!(
                        "Login shell PATH resolution failed (exit={})",
                        output.status
                    );
                    None
                }
                Err(e) => {
                    log::warn!("Failed to run login shell for PATH resolution: {}", e);
                    None
                }
            }
        }
        #[cfg(not(unix))]
        {
            None
        }
    });

    let mut env = std::collections::HashMap::new();
    if let Some(path) = resolved_path {
        env.insert("PATH".to_string(), path.clone());
    }
    env
}

// ========================================================================
// Shell spawn methods
// ========================================================================

impl TerminalManager {
    fn prepare_pty_spawn(
        &self,
        pty: &mut par_term_emu_core_rust::pty_session::PtySession,
    ) -> Result<()> {
        if pty.poll_running() {
            return Err(TerminalError::Spawn(
                par_term_emu_core_rust::pty_error::PtyError::ProcessSpawnError(
                    "Process is already running".into(),
                ),
            ));
        }
        self.input_queue.invalidate();
        // The core keeps the screen and transfer state on this terminal across a restart.
        let terminal = pty.terminal();
        let mut terminal = terminal.write();
        terminal.poll_upload_requests();
        let transfers = terminal.transfer_summaries();
        for transfer in transfers.active {
            terminal.cancel_file_transfer(transfer.id);
        }
        for transfer in terminal.transfer_summaries().completed {
            terminal.take_completed_transfer(transfer.id);
        }
        Ok(())
    }

    /// Spawn a shell in the terminal
    ///
    /// # Errors
    ///
    /// Returns an error if a process is already running on this PTY, if the
    /// PTY cannot be opened, or if the user's shell cannot be executed — for
    /// example a `$SHELL` that does not exist or is not executable.
    pub fn spawn_shell(&mut self) -> Result<()> {
        log::info!("Spawning shell in PTY");
        let mut pty = self.pty_session.lock();
        self.prepare_pty_spawn(&mut pty)?;
        pty.spawn_shell().map_err(TerminalError::Spawn)?;
        Ok(())
    }

    /// Spawn a custom shell command in the terminal
    ///
    /// # Errors
    ///
    /// Returns an error if a process is already running on this PTY, if the
    /// PTY cannot be opened, or if `command` cannot be executed — for example a
    /// binary that is missing or not executable.
    pub fn spawn_custom_shell(&mut self, command: &str) -> Result<()> {
        log::info!("Spawning custom shell: {}", command);
        let mut pty = self.pty_session.lock();
        self.prepare_pty_spawn(&mut pty)?;
        let args: Vec<&str> = Vec::new();
        pty.spawn(command, &args).map_err(TerminalError::Spawn)?;
        Ok(())
    }

    /// Spawn a custom shell with arguments
    ///
    /// # Errors
    ///
    /// Returns an error if a process is already running on this PTY, if the
    /// PTY cannot be opened, or if `command` cannot be executed — for example a
    /// binary that is missing or not executable.
    pub fn spawn_custom_shell_with_args(&mut self, command: &str, args: &[String]) -> Result<()> {
        log::info!("Spawning custom shell: {} with args: {:?}", command, args);
        let mut pty = self.pty_session.lock();
        self.prepare_pty_spawn(&mut pty)?;
        let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        pty.spawn(command, &args_refs)
            .map_err(TerminalError::Spawn)?;
        Ok(())
    }

    /// Spawn shell with optional working directory and environment variables
    ///
    /// # Errors
    ///
    /// Returns an error if a process is already running on this PTY, if the
    /// PTY cannot be opened, if `working_dir` cannot be entered (missing
    /// directory or no permission), or if the shell cannot be executed.
    pub fn spawn_shell_with_dir(
        &mut self,
        working_dir: Option<&str>,
        env_vars: Option<&std::collections::HashMap<String, String>>,
    ) -> Result<()> {
        log::info!(
            "Spawning shell with dir: {:?}, env: {:?}",
            working_dir,
            env_vars
        );
        let mut pty = self.pty_session.lock();
        self.prepare_pty_spawn(&mut pty)?;
        pty.spawn_shell_with_env(env_vars, working_dir)
            .map_err(TerminalError::Spawn)
    }

    /// Spawn custom shell with args, optional working directory, and environment variables
    ///
    /// # Errors
    ///
    /// Returns an error if a process is already running on this PTY, if the
    /// PTY cannot be opened, if `working_dir` cannot be entered (missing
    /// directory or no permission), or if `command` cannot be executed.
    pub fn spawn_custom_shell_with_dir(
        &mut self,
        command: &str,
        args: Option<&[String]>,
        working_dir: Option<&str>,
        env_vars: Option<&std::collections::HashMap<String, String>>,
    ) -> Result<()> {
        log::info!(
            "Spawning custom shell: {} with dir: {:?}, env: {:?}",
            command,
            working_dir,
            env_vars
        );

        let args_refs: Vec<&str> = args
            .map(|a| a.iter().map(|s| s.as_str()).collect())
            .unwrap_or_default();

        let mut pty = self.pty_session.lock();
        self.prepare_pty_spawn(&mut pty)?;
        pty.spawn_with_env(command, &args_refs, env_vars, working_dir)
            .map_err(TerminalError::Spawn)
    }
}

// ========================================================================
// PTY I/O methods
// ========================================================================

impl TerminalManager {
    /// Write data to the PTY (send user input to shell)
    ///
    /// # Errors
    ///
    /// Returns an error if the write to the PTY master fails — in practice
    /// because the child has exited and the slave end is closed.
    pub fn write(&self, data: &[u8]) -> Result<()> {
        if !data.is_empty() {
            log::debug!(
                "Writing to PTY: {:?} (bytes: {:?})",
                String::from_utf8_lossy(data),
                data
            );
        }
        self.pty_write_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut pty = self.pty_session.lock();
        pty.write(data).map_err(TerminalError::Write)?;
        Ok(())
    }

    /// Admit one batch under the same session lock as a PTY restart.
    ///
    /// # Errors
    /// Returns a write error when the origin changed or the PTY rejects the batch.
    pub fn write_transfer_batch(
        &self,
        incarnation: u64,
        lifetime: &std::sync::Weak<()>,
        data: &[u8],
    ) -> Result<()> {
        let mut pty = self.pty_session.lock();
        if self.pty_incarnation() != incarnation || lifetime.strong_count() == 0 {
            return Err(TerminalError::Write(
                par_term_emu_core_rust::pty_error::PtyError::NotStartedError,
            ));
        }
        pty.write(data).map_err(TerminalError::Write)?;
        self.pty_write_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// Write string to the PTY
    ///
    /// # Errors
    ///
    /// Returns an error if the write to the PTY master fails — in practice
    /// because the child has exited and the slave end is closed.
    pub fn write_str(&self, data: &str) -> Result<()> {
        self.pty_write_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut pty = self.pty_session.lock();
        pty.write_str(data).map_err(TerminalError::Write)?;
        Ok(())
    }

    /// Process raw data through the terminal emulator (for tmux output routing).
    pub fn process_data(&self, data: &[u8]) {
        let pty = self.pty_session.lock();
        // with_terminal_mut, not a bare write guard: it republishes the
        // wait-free geometry mirror (ENH-023) that `cursor_position()` and
        // `size()` serve, so daemon-fed feeds move the rendered cursor too.
        pty.with_terminal_mut(|term| term.process(data));
        // A mux pane has no PTY reader thread to bump the generation, and
        // the app's render cache is keyed on it — without this bump the
        // cache serves stale cells forever (panes only redrawn on focus).
        // Gated on the `mux` feature: mark_updated is part of the core's
        // mux surface (see Cargo.toml's feature note).
        #[cfg(feature = "mux")]
        pty.mark_updated();
        self.notification_input_pending
            .store(true, std::sync::atomic::Ordering::Release);
    }

    /// Process daemon-fed output with the per-chunk pipeline the PTY reader
    /// thread runs (core `pty_session.rs`): parse, record output for session
    /// logging, scan dirty rows for triggers, and deliver observer events —
    /// which `process_data`'s bare `process()` never does, so mirrors got no
    /// triggers, no logging bytes, and no bell/cwd/command observers.
    ///
    /// No PTY master exists behind a mux mirror, so device-query responses
    /// generated while parsing are drained and discarded (the daemon owns
    /// the real child and answers its own queries) rather than written back.
    pub fn process_mux_output(&self, data: &[u8]) {
        let pty = self.pty_session.lock();
        // Fire the PTY output callback first, as the reader thread does —
        // session logging attaches there (`set_output_callback`), and the
        // mirror's daemon-fed bytes must flow through it exactly like
        // reader-fed bytes (term.record_output below feeds the core's own
        // recording buffer, a different consumer).
        pty.fire_output_callback(data);
        // with_terminal_mut, not a bare write guard: it republishes the
        // wait-free geometry mirror (ENH-023) that `cursor_position()` and
        // `size()` serve — a mirror pane has no PTY reader thread to do it,
        // so without this the rendered cursor never moves off its seed
        // position while the cells keep updating.
        let dispatch_batch = pty.with_terminal_mut(|term| {
            let batch = term.process_deferred(data);
            term.record_output(data);
            TriggerEngine::process_trigger_scans(term);
            if term.has_pending_responses() {
                let _ = term.drain_responses();
            }
            batch
        });
        // Deliver observers with the write guard released (ARC-001: slow or
        // re-entrant observers must not stall concurrent readers).
        dispatch_batch.deliver();
        #[cfg(feature = "mux")]
        pty.mark_updated();
        self.notification_input_pending
            .store(true, std::sync::atomic::Ordering::Release);
    }

    /// Paste text to the terminal with proper bracketed paste handling.
    ///
    /// Newlines are converted to carriage returns. When the application has
    /// enabled bracketed paste, the content is wrapped in the start/end
    /// sequences. Empty `content` is a no-op.
    ///
    /// # Errors
    ///
    /// Returns an error if any of the writes to the PTY fail — in practice
    /// because the child has exited. A failure partway through can leave the
    /// bracketed-paste start sequence sent without its matching end.
    pub fn paste(&self, content: &str) -> Result<()> {
        if content.is_empty() {
            return Ok(());
        }

        let content = content.replace('\n', "\r");

        log::debug!("Pasting {} chars (bracketed paste check)", content.len());
        self.pty_write_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        let (start, end) = {
            let pty = self.pty_session.lock();
            let terminal = pty.terminal();
            let term = terminal.write();
            (
                term.bracketed_paste_start().to_vec(),
                term.bracketed_paste_end().to_vec(),
            )
        };

        let mut pty = self.pty_session.lock();
        if !start.is_empty() {
            log::debug!("Sending bracketed paste start sequence");
            pty.write(&start).map_err(TerminalError::Write)?;
        }
        pty.write(content.as_bytes())
            .map_err(TerminalError::Write)?;
        if !end.is_empty() {
            log::debug!("Sending bracketed paste end sequence");
            pty.write(&end).map_err(TerminalError::Write)?;
        }

        Ok(())
    }

    /// Paste text with a delay between lines.
    ///
    /// Sleeps `delay_ms` between lines so applications that echo slowly are not
    /// overrun. Empty `content` is a no-op.
    ///
    /// # Errors
    ///
    /// Returns an error if any of the writes to the PTY fail — in practice
    /// because the child has exited. Because the writes are interleaved with
    /// sleeps, a failure can leave a partially pasted buffer and an unmatched
    /// bracketed-paste start sequence.
    pub async fn paste_with_delay(&self, content: &str, delay_ms: u64) -> Result<()> {
        if content.is_empty() {
            return Ok(());
        }
        self.pty_write_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        let (start, end) = {
            let pty = self.pty_session.lock();
            let terminal = pty.terminal();
            let term = terminal.write();
            (
                term.bracketed_paste_start().to_vec(),
                term.bracketed_paste_end().to_vec(),
            )
        };

        if !start.is_empty() {
            let mut pty = self.pty_session.lock();
            pty.write(&start).map_err(TerminalError::Write)?;
        }

        let lines: Vec<&str> = content.split('\n').collect();
        let delay = tokio::time::Duration::from_millis(delay_ms);

        for (i, line) in lines.iter().enumerate() {
            let mut line_data = line.replace('\n', "\r");
            if i < lines.len() - 1 {
                line_data.push('\r');
            }

            {
                let mut pty = self.pty_session.lock();
                pty.write(line_data.as_bytes())
                    .map_err(TerminalError::Write)?;
            }

            if i < lines.len() - 1 {
                tokio::time::sleep(delay).await;
            }
        }

        if !end.is_empty() {
            let mut pty = self.pty_session.lock();
            pty.write(&end).map_err(TerminalError::Write)?;
        }

        log::debug!(
            "Pasted {} lines with {}ms delay ({} chars total)",
            lines.len(),
            delay_ms,
            content.len()
        );

        Ok(())
    }

    /// The bracketed-paste wrap sequences the pane's application has
    /// enabled (DECSET 2004) — `(start, end)`, both empty when bracketed
    /// paste is off. The mux paste path wraps daemon-bound content with
    /// these so a paste into a daemon pane behaves like the local
    /// [`Self::paste`]; the mirror terminal tracks the mode from the
    /// daemon pane's own output.
    pub fn bracketed_paste_sequences(&self) -> (Vec<u8>, Vec<u8>) {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.write();
        (
            term.bracketed_paste_start().to_vec(),
            term.bracketed_paste_end().to_vec(),
        )
    }
}

// ========================================================================
// Coprocess Management Methods
// ========================================================================

impl TerminalManager {
    /// Starts a coprocess subprocess attached to this terminal. Returns the assigned id.
    ///
    /// # Errors
    ///
    /// Returns the core coprocess manager's error message, most commonly a
    /// failure to spawn the configured command.
    pub fn start_coprocess(
        &self,
        config: par_term_emu_core_rust::coprocess::CoprocessConfig,
    ) -> std::result::Result<par_term_emu_core_rust::coprocess::CoprocessId, String> {
        let pty = self.pty_session.lock();
        pty.start_coprocess(config)
    }

    /// Stops a running coprocess by id.
    ///
    /// # Errors
    ///
    /// Returns the core coprocess manager's error message, most commonly that
    /// no coprocess is registered under `id`.
    pub fn stop_coprocess(
        &self,
        id: par_term_emu_core_rust::coprocess::CoprocessId,
    ) -> std::result::Result<(), String> {
        let pty = self.pty_session.lock();
        pty.stop_coprocess(id)
    }

    /// Returns the running status of a coprocess: `Some(true)` = running, `Some(false)` = exited, `None` = not found.
    pub fn coprocess_status(
        &self,
        id: par_term_emu_core_rust::coprocess::CoprocessId,
    ) -> Option<bool> {
        let pty = self.pty_session.lock();
        pty.coprocess_status(id)
    }

    /// Reads pending stdout lines from a coprocess.
    ///
    /// # Errors
    ///
    /// Returns the core coprocess manager's error message, most commonly that
    /// no coprocess is registered under `id`.
    pub fn read_from_coprocess(
        &self,
        id: par_term_emu_core_rust::coprocess::CoprocessId,
    ) -> std::result::Result<Vec<String>, String> {
        let pty = self.pty_session.lock();
        pty.read_from_coprocess(id)
    }

    /// Returns the ids of all active coprocesses.
    pub fn list_coprocesses(&self) -> Vec<par_term_emu_core_rust::coprocess::CoprocessId> {
        let pty = self.pty_session.lock();
        pty.list_coprocesses()
    }

    /// Reads pending stderr lines from a coprocess.
    ///
    /// # Errors
    ///
    /// Returns the core coprocess manager's error message, most commonly that
    /// no coprocess is registered under `id`.
    pub fn read_coprocess_errors(
        &self,
        id: par_term_emu_core_rust::coprocess::CoprocessId,
    ) -> std::result::Result<Vec<String>, String> {
        let pty = self.pty_session.lock();
        pty.read_coprocess_errors(id)
    }
}

#[cfg(test)]
mod tests {
    use super::TerminalManager;

    /// The first-tab migration sentinel: PTY writes count, emulator-side
    /// processing does not. The mux-by-default guard treats any nonzero
    /// count as "this shell has been used".
    #[test]
    fn pty_write_count_tracks_input_not_output() {
        let mut manager = TerminalManager::new(80, 24).unwrap();
        assert_eq!(manager.pty_write_count(), 0, "fresh shell: nothing sent");

        manager.process_mux_output(b"output does not count\n");
        manager.process_data(b"more output\n");
        assert_eq!(manager.pty_write_count(), 0, "output is not input");

        // A write needs a live child: spawn the default shell like the app
        // does for every real tab.
        manager.spawn_shell().expect("spawn");
        manager.write(b"exit\r").expect("write");
        let _ = manager.write_str("echo done\r");
        assert_eq!(manager.pty_write_count(), 2, "each input write counts once");

        manager.paste("echo hi\n").expect("paste");
        assert_eq!(manager.pty_write_count(), 3, "paste is input too");
    }

    /// A mux mirror has no PTY master, so device-query responses generated
    /// while parsing daemon-fed output must be drained and discarded — the
    /// daemon owns the real child and answers its own queries. The bare
    /// `process_data` path keeps them (the reader thread owns draining
    /// there), which doubles as this test's positive control: the
    /// measurement CAN see a non-empty response buffer.
    #[test]
    fn mux_output_discards_query_responses_instead_of_buffering_them() {
        let manager = TerminalManager::new(80, 24).unwrap();

        // Positive control: the bare path leaves CPR replies pending.
        for _ in 0..8 {
            manager.process_data(b"\x1b[6n");
        }
        assert!(
            manager
                .pty_session
                .lock()
                .terminal()
                .read()
                .has_pending_responses(),
            "control: bare process_data leaves query replies pending"
        );

        // A fresh mirror fed the same query stream through the mux
        // pipeline stays empty — every reply drained and discarded.
        let mirror = TerminalManager::new(80, 24).unwrap();
        for _ in 0..64 {
            mirror.process_mux_output(b"\x1b[6n");
        }
        assert!(
            !mirror
                .pty_session
                .lock()
                .terminal()
                .read()
                .has_pending_responses(),
            "mirror query replies must not accumulate"
        );
    }

    /// Daemon-fed feeds must advance the wait-free geometry mirror (ENH-023)
    /// that `cursor_position()`/`size()` serve: the render loop reads the
    /// cursor through it, so a feed that only touches the grid under a raw
    /// `terminal.write()` guard moves the cells but freezes the cursor.
    #[test]
    fn daemon_fed_feeds_advance_the_wait_free_cursor_mirror() {
        let mirror = TerminalManager::new(80, 24).unwrap();
        mirror.process_mux_output(b"abc");
        assert_eq!(
            mirror.cursor_position(),
            (3, 0),
            "mux echo must advance the mirrored cursor the renderer reads"
        );

        mirror.process_mux_output(b"\r\ndef");
        assert_eq!(
            mirror.cursor_position(),
            (3, 1),
            "later mux output must keep the mirrored cursor current"
        );

        let tmux_routed = TerminalManager::new(80, 24).unwrap();
        tmux_routed.process_data(b"abc");
        assert_eq!(
            tmux_routed.cursor_position(),
            (3, 0),
            "the bare tmux-routing feed shares the same mirror"
        );
    }
}
