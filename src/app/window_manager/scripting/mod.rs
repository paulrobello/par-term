//! Script state synchronization for the window manager.
//!
//! This module handles forwarding terminal events to scripts, reading script
//! commands/output, and syncing their running state to the settings window UI.
//!
//! ## Sub-modules
//!
//! - `config_change` — `PendingScriptAction` enum, command tokenisation, and
//!   allowlisted config-key application
//! - `scripting_lifecycle` — `start_script` and `stop_script` implementations
//! - `write_text` — queueing a `WriteText` payload behind the confirmation dialog

mod config_change;
mod deferred_actions;
mod scripting_lifecycle;
mod write_text;

use crate::LogErr;
use std::time::Instant;

use par_term_scripting::ScriptStatus;
use winit::window::WindowId;

use config_change::PendingScriptAction;

use super::WindowManager;
use crate::tab::TabId;

/// A script command that could not be executed while `self.windows` was borrowed,
/// tagged with the window and tab whose script produced it.
///
/// The tag is what makes servicing background tabs safe: every deferred action
/// has a sink that is specific to one tab (`SetBadge`), one window (`Notify`,
/// `ChangeConfig`), or one terminal (`WriteText`), and resolving it against the
/// *active* tab would silently aim it at the wrong terminal.
type TaggedAction = (WindowId, TabId, PendingScriptAction);

/// Where one script command goes during the Pass 1 sweep.
enum CommandDisposition {
    /// A line appended to the script's output pane.
    Output(String),
    /// Replace the script's markdown panel.
    SetPanel { title: String, content: String },
    /// Remove the script's markdown panel.
    ClearPanel,
    /// Needs `WindowState` access or a permission check; runs in Pass 2.
    Defer(PendingScriptAction),
}

/// Per-script-config-index aggregates for one sweep of
/// [`WindowManager::sync_script_running_state`], plus the actions deferred to
/// Pass 2.
///
/// All state is aggregated per script *config index*, because that is how
/// the settings window indexes it. The same script running in several tabs
/// therefore reports as running if any tab has it running, and its output
/// lines are merged rather than dropped.
#[derive(Default)]
struct ScriptSlotSweep {
    /// Whether any tab reports the script running, by config index.
    running_state: Vec<bool>,
    /// Error lines read from every tab's script instance, by config index.
    error_lines: Vec<Vec<String>>,
    /// Output lines produced this sweep, by config index.
    new_output: Vec<Vec<String>>,
    /// Panel contents, by config index; the authoritative tab wins.
    panel_state: Vec<Option<(String, String)>>,
    /// Whether any tab still holds a live slot for the config index.
    has_live_slot: Vec<bool>,
    /// Commands Pass 1 could not execute under its `self.windows` borrow.
    pending_actions: Vec<TaggedAction>,
}

impl ScriptSlotSweep {
    /// Windows hold their own config, so size the aggregates to the
    /// largest script list seen rather than assuming they all match.
    fn resize_to_script_count(&mut self, script_count: usize) {
        if self.running_state.len() >= script_count {
            return;
        }
        self.running_state.resize(script_count, false);
        self.error_lines.resize_with(script_count, Vec::new);
        self.new_output.resize_with(script_count, Vec::new);
        self.panel_state.resize_with(script_count, || None);
        self.has_live_slot.resize(script_count, false);
    }
}

