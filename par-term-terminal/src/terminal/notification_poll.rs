//! Notification and budget-refusal polling for one terminal.
//!
//! OSC notifications and ENH-062 budget refusals are queued by the core while
//! it processes input. [`TerminalManager::poll_notifications_and_budget_events`]
//! is the one poll the event loop runs per terminal and iteration; it returns
//! before taking the core terminal lock while nothing can be queued.

use super::{BudgetRefusal, TerminalManager};
use std::sync::atomic::Ordering;

impl TerminalManager {
    /// Take pending refusals by the core's unified untrusted-output memory
    /// budget (ENH-062): one aggregate cap over the graphics store, the
    /// in-flight iTerm2 multipart buffer, and file-transfer payloads. Uses
    /// the core's subscription-filtered drain so other terminal events stay
    /// queued for their own consumers.
    ///
    /// This always takes the terminal lock. The event loop uses
    /// [`Self::poll_notifications_and_budget_events`], which skips it while
    /// nothing can be queued.
    pub fn take_budget_events(&self) -> Vec<BudgetRefusal> {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.set_event_subscription(
            std::iter::once(
                par_term_emu_core_rust::terminal::TerminalEventKind::OutputBudgetExceeded,
            )
            .collect(),
        );
        term.poll_subscribed_events()
            .into_iter()
            .filter_map(|event| match event {
                par_term_emu_core_rust::terminal::TerminalEvent::OutputBudgetExceeded {
                    store,
                    bytes,
                } => Some(BudgetRefusal { store, bytes }),
                _ => None,
            })
            .collect()
    }

    /// Poll this terminal for OSC notifications and budget refusals, skipping
    /// the terminal lock when nothing can be queued.
    ///
    /// Notifications and refusals are only produced by processing terminal
    /// input. The core reader advances its update generation before each chunk
    /// it processes (and once more when the child exits), and the daemon-feed
    /// paths set [`Self::notification_input_pending`], because without the
    /// `mux` feature they cannot move that generation. Both are lock-free, so
    /// an idle poll costs one uncontended `pty_session` lock and no terminal
    /// lock.
    ///
    /// The stamps of the last poll are only advanced once the terminal lock is
    /// held, so a poll that lost the outer lock retries on the next iteration
    /// instead of waiting for more input.
    pub fn poll_notifications_and_budget_events(
        &self,
    ) -> (
        Vec<par_term_emu_core_rust::terminal::Notification>,
        Vec<BudgetRefusal>,
    ) {
        let pty = self.pty_session.lock();
        let generation = pty.update_generation();
        if generation
            == self
                .last_notification_poll_generation
                .load(Ordering::Acquire)
            && !self.notification_input_pending.load(Ordering::Acquire)
        {
            return (Vec::new(), Vec::new());
        }
        let terminal = pty.terminal();
        let mut term = terminal.write();
        // Recorded before the drains. Input cannot be processed in between:
        // the reader and the feed paths contend on the terminal lock this
        // guard holds, and a feed that waits sets the pending flag after.
        self.last_notification_poll_generation
            .store(generation, Ordering::Release);
        self.notification_input_pending
            .store(false, Ordering::Release);

        let notifications = term.take_notifications();
        let refusals = if self.budget_subscription_set.load(Ordering::Acquire) {
            term.poll_subscribed_events()
        } else {
            term.set_event_subscription(
                std::iter::once(
                    par_term_emu_core_rust::terminal::TerminalEventKind::OutputBudgetExceeded,
                )
                .collect(),
            );
            self.budget_subscription_set.store(true, Ordering::Release);
            term.poll_subscribed_events()
        }
        .into_iter()
        .filter_map(|event| match event {
            par_term_emu_core_rust::terminal::TerminalEvent::OutputBudgetExceeded {
                store,
                bytes,
            } => Some(BudgetRefusal { store, bytes }),
            _ => None,
        })
        .collect();
        (notifications, refusals)
    }
}
