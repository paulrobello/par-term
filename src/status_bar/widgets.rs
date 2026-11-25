//! Widget text generation and layout helpers for the status bar.
//!
//! Each [`WidgetId`] variant maps to a function that produces a display string
//! from the current [`WidgetContext`].  An optional format-override string
//! supports `\(variable)` interpolation.

use crate::badge::SessionVariables;
use crate::config::{StatusBarSection, StatusBarWidgetConfig, WidgetId};
use crate::status_bar::system_monitor::{SystemMonitorData, format_bytes_per_sec, format_memory};

/// Runtime context passed to widget text generators.
#[derive(Debug, Clone)]
pub struct WidgetContext {
    /// Session variables (hostname, username, path, bell count, etc.)
    pub session_vars: SessionVariables,
    /// Latest system monitor snapshot
    pub system_data: SystemMonitorData,
    /// Current git branch (if known)
    pub git_branch: Option<String>,
    /// Commits ahead of upstream
    pub git_ahead: u32,
    /// Commits behind upstream
    pub git_behind: u32,
    /// Whether the working tree has uncommitted changes
    pub git_dirty: bool,
    /// Whether to show ahead/behind/dirty in the git widget
    pub git_show_status: bool,
    /// Time format string (jiff strtime syntax)
    pub time_format: String,
    /// Available update version string (e.g., "0.20.0"), None if up-to-date
    pub update_available_version: Option<String>,
    /// Free-space percentage on the monitored disk (0.0–100.0)
    pub disk_free_percent: f32,
    /// Free bytes on the monitored disk
    pub disk_free_bytes: u64,
    /// Total bytes on the monitored disk
    pub disk_total_bytes: u64,
    /// Agent-usage summary line; `None` when nothing is displayable, which
    /// self-hides the widget (empty text is skipped by the section loops)
    pub agent_usage_summary: Option<String>,
    /// par-mux agent-roster summary line (status-bar widget); `None` without
    /// an attached mux session, which self-hides the widget. Populated by the
    /// render pipeline from the roster cache before the egui borrow.
    pub agent_roster_summary: Option<String>,
    /// Hover text for the agent-roster widget (per-agent lines with
    /// reported/detected provenance); `None` hides the tooltip.
    pub agent_roster_tooltip: Option<String>,
    /// Panes of the active tab receiving broadcast input (V5); `None` while
    /// broadcast is off, which self-hides the widget.
    pub broadcast_receivers: Option<usize>,
    /// Last `SetWidget` text per plugin id; absent or empty entries
    /// self-hide in the section loops, so a stopped plugin renders nothing.
    pub plugin_texts: std::collections::HashMap<String, String>,
}

#[cfg(test)]
impl WidgetContext {
    /// A context carrying `session_vars` and empty everything else.
    pub(crate) fn for_test(session_vars: SessionVariables) -> Self {
        Self {
            session_vars,
            system_data: SystemMonitorData::default(),
            git_branch: None,
            git_ahead: 0,
            git_behind: 0,
            git_dirty: false,
            git_show_status: false,
            time_format: String::new(),
            update_available_version: None,
            disk_free_percent: 0.0,
            disk_free_bytes: 0,
            disk_total_bytes: 0,
            agent_usage_summary: None,
            agent_roster_summary: None,
            agent_roster_tooltip: None,
            broadcast_receivers: None,
            plugin_texts: std::collections::HashMap::new(),
        }
    }
}

/// The clock widget's text, memoized per second and per format string (QA-008).
///
/// The bar renders at frame rate while a second-granular clock only changes
/// once per second, so the cache skips the timezone read plus format parse on
/// every in-between frame. Keyed by the format string so a mid-second
/// settings edit re-formats instead of serving the previous format's output.
/// The UI runs on one thread, so a single thread-local slot is sufficient.
/// Whether `fmt` renders subsecond digits (`%f`, `%.f`, `%3f`, `%.3f` —
/// jiff's fractional-second directives). Such a clock changes within one
/// second, so the per-second cache must bypass it and format every frame.
fn format_shows_subseconds(fmt: &str) -> bool {
    let b = fmt.as_bytes();
    for i in 0..b.len() {
        if b[i] != b'%' {
            continue;
        }
        let mut j = i + 1;
        if j < b.len() && b[j] == b'.' {
            j += 1;
        }
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j < b.len() && b[j] == b'f' {
            return true;
        }
    }
    false
}

