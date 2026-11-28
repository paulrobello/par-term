//! Local-pane agent roster tests: the synthetic namespace, the detector's
//! reconcile and prune paths, and the focus resolver's local branch.
//! Sibling test file to local_roster.rs (the production gate's repo
//! pattern for files near the 800-line line-count gate).

use super::agent_roster::AgentRoster;
use super::local_roster::{
    RosterScanCoordinator, Scan, ScanCadence, ScanOutcome, focus_local_roster_pane,
};
use crate::app::window_state::WindowState;
use crate::config::WidgetId;
use par_term_tmux::TmuxPaneId;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use winit::window::WindowId;

/// A manager holding one focused window (the menu_sync_tests fixture shape).
fn manager() -> crate::app::window_manager::WindowManager {
    let rt = Arc::new(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime"),
    );
    let mut wm = crate::app::window_manager::WindowManager::new(
        crate::config::Config::default(),
        Arc::clone(&rt),
        crate::cli::RuntimeOptions::default(),
    );
    let ws = WindowState::new(crate::config::Config::default(), rt);
    wm.windows.insert(WindowId::from(1u64), ws);
    wm
}

#[test]
fn local_namespace_cannot_collide_with_daemon_ids() {
    // Daemon ids are plain %N counters: no real id reaches bit 63, so
    // decode must reject them and encode must always round-trip.
    for daemon_id in [0u64, 5, 1024] {
        assert!(AgentRoster::decode_local_pane(daemon_id).is_none());
    }
    let synthetic = AgentRoster::local_pane_id(3, 7);
    assert!(AgentRoster::is_local_pane(synthetic));
    assert_eq!(AgentRoster::decode_local_pane(synthetic), Some((3, 7)));
    assert!(synthetic > u32::MAX as u64, "beyond every daemon counter");
}

#[test]
fn set_local_agents_reconciles_wholesale() {
    let mut roster = AgentRoster::new();
    assert!(roster.set_local_agents(vec![(1, 1, "claude".to_string())]));
    // The identical pass again: nothing changed.
    assert!(!roster.set_local_agents(vec![(1, 1, "claude".to_string())]));
    // A changed agent on the same pane is a change.
    assert!(roster.set_local_agents(vec![(1, 1, "codex".to_string())]));
    // A pane the pass does not name is gone (closed pane / exited agent).
    assert!(roster.set_local_agents(vec![]));
    assert_eq!(roster.iter().count(), 0);
}

#[test]
fn fill_and_clear_preserve_local_rows() {
    let mut roster = AgentRoster::new();
    roster.set_local_agents(vec![(2, 1, "claude".to_string())]);
    // Daemon traffic must not wipe the local namespace...
    roster.fill_from_list(vec![]);
    assert!(roster.has_local(), "a fill says nothing about local panes");
    // ...and neither must a daemon death or detach.
    roster.clear();
    assert!(roster.has_local());
    // The local row itself is intact and still renders.
    assert_eq!(
        roster.summary_line(&|_: TmuxPaneId| true).as_deref(),
        Some("\u{1f465} 1~ working")
    );
}

#[test]
fn local_rows_render_detected_working_only() {
    let mut roster = AgentRoster::new();
    roster.set_local_agents(vec![(1, 1, "claude".to_string())]);
    let visible = |pane: TmuxPaneId| roster.local_seen(pane);
    let summary = roster.summary_line(&visible).unwrap();
    assert!(
        summary.contains("1~ working"),
        "scrape marker, working group: {summary}"
    );
    let tooltip = roster.tooltip_text(&visible).unwrap();
    assert!(
        tooltip.contains("claude · working · detected (local pane)"),
        "no synthetic number in the hover: {tooltip}"
    );
    assert!(
        tooltip.contains("local panes: detected working only"),
        "the honesty note is on the hover: {tooltip}"
    );
    let rows = roster.palette_rows(&visible);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].label,
        "claude: detected working (local pane; no hook states)"
    );
    assert_eq!(
        rows[0].action_id,
        format!("agent-roster-focus:{}", AgentRoster::local_pane_id(1, 1))
    );
    assert_eq!(rows[0].priority, 1, "detection is never an attention tier");
}

