//! File upload dialog and background upload thread management.
//!
//! Extracted from `file_transfers/mod` to keep that file under 500 lines.
//!
//! Contains:
//! - `process_upload_dialog` — show native file picker and spawn background upload thread
//! - `cancel_upload_direct`  — write abort sequence directly to the PTY
//! - `create_tgz_archive`    — build an iTerm2-compatible tar.gz payload

use crate::LogErr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use parking_lot::Mutex;

use super::format_bytes;
use super::types::{ActiveUpload, PendingUpload, PreparedUpload, PreparingUpload};
use crate::app::window_state::WindowState;

/// Coalesce the upload writer loop: one terminal-lock acquisition per batch
/// instead of per chunk. The tty round trip dominates each acquisition, so
/// batching amortizes it and cuts the lock-event rate the frame path sees.
const UPLOAD_WRITE_BATCH_BYTES: usize = 1024 * 1024;

impl WindowState {
    /// Show a native file picker for an upload request, then hand the file to a
    /// background thread that reads, archives (iTerm2 tgz format), and
    /// base64-encodes it before handing back to the main thread to start the
    /// PTY writer. This avoids:
    /// - UI freezing from the read/gzip/encode of large files (previously all
    ///   of it ran on the main thread before the writer thread spawned)
    /// - The response_buffer deadlock (reader thread blocked waiting for PTY input)
    /// - UI freezing from large synchronous PTY writes
    pub(super) fn process_upload_dialog(&mut self, _pending: PendingUpload) {
        self.file_transfer_state.dialog_open = true;

        let result = rfd::FileDialog::new().pick_file();

        self.file_transfer_state.dialog_open = false;

        let Some(path) = result else {
            crate::debug_info!("FILE_TRANSFER", "Upload file picker cancelled");
            self.cancel_upload_direct();
            return;
        };

        let filename = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "unknown".to_string());

        // Captured before preparation starts so the writer targets the pane
        // that requested the upload even if the user switches tabs mid-prep.
        let Some(terminal_arc) = self.with_active_tab(|tab| Arc::clone(&tab.terminal)) else {
            self.cancel_upload_direct();
            return;
        };

        let Some(tx) = self.file_transfer_state.prepared_tx.clone().or_else(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            self.file_transfer_state.prepared_rx = Some(rx);
            Some(tx)
        }) else {
            self.cancel_upload_direct();
            return;
        };

        self.file_transfer_state
            .preparing_uploads
            .push(PreparingUpload {
                filename: filename.clone(),
            });

        let prep_name = filename.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("upload-prep-{}", filename))
            .spawn(move || {
                let fail = |message: String| {
                    let _ = tx.send(PreparedUpload::Failed {
                        filename: prep_name.clone(),
                        message,
                    });
                };
                match std::fs::read(&path) {
                    Ok(data) => {
                        let file_size = data.len();
                        crate::debug_info!(
                            "FILE_TRANSFER",
                            "Uploading file: {} ({})",
                            prep_name,
                            format_bytes(file_size)
                        );
                        match create_tgz_archive(&path, &data) {
                            Ok(tgz_data) => {
                                use base64::Engine;
                                let encoded =
                                    base64::engine::general_purpose::STANDARD.encode(&tgz_data);
                                let response = format!("{}\n", encoded).into_bytes();
                                let _ = tx.send(PreparedUpload::Ready {
                                    filename: prep_name,
                                    file_size,
                                    total_wire_bytes: response.len(),
                                    response,
                                    terminal: terminal_arc,
                                });
                            }
                            Err(e) => fail(format!("Failed to create archive: {}", e)),
                        }
                    }
                    Err(e) => fail(format!("Failed to read file: {}", e)),
                }
            });

        if spawned.is_err() {
            self.file_transfer_state.preparing_uploads.pop();
            self.deliver_notification(
                "Upload Failed",
                "Could not start the upload preparation thread",
            );
            self.cancel_upload_direct();
            return;
        }

        self.request_redraw();
    }

    /// Convert finished preparations into active uploads (or report their
    /// failure). Runs on the main thread at the transfer-poll cadence.
    pub(super) fn drain_prepared_uploads(&mut self) {
        let Some(rx) = self.file_transfer_state.prepared_rx.take() else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(PreparedUpload::Ready {
                    filename,
                    file_size,
                    total_wire_bytes,
                    response,
                    terminal,
                }) => {
                    self.file_transfer_state
                        .preparing_uploads
                        .retain(|p| p.filename != filename);
                    let bytes_written = Arc::new(AtomicUsize::new(0));
                    let completed = Arc::new(AtomicBool::new(false));
                    let error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

                    self.file_transfer_state.active_uploads.push(ActiveUpload {
                        filename: filename.clone(),
                        file_size,
                        total_wire_bytes,
                        bytes_written: Arc::clone(&bytes_written),
                        completed: Arc::clone(&completed),
                        error: Arc::clone(&error),
                    });

                    // Background thread to write the prepared payload to the PTY.
                    std::thread::Builder::new()
                        .name(format!("upload-{}", filename))
                        .spawn(move || {
                            let terminal_arc = terminal;
                            let mut offset = 0;
                            while offset < response.len() {
                                let end = (offset + UPLOAD_WRITE_BATCH_BYTES).min(response.len());
                                // Acceptable risk: blocking_read() from std thread (not Tokio).
                                // See docs/CONCURRENCY.md for mutex strategy.
                                let term = terminal_arc.blocking_read();
                                let write_result = term.write(&response[offset..end]);
                                drop(term);
                                match write_result {
                                    Ok(()) => {
                                        offset = end;
                                        bytes_written.store(offset, Ordering::Relaxed);
                                    }
                                    Err(e) => {
                                        *error.lock() = Some(format!("PTY write failed: {}", e));
                                        completed.store(true, Ordering::Relaxed);
                                        return;
                                    }
                                }
                            }
                            completed.store(true, Ordering::Relaxed);
                        })
                        .ok();
                }
                Ok(PreparedUpload::Failed { filename, message }) => {
                    self.file_transfer_state
                        .preparing_uploads
                        .retain(|p| p.filename != filename);
                    self.deliver_notification("Upload Failed", &message);
                    self.cancel_upload_direct();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.file_transfer_state.prepared_rx = Some(rx);
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }
    }

    /// Cancel an upload by writing abort directly to the PTY.
    pub(super) fn cancel_upload_direct(&self) {
        self.with_active_tab(|tab| {
            // Acceptable risk: blocking_lock() from sync winit event loop.
            // See docs/CONCURRENCY.md for mutex strategy.
            let term = tab.terminal.blocking_read();
            term.write(b"abort\n").warn_on_err("PTY abort write");
        });
    }
}

/// Create a tar.gz archive containing a single file.
///
/// Returns the compressed archive bytes suitable for base64-encoding
/// and sending as an iTerm2 upload response.
pub(super) fn create_tgz_archive(path: &Path, data: &[u8]) -> std::io::Result<Vec<u8>> {
    let filename = path.file_name().unwrap_or_default().to_string_lossy();

    let compressed = Vec::new();
    let encoder = flate2::write::GzEncoder::new(compressed, flate2::Compression::default());
    let mut archive = tar::Builder::new(encoder);

    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    header.set_mtime(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    );
    header.set_cksum();

    archive.append_data(&mut header, &*filename, data)?;

    let encoder = archive.into_inner()?;
    encoder.finish()
}
