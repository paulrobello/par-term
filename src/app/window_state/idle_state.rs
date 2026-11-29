//! Idle-quiesce state for one window (owner decision O1, card 01a21f54).
//!
//! After [`IDLE_QUIESCE_TIMEOUT`] with no input and no terminal output, a
//! window quiesces: every self-driven wake source stops (cursor blink,
//! overlay timers, the animated background shader, the poll-task cadence
//! including the periodic status-bar clock/usage invalidations) so no frame
//! is submitted and the Metal driver's per-submit pool decays. Any delivered
//! event — input, PTY output surfacing as a redraw, a display change —
//! exits the state on the spot and rendering resumes.
//!
//! Self-updating idle UI (the status-bar clock, cursor blink) freezes while
//! quiesced, and the first interaction after quiesce carries wake lag.
//! Both are accepted by O1.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::pane::PaneId;
use crate::tab::TabId;

/// Idle span before a window quiesces: 60 s with no input and no output (O1).
pub(crate) const IDLE_QUIESCE_TIMEOUT: Duration = Duration::from_secs(60);

/// A terminal whose output the idle state watches: a pane's, or the tab's
/// own terminal in a tab that has no pane manager.
pub(crate) type OutputSource = (TabId, Option<PaneId>);

/// Idle-quiesce state for one window.
pub(crate) struct IdleState {
    /// The last instant external activity was observed on this window.
    last_activity: Instant,
    /// Whether every self-driven wake source is currently suspended.
    quiesced: bool,
    /// Every pane's output generation, keyed per terminal: output in any
    /// pane keeps the window awake and ends a quiesce, and a pane that
    /// closes cannot hide another pane's advance.
    output_baseline: BTreeMap<OutputSource, u64>,
}

/// What [`IdleState::update`] changed this iteration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuiesceChange {
    /// No transition.
    None,
    /// The window just quiesced: rendering and self-wakes are suspended
    /// until the next external event.
    Entered,
}

impl IdleState {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            last_activity: now,
            quiesced: false,
            output_baseline: BTreeMap::new(),
        }
    }

    /// Record that terminal output advanced at `now`. Output is activity
    /// for the idle timeout: a window that is streaming never quiesces, and
    /// one quiesces a full timeout after its last output.
    pub(crate) fn note_output(&mut self, now: Instant) {
        self.last_activity = now;
    }

    /// Record external activity (a delivered window event, a display
    /// change). Exits quiesce so the event's own redraw requests pass.
    ///
    /// Returns whether this quiesce EXITED on this call.
    pub(crate) fn note_activity(&mut self, now: Instant, reason: &str) -> bool {
        self.last_activity = now;
        if self.quiesced {
            self.quiesced = false;
            self.output_baseline.clear();
            crate::debug_info!("APP", "idle quiesce exited: {}", reason);
            true
        } else {
            false
        }
    }

    /// Enter quiesce once the idle timeout has elapsed with no external
    /// activity. Exit is event-driven only — nothing here arms a wake.
    pub(crate) fn update(&mut self, now: Instant) -> QuiesceChange {
        if self.quiesced || now.duration_since(self.last_activity) < IDLE_QUIESCE_TIMEOUT {
            return QuiesceChange::None;
        }
        self.quiesced = true;
        crate::debug_info!(
            "APP",
            "idle quiesce entered after {}s without activity; GPU submits paused until input or output",
            IDLE_QUIESCE_TIMEOUT.as_secs()
        );
        QuiesceChange::Entered
    }

    /// Baseline every terminal's output generation at quiesce entry; one
    /// that advances past it while quiesced (PTY or mux mirror output)
    /// exits quiesce via [`Self::output_surpassed`].
    pub(crate) fn set_output_baseline(&mut self, baseline: BTreeMap<OutputSource, u64>) {
        self.output_baseline = baseline;
    }

    /// True when any observed generation advanced past the entry baseline.
    /// A terminal whose lock was held at scan time is absent from
    /// `current`, so it is never a false exit; a later scan catches up.
    pub(crate) fn output_surpassed(&self, current: &BTreeMap<OutputSource, u64>) -> bool {
        current.iter().any(|(id, generation)| {
            self.output_baseline
                .get(id)
                .is_some_and(|base| generation > base)
        })
    }

    pub(crate) fn is_quiesced(&self) -> bool {
        self.quiesced
    }
}

#[cfg(test)]
mod tests {
    use super::{IDLE_QUIESCE_TIMEOUT, IdleState, QuiesceChange};
    use std::time::{Duration, Instant};

    fn state(now: Instant) -> IdleState {
        IdleState::new(now)
    }

