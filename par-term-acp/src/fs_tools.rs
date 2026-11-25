//! File-system tool handlers for ACP RPC calls.
//!
//! This module contains the async handler functions for `fs/read_text_file`,
//! `fs/write_text_file`, `fs/list_directory`, and `fs/find` / `fs/glob` RPC
//! methods received from the agent. Each handler is a standalone async function
//! that is called from the main message dispatcher in `agent.rs`.

use std::sync::Arc;

use tokio::sync::mpsc;

use super::agent::AgentMessage;
use super::jsonrpc::{JsonRpcClient, RpcError};
use super::permissions::{SafePaths, is_safe_write_target};
use super::protocol::{FsFindParams, FsListDirectoryParams, FsReadParams, FsWriteParams};

/// Handle an `fs/read_text_file` or `fs/readTextFile` RPC call.
///
/// Spawns a blocking task to read the file and responds on the JSON-RPC channel.
pub async fn handle_fs_read(
    method: &str,
    request_id: u64,
    params: Option<serde_json::Value>,
    client: Arc<JsonRpcClient>,
) {
    match params
        .as_ref()
        .and_then(|p| serde_json::from_value::<FsReadParams>(p.clone()).ok())
    {
        Some(fs_params) => {
            log::info!("ACP RPC: {method} path={}", fs_params.path);
            // Spawn independently so the handler continues processing other messages.
            tokio::spawn(async move {
                let path = fs_params.path.clone();
                let result = tokio::task::spawn_blocking(move || {
                    super::fs_ops::read_file_with_range(
                        &fs_params.path,
                        fs_params.line,
                        fs_params.limit,
                    )
                })
                .await
                .unwrap_or_else(|e| Err(format!("Internal error: {e}")));

                let (res, err) = match result {
                    Ok(text) => {
                        log::info!("ACP fs/read OK: {} ({} bytes)", path, text.len());
                        (Some(serde_json::json!({ "content": text })), None)
                    }
                    Err(e) => {
                        log::warn!("ACP fs/read FAIL: {} — {}", path, e);
                        (
                            None,
                            Some(RpcError {
                                code: -32000,
                                message: e,
                                data: None,
                            }),
                        )
                    }
                };
                if let Err(e) = client.respond(request_id, res, err).await {
                    log::warn!("ACP: failed to send response for request {request_id}: {e}");
                }
            });
        }
        None => {
            log::error!("ACP: failed to parse {method} params: {:?}", params);
            if let Err(e) = client
                .respond(
                    request_id,
                    None,
                    Some(RpcError {
                        code: -32602,
                        message: "Invalid params".to_string(),
                        data: None,
                    }),
                )
                .await
            {
                log::warn!(
                    "ACP: failed to send {method} error response for request {request_id}: {e}"
                );
            }
        }
    }
}

/// Handle an `fs/write_text_file` or `fs/writeTextFile` RPC call.
///
/// Authorization runs inside this handler (SEC-001), not only in the
/// `session/request_permission` route: targets inside the safe roots (system
/// temp dirs, the shaders directory, the MCP `.config-update.json` handoff
/// file) are written without a prompt, and every other target waits for a
/// user approval bound to this exact request id. The credential and
/// protected-path denylist inside [`super::fs_ops::write_file_safe`] still
/// runs unconditionally as the final gate, even after an approval.
/// `auto_approve` cannot bypass this: writes outside the safe roots always
/// require the user's decision, matching the permission-route rule that
/// write tools never skip the safe-path check.
///
/// The path check and the approval wait run inside a spawned task, so no lock
/// is held across an `.await` and the message loop keeps servicing the agent.
pub async fn handle_fs_write(
    method: &str,
    request_id: u64,
    params: Option<serde_json::Value>,
    client: Arc<JsonRpcClient>,
    safe_paths: &SafePaths,
    ui_tx: &mpsc::UnboundedSender<AgentMessage>,
) {
    match params
        .as_ref()
        .and_then(|p| serde_json::from_value::<FsWriteParams>(p.clone()).ok())
    {
        Some(fs_params) => {
            log::info!(
                "ACP RPC: {method} path={} ({} bytes)",
                fs_params.path,
                fs_params.content.len()
            );
            let config_dir = safe_paths.config_dir.clone();
            let safe_target = is_safe_write_target(&fs_params.path, safe_paths);
            if !safe_target {
                log::info!(
                    "ACP fs/write escalated for approval: path={} ({} bytes) \
                     — outside the safe roots",
                    fs_params.path,
                    fs_params.content.len()
                );
            }
            // The spawned task must own its sender: `ui_tx` is a shared
            // reference and `tokio::spawn` requires `'static`.
            let ui_tx = ui_tx.clone();
            tokio::spawn(async move {
                // SEC-001: writes outside the safe roots wait for the user's
                // decision, bound to this exact request id. A dropped waiter
                // (disconnect, handler shutdown) resolves as a denial.
                let approved = if safe_target {
                    true
                } else {
                    // The approval shows what will be written, not only
                    // where: the first 2 KiB of the content plus a truncation
                    // marker (SEC-001 review finding).
                    let mut preview: String = fs_params.content.chars().take(2048).collect();
                    if preview.len() < fs_params.content.len() {
                        preview.push_str(&format!(
                            "\n… ({} more bytes)",
                            fs_params.content.len() - preview.len()
                        ));
                    }
                    let rx = client.register_write_approval(request_id);
                    let _ = ui_tx.send(AgentMessage::WriteApproval {
                        request_id,
                        path: fs_params.path.clone(),
                        content_len: fs_params.content.len(),
                        preview,
                    });
                    // A dropped waiter (disconnect, handler shutdown)
                    // resolves as a denial.
                    rx.await.unwrap_or(false)
                };
                if !approved {
                    log::info!("ACP fs/write denied: {}", fs_params.path);
                    let err = RpcError {
                        code: -32000,
                        message: format!(
                            "Write to '{}' denied: the target is outside par-term's \
                             agent write roots and the write was not approved.",
                            fs_params.path
                        ),
                        data: None,
                    };
                    if let Err(e) = client.respond(request_id, None, Some(err)).await {
                        log::warn!("ACP: failed to send fs/write denial for {request_id}: {e}");
                    }
                    return;
                }

                let path = fs_params.path.clone();
                let result = tokio::task::spawn_blocking(move || {
                    super::fs_ops::write_file_safe(
                        &fs_params.path,
                        &fs_params.content,
                        Some(&config_dir),
                    )
                })
                .await
                .unwrap_or_else(|e| Err(format!("Internal error: {e}")));

                let (res, err) = match result {
                    Ok(()) => {
                        log::info!("ACP fs/write OK: {}", path);
                        (Some(serde_json::json!(null)), None)
                    }
                    Err(e) => {
                        log::warn!("ACP fs/write FAIL: {} — {}", path, e);
                        (
                            None,
                            Some(RpcError {
                                code: -32000,
                                message: e,
                                data: None,
                            }),
                        )
                    }
                };
                if let Err(e) = client.respond(request_id, res, err).await {
                    log::warn!("ACP: failed to send response for request {request_id}: {e}");
                }
            });
        }
        None => {
            log::error!("ACP: failed to parse {method} params: {:?}", params);
            if let Err(e) = client
                .respond(
                    request_id,
                    None,
                    Some(RpcError {
                        code: -32602,
                        message: "Invalid params".to_string(),
                        data: None,
                    }),
                )
                .await
            {
                log::warn!(
                    "ACP: failed to send {method} error response for request {request_id}: {e}"
                );
            }
        }
    }
}

