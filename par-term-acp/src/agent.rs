//! Agent lifecycle manager for ACP (Agent Communication Protocol).
//!
//! Manages spawning an agent subprocess, performing the ACP handshake,
//! and spawning the background message-routing task.  Incoming message routing
//! has been extracted to [`super::message_handler`] to keep this module focused
//! on lifecycle concerns only.
//!
//! # Module layout
//!
//! - [`message_handler`](super::message_handler) — Background task routing incoming
//!   JSON-RPC messages to the UI channel.
//! - [`fs_tools`](super::fs_tools) — `fs/read_text_file`, `fs/write_text_file`,
//!   `fs/list_directory`, `fs/find` RPC handlers.
//! - [`permissions`](super::permissions) — Permission request dispatch, `SafePaths`,
//!   and the `is_safe_write_path` helper.
//! - [`session`](super::session) — Session-new parameter building helpers.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::Value;
use tokio::process::Command;
use tokio::sync::mpsc;

use super::agents::{AgentConfig, resolve_binary_in_path, resolve_shell_path};
use super::jsonrpc::JsonRpcClient;
use super::message_handler::handle_incoming_messages;
use super::permissions::SafePaths;
use super::protocol::{
    ClientCapabilities, ClientInfo, ContentBlock, InitializeParams, PermissionOption,
    PermissionOutcome, RequestPermissionResponse, SessionNewParams, SessionPromptParams,
    SessionResult, SessionUpdate,
};

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// Current connection status of an agent.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentStatus {
    /// Not connected to any agent process.
    Disconnected,
    /// Handshake in progress.
    Connecting,
    /// Successfully connected and session established.
    Connected,
    /// An error occurred during connection or communication.
    Error(String),
}

/// Messages sent from the agent manager to the UI layer.
#[derive(Debug)]
pub enum AgentMessage {
    /// The agent's connection status changed.
    StatusChanged(AgentStatus),
    /// A session update notification from the agent.
    SessionUpdate(SessionUpdate),
    /// The agent is requesting permission for a tool call.
    PermissionRequest {
        request_id: u64,
        tool_call: Value,
        options: Vec<PermissionOption>,
    },
    /// The agent asked par-term to write a file via `fs/write_text_file`
    /// outside the safe roots (SEC-001). The write handler is waiting on the
    /// user's decision; par-term performs the write and answers the agent's
    /// RPC itself, so the UI completes this through
    /// [`JsonRpcClient::complete_write_approval`] rather than by responding
    /// to the agent directly.
    WriteApproval {
        request_id: u64,
        path: String,
        content_len: usize,
        /// First 2 KiB of the content, so the user approves what is actually
        /// written and not just the target.
        preview: String,
    },
    /// The agent finished processing a prompt (flush pending text).
    PromptComplete,
    /// The agent has started processing a prompt (lock acquired, about to send).
    PromptStarted,
    /// The agent wants to update config settings.
    ConfigUpdate {
        updates: std::collections::HashMap<String, serde_json::Value>,
        reply: tokio::sync::oneshot::Sender<Result<(), String>>,
    },
    /// The ACP client is ready — carry the `Arc<JsonRpcClient>` so the UI
    /// can send responses without locking the agent mutex.
    ClientReady(Arc<JsonRpcClient>),
    /// A tool call was automatically approved (for UI feedback).
    AutoApproved(String),
}

// ---------------------------------------------------------------------------
// Agent
// ---------------------------------------------------------------------------

/// True if an env-var name is a dynamic-linker injection vector (SEC-004).
///
/// `LD_PRELOAD`, `LD_AUDIT`, `LD_LIBRARY_PATH`, and the `DYLD_*` family on
/// macOS let a third-party agent TOML inject a dylib into every subprocess
/// the agent spawns. Any key whose upper-cased name starts with `LD_` or
/// `DYLD_` is rejected before `Command::envs` is called.
fn is_dynamic_linker_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    upper.starts_with("LD_") || upper.starts_with("DYLD_")
}

