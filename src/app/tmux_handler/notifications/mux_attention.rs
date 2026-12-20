//! Agent attention across tabs (UX.md A17, V1, V2, V3): the roster cache
//! projected onto tabs and panes each frame, the session chip snapshot,
//! and "jump to the next agent needing attention".
//!
//! Every surface reads the one roster cache (`TmuxState::agent_roster`),
//! so tab badges, pane badges, the status widget, the palette rows, and the
//! A17 cycle cannot disagree about who is blocked.

use crate::app::window_state::WindowState;
use crate::pane::PaneId;
use crate::session_chip::{MuxHealth, SessionChip};
use crate::tab::TabId;
use crate::tab::pane_badges::{AgentAttention, TabMuxView};
use par_term_mux::AgentEntry;
use par_term_tmux::TmuxPaneId;

/// One agent that owes the user a look, in cycle order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AttentionTarget {
    pub(crate) tab: TabId,
    pub(crate) pane: PaneId,
    pub(crate) mux_pane: TmuxPaneId,
    pub(crate) attention: AgentAttention,
}

/// The A17 cycle order: question, blocked, then done-unseen, each group
/// in tab order then pane order. `tab_order` is the window's tab order;
/// `candidates` are mapped roster panes with their attention.
pub(crate) fn attention_order(
    tab_order: &[TabId],
    mut candidates: Vec<AttentionTarget>,
) -> Vec<AttentionTarget> {
    candidates.retain(|c| {
        matches!(
            c.attention,
            AgentAttention::Question | AgentAttention::Blocked | AgentAttention::DoneUnseen
        )
    });
    let tab_pos = |tab: TabId| {
        tab_order
            .iter()
            .position(|t| *t == tab)
            .unwrap_or(usize::MAX)
    };
    candidates.sort_by_key(|c| (std::cmp::Reverse(c.attention), tab_pos(c.tab), c.mux_pane));
    candidates
}

/// The target after `current` in `order`, wrapping; the first when
/// `current` is not in the list (the user is elsewhere).
pub(crate) fn next_attention(
    order: &[AttentionTarget],
    current: Option<TmuxPaneId>,
) -> Option<AttentionTarget> {
    if order.is_empty() {
        return None;
    }
    let next = current
        .and_then(|cur| order.iter().position(|t| t.mux_pane == cur))
        .map_or(0, |i| (i + 1) % order.len());
    Some(order[next])
}

/// Whether `tab` mirrors a daemon window while `attached`: the same rule as
/// `WindowState::mux_window_for_tab`, over the two values it reads, so the
/// refresh can ask while it holds other mux state mutably.
fn mux_window_in(attached: bool, windows: &crate::tmux::TmuxSync, tab: TabId) -> bool {
    attached && windows.get_window(tab).is_some()
}

/// Set `view` to what `attached`, `session` and `attention` imply for the tab
/// `tab`, and report whether it changed.
///
/// The agents are gathered into `scratch` and compared with the stored view
/// before anything is allocated, so a tab whose inputs are unchanged keeps its
/// view and its agents buffer as they are (ARC-017). This runs for every tab
/// on every frame.
fn sync_mux_view(
    view: &mut TabMuxView,
    tab: TabId,
    attached: bool,
    session: Option<&str>,
    attention: &[AttentionTarget],
    scratch: &mut Vec<(crate::pane::PaneId, AgentAttention)>,
) -> bool {
    scratch.clear();
    scratch.extend(
        attention
            .iter()
            .filter(|a| a.tab == tab)
            .map(|a| (a.pane, a.attention)),
    );
    let session = attached.then_some(session).flatten();
    if view.attached == attached && view.session.as_deref() == session && view.agents == scratch[..]
    {
        return false;
    }
    view.attached = attached;
    view.session = session.map(str::to_string);
    view.agents.clear();
    view.agents.extend_from_slice(scratch);
    true
}

/// The attention a roster entry raises, from its verbatim state and
/// par-term's own done-unseen mark.
///
/// A superseded claim (core 0.100.3) never asks for a look: the
/// conversation its state describes belongs to another pane, so a
/// question, a block, or an unseen finish raises nothing, on a pane, on a
/// tab, or in the A17 cycle. The working marker stays, because an agent
/// process does still run in the pane.
fn attention_of(entry: &AgentEntry, done_unseen: bool) -> Option<AgentAttention> {
    let attention = AgentAttention::from_roster(&entry.state, done_unseen)?;
    if entry.superseded == Some(true) && attention != AgentAttention::Working {
        return None;
    }
    Some(attention)
}

