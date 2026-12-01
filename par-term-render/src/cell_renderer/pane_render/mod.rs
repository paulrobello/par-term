// Pane rendering: builds each pane's slice of the shared GPU instance buffers.
//
// Module layout:
//   render_to_view.rs    — `prepare_pane()` / `draw_prepared_panes()`: per-pane background
//                          image preparation, then one encoder for the whole frame with a
//                          render pass and 3-phase draw call emission per pane.
//   row_backgrounds.rs   — Phase 1. `emit_row_backgrounds()` emits RLE-merged cell background
//                          quads for one row, plus the cursor-cell background helper.
//   text_render.rs       — Phase 2. `emit_row_text()` emits one row's glyph quads and its
//                          underline rectangles; both go through the text pipeline.
//   cursor_overlays.rs   — Phase 3. `emit_cursor_overlays()` appends guide, shadow,
//                          beam/underline bar and hollow-outline instances on top of text.
//   separators.rs        — `emit_separator_instances()` injects command separator lines.
//   block_char_render.rs — Geometric rendering of block/box-drawing characters via the text
//                          pipeline. `render_block_char_geometrically()` returns Some(new_idx)
//                          when rendered; caller continues the per-cell loop.
//   powerline.rs         — Powerline fringe-extension logic (pure fn, no self access).
//                          `extend_powerline_fringes()` adjusts bg-quad x0/x1 to eliminate
//                          anti-aliased dark fringes at separator boundaries.
//
// This file keeps only the orchestrator, `build_pane_instance_buffers()`: the pane's
// viewport fill quad, per-row phase dispatch, and the final instance ranges / GPU upload —
// plus `begin_pane_batch()`, which sizes the shared buffers for a whole frame of panes and
// resets the suballocation cursors they append at (ARC-004).
//
// Note: The glyph font-fallback loop was extracted to `CellRenderer::resolve_glyph_with_fallback()`
// in `atlas.rs` (ARC-004 / QA-003). The RLE bg-instance merge inner loop remains inlined,
// now inside `emit_row_backgrounds()` in `row_backgrounds.rs`, as it mutates self.bg_instances
// in place with no clean free-function boundary.
//
// IMPORTANT invariants to preserve (see MEMORY.md and CLAUDE.md):
//   • 3-phase draw ordering: bg instances → text instances → cursor overlays
//   • `fill_default_bg_cells` controls default-bg skip in bg-image mode
//   • `skip_solid_background` must NOT be used to gate default-bg rendering

use super::{Cell, CellRenderer, PaneViewport};
use anyhow::Result;
use par_term_config::SeparatorMark;
mod block_char_render;
mod borders;
mod cursor_overlays;
mod powerline;
mod render_to_view;
mod row_backgrounds;
mod separators;
mod text_render;

use cursor_overlays::CursorOverlayParams;
use row_backgrounds::RowBackgroundParams;
use text_render::RowTextParams;

/// The documented per-cell quad cap for border rectangles, per buffer. The
/// engine's own worst case (the golden fixture's widest set) stays under this;
/// the emitter clamps at the slot end and logs at debug when a set exceeds it.
pub(crate) use borders::MAX_BORDER_QUADS_PER_CELL;

/// Atlas texture size in pixels. Must match the value used at atlas creation time.
/// See `PREFERRED_ATLAS_SIZE` in `pipeline.rs` and `atlas_size` on `CellRendererAtlas`.
pub(crate) const ATLAS_SIZE: f32 = 2048.0;

pub(crate) mod pane_build_cache;

use pane_build_cache::{
    EmitterDigest, PaneBuildInputs, PaneBuildSignature, PaneSlotCache, mark_written_ranges_dirty,
};

