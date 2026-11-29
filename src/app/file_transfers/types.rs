//! Data types for file transfer state tracking.
//!
//! Extracted from `file_transfers.rs` (R-42) to isolate type definitions from
//! the logic and overlay rendering layers.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Weak};
use tokio::sync::RwLock;

use crate::tab::{Tab, TabId, TabManager};
use par_term_terminal::TerminalManager;
use std::sync::atomic::{AtomicBool, AtomicUsize};

use parking_lot::Mutex;

use par_term_emu_core_rust::terminal::file_transfer::TransferDirection;

use std::collections::VecDeque;

/// Maximum completed downloads held between save dialogs (SEC-015). One is
/// the normal case; anything approaching this cap is a remote-driven dialog
/// flood, not a user workflow.
const MAX_PENDING_SAVES: usize = 8;

/// Maximum total bytes of queued download payloads (SEC-015). Payloads here
/// sit outside the core's 320 MiB aggregate budget once taken from it, so
/// the frontend bounds them explicitly.
const MAX_PENDING_SAVE_BYTES: usize = 128 * 1024 * 1024;

/// Maximum upload requests held between file pickers (SEC-015).
const MAX_PENDING_UPLOADS: usize = 8;

/// UI-friendly information about an active file transfer
#[derive(Debug, Clone)]
pub(crate) struct TransferInfo {
    /// Display filename
    pub filename: String,
    /// Transfer direction
    pub direction: TransferDirection,
    /// Bytes transferred so far
    pub bytes_transferred: usize,
    /// Total expected bytes (None if unknown)
    pub total_bytes: Option<usize>,
}

/// The exact terminal that supplied a transfer, without owning its PTY or tab.
#[derive(Clone, Debug)]
pub(crate) struct TransferOrigin {
    tab_id: TabId,
    title: String,
    terminal: Weak<RwLock<TerminalManager>>,
    lifetime: Weak<()>,
    incarnation: u64,
}

impl TransferOrigin {
    pub(super) fn capture(tab: &Tab, term: &TerminalManager) -> Self {
        Self {
            tab_id: tab.id,
            title: super::dialog_text(&tab.title),
            terminal: Arc::downgrade(&tab.terminal),
            lifetime: Arc::downgrade(&tab.transfer_lifetime),
            incarnation: term.pty_incarnation(),
        }
    }

    pub(super) fn source(&self) -> String {
        format!("Terminal tab #{} ({})", self.tab_id, self.title)
    }

    pub(super) fn is_open(&self) -> bool {
        self.lifetime.strong_count() != 0
    }

    pub(super) fn write_batch(&self, term: &TerminalManager, bytes: &[u8]) -> Result<(), String> {
        term.write_transfer_batch(self.incarnation, &self.lifetime, bytes)
            .map_err(|e| format!("PTY write failed: {e}"))
    }

    pub(super) fn enqueue_abort(&self, term: &TerminalManager) -> std::io::Result<()> {
        term.enqueue_transfer_abort(self.incarnation, self.lifetime.clone())
    }

    fn matches(&self, tabs: &TabManager) -> bool {
        tabs.get_tab(self.tab_id).is_some_and(|tab| {
            !tab.is_hidden
                && self
                    .lifetime
                    .ptr_eq(&Arc::downgrade(&tab.transfer_lifetime))
                && self.terminal.ptr_eq(&Arc::downgrade(&tab.terminal))
                && tab
                    .terminal
                    .try_read()
                    .map_or(true, |term| self.incarnation == term.pty_incarnation())
        })
    }

    pub(super) fn resolve(&self, tabs: &TabManager) -> Option<Arc<RwLock<TerminalManager>>> {
        let terminal = self
            .matches(tabs)
            .then(|| self.terminal.upgrade())
            .flatten()?;
        let current = terminal
            .try_read()
            .is_ok_and(|term| self.incarnation == term.pty_incarnation());
        current.then_some(terminal)
    }
}

/// One dialog owns the unchanged head of the indicated FIFO until it resolves.
pub(super) struct TransferApproval {
    pub direction: Option<TransferDirection>,
    decision: Receiver<bool>,
    _lease: Arc<super::TransferDialogLease>,
}

impl TransferApproval {
    pub(super) fn new(
        direction: TransferDirection,
        decision: Receiver<bool>,
        lease: Arc<super::TransferDialogLease>,
    ) -> Self {
        Self {
            direction: Some(direction),
            decision,
            _lease: lease,
        }
    }

