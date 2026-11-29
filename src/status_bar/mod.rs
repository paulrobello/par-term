//! Status bar system for displaying session and system information.
//!
//! The status bar is a configurable panel that can display widgets such as
//! the current time, username, git branch, CPU/memory usage, and more.
//!
//! # Widget Architecture
//!
//! The current architecture uses a **data-driven, direct-call approach** rather
//! than a formal registration mechanism:
//!
//! - Widget identifiers (`WidgetId`) and their configuration are defined in
//!   `par-term-config/src/status_bar.rs`.
//! - The `widgets` submodule (`src/status_bar/widgets/`) contains the rendering
//!   logic: `widget_text()` dispatches on `WidgetId` to produce the display string,
//!   and `sorted_widgets_for_section()` filters and orders widgets for each bar section.
//! - `StatusBarUI::render()` in this file drives the egui layout for left/center/right
//!   sections and calls into the widgets module.
//! - Background data (system metrics, git status) is polled on dedicated threads
//!   (`SystemMonitor`, `GitBranchPoller`) and surfaced via `WidgetContext`.
//!
//! # Adding a New Widget
//!
//! 1. Add a variant to `WidgetId` in `par-term-config/src/status_bar.rs`.
//! 2. Add a `widget_text()` arm in `src/status_bar/widgets/`.
//! 3. If the widget needs background data, extend `WidgetContext` and add
//!    a poller in this file following the `GitBranchPoller` pattern.
//! 4. Update `default_widgets()` in `par-term-config` to include the new widget.
//! 5. Update search keywords in `par-term-settings-ui/src/settings_ui/sidebar.rs`.
//!
//! # Future: Formal Widget Registry
//!
//! The current dispatch-on-enum approach scales well to ~20 widgets but becomes
//! harder to extend as the widget set grows. A future improvement could introduce
//! a `StatusBarWidget` trait and a registry (e.g., `HashMap<WidgetId, Box<dyn StatusBarWidget>>`)
//! so that third-party or plugin-style widgets can be registered without modifying
//! the central dispatch function.

pub mod disk_monitor;
pub mod fit;
pub mod git_poller;
pub mod plugins_upkeep;
pub mod system_monitor;
pub mod widgets;

#[cfg(test)]
mod poller_pause_tests;
#[cfg(test)]
mod session_variables_tests;
#[cfg(test)]
mod widget_click_tests;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::agent_usage::store::UsageStore;
use crate::agent_usage::update::UpdateRunner;
use crate::badge::SessionVariables;
use crate::config::{Config, StatusBarPosition, StatusBarSection, StatusBarWidgetConfig};
use disk_monitor::DiskMonitor;
use git_poller::GitBranchPoller;
use par_term_scripting::plugin_manager::{PluginHost, WarnOnce};
use system_monitor::SystemMonitor;
use widgets::{WidgetContext, sorted_widgets_for_section, widget_text};

pub use git_poller::GitStatus;

/// Floor for the configured agent-usage refresh interval.
const AGENT_USAGE_MIN_REFRESH: Duration = Duration::from_secs(30);

/// Actions that the status bar can request from the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusBarAction {
    /// User clicked the update-available widget.
    ShowUpdateDialog,
    /// User clicked the agent-usage widget.
    OpenAgentUsagePanel,
    /// User clicked the agent-roster widget; opens the command palette (the
    /// roster's list surface, per the A2b design — not a separate panel).
    OpenAgentPalette,
}

