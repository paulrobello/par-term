//! Daemon-side pane moves (`break-pane`, `join-pane`, `swap-window`,
//! `move-window`, `resize-pane -Z`) and the client's daemon link: every
//! daemon pane must stay mapped to the tab that mirrors ITS window.
//!
//! Two gaps close here. A window that appears mid-session (`new-window`,
//! `break-pane`, from this client or any other) gets a tab via
//! `%window-add`, but the daemon broadcasts no layout for it, so its panes
//! stayed unmapped and input to that tab fell through to the hidden local
//! shell. And a pane that moves between windows gets a NEW native mirror
//! in its destination tab, which starts blank until re-seeded.
//!
//! Neither path waits on a daemon reply on the event loop: discovery and
//! seed queries run as [`MuxJob`]s on the transport's send worker, and
//! [`WindowState::apply_mux_job_results`] applies what they learned at the
//! top of each drain.

use crate::app::tmux_handler::tmux_state::{MuxJob, MuxJobResult, PaneSeedPayload};
use crate::app::window_state::WindowState;
use par_term_tmux::{TmuxPaneId, TmuxWindowId};

impl WindowState {
    /// Map a window that arrived by `%window-add` while attached. The
    /// pane discovery (`list-panes` + a `pane-info` per pane) runs off the
    /// event loop; [`Self::apply_mux_job_results`] pumps the layout and
    /// seeds the panes once it lands.
    pub(crate) fn adopt_new_mux_window(&mut self, window_id: TmuxWindowId) {
        let Some(transport) = &self.tmux_state.transport else {
            return;
        };
        if transport
            .submit_job(MuxJob::DiscoverWindow(window_id))
            .is_ok()
        {
            self.tmux_state.mux_discoveries_in_flight += 1;
        } else {
            log::warn!("par-mux: could not queue discovery for window @{window_id}");
        }
    }

    /// Queue one reply-needing command on the send worker as a
    /// [`MuxJob::Query`] job (QA-015): the worker waits out the daemon
    /// reply, and the drain runs `complete` with it — even on a quiet
    /// connection, since the drain's job-result applier runs before the
    /// quiet-daemon early return. A refused queue (worker gone, outbox
    /// full) is a `warn` log and a dropped completion: the outbox-full
    /// case is the unresponsive-toast's territory, and a worker-gone case
    /// belongs to the detach/session-end messaging.
    pub(crate) fn queue_deferred_mux_command(
        &mut self,
        command: impl Into<String>,
        complete: impl FnOnce(&mut WindowState, &std::io::Result<Vec<String>>) + Send + 'static,
    ) {
        let command = command.into();
        if self.tmux_state.transport.is_none() {
            return;
        }
        let refusal = {
            let transport = self.tmux_state.transport.as_ref().unwrap_or_else(|| {
                unreachable!("presence checked above");
            });
            transport
                .submit_job(MuxJob::Query {
                    command: command.clone(),
                    complete: Box::new(complete),
                })
                .err()
        };
        match refusal {
            None => self.tmux_state.mux_queries_in_flight += 1,
            // The send worker refused the job (no worker, full outbox): the
            // user-visible action did not land — surface it through the
            // same error channel the inline path's fail-fast used (UX.md
            // M6), the synthetic error standing in for the reply that
            // never comes.
            Some(MuxJob::Query { complete, .. }) => {
                log::warn!("par-mux: send worker refused {command:?} — surfacing the failure");
                let failure = Err(std::io::Error::other("mux send worker refused the command"));
                complete(self, &failure);
            }
            // This helper only submits Query jobs; any other variant back
            // on the refusal path is a transport-contract breach.
            Some(_) => unreachable!("queue_deferred_mux_command submits only Query jobs"),
        }
    }

    /// [`Self::queue_deferred_mux_command`] for the checked form (QA-015):
    /// the worker discriminates the reply (`%end` vs `%error`) and the
    /// drain hands the verdict to `complete` — the shape `adopt-pane`
    /// needs to decide accepted vs rejected. Refusal runs the completion
    /// with a synthetic error, the same surface-the-failure contract.
    pub(crate) fn queue_deferred_mux_command_checked(
        &mut self,
        command: impl Into<String>,
        complete: impl FnOnce(&mut WindowState, &std::io::Result<(Vec<String>, bool)>) + Send + 'static,
    ) {
        let command = command.into();
        if self.tmux_state.transport.is_none() {
            return;
        }
        let refusal = {
            let transport = self.tmux_state.transport.as_ref().unwrap_or_else(|| {
                unreachable!("presence checked above");
            });
            transport
                .submit_job(MuxJob::CheckedQuery {
                    command: command.clone(),
                    complete: Box::new(complete),
                })
                .err()
        };
        match refusal {
            None => self.tmux_state.mux_queries_in_flight += 1,
            Some(MuxJob::CheckedQuery { complete, .. }) => {
                log::warn!("par-mux: send worker refused {command:?} — surfacing the failure");
                let failure = Err(std::io::Error::other("mux send worker refused the command"));
                complete(self, &failure);
            }
            Some(_) => {
                unreachable!("queue_deferred_mux_command_checked submits only CheckedQuery jobs")
            }
        }
    }

    /// Apply every finished [`MuxJob`]. Runs at the top of the mux drain,
    /// before its quiet-daemon early return, so results land even when the
    /// daemon sends nothing else.
    pub(super) fn apply_mux_job_results(&mut self) -> bool {
        let Some(transport) = &self.tmux_state.transport else {
            return false;
        };
        let results = transport.take_job_results();
        let mut applied = false;
        for result in results {
            applied = true;
            match result {
                MuxJobResult::WindowPanes { window, panes } => {
                    self.tmux_state.mux_discoveries_in_flight =
                        self.tmux_state.mux_discoveries_in_flight.saturating_sub(1);
                    self.finish_new_mux_window(window, &panes);
                }
                MuxJobResult::PaneSeeds(seeds) => self.land_mux_pane_seeds(seeds),
                MuxJobResult::PaneModes(modes) => {
                    // Seed the pending map; the end-of-poll sweep applies
                    // (and retries lock misses) — see
                    // apply_pending_mux_reflow_modes.
                    self.tmux_state.mux_mode_probes_in_flight =
                        self.tmux_state.mux_mode_probes_in_flight.saturating_sub(1);
                    for (pane, mode) in modes {
                        self.tmux_state.mux_reflow_modes.insert(pane, mode);
                    }
                }
                MuxJobResult::UploadFinished { path, result } => match result {
                    Ok(materialized) => {
                        self.show_toast(format!("Uploaded {} → {}", path.display(), materialized))
                    }
                    Err(e) => {
                        self.record_mux_error(format!("Upload of {} failed: {e}", path.display()))
                    }
                },
                MuxJobResult::Reply {
                    command,
                    complete,
                    result,
                } => {
                    self.tmux_state.mux_queries_in_flight =
                        self.tmux_state.mux_queries_in_flight.saturating_sub(1);
                    // QA-015: the completion runs only while this window
                    // still holds a transport — a reply that outlived its
                    // view (a detach raced the reply, a reconnect replaced
                    // the connection) belongs to the dead session.
                    if self.tmux_state.transport.is_some() {
                        crate::debug_trace!("MUX", "deferred reply for {command:?} landed");
                        complete(self, &result);
                    }
                }
                MuxJobResult::CheckedReply {
                    command,
                    complete,
                    result,
                } => {
                    self.tmux_state.mux_queries_in_flight =
                        self.tmux_state.mux_queries_in_flight.saturating_sub(1);
                    // Same dead-session guard as Reply (QA-015).
                    if self.tmux_state.transport.is_some() {
                        crate::debug_trace!("MUX", "deferred checked reply for {command:?} landed");
                        complete(self, &result);
                    }
                }
            }
        }
        applied
    }