/// Handle an `fs/list_directory` or `fs/listDirectory` RPC call.
///
/// Spawns a blocking task to list the directory and responds on the JSON-RPC channel.
pub async fn handle_fs_list_directory(
    method: &str,
    request_id: u64,
    params: Option<serde_json::Value>,
    client: Arc<JsonRpcClient>,
) {
    match params
        .as_ref()
        .and_then(|p| serde_json::from_value::<FsListDirectoryParams>(p.clone()).ok())
    {
        Some(fs_params) => {
            log::info!("ACP RPC: {method} path={}", fs_params.path);
            let pattern = fs_params.pattern.clone();
            tokio::spawn(async move {
                let path = fs_params.path.clone();
                let result = tokio::task::spawn_blocking(move || {
                    super::fs_ops::list_directory_entries(&fs_params.path, pattern.as_deref())
                })
                .await
                .unwrap_or_else(|e| Err(format!("Internal error: {e}")));

                let (res, err) = match result {
                    Ok(entries) => {
                        log::info!("ACP fs/list OK: {} ({} entries)", path, entries.len());
                        (Some(serde_json::json!({ "entries": entries })), None)
                    }
                    Err(e) => {
                        log::warn!("ACP fs/list FAIL: {} — {}", path, e);
                        (
                            None,
                            Some(RpcError {
                                code: -32000,
                                message: e,
                                data: None,
                            }),
                        )
                    }
                };
                if let Err(e) = client.respond(request_id, res, err).await {
                    log::warn!("ACP: failed to send response for request {request_id}: {e}");
                }
            });
        }
        None => {
            log::error!("ACP: failed to parse {method} params: {:?}", params);
            if let Err(e) = client
                .respond(
                    request_id,
                    None,
                    Some(RpcError {
                        code: -32602,
                        message: "Invalid params".to_string(),
                        data: None,
                    }),
                )
                .await
            {
                log::warn!(
                    "ACP: failed to send {method} error response for request {request_id}: {e}"
                );
            }
        }
    }
}

/// Handle an `fs/find` or `fs/glob` RPC call.
///
/// Spawns a blocking task to search for files and responds on the JSON-RPC channel.
pub async fn handle_fs_find(
    method: &str,
    request_id: u64,
    params: Option<serde_json::Value>,
    client: Arc<JsonRpcClient>,
) {
    match params
        .as_ref()
        .and_then(|p| serde_json::from_value::<FsFindParams>(p.clone()).ok())
    {
        Some(fs_params) => {
            log::info!("ACP RPC: {method} path={}", fs_params.path);
            tokio::spawn(async move {
                let path = fs_params.path.clone();
                let result = tokio::task::spawn_blocking(move || {
                    super::fs_ops::find_files_recursive(&fs_params.path, &fs_params.pattern)
                })
                .await
                .unwrap_or_else(|e| Err(format!("Internal error: {e}")));

                let (res, err) = match result {
                    Ok(files) => {
                        log::info!("ACP fs/find OK: {} ({} files)", path, files.len());
                        (Some(serde_json::json!({ "files": files })), None)
                    }
                    Err(e) => {
                        log::warn!("ACP fs/find FAIL: {} — {}", path, e);
                        (
                            None,
                            Some(RpcError {
                                code: -32000,
                                message: e,
                                data: None,
                            }),
                        )
                    }
                };
                if let Err(e) = client.respond(request_id, res, err).await {
                    log::warn!("ACP: failed to send response for request {request_id}: {e}");
                }
            });
        }
        None => {
            log::error!("ACP: failed to parse {method} params: {:?}", params);
            if let Err(e) = client
                .respond(
                    request_id,
                    None,
                    Some(RpcError {
                        code: -32602,
                        message: "Invalid params".to_string(),
                        data: None,
                    }),
                )
                .await
            {
                log::warn!(
                    "ACP: failed to send {method} error response for request {request_id}: {e}"
                );
            }
        }
    }
}