#[test]
fn poll_without_local_panes_prunes_the_namespace() {
    let mut wm = manager();
    let mut coordinator = RosterScanCoordinator::new();
    let window_id = WindowId::from(1u64);
    let ws = wm.windows.get_mut(&window_id).expect("test window");
    ws.tmux_state
        .agent_roster
        .set_local_agents(vec![(9, 9, "claude".to_string())]);
    // Default config has no AgentRoster widget and the palette is closed, so
    // the readers gate would stop the scan; enable the widget to reach the
    // prune path.
    enable_roster_widget(ws);
    assert!(coordinator.poll(&mut wm.windows));
    let ws = wm.windows.get(&window_id).expect("test window");
    assert!(
        !ws.tmux_state.agent_roster.has_local(),
        "nothing local: no synthetic row survives"
    );
    assert!(!coordinator.scan_in_flight(), "no worker for an empty scan");
}

/// With no reader (no AgentRoster widget, palette closed) the scan stops;
/// enabling the widget in one window unblocks the cycle. A prefilled local
/// row makes the resumed tick observable through the prune it runs.
#[test]
fn no_readers_stop_and_widget_enabled_resumes() {
    let mut wm = manager();
    let mut coordinator = RosterScanCoordinator::new();
    let window_id = WindowId::from(1u64);
    let ws = wm.windows.get_mut(&window_id).expect("test window");
    // Force the gate closed: the default config may ship the roster widget
    // enabled, which would make this window a reader from the start.
    ws.config.rcu(|old| {
        let mut new = (**old).clone();
        new.status_bar.status_bar_widgets.clear();
        std::sync::Arc::new(new)
    });
    assert!(
        !coordinator.poll(&mut wm.windows),
        "no readers: no scan cycle runs"
    );
    let ws = wm.windows.get_mut(&window_id).expect("test window");
    ws.tmux_state
        .agent_roster
        .set_local_agents(vec![(9, 9, "claude".to_string())]);
    enable_roster_widget(ws);
    assert!(
        coordinator.poll(&mut wm.windows),
        "the roster reader unblocks the prune tick"
    );
}

fn enable_roster_widget(ws: &mut WindowState) {
    ws.config.rcu(|old| {
        let mut new = (**old).clone();
        if !new
            .status_bar
            .status_bar_widgets
            .iter()
            .any(|w| w.id == WidgetId::AgentRoster)
        {
            new.status_bar
                .status_bar_widgets
                .push(crate::config::StatusBarWidgetConfig {
                    id: WidgetId::AgentRoster,
                    enabled: true,
                    section: crate::config::StatusBarSection::Left,
                    order: 0,
                    format: None,
                });
        }
        for w in &mut new.status_bar.status_bar_widgets {
            if w.id == WidgetId::AgentRoster {
                w.enabled = true;
            }
        }
        std::sync::Arc::new(new)
    });
}

/// The full poll cycle against a real local pane: a scan starts on the
/// first tick, lands off-loop, and a bare shell reports no agent. Bounded
/// wait — the worker is a process-table read, normally milliseconds.
#[test]
fn poll_lands_a_scan_and_a_bare_shell_reports_no_agent() {
    let mut wm = manager();
    let mut coordinator = RosterScanCoordinator::new();
    let window_id = WindowId::from(1u64);
    let ws = wm.windows.get_mut(&window_id).expect("test window");
    ws.new_tab_local();
    assert!(
        !ws.tab_manager.tabs().is_empty(),
        "test window has a local tab"
    );
    enable_roster_widget(ws);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let _ = coordinator.poll(&mut wm.windows);
        if !coordinator.scan_in_flight() {
            break;
        }
        assert!(Instant::now() < deadline, "the scan never landed");
        std::thread::sleep(Duration::from_millis(20));
    }
    let ws = wm.windows.get(&window_id).expect("test window");
    assert!(
        !ws.tmux_state.agent_roster.has_local(),
        "a bare shell is not an agent — detection must not invent rows"
    );
}

