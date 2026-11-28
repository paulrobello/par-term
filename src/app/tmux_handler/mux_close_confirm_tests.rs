//! End-to-end close confirmation for attached (par-mux) panes: the running
//! foreground job lives daemon-side, so the gate asks the daemon.

use crate::app::tmux_handler::notifications::mux::{MuxAttachPending, tests as mux_tests};
use crate::app::tmux_handler::notifications::mux_test_seams::{
    DAEMON_DEADLINE, SettledSend, attach_until_installed, quiesce, wait_until,
};
use crate::app::window_state::WindowState;
use std::time::{Duration, Instant};

fn attached_two_pane_state(
    tag: &str,
    jobs_to_ignore: Vec<String>,
) -> (WindowState, std::path::PathBuf) {
    let path = mux_tests::socket_path(tag);
    mux_tests::spawn_daemon(&path);
    attach_two_panes(tag, &path, &path, jobs_to_ignore)
}

/// Attach a window through `connect_to` (the daemon itself, or a proxy in
/// front of it) to the daemon serving `daemon_socket`, and split it to two
/// mapped panes. Returns the window and `daemon_socket`.
fn attach_two_panes(
    tag: &str,
    connect_to: &std::path::Path,
    daemon_socket: &std::path::Path,
    jobs_to_ignore: Vec<String>,
) -> (WindowState, std::path::PathBuf) {
    let path = daemon_socket.to_path_buf();

    let mut config = crate::config::Config::default();
    config.shell.confirm_close_running_jobs = true;
    config.shell.jobs_to_ignore = jobs_to_ignore;
    let runtime = std::sync::Arc::new(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime"),
    );
    let mut ws = WindowState::new(config, runtime);
    attach_until_installed(
        &mut ws,
        || {
            let core_client =
                par_term_emu_core_rust::mux::MuxClient::connect(connect_to).expect("connect");
            let (tx, rx) = std::sync::mpsc::channel();
            tx.send(Ok(core_client)).unwrap();
            drop(tx);
            MuxAttachPending {
                name: tag.to_string(),
                rx,
            }
        },
        connect_to,
    );
    // The created session reports its window through the daemon's own
    // %window-add push, drained below. Adding @0 by hand as well left a
    // stale duplicate tab mapped to @0, which reads as a second attached
    // tab (and hides the last-tab gate).

    wait_until("%0 mapped", || {
        if let Some(t) = ws.tmux_state.transport.as_ref() {
            let _ = t.send_command_no_wait("refresh-client -t %0 -C 80x24");
        }
        ws.check_mux_notifications();
        ws.tmux_state.tmux_pane_owners.contains_key(&0)
    });
    quiesce(&mut ws);
    assert!(ws.split_pane_via_mux(true), "split gives a second pane");
    wait_until("%1 mapped", || {
        ws.check_mux_notifications();
        ws.tmux_state.tmux_pane_owners.contains_key(&1)
    });
    (ws, path)
}

fn send(ws: &WindowState, command: &str) -> Vec<String> {
    ws.tmux_state
        .transport
        .as_ref()
        .expect("transport")
        .send_settled(command)
        .expect("daemon command")
}

/// A read-only daemon query for poll probes: rides out the transport's
/// lock-busy fail-fast and the core client's fixed 10 s reply budget, so
/// one slow round-trip on a loaded machine is "not yet", not a panic. A
/// query that never answers still fails at the deadline (the expect).
fn query(ws: &WindowState, command: &str) -> Vec<String> {
    ws.tmux_state
        .transport
        .as_ref()
        .expect("transport")
        .query_settled(command)
        .expect("daemon query")
}

fn daemon_pane_count(ws: &WindowState) -> usize {
    query(ws, "list-panes")
        .iter()
        .filter(|l| l.starts_with('%'))
        .count()
}

/// Pump notifications until the daemon holds `want` panes.
fn wait_for_pane_count(ws: &mut WindowState, want: usize, what: &str) {
    wait_until(what, || {
        ws.check_mux_notifications();
        daemon_pane_count(ws) == want
    });
}

/// Poll `pane-info` until the daemon reports `want` as the foreground
/// command (the spawned job is a process the daemon must first observe).
fn wait_for_foreground(ws: &WindowState, pane: u64, want: &str) {
    let mut reply = Vec::new();
    let transport = ws.tmux_state.transport.as_ref().expect("transport");
    let seen = super::notifications::mux_test_seams::poll_until(|| {
        // The probe rides out one slow round-trip (the core's fixed 10 s
        // reply budget) instead of panicking; the loop's deadline is the
        // teeth.
        if let Ok(lines) = transport.query_settled(&format!("pane-info -t %{pane}")) {
            reply = lines;
        }
        par_term_mux::pane_foreground_command(&reply, pane).as_deref() == Some(want)
    });
    assert!(
        seen,
        "daemon never reported {want:?} as the foreground of %{pane}: {reply:?}"
    );
}

