//! Permission request dispatch and approval logic for ACP.
//!
//! This module contains:
//! - [`SafePaths`]: application-level policy struct defining directories that
//!   are considered safe for agent write operations.
//! - [`is_safe_write_path`]: checks whether a write tool call targets a
//!   directory that can be auto-approved without user confirmation.
//! - [`handle_permission_request`]: the full `session/request_permission`
//!   handler, including auto-blocking of the `Skill` tool, auto-approval of
//!   read-only and safe-path write tools, and UI escalation for everything else.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::agent::AgentMessage;
use super::jsonrpc::{JsonRpcClient, RpcError};
use super::protocol::{PermissionOutcome, RequestPermissionParams, RequestPermissionResponse};
use tokio::sync::mpsc;

/// Process-wide mutex that serializes the canonicalize-then-compare phase of
/// [`is_safe_write_path`].
///
/// # Why this helps with TOCTOU
///
/// The primary TOCTOU risk is that a symlink could be swapped in between the
/// `canonicalize` call and the actual write performed by the agent. That
/// OS-level race cannot be fully closed without kernel primitives (e.g.,
/// `O_PATH` + `fstatat`). However, a second, application-level race exists:
/// two concurrent permission checks could each read the same pre-symlink path,
/// both pass, and both proceed to write — giving neither check a chance to
/// observe the swapped symlink in the other's window.
///
/// Holding this mutex for the duration of the check means all concurrent ACP
/// permission checks are serialised, so each check sees the filesystem in a
/// consistent state relative to every other check. This reduces (but does not
/// eliminate) the effective TOCTOU window.
///
/// # Defense-in-Depth: OS-Level Sandboxing
///
/// For deployments requiring a stronger TOCTOU guarantee, the application-level
/// mutex should be complemented by OS-level sandboxing:
///
/// - **macOS App Sandbox** (`com.apple.security.app-sandbox`): restricts which
///   file-system paths the process may access at the kernel level, independently
///   of any in-process path checks. Symlink swaps that escape the sandbox
///   boundary are denied by the kernel before the write reaches the filesystem.
///
/// - **Linux Landlock** (`landlock_create_ruleset` / `landlock_restrict_self`):
///   allows the process to restrict its own file-system access to an explicit
///   allowlist of paths. Combined with seccomp, this can prevent writes to
///   paths outside the declared safe roots even if the in-process check is raced.
///
/// These OS-level controls are the recommended long-term mitigation for the
/// residual TOCTOU window. The in-process mutex and canonicalization remain as
/// a best-effort defense layer for environments where sandboxing is not active.
static SAFE_PATH_CHECK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The MCP config-update IPC file, the only auto-approved write target in
/// [`SafePaths::config_dir`] (see `session::build_mcp_server_descriptor`).
const CONFIG_UPDATE_FILENAME: &str = ".config-update.json";

/// Directories considered safe for agent writes (auto-approved).
///
/// This is an application-level security policy struct — it defines which
/// filesystem locations the agent may write to without prompting the user.
/// It is separate from the protocol-level permission types in [`super::protocol`].
#[derive(Debug, Clone)]
pub struct SafePaths {
    /// Directory for par-term configuration files.
    pub config_dir: PathBuf,
    /// Directory for user shader files.
    pub shaders_dir: PathBuf,
}

