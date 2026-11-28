//! GPU frame submission for the render pipeline.
//!
//! `submit_gpu_frame` drives the full egui + wgpu render pass for one frame:
//! - egui overlay rendering (FPS, toast, tab bar, all dialogs)
//! - Cell / cursor / progress / scrollbar / graphics upload to the GPU
//! - Split-pane or single-pane wgpu render call
//!
//! Returns a `PostRenderActions` bundle that the caller dispatches after the
//! renderer borrow is released (`update_post_render_state` in `post_render.rs`).
//!
//! GPU state upload (phases 1–2) lives in `renderer_ops.rs`.
//! Standalone egui overlay free functions live in `egui_overlays.rs`.
//! The `render_egui_frame` method and `RenderEguiParams` live in `egui_submit.rs`.

use super::egui_submit::{RenderEguiParams, scroll_offset_from_tab};
use super::pane_render;
use super::renderer_ops::{GpuStateUpdateParams, update_gpu_renderer_state};
use super::types::{FrameRenderData, PostRenderActions};
use crate::app::window_state::WindowState;
use crate::progress_bar::ProgressBarSnapshot;
use crate::ui_constants::VISUAL_BELL_FLASH_DURATION_MS;
use par_term_render::RenderError;
use std::time::{Duration, Instant};

