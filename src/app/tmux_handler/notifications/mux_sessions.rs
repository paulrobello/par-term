//! Profile-free par-mux session management (UX.md A16, A22, M15): attach,
//! create, switch, rename, and end a session from the picker, the palette,
//! or the command line — no profile edit required.
//!
//! Listed sessions attach through the socket that serves them
//! ([`WindowState::begin_mux_attach_at`]), never through the name-derived
//! spawn a profile uses, so a session held by a differently named daemon
//! is reached rather than shadowed by a new empty namesake.

use super::mux::MuxAttachPending;
use super::mux_directory::{
    self, MuxDirectory, MuxExitAction, MuxRestorePolicy, MuxSessionRow, MuxWorkspaceRow,
    PendingScan,
};
use crate::app::window_state::WindowState;
use std::path::{Path, PathBuf};

pub(crate) use crate::session_picker_mux::MuxPickerAction as MuxSessionRequest;

impl WindowState {
    /// The socket directory this window scans and attaches in.
    ///
    /// Under `cfg(test)` only the override counts: a test that attaches or
    /// detaches without setting it must not list (or dial) the developer's
    /// live daemons through the refresh those paths trigger.
    pub(crate) fn mux_socket_dir(&self) -> Option<PathBuf> {
        let override_dir = self.tmux_state.mux_socket_dir_override.clone();
        if cfg!(test) {
            return override_dir;
        }
        override_dir.or_else(mux_directory::default_socket_dir)
    }

    /// The socket a new session named `name` gets: par-term's convention
    /// is one daemon per session, named after it.
    fn mux_socket_for_new(&self, name: &str) -> Option<PathBuf> {
        Some(self.mux_socket_dir()?.join(format!("par-mux-{name}.sock")))
    }

    /// Start a background rescan of the session directory unless one is
    /// already in flight. Called when the picker or palette opens and after
    /// attach, detach, and `%sessions-changed`, so the cached list the
    /// palette reads is fresh without ever blocking a frame.
    pub(crate) fn refresh_mux_directory(&mut self) {
        if self.tmux_state.mux_directory_scan.is_some() {
            return;
        }
        if let Some(dir) = self.mux_socket_dir() {
            self.tmux_state.mux_directory_scan = PendingScan::start(dir);
        }
    }

    /// Apply a finished scan. Returns true when one landed.
    pub(crate) fn poll_mux_directory(&mut self) -> bool {
        let Some(scan) = self.tmux_state.mux_directory_scan.as_ref() else {
            return false;
        };
        match scan.poll() {
            None => false,
            Some(result) => {
                self.tmux_state.mux_directory_scan = None;
                self.tmux_state.mux_directory = Some(result.unwrap_or_else(|()| MuxDirectory {
                    sessions: Vec::new(),
                    workspaces: Vec::new(),
                    layouts: Vec::new(),
                    errors: vec!["par-mux session scan stopped unexpectedly".to_string()],
                }));
                true
            }
        }
    }

    /// Attach this window to the session `name` served by `socket` —
    /// connect-only for a listed session (`spawn` false), connect-or-spawn
    /// for a new one. The worker thread owns the connect; the existing
    /// `poll_mux_attach` finishes on the main thread.
    pub(crate) fn begin_mux_attach_at(&mut self, socket: &Path, name: &str, spawn: bool) {
        if self.tmux_state.mux_attach_pending.is_some() {
            self.show_toast("par-mux: an attach is already in progress");
            return;
        }
        if let Some(reason) = super::mux::mux_attach_refusal(socket) {
            log::error!("par-mux attach to '{name}' refused: {reason}");
            self.record_mux_error(format!("par-mux: attach to '{name}' refused — {reason}"));
            return;
        }
        self.tmux_state.mux_daemon_rx = None;
        self.tmux_state.mux_attach_socket = Some(socket.to_path_buf());
        let (tx, rx) = std::sync::mpsc::channel();
        let socket = socket.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("mux-attach".into())
            .spawn(move || {
                let client = if spawn {
                    par_term_emu_core_rust::mux::MuxClient::connect_or_spawn_at(&socket)
                } else {
                    par_term_emu_core_rust::mux::MuxClient::connect(&socket)
                };
                let _ = tx.send(client);
            });
        match spawned {
            Ok(_) => {
                self.tmux_state.mux_attach_pending = Some(MuxAttachPending {
                    name: name.to_string(),
                    rx,
                });
            }
            Err(e) => {
                log::error!("mux attach worker could not start: {e}");
                self.tmux_state.mux_attach_socket = None;
                self.record_mux_error("par-mux: attach failed (worker thread unavailable)");
            }
        }
    }

