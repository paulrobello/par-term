//! File transfer handling for downloads and uploads.
//!
//! This module manages file transfer state, processes completed downloads via
//! native save dialogs, handles upload requests via native file pickers, and
//! renders an egui progress overlay for active transfers.
//!
//! Organized into four sub-layers:
//! - `types`   — data structures (`FileTransferState`, `TransferInfo`, etc.)
//! - `overlay` — egui overlay rendering (`render_file_transfer_overlay`)
//! - `upload`  — upload dialog, background upload thread, tar.gz helper
//! - `mod`     — `WindowState` impl methods (poll, save dialog, download)

mod overlay;
mod types;
mod upload;

pub(crate) use overlay::render_file_transfer_overlay;
pub(crate) use types::{FileTransferState, PendingSave, RecentTransfer, TransferInfo};
// The upload type is re-exported for the poll-task gate's unit tests
// (QA-006); production readers touch `ActiveUpload` through
// `file_transfer_state.active_uploads`.
#[cfg(test)]
pub(crate) use types::ActiveUpload;

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use par_term_emu_core_rust::terminal::file_transfer::{
    FileTransferSummary, TransferDirection, TransferStatus,
};

use super::window_state::WindowState;
use crate::config::DownloadSaveLocation;

/// How long to show the overlay before opening the save dialog (ms).
/// Gives the egui overlay time to render before the blocking dialog steals focus.
const SAVE_DIALOG_DELAY_MS: u64 = 750;

/// How long to show completed transfers in the overlay (seconds).
const RECENT_TRANSFER_DISPLAY_SECS: u64 = 3;

/// Minimum interval between polls of the core's transfer lists (SEC-010).
/// The poll itself is payload-free since the core gained
/// `transfer_summaries()`, but it still allocates name/status strings per
/// active transfer and holds the terminal lock while it runs, so the cadence
/// stays bounded rather than running at event-loop iteration rate. 100 ms
/// keeps the overlay progress visibly smooth; the dialog-processing tail
/// below inherits the same cadence, which adds at most one interval of latency.
const TRANSFER_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

/// Format a byte count as a human-readable string
pub(super) fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Reduce a remote-supplied download filename to a bare basename (SEC-010).
///
/// The OSC 1337 `File=name=` value is chosen by whatever is on the other end of
/// the PTY, and `rfd` *joins* it onto the dialog's directory: `../../.ssh/x`
/// escapes that directory and an absolute name replaces it outright, letting
/// the remote aim the save panel wherever it likes. `upload.rs` already reduces
/// picked files this way; downloads must do the same.
///
/// Returns `None` when the name has no file component at all (empty, `.`, `..`,
/// or a bare separator) — the caller rejects rather than inventing a name.
fn sanitize_download_filename(name: &str) -> Option<String> {
    let base = std::path::Path::new(name)
        .file_name()?
        .to_string_lossy()
        .to_string();
    if base.is_empty() || base == "." || base == ".." {
        return None;
    }
    Some(base)
}

/// Extract UI transfer info from a payload-free core summary (SEC-010).
fn transfer_to_info(s: &FileTransferSummary) -> TransferInfo {
    // Mirrors the pre-summary semantics: byte counts come from the status
    // counters while in flight; a finished download reports its payload
    // length as the total. The summary's bytes_transferred is an O(1) length
    // read, not a payload copy.
    let (bytes_transferred, total_bytes) = match &s.status {
        TransferStatus::InProgress {
            bytes_transferred,
            total_bytes,
        } => (*bytes_transferred, *total_bytes),
        TransferStatus::Completed => (s.bytes_transferred, Some(s.bytes_transferred)),
        _ => (0, None),
    };

    TransferInfo {
        filename: if s.filename.is_empty() {
            format!("transfer-{}", s.id)
        } else {
            s.filename.clone()
        },
        direction: s.direction,
        bytes_transferred,
        total_bytes,
    }
}

