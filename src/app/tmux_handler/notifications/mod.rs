//! tmux notification handling — control-mode event routing.
//!
//! Handles all events received from the tmux control-mode parser:
//! session-changed, window-add/close/rename, layout-change, output,
//! pane-focus, session-ended, pause/continue, and sync-action dispatch.
//!
//! ## Gateway Mode
//!
//! Gateway mode writes `tmux -CC` commands to the existing terminal's PTY
//! instead of spawning a separate process. This is the iTerm2 approach and
//! provides reliable tmux integration.
//!
//! The flow is:
//! 1. User selects "Create Session" in picker
//! 2. We write `tmux -CC new-session -s name\n` to the active tab's PTY
//! 3. Enable tmux control mode parsing in the terminal
//! 4. Receive notifications via `%session-changed`, `%output`, etc.
//! 5. Route input via `send-keys` commands back to the same PTY
//!
//! ## Sub-modules
//!
//! - `polling`:        `check_tmux_notifications` — drains, converts and dispatches all events.
//! - `session`:        Session lifecycle (started, renamed, ended) and window-title sync.
//! - `window`:         Window add, close, rename handlers.
//! - `layout`:         Layout-change handler with incremental pane-tree reconciliation.
//! - `layout_new_tab`: Helper that creates a new tab when a layout arrives with no mapping.
//! - `output`:         Output routing to native pane terminals.
//! - `flow_control`:   Pane focus, error, pause/continue, and sync-action dispatch.

#[cfg(feature = "mux")]
pub(crate) mod agent_roster;
mod event_dispatch;
mod flow_control;
mod layout;
mod layout_apply;
mod layout_new_tab;
mod layout_zoom;
#[cfg(feature = "mux")]
pub(crate) mod local_roster;
#[cfg(all(test, feature = "mux", unix))]
mod local_roster_tests;
#[cfg(feature = "mux")]
pub(crate) mod mux;
#[cfg(all(test, feature = "mux", unix))]
mod mux_adopt_tests;
#[cfg(feature = "mux")]
mod mux_attach;
#[cfg(all(test, feature = "mux"))]
mod mux_attach_flow_tests;
#[cfg(all(test, feature = "mux", unix))]
mod mux_attach_torture_tests;
#[cfg(feature = "mux")]
pub(crate) mod mux_attention;
#[cfg(all(test, feature = "mux", unix))]
mod mux_attention_tests;
#[cfg(feature = "mux")]
mod mux_deferred;
#[cfg(all(test, feature = "mux"))]
mod mux_detach_tests;
#[cfg(feature = "mux")]
pub(crate) mod mux_directory;
#[cfg(feature = "mux")]
mod mux_drain;
#[cfg(all(test, feature = "mux"))]
mod mux_drain_tests;
#[cfg(all(test, feature = "mux", unix))]
mod mux_graphics_seed_tests;
#[cfg(all(test, feature = "mux"))]
mod mux_health_tests;
#[cfg(all(test, feature = "mux"))]
mod mux_input_routing_tests;
#[cfg(all(test, feature = "mux", unix))]
mod mux_leader_tests;
#[cfg(all(test, feature = "mux"))]
mod mux_mirror_read_tests;
#[cfg(all(test, feature = "mux"))]
mod mux_output_backlog_tests;
#[cfg(all(test, feature = "mux"))]
mod mux_output_hooks_tests;
#[cfg(all(test, feature = "mux"))]
mod mux_pane_env_tests;
#[cfg(feature = "mux")]
pub(crate) mod mux_pane_exit;
#[cfg(feature = "mux")]
mod mux_pane_moves;
#[cfg(all(test, feature = "mux"))]
mod mux_pane_ops_tests;
#[cfg(all(test, feature = "mux"))]
mod mux_pane_sync_tests;
#[cfg(feature = "mux")]
mod mux_panes;
#[cfg(all(test, feature = "mux", unix))]
mod mux_reattach_scrollback_tests;
#[cfg(feature = "mux")]
pub(crate) mod mux_reconnect;
#[cfg(all(test, feature = "mux", unix))]
mod mux_reflow_tests;
#[cfg(all(test, feature = "mux"))]
mod mux_roster_titles_tests;
#[cfg(all(test, feature = "mux"))]
mod mux_session_end_tests;
#[cfg(feature = "mux")]
pub(crate) mod mux_sessions;
#[cfg(all(test, feature = "mux", unix))]
mod mux_sessions_tests;
#[cfg(all(test, feature = "mux"))]
mod mux_tab_ops_tests;
#[cfg(feature = "mux")]
pub(crate) mod mux_telemetry;
#[cfg(all(test, feature = "mux"))]
pub(crate) mod mux_test_seams;
#[cfg(feature = "mux")]
mod mux_transport;
mod output;
mod polling;
mod session;
mod window;
