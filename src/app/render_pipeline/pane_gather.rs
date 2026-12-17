//! The steps of a pane gather.
//!
//! [`gather_panes`] lays the active tab's panes out once per frame, then runs
//! the per-pane steps in order: grid geometry, terminal resize, viewport,
//! title, frame snapshot, cells, marks, cursor and graphics. The steps read
//! the frame-wide [`PaneGatherContext`] instead of deriving their inputs
//! again.

use super::pane_render::{PaneGatherOutput, PaneRenderData, inactive_pane_dim, pane_cell_overhead};
use super::types::RendererSizing;
use crate::config::{Cell, Config, PaneTitlePosition, ScrollbackMark, color_u8_to_f32};
use crate::copy_mode::CopyModeState;
use crate::pane::resolve_pane_title;
use crate::pane::{DividerRect, Pane, PaneBounds, PaneId, PaneManager};
use crate::selection::SelectionMode;
use crate::session_logger::{SharedSessionLogger, record_slot_resize};
use crate::tab::Tab;
use crate::tab::pane_badges::TabMuxView;
use par_term_emu_core_rust::graphics::TerminalGraphic;
use par_term_render::cell_renderer::PaneViewport;
use par_term_render::renderer::PaneTitleInfo;
use par_term_terminal::{TerminalFrameSnapshot, TerminalManager};
use std::sync::Arc;
use tokio::sync::RwLock;

/// The render-pass inputs of one gather.
pub(super) struct PaneGatherInput<'a> {
    pub(super) tab: &'a mut Tab,
    pub(super) config: &'a Config,
    pub(super) sizing: &'a RendererSizing,
    pub(super) effective_pane_padding: f32,
    pub(super) cursor_opacity: f32,
    pub(super) pane_count: usize,
    /// Physical pixels each pane gives up to the scrollbar, so column counts
    /// never change on a focus switch.
    pub(super) scrollbar_inset: f32,
    /// A par-mux transport is attached.
    pub(super) mux_attached: bool,
    pub(super) copy_mode: &'a CopyModeState,
}

/// Frame-wide inputs and layout results shared by the per-pane steps.
struct PaneGatherContext<'a> {
    sizing: &'a RendererSizing,
    effective_pane_padding: f32,
    scrollbar_inset: f32,
    cursor_opacity: f32,
    copy_mode: &'a CopyModeState,
    /// The tab's own terminal: a real resize of it is an event on the recording.
    tab_terminal: &'a Arc<RwLock<TerminalManager>>,
    session_logger: &'a SharedSessionLogger,
    mux_view: &'a TabMuxView,
    layout: PaneLayout<'a>,
    style: PaneStyle,
    tab_scroll_offset: usize,
    /// A tmux/par-mux display tab: its panes' sizes belong to the daemon layout.
    tab_is_daemon_driven: bool,
    /// A par-mux tab laid out over the width minus the scrollbar strip.
    mux_tab: bool,
    need_marks: bool,
}

/// Where the active tab's panes sit this frame.
///
/// The two id lists borrow buffers the pane manager keeps between frames, so
/// an unchanged layout allocates nothing to describe itself (ARC-017).
struct PaneLayout<'a> {
    pane_ids: &'a [PaneId],
    dividers: Vec<DividerRect>,
    layout_right_edge: f32,
    content_right_edge: f32,
    tab_pane_count: usize,
    focused_pane_id: Option<PaneId>,
    zoomed_pane: Option<PaneId>,
    /// Tree-order ids over every pane, so a zoomed pane keeps its number.
    pane_numbers: &'a [PaneId],
}

/// Config-derived constants every pane is drawn with.
struct PaneStyle {
    pane_bg_opacity: f32,
    inactive_opacity: f32,
    inactive_brightness: f32,
    show_titles: bool,
    title_height: f32,
    title_position: PaneTitlePosition,
    title_text_color: [f32; 3],
    title_bg_color: [f32; 3],
    /// Draft cell-border protocol drawing is enabled: panes gather their
    /// border-table snapshot only while it is, so a disabled pane never
    /// resolves `Cell::border_id` at render time.
    cell_borders: bool,
}

/// A pane's grid and where it sits inside the pane.
struct PaneGeometry {
    cols: usize,
    rows: usize,
    viewport_y: f32,
    viewport_height: f32,
    center_offset_x: f32,
    center_offset_y: f32,
    viewport_padding: f32,
}

