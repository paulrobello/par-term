//! Data types for file transfer state tracking.
//!
//! Extracted from `file_transfers.rs` (R-42) to isolate type definitions from
//! the logic and overlay rendering layers.

use std::sync::Arc;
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

/// A completed download awaiting the save dialog
#[derive(Debug)]
pub(crate) struct PendingSave {
    /// Suggested filename
    pub filename: String,
    /// The downloaded data
    pub data: Vec<u8>,
}

/// An upload request awaiting the file picker
#[derive(Debug)]
pub(crate) struct PendingUpload {}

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
        /// The requesting tab's terminal, captured at pick time so the writer
        /// targets the pane that asked for the upload even if the user
        /// switches tabs while preparation runs.
        terminal: std::sync::Arc<tokio::sync::RwLock<par_term_terminal::TerminalManager>>,
    },
    Failed {
        filename: String,
        message: String,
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
    /// Clone handle for preparation threads; kept alongside `prepared_rx`.
    pub prepared_tx: Option<std::sync::mpsc::Sender<PreparedUpload>>,
    /// Background uploads being written to the PTY
    pub active_uploads: Vec<ActiveUpload>,
    /// Recently completed transfers (shown briefly in overlay)
    pub recent_transfers: Vec<RecentTransfer>,
    /// Whether a modal dialog (save/open) is currently showing
    pub dialog_open: bool,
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
    pub fn queue_pending_upload(&mut self) -> Result<(), String> {
        if self.pending_uploads.len() >= MAX_PENDING_UPLOADS {
            return Err(format!(
                "upload request queue full ({} pending)",
                MAX_PENDING_UPLOADS
            ));
        }
        self.pending_uploads.push_back(PendingUpload {});
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_saves_charge_and_release_the_byte_budget() {
        let mut state = FileTransferState::default();
        let payload = vec![0u8; 1024];
        state
            .queue_pending_save(PendingSave {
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
                    filename: format!("f{i}"),
                    data: vec![0u8; 8],
                })
                .expect("within cap");
        }
        assert!(
            state
                .queue_pending_save(PendingSave {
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
                filename: "half".into(),
                data: big,
            })
            .expect("64 MiB fits in the 128 MiB budget");
        let second = vec![0u8; 64 * 1024 * 1024 + 1024];
        assert!(
            state
                .queue_pending_save(PendingSave {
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
            state.queue_pending_upload().expect("within cap");
        }
        assert!(state.queue_pending_upload().is_err(), "9th must refuse");
    }
}