    /// Leave the current par-mux session (if any) so another can attach
    /// here, keeping the window alive: a window whose tabs were all
    /// daemon tabs would otherwise be left with none. The first daemon tab
    /// of the next session replaces the placeholder shell.
    fn detach_for_switch(&mut self) {
        if self.tmux_state.transport.is_none() {
            return;
        }
        self.detach_mux_session();
        // The transport is gone, so new_tab_local() spawns the local shell
        // placeholder directly — a plain new_tab() would take the
        // use_mux_by_default route and start a default-session attach that
        // collides with the switch attach. A window that kept local tabs
        // keeps them and needs no placeholder.
        if self.tab_manager.tab_count() == 0 {
            self.new_tab_local();
            if let Some(tab) = self.tab_manager.tabs().first() {
                self.tmux_state.mux_restore_placeholder_tab = Some(tab.id);
            }
        }
    }

    /// Apply a session request from the picker or the palette.
    pub(crate) fn handle_mux_session_request(&mut self, request: MuxSessionRequest) {
        match request {
            MuxSessionRequest::Attach(row) => {
                let already_here = self.tmux_state.transport.is_some()
                    && self.tmux_state.tmux_session_name.as_deref() == Some(row.name.as_str())
                    && self.tmux_state.mux_daemon.as_deref() == Some(row.daemon.as_str());
                if already_here {
                    self.show_toast(format!("par-mux: already attached to '{}'", row.name));
                    return;
                }
                self.detach_for_switch();
                self.tmux_state.mux_daemon = Some(row.daemon.clone());
                self.begin_mux_attach_at(&row.socket, &row.name, false);
                if !row.survives_restore() {
                    self.show_toast(format!(
                        "par-mux: attaching to '{}' (daemon '{}'); it is not reattached on \
                         the next launch",
                        row.name, row.daemon
                    ));
                }
            }
            MuxSessionRequest::Create(name) => {
                if let Some(reason) = crate::session_picker_mux::session_name_refusal(&name) {
                    self.show_toast(format!("par-mux: {reason}"));
                    return;
                }
                let taken = self
                    .tmux_state
                    .mux_directory
                    .as_ref()
                    .is_some_and(|d| d.sessions.iter().any(|s| s.name == name));
                if taken {
                    self.show_toast(format!(
                        "par-mux: a session named '{name}' already exists — attach to it instead"
                    ));
                    return;
                }
                let Some(socket) = self.mux_socket_for_new(&name) else {
                    self.show_toast("par-mux: no socket directory is available");
                    return;
                };
                self.detach_for_switch();
                self.tmux_state.mux_daemon = Some(name.clone());
                self.begin_mux_attach_at(&socket, &name, true);
            }
            MuxSessionRequest::Rename(row, new_name) => {
                self.rename_mux_session(&row, &new_name);
            }
            MuxSessionRequest::Kill(row) => {
                self.kill_mux_session(&row);
            }
            MuxSessionRequest::Detach => {
                if !self.detach_mux_session() {
                    self.show_toast("Not attached to a par-mux session");
                }
            }
            MuxSessionRequest::NewWorkspace {
                socket,
                daemon,
                name,
            } => {
                self.new_mux_workspace(&socket, &daemon, &name);
            }
            MuxSessionRequest::SwitchWorkspace(ws) => {
                self.switch_mux_workspace(&ws);
            }
            MuxSessionRequest::RenameWorkspace(ws, new_name) => {
                self.rename_mux_workspace(&ws, &new_name);
            }
            MuxSessionRequest::KillWorkspace(ws) => {
                self.kill_mux_workspace(&ws);
            }
            MuxSessionRequest::SaveLayout {
                socket,
                daemon,
                name,
            } => {
                self.save_mux_layout(&socket, &daemon, &name);
            }
            MuxSessionRequest::LoadLayout {
                socket,
                daemon,
                name,
                force,
            } => {
                self.load_mux_layout(&socket, &daemon, &name, force);
            }
            MuxSessionRequest::KillLayout {
                socket,
                daemon,
                name,
            } => {
                self.kill_mux_layout(&socket, &daemon, &name);
            }
            MuxSessionRequest::SetExitAction { ws, action } => {
                self.set_mux_workspace_exit_action(&ws, action);
            }
            MuxSessionRequest::SetRestorePolicy { ws, policy } => {
                self.set_mux_workspace_restore_policy(&ws, policy);
            }
        }
        self.focus_state.needs_redraw = true;
        self.request_redraw();
    }

