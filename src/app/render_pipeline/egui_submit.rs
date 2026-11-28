//! egui frame rendering for the GPU submit pipeline.
//!
//! `render_egui_frame` runs all egui dialogs and overlay panels for the current
//! frame (phase 3 of the render cycle). It is split from `gpu_submit.rs` to keep
//! that module within the 500-line target while grouping the egui-specific logic
//! in one place. The state the egui closure reads is captured by the named
//! functions in `egui_snapshot`.

use super::agent_shader_dialog;
use super::egui_overlays;
use super::egui_snapshot;
use super::plugin_overlay_render;
use super::types::PostRenderActions;
use crate::app::window_state::WindowState;
use crate::badge::{BadgeInsets, render_badge};
use crate::progress_bar::{ProgressBarSnapshot, render_progress_bars};

/// Parameters for [`WindowState::render_egui_frame`], bundled to stay within
/// the clippy `too_many_arguments` limit.
pub(super) struct RenderEguiParams<'a> {
    pub(super) actions: &'a mut PostRenderActions,
    pub(super) hovered_mark: &'a Option<crate::config::ScrollbackMark>,
    pub(super) window_size_for_badge: Option<&'a winit::dpi::PhysicalSize<u32>>,
    pub(super) progress_snapshot: &'a Option<ProgressBarSnapshot>,
    pub(super) visible_lines: usize,
    pub(super) scrollback_len: usize,
    pub(super) any_modal_visible: bool,
    pub(super) show_scrollbar: bool,
    /// Keep the status bar aligned with the reserved scrollbar strip.
    pub(super) reserve_scrollbar_strip: bool,
}