/// Card 01a0ea7b3beb749085938c8fba01d9f2: closing an attached pane that is
/// running `sleep 100` holds the close behind the confirmation dialog, and
/// confirming kills the pane daemon-side. Where the daemon cannot read a
/// pane's foreground command (Windows: no process-table access, so
/// `pane-info` carries no `cmd=` token) the close must degrade to the
/// unconfirmed daemon-side kill, never block or fail. The arm is chosen by
/// platform: a timing probe would let a broken foreground report pass as
/// the degraded arm.
#[test]
fn closing_an_attached_pane_running_a_job_asks_first() {
    // `sleep` is on the default ignore list; this test IS the sleep-100
    // scenario, so ignore only shells.
    let shells = ["bash", "zsh", "fish", "sh"].map(String::from).to_vec();
    let (mut ws, path) = attached_two_pane_state("mux-close-confirm", shells);
    let target = ws.focused_mux_pane_from_native().expect("focused mux pane");

    if !daemon_reports_foreground(&ws, target) {
        eprintln!("old daemon (no pane-info cmd token): asserting the unconfirmed close");
        send(&ws, &format!("send-keys -t %{target} -l 'sleep 100'"));
        send(&ws, &format!("send-keys -t %{target} Enter"));
        quiesce(&mut ws);
        assert!(!ws.close_focused_pane());
        // The deferred check's verdict lands through the drain: idle (no
        // `cmd=` token to read), so the close proceeds — nothing asked,
        // nothing held.
        quiesce(&mut ws);
        assert!(!ws.overlay_ui.close_confirmation_ui.is_visible());
        wait_for_pane_count(&mut ws, 1, "unconfirmed close never killed the pane");
        let _ = std::fs::remove_file(&path);
        return;
    }

    // The idle shell must not raise the dialog (covered on the sibling pane
    // by killing it first would change focus, so the idle case is the pure
    // unit test on the ignore filter); here the focused pane runs the job.
    send(&ws, &format!("send-keys -t %{target} -l 'sleep 100'"));
    send(&ws, &format!("send-keys -t %{target} Enter"));
    wait_for_foreground(&ws, target, "sleep");

    // The close check is deferred (QA-015): parking it queues the
    // pane-info probe on the send worker, and the drain applies the
    // verdict — quiesce pumps both. The later confirmed kill rides the
    // same worker, already settled by the pump.
    assert!(
        !ws.close_focused_pane(),
        "the close must wait for the dialog"
    );
    quiesce(&mut ws);
    assert!(
        ws.overlay_ui.close_confirmation_ui.is_visible(),
        "a running foreground job must raise the confirmation"
    );
    assert_eq!(
        daemon_pane_count(&ws),
        2,
        "nothing is killed before confirming"
    );

    // Confirming closes the pane daemon-side.
    assert!(!ws.close_focused_pane_confirmed());
    wait_for_pane_count(&mut ws, 1, "confirmed close never killed the pane");
    let _ = std::fs::remove_file(&path);
}

type Stream = std::sync::Arc<par_term_emu_core_rust::mux::LocalStream>;
type Trigger = std::sync::Arc<std::sync::Mutex<Option<(String, Duration)>>>;

/// A byte-level proxy in front of the daemon at `daemon` that can hold one
/// chosen command. Every connection made to `listen` is relayed to its own
/// daemon connection. Once armed with `(substring, hold)`, the FIRST command
/// line containing `substring` on any connection is forwarded only after
/// `hold` — the shape of one slow daemon command already in flight — and the
/// trigger disarms itself.
struct StallProxy {
    trigger: Trigger,
}

impl StallProxy {
    fn spawn(listen: &std::path::Path, daemon: &std::path::Path) -> Self {
        use par_term_emu_core_rust::mux::{
            accept_connection, bind_local_listener, connect_local_stream,
        };
        let trigger: Trigger = std::sync::Arc::default();
        let listener = bind_local_listener(listen).expect("proxy binds");
        let daemon = daemon.to_path_buf();
        let accept_trigger = std::sync::Arc::clone(&trigger);
        std::thread::spawn(move || {
            while let Ok((client, _abort)) = accept_connection(&listener) {
                let Ok(upstream) = connect_local_stream(&daemon) else {
                    continue;
                };
                let (client, upstream) = (Stream::new(client), Stream::new(upstream));
                let trigger = std::sync::Arc::clone(&accept_trigger);
                let (c, u) = (Stream::clone(&client), Stream::clone(&upstream));
                std::thread::spawn(move || relay_commands(&c, &u, &trigger));
                std::thread::spawn(move || relay_bytes(&upstream, &client));
            }
        });
        Self { trigger }
    }

    /// Hold the next command containing `substring` for `hold`.
    fn arm(&self, substring: &str, hold: Duration) {
        *self.trigger.lock().unwrap() = Some((substring.to_string(), hold));
    }

    /// Whether the armed command has arrived and is being held.
    fn fired(&self) -> bool {
        self.trigger.lock().unwrap().is_none()
    }
}

