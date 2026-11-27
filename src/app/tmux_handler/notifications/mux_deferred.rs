//! Deferred session probes and the displayed-session follow chain
//! (QA-015): the attached-session-gone re-verification the
//! `%sessions-changed` drain arm queues, and the workspace-switch follow.
//! The send worker waits out each daemon reply — the event loop never
//! does; completions run from the drain's job-result applier, even on a
//! quiet connection.

use std::path::Path;

use crate::app::tmux_handler::tmux_state::PendingForeignMuxReply;
use crate::app::window_state::WindowState;

use crate::session_picker_mux::MuxPickerAction;

/// Queue the attached-session-gone re-verification on the send worker
/// (QA-015). A failed or refused query simply does not prove the
/// session gone — daemon death is the disconnect path's job.
pub(super) fn queue_mux_session_gone_probe(ws: &mut WindowState) {
    let Some(session_id) = ws.tmux_state.mux_session_id else {
        return;
    };
    if ws.tmux_state.mux_snapshot_supported.is_none() {
        // Capability probe (ENH-043) first: asked once per transport,
        // lazily, off the event loop now. A second `%sessions-changed`
        // while this is in flight queues a harmless duplicate — the
        // read is idempotent and re-arms the same cache.
        ws.queue_deferred_mux_command("list-commands", move |ws, result| match result {
            Ok(lines) => {
                let supported = par_term_mux::MuxSessionClient::snapshot_supported(lines);
                ws.tmux_state.mux_snapshot_supported = Some(supported);
                queue_session_gone_status_query(ws, session_id);
            }
            // The inline version treated a failed capability read as
            // `false` and went to the per-fact query; so does this.
            Err(_) => {
                ws.tmux_state.mux_snapshot_supported = Some(false);
                queue_session_gone_status_query(ws, session_id);
            }
        });
        return;
    }
    queue_session_gone_status_query(ws, session_id);
}

/// The deferred gone-session probe's verdict: end the view and mark
/// the drain to stop processing the rest of its batch — the early
/// return the inline verdict path performed mid-drain.
fn end_mux_view_for_deferred_gone_session(ws: &mut WindowState) {
    ws.end_mux_view_for_gone_session();
    ws.tmux_state.mux_deferred_view_end = true;
}

/// Queue the status query that answers whether `session` still exists:
/// the one-round-trip `client-snapshot` when the capability is present
/// and a mapped window can target it, else the per-fact
/// `list-sessions` — the same stages the inline version ran, one frame
/// apart. Called from the probe completions on the event loop.
fn queue_session_gone_status_query(ws: &mut WindowState, session: u64) {
    let window = a_mapped_mux_window(ws);
    if ws.tmux_state.mux_snapshot_supported == Some(true)
        && let Some(window) = window
    {
        let command = format!("client-snapshot -t @{window}");
        ws.queue_deferred_mux_command(command, move |ws, result| match result {
            Ok(lines) => match par_term_mux::ClientSnapshot::parse(lines) {
                Ok(snap) => {
                    // The verdict answers the session the probe was
                    // queued for. A re-attach (reconnect) in between
                    // serves a DIFFERENT session — stale, ignored. A
                    // CLEARED identity means the kill's `%window-close`
                    // already closed the last tab and the tab-close
                    // fast path ran the session-ended teardown without
                    // dropping the transport: finish that teardown —
                    // it is the same end the inline verdict performed
                    // before the tab could close.
                    let ours = ws.tmux_state.mux_session_id.is_none_or(|id| id == session);
                    if ours && !snap.sessions.iter().any(|s| s.id == session) {
                        end_mux_view_for_deferred_gone_session(ws);
                    }
                }
                // A reply the snapshot parser rejects (the target
                // window died with the session — an error body, no
                // `snapshot 1` header) falls through to the per-fact
                // query, as the inline version did.
                Err(_) => queue_session_gone_list_query(ws, session),
            },
            // A transport-level failure proves nothing: fall back to
            // the per-fact query, as the inline version did.
            Err(_) => queue_session_gone_list_query(ws, session),
        });
        return;
    }
    queue_session_gone_list_query(ws, session);
}

/// Queue the per-fact `list-sessions` verdict query.
fn queue_session_gone_list_query(ws: &mut WindowState, session: u64) {
    // A failed query proves nothing — daemon death is the disconnect
    // path's job, not this one.
    ws.queue_deferred_mux_command("list-sessions", move |ws, result| {
        // Same identity rule as the snapshot verdict: a re-attach
        // serves a different session (stale), while a cleared identity
        // is the tab-close fast path's half-teardown — finish it.
        if let Ok(lines) = result
            && ws.tmux_state.mux_session_id.is_none_or(|id| id == session)
            && session_list_proves_gone(ws, session, lines)
        {
            end_mux_view_for_deferred_gone_session(ws);
        }
    });
}

/// Whether a `list-sessions` reply proves `session` no longer exists:
/// `+W: wname: $N: name` rows (the daemon's fixed wire contract,
/// parsed by the same parser `MuxSessionClient::list_sessions` uses).
/// Any non-empty line that is not that shape is a daemon reply gone
/// wrong — treat the whole query as unproven rather than guessing.
fn session_list_proves_gone(_ws: &WindowState, session: u64, lines: &[String]) -> bool {
    let mut ids = Vec::with_capacity(lines.len());
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        match par_term_mux::parse_session_row(line) {
            Ok(session) => ids.push(session.id),
            Err(_) => {
                crate::debug_log!("MUX", "sessions-changed re-query got a bad line: {line:?}");
                return false;
            }
        }
    }
    !ids.contains(&session)
}