impl WindowState {
    /// Run egui overlays and GPU render pass.
    /// Returns collected post-render actions to handle after the renderer borrow is released.
    pub(super) fn submit_gpu_frame(&mut self, frame_data: FrameRenderData) -> PostRenderActions {
        let FrameRenderData {
            cells,
            cursor_pos: current_cursor_pos,
            cursor_style,
            shader_cursor_pos,
            shader_cursor_style,
            is_alt_screen,
            scrollback_len,
            show_scrollbar,
            visible_lines,
            scrollback_marks,
            total_lines,
            debug_url_detect_time,
        } = frame_data;

        let mut actions = PostRenderActions::default();

        let render_start = std::time::Instant::now();

        // Only the interval-gated PERF log below reads this; it is assigned
        // its real value after the render call returns, and the ZERO initial
        // value is never read on the early-return paths.
        #[allow(unused_assignments)]
        let mut debug_actual_render_time = std::time::Duration::ZERO;

        // Agent messages are drained from `about_to_wait`, not here: gating the
        // drain on a frame being drawn stalled the agent whenever the window was
        // idle or unfocused (QA-012). Doing it in both places would only repeat
        // the tick's chat-history scan and snapshot refresh.

        // Check tmux gateway state before renderer borrow to avoid borrow conflicts.
        // Note: pane_padding is in logical pixels (config); we defer DPI scaling to
        // where it's used with physical pixel coordinates (via sizing.scale_factor).
        let is_tmux_gateway = self.is_gateway_active();
        // Compute pane_count early (only needs tab_manager, not renderer) so we can
        // suppress padding when there is only one pane (no visible dividers).
        let active_pane_count = self
            .tab_manager
            .active_tab()
            .and_then(|t| t.pane_manager.as_ref())
            .map(|pm| pm.pane_count())
            .unwrap_or(0);
        let scrollbar_can_appear = self.scrollbar_can_appear();
        // In split mode, add half the divider width as a mandatory base so content
        // doesn't render under the divider line, plus the user-configured extra padding.
        // Single-pane and tmux-gateway modes use zero padding (no dividers present).
        let effective_pane_padding = if is_tmux_gateway || active_pane_count <= 1 {
            0.0
        } else {
            self.config.load().panes.pane_divider_width.unwrap_or(2.0) / 2.0
                + self.config.load().panes.pane_padding
        };

        // Calculate status bar heights before mutable renderer borrow.
        // Note: These are in logical pixels; they get scaled to physical in RendererSizing.
        let is_tmux_connected = self.is_tmux_connected();
        let status_bar_height = crate::tmux_status_bar_ui::TmuxStatusBarUI::height(
            &self.config.load(),
            is_tmux_connected,
        );
        let custom_status_bar_height = self
            .status_bar_ui
            .height(&self.config.load(), self.is_fullscreen);

        // Capture window size before mutable borrow (for badge rendering in egui)
        let window_size_for_badge = self.renderer.as_ref().map(|r| r.size());

        // Capture progress bar snapshot before mutable borrow
        let progress_snapshot = if self.config.load().progress_bar.progress_bar_enabled {
            self.tab_manager.active_tab().and_then(|tab| {
                tab.terminal
                    .try_read()
                    .ok()
                    .map(|term| ProgressBarSnapshot {
                        simple: term.progress_bar(),
                        named: term.named_progress_bars(),
                    })
            })
        } else {
            None
        };

        // Capture focused terminal command state before mutable renderer borrow.
        // iCommand: state (0 unknown, 1 running, 2 success, 3 failure), exit code, running flag.
        let command_status = self
            .tab_manager
            .active_tab()
            .and_then(|tab| {
                let terminal = tab
                    .pane_manager
                    .as_ref()
                    .and_then(|pm| pm.focused_pane())
                    .map(|pane| pane.terminal.clone())
                    .unwrap_or_else(|| tab.terminal.clone());

                terminal.try_read().ok().map(|term| {
                    let running = term.is_command_running();
                    let exit_code = term.shell_integration_exit_code();
                    let state = if running {
                        1.0
                    } else if let Some(code) = exit_code {
                        if code == 0 { 2.0 } else { 3.0 }
                    } else {
                        0.0
                    };
                    (
                        state,
                        exit_code.unwrap_or_default() as f32,
                        if running { 1.0 } else { 0.0 },
                    )
                })
            })
            .unwrap_or((0.0, 0.0, 0.0));

        // Sync AI Inspector panel width before scrollbar update so the scrollbar
        // position uses the current panel width on this frame (not the previous one).
        self.sync_ai_inspector_width();

        // Cache modal visibility before entering the renderer borrow scope.
        // Method calls borrow all of `self`, which conflicts with `&mut self.renderer`.
        let any_modal_visible = self.any_modal_ui_visible();
        // Record the overlay open order once per frame, so an overlay opened
        // since the last key event joins the stack above older ones (OV1).
        let _ = self.overlay_stack();

        // =====================================================================
        // Phase 1-2: GPU state upload
        //
        // Upload cell data, cursor, scrollbar, animations, and graphics to the GPU.
        // Produces `GpuUploadResult` (timing + sizing + hovered scrollbar mark).
        // Delegated to `renderer_ops::update_gpu_renderer_state`.
        // =====================================================================

        // Compute scroll offset before taking a mutable renderer borrow to avoid
        // simultaneous &mut self.tab_manager and &self.tab_manager in the same call.
        let scroll_offset = scroll_offset_from_tab(&self.tab_manager);

        let gpu_result = if let Some(renderer) = &mut self.renderer {
            Some(update_gpu_renderer_state(
                renderer,
                GpuStateUpdateParams {
                    tab_manager: &mut self.tab_manager,
                    config: &self.config.load(),
                    cursor_anim: &self.cursor_anim,
                    window: &self.window,
                    cache_hit: self.frame.cache_hit,
                    cells: &cells,
                    current_cursor_pos,
                    cursor_style,
                    shader_cursor_pos,
                    shader_cursor_style,
                    progress_snapshot: &progress_snapshot,
                    command_status,
                    scroll_offset,
                    visible_lines,
                    scrollback_len,
                    total_lines,
                    is_alt_screen,
                    scrollback_marks: &scrollback_marks,
                    status_bar_height,
                    custom_status_bar_height,
                },
            ))
        } else {
            None
        };

        // Clear visual bell if its duration has elapsed.
        // This is separate from the GPU upload to avoid borrow conflicts.
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            let flash = tab.active_bell().visual_flash;
            if let Some(flash_start) = flash
                && flash_start.elapsed().as_millis() >= VISUAL_BELL_FLASH_DURATION_MS
            {
                tab.active_bell_mut().visual_flash = None;
            }
        }

        // =====================================================================
        // Phase 3: egui overlay rendering
        //
        // Run egui dialogs, overlays, and UI panels. Returns egui output for the
        // render phase and updates `actions` with deferred UI responses.
        // =====================================================================
        let egui_data = if let Some(ref gpu) = gpu_result {
            self.render_egui_frame(RenderEguiParams {
                actions: &mut actions,
                hovered_mark: &gpu.hovered_mark,
                window_size_for_badge: window_size_for_badge.as_ref(),
                progress_snapshot: &progress_snapshot,
                visible_lines,
                scrollback_len,
                any_modal_visible,
                show_scrollbar,
                reserve_scrollbar_strip: scrollbar_can_appear || active_pane_count > 1,
            })
        } else {
            None
        };

