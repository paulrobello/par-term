//! Delivery gating and bounded logging for notifications (SEC-013).
//!
//! Everything a notification carries is remote-supplied, so both what
//! reaches the desktop and what reaches the debug log is bounded here.
//! The delivery functions that consume this live in [`super::notifications`].

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Maximum title characters kept on an incoming notification (SEC-013).
/// Longer payloads are truncated before display, delivery, and logging.
pub(super) const MAX_TITLE_CHARS: usize = 128;

/// Maximum message characters kept on an incoming notification (SEC-013).
pub(super) const MAX_MESSAGE_CHARS: usize = 1024;

/// Desktop notifications delivered per rolling one-second window (SEC-013).
/// A remote program looping OSC 99 cannot exceed this, whatever it sends.
const MAX_NOTIFICATIONS_PER_WINDOW: usize = 10;

/// Rolling window for the delivery rate limit; also the window below which
/// an identical (title, message) pair is suppressed as a duplicate.
const NOTIFICATION_RATE_WINDOW: Duration = Duration::from_secs(1);

/// Truncate to at most `max` characters, appending a single-character
/// ellipsis when the text was cut (SEC-013 length cap).
pub(super) fn truncate_ellipsized(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Process-global delivery gate for desktop notifications (SEC-013): a
/// sliding-window rate limit plus dedupe of identical content, so a remote
/// program looping OSC 99 cannot storm the notification center, the
/// platform layer, or the log. Process-global rather than per-window
/// because the storm vector is cross-window by nature.
#[derive(Default)]
pub(super) struct DeliveryGate {
    /// Delivery times inside the current rate window.
    recent: VecDeque<Instant>,
    /// Fingerprint of the last delivered (title, message) and when.
    last: Option<(u64, Instant)>,
    /// Deliveries suppressed by the rate limit, for the rate-limited warn.
    dropped: u64,
}

impl DeliveryGate {
    /// Returns `true` when the notification may be delivered to the
    /// platform layer. Rate-limited drops warn once per power-of-two
    /// occurrence so a flood cannot flood the log either.
    pub(super) fn allow(&mut self, title: &str, message: &str) -> bool {
        let now = Instant::now();
        self.recent
            .retain(|at| now.duration_since(*at) < NOTIFICATION_RATE_WINDOW);

        let mut hasher = DefaultHasher::new();
        title.hash(&mut hasher);
        message.hash(&mut hasher);
        let fingerprint = hasher.finish();

        if self.recent.len() >= MAX_NOTIFICATIONS_PER_WINDOW {
            self.dropped += 1;
            if self.dropped == 1 || self.dropped.is_power_of_two() {
                log::warn!(
                    "Notification rate limit hit ({} per {:?}); {} deliveries \
                     dropped total",
                    MAX_NOTIFICATIONS_PER_WINDOW,
                    NOTIFICATION_RATE_WINDOW,
                    self.dropped
                );
            }
            return false;
        }
        if let Some((last_fp, at)) = self.last
            && last_fp == fingerprint
            && now.duration_since(at) < NOTIFICATION_RATE_WINDOW
        {
            log::debug!(
                "Suppressing duplicate notification within {:?}",
                NOTIFICATION_RATE_WINDOW
            );
            return false;
        }

        self.recent.push_back(now);
        self.last = Some((fingerprint, now));
        true
    }
}

/// Shared gate instance, created on first use.
pub(super) fn delivery_gate() -> &'static Mutex<DeliveryGate> {
    static GATE: OnceLock<Mutex<DeliveryGate>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(DeliveryGate::default()))
}

#[derive(Default)]
struct MetadataLogGate {
    recent: VecDeque<Instant>,
}

impl MetadataLogGate {
    fn allow_at(&mut self, now: Instant) -> bool {
        self.recent
            .retain(|at| now.duration_since(*at) < NOTIFICATION_RATE_WINDOW);
        if self.recent.len() >= MAX_NOTIFICATIONS_PER_WINDOW {
            return false;
        }
        self.recent.push_back(now);
        true
    }
}

