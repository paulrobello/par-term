//! Context menu for tab options (rename, color, icon, duplicate, close).
//!
//! Contains the [`TabBarUI`] method for rendering the right-click context menu
//! that appears when a tab is right-clicked in either horizontal or vertical layout.

use crate::tab::TabId;
use crate::ui_constants::{
    TAB_COLOR_HEX_EDIT_WIDTH, TAB_COLOR_SWATCH_ROUNDING, TAB_COLOR_SWATCH_SIZE,
    TAB_CONTEXT_MENU_ITEM_HEIGHT, TAB_CONTEXT_MENU_MIN_WIDTH, TAB_ICON_PICKER_GLYPH_SIZE,
    TAB_ICON_PICKER_MAX_HEIGHT, TAB_ICON_PICKER_MIN_WIDTH, TAB_RENAME_EDIT_WIDTH,
};

use super::TabBarAction;
use super::TabBarUI;

impl TabBarUI {
    /// Render the context menu for tab options.
    pub(super) fn render_context_menu(
        &mut self,
        ctx: &egui::Context,
        tab_id: TabId,
    ) -> TabBarAction {
        let mut action = TabBarAction::None;
        let mut close_menu = false;

        // Handle Escape: cancel rename/icon picker if active, otherwise close menu
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.renaming_tab {
                self.renaming_tab = false;
            } else if self.picking_icon {
                self.picking_icon = false;
            } else {
                close_menu = true;
            }
        }

