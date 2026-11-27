//! The par-mux daemon transport: a [`MuxSessionClient`] behind the
//! [`TmuxTransport`] seam, with the send worker and liveness tracking the
//! poll loop reports. Split from `mux.rs`, which owns the app wiring
//! (attach/detach lifecycle, input routing, client capability pushes).

use crate::LogErr;
use crate::app::tmux_handler::graphics_seed::graphics_seed_osc_bytes;
use crate::app::tmux_handler::tmux_state::{MuxJob, MuxJobResult, PaneSeedPayload, TmuxTransport};
use par_term_emu_core_rust::mux::MuxClient;
use par_term_mux::{MuxSessionClient, split_graphics_seed};
use par_term_tmux::TmuxPaneId;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{
    Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError, channel, sync_channel,
};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long an in-flight fire-and-forget send may stay unanswered before
/// the poll loop reports the daemon unresponsive. Must stay comfortably
/// under the toast deadline the hung-daemon card requires (1 s) and well
/// under the core client's 10 s reply timeout it exists to pre-empt.
const DAEMON_UNRESPONSIVE_AFTER: Duration = Duration::from_millis(800);

/// How long a reply-needing `send_command` waits for the send worker to
/// release the client before failing fast. A worker that holds the client
/// this long is itself stuck on a daemon reply — queueing behind it would
/// freeze the caller for the worker's remaining timeout.
const SEND_LOCK_WAIT: Duration = Duration::from_millis(250);

/// The error an inline send fails fast with when [`SEND_LOCK_WAIT`] runs
/// out. Nothing has been written to the daemon at that point.
pub(crate) const SEND_LOCK_BUSY: &str =
    "mux send worker still holds the client — daemon unresponsive?";

/// The fire-and-forget outbox depth. Bounded so a wedged daemon cannot
/// accrue an unbounded backlog (typing and paste chunks enqueue far faster
/// than a 10 s reply timeout drains); overflow drops commands and counts
/// them for the health event.
const OUTBOX_CAPACITY: usize = 512;

/// One unit of send-worker work: a fire-and-forget command, a
/// multi-command [`MuxJob`] whose result the event loop collects later, or
/// a single reply-needing command answered on a one-shot (QA-015).
enum WorkItem {
    Send(String),
    Job(MuxJob),
    Command {
        command: String,
        reply: Sender<io::Result<Vec<String>>>,
    },
}

/// The daemon transport: a par-mux client behind the [`TmuxTransport`]
/// seam. Interior mutability because the routing hooks that reach it
/// (`send_input_via_tmux`, `notify_tmux_of_resize`) hold `&WindowState`.
///
/// Sends split by need: commands whose reply nobody reads (keystrokes,
/// size pushes, pastes) are queued to the send worker, which alone waits
/// on daemon replies — the event loop never does. Reply-needing commands
/// queue as [`MuxJob::Query`] jobs whose completions the drain applies
/// (QA-015); the inline `send_command` under its bounded lock remains for
/// attach-time calls that run before the loop is interactive, and the
/// worker shares the client behind the same mutex, so replies stay
/// strictly ordered.
/// Discovery queries ([`MuxJob`]) also run on the worker; their results
/// wait in `job_results` for the event loop's drain.
pub(crate) struct MuxTransport {
    client: Arc<Mutex<MuxSessionClient>>,
    outbox: SyncSender<WorkItem>,
    health: Arc<MuxHealth>,
    job_results: Mutex<Receiver<MuxJobResult>>,
    /// Inline sends currently waiting for the client lock. A job yields to
    /// them before each of its commands (see [`run_job`]).
    inline_waiters: Arc<AtomicUsize>,
    /// The socket this client attached through, where
    /// [`TmuxTransport::query_bounded`] opens its own connection. `None`
    /// when the attach did not record one.
    socket: Option<PathBuf>,
}

impl MuxTransport {
    /// [`Self::new`] for a client attached through `socket`, so bounded
    /// queries can bypass this connection's command queue.
    pub(crate) fn with_socket(client: MuxSessionClient, socket: Option<PathBuf>) -> Self {
        Self {
            socket,
            ..Self::new(client)
        }
    }