/// Status bar UI state and renderer.
pub struct StatusBarUI {
    /// Background system resource monitor.
    system_monitor: SystemMonitor,
    /// Background disk free-space monitor.
    disk_monitor: DiskMonitor,
    /// Git branch poller.
    git_poller: GitBranchPoller,
    /// Set while the bar is hidden or disabled: the background pollers serve
    /// only the bar, so they are paused until the next visible frame (ARC-014).
    bar_pollers_paused: AtomicBool,
    /// Timestamp of the last mouse activity (for auto-hide).
    last_mouse_activity: Instant,
    /// Whether the status bar is currently visible.
    visible: bool,
    /// Last valid time format string (for fallback when user is mid-edit).
    last_valid_time_format: String,
    /// The configured format the validation last ran against; validation
    /// re-runs only when this differs (QA-008).
    last_checked_time_format: Option<String>,
    /// Available update version (set by WindowManager when update is detected)
    pub update_available_version: Option<String>,
    /// Agent-roster summary line for the status-bar widget (A2b task 2),
    /// refreshed by the render pipeline from the mux roster cache before the
    /// egui borrow. `None` (no mux session / empty roster) self-hides the
    /// widget.
    pub agent_roster_summary: Option<String>,
    /// Hover text for the agent-roster widget; `None` hides the tooltip.
    pub agent_roster_tooltip: Option<String>,
    /// Receiving pane count for the broadcast widget (V5), refreshed by
    /// the render pipeline; `None` while broadcast is off.
    pub broadcast_receivers: Option<usize>,
    /// The last copy of the session variables handed to a frame. Replaced
    /// only when the live variables differ from it, so a frame whose inputs
    /// did not change shares it instead of copying them again.
    session_variables: Arc<SessionVariables>,
    /// Agent-usage records store (watched directory + snapshot). Lives here
    /// with the other background-data pollers; the popup panel reads it via
    /// [`StatusBarUI::usage_snapshot`].
    pub(crate) usage: UsageStore,
    /// Optional agent-usage update command, run on the refresh interval.
    usage_update: UpdateRunner,
    /// Window-scoped plugin host: discovery cache, supervised processes,
    /// and the last `SetWidget` text per plugin (v1 plugins are bar widgets).
    plugins: PluginHost,
    /// When the plugins root was last scanned; `None` until the first
    /// [`update_plugins`](StatusBarUI::update_plugins) call performs it.
    plugins_last_discovery: Option<Instant>,
    /// Warn-once gate for per-frame invalid-settings warnings (upkeep runs
    /// every render frame; a steady fault must not warn per frame).
    plugin_settings_warned: WarnOnce,
    /// Terminal-observer registrations for plugin event forwarders, keyed by
    /// (plugin id, tab id, terminal slot): `None` names the tab terminal,
    /// `Some(pane id)` a pane terminal of a mux tab. Reconciled every sweep
    /// by [`StatusBarUI::pump_plugin_events`]; an entry for a closed tab or
    /// pane is dropped with the map entry alone — its terminal, and the
    /// observer registry inside it, is gone with it.
    plugin_observer_ids: HashMap<
        (String, crate::tab::TabId, Option<crate::pane::PaneId>),
        par_term_emu_core_rust::observer::ObserverId,
    >,
    /// The enabled-plugin inputs the host was last reconciled against, keyed
    /// for change detection so the per-poll settings validation and JSON
    /// serialization runs only when the config or a manifest rescan moved
    /// (QA-009). `apply_enabled` itself stays unconditional — its spawn loop
    /// is what retries a plugin whose spawn armed a backoff.
    plugin_inputs_cache: Option<Vec<(String, HashMap<String, serde_json::Value>)>>,
    /// The validated + serialized settings argv strings, index-aligned with
    /// [`StatusBarUI::plugin_inputs_cache`]; reused on cache hits so a poll
    /// neither validates against the schema nor serializes (QA-009).
    plugin_settings_json_cache: Option<Vec<String>>,
    /// Set by a manifest re-scan: schemas may have changed, so the next
    /// [`StatusBarUI::update_plugins`] revalidates even when the config is
    /// unchanged (QA-009).
    plugins_dirty: bool,
    /// The last config-resolved theme, cached by theme name. `sync_theme`
    /// still runs every poll (it greets respawned plugins) but the `Theme`
    /// construction is skipped while the name is unchanged (QA-009).
    theme_cache: Option<(String, par_term_config::themes::Theme)>,
    /// How many times the plugin enabled-set was rebuilt (QA-009 cache test).
    #[cfg(test)]
    plugin_rebuild_count: usize,
    /// How many times the theme was constructed (QA-009 cache test).
    #[cfg(test)]
    theme_load_count: usize,
}