/// Gather per-pane render data from the active tab's pane manager. `None`
/// when the tab has no pane manager.
pub(super) fn gather_panes(input: PaneGatherInput<'_>) -> Option<PaneGatherOutput> {
    let PaneGatherInput {
        tab,
        config,
        sizing,
        effective_pane_padding,
        cursor_opacity,
        pane_count,
        scrollbar_inset,
        mux_attached,
        copy_mode,
    } = input;
    let tab_scroll_offset = tab.active_scroll_state().offset;
    // A tmux/par-mux display tab (tmux_pane_id set by the layout consumers).
    let tab_is_daemon_driven = tab.tmux.tmux_pane_id.is_some();
    // The pane manager is borrowed for the whole gather. The steps also read
    // three sibling fields of the tab, which borrow disjointly from it.
    let session_logger = &tab.session_logger;
    let tab_terminal = &tab.terminal;
    let mux_view = &tab.mux_view;
    let pane_manager = tab.pane_manager.as_mut()?;

    // A par-mux tab's layout was sized to the grid minus the scrollbar strip
    // (mux_client_grid); lay the panes out over that same reduced width so
    // native positions match the daemon's cells and the strip at the right
    // edge stays free for the scrollbar. The tmux gateway pushes the full
    // width, so its tabs keep the full content area.
    let mux_tab = mux_attached && tab_is_daemon_driven;
    // The daemon's grid always excludes the strip (mux_client_grid),
    // whatever the scrollbar is doing, so a par-mux tab's layout keeps it.
    let scrollbar_inset = if mux_tab {
        sizing.scrollbar_width
    } else {
        scrollbar_inset
    };
    // The layout's lists are built in buffers the pane manager keeps between
    // frames. They are taken out here, because the layout and the manager are
    // used side by side below (ARC-017).
    let (mut layout_ids, mut layout_numbers, mut layout_dividers) =
        pane_manager.take_layout_buffers();
    let mut layout = layout_panes(
        pane_manager,
        config,
        sizing,
        effective_pane_padding,
        pane_count,
        scrollbar_inset,
        mux_tab,
        &mut layout_ids,
        &mut layout_numbers,
        &mut layout_dividers,
    );
    // The dividers are drawn from the output; the rest of the layout is read
    // by the per-pane loop below.
    let dividers = std::mem::take(&mut layout.dividers);
    let (inactive_opacity, inactive_brightness) = inactive_pane_dim(config);
    let ctx = PaneGatherContext {
        sizing,
        effective_pane_padding,
        scrollbar_inset,
        cursor_opacity,
        copy_mode,
        tab_terminal,
        session_logger,
        mux_view,
        layout,
        style: PaneStyle {
            pane_bg_opacity: config.panes.pane_background_opacity,
            inactive_opacity,
            inactive_brightness,
            show_titles: config.panes.show_pane_titles,
            title_height: config.panes.pane_title_height * sizing.scale_factor,
            title_position: config.panes.pane_title_position,
            cell_borders: config.panes.cell_borders,
            title_text_color: color_u8_to_f32(config.panes.pane_title_color),
            title_bg_color: color_u8_to_f32(config.panes.pane_title_bg_color),
        },
        tab_scroll_offset,
        tab_is_daemon_driven,
        mux_tab,
        need_marks: config.scrollbar.scrollbar_command_marks
            || config.command_separator.command_separator_enabled,
    };

    let mut out = PaneGatherOutput {
        dividers,
        ..Default::default()
    };
    {
        for pane_id in ctx.layout.pane_ids {
            let Some(pane) = pane_manager.get_pane_mut(*pane_id) else {
                continue;
            };
            gather_pane(&ctx, pane, &mut out);
        }
    }
    // The layout is gone, so the id buffers are no longer borrowed. They go
    // back with their contents and capacity, and the next frame refills them
    // without allocating.
    pane_manager.return_layout_buffers(layout_ids, layout_numbers, layout_dividers);
    Some(out)
}

