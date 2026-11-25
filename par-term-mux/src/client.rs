//! The par-mux client: connection lifecycle and the sync pipeline.
//!
//! The core's `MuxClient` owns transport (framing, reply blocks, pushed
//! notifications, daemon spawn). This wrapper adds what par-term's side of
//! the protocol needs: routing core notifications through the UNMODIFIED
//! `ParserBridge` → `TmuxSync` pipeline, and emitting the command forms
//! par-term actually sends — key names from `escape_keys_for_tmux`,
//! literal `-l`, hex `-H`, absolute `resize-pane -x/-y`, and
//! `refresh-client -C`.

use par_term_emu_core_rust::mux::MuxClient;
use par_term_tmux::{ParserBridge, SyncAction, TmuxPaneId, TmuxSync, send_keys_arguments};
use std::io::{self, ErrorKind};
use std::path::Path;
// Core 0.77.0 moved MuxClient's notification channel from std mpsc to
// crossbeam; its TryRecvError is deliberately not named here so this crate
// needs no crossbeam-channel dependency of its own.

/// One step of a notification drain: a notification, an empty channel, or a
/// dead channel.
enum DrainStep<T> {
    Note(T),
    Empty,
    Disconnected,
}

/// Maximum notifications drained from the core channel per call (SEC-012).
///
/// The channel between the core's reader task and the UI thread is created
/// unbounded in the pinned core; bounding it is an upstream change. What the
/// par-term side can bound is how much the UI thread converts and applies in
/// one tick: while the thread was blocked (a modal save dialog, a hung
/// plugin), a fast pane could queue thousands of notifications, and one
/// unbounded drain turned all of them into a single blocking pass. At most
/// this many are taken per call; the rest stays queued and drains on the
/// next tick.
const MAX_NOTIFICATIONS_PER_TICK: usize = 256;

/// Take up to `cap` notifications from `next`, stopping early when the
/// source reports empty or disconnected.
fn drain_capped<T>(mut next: impl FnMut() -> DrainStep<T>, cap: usize) -> (Vec<T>, bool) {
    let mut notes = Vec::new();
    let mut disconnected = false;
    while notes.len() < cap {
        match next() {
            DrainStep::Note(note) => notes.push(note),
            DrainStep::Empty => break,
            DrainStep::Disconnected => {
                disconnected = true;
                break;
            }
        }
    }
    (notes, disconnected)
}

/// A par-term client attached to a par-mux daemon.
pub struct MuxSessionClient {
    client: MuxClient,
    sync: TmuxSync,
    /// Whether the abrupt-disconnect `SessionEnded` has been emitted, so a
    /// dead channel reports the end of the session exactly once.
    session_ended_emitted: bool,
}

impl MuxSessionClient {
    /// Connect to a daemon already listening at `path`.
    pub fn connect(path: &Path) -> io::Result<Self> {
        Ok(Self {
            client: MuxClient::connect(path)?,
            sync: enabled_sync(),
            session_ended_emitted: false,
        })
    }

    /// The transparency entry point: connect to the default socket for
    /// `name`, starting a daemon if none is running.
    pub fn connect_or_spawn(name: &str) -> io::Result<Self> {
        Ok(Self {
            client: MuxClient::connect_or_spawn(name)?,
            sync: enabled_sync(),
            session_ended_emitted: false,
        })
    }

    /// Connect to a daemon at `path`, spawning one when no live server owns
    /// it. Losing the spawn race is not an error — the winner's daemon is
    /// the correct one to talk to.
    pub fn connect_or_spawn_at(path: &Path) -> io::Result<Self> {
        Ok(Self {
            client: MuxClient::connect_or_spawn_at(path)?,
            sync: enabled_sync(),
            session_ended_emitted: false,
        })
    }

    /// Wrap an already-connected core client. The async attach path uses
    /// this: a worker thread connects/spawns off the event loop and hands
    /// over the plain `MuxClient`; the main thread wraps and installs it.
    pub fn from_core(client: MuxClient) -> Self {
        Self {
            client,
            sync: enabled_sync(),
            session_ended_emitted: false,
        }
    }

