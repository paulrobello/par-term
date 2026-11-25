//! Local-pane agent detection for the agent roster (the mux-by-default
//! follow-up: daemon panes report through the wire, LOCAL (non-mux) panes
//! have no daemon — their agents are detected from the OS process tree).
//!
//! A pane counts as local when the daemon does not map it: its
//! `(tab id, pane id)` pair is not a `tmux_pane_owners` value. Detection
//! inspects each pane shell's direct children from a shared OS process
//! snapshot, matched by exact executable name against
//! [`par_term_mux::ADOPTABLE_KINDS`] plus the hook agents `pi`/`omp`
//! (their binaries are as recognizable by name as the scrape-tier kinds).
//!
//! ## Honesty contract
//!
//! Process detection sees a running agent binary, nothing else. A local
//! row is always `working` + scrape-sourced, never blocked/question/done
//! (those are hook states only daemon rows carry) and never done-unseen
//! (the synthetic namespace never enters `done_unseen`). The surfaces
//! render the limit in plain words instead of faking a state.
//!
//! ## Cadence and placement
//!
//! One process-wide scan serves every window (ARC-013): the coordinator on
//! `WindowManager` collects the local panes of ALL windows, submits one
//! scan per [`DETECTION_INTERVAL`] to the shared worker (one thread, one
//! [`ChildProcessSnapshot`], one refresh per cycle), and applies the landed
//! result to each window's roster filtered to that window's panes. Scanning
//! stops entirely when nothing reads the roster — the status-bar AgentRoster
//! widget is enabled in some window's config, or a command palette is open
//! (the palette reads the roster even when its widget is off). The UI thread
//! only polls the landed result and reconciles each roster's synthetic
//! namespace via [`AgentRoster::set_local_agents`] — at most once per
//! [`POLL_INTERVAL`], so the caller's every-iteration call costs one
//! timestamp check.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

use par_term_terminal::{ChildProcessSnapshot, TerminalManager};
use winit::window::WindowId;

use super::agent_roster::AgentRoster;
use crate::app::window_state::WindowState;
use crate::pane::PaneId;
use crate::tab::TabId;

/// How often a detection scan may start. Process-table inspection is not
/// free, so detection is still eventually consistent (seconds), never
/// per-frame.
const DETECTION_INTERVAL: Duration = Duration::from_secs(3);

/// How often [`RosterScanCoordinator::poll`] does any work. The caller runs
/// on every event-loop iteration; without this gate each call walked every
/// tab and pane (an `Arc` clone per local pane) at loop speed. One second
/// also bounds how long a landed scan waits to be applied — well inside the
/// seconds-scale consistency the detector already promises (ARC-013).
const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// The worker's result: owning window plus pane ownership pair and detected
/// agent kind.
type Detections = Vec<(WindowId, TabId, PaneId, String)>;

/// A local pane entry: owning window, ownership pair, terminal handle.
type LocalPane = (
    WindowId,
    TabId,
    PaneId,
    Arc<tokio::sync::RwLock<TerminalManager>>,
);

/// One scan's pane set plus where its result goes.
struct Scan {
    panes: Vec<LocalPane>,
    result: mpsc::Sender<Detections>,
}

/// The process-wide scan worker (ARC-013): one thread and one
/// [`ChildProcessSnapshot`] serve every window, refreshing the OS process
/// table at most once per [`DETECTION_INTERVAL`] no matter how many windows
/// submit scans. Returns `None` when the thread could not start; detection
/// then stays off until the process restarts.
fn scan_worker() -> Option<&'static mpsc::SyncSender<Scan>> {
    static WORKER: OnceLock<Option<mpsc::SyncSender<Scan>>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<Scan>(16);
            std::thread::Builder::new()
                .name("local-roster".into())
                .spawn(move || {
                    let mut snapshot = ChildProcessSnapshot::default();
                    let mut refreshed: Option<Instant> = None;
                    for scan in rx {
                        // The table refreshes on the first scan of a cycle;
                        // later scans in the same interval reuse it. A scan
                        // submitted just before the boundary may see a table
                        // up to DETECTION_INTERVAL old — inside the
                        // eventual-consistency contract.
                        if refreshed.is_none_or(|at| at.elapsed() >= DETECTION_INTERVAL) {
                            snapshot.refresh();
                            refreshed = Some(Instant::now());
                        }
                        let detected: Detections = scan
                            .panes
                            .into_iter()
                            .filter_map(|(window, tab, pane, terminal)| {
                                // Blocking reads are confined to this worker. try_read is
                                // not used here: the renderer may hold the lock briefly on
                                // every frame, and a skipped pane would report nothing for
                                // that whole cycle.
                                let pid = terminal.blocking_read().get_shell_pid()?;
                                let kind = detected_agent(snapshot.children(pid))?;
                                Some((window, tab, pane, kind.to_owned()))
                            })
                            .collect();
                        let _ = scan.result.send(detected);
                    }
                })
                .map_err(|error| log::warn!("Cannot start local roster scanner: {error}"))
                .ok()?;
            Some(tx)
        })
        .as_ref()
}

