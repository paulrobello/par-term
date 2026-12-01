//! Per-pane instance-build cache (ARC-003).
//!
//! `build_pane_instance_buffers` visits every cell of every pane on every
//! frame and re-uploads each pane's whole instance slice. When a pane's build
//! inputs are unchanged, the build and the upload are skipped and last frame's
//! ranges are reused: each pane owns a fixed slot of `pane_instance_capacity`
//! size in the shared instance buffers, disjoint slots mean nothing overwrote
//! a reused pane's bytes, and the GPU keeps them across frames.
//!
//! [`PaneBuildSignature`] captures every input the build consumes; floats
//! compare by bit pattern (equal bits produce equal instances), cells compare
//! by buffer identity — the pane cell caches hand the renderer the same `Arc`
//! until content changes. Glyph identity is covered by invalidating the whole
//! cache whenever the glyph cache or the instance buffers are reallocated.

use super::super::{Cell, PaneViewport};
use super::PaneInstanceRanges;
use par_term_config::SeparatorMark;
use std::sync::{Arc, Weak};

/// A build's inputs as borrows, for comparison against a stored signature.
///
/// Comparing borrows avoids per-frame allocations on the reuse path; the
/// allocation happens once per rebuild inside [`PaneBuildSignature::capture`].
pub(crate) struct PaneBuildInputs<'a> {
    pub cells: Option<&'a Arc<Vec<Cell>>>,
    pub cols: usize,
    pub rows: usize,
    pub cursor_pos: Option<(usize, usize)>,
    pub cursor_opacity: f32,
    pub viewport: &'a PaneViewport,
    pub skip_solid_background: bool,
    pub fill_default_bg_cells: bool,
    pub separator_marks: &'a [SeparatorMark],
    pub background_color: [f32; 3],
    pub window_opacity: f32,
    pub cell_width: f32,
    pub cell_height: f32,
    pub surface_width: u32,
    pub surface_height: u32,
    /// Renderer-global state the emitters read from `CellRenderer`.
    pub emitter: EmitterDigest,
    /// True when the frontend applied transient overlays (search highlights,
    /// URL underlines) to a scratch buffer that is rewritten from cache cells
    /// every frame: its identity never moves, so buffer identity alone cannot
    /// prove the content, and such panes are always rebuilt.
    pub overlay_applied: bool,
    /// Theme-resolved border colors: border quads read the theme directly, so
    /// a theme change rebuilds even when the cell buffer identity has not
    /// moved.
    pub border_theme: super::borders::BorderThemeColors,
    /// Whether a border store snapshot was handed to the build this frame
    /// (`None` when the setting is off or the snapshot was unavailable): the
    /// emitter's whole output collapses to empty ranges without one, so a
    /// flip must rebuild rather than reuse the border-bearing ranges.
    pub border_store_present: bool,
}

/// Content signature of one pane's instance build (ARC-003).
///
/// Two builds with equal inputs write identical instances, so the second is
/// skipped and the first's ranges are reused.
#[derive(Clone, Debug)]
pub(crate) struct PaneBuildSignature {
    cells: Weak<Vec<Cell>>,
    cols: usize,
    rows: usize,
    cursor_pos: Option<(usize, usize)>,
    cursor_opacity_bits: u32,
    viewport_x: f32,
    viewport_y: f32,
    viewport_width: f32,
    viewport_height: f32,
    viewport_opacity_bits: u32,
    viewport_brightness_bits: u32,
    viewport_padding: f32,
    content_offset_x: f32,
    content_offset_y: f32,
    skip_solid_background: bool,
    fill_default_bg_cells: bool,
    separator_marks: Vec<SeparatorMark>,
    background_color: [f32; 3],
    window_opacity_bits: u32,
    cell_width_bits: u32,
    cell_height_bits: u32,
    surface_width: u32,
    surface_height: u32,
    emitter: EmitterDigest,
    border_theme: super::borders::BorderThemeColors,
    border_store_present: bool,
}

