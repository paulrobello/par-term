//! One event-loop wake cadence for every window.
//!
//! `ControlFlow` is a property of the event loop, not of a window, but the state
//! that decides it (cursor blink, animated shaders, a live ACP agent, a running
//! script, an in-flight file transfer) is per window. Each window reports a
//! [`WakeRequest`] and sets nothing; [`reduce_wake_requests`] folds them into the
//! single [`WakeDecision`] the loop actually applies.
//!
//! Three rules, each of which was a bug when every window set the control flow
//! for itself and the last one iterated won:
//!
//! 1. **The wake deadline is the minimum.** A window that needs to be woken in
//!    100ms must not have that discarded by a window iterated after it that only
//!    needs waking in a second.
//! 2. **`Poll` wins over any deadline.** A file transfer needs `Poll` on macOS
//!    for `RedrawRequested` to be delivered at all, so one window needing it
//!    settles the question.
//! 3. **An idle macOS window arms a short deadline, not a thread sleep.**
//!    `ControlFlow::WaitUntil` does not stop the loop from spinning there
//!    (measured 2026-11-24 on macOS 27 with winit 0.30: an idle prompt ran
//!    ~50,000 iterations per second and redrew continuously, one core busy),
//!    so an idle window still arms a short 50/100ms deadline to bound the
//!    spin. It is armed as a `WaitUntil` deadline, NOT as a main-thread
//!    `thread::sleep`: the sleep blocked the thread that would service
//!    externally triggered frames, capping streaming output near 20 FPS and
//!    adding up to 50ms of echo latency (ARC-002, card 01a20fe7). A deadline
//!    lets an input event or a cross-thread redraw request interrupt the wait.
//! 4. **A quiesced window (O1 idle state) asks for `Wait`.** With every
//!    self-driven wake source suspended, its request carries no deadline;
//!    when every window has settled, the loop blocks in `ControlFlow::Wait`
//!    until an event arrives instead of polling.

use std::time::Instant;

use winit::event_loop::{ActiveEventLoop, ControlFlow};

/// What one window wants from the event loop for the coming iteration.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WakeRequest {
    /// This window needs `ControlFlow::Poll` rather than a timed wait.
    pub(crate) needs_poll: bool,
    /// The earliest instant this window must be woken, or `None` when the
    /// window has settled and offers no deadline (O1 idle quiesce).
    pub(crate) wake_at: Option<Instant>,
    /// Every self-driven wake source on this window is suspended: with no
    /// deadline to offer, the loop may block until an event arrives instead
    /// of polling.
    pub(crate) wait_for_event: bool,
}

/// The single control-flow decision for one loop iteration.
///
/// `Poll` is `wake_at: None` with `wait_for_event: false` (a deadline-free
/// iteration that still owns the cadence, or an explicit `needs_poll`
/// window), `Wait` is `None` with `wait_for_event: true` (every window
/// quiesced), and `WaitUntil(t)` otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WakeDecision {
    /// The deadline to pass to `ControlFlow::WaitUntil`, or `None` for
    /// `Poll` / `Wait`.
    pub(crate) wake_at: Option<Instant>,
    /// Every window has settled (O1 quiesce): block until an event arrives.
    pub(crate) wait_for_event: bool,
}

/// Fold every window's request into the one decision the event loop applies.
///
/// Returns `None` when no window reported: an empty window list, or every
/// window shutting down. The existing control flow is then left alone.
pub(crate) fn reduce_wake_requests(requests: &[WakeRequest]) -> Option<WakeDecision> {
    let _first = requests.first()?;

    if requests.iter().any(|r| r.needs_poll) {
        // Polling is already the busiest cadence there is; sleeping on top of
        // it would defeat the reason a window asked for it.
        return Some(WakeDecision {
            wake_at: None,
            wait_for_event: false,
        });
    }

    let wake_at = requests.iter().filter_map(|r| r.wake_at).min();

    // Wait only when every window has settled. One window with a deadline
    // (or one that needs polling) owns the cadence for the whole loop.
    let wait_for_event = requests.iter().all(|r| r.wait_for_event) && wake_at.is_none();

    Some(WakeDecision {
        wake_at,
        wait_for_event,
    })
}

/// Apply a reduced decision to the event loop.
///
/// The macOS idle cap is armed as a `WaitUntil` deadline, so an input event
/// or a cross-thread redraw request can interrupt the wait; the old
/// main-thread `thread::sleep` (ARC-002) could not be interrupted and delayed
/// every externally triggered frame by up to 50ms.
pub(crate) fn apply_wake_decision(event_loop: &ActiveEventLoop, decision: WakeDecision) {
    let control_flow = match decision.wake_at {
        Some(wake_at) => ControlFlow::WaitUntil(wake_at),
        None if decision.wait_for_event => ControlFlow::Wait,
        None => ControlFlow::Poll,
    };

    event_loop.set_control_flow(control_flow);
}

/// Fold a pending CLI deadline (`--exit-after`) into a reduced decision.
///
/// `check_cli_timers` only runs on loop iterations, and a fully quiesced app
/// blocks in `ControlFlow::Wait` with no iterations until an event arrives —
/// so without this fold the deadline starves (measured 2026-12-01: two runs
/// with a self-quiescing pane kept running past their 720s deadline for
/// hours). The deadline joins the minimum like any window's deadline; a
/// settled loop's `Wait` becomes a `WaitUntil` at the deadline; `Poll` keeps
/// polling (its iterations fire the timer anyway).
pub(crate) fn fold_cli_exit_deadline(
    mut decision: WakeDecision,
    exit_at: Option<Instant>,
) -> WakeDecision {
    let Some(exit_at) = exit_at else {
        return decision;
    };
    decision.wake_at = match decision.wake_at {
        Some(d) => Some(d.min(exit_at)),
        None if decision.wait_for_event => Some(exit_at),
        None => None,
    };
    decision
}