impl WindowState {
    /// Run all egui dialogs and overlay panels for the current frame (phase 3).
    ///
    /// Takes pre-captured state values and updates `actions` with deferred UI responses.
    /// Returns the egui output (`FullOutput` + `Context`) needed by the wgpu render call,
    /// or `None` if the egui context/window is not yet initialised for this window.
    pub(super) fn render_egui_frame(
        &mut self,
        params: RenderEguiParams<'_>,
    ) -> Option<(egui::FullOutput, egui::Context)> {
        let RenderEguiParams {
            actions,
            hovered_mark,
            window_size_for_badge,
            progress_snapshot,
            visible_lines,
            scrollback_len,
            any_modal_visible,
            show_scrollbar,
            reserve_scrollbar_strip,
        } = params;
        let egui_start = std::time::Instant::now();

        // Everything the egui closure reads from outside itself is captured
        // first: the closure borrows all of `self`.
        let egui_snapshot::FpsOverlayInputs {
            show: show_fps,
            fps: fps_value,
            frame_time_ms,
        } = egui_snapshot::fps_overlay(self);
        let egui_snapshot::StatusBarInputs {
            badge: badge_state,
            session_variables: status_bar_session_vars,
            session_chip,
        } = egui_snapshot::status_bars(self);
        let egui_snapshot::BarHeights {
            tmux_status_bar: badge_tmux_sb_height,
            custom_status_bar: badge_custom_sb_height,
        } = egui_snapshot::bar_heights(self);
        let egui_snapshot::TabContext {
            pending_action_target_note,
            move_gateway_active,
            move_tab_count,
            move_candidates,
            context_has_multiple_panes: context_tab_has_multiple_panes,
            context_demote_refusal,
        } = egui_snapshot::tab_context(self);
        let egui_snapshot::PaneOutlines {
            identify: pane_identify_bounds,
            broadcast: broadcast_outlines,
            hint_badges: pane_hint_badges,
        } = egui_snapshot::pane_outlines(self);
        let egui_snapshot::PluginOverlays {
            overlays: plugin_overlays,
            focused_plugin: focused_overlay_plugin,
        } = egui_snapshot::plugin_overlays(self);
        // Widget interactions collected inside the closure; applied after it
        // through PostRenderActions (the closure cannot run host code).
        let mut overlay_interactions: Vec<super::plugin_overlay_ui::OverlayInteraction> =
            Vec::new();
        let egui_snapshot::DemoteOverlay {
            snapshot: demote_snapshot,
            pane_bounds: demote_pane_bounds,
        } = egui_snapshot::demote_overlay(self);

        // Pane-rename submit collected inside the egui closure below; the
        // egui state borrow spans the closure, so the rename itself runs
        // after the block ends.
        let mut pane_rename_submit: Option<(crate::pane::PaneId, String)> = None;
        // Set when the palette opens inside the closure; the directory
        // refresh needs `&mut self`, so it runs after the closure.
        let mut refresh_mux_directory = false;
        let pane_hint_banner = self.pane_hint_banner();
        let toast_top_inset = egui_snapshot::toast_top_inset(self);
        let egui_snapshot::ImeOverlay {
            preedit: ime_preedit,
            cursor_rect: ime_cursor_logical,
        } = egui_snapshot::ime_overlay(self);

        // par-mux held panes (`%pane-exited`) in the active tab: the
        // exited banner's geometry, captured before the egui borrow; a
        // Restart click is applied after the closure.
        #[cfg(feature = "mux")]
        let exited_pane_banners = super::exited_pane_overlay::gather_exited_pane_banners(
            &self.tmux_state,
            self.tab_manager.active_tab(),
            self.window
                .as_ref()
                .map(|w| w.scale_factor() as f32)
                .unwrap_or(1.0),
        );
        #[cfg(feature = "mux")]
        let mut exited_pane_restart: Option<par_term_tmux::TmuxPaneId> = None;

        let result = if let Some(window) = self.window.as_ref() {
            if let (Some(egui_ctx), Some(egui_state)) = (&self.egui.ctx, &mut self.egui.state) {
                let mut raw_input = egui_state.take_egui_input(window);

                // Inject pending events from menu accelerators (Cmd+V/C/A intercepted by muda)
                raw_input.events.append(&mut self.egui.pending_events);

                // When no modal UI overlay is visible, filter out Tab key events to prevent
                // egui's default focus navigation from stealing Tab/Shift+Tab from the terminal.
                if !any_modal_visible {
                    raw_input.events.retain(|e| {
                        !matches!(
                            e,
                            egui::Event::Key {
                                key: egui::Key::Tab,
                                ..
                            }
                        )
                    });
                }

                let egui_output = egui_ctx.run_ui(raw_input, |ctx| {
                    // FPS overlay (top-right corner)
                    egui_overlays::render_fps_overlay(ctx, show_fps, fps_value, frame_time_ms);

                    // Resize overlay (centered)
                    egui_overlays::render_resize_overlay(
                        ctx,
                        self.overlay_state.resize_overlay_visible,
                        self.overlay_state.resize_dimensions,
                    );

                    // Copy mode status bar overlay (bottom-left)
                    {
                        let mode_text = if self.copy_mode.is_searching {
                            "SEARCH"
                        } else {
                            match self.copy_mode.visual_mode {
                                crate::copy_mode::VisualMode::None => "COPY",
                                crate::copy_mode::VisualMode::Char => "VISUAL",
                                crate::copy_mode::VisualMode::Line => "V-LINE",
                                crate::copy_mode::VisualMode::Block => "V-BLOCK",
                            }
                        };
                        let status = self.copy_mode.status_text();
                        egui_overlays::render_copy_mode_status_bar(
                            ctx,
                            self.copy_mode.active,
                            self.config.load().copy_mode.copy_mode_show_status,
                            self.copy_mode.is_searching,
                            self.copy_mode.visual_mode,
                            mode_text,
                            &status,
                        );
                    }

                    // IME preedit (composing) text at the terminal cursor
                    egui_overlays::render_ime_preedit_overlay(
                        ctx,
                        ime_preedit.as_deref(),
                        ime_cursor_logical,
                    );

                    // Toasts, mode banner, leader which-key, demote (OV7/OV8)
                    super::egui_dialogs::render_notifications(
                        ctx,
                        &self.overlay_state,
                        pane_hint_banner,
                        toast_top_inset,
                        (demote_snapshot, demote_pane_bounds),
                        actions,
                    );

                    // Scrollbar mark tooltip (near mouse pointer)
                    egui_overlays::render_scrollbar_mark_tooltip(ctx, hovered_mark.as_ref());

                    // Render tab bar if visible (action handled after closure)
                    let tab_bar_right_reserved =
                        if self.overlay_ui.ai_inspector.open {
                            self.overlay_ui.ai_inspector.consumed_width()
                        } else {
                            0.0
                        } + self.overlay_ui.profile_drawer_ui.consumed_width();
                    // Populate move-tab context so the right-click context
                    // menu has fresh state. Values captured before the closure
                    // to avoid borrowing `self` for `is_gateway_active()`
                    // while the closure already uniquely borrows `*self`.
                    self.tab_bar_ui.set_move_tab_context(
                        move_gateway_active,
                        move_tab_count,
                        move_candidates.clone(),
                        context_tab_has_multiple_panes,
                        context_demote_refusal,
                    );
                    actions.tab_action = self.tab_bar_ui.render(
                        ctx,
                        &self.tab_manager,
                        &self.config.load(),
                        &self.overlay_ui.profile_manager,
                        tab_bar_right_reserved,
                        &session_chip,
                    );

                    // Render tmux status bar if connected
                    self.overlay_ui.tmux_status_bar_ui.render(
                        ctx,
                        &self.config.load(),
                        self.tmux_state.tmux_session.as_ref(),
                        self.tmux_state.tmux_session_name.as_deref(),
                    );

                    // Render custom status bar
                    if let Some(ref session_vars) = status_bar_session_vars {
                        let (_bar_height, status_bar_action) = self.status_bar_ui.render(
                            ctx,
                            &self.config.load(),
                            session_vars,
                            self.is_fullscreen,
                            reserve_scrollbar_strip,
                        );
                        if status_bar_action
                            == Some(crate::status_bar::StatusBarAction::ShowUpdateDialog)
                        {
                            self.update_state.show_dialog = true;
                        }
                        if status_bar_action
                            == Some(crate::status_bar::StatusBarAction::OpenAgentUsagePanel)
                        {
                            self.overlay_ui.agent_usage_panel.open();
                        }
                        if status_bar_action
                            == Some(crate::status_bar::StatusBarAction::OpenAgentPalette)
                        {
                            // The palette is the roster's list surface (A2b
                            // task 3) — runtime rows joined at open time.
                            super::egui_dialogs::open_command_palette_with_runtime_rows(
                                &self.status_bar_ui,
                                &self.agent_commands,
                                &mut self.crash_triage,
                                &self.config,
                                &mut self.overlay_ui.command_palette,
                                &self.overlay_ui.profile_manager,
                                &self.keybinding_registry,
                                #[cfg(feature = "mux")]
                                &self.tmux_state,
                            );
                            refresh_mux_directory = true;
                        }
                    }

                    // Show help UI
                    self.overlay_ui.help_ui.show(
                        ctx,
                        &self.keybinding_registry,
                        &self.config.load().keybindings,
                    );

                    // Show clipboard history UI and collect action
                    actions.clipboard = self.overlay_ui.clipboard_history_ui.show(ctx);

                    // Show command history UI and collect action
                    self.overlay_ui
                        .sync_picker_chords(&self.keybinding_registry);
                    actions.command_history = self.overlay_ui.command_history_ui.show(ctx);

                    // Show paste special UI and collect action
                    actions.paste_special = self.overlay_ui.paste_special_ui.show(ctx);

                    // Pane-title rename popup (right-click a pane title bar,
                    // or the `rename_pane` action on the focused pane). The
                    // closure cannot take a whole-&mut-self method (the
                    // egui state borrow above), so the submit is applied
                    // after the egui block ends.
                    if let crate::pane_rename_ui::PaneRenameOutcome::Submit { pane_id, name } =
                        self.overlay_ui.pane_rename_ui.render(ctx)
                    {
                        pane_rename_submit = Some((pane_id, name));
                    }

                    // Adopt kind-picker popup (the `adopt_pane_agent`
                    // action opens it; a kind row click adopts the pane).
                    // Routed through `actions` like the pane context menu.
                    if let Some((pane_id, kind)) = self.overlay_ui.pane_adopt_ui.render(ctx) {
                        actions.adopt_pane = Some((pane_id, kind));
                    }

                    // Show search UI and collect action
                    actions.search =
                        self.overlay_ui
                            .search_ui
                            .show(ctx, visible_lines, scrollback_len);

                    // Show command palette and collect the chosen action
                    actions.command_palette = self.overlay_ui.command_palette.show(ctx);

                    // Show agent-usage panel; `r` inside it requests a rescan
                    if let Some(crate::agent_usage::panel::PanelAction::RefreshRequested) = self
                        .overlay_ui
                        .agent_usage_panel
                        .show(ctx, self.status_bar_ui.usage_snapshot())
                    {
                        self.status_bar_ui.refresh_usage_now();
                    }

                    // Show AI Inspector panel and collect action
                    actions.inspector = self
                        .overlay_ui
                        .ai_inspector
                        .show(ctx, &self.agent_state.available_agents);

                    // Pane context menu (UX.md V10): rows show live chords.
                    {
                        let registry = &self.keybinding_registry;
                        let chord_for = |id: &str| {
                            registry
                                .chord_for_action(id)
                                .map(|combo| crate::command_palette::catalog::chord_display(&combo))
                        };
                        if let Some(choice) =
                            self.overlay_ui.pane_context_menu.render(ctx, &chord_for)
                        {
                            actions.pane_menu = Some(choice);
                        }
                    }

                    // Tree picker (UX.md A15): the chosen jump is applied
                    // by the window manager, which may focus another window.
                    if let Some(target) = self.overlay_ui.tree_picker_ui.show(ctx) {
                        self.overlay_ui.pending_tree_jump = Some(target);
                    }

                    // Session picker (par-mux + tmux, UX.md A16)
                    actions.session_picker = super::session_picker_render::show_session_picker(
                        ctx,
                        &mut self.overlay_ui.tmux_session_picker_ui,
                        &self.config,
                        &self.tmux_state,
                    );

                    // Show shader install dialog if visible
                    actions.shader_install = self.overlay_ui.shader_install_ui.show(ctx);

                    // Show integrations welcome dialog if visible
                    actions.integrations = self.overlay_ui.integrations_ui.show(ctx);

                    // Show close confirmation dialog if visible
                    actions.close_confirm = self.overlay_ui.close_confirmation_ui.show(ctx);

                    // Show par-mux last-tab close dialog if visible
                    actions.mux_last_tab = self.overlay_ui.mux_last_tab_ui.show(ctx);

                    // Show quit confirmation dialog if visible
                    actions.quit_confirm = self.overlay_ui.quit_confirmation_ui.show(ctx);

                    // Show remote shell install dialog if visible
                    actions.remote_install = self.overlay_ui.remote_shell_install_ui.show(ctx);

                    // Show SSH Quick Connect dialog if visible
                    actions.ssh_connect = self.overlay_ui.ssh_connect_ui.show(ctx);

                    // Render update dialog overlay
                    super::egui_dialogs::render_update_dialog(
                        ctx,
                        &mut self.update_state,
                        &mut self.status_bar_ui,
                        &self.config,
                        actions,
                    );

                    // Open Profiles… popup and the Profiles drawer (UX.md
                    // PR1/PR2): one launcher, floating or pinned.
                    actions.profile_launcher = super::egui_dialogs::render_profile_launcher(
                        ctx,
                        &mut self.overlay_ui,
                        &self.config.load(),
                        badge_custom_sb_height,
                    );

                    // Render progress bar overlay
                    if let (Some(snap), Some(size)) = (progress_snapshot, window_size_for_badge) {
                        let tab_count = self.tab_manager.visible_tab_count();
                        let tb_height = self.tab_bar_ui.get_height(tab_count, &self.config.load());
                        let (top_inset, bottom_inset) =
                            match self.config.load().tabs.tab_bar_position {
                                par_term_config::TabBarPosition::Top => (tb_height, 0.0),
                                par_term_config::TabBarPosition::Bottom => (0.0, tb_height),
                                par_term_config::TabBarPosition::Left => (0.0, 0.0),
                            };
                        render_progress_bars(
                            ctx,
                            snap,
                            &self.config.load(),
                            size.width as f32,
                            size.height as f32,
                            top_inset,
                            bottom_inset,
                        );
                    }

                    // Pane identify overlay (large index numbers centered on each pane)
                    egui_overlays::render_pane_identify_overlay(ctx, &pane_identify_bounds);

                    // par-mux held-pane banners over the frozen screens.
                    #[cfg(feature = "mux")]
                    {
                        exited_pane_restart =
                            super::exited_pane_overlay::render_exited_pane_banners(
                                ctx,
                                &exited_pane_banners,
                            );
                    }

                    // Plugin overlays (overlay kind) sit above terminal
                    // content but below modal-mode chrome (mode-stack
                    // contract, docs/plans/2026-09-24-overlay-plugin-design.md).
                    plugin_overlay_render::render_plugin_overlays(
                        ctx,
                        &plugin_overlays,
                        &mut overlay_interactions,
                        focused_overlay_plugin.as_deref(),
                    );

                    egui_overlays::render_broadcast_outlines(ctx, &broadcast_outlines);

                    // Pane-hint selection badges — modal-mode chrome, drawn
                    // above every plugin overlay (mode-stack contract).
                    egui_overlays::render_pane_hint_overlay(ctx, &pane_hint_badges);

                    // Trigger action confirmation dialog (center modal, shown when pending_trigger_actions is non-empty)
                    egui_overlays::render_trigger_prompt_dialog(
                        ctx,
                        &mut self.trigger_state,
                        pending_action_target_note.as_deref(),
                    );

                    // Agent-command first-run confirmation (D4b). Approvals
                    // land in the store's execution queue, drained from
                    // `about_to_wait` — the egui closure cannot run
                    // `&mut self` executors.
                    egui_overlays::render_agent_command_confirm_dialog(
                        ctx,
                        &mut self.agent_commands,
                    );

                    // Agent shader first-use confirmation; drained in about_to_wait.
                    agent_shader_dialog::render_shader_change_confirm_dialog(
                        ctx,
                        &mut self.shader_state,
                    );

                    // Render file transfer progress overlay (bottom-right corner)
                    crate::app::file_transfers::render_file_transfer_overlay(
                        &self.file_transfer_state,
                        ctx,
                    );

                    // Render badge overlay (top-right corner, offset by UI insets)
                    if let (Some(badge), Some(size)) = (&badge_state, window_size_for_badge) {
                        let tab_count = self.tab_manager.visible_tab_count();
                        let tb_height = self.tab_bar_ui.get_height(tab_count, &self.config.load());

                        let top_inset = match self.config.load().tabs.tab_bar_position {
                            par_term_config::TabBarPosition::Top => tb_height,
                            _ => 0.0,
                        };
                        let bottom_inset = match self.config.load().tabs.tab_bar_position {
                            par_term_config::TabBarPosition::Bottom => tb_height,
                            _ => 0.0,
                        } + badge_tmux_sb_height
                            + badge_custom_sb_height;
                        let scrollbar_inset = if show_scrollbar {
                            self.config.load().scrollbar.scrollbar_width + 2.0
                        } else {
                            0.0
                        };
                        let right_inset = scrollbar_inset
                            + if self.overlay_ui.ai_inspector.open {
                                self.overlay_ui.ai_inspector.consumed_width()
                            } else {
                                0.0
                            };

                        let insets = BadgeInsets {
                            top: top_inset,
                            bottom: bottom_inset,
                            right: right_inset,
                        };
                        render_badge(ctx, badge, size.width as f32, size.height as f32, &insets);
                    }
                });

                // Handle egui platform output (clipboard, cursor changes, etc.)
                egui_state.handle_platform_output(window, egui_output.platform_output.clone());

                Some((egui_output, egui_ctx.clone()))
            } else {
                // egui context/state not yet initialised for this window.
                None
            }
        } else {
            // Window not yet created; skip egui rendering this frame.
            crate::debug_error!("RENDER", "egui render skipped: window is None");
            None
        };

        // Mark egui as initialized after first ctx.run_ui() - makes is_using_pointer() reliable
        if !self.egui.initialized && result.is_some() {
            self.egui.initialized = true;
        }

        // Apply the pane rename collected above (the egui state borrow has
        // ended here).
        if let Some((pane_id, name)) = pane_rename_submit {
            self.rename_pane(pane_id, &name);
        }
        #[cfg(feature = "mux")]
        if refresh_mux_directory {
            self.refresh_mux_directory();
        }
        #[cfg(not(feature = "mux"))]
        let _ = refresh_mux_directory;

        #[cfg(feature = "mux")]
        if let Some(pane) = exited_pane_restart {
            self.restart_mux_pane(pane);
        }

        // Apply the interactions the interactive overlays collected: focus
        // requests first (so a click both focuses and reports), then the
        // semantic events. Done outside the egui closure — these run host
        // code (focus bookkeeping, plugin stdin writes).
        for interaction in overlay_interactions {
            if interaction.focus_request {
                self.status_bar_ui
                    .plugin_host_mut()
                    .focus_overlay(&interaction.plugin_id);
            }
            if !interaction.widget_id.is_empty() {
                self.status_bar_ui.plugin_host_mut().send_overlay_event(
                    &interaction.plugin_id,
                    &interaction.widget_id,
                    interaction.event,
                );
            }
        }

        let debug_egui_time = egui_start.elapsed();
        self.debug.last_egui_time = debug_egui_time;

        result
    }
}

/// Helper to get the current scroll offset from the active tab.
pub(super) fn scroll_offset_from_tab(tab_manager: &crate::tab::TabManager) -> usize {
    tab_manager
        .active_tab()
        .map(|t| t.active_scroll_state().offset)
        .unwrap_or(0)
}
