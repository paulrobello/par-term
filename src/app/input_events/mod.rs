//! Keyboard input event processing for WindowState.
//!
//! ## Sub-modules
//!
//! - `key_handler`: `handle_key_event` entry point and all per-category keyboard
//!   sub-handlers (scroll keys, config reload, clipboard history, command history,
//!   paste special, search, AI inspector, utility shortcuts, tab shortcuts).
//! - `profile_actions`: the `open_profile:<id>` family of registry actions
//!   (UX.md PR3) — per-profile shortcuts are bindings to these.
//! - `keybinding_actions`: named keybinding action dispatch (`execute_keybinding_action`).
//! - `keybinding_display_actions`: font-size, cursor-style, tab-switch, and
//!   throughput-mode action handlers (delegated from `keybinding_actions`).
//! - `keybinding_helpers`: visual helpers (`show_toast`, `show_pane_indices`) and
//!   shader toggles (`toggle_background_shader`, `toggle_cursor_shader`).
//! - `snippet_actions`: snippet execution (`execute_snippet`) and custom action
//!   execution (`execute_custom_action`).
//! - `ime`: `WindowEvent::Ime` handling — IME commit routing, preedit state,
//!   candidate-window positioning.
//!
//! `keybinding_actions` and `keybinding_display_actions` dispatch through
//! static tables rather than `match` ladders; `dispatch_tests` carries the
//! coverage, uniqueness, and precedence guards that replace what the compiler
//! checked before.

mod agent_launch;
#[cfg(test)]
mod dispatch_tests;
mod ime;
mod key_handler;
pub(crate) mod keybinding_actions;
pub(crate) mod keybinding_display_actions;
pub(crate) mod keybinding_helpers;
pub(crate) mod keybinding_view_actions;
mod pane_actions;
mod profile_actions;
pub(crate) mod snippet_actions;
mod tab_nav_actions;

pub(crate) fn queue_terminal_input(
    terminal: &tokio::sync::RwLock<par_term_terminal::TerminalManager>,
    bytes: Vec<u8>,
) -> std::io::Result<()> {
    terminal
        .try_read()
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::WouldBlock, "terminal is busy"))?
        .enqueue_input(bytes)
}

pub(crate) fn queue_terminal_paste(
    terminal: &tokio::sync::RwLock<par_term_terminal::TerminalManager>,
    text: String,
    delay_ms: u64,
) -> std::io::Result<()> {
    terminal
        .try_read()
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::WouldBlock, "terminal is busy"))?
        .enqueue_paste(text, delay_ms)
}