/// The process-wide roster scan coordinator (ARC-013): the one submitter and
/// lander for the shared scan, owned by `WindowManager` because the scan
/// covers every window's panes.
pub(crate) struct RosterScanCoordinator {
    last_poll: Option<Instant>,
    next_scan: Option<Instant>,
    pending: Option<mpsc::Receiver<Detections>>,
}

impl RosterScanCoordinator {
    pub(crate) fn new() -> Self {
        Self {
            last_poll: None,
            next_scan: None,
            pending: None,
        }
    }

    /// Whether a scan is out and has not landed yet (test seam).
    #[cfg(test)]
    pub(crate) fn scan_in_flight(&self) -> bool {
        self.pending.is_some()
    }

    /// One upkeep tick: land a finished scan, then start a new one when the
    /// interval has elapsed and none is in flight. Process-table inspection
    /// and terminal-lock waits never run here — the caller is the event
    /// loop's upkeep, so everything is `try`/non-blocking by construction.
    ///
    /// Returns whether any window's roster changed (a redraw signal; the
    /// changed window's `needs_redraw` is set directly).
    pub(crate) fn poll(&mut self, windows: &mut HashMap<WindowId, WindowState>) -> bool {
        if !roster_has_readers(windows) {
            // Nothing shows the roster (no AgentRoster widget, no palette):
            // stop scanning. An in-flight result is dropped; stale rows stay
            // where they are and the palette filters dead panes at read time.
            self.pending = None;
            self.next_scan = None;
            return false;
        }
        if self
            .last_poll
            .is_some_and(|last| last.elapsed() < POLL_INTERVAL)
        {
            return false;
        }
        self.last_poll = Some(Instant::now());
        let local = collect_local_panes(windows);
        let mut changed = false;
        if let Some(rx) = self.pending.take() {
            match rx.try_recv() {
                Ok(detected) => {
                    changed = apply_detections(windows, detected);
                }
                // The worker died without sending — the scan is simply over.
                Err(mpsc::TryRecvError::Disconnected) => {}
                Err(mpsc::TryRecvError::Empty) => self.pending = Some(rx),
            }
        }
        if self.pending.is_some() {
            return changed;
        }
        // Nothing local anywhere: every window's synthetic namespace dies
        // now, without a worker (an in-flight result, if any, would be
        // retained to nothing).
        if local.is_empty() {
            for ws in windows.values_mut() {
                if ws.tmux_state.agent_roster.has_local() {
                    ws.tmux_state.agent_roster.set_local_agents(Vec::new());
                    ws.focus_state.needs_redraw = true;
                    changed = true;
                }
            }
            return changed;
        }
        if self.next_scan.is_some_and(|at| Instant::now() < at) {
            return changed;
        }
        let Some(worker) = scan_worker() else {
            return changed;
        };
        let (tx, rx) = mpsc::channel();
        if worker
            .try_send(Scan {
                panes: local,
                result: tx,
            })
            .is_ok()
        {
            self.next_scan = Some(Instant::now() + DETECTION_INTERVAL);
            self.pending = Some(rx);
        }
        changed
    }
}

/// Whether anything reads the roster right now (ARC-013): the status-bar
/// AgentRoster widget is enabled in some window's config, or a command
/// palette is open — the palette reads the roster even when its widget is
/// off.
fn roster_has_readers(windows: &HashMap<WindowId, WindowState>) -> bool {
    windows.values().any(|ws| {
        ws.config
            .load()
            .status_bar
            .status_bar_widgets
            .iter()
            .any(|w| w.enabled && w.id == crate::config::WidgetId::AgentRoster)
            || ws.overlay_ui.command_palette.visible
    })
}