/// Manages the lifecycle of an ACP agent subprocess.
pub struct Agent {
    /// The agent's configuration (from TOML discovery).
    pub config: AgentConfig,
    /// Current connection status.
    pub status: AgentStatus,
    /// The active session id, if connected.
    pub session_id: Option<String>,
    /// The spawned child process.
    child: Option<tokio::process::Child>,
    /// JSON-RPC client for communication with the agent.
    pub client: Option<Arc<JsonRpcClient>>,
    /// Channel to send messages to the UI.
    ui_tx: mpsc::UnboundedSender<AgentMessage>,
    /// Whether to automatically approve permission requests (shared with message handler).
    pub auto_approve: Arc<AtomicBool>,
    /// Paths considered safe for auto-approving writes.
    safe_paths: SafePaths,
    /// Path to the binary to use for MCP server (par-term executable).
    mcp_server_bin: PathBuf,
    /// How long to wait for the agent's `initialize` answer before failing
    /// the connect phase (PT-002). Settable so the harness can bound the
    /// connect phase with its own `--timeout-seconds` budget.
    pub initialize_timeout: std::time::Duration,
}

impl Agent {
    /// Create a new agent manager in the [`AgentStatus::Disconnected`] state.
    ///
    /// # Arguments
    /// * `config` - The agent configuration from TOML discovery.
    /// * `ui_tx` - Channel to send messages to the UI layer.
    /// * `safe_paths` - Directories considered safe for agent writes.
    /// * `mcp_server_bin` - Path to the par-term binary for MCP server.
    pub fn new(
        config: AgentConfig,
        ui_tx: mpsc::UnboundedSender<AgentMessage>,
        safe_paths: SafePaths,
        mcp_server_bin: PathBuf,
    ) -> Self {
        Self {
            config,
            status: AgentStatus::Disconnected,
            session_id: None,
            child: None,
            client: None,
            ui_tx,
            auto_approve: Arc::new(AtomicBool::new(false)),
            safe_paths,
            mcp_server_bin,
            initialize_timeout: std::time::Duration::from_secs(30),
        }
    }