/// Client to daemon, line by line, so a command can be held whole.
fn relay_commands(from: &Stream, to: &Stream, trigger: &Trigger) {
    use std::io::{BufRead, Write};
    let mut reader = std::io::BufReader::new(&**from);
    let mut writer = &**to;
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let hold = {
            let mut armed = trigger.lock().unwrap();
            match armed.as_ref() {
                Some((substring, hold)) if line.contains(substring.as_str()) => {
                    let hold = *hold;
                    *armed = None;
                    Some(hold)
                }
                _ => None,
            }
        };
        if let Some(hold) = hold {
            std::thread::sleep(hold);
        }
        if writer.write_all(line.as_bytes()).is_err() {
            return;
        }
    }
}

/// Daemon to client, raw bytes.
fn relay_bytes(from: &Stream, to: &Stream) {
    use std::io::{Read, Write};
    let (mut reader, mut writer) = (&**from, &**to);
    let mut buf = [0u8; 16 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                if writer.write_all(&buf[..n]).is_err() {
                    return;
                }
            }
        }
    }
}

/// How long a stalled command is held in the slow-command tests: short of
/// the core client's 10 s reply timeout, so the held command still
/// completes and a check queued behind it eventually gets a REAL verdict.
/// The `took < STALL / 2` bounds assert the close only PARKS the deferred
/// check (QA-015) — they keep ~3 s of margin over that budget, so
/// scheduler noise on a loaded machine cannot read as "waited out the
/// stall". The fail-closed tests hold the check's own `pane-info` past
/// the reply timeout instead (STALL plus a margin), so no verdict ever
/// exists.
const STALL: Duration = Duration::from_secs(8);

/// How far past the core client's 10 s reply budget the fail-closed tests
/// hold the check's `pane-info`: the worker's send times out first, the
/// verdict cannot be obtained, and the unverified dialog must hold the
/// close. Four seconds of margin over the timeout, so scheduler noise
/// cannot deliver the reply before the budget runs out.
const PAST_REPLY_BUDGET: Duration = Duration::from_secs(12);

/// A window attached THROUGH a [`StallProxy`] to an in-process daemon, two
/// panes mapped, the focused one running `sleep 100` as the daemon sees it.
/// `None` against a daemon without the `pane-info` foreground token (the
/// published 0.56 line), which has nothing to confirm on.
fn proxied_pane_running_sleep(
    tag: &str,
) -> Option<(
    WindowState,
    StallProxy,
    std::path::PathBuf,
    std::path::PathBuf,
)> {
    let (ws, proxy, daemon, proxy_path) = proxied_attach(tag)?;
    let target = ws.focused_mux_pane_from_native().expect("focused mux pane");
    send(&ws, &format!("send-keys -t %{target} -l 'sleep 100'"));
    send(&ws, &format!("send-keys -t %{target} Enter"));
    wait_for_foreground(&ws, target, "sleep");
    Some((ws, proxy, daemon, proxy_path))
}

