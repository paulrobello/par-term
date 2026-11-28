//! Shared test seams for par-mux tests outside this module: a window
//! attached to an in-process daemon with N mapped daemon tabs, and the
//! condition waits every daemon-driven test uses.
//!
//! Daemon-driven tests wait on observable state, never on the clock: a
//! loaded machine (full-suite runs beside other builds) stretches every
//! daemon round-trip and shell start, so a wall-clock window that is ample
//! idle fails at random under load. The deadline below exists only to fail
//! a genuinely hung daemon.

use super::mux::tests::{manners_state, socket_path, spawn_daemon};
use super::mux_transport::SEND_LOCK_BUSY;
use crate::app::tmux_handler::tmux_state::{MuxJob, MuxJobResult, TmuxTransport};
use crate::app::window_state::WindowState;
use par_term_emu_core_rust::mux::MuxClient;
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};

/// How long a daemon-driven wait may take before the test fails. Generous
/// on purpose: it bounds a hung daemon, not a slow one. Sized for a cold
/// CI runner (Linux x86_64 leg exhausted 60s on the workspace E2E test
/// while the local 10/10-at-load-400 benchmark passed), not for this
/// machine.
pub(crate) const DAEMON_DEADLINE: Duration = Duration::from_secs(180);

/// The pane-identity env keys (`PAR_MUX_ENV`, `PAR_MUX_SOCKET`) are
/// process-global, and the flow tests' helpers write them in parallel test
/// threads. Production code reads them at attach-issue time, so a by-name
/// attach issued inside a write window dials the foreign socket the window
/// set instead of scanning its own directory — installs on the wrong
/// daemon or fails against a dead one. Env-reading tests hold
/// [`pane_env_read`] for their duration; every write window takes
/// [`pane_env_write`] and queues behind them. No test holds the read guard
/// while calling an env-writing helper (that nesting would deadlock), and
/// both sides read the env only through production code, which takes no
/// lock.
static PANE_ENV_LOCK: RwLock<()> = RwLock::new(());

/// Keep the pane-identity env stable for an env-reading test's duration.
/// See [`PANE_ENV_LOCK`].
pub(crate) fn pane_env_read() -> RwLockReadGuard<'static, ()> {
    PANE_ENV_LOCK.read().unwrap_or_else(|e| e.into_inner())
}

/// Keep the pane-identity env exclusive for the span of a helper's write +
/// restore. See [`PANE_ENV_LOCK`].
pub(crate) fn pane_env_write() -> RwLockWriteGuard<'static, ()> {
    PANE_ENV_LOCK.write().unwrap_or_else(|e| e.into_inner())
}