fn cached_clock_text(fmt: &str) -> String {
    if format_shows_subseconds(fmt) {
        return jiff::fmt::strtime::format(fmt, &jiff::ZonedDateTime::now()).unwrap_or_default();
    }
    use std::cell::RefCell;
    thread_local! {
        static CLOCK: RefCell<(u64, String, String)> =
            const { RefCell::new((u64::MAX, String::new(), String::new())) };
    }
    let second = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    CLOCK.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.0 == second && slot.1 == fmt {
            return slot.2.clone();
        }
        let text = jiff::fmt::strtime::format(fmt, &jiff::ZonedDateTime::now()).unwrap_or_default();
        *slot = (second, fmt.to_string(), text.clone());
        text
    })
}

/// Generate display text for a single widget.
///
/// If `format_override` is `Some`, the format string is interpolated instead
/// of the built-in formatting.
pub fn widget_text(id: &WidgetId, ctx: &WidgetContext, format_override: Option<&str>) -> String {
    if let Some(fmt) = format_override {
        return interpolate_format(fmt, ctx);
    }

    match id {
        WidgetId::Clock => {
            // chrono rendered unknown strftime directives as empty output; jiff
            // errors on them instead, so fall back to empty to keep that behavior.
            cached_clock_text(&ctx.time_format)
        }
        WidgetId::UsernameHostname => {
            format!(
                "{}@{}",
                ctx.session_vars.username, ctx.session_vars.hostname
            )
        }
        WidgetId::CurrentDirectory => ctx.session_vars.path.clone(),
        WidgetId::GitBranch => {
            if let Some(ref branch) = ctx.git_branch {
                let mut text = format!("\u{e0a0} {}", branch);
                if ctx.git_show_status {
                    if ctx.git_ahead > 0 {
                        text.push_str(&format!(" \u{2191}{}", ctx.git_ahead));
                    }
                    if ctx.git_behind > 0 {
                        text.push_str(&format!(" \u{2193}{}", ctx.git_behind));
                    }
                    if ctx.git_dirty {
                        text.push_str(" \u{25cf}");
                    }
                }
                text
            } else {
                String::new()
            }
        }
        WidgetId::CpuUsage => format!("CPU {:>5.1}%", ctx.system_data.cpu_usage),
        WidgetId::MemoryUsage => {
            format!(
                "MEM {}",
                format_memory(ctx.system_data.memory_used, ctx.system_data.memory_total)
            )
        }
        WidgetId::NetworkStatus => {
            format!(
                "\u{2193} {} \u{2191} {}",
                format_bytes_per_sec(ctx.system_data.network_rx_rate),
                format_bytes_per_sec(ctx.system_data.network_tx_rate)
            )
        }
        WidgetId::LoadAverage => format!(
            "LOAD {:>6.2} {:>6.2} {:>6.2}",
            ctx.system_data.load_1m, ctx.system_data.load_5m, ctx.system_data.load_15m
        ),
        WidgetId::BellIndicator => {
            if ctx.session_vars.bell_count > 0 {
                format!("\u{1f514} {}", ctx.session_vars.bell_count)
            } else {
                String::new()
            }
        }
        WidgetId::CurrentCommand => ctx.session_vars.current_command.clone().unwrap_or_default(),
        WidgetId::UpdateAvailable => {
            if let Some(ref version) = ctx.update_available_version {
                format!("\u{2b06} v{}", version)
            } else {
                String::new()
            }
        }
        WidgetId::DiskFree => format!(
            "DISK {:>3.0}% ({} free)",
            ctx.disk_free_percent,
            crate::status_bar::system_monitor::format_bytes(ctx.disk_free_bytes)
        ),
        WidgetId::AgentUsage => ctx.agent_usage_summary.clone().unwrap_or_default(),
        WidgetId::AgentRoster => ctx.agent_roster_summary.clone().unwrap_or_default(),
        WidgetId::BroadcastInput => ctx
            .broadcast_receivers
            .map(|n| format!("\u{1f4e1} Broadcast: {n} panes"))
            .unwrap_or_default(),
        WidgetId::Profile => ctx.session_vars.tab_profile_name.clone(),
        WidgetId::Plugin(id) => ctx.plugin_texts.get(id).cloned().unwrap_or_default(),
        WidgetId::Custom(_) => String::new(),
    }
}