impl WindowState {
    /// Every mapped roster agent with its attention state.
    fn roster_attention(&self) -> Vec<AttentionTarget> {
        let mut targets = Vec::new();
        self.write_roster_attention(&mut targets);
        targets
    }

    /// Write every mapped roster agent with its attention state into
    /// `targets`, replacing what it held.
    ///
    /// The refresh keeps its buffer between frames, so an unchanged roster
    /// costs no allocation (ARC-017).
    fn write_roster_attention(&self, targets: &mut Vec<AttentionTarget>) {
        targets.clear();
        let roster = &self.tmux_state.agent_roster;
        targets.extend(roster.iter().filter_map(|entry| {
            let (tab, pane) = self.tmux_state.tmux_pane_owner(entry.pane)?;
            let attention = attention_of(entry, roster.is_done_unseen(entry.pane))?;
            Some(AttentionTarget {
                tab,
                pane,
                mux_pane: entry.pane,
                attention,
            })
        }));
    }

    /// Refresh every tab's par-mux view from the roster (UX.md V2/V3).
    /// Cheap (the roster is a handful of entries); runs once per frame
    /// before the tab bar and pane titles draw. A tab whose inputs are
    /// unchanged keeps the view it already holds (ARC-017).
    pub(crate) fn refresh_tab_mux_views(&mut self) {
        // The roster's targets are written into a buffer kept on the mux
        // state. It is moved out first: writing it needs the whole state,
        // and the loop below holds mutable borrows of that state's fields.
        let mut attention = std::mem::take(&mut self.tmux_state.roster_targets);
        self.write_roster_attention(&mut attention);
        // Borrowed field by field: the scratch is written while the session
        // name and the window map are read, and a borrow of the whole mux
        // state would conflict with itself.
        let mux = &mut self.tmux_state;
        let attached = mux.transport.is_some();
        let windows = &mux.tmux_sync;
        let session = mux.tmux_session_name.as_deref();
        let scratch = &mut mux.mux_view_scratch;
        for tab in self.tab_manager.tabs_mut() {
            sync_mux_view(
                &mut tab.mux_view,
                tab.id,
                mux_window_in(attached, windows, tab.id),
                session,
                &attention,
                scratch,
            );
        }
        // Back with its capacity, so the next frame refills it without
        // allocating.
        self.tmux_state.roster_targets = attention;
    }

    /// Hidden daemon tabs of this window (UX.md M4/D7), for the chip. The
    /// tmux gateway tab also hides itself; only mux-mapped tabs count.
    pub(crate) fn hidden_mux_tab_count(&self) -> usize {
        self.tab_manager
            .tabs()
            .iter()
            .filter(|t| t.is_hidden && self.mux_window_for_tab(t.id).is_some())
            .count()
    }

    /// This frame's session chip (UX.md V1).
    pub(crate) fn session_chip(&self) -> SessionChip {
        let attaching = self.tmux_state.mux_attach_pending.as_ref();
        let session = match (&self.tmux_state.transport, attaching) {
            (Some(_), _) => self.tmux_state.tmux_session_name.clone(),
            (None, Some(pending)) => Some(pending.name.clone()),
            (None, None) => None,
        };
        let health = if self.tmux_state.transport.is_none() && attaching.is_some() {
            MuxHealth::Attaching
        } else {
            self.tmux_state.mux_health
        };
        SessionChip {
            session,
            health,
            hidden_tabs: self.hidden_mux_tab_count(),
            last_error: self.tmux_state.mux_last_error.clone(),
        }
    }

    /// Apply a chip click.
    pub(crate) fn handle_session_chip_action(
        &mut self,
        action: crate::session_chip::SessionChipAction,
    ) {
        match action {
            crate::session_chip::SessionChipAction::OpenPicker => {
                if !self.overlay_ui.tmux_session_picker_ui.visible {
                    self.overlay_ui.tmux_session_picker_ui.show_picker();
                    self.refresh_mux_directory();
                }
            }
            crate::session_chip::SessionChipAction::DismissError => {
                self.tmux_state.mux_last_error = None;
            }
        }
        self.focus_state.needs_redraw = true;
        self.request_redraw();
    }