/// Parameters for rendering a single pane to a surface texture view.
pub struct PaneRenderViewParams<'a> {
    pub viewport: &'a PaneViewport,
    pub cells: &'a [Cell],
    pub cols: usize,
    pub rows: usize,
    pub cursor_pos: Option<(usize, usize)>,
    pub cursor_opacity: f32,
    pub show_scrollbar: bool,
    pub clear_first: bool,
    pub skip_background_image: bool,
    /// When true, emit background quads for default-bg cells (fills gaps in background-image mode).
    /// Set to false in custom shader mode so the shader output shows through.
    pub fill_default_bg_cells: bool,
    pub separator_marks: &'a [SeparatorMark],
    pub pane_background: Option<&'a par_term_config::PaneBackground>,
    /// See `PaneBuildInputs::overlay_applied`.
    pub overlay_applied: bool,
    /// The pane's border set table (resolves `Cell::border_id`), or `None`
    /// when the setting is off or its snapshot was unavailable this frame:
    /// borders are skipped.
    pub border_sets: Option<&'a std::sync::Arc<par_term_emu_core_rust::cell_borders::BorderStore>>,
    /// The active theme; border colors resolve against it at build time.
    pub theme: &'a par_term_config::Theme,
}

/// Parameters for building GPU instance buffers for a pane.
pub(super) struct PaneInstanceBuildParams<'a> {
    pub viewport: &'a PaneViewport,
    pub cells: &'a [Cell],
    pub cols: usize,
    pub rows: usize,
    pub cursor_pos: Option<(usize, usize)>,
    pub cursor_opacity: f32,
    pub skip_solid_background: bool,
    pub fill_default_bg_cells: bool,
    pub separator_marks: &'a [SeparatorMark],
    pub slot_capacity: (usize, usize),
    /// The pane's border set table (resolves `Cell::border_id`), or `None`
    /// when the setting is off or its snapshot was unavailable this frame:
    /// borders are skipped and the build carries empty border ranges.
    pub border_sets: Option<&'a std::sync::Arc<par_term_emu_core_rust::cell_borders::BorderStore>>,
    /// Theme-resolved border colors for this frame.
    pub border_theme: &'a borders::BorderThemeColors,
    /// True when the frontend rewrote this pane's cells into an overlay
    /// scratch buffer this frame; such panes always rebuild (see
    /// `PaneBuildInputs::overlay_applied`).
    pub overlay_applied: bool,
}

/// Absolute instance ranges one pane occupies in the shared instance buffers.
#[derive(Clone, Debug)]
pub(crate) struct PaneInstanceRanges {
    /// Phase 1 — viewport fill quad, cell backgrounds and separators.
    pub bg: std::ops::Range<usize>,
    /// Phase 3 — cursor overlays, which sit directly after `bg`.
    pub cursor_overlays: std::ops::Range<usize>,
    /// Phase 1c — border outside fills, physically after the overlays.
    pub border_fill: std::ops::Range<usize>,
    /// Phase 1d — border strokes below text, physically after the fills.
    pub border_below: std::ops::Range<usize>,
    /// Phase 2 — glyph and underline quads.
    pub text: std::ops::Range<usize>,
    /// Phase 2b — border strokes above text, physically after the glyphs.
    pub border_above: std::ops::Range<usize>,
}

impl PaneInstanceRanges {
    fn overlaps(&self, bg: std::ops::Range<usize>, text: std::ops::Range<usize>) -> bool {
        fn intersects(a: std::ops::Range<usize>, b: std::ops::Range<usize>) -> bool {
            !a.is_empty() && !b.is_empty() && a.start < b.end && b.start < a.end
        }
        intersects(self.bg.start..self.border_below.end, bg)
            || intersects(self.text.start..self.border_above.end, text)
    }
}

/// Scale a straight-alpha color's RGB by `brightness`, keeping alpha.
pub(crate) fn darken_rgb(color: [f32; 4], brightness: f32) -> [f32; 4] {
    [
        color[0] * brightness,
        color[1] * brightness,
        color[2] * brightness,
        color[3],
    ]
}

