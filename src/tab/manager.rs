//! Tab manager for coordinating multiple terminal tabs within a window

use super::{Tab, TabId};
use crate::LogErr;
use crate::config::Config;
use crate::profile::Profile;
use anyhow::Result;
use std::sync::Arc;
use tokio::runtime::Runtime;

/// Manages multiple terminal tabs within a single window
pub struct TabManager {
    /// All tabs in this window, in order
    pub(super) tabs: Vec<Tab>,
    /// Currently active tab ID
    pub(super) active_tab_id: Option<TabId>,
    /// The tab that was active before the current one (UX.md A10, tmux
    /// `last-window`). May name a tab that has since closed; readers check.
    pub(super) previous_active_tab_id: Option<TabId>,
    /// Counter for generating unique tab IDs
    next_tab_id: TabId,
}

impl TabManager {
    /// Create a new empty tab manager
    pub fn new() -> Self {
        Self {
            tabs: Vec::new(),
            active_tab_id: None,
            previous_active_tab_id: None,
            next_tab_id: 1,
        }
    }

    /// Set the active tab, flipping is_active flags on old and new tabs
    pub(super) fn set_active_tab(&mut self, id: Option<TabId>) {
        use std::sync::atomic::Ordering;
        // Deactivate old tab and its panes
        if let Some(old_id) = self.active_tab_id
            && let Some(old_tab) = self.tabs.iter().find(|t| t.id == old_id)
        {
            old_tab.is_active.store(false, Ordering::Relaxed);
            if let Some(ref pm) = old_tab.pane_manager {
                for pane in pm.all_panes() {
                    pane.is_active.store(false, Ordering::Relaxed);
                }
            }
        }
        // Activate new tab and its panes
        if let Some(new_id) = id
            && let Some(new_tab) = self.tabs.iter().find(|t| t.id == new_id)
        {
            new_tab.is_active.store(true, Ordering::Relaxed);
            if let Some(ref pm) = new_tab.pane_manager {
                for pane in pm.all_panes() {
                    pane.is_active.store(true, Ordering::Relaxed);
                }
            }
        }
        if self.active_tab_id != id && self.active_tab_id.is_some() {
            self.previous_active_tab_id = self.active_tab_id;
        }
        self.active_tab_id = id;
    }

    /// Create a new tab and return its ID
    ///
    /// # Arguments
    /// * `config` - Terminal configuration
    /// * `runtime` - Tokio runtime for async operations
    /// * `inherit_cwd_from_active` - Whether to inherit working directory from active tab
    /// * `grid_size` - Optional (cols, rows) override for initial terminal size.
    ///   When provided, these dimensions are used instead of config.cols/rows.
    ///   This is important when the renderer has already calculated the correct
    ///   grid size accounting for tab bar height.
    pub fn new_tab(
        &mut self,
        config: &Config,
        runtime: Arc<Runtime>,
        inherit_cwd_from_active: bool,
        grid_size: Option<(usize, usize)>,
    ) -> Result<TabId> {
        // Optionally inherit working directory from active tab
        let working_dir = if inherit_cwd_from_active {
            self.active_tab().and_then(|tab| tab.get_cwd())
        } else {
            None
        };

        let id = self.next_tab_id;
        self.next_tab_id += 1;

        let tab_number = self.next_default_number();
        let tab = Tab::new(id, tab_number, config, runtime, working_dir, grid_size)?;
        self.tabs.push(tab);

        // Always switch to the new tab
        self.set_active_tab(Some(id));

        log::info!("Created new tab {} (total: {})", id, self.tabs.len());

        Ok(id)
    }

    /// Create a new tab with a specific working directory
    ///
    /// Used by arrangement restore to create tabs with saved CWDs.
    pub fn new_tab_with_cwd(
        &mut self,
        config: &Config,
        runtime: Arc<Runtime>,
        working_dir: Option<String>,
        grid_size: Option<(usize, usize)>,
    ) -> Result<TabId> {
        let id = self.next_tab_id;
        self.next_tab_id += 1;

        let tab_number = self.next_default_number();
        let tab = Tab::new(id, tab_number, config, runtime, working_dir, grid_size)?;
        self.tabs.push(tab);

        // Always switch to the new tab
        self.set_active_tab(Some(id));

        log::info!(
            "Created new tab {} with cwd (total: {})",
            id,
            self.tabs.len()
        );

        Ok(id)
    }