    /// Spawn the agent subprocess, perform the ACP handshake, and establish a
    /// session.
    ///
    /// On success the agent transitions to [`AgentStatus::Connected`] and a
    /// background task is spawned to route incoming messages to the UI channel.
    pub async fn connect(
        &mut self,
        cwd: &str,
        capabilities: ClientCapabilities,
        extra_roots: &[String],
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Resolve the run command for the current platform.
        let base_run_command_template = self
            .config
            .run_command_for_platform()
            .ok_or("No run command for current platform")?
            .to_string();
        let run_command_template = super::session::adapt_run_command_for_extra_roots(
            &self.config,
            &base_run_command_template,
            extra_roots,
        );

        self.set_status(AgentStatus::Connecting);

        // Resolve the full PATH from the user's interactive login shell.
        //
        // When par-term is launched as a macOS app bundle (Finder/Dock/
        // Spotlight) the process inherits a minimal environment — tools
        // installed via nvm, homebrew, etc. won't be in PATH.  We spawn a
        // quick `$SHELL -lic 'printf "%s" "$PATH"'` to discover the PATH
        // the user would have in an interactive terminal, then pass that to
        // the agent child process.  This also covers shebangs like
        // `#!/usr/bin/env node` that need the runtime binary in PATH.
        let shell_path = resolve_shell_path();
        let run_command = if resolve_binary_in_path(&run_command_template).is_none() {
            // Binary not in process PATH — try resolving with shell PATH.
            if let Some(ref sp) = shell_path {
                let mut tokens = run_command_template.split_whitespace();
                if let Some(binary) = tokens.next() {
                    if let Some(abs) = super::agents::resolve_binary_in_path_str(binary, sp) {
                        log::info!("ACP: resolved '{binary}' to '{}'", abs.display());
                        let rest: String = tokens.collect::<Vec<_>>().join(" ");
                        if rest.is_empty() {
                            abs.to_string_lossy().to_string()
                        } else {
                            format!("{} {rest}", abs.to_string_lossy())
                        }
                    } else {
                        run_command_template.clone()
                    }
                } else {
                    run_command_template.clone()
                }
            } else {
                run_command_template.clone()
            }
        } else {
            run_command_template.clone()
        };

        // SEC-005: Use direct process spawning when possible to reduce shell
        // attack surface.
        //
        // We split the resolved `run_command` into tokens with shell-word
        // parsing.  If the command contains shell metacharacters (pipes,
        // redirections, variable references, etc.) we fall back to the login
        // shell so those features work correctly.  Otherwise we spawn the
        // binary directly, passing arguments as discrete argv entries — this
        // prevents argument injection through the shell interpreter.
        //
        // The resolved shell PATH is injected via `cmd.env("PATH", ...)` in
        // both paths so that nvm/homebrew/etc. binaries are found regardless
        // of whether we use the shell.

        /// Return true if `s` contains shell metacharacters that require a
        /// shell to interpret correctly.
        fn has_shell_metacharacters(s: &str) -> bool {
            s.chars().any(|c| {
                matches!(
                    c,
                    '|' | '&' | ';' | '$' | '`' | '(' | ')' | '>' | '<' | '!' | '{' | '}'
                )
            })
        }

        let mut cmd;
        let use_direct_spawn = !has_shell_metacharacters(&run_command);

        if use_direct_spawn {
            // Parse into binary + args so each argument is passed as a
            // discrete argv entry (no shell interpolation possible).
            let tokens =
                shell_words::split(&run_command).unwrap_or_else(|_| vec![run_command.clone()]);
            let (binary, args) = if tokens.is_empty() {
                (run_command.clone(), vec![])
            } else {
                (tokens[0].clone(), tokens[1..].to_vec())
            };
            log::info!(
                "ACP: spawning agent '{}' directly: {:?} {:?} in cwd={cwd}",
                self.config.identity,
                binary,
                args,
            );
            cmd = Command::new(&binary);
            cmd.args(&args);
        } else {
            // Fall back to login shell for commands that use shell features.
            // We intentionally do NOT use interactive mode (-i) because it
            // causes the shell to emit terminal control sequences (e.g.
            // [?1034h) to stdout, which corrupts the JSON-RPC stream.

            // SEC-013: Validate the SHELL environment variable before using it
            // to spawn a process. An attacker who can control the environment
            // (e.g., via a crafted .env file) could set SHELL to an arbitrary
            // binary. We require:
            //   1. The value is an absolute path (starts with '/').
            //   2. The basename is one of the well-known POSIX shells.
            // If validation fails we fall back to /bin/sh.
            const KNOWN_SHELLS: &[&str] =
                &["sh", "bash", "zsh", "fish", "dash", "ksh", "tcsh", "csh"];

            let shell = {
                let raw = std::env::var("SHELL").unwrap_or_default();
                let valid = !raw.is_empty()
                    && raw.starts_with('/')
                    && std::path::Path::new(&raw)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|name| KNOWN_SHELLS.contains(&name))
                        .unwrap_or(false);
                if valid {
                    raw
                } else {
                    if !raw.is_empty() {
                        log::warn!(
                            "ACP: SHELL env var '{}' is not an absolute path to a known shell; \
                             falling back to /bin/sh",
                            raw
                        );
                    }
                    "/bin/sh".to_string()
                }
            };

            // SEC-005: Shell fallback mode — agent TOML files are a trust boundary.
            //
            // When an agent's run_command contains shell metacharacters (pipes,
            // redirections, variable references, etc.) we fall back to spawning
            // through `$SHELL -lc <command>`. The entire `run_command` string is
            // passed to the shell as a single argument with full shell evaluation.
            // This means a malicious or compromised agent TOML file could execute
            // arbitrary commands — there is no sandboxing or escaping applied.
            //
            // Agent TOML files are discovered on disk and therefore constitute a
            // **trust boundary**. Only install agents from sources you trust.
            log::warn!(
                "ACP: agent '{}' using shell fallback mode (SHELL -lc). \
                 Agent TOML files are a trust boundary — only install agents from \
                 trusted sources. command='{}'",
                self.config.identity,
                run_command,
            );
            cmd = Command::new(&shell);
            cmd.arg("-lc").arg(&run_command);
        }

