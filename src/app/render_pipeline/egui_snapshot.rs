//! State the egui closure of `render_egui_frame` reads.
//!
//! The closure borrows all of `WindowState`, so every value it needs from
//! outside is captured first. Each function here captures one group under a
//! name; none of them touches the egui state.

use super::egui_overlays::PaneHintBadge;
use super::types::DemoteSnapshot;
use crate::app::tab_ops::pane_transfer::PaneTransferState;
use crate::app::window_state::WindowState;
use crate::badge::{BadgeState, SessionVariables};
use crate::pane::PaneBounds;
use crate::session_chip::SessionChip;
use par_term_scripting::protocol::PluginOverlay;
use winit::window::WindowId;

/// Inputs of the FPS overlay.
pub(super) struct FpsOverlayInputs {
    pub(super) show: bool,
    pub(super) fps: f64,
    pub(super) frame_time_ms: f64,
}

pub(super) fn fps_overlay(window_state: &WindowState) -> FpsOverlayInputs {
    let debug = &window_state.debug;
    let frame_time_ms = if !debug.frame_times.is_empty() {
        let average =
            debug.frame_times.iter().sum::<std::time::Duration>() / debug.frame_times.len() as u32;
        average.as_secs_f64() * 1000.0
    } else {
        0.0
    };
    FpsOverlayInputs {
        show: debug.show_fps_overlay,
        fps: debug.fps_value,
        frame_time_ms,
    }
}

/// What the badge, the status bar and the session chip draw with this frame.
pub(super) struct StatusBarInputs {
    /// The profile badge; `None` while badges are off.
    pub(super) badge: Option<BadgeState>,
    /// Session variables for the status bar; `None` while the bar is hidden.
    pub(super) session_variables: Option<std::sync::Arc<SessionVariables>>,
    pub(super) session_chip: SessionChip,
}

/// Refresh the per-frame status-bar widgets and capture what they draw with.
pub(super) fn status_bars(window_state: &mut WindowState) -> StatusBarInputs {
    // Profile variables follow the active tab even with badges off (the
    // Profile widget reads them); the badge itself is per-tab (B60).
    window_state.sync_tab_profile_variable();
    let badge = window_state
        .badge_state
        .enabled
        .then(|| window_state.frame_badge());
    let session_variables = {
        let config = window_state.config.load();
        let shown = config.status_bar.status_bar_enabled
            && !window_state
                .status_bar_ui
                .should_hide(&config, window_state.is_fullscreen);
        shown.then(|| {
            let live = window_state.badge_state.variables.read();
            window_state.status_bar_ui.session_variables(&live)
        })
    };

    // Refresh the agent-roster widget lines from the mux roster cache before
    // the egui closure uniquely borrows the window state. Without the `mux`
    // feature there is no cache and no widget content: the widget self-hides.
    #[cfg(feature = "mux")]
    {
        let tmux_state = &window_state.tmux_state;
        let roster = &tmux_state.agent_roster;
        // Scope the widget to the attached session: a mapped pane is by
        // construction one of this session's panes, so other sessions' agents
        // and closed-but-unreconciled panes never render.
        let visible = |pane: par_term_tmux::TmuxPaneId| tmux_state.roster_pane_visible(pane);
        window_state.status_bar_ui.agent_roster_summary = roster.summary_line(&visible);
        window_state.status_bar_ui.agent_roster_tooltip = roster.tooltip_text(&visible);
        // Tab/pane agent badges and the session chip (UX.md V1-V3), from the
        // same roster cache.
        window_state.refresh_tab_mux_views();
    }
    #[cfg(not(feature = "mux"))]
    {
        window_state.status_bar_ui.agent_roster_summary = None;
        window_state.status_bar_ui.agent_roster_tooltip = None;
    }
    let session_chip = session_chip(window_state);
    // Broadcast status-bar item (V5): the active tab's receivers while
    // broadcast is on.
    window_state.status_bar_ui.broadcast_receivers = window_state.broadcast_status_item();

    StatusBarInputs {
        badge,
        session_variables,
        session_chip,
    }
}

#[cfg(feature = "mux")]
fn session_chip(window_state: &WindowState) -> SessionChip {
    window_state.session_chip()
}