        // =====================================================================
        // Phase 4-5: Frame submission and timing
        // =====================================================================
        if let (Some(renderer), Some(gpu)) = (&mut self.renderer, gpu_result) {
            let super::renderer_ops::GpuUploadResult {
                debug_update_cells_time,
                debug_anim_time,
                sizing,
                ..
            } = gpu;

            let debug_egui_time = self.debug.last_egui_time;

            // Calculate FPS and timing stats
            let avg_frame_time = if !self.debug.frame_times.is_empty() {
                self.debug.frame_times.iter().sum::<std::time::Duration>()
                    / self.debug.frame_times.len() as u32
            } else {
                std::time::Duration::ZERO
            };
            let fps = if avg_frame_time.as_secs_f64() > 0.0 {
                1.0 / avg_frame_time.as_secs_f64()
            } else {
                0.0
            };

            // Update FPS value for overlay display
            self.debug.fps_value = fps;

            // pane_count was already computed before the renderer borrow to inform
            // effective_pane_padding; reuse it here.
            let pane_count = active_pane_count;

            crate::debug_trace!("RENDER", "pane_count={}", pane_count);

            // render_egui_frame returns Option<(FullOutput, Context)> with an owned Context
            // (a cheap Arc clone). The downstream render functions expect
            // Option<(FullOutput, &Context)>. We split the tuple so the Context lives in
            // a separate binding that outlives its borrow in the render call.
            let (mut egui_output, egui_ctx_store) = match egui_data {
                Some((output, ctx)) => (Some(output), Some(ctx)),
                None => (None, None),
            };

            let actual_render_start = std::time::Instant::now();
            let render_result = if pane_count > 0 {
                // Gather all per-pane render data.
                let mux_attached = self.tmux_state.transport.is_some();
                let pane_render_data = self.tab_manager.active_tab_mut().and_then(|tab| {
                    pane_render::gather_pane_render_data(
                        tab,
                        &self.config.load(),
                        &sizing,
                        effective_pane_padding,
                        self.cursor_anim.cursor_opacity,
                        pane_count,
                        // Split panes always keep the strip so all of them
                        // have a stable column count regardless of focus or
                        // scrollback state — prevents layout reflow on pane
                        // click.
                        pane_render::PaneLayoutOptions::new(
                            sizing.scrollbar_width,
                            scrollbar_can_appear,
                            pane_count,
                            mux_attached,
                        ),
                        &self.copy_mode,
                    )
                });

                if let Some(gathered) = pane_render_data {
                    let pane_render::PaneGatherOutput {
                        mut pane_data,
                        dividers,
                        pane_titles,
                        focused_viewport,
                        focused_scrollback_len,
                        stale_cells,
                        lock_misses,
                    } = gathered;
                    self.focus_state.stale_cells_pending_retry |= stale_cells;
                    self.debug.gather_lock_misses += lock_misses;

                    // Update tab cache with the focused pane's scrollback_len so that scroll
                    // operations see the correct limit. Always write (even when 0) so
                    // that a newly-split pane with no scrollback clears any stale value.
                    if let Some(tab) = self.tab_manager.active_tab_mut() {
                        tab.active_cache_mut().scrollback_len = focused_scrollback_len;
                    }

                    if let Some(pane) = pane_data.iter_mut().find(|pane| pane.viewport.focused)
                        && let Some(tab) = self.tab_manager.active_tab_mut()
                    {
                        super::overlay_cells::decorate_pane(
                            pane,
                            tab,
                            &self.overlay_ui.search_ui,
                            &self.config.load(),
                        );
                    }

                    // Get hovered divider index for hover color rendering
                    let hovered_divider_index = self
                        .tab_manager
                        .active_tab()
                        .and_then(|t| t.active_mouse().hovered_divider_index);

                    // Recombine output and a reference to the context.
                    let split_egui: Option<(egui::FullOutput, &egui::Context)> =
                        egui_output.zip(egui_ctx_store.as_ref());

                    // Render split panes
                    Self::render_split_panes_with_data(
                        renderer,
                        pane_render::SplitPaneRenderParams {
                            pane_data,
                            dividers,
                            pane_titles,
                            focused_viewport,
                            config: &self.config.load(),
                            egui_data: split_egui,
                            hovered_divider_index,
                            show_scrollbar,
                        },
                    )
                } else {
                    // No active tab during render — skip this frame.
                    crate::debug_error!(
                        "RENDER",
                        "gather_pane_render_data returned None with pane_count={}",
                        pane_count
                    );
                    // Keep the GPU font atlas in sync even though this frame
                    // is not presented. Clearing without applying drops atlas
                    // reallocations and later chrome text samples the old atlas.
                    if let (Some(output), Some(ctx)) =
                        (egui_output.as_mut(), egui_ctx_store.as_ref())
                    {
                        renderer.apply_egui_texture_deltas(output, ctx);
                    }
                    Ok(false)
                }
            } else {
                // No active tab — nothing to render.
                // Keep the GPU font atlas in sync even though this frame
                // is not presented. Clearing without applying drops atlas
                // reallocations and later chrome text samples the old atlas.
                if let (Some(output), Some(ctx)) = (egui_output.as_mut(), egui_ctx_store.as_ref()) {
                    renderer.apply_egui_texture_deltas(output, ctx);
                }
                Ok(false)
            };
            // Read before the match: its arms borrow all of `self`.
            let pane_build_ms = renderer.pane_instance_build_time().as_secs_f64() * 1000.0;

            match render_result {
                Ok(rendered) => {
                    let generation = active_pane_content_generation(self);
                    if rendered {
                        if let Some(g) = generation {
                            self.debug.last_rendered_generation = Some(g);
                        }
                        // Card 01a198054b5d sighting 3: a window resize (surface
                        // reconfigure) corrupted a pane until a pane resize forced
                        // a repaint, with no canary firing. Announce the first
                        // present after each resize, once per resize, so the next
                        // sighting carries the generation trajectory.
                        let now = Instant::now();
                        if !self.debug.announced_post_resize_present
                            && let Some(resize_at) = self.debug.last_window_resize_at
                            && now.duration_since(resize_at) < Duration::from_secs(30)
                        {
                            self.debug.announced_post_resize_present = true;
                            log::warn!(
                                "POST-RESIZE present: rendered_generation={:?} \
                                 resize {}s ago",
                                self.debug.last_rendered_generation,
                                now.duration_since(resize_at).as_secs()
                            );
                            dump_frame_history(self);
                        }
                    } else {
                        // Lost-invalidation watcher (card 01a198054b5d): a skip is
                        // only correct when the pane content generation has not
                        // advanced past what the screen last showed.
                        if let Some(g) = generation
                            && self
                                .debug
                                .last_rendered_generation
                                .is_some_and(|last| g > last)
                        {
                            self.debug.skips_with_advanced_generation += 1;
                            // Fault canary: must be visible in normal runs
                            // (debug_level=Off), so log::warn, not debug_log!.
                            log::warn!(
                                "LOST-INVALIDATION watcher: frame skipped while pane \
                                 content generation advanced (rendered={:?} current={})",
                                self.debug.last_rendered_generation,
                                g
                            );
                            dump_frame_history(self);
                        }
                        // ARC-004: per-frame hot path — use the custom debug macros
                        // (DEBUG_LEVEL-gated, near-zero overhead) instead of log::trace!.
                        crate::debug_trace!("RENDER", "Skipped rendering - no changes");
                    }
                    // Frame-history ring for render-fault forensics (card
                    // 01a198054b5d). 256 frames ≈ 10s at 26fps — wide enough
                    // to cover a full mux-attach corruption era.
                    let now = Instant::now();
                    self.debug
                        .frame_history
                        .push_back((now, generation, rendered));
                    while self.debug.frame_history.len() > 256 {
                        self.debug.frame_history.pop_front();
                    }
                    if let Some(reason) = self.debug.pending_frame_dump_reason.take() {
                        log::warn!("FRAME-HISTORY dump ({reason}):");
                        dump_frame_history(self);
                    }
                }
                Err(e) => {
                    if let Some(RenderError::Surface(surface_result)) =
                        e.downcast_ref::<RenderError>()
                    {
                        match surface_error_recovery(surface_result) {
                            SurfaceRecovery::Reconfigure => {
                                log::warn!(
                                    "Surface error detected ({:?}), reconfiguring...",
                                    surface_result
                                );
                                self.force_surface_reconfigure();
                            }
                            SurfaceRecovery::RetryNextFrame => {
                                // Per-frame while the window is occluded; occlusion is
                                // normal OS behavior, not a fault (cf. ARC-004 note above).
                                crate::debug_log!(
                                    "RENDER",
                                    "Surface {:?}, will retry next frame",
                                    surface_result
                                );
                                self.request_redraw();
                            }
                            SurfaceRecovery::Fatal => {
                                log::error!("Surface error: {:?}", surface_result);
                            }
                        }
                    } else if let Some(RenderError::ShaderUnavailable(msg)) =
                        e.downcast_ref::<RenderError>()
                    {
                        log::warn!("Shader renderer unavailable, reconfiguring: {}", msg);
                        self.force_surface_reconfigure();
                    } else {
                        log::error!("Render error: {}", e);
                    }
                }
            }
            debug_actual_render_time = actual_render_start.elapsed();

            self.debug.render_time = render_start.elapsed();

            // Log frame timing every 60 submitted frames (about once per
            // second at 60 FPS), after the render call so ActualRender and
            // Total carry real durations. QA-016: the old gate
            // `frame_times.len() >= 60` stayed true on every frame after
            // warm-up, so the line was written every frame, with
            // ActualRender still zero.
            self.debug.perf_log_frame_count = self.debug.perf_log_frame_count.wrapping_add(1);
            if self.debug.perf_log_frame_count.is_multiple_of(60) {
                let (cache_gen, cache_has_cells) = self
                    .tab_manager
                    .active_tab()
                    .map(|t| {
                        (
                            t.active_cache().generation,
                            t.active_cache().cells.is_some(),
                        )
                    })
                    .unwrap_or((0, false));
                log::info!(
                    "PERF: FPS={:.1} Frame={:.2}ms CellGen={:.2}ms({}) URLDetect={:.2}ms Anim={:.2}ms Build={:.2}ms egui={:.2}ms UpdateCells={:.2}ms ActualRender={:.2}ms Total={:.2}ms Cells={} Gen={} Cache={} LockMiss={}",
                    fps,
                    avg_frame_time.as_secs_f64() * 1000.0,
                    self.debug.cell_gen_time.as_secs_f64() * 1000.0,
                    if self.frame.cache_hit { "HIT" } else { "MISS" },
                    debug_url_detect_time.as_secs_f64() * 1000.0,
                    debug_anim_time.as_secs_f64() * 1000.0,
                    pane_build_ms,
                    debug_egui_time.as_secs_f64() * 1000.0,
                    debug_update_cells_time.as_secs_f64() * 1000.0,
                    debug_actual_render_time.as_secs_f64() * 1000.0,
                    self.debug.render_time.as_secs_f64() * 1000.0,
                    cells.len(),
                    cache_gen,
                    if cache_has_cells { "YES" } else { "NO" },
                    self.debug.gather_lock_misses
                );
            }
        }