    /// Queue `command` against the daemon at `socket`/`daemon` (QA-015):
    /// ours runs on the attached transport's send worker; a foreign daemon
    /// (a picker action against a daemon this window is not attached to,
    /// never the attached connection's queue) runs its fresh `connect`+
    /// `send` on its own thread, the drain applying the completion when
    /// the mapped reply lands. `complete` receives the mapped result: an
    /// `%error` body is the error string, anything else the reply body.
    fn send_to_daemon_deferred(
        &mut self,
        socket: &Path,
        daemon: &str,
        command: String,
        complete: impl FnOnce(&mut WindowState, &Result<Vec<String>, String>) + Send + 'static,
    ) {
        let ours = self.tmux_state.transport.is_some()
            && self.tmux_state.mux_daemon.as_deref() == Some(daemon);
        if !ours {
            super::mux_deferred::queue_foreign_daemon_command(self, socket, command, complete);
            return;
        }
        self.queue_deferred_mux_command(command, move |ws, result| {
            complete(ws, &map_daemon_reply(result));
        });
    }

    /// Queue one command against the daemon serving `row`.
    fn send_to_session_daemon_deferred(
        &mut self,
        row: &MuxSessionRow,
        command: String,
        complete: impl FnOnce(&mut WindowState, &Result<Vec<String>, String>) + Send + 'static,
    ) {
        let (socket, daemon) = (row.socket.clone(), row.daemon.clone());
        self.send_to_daemon_deferred(&socket, &daemon, command, complete);
    }

    /// Create a workspace on a daemon (`new-workspace -n`): the daemon
    /// makes it active and spawns its first session, so the new row is
    /// landable the moment it exists.
    fn new_mux_workspace(&mut self, socket: &Path, daemon: &str, name: &str) {
        if let Some(reason) = crate::session_picker_mux::workspace_name_refusal(name) {
            self.show_toast(format!("par-mux: {reason}"));
            return;
        }
        let command = format!("new-workspace -n {}", par_term_mux::quote_env_value(name));
        let name = name.to_owned();
        self.send_to_daemon_deferred(socket, daemon, command, move |ws, result| match result {
            Ok(_) => {
                ws.show_toast(format!("par-mux: created workspace '{name}'"));
                ws.refresh_mux_directory();
            }
            Err(e) => ws.record_mux_error(format!("par-mux: new-workspace failed — {e}")),
        });
    }