/// Extract the file path from a tool_call JSON and check if it is in a safe
/// directory that can be auto-approved for writes.
///
/// Safe targets are `/tmp` (and the platform temp dirs), the par-term shaders
/// directory, and the single `.config-update.json` file in the par-term config
/// directory. The rest of the config directory (notably `config.yaml`) is not
/// safe and escalates to the user.
///
/// # TOCTOU (Time-of-Check / Time-of-Use) Risk
///
/// This function calls [`std::fs::canonicalize`] to resolve symlinks and `..` components
/// before checking whether the path falls within a safe root. This mitigates the most
/// common path-traversal vectors (e.g. `/tmp/../etc/passwd`).
///
/// The entire canonicalize-and-compare phase is serialised behind
/// `SAFE_PATH_CHECK_LOCK` to prevent concurrent ACP permission checks from
/// interleaving their own canonicalize/compare steps (application-level TOCTOU
/// reduction).
///
/// A residual OS-level TOCTOU race still remains: a symlink could be swapped
/// between this check and the actual write performed by the agent. This is
/// inherent to filesystem-based access checks and cannot be fully closed
/// without kernel primitives. The canonicalize step is kept as a
/// defense-in-depth measure against accidental traversal, not as a security
/// boundary against a local adversary with write access to the safe roots.
///
/// For a stronger guarantee, deploy par-term under an OS-level sandbox:
/// macOS App Sandbox or Linux Landlock. See `SAFE_PATH_CHECK_LOCK` for
/// details on how OS-level sandboxing complements the in-process check.
pub fn is_safe_write_path(tool_call: &serde_json::Value, safe_paths: &SafePaths) -> bool {
    // Try to extract the path from various locations in the tool_call JSON.
    // Claude Code puts it in rawInput.file_path, rawInput.path, or the title
    // field as "Write /path/to/file".
    let path_str = tool_call
        .get("rawInput")
        .and_then(|ri| {
            ri.get("file_path")
                .or_else(|| ri.get("filePath"))
                .or_else(|| ri.get("path"))
                .and_then(|v| v.as_str())
        })
        .or_else(|| {
            // Fall back to extracting path from title: "Write /path/to/file"
            tool_call
                .get("title")
                .and_then(|v| v.as_str())
                .and_then(|t| t.split_whitespace().nth(1))
        });

    let Some(path_str) = path_str else {
        return false;
    };

    is_safe_write_target(path_str, safe_paths)
}

/// Whether an absolute path string targets a directory that can be
/// auto-approved for agent writes.
///
/// This is the shared policy behind both authorization routes (SEC-001): the
/// `session/request_permission` route extracts the path from a tool_call JSON
/// and calls [`is_safe_write_path`]; the `fs/write_text_file` RPC route calls
/// this function directly with the path from the RPC params. Both share the
/// canonicalize-then-compare implementation so the two routes cannot drift.
pub fn is_safe_write_target(path_str: &str, safe_paths: &SafePaths) -> bool {
    // Quick absolute-path check before acquiring the lock.
    if !std::path::Path::new(path_str).is_absolute() {
        return false;
    }

    // Acquire the serialisation lock for the canonicalize-and-compare phase.
    // If the mutex is poisoned (a previous thread panicked while holding it),
    // recover the guard and continue — panicking here would crash the ACP
    // message handler unnecessarily.
    let _guard = SAFE_PATH_CHECK_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    // Resolve the target path safely:
    // - existing paths are fully canonicalized
    // - non-existing paths resolve and canonicalize the parent, then append
    //   the final path component
    // This blocks prefix-based traversal tricks (`/tmp/../etc/...`) and
    // symlink escapes while still allowing new file creation in safe roots.
    let target = {
        let path = std::path::Path::new(path_str);
        if path.exists() {
            match std::fs::canonicalize(path) {
                Ok(p) => p,
                Err(_) => return false,
            }
        } else {
            let Some(parent) = path.parent() else {
                return false;
            };
            let Ok(parent_real) = std::fs::canonicalize(parent) else {
                return false;
            };
            let Some(file_name) = path.file_name() else {
                return false;
            };
            parent_real.join(file_name)
        }
    };

    // SEC-003: only the MCP config-update IPC file is safe inside the config
    // directory, never the directory itself. `config.yaml` there is
    // hot-reloaded and sets `custom_shader` (and triggers/automation) without
    // passing the agent config-update allowlist or shader-path check.
    if let Ok(config_dir) = std::fs::canonicalize(&safe_paths.config_dir)
        && target == config_dir.join(CONFIG_UPDATE_FILENAME)
    {
        return true;
    }

    let mut safe_roots: Vec<PathBuf> = vec![
        safe_paths.shaders_dir.clone(),
        // Portable: honours TMPDIR on Unix and TEMP/TMP on Windows. Without
        // this the system temp directory was never a safe root on Windows,
        // since the entries below and the TMPDIR lookup are Unix-only.
        std::env::temp_dir(),
    ];
    #[cfg(unix)]
    {
        safe_roots.push(PathBuf::from("/tmp"));
        safe_roots.push(PathBuf::from("/var/folders"));
    }
    if let Ok(temp_dir) = std::env::var("TMPDIR") {
        safe_roots.push(PathBuf::from(temp_dir));
    }

    safe_roots.into_iter().any(|root| {
        std::fs::canonicalize(root)
            .map(|canonical_root| target.starts_with(canonical_root))
            .unwrap_or(false)
    })
}

