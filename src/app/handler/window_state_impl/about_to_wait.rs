//! Per-frame update logic for WindowState (`about_to_wait`).
//!
//! `about_to_wait` runs once per event-loop iteration as a fixed sequence of
//! phase functions:
//!
//! 1. [`drain_queues`] — consume everything that arrived since the last
//!    iteration. Its call order is the queue-priority contract; see there.
//! 2. [`frame_budget`] — the render cadence, computed once.
//! 3. Render-delay batching — [`flicker_delay`], [`throughput_delay`].
//! 4. Timers — cursor blink, the snap-to-grid request, overlay/toast/leader
//!    timers, the animated background shader, anti-idle.
//! 5. [`poll_tasks::run_poll_tasks`] — the declarative poll-task table
//!    (gate, redraw policy, wake request). A new poller is a new row there.
//! 6. [`self_heal_redraw`] — re-arm a frame stranded by the FPS gate. Runs
//!    after every phase above because it reads their `needs_redraw`.
//! 7. [`trigger_and_report`] — issue the redraw and build the
//!    [`WakeRequest`]. Last, because it reads the final redraw state.
//!
//! Nothing here touches `ControlFlow`: each window reports a
//! [`WakeRequest`] and `WindowManager::about_to_wait` reduces them (see
//! `crate::app::handler::wake`).

#[cfg(test)]
mod output_gen_tests;
mod poll_tasks;
#[cfg(test)]
mod poll_tasks_tests;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::app::handler::wake::WakeRequest;
use crate::app::window_state::WindowState;
use crate::app::window_state::snap_to_grid::{self, SnapStep};

use poll_tasks::{DrainOutcome, FrameBudget, TaskEffects, WakeSchedule};

use crate::app::window_state::idle_state::{OutputSource, QuiesceChange};

/// macOS only: shortest deadline an idle focused window arms per iteration.
/// `WaitUntil` does not stop the loop from spinning there (see
/// `crate::app::handler::wake`), so idle iterations re-arm this deadline to
/// bound the spin. Armed as a `WaitUntil` deadline, not a main-thread sleep
/// (ARC-002): an input event or a cross-thread redraw request interrupts it.
#[cfg(target_os = "macos")]
const FOCUSED_IDLE_WAKE_CAP_MS: u64 = 50;

/// macOS only: the same cap for an unfocused window.
#[cfg(target_os = "macos")]
pub(super) const UNFOCUSED_IDLE_WAKE_CAP_MS: u64 = 100;

