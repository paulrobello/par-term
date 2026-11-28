//! UX.md P4 criterion 1: without editing any profile, a user can attach,
//! create, switch, and detach a par-mux session from the picker and the
//! palette.
//!
//! Every test scans and attaches in a private socket directory
//! (`mux_socket_dir_override`) holding in-process daemons, so the user's
//! live daemons are never listed, attached, or ended. The daemons are bound
//! at `par-mux-<name>.sock` paths the way `par-mux <name>` binds them.

use super::mux::tests::{manners_state, register_daemon_shutdown};
use super::mux_test_seams::{DAEMON_DEADLINE, pane_env_read, wait_until};
use crate::app::window_state::WindowState;
use crate::session_picker_mux::{MuxPickerAction, MuxSessionRow};
use par_term_emu_core_rust::mux::{MuxClient, MuxServer};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A private socket directory for one test. Short: macOS caps a socket
/// path at 104 bytes.
fn socket_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!("/tmp/ptm-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("socket dir");
    dir
}

/// Serve an EMPTY in-process daemon where a create for `name` will look
/// (`<dir>/par-mux-<name>.sock`), so the create's connect-or-spawn finds it
/// and never starts the external `par-mux` binary — a spawned daemon would
/// outlive the test with nothing to reach it. The create path is still
/// proven: the session appears on this daemon and the window attaches.
fn standby_daemon(dir: &Path, name: &str) -> PathBuf {
    daemon(dir, name, &[])
}

/// Serve a daemon at `<dir>/par-mux-<name>.sock` holding `sessions`. The
/// daemon is registered for shutdown when the spawning test thread exits.
fn daemon(dir: &Path, name: &str, sessions: &[&str]) -> PathBuf {
    let path = dir.join(format!("par-mux-{name}.sock"));
    let server = MuxServer::bind(&path).expect("daemon binds");
    register_daemon_shutdown(server.shutdown_handle());
    std::thread::spawn(move || server.run());
    let mut client = MuxClient::connect(&path).expect("seed client");
    for session in sessions {
        client
            .send(&format!("new-session -s {session}"))
            .expect("new-session");
    }
    path
}

fn window_in(dir: &Path) -> WindowState {
    let mut ws = manners_state();
    ws.tmux_state.mux_socket_dir_override = Some(dir.to_path_buf());
    ws
}

/// Pump until `done` holds (attach completion, directory scan, layout).
fn pump(ws: &mut WindowState, what: &str, done: impl Fn(&WindowState) -> bool) {
    wait_until(what, || {
        done(ws) || {
            ws.check_tmux_notifications();
            done(ws)
        }
    });
}

