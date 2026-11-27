//! Pass-2 handlers for the script commands that need `WindowState` access or
//! a permission check.
//!
//! Pass 1 of [`super::WindowManager::sync_script_running_state`] aggregates
//! state and defers these commands; each arm of the Pass-2 `match` is a free
//! function here, one per [`PendingScriptAction`] variant. Each handler is
//! resolved against the window and tab that produced the action, never
//! against whichever tab happens to be active now.

use super::WindowManager;
use super::config_change::tokenise_command;
use super::write_text;
use crate::app::window_state::AutomationTarget;
use crate::tab::TabId;
use std::process::Stdio;
use winit::window::WindowId;

/// A `Notify` command: deliver an OS notification.
pub(super) fn handle_notify(ws: &mut crate::app::window_state::WindowState, title: String, body: String) {
    // SEC-022: audit records must be visible by default and
    // free of secret-bearing payloads, so the record carries
    // the outcome and sizes only.
    log::warn!(
        "AUDIT Script Notify outcome=executed title_len={} body_len={}",
        title.len(),
        body.len()
    );
    ws.deliver_notification(&title, &body);
}

/// A `SetBadge` command: override the target tab's badge text.
pub(super) fn handle_set_badge(
    ws: &mut crate::app::window_state::WindowState,
    tab_id: TabId,
    text: String,
) {
    if let Some(tab) = ws.tab_manager.get_tab_mut(tab_id) {
        tab.profile.badge_override = Some(text.clone());
    }
    ws.request_redraw();
    crate::debug_info!("SCRIPT", "SetBadge text={:?}", text);
}

/// A `SetVariable` command: store a custom badge variable.
pub(super) fn handle_set_variable(
    ws: &mut crate::app::window_state::WindowState,
    name: String,
    value: String,
) {
    {
        let mut vars = ws.badge_state.variables_mut();
        vars.custom.insert(name.clone(), value.clone());
    }
    ws.badge_state.mark_dirty();
    ws.request_redraw();
    crate::debug_info!("SCRIPT", "SetVariable {}={:?}", name, value);
}

/// A `WriteText` command: route the payload to a terminal behind the
/// confirmation dialog.
///
/// SEC-013: sanitising the payload does not make it safe —
/// what runs a command is printable text plus a newline, and
/// both survive `strip_vt_sequences` by design. So the write
/// goes to the confirmation dialog unless the script opted
/// out via `prompt_before_write_text: false` or the user
/// chose "Always Allow" for this exact text in this tab.
///
/// NOTE: the direct write uses `try_read()` for the terminal
/// lock.  If the lock is held (e.g. by the PTY reader), the
/// write is silently skipped this frame.  The script receives
/// no failure signal — it may retry on the next event cycle.
pub(super) fn handle_write_text(
    ws: &mut crate::app::window_state::WindowState,
    window_id: WindowId,
    tab_id: TabId,
    text: String,
    config_index: usize,
) {
    // Copy the settings out to release the config borrow.
    let (allow, rate_limit, prompt_before_write, script_name) = {
        let config = ws.config.load();
        match config.automation.scripts.get(config_index) {
            Some(script) => (
                script.allow_write_text,
                script.write_text_rate_limit,
                script.prompt_before_write_text,
                script.name.clone(),
            ),
            None => (false, 0, true, String::new()),
        }
    };

    if !allow {
        // SEC-022: denial records are part of the audit trail
        // (visible by default, payload-free) — never the payload.
        log::warn!(
            "AUDIT Script[{}] WriteText outcome=denied reason=allow_write_text=false",
            config_index
        );
        return;
    }

    // Strip VT/ANSI sequences before PTY injection
    let clean = par_term_scripting::protocol::strip_vt_sequences(&text);
    if clean.is_empty() {
        return;
    }

    // Rate limit before either sink, so a flood cannot spend
    // the user's attention any faster than it could spend
    // the PTY.
    if let Some(tab) = ws.tab_manager.get_tab_mut(tab_id) {
        let script_id = tab.scripting.script_ids.get(config_index).and_then(|o| *o);
        if let Some(sid) = script_id
            && !tab
                .scripting
                .script_manager
                .check_write_text_rate(sid, rate_limit)
        {
            log::warn!("Script[{}] WriteText RATE-LIMITED", config_index);
            return;
        }
    }

    // The confirmation carries the tab it belongs to, so the
    // dialog can name that tab and the approved write can reach
    // it. The id is scoped to the target for the same reason:
    // two tabs running one script are two separate decisions.
    let target = AutomationTarget { window_id, tab_id };
    let action_id =
        write_text::tab_scoped_write_text_action_id(&script_name, &clean, target);
    let session_approved = ws
        .trigger_state
        .always_allow_trigger_ids
        .contains(&action_id);

    if par_term_scripting::confirm::write_text_needs_confirmation(
        prompt_before_write,
        session_approved,
    ) {
        WindowManager::queue_script_write_text(
            ws,
            config_index,
            &script_name,
            action_id,
            target,
            clean,
        );
        return;
    }

    if let Some(tab) = ws.tab_manager.get_tab(tab_id) {
        // A mux tab's `tab.terminal` is a hidden login shell —
        // route the daemon pane first.
        if !ws.route_mux_tab_write(tab, clean.as_bytes()) {
            // try_lock: acceptable — script WriteText in sync event
            // loop. On miss the write is skipped this frame; the
            // script can retry.
            if let Ok(term) = tab.terminal.try_read()
                && let Err(e) = term.write_str(&clean)
            {
                log::error!(
                    "Script[{}] WriteText write failed: {}",
                    config_index,
                    e
                );
            }
        }
        // SEC-022: executed-write audit record — outcome and
        // size only, never the payload.
        log::warn!(
            "AUDIT Script[{}] WriteText outcome=executed bytes={}",
            config_index,
            clean.len()
        );
    }
}