    /// Create a new tab from a profile configuration
    ///
    /// The profile specifies the working directory, command, and tab name.
    ///
    /// # Arguments
    /// * `config` - Terminal configuration
    /// * `runtime` - Tokio runtime for async operations
    /// * `profile` - Profile configuration to use
    /// * `grid_size` - Optional (cols, rows) override for initial terminal size
    pub fn new_tab_from_profile(
        &mut self,
        config: &Config,
        runtime: Arc<Runtime>,
        profile: &Profile,
        grid_size: Option<(usize, usize)>,
    ) -> Result<TabId> {
        let id = self.next_tab_id;
        self.next_tab_id += 1;

        let tab = Tab::new_from_profile(id, config, runtime, profile, grid_size)?;
        self.tabs.push(tab);

        // Always switch to the new tab
        self.set_active_tab(Some(id));

        log::info!(
            "Created new tab {} from profile '{}' (total: {})",
            id,
            profile.name,
            self.tabs.len()
        );

        Ok(id)
    }

    /// Close a tab by ID
    /// Returns true if this was the last tab (window should close)
    pub fn close_tab(&mut self, id: TabId) -> bool {
        let index = self.tabs.iter().position(|t| t.id == id);

        if let Some(idx) = index {
            log::info!("Closing tab {} (index {})", id, idx);

            // Remove the tab
            self.tabs.remove(idx);

            // If we closed the active tab, switch to another
            if self.active_tab_id == Some(id) {
                // Prefer a VISIBLE successor: the nearest visible tab at or
                // after the closed tab's index, else the nearest visible
                // before it. The raw successor index can name a hidden tab
                // (mux gateway, hidden last-pane tabs), whose content then
                // renders while the visible-only tab bar highlights
                // nothing — the "highlighted tab does not change"
                // sighting. The raw clamp stays as the fallback for the
                // all-hidden case.
                let new_id = self
                    .tabs
                    .iter()
                    .skip(idx)
                    .find(|t| !t.is_hidden)
                    .or_else(|| self.tabs.iter().take(idx).rev().find(|t| !t.is_hidden))
                    .or_else(|| self.tabs.get(idx.min(self.tabs.len().saturating_sub(1))))
                    .map(|t| t.id);
                self.set_active_tab(new_id);
            }

            // Renumber tabs that still have default titles
            self.renumber_default_tabs();
        }

        self.tabs.is_empty()
    }

    /// Close one tab through the fast-shutdown path.
    ///
    /// Remove the tab and stop refresh tasks on the caller. Log finalization,
    /// PTY kill/reap, and release of the tab's terminal references run on a
    /// background worker. Same return contract as [`Self::close_tab`].
    pub fn close_tab_fast(&mut self, id: TabId) -> bool {
        let Some((mut tab, is_empty)) = self.remove_tab(id) else {
            return self.tabs.is_empty();
        };
        tab.stop_refresh_task();
        let mut terminal_arcs = vec![Arc::clone(&tab.terminal)];
        let mut session_loggers = vec![Arc::clone(&tab.session_logger)];
        if let Some(ref mut pm) = tab.pane_manager {
            for pane in pm.all_panes_mut() {
                pane.stop_refresh_task();
                session_loggers.push(Arc::clone(&pane.session_logger));
                terminal_arcs.push(Arc::clone(&pane.terminal));
                pane.shutdown_fast = true;
            }
        }
        tab.shutdown_fast = true;

        // Release every Tab/Pane reference before the worker can drop its
        // copies. Otherwise the last Arc could still be dropped here.
        drop(tab);

        #[cfg(test)]
        let before_pty_cleanup = tests::BEFORE_PTY_CLEANUP.take();
        spawn_tab_cleanup(move || {
            #[cfg(test)]
            if let Some(hook) = before_pty_cleanup {
                hook();
            }

            for logger_arc in session_loggers {
                // Taking the logger also breaks the v3 exporter cycle:
                // terminal callback -> logger slot -> exporter -> terminal.
                let logger = logger_arc.lock().take();
                if let Some(mut logger) = logger {
                    logger.stop().warn_on_err("session logger stop");
                }
            }
            for arc in &terminal_arcs {
                if let Ok(mut term) = arc.try_write()
                    && term.is_running()
                {
                    term.kill().warn_on_err("mux pty kill");
                }
            }
            drop(terminal_arcs);
        });
        is_empty
    }