    /// Land on a listed daemon's workspace (`select-workspace -t +N`). For
    /// this window's own daemon the view follows: the daemon resumes the
    /// workspace's active session as the displayed one, and this window
    /// reattaches to it through the ordinary session-switch flow.
    fn switch_mux_workspace(&mut self, ws: &MuxWorkspaceRow) {
        let ours = self.tmux_state.transport.is_some()
            && self.tmux_state.mux_daemon.as_deref() == Some(ws.daemon.as_str());
        let (socket, daemon, name) = (ws.socket.clone(), ws.daemon.clone(), ws.name.clone());
        let command = format!("select-workspace -t +{}", ws.id);
        self.send_to_daemon_deferred(&socket, &daemon, command, move |ws, result| match result {
            Ok(_) => {
                ws.show_toast(format!("par-mux: switched to workspace '{name}'"));
                ws.refresh_mux_directory();
                if ours {
                    super::mux_deferred::follow_displayed_mux_session(ws);
                }
            }
            Err(e) => ws.record_mux_error(format!("par-mux: select-workspace failed — {e}")),
        });
    }

    /// Rename a listed workspace (`rename-workspace -t +N`).
    fn rename_mux_workspace(&mut self, ws: &MuxWorkspaceRow, new_name: &str) {
        if let Some(reason) = crate::session_picker_mux::workspace_name_refusal(new_name) {
            self.show_toast(format!("par-mux: {reason}"));
            return;
        }
        let command = format!(
            "rename-workspace -t +{} {}",
            ws.id,
            par_term_mux::quote_env_value(new_name)
        );
        let (socket, daemon, name) = (ws.socket.clone(), ws.daemon.clone(), ws.name.clone());
        let new_name = new_name.to_owned();
        self.send_to_daemon_deferred(&socket, &daemon, command, move |ws, result| match result {
            Ok(_) => {
                ws.show_toast(format!(
                    "par-mux: renamed workspace '{name}' to '{new_name}'"
                ));
                ws.refresh_mux_directory();
            }
            Err(e) => ws.record_mux_error(format!("par-mux: rename-workspace failed — {e}")),
        });
    }

    /// End a listed workspace (`kill-workspace -t +N`). When this window's
    /// own session dies with it, the daemon's `%window-close` /
    /// `%sessions-changed` pushes tear the view down, as for End session.
    fn kill_mux_workspace(&mut self, ws: &MuxWorkspaceRow) {
        let command = format!("kill-workspace -t +{}", ws.id);
        let (socket, daemon, name) = (ws.socket.clone(), ws.daemon.clone(), ws.name.clone());
        self.send_to_daemon_deferred(&socket, &daemon, command, move |ws, result| match result {
            Ok(_) => {
                ws.show_toast(format!("par-mux: ended workspace '{name}'"));
                ws.refresh_mux_directory();
            }
            Err(e) => ws.record_mux_error(format!("par-mux: kill-workspace failed — {e}")),
        });
    }

    /// Capture a daemon's pane tree under a name (`save-layout`). The
    /// snapshot is daemon-wide, so no session target rides the verb.
    fn save_mux_layout(&mut self, socket: &Path, daemon: &str, name: &str) {
        if let Some(reason) = crate::session_picker_mux::layout_name_refusal(name) {
            self.show_toast(format!("par-mux: {reason}"));
            return;
        }
        let command = format!("save-layout {}", par_term_mux::quote_env_value(name));
        let name = name.to_owned();
        self.send_to_daemon_deferred(socket, daemon, command, move |ws, result| match result {
            Ok(_) => {
                ws.show_toast(format!("par-mux: layout saved '{name}'"));
                ws.refresh_mux_directory();
            }
            Err(e) => ws.record_mux_error(format!("par-mux: save-layout failed — {e}")),
        });
    }

