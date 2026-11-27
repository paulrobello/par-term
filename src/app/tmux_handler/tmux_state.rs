//! tmux integration state for a window.
//!
//! Groups the fields that manage tmux control-mode connectivity: the session
//! handle, sync manager, pane-ID mappings, and prefix-key state machine.

use crate::pane::PaneId;
use crate::tab::TabId;
use crate::tmux::{PrefixKey, TmuxPaneId, TmuxSession, TmuxSync};

/// A control-mode transport: where notifications come from and where
/// commands go.
///
/// The gateway implementation is the `tmux -CC` process behind the gateway
/// tab's PTY (written directly by the gateway session); the par-mux
/// implementation (`mux` feature, `notifications::mux`) drives a par-mux
/// daemon client. Both speak the same core notification type, which is
/// what keeps the `notifications/` consumers transport-agnostic.
#[cfg_attr(not(feature = "mux"), allow(dead_code))]
pub(crate) trait TmuxTransport {
    /// Drain pending core notifications. The flag is set when the source
    /// died without a graceful `%exit` (daemon killed abruptly) — callers
    /// surface that as `SessionEnded`.
    fn drain(
        &self,
    ) -> (
        Vec<par_term_emu_core_rust::tmux_control::TmuxNotification>,
        bool,
    );
    /// Run one control-mode command, returning the reply block body.
    fn send_command(&self, command: &str) -> std::io::Result<Vec<String>>;
    /// Fire-and-forget form of [`TmuxTransport::send_command`] for
    /// commands whose reply the caller never reads (keystrokes, size
    /// pushes, pastes). The default runs the synchronous call; the par-mux
    /// transport queues on its send worker so a hung daemon cannot stall
    /// the event loop waiting for a reply.
    fn send_command_no_wait(&self, command: &str) -> std::io::Result<()> {
        self.send_command(command).map(|_| ())
    }
    /// Queue a reply-needing command to run off the event loop (QA-015):
    /// the reply arrives on the returned one-shot receiver, which the
    /// caller polls in a later drain — the event loop thread never waits
    /// on the daemon for it. The default runs the command inline now and
    /// hands back the already-filled receiver, so transports without a
    /// send worker still answer.
    fn send_command_deferred(
        &self,
        command: &str,
    ) -> std::io::Result<std::sync::mpsc::Receiver<std::io::Result<Vec<String>>>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(self.send_command(command));
        Ok(rx)
    }
    /// A daemon-liveness transition to surface as a toast: `Some(message)`
    /// when the daemon just became unresponsive (or just recovered);
    /// `None` every other frame, and always for transports without a
    /// daemon behind them.
    fn daemon_health_event(&self) -> Option<String> {
        None
    }
    /// Queue `job` to run off the event loop; its result comes back through
    /// [`TmuxTransport::take_job_results`]. `Err(job)` hands the job back
    /// when the transport has no worker to run it (test doubles, a worker
    /// already gone, a full queue) — the caller skips the work, and a
    /// caller carrying a completion surfaces the refusal instead.
    #[cfg(feature = "mux")]
    fn submit_job(&self, job: MuxJob) -> Result<(), MuxJob> {
        Err(job)
    }
    /// Results of jobs finished since the last call, in completion order.
    #[cfg(feature = "mux")]
    fn take_job_results(&self) -> Vec<MuxJobResult> {
        Vec::new()
    }
}

/// Daemon round-trips the par-mux send worker runs off the event loop —
/// the queries a window that appeared mid-session needs before its panes
/// can map and show their screens. A hung daemon holds each for the core
/// client's reply timeout, which must never land on the winit thread.
#[cfg(feature = "mux")]
pub(crate) enum MuxJob {
    /// `list-panes` + one `pane-info` per pane: which panes `window` holds.
    DiscoverWindow(crate::tmux::TmuxWindowId),
    /// One `refresh-client -t %N` per pane: each pane's current screen.
    SeedPanes(Vec<TmuxPaneId>),
    /// `pane-info` probes per pane: which run xterm-style resize reflow
    /// (ENH-045). Fire-once per pane per session (guarded by
    /// `mux_reflow_probed`), submitted at layout adoption so a mirror
    /// learns its daemon's reflow mode before or shortly after its first
    /// resize.
    PaneModes(Vec<TmuxPaneId>),
    /// Upload a local file into a daemon pane: `upload-begin`/`chunk`/
    /// `commit` on the worker, the materialized path bracket-pasted into
    /// `pane` at commit. `file_name` is the bare name the daemon stages
    /// under; `path` is the local file to read.
    UploadFile {
        pane: TmuxPaneId,
        path: std::path::PathBuf,
        file_name: String,
    },
    /// One reply-needing command whose reply a drain-side completion
    /// applies (QA-015): the worker runs the query and waits out the
    /// daemon's reply — the event loop never does. The completion runs on
    /// the event loop when the drained result lands, even on a quiet
    /// connection.
    Query {
        command: String,
        complete: DeferredMuxCompletion,
    },
    /// One reply-needing command whose reply the worker also discriminates
    /// (`%end` vs `%error`, QA-015): the checked form `adopt-pane` needs.
    /// Same off-loop contract as [`MuxJob::Query`].
    CheckedQuery {
        command: String,
        complete: CheckedMuxCompletion,
    },
}

