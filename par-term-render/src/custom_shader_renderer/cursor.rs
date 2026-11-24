//! Cursor tracking methods for Ghostty-compatible shader effects.
//!
//! This module provides cursor position tracking and style-based dimension
//! calculations for shader-based cursor animations like trails and glows.

use par_term_config::color_u8_to_f32_a;
use par_term_emu_core_rust::cursor::CursorStyle;

use super::CustomShaderRenderer;

impl CustomShaderRenderer {
    /// Update cursor position and appearance for shader effects
    ///
    /// This method tracks cursor movement and records the time of change,
    /// enabling Ghostty-compatible cursor trail effects and animations.
    ///
    /// # Arguments
    /// * `col` - Cursor column position (0-based)
    /// * `row` - Cursor row position (0-based)
    /// * `opacity` - Cursor opacity (0.0 = invisible, 1.0 = fully visible)
    /// * `cursor_color` - Cursor RGBA color
    /// * `style` - Cursor style (Block, Beam, Underline)
    pub fn update_cursor(
        &mut self,
        col: usize,
        row: usize,
        opacity: f32,
        cursor_color: [f32; 4],
        style: CursorStyle,
    ) {
        let new_pos = (col, row);
        let style_changed = style != self.current_cursor_style;
        let pos_changed = new_pos != self.current_cursor_pos;

        if pos_changed || style_changed {
            // Store previous state before updating
            self.previous_cursor_pos = self.current_cursor_pos;
            self.previous_cursor_opacity = self.current_cursor_opacity;
            self.previous_cursor_color = self.current_cursor_color;
            self.previous_cursor_style = self.current_cursor_style;
            self.current_cursor_pos = new_pos;
            self.current_cursor_style = style;

            // Record time of change (same timebase as iTime)
            self.cursor_change_time = self.event_time();

            if pos_changed {
                log::trace!(
                    "Cursor moved: ({}, {}) -> ({}, {}), change_time={:.3}",
                    self.previous_cursor_pos.0,
                    self.previous_cursor_pos.1,
                    col,
                    row,
                    self.cursor_change_time
                );
            }
        }
        self.current_cursor_opacity = opacity;
        self.current_cursor_color = cursor_color;
    }

    /// Hide cursor-driven shader effects until a visible cursor update arrives.
    pub fn clear_cursor(&mut self) {
        if self.current_cursor_opacity == 0.0 && self.current_cursor_color == [0.0, 0.0, 0.0, 0.0] {
            return;
        }

        self.previous_cursor_pos = self.current_cursor_pos;
        self.previous_cursor_opacity = self.current_cursor_opacity;
        self.previous_cursor_color = self.current_cursor_color;
        self.previous_cursor_style = self.current_cursor_style;
        self.current_cursor_opacity = 0.0;
        self.current_cursor_color = [0.0, 0.0, 0.0, 0.0];
        self.cursor_change_time = self.event_time();
    }

    /// Update cell dimensions for cursor pixel position calculation
    ///
    /// # Arguments
    /// * `cell_width` - Cell width in pixels
    /// * `cell_height` - Cell height in pixels
    /// * `padding` - Window padding in pixels
    pub fn update_cell_dimensions(&mut self, cell_width: f32, cell_height: f32, padding: f32) {
        self.cursor_cell_width = cell_width;
        self.cursor_cell_height = cell_height;
        self.cursor_window_padding = padding;
    }

    /// Set vertical content offset (e.g., tab bar height)
    pub fn set_content_offset_y(&mut self, offset: f32) {
        self.cursor_content_offset_y = offset;
    }

    /// Set horizontal content offset (e.g., tab bar on left)
    pub fn set_content_offset_x(&mut self, offset: f32) {
        self.cursor_content_offset_x = offset;
    }