impl WindowState {
    /// Poll terminal for file transfer events each frame.
    ///
    /// Called from `about_to_wait()` to:
    /// - Update active transfer list for the progress overlay
    /// - Collect completed downloads for save dialogs
    /// - Collect upload requests for file pickers
    /// - Notify on failures
    /// - Track background upload progress
    /// - Process pending save/upload dialogs
    pub(crate) fn check_file_transfers(&mut self) {
        // SEC-010: the poll is payload-free via the core's
        // transfer_summaries(); the interval bounds the terminal-lock hold
        // and the per-poll allocation churn instead of payload copies.
        if let Some(last) = self.file_transfer_state.last_core_poll
            && last.elapsed() < TRANSFER_POLL_INTERVAL
        {
            return;
        }
        self.file_transfer_state.last_core_poll = Some(std::time::Instant::now());

        let tab = if let Some(t) = self.tab_manager.active_tab() {
            t
        } else {
            return;
        };

        // Always clear active_transfers before rebuilding — this must happen outside
        // the try_lock block so it's reset even when the terminal is locked by the
        // upload thread. poll_active_uploads will re-add upload entries below.
        self.file_transfer_state.active_transfers.clear();

        // try_lock: intentional — file transfer polling in about_to_wait (sync event loop).
        // On miss: active_transfers stays cleared (cleared above) and no transfer progress
        // is shown for this frame. The overlay will be repopulated on the next poll.
        if let Ok(term) = tab.terminal.try_read() {
            // 1. Update active transfers for overlay (terminal-side transfers like downloads)
            let summaries = term.transfer_summaries();
            self.file_transfer_state
                .active_transfers
                .extend(summaries.active.iter().map(transfer_to_info));

            // 2+3. One pass over the completed ring serves both the
            // completed-download scan and the failed-transfer scan (SEC-010:
            // payload-free summaries, no per-poll payload copy).
            let completed_ids: Vec<u64> = summaries
                .completed
                .iter()
                .filter(|ft| {
                    ft.direction == TransferDirection::Download
                        && ft.status == TransferStatus::Completed
                })
                .map(|ft| ft.id)
                .collect();
            let failed: Vec<(u64, String)> = summaries
                .completed
                .iter()
                .filter_map(|ft| {
                    if let TransferStatus::Failed(reason) = &ft.status {
                        Some((ft.id, reason.clone()))
                    } else {
                        None
                    }
                })
                .collect();

            // Drop the lock before taking completed transfers (needs &self not &mut)
            drop(term);

            // Take each completed download and queue for save dialog
            let terminal_arc = std::sync::Arc::clone(&tab.terminal);
            for id in completed_ids {
                // try_lock: intentional — taking a completed download from the terminal in
                // a spawned async task using sync try_lock. On miss: the completed transfer
                // is not taken this iteration; it will be picked up on the next poll.
                if let Ok(term) = terminal_arc.try_read()
                    && let Some(ft) = term.take_completed_transfer(id)
                {
                    let raw_filename = if ft.filename.is_empty() {
                        format!("download-{}", ft.id)
                    } else {
                        ft.filename.clone()
                    };
                    // SEC-010: reduce to a basename before the name reaches the
                    // save dialog, the notification, or the transfer list.
                    let filename = match sanitize_download_filename(&raw_filename) {
                        Some(name) => name,
                        None => {
                            crate::debug_info!(
                                "FILE_TRANSFER",
                                "[SEC-010] rejecting download with unusable filename {:?}",
                                raw_filename
                            );
                            self.deliver_notification(
                                "Download Rejected",
                                &format!("Remote sent an invalid filename: {}", raw_filename),
                            );
                            continue;
                        }
                    };
                    if filename != raw_filename {
                        crate::debug_info!(
                            "FILE_TRANSFER",
                            "[SEC-010] reduced remote filename {:?} to {:?}",
                            raw_filename,
                            filename
                        );
                    }
                    crate::debug_info!(
                        "FILE_TRANSFER",
                        "Download completed: {} ({} bytes)",
                        filename,
                        ft.data.len()
                    );
                    let size = ft.data.len();
                    // SEC-015: charge the payload against the frontend
                    // budget. Past the caps the payload is dropped and the
                    // remote must resend, so queued memory stays bounded
                    // no matter what the remote streams.
                    if let Err(reason) = self.file_transfer_state.queue_pending_save(PendingSave {
                        filename: filename.clone(),
                        data: ft.data,
                    }) {
                        crate::debug_info!(
                            "FILE_TRANSFER",
                            "download dropped before its save dialog: {} ({})",
                            filename,
                            reason
                        );
                        self.deliver_notification(
                            "Download Dropped",
                            &format!(
                                "Dropped '{}' ({}): {}",
                                filename,
                                format_bytes(size),
                                reason
                            ),
                        );
                        continue;
                    }
                    self.file_transfer_state
                        .recent_transfers
                        .push(RecentTransfer {
                            filename: filename.clone(),
                            size,
                            direction: TransferDirection::Download,
                            completed_at: std::time::Instant::now(),
                        });
                    self.file_transfer_state.last_completion_time = Some(std::time::Instant::now());
                    self.deliver_notification(
                        "Download Received",
                        &format!("Received {} ({})", filename, format_bytes(size)),
                    );
                }
            }

            // 3. Notify for failed transfers (scan shared with step 2 above).
            for (id, reason) in &failed {
                // QA-026: the notification belongs inside the same gate that
                // consumes the transfer. A `try_read()` miss — or an entry a
                // concurrent path already took — leaves the failure in the
                // core's completed list, so notifying unconditionally re-fires
                // for the same failure on the next poll, and the next. There is
                // no dedupe in `deliver_notification`, and this runs once per
                // event-loop iteration, so the symptom is a desktop-notification
                // storm at frame rate (plus an overlay timer that never expires,
                // because `last_completion_time` is refreshed each repeat) —
                // not a single duplicate.
                let consumed = terminal_arc
                    .try_read()
                    .is_ok_and(|term| term.take_completed_transfer(*id).is_some());
                if !consumed {
                    continue;
                }
                self.deliver_notification(
                    "File Transfer Failed",
                    &format!("Transfer failed: {}", reason),
                );
                self.file_transfer_state.last_completion_time = Some(std::time::Instant::now());
            }

            // 4. Poll for upload requests
            // try_lock: intentional — upload request polling in spawned async task.
            // On miss: upload requests are deferred to the next poll. No user data is lost.
            if let Ok(term) = terminal_arc.try_read() {
                let upload_requests = term.poll_upload_requests();
                for _format in upload_requests {
                    // SEC-015: cap the picker queue so a remote cannot stack
                    // file pickers the user never asked for.
                    if let Err(reason) = self.file_transfer_state.queue_pending_upload() {
                        crate::debug_info!("FILE_TRANSFER", "upload request dropped: {}", reason);
                        self.deliver_notification(
                            "Upload Request Dropped",
                            &format!("Remote upload request refused: {}", reason),
                        );
                        continue;
                    }
                    self.deliver_notification(
                        "Upload Requested",
                        "Remote application is requesting a file upload",
                    );
                }
            }
        }

        // 5. Expire old recent transfers
        self.file_transfer_state.recent_transfers.retain(|t| {
            t.completed_at.elapsed() < std::time::Duration::from_secs(RECENT_TRANSFER_DISPLAY_SECS)
        });
        if !self.file_transfer_state.recent_transfers.is_empty() {
            self.request_redraw();
        }

        // 6. Track background upload progress
        self.drain_prepared_uploads();
        self.poll_active_uploads();

        // 7. Process pending save/upload dialogs (outside the terminal lock)
        // Delay save dialogs briefly so the transfer overlay has time to render
        // before the blocking native dialog steals focus.
        if !self.file_transfer_state.dialog_open {
            let save_ready = self.file_transfer_state.pending_saves.front().is_some()
                && self
                    .file_transfer_state
                    .last_completion_time
                    .is_some_and(|t| {
                        t.elapsed() >= std::time::Duration::from_millis(SAVE_DIALOG_DELAY_MS)
                    });

            if save_ready {
                if let Some(pending) = self.file_transfer_state.pop_pending_save() {
                    self.process_save_dialog(pending);
                    // Refresh recent transfer timers so overlay stays visible
                    // after the blocking dialog returns
                    let now = std::time::Instant::now();
                    for t in &mut self.file_transfer_state.recent_transfers {
                        t.completed_at = now;
                    }
                    self.file_transfer_state.last_completion_time = Some(now);
                }
            } else if self.file_transfer_state.pending_saves.front().is_some() {
                // Keep redrawing while waiting for the delay
                self.request_redraw();
            } else if let Some(pending) = self.file_transfer_state.pending_uploads.pop_front() {
                self.process_upload_dialog(pending);
            }
        }
    }