/// Route a command read from the tab script at `config_index`. Plugin-only
/// commands (widgets, overlays) are refused with an output line.
fn dispose_script_command(
    cmd: par_term_scripting::protocol::ScriptCommand,
    config_index: usize,
) -> CommandDisposition {
    use par_term_scripting::protocol::ScriptCommand as Cmd;
    match cmd {
        Cmd::Log { level, message } => CommandDisposition::Output(format!("[{level}] {message}")),
        Cmd::SetPanel { title, content } => CommandDisposition::SetPanel { title, content },
        Cmd::ClearPanel {} => CommandDisposition::ClearPanel,
        Cmd::SetWidget { .. } => {
            CommandDisposition::Output("[error] SetWidget is a plugin command; ignored".into())
        }
        Cmd::SetOverlay { .. } | Cmd::ClearOverlay { .. } => {
            CommandDisposition::Output("[error] overlay commands are plugin-only; ignored".into())
        }
        Cmd::Notify { title, body } => {
            CommandDisposition::Defer(PendingScriptAction::Notify { title, body })
        }
        Cmd::SetBadge { text } => CommandDisposition::Defer(PendingScriptAction::SetBadge { text }),
        Cmd::SetVariable { name, value } => {
            CommandDisposition::Defer(PendingScriptAction::SetVariable { name, value })
        }
        Cmd::WriteText { text } => {
            CommandDisposition::Defer(PendingScriptAction::WriteText { text, config_index })
        }
        Cmd::RunCommand { command } => CommandDisposition::Defer(PendingScriptAction::RunCommand {
            command,
            config_index,
        }),
        Cmd::ChangeConfig { key, value } => {
            CommandDisposition::Defer(PendingScriptAction::ChangeConfig {
                key,
                value,
                config_index,
            })
        }
    }
}

impl WindowManager {
    /// Maximum number of output lines kept per script in the UI.
    const SCRIPT_OUTPUT_MAX_LINES: usize = 200;

    /// Pump plugin event subscriptions: reconcile each window's plugin
    /// forwarders onto its tab terminals, drain them, and deliver the events
    /// to the running plugin processes.
    ///
    /// Runs beside [`Self::sync_script_running_state`] on every event-loop
    /// wake. Like that sweep it is not gated on the settings window — event
    /// delivery is the plugin's input side, not a UI mirror. A window with
    /// no subscribed plugins exits on the pump's first check.
    pub fn sync_plugin_events(&mut self) {
        for ws in self.windows.values_mut() {
            ws.status_bar_ui.pump_plugin_events(&ws.tab_manager);
        }
        // Mirror the focused window's plugin panel contents into the settings
        // window: the plugins section's live panel viewer reads this map.
        // Panel state is host-side per window, and every window's host runs
        // the same enabled plugins, so the focused window's copy is
        // authoritative in the same way the focused tab is for script panels.
        let focused = self.get_focused_window_id();
        if let Some(sw) = &mut self.settings_window {
            let panels = focused
                .and_then(|id| self.windows.get(&id))
                .map(|ws| ws.status_bar_ui.plugin_host().panel_contents());
            match panels {
                Some(panels) if panels != &sw.settings_ui.plugin_panels => {
                    sw.settings_ui.plugin_panels.clone_from(panels);
                    sw.request_redraw();
                }
                None if !sw.settings_ui.plugin_panels.is_empty() => {
                    sw.settings_ui.plugin_panels.clear();
                    sw.request_redraw();
                }
                _ => {}
            }
        }
    }

