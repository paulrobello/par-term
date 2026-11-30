//! Split-pane rendering helpers.
//!
//! Contains:
//! - `PaneRenderData`: per-pane snapshot used during `submit_gpu_frame`
//! - `gather_pane_render_data`: collects per-pane cells/graphics/metadata from the pane manager
//! - `with_pane_capture_params`: scoped construction of the borrowed pane render infos
//! - `render_split_panes_with_data`: drives the GPU split-pane render pass
//! - `capture_frame_image`: the same gather, composited offscreen for screenshots (QA-011)

use super::pane_gather::{PaneGatherInput, gather_panes};
use super::types::RendererSizing;
use crate::config::{Config, ScrollbackMark, color_u8_to_f32};
use anyhow::Result;
use par_term_render::cell_renderer::PaneViewport;
use par_term_render::renderer::{
    DividerRenderInfo, PaneDividerSettings, PaneRenderInfo, PaneTitleInfo, Renderer,
};
use std::sync::Arc;

/// Pane render data for split pane rendering
pub(super) struct PaneRenderData {
    /// Viewport bounds and state for this pane
    pub(super) viewport: PaneViewport,
    /// Cells to render (should match viewport grid size)
    pub(super) cells: Arc<Vec<crate::config::Cell>>,
    /// Grid dimensions (cols, rows)
    pub(super) grid_size: (usize, usize),
    /// Cursor position within this pane (col, row), or None if no cursor visible
    pub(super) cursor_pos: Option<(usize, usize)>,
    /// Cursor opacity (0.0 = hidden, 1.0 = fully visible)
    pub(super) cursor_opacity: f32,
    /// Scrollback marks for this pane
    pub(super) marks: Arc<[ScrollbackMark]>,
    /// Scrollback length for this pane (needed for separator mark mapping)
    pub(super) scrollback_len: usize,
    /// Current scroll offset for this pane (needed for separator mark mapping)
    pub(super) scroll_offset: usize,
    /// Per-pane background image override (None = use global background)
    pub(super) background: Option<crate::pane::PaneBackground>,
    /// Inline graphics (Sixel/iTerm2/Kitty) to render for this pane
    pub(super) graphics: std::sync::Arc<[par_term_emu_core_rust::graphics::TerminalGraphic]>,
    /// Kitty virtual placements (U=1) used for Unicode placeholder rendering.
    pub(super) virtual_placements:
        std::sync::Arc<[par_term_emu_core_rust::graphics::TerminalGraphic]>,
    /// ARC-003: set when this frame rewrote `cells` into the overlay scratch
    /// buffer. The scratch's identity never moves across frames, so the pane
    /// build cache cannot prove its content and the pane always rebuilds.
    pub(super) overlay_applied: bool,
    /// The pane's border set table snapshot (resolves `Cell::border_id`), or
    /// `None` when the pane's terminal lock was contended this frame: borders
    /// are skipped. The store is append-only, so a stale snapshot still
    /// resolves every id older than itself.
    pub(super) border_sets:
        Option<std::sync::Arc<par_term_emu_core_rust::cell_borders::BorderStore>>,
}

/// Width reservations for `gather_pane_render_data`.
#[derive(Clone, Copy)]
pub(super) struct PaneLayoutOptions {
    /// Physical pixels subtracted from each pane's content width for the
    /// scrollbar (applied to all panes so column counts stay stable across
    /// focus changes).
    pub(super) scrollbar_inset: f32,
    /// A par-mux transport is attached: daemon-driven tabs reserve the
    /// scrollbar strip at the window edge (see `mux_scrollbar_reserved_cols`).
    pub(super) mux_attached: bool,
}

impl PaneLayoutOptions {
    /// The width reservations for this frame.
    ///
    /// The scrollbar strip is reserved only where a scrollbar can be drawn
    /// over the cells. A single pane without scrollback needs none, so
    /// its grid runs to the window edge; reserving the strip there left an
    /// empty band between the last column and the window edge. Split panes
    /// always keep it so a focus change never changes their column count.
    pub(super) fn new(
        scrollbar_width: f32,
        scrollbar_can_appear: bool,
        pane_count: usize,
        mux_attached: bool,
    ) -> Self {
        let reserve = pane_count > 1 || scrollbar_can_appear;
        Self {
            scrollbar_inset: if reserve { scrollbar_width } else { 0.0 },
            mux_attached,
        }
    }
}