    #[test]
    fn quiesce_enters_only_after_the_full_timeout() {
        let t0 = Instant::now();
        let mut idle = state(t0);

        assert_eq!(
            idle.update(t0 + IDLE_QUIESCE_TIMEOUT - Duration::from_secs(1)),
            QuiesceChange::None
        );
        assert!(!idle.is_quiesced());
        assert_eq!(
            idle.update(t0 + IDLE_QUIESCE_TIMEOUT),
            QuiesceChange::Entered
        );
        assert!(idle.is_quiesced());
    }

    #[test]
    fn activity_resets_the_timer_and_exits_quiesce() {
        let t0 = Instant::now();
        let mut idle = state(t0);

        // Activity 59s in pushes the next entry a full timeout away.
        assert!(!idle.note_activity(t0 + Duration::from_secs(59), "input event"));
        assert_eq!(
            idle.update(t0 + Duration::from_secs(60)),
            QuiesceChange::None,
            "one second after activity the window must stay awake"
        );
        assert_eq!(
            idle.update(t0 + Duration::from_secs(59) + IDLE_QUIESCE_TIMEOUT),
            QuiesceChange::Entered
        );

        // Activity while quiesced exits and is reported exactly once.
        assert!(idle.note_activity(t0 + Duration::from_secs(120), "pty output"));
        assert!(!idle.is_quiesced());
        assert!(!idle.note_activity(t0 + Duration::from_secs(121), "pty output"));
    }

    #[test]
    fn quiesce_stays_until_an_event_even_when_much_later_time_passes() {
        let t0 = Instant::now();
        let mut idle = state(t0);

        assert_eq!(
            idle.update(t0 + IDLE_QUIESCE_TIMEOUT),
            QuiesceChange::Entered
        );
        // No wake is armed on entry, so `update` runs again only when an
        // event delivered it. It must not silently exit on its own.
        assert_eq!(
            idle.update(t0 + IDLE_QUIESCE_TIMEOUT * 2),
            QuiesceChange::None
        );
        assert!(idle.is_quiesced());
    }

    #[test]
    fn re_quiesce_requires_a_fresh_full_timeout_after_exit() {
        let t0 = Instant::now();
        let mut idle = state(t0);

        assert_eq!(
            idle.update(t0 + IDLE_QUIESCE_TIMEOUT),
            QuiesceChange::Entered
        );
        assert!(idle.note_activity(t0 + Duration::from_secs(61), "input event"));
        assert_eq!(
            idle.update(
                t0 + Duration::from_secs(61) + IDLE_QUIESCE_TIMEOUT - Duration::from_secs(1)
            ),
            QuiesceChange::None
        );
        assert_eq!(
            idle.update(t0 + Duration::from_secs(61) + IDLE_QUIESCE_TIMEOUT),
            QuiesceChange::Entered
        );
    }

    /// Output is activity: a window whose terminals keep producing never
    /// quiesces, and quiesces a full timeout after the last output.
    #[test]
    fn output_edges_are_activity_so_a_streaming_window_never_quiesces() {
        let t0 = Instant::now();
        let mut idle = state(t0);
        let second = Duration::from_secs(1);

        for s in 1..=180u32 {
            idle.note_output(t0 + second * s);
            assert_eq!(idle.update(t0 + second * s), QuiesceChange::None);
        }
        assert!(
            !idle.is_quiesced(),
            "three minutes of output must not quiesce"
        );

        assert_eq!(
            idle.update(t0 + second * 180 + IDLE_QUIESCE_TIMEOUT - second),
            QuiesceChange::None,
            "output stopped, but the timeout has not fully elapsed"
        );
        assert_eq!(
            idle.update(t0 + second * 180 + IDLE_QUIESCE_TIMEOUT),
            QuiesceChange::Entered
        );
    }

    /// Output that ends a quiesce is activity like any other: the window
    /// does not drop back into quiesce the moment that output stops.
    #[test]
    fn output_that_exits_quiesce_defers_re_quiesce_by_a_full_timeout() {
        let t0 = Instant::now();
        let mut idle = state(t0);
        assert_eq!(
            idle.update(t0 + IDLE_QUIESCE_TIMEOUT),
            QuiesceChange::Entered
        );

        let output = t0 + Duration::from_secs(90);
        assert!(idle.note_activity(output, "pty output"));
        idle.note_output(output);
        assert!(!idle.is_quiesced());
        assert_eq!(
            idle.update(output + IDLE_QUIESCE_TIMEOUT - Duration::from_secs(1)),
            QuiesceChange::None,
            "the output pushed the next entry a full timeout away"
        );
        assert_eq!(
            idle.update(output + IDLE_QUIESCE_TIMEOUT),
            QuiesceChange::Entered
        );
    }
}