impl WindowState {
    /// Process per-window updates in about_to_wait.
    ///
    /// Returns what this window wants from the event loop, or `None` when it is
    /// shutting down and wants nothing. Nothing here touches `ControlFlow`:
    /// there is one event loop and many windows, so the requests are reduced to
    /// a single decision by `WindowManager::about_to_wait`. Setting it here made
    /// the last window iterated decide the cadence for every window.
    #[must_use]
    pub(crate) fn about_to_wait(&mut self) -> Option<WakeRequest> {
        if self.is_shutting_down {
            return None;
        }
        trace_loop_gap(self);

        let now = Instant::now();
        let quiesce_change = self.focus_state.idle.update(now);
        if quiesce_change == QuiesceChange::Entered {
            // Baseline every pane's output generation at entry so PTY or mux
            // output arriving while quiesced, in any pane, exits the state
            // (the refresh task's redraw alone cannot — see
            // `handle_window_event`).
            let gens = collect_output_gens(self);
            self.focus_state.idle.set_output_baseline(gens);
        }
        let mut quiesced = self.focus_state.idle.is_quiesced();
        // Whether terminal output advanced since the last look. It is
        // activity for the idle timeout, and it asks for `Poll`.
        let mut output_edge = false;
        if quiesced {
            let gens = collect_output_gens(self);
            if self.focus_state.idle.output_surpassed(&gens) {
                self.focus_state.idle.note_activity(now, "pty output");
                quiesced = false;
                // The redraw the refresh task raised for this output arrived
                // while the window was still quiesced and drew nothing, so
                // the frame has to be asked for again. This iteration polls
                // as well: a timed wait starves the delivery.
                self.focus_state.needs_redraw = true;
                output_edge = true;
            }
        }

        let drain = drain_queues(self);

        let mut schedule = WakeSchedule::new(now);
        let budget = frame_budget(self, now);

        let delay_for_flicker = flicker_delay(self, budget, &mut schedule);
        let delay_for_throughput = throughput_delay(self, &mut schedule);
        let should_delay_render = delay_for_throughput || delay_for_flicker;

        // O1 quiesce: with no input and no output for 60s every self-driven
        // wake source stops — no blink, timer, shader, poll-task, or
        // anti-idle wake, and no redraw request. The loop then blocks in
        // `ControlFlow::Wait` (see `trigger_and_report`) until the next
        // external event, which exits quiesce and renders. Nothing here
        // re-arms a wake, so a quiesced window cannot wake itself.
        let effects = if quiesced {
            poll_tasks::TaskEffects::default()
        } else {
            tick_cursor_blink(self, budget, &mut schedule);
            tick_snap_to_grid(self, &mut schedule);
            tick_overlay_timers(self, budget, &mut schedule);
            // PTY output flowing since the last iteration asks for `Poll`:
            // on macOS a `WaitUntil` deadline starves cross-thread
            // `RedrawRequested` delivery (the same contract as the
            // file-transfer progress row), so streaming output would render
            // at timer cadence instead of frame cadence. Poll only while the
            // output edge keeps arriving; a quiet terminal drops back to the
            // deadline caps. `Poll` is a busy loop, so it must not be held
            // past the edge: it costs most of a core under a dense stream
            // for no extra frame.
            let gens = collect_output_gens(self);
            output_edge |= self.focus_state.idle.output_surpassed(&gens);
            self.focus_state.idle.set_output_baseline(gens);
            if output_edge {
                self.focus_state.idle.note_output(now);
            }
            tick_background_shader(self, budget, &mut schedule);
            let mut effects = poll_tasks::run_poll_tasks(self, &drain, budget, &mut schedule);
            effects.needs_poll |= output_edge;
            if let Some(next_anti_idle) = self.handle_anti_idle(now) {
                schedule.wake_by(next_anti_idle);
            }
            self_heal_redraw(self, budget, &mut schedule);
            effects
        };

        Some(trigger_and_report(
            self,
            budget,
            should_delay_render,
            effects,
            schedule,
        ))
    }
}

/// Log an inter-frame gap over 100 ms (event-loop stall detection) and the
/// periodic `try_lock` telemetry summary (two atomic loads when quiet).
fn trace_loop_gap(ws: &mut WindowState) {
    let t0 = Instant::now();
    if let Some(prev) = ws.debug.last_about_to_wait {
        let gap_ms = prev.elapsed().as_millis();
        if gap_ms > 100 {
            crate::debug_info!(
                "EVENT_LOOP",
                "about_to_wait gap: {}ms since last call",
                gap_ms
            );
        }
    }
    ws.debug.last_about_to_wait = Some(t0);
    crate::debug::maybe_log_try_lock_telemetry();
}

