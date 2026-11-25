//! The generation-gated notification poll (kanban SEC-023).
//!
//! `TerminalManager::poll_notifications_and_budget_events` must return early,
//! without the core terminal lock, while a terminal's update generation is
//! unchanged, and must still deliver everything queued since the last poll the
//! first time it runs after output.

use par_term_terminal::TerminalManager;

/// A queued OSC 9/777 notification is returned by the first poll after the
/// output that created it, and not a second time.
#[test]
fn poll_delivers_a_queued_notification_once() {
    let manager = TerminalManager::new(80, 24).unwrap();
    manager.process_data(b"\x1b]777;notify;Title;Body\x07");

    let (notifications, _) = manager.poll_notifications_and_budget_events();
    assert_eq!(notifications.len(), 1, "one notification expected");
    assert_eq!(notifications[0].title, "Title");
    assert_eq!(notifications[0].message, "Body");

    let (again, _) = manager.poll_notifications_and_budget_events();
    assert!(
        again.is_empty(),
        "the notification must be drained by the first poll"
    );
}

/// Notifications from several writes arrive in order on one poll.
#[test]
fn poll_keeps_the_order_of_notifications_across_writes() {
    let manager = TerminalManager::new(80, 24).unwrap();
    for n in 1..=5 {
        manager.process_data(format!("\x1b]777;notify;T{n};B{n}\x07").as_bytes());
    }

    let (notifications, _) = manager.poll_notifications_and_budget_events();
    let titles: Vec<String> = notifications.iter().map(|n| n.title.clone()).collect();
    assert_eq!(titles, ["T1", "T2", "T3", "T4", "T5"]);
}

/// A poll right after a notification-generating write, then another write:
/// the second poll sees the new generation and delivers the new notification.
#[test]
fn poll_notices_output_that_arrives_after_an_earlier_poll() {
    let manager = TerminalManager::new(80, 24).unwrap();
    manager.process_data(b"\x1b]777;notify;First;one\x07");
    let (first, _) = manager.poll_notifications_and_budget_events();
    assert_eq!(first.len(), 1);

    manager.process_data(b"\x1b]777;notify;Second;two\x07");
    let (second, _) = manager.poll_notifications_and_budget_events();
    assert_eq!(second.len(), 1, "the second notification must be delivered");
    assert_eq!(second[0].title, "Second");
}

/// The early return is what makes an idle poll cheap. An idle poll costs one
/// session lock and a generation compare; this pins that the generation stamp
/// does not drift while the terminal is idle, so the skip stays in effect
/// across many iterations rather than decaying into a poll every time.
#[test]
fn idle_polls_stay_skipped_while_no_output_arrives() {
    let manager = TerminalManager::new(80, 24).unwrap();
    let _ = manager.poll_notifications_and_budget_events();
    let generation_after_first_poll = manager.update_generation();

    for _ in 0..1_000 {
        let (notifications, refusals) = manager.poll_notifications_and_budget_events();
        assert!(notifications.is_empty() && refusals.is_empty());
    }
    assert_eq!(
        manager.update_generation(),
        generation_after_first_poll,
        "polling must not itself advance the generation"
    );
}
