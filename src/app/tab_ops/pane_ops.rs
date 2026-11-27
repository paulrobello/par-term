//! Split pane operations: split, navigate, resize, close panes.

use std::sync::Arc;

use super::super::window_state::WindowState;
#[cfg(feature = "mux")]
use crate::app::tmux_handler::tmux_state::{MuxCloseCheckPending, MuxCloseCheckTarget};

impl WindowState {
    /// Shared implementation for trigger- and keyboard-initiated pane splits.
    ///
    /// Handles renderer bounds query, tmux delegation, and the split call.
    /// Returns the new pane ID on success, None on failure.
    ///
    /// `initial_command` — when `Some((cmd, args))` the new pane launches that
    /// process directly instead of the login shell. The pane closes when the
    /// process exits.
    pub(crate) fn split_pane_direction(
        &mut self,
        direction: crate::pane::SplitDirection,
        focus_new: bool,
        initial_command: Option<(String, Vec<String>)>,
        split_percent: u8,
    ) -> Option<crate::pane::PaneId> {
        self.split_pane_placed(direction, false, focus_new, initial_command, split_percent)
    }

    /// Split the focused pane running `profile` (UX.md PR1 "Split with
    /// Profile"): the profile's program (env included), its working
    /// directory, focused, rebalanced like a keyboard split. Local panes
    /// only — the caller gates par-mux and tmux tabs
    /// (`split_with_profile`).
    pub(crate) fn split_pane_direction_with_profile(
        &mut self,
        direction: crate::pane::SplitDirection,
        profile: &crate::profile::Profile,
    ) -> Option<crate::pane::PaneId> {
        let config = self.config.load_full();
        let new_pane = self.split_pane_with(
            direction,
            false,
            crate::tab::SplitRequest {
                focus_new: true,
                dpi_scale: 1.0,
                initial_command: None,
                split_percent: 50,
                launch: Some(crate::tab::profile_split_launch(profile, &config)),
                cwd: profile.working_directory.clone(),
            },
        )?;
        let balance = config.panes.split_balance;
        let rebalanced = self
            .tab_manager
            .active_tab_mut()
            .and_then(|t| t.pane_manager_mut())
            .is_some_and(|pm| pm.balance_after_split(new_pane, balance));
        if rebalanced {
            self.after_pane_layout_change();
        }
        Some(new_pane)
    }

    /// [`Self::split_pane_direction`] with the new pane placed before (left
    /// of / above) the focused one when `before` is set (UX.md A5).
    pub(crate) fn split_pane_placed(
        &mut self,
        direction: crate::pane::SplitDirection,
        before: bool,
        focus_new: bool,
        initial_command: Option<(String, Vec<String>)>,
        split_percent: u8,
    ) -> Option<crate::pane::PaneId> {
        self.split_pane_with(
            direction,
            before,
            crate::tab::SplitRequest {
                focus_new,
                dpi_scale: 1.0,
                initial_command,
                split_percent,
                launch: None,
                cwd: None,
            },
        )
    }