/// Phase 1: drain every inbound queue, in priority order.
///
/// The order is a contract, not a convenience:
///
/// - The ACP agent queue drains **first** and unconditionally (never gated
///   on a frame being drawn): two of its three inbound variants are
///   synchronous RPCs the agent subprocess is blocked on, and every
///   `needs_redraw = true` in its handler sits after the drain, so a
///   render-path drain could never start itself.
/// - A finished integrations install is applied here for the same reason.
/// - Orphaned pending actions are pruned and approved targeted actions run
///   **before** `check_trigger_actions`, which resolves against the active
///   tab and gives up early when that tab's terminal lock is contended —
///   neither condition applies to a targeted action.
/// - tmux/par-mux notifications are applied **before** the window-title and
///   badge sync, so those read this iteration's shell-integration state.
fn drain_queues(ws: &mut WindowState) -> DrainOutcome {
    ws.process_agent_messages_tick();
    let integrations_install_running = ws.poll_integrations_install();

    ws.check_notifications();
    ws.check_notification_clicks();
    ws.check_file_transfers();
    ws.check_bell();
    ws.check_pointer_shape();

    ws.prune_orphaned_pending_actions();
    ws.execute_approved_targeted_actions();
    ws.check_trigger_actions();

    ws.check_clipboard_sync();
    ws.check_activity_idle_notifications();
    ws.check_session_exit_notifications();

    if ws.check_shader_reload() {
        log::debug!("Shader hot reload triggered redraw");
    }

    // Config file changes (e.g. from an ACP agent) and the MCP request files.
    // The config.yaml reload itself is process-wide (`poll_config_watcher` on
    // the WindowManager, ARC-022); these MCP request files stay per-window.
    ws.check_config_update_file();
    ws.check_screenshot_request_file();
    ws.check_shader_diagnostics_request_file();

    // Agent-authored commands: reload when MCP command_create/delete wrote
    // the commands dir, then run what the confirmation dialog approved
    // (drained here — the egui closure cannot run &mut self executors).
    if ws.agent_commands.poll() {
        ws.focus_state.needs_redraw = true;
    }
    crate::agent_commands_store::run_approved_agent_commands(ws);

    // Agent shader changes the first-use dialog approved (SEC-003 residual):
    // drained here like the command approvals, outside the egui borrow.
    ws.run_approved_shader_changes();

    if ws.check_tmux_notifications() {
        ws.focus_state.needs_redraw = true;
    }
    ws.update_window_title_with_shell_integration();
    ws.sync_badge_shell_integration();

    if ws.check_auto_profile_switch() {
        ws.focus_state.needs_redraw = true;
    }

    DrainOutcome {
        integrations_install_running,
    }
}

/// Phase 2: the frame interval (slower when unfocused with
/// `pause_refresh_on_blur`) and whether the FPS throttle allows a frame now.
fn frame_budget(ws: &WindowState, now: Instant) -> FrameBudget {
    let config = ws.config.load();
    let fps = if config.power.pause_refresh_on_blur && !ws.focus_state.is_focused {
        config.power.unfocused_fps
    } else {
        config.rendering.max_fps
    };
    let frame_interval = Duration::from_millis(u64::from(1000 / fps.max(1)));
    // No render yet: allow one immediately.
    let since_last_render = ws
        .focus_state
        .last_render_time
        .map_or(frame_interval, |t| now.duration_since(t));
    FrameBudget {
        frame_interval,
        can_render: since_last_render >= frame_interval,
    }
}

/// Phase 3a — flicker reduction: while the cursor is hidden (bulk output),
/// delay rendering up to `reduce_flicker_delay_ms` to batch updates, unless
/// a modal or the resize overlay is up. Returns whether to delay.
fn flicker_delay(ws: &mut WindowState, budget: FrameBudget, schedule: &mut WakeSchedule) -> bool {
    let now = schedule.now;
    let config = ws.config.load();
    let delay = Duration::from_millis(u64::from(config.rendering.reduce_flicker_delay_ms));
    let should_delay = config.rendering.reduce_flicker && {
        // try_lock: intentional — about_to_wait runs on the sync event loop.
        // On a miss assume the cursor is visible, so rendering is never
        // delayed on a guess (conservative; never a stale frame).
        let lock_visibility = config.cursor.lock_cursor_visibility;
        let cursor_hidden = ws
            .tab_manager
            .active_tab()
            .and_then(|tab| {
                tab.try_with_terminal_mut(|term| !term.is_cursor_visible() && !lock_visibility)
            })
            .unwrap_or(false);

        if cursor_hidden {
            let hidden_since = *ws.focus_state.cursor_hidden_since.get_or_insert(now);
            let delay_expired = now.duration_since(hidden_since) >= delay;
            let any_ui_visible =
                ws.any_modal_ui_visible() || ws.overlay_state.resize_overlay_visible;
            !delay_expired && !any_ui_visible
        } else {
            // Cursor visible again: render what accumulated.
            if ws.focus_state.cursor_hidden_since.take().is_some() {
                ws.focus_state.flicker_pending_render = false;
                ws.focus_state.needs_redraw = true;
            }
            false
        }
    };

    if should_delay {
        ws.focus_state.flicker_pending_render = true;
        if let Some(hidden_since) = ws.focus_state.cursor_hidden_since {
            schedule.wake_by(hidden_since + delay);
        }
    } else if ws.focus_state.flicker_pending_render {
        ws.focus_state.flicker_pending_render = false;
        if budget.can_render {
            ws.focus_state.needs_redraw = true;
        }
    }
    should_delay
}