#[cfg(test)]
mod tests {
    use super::{WakeDecision, WakeRequest, fold_cli_exit_deadline, reduce_wake_requests};
    use std::time::{Duration, Instant};

    /// `settled`: every self-driven wake source on the window is suspended,
    /// so the request carries no deadline and the loop may block on events.
    fn request(base: Instant, ms: Option<u64>, needs_poll: bool, settled: bool) -> WakeRequest {
        WakeRequest {
            needs_poll,
            wake_at: ms.map(|ms| base + Duration::from_millis(ms)),
            wait_for_event: settled,
        }
    }

    fn at(base: Instant, ms: u64) -> Option<Instant> {
        Some(base + Duration::from_millis(ms))
    }

    #[test]
    fn no_windows_leaves_the_control_flow_alone() {
        assert!(reduce_wake_requests(&[]).is_none());
    }

    /// The regression this whole module exists for: a background window that
    /// needs waking in 100ms must not inherit an idle window's 1s deadline
    /// just because the idle one was iterated last.
    #[test]
    fn the_deadline_is_the_minimum_not_the_last_window() {
        let base = Instant::now();
        let decision = reduce_wake_requests(&[
            request(base, Some(100), false, false),
            request(base, Some(1000), false, false),
            request(base, Some(500), false, false),
        ])
        .expect("a decision for three windows");

        assert_eq!(decision.wake_at, at(base, 100));
    }

    #[test]
    fn the_minimum_holds_whatever_the_iteration_order() {
        let base = Instant::now();
        let soonest = reduce_wake_requests(&[
            request(base, Some(30), false, false),
            request(base, Some(900), false, false),
        ])
        .expect("a decision for two windows")
        .wake_at;
        let reversed = reduce_wake_requests(&[
            request(base, Some(900), false, false),
            request(base, Some(30), false, false),
        ])
        .expect("a decision for two windows")
        .wake_at;

        assert_eq!(soonest, reversed);
        assert_eq!(soonest, at(base, 30));
    }

    #[test]
    fn one_window_needing_poll_settles_it_for_all() {
        let base = Instant::now();

        for requests in [
            vec![
                request(base, Some(1000), true, false),
                request(base, Some(50), false, false),
            ],
            vec![
                request(base, Some(50), false, false),
                request(base, Some(1000), true, false),
            ],
        ] {
            let decision = reduce_wake_requests(&requests).expect("a decision for two windows");
            assert_eq!(decision.wake_at, None, "Poll must win over any deadline");
            assert!(!decision.wait_for_event, "Poll must not be blocked");
        }
    }

    /// O1 quiesce: every window settled means the loop blocks in `Wait`
    /// until an event arrives, instead of polling a settled window list.
    #[test]
    fn every_window_settled_blocks_until_an_event() {
        let base = Instant::now();
        let decision = reduce_wake_requests(&[
            request(base, None, false, true),
            request(base, None, false, true),
        ])
        .expect("a decision for two settled windows");

        assert_eq!(decision.wake_at, None);
        assert!(decision.wait_for_event);
    }

    /// One window still working owns the cadence: its deadline wakes the
    /// loop and the settled sibling is slept through at that cadence.
    #[test]
    fn one_active_window_owns_the_cadence_over_a_settled_sibling() {
        let base = Instant::now();
        let decision = reduce_wake_requests(&[
            request(base, None, false, true),
            request(base, Some(900), false, false),
        ])
        .expect("a decision for a settled and an active window");

        assert_eq!(decision.wake_at, at(base, 900));
        assert!(!decision.wait_for_event);
    }

    /// The `--exit-after` deadline joins the minimum like any window's.
    #[test]
    fn the_cli_exit_deadline_joins_the_minimum() {
        let base = Instant::now();
        let decision = fold_cli_exit_deadline(
            reduce_wake_requests(&[
                request(base, Some(900), false, false),
                request(base, Some(500), false, false),
            ])
            .expect("a decision for two active windows"),
            at(base, 700),
        );

        assert_eq!(decision.wake_at, at(base, 500));
    }

    /// The regression this fold exists for: a fully quiesced loop blocks in
    /// `Wait`, where no iteration runs to fire the CLI timer — the deadline
    /// must turn the `Wait` into a `WaitUntil` instead.
    #[test]
    fn the_cli_exit_deadline_wakes_a_settled_loop() {
        let base = Instant::now();
        let settled = reduce_wake_requests(&[
            request(base, None, false, true),
            request(base, None, false, true),
        ])
        .expect("a decision for two settled windows");

        let decision = fold_cli_exit_deadline(settled, at(base, 5000));
        assert_eq!(decision.wake_at, at(base, 5000));

        // No deadline pending: a settled loop keeps blocking on events.
        let decision = fold_cli_exit_deadline(settled, None);
        assert_eq!(decision, settled);
    }

    /// `Poll` already iterates continuously, so its iterations fire the CLI
    /// timer on their own — the fold must not change its cadence.
    #[test]
    fn the_cli_exit_deadline_leaves_poll_alone() {
        let base = Instant::now();
        let decision = fold_cli_exit_deadline(
            WakeDecision {
                wake_at: None,
                wait_for_event: false,
            },
            at(base, 5000),
        );

        assert_eq!(decision.wake_at, None);
        assert!(!decision.wait_for_event);
    }
}