    /// The split every entry point funnels into. `request.dpi_scale` is
    /// replaced with the renderer's; a profile split (UX.md PR1) carries
    /// its `launch` and `cwd` here.
    pub(crate) fn split_pane_with(
        &mut self,
        direction: crate::pane::SplitDirection,
        before: bool,
        mut request: crate::tab::SplitRequest,
    ) -> Option<crate::pane::PaneId> {
        let (max_panes, min_cells) = {
            let config = self.config.load();
            (config.panes.max_panes, config.panes.pane_min_size)
        };
        // Calculate status bar height for proper content area
        let is_tmux_connected = self.is_tmux_connected();
        let status_bar_height = crate::tmux_status_bar_ui::TmuxStatusBarUI::height(
            &self.config.load(),
            is_tmux_connected,
        );
        let custom_status_bar_height = self
            .status_bar_ui
            .height(&self.config.load(), self.is_fullscreen);

        // Get bounds info from renderer for proper pane sizing
        let bounds_info = self.renderer.as_ref().map(|r| {
            let size = r.size();
            let padding = r.window_padding();
            let content_offset_y = r.content_offset_y();
            let cell_width = r.cell_width();
            let cell_height = r.cell_height();
            let scale = r.scale_factor();
            (
                size,
                padding,
                content_offset_y,
                cell_width,
                cell_height,
                scale,
            )
        });
        let scrollbar_inset = self
            .renderer
            .as_ref()
            .map(|r| r.scrollbar_width())
            .unwrap_or(0.0);
        // After the split the tab has dividers: the render pass pads every
        // pane by half a divider plus pane_padding (gpu_submit).
        let split_pane_padding = {
            let config = self.config.load();
            config.panes.pane_divider_width.unwrap_or(2.0) / 2.0 + config.panes.pane_padding
        };

        let dpi_scale = bounds_info.map(|b| b.5).unwrap_or(1.0);

        let tab = self.tab_manager.active_tab_mut()?;

        // Set pane bounds before split if we have renderer info
        if let Some((size, padding, content_offset_y, cell_width, cell_height, scale)) = bounds_info
        {
            // After split there will be multiple panes, so use 0 padding if configured
            let effective_padding = if self.config.load().window.hide_window_padding_on_split {
                0.0
            } else {
                padding
            };
            // Scale status_bar_height from logical to physical pixels
            let physical_status_bar_height = (status_bar_height + custom_status_bar_height) * scale;
            let content_width = size.width as f32 - effective_padding * 2.0;
            let content_height = size.height as f32
                - content_offset_y
                - effective_padding
                - physical_status_bar_height;
            let bounds = crate::pane::PaneBounds::new(
                effective_padding,
                content_offset_y,
                content_width,
                content_height,
            );
            tab.set_pane_bounds(bounds, cell_width, cell_height);
            if let Some(pm) = tab.pane_manager_mut() {
                pm.set_min_pane_size(
                    min_cells,
                    (cell_width, cell_height),
                    crate::app::render_pipeline::pane_cell_overhead(
                        &self.config.load(),
                        split_pane_padding,
                        scrollbar_inset,
                        scale,
                    ),
                );
            }
        }
        let at_max = max_panes > 0 && tab.pane_count() >= max_panes;

        request.dpi_scale = dpi_scale;
        let result = tab.split_placed(
            direction,
            before,
            &self.config.load(),
            Arc::clone(&self.runtime),
            request,
        );

        match result {
            Ok(Some(pane_id)) => {
                log::info!("Split pane {:?}, new pane {}", direction, pane_id);
                // Clear renderer cells to remove stale single-pane data
                if let Some(renderer) = &mut self.renderer {
                    renderer.clear_all_cells();
                }
                // Invalidate tab cache — must re-borrow since we moved tab above
                if let Some(tab) = self.tab_manager.active_tab_mut() {
                    tab.active_cache_mut().cells = None;
                }
                // Start refresh tasks for all panes so secondary panes trigger redraws
                if let Some(window) = &self.window
                    && let Some(tab) = self.tab_manager.active_tab_mut()
                {
                    tab.start_pane_refresh_tasks(
                        Arc::clone(&self.runtime),
                        Arc::clone(window),
                        self.config.load().rendering.max_fps,
                        self.config.load().power.inactive_tab_fps,
                    );
                }
                self.focus_state.needs_redraw = true;
                self.request_redraw();
                Some(pane_id)
            }
            Ok(None) => {
                // PN10 / PN4: say why nothing happened.
                let reason = if at_max {
                    format!("Pane limit ({max_panes}) reached — change it in Settings › Panes")
                } else {
                    format!("Split refused: a pane would be smaller than {min_cells} cells")
                };
                log::info!("{direction:?} split refused: {reason}");
                self.show_toast(reason);
                None
            }
            Err(e) => {
                log::error!("Failed to split pane {:?}: {}", direction, e);
                None
            }
        }
    }