// ---- Adaptive scan cadence (ARC-013 remainder) -----------------------------
//
// Deterministic scheduling checks: the coordinator is wired to a scripted
// worker (the test holds the receiving end and answers every scan itself)
// and driven by injected instants, so no thread, clock, or sleep is involved.
// `poll_at` submits synchronously, so a scan is on the channel the moment it
// returns and a reply sent before the next tick is already landed for it.

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

type Windows = HashMap<WindowId, WindowState>;

const WINDOW: u64 = 1;

fn window() -> WindowId {
    WindowId::from(WINDOW)
}

/// A coordinator on a scripted worker, plus a window with one local pane and
/// the roster widget enabled. `t0` is the instant of the first tick.
fn scripted() -> (
    RosterScanCoordinator,
    mpsc::Receiver<Scan>,
    Windows,
    Instant,
) {
    let (tx, rx) = mpsc::sync_channel(16);
    let mut wm = manager();
    let ws = wm.windows.get_mut(&window()).expect("test window");
    ws.new_tab_local();
    enable_roster_widget(ws);
    (
        RosterScanCoordinator::with_worker(tx),
        rx,
        wm.windows,
        Instant::now(),
    )
}

/// The scan the coordinator just submitted (its submit is synchronous).
fn take_scan(rx: &mpsc::Receiver<Scan>) -> Scan {
    rx.try_recv().expect("a scan was submitted")
}

fn no_scan_submitted(rx: &mpsc::Receiver<Scan>) -> bool {
    matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty))
}

fn reply(scan: &Scan, outcome: ScanOutcome) {
    scan.result
        .send(outcome)
        .expect("the coordinator still holds the result receiver");
}

/// One tick: answer the scan in flight with `outcome`, then poll at `at` —
/// so on return `outcome` has landed and, when the deadline is due, the
/// next scan is out.
fn tick(
    coordinator: &mut RosterScanCoordinator,
    rx: &mpsc::Receiver<Scan>,
    windows: &mut Windows,
    at: Instant,
    outcome: ScanOutcome,
) {
    reply(&take_scan(rx), outcome);
    let _ = coordinator.poll_at(windows, at);
}

/// A result naming no agent: unchanged while the roster is empty.
fn nothing() -> ScanOutcome {
    ScanOutcome::Detections(Vec::new())
}

/// A result naming `kind` on the window's first pane.
fn agent_on_first_pane(windows: &Windows, kind: &str) -> ScanOutcome {
    let ws = &windows[&window()];
    let tab = &ws.tab_manager.tabs()[0];
    let pane = tab
        .pane_manager()
        .expect("a local tab has panes")
        .all_panes()[0]
        .id;
    ScanOutcome::Detections(vec![(window(), tab.id, pane, kind.to_string())])
}

fn has_local(windows: &Windows) -> bool {
    windows[&window()].tmux_state.agent_roster.has_local()
}

/// Drive the coordinator to the cap with unchanged results: leaves the
/// fourth scan in flight, the interval at 12s, and the next start armed
/// for `t0 + 33s`.
fn back_off_to_cap(
    coordinator: &mut RosterScanCoordinator,
    rx: &mpsc::Receiver<Scan>,
    windows: &mut Windows,
    t0: Instant,
) {
    let _ = coordinator.poll_at(windows, t0);
    tick(coordinator, rx, windows, t0 + s(3), nothing());
    tick(coordinator, rx, windows, t0 + s(9), nothing());
    tick(coordinator, rx, windows, t0 + s(21), nothing());
    assert_eq!(coordinator.scan_interval(), s(12), "at the cap");
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(33)));
}

#[test]
fn cadence_doubles_on_unchanged_and_caps_at_12s() {
    let mut cadence = ScanCadence::new();
    assert_eq!(cadence.interval(), s(3), "initial cadence");
    for expected in [6, 12, 12, 12] {
        cadence.record_unchanged();
        assert_eq!(cadence.interval(), s(expected));
    }
    cadence.reset();
    assert_eq!(cadence.interval(), s(3));
}

