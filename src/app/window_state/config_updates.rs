//! Config change detection for WindowState.
//!
//! This module provides the `ConfigChanges` struct for detecting what changed
//! between two configurations, eliminating the need for 21+ individual boolean variables.

use crate::config::Config;

/// Tracks which config fields changed between old and new config
/// This replaces 21+ individual boolean variables with a structured approach
#[derive(Default)]
pub(crate) struct ConfigChanges {
    // Theme
    pub theme: bool,

    // Background shader
    pub shader_animation: bool,
    pub shader_enabled: bool,
    pub shader_path: bool,
    pub shader_speed: bool,
    pub shader_full_content: bool,
    pub shader_text_opacity: bool,
    pub shader_brightness: bool,
    pub shader_textures: bool,
    pub shader_cubemap: bool,
    pub shader_per_shader_config: bool,
    pub shader_use_background_as_channel0: bool,
    pub shader_background_blend_mode: bool,
    pub shader_readability: bool,

    // Cursor shader
    pub cursor_shader_path: bool,
    pub cursor_shader_enabled: bool,
    pub cursor_shader_animation: bool,
    pub cursor_shader_speed: bool,
    pub cursor_shader_disable_in_alt_screen: bool,

    // Window
    pub window_title: bool,
    pub window_decorations: bool,
    pub lock_window_size: bool,
    pub show_window_number: bool,
    pub max_fps: bool,
    pub inactive_tab_fps: bool,
    pub vsync_mode: bool,

    // Cursor appearance
    pub cursor_style: bool,
    pub cursor_blink: bool,
    pub cursor_color: bool,
    pub cursor_text_color: bool,

    // Cursor enhancements
    pub cursor_enhancements: bool,

    // Terminal identification
    pub answerback_string: bool,

    // OSC 9/777/99 notification buffer and OSC data length limits
    pub max_notifications: bool,
    pub max_osc_data_length: bool,

    // Unicode width settings
    pub unicode_width: bool,

    // Opt-in per-code-point emoji widths
    pub codepoint_emoji_widths: bool,

    // Unicode normalization form
    pub normalization_form: bool,

    // Scrollback capacity (live via set_max_scrollback), reflow mode and
    // compact line storage
    pub scrollback_lines: bool,
    pub xterm_resize_reflow: bool,
    pub compact_scrollback: bool,

    // Cell borders (draft `DCS 1 + b` protocol drawing and negotiation)
    pub cell_borders: bool,

    // Background (mode, image, and solid color)
    pub bg_mode: bool,
    pub bg_color: bool,
    pub bg_image_enabled: bool,
    pub bg_image_path: bool,
    pub bg_image_mode: bool,
    pub bg_image_opacity: bool,

    // Inline image settings
    pub image_scaling_mode: bool,
    pub image_preserve_aspect_ratio: bool,

    // Font/spacing (requires rebuild)
    pub font: bool,
    // Font rendering options that can be applied live without full rebuild
    pub font_rendering: bool,
    pub padding: bool,

    // Shader hot reload
    pub shader_hot_reload: bool,
    pub shader_hot_reload_delay: bool,

    // Transparency mode
    pub transparency_mode: bool,
    pub keep_text_opaque: bool,
    pub link_underline_style: bool,

    // Blur settings (macOS only)
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub blur: bool,

    // Keybindings
    pub keybindings: bool,

    // Badge
    pub badge: bool,

    // Command separator lines
    pub command_separator: bool,

    // Per-pane backgrounds
    pub pane_backgrounds: bool,

    // AI Inspector
    pub ai_inspector_auto_approve: bool,
    pub ai_inspector_custom_agents: bool,
    pub ai_inspector_chat_font_size: bool,
}