    pub(crate) fn new(client: MuxSessionClient) -> Self {
        let client = Arc::new(Mutex::new(client));
        let health = Arc::new(MuxHealth::default());
        let inline_waiters = Arc::new(AtomicUsize::new(0));
        let (outbox, inbox) = sync_channel::<WorkItem>(OUTBOX_CAPACITY);
        let (results_tx, results_rx) = channel();
        spawn_send_worker(
            Arc::clone(&client),
            inbox,
            Arc::clone(&health),
            results_tx,
            Arc::clone(&inline_waiters),
        );
        Self {
            client,
            outbox,
            health,
            job_results: Mutex::new(results_rx),
            inline_waiters,
            socket: None,
        }
    }

    /// Connect to a daemon at `path`, spawning one when no live server
    /// owns it (losing the spawn race talks to the winner's daemon).
    /// Test entry: the app runtime reaches the daemon through
    /// [`Self::connect_or_spawn`] by session name; the wiring test binds
    /// an in-process server at an explicit path.
    #[cfg(test)]
    pub(crate) fn connect_or_spawn_at(path: &std::path::Path) -> io::Result<Self> {
        Ok(Self::with_socket(
            MuxSessionClient::connect_or_spawn_at(path)?,
            Some(path.to_path_buf()),
        ))
    }

    /// The socket this client attached through (for daemon-scoped resume
    /// watermarks that must not ride to a different daemon).
    pub(crate) fn socket(&self) -> Option<&Path> {
        self.socket.as_deref()
    }