/// Re-issue `op` whenever it settles without `done` holding: no off-loop
/// job of this window is in flight (`mux_jobs_in_flight`), so the attempt
/// is over — its job landed and applied, or its queue was refused and the
/// completion already ran inline with the failure — and the observable it
/// should have produced is absent. Waiting longer cannot recover a lost
/// or refused one-shot send; re-issuing can (the picker verbs are
/// idempotent daemon-side, so a duplicate is harmless). On a fast machine
/// the first attempt lands and the loop never re-issues. `done` may
/// rescan app state (`scan`), so both closures take `&mut WindowState`.
///
/// Why not fixed retry walls: every picker verb rides the daemon's send
/// worker, and under full-suite concurrency whole attempts are lost
/// routinely — before this helper, the workspaces e2e test measured three
/// exhausted 30 s walls in one run (94 s for the test alone), idling out
/// walls behind a send that had already settled. A lost attempt is over
/// the moment it settles; re-issuing then keeps trying instead of
/// waiting out a wall. [`DAEMON_DEADLINE`] bounds a hung pipeline, not a
/// slow one: a genuinely broken verb settles instantly forever, is
/// re-issued every REISSUE_SPACING, and still fails at the deadline.
fn settled_op_lands(
    ws: &mut WindowState,
    what: &str,
    mut op: impl FnMut(&mut WindowState),
    mut done: impl FnMut(&mut WindowState) -> bool,
) {
    const REISSUE_SPACING: Duration = Duration::from_millis(250);
    let deadline = Instant::now() + DAEMON_DEADLINE;
    let mut next_issue = Instant::now();
    loop {
        if done(ws) {
            return;
        }
        ws.check_tmux_notifications();
        if done(ws) {
            return;
        }
        if !ws.tmux_state.mux_jobs_in_flight() && Instant::now() >= next_issue {
            op(ws);
            next_issue = Instant::now() + REISSUE_SPACING;
        }
        if Instant::now() >= deadline {
            panic!(
                "{what}: not observed within {DAEMON_DEADLINE:?}; \
                 last chip error: {:?}",
                ws.tmux_state.mux_last_error
            );
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// A complete directory scan. The scan gives each daemon a fixed reply
/// window (`DAEMON_QUERY_DEADLINE`) and reports a slow one as "did not
/// answer"; under load an in-process daemon can miss it, so the test
/// rescans until every daemon answered. A daemon that never answers still
/// fails at the wait's deadline.
fn scan(ws: &mut WindowState) -> Vec<MuxSessionRow> {
    wait_until("a directory scan every daemon answered", || {
        ws.tmux_state.mux_directory = None;
        ws.refresh_mux_directory();
        pump(ws, "directory scan", |ws| {
            ws.tmux_state.mux_directory.is_some()
        });
        ws.tmux_state
            .mux_directory
            .as_ref()
            .is_some_and(|d| d.errors.is_empty())
    });
    ws.tmux_state
        .mux_directory
        .as_ref()
        .map(|d| d.sessions.clone())
        .unwrap_or_default()
}

fn attached(ws: &WindowState) -> Option<(String, String)> {
    ws.tmux_state.transport.as_ref()?;
    Some((
        ws.tmux_state.mux_daemon.clone().unwrap_or_default(),
        ws.tmux_state.tmux_session_name.clone().unwrap_or_default(),
    ))
}

/// The daemon's session names, sorted (its `list-sessions` order is not
/// part of the contract).
fn daemon_sessions(socket: &Path) -> Vec<String> {
    let mut client = par_term_mux::MuxSessionClient::connect(socket).expect("probe");
    let mut names: Vec<String> = client
        .list_sessions()
        .expect("list-sessions")
        .into_iter()
        .map(|s| s.name)
        .collect();
    names.sort();
    names
}

/// The daemon's workspace rows (`list-workspaces`), name-sorted.
fn daemon_workspaces(socket: &Path) -> Vec<par_term_mux::WorkspaceSummary> {
    let mut client = par_term_mux::MuxSessionClient::connect(socket).expect("probe");
    let mut workspaces = client.list_workspaces().expect("list-workspaces");
    workspaces.sort_by(|a, b| a.name.cmp(&b.name));
    workspaces
}

/// The workspace wire card's end-to-end criterion: create, switch (the
/// view following to the resumed session), rename, and kill a workspace
/// from par-term against a live daemon.
#[test]
fn workspaces_create_switch_rename_kill_end_to_end() {
    let dir = socket_dir("workspaces");
    daemon(&dir, "work", &["work"]);
    let socket = dir.join("par-mux-work.sock");
    let mut ws = window_in(&dir);
    let rows = scan(&mut ws);

    ws.handle_mux_session_request(MuxPickerAction::Attach(
        rows.iter().find(|r| r.name == "work").unwrap().clone(),
    ));
    pump(&mut ws, "attach to work", |ws| attached(ws).is_some());

    // CREATE: the daemon spawns the workspace's first session named after
    // the workspace, and makes the workspace its active one. The picker
    // verbs are one-shot deferred sends whose completions land through the
    // loop's upkeep; a lost or refused attempt settles without creating,
    // and the loop re-issues at the settle instead of idling out a fixed
    // window (the switch steps below retry for the same reason).
    settled_op_lands(
        &mut ws,
        "the created workspace is listed",
        |ws| {
            ws.handle_mux_session_request(MuxPickerAction::NewWorkspace {
                socket: socket.clone(),
                daemon: "work".to_string(),
                name: "dev".to_string(),
            });
        },
        |ws| scan(ws).iter().any(|r| r.name == "dev"),
    );
    let workspaces = daemon_workspaces(&socket);
    let dev = workspaces
        .iter()
        .find(|w| w.name == "dev")
        .expect("the created workspace is listed");
    assert!(
        dev.active,
        "the new workspace becomes the daemon's active one"
    );

    // SWITCH (this window's daemon): the daemon resumes the workspace's
    // active session as the displayed one, and the view follows.
    let dev_row = ws
        .tmux_state
        .mux_directory
        .as_ref()
        .and_then(|d| d.workspaces.iter().find(|w| w.name == "dev"))
        .cloned()
        .expect("the directory lists the dev workspace");
    ws.handle_mux_session_request(MuxPickerAction::SwitchWorkspace(dev_row.clone()));
    // The follow is a one-shot that deliberately skips rather than
    // attaching blind when a listing misses the id; a slow runner can lose
    // it. The switch is idempotent, so re-issue it whenever it settles
    // without the view landing — on a fast machine the first attempt
    // lands and the loop never retries.
    let expected = ("work".to_string(), "dev".to_string());
    settled_op_lands(
        &mut ws,
        "follow lands on the resumed session",
        |ws| ws.handle_mux_session_request(MuxPickerAction::SwitchWorkspace(dev_row.clone())),
        |ws| attached(ws) == Some(expected.clone()),
    );

    // RENAME daemon-side, then switch back to the workspace holding the
    // original session, both settle-driven like the create.
    settled_op_lands(
        &mut ws,
        "the workspace reads its new name",
        |ws| {
            ws.handle_mux_session_request(MuxPickerAction::RenameWorkspace(
                dev_row.clone(),
                "lab".to_string(),
            ));
        },
        |_ws| daemon_workspaces(&socket).iter().any(|w| w.name == "lab"),
    );
    let main_row = ws
        .tmux_state
        .mux_directory
        .as_ref()
        .and_then(|d| d.workspaces.iter().find(|w| w.name == "main"))
        .cloned()
        .expect("the directory lists the main workspace");
    let expected = ("work".to_string(), "work".to_string());
    settled_op_lands(
        &mut ws,
        "follow lands back on the original session",
        |ws| ws.handle_mux_session_request(MuxPickerAction::SwitchWorkspace(main_row.clone())),
        |ws| attached(ws) == Some(expected.clone()),
    );

    // KILL: the workspace's sessions end with it. Settle-driven like the
    // create: a lost or refused kill settles without ending the workspace,
    // and the loop re-issues at the settle.
    settled_op_lands(
        &mut ws,
        "the workspace and its session are gone",
        |ws| {
            ws.handle_mux_session_request(MuxPickerAction::KillWorkspace(dev_row.clone()));
        },
        |_ws| {
            !daemon_workspaces(&socket).iter().any(|w| w.name == "lab")
                && daemon_sessions(&socket) == vec!["work".to_string()]
        },
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The picker lists every session of every daemon, including a second
/// session held by a daemon named otherwise — and attaching that one goes
/// through its own daemon, never a new empty namesake.
#[test]
fn the_picker_lists_every_session_and_attaches_through_its_daemon() {
    let dir = socket_dir("list");
    daemon(&dir, "work", &["work"]);
    let shared = daemon(&dir, "default", &["alpha", "beta"]);
    let mut ws = window_in(&dir);

    let rows = scan(&mut ws);
    let names: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| (r.daemon.as_str(), r.name.as_str()))
        .collect();
    assert_eq!(
        names,
        vec![("default", "alpha"), ("default", "beta"), ("work", "work")],
        "one row per session, grouped by daemon"
    );

    let beta = rows.iter().find(|r| r.name == "beta").unwrap().clone();
    assert!(!beta.survives_restore(), "beta's daemon is named otherwise");
    ws.handle_mux_session_request(MuxPickerAction::Attach(beta));
    pump(&mut ws, "attach to beta", |ws| attached(ws).is_some());
    assert_eq!(
        attached(&ws),
        Some(("default".to_string(), "beta".to_string()))
    );
    assert!(
        !dir.join("par-mux-beta.sock").exists(),
        "no namesake daemon was spawned for beta"
    );
    assert_eq!(
        daemon_sessions(&shared),
        vec!["alpha", "beta"],
        "attaching created nothing on the shared daemon"
    );
    assert_eq!(
        ws.tmux_state.persisted_session_names(),
        (None, None),
        "a session restore could not find again is not persisted"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Create from the picker: a new daemon named after the session, the
/// window attached to it, and the directory lists it afterwards.
#[test]
fn the_picker_creates_a_session_and_attaches_to_it() {
    let dir = socket_dir("create");
    let mut ws = window_in(&dir);
    assert!(scan(&mut ws).is_empty());

    standby_daemon(&dir, "fresh");
    ws.handle_mux_session_request(MuxPickerAction::Create("fresh".to_string()));
    pump(&mut ws, "attach to the new session", |ws| {
        attached(ws).is_some()
    });
    assert_eq!(
        attached(&ws),
        Some(("fresh".to_string(), "fresh".to_string()))
    );
    assert_eq!(
        daemon_sessions(&dir.join("par-mux-fresh.sock")),
        vec!["fresh"]
    );
    pump(&mut ws, "the new session's tab", |ws| {
        ws.tab_manager.tab_count() > 0
    });

    let rows = scan(&mut ws);
    assert!(
        rows.iter()
            .any(|r| r.name == "fresh" && r.survives_restore())
    );

    // Invalid names are refused before any connect or spawn.
    ws.handle_mux_session_request(MuxPickerAction::Create("bad/name".to_string()));
    assert!(ws.tmux_state.mux_attach_pending.is_none());
    assert!(!dir.join("par-mux-bad").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Switch (attach while attached) moves the window to the other session,
/// keeps the first session running, and never leaves the window without
/// a tab; detach then leaves the window local with both sessions alive.
#[test]
fn switching_and_detaching_keep_every_session_running() {
    let dir = socket_dir("switch");
    let one = daemon(&dir, "one", &["one"]);
    let two = daemon(&dir, "two", &["two"]);
    let mut ws = window_in(&dir);
    let rows = scan(&mut ws);
    let row = |name: &str| rows.iter().find(|r| r.name == name).unwrap().clone();

    ws.handle_mux_session_request(MuxPickerAction::Attach(row("one")));
    pump(&mut ws, "attach one", |ws| attached(ws).is_some());
    pump(&mut ws, "one's tab", |ws| ws.tab_manager.tab_count() > 0);
    let one_tabs = ws.tab_manager.tab_count();
    assert!(one_tabs > 0);

    ws.handle_mux_session_request(MuxPickerAction::Attach(row("two")));
    assert!(
        ws.tab_manager.tab_count() > 0,
        "mid-switch the window keeps a (placeholder) tab"
    );
    pump(&mut ws, "switch to two", |ws| {
        attached(ws).is_some_and(|(_, s)| s == "two")
    });
    pump(&mut ws, "two's tab replaces the placeholder", |ws| {
        ws.tmux_state.mux_restore_placeholder_tab.is_none() && ws.tab_manager.tab_count() > 0
    });
    assert_eq!(daemon_sessions(&one), vec!["one"], "one kept running");

    ws.handle_mux_session_request(MuxPickerAction::Detach);
    assert!(attached(&ws).is_none(), "detached");
    assert_eq!(daemon_sessions(&two), vec!["two"], "two kept running");
    assert_eq!(daemon_sessions(&one), vec!["one"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The palette offers every listed session except the attached one, plus
/// New par-mux Session and Detach as catalog rows; its attach and create
/// rows run through `execute_keybinding_action`, the palette's dispatch.
#[test]
fn the_palette_attaches_creates_and_detaches() {
    let dir = socket_dir("palette");
    daemon(&dir, "p1", &["p1"]);
    let mut ws = window_in(&dir);
    scan(&mut ws);

    let rows = WindowState::mux_session_palette_rows(&ws.tmux_state);
    let ids: Vec<&str> = rows.iter().map(|r| r.action_id.as_str()).collect();
    assert_eq!(ids, vec!["attach_mux_session:p1/p1"]);
    let catalog: Vec<String> = crate::command_palette::catalog::build_catalog()
        .into_iter()
        .map(|e| e.action_id)
        .collect();
    for id in ["new_mux_session", "detach", "toggle_session_picker"] {
        assert!(catalog.iter().any(|c| c == id), "{id} is a palette row");
    }

    assert!(ws.execute_keybinding_action("attach_mux_session:p1/p1"));
    pump(&mut ws, "palette attach", |ws| attached(ws).is_some());
    assert_eq!(attached(&ws), Some(("p1".into(), "p1".into())));
    scan(&mut ws);
    assert!(
        WindowState::mux_session_palette_rows(&ws.tmux_state).is_empty(),
        "the attached session is not offered again"
    );

    standby_daemon(&dir, "session-1");
    assert!(ws.execute_keybinding_action("new_mux_session"));
    pump(&mut ws, "palette create", |ws| {
        attached(ws).is_some_and(|(_, s)| s == "session-1")
    });
    assert!(dir.join("par-mux-session-1.sock").exists());

    assert!(ws.execute_keybinding_action("detach"));
    assert!(attached(&ws).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Rename and End from the picker reach the daemon (UP1/UP2); End asks
/// twice in the picker, so the request here is the confirmed one.
#[test]
fn the_picker_renames_and_ends_sessions() {
    let dir = socket_dir("rename");
    let shared = daemon(&dir, "default", &["a", "b"]);
    let mut ws = window_in(&dir);
    let rows = scan(&mut ws);
    let a = rows.iter().find(|r| r.name == "a").unwrap().clone();
    let b = rows.iter().find(|r| r.name == "b").unwrap().clone();

    ws.handle_mux_session_request(MuxPickerAction::Rename(a, "renamed".to_string()));
    // QA-015: a picker verb against a daemon this window is not attached
    // to runs on its own thread, the drain applying the completion — the
    // rename lands asynchronously, so pump instead of asserting inline.
    pump(&mut ws, "the rename lands", |_| {
        daemon_sessions(&shared) == vec!["b", "renamed"]
    });

    ws.handle_mux_session_request(MuxPickerAction::Kill(b));
    wait_until("b ends", || daemon_sessions(&shared) == vec!["renamed"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A hand-bound `attach_mux_session:<name>` works before the cached list
/// is filled (the first press after launch), and a name no daemon lists is
/// refused without creating anything.
#[test]
fn a_bound_attach_resolves_without_the_cache_and_never_creates() {
    let dir = socket_dir("bound");
    daemon(&dir, "default", &["listed"]);
    let mut ws = window_in(&dir);
    assert!(
        ws.tmux_state.mux_directory.is_none(),
        "cache not filled yet"
    );
    assert!(ws.execute_keybinding_action("attach_mux_session:listed"));
    pump(&mut ws, "bound attach", |ws| attached(ws).is_some());
    assert_eq!(attached(&ws), Some(("default".into(), "listed".into())));
    ws.detach_mux_session();

    let mut ws = window_in(&dir);
    ws.execute_keybinding_action("attach_mux_session:ghost");
    pump(&mut ws, "the lookup settles", |ws| {
        ws.tmux_state.mux_attach_pending.is_none()
    });
    assert!(attached(&ws).is_none(), "nothing attached");
    assert!(!dir.join("par-mux-ghost.sock").exists(), "nothing created");
    assert!(
        ws.tmux_state
            .mux_last_error
            .as_deref()
            .is_some_and(|e| e.contains("ghost")),
        "the miss is reported on the chip: {:?}",
        ws.tmux_state.mux_last_error
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Poll until a by-name attach installs, re-issuing `name` whenever an
/// attempt settles without installing — pending cleared, no transport —
/// which is the pipeline's own "this attempt is over and it did not win".
/// The observable the loop waits for is the install itself.
///
/// Why not the old `retried` helper's fixed windows: every round-trip of the inline
/// attach sequence rides the core client's fixed 10s reply budget, and
/// under full-suite concurrency whole attempts are lost routinely — an
/// instrumented run measured three exhausted 30s windows in a row in the
/// sibling workspaces test, so five attempts behind fixed 30s walls lose
/// five-in-a-row often enough to fail the suite. A lost attempt is over the
/// moment it settles; re-issuing then keeps trying instead of idling out a
/// wall. [`DAEMON_DEADLINE`] bounds a hung pipeline, not a slow one: a
/// genuinely broken by-name attach settles instantly forever, is
/// re-issued every REISSUE_SPACING, and still fails at the deadline. The
/// pane-env lock's read guard (mux_test_seams::PANE_ENV_LOCK) seals the
/// issue-time env read from the flow tests' pane-env write windows.
fn by_name_attach_installs(ws: &mut WindowState, name: &str) {
    const REISSUE_SPACING: Duration = Duration::from_millis(250);
    let deadline = Instant::now() + DAEMON_DEADLINE;
    let mut next_issue = Instant::now();
    loop {
        if attached(ws).is_some() {
            return;
        }
        ws.check_tmux_notifications();
        if attached(ws).is_some() {
            return;
        }
        if ws.tmux_state.mux_attach_pending.is_none() && Instant::now() >= next_issue {
            ws.attach_mux_session_by_name(name);
            next_issue = Instant::now() + REISSUE_SPACING;
        }
        if Instant::now() >= deadline {
            panic!(
                "by-name attach of '{name}': not observed within {DAEMON_DEADLINE:?}; \
                 last chip error: {:?}",
                ws.tmux_state.mux_last_error
            );
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// M15: `attach_mux_session_by_name` — the `--attach` / `mux_auto_attach`
/// entry — finds a listed session through its daemon and creates an
/// unknown one in its own.
#[test]
fn attach_by_name_finds_or_creates_without_a_profile() {
    // The by-name attach reads the pane-identity env at issue time, so the
    // flow tests' env-write windows must queue behind this test (see
    // mux_test_seams::PANE_ENV_LOCK) instead of dialing a foreign socket.
    let _pane_env = pane_env_read();
    let dir = socket_dir("byname");
    daemon(&dir, "default", &["listed"]);
    let mut ws = window_in(&dir);
    by_name_attach_installs(&mut ws, "listed");
    assert_eq!(attached(&ws), Some(("default".into(), "listed".into())));
    assert!(!dir.join("par-mux-listed.sock").exists());
    ws.detach_mux_session();

    let mut ws = window_in(&dir);
    standby_daemon(&dir, "brand-new");
    by_name_attach_installs(&mut ws, "brand-new");
    assert_eq!(
        attached(&ws),
        Some(("brand-new".into(), "brand-new".into()))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A directory scan that did not answer for every daemon cannot vouch for
/// a session's absence: the by-name attach then refuses the create-missing
/// fallback instead of silently creating and attaching a fresh daemon
/// named after a session that may still be running where the scan could
/// not see (the wrong-daemon flavor). The miss is reported on the chip as
/// retryable, nothing attaches, and no daemon is created at the name's
/// socket path.
///
/// The scan error is built deterministically: a live listener that never
/// answers (`par-mux-silent.sock`) rides out the scan's query deadline and
/// is reported as "did not answer" — the real scan path, no sleeps.
#[test]
#[cfg(unix)]
fn a_scan_error_never_creates_or_attaches_a_new_daemon() {
    use super::mux_test_seams::pane_env_write;
    use std::os::unix::net::UnixListener;

    // The by-name attach reads the pane-identity env at issue time, and
    // this test needs the no-pane flavor — the dev-host shape where the
    // create-missing spawn is even reachable (inside a mux pane the
    // nested-spawn refusal would mask the old behavior). The write guard
    // queues the flow tests' env-write windows behind this test
    // (mux_test_seams::PANE_ENV_LOCK).
    let _pane_env = pane_env_write();
    let saved_env = std::env::var_os("PAR_MUX_ENV");
    let saved_socket = std::env::var_os("PAR_MUX_SOCKET");
    unsafe {
        std::env::remove_var("PAR_MUX_ENV");
        std::env::remove_var("PAR_MUX_SOCKET");
    }

    let dir = socket_dir("scanmiss");
    let silent = UnixListener::bind(dir.join("par-mux-silent.sock")).expect("silent listener");
    let mut ws = window_in(&dir);
    ws.attach_mux_session_by_name("phantom");
    pump(&mut ws, "the lookup settles", |ws| {
        ws.tmux_state.mux_attach_pending.is_none()
    });

    assert!(attached(&ws).is_none(), "nothing attached");
    assert!(
        !dir.join("par-mux-phantom.sock").exists(),
        "a scan error must not create the missing session's daemon"
    );
    assert!(
        ws.tmux_state
            .mux_last_error
            .as_deref()
            .is_some_and(|e| e.contains("did not answer")),
        "the scan miss is reported explicitly: {:?}",
        ws.tmux_state.mux_last_error
    );

    drop(silent);
    unsafe {
        match saved_env {
            Some(v) => std::env::set_var("PAR_MUX_ENV", v),
            None => std::env::remove_var("PAR_MUX_ENV"),
        }
        match saved_socket {
            Some(v) => std::env::set_var("PAR_MUX_SOCKET", v),
            None => std::env::remove_var("PAR_MUX_SOCKET"),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The restore-policy card's criteria end to end: the scan reads each
/// workspace's effective policy through the bare `set-workspace-restore-policy`
/// query (criterion 1, read), the executor's chooser sends the valued form
/// (criterion 1, set), and the choice is daemon-held — a fresh scan (the
/// picker's reopen path) and an independent probe both report it (criterion 2).
#[test]
fn restore_policy_reads_sets_and_survives_a_rescan() {
    let dir = socket_dir("restore-policy");
    daemon(&dir, "work", &["work"]);
    let socket = dir.join("par-mux-work.sock");
    let mut ws = window_in(&dir);
    scan(&mut ws);

    let row = ws
        .tmux_state
        .mux_directory
        .as_ref()
        .and_then(|d| d.workspaces.iter().find(|w| w.socket == socket))
        .cloned()
        .expect("the scanned workspace row carries the policy column");
    assert_eq!(
        row.restore_policy,
        Some(crate::session_picker_mux::MuxRestorePolicy::AgentResume),
        "a fresh daemon's effective policy reads through the scan"
    );

    ws.handle_mux_session_request(MuxPickerAction::SetRestorePolicy {
        ws: row,
        policy: crate::session_picker_mux::MuxRestorePolicy::StartCommand,
    });
    wait_until("the daemon holds the choice", || {
        let mut client = par_term_mux::MuxSessionClient::connect(&socket).expect("probe");
        client
            .send_checked("set-workspace-restore-policy -t +0")
            .is_ok_and(|reply| {
                reply.ok
                    && crate::session_picker_mux::restore_policy_from_reply(&reply.body)
                        == Some(crate::session_picker_mux::MuxRestorePolicy::StartCommand)
            })
    });

    // The picker keeps no policy state: a reopen re-derives every row from
    // the daemon, so the fresh scan reporting the choice IS the
    // survived-the-picker proof.
    let _ = scan(&mut ws);
    let row = ws
        .tmux_state
        .mux_directory
        .as_ref()
        .and_then(|d| d.workspaces.iter().find(|w| w.socket == socket))
        .cloned()
        .expect("the workspace row after the rescan");
    assert_eq!(
        row.restore_policy,
        Some(crate::session_picker_mux::MuxRestorePolicy::StartCommand),
        "the rescan (the picker's reopen read) reports the daemon-held choice"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// mux_detach_opens_local_tab (default off): with the option off, detaching
/// a window whose only tab is a daemon window leaves it empty; with the
/// option on, the same detach leaves exactly one fresh local shell tab.
#[test]
fn detach_opens_local_tab_per_option() {
    let dir = socket_dir("detach-local-tab");
    // `_one` keeps the daemon alive to scope end (it serves both phases).
    let _one = daemon(&dir, "one", &["one"]);

    // OFF (default): the window ends with no tabs.
    let mut ws = window_in(&dir);
    let rows = scan(&mut ws);
    let row = rows.iter().find(|r| r.name == "one").unwrap().clone();
    ws.handle_mux_session_request(MuxPickerAction::Attach(row));
    pump(&mut ws, "attach one", |ws| attached(ws).is_some());
    pump(&mut ws, "one's tab", |ws| ws.tab_manager.tab_count() > 0);
    ws.handle_mux_session_request(MuxPickerAction::Detach);
    assert!(attached(&ws).is_none(), "detached");
    assert_eq!(
        ws.tab_manager.tab_count(),
        0,
        "option off (default): detaching the only tab leaves no tabs"
    );
    drop(ws);

    // ON: the same detach leaves exactly one fresh local tab.
    let mut ws = window_in(&dir);
    let mut cfg = crate::config::Config::default();
    cfg.tmux.mux_detach_opens_local_tab = true;
    ws.config.store(std::sync::Arc::new(cfg));
    let rows = scan(&mut ws);
    let row = rows.iter().find(|r| r.name == "one").unwrap().clone();
    ws.handle_mux_session_request(MuxPickerAction::Attach(row));
    pump(&mut ws, "attach one (on)", |ws| attached(ws).is_some());
    pump(&mut ws, "one's tab (on)", |ws| {
        ws.tab_manager.tab_count() > 0
    });
    ws.handle_mux_session_request(MuxPickerAction::Detach);
    assert!(attached(&ws).is_none(), "detached (on)");
    assert_eq!(
        ws.tab_manager.tab_count(),
        1,
        "option on: exactly one local tab remains"
    );
    let tab = ws.tab_manager.tabs().first().expect("local tab");
    assert!(
        tab.tmux.tmux_pane_id.is_none(),
        "the remaining tab is a local shell, not a daemon window"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