/// Poll `cond` until it holds or [`DAEMON_DEADLINE`] passes; returns
/// whether it held. Callers that dump state on failure assert on this.
pub(crate) fn poll_until(mut cond: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + DAEMON_DEADLINE;
    loop {
        if cond() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Drive the notifications upkeep each tick while waiting, bounded by
/// `secs`, and return whether `done` held in time — [`wait_until`]'s
/// pumping without its assert, so a caller can retry the operation that
/// feeds `done` between attempts.
pub(crate) fn try_pump(
    ws: &mut WindowState,
    secs: u64,
    done: impl Fn(&WindowState) -> bool,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if done(ws) {
            return true;
        }
        ws.check_tmux_notifications();
        if done(ws) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// [`poll_until`], failing the test with `what` at the deadline.
pub(crate) fn wait_until(what: &str, cond: impl FnMut() -> bool) {
    assert!(
        poll_until(cond),
        "{what}: not observed within {DAEMON_DEADLINE:?}"
    );
}

/// Inline sends that ride out the transport's lock-busy fail-fast.
pub(crate) trait SettledSend {
    /// `send_command`, retried while (and only while) it fails with
    /// [`SEND_LOCK_BUSY`]: that error is returned before anything is
    /// written, so a retry cannot repeat a command. Every other error,
    /// and a worker still busy at [`DAEMON_DEADLINE`], is returned.
    fn send_settled(&self, command: &str) -> std::io::Result<Vec<String>>;

    /// Read-only query variant for poll-loop probes; see the impl.
    fn query_settled(&self, command: &str) -> std::io::Result<Vec<String>>;
}

impl<T: TmuxTransport + ?Sized> SettledSend for T {
    fn send_settled(&self, command: &str) -> std::io::Result<Vec<String>> {
        let mut result = None;
        poll_until(|| match self.send_command(command) {
            Err(e) if e.to_string() == SEND_LOCK_BUSY => {
                result = Some(Err(e));
                false
            }
            other => {
                result = Some(other);
                true
            }
        });
        result.expect("polled at least once")
    }

    /// Read-only daemon query for use as a poll-loop probe. Unlike
    /// [`Self::send_settled`], it also rides out the core client's fixed
    /// 10 s reply budget: one round-trip that slow on a loaded machine is
    /// "not yet", not a lost message, so re-issuing cannot mask one (the
    /// query has no side effect, and a late reply to a re-issued probe is
    /// indistinguishable from the fresh one — reply blocks stay consumed
    /// and paired in order). Any non-transient error (a dead daemon)
    /// returns immediately; a query that never answers keeps returning the
    /// transient error until the deadline, where the caller's own
    /// assertion is the teeth.
    fn query_settled(&self, command: &str) -> std::io::Result<Vec<String>> {
        let deadline = Instant::now() + DAEMON_DEADLINE;
        loop {
            match self.send_command(command) {
                Err(e)
                    if e.to_string() == SEND_LOCK_BUSY
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    if Instant::now() >= deadline {
                        return Err(e);
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                other => return other,
            }
        }
    }
}

/// Drive `poll_mux_attach` until the transport is installed, re-arming a
/// fresh pending attach whenever an attempt settles without installing,
/// then keep polling.
///
/// Each `poll_mux_attach` call is one-shot by design, and every round-trip
/// of its attach sequence rides the core client's fixed 10 s reply budget;
/// on a loaded machine one of them can blow that budget, failing an
/// install that nothing is wrong with. The attach itself is repeatable
/// (create_or_attach reattaches) and every attempt connects a fresh
/// client, so a timed-out attempt's late replies cannot poison the next
/// one. A daemon that never installs still fails [`wait_until`]'s assert
/// at the deadline.
pub(crate) fn attach_until_installed(
    ws: &mut WindowState,
    mut arm: impl FnMut() -> super::mux::MuxAttachPending,
    socket: &std::path::Path,
) {
    wait_until("attach installs", || {
        if ws.tmux_state.transport.is_none() && ws.tmux_state.mux_attach_pending.is_none() {
            // What every production attach records: the socket it
            // connects through.
            ws.tmux_state.mux_attach_socket = Some(socket.to_path_buf());
            ws.tmux_state.mux_attach_pending = Some(arm());
        }
        ws.poll_mux_attach();
        ws.tmux_state.transport.is_some()
    });
}

/// Wait until the transport's send worker is idle. Production actions that
/// send inline (split, the close-confirm probe, rename, new-window, kill)
/// fail fast while the worker still runs queued discovery, seeds, or
/// fire-and-forget sends, so a test settles the worker before one.
///
/// Off-loop jobs in flight are pumped to completion first (only then: a
/// pump also applies pending layouts, which a caller may not want yet); an
/// empty seed job then goes through the worker's FIFO behind every queued
/// send as a barrier. Its result is taken directly — the pump would
/// consume it — which is safe because no other job is in flight by then.
pub(crate) fn quiesce(ws: &mut WindowState) {
    wait_until("off-loop mux jobs land", || {
        !ws.tmux_state.mux_jobs_in_flight() || {
            ws.check_mux_notifications();
            !ws.tmux_state.mux_jobs_in_flight()
        }
    });
    drain_send_worker(ws.tmux_state.transport.as_deref().expect("transport"));
}

/// Wait until every command queued on `transport`'s send worker has been
/// answered: an empty seed job queued now completes only after them. The
/// caller must have no other job in flight (its result would be taken).
pub(crate) fn drain_send_worker(transport: &dyn TmuxTransport) {
    assert!(
        transport.submit_job(MuxJob::SeedPanes(Vec::new())).is_ok(),
        "the barrier job is queued"
    );
    let mut results = Vec::new();
    wait_until("the send worker drains its queue", || {
        results.extend(transport.take_job_results());
        results
            .iter()
            .any(|result| matches!(result, MuxJobResult::PaneSeeds(seeds) if seeds.is_empty()))
    });
    // ENH-045: layout adoption queues a fire-once PaneModes probe per new
    // pane, and its result can land in the same take as the barrier (the
    // probe ran FIFO ahead of it) or trail it in the channel (an earlier
    // take may return it before the barrier arrives). QA-015 deferred
    // replies are the same class: their completions run on the event loop,
    // not here, and a reply can trail the barrier in the channel. Both
    // carry no barrier relevance, so partition them out; everything else
    // still fails the only-the-barrier assertion.
    let (irrelevant, barrier_results): (Vec<_>, Vec<_>) = results.into_iter().partition(|result| {
        matches!(
            result,
            MuxJobResult::PaneModes(_) | MuxJobResult::Reply { .. }
        )
    });
    assert!(
        matches!(barrier_results.as_slice(), [MuxJobResult::PaneSeeds(seeds)] if seeds.is_empty()),
        "only the barrier was in flight ({} irrelevant + {} other results)",
        irrelevant.len(),
        barrier_results.len()
    );
}

/// Attach a fresh window to a new in-process daemon and open `tabs` daemon
/// windows, pumping until every one is a mapped tab. Returns the window and
/// the daemon's socket (remove it when done).
pub(crate) fn attached_window_with_tabs(
    tag: &str,
    tabs: usize,
) -> (WindowState, std::path::PathBuf) {
    let path = socket_path(tag);
    spawn_daemon(&path);
    let mut ws = manners_state();
    attach_until_installed(
        &mut ws,
        || {
            let core = MuxClient::connect(&path).expect("connect");
            let (tx, rx) = std::sync::mpsc::channel();
            tx.send(Ok(core)).unwrap();
            drop(tx);
            super::mux::MuxAttachPending {
                name: tag.to_string(),
                rx,
            }
        },
        &path,
    );
    for _ in 1..tabs {
        ws.tmux_state
            .transport
            .as_ref()
            .expect("transport")
            .send_settled("new-window")
            .expect("new-window");
    }
    wait_until("tabs mapped", || {
        if let Some(t) = ws.tmux_state.transport.as_ref() {
            for pane in 0..tabs as u64 {
                let _ = t.send_command_no_wait(&format!("refresh-client -t %{pane} -C 80x24"));
            }
        }
        ws.check_tmux_notifications();
        ws.tab_manager.tab_count() >= tabs && ws.tmux_state.tmux_pane_owners.len() >= tabs
    });
    quiesce(&mut ws);
    (ws, path)
}