/// Left or right inner margin of the status bar frame, in points.
pub(crate) const STATUS_BAR_H_MARGIN: f32 = 8.0;

/// Content width of the status bar in a window `window_width` points wide:
/// the window minus the frame margins, and minus the scrollbar column only
/// while a scrollbar is on screen. With none, the bar runs to the window
/// edge like the cell grid does.
pub(crate) fn bar_content_width(config: &Config, window_width: f32, scrollbar_shown: bool) -> f32 {
    let scrollbar_reserved = if scrollbar_shown {
        config.scrollbar.scrollbar_width + 2.0
    } else {
        0.0
    };
    (window_width - scrollbar_reserved - STATUS_BAR_H_MARGIN * 2.0).max(0.0)
}

impl StatusBarUI {
    /// Create a new status bar UI.
    pub fn new() -> Self {
        Self {
            system_monitor: SystemMonitor::new(),
            disk_monitor: DiskMonitor::new(),
            git_poller: GitBranchPoller::new(),
            bar_pollers_paused: AtomicBool::new(false),
            last_mouse_activity: Instant::now(),
            visible: true,
            last_valid_time_format: "%H:%M:%S".to_string(),
            last_checked_time_format: None,
            update_available_version: None,
            agent_roster_summary: None,
            agent_roster_tooltip: None,
            broadcast_receivers: None,
            session_variables: Arc::new(SessionVariables::default()),
            usage: UsageStore::new(crate::agent_usage::default_records_dir()),
            usage_update: UpdateRunner::new(),
            plugins: PluginHost::new(),
            plugins_last_discovery: None,
            plugin_settings_warned: WarnOnce::default(),
            plugin_observer_ids: HashMap::new(),
            plugin_inputs_cache: None,
            plugin_settings_json_cache: None,
            plugins_dirty: false,
            theme_cache: None,
            #[cfg(test)]
            plugin_rebuild_count: 0,
            #[cfg(test)]
            theme_load_count: 0,
        }
    }

    /// Read access to the agent-usage snapshot for the popup panel.
    pub(crate) fn usage_snapshot(&self) -> &crate::agent_usage::store::UsageSnapshot {
        self.usage.snapshot()
    }

    /// The session variables for the frame about to be drawn. The egui
    /// closure needs an owned copy and cannot borrow the window state, so
    /// the bar keeps one and copies the live variables again only when they
    /// differ from it.
    pub(crate) fn session_variables(&mut self, live: &SessionVariables) -> Arc<SessionVariables> {
        if *live != *self.session_variables {
            self.session_variables = Arc::new(live.clone());
        }
        Arc::clone(&self.session_variables)
    }

    /// Rescan the usage records directory now (panel `r`), and give the
    /// optional update command its manual-refresh turn.
    pub(crate) fn refresh_usage_now(&mut self) {
        self.usage.refresh_now();
        self.usage_update.trigger_if_idle();
    }

    /// Signal all background threads to stop without waiting.
    /// Call early during shutdown so threads have time to notice before the Drop join.
    pub fn signal_shutdown(&self) {
        self.system_monitor.signal_stop();
        self.disk_monitor.signal_stop();
        self.git_poller.signal_stop();
    }

    /// Agent-usage upkeep: watcher events, config wiring, refresh tick, and
    /// the optional update command.
    ///
    /// Runs from the event loop's poll-task table (ARC-010), NOT from the
    /// render pipeline: an idle window draws no frames, so frame-path upkeep
    /// never ran there and plugin/usage output waited for an unrelated
    /// frame. Returns whether the store's visible snapshot changed since the
    /// call, which the poll task turns into a redraw request.
    pub(crate) fn update_agent_usage(&mut self, config: &Config) -> bool {
        if !config.agent_usage.agent_usage_enabled {
            return false;
        }
        let version_before = self.usage.version();
        self.usage.poll();
        self.usage.set_hidden(config.agent_usage.hidden_set());
        // Extra records dirs (synced from other machines) merge into the
        // snapshot; same-set calls are a no-op inside the store.
        self.usage.set_extra_dirs(
            config
                .agent_usage
                .agent_usage_extra_records_dirs
                .iter()
                .map(|p| crate::agent_usage::expand_tilde(p))
                .collect(),
        );
        self.usage_update
            .configure(config.agent_usage.agent_usage_update_command.clone());
        let interval = Duration::from_secs(
            config
                .agent_usage
                .agent_usage_refresh_interval_sec
                .max(AGENT_USAGE_MIN_REFRESH.as_secs()),
        );
        let ticked = self.usage.tick(interval);
        if ticked {
            // The refresh interval elapsed: give the optional update
            // command its turn alongside the rescan.
            self.usage_update.trigger_if_idle();
        }
        self.usage.version() != version_before
    }

