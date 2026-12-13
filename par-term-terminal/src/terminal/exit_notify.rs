//! Bridge the core's per-session exit callback to a tokio `Notify`.
//!
//! Core 0.99.0 lets an embedder register an `ExitCallback` on the
//! `PtySession`: it fires on the PTY reader thread at EOF/read error and on
//! whichever thread observes the exit through `try_wait`/`wait`/`kill`,
//! possibly more than once per child, and carries nothing — it only says
//! "look now". This module registers that callback at session construction
//! and exposes the wake handle, so the tab refresh loop can react to a
//! child's death immediately instead of waiting out its poll interval (up to
//! 1 s on a backoffed inactive tab, where a shell that dies without final
//! output used to leave the window frozen until the next tick).

use super::TerminalManager;
use par_term_emu_core_rust::pty_session::PtySession;
use std::sync::Arc;

/// Register the core's exit callback on a freshly built `PtySession`,
/// returning the wake handle to store on the manager.
pub(crate) fn wire(pty_session: &mut PtySession) -> Arc<tokio::sync::Notify> {
    let notify = Arc::new(tokio::sync::Notify::new());
    pty_session.set_exit_callback({
        let notify = Arc::clone(&notify);
        Arc::new(move || notify.notify_one())
    });
    notify
}

impl TerminalManager {
    /// The notify the core's exit callback pokes when the session's child is
    /// gone. May fire more than once per child; carries nothing. A permit
    /// stored while nothing is awaiting makes the next `notified().await`
    /// return immediately, so a wake is never lost when this handle is
    /// fetched after the callback already fired.
    pub fn exit_notify(&self) -> Arc<tokio::sync::Notify> {
        Arc::clone(&self.exit_notify)
    }
}