/// Interpolate `\(variable)` placeholders in a format string.
///
/// Supported variables:
/// - `\(session.hostname)`, `\(session.username)`, `\(session.path)`, etc.
/// - `\(git.branch)`
/// - `\(system.cpu)`, `\(system.memory)`, `\(system.load)`
pub fn interpolate_format(fmt: &str, ctx: &WidgetContext) -> String {
    let mut result = String::with_capacity(fmt.len());
    let mut chars = fmt.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'(') {
            // Consume '('
            chars.next();
            // Collect variable name until ')'
            let mut var_name = String::new();
            let mut found_close = false;
            for c in chars.by_ref() {
                if c == ')' {
                    found_close = true;
                    break;
                }
                var_name.push(c);
            }
            if found_close {
                // Resolve variable
                let value = resolve_variable(&var_name, ctx);
                result.push_str(&value);
            } else {
                // Unterminated \( — output raw text
                result.push_str("\\(");
                result.push_str(&var_name);
            }
        } else {
            result.push(ch);
        }
    }

    result
}

/// Resolve a single variable name to its string value.
fn resolve_variable(name: &str, ctx: &WidgetContext) -> String {
    match name {
        // Session variables delegate to SessionVariables::get
        n if n.starts_with("session.") || n == "tab.profile_name" => {
            ctx.session_vars.get(n).unwrap_or_default()
        }
        "git.branch" => ctx.git_branch.clone().unwrap_or_default(),
        "git.ahead" => ctx.git_ahead.to_string(),
        "git.behind" => ctx.git_behind.to_string(),
        "git.dirty" => if ctx.git_dirty { "\u{25cf}" } else { "" }.to_string(),
        "system.cpu" => format!("{:.1}%", ctx.system_data.cpu_usage),
        "system.memory" => format_memory(ctx.system_data.memory_used, ctx.system_data.memory_total),
        "system.load" => format!(
            "{:>6.2} {:>6.2} {:>6.2}",
            ctx.system_data.load_1m, ctx.system_data.load_5m, ctx.system_data.load_15m
        ),
        "system.disk_free_percent" => format!("{:.0}%", ctx.disk_free_percent),
        "system.disk_free" => crate::status_bar::system_monitor::format_bytes(ctx.disk_free_bytes),
        "system.disk_total" => {
            crate::status_bar::system_monitor::format_bytes(ctx.disk_total_bytes)
        }
        _ => String::new(),
    }
}

