//! Phase 1c/1d/2b: cell-border rectangle emission for one pane.
//!
//! For every cell whose `border_id` is non-zero, resolves the id against the
//! pane's border set table, feeds the cell and its four neighbours to the
//! core's one geometry engine (`border_geometry`), and turns each emitted
//! [`BorderRect`] into an existing quad type: outside fills and below-text
//! strokes as [`BackgroundInstance`] quads, above-text strokes as solid-pixel
//! [`TextInstance`] quads (the underline technique) so they contribute alpha
//! and survive custom background shaders. Each rect lands in the draw phase
//! its [`BorderLayer`] names; the phase ordering itself is owned by
//! `ThreePhaseRanges::draw_sequence`.
//!
//! Rect coordinates are device pixels relative to the owning cell's top-left
//! and may be negative or overflow the cell (centred strokes straddle cell
//! edges); the pane scissor rect clips them at draw time, so nothing here
//! clips manually beyond the instance slot bounds.
//!
//! Overflow policy: the engine's worst case per cell is pinned by
//! `the_engine_worst_case_stays_under_the_cap` below; a pane whose staged
//! rects exceed its slot clamps at the slot end and logs at `debug!` —
//! truncation is visible, never a panic, and the pinned test updates the cap
//! deliberately if the engine's real maximum grows.

use super::super::Cell;
use super::super::types::{BackgroundInstance, TextInstance};
use par_term_config::Theme;
use par_term_emu_core_rust::cell_borders::{
    BorderColor, BorderLayer, BorderNeighbors, BorderOutside, BorderPaint, BorderRect, BorderSet,
    BorderStore, border_geometry,
};
use std::sync::Arc;

/// The documented per-cell quad cap, per buffer. Pinned above the engine's
/// measured worst case by the test below (a fully-joined set with every
/// segment double-stroked and every joint rounded, at a 20x40 px cell,
/// measures 604 rects). A larger cell or a denser set than that truncates at
/// the pane slot with a `debug!` log — the documented overflow policy —
/// rather than sizing the buffers for it. Raise the cap only with the new
/// evidence in hand.
pub(crate) const MAX_BORDER_QUADS_PER_CELL: usize = 1024;

/// Theme-resolved colors the emitter needs, as a `Copy` signature input.
///
/// Cell colors arrive pre-resolved in [`Cell`]; border colors do not — a set
/// stores [`BorderColor`] variants (`fg`, `pN`, RGB) that resolve against the
/// active theme. This struct is small enough to compare by value in the pane
/// build signature, so a theme change rebuilds border quads even when the
/// cell buffer identity has not moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BorderThemeColors {
    pub foreground: [f32; 3],
    pub named: [[f32; 3]; 16],
}

impl BorderThemeColors {
    pub(crate) fn from_theme(theme: &Theme) -> Self {
        fn rgb(c: &par_term_config::Color) -> [f32; 3] {
            [c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0]
        }
        Self {
            foreground: rgb(&theme.foreground),
            named: [
                rgb(&theme.black),
                rgb(&theme.red),
                rgb(&theme.green),
                rgb(&theme.yellow),
                rgb(&theme.blue),
                rgb(&theme.magenta),
                rgb(&theme.cyan),
                rgb(&theme.white),
                rgb(&theme.bright_black),
                rgb(&theme.bright_red),
                rgb(&theme.bright_green),
                rgb(&theme.bright_yellow),
                rgb(&theme.bright_blue),
                rgb(&theme.bright_magenta),
                rgb(&theme.bright_cyan),
                rgb(&theme.bright_white),
            ],
        }
    }
}

