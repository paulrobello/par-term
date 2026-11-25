//! IME (input method editor) event handling for WindowState.
//!
//! winit on macOS suppresses `KeyboardInput` while preedit is active and on
//! commit, so composed text — dead-key accents (Option+e then e → é) and IME
//! conversions (kana → kanji) — arrives only as `WindowEvent::Ime`. Until this
//! module existed those events were swallowed by the catch-all arm in
//! `handle_window_event`, dropping the input entirely.
//!
//! - `Commit`: routed to the focused pane through the same seam as keystrokes
//!   (`send_typed_bytes`: `send_input_via_tmux` first, then the focused
//!   pane's PTY).
//! - `Preedit`/`Enabled`: position the OS candidate window at the terminal
//!   cursor via `set_ime_cursor_area`; the preedit string is stored in
//!   `overlay_state.ime_preedit` for the egui overlay to draw.
//! - `Disabled`: clear composition state.

use crate::app::window_state::WindowState;
use winit::event::Ime;

impl WindowState {
    /// Handle a winit IME event for this window.
    pub(crate) fn handle_ime_event(&mut self, ime: Ime) {
        // While a modal UI is open, egui owns IME (it handles Ime events
        // itself); mirror the keyboard path, which blocks terminal input
        // whenever any UI is visible.
        if self.any_modal_ui_visible() {
            return;
        }

        match ime {
            Ime::Enabled => {
                // The candidate window should appear at the terminal cursor.
                self.update_ime_cursor_area();
            }
            Ime::Preedit(text, _) => {
                if self.overlay_state.ime_preedit.as_deref() != Some(text.as_str()) {
                    self.overlay_state.ime_preedit = Some(text);
                    self.focus_state.needs_redraw = true;
                    self.request_redraw();
                }
                self.update_ime_cursor_area();
            }
            Ime::Commit(text) => {
                // winit sends an empty Preedit right before Commit; clear here
                // too so the overlay never outlives the composition.
                self.overlay_state.ime_preedit = None;
                self.focus_state.needs_redraw = true;
                self.commit_ime_text(&text);
                self.update_ime_cursor_area();
            }
            Ime::Disabled => {
                if self.overlay_state.ime_preedit.take().is_some() {
                    self.focus_state.needs_redraw = true;
                    self.request_redraw();
                }
            }
        }
    }

    /// Send committed IME text to the focused pane as typed bytes.
    /// Bracketed paste is deliberately NOT used — the text is typed input,
    /// not a paste.
    fn commit_ime_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.send_typed_bytes(text.as_bytes().to_vec());
    }

    /// Send bytes to the focused pane as typed input — IME commits and the
    /// leader's literal chord (K8). Same routing seam as keystrokes:
    /// mux/tmux gateway first via `send_input_via_tmux`, then the focused
    /// pane's terminal.
    pub(crate) fn send_typed_bytes(&mut self, bytes: Vec<u8>) {
        if super::key_handler::dispatch_phases::route_bytes_via_tmux(self, &bytes) {
            return;
        }
        super::key_handler::dispatch_phases::write_bytes_to_active_tab(self, bytes);
    }

    /// Tell the OS where the text caret is so the IME candidate window and the
    /// committed text land at the terminal cursor.
    fn update_ime_cursor_area(&self) {
        let Some((x, y, w, h)) = self.focused_cursor_pixel_rect() else {
            return;
        };
        if let Some(window) = &self.window {
            window.set_ime_cursor_area(
                winit::dpi::PhysicalPosition::new(x, y),
                winit::dpi::PhysicalSize::new(w, h),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Ime;
    use crate::app::window_state::WindowState;

    /// A `WindowState` with no window or renderer — the `manners_state` seam.
    fn window_state() -> WindowState {
        let runtime = std::sync::Arc::new(
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build test runtime"),
        );
        WindowState::new(crate::config::Config::default(), runtime)
    }

    #[test]
    fn ime_preedit_is_stored_and_cleared_by_disabled() {
        let mut ws = window_state();
        ws.handle_ime_event(Ime::Preedit("あ".into(), None));
        assert_eq!(ws.overlay_state.ime_preedit.as_deref(), Some("あ"));
        ws.handle_ime_event(Ime::Disabled);
        assert_eq!(ws.overlay_state.ime_preedit, None);
    }

    /// IME commit must reach the focused pane's PTY as typed bytes. On macOS,
    /// dead-key composition (Option+e then e) arrives only as `Ime::Commit("é")`
    /// — winit suppresses the KeyboardInput during composition — so before IME
    /// handling existed the composed character was dropped entirely.
    ///
    /// `cat` echoes the PTY write back through the terminal, so the composed
    /// character appearing in the grid is the proof the write happened.
    #[cfg(unix)]
    #[test]
    fn ime_commit_writes_composed_text_to_local_pane() {
        use std::time::{Duration, Instant};

        let runtime = std::sync::Arc::new(
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build test runtime"),
        );
        let config = crate::config::Config {
            shell: crate::config::ShellConfig {
                custom_shell: Some("cat".into()),
                login_shell: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let tab_config = config.clone();
        let mut ws = WindowState::new(config, std::sync::Arc::clone(&runtime));
        ws.tab_manager
            .new_tab(&tab_config, runtime, false, Some((80, 24)))
            .expect("create cat tab");

        // The dead-key sequence shape: preedit while composing, then commit.
        ws.handle_ime_event(Ime::Preedit("´".into(), Some((0, 0))));
        assert_eq!(ws.overlay_state.ime_preedit.as_deref(), Some("´"));

        ws.handle_ime_event(Ime::Commit("é".into()));
        assert_eq!(
            ws.overlay_state.ime_preedit, None,
            "commit clears the preedit overlay state"
        );

        // The PTY write runs as a task on the window's runtime; tick the
        // current-thread runtime while polling the grid for the echo.
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            ws.runtime.block_on(async {
                tokio::time::sleep(Duration::from_millis(50)).await;
            });
            let tab = ws.tab_manager.active_tab().expect("active tab");
            let term = tab.terminal.try_read().expect("terminal lock");
            let screen = term.export_text();
            if screen.contains('é') {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "IME commit never reached the pane; screen so far:\n{screen}"
            );
        }
    }
}