/// Log one notification at `info` as bounded metadata only: the title is
/// escaped with `{:?}` (control characters cannot forge additional log
/// lines, and a remote title cannot imitate audit records), and the message
/// is named by its length, never written verbatim at any log level.
/// Logging has its own rate budget independent of desktop delivery and focus.
pub(super) fn log_notification_metadata(origin: &str, title: &str, message: &str) {
    static LOG_GATE: OnceLock<Mutex<MetadataLogGate>> = OnceLock::new();
    if !LOG_GATE
        .get_or_init(|| Mutex::new(MetadataLogGate::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .allow_at(Instant::now())
    {
        return;
    }
    if !title.is_empty() {
        log::info!(
            "Notification: origin={} title={:?} title_chars={} message_bytes={}",
            origin,
            title,
            title.chars().count(),
            message.len()
        );
    } else {
        log::info!(
            "Notification: origin={} (no title) message_bytes={}",
            origin,
            message.len()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DeliveryGate, MAX_MESSAGE_CHARS, MAX_NOTIFICATIONS_PER_WINDOW, MAX_TITLE_CHARS,
        truncate_ellipsized,
    };

    #[test]
    fn metadata_log_budget_is_bounded_and_recovers_at_window_boundary() {
        let now = std::time::Instant::now();
        let mut gate = super::MetadataLogGate::default();
        for _ in 0..MAX_NOTIFICATIONS_PER_WINDOW {
            assert!(gate.allow_at(now));
        }
        for _ in 0..1000 {
            assert!(!gate.allow_at(now));
        }
        assert_eq!(gate.recent.len(), MAX_NOTIFICATIONS_PER_WINDOW);
        assert!(gate.allow_at(now + super::NOTIFICATION_RATE_WINDOW));
    }

    #[test]
    fn metadata_budget_does_not_depend_on_desktop_delivery() {
        let now = std::time::Instant::now();
        let mut metadata = super::MetadataLogGate::default();
        for _ in 0..MAX_NOTIFICATIONS_PER_WINDOW {
            assert!(metadata.allow_at(now));
        }
        let mut desktop = DeliveryGate::default();
        assert!(desktop.allow("title", "body"));
        assert!(!metadata.allow_at(now));
    }

    #[test]
    fn truncation_leaves_short_text_untouched() {
        assert_eq!(truncate_ellipsized("hello", 128), "hello");
    }

    #[test]
    fn truncation_cuts_and_marks_long_text() {
        let long = "x".repeat(500);
        let cut = truncate_ellipsized(&long, MAX_TITLE_CHARS);
        assert_eq!(cut.chars().count(), MAX_TITLE_CHARS);
        assert!(cut.ends_with('…'));
        // The untruncated tail must be gone.
        assert!(!cut.contains(&"x".repeat(400)));
    }

    #[test]
    fn truncation_stays_on_char_boundaries() {
        // Multibyte characters must not be split mid-codepoint.
        let multi = "é".repeat(300);
        let cut = truncate_ellipsized(&multi, 10);
        assert_eq!(cut.chars().count(), 10);
        assert!(cut.ends_with('…'));
        let emoji = "🎯".repeat(50);
        assert_eq!(truncate_ellipsized(&emoji, 4).chars().count(), 4);
    }

    #[test]
    fn gate_admits_up_to_the_rate_limit() {
        let mut gate = DeliveryGate::default();
        for i in 0..MAX_NOTIFICATIONS_PER_WINDOW {
            assert!(
                gate.allow("t", &format!("distinct message {i}")),
                "delivery {i} within the window should pass"
            );
        }
        assert!(
            !gate.allow("t", "one past the limit"),
            "delivery past the window cap must drop"
        );
    }

    #[test]
    fn gate_suppresses_identical_content_within_the_window() {
        let mut gate = DeliveryGate::default();
        assert!(gate.allow("same title", "same body"));
        assert!(
            !gate.allow("same title", "same body"),
            "duplicate within the window must drop"
        );
        assert!(
            gate.allow("same title", "different body"),
            "changed content is not a duplicate"
        );
    }

    #[test]
    fn message_cap_bounds_flood_payloads() {
        let flood = "A".repeat(100_000);
        let cut = truncate_ellipsized(&flood, MAX_MESSAGE_CHARS);
        assert_eq!(cut.chars().count(), MAX_MESSAGE_CHARS);
    }
}