    /// Apply the daemon-advertised reflow modes (`mux_reflow_modes`,
    /// ENH-045) to their mirrors once the panes map. An entry applies
    /// `set_xterm_resize` to its mirror terminal and drops from the map;
    /// a pane without a mapping yet (the layout consumer has not created
    /// it) stays pending for the next poll; a locked terminal retries the
    /// same way. Absence of an entry leaves a mirror on its legacy reflow
    /// — the daemon-off default the card pins.
    pub(super) fn apply_pending_mux_reflow_modes(&mut self) {
        if self.tmux_state.mux_reflow_modes.is_empty() {
            return;
        }
        let panes: Vec<(TmuxPaneId, bool)> = self
            .tmux_state
            .mux_reflow_modes
            .iter()
            .map(|(pane, mode)| (*pane, *mode))
            .collect();
        for (pane, mode) in panes {
            let Some((tab_id, native)) = self.tmux_state.tmux_pane_owner(pane) else {
                continue; // not mapped yet — retried next poll
            };
            if let Some(tab) = self.tab_manager.get_tab_mut(tab_id)
                && let Some(pane_manager) = tab.pane_manager_mut()
                && let Some(pane_obj) = pane_manager.get_pane_mut(native)
                && let Ok(term) = pane_obj.terminal.try_write()
            {
                term.set_xterm_resize(mode);
                self.tmux_state.mux_reflow_modes.remove(&pane);
                crate::debug_info!("MUX", "applied reflow mode {mode} to mirror for %{pane}");
            }
            // try_write miss or missing pane objects: the entry stays and
            // the next poll retries — the same discipline as the seed
            // sweep. A pane whose mapping is gone (closed) also stays; the
            // detach cleanup clears the map with the rest of the session
            // state, so nothing outlives the session.
        }
    }

    /// The loop-side half of [`Self::adopt_new_mux_window`]: refit the
    /// window (the refit broadcasts its `%layout-change`, which the layout
    /// consumer maps) and seed each pane — a pane moved in by `break-pane`
    /// already has content its new mirror lacks.
    fn finish_new_mux_window(
        &mut self,
        window_id: TmuxWindowId,
        panes: &[(TmuxPaneId, (u16, u16))],
    ) {
        // Resurrection guard: a window closed (or detached) while its
        // discovery was in flight is unmapped by now. Pumping it would
        // bring back a late %layout-change for an unmapped window, and the
        // layout fallback would recreate the closed tab. Daemon window ids
        // are never reused, so a still-mapped id is still that window.
        if self.tmux_state.tmux_sync.get_tab(window_id).is_none() {
            return;
        }
        let Some(&(anchor, pane_size)) = panes.first() else {
            return;
        };
        let (cols, rows) = self
            .renderer
            .as_ref()
            .map(super::mux::mux_client_grid)
            .unwrap_or(pane_size);
        let cmd = match self.renderer.as_ref().map(super::mux::mux_client_cell_px) {
            Some((w, h)) => format!("refresh-client -t %{anchor} -C {cols}x{rows} -p {w}x{h}"),
            None => format!("refresh-client -t %{anchor} -C {cols}x{rows}"),
        };
        let Some(transport) = &self.tmux_state.transport else {
            return;
        };
        // Queued, and still resurrection-safe. The guard above proves the
        // window was mapped when the pump was queued. If a close reaches
        // the daemon BEFORE the pump (an inline kill-window from this
        // client can overtake the queue, or another client closes it), the
        // anchor pane is gone and the daemon rejects the pump with no
        // layout at all. If the close lands AFTER, the daemon's stream
        // carries the pump's %layout-change ahead of %window-close: an
        // earlier drain applies it to the still-mapped tab, and the same
        // drain drops it through the closed-window set.
        if let Err(e) = transport.send_command_no_wait(&cmd) {
            log::warn!("par-mux: layout pump for window @{window_id} failed: {e}");
        }
        let ids: Vec<TmuxPaneId> = panes.iter().map(|(p, _)| *p).collect();
        self.queue_mux_pane_seeds(&ids);
    }

    /// Promote Pane to Tab on a mux tab: `break-pane -s %N` moves the
    /// focused daemon pane into a new daemon window; `%window-add` then
    /// creates and maps its tab. A local promote here would strand the
    /// daemon pane's mirror in a tab no daemon window backs. Returns
    /// whether the call was consumed (a mux pane was focused).
    pub(crate) fn promote_mux_pane_to_tab(&mut self) -> bool {
        let Some(pane) = self.focused_mux_pane_from_native() else {
            return false;
        };
        if !self
            .tab_manager
            .active_tab()
            .is_some_and(|t| t.has_multiple_panes())
        {
            self.show_toast("Promote: the pane is already the only one in its tab");
            return true;
        }
        self.send_mux_move(&format!("break-pane -s %{pane}"), "promote");
        true
    }