/// Phase 3b — throughput mode: with `maximize_throughput`, batch renders on
/// a fixed `throughput_render_interval_ms` regardless of cursor state.
/// Returns whether to delay.
fn throughput_delay(ws: &mut WindowState, schedule: &mut WakeSchedule) -> bool {
    let now = schedule.now;
    let config = ws.config.load();
    if !config.rendering.maximize_throughput {
        ws.focus_state.throughput_batch_start = None;
        return false;
    }
    let interval = Duration::from_millis(u64::from(config.rendering.throughput_render_interval_ms));
    let batch_start = *ws.focus_state.throughput_batch_start.get_or_insert(now);
    if now.duration_since(batch_start) >= interval {
        // Interval elapsed: render, and start the next batch.
        ws.focus_state.throughput_batch_start = Some(now);
        return false;
    }
    schedule.wake_by(batch_start + interval);
    true
}

/// Phase 4a — cursor blink: wake exactly at the next toggle. Paused when
/// unfocused with `pause_refresh_on_blur`.
fn tick_cursor_blink(ws: &mut WindowState, budget: FrameBudget, schedule: &mut WakeSchedule) {
    let config = ws.config.load();
    if !config.cursor.cursor_blink
        || !(ws.focus_state.is_focused || !config.power.pause_refresh_on_blur)
    {
        return;
    }
    let now = schedule.now;
    let blink_interval = Duration::from_millis(config.cursor.cursor_blink_interval);
    let next_blink = *ws
        .cursor_anim
        .cursor_blink_timer
        .get_or_insert(now + blink_interval);
    if now >= next_blink {
        if budget.can_render {
            ws.focus_state.needs_redraw = true;
        }
        ws.cursor_anim.cursor_blink_timer = Some(now + blink_interval);
    } else {
        schedule.wake_by(next_blink);
    }
}

/// A hide-at-deadline overlay: past the deadline it reports `true` (the
/// caller hides it and redraws); before it, it draws if throttling allows
/// and wakes at the deadline.
fn tick_hide_deadline(
    ws: &mut WindowState,
    hide_time: Instant,
    budget: FrameBudget,
    schedule: &mut WakeSchedule,
) -> bool {
    if schedule.now >= hide_time {
        ws.focus_state.needs_redraw = true;
        return true;
    }
    if budget.can_render {
        ws.focus_state.needs_redraw = true;
    }
    schedule.wake_by(hide_time);
    false
}

/// The snap a resize armed (`window_state::snap_to_grid`): requested once,
/// after the resize settled and the live drag is over.
fn tick_snap_to_grid(ws: &mut WindowState, schedule: &mut WakeSchedule) {
    let dragging = ws.pending_snap_size.is_some()
        && ws
            .window
            .as_ref()
            .is_some_and(|window| crate::macos_metal::window_in_live_resize(window));
    let step = snap_to_grid::advance(&mut ws.pending_snap_size, schedule.now, dragging);
    match step {
        SnapStep::Idle => {}
        SnapStep::Waiting(due) => schedule.wake_by(due),
        SnapStep::Send(size) => {
            crate::debug_info!(
                "RESIZE",
                "snap: requesting {}x{} — the resize settled",
                size.width,
                size.height
            );
            ws.with_window(|w| {
                let _ = w.request_inner_size(size);
            });
        }
    }
}