    /// Check background upload threads for progress and completion.
    fn poll_active_uploads(&mut self) {
        // Collect completed uploads and their results
        let mut completed_info: Vec<(String, usize, Option<String>)> = Vec::new();
        self.file_transfer_state.active_uploads.retain(|upload| {
            if upload.completed.load(Ordering::Relaxed) {
                let error = upload.error.lock().take();
                completed_info.push((upload.filename.clone(), upload.file_size, error));
                false
            } else {
                true
            }
        });

        // Notify for completed uploads and add to recent transfers
        for (filename, file_size, error) in completed_info {
            if let Some(e) = error {
                self.deliver_notification("Upload Failed", &e);
            } else {
                self.file_transfer_state
                    .recent_transfers
                    .push(RecentTransfer {
                        filename: filename.clone(),
                        size: file_size,
                        direction: TransferDirection::Upload,
                        completed_at: std::time::Instant::now(),
                    });
                self.deliver_notification(
                    "Upload Complete",
                    &format!("Uploaded {} ({})", filename, format_bytes(file_size)),
                );
            }
            self.file_transfer_state.last_completion_time = Some(std::time::Instant::now());
        }

        // Add active upload progress to the transfer overlay
        // Uploads still preparing (read/archive/encode off the main thread)
        // show as indeterminate rows until the writer starts.
        for prep in &self.file_transfer_state.preparing_uploads {
            self.file_transfer_state
                .active_transfers
                .push(TransferInfo {
                    filename: prep.filename.clone(),
                    direction: TransferDirection::Upload,
                    bytes_transferred: 0,
                    total_bytes: None,
                });
        }
        for upload in &self.file_transfer_state.active_uploads {
            let wire_written = upload.bytes_written.load(Ordering::Relaxed);
            // Map wire bytes back to file-size proportion for display
            let bytes_transferred = if upload.total_wire_bytes > 0 {
                ((wire_written as f64 / upload.total_wire_bytes as f64) * upload.file_size as f64)
                    as usize
            } else {
                0
            };

            self.file_transfer_state
                .active_transfers
                .push(TransferInfo {
                    filename: upload.filename.clone(),
                    direction: TransferDirection::Upload,
                    bytes_transferred,
                    total_bytes: Some(upload.file_size),
                });
        }

        // Redraws during active uploads are managed by about_to_wait's
        // file transfer progress section (section 8) for proper scheduling.
    }

