//! OSC 52 clipboard bridge.
//!
//! Programs (locally or over SSH) set the clipboard via the OSC 52 escape
//! sequence. The core terminal stores that payload but does not touch the OS
//! clipboard itself; this module polls it each frame and pushes any pending
//! payload to the system clipboard via `arboard`. Gated by
//! `config.osc52_clipboard` (default on) so a remote program can reach the
//! local clipboard over a plain terminal/SSH session.

use std::time::{Duration, Instant};

use super::WindowState;

/// Minimum interval between OSC 52 clipboard polls (SEC-014).
///
/// Each poll takes the pty mutex and a terminal lock and clones the
/// whole stored payload (bounded at 10 MB by the core). Polling every
/// event-loop iteration paid that on every wake once any program had set the
/// clipboard once; 50 ms keeps the bridge visually instant while cutting the
/// per-iteration cost by an order of magnitude.
const OSC52_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Whether an OSC 52 poll is due: it is when `last_poll` is `None` or older
/// than [`OSC52_POLL_INTERVAL`]. Pure helper so the gating is unit-testable.
fn osc52_poll_due(last_poll: Option<Instant>, now: Instant) -> bool {
    last_poll.is_none_or(|t| now.duration_since(t) >= OSC52_POLL_INTERVAL)
}

/// Take (read and clear) the pending OSC 52 payload from the terminal the
/// user is looking at.
///
/// In a mux tab, `tab.terminal` is the hidden login shell and never sees the
/// daemon pane's output — the OSC 52 payload set by the pane's program is
/// parsed into the focused pane's mirror as daemon output streams through
/// `process_mux_output`. [`Tab::read_terminal_handle`] resolves to exactly
/// that terminal, and to `tab.terminal` itself in plain tabs.
///
/// Consuming is what makes a repeated identical write observable: the core
/// keeps one last-write-wins slot with no sequence number, so presence in
/// the slot is the only "this is a new request" signal. A payload the bridge
/// could not deliver is re-stored (see [`bridge_osc52_once`]) rather than
/// left behind.
///
/// Write lock (try_lock: intentional — the bridge runs in about_to_wait; on
/// contention the payload stays pending and the next poll retries).
fn take_pending_osc52(tab: &crate::tab::Tab) -> Option<String> {
    let handle = tab.read_terminal_handle();
    handle.try_write().ok().and_then(|term| {
        let content = term.get_clipboard();
        term.set_clipboard(None);
        content
    })
}

/// Bridge at most one OSC 52 payload for `tab` to the system clipboard.
///
/// `write` is the system-clipboard sink — the real `arboard` write in
/// production, a recording stand-in in tests, so the bridge logic is
/// observable without touching the OS clipboard.
///
/// A payload whose system-clipboard write fails is put back into the core
/// slot so the next poll retries it — but only when no newer payload has
/// arrived meanwhile (the slot is last-write-wins; the program's newest
/// intent must win).
fn bridge_osc52_once(tab: &crate::tab::Tab, write: &mut dyn FnMut(&str) -> Result<(), String>) {
    let Some(content) = take_pending_osc52(tab) else {
        return;
    };

    match write(&content) {
        Ok(()) => {
            crate::debug_info!(
                "CLIPBOARD",
                "OSC 52 synced {} chars to system clipboard",
                content.len()
            );
        }
        Err(e) => {
            log::error!("OSC 52 clipboard sync failed: {}", e);
            let handle = tab.read_terminal_handle();
            if let Some(term) = handle.try_write().ok()
                && term.get_clipboard().is_none()
            {
                term.set_clipboard(Some(content));
            }
        }
    }
}