/// Return widgets for a given section, filtered by enabled, sorted by order.
pub fn sorted_widgets_for_section(
    widgets: &[StatusBarWidgetConfig],
    section: StatusBarSection,
) -> Vec<&StatusBarWidgetConfig> {
    let mut result: Vec<&StatusBarWidgetConfig> = widgets
        .iter()
        .filter(|w| w.enabled && w.section == section)
        .collect();
    result.sort_by_key(|w| w.order);
    result
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::StatusBarSection;

    fn make_ctx() -> WidgetContext {
        let sv = SessionVariables {
            username: "alice".to_string(),
            hostname: "dev-box".to_string(),
            path: "/home/alice/project".to_string(),
            bell_count: 3,
            current_command: Some("cargo build".to_string()),
            ..Default::default()
        };

        WidgetContext {
            session_vars: sv,
            system_data: SystemMonitorData {
                cpu_usage: 42.5,
                memory_used: 4_294_967_296,   // 4 GB
                memory_total: 17_179_869_184, // 16 GB
                network_rx_rate: 1024,
                network_tx_rate: 2048,
                load_1m: 0.0,
                load_5m: 0.0,
                load_15m: 0.0,
                last_update: None,
            },
            git_branch: Some("main".to_string()),
            git_ahead: 2,
            git_behind: 1,
            git_dirty: true,
            git_show_status: true,
            time_format: "%H:%M:%S".to_string(),
            update_available_version: None,
            disk_free_percent: 38.0,
            disk_free_bytes: 250 * 1_073_741_824,  // 250 GB
            disk_total_bytes: 500 * 1_073_741_824, // 500 GB
            agent_usage_summary: None,
            agent_roster_summary: None,
            agent_roster_tooltip: None,
            broadcast_receivers: None,
            plugin_texts: std::collections::HashMap::new(),
        }
    }

    /// PR5: the Profile widget names the active tab's profile, and
    /// `\(tab.profile_name)` works in a custom format too.
    #[test]
    fn test_widget_text_profile() {
        let mut ctx = make_ctx();
        ctx.session_vars.tab_profile_name = "Prod SSH".to_string();
        assert_eq!(widget_text(&WidgetId::Profile, &ctx, None), "Prod SSH");
        assert_eq!(
            widget_text(&WidgetId::Profile, &ctx, Some("[\\(tab.profile_name)]")),
            "[Prod SSH]"
        );
        let defaults = crate::config::Config::default()
            .status_bar
            .status_bar_widgets;
        let profile = defaults
            .iter()
            .find(|w| w.id == WidgetId::Profile)
            .expect("shipped in the default list");
        assert!(!profile.enabled, "off until the user turns it on");
    }

    /// V5: the broadcast item names the receiving panes and hides itself
    /// while broadcast is off.
    #[test]
    fn test_widget_text_broadcast_input() {
        let mut ctx = make_ctx();
        assert_eq!(widget_text(&WidgetId::BroadcastInput, &ctx, None), "");
        ctx.broadcast_receivers = Some(3);
        assert_eq!(
            widget_text(&WidgetId::BroadcastInput, &ctx, None),
            "\u{1f4e1} Broadcast: 3 panes"
        );
    }

    #[test]
    fn test_widget_text_clock() {
        let ctx = make_ctx();
        let text = widget_text(&WidgetId::Clock, &ctx, None);
        // Should be HH:MM:SS format
        assert_eq!(text.len(), 8);
        assert_eq!(text.as_bytes()[2], b':');
        assert_eq!(text.as_bytes()[5], b':');

        // Custom time format
        let mut ctx2 = make_ctx();
        ctx2.time_format = "%H:%M".to_string();
        let text = widget_text(&WidgetId::Clock, &ctx2, None);
        // Should be HH:MM format
        assert_eq!(text.len(), 5);
        assert_eq!(text.as_bytes()[2], b':');

        // 12-hour format
        let mut ctx3 = make_ctx();
        ctx3.time_format = "%I:%M %p".to_string();
        let text = widget_text(&WidgetId::Clock, &ctx3, None);
        assert!(text.contains(':'));
        assert!(text.contains("AM") || text.contains("PM"));
    }

    /// QA-008: the per-second clock cache serves the same text for the same
    /// format within one wall-clock second and re-formats when the format
    /// string changes (the existing `test_widget_text_clock` covers three
    /// sequential format switches through the same cache).
    #[test]
    fn clock_cache_is_stable_within_a_second_and_busts_on_format_change() {
        let a = cached_clock_text("%H:%M:%S");
        let b = cached_clock_text("%H:%M:%S");
        assert_eq!(a, b, "same second and format must serve the cached text");
        assert_eq!(a.len(), 8);

        let c = cached_clock_text("%Y");
        assert_ne!(a, c, "a different format must not reuse the prior text");
        assert_eq!(c.len(), 4);
    }

    /// QA-008: formats with a subsecond directive change within one second,
    /// so they bypass the per-second cache and keep ticking across calls.
    #[test]
    fn subsecond_formats_bypass_the_per_second_cache() {
        assert!(format_shows_subseconds("%f"));
        assert!(format_shows_subseconds("%.f"));
        assert!(format_shows_subseconds("%3f"));
        assert!(format_shows_subseconds("%.3f"));
        assert!(!format_shows_subseconds("%H:%M:%S"));
        assert!(!format_shows_subseconds("%I:%M %p"));
        assert!(!format_shows_subseconds("fluffy %H"));

        std::thread::sleep(std::time::Duration::from_millis(20));
        let a = cached_clock_text("%f");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let b = cached_clock_text("%f");
        assert_ne!(a, b, "a subsecond clock must keep ticking");
    }

    #[test]
    fn test_widget_text_username_hostname() {
        let ctx = make_ctx();
        let text = widget_text(&WidgetId::UsernameHostname, &ctx, None);
        assert_eq!(text, "alice@dev-box");
    }

    #[test]
    fn test_widget_text_current_directory() {
        let ctx = make_ctx();
        let text = widget_text(&WidgetId::CurrentDirectory, &ctx, None);
        assert_eq!(text, "/home/alice/project");
    }

    #[test]
    fn test_widget_text_git_branch() {
        let ctx = make_ctx();
        let text = widget_text(&WidgetId::GitBranch, &ctx, None);
        // ahead=2, behind=1, dirty=true
        assert_eq!(text, "\u{e0a0} main \u{2191}2 \u{2193}1 \u{25cf}");

        // With status disabled
        let mut ctx_no_status = make_ctx();
        ctx_no_status.git_show_status = false;
        let text = widget_text(&WidgetId::GitBranch, &ctx_no_status, None);
        assert_eq!(text, "\u{e0a0} main");

        // No branch
        let mut ctx2 = make_ctx();
        ctx2.git_branch = None;
        let text = widget_text(&WidgetId::GitBranch, &ctx2, None);
        assert!(text.is_empty());

        // Clean repo (no ahead/behind/dirty)
        let mut ctx_clean = make_ctx();
        ctx_clean.git_ahead = 0;
        ctx_clean.git_behind = 0;
        ctx_clean.git_dirty = false;
        let text = widget_text(&WidgetId::GitBranch, &ctx_clean, None);
        assert_eq!(text, "\u{e0a0} main");
    }

    #[test]
    fn test_widget_text_cpu_usage() {
        let ctx = make_ctx();
        let text = widget_text(&WidgetId::CpuUsage, &ctx, None);
        assert_eq!(text, "CPU  42.5%");

        // Single-digit CPU should be padded
        let mut ctx2 = make_ctx();
        ctx2.system_data.cpu_usage = 5.0;
        let text2 = widget_text(&WidgetId::CpuUsage, &ctx2, None);
        assert_eq!(text2, "CPU   5.0%");
        // Same width regardless of value
        assert_eq!(text.len(), text2.len());
    }

    #[test]
    fn test_widget_text_memory_usage() {
        let ctx = make_ctx();
        let text = widget_text(&WidgetId::MemoryUsage, &ctx, None);
        assert_eq!(text, "MEM   4.0 GB /  16.0 GB");
    }

    #[test]
    fn test_widget_text_load_average() {
        let mut ctx = make_ctx();
        ctx.system_data.load_1m = 1.234;
        ctx.system_data.load_5m = 0.98;
        ctx.system_data.load_15m = 0.7;
        let text = widget_text(&WidgetId::LoadAverage, &ctx, None);
        assert_eq!(text, "LOAD   1.23   0.98   0.70");

        // Fixed width from 0.00 through 999.99; values >= 1000 grow only
        // past the padding (never truncated).
        let mut low = make_ctx();
        low.system_data.load_1m = 0.5;
        low.system_data.load_5m = 999.99;
        let low_text = widget_text(&WidgetId::LoadAverage, &low, None);
        assert_eq!(low_text, "LOAD   0.50 999.99   0.00");
        assert_eq!(text.len(), low_text.len());
    }

    #[test]
    fn test_widget_text_network_status() {
        let ctx = make_ctx();
        let text = widget_text(&WidgetId::NetworkStatus, &ctx, None);
        assert_eq!(text, "\u{2193}   1.0 KB/s \u{2191}   2.0 KB/s");

        // Verify consistent width across different magnitudes
        let mut ctx2 = make_ctx();
        ctx2.system_data.network_rx_rate = 500; // B/s
        ctx2.system_data.network_tx_rate = 1_048_576; // MB/s
        let text2 = widget_text(&WidgetId::NetworkStatus, &ctx2, None);
        assert_eq!(text.len(), text2.len());
    }

    #[test]
    fn test_widget_text_bell_indicator() {
        let ctx = make_ctx();
        let text = widget_text(&WidgetId::BellIndicator, &ctx, None);
        assert_eq!(text, "\u{1f514} 3");

        let mut ctx2 = make_ctx();
        ctx2.session_vars.bell_count = 0;
        let text = widget_text(&WidgetId::BellIndicator, &ctx2, None);
        assert!(text.is_empty());
    }

    #[test]
    fn test_widget_text_current_command() {
        let ctx = make_ctx();
        let text = widget_text(&WidgetId::CurrentCommand, &ctx, None);
        assert_eq!(text, "cargo build");
    }

    #[test]
    fn test_widget_text_format_override() {
        let ctx = make_ctx();
        let text = widget_text(
            &WidgetId::UsernameHostname,
            &ctx,
            Some("Host: \\(session.hostname) CPU: \\(system.cpu)"),
        );
        assert_eq!(text, "Host: dev-box CPU: 42.5%");
    }

    #[test]
    fn test_interpolate_format() {
        let ctx = make_ctx();
        let result = interpolate_format(
            "\\(session.username)@\\(session.hostname) [\\(git.branch)]",
            &ctx,
        );
        assert_eq!(result, "alice@dev-box [main]");
    }

    #[test]
    fn test_widget_text_disk_free() {
        let ctx = make_ctx();
        // make_ctx sets disk_free_percent=38.0, free=250GB, total=500GB.
        let text = widget_text(&WidgetId::DiskFree, &ctx, None);
        assert_eq!(text, "DISK  38% (250.0 GB free)");
        // Fixed width across magnitudes
        let mut ctx2 = make_ctx();
        ctx2.disk_free_bytes = 1_099_511_627_776; // 1.0 TB
        ctx2.disk_free_percent = 90.0;
        let text2 = widget_text(&WidgetId::DiskFree, &ctx2, None);
        assert_eq!(text2, "DISK  90% (  1.0 TB free)");
        assert_eq!(text.len(), text2.len());
    }

    #[test]
    fn test_interpolate_disk_vars() {
        let ctx = make_ctx();
        let result = interpolate_format(
            "free=\\(system.disk_free) pct=\\(system.disk_free_percent)",
            &ctx,
        );
        assert_eq!(result, "free=250.0 GB pct=38%");
    }

    #[test]
    fn test_interpolate_load_var() {
        let mut ctx = make_ctx();
        ctx.system_data.load_1m = 2.5;
        ctx.system_data.load_5m = 1.0;
        ctx.system_data.load_15m = 0.5;
        let result = interpolate_format("load=\\(system.load)", &ctx);
        assert_eq!(result, "load=  2.50   1.00   0.50");
    }

    #[test]
    fn test_widget_text_agent_usage() {
        let mut ctx = make_ctx();
        // No displayable records -> empty text -> the render loop skips the
        // widget entirely (self-hiding).
        assert_eq!(widget_text(&WidgetId::AgentUsage, &ctx, None), "");

        ctx.agent_usage_summary = Some("\u{25c6} 42%".to_string());
        assert_eq!(
            widget_text(&WidgetId::AgentUsage, &ctx, None),
            "\u{25c6} 42%"
        );
    }

    #[test]
    fn test_widget_text_agent_roster() {
        let mut ctx = make_ctx();
        // No mux session -> no summary -> empty text -> the render loop skips
        // the widget entirely (self-hiding).
        assert_eq!(widget_text(&WidgetId::AgentRoster, &ctx, None), "");

        ctx.agent_roster_summary = Some("\u{1f465} 2 blocked, 1~ working".to_string());
        assert_eq!(
            widget_text(&WidgetId::AgentRoster, &ctx, None),
            "\u{1f465} 2 blocked, 1~ working"
        );
    }

    #[test]
    fn test_widget_text_plugin() {
        let mut ctx = make_ctx();
        let id = WidgetId::Plugin("com.example.clock".to_string());
        // No published text (plugin stopped or never started) -> empty ->
        // self-hides in the section loops.
        assert_eq!(widget_text(&id, &ctx, None), "");

        ctx.plugin_texts.insert(
            "com.example.clock".to_string(),
            "\u{1f9e9} 14:32".to_string(),
        );
        assert_eq!(widget_text(&id, &ctx, None), "\u{1f9e9} 14:32");

        // Another plugin's entry does not leak into this widget.
        let other = WidgetId::Plugin("com.example.other".to_string());
        assert_eq!(widget_text(&other, &ctx, None), "");
    }

    #[test]
    fn test_sorted_widgets_for_section() {
        let widgets = vec![
            StatusBarWidgetConfig {
                id: WidgetId::Clock,
                enabled: true,
                section: StatusBarSection::Right,
                order: 2,
                format: None,
            },
            StatusBarWidgetConfig {
                id: WidgetId::CpuUsage,
                enabled: false,
                section: StatusBarSection::Right,
                order: 0,
                format: None,
            },
            StatusBarWidgetConfig {
                id: WidgetId::BellIndicator,
                enabled: true,
                section: StatusBarSection::Right,
                order: 1,
                format: None,
            },
            StatusBarWidgetConfig {
                id: WidgetId::UsernameHostname,
                enabled: true,
                section: StatusBarSection::Left,
                order: 0,
                format: None,
            },
        ];

        let right = sorted_widgets_for_section(&widgets, StatusBarSection::Right);
        assert_eq!(right.len(), 2); // CpuUsage is disabled
        assert_eq!(right[0].id, WidgetId::BellIndicator); // order 1
        assert_eq!(right[1].id, WidgetId::Clock); // order 2

        let left = sorted_widgets_for_section(&widgets, StatusBarSection::Left);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, WidgetId::UsernameHostname);

        let center = sorted_widgets_for_section(&widgets, StatusBarSection::Center);
        assert!(center.is_empty());
    }
}