#[cfg(not(feature = "mux"))]
fn session_chip(_window_state: &WindowState) -> SessionChip {
    SessionChip::default()
}

/// Heights the badge and the overlays keep clear of.
pub(super) struct BarHeights {
    pub(super) tmux_status_bar: f32,
    pub(super) custom_status_bar: f32,
}

pub(super) fn bar_heights(window_state: &WindowState) -> BarHeights {
    let config = window_state.config.load();
    BarHeights {
        tmux_status_bar: crate::tmux_status_bar_ui::TmuxStatusBarUI::height(
            &config,
            window_state.is_tmux_connected(),
        ),
        custom_status_bar: window_state
            .status_bar_ui
            .height(&config, window_state.is_fullscreen),
    }
}

/// Tab and pane-targeting state the tab-bar overlays read.
pub(super) struct TabContext {
    /// Where the confirmation dialog's pending action is aimed.
    pub(super) pending_action_target_note: Option<String>,
    pub(super) move_gateway_active: bool,
    pub(super) move_tab_count: usize,
    pub(super) move_candidates: std::sync::Arc<[(WindowId, String)]>,
    pub(super) context_has_multiple_panes: bool,
    pub(super) context_demote_refusal: Option<&'static str>,
}

pub(super) fn tab_context(window_state: &WindowState) -> TabContext {
    // The dialog takes `&mut trigger_state` and the lookup reads
    // `tab_manager`, so the target is resolved per frame here. Resolving per
    // frame rather than at queue time keeps the named tab current.
    let pending_action_target_note = window_state.pending_action_target_note();
    let context_tab = window_state.tab_bar_ui.context_menu_tab_id();
    TabContext {
        pending_action_target_note,
        move_gateway_active: window_state.is_gateway_active(),
        move_tab_count: window_state.tab_manager.tab_count(),
        move_candidates: std::sync::Arc::clone(&window_state.overlay_ui.move_tab_candidates),
        context_has_multiple_panes: context_tab
            .and_then(|tab_id| window_state.tab_manager.get_tab(tab_id))
            .is_some_and(|tab: &crate::tab::Tab| tab.has_multiple_panes()),
        context_demote_refusal: demote_refusal(window_state, context_tab),
    }
}

#[cfg(feature = "mux")]
fn demote_refusal(
    window_state: &WindowState,
    context_tab: Option<crate::tab::TabId>,
) -> Option<&'static str> {
    context_tab.and_then(|tab_id| window_state.mux_demote_refusal(tab_id, None))
}

#[cfg(not(feature = "mux"))]
fn demote_refusal(
    _window_state: &WindowState,
    _context_tab: Option<crate::tab::TabId>,
) -> Option<&'static str> {
    None
}

/// Pane geometry the overlays draw against.
pub(super) struct PaneOutlines {
    /// Tree-order index and bounds of each visible pane; filled only while
    /// the identify overlay is shown.
    pub(super) identify: Vec<(usize, PaneBounds)>,
    /// Bounds of the active tab's broadcast receivers.
    pub(super) broadcast: Vec<PaneBounds>,
    /// Letter and bounds of each pane-hint badge.
    pub(super) hint_badges: Vec<PaneHintBadge>,
}