    /// The wrapped client, locked. Callers run short command sequences
    /// (attach, resync, probes); the send worker interleaves between
    /// calls, never inside one, because each call releases its guard
    /// before the next borrows.
    pub(crate) fn client(&self) -> MutexGuard<'_, MuxSessionClient> {
        self.client
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Lock the client for an inline reply-needing send, giving up (and
    /// failing fast) once the send worker has held it past
    /// [`SEND_LOCK_WAIT`] — the queue-behind-a-hung-worker freeze guard.
    fn lock_for_send(&self) -> io::Result<MutexGuard<'_, MuxSessionClient>> {
        let deadline = Instant::now() + SEND_LOCK_WAIT;
        self.inline_waiters.fetch_add(1, Ordering::SeqCst);
        let _waiting = WaiterGuard(&self.inline_waiters);
        loop {
            match self.client.try_lock() {
                Ok(guard) => return Ok(guard),
                Err(std::sync::TryLockError::Poisoned(poisoned)) => {
                    return Ok(poisoned.into_inner());
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    if Instant::now() >= deadline {
                        return Err(io::Error::other(SEND_LOCK_BUSY));
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }
}

/// Decrements the inline-waiter count when an inline lock attempt ends,
/// whether it got the lock or gave up.
struct WaiterGuard<'a>(&'a AtomicUsize);

impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The send worker: the only thread that waits on a daemon reply for
/// fire-and-forget commands and discovery jobs. Each command still runs
/// the full `send` (write + reply wait), so reply blocks stay consumed and
/// paired in order — the queue changes WHERE the 10 s wait happens, never
/// the protocol. Exits when the transport drops and closes the outbox.
fn spawn_send_worker(
    client: Arc<Mutex<MuxSessionClient>>,
    inbox: Receiver<WorkItem>,
    health: Arc<MuxHealth>,
    results: Sender<MuxJobResult>,
    inline_waiters: Arc<AtomicUsize>,
) {
    std::thread::spawn(move || {
        let send = |command: &str| worker_send(&client, &health, command);
        let send_checked = |command: &str| worker_send_checked(&client, &health, command);
        // A job's commands are read-only queries, so letting an inline
        // send run between two of them reorders nothing that matters.
        // Without this yield the loop's 5 ms lock poll rarely lands in the
        // gap between two job commands, and a long job starves it past
        // SEND_LOCK_WAIT. The yield is bounded by the same wait: an inline
        // send gives up at that point anyway.
        let job_send = |command: &str| {
            let deadline = Instant::now() + SEND_LOCK_WAIT;
            while inline_waiters.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            send(command)
        };
        while let Ok(item) = inbox.recv() {
            match item {
                WorkItem::Send(command) => {
                    send(&command).warn_on_err("mux daemon command send");
                }
                WorkItem::Job(job) => {
                    if results
                        .send(run_job(job, &job_send, &|c: &str| send_checked(c)))
                        .is_err()
                    {
                        return;
                    }
                }
                WorkItem::Command { command, reply } => {
                    // The worker stays the only daemon-reply waiter (QA-015);
                    // a dropped receiver just means the caller gave up.
                    let _ = reply.send(send(&command));
                }
            }
        }
    });
}

/// One worker-side command. The client lock is held for this command only,
/// never across a job: the event loop's inline sends wait at most
/// `SEND_LOCK_WAIT`, so a job holding the lock between its commands would
/// make them fail for the job's whole duration.
fn worker_send(
    client: &Mutex<MuxSessionClient>,
    health: &MuxHealth,
    command: &str,
) -> io::Result<Vec<String>> {
    let mut client = client.lock().unwrap_or_else(|p| p.into_inner());
    health.send_started();
    let result = client.send(command);
    health.send_finished(&result);
    result
}

/// One checked worker send: the reply body plus its ok (`%end`) vs
/// error (`%error`) close.
type CheckedSend<'a> = &'a dyn Fn(&str) -> io::Result<(Vec<String>, bool)>;

/// Seed one pane's screen with graphics replay attached: `-G` when the
/// daemon accepts it, a plain re-seed when it rejects the flag (older
/// daemon), and an empty graphics section either way when the pane has
/// no placements. The re-encode to OSC bytes happens here, on the worker,
/// so the event loop only processes finished bytes.
fn seed_pane_with_graphics(
    send_checked: CheckedSend<'_>,
    send: &dyn Fn(&str) -> io::Result<Vec<String>>,
    pane: TmuxPaneId,
) -> io::Result<PaneSeedPayload> {
    match send_checked(&format!("refresh-client -t %{pane} -G")) {
        Ok((body, true)) => {
            let (screen, graphics) = split_graphics_seed(&body);
            Ok(PaneSeedPayload {
                screen,
                graphics_osc: graphics_seed_osc_bytes(&graphics),
            })
        }
        Ok((_, false)) | Err(_) => Ok(PaneSeedPayload {
            screen: send(&format!("refresh-client -t %{pane}"))?,
            graphics_osc: Vec::new(),
        }),
    }
}

/// Upload one local file into a daemon pane — the 0.69.0 native verbs:
/// `upload-begin <name> <total>` answers the staging id, `upload-chunk
/// <id> <base64>` streams 64 KiB pieces, `upload-commit -t <pane> <id>`
/// materializes the file and bracket-pastes its path into the pane.
/// Over-cap files and oversized names are refused here, before any wire
/// traffic; a failure aborts the staging and reports the failing step.
fn upload_file(
    send_checked: CheckedSend<'_>,
    pane: TmuxPaneId,
    path: &std::path::Path,
    file_name: &str,
) -> io::Result<String> {
    use base64::Engine as _;
    use par_term_emu_core_rust::mux::uploads::{
        MAX_UPLOAD_CHUNK_BYTES, MAX_UPLOAD_NAME_BYTES, MAX_UPLOAD_TOTAL_BYTES,
    };
    let abort = |id: u64| {
        send_checked(&format!("upload-abort {id}")).warn_on_err("mux upload abort send");
    };
    let name_bytes = file_name.len();
    if name_bytes > MAX_UPLOAD_NAME_BYTES {
        return Err(io::Error::other(format!(
            "file name is {name_bytes} bytes; the daemon caps names at {MAX_UPLOAD_NAME_BYTES}"
        )));
    }
    let meta = std::fs::metadata(path)
        .map_err(|e| io::Error::other(format!("cannot read {path:?}: {e}")))?;
    let total = meta.len();
    if total > MAX_UPLOAD_TOTAL_BYTES {
        return Err(io::Error::other(format!(
            "file is {total} bytes; the daemon caps uploads at {MAX_UPLOAD_TOTAL_BYTES}"
        )));
    }
    let data =
        std::fs::read(path).map_err(|e| io::Error::other(format!("cannot read {path:?}: {e}")))?;
    let begin_reply = send_checked(&format!(
        "upload-begin {} {total}",
        quote_shell_word(file_name)
    ))
    .map_err(|e| io::Error::other(format!("upload-begin failed: {e}")))?;
    let (body, ok) = begin_reply;
    if !ok {
        return Err(io::Error::other(format!(
            "daemon refused upload-begin: {}",
            body.join(" ")
        )));
    }
    let Some(id_str) = body.first() else {
        return Err(io::Error::other("upload-begin reply carried no id"));
    };
    let id: u64 = id_str
        .trim()
        .parse()
        .map_err(|_| io::Error::other(format!("upload-begin reply is not an id: {id_str:?}")))?;
    for (index, chunk) in data.chunks(MAX_UPLOAD_CHUNK_BYTES).enumerate() {
        let payload = base64::engine::general_purpose::STANDARD.encode(chunk);
        let reply = send_checked(&format!("upload-chunk {id} {payload}")).map_err(|e| {
            abort(id);
            io::Error::other(format!("upload-chunk {} failed: {e}", index + 1))
        })?;
        if !reply.1 {
            abort(id);
            return Err(io::Error::other(format!(
                "daemon refused chunk {}: {}",
                index + 1,
                reply.0.join(" ")
            )));
        }
    }
    let commit = send_checked(&format!("upload-commit -t %{pane} {id}")).map_err(|e| {
        abort(id);
        io::Error::other(format!("upload-commit failed: {e}"))
    })?;
    if !commit.1 {
        abort(id);
        return Err(io::Error::other(format!(
            "daemon refused upload-commit: {}",
            commit.0.join(" ")
        )));
    }
    commit
        .0
        .first()
        .cloned()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| io::Error::other("upload-commit reply carried no path"))
}

/// Quote one shell word for the wire (the daemon's `upload-begin` parser
/// splits shell words). Single-quote form; an embedded single quote
/// switches to the double-quoted form.
fn quote_shell_word(word: &str) -> String {
    if word.contains('\'') {
        format!("\"{word}\"")
    } else {
        format!("'{word}'")
    }
}

/// [`worker_send`] with the reply's ok (`%end`) vs error (`%error`)
/// closing — the discrimination the `-G` retry needs.
fn worker_send_checked(
    client: &Mutex<MuxSessionClient>,
    health: &MuxHealth,
    command: &str,
) -> io::Result<(Vec<String>, bool)> {
    let mut client = client.lock().unwrap_or_else(|p| p.into_inner());
    health.send_started();
    let result = client
        .send_checked(command)
        .map(|reply| (reply.body, reply.ok));
    health.send_finished_reply(&result);
    result
}

/// Run a [`MuxJob`] against `send` and package what it learned. Query
/// jobs are read-only; `UploadFile` is the deliberate exception — it
/// changes daemon state (staging, then a commit paste) and runs to
/// completion on this worker regardless, on the connection's lock held
/// per command only.
fn run_job(
    job: MuxJob,
    send: &dyn Fn(&str) -> io::Result<Vec<String>>,
    send_checked: CheckedSend<'_>,
) -> MuxJobResult {
    match job {
        MuxJob::Query { command, complete } => {
            // The worker stays the only daemon-reply waiter (QA-015): the
            // completion runs later, on the event loop, from the drained
            // result.
            MuxJobResult::Reply {
                result: send(&command),
                command,
                complete,
            }
        }
        MuxJob::UploadFile {
            pane,
            path,
            file_name,
        } => MuxJobResult::UploadFinished {
            path: path.clone(),
            result: upload_file(&send_checked, pane, &path, &file_name),
        },
        MuxJob::DiscoverWindow(window) => {
            let mut panes = Vec::new();
            if let Ok(listed) = send("list-panes") {
                for pane in listed
                    .iter()
                    .filter_map(|l| l.trim().strip_prefix('%')?.parse::<TmuxPaneId>().ok())
                {
                    if let Ok(info) = send(&format!("pane-info -t %{pane}"))
                        && let Some((w, size)) = info.first().and_then(|l| parse_pane_info(l))
                        && w == window
                    {
                        panes.push((pane, size));
                    }
                }
            }
            MuxJobResult::WindowPanes { window, panes }
        }
        MuxJob::SeedPanes(panes) => MuxJobResult::PaneSeeds(
            panes
                .into_iter()
                .map(|pane| {
                    let payload = seed_pane_with_graphics(&send_checked, &send, pane);
                    (pane, payload)
                })
                .collect(),
        ),
        MuxJob::PaneModes(panes) => MuxJobResult::PaneModes(
            panes
                .into_iter()
                .map(|pane| {
                    let advertised = send(&format!("pane-info -t %{pane}"))
                        .ok()
                        .and_then(|info| par_term_mux::pane_presence(&info, pane))
                        .and_then(|presence| presence.xterm_resize_reflow)
                        .unwrap_or(false);
                    (pane, advertised)
                })
                .collect(),
        ),
    }
}

/// Run one read-only `command` on a connection of its own to `socket`,
/// waiting at most `budget` for the reply. The attached connection's
/// replies arrive strictly in order, so a query there waits out whatever
/// command is already in flight and no queue priority can let it overtake;
/// a second connection is served by its own daemon thread. A query that
/// misses the budget is left to finish (or hit the core client's reply
/// timeout) on its worker thread, so the caller is never held past it.
fn side_query(socket: &Path, command: &str, budget: Duration) -> io::Result<Vec<String>> {
    let (tx, rx) = channel();
    let (socket, command) = (socket.to_path_buf(), command.to_string());
    std::thread::Builder::new()
        .name("mux-side-query".into())
        .spawn(move || {
            let reply = MuxClient::connect(&socket).and_then(|mut client| client.send(&command));
            let _ = tx.send(reply);
        })?;
    match rx.recv_timeout(budget) {
        Ok(reply) => reply,
        Err(RecvTimeoutError::Timeout) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("no reply within {} ms", budget.as_millis()),
        )),
        Err(RecvTimeoutError::Disconnected) => Err(io::Error::other("query thread died")),
    }
}