/// Tools on the embedded `par-term-config` MCP server that are auto-approved
/// when named exactly as `mcp__par-term-config__<tool>`. Any other tool on
/// that server, including one added later, escalates to the user (SEC-001).
///
/// - `config_update`: limited to the cosmetic-key allowlist in
///   `par-term-mcp`, with shader paths confined to the shaders directory.
/// - `shader_diagnostics`, `command_list`: read-only.
/// - `command_create`: script commands need the user's first-run
///   confirmation of the exact body before they run (D4b ledger).
/// - `command_delete`: refuses user-authored commands, and `command_create`
///   can already overwrite any agent-authored command unprompted.
///
/// `terminal_screenshot` is deliberately absent: it always asks the user.
const AUTO_APPROVED_PAR_TERM_MCP_TOOLS: &[&str] = &[
    "config_update",
    "shader_diagnostics",
    "command_create",
    "command_list",
    "command_delete",
];

/// Whether `lower` (a lower-cased tool name) is auto-approved without a path
/// check. Exact names only: an unknown tool, whatever server it claims to
/// come from, is not approved here.
fn is_auto_approved_tool(lower: &str) -> bool {
    let is_builtin_read_only = matches!(
        lower,
        "read"
            | "read_file"
            | "readfile"
            | "readtextfile"
            | "glob"
            | "grep"
            | "find"
            | "list_directory"
            | "listdirectory"
            | "toolsearch"
            | "tool_search"
            | "config"
            | "config_update"
            | "configupdate"
    );
    is_builtin_read_only
        || lower
            .strip_prefix("mcp__par-term-config__")
            .is_some_and(|tool| AUTO_APPROVED_PAR_TERM_MCP_TOOLS.contains(&tool))
}

