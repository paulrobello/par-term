//! Poller pause/resume and time-format cache tests for the status bar
//! (ARC-014, QA-008). A separate file so the items after it (`impl Default`,
//! `impl Drop`) do not trip clippy's `items_after_test_module` lint.

use super::*;
use crate::config::WidgetId;

/// ARC-014: a hidden bar must pause/resume its background pollers through
/// `should_hide`/`resume_bar_pollers`. Default config hides the bar in
/// fullscreen (`status_bar_auto_hide_fullscreen` defaults to true).
#[test]
fn hidden_bar_pauses_pollers_and_visible_path_resumes_them() {
    let mut ui = StatusBarUI::new();
    let mut config = Config::default();
    config.status_bar.status_bar_enabled = true;
    config
        .status_bar
        .status_bar_widgets
        .retain_mut(|w| w.id == WidgetId::GitBranch);

    ui.sync_monitor_state(&config);
    assert!(
        ui.git_poller.is_running(),
        "git poller starts for the widget"
    );

    assert!(
        ui.should_hide(&config, true),
        "default config auto-hides in fullscreen"
    );
    assert!(!ui.git_poller.is_running(), "hidden bar pauses the poller");

    ui.resume_bar_pollers(&config);
    assert!(
        ui.git_poller.is_running(),
        "visible path resumes the poller"
    );
}

/// QA-008: the configured time format is validated on change only; an
/// invalid value keeps falling back to the previous known-good string,
/// and repeating the same value never re-runs the validation.
#[test]
fn time_format_cache_validates_only_on_change() {
    let mut ui = StatusBarUI::new();
    ui.note_time_format("%H:%M");
    assert_eq!(ui.last_valid_time_format, "%H:%M");

    // Unchanged valid value: no-op (a re-validation would be invisible
    // here, but the same path must keep the fallback intact below).
    ui.note_time_format("%H:%M");
    assert_eq!(ui.last_valid_time_format, "%H:%M");

    // Invalid value: keeps the previous known-good format.
    ui.note_time_format("");
    assert_eq!(ui.last_valid_time_format, "%H:%M");

    // Repeating the invalid value is a no-op as well.
    ui.note_time_format("");
    assert_eq!(ui.last_valid_time_format, "%H:%M");

    // A new valid value refreshes the known-good string.
    ui.note_time_format("%Y");
    assert_eq!(ui.last_valid_time_format, "%Y");
}