    pub(super) fn poll(&self) -> Option<bool> {
        match self.decision.try_recv() {
            Ok(allowed) => Some(allowed),
            Err(TryRecvError::Disconnected) => Some(false),
            Err(TryRecvError::Empty) => None,
        }
    }
}

/// A completed download awaiting the save dialog
#[derive(Debug)]
pub(crate) struct PendingSave {
    pub origin: TransferOrigin,
    /// Suggested filename
    pub filename: String,
    /// The downloaded data
    pub data: Vec<u8>,
}

/// An upload request awaiting the file picker
#[derive(Debug)]
pub(crate) struct PendingUpload {
    pub origin: TransferOrigin,
}

pub(super) enum PendingTransfer {
    Download(PendingSave),
    Upload(PendingUpload),
}

/// An upload whose file is being read, archived, and base64-encoded on a
/// background thread. Shown as an indeterminate overlay row while it runs.
#[derive(Debug)]
pub(crate) struct PreparingUpload {
    /// Display filename
    pub filename: String,
}

/// Handed from the upload preparation thread back to the main thread once
/// the wire payload is ready (or the preparation failed). Keeps the
/// read/archive/encode work - gigabytes of memory traffic for large files -
/// off the event loop thread.
pub(crate) enum PreparedUpload {
    Ready {
        filename: String,
        file_size: usize,
        total_wire_bytes: usize,
        response: Vec<u8>,
        origin: TransferOrigin,
    },
    Failed {
        filename: String,
        message: String,
        origin: TransferOrigin,
    },
}

/// Tracks a background upload being written to the PTY in chunks.
pub(crate) struct ActiveUpload {
    /// Display filename
    pub filename: String,
    /// Original file size (for user-facing display)
    pub file_size: usize,
    /// Total bytes to write to the PTY (base64-encoded size)
    pub total_wire_bytes: usize,
    /// Bytes written to the PTY so far (updated atomically by writer thread)
    pub bytes_written: Arc<AtomicUsize>,
    /// Whether the write has finished (success or error)
    pub completed: Arc<AtomicBool>,
    /// Error message if the write failed
    pub error: Arc<Mutex<Option<String>>>,
}

/// A recently-completed transfer shown briefly in the overlay.
/// Covers both uploads and downloads that completed too fast for
/// the active_transfers polling to catch.
pub(crate) struct RecentTransfer {
    /// Display filename
    pub filename: String,
    /// File size in bytes
    pub size: usize,
    /// Transfer direction
    pub direction: TransferDirection,
    /// When the transfer completed
    pub completed_at: std::time::Instant,
}

/// Tracks all file transfer UI state
#[derive(Default)]
pub(crate) struct FileTransferState {
    /// Currently active transfers (for overlay display)
    pub active_transfers: Vec<TransferInfo>,
    /// Completed downloads waiting to be saved
    pub pending_saves: VecDeque<PendingSave>,
    /// Total bytes queued in `pending_saves`, kept in lockstep with the
    /// queue by [`FileTransferState::queue_pending_save`] and
    /// [`FileTransferState::pop_pending_save`] (SEC-015 budget).
    pub pending_save_bytes: usize,
    /// Upload requests waiting for the file picker
    pub pending_uploads: VecDeque<PendingUpload>,
    /// Uploads currently being read/archived/encoded off the main thread
    pub preparing_uploads: Vec<PreparingUpload>,
    /// Channel carrying finished preparations from the upload threads back
    /// to the main thread; `None` while no preparation is in flight.
    pub prepared_rx: Option<std::sync::mpsc::Receiver<PreparedUpload>>,
    /// Background uploads being written to the PTY
    pub active_uploads: Vec<ActiveUpload>,
    /// Recently completed transfers (shown briefly in overlay)
    pub recent_transfers: Vec<RecentTransfer>,
    /// Whether a modal dialog (save/open) is currently showing
    pub dialog_open: bool,
    pub(super) approval: Option<TransferApproval>,
    /// When the last transfer completed (for auto-hiding the overlay)
    pub last_completion_time: Option<std::time::Instant>,
    /// Last time the core's transfer lists were polled (SEC-010). The core's
    /// accessors deep-clone every transfer payload, so polling runs at most
    /// once per [`crate::app::file_transfers::TRANSFER_POLL_INTERVAL`].
    pub last_core_poll: Option<std::time::Instant>,
    /// Total wire bytes across active uploads at the last sample, used by
    /// the poll-task gate to hold `ControlFlow::Poll` only while upload
    /// progress actually changes (QA-006). Written by
    /// [`crate::app::handler::window_state_impl::about_to_wait::poll_tasks::upload_progress_changed`].
    pub last_observed_wire_bytes: usize,
}

