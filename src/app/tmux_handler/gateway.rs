//! tmux gateway session management and I/O routing.
//!
//! Covers:
//! - Session lifecycle: initiate, attach, disconnect, status queries
//! - Input routing: send_input_via_tmux, paste_via_tmux, tmux prefix-table keys
//! - Pane operations: split_pane_via_tmux, close_pane_via_tmux
//! - Clipboard + resize synchronization
//!
//! Profile auto-application on session connect lives in `gateway_profile`.

use crate::app::window_state::WindowState;
use crate::tmux::{SessionState, TmuxSession};

impl WindowState {
    // =========================================================================
    // Gateway Mode Session Management
    // =========================================================================

    /// Initiate a new tmux session via gateway mode.
    ///
    /// This writes `tmux -CC new-session` to the active tab's PTY and enables
    /// tmux control mode parsing. The session will be fully connected once we
    /// receive the `%session-changed` notification.
    ///
    /// # Arguments
    /// * `session_name` - Optional session name. If None, tmux will auto-generate one.
    pub fn initiate_tmux_gateway(&mut self, session_name: Option<&str>) -> anyhow::Result<()> {
        if !self.config.load().tmux.tmux_enabled {
            anyhow::bail!("tmux integration is disabled");
        }

        if self.tmux_state.tmux_session.is_some() && self.is_tmux_connected() {
            anyhow::bail!("Already connected to a tmux session");
        }

        crate::debug_info!(
            "TMUX",
            "Initiating gateway mode session: {:?}",
            session_name.unwrap_or("(auto)")
        );

        // An unnamed request uses `tmux_default_session` when set. It goes
        // through attach-or-create (`-A`) like a named one, so a default
        // session that already exists is reused instead of failing.
        let default_session = self
            .config
            .load()
            .tmux
            .tmux_default_session
            .clone()
            .filter(|name| !name.trim().is_empty());
        let cmd = match session_name.or(default_session.as_deref()) {
            Some(name) => TmuxSession::create_or_attach_command(name),
            None => TmuxSession::create_new_command(None),
        };

        // Get the active tab ID and write the command to its PTY
        let gateway_tab_id = self
            .tab_manager
            .active_tab_id()
            .ok_or_else(|| anyhow::anyhow!("No active tab available for tmux gateway"))?;

        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| anyhow::anyhow!("No active tab available for tmux gateway"))?;

        // Write the command to the PTY
        // try_lock: intentional — initiate_tmux_gateway is user-initiated but called from
        // the sync event loop context. If the terminal is locked by the async PTY reader
        // the command cannot be sent. On miss: bails with an error so the caller can retry.
        if let Ok(term) = tab.terminal.try_read() {
            crate::debug_info!(
                "TMUX",
                "Writing gateway command to tab {}: {}",
                gateway_tab_id,
                cmd.trim()
            );
            term.write(cmd.as_bytes())?;
            // Enable tmux control mode parsing AFTER writing the command
            term.set_tmux_control_mode(true);
            crate::debug_info!(
                "TMUX",
                "Enabled tmux control mode parsing on tab {}",
                gateway_tab_id
            );
        } else {
            anyhow::bail!("Could not acquire terminal lock");
        }

        // Mark this tab as the gateway
        tab.tmux.tmux_gateway_active = true;

        // Store the gateway tab ID so we know where to send commands
        self.tmux_state.tmux_gateway_tab_id = Some(gateway_tab_id);
        crate::debug_info!(
            "TMUX",
            "Gateway tab set to {}, state: Initiating",
            gateway_tab_id
        );

        // Create session and set gateway state
        let mut session = TmuxSession::new();
        session.set_gateway_initiating();
        self.tmux_state.tmux_session = Some(session);

        // Show toast
        self.show_toast("tmux: Connecting...");