/// The local panes of every window: non-gateway tabs' panes the daemon does
/// not map, tagged with the owning window so one shared result can be
/// filtered back per window.
fn collect_local_panes(windows: &HashMap<WindowId, WindowState>) -> Vec<LocalPane> {
    windows
        .iter()
        .flat_map(|(window_id, ws)| {
            let owners = &ws.tmux_state.tmux_pane_owners;
            ws.tab_manager
                .tabs()
                .iter()
                .filter(|tab| !tab.tmux.tmux_gateway_active)
                .flat_map(move |tab| {
                    tab.pane_manager().into_iter().flat_map(move |pm| {
                        pm.all_panes().into_iter().filter_map(move |pane| {
                            let owned = owners.values().any(|owner| *owner == (tab.id, pane.id));
                            (!owned)
                                .then(|| (*window_id, tab.id, pane.id, Arc::clone(&pane.terminal)))
                        })
                    })
                })
        })
        .collect()
}

/// Apply one shared scan's result to every window, keeping only the rows
/// whose pane is still that window's local pane (absent-means-absent per
/// window). Returns whether any roster changed.
fn apply_detections(windows: &mut HashMap<WindowId, WindowState>, detected: Detections) -> bool {
    let mut changed = false;
    for (window_id, ws) in windows.iter_mut() {
        let rows: Vec<(TabId, PaneId, String)> = detected
            .iter()
            .filter(|(w, _, _, _)| w == window_id)
            .map(|(_, tab, pane, kind)| (*tab, *pane, kind.clone()))
            .collect();
        if rows.is_empty() && !ws.tmux_state.agent_roster.has_local() {
            continue;
        }
        if ws.tmux_state.agent_roster.set_local_agents(rows) {
            ws.focus_state.needs_redraw = true;
            changed = true;
        }
    }
    changed
}

/// Match a pane's shell children against the agent executables the product
/// knows. Exact basename only: `claude-helper` is not Claude.
fn detected_agent(children: &[String]) -> Option<&'static str> {
    par_term_mux::ADOPTABLE_KINDS
        .iter()
        .copied()
        .chain(["pi", "omp"])
        .find(|kind| {
            children.iter().any(|name| {
                name.strip_suffix(".exe")
                    .unwrap_or(name)
                    .eq_ignore_ascii_case(kind)
            })
        })
}

/// Focus the local pane behind a synthetic roster id (`agent-roster-focus`
/// dispatch, local branch). Mirrors the daemon branch's flow — unhide a
/// hidden tab (UX.md M4), switch over visible-tab order (UX.md M13), focus
/// the pane — without the daemon-facing input sync a local pane needs
/// nothing of.
pub(crate) fn focus_local_roster_pane(
    ws: &mut crate::app::window_state::WindowState,
    encoded: par_term_tmux::TmuxPaneId,
) -> bool {
    let Some((tab_id, pane_id)) = AgentRoster::decode_local_pane(encoded) else {
        return false;
    };
    let owner_tab_id = ws.tab_manager.tabs().iter().find_map(|tab| {
        let owns = tab.id == tab_id
            && tab
                .pane_manager()
                .is_some_and(|pm| pm.get_pane(pane_id).is_some());
        owns.then_some(tab.id)
    });
    let Some(owner_tab_id) = owner_tab_id else {
        return false;
    };
    // D7 (UX.md M4): the owning tab may be hidden; selecting the agent is a
    // request to see that pane again, so the tab re-shows.
    if let Some(tab) = ws.tab_manager.get_tab_mut(owner_tab_id) {
        tab.is_hidden = false;
    }
    // 1-based over VISIBLE tabs (the switch_to_tab_index contract, UX.md M13).
    let Some(visible_index) = ws
        .tab_manager
        .visible_tabs()
        .iter()
        .position(|t| t.id == owner_tab_id)
    else {
        return false;
    };
    ws.switch_to_tab_index(visible_index + 1);
    if let Some(tab) = ws.tab_manager.active_tab_mut()
        && let Some(pm) = tab.pane_manager_mut()
    {
        pm.focus_pane(pane_id);
    }
    ws.focus_state.needs_redraw = true;
    ws.request_redraw();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_agent_executables_by_exact_name() {
        assert_eq!(detected_agent(&["claude".to_string()]), Some("claude"));
        assert_eq!(detected_agent(&["OMP.exe".to_string()]), Some("omp"));
        assert_eq!(
            detected_agent(&["claude-helper".to_string(), "node".to_string()]),
            None,
            "substring matches would fake agents that are not there"
        );
        assert_eq!(detected_agent(&[]), None);
    }
}