    /// Compute the effective height consumed by the status bar.
    ///
    /// Returns 0 if the status bar is hidden or disabled.
    pub fn height(&self, config: &Config, is_fullscreen: bool) -> f32 {
        if !config.status_bar.status_bar_enabled || self.should_hide(config, is_fullscreen) {
            0.0
        } else {
            config.status_bar.status_bar_height
        }
    }

    /// Record mouse activity (resets auto-hide timer).
    pub fn on_mouse_activity(&mut self) {
        self.last_mouse_activity = Instant::now();
        self.visible = true;
    }

    /// Signal-only pause of every bar poller. Cheap and idempotent, so it can
    /// run on every hidden check (`should_hide` is evaluated per frame even
    /// when the egui pass skips the bar render entirely).
    fn pause_bar_pollers(&self) {
        self.bar_pollers_paused.store(true, Ordering::Relaxed);
        self.system_monitor.signal_stop();
        self.disk_monitor.signal_stop();
        self.git_poller.signal_stop();
    }

    /// Resume pollers paused by [`StatusBarUI::pause_bar_pollers`] via the
    /// normal config-driven start path. Called from the visible path of
    /// [`StatusBarUI::render`].
    fn resume_bar_pollers(&mut self, config: &Config) {
        if self.bar_pollers_paused.swap(false, Ordering::Relaxed) {
            self.sync_monitor_state(config);
        }
    }

    /// Determine whether the status bar should be hidden right now.
    ///
    /// Pauses the bar's background pollers while hidden (ARC-014): they feed
    /// only the bar, and the egui pass skips [`StatusBarUI::render`]
    /// entirely on hidden frames, so this is the only per-frame hook that
    /// observes the hidden state.
    pub fn should_hide(&self, config: &Config, is_fullscreen: bool) -> bool {
        if !config.status_bar.status_bar_enabled {
            self.pause_bar_pollers();
            return true;
        }
        if config.status_bar.status_bar_auto_hide_fullscreen && is_fullscreen {
            self.pause_bar_pollers();
            return true;
        }
        if config.status_bar.status_bar_auto_hide_mouse_inactive {
            let elapsed = self.last_mouse_activity.elapsed().as_secs_f32();
            if elapsed > config.status_bar.status_bar_mouse_inactive_timeout {
                self.pause_bar_pollers();
                return true;
            }
        }
        false
    }

    /// Start or stop the system monitor and git poller based on enabled widgets.
    pub fn sync_monitor_state(&self, config: &Config) {
        if !config.status_bar.status_bar_enabled {
            if self.system_monitor.is_running() {
                self.system_monitor.stop();
            }
            if self.disk_monitor.is_running() {
                self.disk_monitor.stop();
            }
            if self.git_poller.is_running() {
                self.git_poller.stop();
            }
            return;
        }

        // System monitor
        let needs_monitor = config
            .status_bar
            .status_bar_widgets
            .iter()
            .any(|w| w.enabled && w.id.needs_system_monitor());

        if needs_monitor && !self.system_monitor.is_running() {
            self.system_monitor
                .start(config.status_bar.status_bar_system_poll_interval);
        } else if !needs_monitor && self.system_monitor.is_running() {
            self.system_monitor.stop();
        }

        // Disk free-space monitor
        let needs_disk = config
            .status_bar
            .status_bar_widgets
            .iter()
            .any(|w| w.enabled && w.id.needs_disk_monitor());

        self.disk_monitor
            .set_follow_cwd(config.status_bar.status_bar_disk_follow_cwd);

        if needs_disk && !self.disk_monitor.is_running() {
            self.disk_monitor
                .start(config.status_bar.status_bar_disk_poll_interval);
        } else if !needs_disk && self.disk_monitor.is_running() {
            self.disk_monitor.stop();
        }

        // Git branch poller
        let needs_git = config
            .status_bar
            .status_bar_widgets
            .iter()
            .any(|w| w.enabled && w.id == crate::config::WidgetId::GitBranch);

        if needs_git && !self.git_poller.is_running() {
            self.git_poller
                .start(config.status_bar.status_bar_git_poll_interval);
        } else if !needs_git && self.git_poller.is_running() {
            self.git_poller.stop();
        }
    }