impl FileTransferState {
    pub(super) fn take_resolved_approval(
        &mut self,
    ) -> Option<(PendingTransfer, bool, TransferApproval)> {
        let allowed = self.approval.as_ref()?.poll()?;
        let approval = self.approval.take()?;
        let request = self.pop_pending_transfer(approval.direction?)?;
        Some((request, allowed, approval))
    }

    pub(super) fn discard_closed_requests(&mut self, tabs: &TabManager) {
        // Leave the native dialog occupied until it closes. A late answer
        // cannot authorize the replacement queue head.
        if let Some(approval) = &mut self.approval {
            let origin = match approval.direction {
                Some(TransferDirection::Download) => {
                    self.pending_saves.front().map(|save| &save.origin)
                }
                Some(TransferDirection::Upload) => {
                    self.pending_uploads.front().map(|upload| &upload.origin)
                }
                None => None,
            };
            if origin.is_none_or(|origin| !origin.matches(tabs)) {
                approval.direction = None;
            }
        }
        self.pending_saves.retain(|save| {
            if save.origin.matches(tabs) {
                true
            } else {
                self.pending_save_bytes -= save.data.len();
                false
            }
        });
        self.pending_uploads
            .retain(|upload| upload.origin.matches(tabs));
    }

    pub(super) fn pop_pending_transfer(
        &mut self,
        direction: TransferDirection,
    ) -> Option<PendingTransfer> {
        match direction {
            TransferDirection::Download => self.pop_pending_save().map(PendingTransfer::Download),
            TransferDirection::Upload => self
                .pending_uploads
                .pop_front()
                .map(PendingTransfer::Upload),
        }
    }

    /// Queue a completed download for its save dialog, charging it against
    /// the frontend byte budget and the queue cap (SEC-015). Past either
    /// cap the download is refused: its payload is dropped and the remote
    /// must resend, so queued memory stays bounded no matter what the
    /// remote streams.
    pub fn queue_pending_save(&mut self, save: PendingSave) -> Result<(), String> {
        if self.pending_saves.len() >= MAX_PENDING_SAVES {
            return Err(format!("save queue full ({} pending)", MAX_PENDING_SAVES));
        }
        if self.pending_save_bytes + save.data.len() > MAX_PENDING_SAVE_BYTES {
            return Err(format!(
                "queued download bytes would exceed {}",
                super::format_bytes(MAX_PENDING_SAVE_BYTES)
            ));
        }
        self.pending_save_bytes += save.data.len();
        self.pending_saves.push_back(save);
        Ok(())
    }

    /// Pop the next pending save, releasing its budget charge.
    pub fn pop_pending_save(&mut self) -> Option<PendingSave> {
        let save = self.pending_saves.pop_front()?;
        self.pending_save_bytes = self.pending_save_bytes.saturating_sub(save.data.len());
        Some(save)
    }