/// Phase 4b — overlay timers: the resize overlay, the toast stack (UX.md
/// OV7; errors never expire), the leader which-key (UX.md K4), the pane
/// index overlay, stale pane-hint/resize modes, and session-undo expiry.
fn tick_overlay_timers(ws: &mut WindowState, budget: FrameBudget, schedule: &mut WakeSchedule) {
    let now = schedule.now;

    if ws.overlay_state.resize_overlay_visible
        && let Some(hide_time) = ws.overlay_state.resize_overlay_hide_time
        && tick_hide_deadline(ws, hide_time, budget, schedule)
    {
        ws.overlay_state.resize_overlay_visible = false;
        ws.overlay_state.resize_overlay_hide_time = None;
    }

    let (toasts_changed, next_toast_expiry) = ws.overlay_state.toasts.expire(now);
    if toasts_changed {
        ws.focus_state.needs_redraw = true;
    }
    if let Some(expiry) = next_toast_expiry {
        if budget.can_render {
            ws.focus_state.needs_redraw = true;
        }
        schedule.wake_by(expiry);
    }

    if let Some(leader_wake) = ws.tick_leader(now) {
        schedule.wake_by(leader_wake);
    }

    if let Some(hide_time) = ws.overlay_state.pane_identify_hide_time
        && tick_hide_deadline(ws, hide_time, budget, schedule)
    {
        ws.overlay_state.pane_identify_hide_time = None;
    }

    // Pane-hint badges describe one tab only: cancel when it is no longer
    // active (switched or closed).
    ws.cancel_pane_hint_select_if_stale();
    ws.cancel_pane_resize_mode_if_stale();

    let undo_timeout_secs = ws.config.load().session_restore.session_undo_timeout_secs;
    if !ws.overlay_state.closed_tabs.is_empty() && undo_timeout_secs > 0 {
        let timeout = Duration::from_secs(u64::from(undo_timeout_secs));
        ws.overlay_state
            .closed_tabs
            .retain(|info| now.duration_since(info.closed_at) < timeout);
    }
}

/// Phase 4c — animated custom background shader: draw at the frame
/// interval (the unfocused rate under `pause_refresh_on_blur`), scheduled
/// from the last render and never in the past.
fn tick_background_shader(ws: &mut WindowState, budget: FrameBudget, schedule: &mut WakeSchedule) {
    if !ws
        .renderer
        .as_ref()
        .is_some_and(|r| r.needs_continuous_render())
    {
        return;
    }
    if budget.can_render {
        ws.focus_state.needs_redraw = true;
    }
    let now = schedule.now;
    let next_frame = ws
        .focus_state
        .last_render_time
        .map_or(now, |t| t + budget.frame_interval);
    let next_frame = if next_frame <= now {
        now + budget.frame_interval
    } else {
        next_frame
    };
    schedule.wake_by(next_frame);
}

/// Phase 6: re-arm a frame the FPS gate stranded, or wake at the earliest
/// renderable time so the gap self-heals. Three cases:
///
/// 1. Renderer dirty state set by a window event (e.g. `Focused(false)`)
///    whose render the FPS gate skipped, with nothing else to re-arm it.
/// 2. Pending egui input: a `RedrawRequested` rejected by
///    `should_render_frame()` strands events already fed to `egui_winit`
///    (a tab click's press+release) — the "click tab twice" bug.
/// 3. Stale-cell retry: the last render served cells older than the live
///    terminal (core lock contended); the edge-triggered output heartbeat
///    has moved on, so re-arm until a fresh gather catches up.
fn self_heal_redraw(ws: &mut WindowState, budget: FrameBudget, schedule: &mut WakeSchedule) {
    let renderer_dirty = ws.renderer.as_ref().is_some_and(|r| r.is_dirty());
    let stranded = renderer_dirty
        || ws.focus_state.pending_egui_repaint
        || ws.focus_state.stale_cells_pending_retry;
    if ws.focus_state.needs_redraw || !stranded {
        return;
    }
    match ws.focus_state.last_render_time {
        Some(last_render) if !budget.can_render => {
            schedule.wake_by(last_render + budget.frame_interval);
        }
        _ => ws.focus_state.needs_redraw = true,
    }
}