    /// Split the current pane horizontally (panes stacked top/bottom)
    pub fn split_pane_horizontal(&mut self) {
        // par-mux transport: split daemon-side — the daemon pane is the
        // real one; a native split here would create a local pane whose
        // input the mux router then starves.
        #[cfg(feature = "mux")]
        if self.split_pane_via_mux(false) {
            return;
        }
        // In tmux mode, send split command to tmux instead
        if self.is_tmux_connected() && self.split_pane_via_tmux(false) {
            crate::debug_info!("TMUX", "Sent horizontal split command to tmux");
            return;
        }
        // Fall through to local split if tmux command failed or not connected
        self.user_split(crate::pane::SplitDirection::Horizontal, false);
    }

    /// Split the current pane vertically (panes side by side)
    pub fn split_pane_vertical(&mut self) {
        // par-mux transport: split daemon-side — the daemon pane is the
        // real one; a native split here would create a local pane whose
        // input the mux router then starves.
        #[cfg(feature = "mux")]
        if self.split_pane_via_mux(true) {
            return;
        }
        // In tmux mode, send split command to tmux instead
        if self.is_tmux_connected() && self.split_pane_via_tmux(true) {
            crate::debug_info!("TMUX", "Sent vertical split command to tmux");
            return;
        }
        // Fall through to local split if tmux command failed or not connected
        self.user_split(crate::pane::SplitDirection::Vertical, false);
    }

    /// A keyboard or menu split of a local tab: the new pane is focused and
    /// the tab is rebalanced per `split_balance` (PN7). Trigger and snippet
    /// splits pass their own percent through `split_pane_direction` and are
    /// never rebalanced.
    pub(crate) fn user_split(&mut self, direction: crate::pane::SplitDirection, before: bool) {
        let Some(new_pane) = self.split_pane_placed(direction, before, true, None, 50) else {
            return;
        };
        let balance = self.config.load().panes.split_balance;
        let rebalanced = self
            .tab_manager
            .active_tab_mut()
            .and_then(|t| t.pane_manager_mut())
            .is_some_and(|pm| pm.balance_after_split(new_pane, balance));
        if rebalanced {
            self.after_pane_layout_change();
        }
    }

    /// Close the focused pane in the current tab
    ///
    /// If this is the last pane, the tab is closed.
    /// Returns true if the window should close (last tab was closed).
    pub fn close_focused_pane(&mut self) -> bool {
        // par-mux transport: close daemon-side — the daemon pane is the
        // real one; a native close here would delete the local pane and
        // dangle the tmux→native mapping while the daemon pane lives on.
        #[cfg(feature = "mux")]
        {
            // A mux tab's LAST pane must not be kill-pane'd: the daemon's
            // kill-pane on a window's only pane CLOSES the window (and an
            // emptied session) — destroying the session without warning
            // while the tab sat dead. Close the TAB instead, the Cmd+W
            // shape: the daemon window keeps running (recorded decision,
            // card 01a0d9b5568175c084eb7f9d70c0ec4f — the alternative,
            // confirming before a kill, is the heavier UX for the same
            // safety).
            if self.tmux_state.transport.is_some()
                && self.focused_mux_pane_from_native().is_some()
                && !self
                    .tab_manager
                    .active_tab()
                    .is_some_and(|tab| tab.has_multiple_panes())
            {
                crate::debug_info!(
                    "MUX",
                    "close of a mux tab's last pane — hiding the tab (D7)"
                );
                return self.hide_active_mux_tab();
            }
            if self.confirm_mux_pane_close() {
                return false; // the dialog decides
            }
            if self.close_pane_via_mux() {
                // Consumed: the daemon's %layout-change drives the local
                // removal, so the window-close answer is "not yet".
                return false;
            }
        }
        if self.is_tmux_connected() {
            // Display tabs show tmux window content but are not the gateway.  Closing
            // a pane via par-term's UI on a display tab should close the display tab
            // itself — not kill the underlying tmux pane.  Killing tmux panes is tmux's
            // responsibility (prefix+x, etc.).
            let active_tab_id = self.tab_manager.active_tab_id();
            let is_tmux_display_tab = active_tab_id
                .map(|id| {
                    self.tmux_state.tmux_gateway_tab_id.is_some()
                        && self.tmux_state.tmux_gateway_tab_id != Some(id)
                })
                .unwrap_or(false);

            if is_tmux_display_tab {
                crate::debug_info!(
                    "TMUX",
                    "close_focused_pane on display tab — closing display tab instead of kill-pane"
                );
                return self.close_current_tab_immediately();
            }

            // Gateway tab (or connected but display tab check failed): send kill-pane.
            if self.close_pane_via_tmux() {
                crate::debug_info!("TMUX", "Sent kill-pane command to tmux");
                // Don't close the local pane - wait for tmux layout change
                return false;
            }
        }
        // Fall through to local close if tmux command failed or not connected

        // Check if we need to show confirmation for running jobs
        if self.config.load().shell.confirm_close_running_jobs
            && let Some(command_name) = self.check_current_pane_running_job()
            && let Some(tab) = self.tab_manager.active_tab()
            && let Some(pane_id) = tab.focused_pane_id()
        {
            let tab_id = tab.id;
            let tab_title = if tab.title.is_empty() {
                "Terminal".to_string()
            } else {
                tab.title.clone()
            };
            self.overlay_ui.close_confirmation_ui.show_for_pane(
                tab_id,
                pane_id,
                &tab_title,
                &command_name,
            );
            self.focus_state.needs_redraw = true;
            self.request_redraw();
            return false; // Don't close yet, waiting for confirmation
        }

        self.close_focused_pane_immediately()
    }