        actions
    }
}

/// Focused pane's terminal content generation, read through `try_read` so the
/// watcher never contends with the PTY/mux reader threads (card 01a198054b5d).
fn active_pane_content_generation(ws: &WindowState) -> Option<u64> {
    let tab = ws.tab_manager.active_tab()?;
    let pane = tab.pane_manager()?.focused_pane()?;
    let term = pane.terminal.try_read().ok()?;
    Some(term.update_generation())
}

/// Emit the frame-history ring as warn lines, oldest first, so a
/// stale-pixel sighting logs its own recent frame timeline (card
/// 01a198054b5d).
fn dump_frame_history(ws: &WindowState) {
    for (i, (at, generation, rendered)) in ws.debug.frame_history.iter().enumerate().rev() {
        let age_ms = at.elapsed().as_millis();
        log::warn!(
            "FRAME-HISTORY[{i}] {age_ms}ms ago: generation={generation:?} rendered={rendered}"
        );
    }
}

/// What the frame-submission path does with a typed surface error (QA-019).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SurfaceRecovery {
    /// The surface no longer matches the window or was lost: reconfigure
    /// and let the next invalidation redraw.
    Reconfigure,
    /// Transient (timeout, occlusion): skip this frame and retry.
    RetryNextFrame,
    /// Anything else: log as an error.
    Fatal,
}