    /// Remove a tab by ID without dropping it, returning the live Tab.
    ///
    /// Handles active tab switching and renumbering just like `close_tab`,
    /// but returns the `Tab` so the caller can keep it alive.
    ///
    /// Returns `Some((tab, is_empty))` if the tab was found, `None` otherwise.
    pub fn remove_tab(&mut self, id: TabId) -> Option<(Tab, bool)> {
        let idx = self.tabs.iter().position(|t| t.id == id)?;

        log::info!("Removing tab {} (index {}) without dropping", id, idx);

        let tab = self.tabs.remove(idx);

        // If we removed the active tab, switch to another
        if self.active_tab_id == Some(id) {
            // Same visible-first successor rule as `close_tab` above: the
            // raw successor index can name a hidden tab, whose content
            // would render with nothing highlighted in the tab bar.
            let new_id = self
                .tabs
                .iter()
                .skip(idx)
                .find(|t| !t.is_hidden)
                .or_else(|| self.tabs.iter().take(idx).rev().find(|t| !t.is_hidden))
                .or_else(|| self.tabs.get(idx.min(self.tabs.len().saturating_sub(1))))
                .map(|t| t.id);
            self.set_active_tab(new_id);
        }

        self.renumber_default_tabs();
        let is_empty = self.tabs.is_empty();
        Some((tab, is_empty))
    }

    /// Insert a live Tab at a specific index and make it active.
    ///
    /// The index is clamped to `0..=self.tabs.len()`.
    ///
    /// Returns the id the tab holds afterwards, which is **not** always the id
    /// it arrived with.
    ///
    /// A tab arriving from another window ("Move Tab to Window") brings that
    /// window's id with it, and ids are allocated per manager, so the incoming
    /// id can already belong to a tab here — window A's tab 2 landing in a
    /// window that already holds ids 1 and 2. `get_tab` is a linear scan, so a
    /// duplicate would make every id-keyed lookup resolve to whichever tab sits
    /// first: setting a badge, writing an approved automation action, or
    /// closing "that" tab would hit an unrelated terminal. A colliding tab is
    /// therefore renumbered from this manager's counter.
    ///
    /// Advancing the counter past the id it ends up with keeps this window from
    /// later handing the same id to a new tab, which is what makes a `TabId`
    /// safe to hold across frames — a queued automation confirmation, an
    /// "Always Allow" grant, a deferred script action — instead of silently
    /// resolving to an unrelated terminal once the original tab is gone.
    ///
    /// A caller that captured the id before the move must use the returned
    /// value: the pre-move id may now name a different tab, or no tab at all.
    #[must_use = "a renumbered tab is only reachable through the returned id"]
    pub fn insert_tab_at(&mut self, mut tab: Tab, index: usize) -> TabId {
        let clamped = index.min(self.tabs.len());

        if self.tabs.iter().any(|t| t.id == tab.id) {
            // `next_tab_id` is always past every id in `tabs`, so it is free.
            let renumbered = self.next_tab_id;
            log::info!(
                "Inserted tab id {} is already taken in this window; renumbering it to {}",
                tab.id,
                renumbered
            );
            tab.id = renumbered;
        }

        let id = tab.id;
        self.next_tab_id = self.next_tab_id.max(id.saturating_add(1));
        self.tabs.insert(clamped, tab);
        self.set_active_tab(Some(id));
        self.renumber_default_tabs();

        // Guard the mutation rather than `get_tab`: this is the only path by
        // which a tab this manager did not allocate enters `tabs`, and the
        // lookups run per frame and inside loops.
        debug_assert_eq!(
            self.tabs.iter().filter(|t| t.id == id).count(),
            1,
            "tab id {id} is not unique after insert"
        );

        log::info!(
            "Inserted tab {} at index {} (total: {})",
            id,
            clamped,
            self.tabs.len()
        );
        id
    }

    /// The lowest "Tab N" number no tab in this window holds.
    pub(super) fn next_default_number(&self) -> usize {
        (1..)
            .find(|n| !self.tabs.iter().any(|t| t.default_number == *n))
            .unwrap_or(1)
    }