    /// The right-clicked pane's pane-info presence tail, for the pane
    /// context menu's viewer-count row. The right-click focuses the pane
    /// under the pointer before the menu opens, so the focused pane IS the
    /// menu's pane; the mapping to the daemon pane is the same one input
    /// routing uses. The query is queued (QA-015): the menu opens without
    /// the row, and the drain fills it when the reply lands — the event
    /// loop never waits on the daemon for it. A reply whose menu has
    /// meanwhile closed (or moved to another pane) is dropped. `cpu_ms`,
    /// parsed but not surfaced in the menu, lands in the debug log here
    /// (the metric's debug surface).
    #[cfg(feature = "mux")]
    pub(crate) fn mux_menu_pane_presence(&mut self, pane_id: crate::pane::PaneId) {
        let tab = match self.tab_manager.active_tab() {
            Some(tab) => tab,
            None => return,
        };
        let pane = match tab.pane_manager().and_then(|pm| pm.focused_pane()) {
            Some(pane) => pane,
            None => return,
        };
        if pane.id != pane_id {
            return;
        }
        let Some(mux_pane) = self.tmux_state.tmux_pane_in_tab(tab.id, pane.id) else {
            return;
        };
        if self.tmux_state.transport.is_none() {
            return;
        }
        self.queue_deferred_mux_command(format!("pane-info -t %{mux_pane}"), move |ws, result| {
            let Ok(reply) = result else {
                return;
            };
            let Some(presence) = par_term_mux::pane_presence(reply, mux_pane) else {
                return;
            };
            if let Some(cpu_ms) = presence.cpu_ms {
                crate::debug_info!("MUX", "pane-info %{mux_pane}: cpu_ms={cpu_ms}ms");
            }
            if ws.overlay_ui.pane_context_menu.open_pane() == Some(pane_id) {
                ws.overlay_ui
                    .pane_context_menu
                    .set_mux_viewers(presence.viewer_count);
            }
        });
    }