/// The window a `pane-info` reply (`%N @W COLSxROWS [cmd=…]`) places the
/// pane in, with the pane's grid size.
pub(super) fn parse_pane_info(line: &str) -> Option<(par_term_tmux::TmuxWindowId, (u16, u16))> {
    let mut fields = line.split_whitespace().skip(1);
    let window = fields.next()?.strip_prefix('@')?.parse().ok()?;
    let (cols, rows) = fields.next()?.split_once('x')?;
    Some((window, (cols.parse().ok()?, rows.parse().ok()?)))
}

/// Daemon liveness as the poll loop needs it: whether the send currently
/// in flight has gone unanswered past the threshold (or the worker saw a
/// reply timeout), with per-episode toast dedup so the signal fires once
/// per hang and once per recovery — never per frame.
#[derive(Default)]
pub(crate) struct MuxHealth {
    state: Mutex<MuxHealthState>,
}

#[derive(Default)]
struct MuxHealthState {
    /// When the worker started the send still in flight, if one is.
    started: Option<Instant>,
    /// The last finished send timed out (any success clears it).
    timed_out: bool,
    /// A toast is already on screen for this episode.
    toast_shown: bool,
    /// Commands dropped because the outbox was full.
    dropped: u64,
}

/// The transition [`MuxHealth::poll_event`] reports.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DaemonHealthSignal {
    Unresponsive,
    Recovered,
}