    /// Why Demote Tab to Pane is refused for `source` — `None` when the
    /// demote is allowed. A mux tab can only be joined as a single pane
    /// into another mux tab (`join-pane` moves one pane; a whole split tree
    /// has no single-command form), and a mux pane cannot enter a local tab
    /// (or a local pane a mux tab) without breaking its daemon link.
    pub(crate) fn mux_demote_refusal(
        &self,
        source: crate::tab::TabId,
        target: Option<crate::tab::TabId>,
    ) -> Option<&'static str> {
        let is_mux = |id| self.mux_window_for_tab(id).is_some();
        let source_mux = is_mux(source);
        if source_mux
            && self
                .tab_manager
                .get_tab(source)
                .is_some_and(|t| t.has_multiple_panes())
        {
            return Some("Demote: a par-mux tab with split panes cannot merge — move one pane");
        }
        match target {
            Some(target) if is_mux(target) != source_mux => {
                Some("Demote: par-mux and local tabs cannot merge")
            }
            None if source_mux
                && !self
                    .tab_manager
                    .tabs()
                    .iter()
                    .any(|t| t.id != source && is_mux(t.id)) =>
            {
                Some("Demote: no other par-mux tab to merge into")
            }
            _ => None,
        }
    }

    /// Demote on a mux tab: `join-pane` the source tab's only daemon pane
    /// beside the picked daemon pane. The layout consumers move the mirror
    /// (the source window closes, its tab with it). Returns whether the
    /// call was consumed.
    pub(crate) fn demote_mux_tab(
        &mut self,
        source_tab: crate::tab::TabId,
        target_tab: crate::tab::TabId,
        target_pane: crate::pane::PaneId,
        direction: crate::pane::SplitDirection,
    ) -> bool {
        if self.mux_window_for_tab(source_tab).is_none()
            && self.mux_window_for_tab(target_tab).is_none()
        {
            return false;
        }
        // Also reached for a LOCAL source into a mux target: merging a
        // local PTY subtree into a daemon mirror is dropped by the next
        // layout push, so the refusal must run for that direction too.
        if let Some(reason) = self.mux_demote_refusal(source_tab, Some(target_tab)) {
            self.show_toast(reason);
            return true;
        }
        let source = self
            .tab_manager
            .get_tab(source_tab)
            .and_then(|t| t.pane_manager())
            .and_then(|pm| pm.focused_pane())
            .and_then(|p| self.tmux_state.tmux_pane_in_tab(source_tab, p.id));
        let target = self.tmux_state.tmux_pane_in_tab(target_tab, target_pane);
        let (Some(source), Some(target)) = (source, target) else {
            self.show_toast("Demote: the par-mux panes are not mapped yet");
            return true;
        };
        // par-term's Vertical is side by side (tmux -h); Horizontal stacks.
        let flag = match direction {
            crate::pane::SplitDirection::Vertical => "-h",
            crate::pane::SplitDirection::Horizontal => "-v",
        };
        self.send_mux_move(
            &format!("join-pane -s %{source} -t %{target} {flag}"),
            "demote",
        );
        true
    }

    /// Send a pane-move command; a non-empty reply that is not a new window
    /// id is an `%error` block (e.g. a daemon predating break/join-pane).
    /// QA-015: queued on the send worker, the verdict applied by the drain.
    fn send_mux_move(&mut self, cmd: &str, what: &str) {
        let cmd = cmd.to_owned();
        let what = what.to_owned();
        self.queue_deferred_mux_command(cmd.clone(), move |ws, result| match result {
            Ok(body)
                if body
                    .iter()
                    .all(|l| l.trim().is_empty() || l.trim().starts_with('@')) => {}
            Ok(body) => {
                let text = body.join("\n");
                log::error!("par-mux {cmd} rejected: {text}");
                ws.record_mux_error(format!("par-mux: {what} failed — {text}"));
            }
            Err(e) => {
                log::error!("par-mux {cmd} failed: {e}");
                ws.record_mux_error(format!("par-mux: {what} failed — {e}"));
            }
        });
    }

    /// Request a `refresh-client -t %N` screen seed per pane, off the
    /// event loop. Until a pane's seed lands its live output is held (see
    /// [`Self::hold_output_behind_seed`]); the landed seed is delivered by
    /// the end-of-poll sweep once the pane's native mirror exists.
    pub(crate) fn queue_mux_pane_seeds(&mut self, panes: &[TmuxPaneId]) {
        if panes.is_empty() {
            return;
        }
        let Some(transport) = &self.tmux_state.transport else {
            return;
        };
        if transport
            .submit_job(MuxJob::SeedPanes(panes.to_vec()))
            .is_err()
        {
            log::warn!("par-mux: could not queue screen seeds for {panes:?}");
            return;
        }
        for &pane in panes {
            // Card 01a19947 (core seed-ordering contract, adopted with the
            // 0.77.0 pin): the pre-request backlog SURVIVES the request.
            // The daemon enqueues the seed reply after every %output
            // enqueued before the snapshot (one FIFO per client
            // connection), so the reply subsumes them, and the drop moves
            // to the reply — the only exact boundary. Bytes produced during
            // the seed arrive after the reply and are kept.
            *self.tmux_state.mux_seeds_in_flight.entry(pane).or_default() += 1;
            log::info!(
                "mux seed: requested for pane %{pane} (seed in flight, drop deferred to the \
                 reply)"
            );
        }
    }

    /// Install landed seeds. Each reply is a clear plus the pane's screen
    /// at the moment the daemon answered, enqueued after every `%output`
    /// the daemon emitted before the snapshot (the core seed-ordering
    /// contract, card 01a19947): the pre-reply backlog is exactly the
    /// bytes the snapshot subsumes, so it drops here, at the reply —
    /// dropping earlier (at the request) would also discard bytes
    /// produced during the seed. Output held while the seed was in
    /// flight follows the snapshot inside the same seed, so nothing newer
    /// than the snapshot is lost. A pane still waiting on a later request
    /// keeps holding.
    fn land_mux_pane_seeds(&mut self, seeds: Vec<(TmuxPaneId, std::io::Result<PaneSeedPayload>)>) {
        // When the last in-flight seed lands, the attach pump is complete:
        // flag the next rendered frame to dump the frame-history ring, so an
        // attach-era corruption sighting logs the frames of the attach itself
        // (card 01a198054b5d).
        let had_in_flight = !self.tmux_state.mux_seeds_in_flight.is_empty();
        for (pane, reply) in seeds {
            // The reply's position in the client FIFO is the drop
            // boundary: everything already buffered for this pane was
            // received (and enqueued) before the reply.
            let left = match self.tmux_state.mux_seeds_in_flight.get_mut(&pane) {
                Some(count) => {
                    *count = count.saturating_sub(1);
                    *count
                }
                // Detach cleared the bookkeeping: this seed is for a view
                // that no longer exists.
                None => continue,
            };
            if left == 0 {
                self.tmux_state.mux_seeds_in_flight.remove(&pane);
            }
            match reply {
                Ok(payload) => {
                    // The reply's position in the client FIFO is the drop
                    // boundary: everything already buffered for this pane
                    // was received before the reply and is subsumed by the
                    // seed (card 01a19947). A FAILED seed subsumes nothing,
                    // so the backlog only drops on success.
                    let dropped_backlog = self.tmux_state.mux_output_backlog.remove(&pane);
                    let mut bytes = b"\x1b[H\x1b[2J".to_vec();
                    bytes.extend_from_slice(payload.screen.join("\n").as_bytes());
                    let held_bytes: usize = self
                        .tmux_state
                        .mux_held_output
                        .get(&pane)
                        .map(|held| held.len())
                        .unwrap_or(0);
                    log::info!(
                        "mux seed: landed for pane %{pane} (screen rows {}, pre-reply backlog \
                         bytes dropped: {}, held bytes replayed after snapshot: {held_bytes})",
                        payload.screen.len(),
                        dropped_backlog.as_ref().map_or(0, Vec::len)
                    );
                    self.tmux_state
                        .mux_held_output
                        .remove(&pane)
                        .into_iter()
                        .for_each(|held| bytes.extend_from_slice(&held));
                    self.tmux_state.mux_screen_seeds.insert(pane, bytes);
                    if !payload.graphics_osc.is_empty() {
                        self.tmux_state
                            .mux_graphics_osc
                            .insert(pane, payload.graphics_osc);
                    }
                }
                Err(e) => {
                    log::warn!("par-mux: seed for moved pane %{pane} failed: {e}");
                    if left == 0
                        && let Some(held) = self.tmux_state.mux_held_output.remove(&pane)
                    {
                        self.tmux_state
                            .mux_screen_seeds
                            .entry(pane)
                            .or_default()
                            .extend_from_slice(&held);
                    }
                }
            }
        }
        // Attach-pump completion: the last seed landed and nothing is in
        // flight anymore. The renderer's next rendered frame dumps the ring.
        if had_in_flight && self.tmux_state.mux_seeds_in_flight.is_empty() {
            self.debug.pending_frame_dump_reason = Some("ATTACH-SEEDS-LANDED");
        }
    }

    /// Hold `data` for `pane` when a seed request for it is in flight.
    /// Returns whether the output was held (the caller must not apply it).
    pub(super) fn hold_output_behind_seed(&mut self, pane: TmuxPaneId, data: &[u8]) -> bool {
        if !self.tmux_state.mux_seeds_in_flight.contains_key(&pane) {
            return false;
        }
        self.tmux_state
            .mux_held_output
            .entry(pane)
            .or_default()
            .extend_from_slice(data);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::mux::MuxAttachPending;
    use super::super::mux::tests::{
        manners_state, register_daemon_shutdown, socket_path, spawn_daemon,
    };
    use super::super::mux_test_seams::{SettledSend, poll_until, quiesce, wait_until};
    use crate::app::tmux_handler::tmux_state::PaneSeedPayload;
    use crate::app::window_state::WindowState;
    use par_term_tmux::TmuxPaneId;
    use std::time::{Duration, Instant};

    fn send(ws: &WindowState, cmd: &str) -> Vec<String> {
        ws.tmux_state
            .transport
            .as_ref()
            .expect("transport")
            .send_settled(cmd)
            .unwrap_or_else(|e| panic!("{cmd}: {e}"))
    }

    /// `(pane, window)` for every daemon pane, via `pane-info`.
    fn daemon_panes(ws: &WindowState) -> Vec<(u64, u64)> {
        send(ws, "list-panes")
            .iter()
            .filter_map(|l| l.trim().strip_prefix('%')?.parse::<u64>().ok())
            .map(|pane| {
                let info = send(ws, &format!("pane-info -t %{pane}")).join(" ");
                let window = info
                    .split_whitespace()
                    .nth(1)
                    .and_then(|w| w.strip_prefix('@'))
                    .and_then(|w| w.parse().ok())
                    .unwrap_or_else(|| panic!("pane-info %{pane}: {info:?}"));
                (pane, window)
            })
            .collect()
    }

    /// Whether every daemon pane is mapped, and mapped into the tab that
    /// mirrors its own window — the daemon link a move must not break.
    fn link_problems(ws: &WindowState) -> Vec<String> {
        let mut problems = Vec::new();
        for (pane, window) in daemon_panes(ws) {
            let Some(tab) = ws.tmux_state.tmux_sync.get_tab(window) else {
                problems.push(format!("window @{window} (of %{pane}) has no tab"));
                continue;
            };
            match ws.tmux_state.tmux_pane_owner(pane) {
                None => problems.push(format!("%{pane} is unmapped")),
                Some((owner, native)) => {
                    if owner != tab {
                        problems.push(format!(
                            "%{pane} mapped to tab {owner}, its window @{window} is tab {tab}"
                        ));
                    }
                    let exists = ws
                        .tab_manager
                        .get_tab(owner)
                        .and_then(|t| t.pane_manager())
                        .and_then(|pm| pm.get_pane(native))
                        .is_some();
                    if !exists {
                        problems.push(format!("%{pane} maps to missing native pane {native}"));
                    }
                }
            }
        }
        problems
    }

    /// Link problems plus mirror drift: a tab holding a native pane for a
    /// daemon pane that left its window (an orphaned mirror).
    fn all_problems(ws: &WindowState) -> Vec<String> {
        let mut problems = link_problems(ws);
        let panes = daemon_panes(ws);
        for tab in ws.tab_manager.tabs() {
            let Some(window) = ws.tmux_state.tmux_sync.get_window(tab.id) else {
                continue;
            };
            let daemon = panes.iter().filter(|(_, w)| *w == window).count();
            let native = tab.pane_manager().map_or(0, |pm| pm.pane_count());
            if native != daemon {
                problems.push(format!(
                    "tab {} (@{window}) mirrors {native} panes, daemon has {daemon}",
                    tab.id
                ));
            }
        }
        problems
    }

    /// Drain ONLY — no test-side layout pump — until the link is whole:
    /// what a production client sees after a move made anywhere.
    fn drain_until_linked(ws: &mut WindowState, what: &str) {
        let mut problems = Vec::new();
        let linked = poll_until(|| {
            ws.check_mux_notifications();
            problems = all_problems(ws);
            problems.is_empty()
        });
        assert!(
            linked,
            "{what}: daemon link broken: {problems:?}; owners {:?}; native ids {:?}",
            ws.tmux_state.tmux_pane_owners,
            ws.tab_manager
                .tabs()
                .iter()
                .map(|t| (
                    t.id,
                    ws.tmux_state.tmux_sync.get_window(t.id),
                    t.pane_manager().map(|pm| pm
                        .all_panes()
                        .iter()
                        .map(|p| p.id)
                        .collect::<Vec<_>>())
                ))
                .collect::<Vec<_>>()
        );
        quiesce(ws);
    }

    #[cfg(unix)]
    fn pane_text(ws: &WindowState, pane: u64) -> String {
        let Some((tab, native)) = ws.tmux_state.tmux_pane_owner(pane) else {
            return String::new();
        };
        ws.tab_manager
            .get_tab(tab)
            .and_then(|t| t.pane_manager())
            .and_then(|pm| pm.get_pane(native))
            .and_then(|p| p.terminal.try_read().ok())
            .map(|t| t.export_text())
            .unwrap_or_default()
    }

    /// The pane's visible screen only (no scrollback) — the shape the
    /// daemon's `capture-pane -p` reply frames, so the heal invariant
    /// compares like with like.
    #[cfg(unix)]
    fn pane_text_visible(ws: &WindowState, pane: u64) -> String {
        let Some((tab, native)) = ws.tmux_state.tmux_pane_owner(pane) else {
            return String::new();
        };
        ws.tab_manager
            .get_tab(tab)
            .and_then(|t| t.pane_manager())
            .and_then(|pm| pm.get_pane(native))
            .and_then(|p| p.terminal.try_read().ok())
            .map(|t| t.export_visible_text())
            .unwrap_or_default()
    }

    fn attached(tag: &str) -> (WindowState, std::path::PathBuf) {
        attached_inner(tag, None)
    }

    /// Card 01a1ef80: `attached` with every PTY child pinned to a quiet,
    /// deterministic program, so the screen-equals-grid heal invariant no
    /// longer reads the host's shell config. A login shell whose prompt
    /// framework redraws asynchronously (starship/p10k eval external
    /// commands at startup) repaints the pane after the heal's seeds have
    /// landed — deterministic on hosts with a plain prompt, a persistent
    /// mismatch on hosts where the redraw lands late. Both ends of the
    /// wire pin, or the mismatch persists: the client's hidden local panes
    /// spawn `cat` via `custom_shell` (login flag off — `cat -l` would
    /// print usage and exit), and the daemon's panes run
    /// `$SHELL -c 'printf …; sleep …'` via the pane factory's
    /// `default_command` (the core's own quiet-child test seam, see
    /// `ShellPaneFactory::default_command`). The pin is unix-only:
    /// Windows has no `cat`/`printf`, and its legs are green on the host
    /// shell today, so they keep the unpinned path.
    fn attached_pinned(tag: &str) -> (WindowState, std::path::PathBuf) {
        #[cfg(unix)]
        let quiet_default_command = Some("printf PAR-MUX-PANE-READY; sleep 300");
        #[cfg(not(unix))]
        let quiet_default_command = None;
        attached_inner(tag, quiet_default_command)
    }

    fn attached_inner(
        tag: &str,
        quiet_default_command: Option<&str>,
    ) -> (WindowState, std::path::PathBuf) {
        let path = socket_path(tag);
        match quiet_default_command {
            Some(cmd) => {
                let tree = par_term_emu_core_rust::mux::MuxTree::new(Box::new(
                    par_term_emu_core_rust::mux::ShellPaneFactory {
                        default_command: Some(cmd.to_string()),
                        ..par_term_emu_core_rust::mux::ShellPaneFactory::default()
                    },
                ));
                let server = par_term_emu_core_rust::mux::MuxServer::bind_with_tree(&path, tree)
                    .expect("daemon binds");
                register_daemon_shutdown(server.shutdown_handle());
                std::thread::spawn(move || server.run());
            }
            None => spawn_daemon(&path),
        }
        let core_client = par_term_emu_core_rust::mux::MuxClient::connect(&path).expect("connect");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(core_client)).unwrap();
        drop(tx);
        let mut ws = manners_state();
        if quiet_default_command.is_some() {
            let mut config = crate::config::Config::default();
            config.shell.custom_shell = Some("cat".to_string());
            config.shell.login_shell = false;
            ws.config.store(std::sync::Arc::new(config));
        }
        ws.tmux_state.mux_attach_pending = Some(MuxAttachPending {
            name: tag.to_string(),
            rx,
        });
        ws.poll_mux_attach();
        assert!(ws.tmux_state.transport.is_some(), "attach must install");
        // The created session's %window-add waits in the client channel;
        // the drain turns it into a tab and the window-add adoption maps
        // %0 — no test-side pump (the other mux tests' manual
        // handle_tmux_window_add would add a duplicate @0 tab here).
        drain_until_linked(&mut ws, "initial attach");
        (ws, path)
    }

    /// Card 01a19947 (core seed-ordering contract, adopted with the 0.77.0
    /// pin): which buffered bytes predate a seed reply is only knowable at
    /// the reply — the request keeps the backlog intact, the reply drops
    /// exactly the pre-reply bytes (the seed subsumes them), and bytes
    /// produced during the seed arrive after the reply and survive.
    #[test]
    fn seed_reply_drops_the_pre_reply_backlog_request_keeps_it() {
        let (mut ws, path) = attached("backlog-drop");

        ws.tmux_state
            .mux_output_backlog
            .insert(0, b"PRE-REPLY-DIFF".to_vec());

        ws.queue_mux_pane_seeds(&[0]);

        assert!(
            ws.tmux_state.mux_output_backlog.contains_key(&0),
            "the request must keep the backlog: only the reply is the exact boundary \
             (card 01a19947)"
        );
        let folded = ws.tmux_state.mux_held_output.get(&0).is_some_and(|held| {
            held.windows(b"PRE-REPLY-DIFF".len())
                .any(|w| w == b"PRE-REPLY-DIFF")
        });
        assert!(
            !folded,
            "pre-request bytes must not move into the hold: they drop at the reply"
        );

        ws.land_mux_pane_seeds(test_seed_payload(0));

        assert!(
            !ws.tmux_state.mux_output_backlog.contains_key(&0),
            "the reply drops the pre-reply backlog: the seed subsumes it"
        );

        let _ = std::fs::remove_file(&path);
    }

    /// A FAILED seed subsumes nothing: the pre-request backlog must
    /// survive so the ordinary replay path can still deliver it.
    #[test]
    fn failed_seed_keeps_the_backlog_it_does_not_subsume() {
        let (mut ws, path) = attached("backlog-keep");

        ws.tmux_state
            .mux_output_backlog
            .insert(0, b"UNSUBSUMED".to_vec());

        ws.queue_mux_pane_seeds(&[0]);
        ws.land_mux_pane_seeds(vec![(0, Err(std::io::Error::other("timed out")))]);

        assert!(
            ws.tmux_state.mux_output_backlog.contains_key(&0),
            "a failed seed subsumes nothing: the backlog must survive for the next replay"
        );

        let _ = std::fs::remove_file(&path);
    }

    fn test_seed_payload(pane: TmuxPaneId) -> Vec<(TmuxPaneId, std::io::Result<PaneSeedPayload>)> {
        vec![(
            pane,
            Ok(PaneSeedPayload {
                screen: vec!["snapshot".to_string()],
                graphics_osc: Vec::new(),
            }),
        )]
    }

    /// Card 01a198054b5d: a fresh attach arms the second-seed pump — the
    /// first mapping of each pane is recorded for the deferred seed queue,
    /// so the buffered pre-seed output that drained over the attach seed
    /// screens gets wiped by the pump's clear+screen.
    #[test]
    fn fresh_attach_arms_the_second_seed_pump_for_each_mapped_pane() {
        let (ws, path) = attached("pump-arm");
        assert!(
            ws.tmux_state.mux_fresh_attach_pumped.contains(&0),
            "the first mapped pane must be recorded for the post-attach pump"
        );
        let _ = std::fs::remove_file(&path);
    }

    /// Card 01a1dac2 (2026-11-14 sightings): the lock-miss backlog cap used
    /// to drop the oldest bytes with no healing — a permanent hole under
    /// diff-based TUI repaints. Overflow now arms exactly one capture-pane
    /// seed; the reply drops the whole pre-reply backlog and the snapshot
    /// repaints the pane, so the dropped head cannot hole the screen.
    /// Output pushed after the seed arms is held behind it (the seed's own
    /// hold seam) and follows the snapshot inside the seed. RED pre-fix: no
    /// seed armed at all. Runs on [`attached_pinned`]: the heal invariant
    /// compares the pane's screen to the daemon's grid, so both children
    /// must be deterministic — a host prompt framework that repaints after
    /// the seeds land breaks it (card 01a1ef80).
    #[cfg(unix)]
    #[test]
    fn backlog_overflow_arms_one_seed_and_the_reply_heals_the_dropped_head() {
        let (mut ws, path) = attached_pinned("overflow-seed");

        // Hold the pane's terminal write lock so every %output takes the
        // lock-miss backlog path.
        let (tab, native) = ws
            .tmux_state
            .tmux_pane_owner(0)
            .expect("%0 mapped after attach");
        let term_arc = ws
            .tab_manager
            .get_tab(tab)
            .and_then(|t| t.pane_manager())
            .and_then(|pm| pm.get_pane(native))
            .map(|p| std::sync::Arc::clone(&p.terminal))
            .expect("pane %0's terminal");
        let _guard = term_arc.blocking_write();

        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..17 {
            ws.handle_tmux_output(0, &chunk);
        }
        assert_eq!(
            ws.tmux_state.mux_seeds_in_flight.get(&0),
            Some(&1),
            "overflow arms exactly one seed [probe: backlog={:?} held={:?} try_read_ok={} x_count={} paused={} owners={:?} native={:?}]",
            ws.tmux_state.mux_output_backlog.get(&0).map(|b| b.len()),
            ws.tmux_state.mux_held_output.get(&0).map(|h| h.len()),
            term_arc.try_read().is_ok(),
            pane_text(&ws, 0).matches('x').count(),
            ws.tmux_state.tmux_sync.is_paused(),
            ws.tmux_state.tmux_pane_owners,
            ws.tmux_state.tmux_sync.get_native_pane(0),
        );
        let backlog_len = ws.tmux_state.mux_output_backlog[&0].len();
        assert!(
            backlog_len <= 1024 * 1024,
            "the cap still holds: {backlog_len} bytes buffered"
        );

        // Output pushed while the seed is in flight is held behind it.
        for _ in 0..3 {
            ws.handle_tmux_output(0, &chunk);
        }
        assert!(
            ws.tmux_state.mux_held_output.contains_key(&0),
            "post-seed output must be held behind the in-flight seed"
        );
        drop(_guard);

        // The reply drops the whole pre-reply backlog and the snapshot
        // repaints the pane; attach-era pump seeds may also land and repaint
        // on top — every one of them paints the daemon's screen, so the
        // final screen is the daemon's grid either way (the invariant under
        // test, not which seed won).
        let healed = poll_until(|| {
            ws.check_mux_notifications();
            ws.tmux_state.mux_seeds_in_flight.is_empty()
                && ws.tmux_state.mux_output_backlog.is_empty()
                && ws.tmux_state.mux_held_output.is_empty()
                && ws.tmux_state.mux_screen_seeds.is_empty()
        });
        assert!(
            healed,
            "the seed never landed: in_flight {:?}, backlog {}, held {:?}, pending seeds {:?}",
            ws.tmux_state.mux_seeds_in_flight,
            ws.tmux_state
                .mux_output_backlog
                .get(&0)
                .map(Vec::len)
                .unwrap_or(0),
            ws.tmux_state.mux_held_output.get(&0).map(Vec::len),
            ws.tmux_state.mux_screen_seeds.keys().collect::<Vec<_>>(),
        );

        // A fresh deterministic re-seed: every earlier seed paints the
        // daemon's screen, but whichever lands last wins the replace, and
        // only a seed requested after the heal has no held bytes behind it
        // (the heal emptied them) — so its snapshot alone is what the
        // final screen shows, regardless of how earlier seeds (and the
        // ENH-045 probe's extra attach-pump tick) ordered. The heal
        // invariant is per-seed truth, not a particular winner.
        ws.queue_mux_pane_seeds(&[0]);
        let reseeded = poll_until(|| {
            ws.check_mux_notifications();
            ws.tmux_state.mux_screen_seeds.is_empty()
                && ws.tmux_state.mux_seeds_in_flight.is_empty()
        });
        assert!(
            reseeded,
            "the re-seed never landed: in_flight {:?}, pending {:?}",
            ws.tmux_state.mux_seeds_in_flight,
            ws.tmux_state.mux_screen_seeds.keys().collect::<Vec<_>>(),
        );

        // No hole: the pane's screen equals the daemon's grid.
        quiesce(&mut ws);
        let daemon_screen = send(&ws, "capture-pane -t %0 -p");
        // Visible screen only: the replayed held bytes legitimately live
        // in scrollback (the daemon never saw the test-injected chunks), so
        // a full-buffer export would mismatch the visible-only capture.
        let pane_visible_raw = pane_text_visible(&ws, 0);
        let pane_lines: Vec<&str> = pane_visible_raw.lines().map(str::trim_end).collect();
        let daemon_lines: Vec<&str> = daemon_screen.iter().map(|l| l.trim_end()).collect();
        assert_eq!(
            pane_lines, daemon_lines,
            "the pane's screen must equal the daemon's grid after the heal"
        );

        let _ = std::fs::remove_file(&path);
    }
    /// client or the CLI would) keep every pane linked to the tab of its
    /// own window, leave no orphaned mirror, and re-seed a moved pane's new
    /// mirror with its screen — all from the daemon's broadcasts alone.
    // The marker pipes through `tr`, which Windows panes (cmd.exe) lack.
    #[cfg(unix)]
    #[test]
    fn pane_moves_keep_every_pane_linked_to_its_windows_tab() {
        let (mut ws, path) = attached("pane-moves");

        // Two panes in @0; %1 prints a marker (a transformation of the
        // typed text, so the echo of the keystrokes cannot match).
        send(&ws, "split-window -h -t %0");
        drain_until_linked(&mut ws, "split");
        send(
            &ws,
            "send-keys -t %1 -l 'echo MOVED-PANE-MARK | tr A-Z a-z'",
        );
        send(&ws, "send-keys -t %1 Enter");
        wait_until("the marker prints in %1", || {
            send(&ws, "capture-pane -t %1 -p")
                .iter()
                .any(|l| l.trim() == "moved-pane-mark")
        });

        // Break %1 out into its own window: a new tab, linked, re-seeded.
        let new_window = send(&ws, "break-pane -s %1");
        assert!(
            new_window.iter().any(|l| l.trim().starts_with('@')),
            "break-pane replies the new window id: {new_window:?}"
        );
        drain_until_linked(&mut ws, "break-pane");
        let (tab0, _) = ws.tmux_state.tmux_pane_owner(0).unwrap();
        let (tab1, _) = ws.tmux_state.tmux_pane_owner(1).unwrap();
        assert_ne!(tab0, tab1, "the broken-out pane lives in its own tab");
        let seeded = poll_until(|| {
            ws.check_mux_notifications();
            pane_text(&ws, 1).contains("moved-pane-mark")
        });
        assert!(
            seeded,
            "the broken-out pane's new mirror was never seeded: {:?}",
            pane_text(&ws, 1)
        );
        quiesce(&mut ws);

        // Join it back beside %0: its window closes, both panes share a tab.
        let joined = send(&ws, "join-pane -s %1 -t %0 -h");
        assert!(joined.is_empty(), "join-pane accepted: {joined:?}");
        drain_until_linked(&mut ws, "join-pane (last pane of its window)");
        assert_eq!(
            ws.tmux_state.tmux_pane_owner(0).map(|o| o.0),
            ws.tmux_state.tmux_pane_owner(1).map(|o| o.0),
            "joined panes share one tab"
        );

        // A second window; then join ONE of @0's two panes into it — the
        // source window survives, so its mirror must drop the moved pane.
        send(&ws, "new-window");
        drain_until_linked(&mut ws, "new-window");
        let new_pane = daemon_panes(&ws)
            .into_iter()
            .map(|(p, _)| p)
            .max()
            .expect("the new window's pane");
        let joined = send(&ws, &format!("join-pane -s %1 -t %{new_pane} -v"));
        assert!(joined.is_empty(), "partial join accepted: {joined:?}");
        drain_until_linked(&mut ws, "join-pane (source window survives)");

        // Reorder the window list both ways.
        let windows = send(&ws, "list-windows");
        let ids: Vec<u64> = windows
            .iter()
            .filter_map(|l| l.strip_prefix('@')?.split(':').next()?.parse().ok())
            .collect();
        assert_eq!(ids.len(), 2, "two windows: {windows:?}");
        let swapped = send(&ws, &format!("swap-window -s @{} -t @{}", ids[0], ids[1]));
        assert!(swapped.is_empty(), "swap-window accepted: {swapped:?}");
        drain_until_linked(&mut ws, "swap-window");
        let moved = send(&ws, &format!("move-window -s @{} -t 0", ids[0]));
        assert!(moved.is_empty(), "move-window accepted: {moved:?}");
        drain_until_linked(&mut ws, "move-window");

        // Zoom and unzoom a pane: the true tree stays on the wire.
        let zoomed = send(&ws, "resize-pane -Z -t %1");
        assert!(zoomed.is_empty(), "resize-pane -Z accepted: {zoomed:?}");
        drain_until_linked(&mut ws, "zoom");
        send(&ws, "resize-pane -Z -t %1");
        drain_until_linked(&mut ws, "unzoom");

        let _ = std::fs::remove_file(&path);
    }

    /// Promote/demote on mux tabs go daemon-side: promote breaks the
    /// focused pane into its own daemon window (tab), demote joins a
    /// single-pane mux tab's pane into another mux tab, and the refused
    /// shapes (split mux source) never touch the daemon or the local tree.
    #[test]
    fn promote_and_demote_on_mux_tabs_break_and_join_daemon_side() {
        let (mut ws, path) = attached("promote-demote");
        send(&ws, "split-window -h -t %0");
        drain_until_linked(&mut ws, "split");
        let windows_before = send(&ws, "list-windows").len();

        // Demote of a split mux tab is refused before pick mode.
        let tab0 = ws.tmux_state.tmux_pane_owner(0).unwrap().0;
        ws.tab_manager.switch_to(tab0);
        assert!(ws.mux_demote_refusal(tab0, None).is_some());
        ws.start_demote_tab();
        assert!(
            !ws.pane_transfer_state.is_active(),
            "a split mux tab must not enter demote pick mode"
        );

        // Promote the focused pane: break-pane, a new daemon window + tab.
        let focused = ws.focused_mux_pane_from_native().expect("mux pane focused");
        quiesce(&mut ws);
        ws.promote_pane_to_tab();
        drain_until_linked(&mut ws, "promote (break-pane)");
        assert_eq!(
            send(&ws, "list-windows").len(),
            windows_before + 1,
            "promote made a daemon window"
        );
        let promoted_tab = ws.tmux_state.tmux_pane_owner(focused).unwrap().0;
        assert_ne!(promoted_tab, tab0, "the promoted pane has its own tab");

        // Demote it back: single-pane mux tab into the other mux tab.
        let other = if focused == 0 { 1 } else { 0 };
        let (target_tab, target_native) = ws.tmux_state.tmux_pane_owner(other).unwrap();
        assert_eq!(ws.mux_demote_refusal(promoted_tab, Some(target_tab)), None);
        quiesce(&mut ws);
        ws.execute_demote(
            promoted_tab,
            target_tab,
            target_native,
            crate::pane::SplitDirection::Vertical,
        );
        drain_until_linked(&mut ws, "demote (join-pane)");
        assert_eq!(
            send(&ws, "list-windows").len(),
            windows_before,
            "the joined pane's window closed"
        );
        assert_eq!(
            ws.tmux_state.tmux_pane_owner(focused).map(|o| o.0),
            Some(target_tab),
            "the demoted pane now lives in the target tab"
        );
        assert!(ws.tab_manager.get_tab(promoted_tab).is_none());

        let _ = std::fs::remove_file(&path);
    }

    /// A LOCAL tab demoted into a mux tab is refused (a local PTY subtree
    /// inside a daemon mirror is dropped by the next layout push) and the
    /// local tab's tree is left untouched. Needs no daemon-side move, so it
    /// runs against the pinned core.
    #[test]
    fn demoting_a_local_tab_into_a_mux_tab_is_refused() {
        let (mut ws, path) = attached("demote-local-refused");
        let (mux_tab, mux_native) = ws.tmux_state.tmux_pane_owner(0).unwrap();
        let local_tab = ws
            .tab_manager
            .new_tab(
                &ws.config.load(),
                std::sync::Arc::clone(&ws.runtime),
                false,
                None,
            )
            .expect("local tab");
        ws.tab_manager
            .get_tab_mut(local_tab)
            .unwrap()
            .init_pane_manager();
        let local_panes = |ws: &WindowState| {
            ws.tab_manager
                .get_tab(local_tab)
                .and_then(|t| t.pane_manager())
                .map(|pm| pm.pane_count())
        };
        let before = local_panes(&ws);
        ws.overlay_state.toasts.clear();

        ws.execute_demote(
            local_tab,
            mux_tab,
            mux_native,
            crate::pane::SplitDirection::Vertical,
        );

        assert!(
            ws.last_toast_text()
                .is_some_and(|t| t.contains("cannot merge")),
            "the refusal is surfaced: {:?}",
            ws.last_toast_text()
        );
        assert!(
            ws.tab_manager.get_tab(local_tab).is_some(),
            "local tab kept"
        );
        assert_eq!(local_panes(&ws), before, "local tree untouched");
        assert_eq!(
            ws.tab_manager
                .get_tab(mux_tab)
                .and_then(|t| t.pane_manager())
                .map(|pm| pm.pane_count()),
            Some(1),
            "the mux mirror gained no local pane"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn pane_info_reply_parses_window_and_size() {
        use super::super::mux_transport::parse_pane_info;
        assert_eq!(parse_pane_info("%3 @2 80x24 cmd=enNo"), Some((2, (80, 24))));
        assert_eq!(parse_pane_info("%3 @2 80x24"), Some((2, (80, 24))));
        assert_eq!(parse_pane_info("%3 2 80x24"), None);
        assert_eq!(parse_pane_info(""), None);
    }

    /// Card 01a0ef3b criterion 2: handling a daemon-created window makes no
    /// synchronous daemon round-trip on the event loop. Against a daemon
    /// that accepts but never answers, the old inline `list-panes` alone
    /// sat out the core client's 10 s reply timeout (then one `pane-info`
    /// per pane); the window-add handler, the drain that applies job
    /// results, and a seed request must now all return at once.
    #[test]
    fn new_window_handling_never_waits_on_a_silent_daemon() {
        use super::super::mux::tests::{connect, spawn_silent_daemon};
        let path = socket_path("silent-adopt");
        spawn_silent_daemon(&path);
        let mut ws = manners_state();
        ws.tmux_state.transport = Some(Box::new(connect(&path)));
        ws.handle_tmux_window_add(7);
        assert!(ws.tmux_state.tmux_sync.get_tab(7).is_some());

        let started = Instant::now();
        ws.adopt_new_mux_window(7);
        ws.queue_mux_pane_seeds(&[3, 4]);
        for _ in 0..5 {
            ws.check_mux_notifications();
        }
        let took = started.elapsed();
        assert!(
            took < Duration::from_millis(500),
            "new-window handling blocked the event loop for {took:?}"
        );
        assert!(
            ws.tmux_state.mux_jobs_in_flight(),
            "the queries are outstanding off-loop, so the loop keeps polling"
        );
        let _ = std::fs::remove_file(&path);
    }

    /// An off-loop seed is a clear plus a snapshot, so live output that
    /// arrives while it is in flight must replay AFTER it, not be erased
    /// by it. Output for panes with no seed pending is untouched.
    #[test]
    fn output_behind_an_in_flight_seed_replays_after_it() {
        let mut ws = manners_state();
        ws.tmux_state.mux_seeds_in_flight.insert(5, 1);
        assert!(ws.hold_output_behind_seed(5, b"late-1 "));
        assert!(ws.hold_output_behind_seed(5, b"late-2"));
        assert!(!ws.hold_output_behind_seed(6, b"other pane"));

        ws.land_mux_pane_seeds(vec![(
            5,
            Ok(PaneSeedPayload {
                screen: vec!["snapshot".to_string()],
                graphics_osc: Vec::new(),
            }),
        )]);
        assert_eq!(
            ws.tmux_state.mux_screen_seeds.get(&5).map(Vec::as_slice),
            Some(&b"\x1b[H\x1b[2Jsnapshotlate-1 late-2"[..]),
            "the held output follows the snapshot inside the seed"
        );
        assert!(ws.tmux_state.mux_seeds_in_flight.is_empty());
        assert!(!ws.hold_output_behind_seed(5, b"live again"));

        // A failed seed releases what it held instead of losing it.
        ws.tmux_state.mux_screen_seeds.clear();
        ws.tmux_state.mux_seeds_in_flight.insert(8, 1);
        assert!(ws.hold_output_behind_seed(8, b"kept"));
        ws.land_mux_pane_seeds(vec![(8, Err(std::io::Error::other("timed out")))]);
        assert_eq!(
            ws.tmux_state.mux_screen_seeds.get(&8).map(Vec::as_slice),
            Some(&b"kept"[..])
        );

        // A seed landing after detach cleared the bookkeeping is dropped.
        ws.tmux_state.mux_screen_seeds.clear();
        ws.land_mux_pane_seeds(vec![(
            9,
            Ok(PaneSeedPayload {
                screen: vec!["stale".to_string()],
                graphics_osc: Vec::new(),
            }),
        )]);
        assert!(ws.tmux_state.mux_screen_seeds.is_empty());
    }

    /// The resurrection guard: discovery for a window that closed while
    /// the query was in flight pumps nothing and seeds nothing — a late
    /// %layout-change for an unmapped window would recreate its tab.
    #[test]
    fn discovery_result_for_a_closed_window_is_dropped() {
        let (transport, sent) =
            crate::app::tmux_handler::pane_write::tests::RecordingTransport::new();
        let mut ws = manners_state();
        ws.tmux_state.transport = Some(Box::new(transport));
        ws.finish_new_mux_window(4, &[(9, (80, 24))]);
        assert!(
            sent.lock().unwrap().is_empty(),
            "an unmapped window gets no layout pump: {:?}",
            sent.lock().unwrap()
        );
        assert!(ws.tmux_state.mux_seeds_in_flight.is_empty());

        ws.handle_tmux_window_add(4);
        ws.finish_new_mux_window(4, &[(9, (80, 24))]);
        assert_eq!(
            sent.lock().unwrap().as_slice(),
            ["refresh-client -t %9 -C 80x24"],
            "a still-mapped window is pumped"
        );
    }
}