    /// Show the running-job close confirmation for the focused attached
    /// pane. Returns true when the close is parked on a deferred check
    /// (QA-015) or a dialog is up; false when the close may proceed. A
    /// check the daemon could not answer fails closed: the dialog opens
    /// saying so, from the reply's completion.
    #[cfg(feature = "mux")]
    fn confirm_mux_pane_close(&mut self) -> bool {
        if !self.config.load().shell.confirm_close_running_jobs {
            return false;
        }
        let Some(pane) = self.focused_mux_pane_from_native() else {
            return false;
        };
        let Some(tab) = self.tab_manager.active_tab() else {
            return false;
        };
        let Some(pane_id) = tab.focused_pane_id() else {
            return false;
        };
        let tab_id = tab.id;
        let tab_title = if tab.title.is_empty() {
            "Terminal".to_string()
        } else {
            tab.title.clone()
        };
        mux_close_check_begin(
            self,
            MuxCloseCheckTarget::Pane {
                tab_id,
                pane_id,
                tab_title,
            },
            vec![pane],
        );
        true
    }

    /// Close the focused pane after the running-job dialog was confirmed.
    ///
    /// An attached pane must die daemon-side (`kill-pane`), the same route
    /// as an unconfirmed close: the immediate local close would delete the
    /// mirror pane while the daemon process lives on. A mux tab that has
    /// meanwhile shrunk to its last pane takes the last-pane route (hide
    /// the tab, keep the daemon window). Local panes close as before.
    pub(crate) fn close_focused_pane_confirmed(&mut self) -> bool {
        #[cfg(feature = "mux")]
        if self.tmux_state.transport.is_some() && self.focused_mux_pane_from_native().is_some() {
            if self
                .tab_manager
                .active_tab()
                .is_some_and(|tab| tab.has_multiple_panes())
            {
                if self.close_pane_via_mux() {
                    return false;
                }
            } else {
                return self.hide_active_mux_tab();
            }
        }
        self.close_focused_pane_immediately()
    }

    /// Close the focused pane immediately without confirmation
    /// Returns true if the window should close (last tab was closed).
    pub(crate) fn close_focused_pane_immediately(&mut self) -> bool {
        if let Some(tab) = self.tab_manager.active_tab_mut()
            && tab.has_multiple_panes()
        {
            let is_last_pane = tab.close_focused_pane();
            if is_last_pane {
                // Last pane closed, close the tab
                return self.close_current_tab_immediately();
            }
            self.focus_state.needs_redraw = true;
            self.request_redraw();
            return false;
        }
        // Single pane or no tab, close the tab
        self.close_current_tab_immediately()
    }

    /// Check if the current pane's terminal has a running job that should trigger confirmation
    ///
    /// Returns Some(command_name) if confirmation should be shown, None otherwise.
    pub(super) fn check_current_pane_running_job(&self) -> Option<String> {
        let tab = self.tab_manager.active_tab()?;

        // If the tab has split panes, check the focused pane
        if tab.has_multiple_panes() {
            let pane_manager = tab.pane_manager()?;
            let focused_id = pane_manager.focused_pane_id()?;
            let pane = pane_manager.get_pane(focused_id)?;
            // blocking_read: user-initiated close — must not silently skip confirmation.
            // should_confirm_close() only needs &self; read lock is correct.
            return pane.blocking_with_terminal(|term| {
                log::info!(
                    "[CLOSE_CONFIRM] check_current_pane_running_job (split pane): marker={:?} command={:?}",
                    term.shell_integration_marker(),
                    term.shell_integration_command()
                );
                term.should_confirm_close(&self.config.load().shell.jobs_to_ignore)
            });
        }

        // Single pane - use the tab's terminal.
        // blocking_read: user-initiated close — must not silently skip confirmation.
        let term = tab.terminal.blocking_read();
        log::info!(
            "[CLOSE_CONFIRM] check_current_pane_running_job (single pane): marker={:?} command={:?} is_running={}",
            term.shell_integration_marker(),
            term.shell_integration_command(),
            term.is_command_running()
        );
        term.should_confirm_close(&self.config.load().shell.jobs_to_ignore)
    }

    /// Check if the current tab has multiple panes
    pub fn has_multiple_panes(&self) -> bool {
        self.tab_manager
            .active_tab()
            .is_some_and(|tab| tab.has_multiple_panes())
    }