/// Resolve a stored [`BorderColor`] the way the cell pipeline resolves cell
/// colors: theme colors for the 16 named entries, the emulator's default
/// 256-color palette for the rest.
fn resolve_border_color(color: BorderColor, theme: &BorderThemeColors) -> [f32; 3] {
    match color {
        BorderColor::DefaultFg => theme.foreground,
        BorderColor::Rgb(value) => [
            ((value >> 16) & 0xff) as f32 / 255.0,
            ((value >> 8) & 0xff) as f32 / 255.0,
            (value & 0xff) as f32 / 255.0,
        ],
        BorderColor::Palette(index) => {
            if index < 16 {
                theme.named[index as usize]
            } else {
                let (r, g, b) = par_term_emu_core_rust::color::Color::Indexed(index).to_rgb();
                [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
            }
        }
    }
}

/// One staged rectangle with its absolute pixel origin and resolved color.
struct StagedQuad {
    /// Absolute device-pixel origin (snapped cell origin plus rect offset).
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: [f32; 3],
    alpha: u8,
}

/// Emission inputs for one pane's borders.
pub(super) struct PaneBorderParams<'a> {
    pub cells: &'a [Cell],
    pub cols: usize,
    pub rows: usize,
    pub border_sets: Option<&'a Arc<BorderStore>>,
    pub theme: &'a BorderThemeColors,
    pub content_x: f32,
    pub content_y: f32,
    pub cell_width: f32,
    pub cell_height: f32,
    /// Alpha multiplier for background-pipeline quads (fills and below-text
    /// strokes): window opacity times the pane's opacity multiplier, matching
    /// the cell background path.
    pub bg_alpha: f32,
    /// Alpha multiplier for text-pipeline quads (above-text strokes),
    /// matching the underline path's `text_alpha`.
    pub text_alpha: f32,
    pub bg_index: usize,
    pub bg_end: usize,
    pub text_index: usize,
    pub text_end: usize,
}

/// The instance buffers and renderer constants the emitter writes into,
/// split out of `CellRenderer` so the function is pure and the no-borders
/// path is testable without a GPU surface.
pub(super) struct BorderEmitTargets<'a> {
    pub bg_instances: &'a mut [BackgroundInstance],
    pub text_instances: &'a mut [TextInstance],
    pub width_px: f32,
    pub height_px: f32,
    pub tex_offset: [f32; 2],
    pub tex_size: [f32; 2],
}