/// Hold the stamp itself, not a preceding job: the old inline send could
/// acquire an idle connection and then wait on the daemon on the event loop.
#[cfg(unix)]
#[test]
fn split_does_not_wait_for_pane_env_stamp() {
    let daemon = mux_tests::socket_path("split-env-stall-d");
    let proxy_path = mux_tests::socket_path("split-env-stall-p");
    mux_tests::spawn_daemon(&daemon);
    let proxy = StallProxy::spawn(&proxy_path, &daemon);
    let (mut ws, _) = attach_two_panes("split-env-stall", &proxy_path, &daemon, Vec::new());
    quiesce(&mut ws);
    let old_focus = ws.tmux_state.mux_focused_pane;

    proxy.arm("set-environment", STALL);
    let started = Instant::now();
    assert!(ws.split_pane_via_mux(true), "mux must consume the split");
    let took = started.elapsed();
    assert!(
        took < STALL / 2,
        "pane env stamp blocked the event loop ({took:?})"
    );
    wait_until("the pane env stamp reached the proxy", || proxy.fired());
    assert_eq!(ws.tmux_state.mux_focused_pane, old_focus);

    wait_until("the split reply and layout land through the drain", || {
        ws.check_mux_notifications();
        ws.tmux_state.mux_queries_in_flight == 0
            && ws.tmux_state.mux_focused_pane == Some(2)
            && ws.tmux_state.tmux_pane_owners.contains_key(&2)
    });
    let probe = mux_tests::connect(&daemon);
    let old_id = mux_tests::pane_var(&probe, 1, "ITERM_SESSION_ID");
    let new_id = mux_tests::pane_var(&probe, 2, "ITERM_SESSION_ID");
    assert!(
        new_id.starts_with("w0t0p0:"),
        "missing pane env stamp: {new_id:?}"
    );
    assert_ne!(
        new_id, old_id,
        "the stamp must reach the daemon before the split"
    );

    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

// QA-015 held-proxy tests: the remaining inline mux `send_command`
// senders move behind the send worker. Each test holds the flow's own
// command (not a preceding job) at the proxy, so the old inline shape
// blocks the event loop for the full stall — the `took < STALL / 2`
// bounds fail on the inline shape and pass on the deferred shape — and
// a follow-up wait proves the command still lands daemon-side.

/// `new_tab`'s daemon `new-window` queues on the mux worker. The old
/// inline send could wait out the full reply timeout on the event loop
/// against a held daemon; the tab arrives via the %window-add push
/// either way.
#[cfg(unix)]
#[test]
fn new_tab_does_not_wait_for_the_new_window_send() {
    let daemon = mux_tests::socket_path("q15-new-window-d");
    let proxy_path = mux_tests::socket_path("q15-new-window-p");
    mux_tests::spawn_daemon(&daemon);
    let proxy = StallProxy::spawn(&proxy_path, &daemon);
    let (mut ws, _) = attach_two_panes("q15-new-window", &proxy_path, &daemon, Vec::new());
    quiesce(&mut ws);

    proxy.arm("new-window", STALL);
    let started = Instant::now();
    ws.new_tab();
    let took = started.elapsed();
    assert!(
        took < STALL / 2,
        "the new-window send blocked the event loop ({took:?})"
    );
    assert_eq!(
        ws.tab_manager.tab_count(),
        1,
        "the tab arrives via %window-add, not synchronously"
    );
    wait_until("the new-window command reached the proxy", || proxy.fired());
    wait_until("the daemon window maps as a tab", || {
        ws.check_mux_notifications();
        ws.tab_manager.tab_count() == 2
    });

    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

/// A mux tab close's `kill-window` queues on the mux worker. The old
/// inline send could block the loop against a held daemon, and its
/// lock-busy fail-fast could skip the kill entirely (a ghost window the
/// daemon still runs); the tab still closes via the %window-close push.
#[cfg(unix)]
#[test]
fn closing_a_mux_tab_does_not_wait_for_the_kill_window_send() {
    let daemon = mux_tests::socket_path("q15-kill-window-d");
    let proxy_path = mux_tests::socket_path("q15-kill-window-p");
    mux_tests::spawn_daemon(&daemon);
    let proxy = StallProxy::spawn(&proxy_path, &daemon);
    let (mut ws, _) = attach_two_panes("q15-kill-window", &proxy_path, &daemon, Vec::new());
    // A second window keeps the session alive past the kill.
    send(&ws, "new-window");
    wait_until("window @1 maps", || {
        ws.check_mux_notifications();
        ws.tmux_state.tmux_pane_owners.contains_key(&1)
    });
    quiesce(&mut ws);

    proxy.arm("kill-window", STALL);
    let started = Instant::now();
    assert!(
        !ws.close_current_tab_immediately(),
        "the tab closes via the %window-close push"
    );
    let took = started.elapsed();
    assert!(
        took < STALL / 2,
        "the kill-window send blocked the event loop ({took:?})"
    );
    assert_eq!(
        ws.tab_manager.tab_count(),
        2,
        "the tab stays until the push lands"
    );
    wait_until("the kill-window reached the proxy", || proxy.fired());
    wait_until("%window-close tears the tab down", || {
        ws.check_mux_notifications();
        ws.tab_manager.tab_count() == 1
    });

    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

/// A tab-bar rename's `rename-window` queues on the mux worker; the
/// inline send blocked the loop against a held daemon. The daemon window
/// still carries the name once the queued send lands.
#[cfg(unix)]
#[test]
fn renaming_a_mux_tab_does_not_wait_for_the_rename_window_send() {
    let daemon = mux_tests::socket_path("q15-rename-window-d");
    let proxy_path = mux_tests::socket_path("q15-rename-window-p");
    mux_tests::spawn_daemon(&daemon);
    let proxy = StallProxy::spawn(&proxy_path, &daemon);
    let (mut ws, _) = attach_two_panes("q15-rename-window", &proxy_path, &daemon, Vec::new());
    quiesce(&mut ws);
    let tab = ws.tab_manager.active_tab_id().expect("active tab");

    proxy.arm("rename-window", STALL);
    let started = Instant::now();
    ws.handle_tab_bar_action_after_render(crate::tab_bar_ui::TabBarAction::RenameTab(
        tab,
        "held name".to_string(),
    ));
    let took = started.elapsed();
    assert!(
        took < STALL / 2,
        "the rename-window send blocked the event loop ({took:?})"
    );
    wait_until("the rename-window reached the proxy", || proxy.fired());
    wait_until("the daemon holds the new name", || {
        ws.check_mux_notifications();
        query(&ws, "list-windows")
            .iter()
            .any(|l| l.contains("held name"))
    });

    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

/// The pane-title popup's `select-pane -T` queues on the mux worker; the
/// inline send blocked the loop against a held daemon. The daemon pane
/// still carries the title once the queued send lands.
#[cfg(unix)]
#[test]
fn renaming_a_mux_pane_does_not_wait_for_the_select_pane_t_send() {
    let daemon = mux_tests::socket_path("q15-rename-pane-d");
    let proxy_path = mux_tests::socket_path("q15-rename-pane-p");
    mux_tests::spawn_daemon(&daemon);
    let proxy = StallProxy::spawn(&proxy_path, &daemon);
    let (mut ws, _) = attach_two_panes("q15-rename-pane", &proxy_path, &daemon, Vec::new());
    quiesce(&mut ws);
    let (tab_id, native) = ws.tmux_state.tmux_pane_owners[&0];
    ws.tab_manager.switch_to(tab_id);

    // The trigger matches the wire shape (`select-pane -t %0 -T ...`);
    // `select-pane -T` alone is not a substring of it.
    proxy.arm("select-pane -t %0 -T", STALL);
    let started = Instant::now();
    ws.rename_pane(native, "held pane name");
    let took = started.elapsed();
    assert!(
        took < STALL / 2,
        "the select-pane -T send blocked the event loop ({took:?})"
    );
    wait_until("the select-pane -T reached the proxy", || proxy.fired());
    wait_until("the daemon holds the pane title", || {
        ws.check_mux_notifications();
        query(&ws, "pane-title -t %0")
            .iter()
            .any(|l| l.trim() == "held pane name")
    });

    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

/// A user tab switch's `select-window` (the M7 hook) queues on the mux
/// worker; the inline send blocked the loop against a held daemon.
#[cfg(unix)]
#[test]
fn switching_tabs_does_not_wait_for_the_select_window_send() {
    let daemon = mux_tests::socket_path("q15-select-window-d");
    let proxy_path = mux_tests::socket_path("q15-select-window-p");
    mux_tests::spawn_daemon(&daemon);
    let proxy = StallProxy::spawn(&proxy_path, &daemon);
    let (mut ws, _) = attach_two_panes("q15-select-window", &proxy_path, &daemon, Vec::new());
    // A second window gives the switch a real target.
    send(&ws, "new-window");
    wait_until("window @1 maps", || {
        ws.check_mux_notifications();
        ws.tmux_state.tmux_pane_owners.contains_key(&1)
    });
    quiesce(&mut ws);
    let other = ws
        .tab_manager
        .tabs()
        .iter()
        .find(|t| Some(t.id) != ws.tab_manager.active_tab_id())
        .map(|t| t.id)
        .expect("a second tab");
    let other_index = ws
        .tab_manager
        .tabs()
        .iter()
        .position(|t| t.id == other)
        .expect("tab index");

    proxy.arm("select-window", STALL);
    let started = Instant::now();
    ws.switch_to_tab_index(other_index);
    let took = started.elapsed();
    assert!(
        took < STALL / 2,
        "the select-window send blocked the event loop ({took:?})"
    );
    wait_until("the select-window reached the proxy", || proxy.fired());
    wait_until("the select-window verdict lands through the drain", || {
        ws.check_mux_notifications();
        !ws.tmux_state.mux_jobs_in_flight()
    });

    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

/// The respawned pane's re-seed (`refresh-client` inside the drain that
/// processed %pane-respawned) queues on the mux worker; the inline send
/// blocked the loop for the full reply timeout inside the drain. The
/// reply is consumed, so the seed insert runs in the drain-applied
/// completion; the daemon's refresh repaint follows the reply on the
/// same connection, so seed-before-live holds.
#[cfg(unix)]
#[test]
fn respawning_a_held_pane_does_not_wait_for_the_refresh_seed_send() {
    let daemon = mux_tests::socket_path("q15-reseed-d");
    let proxy_path = mux_tests::socket_path("q15-reseed-p");
    mux_tests::spawn_daemon(&daemon);
    let proxy = StallProxy::spawn(&proxy_path, &daemon);
    let (mut ws, _) = attach_two_panes("q15-reseed", &proxy_path, &daemon, Vec::new());
    // %1 exits and is held, then respawns: the push's re-seed is the
    // held command. Only after a quiesce, so no other refresh-client
    // command can consume the armed trigger.
    send(&ws, "send-keys -t %1 -l 'exit 7'");
    send(&ws, "send-keys -t %1 Enter");
    wait_until("%pane-exited for %1", || {
        ws.check_mux_notifications();
        ws.tmux_state.mux_exited_panes.contains_key(&1)
    });
    quiesce(&mut ws);

    proxy.arm("refresh-client -t %1", STALL);
    let started = Instant::now();
    send(&ws, "respawn-pane -t %1");
    wait_until("the re-seed reached the proxy", || {
        ws.check_mux_notifications();
        proxy.fired()
    });
    let took = started.elapsed();
    assert!(
        took < STALL / 2,
        "the respawn re-seed blocked the event loop ({took:?})"
    );

    // The reply is waited out by the worker; the seed insert runs in the
    // drain-applied completion, and %pane-respawned has cleared the held
    // state by then.
    wait_until("the re-seed query lands through the drain", || {
        ws.check_mux_notifications();
        !ws.tmux_state.mux_jobs_in_flight()
    });
    assert!(
        !ws.tmux_state.mux_exited_panes.contains_key(&1),
        "%pane-respawned cleared the held state"
    );

    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

/// Card 01a0f3af7c157451b1053dd6070ecd7b, criterion 1: one slow daemon
/// command already in flight on the attached connection (an off-loop
/// discovery or seed query) must not make a close skip the running-job
/// confirmation. The old check queued its `pane-info` behind the stalled
/// command on the one connection, gave up at the inline wait, and failed
/// open: no dialog, and the close went straight on to `kill-pane` with
/// `sleep 100` still running.
#[cfg(unix)]
#[test]
fn a_slow_in_flight_daemon_command_does_not_skip_the_job_confirmation() {
    use crate::app::tmux_handler::tmux_state::MuxJob;
    let Some((mut ws, proxy, daemon, proxy_path)) = proxied_pane_running_sleep("mux-close-stall")
    else {
        return;
    };

    // Settle queued size pushes first, so the held command is the seed's.
    quiesce(&mut ws);
    // A seed query from the off-loop worker, held at the proxy: it is in
    // flight on the attached connection, holding the client lock.
    proxy.arm("refresh-client -t %0", STALL);
    let transport = ws.tmux_state.transport.as_ref().expect("transport");
    assert!(transport.submit_job(MuxJob::SeedPanes(vec![0])).is_ok());
    // The close must race a command already in flight, or it proves nothing.
    wait_until("the seed query is held at the proxy", || proxy.fired());

    let started = Instant::now();
    assert!(
        !ws.close_focused_pane(),
        "the close must not end the window"
    );
    let took = started.elapsed();
    assert!(
        took < STALL / 2,
        "parking the close check blocked the event loop ({took:?})"
    );
    assert!(
        !ws.overlay_ui.close_confirmation_ui.is_visible(),
        "the verdict is pending: no dialog before the drain lands it"
    );
    // Register the test-submitted seed BEFORE the quiesce that consumes
    // its result: the app-side bookkeeping the drain decrements must know
    // about it, or the counter never clears.
    *ws.tmux_state.mux_seeds_in_flight.entry(0).or_default() += 1;
    // The drain waits out the held seed command ahead of the check's
    // probe in the worker queue, then lands the verdict — the close never
    // waited for any of it.
    quiesce(&mut ws);
    assert!(
        ws.overlay_ui.close_confirmation_ui.is_visible(),
        "a running job behind a slow in-flight command must still raise the confirmation"
    );
    assert_eq!(ws.overlay_ui.close_confirmation_ui.command_name(), "sleep");

    assert_eq!(
        daemon_pane_count(&ws),
        2,
        "the job's pane must survive the close"
    );
    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

/// The hung-daemon half: when the running-job check itself cannot get an
/// answer in time, the close fails CLOSED (the confirmation opens) and the
/// event loop is back well before the daemon would have answered. The old
/// check waited on the daemon's reply for as long as it took (here the whole
/// stall; a hung daemon cost the core client's 10 s timeout) on the event
/// loop.
#[cfg(unix)]
#[test]
fn a_job_check_the_daemon_cannot_answer_in_time_holds_the_close() {
    let Some((mut ws, proxy, daemon, proxy_path)) = proxied_pane_running_sleep("mux-close-hung")
    else {
        return;
    };
    let target = ws.focused_mux_pane_from_native().expect("focused mux pane");

    // Settle queued jobs first, so the held `pane-info` is the close check's.
    quiesce(&mut ws);
    // Hold the check's own probe past the core client's 10 s reply budget:
    // no verdict can be obtained, and the fail-closed dialog is what
    // holds the close.
    proxy.arm(&format!("pane-info -t %{target}"), PAST_REPLY_BUDGET);
    let stalled_at = Instant::now();
    assert!(
        !ws.close_focused_pane(),
        "the close must not end the window"
    );
    let took = stalled_at.elapsed();
    assert!(
        took < STALL / 2,
        "parking the close check blocked the event loop ({took:?})"
    );
    assert!(
        !ws.overlay_ui.close_confirmation_ui.is_visible(),
        "the verdict is pending: the unverified dialog waits for it"
    );

    // The worker's reply budget runs out against the held probe: no
    // verdict exists to wait for, and the check fails CLOSED — the
    // unverified dialog holds the close, and nothing is killed.
    quiesce(&mut ws);
    assert!(
        ws.overlay_ui.close_confirmation_ui.is_visible(),
        "a check that could not answer must hold the close for confirmation"
    );
    assert_eq!(
        ws.overlay_ui.close_confirmation_ui.command_name(),
        "",
        "the dialog is the fail-closed unverified one, not a named job"
    );
    assert_eq!(
        daemon_pane_count(&ws),
        2,
        "nothing is killed while the check is unanswered"
    );
    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

fn daemon_window_count(ws: &WindowState) -> usize {
    query(ws, "list-windows")
        .iter()
        .filter(|l| l.contains('@'))
        .count()
}

/// A window attached THROUGH a [`StallProxy`] with two daemon windows: the
/// active tab mirrors a two-pane window whose UNFOCUSED pane runs `sleep
/// 100` as the daemon sees it, and a second mux tab keeps the session
/// alive past that tab's close (no last-tab dialog). Returns the window,
/// the proxy, both socket paths, and the job's daemon pane. `None` against
/// a daemon without the `pane-info` foreground token.
fn proxied_tab_with_a_background_job(
    tag: &str,
) -> Option<(
    WindowState,
    StallProxy,
    std::path::PathBuf,
    std::path::PathBuf,
    u64,
)> {
    let (mut ws, proxy, daemon, proxy_path) = proxied_attach(tag)?;
    let tab = ws.tab_manager.active_tab_id().expect("active tab");

    // The second daemon window: a mux tab of its own once its pane maps.
    send(&ws, "new-window");
    let deadline = Instant::now() + DAEMON_DEADLINE;
    while ws.tmux_state.tmux_pane_owners.len() < 3 {
        assert!(Instant::now() < deadline, "the second window never mapped");
        for line in send(&ws, "list-panes") {
            if let Some(pane) = line.strip_prefix('%').and_then(|p| p.parse::<u64>().ok())
                && !ws.tmux_state.tmux_pane_owners.contains_key(&pane)
            {
                send(&ws, &format!("refresh-client -t %{pane} -C 80x24"));
            }
        }
        ws.check_mux_notifications();
        std::thread::sleep(Duration::from_millis(50));
    }
    ws.tab_manager.switch_to(tab);

    let focused = ws.focused_mux_pane_from_native().expect("focused mux pane");
    let job = ws
        .tmux_state
        .tab_tmux_pane_ids(tab)
        .into_iter()
        .find(|p| *p != focused)
        .expect("the tab's other pane");
    send(&ws, &format!("send-keys -t %{job} -l 'sleep 100'"));
    send(&ws, &format!("send-keys -t %{job} Enter"));
    wait_for_foreground(&ws, job, "sleep");
    Some((ws, proxy, daemon, proxy_path, job))
}

/// Whether the daemon reports `pane`'s foreground command (`pane-info`'s
/// `cmd=` token, absent before the 0.57 core). Polled: the token is also
/// absent until the pane's shell process is up, so one early probe would
/// skip the test on a daemon that has it.
fn daemon_reports_foreground(ws: &WindowState, pane: u64) -> bool {
    // DAEMON_DEADLINE, not a tight window: the arm choice must not flip
    // under load (a false negative silently skips the stall tests), and
    // the probe rides out the core's fixed 10 s reply budget. A modern
    // daemon grows the token once the pane's shell is up; only a hung
    // daemon reaches the deadline.
    let deadline = Instant::now() + DAEMON_DEADLINE;
    loop {
        let reply = ws
            .tmux_state
            .transport
            .as_ref()
            .expect("transport")
            .query_settled(&format!("pane-info -t %{pane}"));
        if let Ok(lines) = reply.as_ref()
            && lines.iter().any(|l| l.contains(" cmd="))
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// [`attach_two_panes`] through a fresh [`StallProxy`]; `None` (sockets
/// removed) against a daemon without the `pane-info` foreground token.
fn proxied_attach(
    tag: &str,
) -> Option<(
    WindowState,
    StallProxy,
    std::path::PathBuf,
    std::path::PathBuf,
)> {
    let shells = ["bash", "zsh", "fish", "sh"].map(String::from).to_vec();
    let daemon = mux_tests::socket_path(&format!("{tag}-d"));
    let proxy_path = mux_tests::socket_path(&format!("{tag}-p"));
    mux_tests::spawn_daemon(&daemon);
    let proxy = StallProxy::spawn(&proxy_path, &daemon);
    let (ws, _) = attach_two_panes(tag, &proxy_path, &daemon, shells);
    let target = ws.focused_mux_pane_from_native().expect("focused mux pane");
    if !daemon_reports_foreground(&ws, target) {
        eprintln!("old daemon (no pane-info cmd token): nothing to confirm on");
        let _ = std::fs::remove_file(&daemon);
        let _ = std::fs::remove_file(&proxy_path);
        return None;
    }
    Some((ws, proxy, daemon, proxy_path))
}

/// Card 01a0f6bc76a576f09dbc3cd9d3bb640e: closing an attached TAB whose
/// daemon pane runs a job must raise the running-job confirmation, through
/// the same separate-connection check as a pane close. The old check read
/// the tab's own terminal — for an attached tab, the hidden local shell,
/// which never runs the job — so the close went straight on to
/// `kill-window` and ended `sleep 100` unasked. The job sits in the tab's
/// unfocused pane (a tab close ends every pane in it), and one slow daemon
/// command is in flight on the attached connection.
#[cfg(unix)]
#[test]
fn closing_an_attached_tab_with_a_daemon_job_asks_first_past_a_slow_command() {
    use crate::app::tmux_handler::tmux_state::MuxJob;
    let Some((mut ws, proxy, daemon, proxy_path, _job)) =
        proxied_tab_with_a_background_job("mux-tabclose-stall")
    else {
        return;
    };

    proxy.arm("refresh-client -t %0", STALL);
    let transport = ws.tmux_state.transport.as_ref().expect("transport");
    assert!(transport.submit_job(MuxJob::SeedPanes(vec![0])).is_ok());
    wait_until("the seed query is held at the proxy", || proxy.fired());

    let started = Instant::now();
    assert!(!ws.close_current_tab(), "the close must not end the window");
    let took = started.elapsed();
    assert!(
        took < STALL / 2,
        "parking the tab close check blocked the event loop ({took:?})"
    );
    assert!(
        !ws.overlay_ui.close_confirmation_ui.is_visible(),
        "the verdict is pending: no dialog before the drain lands it"
    );
    // Register the test-submitted seed BEFORE the quiesce that consumes
    // its result: the app-side bookkeeping the drain decrements must know
    // about it, or the counter never clears.
    *ws.tmux_state.mux_seeds_in_flight.entry(0).or_default() += 1;
    // The drain waits out the held seed command ahead of the check's
    // probes in the worker queue, then lands the verdict — the close
    // never waited for any of it.
    quiesce(&mut ws);
    assert!(
        ws.overlay_ui.close_confirmation_ui.is_visible(),
        "a daemon job in the tab must raise the confirmation"
    );
    assert_eq!(ws.overlay_ui.close_confirmation_ui.command_name(), "sleep");

    assert_eq!(
        daemon_window_count(&ws),
        2,
        "the job's window must survive the close"
    );
    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

/// The hung-daemon half for a tab close: a job check the daemon cannot
/// answer in time holds the close (fail-closed) instead of killing the
/// window, and the event loop is back well before the daemon answers.
#[cfg(unix)]
#[test]
fn a_tab_job_check_the_daemon_cannot_answer_in_time_holds_the_close() {
    let Some((mut ws, proxy, daemon, proxy_path, _job)) =
        proxied_tab_with_a_background_job("mux-tabclose-hung")
    else {
        return;
    };

    // Hold the tab check's first probe past the core client's 10 s reply
    // budget: no verdict can be obtained, and the fail-closed dialog is
    // what holds the close.
    proxy.arm("pane-info", PAST_REPLY_BUDGET);
    let stalled_at = Instant::now();
    assert!(!ws.close_current_tab(), "the close must not end the window");
    let took = stalled_at.elapsed();
    assert!(
        took < STALL / 2,
        "parking the tab close check blocked the event loop ({took:?})"
    );
    assert!(
        !ws.overlay_ui.close_confirmation_ui.is_visible(),
        "the verdict is pending: the unverified dialog waits for it"
    );

    // The worker's reply budget runs out against the held probe: the
    // check fails CLOSED — the unverified dialog holds the close, and
    // nothing is killed.
    quiesce(&mut ws);
    assert!(
        ws.overlay_ui.close_confirmation_ui.is_visible(),
        "a check that could not answer must hold the close for confirmation"
    );
    assert!(
        ws.overlay_ui.close_confirmation_ui.is_visible(),
        "a check that could not answer must hold the close for confirmation"
    );
    // Fail-closed either way: with every probe held past the budget the
    // dialog is the unverified one (""), but a sibling pane that answers
    // with the seeded job before the held probe's budget expires lands
    // the named verdict early. Both hold the close and kill nothing,
    // which is the invariant this test pins.
    let held_name = ws.overlay_ui.close_confirmation_ui.command_name();
    assert!(
        held_name.is_empty() || held_name == "sleep",
        "the dialog must be the fail-closed unverified one or name the seeded job, got {held_name:?}"
    );
    assert_eq!(
        daemon_window_count(&ws),
        2,
        "nothing is killed while the check is unanswered"
    );
    let _ = std::fs::remove_file(&daemon);
    let _ = std::fs::remove_file(&proxy_path);
}

/// The confirmed close of the session's LAST attached tab still takes the
/// last-tab gate (UX.md M1): "Close Anyway" on the running-job dialog
/// answers for the job, not for the session. The confirmed tab close used
/// to go straight to the immediate close, which for the only daemon window
/// is a `kill-window` that empties and deletes the session.
#[test]
fn confirming_a_job_on_the_last_attached_tab_still_asks_about_the_session() {
    let shells = ["bash", "zsh", "fish", "sh"].map(String::from).to_vec();
    let (mut ws, path) = attached_two_pane_state("mux-tabclose-last", shells);
    let target = ws.focused_mux_pane_from_native().expect("focused mux pane");
    if !daemon_reports_foreground(&ws, target) {
        eprintln!("old daemon (no pane-info cmd token): nothing to confirm on");
        let _ = std::fs::remove_file(&path);
        return;
    }
    send(&ws, &format!("send-keys -t %{target} -l 'sleep 100'"));
    send(&ws, &format!("send-keys -t %{target} Enter"));
    wait_for_foreground(&ws, target, "sleep");

    assert!(
        !ws.close_current_tab(),
        "the close must wait for the dialog"
    );
    // The deferred check's verdict lands through the drain (QA-015).
    quiesce(&mut ws);
    assert!(
        ws.overlay_ui.close_confirmation_ui.is_visible(),
        "the job is asked about first"
    );
    assert!(!ws.overlay_ui.mux_last_tab_ui.is_visible());

    ws.overlay_ui.close_confirmation_ui.hide();
    assert!(!ws.close_current_tab_confirmed());
    assert!(
        ws.overlay_ui.mux_last_tab_ui.is_visible(),
        "confirming the job must still ask before ending the session"
    );
    assert_eq!(
        daemon_window_count(&ws),
        1,
        "the session's only window survives"
    );
    let _ = std::fs::remove_file(&path);
}