/// A [`MuxJob::CheckedQuery`] completion: the reply body plus its ok
/// (`%end`) vs error (`%error`) close, applied on the event loop.
#[cfg(feature = "mux")]
pub(crate) type CheckedMuxCompletion = Box<
    dyn FnOnce(&mut crate::app::window_state::WindowState, &std::io::Result<(Vec<String>, bool)>)
        + Send,
>;

/// The close-confirmation target a deferred running-job check (QA-015)
/// parked: the dialog (or the confirmed close) its verdict lands on.
#[cfg(feature = "mux")]
pub(crate) enum MuxCloseCheckTarget {
    /// The focused pane's close (`Cmd+Shift+W` shape).
    Pane {
        tab_id: crate::tab::TabId,
        pane_id: crate::pane::PaneId,
        tab_title: String,
    },
    /// The active tab's close (`Cmd+W` shape).
    Tab,
}

/// A parked deferred running-job check (QA-015): the panes still to ask
/// (one `pane-info` query each, chained through the drain), the first
/// foreground job found, and the target the verdict lands on.
#[cfg(feature = "mux")]
pub(crate) struct MuxCloseCheckPending {
    pub(crate) target: MuxCloseCheckTarget,
    pub(crate) remaining: std::collections::VecDeque<u64>,
    pub(crate) found: Option<String>,
}

/// A foreign-daemon picker verb's completion: the mapped reply (an
/// `%error` body is the error string, anything else the reply body),
/// applied on the event loop.
#[cfg(feature = "mux")]
pub(crate) type ForeignMuxCompletion = Box<
    dyn FnOnce(&mut crate::app::window_state::WindowState, &Result<Vec<String>, String>) + Send,
>;

/// One deferred foreign-daemon picker-verb reply (QA-015): the mapped
/// `connect`+`send` result and the completion that applies it on
/// the event loop.
#[cfg(feature = "mux")]
pub(crate) struct PendingForeignMuxReply {
    pub(crate) reply: std::sync::mpsc::Receiver<Result<Vec<String>, String>>,
    pub(crate) complete: ForeignMuxCompletion,
}

/// Why an unattached window began the default-session attach behind the
/// `use_mux_by_default` flip (UX criterion: new tabs default to mux). A
/// `NewTab` attach that succeeds replaces the untouched local first tab
/// with the session's first daemon window; a failed attach leaves it a
/// local shell. `Restore` owns no replacement beyond the restore
/// placeholder's existing close-on-window-add.
#[cfg(feature = "mux")]
pub(crate) enum MuxDefaultTabOrigin {
    /// A new-tab request (Cmd+T) began the attach.
    NewTab,
    /// Session restore began the attach for a saved local window.
    Restore,
}

/// The par-mux session name the mux-by-default flip routes through —
/// par-term's one-daemon-per-session convention gives it its own daemon,
/// shared by every window that takes the default.
#[cfg(feature = "mux")]
pub(crate) const DEFAULT_MUX_SESSION: &str = "main";

/// What a [`MuxJob`] learned, applied on the event loop.
#[cfg(feature = "mux")]
pub(crate) enum MuxJobResult {
    /// The window's panes with their grid sizes, in daemon order.
    WindowPanes {
        window: crate::tmux::TmuxWindowId,
        panes: Vec<(TmuxPaneId, (u16, u16))>,
    },
    /// Each pane's `refresh-client` reply: screen lines plus graphics
    /// placements re-encoded as synthetic OSC bytes (empty without `-G`
    /// support or placements).
    PaneSeeds(Vec<(TmuxPaneId, std::io::Result<PaneSeedPayload>)>),
    /// Each pane's xterm-resize-reflow advertisement from `pane-info`:
    /// `(pane, advertised)` for every pane asked about. A pane that was
    /// never advertised reports `false` — absence of the token is the
    /// daemon-off default, so both sides agree mirrors stay legacy.
    PaneModes(Vec<(TmuxPaneId, bool)>),
    /// A pane upload settled: the materialized path in the pane (the
    /// commit reply) on success, the failing step's error otherwise.
    UploadFinished {
        path: std::path::PathBuf,
        result: std::io::Result<String>,
    },
    /// A deferred query's reply (QA-015), handed to its completion on the
    /// event loop by the drain's job-result applier.
    Reply {
        command: String,
        complete: DeferredMuxCompletion,
        result: std::io::Result<Vec<String>>,
    },
    /// A deferred checked query's discriminated reply (QA-015): the body
    /// plus its ok (`%end`) vs error (`%error`) close.
    CheckedReply {
        command: String,
        complete: CheckedMuxCompletion,
        result: std::io::Result<(Vec<String>, bool)>,
    },
}

#[cfg(feature = "mux")]
pub(crate) type DeferredMuxCompletion = Box<
    dyn FnOnce(&mut crate::app::window_state::WindowState, &std::io::Result<Vec<String>>) + Send,
>;

/// One pane's landed `refresh-client` seed: the screen part as reply
/// lines, and the seed's graphics placements re-encoded as synthetic OSC
/// bytes (empty for an older daemon or a pane without graphics).
#[cfg(feature = "mux")]
pub(crate) struct PaneSeedPayload {
    pub(crate) screen: Vec<String>,
    pub(crate) graphics_osc: Vec<u8>,
}

