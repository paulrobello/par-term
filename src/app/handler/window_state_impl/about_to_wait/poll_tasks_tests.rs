use super::poll_tasks::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

fn never(_: &mut crate::app::window_state::WindowState, _: &DrainOutcome) -> bool {
    false
}

fn task(redraw: Redraw, wake: Wake) -> PollTask {
    PollTask {
        name: "test",
        gate: never,
        redraw,
        wake,
        needs_poll: false,
        bypass_render_delay: false,
    }
}

#[test]
fn deadlines_only_move_earlier_and_redraw_obeys_the_frame_budget() {
    let now = Instant::now();
    let mut schedule = WakeSchedule::new(now);
    let mut effects = TaskEffects::default();
    let budget = FrameBudget {
        frame_interval: Duration::from_millis(16),
        can_render: false,
    };
    apply_task(
        &task(Redraw::IfCanRender, Wake::IdleSpin),
        budget,
        &mut schedule,
        &mut effects,
    );
    assert!(!effects.needs_redraw);
    assert_eq!(schedule.next_wake, now + Duration::from_millis(100));
    apply_task(
        &task(Redraw::Always, Wake::After(Duration::from_secs(1))),
        budget,
        &mut schedule,
        &mut effects,
    );
    assert!(effects.needs_redraw);
    assert_eq!(schedule.next_wake, now + Duration::from_millis(100));
    apply_task(
        &task(Redraw::Never, Wake::FrameInterval),
        budget,
        &mut schedule,
        &mut effects,
    );
    assert!(effects.needs_redraw);
    assert_eq!(schedule.next_wake, now + Duration::from_millis(16));
}

#[test]
fn task_effects_are_order_independent_and_poll_survives_other_rows() {
    let now = Instant::now();
    let budget = FrameBudget {
        frame_interval: Duration::from_millis(16),
        can_render: true,
    };
    let mut transfer = task(Redraw::Always, Wake::After(Duration::from_secs(1)));
    transfer.needs_poll = true;
    transfer.bypass_render_delay = true;
    let agent = task(Redraw::Never, Wake::IdleSpin);
    let frame = task(Redraw::IfCanRender, Wake::FrameInterval);
    let fold = |tasks: [&PollTask; 3]| {
        let mut schedule = WakeSchedule::new(now);
        let mut effects = TaskEffects::default();
        for t in tasks {
            apply_task(t, budget, &mut schedule, &mut effects);
        }
        (effects, schedule.next_wake)
    };
    let forward = fold([&transfer, &agent, &frame]);
    assert_eq!(forward, fold([&frame, &agent, &transfer]));
    assert_eq!(
        forward.0,
        TaskEffects {
            needs_redraw: true,
            needs_poll: true,
            bypass_render_delay: true
        }
    );
    assert_eq!(forward.1, now + budget.frame_interval);
}

/// An `ActiveUpload` whose wire-byte counter the test controls.
fn upload(written: usize) -> crate::app::file_transfers::ActiveUpload {
    crate::app::file_transfers::ActiveUpload {
        filename: "test.bin".into(),
        file_size: 100,
        total_wire_bytes: 200,
        bytes_written: Arc::new(AtomicUsize::new(written)),
        completed: Arc::new(AtomicBool::new(false)),
        error: Arc::new(parking_lot::Mutex::new(None)),
    }
}

/// QA-006: `Poll` may be requested only while upload progress actually
/// changes; the recent-transfer tail and a stalled upload must not hold it.
#[test]
fn upload_progress_gate_holds_poll_only_while_bytes_move() {
    let mut state = crate::app::file_transfers::FileTransferState::default();

    // No uploads: nothing is changing, no poll.
    assert!(!upload_progress_changed(&mut state));

    // A stalled upload (bytes static) samples twice without a change.
    state.active_uploads.push(upload(0));
    assert!(!upload_progress_changed(&mut state));
    assert!(!upload_progress_changed(&mut state));

    // Bytes advance: one change sample, then quiet until the next tick.
    state.active_uploads[0]
        .bytes_written
        .store(50, Ordering::Relaxed);
    assert!(upload_progress_changed(&mut state));
    assert!(!upload_progress_changed(&mut state));

    // Completion empties the list: changing again returns false.
    state.active_uploads.clear();
    state.last_observed_wire_bytes = 0;
    assert!(!upload_progress_changed(&mut state));
}

/// ARC-010: the upkeep poll task runs agent-usage and plugin upkeep on the
/// event loop — not inside rendered frames — and requests a redraw when the
/// visible output changed, so an idle window (no frame rendered) still sees
/// a usage rescan and a redraw request.
#[test]
fn upkeep_poll_task_runs_and_redraws_without_a_frame() {
    let runtime = std::sync::Arc::new(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build test runtime"),
    );
    // One extra records directory holding one agent, so the test does not
    // depend on what the real records directories contain.
    let records = tempfile::tempdir().expect("records dir");
    std::fs::write(
        records.path().join("codex.json"),
        r#"{"id":"codex","ready":true,"updatedAt":"2026-09-20T17:06:14Z"}"#,
    )
    .expect("record");
    let config = |hidden: &[&str]| {
        let mut cfg = crate::config::Config::default();
        cfg.agent_usage.agent_usage_extra_records_dirs =
            vec![records.path().to_string_lossy().into_owned()];
        cfg.agent_usage.agent_usage_hidden_agents = hidden.iter().map(|h| h.to_string()).collect();
        std::sync::Arc::new(cfg)
    };
    let mut ws = crate::app::window_state::WindowState::new((*config(&[])).clone(), runtime);
    let upkeep = POLL_TASKS
        .iter()
        .find(|task| task.name == "usage & plugin upkeep")
        .expect("upkeep row must be in POLL_TASKS");
    let drain = DrainOutcome::default();

    // Settle: the first upkeep call wires the records directory, which
    // changes the snapshot once, and a fresh window starts with a pending
    // first frame. After that an upkeep call over unchanged data must not
    // request a redraw.
    (upkeep.gate)(&mut ws, &drain);
    ws.focus_state.needs_redraw = false;
    (upkeep.gate)(&mut ws, &drain);
    assert!(
        !ws.focus_state.needs_redraw,
        "unchanged output must not request a redraw"
    );

    // A rescan that changes what is shown: hide the one agent. The upkeep
    // call applies the hidden set and rescans inside the gate, and the
    // store's version moves because the visible snapshot changed.
    ws.config.store(config(&["codex"]));
    ws.focus_state.needs_redraw = false;
    (upkeep.gate)(&mut ws, &drain);
    assert!(
        ws.focus_state.needs_redraw,
        "a usage snapshot change must request a redraw without a frame"
    );
}
