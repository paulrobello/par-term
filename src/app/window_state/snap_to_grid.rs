//! Window snap-to-grid: the cell-aligned size a resize is asked for, and when
//! that request goes out.
//!
//! The snap closes the sub-cell gap a drag leaves between the terminal grid
//! and the window edge. The request is never sent per resize event: AppKit
//! holds every `request_inner_size` made during a live drag until the mouse
//! goes up, then honors them all back to back, marching the terminal through
//! every cell size the drag crossed within a few milliseconds. An alt-screen
//! grid cropped by the smallest of those and regrown blank stays that way —
//! the program sees no net size change, so it never repaints — which is the
//! blank right and bottom edge a resize left behind until the next one
//! (card 01a281b2). One request is armed per resize and goes out once the
//! resize has been quiet for [`SNAP_SETTLE`] and the live drag is over.

use std::time::{Duration, Instant};
use winit::dpi::PhysicalSize;

/// How long a resize must be quiet before the armed request goes out.
pub(crate) const SNAP_SETTLE: Duration = Duration::from_millis(250);

/// The pixels an honored request may land off its target: the OS rounds to
/// even physical pixels on a 2x display. A resize inside the slack already
/// sits on the grid, so the echo of a sent request never arms another.
const SLACK: u32 = 1;

/// The window's pending snap: the cell-aligned size, armed or requested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SnapToGrid {
    pub(crate) size: PhysicalSize<u32>,
    /// `Some(due)` while armed; `None` once requested, until the Resized
    /// event matching `size` takes it.
    due: Option<Instant>,
}

impl SnapToGrid {
    /// Whether the request for this size has been sent (and its Resized
    /// event has not landed yet).
    pub(crate) fn is_requested(&self) -> bool {
        self.due.is_none()
    }
}

/// What a tick does with the pending snap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SnapStep {
    /// Nothing is armed, or the request is already out.
    Idle,
    /// Stay armed and wake at the instant.
    Waiting(Instant),
    /// Request the size now — once, until a later resize arms another.
    Send(PhysicalSize<u32>),
}

/// The snap a resize to `physical` calls for: `None` when it already sits on
/// the cell grid (within the slack), else the aligned size.
pub(crate) fn snap_target(
    snapped: PhysicalSize<u32>,
    physical: PhysicalSize<u32>,
) -> Option<PhysicalSize<u32>> {
    let off = |a: u32, b: u32| a.abs_diff(b);
    (off(snapped.width, physical.width) > SLACK || off(snapped.height, physical.height) > SLACK)
        .then_some(snapped)
}

/// Record what a resize to `physical` leaves pending: the newest target
/// replaces any earlier one, armed or already requested.
pub(crate) fn arm(
    pending: &mut Option<SnapToGrid>,
    target: Option<PhysicalSize<u32>>,
    now: Instant,
) {
    *pending = target.map(|size| SnapToGrid {
        size,
        due: Some(now + SNAP_SETTLE),
    });
}

/// Move the pending snap to `now`. Past its deadline the request still waits
/// while `dragging` — every request made inside a live drag queues behind it
/// — and re-arms a settle from now.
pub(crate) fn advance(pending: &mut Option<SnapToGrid>, now: Instant, dragging: bool) -> SnapStep {
    let Some(snap) = *pending else {
        return SnapStep::Idle;
    };
    let Some(due) = snap.due else {
        return SnapStep::Idle;
    };
    if now < due {
        return SnapStep::Waiting(due);
    }
    if dragging {
        let due = now + SNAP_SETTLE;
        *pending = Some(SnapToGrid {
            size: snap.size,
            due: Some(due),
        });
        return SnapStep::Waiting(due);
    }
    *pending = Some(SnapToGrid {
        size: snap.size,
        due: None,
    });
    SnapStep::Send(snap.size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(w: u32, h: u32) -> PhysicalSize<u32> {
        PhysicalSize::new(w, h)
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// A drag fires one Resized event per frame it moves. Each re-arms the
    /// snap; the request is not theirs to send.
    #[test]
    fn a_drag_through_many_sizes_arms_one_request_for_the_last() {
        let t0 = Instant::now();
        let mut pending = None;
        let drag = [
            size(2410, 935),
            size(2418, 935),
            size(2498, 1020),
            size(2498, 986),
        ];
        for (frame, snapped) in drag.into_iter().enumerate() {
            arm(&mut pending, Some(snapped), t0 + ms(16 * frame as u64));
            assert_eq!(
                advance(&mut pending, t0 + ms(16 * frame as u64), false),
                SnapStep::Waiting(t0 + ms(16 * frame as u64) + SNAP_SETTLE),
                "frame {frame}: nothing goes out while the resize is still moving"
            );
        }

        let settled = t0 + ms(48) + SNAP_SETTLE;
        assert_eq!(
            advance(&mut pending, settled, false),
            SnapStep::Send(size(2498, 986))
        );
        assert!(pending.expect("still pending").is_requested());
        assert_eq!(
            advance(&mut pending, settled + ms(500), false),
            SnapStep::Idle,
            "one request per settle: its echo has not landed yet"
        );
    }

    /// The mouse held still past the deadline is still a live drag: AppKit
    /// would queue the request with the rest.
    #[test]
    fn the_request_waits_out_a_live_drag() {
        let t0 = Instant::now();
        let mut pending = None;
        arm(&mut pending, Some(size(2498, 986)), t0);

        let held = t0 + SNAP_SETTLE + ms(10);
        assert_eq!(
            advance(&mut pending, held, true),
            SnapStep::Waiting(held + SNAP_SETTLE)
        );
        assert_eq!(
            advance(&mut pending, held + SNAP_SETTLE + ms(1), true),
            SnapStep::Waiting(held + ms(1) + SNAP_SETTLE + SNAP_SETTLE),
            "still held: still nothing, re-armed from now"
        );

        let released = held + SNAP_SETTLE + ms(1) + SNAP_SETTLE;
        assert_eq!(
            advance(&mut pending, released, false),
            SnapStep::Send(size(2498, 986))
        );
    }

    #[test]
    fn a_resize_on_the_grid_arms_nothing() {
        assert_eq!(snap_target(size(2498, 986), size(2498, 986)), None);
        assert_eq!(
            snap_target(size(2498, 986), size(2497, 987)),
            None,
            "the OS's 1 px rounding is not a gap"
        );
        assert_eq!(
            snap_target(size(2498, 986), size(2498, 997)),
            Some(size(2498, 986)),
            "a partial row is"
        );
        assert_eq!(
            snap_target(size(2498, 986), size(2500, 986)),
            Some(size(2498, 986)),
            "so is a 2 px gap"
        );
    }

    /// The last event of a resize can land on the grid by itself (a drag
    /// that ended on a cell boundary): what an earlier event armed must not
    /// fire after it.
    #[test]
    fn an_aligned_resize_clears_what_was_armed() {
        let t0 = Instant::now();
        let mut pending = None;
        arm(&mut pending, Some(size(2498, 986)), t0);
        arm(&mut pending, None, t0 + ms(16));
        assert_eq!(advance(&mut pending, t0 + ms(5_000), false), SnapStep::Idle);
    }

    #[test]
    fn nothing_pending_stays_idle() {
        let t0 = Instant::now();
        let mut pending: Option<SnapToGrid> = None;
        assert_eq!(
            advance(&mut pending, t0 + ms(60_000), false),
            SnapStep::Idle
        );
    }
}