/// A delayed mux paste in flight: the chunks still to send (each line
/// already ends in `\r`; the bracketed end sequence trails the last
/// chunk), the per-chunk delay, and when the next chunk is due. The
/// daemon-side analogue of `TerminalManager::paste_with_delay`.
#[cfg(feature = "mux")]
pub(crate) struct PendingMuxPaste {
    pub(crate) pane: TmuxPaneId,
    pub(crate) chunks: std::collections::VecDeque<Vec<u8>>,
    pub(crate) delay: std::time::Duration,
    pub(crate) next_due: std::time::Instant,
}

/// tmux integration state.
pub(crate) struct TmuxState {
    /// tmux control mode session (if connected)
    pub(crate) tmux_session: Option<TmuxSession>,
    /// Pluggable control-mode transport (a par-mux daemon client under the
    /// `mux` feature; the gateway session owns its own PTY path)
    pub(crate) transport: Option<Box<dyn TmuxTransport>>,
    /// tmux state synchronization manager
    pub(crate) tmux_sync: TmuxSync,
    /// Current tmux session name (for window title display)
    pub(crate) tmux_session_name: Option<String>,
    /// Tab ID where the tmux gateway connection lives (where we write commands)
    pub(crate) tmux_gateway_tab_id: Option<TabId>,
    /// Parsed prefix key from config (cached for performance). In a tmux
    /// gateway tab it arms the leader (UX.md K4).
    pub(crate) tmux_prefix_key: Option<PrefixKey>,
    /// Focused tmux pane for par-mux input routing (the gateway session
    /// tracks its own; the transport has nowhere else to keep it)
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_focused_pane: Option<TmuxPaneId>,
    /// The attached par-mux session's id (`$N`), the target of
    /// `set-environment`. `None` while no mux session is attached.
    pub(crate) mux_session_id: Option<u64>,
    /// Capability probe for the attached daemon's transport (`list-commands`
    /// asked once, lazily): whether it advertises `client-snapshot v1`.
    /// `None` until probed; reset with the transport on attach and detach.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_snapshot_supported: Option<bool>,
    /// File-transfer support from the attached daemon's version (core 0.68+).
    /// Unknown versions degrade to paste-path, never a failed upload.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_file_transfer_supported: bool,
    /// `window-add-replay` support from the attached daemon's version
    /// (core 0.77+). False keeps the list-windows recovery for older
    /// daemons.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_window_add_replay_supported: bool,
    /// The daemon's event-ring head (`events` verb, core 0.72.0) as of the
    /// last replay: the resume watermark the next `events --since` sends.
    /// In-memory on purpose — the watermark is a promise about THIS daemon
    /// (`seq` restarts at 1 on a daemon restart), but the reply's `head`
    /// re-baselines it, so a reconnect to a fresh daemon simply finds head
    /// below the watermark and resumes from the daemon's truth.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_event_seq: u64,
    /// The socket [`Self::mux_event_seq`] was baselined on: sequence
    /// numbers are daemon-lifetime, so the watermark only applies to a
    /// re-attach of the same daemon and re-baselines anywhere else.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_event_seq_socket: Option<std::path::PathBuf>,
    /// Lifecycle notifications replayed from the daemon's event ring on
    /// attach (`events --since <watermark>`, parsed into core
    /// notifications), waiting for the next drain so they ride the SAME
    /// partition → `ParserBridge` → `TmuxSync` path as live pushes.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_replay_pending: Vec<par_term_emu_core_rust::tmux_control::TmuxNotification>,
    /// Replayed screens awaiting their pane mapping (reattach seeding:
    /// `refresh-client -t` replies, applied once the layout consumers
    /// create the panes)
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_screen_seeds: std::collections::HashMap<TmuxPaneId, Vec<u8>>,
    /// Post-attach second-seed pump window (card 01a198054b5d): the
    /// buffered %output drained right after install predates the attach
    /// seed screens, and replaying it over them scrambles the pane buffer.
    /// Until this instant, the first mapping of each daemon pane queues a
    /// fresh seed whose clear+screen wipes the stale application. None
    /// when no fresh attach armed the pump.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_fresh_attach_pump_until: Option<std::time::Instant>,
    /// Panes already pumped inside the [`Self::mux_fresh_attach_pump_until`]
    /// window, so a remap does not re-seed.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_fresh_attach_pumped: std::collections::HashSet<TmuxPaneId>,
    /// Panes mapped inside the fresh-attach window awaiting their second
    /// seed, drained by the next poll (queueing needs the transport, which
    /// the mapping call sites cannot borrow alongside the tab).
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_pump_pending: Vec<TmuxPaneId>,
    /// Graphics placements from `refresh-client -G` seeds (reattach +
    /// mid-session re-seeds), as the finished synthetic OSC bytes
    /// (graphics_seed::graphics_seed_osc_bytes). Delivered by the same
    /// end-of-poll sweep as the screen seeds, after a pane's screen seed.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_graphics_osc: std::collections::HashMap<TmuxPaneId, Vec<u8>>,
    /// Daemon pane titles awaiting their pane mapping (reattach title
    /// restore + pushes that arrived before the layout consumer created
    /// the native pane), applied by the same end-of-poll sweep as the
    /// seeds. `(title, is_user)`: a user `-T` title re-marks the pane
    /// user-named; an OSC-sourced title is just the initial title.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_pane_titles: std::collections::HashMap<TmuxPaneId, (String, bool)>,
    /// Daemon panes whose process exited and are HELD daemon-side
    /// (`%pane-exited %N [code]`), keyed by the daemon pane id so the
    /// state follows the pane through break/join. The value is the exit
    /// code (`None` = signal death or unreadable). `%pane-respawned`
    /// removes the entry; the exited-pane overlay and the restart key
    /// read it. Lives for the session like `mux_pane_titles`.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_exited_panes: std::collections::HashMap<TmuxPaneId, Option<i32>>,
    /// ENH-045 lockstep: reflow modes the daemon advertised per pane
    /// (`pane-info` presence token `reflow=`), waiting for their mirrors
    /// to map. Entries land from PaneModes job results; the end-of-poll
    /// sweep applies each to its mirror terminal (setting the same mode
    /// twice is harmless) and drops the entry once applied or the pane's
    /// mapping is gone. Absence of an entry means nothing was advertised —
    /// mirrors keep their legacy reflow (the daemon-off default).
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_reflow_modes: std::collections::HashMap<TmuxPaneId, bool>,
    /// Panes whose reflow mode has been probed (or whose probe is queued)
    /// this session — the fire-once guard so each `%layout-change`
    /// adoption probes only panes it has not asked about yet. Cleared
    /// with the rest of the session-scoped mux state on detach.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_reflow_probed: std::collections::HashSet<TmuxPaneId>,
    /// `PaneModes` reflow probes queued on the send worker and not yet
    /// answered, so the off-loop job counter (`mux_jobs_in_flight`) keeps
    /// the poll loop (and the test `quiesce` seam) waiting until their
    /// results land and the drain consumes them.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_mode_probes_in_flight: usize,
    /// Daemon panes with a screen seed requested off-loop and not yet
    /// landed, counted per outstanding request. While a pane is here its
    /// live output waits in `mux_held_output`: the seed is a clear plus a
    /// snapshot, so output applied before it lands would be erased.
    #[cfg(feature = "mux")]
    pub(crate) mux_seeds_in_flight: std::collections::HashMap<TmuxPaneId, u32>,
    /// Live output held behind an in-flight seed, appended to the seed
    /// when it lands so it replays after the snapshot, in arrival order.
    #[cfg(feature = "mux")]
    pub(crate) mux_held_output: std::collections::HashMap<TmuxPaneId, Vec<u8>>,
    /// Output chunks whose terminal lock was contended when they arrived
    /// (roster/tab switches force a full re-extract that holds the lock
    /// exactly while a TUI is streaming). Buffered per pane in arrival
    /// order and replayed on the pane's next output once the lock frees —
    /// the par-mux daemon never re-sends pane output, so a dropped chunk
    /// is a permanent hole (corrupted repaints, truncated OSC 52). Bounded
    /// per pane; see `MAX_OUTPUT_BACKLOG_BYTES`.
    #[cfg(feature = "mux")]
    pub(crate) mux_output_backlog: std::collections::HashMap<TmuxPaneId, Vec<u8>>,
    /// Off-loop window discoveries (`MuxJob::DiscoverWindow`) not yet
    /// applied — keeps the event loop polling until they land.
    #[cfg(feature = "mux")]
    pub(crate) mux_discoveries_in_flight: u32,
    /// Deferred reply-needing queries (`MuxJob::Query`, QA-015) on the send
    /// worker whose replies the drain has not applied yet — the same
    /// keeps-the-loop-polling counter the discoveries use, so completions
    /// land even when the daemon sends nothing else.
    #[cfg(feature = "mux")]
    pub(crate) mux_queries_in_flight: usize,
    /// The displayed-session resolver (`follow_displayed_mux_session`'s
    /// fresh `list-sessions`, QA-015) returning the session row to attach
    /// to: the connect can wait out a slow daemon, so it runs on its own
    /// thread and the drain collects the row.
    #[cfg(feature = "mux")]
    pub(crate) pending_mux_follow_row:
        Option<std::sync::mpsc::Receiver<Option<crate::session_picker_mux::MuxSessionRow>>>,
    /// Deferred picker-verb replies to a FOREIGN daemon (QA-015): one
    /// entry per verb, the connect+send run on its own thread (a fresh
    /// connection can wait out a slow daemon, so it never runs on the
    /// event loop), the drain applies the mapped completions.
    #[cfg(feature = "mux")]
    pub(crate) pending_foreign_mux_replies: Vec<PendingForeignMuxReply>,
    /// The deferred running-job close check (QA-015): parked while its
    /// per-pane `pane-info` queries ride the send worker, the verdict
    /// landing from the drain.
    /// The deferred running-job close check (QA-015): parked while its
    /// per-pane `pane-info` queries ride the send worker, the verdict
    /// landing from the drain.
    #[cfg(feature = "mux")]
    pub(crate) mux_close_check: Option<MuxCloseCheckPending>,
    /// Set when a deferred completion ended the mux view (the gone-session
    /// probe's verdict): the drain stops processing the rest of its batch —
    /// the early return the inline verdict path performed mid-drain.
    #[cfg(feature = "mux")]
    pub(crate) mux_deferred_view_end: bool,
    /// Cached par-mux agent roster (A2b task 1): the single owner of
    /// agent state on the app side — filled by `list-agents` on
    /// attach/reattach, updated by `%agent-state-changed` pushes, read by
    /// every roster surface. Exists only under the `mux` feature because
    /// its types live in the feature-gated client crate.
    #[cfg(feature = "mux")]
    pub(crate) agent_roster: super::notifications::agent_roster::AgentRoster,
    /// A queued telemetry `list-agents` re-fetch awaiting its worker reply
    /// (QA-015). The push handler used to run the query inline on the event
    /// loop; the drain phase polls this one-shot instead, and the roster
    /// refill lands one frame later.
    #[cfg(feature = "mux")]
    pub(crate) pending_agent_roster:
        Option<std::sync::mpsc::Receiver<std::io::Result<Vec<String>>>>,
    /// In-flight profile-open attach: a worker thread runs the daemon
    /// connect/spawn (the core retries the socket for up to 10s — far too
    /// long to block the event loop), and `poll_mux_attach` completes the
    /// attach on the main thread each frame. Exists only under the `mux`
    /// feature like the transport types it carries.
    #[cfg(feature = "mux")]
    pub(crate) mux_attach_pending: Option<super::notifications::mux::MuxAttachPending>,
    /// Why the in-flight attach was begun by the mux-by-default flip, if
    /// it was. Set before [`Self::begin_mux_session_attach`], consumed by
    /// [`super::notifications::mux::poll_mux_attach`]'s tail — the
    /// requested tab already exists as a local shell, so the tail only
    /// retires the marker and warns on failure. `None` for
    /// picker/profile-attach/restore-reattach attaches.
    #[cfg(feature = "mux")]
    pub(crate) mux_default_tab: Option<super::tmux_state::MuxDefaultTabOrigin>,
    /// The pending local first tab of the mux-by-default flip: set when the
    /// tab is created alongside the default attach, consumed by the first
    /// daemon window-add, which replaces it in its slot — unless the user
    /// has used the tab by then (`TerminalManager::pty_write_count`), which
    /// cancels the migration and leaves the tab local. `None` outside the
    /// create→attach window.
    #[cfg(feature = "mux")]
    pub(crate) mux_default_placeholder: Option<TabId>,
    /// The session-restore placeholder tab of a mux-attached window.
    /// Restore spawns one local shell tab (the `vec![None]` shape) so a
    /// failed attach never leaves an empty window; the first daemon
    /// window tab created by `handle_tmux_window_add` closes it so the
    /// restored window holds only daemon tabs. `None` outside the
    /// restore→attach window — profile-open attaches own no placeholder.
    pub(crate) mux_restore_placeholder_tab: Option<TabId>,
    /// A mux paste being fed to the daemon line-by-line under the
    /// configured `paste_delay_ms` (see `paste_via_tmux`). Interior
    /// mutability because the paste entry takes `&WindowState` while the
    /// drain that empties the queue takes `&mut`.
    #[cfg(feature = "mux")]
    pub(crate) pending_mux_paste: std::cell::RefCell<Option<PendingMuxPaste>>,
    /// Per-tab pane mappings keyed by the daemon-unique tmux pane id.
    /// Native pane ids restart at 1 in every tab's PaneManager, so a flat
    /// window-wide map lets two tabs' pane 1 collide — input, output, and
    /// layout reconciliation then cross between daemon windows. The owning
    /// tab travels with the pane id.
    pub(crate) tmux_pane_owners: std::collections::HashMap<TmuxPaneId, (TabId, PaneId)>,
    /// The daemon (socket stem) serving the attached par-mux session.
    /// Restore reattaches by name through `par-mux-<name>.sock`, so a
    /// session whose daemon has another name is not persisted (it would
    /// come back as an empty namesake in a new daemon).
    pub(crate) mux_daemon: Option<String>,
    /// Daemon health for the session chip (UX.md V1), updated from each
    /// `daemon_health_event` transition and the attach's version check.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_health: crate::session_chip::MuxHealth,
    /// The attach's version verdict: the connected daemon is older than
    /// this client. A liveness recovery ("responding again") must not
    /// clear it — an old daemon responds fine while still missing every
    /// daemon-side fix, and `Connected` on the chip would erase the only
    /// persistent stale-daemon signal (card 01a1a8b8).
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) mux_version_stale: bool,
    /// The last par-mux error, shown on the session chip until the user
    /// dismisses it (UX.md M12). Session teardown deliberately leaves it:
    /// "connection lost" must still be readable after the view ends.
    pub(crate) mux_last_error: Option<String>,
    /// The one par-mux error toast on screen (`record_mux_error`): a new
    /// par-mux error replaces it, and the daemon's "responding again"
    /// retires it.
    pub(crate) mux_error_toast: Option<u64>,
    /// The by-name attach worker reports which daemon it chose here, with
    /// that daemon's socket (`attach_mux_session_by_name`);
    /// `poll_mux_attach` reads it.
    #[cfg(feature = "mux")]
    pub(crate) mux_daemon_rx: Option<std::sync::mpsc::Receiver<(String, std::path::PathBuf)>>,
    /// The socket the in-flight attach connects through. `poll_mux_attach`
    /// hands it to the transport, whose bounded queries (the close path's
    /// running-job check) open their own connection there.
    #[cfg(feature = "mux")]
    pub(crate) mux_attach_socket: Option<std::path::PathBuf>,
    /// The last finished par-mux session directory scan (UX.md A16/A22):
    /// what the session picker and the palette's attach rows list.
    #[cfg(feature = "mux")]
    pub(crate) mux_directory: Option<super::notifications::mux_directory::MuxDirectory>,
    /// A directory scan in flight.
    #[cfg(feature = "mux")]
    pub(crate) mux_directory_scan: Option<super::notifications::mux_directory::PendingScan>,
    /// Test seam: scan and attach sockets here instead of the per-user
    /// default directory, so tests never touch the user's live daemons.
    #[cfg(feature = "mux")]
    pub(crate) mux_socket_dir_override: Option<std::path::PathBuf>,
    /// Pending par-mux auto-reconnect (`mux_auto_reconnect` on, daemon lost):
    /// the session to recreate and the window titles to restore, plus the
    /// reconnect timestamps driving the crash-loop guard. Consumed by the
    /// attach install (`apply_mux_reconnect_on_attach`).
    #[cfg(feature = "mux")]
    pub(crate) mux_reconnect: Option<super::notifications::mux_reconnect::MuxReconnect>,
    /// Restored reconnect window titles awaiting their tab: a window's
    /// rename push cannot title its own tab (same-batch drop, see
    /// [`super::notifications::mux_reconnect::restore_windows`]), so the
    /// drain applies these when it adopts each window. Bounded by the
    /// restore's window count; leftovers clear with the view.
    #[cfg(feature = "mux")]
    pub(crate) mux_reconnect_titles: std::collections::HashMap<par_term_tmux::TmuxWindowId, String>,
}