/// Lay the panes out over the content area and record what follows from it.
///
/// Terminal resize is done per pane in the loop, so each pane subtracts
/// `scrollbar_inset` from its own column calculation. Two competing resize
/// calls here would cause SIGWINCH storms.
#[allow(clippy::too_many_arguments)] // The layout reads every frame-wide input once
fn layout_panes<'a>(
    pm: &mut PaneManager,
    config: &Config,
    sizing: &RendererSizing,
    effective_pane_padding: f32,
    pane_count: usize,
    scrollbar_inset: f32,
    mux_tab: bool,
    pane_ids: &'a mut Vec<PaneId>,
    pane_numbers: &'a mut Vec<PaneId>,
    dividers: &mut Vec<DividerRect>,
) -> PaneLayout<'a> {
    let effective_padding = if pane_count > 1 && config.window.hide_window_padding_on_split {
        0.0
    } else {
        sizing.padding
    };
    let content_width = sizing.size.width as f32
        - effective_padding * 2.0
        - sizing.content_offset_x
        - sizing.content_inset_right;
    let content_height = sizing.size.height as f32
        - sizing.content_offset_y
        - sizing.content_inset_bottom
        - effective_padding
        - sizing.status_bar_height;

    let layout_width = if mux_tab {
        let reserved = crate::app::tmux_handler::mux_scrollbar_reserved_cols(
            scrollbar_inset,
            sizing.cell_width,
        );
        let full_cols = (content_width / sizing.cell_width).floor() as usize;
        (full_cols.saturating_sub(reserved).max(1) as f32 * sizing.cell_width).min(content_width)
    } else {
        content_width
    };

    let bounds = PaneBounds::new(
        effective_padding + sizing.content_offset_x,
        sizing.content_offset_y,
        layout_width,
        content_height,
    );
    pm.set_min_pane_size(
        config.panes.pane_min_size,
        (sizing.cell_width, sizing.cell_height),
        pane_cell_overhead(
            config,
            effective_pane_padding,
            scrollbar_inset,
            sizing.scale_factor,
        ),
    );
    pm.set_bounds(bounds);
    // A zoomed pane is drawn alone (A1); the hidden panes keep running.
    // V7: tree-order numbers over every pane, so a zoomed pane keeps the
    // number it has unzoomed (the identify overlay uses the same order).
    pm.write_pane_ids(pane_numbers, pane_ids);
    if !(config.panes.show_pane_numbers && pm.pane_count() > 1) {
        pane_numbers.clear();
    }
    pm.write_dividers(dividers);
    let tab_pane_count = pm.pane_count();
    let zoomed_pane = pm.zoomed_pane_id();

    // The pane(s) whose right edge is right-most border the reserved strip.
    let layout_right_edge = pane_ids
        .iter()
        .filter_map(|id| pm.get_pane(*id))
        .map(|p| p.bounds.x + p.bounds.width)
        .fold(bounds.x, f32::max);

    PaneLayout {
        // The id lists are borrowed, so their buffers keep their capacity for
        // the next frame. The dividers leave the gather as an owned list, so
        // this one allocation stays.
        pane_ids,
        dividers: std::mem::take(dividers),
        layout_right_edge,
        content_right_edge: bounds.x + content_width,
        tab_pane_count,
        focused_pane_id: pm.focused_pane_id(),
        zoomed_pane,
        pane_numbers,
    }
}