        cmd.current_dir(cwd)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());

        // Inject the richer PATH from the login shell so that shebangs
        // (#!/usr/bin/env node) and other runtime deps are found in both
        // spawn modes.
        if let Some(ref sp) = shell_path {
            cmd.env("PATH", sp);
        }
        // SEC-004: filter out dynamic-linker env keys before applying the
        // agent TOML `[env]` table. Without this gate, a third-party agent
        // TOML can set `LD_PRELOAD` / `DYLD_INSERT_LIBRARIES` and inject a
        // dylib into every subprocess the agent spawns. We drop any key whose
        // upper-cased name starts with `LD_` or `DYLD_` and log what was
        // dropped so the user can see the attempt in the log.
        let dropped_env: Vec<String> = self
            .config
            .env
            .keys()
            .filter(|k| is_dynamic_linker_env_key(k))
            .cloned()
            .collect();
        if !dropped_env.is_empty() {
            log::warn!(
                "ACP: agent '{}' TOML [env] contained dynamic-linker keys {:?}; \
                 dropping (SEC-004). Agent TOML files are a trust boundary — \
                 only install agents from trusted sources.",
                self.config.identity,
                dropped_env
            );
        }
        for (key, value) in self.config.env.iter() {
            if !is_dynamic_linker_env_key(key) {
                cmd.env(key, value);
            }
        }

        // Ensure the agent doesn't think it's running inside another Claude
        // Code session (which would block session creation).
        cmd.env_remove("CLAUDECODE");

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(e) => {
                let msg = format!("Failed to spawn agent: {e}");
                self.set_status(AgentStatus::Error(msg.clone()));
                return Err(msg.into());
            }
        };

        let stdin = child.stdin.take().ok_or("Failed to capture agent stdin")?;
        let stdout = child
            .stdout
            .take()
            .ok_or("Failed to capture agent stdout")?;

        // Log stderr in the background (matches Zed's pattern).
        if let Some(stderr) = child.stderr.take() {
            let identity = self.config.identity.clone();
            tokio::spawn(async move {
                use tokio::io::AsyncBufReadExt;
                let mut reader = tokio::io::BufReader::new(stderr);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line).await {
                        Ok(0) => break,
                        Ok(_) => {
                            let trimmed = line.trim();
                            if !trimmed.is_empty() {
                                log::warn!("ACP agent [{identity}] stderr: {trimmed}");
                            }
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        // Create the JSON-RPC client.
        let mut rpc_client = JsonRpcClient::new(stdin, stdout);
        let incoming_rx = rpc_client
            .take_incoming()
            .ok_or("Failed to take incoming channel")?;
        let client = Arc::new(rpc_client);

        // --- ACP Handshake (with timeout) ---

        // 1. Send `initialize` with par-term client info.
        let init_params = InitializeParams {
            protocol_version: 1,
            client_capabilities: capabilities,
            client_info: ClientInfo {
                name: "par-term".to_string(),
                title: "Par Term".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
            },
        };
        log::info!("ACP: sending initialize request");
        let init_response = match tokio::time::timeout(
            self.initialize_timeout,
            client.request("initialize", Some(serde_json::to_value(&init_params)?)),
        )
        .await
        {
            Ok(Ok(resp)) => resp,
            Ok(Err(e)) => {
                let msg = format!("Initialize request failed: {e}");
                self.set_status(AgentStatus::Error(msg.clone()));
                let _ = child.kill().await;
                return Err(msg.into());
            }
            Err(_) => {
                let msg = format!(
                    "Agent initialize timed out after {}s (agent never answered). \
                     Is the agent installed?",
                    self.initialize_timeout.as_secs()
                );
                self.set_status(AgentStatus::Error(msg.clone()));
                let _ = child.kill().await;
                return Err(msg.into());
            }
        };
        if let Some(err) = init_response.error {
            let msg = format!("Initialize failed: {err}");
            self.set_status(AgentStatus::Error(msg.clone()));
            let _ = child.kill().await;
            return Err(msg.into());
        }

        // PT-011: validate the agent's `initialize` answer against the
        // protocol version the client offered (1). Any other value — wrong
        // integer, non-integer, or missing — is a negotiation failure.
        let init_result = init_response.result.unwrap_or(serde_json::Value::Null);
        let offered = 1u64;
        let version_err = match init_result.get("protocolVersion") {
            None => Some(format!(
                "Protocol version negotiation failed: agent answered no \
                 protocolVersion (client offered {offered})"
            )),
            Some(v) => match v.as_u64() {
                None => Some(format!(
                    "Protocol version negotiation failed: agent answered \
                     non-integer protocolVersion {v} (client offered {offered})"
                )),
                Some(n) if n != offered => Some(format!(
                    "Protocol version negotiation failed: agent answered \
                     protocolVersion {n}, client offered {offered}"
                )),
                Some(_) => None,
            },
        };
        if let Some(msg) = version_err {
            self.set_status(AgentStatus::Error(msg.clone()));
            let _ = child.kill().await;
            return Err(msg.into());
        }
        log::info!("ACP: initialize succeeded");

        // 2. Send `session/new` to create a session.
        //
        // Use helpers from `session` module to build the MCP server descriptor
        // and optional Claude-wrapper metadata.
        let mcp_server = super::session::build_mcp_server_descriptor(
            &self.safe_paths.config_dir,
            &self.config,
            &self.mcp_server_bin,
        );
        let session_meta =
            super::session::build_session_meta(&self.config, &run_command_template, extra_roots);

        let session_params = SessionNewParams {
            cwd: cwd.to_string(),
            mcp_servers: Some(vec![mcp_server]),
            meta: session_meta,
        };
        log::info!(
            "ACP: sending session/new (cwd={cwd}, mcp_server_bin={})",
            self.mcp_server_bin.display()
        );
        // Session creation can take a while — the agent may need to start MCP
        // servers, load CLAUDE.md, and initialize its workspace.
        const SESSION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
        let session_response = match tokio::time::timeout(
            SESSION_TIMEOUT,
            client.request("session/new", Some(serde_json::to_value(&session_params)?)),
        )
        .await
        {
            Ok(Ok(resp)) => resp,
            Ok(Err(e)) => {
                let msg = format!("Session creation request failed: {e}");
                self.set_status(AgentStatus::Error(msg.clone()));
                let _ = child.kill().await;
                return Err(msg.into());
            }
            Err(_) => {
                let msg = "Agent handshake timed out (session/new)".to_string();
                self.set_status(AgentStatus::Error(msg.clone()));
                let _ = child.kill().await;
                return Err(msg.into());
            }
        };
        if let Some(err) = session_response.error {
            let msg = format!("Session creation failed: {err}");
            self.set_status(AgentStatus::Error(msg.clone()));
            let _ = child.kill().await;
            return Err(msg.into());
        }

        let session_result: SessionResult = serde_json::from_value(
            session_response
                .result
                .ok_or("Missing result in session/new response")?,
        )?;

        // 3. Store state and transition to Connected.
        self.session_id = Some(session_result.session_id.clone());
        self.child = Some(child);
        self.client = Some(Arc::clone(&client));
        self.set_status(AgentStatus::Connected);
        log::info!("ACP: connected, session_id={}", session_result.session_id);

        // 4. Spawn the message handler task.
        let ui_tx = self.ui_tx.clone();
        let handler_client = Arc::clone(&client);
        let auto_approve = Arc::clone(&self.auto_approve);
        let safe_paths = self.safe_paths.clone();
        tokio::spawn(async move {
            handle_incoming_messages(incoming_rx, handler_client, ui_tx, auto_approve, safe_paths)
                .await;
        });

        Ok(())
    }

    /// Disconnect from the agent, killing the subprocess and clearing state.
    pub async fn disconnect(&mut self) {
        if let Some(ref mut child) = self.child {
            let _ = child.kill().await;
        }
        self.child = None;
        self.client = None;
        self.session_id = None;
        self.set_status(AgentStatus::Disconnected);
    }

    /// True when the agent child process has already exited (PT-003).
    ///
    /// The harness main loop uses this to skip the idle timeout after the
    /// agent died: a failed prompt RPC with a dead child must end the run
    /// immediately instead of waiting out the idle window.
    pub fn child_has_exited(&mut self) -> bool {
        match self.child.as_mut() {
            Some(child) => child
                .try_wait()
                .map(|status| status.is_some())
                .unwrap_or(false),
            None => false,
        }
    }

    /// Send a prompt to the agent's active session.
    pub async fn send_prompt(
        &self,
        content: Vec<ContentBlock>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let client = self.client.as_ref().ok_or("Not connected")?;
        let session_id = self.session_id.as_ref().ok_or("No active session")?;

        let params = SessionPromptParams {
            session_id: session_id.clone(),
            prompt: content,
        };
        let response = client
            .request("session/prompt", Some(serde_json::to_value(&params)?))
            .await?;
        if let Some(err) = response.error {
            return Err(format!("Prompt failed: {err}").into());
        }
        Ok(())
    }

    /// Set the agent's session interaction mode.
    ///
    /// Valid modes: `"default"`, `"acceptEdits"`, `"bypassPermissions"`,
    /// `"dontAsk"`, `"plan"`.
    pub async fn set_mode(
        &self,
        mode_id: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let client = self.client.as_ref().ok_or("Not connected")?;
        let session_id = self.session_id.as_ref().ok_or("No active session")?;

        let response = client
            .request(
                "session/setMode",
                Some(serde_json::json!({
                    "sessionId": session_id,
                    "modeId": mode_id,
                })),
            )
            .await?;
        if let Some(err) = response.error {
            return Err(format!("setMode failed: {err}").into());
        }
        Ok(())
    }

    /// Cancel the current prompt execution.
    pub async fn cancel(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let client = self.client.as_ref().ok_or("Not connected")?;
        let session_id = self.session_id.as_ref().ok_or("No active session")?;

        client
            .notify(
                "session/cancel",
                Some(serde_json::json!({ "sessionId": session_id })),
            )
            .await?;
        Ok(())
    }

    /// Respond to a permission request from the agent.
    pub async fn respond_permission(
        &self,
        request_id: u64,
        option_id: &str,
        cancelled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let client = self.client.as_ref().ok_or("Not connected")?;

        let outcome = if cancelled {
            PermissionOutcome {
                outcome: "cancelled".to_string(),
                option_id: None,
            }
        } else {
            PermissionOutcome {
                outcome: "selected".to_string(),
                option_id: Some(option_id.to_string()),
            }
        };

        let result = RequestPermissionResponse { outcome };
        client
            .respond(request_id, Some(serde_json::to_value(&result)?), None)
            .await?;
        Ok(())
    }

    /// Deliver the user's decision on a pending par-term-executed
    /// `fs/write_text_file` approval (SEC-001).
    ///
    /// Returns `true` when `request_id` was a pending write approval. The
    /// write handler responds to the agent's RPC itself, so the caller must
    /// not also send a permission response for this id.
    pub fn complete_write_approval(&self, request_id: u64, approved: bool) -> bool {
        let Some(client) = &self.client else {
            return false;
        };
        client.complete_write_approval(request_id, approved)
    }

    /// Update the agent's status and notify the UI.
    fn set_status(&mut self, status: AgentStatus) {
        self.status = status.clone();
        let _ = self.ui_tx.send(AgentMessage::StatusChanged(status));
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        // Best-effort kill of the child process.
        if let Some(ref mut child) = self.child {
            let _ = child.start_kill();
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FsCapabilities;
    use std::collections::HashMap;
    use std::sync::atomic::Ordering;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_test_config() -> AgentConfig {
        AgentConfig {
            identity: "test.agent".to_string(),
            name: "Test Agent".to_string(),
            short_name: "test".to_string(),
            protocol: "acp".to_string(),
            r#type: "coding".to_string(),
            active: Some(true),
            run_command: {
                let mut m = HashMap::new();
                m.insert("*".to_string(), "echo test".to_string());
                m
            },
            env: HashMap::new(),
            install_command: None,
            actions: HashMap::new(),
            connector_installed: false,
        }
    }

    fn make_safe_paths() -> SafePaths {
        let base = std::env::temp_dir().join(format!(
            "par-term-acp-agent-tests-{}-{}",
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
    fn test_agent_new_disconnected() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let agent = Agent::new(
            make_test_config(),
            tx,
            make_safe_paths(),
            std::path::PathBuf::from("par-term"),
        );
        assert!(matches!(agent.status, AgentStatus::Disconnected));
        assert!(agent.session_id.is_none());
        assert!(agent.client.is_none());
        assert!(agent.child.is_none());
        assert!(!agent.auto_approve.load(Ordering::Relaxed));
    }

    #[test]
    fn test_agent_status_variants() {
        let status = AgentStatus::Disconnected;
        assert!(matches!(status, AgentStatus::Disconnected));

        let status = AgentStatus::Connecting;
        assert!(matches!(status, AgentStatus::Connecting));

        let status = AgentStatus::Connected;
        assert!(matches!(status, AgentStatus::Connected));

        let status = AgentStatus::Error("test error".to_string());
        assert!(matches!(status, AgentStatus::Error(_)));
    }

    #[test]
    fn test_set_status_sends_message() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut agent = Agent::new(
            make_test_config(),
            tx,
            make_safe_paths(),
            std::path::PathBuf::from("par-term"),
        );

        agent.set_status(AgentStatus::Connecting);
        assert!(matches!(agent.status, AgentStatus::Connecting));

        let msg = rx.try_recv().unwrap();
        assert!(matches!(
            msg,
            AgentMessage::StatusChanged(AgentStatus::Connecting)
        ));
    }

    #[tokio::test]
    async fn test_disconnect_clears_state() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut agent = Agent::new(
            make_test_config(),
            tx,
            make_safe_paths(),
            std::path::PathBuf::from("par-term"),
        );

        // Simulate some connected state.
        agent.session_id = Some("test-session".to_string());
        agent.status = AgentStatus::Connected;

        agent.disconnect().await;

        assert!(matches!(agent.status, AgentStatus::Disconnected));
        assert!(agent.session_id.is_none());
        assert!(agent.client.is_none());
        assert!(agent.child.is_none());
    }

    #[tokio::test]
    async fn test_send_prompt_not_connected() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let agent = Agent::new(
            make_test_config(),
            tx,
            make_safe_paths(),
            std::path::PathBuf::from("par-term"),
        );

        let result = agent
            .send_prompt(vec![ContentBlock::Text {
                text: "Hello".to_string(),
            }])
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_cancel_not_connected() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let agent = Agent::new(
            make_test_config(),
            tx,
            make_safe_paths(),
            std::path::PathBuf::from("par-term"),
        );

        let result = agent.cancel().await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_respond_permission_not_connected() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let agent = Agent::new(
            make_test_config(),
            tx,
            make_safe_paths(),
            std::path::Path::new("par-term").to_path_buf(),
        );
        let result = agent.respond_permission(1, "allow", false).await;
        assert!(result.is_err());
    }

    // -------------------------------------------------------------------
    // PT-002 / PT-003 / PT-011: subprocess regression tests (unix-only;
    // python3 is required on macOS and Linux CI runners).
    // -------------------------------------------------------------------

    /// A tiny ACP agent stub. `{MODE}` selects behaviour: `silent` never
    /// answers initialize; `bad_version999` answers with protocolVersion
    /// 999; `die_after_session` answers initialize + session/new then
    /// os._exit(0); `ok` answers everything normally.
    #[cfg(unix)]
    const STUB_PY: &str = r#"import json, os, sys
mode = "{MODE}"; sid = "stub-1"
def out(o): sys.stdout.write(json.dumps(o)+"\n"); sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    req = json.loads(line); rid, m = req.get("id"), req.get("method", "")
    if m == "initialize":
        if mode == "silent": continue
        v = 999 if mode == "bad_version999" else 1
        out({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion": v, "agentCapabilities":{}}})
    elif m == "session/new":
        out({"jsonrpc":"2.0","id":rid,"result":{"sessionId":sid}})
        if mode == "die_after_session": sys.stdout.flush(); os._exit(0)
    elif m == "session/prompt":
        out({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"stub says hi"}}}})
        out({"jsonrpc":"2.0","id":rid,"result":{"stopReason":"end_turn"}}
)"#;

    #[cfg(unix)]
    fn stub_config(mode: &str, script_path: &std::path::Path) -> AgentConfig {
        let mut run_command = HashMap::new();
        run_command.insert(
            "*".to_string(),
            format!("python3 {}", script_path.display()),
        );
        let mut env = HashMap::new();
        env.insert("STUB_MODE".to_string(), mode.to_string());
        AgentConfig {
            identity: "stub.agent".to_string(),
            name: "Stub".to_string(),
            short_name: "stub".to_string(),
            protocol: "acp".to_string(),
            r#type: "coding".to_string(),
            active: Some(true),
            run_command,
            env,
            install_command: None,
            actions: HashMap::new(),
            connector_installed: false,
        }
    }

    /// Return true when `python3 --version` succeeds.
    #[cfg(unix)]
    fn python3_available() -> bool {
        std::process::Command::new("python3")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    #[cfg(unix)]
    fn make_stub_script(mode: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let script = dir.path().join("stub.py");
        std::fs::write(&script, STUB_PY.replace("{MODE}", mode)).expect("write stub");
        (dir, script)
    }

    /// PT-002: an agent that never answers initialize must fail connect
    /// within the configured initialize_timeout, not hang forever.
    #[tokio::test]
    #[cfg(unix)]
    async fn pt002_silent_agent_initialize_times_out() {
        if !python3_available() {
            return;
        }
        let (script_dir, script) = make_stub_script("silent");
        let cwd = script_dir.path().to_path_buf();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut agent = Agent::new(
            stub_config("silent", &script),
            tx,
            make_safe_paths(),
            std::path::Path::new("par-term").to_path_buf(),
        );
        agent.initialize_timeout = std::time::Duration::from_millis(600);

        let started = std::time::Instant::now();
        let result = agent
            .connect(
                &cwd.to_string_lossy(),
                ClientCapabilities {
                    fs: FsCapabilities {
                        read_text_file: true,
                        write_text_file: true,
                        list_directory: true,
                        find: true,
                    },
                    terminal: false,
                    config: true,
                },
                &[],
            )
            .await;
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(10),
            "connect must be bounded, took {elapsed:?}"
        );
        let err = result.expect_err("silent agent must fail connect");
        assert!(err.to_string().contains("timed out"), "err: {err}");
        assert!(matches!(agent.status, AgentStatus::Error(_)));
    }

    /// PT-003: after the agent child dies, child_has_exited() must report
    /// the death so the harness loop can skip the idle wait.
    #[tokio::test]
    #[cfg(unix)]
    async fn pt003_child_has_exited_true_after_agent_death() {
        if !python3_available() {
            return;
        }
        let (script_dir, script) = make_stub_script("die_after_session");
        let cwd = script_dir.path().to_path_buf();
        let (tx, _rx) = mpsc::unbounded_channel();
        let make_agent = |tx: &mpsc::UnboundedSender<AgentMessage>| {
            Agent::new(
                stub_config("die_after_session", &script),
                tx.clone(),
                make_safe_paths(),
                std::path::Path::new("par-term").to_path_buf(),
            )
        };
        let mut agent = make_agent(&tx);
        agent.initialize_timeout = std::time::Duration::from_secs(5);

        // Retry connect a few times: the stub exits right after answering
        // session/new, so a slow attempt can hit the EOF error instead.
        let mut connected = false;
        for _ in 0..3 {
            if agent
                .connect(
                    &cwd.to_string_lossy(),
                    ClientCapabilities {
                        fs: FsCapabilities {
                            read_text_file: true,
                            write_text_file: true,
                            list_directory: true,
                            find: true,
                        },
                        terminal: false,
                        config: true,
                    },
                    &[],
                )
                .await
                .is_ok()
            {
                connected = true;
                break;
            }
            agent = make_agent(&tx);
        }
        assert!(connected, "connect with die_after_session stub failed");

        // Poll for the death to surface in try_wait.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut exited = false;
        while std::time::Instant::now() < deadline {
            if agent.child_has_exited() {
                exited = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(exited, "child_has_exited must become true after death");
    }

    /// PT-011: an agent answering protocolVersion 999 must be rejected.
    #[tokio::test]
    #[cfg(unix)]
    async fn pt011_bad_protocol_version_rejected() {
        if !python3_available() {
            return;
        }
        let (script_dir, script) = make_stub_script("bad_version999");
        let cwd = script_dir.path().to_path_buf();
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut agent = Agent::new(
            stub_config("bad_version999", &script),
            tx,
            make_safe_paths(),
            std::path::Path::new("par-term").to_path_buf(),
        );
        agent.initialize_timeout = std::time::Duration::from_secs(5);

        let result = agent
            .connect(
                &cwd.to_string_lossy(),
                ClientCapabilities {
                    fs: FsCapabilities {
                        read_text_file: true,
                        write_text_file: true,
                        list_directory: true,
                        find: true,
                    },
                    terminal: false,
                    config: true,
                },
                &[],
            )
            .await;
        let err = result.expect_err("protocolVersion 999 must be rejected");
        let msg = err.to_string();
        assert!(
            msg.contains("Protocol version negotiation failed"),
            "err: {msg}"
        );
        assert!(msg.contains("999"), "err must name received version: {msg}");
        assert!(
            msg.contains("offered 1"),
            "err must name offered version: {msg}"
        );
    }
}