impl TmuxState {
    pub(crate) fn new(tmux_prefix_key: Option<PrefixKey>) -> Self {
        Self {
            tmux_session: None,
            transport: None,
            tmux_sync: TmuxSync::new(),
            tmux_session_name: None,
            tmux_gateway_tab_id: None,
            tmux_prefix_key,
            mux_focused_pane: None,
            mux_session_id: None,
            mux_snapshot_supported: None,
            mux_file_transfer_supported: false,
            mux_window_add_replay_supported: false,
            mux_event_seq: 0,
            mux_event_seq_socket: None,
            mux_replay_pending: Vec::new(),
            mux_screen_seeds: std::collections::HashMap::new(),
            mux_fresh_attach_pump_until: None,
            mux_fresh_attach_pumped: std::collections::HashSet::new(),
            mux_pump_pending: Vec::new(),
            mux_graphics_osc: std::collections::HashMap::new(),
            mux_pane_titles: std::collections::HashMap::new(),
            mux_exited_panes: std::collections::HashMap::new(),
            mux_reflow_modes: std::collections::HashMap::new(),
            mux_reflow_probed: std::collections::HashSet::new(),
            mux_mode_probes_in_flight: 0,
            #[cfg(feature = "mux")]
            mux_seeds_in_flight: std::collections::HashMap::new(),
            #[cfg(feature = "mux")]
            mux_held_output: std::collections::HashMap::new(),
            #[cfg(feature = "mux")]
            mux_output_backlog: std::collections::HashMap::new(),
            #[cfg(feature = "mux")]
            mux_discoveries_in_flight: 0,
            #[cfg(feature = "mux")]
            mux_queries_in_flight: 0,
            #[cfg(feature = "mux")]
            pending_mux_follow_row: None,
            #[cfg(feature = "mux")]
            pending_foreign_mux_replies: Vec::new(),
            #[cfg(feature = "mux")]
            mux_close_check: None,
            #[cfg(feature = "mux")]
            mux_deferred_view_end: false,
            #[cfg(feature = "mux")]
            agent_roster: super::notifications::agent_roster::AgentRoster::new(),
            #[cfg(feature = "mux")]
            pending_agent_roster: None,
            #[cfg(feature = "mux")]
            mux_attach_pending: None,
            #[cfg(feature = "mux")]
            mux_default_tab: None,
            #[cfg(feature = "mux")]
            mux_default_placeholder: None,
            mux_restore_placeholder_tab: None,
            #[cfg(feature = "mux")]
            pending_mux_paste: std::cell::RefCell::new(None),
            tmux_pane_owners: std::collections::HashMap::new(),
            mux_daemon: None,
            mux_health: crate::session_chip::MuxHealth::Connected,
            mux_version_stale: false,
            mux_last_error: None,
            mux_error_toast: None,
            #[cfg(feature = "mux")]
            mux_daemon_rx: None,
            #[cfg(feature = "mux")]
            mux_attach_socket: None,
            #[cfg(feature = "mux")]
            mux_directory: None,
            #[cfg(feature = "mux")]
            mux_directory_scan: None,
            #[cfg(feature = "mux")]
            mux_socket_dir_override: None,
            #[cfg(feature = "mux")]
            mux_reconnect: None,
            #[cfg(feature = "mux")]
            mux_reconnect_titles: std::collections::HashMap::new(),
        }
    }