/// Upper bound on emissions into a pane's slots.
///
/// Batch-wide cap on reserved border slots per pane, per buffer. The per-cell
/// worst case ([`MAX_BORDER_QUADS_PER_CELL`], engine-measured 604 rects at a
/// 20x40 px cell) reserved for every bordered cell of a fully-bordered
/// production grid multiplies past the wgpu default device buffer limit
/// (268,435,456 B; measured: a 150x52 tiling-panes run requested a 408 MB text
/// instance buffer, defect 01a22fe7). The batch shares one slot budget, floored
/// so small panes never truncate; beyond the reservation the emitter's slot-end
/// clamp truncates with a `debug!` log — the documented overflow policy.
const PANE_BORDER_SLOT_BUDGET: usize = 512 * 1024;
/// Per-pane floor of the batch border budget: the most quads a handful of
/// bordered cells can plausibly stage (2 cells x [`MAX_BORDER_QUADS_PER_CELL`]
/// x 2), applied so the shared budget cannot shrink a small pane's slots to
/// zero as the pane count grows.
const PANE_BORDER_SLOT_FLOOR: usize = 4 * 1024;

/// `bordered_cells` is the pane's count of cells carrying a non-zero
/// `border_id`; `pane_count` is the size of the pane batch the pane builds
/// into (1 for a single-pane build). Border quads live OUTSIDE the fixed
/// per-cell slot budget: the slot grows by up to [`MAX_BORDER_QUADS_PER_CELL`]
/// per bordered cell, per buffer, bounded by the batch-wide
/// [`PANE_BORDER_SLOT_BUDGET`], and the emitter clamps at the slot end when
/// the engine exceeds it (a `debug!` log marks the truncation), so the budget
/// tests stay byte-exact and a hostile border set cannot run the buffers away.
pub(crate) fn pane_instance_capacity(
    cols: usize,
    rows: usize,
    separator_count: usize,
    cell_width: f32,
    stipple: bool,
    bordered_cells: usize,
    pane_count: usize,
) -> (usize, usize) {
    use super::block_chars::MAX_BOX_DRAWING_SEGMENTS;
    use super::instance_buffers::{STIPPLE_OFF_PX, STIPPLE_ON_PX};

    let cells = cols * rows;
    let underline_quads = if stipple {
        (cell_width / (STIPPLE_ON_PX + STIPPLE_OFF_PX)).ceil() as usize
    } else {
        1
    };
    let bordered = bordered_cells.min(cells);
    let per_pane_budget = (PANE_BORDER_SLOT_BUDGET / pane_count.max(1)).max(PANE_BORDER_SLOT_FLOOR);
    let border = (bordered * MAX_BORDER_QUADS_PER_CELL).min(per_pane_budget);
    (
        1 + cells + separator_count + super::CURSOR_OVERLAY_SLOTS + border,
        cells * (MAX_BOX_DRAWING_SEGMENTS + underline_quads) + border,
    )
}

impl CellRenderer {
    /// Start a new pane batch: reset the suballocation cursors and make sure the
    /// instance buffers can hold every pane.
    ///
    /// `required_bg` / `required_text` are the summed [`pane_instance_capacity`] of
    /// the panes about to be built. The single-grid (offscreen) layout still has to
    /// fit as well, since it writes the same buffers.
    pub(crate) fn begin_pane_batch(&mut self, required_bg: usize, required_text: usize) {
        let (grid_bg, grid_text) = self.single_grid_instance_capacity();
        let need_bg = required_bg.max(grid_bg);
        let need_text = required_text.max(grid_text);
        if need_bg > self.buffers.max_bg_instances || need_text > self.buffers.max_text_instances {
            log::info!(
                "Growing instance buffers for {} bg / {} text instances (was {} / {})",
                need_bg,
                need_text,
                self.buffers.max_bg_instances,
                self.buffers.max_text_instances,
            );
            self.allocate_instance_buffers(
                need_bg.max(self.buffers.max_bg_instances),
                need_text.max(self.buffers.max_text_instances),
            );
        }
        self.buffers.pane_bg_cursor = 0;
        self.buffers.pane_text_cursor = 0;
        self.pane_build_time = std::time::Duration::ZERO;
    }

    /// Time spent building pane instance buffers since the batch began.
    pub fn pane_instance_build_time(&self) -> std::time::Duration {
        self.pane_build_time
    }

