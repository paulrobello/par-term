//! Pins input ordering at the tty: bytes enqueued before a paste reach the
//! child in queue order. The core 0.91.0 input queue made every input path
//! enqueue FIFO; a drain arm that bypasses the queue (direct `get_writer`
//! writes) reorders a paste ahead of keystrokes queued just before it.

use par_term_terminal::TerminalManager;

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
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut seen = String::new();
    while std::time::Instant::now() < deadline {
        seen = manager.export_text();
        if seen.contains("FIRSTSECOND") {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    panic!("tty received bytes out of order (expected FIRSTSECOND, saw {seen:?})");
}