/// Gather one pane into `out`. A pane whose terminal lock was contended
/// keeps its previous snapshot and cells.
fn gather_pane(ctx: &PaneGatherContext<'_>, pane: &mut Pane, out: &mut PaneGatherOutput) {
    let is_focused = Some(pane.id) == ctx.layout.focused_pane_id;
    let bounds = pane.bounds;
    let geometry = PaneGeometry::for_pane(ctx, pane, bounds);
    resize_terminal(ctx, pane, &geometry);
    let scroll_offset = if is_focused { ctx.tab_scroll_offset } else { 0 };
    let viewport = viewport_for(ctx, bounds, &geometry, is_focused);
    if is_focused {
        out.focused_viewport = Some(viewport);
    }

    // Taken before the title: the title is built from this snapshot, so it
    // needs no terminal lock of its own (ARC-017).
    let (snapshot, snapshot_fresh) = take_frame_snapshot(pane);
    if ctx.style.show_titles {
        out.pane_titles
            .push(title_for(ctx, pane, &snapshot, bounds, is_focused));
    }

    let (cells, cells_stale) = cells_for(
        is_focused,
        pane,
        &snapshot,
        snapshot_fresh,
        geometry.grid_size(),
        scroll_offset,
    );
    let (marks, scrollback_len) = marks_for(ctx, pane, &snapshot);
    // The focused pane's scrollback length feeds the tab cache, so scroll
    // operations see the correct limit.
    if is_focused && scrollback_len > 0 {
        out.focused_scrollback_len = scrollback_len;
    }
    if !snapshot_fresh || cells_stale {
        out.stale_cells = true;
        out.lock_misses += 1;
    }

    // Per-pane backgrounds only apply when multiple panes exist.
    let background = (ctx.layout.tab_pane_count > 1 && pane.background().has_image())
        .then(|| pane.background().clone());
    let cursor_pos = cursor_for(ctx, &snapshot, is_focused, scroll_offset);
    let (graphics, virtual_placements) = graphics_for(&snapshot);

    crate::debug_log!(
        "GRAPHICS",
        "pane {:?}: active_graphics={}, scrollback_graphics={}, scrollback_len={}, scroll_offset={}, visible_rows={}, viewport=({},{},{}x{})",
        pane.id,
        snapshot.graphics_on_screen(),
        snapshot.graphics_in_scrollback(),
        scrollback_len,
        scroll_offset,
        geometry.rows,
        viewport.x,
        viewport.y,
        viewport.width,
        viewport.height
    );
    for (i, gfx) in graphics.iter().enumerate() {
        crate::debug_log!(
            "GRAPHICS",
            "  graphic[{}]: id={}, pos=({},{}), scroll_offset_rows={}, scrollback_row={:?}, size={}x{}",
            i,
            gfx.id,
            gfx.position.0,
            gfx.position.1,
            gfx.scroll_offset_rows,
            gfx.scrollback_row,
            gfx.width,
            gfx.height
        );
    }

    out.pane_data.push(PaneRenderData {
        viewport,
        cells,
        grid_size: geometry.grid_size(),
        cursor_pos,
        cursor_opacity: if is_focused { ctx.cursor_opacity } else { 0.0 },
        marks,
        scrollback_len,
        scroll_offset,
        background,
        graphics,
        virtual_placements,
        overlay_applied: false,
        border_sets: if ctx.style.cell_borders {
            pane.terminal
                .try_read()
                .ok()
                .as_ref()
                .and_then(|tm| tm.border_store_snapshot())
        } else {
            None
        },
    });
}