    /// Build instance buffers for a pane's cells with viewport offset.
    ///
    /// Similar to `build_instance_buffers` but adjusts all positions to be relative to the
    /// viewport origin. Also appends cursor overlay instances (beam bar and hollow borders)
    /// after the cell background instances.
    ///
    /// ARC-004: the pane's instances are appended at the batch cursors rather than
    /// at index 0, so every pane of the frame stays resident in the shared buffers
    /// and the frame can be drawn from one command encoder. The returned ranges are
    /// absolute indices into those buffers.
    ///
    /// No reset pass is needed: every emitter writes a slot before advancing the
    /// index, and only the returned ranges are uploaded and drawn, so no slot is
    /// ever drawn without having been written by this build.
    ///
    /// `skip_solid_background`: if true, skip the solid background fill for the viewport
    /// (use when a custom shader or background image was already rendered full-screen).
    fn build_pane_instance_buffers(
        &mut self,
        pane_index: usize,
        p: PaneInstanceBuildParams<'_>,
        cell_owner: Option<&std::sync::Arc<Vec<Cell>>>,
    ) -> Result<PaneInstanceRanges> {
        let PaneInstanceBuildParams {
            viewport,
            cells,
            cols,
            rows,
            cursor_pos,
            cursor_opacity,
            skip_solid_background,
            fill_default_bg_cells,
            separator_marks,
            slot_capacity,
            border_sets,
            border_theme,
            overlay_applied,
        } = p;

        // ARC-003: each pane owns a fixed slot of `pane_instance_capacity`
        // size; the batch cursor advances by that stride, not by the used
        // range, so a pane's slot is identical frame to frame while its grid
        // size and the panes before it are.
        let (slot_bg_capacity, slot_text_capacity) = slot_capacity;
        let bg_base = self.buffers.pane_bg_cursor;
        let text_base = self.buffers.pane_text_cursor;
        let bg_end = bg_base + slot_bg_capacity;
        let text_end = text_base + slot_text_capacity;
        debug_assert!(bg_end <= self.bg_instances.len());
        debug_assert!(text_end <= self.text_instances.len());

        // An unchanged pane reuses last frame's instances: its slot is
        // disjoint from every other pane's and untouched since its last
        // upload, so neither the build nor the upload has to run again.
        let inputs = PaneBuildInputs {
            cells: cell_owner,
            cols,
            rows,
            cursor_pos,
            cursor_opacity,
            viewport,
            skip_solid_background,
            fill_default_bg_cells,
            separator_marks,
            window_opacity: self.window_opacity,
            cell_width: self.grid.cell_width,
            cell_height: self.grid.cell_height,
            surface_width: self.config.width,
            surface_height: self.config.height,
            emitter: EmitterDigest::capture(self),
            border_theme: *border_theme,
            border_store_present: border_sets.is_some(),
            background_color: [
                self.background_color[0],
                self.background_color[1],
                self.background_color[2],
            ],
            overlay_applied,
        };
        let reused = self
            .pane_build_cache
            .get(pane_index)
            .filter(|cache| {
                cache.base_bg == bg_base
                    && cache.base_text == text_base
                    && cache.ranges.cursor_overlays.end <= bg_end
                    && cache.ranges.text.end <= text_end
                    && cache.signature.matches(&inputs)
            })
            .map(|cache| cache.ranges.clone());
        if let Some(ranges) = reused {
            self.buffers.pane_bg_cursor = bg_end;
            self.buffers.pane_text_cursor = text_end;
            return Ok(ranges);
        }

        let atlas_generation = self.atlas.generation;

        // Add a background rectangle covering the entire pane viewport (unless skipped)
        // This ensures the pane has a proper background even when cells are skipped.
        // Skip when a custom shader or background image was already rendered full-screen.
        let bg_start_index = if !skip_solid_background && bg_base < self.bg_instances.len() {
            let bg_color = self.background_color;
            let opacity = self.window_opacity * viewport.opacity;
            let width_f = self.config.width as f32;
            let height_f = self.config.height as f32;
            self.bg_instances[bg_base] = super::types::BackgroundInstance {
                position: [
                    viewport.x / width_f * 2.0 - 1.0,
                    1.0 - (viewport.y / height_f * 2.0),
                ],
                size: [
                    viewport.width / width_f * 2.0,
                    viewport.height / height_f * 2.0,
                ],
                color: [
                    bg_color[0] * opacity,
                    bg_color[1] * opacity,
                    bg_color[2] * opacity,
                    opacity,
                ],
            };
            bg_base + 1 // Start cell backgrounds after the viewport fill
        } else {
            bg_base // Start cell backgrounds at the base (no viewport fill)
        };

        // Start after the viewport fill if one was added
        let mut bg_index = bg_start_index;
        let mut text_index = text_base;

        // Content offset - positions are relative to content area (with padding applied)
        let (content_x, content_y) = viewport.content_origin();
        let opacity_multiplier = viewport.opacity;

        for row in 0..rows {
            let row_start = row * cols;
            let row_end = (row + 1) * cols;
            if row_start >= cells.len() {
                break;
            }
            let row_cells = &cells[row_start..row_end.min(cells.len())];

            // Phase 1: cell background quads (RLE-merged) — see row_backgrounds.rs
            bg_index = self.emit_row_backgrounds(
                RowBackgroundParams {
                    row_cells,
                    row,
                    cursor_pos,
                    cursor_opacity,
                    content_x,
                    content_y,
                    opacity_multiplier,
                    fill_default_bg_cells,
                    skip_solid_background,
                },
                bg_index,
                bg_end,
            );

            // Phase 2: glyphs and underlines — see text_render.rs
            text_index = self.emit_row_text(
                RowTextParams {
                    row_cells,
                    cells,
                    row_start,
                    cols,
                    row,
                    content_x,
                    content_y,
                    cursor_pos,
                    cursor_opacity,
                    opacity_multiplier,
                },
                text_index,
                text_end,
            );
        }

        // Inject command separator line instances — see separators.rs
        bg_index = self.emit_separator_instances(
            separator_marks,
            cols,
            rows,
            content_x,
            content_y,
            opacity_multiplier,
            bg_index,
            bg_end,
        );

        // --- Cursor overlays (beam/underline bar + hollow borders) ---
        // These are rendered in Phase 3 (on top of text) via the 3-phase draw in render_pane_to_view.
        // Record where cursor overlays start — everything after this index is an overlay.
        let cursor_overlay_start = bg_index;

        if let Some((cursor_col, cursor_row)) = cursor_pos {
            let cursor_x0 = content_x + cursor_col as f32 * self.grid.cell_width;
            let cursor_x1 = cursor_x0 + self.grid.cell_width;
            let cursor_y0 = (content_y + cursor_row as f32 * self.grid.cell_height).round();
            let cursor_y1 = (content_y + (cursor_row + 1) as f32 * self.grid.cell_height).round();

            // Emit guide, shadow, beam/underline bar, hollow outline — see cursor_overlays.rs
            bg_index = self.emit_cursor_overlays(
                CursorOverlayParams {
                    cursor_x0,
                    cursor_x1,
                    cursor_y0,
                    cursor_y1,
                    cols,
                    content_x,
                    cursor_opacity,
                },
                bg_index,
                bg_end,
            );
        }

        // --- Cell borders (phases 1c / 1d / 2b) ---
        // Emitted after the overlays physically, drawn in protocol order via
        // the ranges. See borders.rs for the layer split and overflow policy.
        let overlay_end = bg_index;
        // Above-text border strokes write after every glyph quad; the text
        // phase range must stop before them so they are not drawn twice.
        let border_above_start = text_index;
        let (bg_index, text_index, border_fill, border_below, border_above) = {
            let solid = self.atlas.solid_pixel_offset;
            let mut targets = borders::BorderEmitTargets {
                bg_instances: &mut self.bg_instances,
                text_instances: &mut self.text_instances,
                width_px: self.config.width as f32,
                height_px: self.config.height as f32,
                tex_offset: [solid.0 as f32 / ATLAS_SIZE, solid.1 as f32 / ATLAS_SIZE],
                tex_size: [1.0 / ATLAS_SIZE; 2],
            };
            borders::emit_pane_borders(
                &mut targets,
                borders::PaneBorderParams {
                    cells,
                    cols,
                    rows,
                    border_sets,
                    theme: border_theme,
                    content_x,
                    content_y,
                    cell_width: self.grid.cell_width,
                    cell_height: self.grid.cell_height,
                    bg_alpha: self.window_opacity * opacity_multiplier,
                    text_alpha: if self.keep_text_opaque {
                        opacity_multiplier
                    } else {
                        self.window_opacity * opacity_multiplier
                    },
                    bg_index,
                    bg_end,
                    text_index,
                    text_end,
                },
            )
        };

        // Inactive-pane darkening (PN9): one pass over everything this pane
        // emitted — fill, cells, glyphs, block characters, separators —
        // scaling RGB and leaving alpha, so dimmed text stays opaque.
        if viewport.brightness < 1.0 {
            for bg in &mut self.bg_instances[bg_base..bg_index] {
                bg.color = darken_rgb(bg.color, viewport.brightness);
            }
            for text in &mut self.text_instances[text_base..text_index] {
                text.color = darken_rgb(text.color, viewport.brightness);
            }
        }

        // Advance the batch cursor past this pane's slot (the stride is the
        // pane's full capacity, so slots stay fixed across frames).
        self.buffers.pane_bg_cursor = bg_end;
        self.buffers.pane_text_cursor = text_end;

        // A reflow or capture can write over an old slot even if that pane
        // later returns to its old base. Invalidate every overwritten range.
        for entry in &mut self.pane_build_cache {
            if entry
                .ranges
                .overlaps(bg_base..bg_index, text_base..text_index)
            {
                entry.base_bg = usize::MAX;
            }
        }

        // The pub single-grid builder (`instance_buffers.rs`) keeps a per-row
        // cache over the same arrays and skips rows it believes are valid.
        // Mark exactly the rows whose slots this pane has just overwritten
        // instead of every row, so a skipped pane leaves its rows cacheable.
        // That builder only runs for external consumers, so the cost is not
        // on the frame path.
        mark_written_ranges_dirty(
            &mut self.dirty_rows,
            self.grid.cols,
            bg_base..bg_index,
            text_base..text_index,
        );

        // Upload only this pane's slice of the instance buffers. Panes occupy
        // disjoint ranges, so each write touches only the bytes it owns.
        if bg_index > bg_base {
            self.queue.write_buffer(
                &self.buffers.bg_instance_buffer,
                (bg_base * std::mem::size_of::<super::types::BackgroundInstance>()) as u64,
                bytemuck::cast_slice(&self.bg_instances[bg_base..bg_index]),
            );
        }
        if text_index > text_base {
            self.queue.write_buffer(
                &self.buffers.text_instance_buffer,
                (text_base * std::mem::size_of::<super::types::TextInstance>()) as u64,
                bytemuck::cast_slice(&self.text_instances[text_base..text_index]),
            );
        }

        let ranges = PaneInstanceRanges {
            bg: bg_base..cursor_overlay_start,
            cursor_overlays: cursor_overlay_start..overlay_end,
            border_fill,
            border_below,
            text: text_base..border_above_start,
            border_above,
        };
        // A rollover while emitting this pane may have replaced earlier glyphs.
        // Do not retain mixed-atlas ranges for subsequent frames.
        if self.atlas.generation != atlas_generation {
            return Ok(ranges);
        }
        // Record the build so a following frame with identical inputs can
        // reuse these ranges and skip both the build and the upload above.
        while self.pane_build_cache.len() <= pane_index {
            // Slots fill in order; a filler entry can never be reused (its
            // base is out of range), it only keeps indices aligned.
            self.pane_build_cache.push(PaneSlotCache {
                signature: PaneBuildSignature::capture(&inputs),
                ranges: ranges.clone(),
                base_bg: usize::MAX,
                base_text: usize::MAX,
            });
        }
        self.pane_build_cache[pane_index] = PaneSlotCache {
            signature: PaneBuildSignature::capture(&inputs),
            ranges: ranges.clone(),
            base_bg: bg_base,
            base_text: text_base,
        };

        Ok(ranges)
    }
}