    /// Drop off-loop seed bookkeeping with the view it belonged to (detach,
    /// session end): a seed landing afterwards finds no count and is
    /// discarded, and held output never outlives its session. The deferred
    /// queries (QA-015) are the same per-connection in-flight work: the
    /// counter drops with the view, and a reply whose transport is gone
    /// dies with the transport's own result channel.
    #[cfg(feature = "mux")]
    pub(crate) fn clear_mux_seed_holds(&mut self) {
        self.mux_seeds_in_flight.clear();
        self.mux_held_output.clear();
        self.mux_output_backlog.clear();
        self.mux_discoveries_in_flight = 0;
        self.mux_queries_in_flight = 0;
        self.pending_mux_follow_row = None;
        self.pending_foreign_mux_replies.clear();
        self.mux_close_check = None;
        self.pending_agent_roster = None;
        self.mux_mode_probes_in_flight = 0;
        self.mux_deferred_view_end = false;
    }

    /// Whether off-loop daemon work is outstanding: the event loop must
    /// keep polling to apply its result, even while the daemon is quiet.
    #[cfg(feature = "mux")]
    pub(crate) fn mux_jobs_in_flight(&self) -> bool {
        self.transport.is_some()
            && (!self.mux_seeds_in_flight.is_empty()
                || self.mux_discoveries_in_flight > 0
                || self.mux_mode_probes_in_flight > 0
                || self.mux_queries_in_flight > 0
                || self.pending_mux_follow_row.is_some()
                || !self.pending_foreign_mux_replies.is_empty()
                || self.pending_agent_roster.is_some())
    }