impl PaneGeometry {
    fn grid_size(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    /// The grid a pane is drawn with and where the grid sits in the pane.
    /// The grid size is computed before the cells are gathered, so the
    /// extraction returns cells at the correct dimensions.
    fn for_pane(ctx: &PaneGatherContext<'_>, pane: &Pane, bounds: PaneBounds) -> Self {
        let style = &ctx.style;
        let (viewport_y, viewport_height) = if style.show_titles {
            match style.title_position {
                PaneTitlePosition::Top => (
                    bounds.y + style.title_height,
                    (bounds.height - style.title_height).max(0.0),
                ),
                PaneTitlePosition::Bottom => {
                    (bounds.y, (bounds.height - style.title_height).max(0.0))
                }
            }
        } else {
            (bounds.y, bounds.height)
        };

        let physical_pane_padding = ctx.effective_pane_padding * ctx.sizing.scale_factor;
        // All panes subtract the scrollbar inset so column counts remain
        // stable across focus changes (preventing layout reflow on pane click).
        let content_w = (bounds.width - physical_pane_padding * 2.0 - ctx.scrollbar_inset)
            .max(ctx.sizing.cell_width);
        let content_h = (viewport_height - physical_pane_padding * 2.0).max(ctx.sizing.cell_height);
        let mut cols = ((content_w / ctx.sizing.cell_width).floor() as usize).max(1);
        let mut rows = ((content_h / ctx.sizing.cell_height).floor() as usize).max(1);
        // A daemon-driven pane keeps the size its layout gave it (see
        // resize_terminal), so the grid it is drawn with is that size.
        if ctx.tab_is_daemon_driven
            && let Ok(term) = pane.terminal.try_read()
        {
            (cols, rows) = term.dimensions();
        }

        // Center the cell grid within the content area by distributing
        // remainder pixels evenly on both sides (like Alacritty/Kitty).
        // Floor to integer pixels so all cell boundaries land on exact pixel
        // positions: sub-pixel centering offsets cause hairline gaps between
        // adjacent differently-colored cells (GPU FP rasterization).
        let actual_content_w = cols as f32 * ctx.sizing.cell_width;
        let actual_content_h = rows as f32 * ctx.sizing.cell_height;
        let mut center_offset_x = ((content_w - actual_content_w) / 2.0).floor();
        let mut center_offset_y = ((content_h - actual_content_h) / 2.0).floor();
        // A daemon-driven grid is sized by its layout, not this content
        // area, and can be wider than it: a negative centering offset then
        // shifts column 0 out of the pane (the left column went missing).
        // Anchor it at the pane's top-left instead.
        let mut viewport_padding = physical_pane_padding;
        if ctx.tab_is_daemon_driven {
            center_offset_x = center_offset_x.max(0.0);
            center_offset_y = center_offset_y.max(0.0);
            if actual_content_w > content_w {
                viewport_padding = 0.0;
            }
        }

        Self {
            cols,
            rows,
            viewport_y,
            viewport_height,
            center_offset_x,
            center_offset_y,
            viewport_padding,
        }
    }
}

/// Resize a local pane's terminal to its grid.
///
/// Panes in a tmux/par-mux display tab are sized by the daemon's layout (the
/// layout consumers resize them from their bounds). This per-frame resize
/// subtracts the divider padding and scrollbar inset, which is right for a
/// local PTY but for a daemon-backed pane only shrinks the local emulator:
/// the daemon PTY stays at the layout width, htop draws for that width, and
/// the non-reflowing alt screen then drops its right-most columns (every
/// meter lost its closing bracket), and each layout change and this resize
/// fought, flipping 104<->107 (measured). Content may draw a few pixels
/// under the divider padding or scrollbar; that is the cost.
fn resize_terminal(ctx: &PaneGatherContext<'_>, pane: &Pane, geometry: &PaneGeometry) {
    // A resize that lost its lock parks on the pane (see
    // `Pane::apply_pending_resize`) and is retried here, once per frame.
    // This must run for daemon-backed panes too: their parked size comes
    // from the daemon's own layout (the local-geometry resize below stays
    // daemon-owned and never parks on them).
    pane.apply_pending_resize();
    if ctx.tab_is_daemon_driven {
        return;
    }
    let resized = pane.resize_terminal_with_cell_dims(
        geometry.cols,
        geometry.rows,
        ctx.sizing.cell_width as u32,
        ctx.sizing.cell_height as u32,
    );
    // The tab logger records the tab terminal's stream; the primary pane
    // shares that Arc, so a real resize of it is an `r` event on the
    // recording. Non-primary panes of a mux display tab share no single
    // geometry slot in that stream (the daemon layout sizes them, and daemon
    // tabs never reach this resize).
    if resized && Arc::ptr_eq(&pane.terminal, ctx.tab_terminal) {
        record_slot_resize(ctx.session_logger, geometry.cols, geometry.rows);
    }
}

/// The pane's viewport in surface pixels.
fn viewport_for(
    ctx: &PaneGatherContext<'_>,
    bounds: PaneBounds,
    geometry: &PaneGeometry,
    is_focused: bool,
) -> PaneViewport {
    // The scrollbar is drawn at the viewport's right edge. The right-most
    // pane of a par-mux tab extends its viewport over the strip reserved for
    // it (the layout width is below the content width), so the scrollbar
    // lands in the strip instead of over the pane's own last columns. The
    // grid itself still starts at bounds.x with its layout width, so no cell
    // moves.
    let viewport_width = if ctx.mux_tab
        && (bounds.x + bounds.width) >= ctx.layout.layout_right_edge - ctx.sizing.cell_width / 2.0
    {
        (ctx.layout.content_right_edge - bounds.x).max(bounds.width)
    } else {
        bounds.width
    };
    let opacity = if is_focused {
        ctx.style.pane_bg_opacity
    } else {
        ctx.style.pane_bg_opacity * ctx.style.inactive_opacity
    };
    let mut viewport = PaneViewport::with_padding(
        bounds.x,
        geometry.viewport_y,
        viewport_width,
        geometry.viewport_height,
        is_focused,
        opacity,
        geometry.viewport_padding,
    );
    if !is_focused {
        viewport.brightness = ctx.style.inactive_brightness;
    }
    viewport.content_offset_x = geometry.center_offset_x;
    viewport.content_offset_y = geometry.center_offset_y;
    viewport
}

/// The pane's title bar for this frame.
///
/// The title text comes from the frame snapshot, and is rebuilt only when the
/// source title or one of the decorations changed since the last frame.
fn title_for(
    ctx: &PaneGatherContext<'_>,
    pane: &mut Pane,
    snapshot: &TerminalFrameSnapshot,
    bounds: PaneBounds,
    is_focused: bool,
) -> PaneTitleInfo {
    let style = &ctx.style;
    let title_y = match style.title_position {
        PaneTitlePosition::Top => bounds.y,
        PaneTitlePosition::Bottom => bounds.y + bounds.height - style.title_height,
    };
    let zoomed = ctx.layout.zoomed_pane == Some(pane.id);
    let number = ctx
        .layout
        .pane_numbers
        .iter()
        .position(|id| *id == pane.id)
        .map(|i| i + 1);
    let agent = ctx.mux_view.pane_agent(pane.id);
    let source = resolve_pane_title(
        pane.user_named,
        &pane.title,
        &snapshot.title,
        snapshot.cwd.as_deref(),
        dirs::home_dir().as_deref(),
        pane.id,
    );
    PaneTitleInfo {
        x: bounds.x,
        y: title_y,
        width: bounds.width,
        height: style.title_height,
        title: pane
            .cache
            .pane_title
            .title(&source, zoomed, number, agent)
            .to_string(),
        focused: is_focused,
        text_color: style.title_text_color,
        bg_color: style.title_bg_color,
    }
}

/// The pane's latest frame snapshot, and whether it was taken now. On a
/// contended lock the previous snapshot is reused, so cursor, marks and
/// graphics keep their last values instead of vanishing for a frame.
fn take_frame_snapshot(pane: &mut Pane) -> (Arc<TerminalFrameSnapshot>, bool) {
    match pane
        .terminal
        .try_read()
        .ok()
        .and_then(|term| term.try_frame_snapshot())
    {
        Some(snapshot) => {
            let snapshot = Arc::new(snapshot);
            pane.cache.pane_frame_snapshot = Some(Arc::clone(&snapshot));
            (snapshot, true)
        }
        None => (
            pane.cache.pane_frame_snapshot.clone().unwrap_or_default(),
            false,
        ),
    }
}

/// The pane's cells, and whether they are stale.
///
/// The focused pane's cells are reused whenever its cache was produced for
/// this generation, scroll offset, selection and grid size: `extract_tab_cells`
/// already stored them, and a second blocking terminal lock is the primary
/// cause of FPS drops when the PTY reader is busy. Unfocused panes never take
/// that path, because nothing refreshes their cache between frames; they go
/// through `try_read()` every frame and reuse the cache only when the
/// terminal's generation still matches. The generation comes from the
/// snapshot, so the check adds no terminal lock. On contention the previous
/// cells stay in place and the result is stale.
fn cells_for(
    is_focused: bool,
    pane: &mut Pane,
    snapshot: &TerminalFrameSnapshot,
    snapshot_fresh: bool,
    grid_size: (usize, usize),
    scroll_offset: usize,
) -> (Arc<Vec<Cell>>, bool) {
    let expected_cell_count = grid_size.0 * grid_size.1;
    // Selection is baked directly into cell colors (see `is_cell_selected` in
    // rendering.rs), so it MUST be part of the cache key: a selection change
    // does not bump the update generation.
    let current_selection = pane.mouse.selection;
    let cache_is_current = pane.cache.pane_cells_generation == snapshot.generation
        && pane.cache.pane_cells_scroll_offset == scroll_offset
        && pane.cache.pane_cells_selection == current_selection
        && pane.cache.pane_cells_grid_dims == grid_size
        && pane
            .cache
            .pane_cells
            .as_ref()
            .is_some_and(|cells| cells.len() == expected_cell_count);
    let cached = || {
        Arc::clone(
            pane.cache
                .pane_cells
                .as_ref()
                .expect("pane_cells must exist when the pane cache is current"),
        )
    };

    if is_focused && cache_is_current {
        return (cached(), false);
    }
    if snapshot_fresh
        && let Ok(term) = pane.terminal.try_read()
        && term.dimensions() == grid_size
    {
        if cache_is_current {
            return (cached(), false);
        }
        let selection =
            current_selection.map(|sel| sel.viewport_adjusted(scroll_offset).normalized());
        let rectangular = current_selection
            .map(|sel| sel.mode == SelectionMode::Rectangular)
            .unwrap_or(false);
        // Falls through to the pane_cells cache when the terminal lock is contended.
        if let Some(fresh) =
            term.try_get_cells_with_scrollback(scroll_offset, selection, rectangular)
        {
            let fresh = Arc::new(fresh);
            pane.cache.pane_cells = Some(Arc::clone(&fresh));
            pane.cache.pane_cells_generation = snapshot.generation;
            pane.cache.pane_cells_scroll_offset = scroll_offset;
            pane.cache.pane_cells_selection = current_selection;
            pane.cache.pane_cells_grid_dims = grid_size;
            return (fresh, false);
        }
    }
    (cached_pane_cells(pane, grid_size), true)
}

/// The cached cells when they have the grid's size; otherwise none.
fn cached_pane_cells(pane: &Pane, grid_size: (usize, usize)) -> Arc<Vec<Cell>> {
    if pane.cache.pane_cells_grid_dims == grid_size
        && let Some(cells) = &pane.cache.pane_cells
    {
        Arc::clone(cells)
    } else {
        Arc::default()
    }
}

/// The pane's scrollback marks and history length.
///
/// The metadata sweep runs only for panes whose config wants marks, and only
/// when the generation (every producer of shell-integration and
/// screen-cleared events bumps it first) or the marks version moved. Marks
/// are cached per pane; on a contended write lock the previous marks are kept.
fn marks_for(
    ctx: &PaneGatherContext<'_>,
    pane: &mut Pane,
    snapshot: &TerminalFrameSnapshot,
) -> (Arc<[ScrollbackMark]>, usize) {
    let scrollback_moved = snapshot.generation != pane.cache.pane_metadata_generation;
    let marks_moved = snapshot.marks_version != pane.cache.pane_marks_version;
    if !ctx.need_marks || (!scrollback_moved && !marks_moved) {
        return (Arc::clone(&pane.cache.pane_marks), snapshot.scrollback_len);
    }
    let Ok(mut term) = pane.terminal.try_write() else {
        return (
            Arc::clone(&pane.cache.pane_marks),
            pane.cache.pane_scrollback_len,
        );
    };
    if scrollback_moved {
        term.update_scrollback_metadata(snapshot.scrollback_len, 0);
        pane.cache.pane_metadata_generation = snapshot.generation;
    }
    if marks_moved {
        pane.cache.pane_marks_version = snapshot.marks_version;
        pane.cache.pane_marks = term.scrollback_marks().into();
        pane.cache.pane_scrollback_len = snapshot.scrollback_len;
    }
    (Arc::clone(&pane.cache.pane_marks), snapshot.scrollback_len)
}

/// The cursor position while it is on screen. Scrolled away from the live
/// screen it is hidden; copy mode is the exception: the focused pane draws
/// the copy-mode cursor, which is valid in scrollback too.
fn cursor_for(
    ctx: &PaneGatherContext<'_>,
    snapshot: &TerminalFrameSnapshot,
    is_focused: bool,
    scroll_offset: usize,
) -> Option<(usize, usize)> {
    if is_focused && ctx.copy_mode.active {
        ctx.copy_mode.screen_cursor_pos(scroll_offset)
    } else if scroll_offset == 0 && snapshot.cursor_visible {
        Some(snapshot.cursor_position)
    } else {
        None
    }
}

/// The pane's inline graphics (Sixel/iTerm2/Kitty) and its Kitty virtual
/// placements (U=1). The snapshot already ran the overwritten-graphics sweep
/// inside its own lock window, so neither list includes a removed graphic.
/// The pane's graphics, shared with the frame snapshot. Cloning the handles
/// copies no graphics: the snapshot merged the on-screen and scrollback lists
/// once, inside its own lock window (ARC-017).
fn graphics_for(
    snapshot: &TerminalFrameSnapshot,
) -> (Arc<[TerminalGraphic]>, Arc<[TerminalGraphic]>) {
    (snapshot.all_graphics(), snapshot.virtual_placements())
}
