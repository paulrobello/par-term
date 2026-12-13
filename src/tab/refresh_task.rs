//! Tab refresh polling task management.
//!
//! Provides methods for starting and stopping the background async task
//! that polls the terminal for new output and triggers window redraws.
//! Uses adaptive polling with exponential backoff for inactive tabs.
//!
//! [`spawn_refresh_task`] is the one polling loop shared by `Tab` and `Pane`
//! so a scheduling or generation-tracking fix lands on
//! both paths at once.

use crate::tab::Tab;
use par_term_terminal::TerminalManager;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::runtime::Runtime;
use tokio::sync::RwLock;
use tokio::task::JoinHandle;

/// Spawn the adaptive refresh polling loop for one terminal.
///
/// Sleeps one active-FPS interval while `is_active` is set, otherwise the
/// inactive interval with exponential backoff (capped at 1 second or the configured interval, whichever is greater) while idle,
/// requests a redraw whenever the terminal's update generation advances,
/// and redraws once when the terminal's child dies without output (the
/// shell-exit handling runs in RedrawRequested).
pub(crate) fn spawn_refresh_task(
    runtime: &Runtime,
    terminal: Arc<RwLock<TerminalManager>>,
    is_active: Arc<AtomicBool>,
    window: Arc<winit::window::Window>,
    active_fps: u32,
    inactive_fps: u32,
) -> JoinHandle<()> {
    let active_interval_ms = u64::from((1000 / active_fps.max(1)).max(1));
    let inactive_interval_ms = u64::from((1000 / inactive_fps.max(1)).max(1));

    runtime.spawn(async move {
        let mut last_gen = 0u64;
        // The core's exit callback pokes this notify when the session's
        // child is gone; waking on it makes the death-edge redraw immediate
        // instead of waiting out the poll interval. Fetched on the first
        // tick that gets the terminal lock; until then the loop falls back
        // to the plain interval sleep.
        let mut exit_notify: Option<Arc<tokio::sync::Notify>> = None;
        let mut was_running: Option<bool> = None;
        let mut idle_streak = 0u32;

        loop {
            let is_active_now = is_active.load(Ordering::Relaxed);
            // Keep the active tab responsive: only apply backoff to inactive tabs.
            let interval_ms = if is_active_now {
                active_interval_ms
            } else {
                inactive_poll_interval(inactive_interval_ms, idle_streak)
            };
            // Until the handle is fetched, the notified branch parks forever
            // and the select degenerates to the plain interval sleep.
            let notified = async {
                match exit_notify.as_ref() {
                    Some(notify) => notify.notified().await,
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                _ = tokio::time::sleep(tokio::time::Duration::from_millis(interval_ms)) => {}
                _ = notified => {}
            }

            let should_redraw = if let Ok(term) = terminal.try_read() {
                if exit_notify.is_none() {
                    exit_notify = Some(term.exit_notify());
                }
                let current_gen = term.update_generation();
                let gen_changed = current_gen > last_gen;
                if gen_changed {
                    last_gen = current_gen;
                }
                // A pane's child can die without producing output: the
                // reader's EOF path stores running=false but bumps no
                // generation counter, so the output-driven check above
                // never redraws and the shell-exit handling in
                // RedrawRequested never runs — the window survives as a
                // frozen frame. Redraw once on the running→dead edge;
                // poll_liveness asks the OS while the flag lags the real
                // child.
                let running = term.poll_liveness();
                let died = refresh_redraw_on_death(&mut was_running, running);
                gen_changed || died
            } else {
                // Lock miss: keep the previous liveness state so a
                // contended read cannot fabricate a death edge.
                false
            };

            if should_redraw {
                idle_streak = 0;
                window.request_redraw();
            } else if is_active_now {
                idle_streak = 0;
            } else {
                idle_streak = idle_streak.saturating_add(1);
            }
        }
    })
}

fn inactive_poll_interval(base_ms: u64, idle_streak: u32) -> u64 {
    (base_ms << idle_streak.min(10)).min(base_ms.max(1000))
}

/// Start one shared polling loop and store its abort handle (QA-109).
///
/// The start half of the refresh-task lifecycle `Tab` and `Pane` share; the
/// loop itself is [`spawn_refresh_task`]. Pair with [`stop_refresh_handle`].
pub(crate) fn start_refresh_handle(
    refresh_task: &mut Option<JoinHandle<()>>,
    runtime: &Runtime,
    terminal: Arc<RwLock<TerminalManager>>,
    is_active: Arc<AtomicBool>,
    window: Arc<winit::window::Window>,
    active_fps: u32,
    inactive_fps: u32,
) {
    *refresh_task = Some(spawn_refresh_task(
        runtime,
        terminal,
        is_active,
        window,
        active_fps,
        inactive_fps,
    ));
}

/// Stop a refresh polling task: take the stored abort handle and abort it.
///
/// The stop half of the refresh-task lifecycle `Tab` and `Pane` share, so an
/// abort-semantics fix lands on both paths at once.
pub(crate) fn stop_refresh_handle(refresh_task: &mut Option<JoinHandle<()>>) {
    if let Some(handle) = refresh_task.take() {
        handle.abort();
    }
}

impl Tab {
    /// Start the refresh polling task for this tab
    pub fn start_refresh_task(
        &mut self,
        runtime: Arc<Runtime>,
        window: Arc<winit::window::Window>,
        active_fps: u32,
        inactive_fps: u32,
    ) {
        self.stop_refresh_task();
        if let Some(manager) = &mut self.pane_manager {
            for pane in manager.all_panes_mut() {
                if Arc::ptr_eq(&pane.terminal, &self.terminal) {
                    pane.stop_refresh_task();
                }
            }
        }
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
}

/// One liveness poll of the refresh loop: true on the running→dead edge.
///
/// `was_running` carries the previous poll's state across calls (`None` =
/// never seen, which can never be an edge). Returns true exactly once per
/// death, so a kept-open dead pane (Keep action / restart prompt) does not
/// redraw at every tick.
fn refresh_redraw_on_death(was_running: &mut Option<bool>, running: bool) -> bool {
    let died = *was_running == Some(true) && !running;
    *was_running = Some(running);
    died
}

#[cfg(test)]
mod tests {
    use super::{inactive_poll_interval, refresh_redraw_on_death};

    #[test]
    fn inactive_polling_never_accelerates_when_idle() {
        assert_eq!(inactive_poll_interval(500, 0), 500);
        assert_eq!(inactive_poll_interval(500, 1), 1000);
        assert_eq!(inactive_poll_interval(500, 20), 1000);
        assert_eq!(inactive_poll_interval(1000, 20), 1000);
        assert_eq!(inactive_poll_interval(16, 2), 64);
        assert_eq!(inactive_poll_interval(1, 20), 1000);
    }

    #[test]
    fn death_edge_fires_once_and_not_on_first_poll() {
        // First poll of a dead pane: no previous state, no edge.
        let mut state = None;
        assert!(!refresh_redraw_on_death(&mut state, false));
        assert_eq!(state, Some(false));

        // A kept-open dead pane does not redraw again.
        assert!(!refresh_redraw_on_death(&mut state, false));
        assert!(!refresh_redraw_on_death(&mut state, false));

        // Respawn (running again) re-arms the edge for a later death.
        assert!(!refresh_redraw_on_death(&mut state, true));
        assert!(refresh_redraw_on_death(&mut state, false));
    }
}