impl MuxHealth {
    /// Worker hook: a send just left the event loop toward the daemon.
    pub(crate) fn send_started(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.started = Some(Instant::now());
    }

    /// Worker hook: the send completed. A timeout marks the daemon
    /// unresponsive until some later send succeeds; anything else (reply
    /// or non-timeout error) proves liveness.
    pub(crate) fn send_finished(&self, result: &io::Result<Vec<String>>) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.started = None;
        state.timed_out = matches!(
            result,
            Err(e) if e.kind() == io::ErrorKind::TimedOut
        );
    }

    /// [`MuxHealth::send_finished`] for the checked form: the same
    /// liveness bookkeeping, keyed on the transport result only (an
    /// `%error` closing is a live daemon's answer).
    pub(crate) fn send_finished_reply(&self, result: &io::Result<(Vec<String>, bool)>) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.started = None;
        state.timed_out = matches!(
            result,
            Err(e) if e.kind() == io::ErrorKind::TimedOut
        );
    }

    /// Outbox overflow bookkeeping for the unresponsive toast.
    pub(crate) fn count_dropped(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.dropped += 1;
    }

    /// The poll-loop view: `Some(Unresponsive)` on the first frame a send
    /// has been unanswered past `threshold` (or a timeout was observed),
    /// `Some(Recovered)` on the first frame a flagged daemon answers
    /// again, `None` otherwise.
    pub(crate) fn poll_event(&self, threshold: Duration) -> Option<DaemonHealthSignal> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let hung = state.timed_out
            || state
                .started
                .is_some_and(|started| started.elapsed() >= threshold);
        match (hung, state.toast_shown) {
            (true, false) => {
                state.toast_shown = true;
                Some(DaemonHealthSignal::Unresponsive)
            }
            (false, true) => {
                state.toast_shown = false;
                Some(DaemonHealthSignal::Recovered)
            }
            _ => None,
        }
    }
}