impl ConfigChanges {
    /// Compare two configs and detect what changed
    pub fn detect(old: &Config, new: &Config) -> Self {
        Self {
            theme: new.theme_colors.theme != old.theme_colors.theme,

            shader_animation: new.shader.custom_shader_animation
                != old.shader.custom_shader_animation,
            shader_enabled: new.shader.custom_shader_enabled != old.shader.custom_shader_enabled,
            shader_path: new.shader.custom_shader != old.shader.custom_shader,
            shader_speed: (new.shader.custom_shader_animation_speed
                - old.shader.custom_shader_animation_speed)
                .abs()
                > f32::EPSILON,
            shader_full_content: new.shader.custom_shader_full_content
                != old.shader.custom_shader_full_content,
            shader_text_opacity: (new.shader.custom_shader_text_opacity
                - old.shader.custom_shader_text_opacity)
                .abs()
                > f32::EPSILON,
            shader_brightness: (new.shader.custom_shader_brightness
                - old.shader.custom_shader_brightness)
                .abs()
                > f32::EPSILON,
            shader_textures: new.shader.custom_shader_channel0 != old.shader.custom_shader_channel0
                || new.shader.custom_shader_channel1 != old.shader.custom_shader_channel1
                || new.shader.custom_shader_channel2 != old.shader.custom_shader_channel2
                || new.shader.custom_shader_channel3 != old.shader.custom_shader_channel3,
            shader_cubemap: new.shader.custom_shader_cubemap != old.shader.custom_shader_cubemap
                || new.shader.custom_shader_cubemap_enabled
                    != old.shader.custom_shader_cubemap_enabled,
            shader_use_background_as_channel0: new.shader.custom_shader_use_background_as_channel0
                != old.shader.custom_shader_use_background_as_channel0,
            shader_background_blend_mode: new.shader.custom_shader_background_channel0_blend_mode
                != old.shader.custom_shader_background_channel0_blend_mode,
            shader_readability: new.shader.custom_shader_auto_dim_under_text
                != old.shader.custom_shader_auto_dim_under_text
                || (new.shader.custom_shader_auto_dim_strength
                    - old.shader.custom_shader_auto_dim_strength)
                    .abs()
                    > f32::EPSILON
                || new.shader.custom_shader_readability_mode
                    != old.shader.custom_shader_readability_mode
                || (new.shader.custom_shader_readability_brightness
                    - old.shader.custom_shader_readability_brightness)
                    .abs()
                    > f32::EPSILON,
            shader_per_shader_config: {
                // Check if the per-shader config for the current shader changed
                let old_override = old
                    .shader
                    .custom_shader
                    .as_ref()
                    .and_then(|name| old.shader_overrides.shader_configs.get(name));
                let new_override = new
                    .shader
                    .custom_shader
                    .as_ref()
                    .and_then(|name| new.shader_overrides.shader_configs.get(name));
                old_override != new_override
            },

            cursor_shader_path: new.shader.cursor_shader != old.shader.cursor_shader,
            cursor_shader_enabled: new.shader.cursor_shader_enabled
                != old.shader.cursor_shader_enabled,
            cursor_shader_animation: new.shader.cursor_shader_animation
                != old.shader.cursor_shader_animation,
            cursor_shader_speed: (new.shader.cursor_shader_animation_speed
                - old.shader.cursor_shader_animation_speed)
                .abs()
                > f32::EPSILON,
            cursor_shader_disable_in_alt_screen: new.shader.cursor_shader_disable_in_alt_screen
                != old.shader.cursor_shader_disable_in_alt_screen,

            window_title: new.window_title != old.window_title,
            window_decorations: new.window.window_decorations != old.window.window_decorations,
            lock_window_size: new.placement.lock_window_size != old.placement.lock_window_size,
            show_window_number: new.placement.show_window_number
                != old.placement.show_window_number,
            max_fps: new.rendering.max_fps != old.rendering.max_fps,
            inactive_tab_fps: new.power.inactive_tab_fps != old.power.inactive_tab_fps,
            vsync_mode: new.rendering.vsync_mode != old.rendering.vsync_mode,

            cursor_style: new.cursor.cursor_style != old.cursor.cursor_style,
            cursor_blink: new.cursor.cursor_blink != old.cursor.cursor_blink,
            cursor_color: new.cursor.cursor_color != old.cursor.cursor_color,
            cursor_text_color: new.cursor.cursor_text_color != old.cursor.cursor_text_color,

            cursor_enhancements: new.cursor.cursor_guide_enabled != old.cursor.cursor_guide_enabled
                || new.cursor.cursor_guide_color != old.cursor.cursor_guide_color
                || new.cursor.cursor_shadow_enabled != old.cursor.cursor_shadow_enabled
                || new.cursor.cursor_shadow_color != old.cursor.cursor_shadow_color
                || new.cursor.cursor_shadow_offset != old.cursor.cursor_shadow_offset
                || (new.cursor.cursor_shadow_blur - old.cursor.cursor_shadow_blur).abs()
                    > f32::EPSILON
                || (new.cursor.cursor_boost - old.cursor.cursor_boost).abs() > f32::EPSILON
                || new.cursor.cursor_boost_color != old.cursor.cursor_boost_color
                || new.cursor.unfocused_cursor_style != old.cursor.unfocused_cursor_style,

            answerback_string: new.shell.answerback_string != old.shell.answerback_string,

            max_notifications: new.notifications.notification_max_buffer
                != old.notifications.notification_max_buffer,
            max_osc_data_length: new.max_osc_data_length != old.max_osc_data_length,

            unicode_width: new.unicode.unicode_version != old.unicode.unicode_version
                || new.unicode.ambiguous_width != old.unicode.ambiguous_width,

            codepoint_emoji_widths: new.unicode.codepoint_emoji_widths
                != old.unicode.codepoint_emoji_widths,

            normalization_form: new.unicode.normalization_form != old.unicode.normalization_form,

            scrollback_lines: new.scrollback.scrollback_lines != old.scrollback.scrollback_lines,
            xterm_resize_reflow: new.scrollback.xterm_resize_reflow
                != old.scrollback.xterm_resize_reflow,
            compact_scrollback: new.scrollback.compact_scrollback
                != old.scrollback.compact_scrollback,

            cell_borders: new.panes.cell_borders != old.panes.cell_borders,

            bg_mode: new.image.background_mode != old.image.background_mode,
            bg_color: new.image.background_color != old.image.background_color,
            bg_image_enabled: new.background.background_image_enabled
                != old.background.background_image_enabled,
            bg_image_path: new.background.background_image != old.background.background_image,
            bg_image_mode: new.background.background_image_mode
                != old.background.background_image_mode,
            bg_image_opacity: (new.background.background_image_opacity
                - old.background.background_image_opacity)
                .abs()
                > f32::EPSILON,

            image_scaling_mode: new.image.image_scaling_mode != old.image.image_scaling_mode,
            image_preserve_aspect_ratio: new.image.image_preserve_aspect_ratio
                != old.image.image_preserve_aspect_ratio,

            font: new.font_family != old.font_family
                || new.font_family_bold != old.font_family_bold
                || new.font_family_italic != old.font_family_italic
                || new.font_family_bold_italic != old.font_family_bold_italic
                || (new.font_size - old.font_size).abs() > f32::EPSILON
                || (new.line_spacing - old.line_spacing).abs() > f32::EPSILON
                || (new.char_spacing - old.char_spacing).abs() > f32::EPSILON,
            font_rendering: new.font_rendering.font_antialias != old.font_rendering.font_antialias
                || new.font_rendering.font_hinting != old.font_rendering.font_hinting
                || new.font_rendering.font_thin_strokes != old.font_rendering.font_thin_strokes
                || (new.font_rendering.minimum_contrast - old.font_rendering.minimum_contrast)
                    .abs()
                    > f32::EPSILON,
            padding: (new.window.window_padding - old.window.window_padding).abs() > f32::EPSILON
                || new.window.hide_window_padding_on_split
                    != old.window.hide_window_padding_on_split,

            shader_hot_reload: new.shader_watch.shader_hot_reload
                != old.shader_watch.shader_hot_reload,
            shader_hot_reload_delay: new.shader_watch.shader_hot_reload_delay
                != old.shader_watch.shader_hot_reload_delay,

            transparency_mode: new.background.transparency_affects_only_default_background
                != old.background.transparency_affects_only_default_background,
            keep_text_opaque: new.background.keep_text_opaque != old.background.keep_text_opaque,
            link_underline_style: new.semantic_history.link_underline_style
                != old.semantic_history.link_underline_style,

            blur: new.window.blur_enabled != old.window.blur_enabled
                || new.window.blur_radius != old.window.blur_radius,

            keybindings: new.keybindings != old.keybindings,

            badge: new.badge.badge_enabled != old.badge.badge_enabled
                || new.badge.badge_format != old.badge.badge_format
                || new.badge.badge_color != old.badge.badge_color
                || (new.badge.badge_color_alpha - old.badge.badge_color_alpha).abs() > f32::EPSILON
                || new.badge.badge_font != old.badge.badge_font
                || new.badge.badge_font_bold != old.badge.badge_font_bold
                || (new.badge.badge_top_margin - old.badge.badge_top_margin).abs() > f32::EPSILON
                || (new.badge.badge_right_margin - old.badge.badge_right_margin).abs()
                    > f32::EPSILON
                || (new.badge.badge_max_width - old.badge.badge_max_width).abs() > f32::EPSILON
                || (new.badge.badge_max_height - old.badge.badge_max_height).abs() > f32::EPSILON,

            command_separator: new.command_separator.command_separator_enabled
                != old.command_separator.command_separator_enabled
                || (new.command_separator.command_separator_thickness
                    - old.command_separator.command_separator_thickness)
                    .abs()
                    > f32::EPSILON
                || (new.command_separator.command_separator_opacity
                    - old.command_separator.command_separator_opacity)
                    .abs()
                    > f32::EPSILON
                || new.command_separator.command_separator_exit_color
                    != old.command_separator.command_separator_exit_color
                || new.command_separator.command_separator_color
                    != old.command_separator.command_separator_color,

            pane_backgrounds: new.image.pane_backgrounds != old.image.pane_backgrounds,

            ai_inspector_auto_approve: new.ai_inspector.ai_inspector_auto_approve
                != old.ai_inspector.ai_inspector_auto_approve,
            ai_inspector_custom_agents: new.ai_inspector.ai_inspector_custom_agents
                != old.ai_inspector.ai_inspector_custom_agents,
            ai_inspector_chat_font_size: (new.ai_inspector.ai_inspector_chat_font_size
                - old.ai_inspector.ai_inspector_chat_font_size)
                .abs()
                > f32::EPSILON,
        }
    }