    /// Show a native save dialog for a completed download and write the file.
    fn process_save_dialog(&mut self, pending: PendingSave) {
        // SEC-010: `set_file_name` is joined onto the dialog directory, so the
        // name must be a bare basename. Enforced here at the sink as well as at
        // ingest, because this is the call `rfd` actually resolves.
        let Some(safe_name) = sanitize_download_filename(&pending.filename) else {
            crate::debug_info!(
                "FILE_TRANSFER",
                "[SEC-010] refusing save dialog for unusable filename {:?}",
                pending.filename
            );
            self.deliver_notification(
                "Download Save Failed",
                &format!("Remote sent an invalid filename: {}", pending.filename),
            );
            return;
        };

        self.file_transfer_state.dialog_open = true;

        let default_dir = self.resolve_download_directory();

        let mut dialog = rfd::FileDialog::new().set_file_name(&safe_name);

        if let Some(dir) = &default_dir {
            dialog = dialog.set_directory(dir);
        }

        let result = dialog.save_file();

        self.file_transfer_state.dialog_open = false;

        if let Some(path) = result {
            match std::fs::write(&path, &pending.data) {
                Ok(()) => {
                    let size_str = format_bytes(pending.data.len());
                    crate::debug_info!(
                        "FILE_TRANSFER",
                        "Saved download to: {} ({})",
                        path.display(),
                        size_str
                    );
                    self.deliver_notification(
                        "Download Saved",
                        &format!(
                            "Saved {} to {} ({})",
                            pending.filename,
                            path.display(),
                            size_str
                        ),
                    );

                    // Update last_download_directory for LastUsed config option
                    if let Some(parent) = path.parent() {
                        self.config.rcu(|old| {
                            let mut new = (**old).clone();
                            new.last_download_directory =
                                Some(parent.to_string_lossy().to_string());
                            std::sync::Arc::new(new)
                        });
                    }
                }
                Err(e) => {
                    crate::debug_info!("FILE_TRANSFER", "Failed to save download: {}", e);
                    self.deliver_notification(
                        "Download Save Failed",
                        &format!("Failed to save {}: {}", pending.filename, e),
                    );
                }
            }
        } else {
            crate::debug_info!(
                "FILE_TRANSFER",
                "Save dialog cancelled for {}",
                pending.filename
            );
        }
    }