    /// Drain raw core notifications and report channel death.
    ///
    /// The app wiring uses this (not [`Self::poll_actions`]) so the
    /// app-level `TmuxSync` stays the single window→tab / pane→native
    /// mapping owner — the same shape the tmux gateway path has, where
    /// polling.rs drains raw notifications and runs the sync itself.
    /// `disconnected` means the notification channel died without `%exit`
    /// (daemon killed abruptly); callers surface that as `SessionEnded`.
    ///
    /// At most [`MAX_NOTIFICATIONS_PER_TICK`] notifications are drained per
    /// call (SEC-012): while the UI thread was blocked, a fast pane could
    /// queue thousands at once, and one unbounded drain turned that into one
    /// unbounded convert-and-apply pass. Leftovers stay queued and drain on
    /// the next tick. The channel itself is created unbounded in the pinned
    /// core (`par-mux` `client.rs`); bounding it needs an upstream change.
    pub fn drain_core_notifications(
        &mut self,
    ) -> (
        Vec<par_term_emu_core_rust::tmux_control::TmuxNotification>,
        bool,
    ) {
        let (notes, disconnected) = drain_capped(
            || {
                // The channel is crossbeam's (core 0.77.0); its error type is
                // never named — the predicates carry the distinction.
                match self.client.notifications().try_recv() {
                    Ok(note) => DrainStep::Note(note),
                    Err(err) if err.is_empty() => DrainStep::Empty,
                    Err(_disconnected) => DrainStep::Disconnected,
                }
            },
            MAX_NOTIFICATIONS_PER_TICK,
        );
        if notes.len() == MAX_NOTIFICATIONS_PER_TICK {
            log::debug!(
                "mux client: hit the {MAX_NOTIFICATIONS_PER_TICK}-notification \
                 per-tick drain cap; the rest stays queued for the next tick"
            );
        }
        (notes, disconnected)
    }

    /// Drain pushed notifications and convert them to app actions.
    ///
    /// Core notifications flow through `ParserBridge` and `TmuxSync`
    /// exactly as the tmux gateway path does — that unmodified reuse is
    /// what the protocol-compatibility claim rests on. A notification
    /// channel that died without `%exit` (daemon killed abruptly) surfaces
    /// as `SessionEnded` once.
    pub fn poll_actions(&mut self) -> Vec<SyncAction> {
        let (core_notes, disconnected) = self.drain_core_notifications();
        let frontend_notes = ParserBridge::convert_all(core_notes);
        let mut actions = self.sync.process_notifications(&frontend_notes);
        if disconnected && !self.session_ended_emitted {
            self.session_ended_emitted = true;
            actions.push(SyncAction::SessionEnded);
        }
        actions
    }

    /// Run one control-mode command and return its reply block body.
    pub fn send(&mut self, command: &str) -> io::Result<Vec<String>> {
        self.client.send(command)
    }

    /// Run one command and return the whole reply block, including whether
    /// the daemon closed it with `%end` (`ok`) or `%error`.
    pub fn send_checked(
        &mut self,
        command: &str,
    ) -> io::Result<par_term_emu_core_rust::mux::Reply> {
        self.client.send_checked(command)
    }

    /// Route raw input bytes to a pane as tmux key names.
    ///
    /// This is the form the tmux gateway sends: `send_keys_arguments`
    /// spells literal runs so no token resolves as a key (typed text that
    /// spells a key name — "Enter", "C-c" — is typed, not pressed) and
    /// emits bare key names for deliberate notation (`C-a`… `C-z`,
    /// `Escape`, `BSpace`, `Space`, quoted literals, `0xNN`), with no
    /// implicit newline appended.
    pub fn send_keys(&mut self, pane: TmuxPaneId, data: &[u8]) -> io::Result<Vec<String>> {
        self.send(&format!(
            "send-keys -t %{pane} {}",
            send_keys_arguments(data)
        ))
    }

    /// Send literal text (no key translation, no appended newline).
    ///
    /// `text` must be one line: `\n`, `\r`, and NUL are refused with
    /// `InvalidInput` because the wire is line-framed and a newline would
    /// end this command and start another. Send arbitrary bytes with
    /// [`Self::send_keys_hex`].
    pub fn send_keys_literal(&mut self, pane: TmuxPaneId, text: &str) -> io::Result<Vec<String>> {
        self.send(&send_keys_literal_command(pane, text)?)
    }

    /// Send raw bytes as hex (`-H`).
    pub fn send_keys_hex(&mut self, pane: TmuxPaneId, bytes: &[u8]) -> io::Result<Vec<String>> {
        let hex = bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ");
        self.send(&format!("send-keys -t %{pane} -H {hex}"))
    }