impl TmuxTransport for MuxTransport {
    fn drain(
        &self,
    ) -> (
        Vec<par_term_emu_core_rust::tmux_control::TmuxNotification>,
        bool,
    ) {
        // A worker send mid-reply-wait holds the lock; that is exactly the
        // hung case, where no notifications exist to drain anyway. Skip
        // the poll rather than queue behind it on the event loop.
        let Ok(mut client) = self.client.try_lock() else {
            return (Vec::new(), false);
        };
        client.drain_core_notifications()
    }

    fn send_command(&self, command: &str) -> io::Result<Vec<String>> {
        let mut client = self.lock_for_send()?;
        client.send(command)
    }

    fn send_command_checked(&self, command: &str) -> io::Result<(Vec<String>, bool)> {
        let mut client = self.lock_for_send()?;
        let reply = client.send_checked(command)?;
        Ok((reply.body, reply.ok))
    }

    fn query_bounded(&self, command: &str, budget: Duration) -> io::Result<Vec<String>> {
        let Some(socket) = &self.socket else {
            return self.send_command(command);
        };
        match side_query(socket, command, budget) {
            // A daemon that missed the budget would hold the attached
            // connection at least as long: no fallback there.
            Err(e) if e.kind() == io::ErrorKind::TimedOut => Err(e),
            // The socket stopped leading to this daemon (a legacy-path
            // attach, a socket file removed under a live daemon): the
            // attached connection may still answer.
            Err(e) => {
                log::warn!(
                    "par-mux: query on {} failed ({e}), using the attached connection",
                    socket.display()
                );
                self.send_command(command)
            }
            reply => reply,
        }
    }

    fn send_command_no_wait(&self, command: &str) -> io::Result<()> {
        match self.outbox.try_send(WorkItem::Send(command.to_string())) {
            Ok(()) => Ok(()),
            // A full outbox means the daemon wedged while input kept
            // arriving: drop the command (the unresponsive toast says why)
            // rather than block the event loop or grow without bound.
            Err(TrySendError::Full(_)) => {
                self.health.count_dropped();
                Ok(())
            }
            Err(TrySendError::Disconnected(_)) => {
                Err(io::Error::other("mux send worker disconnected"))
            }
        }
    }