    /// Navigate to an adjacent pane in the given direction
    pub fn navigate_pane(&mut self, direction: crate::pane::NavigationDirection) {
        if let Some(tab) = self.tab_manager.active_tab_mut()
            && tab.has_multiple_panes()
        {
            tab.navigate_pane(direction);
            self.after_user_pane_focus();
        }
    }

    /// Swap the focused pane with its neighbor in the given direction.
    /// In mux mode the swap is daemon-side (`swap_pane_via_mux`) — the
    /// daemon owns the layout — so the local mirror only re-lays-out from
    /// the reply's %layout-change broadcast. Local tabs swap the pane
    /// tree directly.
    pub fn swap_pane(&mut self, direction: crate::pane::NavigationDirection) {
        #[cfg(feature = "mux")]
        if self.swap_pane_via_mux(direction) {
            self.focus_state.needs_redraw = true;
            self.request_redraw();
            return;
        }
        if let Some(tab) = self.tab_manager.active_tab_mut()
            && tab.has_multiple_panes()
        {
            tab.swap_pane(direction);
            self.focus_state.needs_redraw = true;
            self.request_redraw();
        }
    }
}

/// Park a deferred running-job close check (QA-015): queue the first
/// pane's `pane-info` on the send worker; the drain chains the rest and
/// lands the verdict — a dialog naming the job, the fail-closed unverified
/// dialog when the daemon could not be asked, or the confirmed close when
/// the daemon reports nothing. The event loop never waits on the daemon
/// for any of it.
#[cfg(feature = "mux")]
pub(super) fn mux_close_check_begin(
    ws: &mut WindowState,
    target: MuxCloseCheckTarget,
    panes: Vec<u64>,
) {
    if ws.tmux_state.mux_close_check.is_some() {
        // A check is already parked (a close raced its own re-entry, or
        // pane- and tab-close queued within a frame): its verdict will
        // land; do not queue a second chain behind it.
        return;
    }
    ws.tmux_state.mux_close_check = Some(MuxCloseCheckPending {
        target,
        remaining: panes.into_iter().collect(),
        found: None,
    });
    mux_close_check_next(ws);
}

/// Ask the next parked pane (QA-015). Exhausted without a job, the check
/// finishes: the close proceeds, confirmation answered by absence.
#[cfg(feature = "mux")]
fn mux_close_check_next(ws: &mut WindowState) {
    let Some(pane) = ws
        .tmux_state
        .mux_close_check
        .as_mut()
        .and_then(|pending| pending.remaining.pop_front())
    else {
        let Some(pending) = ws.tmux_state.mux_close_check.take() else {
            return;
        };
        let verdict = match pending.found {
            Some(job) => MuxCloseCheckVerdict::Dialog(Some(job)),
            None => MuxCloseCheckVerdict::Proceed,
        };
        mux_close_check_finish(ws, pending.target, verdict);
        return;
    };
    ws.queue_deferred_mux_command(format!("pane-info -t %{pane}"), move |ws, result| {
        mux_close_check_pane_reply(ws, pane, result)
    });
}

/// One pane's `pane-info` reply landed (QA-015): a daemon-side foreground
/// job holds the close (the dialog names it); a reply without evidence of
/// a job (an `%error` from a daemon without `pane-info`, a reply without
/// the `cmd=` token) asks the next pane; a daemon that could not be asked
/// fails the check closed (the unverified dialog).
#[cfg(feature = "mux")]
fn mux_close_check_pane_reply(
    ws: &mut WindowState,
    pane: u64,
    result: &std::io::Result<Vec<String>>,
) {
    let Ok(reply) = result else {
        log::warn!("par-mux pane-info failed, confirming close unverified");
        if let Some(pending) = ws.tmux_state.mux_close_check.take() {
            mux_close_check_finish(ws, pending.target, MuxCloseCheckVerdict::Dialog(None));
        }
        return;
    };
    let job = par_term_mux::pane_foreground_command(reply, pane)
        .and_then(|name| mux_foreground_job(&name, &ws.config.load().shell.jobs_to_ignore));
    match job {
        Some(job) => {
            if let Some(pending) = ws.tmux_state.mux_close_check.take() {
                mux_close_check_finish(ws, pending.target, MuxCloseCheckVerdict::Dialog(Some(job)));
            }
        }
        None => mux_close_check_next(ws),
    }
}