    /// Resize a pane to absolute dimensions — the renderer-driven form
    /// (`-x` columns and/or `-y` rows), replacing the gateway's relative
    /// `-L/-R/-U/-D` cells.
    pub fn resize_pane_absolute(
        &mut self,
        pane: TmuxPaneId,
        cols: Option<u16>,
        rows: Option<u16>,
    ) -> io::Result<Vec<String>> {
        if cols.is_none() && rows.is_none() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "absolute resize needs -x and/or -y",
            ));
        }
        let mut command = format!("resize-pane -t %{pane}");
        if let Some(cols) = cols {
            command.push_str(&format!(" -x {cols}"));
        }
        if let Some(rows) = rows {
            command.push_str(&format!(" -y {rows}"));
        }
        self.send(&command)
    }

    /// Push the client's grid size and per-cell pixel size for the window
    /// holding `pane`; the daemon re-fits that window and broadcasts
    /// `%layout-change` carrying the new geometry, and holds the cell size
    /// daemon-wide so pane CSI 14t/16t answers and image sizing match the
    /// client's font (latest-wins, re-reported on every resize and font
    /// change). The `-t` target is required by the server — the pane names
    /// the window whose size is being reported (latest report wins, core
    /// T4.C).
    pub fn set_client_size(
        &mut self,
        pane: TmuxPaneId,
        cols: u16,
        rows: u16,
        cell_px: (u16, u16),
    ) -> io::Result<Vec<String>> {
        self.send(&format!(
            "refresh-client -t %{pane} -C {cols}x{rows} -p {}x{}",
            cell_px.0, cell_px.1
        ))
    }

    /// Report the client's theme colors (`set-client-colors -f/-b rrggbb`,
    /// no leading `#`) so pane OSC 10/11 queries answer with what the user
    /// actually sees — apps detect dark/light mode from those answers. Held
    /// daemon-wide with the same latest-wins policy as `-C`/`-p`; a daemon
    /// predating the command answers an error block, which degrades to a
    /// no-op rather than failing the caller.
    pub fn set_client_colors(&mut self, fg: &str, bg: &str) -> io::Result<Vec<String>> {
        self.send(&format!("set-client-colors -f {fg} -b {bg}"))
    }

    /// The sync state, for window/pane ↔ tab/pane mapping on the app side.
    pub fn sync(&mut self) -> &mut TmuxSync {
        &mut self.sync
    }

    /// Terminate the daemon this client spawned, if it started one. A
    /// client that attached to an existing server is a no-op — the tmux
    /// model is daemon-outlives-client.
    pub fn kill_spawned_daemon(&mut self) -> io::Result<()> {
        self.client.kill_spawned_daemon()
    }

    /// Ask the daemon for its build stamp — the `version` command's one
    /// body line (`<version>+<sha>`). The raw reply is returned unvalidated;
    /// [`check_daemon_version`] decides what it means, because a daemon
    /// predating the command answers an error block rather than a stamp.
    pub fn daemon_version(&mut self) -> io::Result<String> {
        let body = self.send("version")?;
        Ok(body.into_iter().next().unwrap_or_default())
    }
}

/// What comparing the daemon's `version` reply against the client's linked
/// core stamp proved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionCheck {
    /// The daemon's build is the client's build.
    Match,
    /// The daemon's build differs from the client's — both display forms
    /// carried for the toast/log ("restart the daemon" is the remedy).
    Mismatch { daemon: String, client: String },
    /// Unprovable either way: the versions are equal but at least one side
    /// was built outside a repository (sha `unknown`), so a same-version
    /// difference cannot be distinguished from a match.
    Unknown,
}