    fn send_command_deferred(
        &self,
        command: &str,
    ) -> io::Result<std::sync::mpsc::Receiver<io::Result<Vec<String>>>> {
        let (reply_tx, reply_rx) = channel();
        match self.outbox.try_send(WorkItem::Command {
            command: command.to_string(),
            reply: reply_tx,
        }) {
            Ok(()) => Ok(reply_rx),
            // Full outbox or gone worker: refuse rather than fall back
            // inline — a caller that queues (QA-015 semantics) treats an
            // error as "keep the current state", so never waits inline.
            Err(_) => Err(io::Error::other("mux send worker not accepting commands")),
        }
    }

    fn daemon_health_event(&self) -> Option<String> {
        let dropped = self
            .health
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .dropped;
        self.health
            .poll_event(DAEMON_UNRESPONSIVE_AFTER)
            .map(|signal| match signal {
                DaemonHealthSignal::Unresponsive => {
                    if dropped > 0 {
                        format!(
                            "par-mux daemon not responding — input dropped ({dropped} commands)"
                        )
                    } else {
                        "par-mux daemon not responding — input queued until it recovers".into()
                    }
                }
                DaemonHealthSignal::Recovered => "par-mux daemon responding again".into(),
            })
    }

    fn submit_job(&self, job: MuxJob) -> Result<(), MuxJob> {
        match self.outbox.try_send(WorkItem::Job(job)) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(WorkItem::Job(job))) => Err(job),
            Err(TrySendError::Disconnected(WorkItem::Job(job))) => Err(job),
            // The outbox carries Send, Command, and Job items; this
            // submission is a Job.
            Err(_) => unreachable!("submit_job enqueues only Job items"),
        }
    }

    fn take_job_results(&self) -> Vec<MuxJobResult> {
        let rx = self
            .job_results
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        rx.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::mux::tests::{connect, socket_path, spawn_daemon};
    use crate::app::tmux_handler::tmux_state::{MuxJob, MuxJobResult, TmuxTransport};

    /// Inline reply-needing sends must not wait out a whole off-loop job.
    /// A job's commands run back to back on the worker; without priority
    /// the event loop's bounded lock wait (`SEND_LOCK_WAIT`) rarely lands
    /// in the gap between two of them, and the send fails as if the daemon
    /// were hung — which silently skips the close-confirm `pane-info` probe
    /// and fails a split made right after a new window arrives.
    ///
    /// Under load a single in-flight job command can itself outlast
    /// `SEND_LOCK_WAIT` (nothing interrupts a started command), so a send
    /// may fail fast and be retried — a few times, not without bound. The
    /// sends are spaced so the worker resumes the job between them: each
    /// send must overtake a running job on its own, which a worker that
    /// never yields lets one through only by luck, so it exhausts the
    /// budget. Back to back, a send that won the lock would keep winning
    /// while the worker sits parked, and the test would stop discriminating.
    /// All 40 sends must also land while the 200 000-command job is still
    /// running.
    #[test]
    fn inline_sends_overtake_a_long_off_loop_job() {
        use super::super::mux_test_seams::wait_until;
        use super::SEND_LOCK_BUSY;
        /// Fail-fast retries allowed across all 40 sends.
        const BUSY_BUDGET: usize = 10;
        let path = socket_path("job-priority");
        spawn_daemon(&path);
        let transport = connect(&path);
        transport
            .send_command("list-sessions")
            .expect("the daemon answers before the job starts");
        // Far longer than SEND_LOCK_WAIT even on a fast machine: each
        // command is a full daemon round-trip.
        assert!(
            transport
                .submit_job(MuxJob::SeedPanes(vec![0; 200_000]))
                .is_ok()
        );
        // The sends must compete with a RUNNING job, or they prove nothing.
        wait_until("the job's first command is in flight", || {
            transport
                .health
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .started
                .is_some()
        });
        let started = std::time::Instant::now();
        let mut busy = 0;
        for i in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            loop {
                match transport.send_command("list-sessions") {
                    Ok(_) => break,
                    Err(e) if e.to_string() == SEND_LOCK_BUSY && busy < BUSY_BUDGET => busy += 1,
                    Err(e) => panic!(
                        "inline send {i} starved behind the job after {busy} fail-fast \
                         retries: {e}"
                    ),
                }
            }
        }
        assert!(
            transport.take_job_results().is_empty(),
            "the job must still be running, or the test proves nothing (took {:?})",
            started.elapsed()
        );
        let _ = std::fs::remove_file(&path);
    }

    /// A pane upload runs the full verb chain on the worker and reports
    /// the daemon's materialized path — the engine behind drop-on-pane,
    /// verified end to end against the real daemon: the file lands where
    /// the commit says, and the pane receives the path paste.
    #[test]
    fn upload_file_job_materializes_and_pastes_the_path() {
        use super::super::mux_test_seams::DAEMON_DEADLINE;
        let path = socket_path("upload-e2e");
        spawn_daemon(&path);
        let transport = connect(&path);
        transport
            .send_command("new-session -s up")
            .expect("new-session");

        let file = std::env::temp_dir().join("par-term-upload-e2e.txt");
        std::fs::write(&file, b"upload body").expect("write fixture");
        assert!(
            transport
                .submit_job(MuxJob::UploadFile {
                    pane: 0,
                    path: file.clone(),
                    file_name: "uploaded-body.txt".to_string(),
                })
                .is_ok(),
            "the worker accepted the upload job"
        );

        // The result lands through the job-results channel.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let landed = loop {
            if let Some(found) = transport
                .take_job_results()
                .into_iter()
                .find_map(|r| match r {
                    MuxJobResult::UploadFinished { path, result } => Some((path, result)),
                    _ => None,
                })
            {
                break found;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the upload result never landed"
            );
            std::thread::sleep(std::time::Duration::from_millis(25));
        };
        let (job_path, result) = landed;
        assert_eq!(job_path, file, "the result names the uploaded file");
        let materialized = result.expect("the upload finished ok");
        assert!(
            std::path::Path::new(&materialized).exists(),
            "the daemon materialized the file at {materialized}"
        );

        // The commit pasted the materialized path into the pane: the
        // shell's next prompt line carries it. The echo can lag the paste
        // by seconds on a slow runner, so poll the pane screen instead of
        // capturing once.
        let paste_deadline = std::time::Instant::now() + DAEMON_DEADLINE;
        loop {
            let screen = transport
                .send_command("capture-pane -t %0 -p")
                .unwrap_or_default();
            if screen.iter().any(|l| l.contains("uploaded-body.txt")) {
                break;
            }
            assert!(
                std::time::Instant::now() < paste_deadline,
                "the commit pasted the materialized path into the pane: {screen:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(25));
        }

        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_file(&path);
    }

    /// QA-015: a reply-needing command queued with
    /// `send_command_deferred` runs on the send worker — the caller gets a
    /// one-shot receiver and the event loop thread never waits on the
    /// daemon for the reply.
    #[test]
    fn deferred_command_answers_on_the_worker() {
        use super::super::mux_test_seams::DAEMON_DEADLINE;
        let path = socket_path("deferred-command");
        spawn_daemon(&path);
        let transport = connect(&path);
        transport
            .send_command("new-session -s dq")
            .expect("new-session");

        let rx = transport
            .send_command_deferred("list-sessions")
            .expect("the worker accepted the deferred command");
        let deadline = std::time::Instant::now() + DAEMON_DEADLINE;
        let reply = loop {
            match rx.try_recv() {
                Ok(result) => break result.expect("the worker's list-sessions reply is ok"),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "the deferred reply never landed"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    panic!("the worker dropped the reply channel before answering")
                }
            }
        };
        assert!(
            reply
                .iter()
                .any(|line| par_term_mux::parse_session_row(line).is_ok_and(|s| s.id == 0)),
            "the deferred reply carries the session roster: {reply:?}"
        );

        let _ = std::fs::remove_file(&path);
    }
}