    /// UX.md T8: whether the attached control session is par-mux. Only
    /// the par-mux attach installs a `transport` (the real-tmux gateway
    /// does not), so a set transport means user-facing strings must say
    /// "par-mux", never "tmux". During a teardown the transport may
    /// already be gone — pair with `mux_session_id` there (see
    /// `handle_tmux_session_ended`).
    pub(crate) fn is_mux_attached(&self) -> bool {
        self.transport.is_some()
    }

    /// The attached session name for persistence, split by kind:
    /// `(tmux_session_name, mux_session_name)`. Only the par-mux attach
    /// installs a `transport`, so a set transport means the name belongs to
    /// the daemon — persisting it as a tmux name made the next launch
    /// restore it through the tmux gateway, spawning a real `tmux -CC`
    /// session of the same name instead of reattaching to the daemon.
    pub(crate) fn persisted_session_names(&self) -> (Option<String>, Option<String>) {
        match (&self.tmux_session_name, self.transport.is_some()) {
            // A session served by a daemon named otherwise cannot be found
            // again by name: restoring it would spawn a new daemon holding
            // an empty session of the same name.
            (Some(name), true) if self.mux_daemon.as_ref().is_some_and(|d| d != name) => {
                (None, None)
            }
            (Some(name), true) => {
                // An emptied session must not come back on restore: an
                // empty sync table at save time means every window was
                // closed and unmapped. On a daemon that holds exited panes
                // (core 0.57+) exiting the shells no longer empties it —
                // held windows stay mapped and restore as fresh shells. Persisting the name would
                // make the next launch create-or-attach to the emptied
                // session and hand back a fresh window the user
                // deliberately closed (observed live 2026-09-26).
                if !self.tmux_sync.has_windows() {
                    return (None, None);
                }
                (None, Some(name.clone()))
            }
            (name, false) => (name.clone(), None),
            (None, true) => (None, None),
        }
    }