/// Compare a daemon's `version` reply (`daemon_reply`, the raw first body
/// line from [`MuxSessionClient::daemon_version`]) against `client_stamp`
/// (the linked core's `mux::build_stamp()`).
///
/// The daemon outlives its clients, so a stale daemon serving a newer
/// client is the normal failure this exists to catch: daemon-side fixes
/// read as "didn't work" until the daemon is restarted. A reply that is
/// not stamp-shaped is a daemon from before the `version` command existed —
/// older than any client that can ask, which is itself the mismatch.
pub fn check_daemon_version(daemon_reply: &str, client_stamp: &str) -> VersionCheck {
    let shape = |s: &str| {
        s.split_once('+')
            .is_some_and(|(version, sha)| !version.is_empty() && !sha.is_empty())
    };
    if !shape(daemon_reply) {
        return VersionCheck::Mismatch {
            daemon: format!("{daemon_reply:?} (predates the version command)"),
            client: client_stamp.to_string(),
        };
    }
    let (daemon_version, daemon_sha) = daemon_reply.split_once('+').expect("shape checked");
    let (client_version, client_sha) = client_stamp.split_once('+').expect("shape checked");
    if daemon_version != client_version {
        return VersionCheck::Mismatch {
            daemon: daemon_reply.to_string(),
            client: client_stamp.to_string(),
        };
    }
    match (daemon_sha == "unknown", client_sha == "unknown") {
        // Both shas known: the commit-level comparison the stamps exist for.
        (false, false) if daemon_sha != client_sha => VersionCheck::Mismatch {
            daemon: daemon_reply.to_string(),
            client: client_stamp.to_string(),
        },
        (false, false) => VersionCheck::Match,
        // Either sha unknown: equal versions are all the evidence there is.
        _ => VersionCheck::Unknown,
    }
}

/// The daemon version the file-transfer verbs (`upload-begin`/`chunk`/
/// `upload-commit`) arrived in.
const FILE_TRANSFER_MIN_DAEMON_VERSION: [u64; 3] = [0, 68, 0];

/// The daemon version the `window-add-replay` verb arrived in (core
/// 0.77.0): the session's live windows' `%window-add` lines, rebuilt by
/// the same builder the spawn broadcasts use.
const WINDOW_ADD_REPLAY_MIN_DAEMON_VERSION: [u64; 3] = [0, 77, 0];

/// Parse a `version` reply — `<major>.<minor>.<patch>+<sha>` — into its
/// three components. Not stamp-shaped (missing `+sha`, missing or extra
/// components, non-numeric) parses to `None`.
fn parse_daemon_version_reply(daemon_reply: &str) -> Option<[u64; 3]> {
    let (version, sha) = daemon_reply.split_once('+')?;
    if sha.is_empty() {
        return None;
    }
    let mut parts = version.split('.');
    let parsed = (|| {
        Some([
            parts.next()?.parse::<u64>().ok()?,
            parts.next()?.parse::<u64>().ok()?,
            parts.next()?.parse::<u64>().ok()?,
        ])
    })();
    parsed.filter(|_| parts.next().is_none())
}

/// Whether a daemon answering `daemon_reply` — the raw `version` reply,
/// `<version>+<sha>` — supports the file-transfer verbs (core 0.68+).
///
/// A reply that is missing, not stamp-shaped, or carries a version below
/// [`FILE_TRANSFER_MIN_DAEMON_VERSION`] answers false: the drop handler's
/// paste-path fallback is the safe degradation, so anything unprovable
/// counts as unsupported.
pub fn daemon_supports_file_transfer(daemon_reply: &str) -> bool {
    parse_daemon_version_reply(daemon_reply)
        .is_some_and(|version| version >= FILE_TRANSFER_MIN_DAEMON_VERSION)
}

/// Whether a daemon answering `daemon_reply` supports the
/// `window-add-replay` verb (core 0.77+). Same degradation rule as
/// [`daemon_supports_file_transfer`]: anything unprovable counts as
/// unsupported, and the caller keeps its pre-0.77 recovery.
pub fn daemon_supports_window_add_replay(daemon_reply: &str) -> bool {
    parse_daemon_version_reply(daemon_reply)
        .is_some_and(|version| version >= WINDOW_ADD_REPLAY_MIN_DAEMON_VERSION)
}

/// Build the `send-keys -l` command for `text`, quoted as one shell word
/// (`'\''` for embedded quotes) so the daemon's tokenizer delivers it
/// byte-for-byte.
fn send_keys_literal_command(pane: TmuxPaneId, text: &str) -> io::Result<String> {
    if text.contains(['\n', '\r', '\0']) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "send_keys_literal text cannot contain newline, carriage return, or NUL \
             (the mux wire is line-framed); use send_keys_hex for raw bytes",
        ));
    }
    Ok(format!(
        "send-keys -t %{pane} -l {}",
        crate::env::quote_env_value(text)
    ))
}

