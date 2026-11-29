//! File upload dialog and background upload thread management.
//!
//! Extracted from `file_transfers/mod` to keep that file under 500 lines.
//!
//! Contains:
//! - `process_upload_dialog` — show native file picker and spawn background upload thread
//! - `cancel_upload` — queue an abort on the requesting PTY
//! - `create_tgz_archive`    — build an iTerm2-compatible tar.gz payload

use crate::LogErr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use parking_lot::Mutex;

use super::types::{ActiveUpload, PendingUpload, PreparedUpload, PreparingUpload, TransferOrigin};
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
    pub(super) fn process_upload_dialog(&mut self, pending: PendingUpload) {
        let origin = pending.origin;
        self.file_transfer_state.dialog_open = true;

        let result = rfd::FileDialog::new().pick_file();

        self.file_transfer_state.dialog_open = false;

        let Some(path) = result else {
            crate::debug_info!("FILE_TRANSFER", "Upload file picker cancelled");
            self.cancel_upload(&origin);
            return;
        };

        let filename = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "unknown".to_string());

        if origin.resolve(&self.tab_manager).is_none() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.file_transfer_state.prepared_rx = Some(rx);

        self.file_transfer_state
            .preparing_uploads
            .push(PreparingUpload {
                filename: filename.clone(),
            });

        let prep_name = filename.clone();
        let worker_origin = origin.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("upload-prep-{}", filename))
            .spawn(move || {
                if !worker_origin.is_open() {
                    let _ = tx.send(PreparedUpload::Failed {
                        filename: prep_name,
                        message: "Requesting terminal closed".into(),
                        origin: worker_origin,
                    });
                    return;
                }
                let prepared = match prepare_upload(&path) {
                    Ok((file_size, response)) => PreparedUpload::Ready {
                        filename: prep_name,
                        file_size,
                        total_wire_bytes: response.len(),
                        response,
                        origin: worker_origin,
                    },
                    Err(message) => PreparedUpload::Failed {
                        filename: prep_name,
                        message,
                        origin: worker_origin,
                    },
                };
                let _ = tx.send(prepared);
            });

        if spawned.is_err() {
            self.file_transfer_state.preparing_uploads.pop();
            self.file_transfer_state.prepared_rx = None;
            self.deliver_notification(
                "Upload Failed",
                "Could not start the upload preparation thread",
            );
            self.cancel_upload(&origin);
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
                    origin,
                }) => {
                    self.file_transfer_state
                        .preparing_uploads
                        .retain(|p| p.filename != filename);
                    let Some(terminal) = origin.resolve(&self.tab_manager) else {
                        continue;
                    };
                    let terminal = Arc::downgrade(&terminal);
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
                    let spawned = std::thread::Builder::new()
                        .name(format!("upload-{}", filename))
                        .spawn(move || {
                            let mut offset = 0;
                            while offset < response.len() {
                                let end = (offset + UPLOAD_WRITE_BATCH_BYTES).min(response.len());
                                let Some(terminal) = terminal.upgrade() else {
                                    break;
                                };
                                let term = terminal.blocking_read();
                                match origin.write_batch(&term, &response[offset..end]) {
                                    Ok(()) => {
                                        offset = end;
                                        bytes_written.store(offset, Ordering::Relaxed);
                                    }
                                    Err(e) => {
                                        *error.lock() = Some(e);
                                        break;
                                    }
                                }
                            }
                            if offset < response.len() && error.lock().is_none() {
                                *error.lock() = Some("Requesting terminal closed".into());
                            }
                            completed.store(true, Ordering::Relaxed);
                        });
                    if spawned.is_err() {
                        self.file_transfer_state.active_uploads.pop();
                        self.deliver_notification(
                            "Upload Failed",
                            "Could not start the upload writer",
                        );
                    }
                }
                Ok(PreparedUpload::Failed {
                    filename,
                    message,
                    origin,
                }) => {
                    self.file_transfer_state
                        .preparing_uploads
                        .retain(|p| p.filename != filename);
                    if origin.resolve(&self.tab_manager).is_some() {
                        self.deliver_notification("Upload Failed", &message);
                        self.cancel_upload(&origin);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.file_transfer_state.prepared_rx = Some(rx);
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.file_transfer_state.preparing_uploads.clear();
                    return;
                }
            }
        }
    }

    /// An abort is best effort. Refusing consent must not wait on PTY I/O.
    pub(super) fn cancel_upload(&self, origin: &TransferOrigin) {
        if let Some(terminal) = origin.resolve(&self.tab_manager)
            && let Ok(term) = terminal.try_read()
        {
            origin.enqueue_abort(&term).warn_on_err("PTY abort enqueue");
        }
    }
}

fn prepare_upload(path: &Path) -> Result<(usize, Vec<u8>), String> {
    use base64::Engine;

    let data = std::fs::read(path).map_err(|e| format!("Failed to read file: {e}"))?;
    let tgz =
        create_tgz_archive(path, &data).map_err(|e| format!("Failed to create archive: {e}"))?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&tgz);
    let mut response = encoded.into_bytes();
    response.push(b'\n');
    Ok((data.len(), response))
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