/// What one frame gathered for the active tab's panes.
#[derive(Default)]
pub(super) struct PaneGatherOutput {
    pub(super) pane_data: Vec<PaneRenderData>,
    pub(super) dividers: Vec<crate::pane::DividerRect>,
    pub(super) pane_titles: Vec<PaneTitleInfo>,
    pub(super) focused_viewport: Option<PaneViewport>,
    /// The focused pane's scrollback length, for the tab cache.
    pub(super) focused_scrollback_len: usize,
    /// A pane could not gather fresh cells this frame.
    pub(super) stale_cells: bool,
    /// Panes that fell back to a previous snapshot or cells because their
    /// terminal lock was contended.
    pub(super) lock_misses: u64,
}

/// Physical pixels of a pane that hold no cells `(width, height)`: the
/// pane padding on both sides, the scrollbar inset, and the title bar —
/// the same subtractions [`gather_pane_render_data`] makes before sizing a
/// pane's grid, so `pane_min_size` is enforced in displayed cells.
pub(crate) fn pane_cell_overhead(
    config: &Config,
    effective_pane_padding: f32,
    scrollbar_inset: f32,
    scale_factor: f32,
) -> (f32, f32) {
    let padding = effective_pane_padding * scale_factor * 2.0;
    let title = if config.panes.show_pane_titles {
        config.panes.pane_title_height * scale_factor
    } else {
        0.0
    };
    (padding + scrollbar_inset, padding + title)
}

/// How an unfocused pane is dimmed (PN9): `(opacity, brightness)`
/// multipliers. `darken` scales colors and keeps text opaque; `fade`
/// lowers opacity, text included.
pub(crate) fn inactive_pane_dim(config: &Config) -> (f32, f32) {
    if !config.panes.dim_inactive_panes {
        return (1.0, 1.0);
    }
    let level = config.panes.inactive_pane_opacity;
    match config.panes.inactive_pane_dim_mode {
        par_term_config::InactivePaneDimMode::Darken => (1.0, level),
        par_term_config::InactivePaneDimMode::Fade => (level, 1.0),
    }
}

/// Gather per-pane render data from the active tab's pane manager.
///
/// This is a free function (not a `&mut self` method) so it can be called while
/// `self.renderer` is mutably borrowed.  The caller must already hold `&mut Tab`
/// from `tab_manager.active_tab_mut()`.
///
/// Returns `None` when no pane manager is present or the tab is absent.
/// The steps run in [`super::pane_gather`].
/// # Arguments
/// * `scrollbar_inset` - Physical pixels to subtract from each pane's content width
///   for the scrollbar.  In split-pane mode this is applied to ALL panes so the
///   column count never changes on focus switch (preventing layout reflow).
///   The scrollbar is shown per-pane based on each pane's scrollback state.
#[allow(clippy::too_many_arguments)] // Render-pass inputs the caller already holds; a params struct would just restate them
pub(super) fn gather_pane_render_data(
    tab: &mut crate::tab::Tab,
    config: &Config,
    sizing: &RendererSizing,
    effective_pane_padding: f32,
    cursor_opacity: f32,
    pane_count: usize,
    layout: PaneLayoutOptions,
    copy_mode: &crate::copy_mode::CopyModeState,
) -> Option<PaneGatherOutput> {
    gather_panes(PaneGatherInput {
        tab,
        config,
        sizing,
        effective_pane_padding,
        cursor_opacity,
        pane_count,
        scrollbar_inset: layout.scrollbar_inset,
        mux_attached: layout.mux_attached,
        copy_mode,
    })
}

/// Parameters for [`WindowState::render_split_panes_with_data`].
pub(super) struct SplitPaneRenderParams<'a> {
    pub pane_data: Vec<PaneRenderData>,
    pub dividers: Vec<crate::pane::DividerRect>,
    pub pane_titles: Vec<PaneTitleInfo>,
    pub focused_viewport: Option<PaneViewport>,
    pub config: &'a Config,
    pub egui_data: Option<(egui::FullOutput, &'a egui::Context)>,
    pub hovered_divider_index: Option<usize>,
    pub show_scrollbar: bool,
}

/// Gathered pane state, before it is turned into the borrowed render infos.
///
/// This is [`SplitPaneRenderParams`] minus `egui_data`, which is the part an
/// offscreen capture can also supply.
pub(super) struct PaneCaptureInput<'a> {
    pub pane_data: Vec<PaneRenderData>,
    pub dividers: Vec<crate::pane::DividerRect>,
    pub pane_titles: Vec<PaneTitleInfo>,
    pub focused_viewport: Option<PaneViewport>,
    pub config: &'a Config,
    pub hovered_divider_index: Option<usize>,
    pub show_scrollbar: bool,
}

