//! The core 0.99.0 exit callback reaches par-term as `TerminalManager::exit_notify`.
//!
//! Integration test against a real PTY: a child that exits on its own must
//! be observed within a generous test-local deadline (load-flake rules: the
//! deadline belongs to the test, not to any production timeout) — through
//! the exit-callback wake or through `poll_liveness`, which is how Windows
//! observes it: ConPTY holds the master open until the pseudoconsole is
//! dropped, so no reader EOF arrives after a natural child exit.

use par_term_terminal::TerminalManager;
use std::time::Duration;

#[test]
fn exit_notify_fires_when_child_exits() {
    let mut mgr = TerminalManager::new(80, 24).expect("terminal manager");
    // An instant natural exit on each platform; `true` has no Windows binary.
    #[cfg(windows)]
    mgr.spawn_custom_shell_with_args("cmd.exe", &["/c".to_string(), "exit".to_string()])
        .expect("spawn cmd /c exit");
    #[cfg(not(windows))]
    mgr.spawn_custom_shell("true").expect("spawn true(1)");
    let notify = mgr.exit_notify();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("tokio runtime");
    rt.block_on(async {
        // Mirror production: the notify accelerates death detection where
        // the reader delivers EOF; the liveness poll observes the exit
        // where it does not (Windows ConPTY). Either observation ends it.
        let poll = async {
            loop {
                if !mgr.poll_liveness() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::time::timeout(
            Duration::from_secs(15),
            async {
                tokio::select! {
                    _ = notify.notified() => {}
                    _ = poll => {}
                }
            },
        )
        .await
        .expect("child's exit observed within 15s (exit callback or liveness poll)");
    });
}