/// Emit every bordered cell's rectangles and return the updated cursors plus
/// the three absolute draw ranges (all empty when `border_sets` is `None`).
///
/// Fills and below-text strokes are staged separately, then written back to
/// back into the bg buffer (fills first), so each phase's range stays
/// contiguous even though per-cell emission interleaves the layers.
pub(super) fn emit_pane_borders(
    targets: &mut BorderEmitTargets<'_>,
    p: PaneBorderParams<'_>,
) -> (
    usize,
    usize,
    std::ops::Range<usize>,
    std::ops::Range<usize>,
    std::ops::Range<usize>,
) {
    let PaneBorderParams {
        cells,
        cols,
        rows,
        border_sets,
        theme,
        content_x,
        content_y,
        cell_width,
        cell_height,
        bg_alpha,
        text_alpha,
        bg_index,
        bg_end,
        text_index,
        text_end,
    } = p;

    let fill_start = bg_index;
    let above_start = text_index;
    let empty = fill_start..fill_start;
    let Some(store) = border_sets else {
        return (bg_index, text_index, empty.clone(), empty.clone(), empty);
    };

    let geom_w = (cell_width.round() as u32).max(1);
    let geom_h = (cell_height.round() as u32).max(1);
    let width_f = targets.width_px;
    let height_f = targets.height_px;

    let mut fill: Vec<StagedQuad> = Vec::new();
    let mut below: Vec<StagedQuad> = Vec::new();
    let mut above: Vec<StagedQuad> = Vec::new();

    let neighbor = |cells: &[Cell], r: i64, c: i64| -> Option<BorderSet> {
        if r < 0 || c < 0 || r as usize >= rows || c as usize >= cols {
            return None;
        }
        cells
            .get(r as usize * cols + c as usize)
            .map(|cell| cell.border_id)
            .and_then(|id| (id != 0).then(|| store.get(id)))
    };

    for row in 0..rows {
        for col in 0..cols {
            let Some(cell) = cells.get(row * cols + col) else {
                break;
            };
            if cell.border_id == 0 {
                continue;
            }
            let set = store.get(cell.border_id);
            let neighbors = BorderNeighbors {
                left: neighbor(cells, row as i64, col as i64 - 1),
                right: neighbor(cells, row as i64, col as i64 + 1),
                above: neighbor(cells, row as i64 - 1, col as i64),
                below: neighbor(cells, row as i64 + 1, col as i64),
            };

            // Pixel-snapped cell origin, matching the background-run edges.
            let cell_x = (content_x + col as f32 * cell_width).round() as i32;
            let cell_y = (content_y + row as f32 * cell_height).round() as i32;

            border_geometry(
                &mut |rect: BorderRect| {
                    let staged = |rect: BorderRect, color: [f32; 3]| StagedQuad {
                        x: cell_x + rect.x,
                        y: cell_y + rect.y,
                        w: rect.w,
                        h: rect.h,
                        color,
                        alpha: rect.alpha,
                    };
                    match rect.paint {
                        // The default background stays the viewport fill's
                        // job; painting it per corner would stamp opaque
                        // rectangles over custom backgrounds and shaders.
                        BorderPaint::Outside(BorderOutside::None)
                        | BorderPaint::Outside(BorderOutside::DefaultBg) => {}
                        BorderPaint::Outside(other) => {
                            let color = match other {
                                BorderOutside::Rgb(v) => {
                                    resolve_border_color(BorderColor::Rgb(v), theme)
                                }
                                BorderOutside::Palette(n) => {
                                    resolve_border_color(BorderColor::Palette(n), theme)
                                }
                                _ => unreachable!("None and DefaultBg matched above"),
                            };
                            fill.push(staged(rect, color));
                        }
                        BorderPaint::Stroke(stroke) => {
                            let color = resolve_border_color(stroke.color, theme);
                            match rect.layer() {
                                BorderLayer::OutsideFill => {
                                    unreachable!("stroke rects never take the outside layer")
                                }
                                BorderLayer::BelowText => below.push(staged(rect, color)),
                                BorderLayer::AboveText => above.push(staged(rect, color)),
                            }
                        }
                    }
                },
                set,
                neighbors,
                geom_w,
                geom_h,
            );
        }
    }

    // Write fills, then below-text strokes, back to back into the bg buffer;
    // above-text strokes into the text buffer. Slots clamp at their ends and
    // the truncation is logged once, not per quad.
    let mut idx = fill_start;
    let mut fill_written = 0usize;
    for quad in fill.iter() {
        if idx >= bg_end {
            break;
        }
        write_bg_quad(targets, quad, bg_alpha, width_f, height_f, idx);
        idx += 1;
        fill_written += 1;
    }
    let mut below_written = 0usize;
    for quad in below.iter() {
        if idx >= bg_end {
            break;
        }
        write_bg_quad(targets, quad, bg_alpha, width_f, height_f, idx);
        idx += 1;
        below_written += 1;
    }
    if fill_written < fill.len() || below_written < below.len() {
        log::debug!(
            "border quads truncated at the pane slot: staged {} fill / {} below, wrote {fill_written} / {below_written}",
            fill.len(),
            below.len(),
        );
    }
    let fill_range = fill_start..fill_start + fill_written;
    let below_range = fill_start + fill_written..idx;

    let mut above_written = 0usize;
    for (idx, quad) in (above_start..).zip(above.iter()) {
        if idx >= text_end {
            break;
        }
        targets.text_instances[idx] = TextInstance {
            position: [
                quad.x as f32 / width_f * 2.0 - 1.0,
                1.0 - (quad.y as f32 / height_f * 2.0),
            ],
            size: [
                quad.w as f32 / width_f * 2.0,
                quad.h as f32 / height_f * 2.0,
            ],
            tex_offset: targets.tex_offset,
            tex_size: targets.tex_size,
            color: [
                quad.color[0],
                quad.color[1],
                quad.color[2],
                (quad.alpha as f32 / 255.0) * text_alpha,
            ],
            is_colored: 0,
        };
        above_written += 1;
    }
    if above_written < above.len() {
        log::debug!(
            "above-text border quads truncated at the pane slot: staged {}, wrote {above_written}",
            above.len(),
        );
    }

    (
        below_range.end,
        above_start + above_written,
        fill_range,
        below_range,
        above_start..above_start + above_written,
    )
}