/// A daemon window this window's tabs map, for a window-targeted
/// query. Local tabs map nothing, so the first mapped tab wins.
fn a_mapped_mux_window(ws: &WindowState) -> Option<u64> {
    ws.tab_manager
        .tabs()
        .iter()
        .find_map(|tab| ws.tmux_state.tmux_sync.get_window(tab.id))
}

/// After a daemon-side workspace switch, land this window on the
/// session the daemon now displays (bare `switch-client` answers its
/// id): resolve the id against a live listing of this window's daemon
/// and run the ordinary attach flow. QA-015: the probe runs on the
/// send worker, the resolver on its own thread, and the drain collects
/// the row — the event loop never waits on a daemon for either. A
/// listing that misses the id keeps the toast's switch and skips the
/// follow rather than attaching blind.
pub(super) fn follow_displayed_mux_session(ws: &mut WindowState) {
    ws.queue_deferred_mux_command("switch-client", |ws, result| {
        let displayed = result
            .as_ref()
            .ok()
            .and_then(|lines| lines.iter().find(|l| !l.trim().is_empty()))
            .and_then(|l| {
                l.trim()
                    .strip_prefix('$')
                    .and_then(|r| r.parse::<u64>().ok())
            });
        if let Some(displayed) = displayed {
            begin_mux_follow_resolve(ws, displayed);
        }
    });
}

/// Spawn the displayed-session resolver: a fresh `connect` +
/// `list_sessions` against this window's daemon — a fresh connection
/// can wait out a slow daemon, so it never runs on the event loop
/// (QA-015). The row comes back through the pending receiver the
/// drain collects. Called from the follow probe's completion.
fn begin_mux_follow_resolve(ws: &mut WindowState, displayed: u64) {
    let daemon = ws.tmux_state.mux_daemon.clone().unwrap_or_default();
    let socket = ws.tmux_state.mux_attach_socket.clone().or_else(|| {
        ws.mux_socket_dir()
            .map(|dir| dir.join(format!("par-mux-{daemon}.sock")))
    });
    let Some(socket) = socket else {
        return;
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("mux-follow-resolve".into())
        .spawn(move || {
            let row = par_term_mux::MuxSessionClient::connect(&socket)
                .and_then(|mut c| c.list_sessions())
                .ok()
                .and_then(|sessions| {
                    sessions.into_iter().find(|s| s.id == displayed).map(|s| {
                        crate::session_picker_mux::MuxSessionRow {
                            socket: socket.clone(),
                            daemon: daemon.clone(),
                            id: s.id,
                            name: s.name,
                            workspace_name: s.workspace_name,
                        }
                    })
                });
            let _ = tx.send(row);
        })
        .is_ok();
    if spawned {
        ws.tmux_state.pending_mux_follow_row = Some(rx);
    }
}

/// Queue a picker verb against a FOREIGN daemon at `socket` (QA-015): a
/// daemon this window is not attached to never rides the attached
/// connection's queue, and its fresh `connect` can wait out a slow
/// daemon, so the connect+send runs on its own thread. The drain applies
/// `complete` when the mapped reply lands.
pub(super) fn queue_foreign_daemon_command(
    ws: &mut WindowState,
    socket: &Path,
    command: String,
    complete: impl FnOnce(&mut WindowState, &Result<Vec<String>, String>) + Send + 'static,
) {
    let socket = socket.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("mux-foreign-daemon-query".into())
        .spawn(move || {
            let reply = par_term_mux::MuxSessionClient::connect(&socket)
                .and_then(|mut client| client.send(&command));
            let _ = tx.send(super::mux_sessions::map_daemon_reply(&reply));
        });
    match spawned {
        Ok(_) => ws
            .tmux_state
            .pending_foreign_mux_replies
            .push(PendingForeignMuxReply {
                reply: rx,
                complete: Box::new(complete),
            }),
        // Thread-spawn refused: run the completion with the failure rather
        // than drop the user-visible verb silently (UX.md M6).
        Err(_) => complete(
            ws,
            &Err("could not start the foreign-daemon query thread".into()),
        ),
    }
}

/// Drain: apply every landed foreign-daemon picker-verb reply (QA-015).
/// `true` when any completion ran (the drain must keep processing).
pub(super) fn collect_foreign_mux_replies(ws: &mut WindowState) -> bool {
    if ws.tmux_state.pending_foreign_mux_replies.is_empty() {
        return false;
    }
    let pending = std::mem::take(&mut ws.tmux_state.pending_foreign_mux_replies);
    let mut kept = Vec::with_capacity(pending.len());
    let mut applied = false;
    for item in pending {
        match item.reply.try_recv() {
            Ok(mapped) => {
                applied = true;
                (item.complete)(ws, &mapped);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => kept.push(item),
            // The query thread died before answering: surface the failure —
            // the completion runs even though no reply exists.
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                applied = true;
                (item.complete)(ws, &Err("the foreign-daemon query thread died".into()));
            }
        }
    }
    ws.tmux_state.pending_foreign_mux_replies = kept;
    applied
}

/// Drain: consume the displayed-session resolver's row (QA-015).
/// `true` when an attach began.
pub(super) fn collect_mux_session_follow(ws: &mut WindowState) -> bool {
    let Some(rx) = ws.tmux_state.pending_mux_follow_row.as_ref() else {
        return false;
    };
    match rx.try_recv() {
        Ok(Some(row)) => {
            ws.tmux_state.pending_mux_follow_row = None;
            ws.handle_mux_session_request(MuxPickerAction::Attach(row));
            true
        }
        // The listing missed the id: keep the toast's switch and skip
        // the follow rather than attach blind — the old inline shape.
        Ok(None) => {
            ws.tmux_state.pending_mux_follow_row = None;
            false
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => false,
        // The resolver thread died: drop the slot.
        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
            ws.tmux_state.pending_mux_follow_row = None;
            false
        }
    }
}
