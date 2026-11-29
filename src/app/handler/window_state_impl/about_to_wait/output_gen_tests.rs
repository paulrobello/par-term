//! Which terminals the idle-quiesce output observation reads. A window
//! quiesces 60 s after its last input unless some terminal's output
//! generation keeps advancing, and output is also what ends a quiesce, so a
//! terminal this observation skips is a pane whose stream can go undrawn.

use super::collect_output_gens;
use crate::app::window_state::WindowState;
use crate::app::window_state::idle_state::IdleState;
use crate::config::Config;
use crate::pane::{Pane, PaneBounds, PaneId, PaneNode, SplitDirection};
use crate::tab::Tab;
use par_term_terminal::TerminalManager;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use tokio::sync::RwLock;

fn stub(id: PaneId) -> Pane {
    Pane::new_wrapping_terminal(
        id,
        Arc::new(RwLock::new(
            TerminalManager::new_with_scrollback(20, 5, 0).expect("terminal"),
        )),
        None,
        Arc::new(AtomicBool::new(false)),
    )
}

/// Panes 1 | 2 over 800x400, focused on 1.
fn window() -> WindowState {
    let runtime = Arc::new(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime"),
    );
    let mut ws = WindowState::new(Config::default(), runtime);
    let mut tab = Tab::new_stub(1, 1);
    let pm = tab.pane_manager_mut().expect("pane manager");
    pm.set_root(PaneNode::split(
        SplitDirection::Vertical,
        0.5,
        PaneNode::leaf(stub(1)),
        PaneNode::leaf(stub(2)),
    ));
    pm.focus_pane(1);
    pm.set_bounds(PaneBounds::new(0.0, 0.0, 800.0, 400.0));
    ws.tab_manager.push_tab_for_test(tab);
    ws
}

/// One read's worth of output delivered to pane `id`.
fn feed(ws: &WindowState, id: PaneId) {
    let pane = ws
        .tab_manager
        .active_tab()
        .and_then(|t| t.pane_manager())
        .and_then(|pm| pm.get_pane(id))
        .expect("pane");
    pane.terminal
        .try_read()
        .expect("terminal lock")
        .process_data(b"line\r\n");
}

/// The idle state as `about_to_wait` leaves it after an iteration that saw
/// no output: every readable terminal's generation taken as the baseline.
fn baseline(ws: &WindowState) -> IdleState {
    let mut idle = IdleState::new(Instant::now());
    idle.set_output_baseline(collect_output_gens(ws));
    idle
}

fn focused(ws: &WindowState) -> Option<PaneId> {
    ws.tab_manager
        .active_tab()
        .and_then(|t| t.focused_pane_id())
}

#[test]
fn output_in_an_unfocused_pane_is_output() {
    let ws = window();
    assert_eq!(focused(&ws), Some(1));
    let idle = baseline(&ws);

    feed(&ws, 2);

    assert!(
        idle.output_surpassed(&collect_output_gens(&ws)),
        "pane 2 streamed while pane 1 had focus; the quiesce logic must see that output"
    );
}

#[test]
fn output_in_the_focused_pane_is_output() {
    let ws = window();
    let idle = baseline(&ws);

    feed(&ws, 1);

    assert!(idle.output_surpassed(&collect_output_gens(&ws)));
}

#[test]
fn a_pane_that_closes_cannot_mask_output_in_the_panes_left() {
    let mut ws = window();
    for _ in 0..5 {
        feed(&ws, 1);
    }
    let idle = baseline(&ws);

    let last_pane = ws
        .tab_manager
        .active_tab_mut()
        .and_then(|t| t.pane_manager_mut())
        .expect("pane manager")
        .close_pane(1);
    assert!(!last_pane);
    assert_eq!(focused(&ws), Some(2));
    feed(&ws, 2);

    assert!(
        idle.output_surpassed(&collect_output_gens(&ws)),
        "pane 1 carried the larger generation when it closed; pane 2's output must still be seen"
    );
}

#[test]
fn a_quiet_window_reports_no_output() {
    let ws = window();
    let idle = baseline(&ws);

    assert!(!idle.output_surpassed(&collect_output_gens(&ws)));
}