    /// Replace `tab_id`'s pane mappings, keeping every other tab's entries
    /// intact. Each arriving layout describes one daemon window; replacing
    /// the whole table (the flat-map behavior) unmapped every other
    /// window's panes.
    pub(crate) fn set_tab_pane_mappings(
        &mut self,
        tab_id: TabId,
        mappings: &std::collections::HashMap<TmuxPaneId, PaneId>,
    ) {
        self.tmux_pane_owners
            .retain(|_, (owner, _)| *owner != tab_id);
        self.tmux_pane_owners.extend(
            mappings
                .iter()
                .map(|(&tmux, &native)| (tmux, (tab_id, native))),
        );
    }

    /// The owning tab and native pane for a daemon pane.
    pub(crate) fn tmux_pane_owner(&self, tmux_id: TmuxPaneId) -> Option<(TabId, PaneId)> {
        self.tmux_pane_owners.get(&tmux_id).copied()
    }

    /// Record `panes` for the post-attach second-seed pump (card
    /// 01a198054b5d): inside the fresh-attach window, the first mapping of
    /// each pane queues a fresh seed whose clear+screen wipes the buffered
    /// pre-seed output that drained over the attach seed screens. Returns
    /// the panes to pump now; the caller queues them on its next transport
    /// touch (queueing needs the transport, which the mapping call sites
    /// cannot borrow alongside the tab).
    pub(crate) fn pump_fresh_attach_panes(
        &mut self,
        panes: impl Iterator<Item = TmuxPaneId>,
    ) -> Vec<TmuxPaneId> {
        let Some(until) = self.mux_fresh_attach_pump_until else {
            return Vec::new();
        };
        if std::time::Instant::now() > until {
            self.mux_fresh_attach_pump_until = None;
            self.mux_fresh_attach_pumped.clear();
            return Vec::new();
        }
        panes
            .filter(|pane| self.mux_fresh_attach_pumped.insert(*pane))
            .inspect(|pane| {
                log::info!("mux seed: pump will cover pane %{pane} on its first mapping");
            })
            .collect()
    }

    /// Queue a reflow-mode probe for panes whose mode is not yet known
    /// this session (ENH-045): each unprobed pane goes into one
    /// `PaneModes` job on the transport's send worker, and the drain's
    /// `apply_mux_job_results` arms the pending map that
    /// `apply_pending_mux_reflow_modes` applies from. No-op without a
    /// transport (nothing is attached) and for panes already probed —
    /// the fire-once guard keeps every later `%layout-change` cheap.
    /// Lives on `TmuxState` so a layout-adoption call site holding a tab
    /// borrow can reach it through the `tmux_state` field alone.
    #[cfg(feature = "mux")]
    pub(crate) fn submit_mux_reflow_probe(&mut self, panes: impl IntoIterator<Item = TmuxPaneId>) {
        let fresh: Vec<TmuxPaneId> = panes
            .into_iter()
            .filter(|pane| self.mux_reflow_probed.insert(*pane))
            .collect();
        if fresh.is_empty() {
            return;
        }
        let Some(transport) = &self.transport else {
            return;
        };
        if transport.submit_job(MuxJob::PaneModes(fresh)).is_ok() {
            self.mux_mode_probes_in_flight += 1;
        } else {
            log::warn!("par-mux: could not queue reflow-mode probe");
        }
    }