    /// Sync script running state to the settings window.
    ///
    /// Drains events from forwarders, sends them to scripts, reads commands
    /// and errors back, and updates the settings UI state.
    ///
    /// Every tab of every window is serviced, not just the focused window's
    /// active tab. A script is attached to the tab it was started on and keeps
    /// receiving terminal events there whether or not the user is looking at it,
    /// so servicing only one tab left every other script's commands unread and
    /// its event forwarder filling up untouched.
    ///
    /// This runs once per event-loop wake, so the sweep leads with the two
    /// cheapest possible rejections: a window whose config declares no scripts,
    /// and a tab that has no script attached.
    pub fn sync_script_running_state(&mut self) {
        let focused = self.get_focused_window_id();
        let now = Instant::now();

        // Pass 1 — Service every tab that has a script attached.
        //
        // Safe commands (SetPanel, ClearPanel) are executed immediately.
        // Commands that need `WindowState` methods (Notify, SetBadge, etc.) or
        // require permission checks (WriteText, RunCommand, ChangeConfig) are
        // deferred into `pending_actions` and processed in Pass 2.
        //
        // All state is aggregated per script *config index*, because that is how
        // the settings window indexes it. The same script running in several tabs
        // therefore reports as running if any tab has it running, and its output
        // lines are merged rather than dropped.
        let mut sweep = ScriptSlotSweep::default();

        for (window_id, ws) in self.windows.iter_mut() {
            let config = ws.config.load_full();
            let scripts = &config.automation.scripts;
            let script_count = scripts.len();
            if script_count == 0 {
                continue;
            }

            // Windows hold their own config, so size the aggregates to the
            // largest script list seen rather than assuming they all match.
            sweep.resize_to_script_count(script_count);

            let window_id = *window_id;
            let is_focused_window = focused == Some(window_id);
            let active_tab_id = ws.tab_manager.active_tab_id();

            for tab in ws.tab_manager.tabs_mut() {
                // A tab that never started a script has an empty `script_ids`,
                // and one whose scripts were all stopped has all-`None` slots.
                // Pane registrations outlive their slot by at most a frame, so
                // a tab holding only stale pane entries still gets serviced.
                if tab.scripting.script_ids.iter().all(Option::is_none)
                    && tab.scripting.script_pane_observer_ids.is_empty()
                {
                    continue;
                }

                // In a mux tab the daemon's output flows through the pane
                // terminals, not `tab.terminal` — keep each live script's
                // forwarder attached to the mirror panes. A non-mux tab
                // passes an empty list: its pane 0 shares `tab.terminal`,
                // where the forwarder is already attached.
                let pane_terminals: Vec<(
                    crate::pane::PaneId,
                    std::sync::Arc<tokio::sync::RwLock<par_term_terminal::TerminalManager>>,
                )> = if tab.is_mux_tab() {
                    tab.pane_manager()
                        .map(|pm| {
                            pm.all_panes()
                                .into_iter()
                                .map(|p| (p.id, std::sync::Arc::clone(&p.terminal)))
                                .collect()
                        })
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                tab.scripting.reconcile_pane_observers(&pane_terminals);

                let tab_id = tab.id;
                // Only one panel can be shown per script, so the tab the user is
                // actually looking at is the one whose panel wins.
                let tab_is_authoritative = is_focused_window && active_tab_id == Some(tab_id);

                let slot_count = script_count.min(tab.scripting.script_ids.len());
                for i in 0..slot_count {
                    let Some(script_id) = tab.scripting.script_ids[i] else {
                        continue;
                    };
                    sweep.has_live_slot[i] = true;

                    let status = tab.scripting.script_manager.poll_status(script_id);
                    let is_running = matches!(status, ScriptStatus::Running);
                    sweep.running_state[i] |= is_running;

                    // Drain events from forwarder and send to script.
                    if is_running
                        && let Some(forwarder) = tab
                            .scripting
                            .script_forwarders
                            .get(i)
                            .and_then(|s| s.clone())
                    {
                        for event in forwarder.drain_events() {
                            tab.scripting
                                .script_manager
                                .send_event(script_id, &event)
                                .warn_on_err("script stdin event delivery");
                        }
                    }

                    // Read commands from script and process them.
                    let mut panel_val = tab.scripting.script_manager.get_panel(script_id).cloned();

                    // Bound to a local first: temporaries in a `for` head live for
                    // the whole loop, which would hold a borrow of `script_manager`
                    // across the `set_panel`/`clear_panel` calls in the body.
                    let commands = tab.scripting.script_manager.read_commands(script_id);
                    for cmd in commands {
                        match dispose_script_command(cmd, i) {
                            CommandDisposition::Output(line) => sweep.new_output[i].push(line),
                            CommandDisposition::SetPanel { title, content } => {
                                tab.scripting.script_manager.set_panel(
                                    script_id,
                                    title.clone(),
                                    content.clone(),
                                );
                                panel_val = Some((title, content));
                            }
                            CommandDisposition::ClearPanel => {
                                tab.scripting.script_manager.clear_panel(script_id);
                                panel_val = None;
                            }
                            CommandDisposition::Defer(action) => {
                                sweep.pending_actions.push((window_id, tab_id, action));
                            }
                        }
                    }

                    if tab_is_authoritative || sweep.panel_state[i].is_none() {
                        sweep.panel_state[i] = panel_val;
                    }

                    // Read errors from script.
                    let errors = tab.scripting.script_manager.read_errors(script_id);
                    if !errors.is_empty() {
                        sweep.error_lines[i].extend(errors);
                    }

                    // Supervise restart after a death, once this slot's final
                    // output has been drained. `handle_script_exit` may clear
                    // the slot (policy/cap) or re-spawn via `start_script_at`,
                    // flipping `script_ids[i]` — picked up next frame.
                    if let ScriptStatus::Exited { success } = status {
                        let terminal = tab.terminal.clone();
                        if let Ok(terminal) = terminal.try_read() {
                            tab.scripting.handle_script_exit(
                                &terminal,
                                i,
                                &scripts[i],
                                success,
                                now,
                            );
                        }
                    }
                }
            }
        }

        // A script index with no live slot in any tab keeps whatever error the
        // settings window is already showing: nothing will produce that text
        // again, and clearing it would erase the reason the script is not running.
        let mut error_state: Vec<String> = sweep
            .error_lines
            .iter()
            .map(|lines| lines.join("\n"))
            .collect();
        if let Some(sw) = &self.settings_window {
            for (i, err) in error_state.iter_mut().enumerate() {
                if !sweep.has_live_slot[i]
                    && err.is_empty()
                    && let Some(existing) = sw.settings_ui.script_errors.get(i)
                {
                    err.clone_from(existing);
                }
            }
        }

        // Pass 2 — Execute deferred actions that need `WindowState` access.
        //
        // The mutable borrow of `self.windows` from Pass 1 has been released,
        // so we can take a fresh mutable borrow here. Each action is resolved
        // against the window and tab that produced it, never against whichever
        // tab happens to be active now.
        for (window_id, tab_id, action) in sweep.pending_actions {
            let Some(ws) = self.windows.get_mut(&window_id) else {
                continue;
            };

            match action {
                PendingScriptAction::Notify { title, body } => {
                    deferred_actions::handle_notify(ws, title, body);
                }

                PendingScriptAction::SetBadge { text } => {
                    deferred_actions::handle_set_badge(ws, tab_id, text);
                }

                PendingScriptAction::SetVariable { name, value } => {
                    deferred_actions::handle_set_variable(ws, name, value);
                }

                PendingScriptAction::WriteText { text, config_index } => {
                    deferred_actions::handle_write_text(ws, window_id, tab_id, text, config_index);
                }

                PendingScriptAction::RunCommand {
                    command,
                    config_index,
                } => {
                    deferred_actions::handle_run_command(ws, tab_id, command, config_index);
                }

                PendingScriptAction::ChangeConfig {
                    key,
                    value,
                    config_index,
                } => {
                    deferred_actions::handle_change_config(ws, key, value, config_index);
                }
            }
        }

        // Pass 3 — Update settings window state
        if let Some(sw) = &mut self.settings_window {
            let running_changed = sw.settings_ui.script_running != sweep.running_state;
            let errors_changed = sw.settings_ui.script_errors != error_state;
            let has_new_output = sweep.new_output.iter().any(|lines| !lines.is_empty());
            let panels_changed = sw.settings_ui.script_panels != sweep.panel_state;

            if running_changed || errors_changed {
                crate::debug_info!(
                    "SCRIPT",
                    "sync: state change - running={:?} errors_changed={}",
                    sweep.running_state,
                    errors_changed
                );
            }

            let count = sweep.running_state.len();
            sw.settings_ui.script_output.resize_with(count, Vec::new);
            sw.settings_ui.script_output_expanded.resize(count, false);
            sw.settings_ui.script_panels.resize_with(count, || None);

            // Append new output lines, capping at max
            for (i, lines) in sweep.new_output.into_iter().enumerate() {
                if !lines.is_empty() {
                    let buf = &mut sw.settings_ui.script_output[i];
                    buf.extend(lines);
                    let overflow = buf.len().saturating_sub(Self::SCRIPT_OUTPUT_MAX_LINES);
                    if overflow > 0 {
                        buf.drain(..overflow);
                    }
                }
            }

            if running_changed || errors_changed || has_new_output || panels_changed {
                sw.settings_ui.script_running = sweep.running_state;
                sw.settings_ui.script_errors = error_state;
                sw.settings_ui.script_panels = sweep.panel_state;
                sw.request_redraw();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CommandDisposition, PendingScriptAction, dispose_script_command};
    use par_term_scripting::protocol::ScriptCommand;

    fn parse(json: &str) -> ScriptCommand {
        serde_json::from_str(json).expect("valid ScriptCommand JSON")
    }

    #[test]
    fn display_commands_stay_in_pass_one() {
        let log = ScriptCommand::Log {
            level: "warn".into(),
            message: "m".into(),
        };
        assert!(matches!(
            dispose_script_command(log, 0),
            CommandDisposition::Output(line) if line == "[warn] m"
        ));
        let panel = ScriptCommand::SetPanel {
            title: "t".into(),
            content: "c".into(),
        };
        assert!(matches!(
            dispose_script_command(panel, 0),
            CommandDisposition::SetPanel { title, content } if title == "t" && content == "c"
        ));
        assert!(matches!(
            dispose_script_command(ScriptCommand::ClearPanel {}, 0),
            CommandDisposition::ClearPanel
        ));
    }

    #[test]
    fn plugin_only_commands_are_refused_with_an_output_line() {
        assert!(matches!(
            dispose_script_command(ScriptCommand::SetWidget { text: "w".into() }, 0),
            CommandDisposition::Output(line)
                if line == "[error] SetWidget is a plugin command; ignored"
        ));
        for json in [
            r#"{"type":"SetOverlay","id":"o","position":"top-right","size":{"w":0.2,"h":0.1},"content":{"type":"text","text":"t"}}"#,
            r#"{"type":"ClearOverlay","id":"o"}"#,
        ] {
            assert!(matches!(
                dispose_script_command(parse(json), 0),
                CommandDisposition::Output(line)
                    if line == "[error] overlay commands are plugin-only; ignored"
            ));
        }
    }

    #[test]
    fn window_state_commands_are_deferred() {
        let notify = ScriptCommand::Notify {
            title: "t".into(),
            body: "b".into(),
        };
        assert!(matches!(
            dispose_script_command(notify, 0),
            CommandDisposition::Defer(PendingScriptAction::Notify { title, body })
                if title == "t" && body == "b"
        ));
        assert!(matches!(
            dispose_script_command(ScriptCommand::SetBadge { text: "x".into() }, 0),
            CommandDisposition::Defer(PendingScriptAction::SetBadge { text }) if text == "x"
        ));
        let var = ScriptCommand::SetVariable {
            name: "n".into(),
            value: "v".into(),
        };
        assert!(matches!(
            dispose_script_command(var, 0),
            CommandDisposition::Defer(PendingScriptAction::SetVariable { name, value })
                if name == "n" && value == "v"
        ));
    }

    /// Restricted commands carry the script's config index so Pass 2 can
    /// check that script's permissions.
    #[test]
    fn restricted_commands_are_deferred_with_their_config_index() {
        assert!(matches!(
            dispose_script_command(ScriptCommand::WriteText { text: "ls\n".into() }, 3),
            CommandDisposition::Defer(PendingScriptAction::WriteText { text, config_index: 3 })
                if text == "ls\n"
        ));
        let run = ScriptCommand::RunCommand {
            command: "echo hi".into(),
        };
        assert!(matches!(
            dispose_script_command(run, 4),
            CommandDisposition::Defer(PendingScriptAction::RunCommand { command, config_index: 4 })
                if command == "echo hi"
        ));
        let change = ScriptCommand::ChangeConfig {
            key: "font_size".into(),
            value: serde_json::json!(14),
        };
        assert!(matches!(
            dispose_script_command(change, 5),
            CommandDisposition::Defer(PendingScriptAction::ChangeConfig { key, value, config_index: 5 })
                if key == "font_size" && value == serde_json::json!(14)
        ));
    }
}
