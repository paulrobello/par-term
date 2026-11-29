//! What a frame's egui closure captures for the tab bar's move-tab menu. The
//! closure cannot borrow the window state, so the candidate list used to be
//! copied on every frame (ARC-017); a frame now shares the list the window
//! manager refreshes.

use super::tab_context;
use crate::app::window_state::WindowState;
use crate::config::Config;
use std::sync::Arc;
use winit::window::WindowId;

#[test]
fn a_frame_shares_the_move_tab_candidates_instead_of_copying_them() {
    let runtime = Arc::new(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime"),
    );
    let mut ws = WindowState::new(Config::default(), runtime);
    let candidates: Arc<[(WindowId, String)]> =
        vec![(WindowId::from(42u64), "Window 2 - logs".to_string())].into();
    ws.overlay_ui.move_tab_candidates = Arc::clone(&candidates);

    let frame = tab_context(&ws);

    assert!(Arc::ptr_eq(&frame.move_candidates, &candidates));
    assert_eq!(frame.move_candidates.len(), 1);
}