#[cfg(test)]
mod tests {
    use super::super::block_chars::MAX_BOX_DRAWING_SEGMENTS;
    use super::super::instance_buffers::CURSOR_OVERLAY_SLOTS;
    use super::super::types::{BackgroundInstance, TextInstance};
    use super::darken_rgb;

    /// ARC-025: the per-cell cost of a pane's instance budget, pinned as a
    /// regression gate. `slot_budget_covers_...` below proves the budget is
    /// large enough; this proves it has not grown. A change that makes a cell
    /// emit more instances must update these numbers deliberately.
    #[test]
    fn slot_budget_costs_at_most_one_bg_and_nine_text_instances_per_cell() {
        // The stippled underline is the widest at this cell width: 21 px over
        // a 4 px on/off period is 6 quads.
        let stipple_quads = 6;
        for (cols, rows) in [(200usize, 50usize), (400, 120)] {
            let cells = cols * rows;
            let (bg, text) = super::pane_instance_capacity(cols, rows, 0, 21.0, false, 0, 1);
            assert_eq!(
                bg,
                cells + 1 + CURSOR_OVERLAY_SLOTS,
                "bg budget for {cols}x{rows}"
            );
            assert_eq!(
                text,
                cells * (MAX_BOX_DRAWING_SEGMENTS + 1),
                "text budget for {cols}x{rows}"
            );

            let (_, stippled) = super::pane_instance_capacity(cols, rows, 0, 21.0, true, 0, 1);
            assert_eq!(
                stippled,
                cells * (MAX_BOX_DRAWING_SEGMENTS + stipple_quads),
                "stippled text budget for {cols}x{rows}"
            );
        }
    }