        let area_response = egui::Area::new(egui::Id::unique("tab_context_menu"))
            .fixed_pos(self.context_menu_pos)
            .constrain(true)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::symmetric(1, 4))
                    .show(ui, |ui| {
                        ui.set_min_width(TAB_CONTEXT_MENU_MIN_WIDTH);
                        ui.style_mut().spacing.item_spacing = egui::vec2(0.0, 0.0);

                        // Menu item helper
                        let menu_item = |ui: &mut egui::Ui, label: &str| -> bool {
                            let response = ui.add_sized(
                                [ui.available_width(), TAB_CONTEXT_MENU_ITEM_HEIGHT],
                                egui::Button::new(label)
                                    .frame(false)
                                    .fill(egui::Color32::TRANSPARENT),
                            );
                            response.clicked()
                        };

                        // New Local Tab: a plain local shell, skipping the
                        // par-mux routes (daemon new-window while attached,
                        // use_mux_by_default attach when not).
                        if menu_item(ui, "New Local Tab") {
                            action = TabBarAction::NewLocalTab;
                            close_menu = true;
                        }
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);

                        // Rename Tab
                        if self.renaming_tab {
                            ui.horizontal(|ui| {
                                ui.add_space(8.0);
                                let response = ui.add(
                                    egui::TextEdit::singleline(&mut self.rename_buffer)
                                        .desired_width(TAB_RENAME_EDIT_WIDTH)
                                        .hint_text("Tab name"),
                                );
                                // Auto-focus when first shown
                                if !response.has_focus() {
                                    response.request_focus();
                                }
                                // Submit on Enter
                                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    let name = self.rename_buffer.trim().to_string();
                                    action = TabBarAction::RenameTab(tab_id, name);
                                    self.renaming_tab = false;
                                    close_menu = true;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new("Leave blank to use auto title")
                                        .weak()
                                        .small(),
                                );
                            });
                            ui.add_space(2.0);
                        } else if menu_item(ui, "Rename Tab") {
                            self.renaming_tab = true;
                            self.rename_activated_frame = ui.ctx().cumulative_frame_nr();
                            self.rename_buffer = self.context_menu_title.clone();
                        }

                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);

                        // Tab Icon section
                        if self.picking_icon {
                            ui.horizontal(|ui| {
                                ui.add_space(8.0);
                                ui.label("Icon:");
                                let response = ui.add(
                                    egui::TextEdit::singleline(&mut self.icon_buffer)
                                        .desired_width(TAB_COLOR_HEX_EDIT_WIDTH)
                                        .hint_text("Icon"),
                                );
                                if !response.has_focus() {
                                    response.request_focus();
                                }
                                // Nerd Font picker button
                                let picker_label = if self.icon_buffer.is_empty() {
                                    "\u{ea7b}"
                                } else {
                                    &self.icon_buffer
                                };
                                let picker_btn =
                                    ui.button(picker_label).on_hover_text("Icon picker");
                                egui::Popup::from_toggle_button_response(&picker_btn)
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                    .show(|ui| {
                                        ui.set_min_width(TAB_ICON_PICKER_MIN_WIDTH);
                                        egui::ScrollArea::vertical()
                                            .max_height(TAB_ICON_PICKER_MAX_HEIGHT)
                                            .show(ui, |ui| {
                                                egui::Frame::NONE
                                                    .inner_margin(egui::Margin {
                                                        right: 10,
                                                        ..Default::default()
                                                    })
                                                    .show(ui, |ui| {
                                                        for (category, icons) in
                                                            crate::settings_ui::nerd_font::NERD_FONT_PRESETS
                                                        {
                                                            ui.label(
                                                                egui::RichText::new(*category)
                                                                    .small()
                                                                    .strong(),
                                                            );
                                                            ui.horizontal_wrapped(|ui| {
                                                                for (icon, label) in *icons {
                                                                    let btn = ui.add_sized(
                                                                        [
                                                                            TAB_ICON_PICKER_GLYPH_SIZE
                                                                                + 12.0,
                                                                            TAB_ICON_PICKER_GLYPH_SIZE
                                                                                + 12.0,
                                                                        ],
                                                                        egui::Button::new(
                                                                            egui::RichText::new(*icon)
                                                                                .size(
                                                                                TAB_ICON_PICKER_GLYPH_SIZE,
                                                                            ),
                                                                        )
                                                                        .frame(false),
                                                                    );
                                                                    if btn.on_hover_text(*label).clicked() {
                                                                        self.icon_buffer = icon.to_string();
                                                                        egui::Popup::close_all(ui.ctx());
                                                                    }
                                                                }
                                                            });
                                                            ui.add_space(2.0);
                                                        }
                                                        ui.add_space(4.0);
                                                        if ui.button("Clear icon").clicked() {
                                                            self.icon_buffer.clear();
                                                            egui::Popup::close_all(ui.ctx());
                                                        }
                                                    });
                                            });
                                    });
                            });
                            // Submit on Enter
                            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                                let icon = self.icon_buffer.trim().to_string();
                                action = TabBarAction::SetTabIcon(
                                    tab_id,
                                    if icon.is_empty() { None } else { Some(icon) },
                                );
                                self.picking_icon = false;
                                close_menu = true;
                            }
                        } else if menu_item(ui, "Set Icon") {
                            self.picking_icon = true;
                            self.icon_activated_frame = ui.ctx().cumulative_frame_nr();
                        }

                        // Clear Icon (only show when tab has a custom icon)
                        if self.context_menu_icon.is_some()
                            && !self.picking_icon
                            && menu_item(ui, "Clear Icon")
                        {
                            action = TabBarAction::SetTabIcon(tab_id, None);
                            close_menu = true;
                        }

                        // Duplicate Tab
                        if menu_item(ui, "Duplicate Tab") {
                            action = TabBarAction::Duplicate(tab_id);
                            close_menu = true;
                        }

                        // Profile (UX.md PR5/PR6): change it through Open
                        // Profiles, pin it against automatic switching.
                        if menu_item(ui, "Change Profile…") {
                            action = TabBarAction::ChangeProfile(tab_id);
                            close_menu = true;
                        }
                        if menu_item(ui, "Pin / Unpin Profile") {
                            action = TabBarAction::TogglePinProfile(tab_id);
                            close_menu = true;
                        }

                        // Close Tab
                        if menu_item(ui, "Close Tab") {
                            action = TabBarAction::Close(tab_id);
                            close_menu = true;
                        }

                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);

                        // ----- Move Tab entries -----
                        let can_move = !self.move_gateway_active;
                        let has_other_windows = !self.move_candidates.is_empty();

                        // Move within the window's strip: the same Reorder
                        // action a drag emits (the handler keeps the mux
                        // order in sync), targets from the index recorded
                        // at the right-click, hidden when the menu was
                        // opened without one. Edge rows disable instead of
                        // wrapping.
                        if let Some(index) = self.context_menu_index {
                            let count = self.move_source_tab_count;
                            let can_earlier = index > 0;
                            let can_later = index + 1 < count;
                            ui.add_enabled_ui(can_earlier, |ui| {
                                if menu_item(ui, "Move Tab Left") {
                                    action = TabBarAction::Reorder(tab_id, index - 1);
                                    close_menu = true;
                                }
                            });
                            ui.add_enabled_ui(can_later, |ui| {
                                if menu_item(ui, "Move Tab Right") {
                                    action = TabBarAction::Reorder(tab_id, index + 1);
                                    close_menu = true;
                                }
                            });
                            ui.add_enabled_ui(can_earlier, |ui| {
                                if menu_item(ui, "Move Tab to Beginning") {
                                    action = TabBarAction::Reorder(tab_id, 0);
                                    close_menu = true;
                                }
                            });
                            ui.add_enabled_ui(can_later, |ui| {
                                if menu_item(ui, "Move Tab to End") {
                                    action = TabBarAction::Reorder(tab_id, count - 1);
                                    close_menu = true;
                                }
                            });
                        }

                        // "Move Tab to New Window" — disabled for gateway-active windows
                        // and for solo-tab source windows (visually a no-op).
                        let new_window_enabled =
                            can_move && self.move_source_tab_count >= 2;
                        ui.add_enabled_ui(new_window_enabled, |ui| {
                            if menu_item(ui, "Move Tab to New Window") {
                                action = TabBarAction::MoveTabToNewWindow(tab_id);
                                close_menu = true;
                            }
                        });

                        // "Move Tab to Window →" submenu — hidden entirely if there
                        // are no other windows or the move is disabled by gateway.
                        if can_move && has_other_windows {
                            let candidates = self.move_candidates.clone();
                            ui.menu_button("Move Tab to Window ▸", |ui| {
                                for (win_id, label) in candidates.iter() {
                                    if ui.button(label).clicked() {
                                        action = TabBarAction::MoveTabToExistingWindow(
                                            tab_id, *win_id,
                                        );
                                        close_menu = true;
                                    }
                                }
                            });
                        }

                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);
                        // ----- end Move Tab entries -----

                        // ----- Promote / Demote -----
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);

                        // "Promote Pane to Tab" — only when tab has multiple panes
                        let has_multiple_panes = self.tab_has_multiple_panes;
                        ui.add_enabled_ui(has_multiple_panes, |ui| {
                            if menu_item(ui, "Promote Pane to Tab") {
                                action = TabBarAction::PromotePaneToTab(tab_id);
                                close_menu = true;
                            }
                        });

                        // "Demote Tab to Pane" — only when there are other tabs to receive it
                        // — and never for a par-mux tab `join-pane` cannot move.
                        let has_other_tabs = self.move_source_tab_count >= 2;
                        let refusal = self.demote_refusal;
                        let response = ui.add_enabled_ui(
                            has_other_tabs && refusal.is_none(),
                            |ui| {
                                if menu_item(ui, "Demote Tab to Pane") {
                                    action = TabBarAction::DemoteTabToPane(tab_id);
                                    close_menu = true;
                                }
                            },
                        );
                        if let Some(reason) = refusal {
                            response.response.on_disabled_hover_text(reason);
                        }

                        // Tab Color section
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label("Tab Color:");
                        });

                        ui.add_space(4.0);

                        // Color presets row
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);

                            let presets: &[([u8; 3], &str)] = &[
                                ([165, 38, 38], "Red"),
                                ([165, 98, 38], "Orange"),
                                ([165, 135, 38], "Yellow"),
                                ([38, 135, 38], "Green"),
                                ([38, 135, 135], "Cyan"),
                                ([38, 75, 165], "Blue"),
                                ([135, 38, 135], "Purple"),
                            ];

                            for (color, name) in presets {
                                let btn = ui.add(
                                    egui::Button::new("")
                                        .fill(egui::Color32::from_rgb(color[0], color[1], color[2]))
                                        .min_size(egui::vec2(
                                            TAB_COLOR_SWATCH_SIZE,
                                            TAB_COLOR_SWATCH_SIZE,
                                        ))
                                        .corner_radius(TAB_COLOR_SWATCH_ROUNDING),
                                );
                                if btn.clicked() {
                                    action = TabBarAction::SetColor(tab_id, *color);
                                    close_menu = true;
                                }
                                if btn.hovered() {
                                    btn.on_hover_text(*name);
                                }
                            }

                            ui.add_space(4.0);

                            // Custom color picker
                            if ui.color_edit_button_srgb(&mut self.editing_color).changed() {
                                action = TabBarAction::SetColor(tab_id, self.editing_color);
                            }
                        });

                        ui.add_space(4.0);

                        // Clear color option
                        if menu_item(ui, "Clear Color") {
                            action = TabBarAction::ClearColor(tab_id);
                            close_menu = true;
                        }
                    });
            });

        // Close menu if clicked outside (but not on the same frame it was opened,
        // rename mode was activated, or icon picker mode was activated)
        let current_frame = ctx.cumulative_frame_nr();
        if current_frame > self.context_menu_opened_frame
            && current_frame > self.rename_activated_frame
            && current_frame > self.icon_activated_frame
            && ctx.input(|i| i.pointer.any_click())
            && !area_response.response.hovered()
            // Only close if no action was taken (let button clicks register)
            && !close_menu
            && action == TabBarAction::None
            // Don't close while icon picker is active — the popup opens on a
            // separate egui layer so clicks inside it appear "outside" this area
            && !self.picking_icon
        {
            // UX.md B31 / OV4: clicking away from an inline rename cancels it,
            // the same as pane rename; only Enter submits.
            close_menu = true;
        }

        // Close menu if action taken or cancelled
        if close_menu {
            self.context_menu_tab = None;
            self.context_menu_index = None;
            self.renaming_tab = false;
            self.picking_icon = false;
        }

        action
    }
}

