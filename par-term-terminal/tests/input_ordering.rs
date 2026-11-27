//! Pins input ordering at the tty: bytes enqueued before a paste reach the
//! child in queue order. The core 0.91.0 input queue made every input path
//! enqueue FIFO; a drain arm that bypasses the queue (direct `get_writer`
//! writes) reorders a paste ahead of keystrokes queued just before it.

use par_term_terminal::TerminalManager;

/// How often the echo poll re-reads the tty — the same interval the root
/// crate's canonical `wait_until` test seam uses (QA-110).
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// Wall-clock cap on waiting for the child's echo.
const ECHO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Wait for `cond` to hold, up to [`ECHO_TIMEOUT`].
///
/// Returns whether it held, so callers assert on the result — the same shape
/// as the root crate's `wait_until` seam (`tests/scripting/main.rs`), which
/// is `pub(crate)` there and cannot be imported across crates.
fn wait_until(mut cond: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + ECHO_TIMEOUT;
    loop {
        if cond() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

#[ignore = "requires a real PTY"]
#[test]
fn paste_after_queued_bytes_arrives_in_order() {
    let mut manager = TerminalManager::new(80, 24).expect("terminal manager");
    manager
        .spawn_custom_shell("/bin/cat")
        .expect("spawn echo child");

    manager
        .enqueue_input(b"FIRST".to_vec())
        .expect("enqueue bytes");
    manager
        .enqueue_paste("SECOND".to_string(), 0)
        .expect("enqueue paste");

    // cat echoes what it receives; the child's echo order is the tty order.
    assert!(
        wait_until(|| manager.export_text().contains("FIRSTSECOND")),
        "tty received bytes out of order (expected FIRSTSECOND, saw {:?})",
        manager.export_text()
    );
}