    /// Queue an upload request for the file picker, capped at
    /// [`MAX_PENDING_UPLOADS`] (SEC-015).
    pub fn queue_pending_upload(&mut self, upload: PendingUpload) -> Result<(), String> {
        if self.pending_uploads.len() >= MAX_PENDING_UPLOADS {
            return Err(format!(
                "upload request queue full ({} pending)",
                MAX_PENDING_UPLOADS
            ));
        }
        self.pending_uploads.push_back(upload);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_origin_invalidates_only_its_in_flight_approval() {
        use super::super::TransferDialogLease;
        use crate::tab::{Tab, TabManager};
        use std::sync::Arc;

        let mut tabs = TabManager::new();
        tabs.push_tab_for_test(Tab::new_stub(1, 1));
        tabs.push_tab_for_test(Tab::new_stub(2, 2));
        let mut queue = FileTransferState::default();
        for id in [1, 2] {
            queue
                .queue_pending_upload(PendingUpload {
                    origin: capture(tabs.get_tab(id).unwrap()),
                })
                .unwrap();
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        static GATE: AtomicBool = AtomicBool::new(false);
        let lease = Arc::new(TransferDialogLease::acquire(&GATE).unwrap());
        queue.approval = Some(TransferApproval::new(TransferDirection::Upload, rx, lease));

        tabs.close_tab(1);
        queue.discard_closed_requests(&tabs);
        assert_eq!(queue.pending_uploads.len(), 1);
        assert!(queue.approval.is_some());
        tx.send(true).unwrap();
        assert!(queue.take_resolved_approval().is_none());
        assert!(queue.approval.is_none());
        assert_eq!(queue.pending_uploads.len(), 1);
    }

    #[test]
    fn transfer_approval_accepts_only_yes() {
        use rfd::MessageDialogResult::{Cancel, Custom, No, Ok, Yes};
        assert!(super::super::transfer_approved(Yes));
        for result in [Cancel, No, Ok, Custom("Allow".into())] {
            assert!(!super::super::transfer_approved(result));
        }
    }

    #[test]
    fn upload_target_survives_tab_switch_but_not_origin_close() {
        use crate::tab::{Tab, TabManager};
        use std::sync::Arc;

        let mut tabs = TabManager::new();
        tabs.push_tab_for_test(Tab::new_stub(1, 1));
        tabs.push_tab_for_test(Tab::new_stub(2, 2));
        let requesting_terminal = Arc::clone(&tabs.active_tab().unwrap().terminal);
        let origin = capture(tabs.active_tab().unwrap());

        tabs.switch_to(2);
        assert_eq!(tabs.active_tab_id(), Some(2));
        assert!(Arc::ptr_eq(
            &origin.resolve(&tabs).unwrap(),
            &requesting_terminal
        ));
        tabs.close_tab(1);
        assert!(origin.resolve(&tabs).is_none());
        assert!(!origin.is_open());
    }

    #[cfg(unix)]
    #[test]
    fn restarted_pty_rejects_previous_origin_for_writer_and_abort() {
        let mut tabs = TabManager::new();
        tabs.push_tab_for_test(Tab::new_stub(1, 1));
        let tab = tabs.active_tab().unwrap();
        let terminal = Arc::clone(&tab.terminal);
        {
            let mut term = terminal.blocking_write();
            term.spawn_custom_shell("/bin/sh").unwrap();
        }
        let origin = capture(tab);
        {
            let mut term = terminal.blocking_write();
            term.kill().unwrap();
            term.spawn_custom_shell("/bin/sh").unwrap();
        }
        let term = terminal.blocking_read();
        let writes = term.pty_write_count();
        assert!(origin.write_batch(&term, b"report data\n").is_err());
        assert!(origin.enqueue_abort(&term).is_err());
        assert_eq!(term.pty_write_count(), writes);
        drop(term);
        assert!(origin.resolve(&tabs).is_none());
        assert!(capture(tab).resolve(&tabs).is_some());
    }

    #[test]
    fn undo_close_does_not_restore_transfer_authorization() {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap(),
        );
        let mut config = crate::config::Config::default();
        config.session_restore.session_undo_preserve_shell = true;
        config.session_restore.session_undo_timeout_secs = 60;
        config.shell.confirm_close_running_jobs = false;
        let mut window = super::super::WindowState::new(config, runtime);
        window.tab_manager.push_tab_for_test(Tab::new_stub(1, 1));
        window.tab_manager.push_tab_for_test(Tab::new_stub(2, 2));
        let origin = capture(window.tab_manager.active_tab().unwrap());
        let terminal = Arc::clone(&window.tab_manager.active_tab().unwrap().terminal);

        assert!(!window.close_current_tab());
        assert!(!origin.is_open());
        assert!(origin.resolve(&window.tab_manager).is_none());
        window.reopen_closed_tab();
        assert!(Arc::ptr_eq(
            &terminal,
            &window.tab_manager.active_tab().unwrap().terminal
        ));
        assert!(!origin.is_open());
        assert!(origin.resolve(&window.tab_manager).is_none());
        assert!(
            capture(window.tab_manager.active_tab().unwrap())
                .resolve(&window.tab_manager)
                .is_some()
        );
    }

    fn capture(tab: &Tab) -> TransferOrigin {
        TransferOrigin::capture(tab, &tab.terminal.blocking_read())
    }

    fn origin() -> TransferOrigin {
        capture(&Tab::new_stub(1, 1))
    }

    #[test]
    fn approval_wait_keeps_both_caps_and_dismissal_consumes_only_its_request() {
        let mut state = FileTransferState::default();
        state
            .queue_pending_save(PendingSave {
                origin: origin(),
                filename: "first.txt".into(),
                data: vec![0; MAX_PENDING_SAVE_BYTES],
            })
            .unwrap();
        let (tx, decision) = std::sync::mpsc::sync_channel(1);
        static GATE: AtomicBool = AtomicBool::new(false);
        let lease = Arc::new(super::super::TransferDialogLease::acquire(&GATE).unwrap());
        state.approval = Some(TransferApproval::new(
            TransferDirection::Download,
            decision,
            lease,
        ));
        assert!(state.take_resolved_approval().is_none());
        assert_eq!(state.pending_save_bytes, MAX_PENDING_SAVE_BYTES);
        assert!(
            state
                .queue_pending_save(PendingSave {
                    origin: origin(),
                    filename: "next.txt".into(),
                    data: vec![0],
                })
                .is_err()
        );
        for _ in 0..MAX_PENDING_UPLOADS {
            state
                .queue_pending_upload(PendingUpload { origin: origin() })
                .unwrap();
        }
        assert!(
            state
                .queue_pending_upload(PendingUpload { origin: origin() })
                .is_err()
        );
        drop(tx);
        let (request, allowed, _approval) = state.take_resolved_approval().unwrap();
        assert!(!allowed);
        assert!(matches!(request, PendingTransfer::Download(save) if save.filename == "first.txt"));
        assert_eq!(state.pending_save_bytes, 0);
        assert_eq!(state.pending_uploads.len(), MAX_PENDING_UPLOADS);
        assert!(state.take_resolved_approval().is_none());
    }

    #[test]
    fn pending_saves_charge_and_release_the_byte_budget() {
        let mut state = FileTransferState::default();
        let payload = vec![0u8; 1024];
        state
            .queue_pending_save(PendingSave {
                origin: origin(),
                filename: "a.bin".into(),
                data: payload,
            })
            .expect("first save queues");
        assert_eq!(state.pending_save_bytes, 1024);
        let popped = state.pop_pending_save().expect("pop releases the charge");
        assert_eq!(popped.data.len(), 1024);
        assert_eq!(state.pending_save_bytes, 0);
    }

    #[test]
    fn pending_saves_refuse_past_the_count_cap() {
        let mut state = FileTransferState::default();
        for i in 0..8 {
            state
                .queue_pending_save(PendingSave {
                    origin: origin(),
                    filename: format!("f{i}"),
                    data: vec![0u8; 8],
                })
                .expect("within cap");
        }
        assert!(
            state
                .queue_pending_save(PendingSave {
                    origin: origin(),
                    filename: "overflow".into(),
                    data: vec![0u8; 8],
                })
                .is_err(),
            "9th pending save must refuse"
        );
        // Popping frees a slot.
        let _ = state.pop_pending_save();
        state
            .queue_pending_save(PendingSave {
                origin: origin(),
                filename: "fits-again".into(),
                data: vec![0u8; 8],
            })
            .expect("slot freed by pop accepts a new save");
    }

    #[test]
    fn pending_saves_refuse_past_the_byte_budget() {
        let mut state = FileTransferState::default();
        let big = vec![0u8; 64 * 1024 * 1024];
        state
            .queue_pending_save(PendingSave {
                origin: origin(),
                filename: "half".into(),
                data: big,
            })
            .expect("64 MiB fits in the 128 MiB budget");
        let second = vec![0u8; 64 * 1024 * 1024 + 1024];
        assert!(
            state
                .queue_pending_save(PendingSave {
                    origin: origin(),
                    filename: "over".into(),
                    data: second,
                })
                .is_err(),
            "a payload crossing the budget must refuse"
        );
    }

    #[test]
    fn pending_uploads_cap_at_the_queue_limit() {
        let mut state = FileTransferState::default();
        for _ in 0..8 {
            state
                .queue_pending_upload(PendingUpload { origin: origin() })
                .expect("within cap");
        }
        assert!(
            state
                .queue_pending_upload(PendingUpload { origin: origin() })
                .is_err(),
            "9th must refuse"
        );
    }
}