/// Build the borrowed [`par_term_render::renderer::PaneCaptureParams`] and hand it to `f`.
///
/// A scoped callback rather than a returned value because the pane infos borrow
/// the owned cell `Arc`s, the divider infos and the divider settings, all of
/// which have to outlive the render call and none of which can escape this
/// frame. Both the live path and the QA-011 screenshot path go through here, so
/// a capture cannot drift out of step with what is drawn on screen.
pub(super) fn with_pane_capture_params<R>(
    renderer: &mut Renderer,
    input: PaneCaptureInput<'_>,
    f: impl FnOnce(&mut Renderer, par_term_render::renderer::PaneCaptureParams<'_>) -> R,
) -> R {
    let PaneCaptureInput {
        mut pane_data,
        dividers,
        pane_titles,
        focused_viewport,
        config,
        hovered_divider_index,
        show_scrollbar,
    } = input;
    // Border colors resolve against the active theme at pane-build time; the
    // theme rides the capture params so a theme switch rebuilds border quads.
    let theme = config.load_theme();
    let pane_render_infos: Vec<PaneRenderInfo<'_>> = pane_data
        .iter_mut()
        .map(|pane| PaneRenderInfo {
            viewport: pane.viewport,
            cells: &pane.cells,
            grid_size: pane.grid_size,
            cursor_pos: pane.cursor_pos,
            cursor_opacity: pane.cursor_opacity,
            show_scrollbar: pane.scrollback_len > 0 && (!pane.viewport.focused || show_scrollbar),
            marks: &pane.marks,
            scrollback_len: pane.scrollback_len,
            scroll_offset: pane.scroll_offset,
            background: pane.background.take(),
            graphics: &pane.graphics,
            virtual_placements: &pane.virtual_placements,
            overlay_applied: pane.overlay_applied,
            border_sets: pane.border_sets.as_ref(),
            theme: &theme,
        })
        .collect();

    // Build divider render info
    let divider_render_infos: Vec<DividerRenderInfo> = dividers
        .iter()
        .enumerate()
        .map(|(i, d)| DividerRenderInfo::from_rect(d, hovered_divider_index == Some(i)))
        .collect();

    // Build divider settings from config
    let divider_settings = PaneDividerSettings {
        divider_color: color_u8_to_f32(config.panes.pane_divider_color),
        hover_color: color_u8_to_f32(config.panes.pane_divider_hover_color),
        show_focus_indicator: config.panes.pane_focus_indicator,
        focus_color: color_u8_to_f32(config.panes.pane_focus_color),
        focus_width: config.panes.pane_focus_width * renderer.scale_factor(),
        divider_style: config.panes.pane_divider_style,
    };

    renderer.update_shader_focused_pane(focused_viewport.as_ref());

    f(
        renderer,
        par_term_render::renderer::PaneCaptureParams {
            panes: &pane_render_infos,
            dividers: &divider_render_infos,
            pane_titles: &pane_titles,
            focused_viewport: focused_viewport.as_ref(),
            divider_settings: &divider_settings,
            theme: &theme,
        },
    )
}

impl crate::app::window_state::WindowState {
    /// Render split panes when the active tab has multiple panes
    pub(super) fn render_split_panes_with_data(
        renderer: &mut Renderer,
        p: SplitPaneRenderParams<'_>,
    ) -> Result<bool> {
        let SplitPaneRenderParams {
            pane_data,
            dividers,
            pane_titles,
            focused_viewport,
            config,
            egui_data,
            hovered_divider_index,
            show_scrollbar,
        } = p;
        with_pane_capture_params(
            renderer,
            PaneCaptureInput {
                pane_data,
                dividers,
                pane_titles,
                focused_viewport,
                config,
                hovered_divider_index,
                show_scrollbar,
            },
            move |renderer, cap| {
                renderer.render_split_panes(par_term_render::renderer::SplitPanesRenderParams {
                    panes: cap.panes,
                    dividers: cap.dividers,
                    pane_titles: cap.pane_titles,
                    focused_viewport: cap.focused_viewport,
                    divider_settings: cap.divider_settings,
                    egui_data,
                    force_egui_opaque: false,
                    theme: cap.theme,
                })
            },
        )
    }
}

#[cfg(test)]
mod copy_mode_cursor_tests {
    use super::{PaneLayoutOptions, gather_pane_render_data};
    use crate::config::Config;
    use crate::copy_mode::CopyModeState;
    use par_term_terminal::TerminalManager;
    use std::sync::Arc;
    use tokio::sync::RwLock;
    use winit::dpi::PhysicalSize;

    /// A tab whose focused pane runs a deterministic headless terminal (no
    /// PTY), so cursor position and scrollback length are exact.
    ///
    /// The tab itself is real (`Tab::new` spawns the shell on the tab-level
    /// terminal), but the pane's terminal is swapped for one fed 30 numbered
    /// lines — the gather path only ever reads `pane.terminal`.
    fn tab_with_fed_pane() -> (crate::tab::Tab, usize) {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build test runtime"),
        );
        let config = Config::default();
        let mut tab =
            crate::tab::Tab::new(1, 1, &config, runtime, None, Some((80, 24))).expect("tab");

        let term = TerminalManager::new_with_scrollback(80, 24, 200).expect("terminal");
        for i in 0..30 {
            term.process_data(format!("line {i:02}\r\n").as_bytes());
        }
        let sb_len = term.scrollback_len();

        let pm = tab.pane_manager.as_mut().expect("pane manager");
        let pane_id = pm.focused_pane_id().expect("focused pane");
        let pane = pm.get_pane_mut(pane_id).expect("pane");
        pane.terminal = Arc::new(RwLock::new(term));
        (tab, sb_len)
    }

    fn sizing_80x24() -> super::RendererSizing {
        super::RendererSizing {
            size: PhysicalSize::new(640, 384),
            content_offset_y: 0.0,
            content_offset_x: 0.0,
            content_inset_bottom: 0.0,
            content_inset_right: 0.0,
            cell_width: 8.0,
            cell_height: 16.0,
            padding: 0.0,
            status_bar_height: 0.0,
            scale_factor: 1.0,
            scrollbar_width: 0.0,
        }
    }

    fn gather_cursor(
        tab: &mut crate::tab::Tab,
        copy_mode: &CopyModeState,
    ) -> Option<(usize, usize)> {
        gather_pane_render_data(
            tab,
            &Config::default(),
            &sizing_80x24(),
            0.0,
            1.0,
            1,
            PaneLayoutOptions {
                scrollbar_inset: 0.0,
                mux_attached: false,
            },
            copy_mode,
        )
        .expect("pane data")
        .pane_data[0]
            .cursor_pos
    }

    /// With copy mode active on the focused pane, the gathered cursor is the
    /// copy-mode cursor, not the terminal cursor the shell left behind.
    #[test]
    fn focused_pane_cursor_follows_copy_mode_on_the_live_view() {
        let (mut tab, sb_len) = tab_with_fed_pane();

        let mut copy_mode = CopyModeState::new();
        copy_mode.enter(4, 5, 80, 24, sb_len);
        copy_mode.move_up();
        copy_mode.move_up();

        let expected = (4, 3);
        assert_ne!(
            tab.pane_manager
                .as_ref()
                .and_then(|pm| pm.focused_pane_id())
                .and_then(|id| pm_get_pane(&tab, id))
                .and_then(|p| p.terminal.try_read().ok())
                .map(|t| t.cursor_position()),
            Some(expected),
            "precondition: the terminal cursor must differ from the copy-mode cursor"
        );
        assert_eq!(copy_mode.screen_cursor_pos(0), Some(expected));
        assert_eq!(gather_cursor(&mut tab, &copy_mode), Some(expected));
    }

    /// The cell grid's right edge, relative to the pane's right edge, and the
    /// grid's column count.
    fn grid_right_edge(tab: &mut crate::tab::Tab, options: PaneLayoutOptions) -> (f32, usize) {
        let pane = gather_pane_render_data(
            tab,
            &Config::default(),
            &sizing_80x24(),
            0.0,
            1.0,
            1,
            options,
            &CopyModeState::new(),
        )
        .expect("pane data")
        .pane_data
        .remove(0);
        let grid_right =
            pane.viewport.x + pane.viewport.content_offset_x + pane.grid_size.0 as f32 * 8.0;
        (
            pane.viewport.x + pane.viewport.width - grid_right,
            pane.grid_size.0,
        )
    }

    /// A single pane with the scrollbar hidden fills the pane: the grid ends
    /// at the pane's right edge and takes every column that fits.
    #[test]
    fn single_pane_without_scrollbar_runs_to_the_pane_edge() {
        let (mut tab, _sb_len) = tab_with_fed_pane();
        let (gap, cols) = grid_right_edge(&mut tab, PaneLayoutOptions::new(15.0, false, 1, false));
        assert_eq!(cols, 80, "640 px at 8 px per cell fits 80 columns");
        assert!(
            gap < 8.0,
            "the grid must end within one cell of the pane edge, was {gap} px short"
        );
    }

    /// Split panes keep the strip so a focus change never reflows them.
    #[test]
    fn split_panes_keep_the_scrollbar_strip_without_a_scrollbar() {
        let (mut tab, _sb_len) = tab_with_fed_pane();
        let options = PaneLayoutOptions::new(15.0, false, 2, false);
        assert_eq!(options.scrollbar_inset, 15.0);
        let (gap, cols) = grid_right_edge(&mut tab, options);
        assert_eq!(cols, 80 - 2, "the strip is reserved in split mode");
        assert!(gap >= 15.0, "split panes reserve the strip, gap was {gap}");
    }

    /// With the scrollbar on screen the strip stays reserved so the bar does
    /// not cover the last columns.
    #[test]
    fn single_pane_with_scrollbar_keeps_the_strip() {
        let options = PaneLayoutOptions::new(15.0, true, 1, false);
        assert_eq!(options.scrollbar_inset, 15.0);
    }

    /// A par-mux tab is drawn with the daemon's grid, which always excludes
    /// the scrollbar strip. Its pane keeps the matching reduced layout with
    /// no scrollbar on screen, so its cells start at the pane's left edge
    /// where the daemon's positions put them.
    #[test]
    fn mux_tab_keeps_the_daemon_layout_without_a_scrollbar() {
        let (mut tab, _sb_len) = tab_with_fed_pane();
        tab.tmux.tmux_pane_id = Some(0);
        // The daemon's grid for a 640 px window: 80 columns less the 2 that
        // the 15 px scrollbar strip reserves.
        let term = TerminalManager::new_with_scrollback(78, 24, 200).expect("terminal");
        let pm = tab.pane_manager.as_mut().expect("pane manager");
        let pane_id = pm.focused_pane_id().expect("focused pane");
        pm.get_pane_mut(pane_id).expect("pane").terminal = Arc::new(RwLock::new(term));

        let mut sizing = sizing_80x24();
        sizing.scrollbar_width = 15.0;
        let pane = gather_pane_render_data(
            &mut tab,
            &Config::default(),
            &sizing,
            0.0,
            1.0,
            1,
            PaneLayoutOptions::new(15.0, false, 1, true),
            &CopyModeState::new(),
        )
        .expect("pane data")
        .pane_data
        .remove(0);

        assert_eq!(pane.grid_size.0, 78, "drawn with the daemon's grid");
        assert_eq!(
            pane.viewport.content_offset_x, 0.0,
            "the grid must start at the pane's left edge"
        );
    }

    /// A copy-mode cursor moved into scrollback stays visible at
    /// scroll_offset > 0 and tracks further motion (the terminal cursor is
    /// hidden there, so the old code returned None).
    #[test]
    fn focused_pane_copy_mode_cursor_stays_visible_in_scrollback() {
        let (mut tab, sb_len) = tab_with_fed_pane();
        tab.active_scroll_state_mut().offset = 3;

        let mut copy_mode = CopyModeState::new();
        copy_mode.enter(4, 5, 80, 24, sb_len);
        copy_mode.cursor_absolute_line = sb_len.saturating_sub(3);

        // viewport_top = sb_len - 3 → the cursor sits at screen row 0.
        assert_eq!(copy_mode.screen_cursor_pos(3), Some((4, 0)));
        assert_eq!(gather_cursor(&mut tab, &copy_mode), Some((4, 0)));

        // Motion tracks: one line down moves the drawn cursor one row.
        copy_mode.cursor_absolute_line = sb_len.saturating_sub(2);
        assert_eq!(gather_cursor(&mut tab, &copy_mode), Some((4, 1)));
    }

    fn pm_get_pane(tab: &crate::tab::Tab, id: crate::pane::PaneId) -> Option<&crate::pane::Pane> {
        tab.pane_manager.as_ref()?.get_pane(id)
    }

    #[test]
    fn contended_unfocused_pane_reuses_cells_and_reports_retry_until_fresh() {
        use crate::pane::{Pane, PaneNode, SplitDirection};

        let (mut tab, _) = tab_with_fed_pane();
        let terminal = || {
            Arc::new(RwLock::new(
                TerminalManager::new_with_scrollback(40, 24, 0).expect("terminal"),
            ))
        };
        let other_terminal = terminal();
        let wrap = |id, term| {
            PaneNode::leaf(Pane::new_wrapping_terminal(
                id,
                term,
                None,
                Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ))
        };
        let manager = tab.pane_manager.as_mut().expect("pane manager");
        manager.set_root(PaneNode::split(
            SplitDirection::Vertical,
            0.5,
            wrap(1, terminal()),
            wrap(2, Arc::clone(&other_terminal)),
        ));
        manager.focus_pane(1);
        let gather = |tab: &mut crate::tab::Tab| {
            let gathered = gather_pane_render_data(
                tab,
                &Config::default(),
                &sizing_80x24(),
                0.0,
                1.0,
                2,
                PaneLayoutOptions {
                    scrollbar_inset: 0.0,
                    mux_attached: false,
                },
                &CopyModeState::new(),
            )
            .expect("pane data");
            let cells = gathered
                .pane_data
                .into_iter()
                .find(|pane| !pane.viewport.focused)
                .unwrap()
                .cells;
            (cells, gathered.stale_cells, gathered.lock_misses)
        };
        let (initial, stale, misses) = gather(&mut tab);
        assert!(!stale);
        assert_eq!(misses, 0, "an uncontended gather has no lock miss");
        assert!(!initial.is_empty());
        let guard = other_terminal
            .try_write()
            .expect("hold outer terminal lock");
        let (cached, stale, misses) = gather(&mut tab);
        assert!(stale);
        assert_eq!(misses, 1, "the contended pane is counted once");
        assert!(Arc::ptr_eq(&initial, &cached));
        drop(guard);
        let (_, stale, misses) = gather(&mut tab);
        assert!(!stale);
        assert_eq!(misses, 0);
    }

    /// PN9: with `dim_inactive_panes` on, `darken` (the default) gives the
    /// unfocused pane full opacity and reduced brightness; `fade` gives it
    /// reduced opacity (the old behavior) and full brightness. The focused
    /// pane is never dimmed.
    #[test]
    fn inactive_panes_darken_by_default_and_fade_on_request() {
        use crate::pane::{Pane, PaneNode, SplitDirection};
        use par_term_config::InactivePaneDimMode;

        let (mut tab, _) = tab_with_fed_pane();
        let stub = |id| {
            Pane::new_wrapping_terminal(
                id,
                Arc::new(RwLock::new(
                    TerminalManager::new_with_scrollback(40, 24, 0).expect("terminal"),
                )),
                None,
                Arc::new(std::sync::atomic::AtomicBool::new(false)),
            )
        };
        let pm = tab.pane_manager.as_mut().expect("pm");
        pm.set_root(PaneNode::split(
            SplitDirection::Vertical,
            0.5,
            PaneNode::leaf(stub(1)),
            PaneNode::leaf(stub(2)),
        ));
        pm.focus_pane(1);

        let mut viewports = |config: &Config| -> Vec<(bool, f32, f32)> {
            let pane_data = gather_pane_render_data(
                &mut tab,
                config,
                &sizing_80x24(),
                0.0,
                1.0,
                2,
                PaneLayoutOptions {
                    scrollbar_inset: 0.0,
                    mux_attached: false,
                },
                &CopyModeState::new(),
            )
            .expect("pane data")
            .pane_data;
            pane_data
                .iter()
                .map(|p| {
                    (
                        p.viewport.focused,
                        p.viewport.opacity,
                        p.viewport.brightness,
                    )
                })
                .collect()
        };

        let mut config = Config::default();
        config.panes.dim_inactive_panes = true;
        config.panes.inactive_pane_opacity = 0.6;
        assert_eq!(
            config.panes.inactive_pane_dim_mode,
            InactivePaneDimMode::Darken
        );
        assert_eq!(
            viewports(&config),
            vec![(true, 1.0, 1.0), (false, 1.0, 0.6)],
            "darken keeps opacity and lowers brightness"
        );

        config.panes.inactive_pane_dim_mode = InactivePaneDimMode::Fade;
        assert_eq!(
            viewports(&config),
            vec![(true, 1.0, 1.0), (false, 0.6, 1.0)],
            "fade lowers opacity, as before PN9"
        );

        config.panes.dim_inactive_panes = false;
        assert_eq!(
            viewports(&config),
            vec![(true, 1.0, 1.0), (false, 1.0, 1.0)]
        );
    }
}