    /// Resolve the default download directory based on config settings.
    fn resolve_download_directory(&self) -> Option<PathBuf> {
        match &self.config.load().download_save_location {
            DownloadSaveLocation::Downloads => dirs::download_dir(),
            DownloadSaveLocation::LastUsed => self
                .config
                .load()
                .last_download_directory
                .as_ref()
                .map(PathBuf::from)
                .or_else(dirs::download_dir),
            DownloadSaveLocation::Cwd => {
                // Try to get CWD from shell integration
                // try_lock: intentional — getting download save path in sync event loop.
                // On miss: falls through to the Downloads fallback below. Acceptable UX.
                if let Some(tab) = self.tab_manager.active_tab()
                    && let Ok(term) = tab.terminal.try_read()
                    && let Some(cwd) = term.shell_integration_cwd()
                {
                    // SEC-010: the shell-integration CWD comes from OSC 7, which
                    // the remote end controls. Without this it would supply the
                    // dialog's base directory as well as the filename. Resolve
                    // symlinks and `..` and require a real directory; anything
                    // else falls back to Downloads.
                    match std::fs::canonicalize(&cwd) {
                        Ok(dir) if dir.is_dir() => return Some(dir),
                        _ => {
                            crate::debug_info!(
                                "FILE_TRANSFER",
                                "[SEC-010] ignoring OSC 7 cwd {:?}: not a resolvable directory",
                                cwd
                            );
                        }
                    }
                }
                // Fall back to Downloads if CWD not available
                dirs::download_dir()
            }
            DownloadSaveLocation::Custom(path) => {
                let p = PathBuf::from(path);
                if p.is_dir() {
                    Some(p)
                } else {
                    dirs::download_dir()
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::sanitize_download_filename;

    #[test]
    fn traversal_and_absolute_names_reduce_to_a_basename() {
        assert_eq!(
            sanitize_download_filename("../../.ssh/authorized_keys").as_deref(),
            Some("authorized_keys")
        );
        assert_eq!(
            sanitize_download_filename("/etc/passwd").as_deref(),
            Some("passwd")
        );
        assert_eq!(
            sanitize_download_filename("../../../../../../tmp/x.sh").as_deref(),
            Some("x.sh")
        );
    }

    #[test]
    fn ordinary_names_pass_through_unchanged() {
        assert_eq!(
            sanitize_download_filename("report.pdf").as_deref(),
            Some("report.pdf")
        );
        assert_eq!(
            sanitize_download_filename("my file (1).tar.gz").as_deref(),
            Some("my file (1).tar.gz")
        );
    }

    #[test]
    fn names_without_a_file_component_are_rejected() {
        assert_eq!(sanitize_download_filename(""), None);
        assert_eq!(sanitize_download_filename("."), None);
        assert_eq!(sanitize_download_filename(".."), None);
        assert_eq!(sanitize_download_filename("/"), None);
        assert_eq!(sanitize_download_filename("../.."), None);
    }
}