    /// Refresh default "Tab N" titles from each tab's stored number (UX.md
    /// TW10: closing or moving another tab never renumbers this one). A tab
    /// with no number, or one whose number another tab already holds (a tab
    /// moved in from another window), gets the lowest free number.
    pub(super) fn renumber_default_tabs(&mut self) {
        for idx in 0..self.tabs.len() {
            let number = self.tabs[idx].default_number;
            let taken = self.tabs[..idx].iter().any(|t| t.default_number == number);
            if number == 0 || taken {
                self.tabs[idx].default_number = 0;
                self.tabs[idx].default_number = self.next_default_number();
            }
        }
        for tab in &mut self.tabs {
            let number = tab.default_number;
            tab.set_default_title(number);
        }
    }

    /// Get a reference to the active tab
    pub fn active_tab(&self) -> Option<&Tab> {
        self.active_tab_id
            .and_then(|id| self.tabs.iter().find(|t| t.id == id))
    }

    /// Get a mutable reference to the active tab
    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let active_id = self.active_tab_id;
        active_id.and_then(move |id| self.tabs.iter_mut().find(|t| t.id == id))
    }

    /// Get the number of tabs
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// Get the number of visible (non-hidden) tabs
    pub fn visible_tab_count(&self) -> usize {
        self.tabs.iter().filter(|t| !t.is_hidden).count()
    }

    /// Get all visible (non-hidden) tabs as a slice-like iterator
    pub fn visible_tabs(&self) -> Vec<&Tab> {
        self.tabs.iter().filter(|t| !t.is_hidden).collect()
    }

    /// Check if there are multiple tabs
    pub fn has_multiple_tabs(&self) -> bool {
        self.tabs.len() > 1
    }

    /// Get the active tab ID
    pub fn active_tab_id(&self) -> Option<TabId> {
        self.active_tab_id
    }

    /// Get all tabs as a slice
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// Get all tabs as mutable slice
    pub fn tabs_mut(&mut self) -> &mut [Tab] {
        &mut self.tabs
    }

    /// Drain all tabs from the manager, returning them without dropping
    ///
    /// This is used during fast shutdown to extract tabs so their terminals
    /// can be dropped on background threads in parallel.
    pub fn drain_tabs(&mut self) -> Vec<Tab> {
        self.set_active_tab(None);
        std::mem::take(&mut self.tabs)
    }

    /// Get a tab by ID
    pub fn get_tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    /// Get a mutable reference to a tab by ID
    pub fn get_tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// Mark non-active tabs as having activity when they receive output
    pub fn mark_activity(&mut self, tab_id: TabId) {
        if Some(tab_id) != self.active_tab_id
            && let Some(tab) = self.get_tab_mut(tab_id)
        {
            tab.activity.has_activity = true;
        }
    }

    /// Update titles for all tabs
    pub fn update_all_titles(
        &mut self,
        title_mode: par_term_config::TabTitleMode,
        remote_format: par_term_config::RemoteTabTitleFormat,
        remote_osc_priority: bool,
    ) {
        for tab in &mut self.tabs {
            tab.update_title(title_mode, remote_format, remote_osc_priority);
        }
    }

    /// Duplicate a specific tab by ID (creates new tab with same working directory and color)
    ///
    /// # Arguments
    /// * `source_tab_id` - The ID of the tab to duplicate
    /// * `config` - Terminal configuration
    /// * `runtime` - Tokio runtime for async operations
    /// * `grid_size` - Optional (cols, rows) override for initial terminal size
    pub fn duplicate_tab_by_id(
        &mut self,
        source_tab_id: TabId,
        config: &Config,
        runtime: Arc<Runtime>,
        grid_size: Option<(usize, usize)>,
    ) -> Result<Option<TabId>> {
        // Gather properties from source tab
        let source_idx = self.tabs.iter().position(|t| t.id == source_tab_id);
        let source_idx = match source_idx {
            Some(idx) => idx,
            None => return Ok(None),
        };
        let working_dir = self.tabs[source_idx].get_cwd();
        let custom_color = self.tabs[source_idx].custom_color;
        let custom_icon = self.tabs[source_idx].custom_icon.clone();

        let id = self.next_tab_id;
        self.next_tab_id += 1;

        let tab_number = self.next_default_number();
        let mut tab = Tab::new(id, tab_number, config, runtime, working_dir, grid_size)?;

        // Copy tab color from source
        if let Some(color) = custom_color {
            tab.set_custom_color(color);
        }

        // Copy custom icon from source
        tab.custom_icon = custom_icon;

        // Insert after source tab
        self.tabs.insert(source_idx + 1, tab);

        self.set_active_tab(Some(id));
        Ok(Some(id))
    }

    /// Create and insert a new tab wrapping an existing Pane.
    ///
    /// The pane's PTY, scroll state, and session logger are preserved.
    /// No new shell is spawned. Returns the new tab's ID.
    pub fn new_tab_from_pane(
        &mut self,
        pane: crate::pane::Pane,
        config: &Config,
        runtime: Arc<Runtime>,
        insert_after: Option<TabId>,
    ) -> TabId {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let tab_number = self.next_default_number();
        let tab = crate::tab::Tab::new_from_pane(id, pane, config, runtime, tab_number);

        let insert_idx = insert_after
            .and_then(|after_id| self.tabs.iter().position(|t| t.id == after_id))
            .map(|idx| idx + 1)
            .unwrap_or(self.tabs.len());

        self.tabs.insert(insert_idx, tab);
        self.set_active_tab(Some(id));
        self.renumber_default_tabs();
        id
    }

    /// Append an already-built tab, for tests that need a populated manager
    /// without spawning shells (pair with [`Tab::new_stub`]).
    #[cfg(test)]
    pub(crate) fn push_tab_for_test(&mut self, tab: Tab) {
        self.next_tab_id = self.next_tab_id.max(tab.id + 1);
        if self.active_tab_id.is_none() {
            self.active_tab_id = Some(tab.id);
        }
        self.tabs.push(tab);
    }

    /// Get index of active tab (0-based)
    pub fn active_tab_index(&self) -> Option<usize> {
        self.active_tab_id
            .and_then(|id| self.tabs.iter().position(|t| t.id == id))
    }

    /// Clean up closed/dead tabs
    pub fn cleanup_dead_tabs(&mut self) {
        let dead_tabs: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|t| !t.is_running())
            .map(|t| t.id)
            .collect();

        for id in dead_tabs {
            log::info!("Cleaning up dead tab {}", id);
            self.close_tab(id);
        }
    }
}