impl PaneBuildSignature {
    /// Whether `inputs` would produce the same instances this signature was
    /// captured from.
    ///
    /// Cell-buffer identity requires the stored weak reference to still be
    /// alive and to point at the caller's allocation. An address comparison
    /// against an expired weak is unsound: the gather frees its cells `Arc`
    /// whenever new content arrives, the allocator recycles the freed header
    /// address for the next extraction's `Arc`, and a dangling `as_ptr()` then
    /// equals a *different* buffer's address — the signature would match, the
    /// build and upload would be skipped, and the pane would keep drawing an
    /// older frame's instances (sighting 9, card 01a23332).
    pub(crate) fn matches(&self, i: &PaneBuildInputs<'_>) -> bool {
        let cells_match = match (self.cells.upgrade(), i.cells) {
            (Some(old), Some(new)) => Arc::ptr_eq(&old, new),
            _ => false,
        };
        cells_match
            && self.cols == i.cols
            && self.rows == i.rows
            && self.cursor_pos == i.cursor_pos
            && self.cursor_opacity_bits == i.cursor_opacity.to_bits()
            && self.viewport_x == i.viewport.x
            && self.viewport_y == i.viewport.y
            && self.viewport_width == i.viewport.width
            && self.viewport_height == i.viewport.height
            && self.viewport_opacity_bits == i.viewport.opacity.to_bits()
            && self.viewport_brightness_bits == i.viewport.brightness.to_bits()
            && self.viewport_padding == i.viewport.padding
            && self.content_offset_x == i.viewport.content_offset_x
            && self.content_offset_y == i.viewport.content_offset_y
            && self.skip_solid_background == i.skip_solid_background
            && self.fill_default_bg_cells == i.fill_default_bg_cells
            && self.separator_marks == i.separator_marks
            && self.background_color == i.background_color
            && self.window_opacity_bits == i.window_opacity.to_bits()
            && self.cell_width_bits == i.cell_width.to_bits()
            && self.cell_height_bits == i.cell_height.to_bits()
            && self.surface_width == i.surface_width
            && self.surface_height == i.surface_height
            && self.emitter == i.emitter
            && self.border_theme == i.border_theme
            && self.border_store_present == i.border_store_present
            && !i.overlay_applied
    }

    /// Capture a signature for `inputs`.
    pub(crate) fn capture(i: &PaneBuildInputs<'_>) -> Self {
        Self {
            cells: i.cells.map_or_else(Weak::new, Arc::downgrade),
            cols: i.cols,
            rows: i.rows,
            cursor_pos: i.cursor_pos,
            cursor_opacity_bits: i.cursor_opacity.to_bits(),
            viewport_x: i.viewport.x,
            viewport_y: i.viewport.y,
            viewport_width: i.viewport.width,
            viewport_height: i.viewport.height,
            viewport_opacity_bits: i.viewport.opacity.to_bits(),
            viewport_brightness_bits: i.viewport.brightness.to_bits(),
            viewport_padding: i.viewport.padding,
            content_offset_x: i.viewport.content_offset_x,
            content_offset_y: i.viewport.content_offset_y,
            skip_solid_background: i.skip_solid_background,
            fill_default_bg_cells: i.fill_default_bg_cells,
            separator_marks: i.separator_marks.to_vec(),
            background_color: i.background_color,
            window_opacity_bits: i.window_opacity.to_bits(),
            cell_width_bits: i.cell_width.to_bits(),
            cell_height_bits: i.cell_height.to_bits(),
            surface_width: i.surface_width,
            surface_height: i.surface_height,
            emitter: i.emitter,
            border_theme: i.border_theme,
            border_store_present: i.border_store_present,
        }
    }
}