fn write_bg_quad(
    targets: &mut BorderEmitTargets<'_>,
    quad: &StagedQuad,
    alpha_multiplier: f32,
    width_f: f32,
    height_f: f32,
    idx: usize,
) {
    targets.bg_instances[idx] = BackgroundInstance {
        position: [
            quad.x as f32 / width_f * 2.0 - 1.0,
            1.0 - (quad.y as f32 / height_f * 2.0),
        ],
        size: [
            quad.w as f32 / width_f * 2.0,
            quad.h as f32 / height_f * 2.0,
        ],
        color: [
            quad.color[0],
            quad.color[1],
            quad.color[2],
            (quad.alpha as f32 / 255.0) * alpha_multiplier,
        ],
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use par_term_emu_core_rust::cell_borders::{
        BorderJoints, BorderSegments, BorderStroke, BorderStyle,
    };

    /// The realistic worst case stays under the documented cap, so the slot
    /// budget never truncates a legitimate border drawing: a full frame of
    /// double strokes with every corner rounded, an outside fill and rounded
    /// centreline forks, with identical neighbours so shared edges and joins
    /// are all active. Re-run when the engine grows; raise the cap only with
    /// the new evidence in hand.
    #[test]
    fn the_engine_worst_case_stays_under_the_cap() {
        let stroke = |style: BorderStyle| BorderStroke {
            width: 64,
            color: BorderColor::Palette(1),
            centered: true,
            above: false,
            priority: 0,
            style,
        };
        let mut set = BorderSet::EMPTY;
        set.set_stroke(BorderSegments::all(), stroke(BorderStyle::Double));
        set.joints = BorderJoints::CORNERS | BorderJoints::CENTER;
        set.outside = BorderOutside::Rgb(0x101010);
        set.radius = 256;

        let mut count = 0usize;
        border_geometry(
            &mut |_rect: BorderRect| count += 1,
            set,
            BorderNeighbors {
                left: Some(set),
                right: Some(set),
                above: Some(set),
                below: Some(set),
            },
            20,
            40,
        );
        assert!(
            count > 0,
            "a maximal set must emit geometry; the engine API drifted"
        );
        assert!(
            count <= MAX_BORDER_QUADS_PER_CELL,
            "engine worst case {count} exceeds the per-cell cap"
        );
    }

    fn empty_store() -> std::sync::Arc<BorderStore> {
        std::sync::Arc::new(BorderStore::new())
    }

    /// Criterion 3 of the rendering card: with no bordered cell on screen the
    /// emitter must leave the instance buffers untouched and produce three
    /// empty ranges, so the pane's bytes are identical to a border-free build.
    #[test]
    fn a_border_free_pane_emits_nothing_and_touches_no_slots() {
        const COLS: usize = 6;
        const ROWS: usize = 4;
        let mut bg = vec![BackgroundInstance::BLANK; 64];
        let mut text: Vec<TextInstance> = vec![
            TextInstance {
                position: [0.0; 2],
                size: [0.0; 2],
                tex_offset: [0.0; 2],
                tex_size: [0.0; 2],
                color: [0.0; 4],
                is_colored: 0,
            };
            64
        ];
        let before_bg = bg.clone();
        let before_text = text.clone();
        let mut targets = BorderEmitTargets {
            bg_instances: &mut bg,
            text_instances: &mut text,
            width_px: 800.0,
            height_px: 600.0,
            tex_offset: [0.5, 0.5],
            tex_size: [1.0 / 2048.0; 2],
        };
        let cells = vec![Cell::default(); COLS * ROWS];
        let theme = BorderThemeColors {
            foreground: [1.0; 3],
            named: [[0.5; 3]; 16],
        };
        let (bg_index, text_index, fill, below, above) = emit_pane_borders(
            &mut targets,
            PaneBorderParams {
                cells: &cells,
                cols: COLS,
                rows: ROWS,
                border_sets: Some(&empty_store()),
                theme: &theme,
                content_x: 3.0,
                content_y: 4.0,
                cell_width: 10.0,
                cell_height: 20.0,
                bg_alpha: 1.0,
                text_alpha: 1.0,
                bg_index: 5,
                bg_end: 60,
                text_index: 7,
                text_end: 60,
            },
        );
        assert_eq!((bg_index, text_index), (5, 7), "cursors must not move");
        assert!(fill.is_empty() && below.is_empty() && above.is_empty());
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(targets.bg_instances),
            bytemuck::cast_slice::<_, u8>(&before_bg),
            "border-free builds must not touch bg slots"
        );
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(targets.text_instances),
            bytemuck::cast_slice::<_, u8>(&before_text),
            "border-free builds must not touch text slots"
        );
    }

    #[test]
    fn theme_colors_resolve_named_and_rgb() {
        let mut theme = par_term_config::Theme::dracula();
        theme.foreground = par_term_config::Color::new(10, 20, 30);
        let t = BorderThemeColors::from_theme(&theme);
        assert_eq!(t.foreground, [10.0 / 255.0, 20.0 / 255.0, 30.0 / 255.0]);
        assert_eq!(t.named[0], [0.0, 0.0, 0.0]);
        assert_eq!(
            resolve_border_color(BorderColor::Rgb(0xff8000), &t),
            [1.0, 128.0 / 255.0, 0.0]
        );
        assert_eq!(
            resolve_border_color(BorderColor::Palette(1), &t),
            t.named[1]
        );
    }

    /// A one-stroke set, interned in a fresh store; the id the emitter reads.
    fn stroked_set_id(store: &mut BorderStore) -> u32 {
        let stroke = BorderStroke {
            width: 64,
            color: BorderColor::Palette(1),
            centered: false,
            above: false,
            priority: 0,
            style: BorderStyle::Solid,
        };
        let mut set = BorderSet::EMPTY;
        set.set_stroke(BorderSegments::TOP, stroke);
        store.intern(set).expect("intern a border set")
    }

    /// Run the emitter over `cells` (a 4×4 grid, slots 5..100 bg / 7..100
    /// text) and return the two returned cursors and the three staged-list
    /// lengths.
    fn emitter_for(cells: Vec<Cell>) -> (usize, usize, usize, usize, usize) {
        let mut bg = vec![BackgroundInstance::BLANK; 128];
        let mut text = vec![
            TextInstance {
                position: [0.0; 2],
                size: [0.0; 2],
                tex_offset: [0.0; 2],
                tex_size: [0.0; 2],
                color: [0.0; 4],
                is_colored: 0,
            };
            128
        ];
        let mut targets = BorderEmitTargets {
            bg_instances: &mut bg,
            text_instances: &mut text,
            width_px: 800.0,
            height_px: 600.0,
            tex_offset: [0.5, 0.5],
            tex_size: [1.0 / 2048.0; 2],
        };
        let theme = BorderThemeColors {
            foreground: [1.0; 3],
            named: [[0.5; 3]; 16],
        };
        let mut store = BorderStore::new();
        let _id = stroked_set_id(&mut store);
        let store = Arc::new(store);
        let (bg_index, text_index, fill, below, above) = emit_pane_borders(
            &mut targets,
            PaneBorderParams {
                cells: &cells,
                cols: 4,
                rows: 4,
                border_sets: Some(&store),
                theme: &theme,
                content_x: 3.0,
                content_y: 4.0,
                cell_width: 10.0,
                cell_height: 20.0,
                bg_alpha: 1.0,
                text_alpha: 1.0,
                bg_index: 5,
                bg_end: 100,
                text_index: 7,
                text_end: 100,
            },
        );
        (bg_index, text_index, fill.len(), below.len(), above.len())
    }

    /// The emitter stages every bordered cell's quads, not just the last
    /// bordered cell's: the staged lists must accumulate across the whole
    /// pane. This pins the fix for the per-cell clears that survived only the
    /// final cell before the write-back.
    #[test]
    fn every_bordered_cell_stages_its_quads() {
        // Per-cell counts at each position the combined run places a bordered
        // cell, so the combined assertion is sum-of-parts, not a fixed 3x.
        let mut per_position: [usize; 3] = [0; 3];
        for (slot, idx) in [0usize, 5, 10].into_iter().enumerate() {
            let mut cells = vec![Cell::default(); 16];
            cells[idx].border_id = 1;
            let (_bg, _t, _f, below, _a) = emitter_for(cells);
            per_position[slot] = below;
        }
        let mut one = vec![Cell::default(); 16];
        one[0].border_id = 1;
        let (bg_idx, _text_idx, fill_one, below_one, _above_one) = emitter_for(one);
        assert!(
            fill_one == 0 && below_one == per_position[0],
            "one TOP stroke below text"
        );

        let mut three = vec![Cell::default(); 16];
        three[0].border_id = 1;
        three[5].border_id = 1;
        three[10].border_id = 1;
        let (bg_idx3, _text_idx3, _fill_three, below_three, _above_three) = emitter_for(three);
        let expected: usize = per_position.iter().sum();
        assert_eq!(
            below_three, expected,
            "per-position singles: {per_position:?}; got {below_three}, want {expected}"
        );
        assert_eq!(
            bg_idx3,
            bg_idx + (below_three - below_one),
            "bg cursor: {bg_idx} single, {bg_idx3} triple, staged {below_one}/{below_three}"
        );
        assert!(
            below_three > below_one,
            "three cells must stage strictly more than one"
        );
    }

    /// A short cell slice must not panic the neighbor probes: the main loop
    /// bounds-checks with `.get()`, and the neighbor closure must too, or a
    /// right/below probe past the slice end panics.
    #[test]
    fn a_short_cell_slice_does_not_panic_the_neighbor_probes() {
        let mut short = vec![Cell::default(); 5];
        short[4].border_id = 1;
        let (_bg_idx, _text_idx, _fill, below, _above) = emitter_for(short);
        assert!(below > 0, "the bordered cell at index 4 still stages");
    }
}