/// Start gaps run 3s, 6s, 12s, 12s: each deadline is armed with the cadence
/// in force at submit, and the result that lands moves the next one.
#[test]
fn coordinator_doubles_the_interval_on_unchanged_scans_up_to_the_cap() {
    let (mut coordinator, rx, mut windows, t0) = scripted();
    let _ = coordinator.poll_at(&mut windows, t0);
    assert!(
        coordinator.scan_in_flight(),
        "the first scan goes out at once"
    );
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(3)));

    tick(&mut coordinator, &rx, &mut windows, t0 + s(3), nothing());
    assert!(
        coordinator.scan_in_flight(),
        "the deadline tick submits the next scan"
    );
    assert_eq!(coordinator.scan_interval(), s(6), "one unchanged result");
    assert_eq!(
        coordinator.next_scan_at(),
        Some(t0 + s(9)),
        "armed with the doubled cadence"
    );

    // The result lands a second later; the deadline itself is what holds.
    tick(&mut coordinator, &rx, &mut windows, t0 + s(4), nothing());
    assert!(!coordinator.scan_in_flight());
    assert_eq!(coordinator.scan_interval(), s(12));
    let _ = coordinator.poll_at(&mut windows, t0 + s(8));
    assert!(
        no_scan_submitted(&rx),
        "no scan before the doubled deadline"
    );
    let _ = coordinator.poll_at(&mut windows, t0 + s(9));
    assert!(coordinator.scan_in_flight(), "the deadline tick submits");
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(21)), "a 12s gap");

    tick(&mut coordinator, &rx, &mut windows, t0 + s(21), nothing());
    assert_eq!(coordinator.scan_interval(), s(12), "capped");
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(33)));
}

#[test]
fn a_changed_result_resets_the_interval_to_base() {
    let (mut coordinator, rx, mut windows, t0) = scripted();
    back_off_to_cap(&mut coordinator, &rx, &mut windows, t0);

    // An agent appears on the pane: this result changes the roster.
    let appeared = agent_on_first_pane(&windows, "claude");
    tick(&mut coordinator, &rx, &mut windows, t0 + s(33), appeared);
    assert!(has_local(&windows), "the agent is on the roster");
    assert_eq!(coordinator.scan_interval(), s(3), "a change resets");
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(36)));
}

#[test]
fn readers_returning_reset_the_interval_to_base() {
    let (mut coordinator, rx, mut windows, t0) = scripted();
    back_off_to_cap(&mut coordinator, &rx, &mut windows, t0);

    // The widget is switched off: nobody reads the roster, scanning stops
    // and the backoff is void.
    set_roster_widget(&mut windows, false);
    let _ = coordinator.poll_at(&mut windows, t0 + s(34));
    assert!(!coordinator.scan_in_flight());
    assert_eq!(coordinator.next_scan_at(), None);
    drop(take_scan(&rx)); // the scan the readers-away tick abandoned

    // The palette opens (it reads the roster even with the widget off): the
    // very next tick scans, at the base cadence.
    windows
        .get_mut(&window())
        .expect("test window")
        .overlay_ui
        .command_palette
        .visible = true;
    let _ = coordinator.poll_at(&mut windows, t0 + s(35));
    assert!(
        coordinator.scan_in_flight(),
        "a scan goes out on the first tick back"
    );
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(38)));

    tick(&mut coordinator, &rx, &mut windows, t0 + s(38), nothing());
    assert_eq!(
        coordinator.scan_interval(),
        s(6),
        "one doubling from base, not the cap the absence left off at"
    );
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(44)));
}

#[test]
fn a_new_local_pane_pulls_the_next_scan_in_to_base() {
    let (mut coordinator, rx, mut windows, t0) = scripted();
    back_off_to_cap(&mut coordinator, &rx, &mut windows, t0);
    tick(&mut coordinator, &rx, &mut windows, t0 + s(22), nothing());
    assert!(!coordinator.scan_in_flight());
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(33)));

    // A pane is added mid-interval: its agent must not wait out the 12s
    // deadline the old pane set earned.
    windows
        .get_mut(&window())
        .expect("test window")
        .new_tab_local();
    let _ = coordinator.poll_at(&mut windows, t0 + s(25));
    assert!(no_scan_submitted(&rx), "not before the base cadence");
    assert_eq!(coordinator.scan_interval(), s(3));
    assert_eq!(
        coordinator.next_scan_at(),
        Some(t0 + s(28)),
        "pulled in from t0+33"
    );
    let _ = coordinator.poll_at(&mut windows, t0 + s(28));
    assert!(
        coordinator.scan_in_flight(),
        "the pulled-in deadline submits"
    );
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(31)));
}

