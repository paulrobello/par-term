//! The core 0.99.0 exit callback reaches par-term as `TerminalManager::exit_notify`.
//!
//! Integration test against a real PTY: a child that exits on its own must
//! fire the wake handle within a generous test-local deadline (load-flake
//! rules: the deadline belongs to the test, not to any production timeout).

use par_term_terminal::TerminalManager;
use std::time::Duration;

#[test]
fn exit_notify_fires_when_child_exits() {
    let mut mgr = TerminalManager::new(80, 24).expect("terminal manager");
    mgr.spawn_custom_shell("true").expect("spawn true(1)");
    let notify = mgr.exit_notify();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("tokio runtime");
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(15), notify.notified())
            .await
            .expect("exit notify fires within 15s of the child's exit");
    });
}