    /// Re-validate the configured time format only when it differs from the
    /// last checked value (QA-008). A successful check refreshes the
    /// known-good format; a failed one keeps the previous string so a
    /// mid-edit typo falls back exactly as before.
    fn note_time_format(&mut self, configured: &str) {
        if self.last_checked_time_format.as_deref() == Some(configured) {
            return;
        }
        let valid = !configured.is_empty()
            && jiff::fmt::strtime::format(configured, &jiff::ZonedDateTime::now()).is_ok();
        if valid {
            self.last_valid_time_format = configured.to_string();
        }
        self.last_checked_time_format = Some(configured.to_string());
    }

    /// Render the status bar.
    ///
    /// Returns the height consumed by the status bar (0 if hidden) and an
    /// optional action requested by the user (e.g. clicking the update widget).
    pub fn render(
        &mut self,
        ctx: &egui::Context,
        config: &Config,
        session_vars: &SessionVariables,
        is_fullscreen: bool,
        scrollbar_shown: bool,
    ) -> (f32, Option<StatusBarAction>) {
        if !config.status_bar.status_bar_enabled || self.should_hide(config, is_fullscreen) {
            return (0.0, None);
        }
        // First visible frame after a hidden stretch: bring the pollers back
        // before their snapshots are read below (ARC-014).
        self.resume_bar_pollers(config);

        // Update git poller cwd from active tab's path
        let cwd = if session_vars.path.is_empty() {
            None
        } else {
            Some(session_vars.path.as_str())
        };
        self.git_poller.set_cwd(cwd);
        self.disk_monitor.set_cwd(cwd);

        // Validate the configured time format only when it changes (QA-008):
        // the check is a timezone-aware clock read plus a format parse per
        // frame otherwise, for a value that only moves on settings edits.
        self.note_time_format(config.status_bar.status_bar_time_format.as_str());

        // Build widget context
        let git_status = self.git_poller.status();
        let disk_data = self.disk_monitor.data();
        let widget_ctx = WidgetContext {
            session_vars: session_vars.clone(),
            system_data: self.system_monitor.data(),
            git_branch: git_status.branch,
            git_ahead: git_status.ahead,
            git_behind: git_status.behind,
            git_dirty: git_status.dirty,
            git_show_status: config.status_bar.status_bar_git_show_status,
            time_format: self.last_valid_time_format.clone(),
            update_available_version: self.update_available_version.clone(),
            disk_free_percent: disk_data.free_percent,
            disk_free_bytes: disk_data.free_bytes,
            disk_total_bytes: disk_data.total_bytes,
            agent_usage_summary: self.usage.summary_line(),
            agent_roster_summary: self.agent_roster_summary.clone(),
            agent_roster_tooltip: self.agent_roster_tooltip.clone(),
            broadcast_receivers: self.broadcast_receivers,
            plugin_texts: self.plugins.widget_texts().clone(),
        };

        let bar_height = config.status_bar.status_bar_height;
        let [bg_r, bg_g, bg_b] = config.status_bar.status_bar_bg_color;
        let bg_alpha = (config.status_bar.status_bar_bg_alpha * 255.0) as u8;
        let bg_color = egui::Color32::from_rgba_unmultiplied(bg_r, bg_g, bg_b, bg_alpha);

        let [fg_r, fg_g, fg_b] = config.status_bar.status_bar_fg_color;
        let fg_color = egui::Color32::from_rgb(fg_r, fg_g, fg_b);
        let font_size = config.status_bar.status_bar_font_size;
        let separator = &config.status_bar.status_bar_separator;
        let sep_color = fg_color.linear_multiply(0.4);

        // Use an egui::Area with a fixed size so the status bar stops before
        // the scrollbar column.  TopBottomPanel always spans the full window
        // width and ignores every attempt to narrow it.
        let h_margin: f32 = STATUS_BAR_H_MARGIN; // left + right inner margin per side
        let v_margin: f32 = 2.0; // top + bottom inner margin per side
        let viewport = ctx.input(|i| i.viewport_rect());
        let content_width = bar_content_width(config, viewport.width(), scrollbar_shown);
        let content_height = (bar_height - v_margin * 2.0).max(0.0);

        let bar_pos = match config.status_bar.status_bar_position {
            StatusBarPosition::Top => egui::pos2(0.0, 0.0),
            StatusBarPosition::Bottom => egui::pos2(0.0, viewport.height() - bar_height),
        };

        let frame = egui::Frame::NONE
            .fill(bg_color)
            .inner_margin(egui::Margin::symmetric(h_margin as i8, v_margin as i8));

        let make_rich_text = |text: &str| -> egui::RichText {
            egui::RichText::new(text)
                .color(fg_color)
                .size(font_size)
                .monospace()
        };

        let make_sep = |sep: &str| -> egui::RichText {
            egui::RichText::new(sep)
                .color(sep_color)
                .size(font_size)
                .monospace()
        };

        // Widgets that open something on click get the same treatment in
        // every section; all other widgets render as plain labels. Segments
        // are placed at planned rects (see below) so a hidden segment is
        // never added as a widget and cannot be clicked.
        let roster_tooltip = self.agent_roster_tooltip.clone();
        let render_widget = |ui: &mut egui::Ui,
                             rect: egui::Rect,
                             w: &StatusBarWidgetConfig,
                             text: &str|
         -> Option<StatusBarAction> {
            use crate::config::WidgetId;
            let (rich, action) = match w.id {
                WidgetId::UpdateAvailable => (
                    egui::RichText::new(text)
                        .color(egui::Color32::from_rgb(255, 200, 50))
                        .size(font_size)
                        .monospace(),
                    StatusBarAction::ShowUpdateDialog,
                ),
                WidgetId::AgentUsage => {
                    (make_rich_text(text), StatusBarAction::OpenAgentUsagePanel)
                }
                WidgetId::AgentRoster => (make_rich_text(text), StatusBarAction::OpenAgentPalette),
                _ => {
                    ui.put(rect, egui::Label::new(make_rich_text(text)));
                    return None;
                }
            };
            let response = ui.put(rect, egui::Label::new(rich).sense(egui::Sense::click()));
            // The roster's hover carries the per-agent provenance detail the
            // bar text cannot fit.
            if w.id == WidgetId::AgentRoster
                && let Some(tooltip) = roster_tooltip.as_deref()
                && !tooltip.is_empty()
            {
                return response.on_hover_text(tooltip).clicked().then_some(action);
            }
            response.clicked().then_some(action)
        };

        let mut action: Option<StatusBarAction> = None;

        egui::Area::new(egui::Id::unique("status_bar"))
            .fixed_pos(bar_pos)
            .order(egui::Order::Background)
            .interactable(true)
            .show(ctx, |ui| {
                // Constrain the outer UI so the frame cannot grow beyond the
                // intended total width (content + margins).
                ui.set_max_width(content_width + h_margin * 2.0);
                ui.set_max_height(bar_height);

                frame.show(ui, |ui| {
                    ui.set_min_size(egui::vec2(content_width, content_height));
                    ui.set_max_size(egui::vec2(content_width, content_height));

                    // Measure every non-empty segment for this frame, then
                    // plan center-out visibility against the content width.
                    // Widget texts are dynamic (clock, git branch, cpu), so
                    // the plan is recomputed per frame from current
                    // measurements.
                    struct Segment<'a> {
                        widget: &'a StatusBarWidgetConfig,
                        text: String,
                        width: f32,
                        section: StatusBarSection,
                    }

                    let measure = |text: &str| -> f32 {
                        ui.painter()
                            .layout_no_wrap(
                                text.to_owned(),
                                egui::FontId::monospace(font_size),
                                fg_color,
                            )
                            .size()
                            .x
                    };

                    let mut segments: Vec<Segment> = Vec::new();
                    for section in [
                        StatusBarSection::Left,
                        StatusBarSection::Center,
                        StatusBarSection::Right,
                    ] {
                        for w in sorted_widgets_for_section(
                            &config.status_bar.status_bar_widgets,
                            section,
                        ) {
                            let text = widget_text(&w.id, &widget_ctx, w.format.as_deref());
                            if text.is_empty() {
                                continue;
                            }
                            let width = measure(&text);
                            segments.push(Segment {
                                widget: w,
                                text,
                                width,
                                section,
                            });
                        }
                    }

                    let sep_width = measure(separator);
                    let widths: Vec<f32> = segments.iter().map(|s| s.width).collect();
                    let plan = fit::plan_visible_segments(&widths, sep_width, content_width);

                    // Visible totals per section: the Left group anchors
                    // flush left, the Right group flush right, and the
                    // Center group centers between the two. Planned rects
                    // stay disjoint because the plan's kept total is bounded
                    // by the content width.
                    let group_total = |section: StatusBarSection| -> f32 {
                        let mut total = 0.0;
                        let mut seen = 0usize;
                        for (seg, &keep) in segments.iter().zip(plan.iter()) {
                            if keep && seg.section == section {
                                if seen > 0 {
                                    total += sep_width;
                                }
                                total += seg.width;
                                seen += 1;
                            }
                        }
                        total
                    };
                    let center_total = group_total(StatusBarSection::Center);
                    let right_total = group_total(StatusBarSection::Right);

                    // Draw only the plan's visible segments, at planned
                    // rects: Left flush left, Right flush right, Center
                    // centered between the flanks. The rects are disjoint by
                    // construction, so a crowded row cannot smear one
                    // section into the next; the clip rect stays as a
                    // backstop.
                    ui.set_clip_rect(ui.max_rect());
                    let row = ui.max_rect();
                    let seg_rect = |x: f32, width: f32| {
                        egui::Rect::from_min_size(
                            egui::pos2(x, row.top()),
                            egui::vec2(width, row.height()),
                        )
                    };

                    // Draw one section's visible segments sequentially from
                    // `x_start`, separators between drawn neighbors, and
                    // return the end x.
                    let mut draw_group =
                        |ui: &mut egui::Ui, section: StatusBarSection, x_start: f32| -> f32 {
                            let mut x = x_start;
                            let mut first = true;
                            for (seg, &keep) in segments.iter().zip(plan.iter()) {
                                if !keep || seg.section != section {
                                    continue;
                                }
                                if !first {
                                    ui.put(
                                        seg_rect(x, sep_width),
                                        egui::Label::new(make_sep(separator)),
                                    );
                                    x += sep_width;
                                }
                                if let Some(a) =
                                    render_widget(ui, seg_rect(x, seg.width), seg.widget, &seg.text)
                                {
                                    action = Some(a);
                                }
                                x += seg.width;
                                first = false;
                            }
                            x
                        };

                    let left_end = draw_group(ui, StatusBarSection::Left, row.left());
                    let right_start = row.right() - right_total;
                    draw_group(ui, StatusBarSection::Right, right_start);
                    let between = row.right() - right_total - left_end;
                    let center_x = left_end + ((between - center_total) * 0.5).max(0.0);
                    draw_group(ui, StatusBarSection::Center, center_x);
                });
            });

        (bar_height, action)
    }
}

impl Default for StatusBarUI {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for StatusBarUI {
    fn drop(&mut self) {
        self.system_monitor.stop();
        self.disk_monitor.stop();
    }
}