#[cfg(test)]
mod tests {
    use super::{TabBarAction, TabBarUI};

    /// Run one frame of the context menu with `events` as input.
    fn frame(ctx: &egui::Context, bar: &mut TabBarUI, events: Vec<egui::Event>) -> TabBarAction {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let mut action = TabBarAction::None;
        let mut output = ctx.run_ui(input, |ui| action = bar.render_context_menu(ui.ctx(), 7));
        // An undrained texture delta trips epaint's debug assertion on drop.
        output.textures_delta.clear();
        action
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    /// UX.md TW6 + B31: a double-click rename opens in rename mode, and a
    /// click away cancels it instead of saving the buffer.
    #[test]
    fn click_away_cancels_an_inline_rename() {
        let ctx = egui::Context::default();
        let mut bar = TabBarUI::new();
        frame(&ctx, &mut bar, vec![]);
        bar.begin_rename(7, "Tab 1", egui::pos2(100.0, 40.0), 0);
        assert!(bar.is_renaming());
        bar.rename_buffer = "typed but not submitted".to_string();

        let away = egui::pos2(1000.0, 700.0);
        frame(&ctx, &mut bar, vec![egui::Event::PointerMoved(away)]);
        let pressed = frame(&ctx, &mut bar, vec![button(away, true)]);
        let released = frame(&ctx, &mut bar, vec![button(away, false)]);

        for action in [pressed, released] {
            assert_eq!(action, TabBarAction::None, "click-away must not rename");
        }
        assert!(!bar.is_renaming());
    }

    /// Open the menu for tab 7 at a known index/count, as a right-click
    /// would (the two right-click sites record the index; the count rides
    /// the per-frame move-tab context).
    fn open_menu(bar: &mut TabBarUI, index: usize, count: usize) {
        bar.context_menu_tab = Some(7);
        bar.context_menu_index = Some(index);
        bar.context_menu_pos = egui::pos2(100.0, 40.0);
        bar.context_menu_opened_frame = 0;
        bar.renaming_tab = false;
        bar.picking_icon = false;
        bar.context_menu_icon = None;
        bar.move_source_tab_count = count;
    }

    /// The menu's rows are fixed-height buttons at item spacing 0, so a
    /// row's click point is menu-top + margin + row * 24 (+12 to center) —
    /// plus one measured `MENU_SEPARATOR_GAP` per separator crossed. The
    /// Duplicate canary in the test below pins the row math before the
    /// move-row assertions run.
    /// The full section gap: `add_space(4) + separator + add_space(4)`,
    /// the separator itself allocating 6 px at item spacing 0 (egui
    /// 0.36's default `SeparatorStyle::spacing`). The Duplicate canary
    /// re-derives the row math on every run, so an egui theme change that
    /// moves the gap fails loudly instead of clicking the wrong row.
    const MENU_SEPARATOR_GAP: f32 = 14.0;
    fn item_y(row: usize, separators: usize) -> f32 {
        56.0 + row as f32 * 24.0 + separators as f32 * MENU_SEPARATOR_GAP
    }

    /// The four move-within-window items, edge-disabled, emitting the same
    /// `Reorder` action a drag does — the mux tab order then follows
    /// through the handler's existing sync. The Duplicate canary pins the
    /// row math before any move-row assertion runs.
    #[test]
    fn the_menu_moves_a_tab_left_right_and_to_the_edges() {
        let ctx = egui::Context::default();
        let mut bar = TabBarUI::new();
        frame(&ctx, &mut bar, vec![]);
        open_menu(&mut bar, 2, 4);

        // Canary: Duplicate is row 3 (New Local Tab 0 | gap | Rename 1 |
        // gap | Set Icon 2, Duplicate 3) — it reads Duplicate, so the row
        // math is honest.
        let at = item_y(3, 2);
        frame(
            &ctx,
            &mut bar,
            vec![egui::Event::PointerMoved(egui::pos2(150.0, at))],
        );
        let _ = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), true)]);
        let released = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), false)]);
        assert_eq!(released, TabBarAction::Duplicate(7), "canary released");

        // Left at index 1: target 0. Two separators crossed (the gaps
        // under New Local Tab and Rename).
        open_menu(&mut bar, 1, 4);
        let at = item_y(7, 3);
        frame(
            &ctx,
            &mut bar,
            vec![egui::Event::PointerMoved(egui::pos2(150.0, at))],
        );
        let _ = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), true)]);
        let left = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), false)]);
        assert_eq!(left, TabBarAction::Reorder(7, 0), "Move Tab Left");

        // Right at index 1: target 2.
        open_menu(&mut bar, 1, 4);
        let at = item_y(8, 3);
        frame(
            &ctx,
            &mut bar,
            vec![egui::Event::PointerMoved(egui::pos2(150.0, at))],
        );
        let _ = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), true)]);
        let right = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), false)]);
        assert_eq!(right, TabBarAction::Reorder(7, 2), "Move Tab Right");

        // Beginning at index 1: target 0.
        open_menu(&mut bar, 1, 4);
        let at = item_y(9, 3);
        frame(
            &ctx,
            &mut bar,
            vec![egui::Event::PointerMoved(egui::pos2(150.0, at))],
        );
        let _ = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), true)]);
        let begin = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), false)]);
        assert_eq!(begin, TabBarAction::Reorder(7, 0), "Move Tab to Beginning");

        // End at index 1 of 4: target 3.
        open_menu(&mut bar, 1, 4);
        let at = item_y(10, 3);
        frame(
            &ctx,
            &mut bar,
            vec![egui::Event::PointerMoved(egui::pos2(150.0, at))],
        );
        let _ = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), true)]);
        let end = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), false)]);
        assert_eq!(end, TabBarAction::Reorder(7, 3), "Move Tab to End");

        // Edges: at index 0 the Left row is disabled — the click lands but
        // produces nothing; at the last index Right does the same.
        open_menu(&mut bar, 0, 4);
        let at = item_y(7, 3);
        frame(
            &ctx,
            &mut bar,
            vec![egui::Event::PointerMoved(egui::pos2(150.0, at))],
        );
        let _ = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), true)]);
        let left_edge = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), false)]);
        assert_eq!(left_edge, TabBarAction::None, "Left is disabled at index 0");
        open_menu(&mut bar, 3, 4);
        let at = item_y(8, 3);
        frame(
            &ctx,
            &mut bar,
            vec![egui::Event::PointerMoved(egui::pos2(150.0, at))],
        );
        let _ = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), true)]);
        let right_edge = frame(&ctx, &mut bar, vec![button(egui::pos2(150.0, at), false)]);
        assert_eq!(
            right_edge,
            TabBarAction::None,
            "Right is disabled at the last index"
        );
    }
}