    /// Border quads live outside the fixed per-cell slot: the slot grows by
    /// the documented per-cell cap only for cells that carry a border id, and
    /// the growth is identical in both buffers.
    #[test]
    fn slot_budget_grows_by_the_border_cap_only_for_bordered_cells() {
        let cells = 10usize * 4;
        let (bg0, text0) = super::pane_instance_capacity(10, 4, 0, 21.0, false, 0, 1);
        let (bg5, text5) = super::pane_instance_capacity(10, 4, 0, 21.0, false, 5, 1);
        assert_eq!(bg5 - bg0, 5 * super::MAX_BORDER_QUADS_PER_CELL);
        assert_eq!(text5 - text0, 5 * super::MAX_BORDER_QUADS_PER_CELL);
        assert!(bg5 > cells);
    }

    /// A fully-bordered production grid must not reserve past the batch-wide
    /// border budget: the reservation is capped even for a single pane, where
    /// the per-cell worst case times every cell requested 408 MB (defect
    /// 01a22fe7) and died on the wgpu device limit.
    #[test]
    fn dense_border_reservation_is_capped_at_the_batch_budget() {
        let cells = 150usize * 52;
        let (bg, text) = super::pane_instance_capacity(150, 52, 0, 21.0, false, cells, 1);
        let expected_border = super::PANE_BORDER_SLOT_BUDGET;
        assert_eq!(bg, 1 + cells + CURSOR_OVERLAY_SLOTS + expected_border);
        assert_eq!(
            text,
            cells * (MAX_BOX_DRAWING_SEGMENTS + 1) + expected_border
        );
    }