#[test]
fn an_unreadable_process_table_is_not_an_unchanged_result() {
    let (mut coordinator, rx, mut windows, t0) = scripted();
    let _ = coordinator.poll_at(&mut windows, t0);
    let claude = agent_on_first_pane(&windows, "claude");
    tick(&mut coordinator, &rx, &mut windows, t0 + s(3), claude);
    assert!(has_local(&windows));
    let claude_again = agent_on_first_pane(&windows, "claude");
    tick(&mut coordinator, &rx, &mut windows, t0 + s(6), claude_again);
    assert_eq!(coordinator.scan_interval(), s(6));

    // The next scan cannot read the process table: the rows it could not
    // verify stay, and the cadence neither doubles (not an unchanged result)
    // nor resets (not a change either).
    tick(
        &mut coordinator,
        &rx,
        &mut windows,
        t0 + s(12),
        ScanOutcome::Unreadable,
    );
    assert!(
        has_local(&windows),
        "a failed read is not the agent exiting"
    );
    assert_eq!(coordinator.scan_interval(), s(6), "held");
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(18)));

    // A real "gone" from a readable table still clears the row and resets.
    tick(&mut coordinator, &rx, &mut windows, t0 + s(18), nothing());
    assert!(!has_local(&windows));
    assert_eq!(coordinator.scan_interval(), s(3), "a change resets");
}

#[test]
fn a_worker_that_dies_without_sending_is_not_an_unchanged_result() {
    let (mut coordinator, rx, mut windows, t0) = scripted();
    let _ = coordinator.poll_at(&mut windows, t0);
    tick(&mut coordinator, &rx, &mut windows, t0 + s(3), nothing());
    assert_eq!(coordinator.scan_interval(), s(6));

    // The worker takes the second scan and dies without answering: its reply
    // channel drops with the scan.
    drop(take_scan(&rx));
    let _ = coordinator.poll_at(&mut windows, t0 + s(9));
    assert_eq!(
        coordinator.scan_interval(),
        s(6),
        "a lost scan neither doubles nor resets"
    );
    assert!(coordinator.scan_in_flight(), "the next scan still goes out");
    assert_eq!(coordinator.next_scan_at(), Some(t0 + s(15)));
}

fn set_roster_widget(windows: &mut Windows, enabled: bool) {
    let ws = windows.get_mut(&window()).expect("test window");
    ws.config.rcu(|old| {
        let mut new = (**old).clone();
        for w in &mut new.status_bar.status_bar_widgets {
            if w.id == WidgetId::AgentRoster {
                w.enabled = enabled;
            }
        }
        Arc::new(new)
    });
}

#[test]
fn focus_resolves_a_live_local_pane_and_rejects_a_stale_one() {
    let mut ws = super::mux::tests::manners_state();
    ws.new_tab_local();
    let tab_id = ws.tab_manager.tabs()[0].id;
    let pane_id = ws.tab_manager.tabs()[0]
        .pane_manager()
        .expect("a local tab has panes")
        .all_panes()[0]
        .id;
    let synthetic = AgentRoster::local_pane_id(tab_id, pane_id);
    assert!(focus_local_roster_pane(&mut ws, synthetic));
    assert_eq!(ws.tab_manager.active_tab().map(|t| t.id), Some(tab_id));
    assert_eq!(
        ws.tab_manager
            .active_tab()
            .and_then(|t| t.pane_manager())
            .and_then(|pm| pm.focused_pane_id()),
        Some(pane_id)
    );
    assert!(
        !focus_local_roster_pane(&mut ws, AgentRoster::local_pane_id(999, 999)),
        "a stale row resolves to nothing and the caller logs a no-op"
    );
}
