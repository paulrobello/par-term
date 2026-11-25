//! Request-bound screenshot consent and background encoding for MCP IPC (SEC-004).
//!
//! The `ai_inspector_agent_screenshot_access` setting is a precondition, not
//! consent: each `.screenshot-request.json` arrival opens a per-request
//! approval dialog bound to that exact request id, and the request lifecycle
//! (`poll_screenshot_request`, driven every tick from
//! `check_screenshot_request_file`) fails closed with an explicit refusal
//! when the approval window (12 s) elapses, when the request file is
//! replaced or withdrawn, when the setting is turned off mid-flight, or when
//! the encode worker dies. On approval the GPU readback runs on the
//! event-loop thread (the renderer's owning thread) and the CPU-heavy PNG +
//! base64 + JSON serialization runs on a `spawn_blocking` worker, delivering
//! pre-serialized response bytes through a channel that the tick drains
//! without ever blocking the event loop.

use base64::Engine as _;
use par_term_mcp::{TerminalScreenshotRequest, TerminalScreenshotResponse};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::app::window_state::WindowState;

// Shorter than the MCP client's 15-second response deadline.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);

pub(crate) struct ScreenshotRequestState {
    request_id: String,
    started: Instant,
    stage: ScreenshotStage,
}

enum ScreenshotStage {
    Approval(Receiver<bool>),
    Encoding(Receiver<Result<Vec<u8>, String>>),
}

impl ScreenshotRequestState {
    fn authorized(&self, current_id: Option<&str>, enabled: bool, now: Instant) -> bool {
        enabled
            && current_id == Some(self.request_id.as_str())
            && now.saturating_duration_since(self.started) < REQUEST_TIMEOUT
    }
}

pub(super) fn refusal(request_id: &str, reason: &str) -> TerminalScreenshotResponse {
    TerminalScreenshotResponse {
        request_id: request_id.to_owned(),
        ok: false,
        error: Some(reason.to_owned()),
        mime_type: None,
        data_base64: None,
        width: None,
        height: None,
    }
}

fn encode_response(request_id: String, image: image::RgbaImage) -> Result<Vec<u8>, String> {
    let (width, height) = image.dimensions();
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    let response = TerminalScreenshotResponse {
        request_id,
        ok: true,
        error: None,
        mime_type: Some("image/png".to_owned()),
        data_base64: Some(base64::engine::general_purpose::STANDARD.encode(buf.into_inner())),
        width: Some(width),
        height: Some(height),
    };
    serde_json::to_vec(&response).map_err(|e| e.to_string())
}

fn start_encoding(
    request_id: String,
    image: image::RgbaImage,
    runtime: &tokio::runtime::Runtime,
) -> Receiver<Result<Vec<u8>, String>> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    runtime.spawn_blocking(move || {
        let _ = tx.send(encode_response(request_id, image));
    });
    rx
}

impl WindowState {
    pub(super) fn request_screenshot_approval(&mut self, request_id: String) {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let shown_id: String = if request_id.chars().count() > 64 {
            format!(
                "{}\u{2026}",
                request_id.chars().take(64).collect::<String>()
            )
        } else {
            request_id.clone()
        };
        let description = format!(
            "Allow screenshot request {shown_id:?}?\n\nThis shares pixels from ALL visible terminal panes with the requesting process. This approval applies only to this request id."
        );
        self.runtime.spawn(async move {
            let decision = rfd::AsyncMessageDialog::new()
                .set_title("Terminal screenshot approval")
                .set_description(description)
                .set_level(rfd::MessageLevel::Warning)
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                .await;
            let _ = tx.send(decision == rfd::MessageDialogResult::Yes);
        });
        self.agent_state.screenshot_request = Some(ScreenshotRequestState {
            request_id,
            started: Instant::now(),
            stage: ScreenshotStage::Approval(rx),
        });
    }

    pub(super) fn finish_screenshot_request(&self, request_id: &str, error: Option<&str>) {
        if let Some(error) = error {
            super::config_watchers::write_response_file(
                &crate::config::Config::config_dir()
                    .join(par_term_mcp::SCREENSHOT_RESPONSE_FILENAME),
                &refusal(request_id, error),
            );
        }
        // Never clear a replacement belonging to a different request.
        let path =
            crate::config::Config::config_dir().join(par_term_mcp::SCREENSHOT_REQUEST_FILENAME);
        if read_request(&path).as_deref() == Some(request_id) {
            super::config_watchers::clear_watch_file(&path);
        }
    }