        Ok(())
    }

    /// Attach to an existing tmux session via gateway mode.
    ///
    /// This writes `tmux -CC attach -t session` to the active tab's PTY.
    pub fn attach_tmux_gateway(&mut self, session_name: &str) -> anyhow::Result<()> {
        if !self.config.load().tmux.tmux_enabled {
            anyhow::bail!("tmux integration is disabled");
        }

        if self.tmux_state.tmux_session.is_some() && self.is_tmux_connected() {
            anyhow::bail!("Already connected to a tmux session");
        }

        crate::debug_info!("TMUX", "Attaching to session via gateway: {}", session_name);

        // Generate the attach command
        let cmd = TmuxSession::create_attach_command(session_name);

        // Get the active tab ID and write the command to its PTY
        let gateway_tab_id = self
            .tab_manager
            .active_tab_id()
            .ok_or_else(|| anyhow::anyhow!("No active tab available for tmux gateway"))?;

        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| anyhow::anyhow!("No active tab available for tmux gateway"))?;

        // Write the command to the PTY
        // try_lock: intentional — same rationale as initiate_tmux_gateway. On miss: bails
        // so the user can retry the attach operation explicitly.
        if let Ok(term) = tab.terminal.try_read() {
            crate::debug_info!(
                "TMUX",
                "Writing attach command to tab {}: {}",
                gateway_tab_id,
                cmd.trim()
            );
            term.write(cmd.as_bytes())?;
            term.set_tmux_control_mode(true);
            crate::debug_info!(
                "TMUX",
                "Enabled tmux control mode parsing on tab {}",
                gateway_tab_id
            );
        } else {
            anyhow::bail!("Could not acquire terminal lock");
        }

        // Mark this tab as the gateway
        tab.tmux.tmux_gateway_active = true;

        // Store the gateway tab ID so we know where to send commands
        self.tmux_state.tmux_gateway_tab_id = Some(gateway_tab_id);
        crate::debug_info!(
            "TMUX",
            "Gateway tab set to {}, state: Initiating",
            gateway_tab_id
        );

        // Create session and set gateway state
        let mut session = TmuxSession::new();
        session.set_gateway_initiating();
        self.tmux_state.tmux_session = Some(session);

        // Show toast
        self.show_toast(format!("tmux: Attaching to '{}'...", session_name));

        Ok(())
    }

    /// Disconnect from the current tmux session
    pub fn disconnect_tmux_session(&mut self) {
        // Restore gateway tab visibility before clearing state
        self.show_gateway_tab();

        // Clear the gateway tab ID
        self.tmux_state.tmux_gateway_tab_id = None;

        // First, disable tmux control mode on any gateway tabs
        for tab in self.tab_manager.tabs_mut() {
            if tab.tmux.tmux_gateway_active {
                tab.tmux.tmux_gateway_active = false;
                // try_lock: intentional — disconnect is called from the sync event loop.
                // On miss: control mode stays on the terminal until the next frame; benign
                // since the session is already being torn down and no further output arrives.
                if let Ok(term) = tab.terminal.try_read() {
                    term.set_tmux_control_mode(false);
                }
            }
        }

        if let Some(mut session) = self.tmux_state.tmux_session.take() {
            crate::debug_info!("TMUX", "Disconnecting from tmux session");
            session.disconnect();
        }

        // Clear session name
        self.tmux_state.tmux_session_name = None;

        // Reset sync state
        self.tmux_state.tmux_sync = crate::tmux::TmuxSync::new();

        // Reset window title (now without tmux info)
        self.update_window_title_with_tmux();
    }

    /// Check if tmux session is active
    pub fn is_tmux_connected(&self) -> bool {
        self.tmux_state
            .tmux_session
            .as_ref()
            .is_some_and(|s| s.state() == SessionState::Connected)
    }

    /// Return true when a `tmux*` process is running under the active tab's
    /// shell. Used by the input path to decide whether to encode Shift+Enter
    /// as raw LF (iTerm2 convention) or as a CSI-u extended-keys sequence
    /// that tmux's `extended-keys on` parser can relay to the inner app in
    /// whatever keyboard protocol that app has negotiated (kitty/modifyOtherKeys).
    pub fn shell_has_tmux_child(&self) -> bool {
        use std::sync::atomic::Ordering;
        let tab = match self.tab_manager.active_tab() {
            Some(t) => t,
            None => return false,
        };
        // Cache fallback: on `try_read` contention (frequent in release/LTO
        // builds because the renderer holds the write lock briefly on every
        // frame), fall back to the last-known result rather than reporting
        // "no tmux". Returning `false` here was causing the Shift+Enter
        // handler to send raw LF in shell context, which tmux mangles into
        // Ctrl+J. See cached_has_tmux_child docs in src/tab/mod.rs.
        match tab.terminal.try_read() {
            Ok(term) => {
                let has = term
                    .get_running_child_processes(&[])
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case("tmux") || name.starts_with("tmux"));
                tab.cached_has_tmux_child.store(has, Ordering::Relaxed);
                has
            }
            Err(_) => tab.cached_has_tmux_child.load(Ordering::Relaxed),
        }
    }

    /// Check if gateway mode is active (connected or connecting)
    pub fn is_gateway_active(&self) -> bool {
        self.tmux_state
            .tmux_session
            .as_ref()
            .is_some_and(|s| s.is_gateway_active())
    }

    /// Update the tmux focused pane when a native pane is focused
    ///
    /// This should be called when the user clicks on a pane to ensure
    /// input is routed to the correct tmux pane. Callers hit-test the
    /// ACTIVE tab's panes, so the pane resolves within that tab — native
    /// pane ids restart at 1 in every tab, and the pane id alone would be
    /// ambiguous across daemon windows.
    pub fn set_tmux_focused_pane_from_native(&mut self, native_pane_id: crate::pane::PaneId) {
        let Some(active_tab) = self.tab_manager.active_tab() else {
            return;
        };
        let Some(tmux_pane_id) = self
            .tmux_state
            .tmux_pane_in_tab(active_tab.id, native_pane_id)
        else {
            return;
        };
        crate::debug_info!(
            "TMUX",
            "Setting focused pane: native {} -> tmux %{}",
            native_pane_id,
            tmux_pane_id
        );
        if let Some(session) = &mut self.tmux_state.tmux_session {
            session.set_focused_pane(Some(tmux_pane_id));
        } else if self.tmux_state.transport.is_some() {
            // par-mux transport: remember the focused pane for input routing.
            self.tmux_state.mux_focused_pane = Some(tmux_pane_id);
            // Focusing a done agent's pane is seeing it — clear the
            // done-unseen mark (roster surfaces render it as done + nerd check).
            #[cfg(feature = "mux")]
            self.tmux_state.agent_roster.mark_seen(tmux_pane_id);
        }
    }

    /// Focus the native pane backing a tmux/par-mux pane id — the target of
    /// the agent-roster palette picker's `agent-roster-focus:<pane>` rows
    /// (A2b task 3). Returns `false` when no native pane currently maps to
    /// the id (session ended, layout mid-rebuild) or the owning tab is gone;
    /// the caller logs and no-ops.
    pub(crate) fn focus_agent_roster_pane(&mut self, tmux_pane_id: u64) -> bool {
        // Synthetic local namespace: resolve through the detector's pane
        // scan instead of the daemon pane map.
        #[cfg(feature = "mux")]
        if super::notifications::agent_roster::AgentRoster::is_local_pane(tmux_pane_id) {
            return super::notifications::local_roster::focus_local_roster_pane(self, tmux_pane_id);
        }
        let Some((owner_tab_id, native_pane_id)) = self.tmux_state.tmux_pane_owner(tmux_pane_id)
        else {
            return false;
        };
        // D7 (UX.md M4): the owning tab may be HIDDEN — its last pane was
        // closed while the daemon window kept running. Selecting the agent
        // is a request to see that pane again, so the tab re-shows.
        let Some(tab) = self.tab_manager.get_tab_mut(owner_tab_id) else {
            return false;
        };
        tab.is_hidden = false;
        // 1-based over VISIBLE tabs, the switch_to_tab_index contract. The
        // owner counts as visible now whether or not it was when the row
        // was picked — and computing the index over all tabs, 0-based,
        // landed one tab to the left of the intended one (UX.md M13/B5).
        let Some(visible_index) = self
            .tab_manager
            .visible_tabs()
            .iter()
            .position(|t| t.id == owner_tab_id)
        else {
            return false;
        };
        self.switch_to_tab_index(visible_index + 1);
        if let Some(tab) = self.tab_manager.active_tab_mut()
            && let Some(pm) = tab.pane_manager_mut()
        {
            pm.focus_pane(native_pane_id);
        }
        // Sync the tmux/mux side so input routes to the newly focused pane.
        self.set_tmux_focused_pane_from_native(native_pane_id);
        self.set_scroll_target(0);
        self.focus_state.needs_redraw = true;
        self.request_redraw();
        true
    }

    // =========================================================================
    // Gateway Mode Input Routing
    // =========================================================================

    /// Write a command to the gateway tab's terminal.
    ///
    /// The gateway tab is where the tmux control mode connection lives.
    /// All tmux commands must be written to this tab, not the active tab.
    pub(crate) fn write_to_gateway(&self, cmd: &str) -> bool {
        let gateway_tab_id = match self.tmux_state.tmux_gateway_tab_id {
            Some(id) => id,
            None => {
                crate::debug_trace!("TMUX", "No gateway tab ID set");
                return false;
            }
        };

        if let Some(tab) = self.tab_manager.get_tab(gateway_tab_id)
            && tab.tmux.tmux_gateway_active
        {
            return match crate::app::input_events::queue_terminal_input(
                &tab.terminal,
                cmd.as_bytes().to_vec(),
            ) {
                Ok(()) => true,
                Err(e) => {
                    log::warn!("tmux gateway command not queued: {e}");
                    false
                }
            };
        }

        crate::debug_trace!("TMUX", "Failed to write to gateway tab");
        false
    }

    /// Split the current pane via tmux control mode.
    ///
    /// Writes split-window command to the gateway PTY.
    ///
    /// # Arguments
    /// * `vertical` - true for vertical split (side by side), false for horizontal (stacked)
    ///
    /// Returns true if the command was sent successfully.
    pub fn split_pane_via_tmux(&self, vertical: bool) -> bool {
        if !self.config.load().tmux.tmux_enabled || !self.is_tmux_connected() {
            return false;
        }

        let session = match &self.tmux_state.tmux_session {
            Some(s) => s,
            None => return false,
        };

        // Get the focused pane ID
        let pane_id = session.focused_pane();

        // Format the split command
        let cmd = if vertical {
            match pane_id {
                Some(id) => format!("split-window -h -t %{}\n", id),
                None => "split-window -h\n".to_string(),
            }
        } else {
            match pane_id {
                Some(id) => format!("split-window -v -t %{}\n", id),
                None => "split-window -v\n".to_string(),
            }
        };

        // Write to gateway tab
        if self.write_to_gateway(&cmd) {
            crate::debug_info!(
                "TMUX",
                "Sent {} split command via gateway",
                if vertical { "vertical" } else { "horizontal" }
            );
            return true;
        }

        false
    }

    /// Close the focused pane via tmux control mode.
    ///
    /// Writes kill-pane command to the gateway PTY.
    ///
    /// Returns true if the command was sent successfully.
    pub fn close_pane_via_tmux(&self) -> bool {
        if !self.config.load().tmux.tmux_enabled || !self.is_tmux_connected() {
            return false;
        }

        let session = match &self.tmux_state.tmux_session {
            Some(s) => s,
            None => return false,
        };

        // Get the focused pane ID
        let pane_id = match session.focused_pane() {
            Some(id) => id,
            None => {
                crate::debug_info!("TMUX", "No focused pane to close");
                return false;
            }
        };

        let cmd = format!("kill-pane -t %{}\n", pane_id);

        // Write to gateway tab
        if self.write_to_gateway(&cmd) {
            crate::debug_info!("TMUX", "Sent kill-pane command for pane %{}", pane_id);
            return true;
        }

        false
    }

    /// Sync clipboard content to tmux paste buffer.
    ///
    /// Writes set-buffer command to the gateway PTY, or to the par-mux
    /// daemon when a mux transport is attached (the panes live daemon-side
    /// and there is no gateway tab to write to).
    ///
    /// Returns true if the command was queued (or, on the gateway path,
    /// written) successfully.
    pub fn sync_clipboard_to_tmux(&mut self, content: &str) -> bool {
        // Check if clipboard sync is enabled
        if !self.config.load().tmux.tmux_clipboard_sync {
            return false;
        }

        // Don't sync empty content
        if content.is_empty() {
            return false;
        }

        let cmd = crate::tmux::set_buffer_command(content);

        // par-mux transport: set-buffer is session-wide (the daemon's
        // single default buffer), so the command needs no pane target.
        // QA-015: queued on the send worker; the reply is only logged and
        // lands through the drain.
        #[cfg(feature = "mux")]
        if self.tmux_state.transport.is_some() {
            let content_len = content.len();
            self.queue_deferred_mux_command(cmd, move |_, result| match result {
                Ok(_) => {
                    crate::debug_trace!("MUX", "Synced {content_len} chars to daemon paste buffer")
                }
                Err(e) => crate::debug_error!("MUX", "set-buffer failed: {e}"),
            });
            return true;
        }

        if !self.config.load().tmux.tmux_enabled || !self.is_tmux_connected() {
            return false;
        }

        // Write to gateway tab
        if self.write_to_gateway(&format!("{cmd}\n")) {
            crate::debug_trace!(
                "TMUX",
                "Synced {} chars to tmux paste buffer",
                content.len()
            );
            return true;
        }

        false
    }

    // =========================================================================
    // Pane Resize Sync
    // =========================================================================

    /// Sync pane resize to tmux after a divider drag.
    ///
    /// When the user resizes panes by dragging a divider in par-term, this
    /// sends the new pane sizes to tmux so external clients see the same layout.
    ///
    /// # Arguments
    /// * `is_horizontal_divider` - true if dragging a horizontal divider (changes heights),
    ///   false if dragging a vertical divider (changes widths)
    pub fn sync_pane_resize_to_tmux(&mut self, is_horizontal_divider: bool) {
        // par-mux transport: the same absolute resize-pane form, sent
        // through the daemon client. Without it a divider drag resized only
        // the native panes — the daemon PTYs kept their old size and never
        // sent SIGWINCH, so htop and friends never reflowed.
        #[cfg(feature = "mux")]
        let mux_attached = self.tmux_state.transport.is_some();
        #[cfg(not(feature = "mux"))]
        let mux_attached = false;

        // Only sync if tmux gateway is active (or a mux transport is)
        if !self.is_gateway_active() && !mux_attached {
            return;
        }

        // Cell dimensions from the renderer; without one (headless tests),
        // from the mirror itself: a daemon-driven pane's terminal holds its
        // daemon grid size.
        let (cell_width, cell_height) = match &self.renderer {
            Some(r) => (r.cell_width(), r.cell_height()),
            None => match self.mirror_cell_metrics() {
                Some(m) => m,
                None => return,
            },
        };

        // The zoomed pane's daemon identity, captured while sizing panes:
        // an accepted resize of it re-asserts the zoom after the loop.
        let mut zoomed_tmux_pane: Option<crate::tmux::TmuxPaneId> = None;

        // Get pane sizes from active tab's pane manager, each pane with its
        // daemon-fed grid: the grid holds the pane's SESSION-scale extent,
        // which diverges from the window-scale bounds whenever the session
        // is sized to a smaller attached client.
        let pane_extents: Vec<(crate::tmux::TmuxPaneId, f32, f32, usize, usize)> = if let Some(tab) =
            self.tab_manager.active_tab()
            && let Some(pm) = tab.pane_manager()
        {
            pm.all_panes()
                .iter()
                .filter_map(|pane| {
                    // Get the tmux pane ID for this native pane (tab-scoped:
                    // pane ids restart at 1 in every tab)
                    let tmux_pane_id = self.tmux_state.tmux_pane_in_tab(tab.id, pane.id)?;
                    // While zoomed, the zoomed pane's bounds are the whole
                    // tab; the daemon owns the tree cell beneath, and a
                    // full-tab extent would be rejected as spanning the
                    // axis — size that cell, not the zoom display.
                    let bounds = if pm.zoomed_pane_id() == Some(pane.id) {
                        zoomed_tmux_pane = Some(tmux_pane_id);
                        pm.zoomed_pane_tree_bounds().unwrap_or(pane.bounds)
                    } else {
                        pane.bounds
                    };
                    let (grid_cols, grid_rows) = pane
                        .terminal
                        .try_read()
                        .ok()
                        .map(|t| t.dimensions())
                        .unwrap_or((0, 0));
                    Some((
                        tmux_pane_id,
                        bounds.width / cell_width,
                        bounds.height / cell_height,
                        grid_cols,
                        grid_rows,
                    ))
                })
                .collect()
        } else {
            return;
        };

        // Map the window-scale extents into the daemon's session scale
        // before sending: the session grid is the smallest attached
        // client's, so raw bounds-derived cells overflow it and the daemon
        // honors the oversized request by clamping the sibling pane to 1
        // column (it renders as gone on every client). Scaling each request
        // by the grids' share of the bounds keeps the requested layout's
        // proportions at the size the session actually has. The zoomed pane
        // is excluded from both sums: its mirror grid holds the full-window
        // zoom size, not the extent of the tree cell its request sizes.
        let zoomed = zoomed_tmux_pane;
        let laid_out = pane_extents.iter().filter(|p| Some(p.0) != zoomed);
        let grid_cols_total: f32 = laid_out.clone().map(|p| p.3 as f32).sum();
        let grid_rows_total: f32 = laid_out.clone().map(|p| p.4 as f32).sum();
        let bounds_cols_total: f32 = laid_out.clone().map(|p| p.1).sum();
        let bounds_rows_total: f32 = laid_out.map(|p| p.2).sum();
        let cols_scale = if grid_cols_total > 0.0 && bounds_cols_total > 0.0 {
            grid_cols_total / bounds_cols_total
        } else {
            1.0
        };
        let rows_scale = if grid_rows_total > 0.0 && bounds_rows_total > 0.0 {
            grid_rows_total / bounds_rows_total
        } else {
            1.0
        };
        let pane_sizes: Vec<(crate::tmux::TmuxPaneId, usize, usize)> = pane_extents
            .into_iter()
            .map(|(tmux_pane_id, bounds_cols, bounds_rows, _, _)| {
                (
                    tmux_pane_id,
                    (bounds_cols * cols_scale).round().max(1.0) as usize,
                    (bounds_rows * rows_scale).round().max(1.0) as usize,
                )
            })
            .collect();

        // Send resize commands for each pane, but only for the dimension that changed
        // Horizontal divider: changes height (rows) - use -y
        // Vertical divider: changes width (cols) - use -x
        for (tmux_pane_id, cols, rows) in pane_sizes {
            let cmd = if is_horizontal_divider {
                format!("resize-pane -t %{} -y {}\n", tmux_pane_id, rows)
            } else {
                format!("resize-pane -t %{} -x {}\n", tmux_pane_id, cols)
            };
            // QA-015: each resize rides the send worker in queue order, and
            // an accepted resize of the ZOOMED pane re-asserts the zoom from
            // its completion — the `-Z` queues behind every resize above,
            // so a later sibling resize cannot unzoom again.
            #[cfg(feature = "mux")]
            if mux_attached {
                let axis = if is_horizontal_divider {
                    "height"
                } else {
                    "width"
                };
                let amount = if is_horizontal_divider { rows } else { cols };
                self.queue_deferred_mux_command(cmd.trim_end().to_string(), move |ws, result| {
                    match result {
                        Ok(lines) => {
                            // The daemon's reply is an empty body only when
                            // it accepted the resize (a non-empty one is an
                            // %error block, which leaves the daemon
                            // untouched).
                            if zoomed_tmux_pane == Some(tmux_pane_id)
                                && lines.iter().all(|l| l.trim().is_empty())
                            {
                                ws.queue_zoom_reassert(tmux_pane_id);
                            }
                            crate::debug_info!(
                                "TMUX",
                                "Synced pane %{tmux_pane_id} {axis} resize to {amount}"
                            );
                        }
                        Err(e) => crate::debug_error!("MUX", "resize-pane failed: {e}"),
                    }
                });
                continue;
            }
            if self.write_to_gateway(&cmd) {
                crate::debug_info!(
                    "TMUX",
                    "Synced pane %{} {} resize to {}",
                    tmux_pane_id,
                    if is_horizontal_divider {
                        "height"
                    } else {
                        "width"
                    },
                    if is_horizontal_divider { rows } else { cols }
                );
            }
        }
    }

    /// Re-assert zoom on `id` after an accepted resize: the daemon clears a
    /// zoom on every accepted non-Z layout mutation (ARC-090 remedy), so
    /// the resizes left it unzoomed and the mirror follows the unflagged
    /// broadcast. `-Z` toggles: an accepted resize guarantees the daemon
    /// already unzoomed, so re-asserting it re-zooms instead of unzooming.
    /// QA-015: queued on the send worker from the resize's completion.
    #[cfg(feature = "mux")]
    fn queue_zoom_reassert(&mut self, id: crate::tmux::TmuxPaneId) {
        self.queue_deferred_mux_command(format!("resize-pane -Z -t %{id}"), move |_, result| {
            match result {
                Ok(lines) if lines.iter().all(|l| l.trim().is_empty()) => {
                    crate::debug_info!("MUX", "re-asserted zoom on %{id} after resize");
                }
                Ok(lines) => {
                    crate::debug_error!(
                        "MUX",
                        "zoom re-assert on %{id} rejected: {}",
                        lines.join("\n")
                    );
                }
                Err(e) => {
                    crate::debug_error!("MUX", "zoom re-assert on %{id} failed: {e}");
                }
            }
        });
    }

    /// Pixels per cell of the active tab's mirror, from its first pane's
    /// bounds and terminal grid.
    fn mirror_cell_metrics(&self) -> Option<(f32, f32)> {
        let pane = *self
            .tab_manager
            .active_tab()?
            .pane_manager()?
            .all_panes()
            .first()?;
        let (cols, rows) = pane.terminal.try_read().ok()?.dimensions();
        (cols > 0 && rows > 0 && pane.bounds.width > 0.0).then(|| {
            (
                pane.bounds.width / cols as f32,
                pane.bounds.height / rows as f32,
            )
        })
    }

    // =========================================================================
    // Gateway Tab Visibility
    // =========================================================================

    /// Hide the gateway tab from the tab bar once tmux windows are active.
    ///
    /// Called after the first tmux window tab is created so the control-mode
    /// connection tab no longer clutters the tab bar. The tab still exists and
    /// all PTY I/O continues to flow through it; it is simply excluded from the
    /// visible tab list. The tab is restored when the session ends.
    ///
    /// No-op when `config.tmux_hide_gateway_tab` is false.
    pub(crate) fn hide_gateway_tab(&mut self) {
        if !self.config.load().tmux.tmux_hide_gateway_tab {
            return;
        }
        if let Some(gateway_tab_id) = self.tmux_state.tmux_gateway_tab_id
            && let Some(tab) = self.tab_manager.get_tab_mut(gateway_tab_id)
            && !tab.is_hidden
        {
            tab.is_hidden = true;
            crate::debug_info!(
                "TMUX",
                "Gateway tab {} hidden (tmux windows active)",
                gateway_tab_id
            );
        }
    }

    /// Restore the gateway tab to the tab bar when no tmux windows are active.
    pub(crate) fn show_gateway_tab(&mut self) {
        if let Some(gateway_tab_id) = self.tmux_state.tmux_gateway_tab_id
            && let Some(tab) = self.tab_manager.get_tab_mut(gateway_tab_id)
            && tab.is_hidden
        {
            tab.is_hidden = false;
            crate::debug_info!("TMUX", "Gateway tab {} restored to tab bar", gateway_tab_id);
        }
    }
}
