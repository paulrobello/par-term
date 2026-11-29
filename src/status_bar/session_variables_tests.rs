//! The status bar's copy of the session variables. A frame's egui closure
//! needs an owned copy, so one taken per frame is churn (ARC-017); the bar
//! keeps its copy and takes a new one only when the variables change.

use super::StatusBarUI;
use crate::badge::SessionVariables;
use std::sync::Arc;

#[test]
fn unchanged_variables_are_shared_between_frames_not_copied() {
    let mut bar = StatusBarUI::new();
    let live = SessionVariables::new();

    let first = bar.session_variables(&live);
    let second = bar.session_variables(&live);

    assert!(
        Arc::ptr_eq(&first, &second),
        "unchanged variables must not be copied again for the next frame"
    );
    assert_eq!(*second, live);
}

#[test]
fn changed_variables_are_copied_and_reach_the_next_frame() {
    let mut bar = StatusBarUI::new();
    let mut live = SessionVariables::new();
    let before = bar.session_variables(&live);

    live.set_path("/tmp/other".to_string());
    live.set_custom("branch", "main".to_string());
    let after = bar.session_variables(&live);

    assert!(!Arc::ptr_eq(&before, &after));
    assert_eq!(*after, live);
    assert_eq!(after.path, "/tmp/other");
    assert_eq!(after.custom.get("branch").map(String::as_str), Some("main"));
}