/// A `RunCommand` command: spawn a denylist-checked, rate-limited process.
///
/// NOTE: Spawned processes run fire-and-forget with
/// stdout/stderr discarded (`Stdio::null()`).  Scripts that
/// need command output should read it from the PTY stream
/// or use a side-channel (e.g. writing to a temp file).
pub(super) fn handle_run_command(
    ws: &mut crate::app::window_state::WindowState,
    tab_id: TabId,
    command: String,
    config_index: usize,
) {
    let allow = ws
        .config
        .load()
        .automation
        .scripts
        .get(config_index)
        .map(|s| s.allow_run_command)
        .unwrap_or(false);
    let rate_limit = ws
        .config
        .load()
        .automation
        .scripts
        .get(config_index)
        .map(|s| s.run_command_rate_limit)
        .unwrap_or(0);

    if !allow {
        log::warn!(
            "AUDIT Script[{}] RunCommand outcome=denied reason=allow_run_command=false",
            config_index
        );
        return;
    }

    // Tokenise without invoking a shell
    let Some((program, args)) = tokenise_command(&command) else {
        log::warn!(
            "AUDIT Script[{}] RunCommand outcome=denied reason=empty command",
            config_index
        );
        return;
    };

    // Command denylist check
    if let Some(pattern) = par_term_config::check_command_denylist(&program, &args)
    {
        // SEC-022: name the program and the matched pattern,
        // never the argument values (a denied command can
        // still carry secrets in its arguments).
        log::error!(
            "AUDIT Script[{}] RunCommand outcome=denied reason=denylist \
                     program={:?} arg_count={} pattern={:?}",
            config_index,
            program,
            args.len(),
            pattern
        );
        return;
    }

    // Rate limit check
    if let Some(tab) = ws.tab_manager.get_tab_mut(tab_id) {
        let script_id = tab.scripting.script_ids.get(config_index).and_then(|o| *o);
        if let Some(sid) = script_id
            && !tab
                .scripting
                .script_manager
                .check_run_command_rate(sid, rate_limit)
        {
            log::warn!(
                "AUDIT Script[{}] RunCommand outcome=rate-limited program={:?} arg_count={}",
                config_index,
                program,
                args.len()
            );
            return;
        }
    }

    // SEC-022: executed-command audit record — outcome,
    // program and argument count. Argument values are
    // redacted: commands routinely carry credentials.
    log::warn!(
        "AUDIT Script[{}] RunCommand outcome=executed program={:?} arg_count={}",
        config_index,
        program,
        args.len()
    );

    match std::process::Command::new(&program)
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => {
            log::debug!(
                "Script[{}] RunCommand spawned PID={}",
                config_index,
                child.id()
            );
        }
        Err(e) => {
            log::error!(
                "Script[{}] RunCommand failed to spawn '{}': {}",
                config_index,
                command,
                e
            );
        }
    }
}

/// A `ChangeConfig` command: apply an allowlisted config-key change.
pub(super) fn handle_change_config(
    ws: &mut crate::app::window_state::WindowState,
    key: String,
    value: serde_json::Value,
    config_index: usize,
) {
    let allow = ws
        .config
        .load()
        .automation
        .scripts
        .get(config_index)
        .map(|s| s.allow_change_config)
        .unwrap_or(false);

    if !allow {
        log::warn!(
            "Script[{}] ChangeConfig DENIED: \
                     allow_change_config=false",
            config_index
        );
        return;
    }

    WindowManager::apply_script_config_change(ws, &key, &value, config_index);
}