/// Classify a `get_current_texture` result. Pure so the classification is
/// unit-testable without a GPU device. Replaces the substring tests on the
/// formatted `Debug` string that QA-019 removed.
fn surface_error_recovery(result: &wgpu::CurrentSurfaceTexture) -> SurfaceRecovery {
    match result {
        wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
            SurfaceRecovery::Reconfigure
        }
        wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
            SurfaceRecovery::RetryNextFrame
        }
        _ => SurfaceRecovery::Fatal,
    }
}

#[cfg(test)]
mod surface_error_tests {
    use super::*;

    #[test]
    fn surface_errors_classify_typed_not_by_substring() {
        use wgpu::CurrentSurfaceTexture as Cst;
        assert_eq!(
            surface_error_recovery(&Cst::Outdated),
            SurfaceRecovery::Reconfigure
        );
        assert_eq!(
            surface_error_recovery(&Cst::Lost),
            SurfaceRecovery::Reconfigure
        );
        assert_eq!(
            surface_error_recovery(&Cst::Timeout),
            SurfaceRecovery::RetryNextFrame
        );
        assert_eq!(
            surface_error_recovery(&Cst::Occluded),
            SurfaceRecovery::RetryNextFrame
        );
        assert_eq!(
            surface_error_recovery(&Cst::Validation),
            SurfaceRecovery::Fatal
        );
    }
}