    /// Called every tick, even without a watcher notification. A decision or
    /// finished payload belongs only to the request slot that owns its channel.
    pub(super) fn poll_screenshot_request(&mut self) {
        let Some(mut state) = self.agent_state.screenshot_request.take() else {
            return;
        };
        let path =
            crate::config::Config::config_dir().join(par_term_mcp::SCREENSHOT_REQUEST_FILENAME);
        let current = read_request(&path);
        let enabled = self
            .config
            .load()
            .ai_inspector
            .ai_inspector_agent_screenshot_access;
        if !state.authorized(current.as_deref(), enabled, Instant::now()) {
            self.finish_screenshot_request(
                &state.request_id,
                Some("Screenshot request expired, replaced, or access revoked."),
            );
            return;
        }
        match &state.stage {
            ScreenshotStage::Approval(rx) => match rx.try_recv() {
                Ok(true) => {
                    // GPU state and readback belong to the event-loop thread.
                    match self.capture_frame_image() {
                        Ok(image) => {
                            state.stage = ScreenshotStage::Encoding(start_encoding(
                                state.request_id.clone(),
                                image,
                                &self.runtime,
                            ));
                        }
                        Err(e) => {
                            self.finish_screenshot_request(&state.request_id, Some(&e));
                            return;
                        }
                    }
                }
                Ok(false) | Err(TryRecvError::Disconnected) => {
                    self.finish_screenshot_request(
                        &state.request_id,
                        Some("Screenshot request denied."),
                    );
                    return;
                }
                Err(TryRecvError::Empty) => {}
            },
            ScreenshotStage::Encoding(rx) => match rx.try_recv() {
                Ok(Ok(bytes)) => {
                    super::config_watchers::write_response_bytes(
                        &crate::config::Config::config_dir()
                            .join(par_term_mcp::SCREENSHOT_RESPONSE_FILENAME),
                        &bytes,
                    );
                    self.finish_screenshot_request(&state.request_id, None);
                    return;
                }
                Ok(Err(e)) => {
                    self.finish_screenshot_request(&state.request_id, Some(&e));
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.finish_screenshot_request(
                        &state.request_id,
                        Some("Screenshot encoding failed."),
                    );
                    return;
                }
                Err(TryRecvError::Empty) => {}
            },
        }
        self.agent_state.screenshot_request = Some(state);
    }
}

pub(super) fn read_request(path: &std::path::Path) -> Option<String> {
    par_term_mcp::ipc::read_bounded(path, par_term_mcp::ipc::MAX_IPC_FILE_BYTES)
        .ok()
        .and_then(|s| serde_json::from_str::<TerminalScreenshotRequest>(&s).ok())
        .map(|r| r.request_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> ScreenshotRequestState {
        let (_, rx) = std::sync::mpsc::channel();
        ScreenshotRequestState {
            request_id: "exact-request".to_owned(),
            started: Instant::now(),
            stage: ScreenshotStage::Approval(rx),
        }
    }

    #[test]
    fn screenshot_consent_fails_closed() {
        let state = pending();
        assert!(!state.authorized(Some("exact-request"), false, state.started));
        assert!(!state.authorized(Some("replacement"), true, state.started));
        assert!(!state.authorized(None, true, state.started));
        assert!(!state.authorized(Some("exact-request"), true, state.started + REQUEST_TIMEOUT));
        assert!(state.authorized(Some("exact-request"), true, state.started));
        let denied = refusal("exact-request", "Denied");
        assert!(!denied.ok);
        assert!(denied.data_base64.is_none());
    }

    #[test]
    fn screenshot_encoding_runs_on_worker_and_preserves_id() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let rx = start_encoding(
            "exact-request".to_owned(),
            image::RgbaImage::new(2, 3),
            &runtime,
        );
        let bytes = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        let response: TerminalScreenshotResponse = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(response.request_id, "exact-request");
        assert!(response.ok);
        assert_eq!((response.width, response.height), (Some(2), Some(3)));
        assert!(response.data_base64.unwrap().starts_with("iVBOR"));
    }
}
