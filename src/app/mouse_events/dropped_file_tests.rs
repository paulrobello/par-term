//! File-drop focus: the pane under the drop point becomes the focused pane.

use crate::app::window_state::WindowState;
use crate::config::Config;
use crate::pane::{Pane, PaneBounds, PaneNode, SplitDirection};
use crate::tab::Tab;
use par_term_terminal::TerminalManager;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tokio::sync::RwLock;

fn stub(id: crate::pane::PaneId) -> Pane {
    Pane::new_wrapping_terminal(
        id,
        Arc::new(RwLock::new(
            TerminalManager::new_with_scrollback(20, 5, 0).expect("terminal"),
        )),
        None,
        Arc::new(AtomicBool::new(false)),
    )
}

fn window_state() -> (WindowState, Arc<tokio::runtime::Runtime>) {
    let runtime = Arc::new(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime"),
    );
    let ws = WindowState::new(Config::default(), Arc::clone(&runtime));
    (ws, runtime)
}

/// Panes 1 | 2 over 800x400 (1 at x < 400), focused on 1. The last
/// `CursorMoved` position sits inside pane 1, where the pointer was before
/// it left for another app and came back dragging a file.
fn window() -> WindowState {
    let (mut ws, _runtime) = window_state();
    let mut tab = Tab::new_stub(1, 1);
    let pm = tab.pane_manager_mut().expect("pm");
    pm.set_root(PaneNode::split(
        SplitDirection::Vertical,
        0.5,
        PaneNode::leaf(stub(1)),
        PaneNode::leaf(stub(2)),
    ));
    pm.focus_pane(1);
    pm.set_bounds(PaneBounds::new(0.0, 0.0, 800.0, 400.0));
    tab.active_mouse_mut().position = (100.0, 200.0);
    ws.tab_manager.push_tab_for_test(tab);
    ws
}

fn focused(ws: &WindowState) -> Option<crate::pane::PaneId> {
    ws.tab_manager
        .active_tab()
        .and_then(|t| t.focused_pane_id())
}

/// The drop point picks the pane, never the stale `CursorMoved` position.
#[test]
fn a_drop_on_a_non_focused_pane_focuses_that_pane() {
    let mut ws = window();
    assert_eq!(focused(&ws), Some(1));
    ws.focus_dropped_file_pane(Some((600.0, 200.0)));
    assert_eq!(focused(&ws), Some(2), "the pane under the drop point");
}

/// Nothing gates the focus step on a split: on a one-pane tab the drop still
/// runs it for the lone pane, which leaves focus where it was.
#[test]
fn a_drop_on_a_one_pane_tab_still_runs_the_focus_step() {
    let (mut ws, _runtime) = window_state();
    let mut tab = Tab::new_stub(1, 1);
    let pm = tab.pane_manager_mut().expect("pm");
    pm.set_root(PaneNode::leaf(stub(1)));
    pm.set_bounds(PaneBounds::new(0.0, 0.0, 800.0, 400.0));
    ws.tab_manager.push_tab_for_test(tab);
    assert!(
        !ws.tab_manager
            .active_tab()
            .expect("active tab")
            .has_multiple_panes()
    );
    assert_eq!(focused(&ws), Some(1));
    ws.focus_state.needs_redraw = false;

    ws.focus_dropped_file_pane(Some((100.0, 200.0)));
    assert_eq!(focused(&ws), Some(1), "focus stays on the lone pane");
    assert!(ws.focus_state.needs_redraw, "the focus step ran");
}

/// Through the real entry point: with no window to read the pointer from
/// (headless), the drop falls back to the pane's last `CursorMoved` position
/// and focuses the pane there before routing the path.
#[test]
fn a_drop_without_a_window_focuses_the_pane_at_the_last_cursor_position() {
    let mut ws = window();
    ws.tab_manager
        .active_tab_mut()
        .expect("active tab")
        .active_mouse_mut()
        .position = (600.0, 200.0);
    ws.handle_dropped_file(PathBuf::from("/tmp/dropped-file.txt"));
    assert_eq!(focused(&ws), Some(2));
}