/// Renderer-global state the pane emitters read from `CellRenderer` fields
/// (ARC-003).
///
/// Configuration-driven scalars plus the cursor styling: all stable across
/// frames, cheap to compare, and every one of them changes what the build
/// writes. Floats compare numerically — equal floats produce equal
/// instances — and styles compare by discriminant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EmitterDigest {
    pub is_focused: bool,
    pub keep_text_opaque: bool,
    pub transparency_affects_only_default_background: bool,
    pub link_underline_stipple: bool,
    pub minimum_contrast: f32,
    pub separator_enabled: bool,
    pub separator_thickness: f32,
    pub separator_opacity: f32,
    pub separator_exit_color: bool,
    pub separator_color: [f32; 3],
    pub cursor_hidden_for_shader: bool,
    pub cursor_guide_enabled: bool,
    pub cursor_shadow_enabled: bool,
    pub cursor_style: std::mem::Discriminant<par_term_emu_core_rust::cursor::CursorStyle>,
    pub cursor_color: [f32; 3],
    pub cursor_text_color: Option<[f32; 3]>,
    pub cursor_guide_color: [f32; 4],
    pub cursor_shadow_color: [f32; 4],
    pub cursor_shadow_offset: [f32; 2],
    pub cursor_boost: f32,
    pub cursor_boost_color: [f32; 3],
    pub cursor_unfocused_style: std::mem::Discriminant<par_term_config::UnfocusedCursorStyle>,
    pub font_ascent: f32,
    pub font_descent: f32,
    pub font_leading: f32,
    pub font_size_pixels: f32,
    pub char_advance: f32,
}

impl EmitterDigest {
    /// Capture the emitter-read state from the renderer.
    pub(crate) fn capture(r: &super::super::CellRenderer) -> Self {
        Self {
            is_focused: r.is_focused,
            keep_text_opaque: r.keep_text_opaque,
            transparency_affects_only_default_background: r
                .transparency_affects_only_default_background,
            link_underline_stipple: r.link_underline_style
                == par_term_config::LinkUnderlineStyle::Stipple,
            minimum_contrast: r.font.minimum_contrast,
            separator_enabled: r.separator.enabled,
            separator_thickness: r.separator.thickness,
            separator_opacity: r.separator.opacity,
            separator_exit_color: r.separator.exit_color,
            separator_color: r.separator.color,
            cursor_hidden_for_shader: r.cursor.hidden_for_shader,
            cursor_guide_enabled: r.cursor.guide_enabled,
            cursor_shadow_enabled: r.cursor.shadow_enabled,
            cursor_style: std::mem::discriminant(&r.cursor.style),
            cursor_color: r.cursor.color,
            cursor_text_color: r.cursor.text_color,
            cursor_guide_color: r.cursor.guide_color,
            cursor_shadow_color: r.cursor.shadow_color,
            cursor_shadow_offset: r.cursor.shadow_offset,
            cursor_boost: r.cursor.boost,
            cursor_boost_color: r.cursor.boost_color,
            cursor_unfocused_style: std::mem::discriminant(&r.cursor.unfocused_style),
            font_ascent: r.font.font_ascent,
            font_descent: r.font.font_descent,
            font_leading: r.font.font_leading,
            font_size_pixels: r.font.font_size_pixels,
            char_advance: r.font.char_advance,
        }
    }
}

/// Last build recorded for one pane slot.
#[derive(Clone, Debug)]
pub(crate) struct PaneSlotCache {
    pub(crate) signature: PaneBuildSignature,
    pub(crate) ranges: PaneInstanceRanges,
    /// Slot bases the ranges were captured at; a pane whose slot moved
    /// (an earlier pane's grid resized) must rebuild even with equal inputs.
    pub(crate) base_bg: usize,
    pub(crate) base_text: usize,
}