fn enabled_sync() -> TmuxSync {
    let mut sync = TmuxSync::new();
    sync.enable();
    sync
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SEC-012: a drain stops at the per-tick cap and leaves the remainder
    /// queued, so a blocked UI thread cannot be handed an unbounded batch.
    #[test]
    fn drain_capped_stops_at_the_cap_and_keeps_the_rest() {
        let queue: Vec<usize> = (0..MAX_NOTIFICATIONS_PER_TICK + 50).collect();
        let mut pos = 0;
        let (notes, disconnected) = drain_capped(
            || {
                pos += 1;
                if pos <= queue.len() {
                    DrainStep::Note(pos - 1)
                } else {
                    DrainStep::Empty
                }
            },
            MAX_NOTIFICATIONS_PER_TICK,
        );
        assert_eq!(notes.len(), MAX_NOTIFICATIONS_PER_TICK);
        assert!(!disconnected);
        // The loop stops at the cap without polling again, so the source was
        // read exactly `cap` times; the remaining 50 stay queued.
        assert_eq!(pos, MAX_NOTIFICATIONS_PER_TICK);
    }

    /// SEC-012: the drain cap does not swallow a disconnect — a channel that
    /// dies within the first `cap` steps still reports it.
    #[test]
    fn drain_capped_reports_disconnection() {
        let (notes, disconnected) = drain_capped(
            || DrainStep::<usize>::Disconnected,
            MAX_NOTIFICATIONS_PER_TICK,
        );
        assert!(notes.is_empty());
        assert!(disconnected);
    }

    #[test]
    fn file_transfer_support_starts_at_core_0_68() {
        for supported in [
            "0.68.0+abc1234",
            "0.68.0+unknown",
            "0.69.0+sha",
            "1.0.0+sha",
        ] {
            assert!(daemon_supports_file_transfer(supported), "{supported}");
        }
        for unsupported in [
            "",
            "unknown command: version",
            "0+sha",
            "0.67.99+sha",
            "0.68.0",
            "unknown+sha",
            "0.68.0-rc.1+sha",
        ] {
            assert!(!daemon_supports_file_transfer(unsupported), "{unsupported}");
        }
    }

    /// The `window-add-replay` recovery verb starts at the same train as
    /// the seed-ordering contract (core 0.77.0): a 0.76-era daemon keeps
    /// the list-windows fallback, anything stamp-broken counts as no.
    #[test]
    fn window_add_replay_support_starts_at_core_0_77() {
        for supported in ["0.77.0+abc1234", "0.77.1+sha", "0.78.0+sha", "1.0.0+sha"] {
            assert!(daemon_supports_window_add_replay(supported), "{supported}");
        }
        for unsupported in [
            "",
            "unknown command: version",
            "0+sha",
            "0.76.0+761624a1",
            "0.77.0",
            "unknown+sha",
            "1.2.3.4+sha",
        ] {
            assert!(
                !daemon_supports_window_add_replay(unsupported),
                "{unsupported}"
            );
        }
    }

    #[test]
    fn same_stamp_matches_and_unknown_sha_pairs_are_inconclusive() {
        assert_eq!(
            check_daemon_version("0.50.0+abc1234", "0.50.0+abc1234"),
            VersionCheck::Match
        );
        // Published-core builds carry no sha: equal versions cannot prove
        // anything either way, and crying wolf on every such attach would
        // teach users to dismiss the toast.
        assert_eq!(
            check_daemon_version("0.50.0+unknown", "0.50.0+unknown"),
            VersionCheck::Unknown
        );
        assert_eq!(
            check_daemon_version("0.50.0+abc1234", "0.50.0+unknown"),
            VersionCheck::Unknown
        );
    }

    #[test]
    fn differing_version_or_sha_is_a_mismatch() {
        assert_eq!(
            check_daemon_version("0.49.0+abc1234", "0.50.0+abc1234"),
            VersionCheck::Mismatch {
                daemon: "0.49.0+abc1234".into(),
                client: "0.50.0+abc1234".into()
            }
        );
        // The incident this exists for: same crate version, different
        // commit — a daemon spawned before a daemon-side fix.
        assert_eq!(
            check_daemon_version("0.50.0+abc1234", "0.50.0+def5678"),
            VersionCheck::Mismatch {
                daemon: "0.50.0+abc1234".into(),
                client: "0.50.0+def5678".into()
            }
        );
    }

    #[test]
    fn send_keys_arguments_round_trips_through_the_daemon_parser() {
        // The pinned daemon's own parser is the ground truth for what the
        // send-keys command MuxSessionClient::send_keys builds: typed
        // text — including runs that spell key names — must flatten to
        // literal bytes with no Key part, while deliberate key notation
        // resolves to its control byte.
        use par_term_emu_core_rust::mux::command::{MuxCommand, SendKeysPart, parse_command};

        fn delivered(data: &[u8]) -> Vec<u8> {
            let command = parse_command(&format!("send-keys -t %3 {}", send_keys_arguments(data)))
                .expect("command parses");
            let MuxCommand::SendKeys { keys, .. } = command else {
                panic!("not a send-keys command");
            };
            let mut out = Vec::new();
            for part in keys.0 {
                match part {
                    SendKeysPart::Bytes(bytes) => out.extend_from_slice(&bytes),
                    SendKeysPart::Key(_) => panic!("escaper never emits navigation keys"),
                }
            }
            out
        }

        // Typed text, including key-name-like runs and the card's case.
        assert_eq!(delivered(b"say C-c now"), b"say C-c now");
        assert_eq!(delivered(b"Enter"), b"Enter");
        assert_eq!(delivered(b"Space"), b"Space");
        assert_eq!(delivered(b"BSpace"), b"BSpace");
        assert_eq!(delivered(b"0x41"), b"0x41");
        assert_eq!(delivered(b"F12 Esc Home End"), b"F12 Esc Home End");
        assert_eq!(delivered(b"it's C-j Tab 0xNN"), b"it's C-j Tab 0xNN");
        // Ordinary text and spaces unchanged.
        assert_eq!(delivered(b"hello world"), b"hello world");
        // Deliberate key notation resolves to the control byte.
        assert_eq!(delivered(b"one\x0atwo"), b"one\x0atwo");
        assert_eq!(delivered(b"say \x03 now"), b"say \x03 now");
        assert_eq!(delivered(&[0x03]), &[0x03]);
        assert_eq!(delivered(&[0x1b]), &[0x1b]);
        assert_eq!(delivered(&[0x7f]), &[0x7f]);
        // High bytes ride 0xNN tokens and round-trip.
        assert_eq!(delivered(b"hi \xe2\x82\xac"), b"hi \xe2\x82\xac");
    }

    #[test]
    fn send_keys_literal_round_trips_through_the_daemon_parser() {
        use par_term_emu_core_rust::mux::command::{MuxCommand, SendKeysPart, parse_command};

        fn delivered(text: &str) -> Vec<u8> {
            let line = send_keys_literal_command(3, text).expect("wire-safe text");
            let command = parse_command(&line).expect("command parses");
            let MuxCommand::SendKeys { keys, .. } = command else {
                panic!("not a single send-keys command: {line}");
            };
            let mut out = Vec::new();
            for part in keys.0 {
                match part {
                    SendKeysPart::Bytes(bytes) => out.extend_from_slice(&bytes),
                    SendKeysPart::Key(_) => panic!("literal mode never emits keys"),
                }
            }
            out
        }

        for text in [
            "hello world",
            "it's",
            "'; kill-session -t $0 '",
            r"C:\path\to\file",
            "  spaced  out  ",
            "ends with --enter",
            "--enter",
            "Enter C-c 0x41",
            "",
            // The mux.rs metrics-test payload, verbatim.
            "printf \"\\033[16t\\033]11;?\\007\"; echo MET\"RIC\"DONE",
        ] {
            assert_eq!(delivered(text), text.as_bytes(), "payload {text:?}");
        }
    }

    #[test]
    fn send_keys_literal_refuses_line_breaking_text() {
        for text in ["one\ntwo", "x'\nkill-server\n'", "cr\r", "nul\0"] {
            let err = send_keys_literal_command(0, text).expect_err("must refuse");
            assert_eq!(err.kind(), ErrorKind::InvalidInput, "payload {text:?}");
        }
    }

    #[test]
    fn a_pre_version_daemon_is_itself_the_mismatch() {
        // A daemon built before the command answers an error block body
        // ("unknown command: version") — older than every client that can
        // ask, so it must never read as healthy.
        assert_eq!(
            check_daemon_version("unknown command: version", "0.50.0+abc1234"),
            VersionCheck::Mismatch {
                daemon: "\"unknown command: version\" (predates the version command)".into(),
                client: "0.50.0+abc1234".into()
            }
        );
        // An empty body (defensive) is just as unstamp-shaped.
        assert_eq!(
            check_daemon_version("", "0.50.0+abc1234"),
            VersionCheck::Mismatch {
                daemon: "\"\" (predates the version command)".into(),
                client: "0.50.0+abc1234".into()
            }
        );
    }
}