    /// Replace a daemon's pane tree with a saved layout (`load-layout`).
    /// The picker always confirms before sending, so `force` is true on
    /// every wire path; the daemon's own `-f`-less refusal stays the
    /// backstop if a live pane appeared since the confirm.
    fn load_mux_layout(&mut self, socket: &Path, daemon: &str, name: &str, force: bool) {
        if let Some(reason) = crate::session_picker_mux::layout_name_refusal(name) {
            self.show_toast(format!("par-mux: {reason}"));
            return;
        }
        let force_flag = if force { " -f" } else { "" };
        let command = format!(
            "load-layout{force_flag} {}",
            par_term_mux::quote_env_value(name)
        );
        let name = name.to_owned();
        self.send_to_daemon_deferred(socket, daemon, command, move |ws, result| match result {
            Ok(_) => {
                ws.show_toast(format!("par-mux: layout loaded '{name}'"));
                ws.refresh_mux_directory();
            }
            Err(e) => ws.record_mux_error(format!("par-mux: load-layout failed — {e}")),
        });
    }

    /// Delete a saved layout (`kill-layout`).
    fn kill_mux_layout(&mut self, socket: &Path, daemon: &str, name: &str) {
        let command = format!("kill-layout {}", par_term_mux::quote_env_value(name));
        let name = name.to_owned();
        self.send_to_daemon_deferred(socket, daemon, command, move |ws, result| match result {
            Ok(_) => {
                ws.show_toast(format!("par-mux: layout deleted '{name}'"));
                ws.refresh_mux_directory();
            }
            Err(e) => ws.record_mux_error(format!("par-mux: kill-layout failed — {e}")),
        });
    }

    /// Set a workspace's exit action (`set-exit-action -t +N <action>`).
    /// The daemon replies the resulting effective token; the toast spells
    /// it out so the choice is confirmed in the user's own words.
    fn set_mux_workspace_exit_action(&mut self, ws: &MuxWorkspaceRow, action: MuxExitAction) {
        let command = format!("set-exit-action -t +{} {}", ws.id, action.name());
        let (socket, daemon, name, action_name) = (
            ws.socket.clone(),
            ws.daemon.clone(),
            ws.name.clone(),
            action.name().to_owned(),
        );
        self.send_to_daemon_deferred(&socket, &daemon, command, move |ws, result| match result {
            Ok(_) => {
                ws.show_toast(format!(
                    "par-mux: workspace '{name}' exit action: {action_name}"
                ));
                ws.refresh_mux_directory();
            }
            Err(e) => ws.record_mux_error(format!("par-mux: set-exit-action failed — {e}")),
        });
    }

    /// Set a workspace's restore policy (`set-workspace-restore-policy -t
    /// +N <policy>`). The daemon holds the choice daemon-side and
    /// persists it in its own state file, so the picker only sends the
    /// verb and re-reads the directory; the refreshed bare query is the
    /// proof the choice landed.
    fn set_mux_workspace_restore_policy(&mut self, ws: &MuxWorkspaceRow, policy: MuxRestorePolicy) {
        let command = format!(
            "set-workspace-restore-policy -t +{} {}",
            ws.id,
            policy.name()
        );
        let (socket, daemon, name) = (ws.socket.clone(), ws.daemon.clone(), ws.name.clone());
        self.send_to_daemon_deferred(&socket, &daemon, command, move |ws, result| match result {
            Ok(body)
                if crate::session_picker_mux::restore_policy_from_reply(body) == Some(policy) =>
            {
                ws.show_toast(format!(
                    "par-mux: workspace '{name}' restore policy: {}",
                    policy.name()
                ));
                ws.refresh_mux_directory();
            }
            Ok(body) => ws.record_mux_error(format!(
                "par-mux: set-workspace-restore-policy failed — {}",
                body.join(" ")
            )),
            Err(e) => ws.record_mux_error(format!(
                "par-mux: set-workspace-restore-policy failed — {e}"
            )),
        });
    }

    /// Rename a listed session (UX.md UP1, `rename-session`).
    fn rename_mux_session(&mut self, row: &MuxSessionRow, new_name: &str) {
        if let Some(reason) = crate::session_picker_mux::session_name_refusal(new_name) {
            self.show_toast(format!("par-mux: {reason}"));
            return;
        }
        let command = format!(
            "rename-session -t ${} {}",
            row.id,
            par_term_mux::quote_env_value(new_name)
        );
        let name = row.name.clone();
        let new_name = new_name.to_owned();
        self.send_to_session_daemon_deferred(row, command, move |ws, result| match result {
            Ok(_) => {
                ws.show_toast(format!("par-mux: renamed '{name}' to '{new_name}'"));
                ws.refresh_mux_directory();
            }
            Err(e) => ws.record_mux_error(format!("par-mux: rename failed — {e}")),
        });
    }

