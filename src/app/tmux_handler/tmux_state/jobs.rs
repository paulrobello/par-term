//! Mux job and payload types riding the send worker: the deferred commands
//! (QA-015), their drain-applied completions, and the parked close-check
//! state. The event loop never waits on any of them.

#[cfg(feature = "mux")]
use crate::tmux::TmuxPaneId;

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