    /// Set display scale factor for DPI-aware cursor sizing
    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        self.scale_factor = scale_factor;
    }

    /// Convert cursor cell coordinates to pixel coordinates
    ///
    /// Returns (x, y) in pixels from top-left corner of the window.
    pub(super) fn cursor_to_pixels(&self, col: usize, row: usize) -> (f32, f32) {
        let x = self.cursor_window_padding
            + self.cursor_content_offset_x
            + (col as f32 * self.cursor_cell_width);
        let y = self.cursor_window_padding
            + self.cursor_content_offset_y
            + (row as f32 * self.cursor_cell_height);
        (x, y)
    }

    /// The cursor rect for the shader uniforms, in this renderer's cell metrics.
    pub(super) fn cursor_rect_for(&self, pos: (usize, usize), style: CursorStyle) -> [f32; 4] {
        cursor_rect(
            self.cursor_to_pixels(pos.0, pos.1),
            style,
            self.cursor_cell_width,
            self.cursor_cell_height,
            self.scale_factor,
            self.texture_height as f32,
        )
    }

    /// Check if cursor animation might need continuous rendering
    ///
    /// Returns true if a cursor trail animation is likely still in progress
    /// (within 1 second of the last cursor movement).
    pub fn cursor_needs_animation(&self) -> bool {
        if self.animation_enabled {
            let current_time = self.shader_time();
            // Allow 1 second for cursor trail animations to complete
            (current_time - self.cursor_change_time) < 1.0
        } else {
            false
        }
    }

    /// Update cursor shader configuration from config values
    ///
    /// # Arguments
    /// * `color` - Cursor color for shader effects [R, G, B] (0-255)
    /// * `trail_duration` - Duration of cursor trail effect in seconds
    /// * `glow_radius` - Radius of cursor glow effect in pixels
    /// * `glow_intensity` - Intensity of cursor glow effect (0.0-1.0)
    pub fn update_cursor_shader_config(
        &mut self,
        color: [u8; 3],
        trail_duration: f32,
        glow_radius: f32,
        glow_intensity: f32,
    ) {
        self.cursor_shader_color = color_u8_to_f32_a(color, 1.0);
        self.cursor_trail_duration = trail_duration.max(0.0);
        self.cursor_glow_radius = glow_radius.max(0.0);
        self.cursor_glow_intensity = glow_intensity.clamp(0.0, 1.0);
    }
}

/// The cursor rect for the shader uniforms: `xy` is the rect's top-left corner in y-up
/// pixels and `zw` its size, so the rect spans `y - h .. y` (Ghostty's convention).
/// `cell_top_left` is the cell's top-left corner in top-left-origin pixels. All sizes
/// are physical pixels (cell dimensions already are).
pub(super) fn cursor_rect(
    cell_top_left: (f32, f32),
    style: CursorStyle,
    cell_width: f32,
    cell_height: f32,
    scale_factor: f32,
    viewport_height: f32,
) -> [f32; 4] {
    let (width, height) = match style {
        CursorStyle::SteadyBlock | CursorStyle::BlinkingBlock => (cell_width, cell_height),
        CursorStyle::SteadyBar | CursorStyle::BlinkingBar => (2.0 * scale_factor, cell_height),
        CursorStyle::SteadyUnderline | CursorStyle::BlinkingUnderline => {
            (cell_width, 2.0 * scale_factor)
        }
    };
    // A style shorter than the cell (underline) sits on the cell's bottom edge.
    let top_down = cell_top_left.1 + (cell_height - height).max(0.0);
    [cell_top_left.0, viewport_height - top_down, width, height]
}

#[cfg(test)]
mod tests {
    use super::*;

    // A 9x18 cell at column 20, row 8 of a 400-px-high viewport.
    const CELL_TOP_LEFT: (f32, f32) = (180.0, 144.0);

    #[test]
    fn block_cursor_rect_is_the_whole_cell() {
        assert_eq!(
            cursor_rect(
                CELL_TOP_LEFT,
                CursorStyle::SteadyBlock,
                9.0,
                18.0,
                1.0,
                400.0
            ),
            [180.0, 256.0, 9.0, 18.0]
        );
    }

    #[test]
    fn bar_cursor_rect_is_a_thin_strip_on_the_left_edge_of_the_cell() {
        assert_eq!(
            cursor_rect(
                CELL_TOP_LEFT,
                CursorStyle::BlinkingBar,
                9.0,
                18.0,
                2.0,
                400.0
            ),
            [180.0, 256.0, 4.0, 18.0]
        );
    }

    #[test]
    fn underline_cursor_rect_sits_on_the_bottom_edge_of_the_cell() {
        assert_eq!(
            cursor_rect(
                CELL_TOP_LEFT,
                CursorStyle::SteadyUnderline,
                9.0,
                18.0,
                1.0,
                400.0
            ),
            [180.0, 240.0, 9.0, 2.0]
        );
    }
}