    /// Returns true if any shader-related setting changed
    pub fn any_shader_change(&self) -> bool {
        self.shader_animation
            || self.shader_enabled
            || self.shader_path
            || self.shader_speed
            || self.shader_full_content
            || self.shader_text_opacity
            || self.shader_brightness
            || self.shader_textures
            || self.shader_cubemap
            || self.shader_per_shader_config
            || self.shader_use_background_as_channel0
            || self.shader_background_blend_mode
            || self.shader_readability
    }

    /// Returns true if any cursor shader path/enabled/animation changed
    pub fn any_cursor_shader_toggle(&self) -> bool {
        self.cursor_shader_path
            || self.cursor_shader_enabled
            || self.cursor_shader_animation
            || self.cursor_shader_speed
            || self.cursor_shader_disable_in_alt_screen
    }

    /// Returns true if any background setting changed (mode, color, or image)
    pub fn any_bg_change(&self) -> bool {
        self.bg_mode
            || self.bg_color
            || self.bg_image_enabled
            || self.bg_image_path
            || self.bg_image_mode
            || self.bg_image_opacity
    }

    /// Returns true if shader watcher needs to be reinitialized
    pub fn needs_watcher_reinit(&self) -> bool {
        self.shader_hot_reload
            || self.shader_hot_reload_delay
            || self.shader_path
            || self.cursor_shader_path
            || self.shader_enabled
            || self.cursor_shader_enabled
    }
}