/// Phase 7: request the redraw unless batching delays it (file transfers
/// bypass the delay), then report the cadence.
///
/// `needs_poll`: `WaitUntil` prevents `RedrawRequested` delivery on macOS
/// while PTY events keep the loop busy. While quiesced (O1) no redraw is
/// requested and no deadline is offered: the window's `wait_for_event`
/// request blocks the loop in `ControlFlow::Wait` until the next external
/// event exits quiesce.
///
/// macOS only: the idle cap arms a short `WaitUntil` deadline (not the old
/// main-thread sleep, ARC-002) so idle spin stays bounded while an input
/// event or a cross-thread redraw request can still interrupt the wait. The
/// cap is independent of `max_fps`: tying it to the frame interval wakes
/// idle focused windows at render cadence.
fn trigger_and_report(
    ws: &mut WindowState,
    budget: FrameBudget,
    should_delay_render: bool,
    effects: TaskEffects,
    mut schedule: WakeSchedule,
) -> WakeRequest {
    #[cfg(target_os = "macos")]
    let mut redraw_requested = false;
    let quiesced = ws.focus_state.idle.is_quiesced();
    let batch_allows = !should_delay_render || effects.bypass_render_delay;
    if ws.focus_state.needs_redraw && batch_allows {
        if quiesced {
            // Suppressed, not consumed: `needs_redraw` stays set so the
            // pending frame draws on the next event (which exits quiesce).
            return WakeRequest {
                needs_poll: false,
                wake_at: None,
                wait_for_event: true,
            };
        }
        // Only request a frame the FPS gate will actually render. A request
        // the gate rejects is delivered again immediately by winit (macOS
        // redraw delivery preempts `WaitUntil`), and each delivery re-armed
        // the request — a hot spin between reject and re-request that the
        // removed `thread::sleep` used to bound (ARC-002). Throttled instead
        // by arming the gate-open deadline; interaction and progress UI
        // (`bypass_render_delay`) keep drawing regardless of the gate.
        if budget.can_render || effects.bypass_render_delay {
            ws.request_redraw();
            ws.focus_state.needs_redraw = false;
            #[cfg(target_os = "macos")]
            {
                redraw_requested = true;
            }
        } else if let Some(last_render) = ws.focus_state.last_render_time {
            schedule.wake_by(last_render + budget.frame_interval);
        }
    }

    #[cfg(target_os = "macos")]
    if !quiesced && !ws.focus_state.needs_redraw && !redraw_requested {
        let max_idle_wake = if ws.focus_state.is_focused {
            FOCUSED_IDLE_WAKE_CAP_MS
        } else {
            UNFOCUSED_IDLE_WAKE_CAP_MS
        };
        schedule.wake_by(schedule.now + Duration::from_millis(max_idle_wake));
    }

    let (needs_poll, wake_at) = if quiesced {
        (false, None)
    } else {
        (effects.needs_poll, Some(schedule.next_wake))
    };

    WakeRequest {
        needs_poll,
        wake_at,
        wait_for_event: quiesced,
    }
}

/// Observe the live output generation of every pane in every tab, with the
/// tab terminal standing in for a tab that has no pane manager. Every pane,
/// not the focused one: output in a pane the user is not looking at is
/// still output, and a window that quiesces over it stops drawing it.
/// `try_read` only — a terminal whose lock is held is left out of the map,
/// which is never a false exit; the next delivered event rescans.
fn collect_output_gens(ws: &WindowState) -> BTreeMap<OutputSource, u64> {
    let mut gens = BTreeMap::new();
    for tab in ws.tab_manager.tabs() {
        match tab.pane_manager() {
            Some(pm) => {
                for pane in pm.all_panes() {
                    if let Ok(term) = pane.terminal.try_read() {
                        gens.insert((tab.id, Some(pane.id)), term.update_generation());
                    }
                }
            }
            None => {
                if let Ok(term) = tab.terminal.try_read() {
                    gens.insert((tab.id, None), term.update_generation());
                }
            }
        }
    }
    gens
}
