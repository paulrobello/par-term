//! `ApplicationHandler` impl for `WindowManager`.
//!
//! Implements the winit `ApplicationHandler` trait: `resumed`, `window_event`,
//! and the top-level `about_to_wait` coordinator for all windows.

use crate::app::AppEvent;
#[cfg(target_os = "macos")]
use crate::app::display_recovery::display_change_gate;
use crate::app::handler::wake::{
    WakeRequest, apply_wake_decision, fold_cli_exit_deadline, reduce_wake_requests,
};
use crate::app::window_manager::WindowManager;

use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

impl ApplicationHandler<AppEvent> for WindowManager {
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            #[cfg(target_os = "macos")]
            AppEvent::DisplayConfigurationChanged => {
                log::info!(
                    "Display configuration changed; forcing surface reconfigure for {} window(s)",
                    self.windows.len()
                );
                for window_state in self.windows.values_mut() {
                    // An OS-driven display change is external activity: exit
                    // quiesce so the reconfigure's redraw passes the gate.
                    window_state
                        .focus_state
                        .idle
                        .note_activity(Instant::now(), "display configuration changed");
                    window_state.force_surface_reconfigure();
                }
                display_change_gate().clear();
            }
            AppEvent::UiTestStep(step) => self.run_ui_test_step(&step),
            AppEvent::UiTestFinish => self.ui_test_finish(event_loop),
            AppEvent::WorkflowReady(id) => {
                if let Some(window) = self.windows.get_mut(&id) {
                    window.poll_workflow(self.workflow_proxy.clone().map(|proxy| (proxy, id)));
                }
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // Create the first window on app resume (or if all windows were closed on some platforms)
        if self.windows.is_empty() {
            if !self.auto_restore_done {
                self.auto_restore_done = true;

                // Auto-restore arrangement takes precedence when configured
                if let Some(ref name) = self
                    .config
                    .load()
                    .session_restore
                    .auto_restore_arrangement
                    .clone()
                    && !name.is_empty()
                    && self.arrangement_manager.find_by_name(name).is_some()
                {
                    log::info!("Auto-restoring arrangement: {}", name);
                    self.restore_arrangement_by_name(name, event_loop);
                    self.launch_mux_auto_attach();
                    return;
                }

                // Fall back to session restore if no arrangement
                if self.config.load().session_restore.restore_session
                    && self.restore_session(event_loop)
                {
                    self.launch_mux_auto_attach();
                    return;
                }
            }
            self.create_window(event_loop);
            self.launch_mux_auto_attach();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        // Check if this event is for the settings window
        if self.is_settings_window(window_id) {
            if let Some(action) = self.handle_settings_window_event(event) {
                use crate::settings_window::SettingsWindowAction;
                match action {
                    SettingsWindowAction::Close => {
                        // Closed by close_settings_window_if_requested below
                    }
                    SettingsWindowAction::ApplyConfig(config) => {
                        // Apply live config changes to all terminal windows
                        log::debug!(
                            "SETTINGS: ApplyConfig shader={:?}",
                            config.shader.custom_shader
                        );
                        self.apply_config_to_windows(&config);
                    }
                    SettingsWindowAction::SaveConfig(config) => {
                        self.save_config_from_settings(config);
                    }
                    SettingsWindowAction::ApplyShader(shader_result) => {
                        let _ = self.apply_shader_from_editor(&shader_result.source);
                    }
                    SettingsWindowAction::ApplyCursorShader(cursor_shader_result) => {
                        let _ = self.apply_cursor_shader_from_editor(&cursor_shader_result.source);
                    }
                    SettingsWindowAction::TestNotification => {
                        // Send a test notification to verify permissions
                        self.send_test_notification();
                    }
                    SettingsWindowAction::SaveProfiles(profiles) => {
                        self.save_profiles_from_settings(profiles);
                    }
                    SettingsWindowAction::StartCoprocess(index) => {
                        log::debug!("Handler: received StartCoprocess({})", index);
                        self.start_coprocess(index);
                    }
                    SettingsWindowAction::StopCoprocess(index) => {
                        log::debug!("Handler: received StopCoprocess({})", index);
                        self.stop_coprocess(index);
                    }
                    SettingsWindowAction::StartScript(index) => {
                        crate::debug_info!("SCRIPT", "Handler: received StartScript({})", index);
                        self.start_script(index);
                    }
                    SettingsWindowAction::StopScript(index) => {
                        log::debug!("Handler: received StopScript({})", index);
                        self.stop_script(index);
                    }
                    SettingsWindowAction::OpenLogFile => {
                        let log_path = crate::debug::log_path();
                        log::info!("Opening log file: {}", log_path.display());
                        if let Err(e) = open::that(&log_path) {
                            log::error!("Failed to open log file: {}", e);
                        }
                    }
                    SettingsWindowAction::SaveArrangement(name) => {
                        self.save_arrangement(name, event_loop);
                    }
                    SettingsWindowAction::RestoreArrangement(id) => {
                        self.restore_arrangement(id, event_loop);
                    }
                    SettingsWindowAction::DeleteArrangement(id) => {
                        self.delete_arrangement(id);
                    }
                    SettingsWindowAction::RenameArrangement(id, new_name) => {
                        self.rename_arrangement(id, new_name);
                    }
                    SettingsWindowAction::MoveArrangementUp(id) => {
                        self.move_arrangement_up(id);
                    }
                    SettingsWindowAction::MoveArrangementDown(id) => {
                        self.move_arrangement_down(id);
                    }
                    SettingsWindowAction::ReplaceArrangement(id) => {
                        self.replace_arrangement(id, event_loop);
                    }
                    SettingsWindowAction::ForceUpdateCheck => {
                        self.force_update_check_for_settings();
                    }
                    SettingsWindowAction::InstallUpdate(_version) => {
                        // The update is handled asynchronously inside SettingsUI.
                        // The InstallUpdate action is emitted for logging purposes.
                        log::info!("Self-update initiated from settings UI");
                    }
                    SettingsWindowAction::IdentifyPanes => {
                        // Flash pane index overlays on all terminal windows
                        for window_state in self.windows.values_mut() {
                            window_state.show_pane_indices(std::time::Duration::from_secs(3));
                        }
                    }
                    SettingsWindowAction::InstallShellIntegration => {
                        match crate::shell_integration_installer::install(None) {
                            Ok(result) => {
                                log::info!(
                                    "Shell integration installed for {:?} at {:?}",
                                    result.shell,
                                    result.script_path
                                );
                                if let Some(sw) = &mut self.settings_window {
                                    sw.request_redraw();
                                }
                            }
                            Err(e) => {
                                log::error!("Failed to install shell integration: {}", e);
                            }
                        }
                    }
                    SettingsWindowAction::UninstallShellIntegration => {
                        match crate::shell_integration_installer::uninstall() {
                            Ok(_) => {
                                log::info!("Shell integration uninstalled");
                                if let Some(sw) = &mut self.settings_window {
                                    sw.request_redraw();
                                }
                            }
                            Err(e) => {
                                log::error!("Failed to uninstall shell integration: {}", e);
                            }
                        }
                    }
                    SettingsWindowAction::AssistantPromptsChanged => {
                        for window_state in self.windows.values_mut() {
                            window_state
                                .overlay_ui
                                .ai_inspector
                                .refresh_assistant_prompts();
                            window_state.focus_state.needs_redraw = true;
                            if let Some(window) = &window_state.window {
                                window.request_redraw();
                            }
                        }
                    }
                    SettingsWindowAction::None => {}
                }
            }
            self.close_settings_window_if_requested();
            return;
        }

        // Check if this is a resize event (before the event is consumed)
        let is_resize = matches!(event, WindowEvent::Resized(_));

        // Route event to the appropriate terminal window
        let (should_close, shader_states, grid_size) =
            if let Some(window_state) = self.windows.get_mut(&window_id) {
                if is_resize {
                    window_state.debug.last_window_resize_at = Some(Instant::now());
                    window_state.debug.announced_post_resize_present = false;
                }
                let close = window_state.handle_window_event(event_loop, event);
                // Capture shader states to sync to settings window
                let states = (
                    window_state.config.load().shader.custom_shader_enabled,
                    window_state.config.load().shader.cursor_shader_enabled,
                );
                // Capture grid size if this was a resize
                let size = if is_resize {
                    window_state.renderer.as_ref().map(|r| r.grid_size())
                } else {
                    None
                };
                (close, Some(states), size)
            } else {
                (false, None, None)
            };

        // Sync shader states to settings window to prevent it from overwriting keybinding toggles
        if let (Some(settings_window), Some((custom_enabled, cursor_enabled))) =
            (&mut self.settings_window, shader_states)
        {
            settings_window.sync_shader_states(custom_enabled, cursor_enabled);
        }

        // Update settings window with new terminal dimensions after resize
        // (settings_grid_w_h shows the live grid, so it must re-render)
        if let (Some(settings_window), Some((cols, rows))) = (&mut self.settings_window, grid_size)
        {
            settings_window.settings_ui.update_current_size(cols, rows);
            settings_window.request_redraw();
        }

        // Close window if requested
        if should_close {
            self.close_window(window_id);
        }

        // Exit if no windows remain
        if self.should_exit {
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Check CLI timing-based options (exit-after, screenshot, command)
        self.check_cli_timers();

        // Hand a known-good session snapshot to the panic hook. Here rather than
        // in a window event, because no WindowState is part-way through mutation
        // between events — which is what makes the snapshot safe to serialize.
        self.publish_crash_snapshot();

        // Check for updates (respects configured frequency)
        self.check_for_updates();

        // Process menu events
        // Find the actually focused window (the one with is_focused == true)
        let focused_window = self.get_focused_window_id();
        self.process_menu_events(event_loop, focused_window);
        // UX.md MN2/MN3: rebuild the menus when the bindings changed (any
        // config path), and apply the focused window's enabled/checked state.
        self.sync_menus();

        // Check if any window requested opening the settings window
        // Also collect shader reload results for propagation to standalone settings window
        let mut open_settings = false;
        let mut open_settings_section: Option<&'static str> = None;
        let mut background_shader_result: Option<Option<String>> = None;
        let mut cursor_shader_result: Option<Option<String>> = None;
        let mut profiles_to_update: Option<Vec<crate::profile::Profile>> = None;
        let mut arrangement_restore_name: Option<String> = None;
        let mut reload_dynamic_profiles = false;
        let mut config_changed_by_agent = false;
        let mut pending_moves: Vec<(WindowId, crate::app::window_manager::MoveTabRequest)> =
            Vec::new();
        // Every window's desired wake cadence, reduced to one decision after the
        // loop. See `crate::app::handler::wake`.
        let mut wake_requests: Vec<WakeRequest> = Vec::with_capacity(self.windows.len());

        for (window_id, window_state) in self.windows.iter_mut() {
            if window_state.overlay_state.open_settings_window_requested {
                window_state.overlay_state.open_settings_window_requested = false;
                open_settings = true;
            }
            if let Some(section) = window_state.overlay_state.open_settings_section.take() {
                open_settings_section = Some(section);
            }

            // Check for arrangement restore request from keybinding
            if let Some(name) = window_state
                .overlay_state
                .pending_arrangement_restore
                .take()
            {
                arrangement_restore_name = Some(name);
            }

            // Check for dynamic profile reload request from keybinding
            if window_state.overlay_state.reload_dynamic_profiles_requested {
                window_state.overlay_state.reload_dynamic_profiles_requested = false;
                reload_dynamic_profiles = true;
            }

            // Check if profiles menu needs updating (from profile modal save)
            if window_state.overlay_state.profiles_menu_needs_update {
                window_state.overlay_state.profiles_menu_needs_update = false;
                // Get a copy of the profiles for menu update
                profiles_to_update = Some(window_state.overlay_ui.profile_manager.to_vec());
            }

            // Drain any pending "Move Tab to (New/Existing) Window" request.
            // Actual move happens after the loop so we can take `&mut self`
            // on `WindowManager`.
            if let Some(req) = window_state.overlay_ui.pending_move_tab_request.take() {
                pending_moves.push((*window_id, req));
            }

            window_state
                .poll_workflow(self.workflow_proxy.clone().map(|proxy| (proxy, *window_id)));
            wake_requests.extend(window_state.about_to_wait());

            // If an agent/MCP config update was applied, sync to WindowManager's
            // config so that subsequent saves (update checker, settings) don't
            // overwrite the agent's changes.
            if window_state.render_loop.config_changed_by_agent {
                window_state.render_loop.config_changed_by_agent = false;
                config_changed_by_agent = true;
            }

            // Collect shader reload results and clear them from window_state
            if let Some(result) = window_state
                .shader_state
                .background_shader_reload_result
                .take()
            {
                background_shader_result = Some(result);
            }
            if let Some(result) = window_state.shader_state.cursor_shader_reload_result.take() {
                cursor_shader_result = Some(result);
            }
        }

        // Persist config changes windows made on their own this tick, through
        // Settings' baseline when it is open.
        self.poll_config_watcher();
        self.persist_window_config_changes();

        // One process-wide roster scan serves every window (ARC-013); the
        // changed window's redraw is requested inside.
        #[cfg(feature = "mux")]
        let _ = self.roster_scan.poll(&mut self.windows);

        self.sync_move_tab_candidates();

        // Process any "Move Tab to (New/Existing) Window" requests drained
        // above. Each call may mutate `self.windows` (creating a new window,
        // removing an empty source), so we do this outside the main loop.
        for (source_window_id, req) in pending_moves {
            self.move_tab(event_loop, source_window_id, req.tab_id, req.destination);
        }

        // Tree picker (UX.md A15): the cross-window snapshot for open
        // pickers, then any jump chosen last frame.
        self.refresh_tree_pickers();
        self.apply_tree_picker_jumps();

        // Profiles opened in new windows (UX.md PR3) need the event loop.
        self.open_pending_profile_windows(event_loop);

        // Sync agent config changes to WindowManager and settings window
        // so other saves (update checker, settings) don't overwrite the agent's changes.
        // ARC-022: own writes no longer reload from disk, so the shared config
        // is fanned out to the windows that did not make the change.
        if config_changed_by_agent
            && let Some(window_config) = self
                .focused_window()
                .map(|ws| Arc::clone(&ws.config.load()))
        {
            log::info!("CONFIG: syncing agent config changes to WindowManager");
            self.apply_shared_config_to_windows(window_config);
            // Force-update the settings window's config copy so it doesn't
            // send stale values back via ApplyConfig/SaveConfig.
            // Must use force_update_config to bypass the has_changes guard.
            if let Some(settings_window) = &mut self.settings_window {
                settings_window.force_update_config((**self.config.load()).clone());
            }
        }

        // Check for dynamic profile updates
        while let Some(update) = self.dynamic_profile_manager.try_recv() {
            self.dynamic_profile_manager.update_status(&update);

            // Merge into all window profile managers
            for window_state in self.windows.values_mut() {
                crate::profile::dynamic::merge_dynamic_profiles(
                    &mut window_state.overlay_ui.profile_manager,
                    &update.profiles,
                    &update.url,
                    &update.conflict_resolution,
                );
                window_state.overlay_state.profiles_menu_needs_update = true;
            }

            log::info!(
                "Dynamic profiles updated from {}: {} profiles{}",
                update.url,
                update.profiles.len(),
                update
                    .error
                    .as_ref()
                    .map_or(String::new(), |e| format!(" (error: {e})"))
            );

            // Ensure profiles_to_update is refreshed after dynamic merge
            if let Some(window_state) = self.focused_window() {
                profiles_to_update = Some(window_state.overlay_ui.profile_manager.to_vec());
            }
        }

        // Trigger dynamic profile refresh if requested via keybinding
        if reload_dynamic_profiles {
            // Propagate the global `allow_http_profiles` flag into each source before
            // refreshing, consistent with how the initial fetch was set up.
            let mut sources = self.config.load().dynamic_profile_sources.clone();
            for src in &mut sources {
                src.allow_http = self.config.load().security.allow_http_profiles;
            }
            self.dynamic_profile_manager
                .refresh_all(&sources, &self.runtime);
        }

        // Update profiles menu if profiles changed
        if let Some(profiles) = profiles_to_update
            && let Some(menu) = &mut self.menu
        {
            let profile_refs: Vec<&crate::profile::Profile> = profiles.iter().collect();
            menu.update_profiles(&profile_refs);
        }

        // Open settings window if requested (F12 or Cmd+,)
        if open_settings {
            self.open_settings_window(event_loop);
        }

        // Deep link to a section (drawer "Manage", save_arrangement keybinding)
        if let Some(section) = open_settings_section
            && let Some(sw) = &mut self.settings_window
        {
            sw.settings_ui.open_section(section);
            sw.request_redraw();
        }

        // Restore arrangement if requested via keybinding
        if let Some(name) = arrangement_restore_name {
            self.restore_arrangement_by_name(&name, event_loop);
        }

        // Propagate shader reload results to standalone settings window
        if let Some(settings_window) = &mut self.settings_window {
            if let Some(result) = background_shader_result {
                match result {
                    Some(err) => settings_window.set_shader_error(Some(err)),
                    None => settings_window.clear_shader_error(),
                }
            }
            if let Some(result) = cursor_shader_result {
                match result {
                    Some(err) => settings_window.set_cursor_shader_error(Some(err)),
                    None => settings_window.clear_cursor_shader_error(),
                }
            }
        }

        // Close any windows that have is_shutting_down set
        // This handles deferred closes from quit confirmation, tab bar close, and shell exit
        let shutting_down: Vec<_> = self
            .windows
            .iter()
            .filter(|(_, ws)| ws.is_shutting_down)
            .map(|(id, _)| *id)
            .collect();

        // TW2: when this batch empties the app, capture the full
        // multi-window session before the first close — the deferred
        // closes below tear down one window at a time and the
        // last-window save alone records only the final survivor.
        if !shutting_down.is_empty() && shutting_down.len() == self.windows.len() {
            self.save_session_for_quit();
        }

        for window_id in shutting_down {
            self.close_window(window_id);
        }

        // Drive the script command loop.
        //
        // This must not be gated on the settings window being open: the same
        // call forwards terminal events into running scripts and executes the
        // commands they send back (`Notify`, `RunCommand`, `ChangeConfig`,
        // `WriteText`). Gating it made scripting inert in normal use — only a
        // user who happened to have Settings open got a working script runtime.
        // Its settings-UI update is guarded internally, so the call is a no-op
        // for the UI when no settings window exists.
        self.sync_script_running_state();

        // Plugin event subscriptions ride the same wake: reconcile each
        // window's plugin forwarders onto its tab terminals and deliver
        // drained events to the running plugin processes.
        self.sync_plugin_events();

        // Coprocess state, by contrast, is purely a settings-window mirror:
        // its reads *drain* the core's stdout/stderr line buffers, which are
        // bounded and self-trimming, so draining them with nothing to display
        // would discard output the user would otherwise see on opening
        // Settings. Keep it gated. It and the script sweep redraw the window
        // themselves when the mirrored state actually changed (ARC-009).
        if self.settings_window.is_some() {
            self.sync_coprocess_running_state();
        }

        // Exit if no windows remain
        if self.should_exit {
            event_loop.exit();
            return;
        }

        if let Some(settings) = &mut self.settings_window
            && let Some(wake_at) = settings.take_due_repaint(Instant::now())
        {
            wake_requests.push(WakeRequest {
                needs_poll: false,
                wake_at: Some(wake_at),
                // The Settings window is a plain timed repaint; it never
                // settles into the O1 idle `Wait` (its own wake is due now).
                wait_for_event: false,
            });
        }

        // Fold every window's cadence into the event loop's control flow.
        // The CLI deadline (`--exit-after`) joins the minimum: a fully
        // quiesced loop blocks in `Wait` where no iteration runs to fire
        // `check_cli_timers`, so the deadline must own a wake of its own.
        let exit_deadline = self
            .start_time
            .zip(self.runtime_options.exit_after)
            .map(|(start, secs)| start + Duration::from_secs_f64(secs));
        if let Some(decision) = reduce_wake_requests(&wake_requests) {
            apply_wake_decision(event_loop, fold_cli_exit_deadline(decision, exit_deadline));
        }
    }
}