    /// End a listed session (UX.md UP2, `kill-session`). When it is this
    /// window's own session, the daemon's `%window-close` /
    /// `%sessions-changed` pushes tear the view down, as for End session
    /// in the last-tab dialog.
    fn kill_mux_session(&mut self, row: &MuxSessionRow) {
        let command = format!("kill-session -t ${}", row.id);
        let name = row.name.clone();
        self.send_to_session_daemon_deferred(row, command, move |ws, result| match result {
            Ok(_) => {
                ws.show_toast(format!("par-mux: ended session '{name}'"));
                ws.refresh_mux_directory();
            }
            Err(e) => ws.record_mux_error(format!("par-mux: kill-session failed — {e}")),
        });
    }

    /// M15 / A22: attach this window to `name` without a profile — the CLI
    /// `--attach` and the `mux_auto_attach` config key land here. Which
    /// daemon serves `name` is decided on the attach worker, off the event
    /// loop: a listed session attaches through its socket; an unknown name
    /// creates the session in its own daemon (par-term's
    /// one-daemon-per-session convention).
    pub(crate) fn attach_mux_session_by_name(&mut self, name: &str) {
        self.attach_by_name(name, true);
    }

    /// [`Self::attach_mux_session_by_name`]'s worker, with the create
    /// fallback optional: a hand-bound `attach_mux_session:<name>` finds a
    /// running session this way when the cached list is not filled yet,
    /// and must never create one. The fallback runs only behind a scan
    /// that answered for every daemon — a scan error is reported as a
    /// retryable miss, never treated as an absence.
    fn attach_by_name(&mut self, name: &str, create_missing: bool) {
        if let Some(reason) = crate::session_picker_mux::session_name_refusal(name) {
            self.show_toast(format!("par-mux: cannot attach to '{name}' — {reason}"));
            return;
        }
        if self.tmux_state.mux_attach_pending.is_some() {
            self.show_toast("par-mux: an attach is already in progress");
            return;
        }
        // An explicit `PAR_MUX_SOCKET` (outside any pane — the pane env
        // contract sets `PAR_MUX_ENV=1`, and a pane's inherited socket
        // names its HOST, not a user's choice) wins over the
        // named-directory scan, and no other daemon is ever spawned: a
        // missing session is created on the named daemon by the finish
        // side's attach, never on a fresh named socket (card 01a1f5f0b —
        // the silent spawn left the intended daemon unread while the app
        // talked to one nobody fed). The create-missing flow only: the
        // hand-bound path must never create, and a custom-socket daemon
        // is invisible to the directory it resolves from. The env path
        // needs no socket directory, so it bypasses that gate.
        let env_socket = if create_missing && std::env::var_os("PAR_MUX_ENV").is_none() {
            std::env::var_os("PAR_MUX_SOCKET").map(std::path::PathBuf::from)
        } else {
            None
        };
        let dir = if env_socket.is_some() {
            None
        } else {
            let Some(dir) = self.mux_socket_dir() else {
                self.show_toast("par-mux: no socket directory is available");
                return;
            };
            Some(dir)
        };
        self.detach_for_switch();
        self.tmux_state.mux_attach_socket = None;
        let (tx, rx) = std::sync::mpsc::channel();
        let (daemon_tx, daemon_rx) = std::sync::mpsc::channel();
        let wanted = name.to_string();
        let spawned = std::thread::Builder::new()
            .name("mux-attach".into())
            .spawn(move || {
                if let Some(env_socket) = env_socket {
                    let client = par_term_emu_core_rust::mux::MuxClient::connect(&env_socket)
                        .map_err(|e| {
                            std::io::Error::new(
                                e.kind(),
                                format!(
                                    "PAR_MUX_SOCKET {} has no running daemon: {e}",
                                    env_socket.display()
                                ),
                            )
                        });
                    if client.is_ok() {
                        let daemon = env_socket
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| wanted.clone())
                            .trim_start_matches("par-mux-")
                            .to_string();
                        let _ = daemon_tx.send((daemon, env_socket));
                    }
                    let _ = tx.send(client);
                    return;
                }
                let dir = dir.expect("the scan path always carries a directory");
                let scan_out = mux_directory::scan(&dir, mux_directory::DAEMON_QUERY_DEADLINE);
                // Scan-miss handling: a scan that did not answer for every
                // daemon says nothing about `wanted` — a session may be
                // running behind the daemon that missed the query window.
                // Treating that miss as "absent" would let the
                // create-missing fallback attach a freshly spawned daemon
                // named after a session the user asked to find (the
                // wrong-daemon flavor, card 01a22035). Only a scan that
                // answered for every daemon may vouch for an absence.
                let scan_clean = scan_out.errors.is_empty();
                let listed = if scan_clean {
                    scan_out.sessions.iter().find(|s| s.name == wanted).cloned()
                } else {
                    None
                };
                let client = match listed {
                    Some(row) => {
                        let _ = daemon_tx.send((row.daemon.clone(), row.socket.clone()));
                        par_term_emu_core_rust::mux::MuxClient::connect(&row.socket)
                    }
                    None if create_missing && scan_clean => {
                        let socket = dir.join(format!("par-mux-{wanted}.sock"));
                        let _ = daemon_tx.send((wanted.clone(), socket.clone()));
                        par_term_emu_core_rust::mux::MuxClient::connect_or_spawn_at(&socket)
                    }
                    None => {
                        // A scan error is not an empty result: the miss is
                        // reported as retryable (reissuing the attach
                        // rescans) rather than falling through to the
                        // create-missing spawn — or, on the hand-bound
                        // path, rather than claiming the session does not
                        // exist.
                        let why = if scan_clean {
                            (
                                std::io::ErrorKind::NotFound,
                                format!("no running session named '{wanted}'"),
                            )
                        } else {
                            (
                                std::io::ErrorKind::TimedOut,
                                format!(
                                    "the directory scan did not answer for every daemon ({}) \
                                     — attach again to retry the scan; not creating '{wanted}'",
                                    scan_out.errors.join("; ")
                                ),
                            )
                        };
                        Err(std::io::Error::new(why.0, why.1))
                    }
                };
                let _ = tx.send(client);
            });
        match spawned {
            Ok(_) => {
                self.tmux_state.mux_daemon_rx = Some(daemon_rx);
                self.tmux_state.mux_attach_pending = Some(MuxAttachPending {
                    name: name.to_string(),
                    rx,
                });
            }
            Err(e) => {
                log::error!("mux attach worker could not start: {e}");
                self.record_mux_error("par-mux: attach failed (worker thread unavailable)");
            }
        }
    }

    /// Dispatch an `attach_mux_session:<daemon>/<name>` palette row or
    /// binding against the cached directory. A name no daemon lists is
    /// refused with a toast rather than silently creating a session.
    pub(crate) fn dispatch_attach_mux_session(&mut self, action: &str) -> bool {
        let resolved =
            resolve_attach_id(action, self.tmux_state.mux_directory.as_ref()).map(|r| r.cloned());
        match resolved {
            Some(Ok(row)) => {
                self.handle_mux_session_request(MuxSessionRequest::Attach(row));
                true
            }
            Some(Err(name)) => {
                // Not in the cached list — which may simply be unfilled (a
                // binding pressed right after launch). Look it up on the
                // attach worker; a name no daemon lists fails there with a
                // chip error, and nothing is created.
                self.attach_by_name(&name, false);
                true
            }
            None => false,
        }
    }

    /// Palette rows for the cached directory (A22): one attach row per
    /// listed session plus New Session. Reads the cache only — the palette
    /// never waits on a daemon.
    pub(crate) fn mux_session_palette_rows(
        tmux_state: &crate::app::tmux_handler::tmux_state::TmuxState,
    ) -> Vec<crate::command_palette::catalog::PaletteEntry> {
        let mut rows = Vec::new();
        let attached = tmux_state
            .transport
            .as_ref()
            .and(tmux_state.tmux_session_name.as_deref());
        if let Some(dir) = &tmux_state.mux_directory {
            for session in &dir.sessions {
                if attached == Some(session.name.as_str())
                    && tmux_state.mux_daemon.as_deref() == Some(session.daemon.as_str())
                {
                    continue;
                }
                let label = if session.survives_restore() {
                    format!("Attach par-mux Session: {}", session.name)
                } else {
                    format!(
                        "Attach par-mux Session: {} (daemon {})",
                        session.name, session.daemon
                    )
                };
                rows.push(crate::command_palette::catalog::PaletteEntry {
                    action_id: attach_action_id(session),
                    label,
                    chord: None,
                    priority: 0,
                });
            }
        }
        rows
    }
}