    /// The batch budget is shared: with many panes each pane's reservation
    /// shrinks toward the floor, and the summed border slots across the batch
    /// stay bounded so the shared instance buffers remain under the wgpu
    /// device buffer limit.
    #[test]
    fn pane_batch_border_budget_is_shared_and_stays_under_the_device_limit() {
        let panes = 48usize;
        let per_pane = super::PANE_BORDER_SLOT_BUDGET / panes;
        assert!(per_pane >= super::PANE_BORDER_SLOT_FLOOR);
        let (bg, text) = super::pane_instance_capacity(150, 52, 0, 21.0, false, 150 * 52, panes);
        let expected_border = per_pane;
        assert_eq!(bg, 1 + 150 * 52 + CURSOR_OVERLAY_SLOTS + expected_border);
        assert_eq!(
            text,
            150 * 52 * (MAX_BOX_DRAWING_SEGMENTS + 1) + expected_border
        );

        // Summed over the batch the border slots never exceed the budget, and
        // with instance bytes the full batch sum stays below the wgpu default
        // device maximum (268,435,456 B) — the exact property the 150x52
        // tiling-panes run violated at 408 MB.
        let border_slots_across_batch = panes * expected_border;
        // Integer division may leave the sum just under the budget; the
        // property is the bound, not exact equality.
        assert!(border_slots_across_batch <= super::PANE_BORDER_SLOT_BUDGET);
        let fixed_per_pane_bg = 1 + 150 * 52 + CURSOR_OVERLAY_SLOTS;
        let fixed_per_pane_text = 150 * 52 * (MAX_BOX_DRAWING_SEGMENTS + 1);
        let batch_bg_bytes = panes
            * (fixed_per_pane_bg + expected_border)
            * std::mem::size_of::<BackgroundInstance>();
        let batch_text_bytes =
            panes * (fixed_per_pane_text + expected_border) * std::mem::size_of::<TextInstance>();
        const WGPU_DEFAULT_MAX_BUFFER: usize = 268_435_456;
        assert!(
            batch_bg_bytes < WGPU_DEFAULT_MAX_BUFFER && batch_text_bytes < WGPU_DEFAULT_MAX_BUFFER,
            "batch bytes (bg {batch_bg_bytes} / text {batch_text_bytes}) must stay under the device limit"
        );
    }
    /// viewport and cursor slots outside it. A per-frame constant that scales
    /// with the grid twice, or a term that depends on cols and rows
    /// separately, would show up here.
    #[test]
    fn slot_budget_is_linear_in_the_cell_count() {
        let small = 200 * 50;
        let large = 400 * 120;
        let (small_bg, small_text) = super::pane_instance_capacity(200, 50, 0, 21.0, false, 0, 1);
        let (large_bg, large_text) = super::pane_instance_capacity(400, 120, 0, 21.0, false, 0, 1);

        // Text has no fixed part, so the per-cell cost is the whole budget.
        assert_eq!(small_text % small, 0);
        assert_eq!(large_text % large, 0);
        assert_eq!(
            large_text / large,
            small_text / small,
            "text cost per cell must not depend on the grid size"
        );

        // Background has a fixed part of one viewport quad plus the cursor
        // slots; the rest is one instance per cell at either size.
        let fixed = 1 + CURSOR_OVERLAY_SLOTS;
        assert_eq!((small_bg - fixed) % small, 0);
        assert_eq!(
            (large_bg - fixed) / large,
            (small_bg - fixed) / small,
            "bg cost per cell must not depend on the grid size"
        );
    }