    /// The daemon pane displayed by `native_id` inside `tab_id`. Input
    /// routing resolves pane ids hit-tested in the active tab, so the
    /// (tab, pane) pair — not the pane id alone — identifies the daemon
    /// pane.
    pub(crate) fn tmux_pane_in_tab(&self, tab_id: TabId, native_id: PaneId) -> Option<TmuxPaneId> {
        self.tmux_pane_owners
            .iter()
            .find(|(_, (owner, pane))| *owner == tab_id && *pane == native_id)
            .map(|(&tmux, _)| tmux)
    }

    /// Whether `tab_id` mirrors daemon panes and every one of them is held
    /// (its process exited). `false` for a tab with no mapped panes: an
    /// empty set proves nothing about the daemon window behind it.
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) fn all_tab_panes_held(&self, tab_id: TabId) -> bool {
        let panes = self.tab_tmux_pane_ids(tab_id);
        !panes.is_empty() && panes.iter().all(|p| self.mux_exited_panes.contains_key(p))
    }

    /// `tab_id`'s daemon panes — the existing set for layout delta
    /// reconciliation, which must not see other windows' panes.
    pub(crate) fn tab_tmux_pane_ids(&self, tab_id: TabId) -> std::collections::HashSet<TmuxPaneId> {
        self.tmux_pane_owners
            .iter()
            .filter(|(_, (owner, _))| *owner == tab_id)
            .map(|(&tmux, _)| tmux)
            .collect()
    }

    /// `tab_id`'s tmux→native mappings, materialized for the pane
    /// manager's layout calls.
    pub(crate) fn tab_mappings(
        &self,
        tab_id: TabId,
    ) -> std::collections::HashMap<TmuxPaneId, PaneId> {
        self.tmux_pane_owners
            .iter()
            .filter(|(_, (owner, _))| *owner == tab_id)
            .map(|(&tmux, &(_, native))| (tmux, native))
            .collect()
    }

    /// Drop a closed pane's mapping.
    pub(crate) fn remove_tmux_pane_mapping(&mut self, tmux_id: TmuxPaneId) {
        self.tmux_pane_owners.remove(&tmux_id);
    }

    /// Drop every daemon-pane mapping of a closing tab — the window-wide
    /// map's teardown half. `TmuxSync::unmap_window` cleans the WINDOW map
    /// when a window's last pane closes; the per-pane owner entries keyed
    /// by daemon pane id are tab-scoped, so the closing tab owns their
    /// cleanup. Also drops the held-exited entries of those panes: a pane
    /// removed with its window is daemon-gone, and a stale `%pane-exited`
    /// entry would otherwise live for the session (invisible in the
    /// banner gather, but garbage).
    #[cfg_attr(not(feature = "mux"), allow(dead_code))]
    pub(crate) fn remove_tab_pane_mappings(&mut self, tab_id: TabId) {
        let dropped: Vec<TmuxPaneId> = self
            .tmux_pane_owners
            .iter()
            .filter(|(_, (owner, _))| *owner == tab_id)
            .map(|(&tmux, _)| tmux)
            .collect();
        for tmux in &dropped {
            self.tmux_pane_owners.remove(tmux);
            self.mux_exited_panes.remove(tmux);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a mux transport the attached name is a tmux gateway session
    /// and persists as one — the real-tmux restore path is unchanged.
    #[test]
    fn a_gateway_session_name_persists_as_tmux() {
        let mut state = TmuxState::new(None);
        assert_eq!(state.persisted_session_names(), (None, None));
        state.tmux_session_name = Some("work".to_string());
        assert_eq!(
            state.persisted_session_names(),
            (Some("work".to_string()), None)
        );
    }

    /// A closing tab's teardown drops that tab's daemon-pane owner entries
    /// (and their held-exited entries) and touches no other tab's (card
    /// 01a122a3).
    #[test]
    fn closing_a_tab_drops_its_pane_owner_entries() {
        let mut state = TmuxState::new(None);
        // Panes 0 and 1 belong to the closing tab 1; pane 2 to tab 2.
        state.tmux_pane_owners.insert(0, (1, 10));
        state.tmux_pane_owners.insert(1, (1, 11));
        state.tmux_pane_owners.insert(2, (2, 20));
        state.mux_exited_panes.insert(0, Some(7));
        state.mux_exited_panes.insert(2, Some(1));

        state.remove_tab_pane_mappings(1);

        assert_eq!(
            state.tmux_pane_owners.get(&2),
            Some(&(2, 20)),
            "tab 2 untouched"
        );
        assert!(!state.tmux_pane_owners.contains_key(&0));
        assert!(!state.tmux_pane_owners.contains_key(&1));
        assert!(
            !state.mux_exited_panes.contains_key(&0),
            "held entry dropped"
        );
        assert!(
            state.mux_exited_panes.contains_key(&2),
            "other tabs' held entries stay"
        );
    }
}