/// The `send_to_daemon_deferred` reply mapping: an `%error` body is the
/// failure string, anything else is success.
pub(super) fn map_daemon_reply(
    reply: &std::io::Result<Vec<String>>,
) -> Result<Vec<String>, String> {
    match reply {
        Ok(body) if body.iter().any(|l| l.starts_with("%error")) => Err(body.join(" ")),
        Ok(body) => Ok(body.clone()),
        Err(e) => Err(e.to_string()),
    }
}

/// The runtime palette id that attaches `row`: `attach_mux_session:<daemon>/<name>`.
pub(crate) fn attach_action_id(row: &MuxSessionRow) -> String {
    format!("attach_mux_session:{}/{}", row.daemon, row.name)
}

/// Resolve an `attach_mux_session:` id against the cached directory.
/// `<name>` alone (no daemon) is accepted for hand-written bindings and
/// resolves by session name.
pub(crate) fn resolve_attach_id<'a>(
    id: &str,
    directory: Option<&'a MuxDirectory>,
) -> Option<Result<&'a MuxSessionRow, String>> {
    let spec = id.strip_prefix("attach_mux_session:")?;
    let (daemon, name) = match spec.split_once('/') {
        Some((daemon, name)) => (Some(daemon), name),
        None => (None, spec),
    };
    let found = directory.and_then(|d| {
        d.sessions
            .iter()
            .find(|s| s.name == name && daemon.is_none_or(|dn| dn == s.daemon))
    });
    Some(found.ok_or_else(|| name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(daemon: &str, name: &str) -> MuxSessionRow {
        MuxSessionRow {
            socket: PathBuf::from(format!("/s/par-mux-{daemon}.sock")),
            daemon: daemon.to_string(),
            id: 0,
            name: name.to_string(),
            workspace_name: String::new(),
        }
    }

    #[test]
    fn attach_ids_round_trip_through_the_directory() {
        let dir = MuxDirectory {
            sessions: vec![row("work", "work"), row("default", "scratch")],
            workspaces: vec![],
            layouts: vec![],
            errors: vec![],
        };
        let id = attach_action_id(&dir.sessions[1]);
        assert_eq!(id, "attach_mux_session:default/scratch");
        assert_eq!(
            resolve_attach_id(&id, Some(&dir)),
            Some(Ok(&dir.sessions[1]))
        );
        assert_eq!(
            resolve_attach_id("attach_mux_session:work", Some(&dir)),
            Some(Ok(&dir.sessions[0])),
            "a bare name resolves by session name"
        );
        assert_eq!(
            resolve_attach_id("attach_mux_session:gone", Some(&dir)),
            Some(Err("gone".to_string()))
        );
        assert_eq!(resolve_attach_id("new_tab", Some(&dir)), None);
    }
}