pub(super) fn pane_outlines(window_state: &WindowState) -> PaneOutlines {
    let active_pane_manager = || {
        window_state
            .tab_manager
            .active_tab()
            .and_then(|tab| tab.pane_manager())
    };

    // Tree-order index, drawn only on the visible panes: a zoomed pane keeps
    // the number it has unzoomed.
    let identify = if window_state.overlay_state.pane_identify_hide_time.is_some() {
        active_pane_manager()
            .map(|pane_manager| {
                let zoomed = pane_manager.zoomed_pane_id();
                pane_manager
                    .all_panes()
                    .iter()
                    .enumerate()
                    .filter(|(_, pane)| zoomed.is_none_or(|zoomed| zoomed == pane.id))
                    .map(|(index, pane)| (index, pane.bounds))
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let broadcast = window_state
        .tab_manager
        .active_tab()
        .map(|tab| tab.broadcast_outline_bounds())
        .unwrap_or_default();

    // Pane-hint selection badges: letter to pane-id assignments are captured
    // at arm time; bounds resolve live each frame so the badges track
    // resize/split changes while the mode is armed.
    let hint_badges = match &window_state.pane_hint_select {
        crate::app::pane_hint_select::PaneHintSelectState::Selecting {
            assignments, typed, ..
        } => active_pane_manager()
            .map(|pane_manager| {
                let all = pane_manager.all_panes();
                // After the first of two letters, only the labels it starts
                // stay on screen. Badges resolve from live pane state each
                // frame: a layout change that removed assigned panes simply
                // drops their badges.
                assignments
                    .iter()
                    .filter(|(label, _)| label.starts_with(typed.as_str()))
                    .filter_map(|(label, pane_id)| {
                        let pane = all.iter().find(|pane| pane.id == *pane_id)?;
                        Some(PaneHintBadge {
                            label: label.clone(),
                            bounds: pane.bounds,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    };

    PaneOutlines {
        identify,
        broadcast,
        hint_badges,
    }
}

/// Live plugin overlays and the plugin whose overlay has focus.
pub(super) struct PluginOverlays {
    pub(super) overlays: Vec<(String, PluginOverlay)>,
    pub(super) focused_plugin: Option<String>,
}

pub(super) fn plugin_overlays(window_state: &WindowState) -> PluginOverlays {
    let host = window_state.status_bar_ui.plugin_host();
    PluginOverlays {
        overlays: host
            .overlays()
            .iter()
            .map(|(id, overlay)| (id.clone(), overlay.clone()))
            .collect(),
        focused_plugin: host.focused_overlay().map(str::to_string),
    }
}

/// The demote flow's state and the bounds of the pane it would move.
pub(super) struct DemoteOverlay {
    pub(super) snapshot: DemoteSnapshot,
    pub(super) pane_bounds: Option<PaneBounds>,
}

pub(super) fn demote_overlay(window_state: &WindowState) -> DemoteOverlay {
    let snapshot = match &window_state.pane_transfer_state {
        PaneTransferState::Idle => DemoteSnapshot::Idle,
        PaneTransferState::DemotePickTab { .. } => DemoteSnapshot::PickTab,
        PaneTransferState::DemotePickPane { .. } => DemoteSnapshot::PickPane,
        PaneTransferState::DemoteChooseDirection {
            source_tab_id,
            target_tab_id,
            target_pane_id,
        } => DemoteSnapshot::ChooseDirection {
            source_tab_id: *source_tab_id,
            target_tab_id: *target_tab_id,
            target_pane_id: *target_pane_id,
        },
    };
    let pane_bounds = match snapshot {
        DemoteSnapshot::ChooseDirection {
            target_tab_id,
            target_pane_id,
            ..
        } => window_state
            .tab_manager
            .get_tab(target_tab_id)
            .and_then(|tab| tab.pane_manager())
            .and_then(|pane_manager| pane_manager.get_pane(target_pane_id))
            .map(|pane| pane.bounds),
        _ => None,
    };
    DemoteOverlay {
        snapshot,
        pane_bounds,
    }
}

/// Inputs of the IME preedit overlay: the composing text and the focused
/// cursor's rect in logical points.
pub(super) struct ImeOverlay {
    pub(super) preedit: Option<String>,
    pub(super) cursor_rect: Option<(f32, f32, f32, f32)>,
}

pub(super) fn ime_overlay(window_state: &WindowState) -> ImeOverlay {
    let scale = window_state
        .window
        .as_ref()
        .map(|window| window.scale_factor() as f32)
        .unwrap_or(1.0);
    ImeOverlay {
        preedit: window_state.overlay_state.ime_preedit.clone(),
        cursor_rect: window_state
            .focused_cursor_pixel_rect()
            .map(|(x, y, w, h)| {
                (
                    x as f32 / scale,
                    y as f32 / scale,
                    w as f32 / scale,
                    h as f32 / scale,
                )
            }),
    }
}

/// Space the tab bar holds at the top when toasts stack below it (MD4).
pub(super) fn toast_top_inset(window_state: &WindowState) -> f32 {
    match window_state.config.load().tabs.tab_bar_position {
        par_term_config::TabBarPosition::Top => window_state.tab_bar_ui.get_height(
            window_state.tab_manager.visible_tab_count(),
            &window_state.config.load(),
        ),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests;