/// The verdict a finished check lands on its target (QA-015).
#[cfg(feature = "mux")]
enum MuxCloseCheckVerdict {
    /// Hold the close for confirmation; `None` is the fail-closed
    /// unverified dialog.
    Dialog(Option<String>),
    /// The daemon reported nothing: the close proceeds.
    Proceed,
}

/// Land a finished check's verdict on its target (QA-015): the dialog the
/// confirmation flow showed inline, or the confirmed close the sync flow
/// proceeded to when the daemon reported nothing.
#[cfg(feature = "mux")]
fn mux_close_check_finish(
    ws: &mut WindowState,
    target: MuxCloseCheckTarget,
    verdict: MuxCloseCheckVerdict,
) {
    match target {
        MuxCloseCheckTarget::Pane {
            tab_id,
            pane_id,
            tab_title,
        } => match verdict {
            MuxCloseCheckVerdict::Dialog(Some(job)) => {
                ws.overlay_ui
                    .close_confirmation_ui
                    .show_for_pane(tab_id, pane_id, &tab_title, &job);
                ws.focus_state.needs_redraw = true;
                ws.request_redraw();
            }
            MuxCloseCheckVerdict::Dialog(None) => {
                ws.overlay_ui
                    .close_confirmation_ui
                    .show_for_pane_unverified(tab_id, pane_id, &tab_title);
                ws.focus_state.needs_redraw = true;
                ws.request_redraw();
            }
            MuxCloseCheckVerdict::Proceed => {
                ws.close_focused_pane_confirmed();
            }
        },
        MuxCloseCheckTarget::Tab => match verdict {
            MuxCloseCheckVerdict::Dialog(Some(job)) => {
                ws.show_tab_close_confirmation(Some(&job));
            }
            MuxCloseCheckVerdict::Dialog(None) => {
                ws.show_tab_close_confirmation(None);
            }
            MuxCloseCheckVerdict::Proceed => {
                ws.close_current_tab_confirmed();
            }
        },
    }
}

/// The job name to confirm a close for, given the daemon's foreground
/// command basename: an idle pane reports its shell (a login shell's argv0
/// carries a leading `-`), and anything on `jobs_to_ignore` is not a job.
#[cfg(feature = "mux")]
fn mux_foreground_job(name: &str, jobs_to_ignore: &[String]) -> Option<String> {
    let name = name.trim_start_matches('-');
    if name.is_empty() {
        return None;
    }
    let lower = name.to_lowercase();
    if jobs_to_ignore
        .iter()
        .any(|ignored| ignored.to_lowercase() == lower)
    {
        return None;
    }
    Some(name.to_string())
}

#[cfg(all(test, feature = "mux"))]
mod tests {
    use super::mux_foreground_job;

    fn ignore() -> Vec<String> {
        par_term_config::defaults::jobs_to_ignore()
    }

    #[test]
    fn an_idle_shell_is_not_a_job() {
        assert_eq!(mux_foreground_job("-zsh", &ignore()), None);
        assert_eq!(mux_foreground_job("bash", &ignore()), None);
        assert_eq!(mux_foreground_job("Fish", &ignore()), None);
    }

    #[test]
    fn a_foreground_program_is_a_job_unless_ignored() {
        assert_eq!(mux_foreground_job("vim", &ignore()).as_deref(), Some("vim"));
        // sleep is on the default ignore list, exactly as for local tabs.
        assert_eq!(mux_foreground_job("sleep", &ignore()), None);
        assert_eq!(
            mux_foreground_job("sleep", &["cat".to_string()]).as_deref(),
            Some("sleep")
        );
    }
}