impl WindowState {
    /// Bridge OSC 52 clipboard writes to the system clipboard.
    ///
    /// Called each frame after `check_trigger_actions()`. Takes the pending
    /// OSC 52 payload from the active tab's terminal and pushes it to the OS
    /// clipboard. A window with no pending request never touches the system
    /// clipboard, so local copies survive tab switches.
    ///
    /// try_lock: intentional — clipboard polling runs in about_to_wait (sync
    /// event loop). On a miss the write is simply retried next frame.
    pub(crate) fn check_clipboard_sync(&mut self) {
        if !self.config.load().clipboard.osc52_clipboard {
            return;
        }

        // SEC-014: probe the core at most once per interval. The probe takes
        // locks and clones the whole stored OSC 52 payload; the interval
        // bounds how often that cost is paid without a change-check first.
        let now = Instant::now();
        if !osc52_poll_due(self.focus_state.osc52_last_poll, now) {
            return;
        }
        self.focus_state.osc52_last_poll = Some(now);

        if let Some(tab) = self.tab_manager.active_tab() {
            // Disjoint field borrows: `tab_manager` read, `input_handler`
            // write.
            bridge_osc52_once(tab, &mut |text| self.input_handler.copy_to_clipboard(text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{bridge_osc52_once, osc52_poll_due, take_pending_osc52};
    use std::time::{Duration, Instant};

    /// OSC 52 set-clipboard for `payload` (base64 data, BEL-terminated) —
    /// the wire form a pane program emits and the mirror's parser stores.
    fn osc52_set(payload_b64: &str) -> Vec<u8> {
        format!("\x1b]52;c;{payload_b64}\x07").into_bytes()
    }

    /// A `WindowState` with no window or renderer — the same seam the mux
    /// manners tests use (`notifications/mux.rs::manners_state`).
    fn bare_state() -> crate::app::window_state::WindowState {
        let runtime = std::sync::Arc::new(
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build test runtime"),
        );
        crate::app::window_state::WindowState::new(crate::config::Config::default(), runtime)
    }

    /// Open a plain local tab and return the WindowState holding it active.
    fn state_with_tab() -> crate::app::window_state::WindowState {
        let mut ws = bare_state();
        let tab_id = ws
            .tab_manager
            .new_tab(
                &ws.config.load(),
                std::sync::Arc::clone(&ws.runtime),
                false,
                None,
            )
            .expect("local tab");
        ws.tab_manager.switch_to(tab_id);
        ws
    }

    /// In a mux tab, `tab.terminal` is the hidden login shell and the focused
    /// pane's mirror holds the daemon output — the bridge must take the
    /// payload from (and only from) the mirror. Both terminals carry DISTINCT
    /// OSC 52 payloads here so the assertions can tell them apart.
    #[test]
    fn osc52_bridge_reads_the_focused_mirror_not_the_hidden_shell() {
        let mut ws = state_with_tab();
        let tab = ws.tab_manager.active_tab().expect("active tab");

        // Hidden shell: what the OLD (buggy) poll read.
        tab.terminal
            .try_read()
            .expect("hidden shell lock")
            .process_data(&osc52_set("aGlkZGVuLXNoZWxs")); // "hidden-shell"

        // Focused mirror: a daemon-pane terminal the layout swapped in,
        // sharing nothing with the tab's hidden shell.
        let mirror = par_term_terminal::TerminalManager::new_with_scrollback(80, 24, 100)
            .expect("mirror terminal without a shell");
        mirror.process_data(&osc52_set("bWlycm9yLXBhbmU=")); // "mirror-pane"
        let pane_manager = crate::pane::PaneManager::new_with_existing_terminal(
            std::sync::Arc::new(tokio::sync::RwLock::new(mirror)),
            None,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );

        let tab = ws
            .tab_manager
            .active_tab_mut()
            .expect("active tab for mutation");
        tab.pane_manager = Some(pane_manager);

        let tab = ws.tab_manager.active_tab().expect("active tab");
        let synced = std::cell::RefCell::new(Vec::<String>::new());
        bridge_osc52_once(tab, &mut |text| {
            synced.borrow_mut().push(text.to_string());
            Ok(())
        });
        assert_eq!(
            synced.borrow().as_slice(),
            ["mirror-pane"],
            "the bridge must read the focused daemon-pane mirror, not the hidden shell"
        );
        let hidden_shell = tab
            .terminal
            .try_read()
            .expect("hidden shell lock")
            .get_clipboard();
        assert_eq!(
            hidden_shell.as_deref(),
            Some("hidden-shell"),
            "the hidden shell's payload must not be consumed by the pane mirror bridge"
        );
    }

    /// Plain tab (no pane manager): the bridge reads the tab terminal itself —
    /// the pre-mux behavior, byte-for-byte.
    #[test]
    fn osc52_bridge_reads_the_tab_terminal_in_a_plain_tab() {
        let ws = state_with_tab();
        let tab = ws.tab_manager.active_tab().expect("active tab");
        assert_eq!(take_pending_osc52(tab), None);
        tab.terminal
            .try_read()
            .expect("tab terminal lock")
            .process_data(&osc52_set("cGxhaW4=")); // "plain"
        assert_eq!(
            take_pending_osc52(tab).as_deref(),
            Some("plain"),
            "the payload set by a program must be taken"
        );
        assert_eq!(
            take_pending_osc52(tab),
            None,
            "the taken payload must be consumed, not left for the next poll"
        );
    }

    /// Card 01a266cd: a repeated identical OSC 52 write must be bridged again
    /// after the clipboard changed by another route. The recorder doubles as
    /// the system-clipboard stand-in: `writes` logs every write and
    /// `clipboard` holds what the clipboard contains after the last write, so
    /// "another route changed the clipboard" is modeled by writing the
    /// stand-in directly, bypassing the bridge. The old per-window dedup
    /// skipped the re-sent payload silently because `last_osc52_clipboard`
    /// still held the text.
    #[test]
    fn osc52_repeated_write_after_clipboard_changed_elsewhere_is_bridged_again() {
        let ws = state_with_tab();
        let tab = ws.tab_manager.active_tab().expect("active tab");

        let writes = std::cell::RefCell::new(Vec::<String>::new());
        let clipboard = std::cell::RefCell::new(String::new());
        let mut write = |text: &str| -> Result<(), String> {
            writes.borrow_mut().push(text.to_string());
            *clipboard.borrow_mut() = text.to_string();
            Ok(())
        };

        let payload = "bGluZS1h"; // "line-a"

        // First write: the bridge syncs it.
        tab.terminal
            .try_read()
            .expect("tab terminal lock")
            .process_data(&osc52_set(payload));
        bridge_osc52_once(tab, &mut write);
        assert_eq!(
            writes.borrow().as_slice(),
            ["line-a"],
            "first write must be synced"
        );

        // Another route changes the system clipboard (a local copy), without
        // par-term knowing.
        *clipboard.borrow_mut() = "local-copy".to_string();

        // The program writes the SAME lines again — one complete OSC 52
        // request (verified on the par-mux side).
        tab.terminal
            .try_read()
            .expect("tab terminal lock")
            .process_data(&osc52_set(payload));

        bridge_osc52_once(tab, &mut write);
        assert_eq!(
            writes.borrow().as_slice(),
            ["line-a", "line-a"],
            "the repeated identical write must reach the clipboard again, not be deduped away"
        );
        assert_eq!(
            clipboard.borrow().as_str(),
            "line-a",
            "the re-sent lines must be what the clipboard holds afterwards"
        );
    }

    /// A window with no pending request must never touch the system
    /// clipboard: `None` in the core slot means "no request", and writing
    /// nothing is what keeps local copies (and image clipboards) intact
    /// across tab switches and idle polls.
    #[test]
    fn osc52_bridge_with_no_pending_request_never_writes() {
        let ws = state_with_tab();
        let tab = ws.tab_manager.active_tab().expect("active tab");

        let synced = std::cell::RefCell::new(Vec::<String>::new());
        let mut write = |text: &str| -> Result<(), String> {
            synced.borrow_mut().push(text.to_string());
            Ok(())
        };

        // Idle poll: nothing pending, nothing written.
        bridge_osc52_once(tab, &mut write);

        // A payload, bridged — then the slot is empty again (consumed).
        tab.terminal
            .try_read()
            .expect("tab terminal lock")
            .process_data(&osc52_set("bG9jYWwtY29weQ==")); // "local-copy"
        bridge_osc52_once(tab, &mut write);
        assert_eq!(synced.borrow().as_slice(), ["local-copy"]);

        // Subsequent idle polls must not rewrite or clobber.
        bridge_osc52_once(tab, &mut write);
        bridge_osc52_once(tab, &mut write);
        assert_eq!(
            synced.borrow().as_slice(),
            ["local-copy"],
            "an empty slot is not a request; the bridge must stay silent"
        );
    }

    /// A failed system-clipboard write must not swallow the payload: it is
    /// re-stored so the next poll retries — unless a newer payload arrived
    /// meanwhile, in which case the program's newest intent wins.
    #[test]
    fn osc52_failed_write_restores_the_payload_for_retry() {
        let ws = state_with_tab();
        let tab = ws.tab_manager.active_tab().expect("active tab");

        tab.terminal
            .try_read()
            .expect("tab terminal lock")
            .process_data(&osc52_set("cmV0cnk=")); // "retry"

        // The write fails (clipboard service busy, say).
        let mut fail = |_: &str| -> Result<(), String> { Err("busy".to_string()) };
        bridge_osc52_once(tab, &mut fail);

        // The payload is back in the slot for the next poll...
        assert_eq!(
            tab.terminal
                .try_read()
                .expect("tab terminal lock")
                .get_clipboard()
                .as_deref(),
            Some("retry"),
            "a failed write must re-store the payload instead of dropping it"
        );

        // ...and the retry delivers it.
        let synced = std::cell::RefCell::new(Vec::<String>::new());
        bridge_osc52_once(tab, &mut |text| {
            synced.borrow_mut().push(text.to_string());
            Ok(())
        });
        assert_eq!(synced.borrow().as_slice(), ["retry"]);
    }

    /// SEC-014: the first tick polls, an immediate re-tick does not probe
    /// again, and after the interval the probe is allowed. The gating helper
    /// is pure; the real poll also writes the system clipboard, so the
    /// throttle is exercised through it.
    #[test]
    fn osc52_poll_throttles_repeated_ticks() {
        let t0 = Instant::now();
        assert!(
            osc52_poll_due(None, t0),
            "the first tick must poll (no prior stamp)"
        );
        let t1 = t0 + Duration::from_millis(10);
        assert!(
            !osc52_poll_due(Some(t0), t1),
            "a tick 10ms after the last poll must skip"
        );
        let t2 = t0 + Duration::from_millis(60);
        assert!(
            osc52_poll_due(Some(t0), t2),
            "a tick past the interval must poll again"
        );
    }
}
