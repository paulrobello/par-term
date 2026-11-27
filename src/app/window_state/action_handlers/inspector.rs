//! AI Inspector panel action handlers.
//!
//! Contains [`WindowState::handle_inspector_action_after_render`], dispatching
//! all [`InspectorAction`] variants produced during egui rendering.

use crate::LogErr;
use crate::ai_inspector::chat::ChatMessage;
use crate::ai_inspector::panel::InspectorAction;
use crate::app::window_state::WindowState;
use par_term_acp::{AgentMessage, AgentStatus};
use par_term_config::AssistantInputHistoryMode;

impl WindowState {
    /// Handle AI Inspector panel actions collected during egui rendering.
    pub(crate) fn handle_inspector_action_after_render(
        &mut self,
        action: crate::ai_inspector::panel::InspectorAction,
    ) {
        // Handle AI Inspector actions collected during egui rendering
        match action {
            InspectorAction::Close => {
                self.overlay_ui.ai_inspector.open = false;
                self.sync_ai_inspector_width();
            }
            InspectorAction::CopyJson(json) => {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    let _ = clipboard.set_text(json);
                }
            }
            InspectorAction::SaveToFile(json) => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(format!(
                        "par-term-snapshot-{}.json",
                        jiff::ZonedDateTime::now().strftime("%Y-%m-%d-%H%M%S")
                    ))
                    .add_filter("JSON", &["json"])
                    .save_file()
                {
                    std::fs::write(path, json).warn_on_err("inspector JSON export");
                }
            }
            InspectorAction::WriteToTerminal(cmd) => {
                self.with_active_tab(|tab| {
                    // A mux tab's `tab.terminal` is a hidden login shell —
                    // route the daemon pane first.
                    if !self.route_mux_tab_write(tab, cmd.as_bytes())
                        && let Ok(term) = tab.terminal.try_read()
                        && let Err(e) = term.write(cmd.as_bytes())
                    {
                        crate::debug_error!(
                            "AI_INSPECTOR",
                            "PTY write failed (write-to-terminal): {e}"
                        );
                    }
                });
            }
            InspectorAction::RunCommandAndNotify(cmd) => {
                // Write command + Enter to terminal
                self.with_active_tab(|tab| {
                    // A mux tab's `tab.terminal` is a hidden login shell —
                    // route the daemon pane first.
                    if !self.route_mux_tab_write(tab, format!("{cmd}\n").as_bytes())
                        && let Ok(term) = tab.terminal.try_read()
                        && let Err(e) = term.write(format!("{cmd}\n").as_bytes())
                    {
                        crate::debug_error!(
                            "AI_INSPECTOR",
                            "PTY write failed (run-and-notify): {e}"
                        );
                    }
                });
                // Record command count before execution so we can detect completion.
                // Read seam: in a mux tab the command lands in the daemon
                // pane, so the baseline and the poll must watch the focused
                // mirror — `tab.terminal` is the hidden local shell whose
                // history never sees it.
                let history_len = self
                    .tab_manager
                    .active_tab()
                    .and_then(|tab| {
                        tab.try_with_read_terminal(|term| term.core_command_history().len())
                    })
                    .unwrap_or(0);
                // Spawn a task that polls for command completion and notifies the agent
                if let Some(agent) = &self.agent_state.agent {
                    let agent = agent.clone();
                    let tx = self.agent_state.agent_tx.clone();
                    let terminal = self
                        .tab_manager
                        .active_tab()
                        .map(|tab| tab.read_terminal_handle());
                    let cmd_for_msg = cmd.clone();
                    self.runtime.spawn(async move {
                        let exit_code = poll_command_exit(terminal, history_len, 300).await;
                        // Send feedback to agent
                        let exit_str = exit_code
                            .map(|c| format!("exit code {c}"))
                            .unwrap_or_else(|| "unknown exit code".to_string());
                        let feedback = format!(
                            "[System: The user executed `{cmd_for_msg}` in their terminal ({exit_str}). \
                             The output is available through the normal terminal capture.]"
                        );
                        let content = vec![par_term_acp::ContentBlock::Text {
                            text: feedback,
                        }];
                        let agent = agent.lock().await;
                        let _ = agent.send_prompt(content).await;
                        if let Some(tx) = tx {
                            let _ = tx.send(par_term_acp::AgentMessage::PromptComplete);
                        }
                    });
                }
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::ConnectAgent(identity) => {
                self.connect_agent(&identity);
            }
            InspectorAction::DisconnectAgent => {
                if let Some(agent) = self.agent_state.agent.take() {
                    self.runtime.spawn(async move {
                        let mut agent = agent.lock().await;
                        agent.disconnect().await;
                    });
                }
                self.agent_state.agent_rx = None;
                self.agent_state.agent_tx = None;
                self.agent_state.agent_client = None;
                self.overlay_ui.ai_inspector.connected_agent_name = None;
                self.overlay_ui.ai_inspector.connected_agent_identity = None;
                self.overlay_ui.ai_inspector.connected_agent_project_root = None;
                self.overlay_ui.ai_inspector.connected_agent_cwd = None;
                // Abort any queued send tasks.
                for handle in self.agent_state.pending_send_handles.drain(..) {
                    handle.abort();
                }
                self.overlay_ui.ai_inspector.agent_status = AgentStatus::Disconnected;
                self.agent_state.pending_agent_context_replay = None;
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::RevokeAlwaysAllowSelections => {
                if let Some(identity) = self
                    .overlay_ui
                    .ai_inspector
                    .connected_agent_identity
                    .clone()
                {
                    // Cancel any queued prompts before replacing the session.
                    for handle in self.agent_state.pending_send_handles.drain(..) {
                        handle.abort();
                    }
                    self.overlay_ui.ai_inspector.chat.add_system_message(
                        "Resetting agent session to revoke all \"Always allow\" permissions. Local chat context will be replayed on your next prompt (best effort)."
                            .to_string(),
                    );
                    self.connect_agent(&identity);
                } else {
                    self.overlay_ui.ai_inspector.chat.add_system_message(
                        "Cannot reset permissions: no connected agent identity.".to_string(),
                    );
                }
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::LoadPrompt(text) => {
                self.overlay_ui.ai_inspector.chat.input = text;
                self.overlay_ui
                    .ai_inspector
                    .chat
                    .reset_input_history_navigation();
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::SendPrompt(text) => {
                // Reset one-shot local backend recovery for each user prompt.
                self.agent_state.agent_skill_failure_detected = false;
                self.agent_state.agent_skill_recovery_attempts = 0;
                self.overlay_ui
                    .ai_inspector
                    .chat
                    .record_user_input_history(&text);
                if self
                    .config
                    .load()
                    .ai_inspector
                    .ai_inspector_input_history_mode
                    == AssistantInputHistoryMode::Persist
                {
                    match par_term_config::load_assistant_input_history() {
                        Ok(persisted_entries) => {
                            let merged_entries = par_term_config::merge_assistant_input_history(
                                self.overlay_ui.ai_inspector.chat.input_history_entries(),
                                &persisted_entries,
                            );
                            self.overlay_ui
                                .ai_inspector
                                .chat
                                .set_input_history(merged_entries);
                        }
                        Err(error) => {
                            log::warn!(
                                "Assistant input history: failed to load before save: {error}"
                            );
                        }
                    }
                    if let Err(error) = par_term_config::save_assistant_input_history(
                        self.overlay_ui.ai_inspector.chat.input_history_entries(),
                    ) {
                        log::warn!("Assistant input history: failed to save: {error}");
                    }
                }
                self.overlay_ui
                    .ai_inspector
                    .chat
                    .add_user_message(text.clone());
                self.overlay_ui.ai_inspector.chat.streaming = true;
                if let Some(agent) = &self.agent_state.agent {
                    let agent = agent.clone();
                    // Build structured prompt blocks so system/context/user roles
                    // stay explicit and stable on every turn.
                    let mut content: Vec<par_term_acp::ContentBlock> =
                        vec![par_term_acp::ContentBlock::Text {
                            text: format!(
                                "{}[End system instructions]",
                                crate::ai_inspector::chat::AGENT_SYSTEM_GUIDANCE
                            ),
                        }];

                    // Inject terminal access context so the agent knows code-block
                    // commands are auto-executed when this capability is enabled.
                    if self
                        .config
                        .load()
                        .ai_inspector
                        .ai_inspector_agent_terminal_access
                    {
                        content.push(par_term_acp::ContentBlock::Text {
                            text: "[Terminal access enabled]\n\
                                Shell commands you write in fenced code blocks \
                                (```bash, ```sh, ```zsh, or ```shell) are automatically \
                                executed in the user's active terminal — no user click or \
                                approval required. You can run commands autonomously on \
                                behalf of the user. After each command completes, you will \
                                receive an auto-context notification with the exit code, \
                                duration, and working directory. Use this capability to run \
                                commands, observe results, and complete multi-step tasks \
                                without waiting for user input."
                                .to_string(),
                        });
                    }

                    // Inject shader context when relevant (keyword match or active shaders).
                    if crate::ai_inspector::shader_context::should_inject_shader_context(
                        &text,
                        &self.config.load(),
                    ) {
                        content.push(par_term_acp::ContentBlock::Text {
                            text: crate::ai_inspector::shader_context::build_shader_context(
                                &self.config.load(),
                            ),
                        });
                    }

                    if let Some(replay_prompt) =
                        self.agent_state.pending_agent_context_replay.take()
                    {
                        content.push(par_term_acp::ContentBlock::Text {
                            text: replay_prompt,
                        });
                    }

                    content.push(par_term_acp::ContentBlock::Text {
                        text: format!("[User message]\n{text}"),
                    });
                    let tx = self.agent_state.agent_tx.clone();
                    let handle = self.runtime.spawn(async move {
                        let agent = agent.lock().await;
                        // Ensure each user prompt starts in executable mode even if
                        // a previous response switched the session to plan mode.
                        if let Err(e) = agent.set_mode("default").await {
                            log::warn!("ACP: failed to pre-set default mode before prompt: {e}");
                        }
                        // Signal that we've acquired the lock — the prompt
                        // is no longer cancellable.
                        if let Some(ref tx) = tx {
                            let _ = tx.send(AgentMessage::PromptStarted);
                        }
                        let _ = agent.send_prompt(content).await;
                        // Signal the UI to flush the agent text buffer so
                        // command suggestions are extracted.
                        if let Some(tx) = tx {
                            let _ = tx.send(AgentMessage::PromptComplete);
                        }
                    });
                    self.agent_state.pending_send_handles.push_back(handle);
                }
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::SetTerminalAccess(enabled) => {
                self.config.rcu(|old| {
                    let mut new = (**old).clone();
                    new.ai_inspector.ai_inspector_agent_terminal_access = enabled;
                    std::sync::Arc::new(new)
                });
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::RespondPermission {
                request_id,
                option_id,
                cancelled,
            } => {
                // SEC-001: a par-term-executed `fs/write_text_file` approval is
                // completed here rather than answered directly — the write
                // handler responds to the agent's RPC itself. "allow" is the
                // option id this client assigns to its own write prompts.
                if let Some(client) = &self.agent_state.agent_client
                    && client
                        .complete_write_approval(request_id, option_id == "allow" && !cancelled)
                {
                    log::info!(
                        "ACP: write approval id={request_id} approved={}",
                        option_id == "allow" && !cancelled
                    );
                    // Mark resolved and skip the direct agent response.
                } else if let Some(client) = &self.agent_state.agent_client {
                    let client = client.clone();
                    let action = if cancelled { "cancelled" } else { "selected" };
                    log::info!("ACP: sending permission response id={request_id} action={action}");
                    self.runtime.spawn(async move {
                        use par_term_acp::{PermissionOutcome, RequestPermissionResponse};
                        let outcome = if cancelled {
                            PermissionOutcome {
                                outcome: "cancelled".to_string(),
                                option_id: None,
                            }
                        } else {
                            PermissionOutcome {
                                outcome: "selected".to_string(),
                                option_id: Some(option_id),
                            }
                        };
                        let result = RequestPermissionResponse { outcome };
                        if let Err(e) = client
                            .respond(
                                request_id,
                                Some(serde_json::to_value(&result).expect("window_state: RequestPermissionResponse must be serializable to JSON")),
                                None,
                            )
                            .await
                        {
                            log::error!("ACP: failed to send permission response: {e}");
                        }
                    });
                } else {
                    log::error!(
                        "ACP: cannot send permission response id={request_id} — agent_client is None!"
                    );
                }
                // Mark the permission as resolved in the chat.
                for msg in &mut self.overlay_ui.ai_inspector.chat.messages {
                    if let ChatMessage::Permission {
                        request_id: rid,
                        resolved,
                        ..
                    } = msg
                        && *rid == request_id
                    {
                        *resolved = true;
                        break;
                    }
                }
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::SetAgentMode(mode_id) => {
                let is_yolo = mode_id == "bypassPermissions";
                self.config.rcu(|old| {
                    let mut new = (**old).clone();
                    new.ai_inspector.ai_inspector_auto_approve = is_yolo;
                    std::sync::Arc::new(new)
                });
                if let Some(agent) = &self.agent_state.agent {
                    let agent = agent.clone();
                    self.runtime.spawn(async move {
                        let agent = agent.lock().await;
                        agent
                            .auto_approve
                            .store(is_yolo, std::sync::atomic::Ordering::Relaxed);
                        if let Err(e) = agent.set_mode(&mode_id).await {
                            log::error!("ACP: failed to set mode '{mode_id}': {e}");
                        }
                    });
                }
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::CancelPrompt => {
                if let Some(agent) = &self.agent_state.agent {
                    let agent = agent.clone();
                    self.runtime.spawn(async move {
                        let agent = agent.lock().await;
                        if let Err(e) = agent.cancel().await {
                            log::error!("ACP: failed to cancel prompt: {e}");
                        }
                    });
                }
                self.overlay_ui.ai_inspector.chat.flush_agent_message();
                self.overlay_ui
                    .ai_inspector
                    .chat
                    .add_system_message("Cancelled.".to_string());
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::CancelQueuedPrompt => {
                if self.overlay_ui.ai_inspector.chat.cancel_last_pending() {
                    // Abort the most recent queued send task.
                    if let Some(handle) = self.agent_state.pending_send_handles.pop_back() {
                        handle.abort();
                    }
                    self.overlay_ui
                        .ai_inspector
                        .chat
                        .add_system_message("Queued message cancelled.".to_string());
                }
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::ClearChat => {
                let reconnect_identity = self
                    .overlay_ui
                    .ai_inspector
                    .connected_agent_identity
                    .clone();
                self.overlay_ui.ai_inspector.chat.clear();
                self.agent_state.pending_agent_context_replay = None;
                self.agent_state.agent_skill_failure_detected = false;
                self.agent_state.agent_skill_recovery_attempts = 0;
                // Abort any queued send tasks so stale prompts do not continue
                // after the conversation/session reset.
                for handle in self.agent_state.pending_send_handles.drain(..) {
                    handle.abort();
                }
                if let Some(identity) = reconnect_identity
                    && (self.agent_state.agent.is_some()
                        || self.overlay_ui.ai_inspector.agent_status != AgentStatus::Disconnected)
                {
                    self.connect_agent(&identity);
                    self.overlay_ui.ai_inspector.chat.add_system_message(
                        "Conversation cleared. Reconnected agent to reset session state."
                            .to_string(),
                    );
                }
                self.focus_state.needs_redraw = true;
            }
            InspectorAction::None => {}
        }
    }
}

/// Poll `terminal`'s shell-integration command history until one more
/// command than `history_len` has finished (its exit code), or `polls`
/// 100 ms ticks pass. Extracted from run-and-notify so the mux read-side
/// (the poll must watch the daemon mirror, not the hidden local shell)
/// is testable without a live agent.
pub(crate) async fn poll_command_exit(
    terminal: Option<std::sync::Arc<tokio::sync::RwLock<par_term_terminal::TerminalManager>>>,
    history_len: usize,
    polls: usize,
) -> Option<i32> {
    for _ in 0..polls {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        if let Some(ref terminal) = terminal
            && let Ok(term) = terminal.try_read()
        {
            let history = term.core_command_history();
            if history.len() > history_len {
                // New command finished
                return history.last().and_then(|last| last.1);
            }
        }
    }
    None
}