fn spawn_tab_cleanup(cleanup: impl FnOnce() + Send + 'static) {
    // Builder::spawn drops the closure on failure. Keep the cleanup job
    // separately so that failure cannot skip logger finalization or PTY kill.
    let pending = Arc::new(parking_lot::Mutex::new(Some(cleanup)));
    let worker_pending = Arc::clone(&pending);
    if let Err(err) = std::thread::Builder::new()
        .name("mux-tab-cleanup".into())
        .spawn(move || {
            let cleanup = worker_pending.lock().take();
            if let Some(cleanup) = cleanup {
                cleanup();
            }
        })
    {
        log::warn!("Failed to start mux tab cleanup worker: {err}; cleaning up inline");
        let cleanup = pending.lock().take();
        if let Some(cleanup) = cleanup {
            cleanup();
        }
    }
}

impl Default for TabManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::runtime::Builder;

    fn test_runtime() -> Arc<tokio::runtime::Runtime> {
        Arc::new(
            Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build test runtime"),
        )
    }

    /// Create a TabManager with mock tabs for testing (no PTY, no runtime)
    fn manager_with_ids(ids: &[TabId]) -> TabManager {
        let mut mgr = TabManager::new();
        for &id in ids {
            let tab_number = mgr.tabs.len() + 1;
            // Create a minimal tab struct directly for testing
            mgr.tabs.push(Tab::new_stub(id, tab_number));
            mgr.next_tab_id = mgr.next_tab_id.max(id + 1);
        }
        if let Some(last) = ids.last() {
            mgr.active_tab_id = Some(*last);
        }
        mgr
    }

    thread_local! {
        pub(super) static BEFORE_PTY_CLEANUP: std::cell::Cell<Option<Box<dyn FnOnce() + Send>>> =
            const { std::cell::Cell::new(None) };
    }

    #[test]
    fn close_tab_fast_returns_while_terminal_cleanup_is_held() {
        use std::sync::mpsc;
        use std::thread;
        use std::time::Duration;

        struct ReportDrop(mpsc::Sender<thread::ThreadId>);
        impl Drop for ReportDrop {
            fn drop(&mut self) {
                let _ = self.0.send(thread::current().id());
            }
        }

        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let (closed_tx, closed_rx) = mpsc::channel();
        let (drop_tx, drop_rx) = mpsc::channel();
        let caller = thread::spawn(move || {
            let mut mgr = manager_with_ids(&[1, 2]);
            let terminal = &mgr.get_tab(2).unwrap().terminal;
            let weak = Arc::downgrade(terminal);
            // Nothing else owns this callback: its capture drops with the stub PTY.
            let probe = ReportDrop(drop_tx);
            terminal.blocking_read().set_output_callback(move |_| {
                let _keep_capture = &probe;
            });
            BEFORE_PTY_CLEANUP.set(Some(Box::new(move || {
                let _ = entered_tx.send(thread::current().id());
                let _ = release_rx.recv();
            })));

            let was_last = mgr.close_tab_fast(2);
            closed_tx
                .send((was_last, mgr.tab_count(), mgr.active_tab_id(), weak))
                .unwrap();
        });

        // Timeouts bound failures. The success condition is channel ordering,
        // independent of actual PTY teardown time.
        let deadline = Duration::from_secs(5);
        let worker = entered_rx.recv_timeout(deadline).expect("cleanup entered");
        let closed = closed_rx.recv_timeout(deadline);
        let drop_while_held = drop_rx.try_recv();
        drop(release_tx);
        let caller_id = caller.thread().id();
        caller.join().expect("close caller finished");

        let (was_last, tab_count, active, terminal) =
            closed.expect("close must return before cleanup is released");
        assert!(!was_last);
        assert_eq!(tab_count, 1);
        assert_eq!(active, Some(1));
        assert_eq!(drop_while_held, Err(mpsc::TryRecvError::Empty));
        assert_ne!(worker, caller_id);
        assert_eq!(
            drop_rx.recv_timeout(deadline).expect("terminal dropped"),
            worker
        );
        assert!(terminal.upgrade().is_none());
    }

    fn titles(mgr: &TabManager) -> Vec<String> {
        mgr.tabs.iter().map(|t| t.title.clone()).collect()
    }

    /// UX.md TW10: closing or moving a tab leaves the others' default
    /// titles alone, and a new tab takes the lowest free number.
    #[test]
    fn default_titles_do_not_renumber() {
        let mut mgr = manager_with_ids(&[1, 2, 3]);
        mgr.close_tab(2);
        assert_eq!(titles(&mgr), ["Tab 1", "Tab 3"]);
        mgr.move_tab(3, -1);
        assert_eq!(titles(&mgr), ["Tab 3", "Tab 1"]);
        assert_eq!(mgr.next_default_number(), 2);
    }

    /// A tab arriving from another window keeps its number unless a tab
    /// here already holds it.
    #[test]
    fn inserted_tab_with_a_taken_number_gets_the_lowest_free_one() {
        let mut mgr = manager_with_ids(&[1, 2, 3]);
        mgr.close_tab(1);
        let incoming = Tab::new_stub(9, 3);
        let _ = mgr.insert_tab_at(incoming, 2);
        assert_eq!(titles(&mgr), ["Tab 2", "Tab 3", "Tab 1"]);
    }

    /// Closing the active tab with a hidden tab at the raw successor index
    /// must activate a VISIBLE tab, not the hidden one: content renders by
    /// `active_tab_id` while the tab bar highlights only visible tabs, so
    /// a hidden successor shows content with nothing highlighted
    /// (sighting 2026-12-20: "an existing tab is displayed but the
    /// highlighted tab does not change").
    #[test]
    fn closing_the_active_tab_activates_a_visible_successor_not_a_hidden_one() {
        // Hidden tab directly after the closed one: skip to the next
        // visible follower.
        let mut mgr = manager_with_ids(&[1, 2, 3]);
        mgr.tabs[1].is_hidden = true;
        mgr.set_active_tab(Some(1));
        let _was_last = mgr.close_tab(1);
        assert_eq!(mgr.active_tab_id(), Some(3));
        assert!(!mgr.get_tab(3).unwrap().is_hidden);
        assert!(mgr.get_tab(2).unwrap().is_hidden);

        // No visible follower: nearest visible BEFORE the closed tab.
        let mut mgr = manager_with_ids(&[4, 5, 6]);
        mgr.tabs[1].is_hidden = true;
        mgr.set_active_tab(Some(6));
        mgr.close_tab(6);
        assert_eq!(mgr.active_tab_id(), Some(4));

        // Every remaining tab hidden: raw clamp fallback (unchanged
        // behavior — a hidden tab activates; lifecycle's re-show rule
        // covers the render).
        let mut mgr = manager_with_ids(&[7, 8]);
        mgr.tabs[0].is_hidden = true;
        mgr.close_tab(8);
        assert_eq!(mgr.active_tab_id(), Some(7));

        // remove_tab (the close_tab_fast / mux teardown path) behaves the
        // same.
        let mut mgr = manager_with_ids(&[9, 10, 11]);
        mgr.tabs[1].is_hidden = true;
        mgr.set_active_tab(Some(9));
        let (_, was_empty) = mgr.remove_tab(9).expect("tab present");
        assert!(!was_empty);
        assert_eq!(mgr.active_tab_id(), Some(11));
    }

    /// UX.md TW9: keyboard tab moves stop at the ends instead of wrapping.
    #[test]
    fn move_tab_stops_at_the_ends() {
        let mut mgr = manager_with_ids(&[1, 2, 3]);
        mgr.move_tab(1, -1);
        mgr.move_tab(3, 1);
        let ids: Vec<TabId> = mgr.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        mgr.move_tab(1, 1);
        let ids: Vec<TabId> = mgr.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![2, 1, 3]);
    }

    #[test]
    fn move_tab_to_index_forward() {
        let mut mgr = manager_with_ids(&[1, 2, 3, 4]);
        // Move tab 1 from index 0 to index 2
        assert!(mgr.move_tab_to_index(1, 2));
        let ids: Vec<TabId> = mgr.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![2, 3, 1, 4]);
    }

    #[test]
    fn move_tab_to_index_backward() {
        let mut mgr = manager_with_ids(&[1, 2, 3, 4]);
        // Move tab 3 from index 2 to index 0
        assert!(mgr.move_tab_to_index(3, 0));
        let ids: Vec<TabId> = mgr.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![3, 1, 2, 4]);
    }

    #[test]
    fn move_tab_to_index_same_position() {
        let mut mgr = manager_with_ids(&[1, 2, 3]);
        // Moving to same position is a no-op
        assert!(!mgr.move_tab_to_index(2, 1));
        let ids: Vec<TabId> = mgr.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn move_tab_to_index_out_of_bounds_clamped() {
        let mut mgr = manager_with_ids(&[1, 2, 3]);
        // Target index 100 should clamp to last position (2)
        assert!(mgr.move_tab_to_index(1, 100));
        let ids: Vec<TabId> = mgr.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![2, 3, 1]);
    }

    #[test]
    fn move_tab_to_index_invalid_id() {
        let mut mgr = manager_with_ids(&[1, 2, 3]);
        // Non-existent tab ID returns false
        assert!(!mgr.move_tab_to_index(99, 0));
        let ids: Vec<TabId> = mgr.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn move_tab_to_index_to_end() {
        let mut mgr = manager_with_ids(&[1, 2, 3]);
        // Move first tab to last position
        assert!(mgr.move_tab_to_index(1, 2));
        let ids: Vec<TabId> = mgr.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![2, 3, 1]);
    }

    #[test]
    fn move_tab_to_index_to_start() {
        let mut mgr = manager_with_ids(&[1, 2, 3]);
        // Move last tab to first position
        assert!(mgr.move_tab_to_index(3, 0));
        let ids: Vec<TabId> = mgr.tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![3, 1, 2]);
    }

    #[test]
    #[ignore = "requires PTY spawn"]
    fn remove_insert_round_trip_preserves_tab_fields() {
        let mut mgr = TabManager::new();
        let config = Config::default();
        let runtime = test_runtime();

        // Create two tabs so removing one leaves the manager non-empty.
        let _ = mgr
            .new_tab(&config, Arc::clone(&runtime), false, Some((80, 24)))
            .expect("create tab 1");
        let id = mgr
            .new_tab(&config, Arc::clone(&runtime), false, Some((80, 24)))
            .expect("create tab 2");

        // Customize the target tab so we can assert round-trip fidelity.
        {
            let tab = mgr.get_tab_mut(id).expect("target tab exists");
            tab.set_title("my-tab");
            tab.user_named = true;
            tab.set_custom_color([10, 20, 30]);
            tab.custom_icon = Some("\u{f120}".to_string());
        }

        // Snapshot preserved fields.
        let snapshot = {
            let tab = mgr.get_tab(id).expect("target tab exists");
            (
                tab.id,
                tab.title.clone(),
                tab.has_default_title,
                tab.user_named,
                tab.custom_color,
                tab.custom_icon.clone(),
            )
        };

        // Round-trip: remove then re-insert at index 1.
        let (live_tab, is_empty) = mgr.remove_tab(id).expect("remove returns Some");
        assert!(!is_empty, "manager should still have tab 1");
        let reinserted = mgr.insert_tab_at(live_tab, 1);
        assert_eq!(
            reinserted, id,
            "a tab returning to the manager it left cannot collide, so it keeps its id"
        );

        let after = mgr
            .get_tab(reinserted)
            .expect("tab still present after round-trip");
        assert_eq!(after.id, snapshot.0, "id mismatch");
        assert_eq!(after.title, snapshot.1, "title mismatch");
        assert_eq!(
            after.has_default_title, snapshot.2,
            "has_default_title mismatch"
        );
        assert_eq!(after.user_named, snapshot.3, "user_named mismatch");
        assert_eq!(after.custom_color, snapshot.4, "custom_color mismatch");
        assert_eq!(after.custom_icon, snapshot.5, "custom_icon mismatch");
    }

    #[test]
    fn an_inserted_tab_id_is_never_handed_out_again() {
        // A tab moved in from another window brings that window's id. Without
        // advancing the counter, this manager would later allocate the same id
        // for an unrelated tab, and anything holding the old id across frames —
        // a queued automation confirmation, an "Always Allow" grant — would
        // resolve to the wrong terminal.
        let mut mgr = manager_with_ids(&[1, 2]);
        let foreign = Tab::new_stub(9, 1);

        let inserted = mgr.insert_tab_at(foreign, 1);
        assert_eq!(inserted, 9, "an id that is free must be kept as-is");

        let fresh = mgr.next_tab_id;
        assert!(
            fresh > 9,
            "next id {} must not collide with the inserted id 9",
            fresh
        );
        assert!(
            mgr.tabs().iter().all(|tab| tab.id != fresh),
            "the next id must be free"
        );
    }

    #[test]
    fn a_moved_in_tab_does_not_shadow_a_tab_that_already_holds_its_id() {
        // Window A holds {1,2,3}, window B holds {1,2}; the user moves A's tab
        // 2 into B. Ids are allocated per window, so B is handed a second tab
        // claiming id 2. `get_tab` is a linear scan, so without renumbering
        // every lookup of id 2 would resolve to B's *original* tab and the
        // moved tab would be unreachable — a badge, or an approved automation
        // write, would land in the wrong terminal.
        const ORIGINAL: [u8; 3] = [10, 20, 30];
        const MOVED: [u8; 3] = [40, 50, 60];

        let mut window_b = manager_with_ids(&[1, 2]);
        window_b
            .get_tab_mut(2)
            .expect("window B's own tab 2")
            .set_custom_color(ORIGINAL);

        // The tab arriving from window A, carrying window A's id.
        let mut moved = Tab::new_stub(2, 1);
        moved.set_custom_color(MOVED);

        let moved_id = window_b.insert_tab_at(moved, 2);

        assert_eq!(window_b.tab_count(), 3, "both tabs must survive the move");
        // The lookups are the point: id distinctness below is only the means.
        assert_eq!(
            window_b
                .get_tab(moved_id)
                .expect("the moved tab is reachable by its returned id")
                .custom_color,
            Some(MOVED),
            "get_tab(returned id) must resolve to the tab that moved in, \
             not to the tab that was already holding that id"
        );
        assert_eq!(
            window_b
                .get_tab(2)
                .expect("window B's original tab 2 is still reachable")
                .custom_color,
            Some(ORIGINAL),
            "the tab that already held id 2 must keep it"
        );
        assert_ne!(moved_id, 2, "a colliding id must not be kept");
    }
}