    /// A17 `focus_next_attention_agent`: jump to the next roster agent that
    /// has a question, is blocked, then done-unseen, cycling across tabs. Focusing a
    /// done-unseen agent marks it seen, so the order is recomputed on every
    /// press. A superseded claim never enters the cycle ([`attention_of`]).
    /// Returns false when no agent needs attention.
    pub(crate) fn focus_next_attention_agent(&mut self) -> bool {
        let tab_order: Vec<TabId> = self.tab_manager.tabs().iter().map(|t| t.id).collect();
        let order = attention_order(&tab_order, self.roster_attention());
        let current = self.focused_mux_pane_from_native();
        match next_attention(&order, current) {
            Some(target) => self.focus_agent_roster_pane(target.mux_pane),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AgentAttention as A;

    fn t(tab: TabId, mux_pane: TmuxPaneId, attention: AgentAttention) -> AttentionTarget {
        AttentionTarget {
            tab,
            pane: mux_pane as PaneId,
            mux_pane,
            attention,
        }
    }

    /// A superseded claim (core 0.100.3) never asks for a look: whatever
    /// its agent reported, only the working marker survives.
    #[test]
    fn a_superseded_claim_raises_no_attention() {
        use par_term_mux::{AgentEntry, AgentSource};
        let row = |state: &str, superseded: Option<bool>| AgentEntry {
            pane: 0,
            agent: "claude".to_string(),
            state: state.to_string(),
            source: AgentSource::Hook,
            reason: None,
            last_input_at: None,
            stalled: None,
            superseded,
        };
        assert_eq!(attention_of(&row("blocked", None), false), Some(A::Blocked));
        assert_eq!(
            attention_of(&row("question", None), false),
            Some(A::Question)
        );
        assert_eq!(attention_of(&row("idle", None), true), Some(A::DoneUnseen));
        assert_eq!(attention_of(&row("working", None), false), Some(A::Working));
        assert_eq!(attention_of(&row("idle", None), false), None);
        for state in ["blocked", "question", "done"] {
            assert_eq!(
                attention_of(&row(state, Some(true)), false),
                None,
                "a superseded {state} raises nothing"
            );
        }
        assert_eq!(
            attention_of(&row("idle", Some(true)), true),
            None,
            "a superseded unseen finish is not owed a look"
        );
        assert_eq!(
            attention_of(&row("working", Some(true)), false),
            Some(A::Working),
            "the working marker is information, not a request"
        );
    }

    #[test]
    fn blocked_agents_come_before_done_unseen_in_tab_order() {
        let order = attention_order(
            &[3, 1, 2],
            vec![
                t(1, 10, A::DoneUnseen),
                t(2, 20, A::Blocked),
                t(3, 30, A::Working),
                t(3, 31, A::Blocked),
                t(1, 11, A::Blocked),
            ],
        );
        let panes: Vec<TmuxPaneId> = order.iter().map(|o| o.mux_pane).collect();
        assert_eq!(
            panes,
            vec![31, 11, 20, 10],
            "blocked in tab order (tab 3, 1, 2), then done-unseen; working never"
        );
    }

    #[test]
    fn question_agents_come_before_blocked() {
        let order = attention_order(
            &[1, 2],
            vec![
                t(1, 1, A::Blocked),
                t(2, 2, A::Question),
                t(1, 3, A::DoneUnseen),
            ],
        );
        assert_eq!(
            order.iter().map(|o| o.mux_pane).collect::<Vec<_>>(),
            vec![2, 1, 3]
        );
        assert_eq!(next_attention(&order, None).map(|o| o.mux_pane), Some(2));
    }

    #[test]
    fn the_cycle_advances_and_wraps() {
        let order = attention_order(&[1, 2], vec![t(1, 1, A::Blocked), t(2, 2, A::Blocked)]);
        assert_eq!(next_attention(&order, None).map(|o| o.mux_pane), Some(1));
        assert_eq!(next_attention(&order, Some(1)).map(|o| o.mux_pane), Some(2));
        assert_eq!(next_attention(&order, Some(2)).map(|o| o.mux_pane), Some(1));
        assert_eq!(
            next_attention(&order, Some(99)).map(|o| o.mux_pane),
            Some(1),
            "from a pane not in the list, start at the top"
        );
        assert_eq!(next_attention(&[], Some(1)), None);
    }

    /// ARC-017: the roster's attention targets are written into a buffer the
    /// caller keeps between frames, and the buffer is replaced rather than
    /// appended to. Break it catches: a reused buffer returning last frame's
    /// targets again, or differing from the allocating accessor.
    #[test]
    fn roster_targets_written_into_a_reused_buffer_replace_what_was_there() {
        let runtime = std::sync::Arc::new(
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap(),
        );
        let mut ws = WindowState::new(crate::config::Config::default(), runtime);
        // Two rostered agents on pane 10 and 11, both owned by tab 1 pane 1
        // and tab 1 pane 2.
        let row = |pane: u64, state: &str| {
            par_term_mux::AgentEntry::parse_list_line(&format!("%{pane} claude {state} hook"))
                .expect("row parses")
        };
        ws.tmux_state.tmux_pane_owners.insert(10, (1, 1));
        ws.tmux_state.tmux_pane_owners.insert(11, (1, 2));
        ws.tmux_state
            .agent_roster
            .fill_from_list(vec![row(10, "working"), row(11, "blocked")]);

        let mut buffer = Vec::new();
        ws.write_roster_attention(&mut buffer);
        let key = |t: &AttentionTarget| (t.tab, t.pane, t.mux_pane, t.attention);
        assert_eq!(buffer.len(), 2, "one target per rostered agent");
        let first: Vec<_> = buffer.iter().map(key).collect();

        // Stale content from an unrelated use of the buffer must not survive.
        buffer.extend([buffer[0], buffer[0], buffer[0]]);
        ws.write_roster_attention(&mut buffer);
        assert_eq!(
            buffer.len(),
            2,
            "a reused buffer holds only the current targets"
        );
        assert_eq!(buffer.iter().map(key).collect::<Vec<_>>(), first);

        // It agrees with the allocating accessor.
        let allocated = ws.roster_attention();
        assert_eq!(
            buffer.iter().map(key).collect::<Vec<_>>(),
            allocated.iter().map(key).collect::<Vec<_>>()
        );

        // A roster change is reflected on the next call.
        ws.tmux_state
            .agent_roster
            .fill_from_list(vec![row(10, "idle")]);
        ws.write_roster_attention(&mut buffer);
        assert!(
            buffer.is_empty(),
            "an idle agent owes no look, so no target remains"
        );
    }

    /// ARC-017: a tab's mux view is replaced only when it would differ from
    /// the one it already holds. Break it catches: a view going stale (an
    /// input changed and the view was not updated) or being reallocated every
    /// frame while nothing changed.
    #[test]
    fn mux_view_is_rebuilt_only_when_its_inputs_change() {
        let mut scratch = Vec::new();
        let attention = [
            t(1, 10, A::Working),
            t(1, 11, A::Blocked),
            t(2, 20, A::Question),
        ];

        // Nothing stored yet: a view is built and it counts as a change.
        let mut view = TabMuxView::default();
        assert!(sync_mux_view(
            &mut view,
            1,
            true,
            Some("work"),
            &attention,
            &mut scratch
        ));
        assert!(view.attached);
        assert_eq!(view.session.as_deref(), Some("work"));
        assert_eq!(view.agents, vec![(10, A::Working), (11, A::Blocked)]);

        // Same inputs: no change, and the stored agents are the same
        // allocation, not a fresh equal one.
        let before = view.agents.as_ptr();
        assert!(!sync_mux_view(
            &mut view,
            1,
            true,
            Some("work"),
            &attention,
            &mut scratch
        ));
        assert_eq!(
            view.agents.as_ptr(),
            before,
            "unchanged view must not be reallocated"
        );

        // Each input on its own is enough to rebuild.
        assert!(sync_mux_view(
            &mut view,
            1,
            false,
            Some("work"),
            &attention,
            &mut scratch
        ));
        assert!(!view.attached);
        assert_eq!(view.session, None, "a detached tab carries no session name");
        assert!(sync_mux_view(
            &mut view,
            1,
            true,
            Some("other"),
            &attention,
            &mut scratch
        ));
        assert_eq!(view.session.as_deref(), Some("other"));
        assert!(sync_mux_view(
            &mut view,
            1,
            true,
            Some("other"),
            &[t(1, 10, A::DoneUnseen)],
            &mut scratch
        ));
        assert_eq!(view.agents, vec![(10, A::DoneUnseen)]);

        // A tab with no agents and nothing stored for it is unchanged.
        let mut bare = TabMuxView {
            attached: true,
            session: Some("other".to_string()),
            agents: Vec::new(),
        };
        assert!(!sync_mux_view(
            &mut bare,
            99,
            true,
            Some("other"),
            &attention,
            &mut scratch
        ));
        assert!(bare.agents.is_empty());
    }
}