/// Handle a `session/request_permission` RPC call from the agent.
///
/// This function:
/// 1. Parses the permission parameters.
/// 2. Auto-blocks the `Skill` tool (can produce malformed output with non-Claude backends).
/// 3. Auto-approves read-only tools and writes to safe directories.
/// 4. Escalates everything else to the UI via [`AgentMessage::PermissionRequest`].
pub async fn handle_permission_request(
    request_id: u64,
    params: Option<&serde_json::Value>,
    client: Arc<JsonRpcClient>,
    ui_tx: &mpsc::UnboundedSender<AgentMessage>,
    auto_approve: &std::sync::atomic::AtomicBool,
    safe_paths: &SafePaths,
) {
    if let Some(params) = params {
        match serde_json::from_value::<RequestPermissionParams>(params.clone()) {
            Ok(perm_params) => {
                // Identify the tool from the tool_call JSON.
                // Claude Code ACP puts the tool name in the "title"
                // field as "ToolName /path/..." rather than in a
                // dedicated "tool" or "name" field.
                let tool_name = perm_params
                    .tool_call
                    .get("tool")
                    .and_then(|v| v.as_str())
                    .or_else(|| perm_params.tool_call.get("name").and_then(|v| v.as_str()))
                    .or_else(|| {
                        perm_params
                            .tool_call
                            .get("toolName")
                            .and_then(|v| v.as_str())
                    })
                    .or_else(|| {
                        // Extract first word from "title" field
                        // e.g. "Write /path/to/file" → "Write"
                        perm_params
                            .tool_call
                            .get("title")
                            .and_then(|v| v.as_str())
                            .and_then(|t| t.split_whitespace().next())
                    })
                    .unwrap_or("");

                log::info!(
                    "ACP permission request: id={request_id} tool={tool_name} \
                     tool_call={}",
                    perm_params.tool_call
                );

                // The Skill tool can produce malformed raw function-tag
                // output with non-Claude backends (e.g. Ollama models).
                // Block it at the host permission layer and let the
                // conversation continue with normal chat text.
                let lower_tool = tool_name.to_lowercase();
                if lower_tool == "skill" {
                    let deny_option_id = perm_params
                        .options
                        .iter()
                        .find(|o| {
                            matches!(
                                o.kind.as_deref(),
                                Some("deny") | Some("reject") | Some("cancel") | Some("disallow")
                            ) || o.name.to_lowercase().contains("deny")
                                || o.name.to_lowercase().contains("reject")
                                || o.name.to_lowercase().contains("cancel")
                        })
                        .or_else(|| perm_params.options.first())
                        .map(|o| o.option_id.clone());

                    log::info!(
                        "ACP: auto-blocking tool={tool_name} id={request_id} \
                         chosen_option={deny_option_id:?}"
                    );

                    let outcome = RequestPermissionResponse {
                        outcome: PermissionOutcome {
                            outcome: "selected".to_string(),
                            option_id: deny_option_id,
                        },
                    };
                    let response_json = serde_json::to_value(&outcome).unwrap_or_default();
                    if let Err(e) = client.respond(request_id, Some(response_json), None).await {
                        log::error!("Failed to auto-block Skill permission: {e}");
                    }
                    return;
                }

                // Auto-approve read-only tools and config updates.
                // Write/edit tools require approval unless writing
                // to a temp directory (shaders dir, /tmp, etc.).
                let lower = tool_name.to_lowercase();
                let is_par_term_screenshot_tool = lower
                    .contains("par-term-config__terminal_screenshot")
                    || lower == "terminal_screenshot";
                let is_safe_fs_tool = {
                    // SEC-002: `NotebookEdit` / `notebook_edit` is a *write* operation that
                    // modifies notebook cells. It was previously misclassified as read-only,
                    // which caused it to be auto-approved without a path-safety check. It is
                    // intentionally absent here and falls through to the `is_write_tool` branch
                    // (or escalates to the UI if it does not match any known write-tool name).
                    let is_read_only = is_auto_approved_tool(&lower);

                    let is_write_tool = matches!(
                        lower.as_str(),
                        "write" | "write_file" | "writefile" | "writetextfile" | "edit"
                    );

                    if is_read_only {
                        true
                    } else if is_write_tool {
                        // Only auto-approve writes to safe directories
                        is_safe_write_path(&perm_params.tool_call, safe_paths)
                    } else {
                        false
                    }
                };

                // Log all options for debugging.
                for (i, opt) in perm_params.options.iter().enumerate() {
                    log::info!(
                        "ACP permission option[{i}]: id={} name={} kind={:?}",
                        opt.option_id,
                        opt.name,
                        opt.kind
                    );
                }

                // SECURITY: auto_approve bypasses the UI prompt, but write tools
                // must *always* pass the is_safe_write_path check regardless of
                // auto_approve. Otherwise a compromised or malicious agent could
                // write to arbitrary system files (e.g. /etc/passwd) without
                // ever surfacing a permission dialog.
                let allow = if is_safe_fs_tool {
                    true
                } else if auto_approve.load(Ordering::Relaxed) && !is_par_term_screenshot_tool {
                    // For write-class tools that did not pass is_safe_write_path,
                    // auto_approve cannot bypass the safe-path restriction.
                    let is_write_tool = matches!(
                        lower.as_str(),
                        "write" | "write_file" | "writefile" | "writetextfile" | "edit"
                    );
                    if is_write_tool {
                        // Write to an unsafe path: escalate to UI even in auto_approve mode.
                        log::warn!(
                            "ACP: auto_approve requested for write tool={tool_name} \
                             but path is not in a safe directory — escalating to UI",
                        );
                        false
                    } else {
                        true
                    }
                } else {
                    false
                };

                if allow {
                    // Auto-approve: pick the first "allow" option, or just
                    // the first option available.
                    let option_id = perm_params
                        .options
                        .iter()
                        .find(|o| {
                            o.kind.as_deref() == Some("allow")
                                || o.kind.as_deref() == Some("allowOnce")
                                || o.name.to_lowercase().contains("allow")
                        })
                        .or_else(|| perm_params.options.first())
                        .map(|o| o.option_id.clone());

                    log::info!(
                        "ACP: auto-approving tool={tool_name} id={request_id} \
                         chosen_option={option_id:?}"
                    );

                    // Notify the UI about the auto-approval
                    let description = perm_params
                        .tool_call
                        .get("title")
                        .and_then(|t| t.as_str())
                        .unwrap_or(tool_name)
                        .to_string();
                    let _ = ui_tx.send(AgentMessage::AutoApproved(description));

                    let outcome = RequestPermissionResponse {
                        outcome: PermissionOutcome {
                            outcome: "selected".to_string(),
                            option_id,
                        },
                    };
                    let response_json = serde_json::to_value(&outcome).unwrap_or_default();
                    log::info!("ACP: sending permission response: {response_json}");
                    if let Err(e) = client.respond(request_id, Some(response_json), None).await {
                        log::error!("Failed to auto-approve permission: {e}");
                    }
                } else {
                    let _ = ui_tx.send(AgentMessage::PermissionRequest {
                        request_id,
                        tool_call: perm_params.tool_call,
                        options: perm_params.options,
                    });
                }
            }
            Err(e) => {
                log::error!("Failed to parse permission params: {e}");
                let _ = client
                    .respond(
                        request_id,
                        None,
                        Some(RpcError {
                            code: -32602,
                            message: "Invalid params".to_string(),
                            data: None,
                        }),
                    )
                    .await;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_safe_paths() -> SafePaths {
        let base = std::env::temp_dir().join(format!(
            "par-term-acp-permissions-tests-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock should be after epoch")
                .as_nanos()
        ));
        let config_dir = base.join("config");
        let shaders_dir = base.join("shaders");
        std::fs::create_dir_all(&config_dir).expect("create config dir");
        std::fs::create_dir_all(&shaders_dir).expect("create shaders dir");

        SafePaths {
            config_dir,
            shaders_dir,
        }
    }

    #[test]
    fn listed_par_term_mcp_tools_are_auto_approved() {
        for tool in AUTO_APPROVED_PAR_TERM_MCP_TOOLS {
            let name = format!("mcp__par-term-config__{tool}");
            assert!(is_auto_approved_tool(&name), "{name} should be approved");
        }
        for name in ["read", "grep", "config_update"] {
            assert!(is_auto_approved_tool(name), "{name} should be approved");
        }
    }

    // SEC-001: approval is by exact name, so a tool added to the par-term MCP
    // server later prompts until someone lists it on purpose.
    #[test]
    fn unknown_par_term_mcp_tools_are_escalated() {
        for name in [
            "mcp__par-term-config__future_tool",
            "mcp__par-term-config__config_update_extra",
            "mcp__par-term-config__terminal_screenshot",
            "par-term-config",
            "mcp__par-term-config__",
            "mcp__evil__par-term-config__config_update",
            "mcp__par-term-config-evil__config_update",
            "terminal_screenshot",
            "bash",
            "",
        ] {
            assert!(!is_auto_approved_tool(name), "{name} must escalate");
        }
    }

    #[test]
    fn test_safe_write_path_tmp() {
        // Use the platform temp dir, not a literal "/tmp": on Windows that is
        // not even an absolute path (no drive prefix), so the check rejected it
        // before reaching the safe-root comparison.
        let safe_paths = make_safe_paths();
        let path = std::env::temp_dir().join("test.glsl");
        let tool_call = serde_json::json!({
            "rawInput": {"file_path": path.to_string_lossy()},
            "title": format!("Write {}", path.display())
        });
        assert!(is_safe_write_path(&tool_call, &safe_paths));
    }

    #[test]
    fn test_safe_write_path_shaders_dir() {
        let safe_paths = make_safe_paths();
        let path = safe_paths.shaders_dir.join("crt.glsl");
        let tool_call = serde_json::json!({
            "rawInput": {"file_path": path.to_string_lossy()},
            "title": format!("Write {}", path.display())
        });
        assert!(is_safe_write_path(&tool_call, &safe_paths));
    }

    #[test]
    fn test_safe_write_path_config_dir() {
        let safe_paths = make_safe_paths();
        let path = safe_paths.config_dir.join(".config-update.json");
        let tool_call = serde_json::json!({
            "rawInput": {"file_path": path.to_string_lossy()},
        });
        assert!(is_safe_write_path(&tool_call, &safe_paths));
    }

    // SEC-003: config.yaml is hot-reloaded, so an auto-approved write there
    // would set `custom_shader` past the config-update shader-path check.
    #[test]
    fn test_unsafe_write_path_config_yaml() {
        // The config dir must sit outside every temp root, or the temp-root
        // rule would approve the write and hide the config-dir rule under test.
        let base = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).expect("tempdir");
        let config_dir = base.path().join("config");
        let shaders_dir = config_dir.join("shaders");
        std::fs::create_dir_all(&shaders_dir).expect("create shaders dir");
        let safe_paths = SafePaths {
            config_dir,
            shaders_dir,
        };

        let update_path = safe_paths.config_dir.join(CONFIG_UPDATE_FILENAME);
        let tool_call =
            serde_json::json!({"rawInput": {"file_path": update_path.to_string_lossy()}});
        assert!(is_safe_write_path(&tool_call, &safe_paths));

        for name in ["config.yaml", "profiles.yaml"] {
            let path = safe_paths.config_dir.join(name);
            let tool_call = serde_json::json!({
                "rawInput": {"file_path": path.to_string_lossy()},
            });
            assert!(
                !is_safe_write_path(&tool_call, &safe_paths),
                "{name} in the config dir must not be auto-approved"
            );
        }
    }

    #[test]
    fn test_unsafe_write_path_home() {
        let safe_paths = make_safe_paths();
        let tool_call = serde_json::json!({
            "rawInput": {"file_path": "/Users/someone/.bashrc"},
            "title": "Write /Users/someone/.bashrc"
        });
        assert!(!is_safe_write_path(&tool_call, &safe_paths));
    }

    #[test]
    fn test_unsafe_write_path_system() {
        let safe_paths = make_safe_paths();
        let tool_call = serde_json::json!({
            "rawInput": {"file_path": "/etc/passwd"},
        });
        assert!(!is_safe_write_path(&tool_call, &safe_paths));
    }

    #[test]
    fn test_safe_write_path_from_title_fallback() {
        let safe_paths = make_safe_paths();
        let path = std::env::temp_dir().join("shader.glsl");
        let tool_call = serde_json::json!({
            "title": format!("Write {}", path.display())
        });
        assert!(is_safe_write_path(&tool_call, &safe_paths));
    }

    // SEC-001: the fs/write_text_file RPC route shares one policy with the
    // permission route through is_safe_write_target. Auto-approval covers
    // exactly the safe roots and nothing else.
    #[test]
    fn safe_write_target_covers_safe_roots_only() {
        let safe_paths = make_safe_paths();

        let tmp_target = std::env::temp_dir().join("par-term-sec001.txt");
        assert!(is_safe_write_target(
            &tmp_target.to_string_lossy(),
            &safe_paths
        ));
        let shader_target = safe_paths.shaders_dir.join("crt.glsl");
        assert!(is_safe_write_target(
            &shader_target.to_string_lossy(),
            &safe_paths
        ));
        let update_target = safe_paths.config_dir.join(".config-update.json");
        assert!(is_safe_write_target(
            &update_target.to_string_lossy(),
            &safe_paths
        ));

        for denied in [
            dirs::home_dir().expect("home dir").join(".gitconfig"),
            dirs::home_dir()
                .expect("home dir")
                .join(".cargo")
                .join("config.toml"),
            std::path::PathBuf::from("/etc/hosts"),
            std::path::PathBuf::from("relative/path.txt"),
        ] {
            assert!(
                !is_safe_write_target(&denied.to_string_lossy(), &safe_paths),
                "{} must not be auto-approved",
                denied.display()
            );
        }
    }

    // SEC-001: a path inside the config directory that is NOT the MCP
    // config-update handoff file is not auto-approved by the RPC route either.
    #[test]
    fn safe_write_target_rejects_config_dir_files() {
        let base = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).expect("tempdir");
        let config_dir = base.path().join("config");
        let shaders_dir = config_dir.join("shaders");
        std::fs::create_dir_all(&shaders_dir).expect("create shaders dir");
        let safe_paths = SafePaths {
            config_dir: config_dir.clone(),
            shaders_dir,
        };

        let yaml = config_dir.join("config.yaml");
        assert!(!is_safe_write_target(&yaml.to_string_lossy(), &safe_paths));
    }

    #[test]
    fn test_safe_write_path_no_path() {
        let safe_paths = make_safe_paths();
        let tool_call = serde_json::json!({
            "title": "Write"
        });
        assert!(!is_safe_write_path(&tool_call, &safe_paths));
    }

    #[test]
    fn test_unsafe_write_path_tmp_traversal() {
        let safe_paths = make_safe_paths();
        let tool_call = serde_json::json!({
            "rawInput": {"file_path": "/tmp/../etc/passwd"},
            "title": "Write /tmp/../etc/passwd"
        });
        assert!(!is_safe_write_path(&tool_call, &safe_paths));
    }

    #[cfg(unix)]
    #[test]
    fn test_unsafe_write_path_tmp_symlink_escape() {
        use std::os::unix::fs::symlink;

        let base = std::env::temp_dir().join(format!(
            "par-term-acp-permissions-symlink-tests-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock should be after epoch")
                .as_nanos()
        ));
        let safe_root = base.join("safe");
        let config_dir = base.join("config");
        std::fs::create_dir_all(&safe_root).expect("create safe root");
        std::fs::create_dir_all(&config_dir).expect("create config root");
        symlink("/etc", safe_root.join("escape")).expect("create symlink");

        let safe_paths = SafePaths {
            shaders_dir: safe_root.clone(),
            config_dir,
        };
        let escaped_path = safe_root.join("escape").join("leak.glsl");
        let tool_call = serde_json::json!({
            "rawInput": {"file_path": escaped_path.to_string_lossy()},
            "title": format!("Write {}", escaped_path.display())
        });

        assert!(!is_safe_write_path(&tool_call, &safe_paths));
    }
}