    #[test]
    fn slot_budget_covers_box_glyphs_stipple_and_duplicate_separators() {
        let segments = super::super::block_chars::get_box_drawing_geometry('╬', 2.0)
            .unwrap()
            .segments
            .len();
        let (bg, text) = super::pane_instance_capacity(1, 1, 5, 21.0, true, 1, 1);
        assert!(bg >= 1 + 1 + 5 + super::super::CURSOR_OVERLAY_SLOTS);
        assert!(text >= segments + 6);
    }

    #[test]
    fn slot_overlap_excludes_adjacent_ranges_and_includes_cursor_overlay() {
        let slot = super::PaneInstanceRanges {
            bg: 10..13,
            cursor_overlays: 13..15,
            border_fill: 15..17,
            border_below: 17..18,
            text: 24..48,
            border_above: 48..49,
        };
        assert!(!slot.overlaps(0..10, 0..24));
        assert!(!slot.overlaps(18..19, 0..24));
        assert!(!slot.overlaps(12..12, 25..25));
        assert!(slot.overlaps(14..15, 0..24));
        assert!(slot.overlaps(15..16, 0..24));
        assert!(slot.overlaps(17..18, 0..24));
        assert!(slot.overlaps(0..10, 47..49));
        assert!(!slot.overlaps(0..10, 49..50));
    }

    /// PN9: darkening scales RGB and never touches alpha, so a dimmed
    /// glyph stays as opaque as a focused one.
    #[test]
    fn darken_scales_rgb_and_keeps_alpha() {
        assert_eq!(darken_rgb([1.0, 0.5, 0.2, 0.9], 0.5), [0.5, 0.25, 0.1, 0.9]);
        assert_eq!(darken_rgb([0.3, 0.3, 0.3, 1.0], 1.0), [0.3, 0.3, 0.3, 1.0]);
    }
}