/// Mark the single-grid rows whose instance slots `bg` / `text` overlap.
///
/// The pub single-grid builder (`instance_buffers.rs`) caches instances per
/// row over the same arrays, with `grid_cols` background instances and
/// `grid_cols * TEXT_INSTANCES_PER_CELL` text instances per row. Pane writes
/// past the single-grid layout (panes beyond the first) touch no cached row;
/// that builder re-derives its separator and cursor-overlay regions on every
/// call, so row granularity is exact for what its row cache trusts.
pub(crate) fn mark_written_ranges_dirty(
    dirty_rows: &mut [bool],
    grid_cols: usize,
    bg: std::ops::Range<usize>,
    text: std::ops::Range<usize>,
) {
    fn mark_range(dirty_rows: &mut [bool], range: std::ops::Range<usize>, stride: usize) {
        if range.start >= range.end {
            return;
        }
        let last = dirty_rows.len() - 1;
        let first = range.start / stride;
        if first > last {
            // Entirely past the cached layout: no cached row was overwritten.
            return;
        }
        let end = ((range.end - 1) / stride).min(last);
        for row in &mut dirty_rows[first..=end] {
            *row = true;
        }
    }

    if grid_cols == 0 || dirty_rows.is_empty() {
        return;
    }
    mark_range(dirty_rows, bg, grid_cols);
    mark_range(
        dirty_rows,
        text,
        grid_cols * super::super::instance_buffers::TEXT_INSTANCES_PER_CELL,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_emitter() -> EmitterDigest {
        EmitterDigest {
            is_focused: true,
            keep_text_opaque: false,
            transparency_affects_only_default_background: false,
            link_underline_stipple: false,
            minimum_contrast: 0.0,
            separator_enabled: true,
            separator_thickness: 1.0,
            separator_opacity: 1.0,
            separator_exit_color: false,
            separator_color: [0.35, 0.35, 0.35],
            cursor_hidden_for_shader: false,
            cursor_guide_enabled: false,
            cursor_shadow_enabled: false,
            cursor_style: std::mem::discriminant(
                &par_term_emu_core_rust::cursor::CursorStyle::SteadyBlock,
            ),
            cursor_color: [0.8, 0.8, 0.8],
            cursor_text_color: None,
            cursor_guide_color: [1.0, 1.0, 1.0, 1.0],
            cursor_shadow_color: [0.0, 0.0, 0.0, 0.5],
            cursor_shadow_offset: [2.0, 2.0],
            cursor_boost: 1.0,
            cursor_boost_color: [1.0, 1.0, 1.0],
            cursor_unfocused_style: std::mem::discriminant(
                &par_term_config::UnfocusedCursorStyle::Hollow,
            ),
            font_ascent: 14.0,
            font_descent: 4.0,
            font_leading: 1.0,
            font_size_pixels: 18.0,
            char_advance: 10.0,
        }
    }

    fn inputs_for<'a>(
        cells: &'a Arc<Vec<Cell>>,
        viewport: &'a PaneViewport,
    ) -> PaneBuildInputs<'a> {
        PaneBuildInputs {
            cells: Some(cells),
            cols: 3,
            rows: 2,
            cursor_pos: Some((1, 1)),
            cursor_opacity: 1.0,
            viewport,
            skip_solid_background: false,
            fill_default_bg_cells: false,
            separator_marks: &[(2, Some(0), Some((1, 2, 3)))],
            background_color: [0.1, 0.2, 0.3],
            window_opacity: 1.0,
            cell_width: 10.0,
            cell_height: 20.0,
            surface_width: 800,
            surface_height: 600,
            emitter: test_emitter(),
            overlay_applied: false,
            border_theme: crate::cell_renderer::pane_render::borders::BorderThemeColors {
                foreground: [0.9, 0.9, 0.9],
                named: [[0.2; 3]; 16],
            },
            border_store_present: true,
        }
    }

    fn test_cells() -> Arc<Vec<Cell>> {
        let mut cells = Vec::new();
        cells.resize_with(6, Cell::default);
        Arc::new(cells)
    }

    fn test_viewport() -> PaneViewport {
        let mut viewport = PaneViewport::new(0.0, 0.0, 200.0, 100.0, true, 1.0);
        viewport.padding = 2.0;
        viewport.content_offset_x = 1.0;
        viewport.content_offset_y = 0.5;
        viewport
    }

    /// Mutation cases close over the caller's build lifetime so the identity
    /// cases can install alternate borrows owned by the test body.
    type MutationCases<'a> = Vec<(&'static str, Box<dyn Fn(&mut PaneBuildInputs<'a>) + 'a>)>;

    #[test]
    fn signature_moves_when_any_input_moves() {
        let cells = test_cells();
        let viewport = test_viewport();
        let inputs = inputs_for(&cells, &viewport);
        let signature = PaneBuildSignature::capture(&inputs);
        assert!(signature.matches(&inputs));

        // Alternate borrows for the identity cases; all live to the end of
        // the function, so they satisfy the shared build lifetime.
        let moved_cells = &test_cells();
        let vp_x = &PaneViewport { x: 7.0, ..viewport };
        let vp_y = &PaneViewport { y: 3.0, ..viewport };
        let vp_width = &PaneViewport {
            width: 201.0,
            ..viewport
        };
        let vp_height = &PaneViewport {
            height: 101.0,
            ..viewport
        };
        let vp_opacity = &PaneViewport {
            opacity: 0.5,
            ..viewport
        };
        let vp_brightness = &PaneViewport {
            brightness: 0.5,
            ..viewport
        };
        let vp_padding = &PaneViewport {
            padding: 4.0,
            ..viewport
        };
        let vp_offset_x = &PaneViewport {
            content_offset_x: 5.0,
            ..viewport
        };
        let vp_offset_y = &PaneViewport {
            content_offset_y: 2.0,
            ..viewport
        };

        let cases: MutationCases<'_> = vec![
            (
                "cells",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.cells = Some(moved_cells)),
            ),
            ("cols", Box::new(|i: &mut PaneBuildInputs<'_>| i.cols += 1)),
            ("rows", Box::new(|i: &mut PaneBuildInputs<'_>| i.rows += 1)),
            (
                "cursor_pos",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.cursor_pos = None),
            ),
            (
                "cursor_opacity",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.cursor_opacity = 0.5),
            ),
            (
                "viewport.x",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.viewport = vp_x),
            ),
            (
                "viewport.y",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.viewport = vp_y),
            ),
            (
                "viewport.width",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.viewport = vp_width),
            ),
            (
                "viewport.height",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.viewport = vp_height),
            ),
            (
                "viewport.opacity",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.viewport = vp_opacity),
            ),
            (
                "viewport.brightness",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.viewport = vp_brightness),
            ),
            (
                "viewport.padding",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.viewport = vp_padding),
            ),
            (
                "viewport.content_offset_x",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.viewport = vp_offset_x),
            ),
            (
                "viewport.content_offset_y",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.viewport = vp_offset_y),
            ),
            (
                "skip_solid_background",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.skip_solid_background = true),
            ),
            (
                "fill_default_bg_cells",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.fill_default_bg_cells = true),
            ),
            (
                "separator_marks",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.separator_marks = &[]),
            ),
            (
                "background_color",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.background_color = [0.9, 0.8, 0.7]),
            ),
            (
                "window_opacity",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.window_opacity = 0.5),
            ),
            (
                "cell_width",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.cell_width += 1.0),
            ),
            (
                "cell_height",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.cell_height += 1.0),
            ),
            (
                "surface_width",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.surface_width += 1),
            ),
            (
                "surface_height",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.surface_height += 1),
            ),
            (
                "emitter.is_focused",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.emitter.is_focused = false),
            ),
            (
                "emitter.keep_text_opaque",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.emitter.keep_text_opaque = true),
            ),
            (
                "emitter.minimum_contrast",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.emitter.minimum_contrast = 0.5),
            ),
            (
                "emitter.separator_enabled",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.emitter.separator_enabled = false),
            ),
            (
                "emitter.cursor_color",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.emitter.cursor_color = [1.0, 0.2, 0.2]),
            ),
            (
                "border_theme",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.border_theme.foreground = [0.1, 0.1, 0.1]),
            ),
            (
                "border_store_present",
                Box::new(|i: &mut PaneBuildInputs<'_>| i.border_store_present = false),
            ),
        ];

        for (field, mutate) in &cases {
            let mut moved = inputs_for(&cells, &viewport);
            mutate(&mut moved);
            assert!(
                !signature.matches(&moved),
                "signature matched after {field} changed"
            );
        }
    }

    #[test]
    fn signature_matches_identical_inputs() {
        let cells = test_cells();
        let viewport = test_viewport();
        let first = inputs_for(&cells, &viewport);
        let signature = PaneBuildSignature::capture(&first);
        let second = inputs_for(&cells, &viewport);
        assert!(signature.matches(&first));
        assert!(signature.matches(&second));

        // Identical values in a fresh buffer do not match: the signature
        // trusts buffer identity, not content.
        let copied_cells = test_cells();
        let rebuilt = inputs_for(&copied_cells, &viewport);
        assert!(!signature.matches(&rebuilt));
    }

    #[test]
    fn overlay_applied_panels_are_always_rebuilt() {
        let cells = test_cells();
        let viewport = test_viewport();
        let inputs = inputs_for(&cells, &viewport);
        let signature = PaneBuildSignature::capture(&inputs);
        assert!(signature.matches(&inputs));

        let mut overlaid = inputs_for(&cells, &viewport);
        overlaid.overlay_applied = true;
        assert!(!signature.matches(&overlaid));
    }

    /// An expired stored weak must never authenticate a later cell buffer,
    /// even if the allocator recycles the freed header address so the raw
    /// pointers compare equal. Pre-fix, this match was address-dependent —
    /// the hazard itself — so the red state is a dangling-weak compare that
    /// could pass on a recycled allocation; post-fix the property is
    /// unconditional (sighting 9, card 01a23332).
    #[test]
    fn expired_cells_weak_never_matches_a_new_buffer() {
        let cells = test_cells();
        let viewport = test_viewport();
        let inputs = inputs_for(&cells, &viewport);
        let signature = PaneBuildSignature::capture(&inputs);
        assert!(signature.matches(&inputs));

        // Free the captured buffer, then offer a different one whose header
        // may well land on the recycled address.
        drop(cells);
        let recycled = test_cells();
        let rebuilt = inputs_for(&recycled, &viewport);
        assert!(
            !signature.matches(&rebuilt),
            "a dangling cells weak authenticated a different buffer"
        );
    }

    #[test]
    fn dirty_row_marking_follows_the_write_ranges() {
        // bg 5..9 on a 4-column stride covers rows 1 and 2; the empty text
        // range adds nothing.
        let mut dirty = [false; 3];
        mark_written_ranges_dirty(&mut dirty, 4, 5..9, 0..0);
        assert_eq!(dirty, [false, true, true]);

        // Text stride is 4 * TEXT_INSTANCES_PER_CELL = 8, so 9..17 covers
        // rows 1 and 2.
        let mut dirty = [false; 3];
        mark_written_ranges_dirty(&mut dirty, 4, 0..0, 9..17);
        assert_eq!(dirty, [false, true, true]);

        // Ranges entirely past the single-grid layout overwrite no cached
        // row; the same holds for empty ranges.
        let mut dirty = [false; 3];
        mark_written_ranges_dirty(&mut dirty, 4, 100..120, 100..120);
        assert_eq!(dirty, [false, false, false]);

        let mut dirty = [false; 3];
        mark_written_ranges_dirty(&mut dirty, 4, 0..0, 0..0);
        assert_eq!(dirty, [false, false, false]);
    }
}
