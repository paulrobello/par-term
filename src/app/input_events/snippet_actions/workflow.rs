//! Ordered workflow execution. Only UI actions cross back to the event loop.

use crate::app::window_state::{WindowState, WorkflowContext};
use crate::config::snippets::{ConditionCheck, CustomActionConfig, SequenceStepBehavior};
use par_term_config::text::truncate_chars;
use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
use winit::{event_loop::EventLoopProxy, window::WindowId};

pub(crate) type WorkflowProxy = Arc<Mutex<EventLoopProxy<crate::app::AppEvent>>>;
type WorkflowWake = (WorkflowProxy, WindowId);

fn wake(waker: Option<&WorkflowWake>) {
    if let Some((proxy, id)) = waker
        && let Ok(proxy) = proxy.lock()
    {
        let _ = proxy.send_event(crate::app::AppEvent::WorkflowReady(*id));
    }
}

const MAX_TOTAL_DELAY: Duration = Duration::from_secs(5);
const WORKFLOW_TIMEOUT: Duration = Duration::from_secs(30);
const GIT_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_PENDING_WORKFLOWS: usize = 16;
const MAX_DEPTH: usize = 32;
const MAX_STEPS: usize = 4096;
pub(crate) const MAX_CAPTURED_OUTPUT_CHARS: usize = 65536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepOutcome {
    Success,
    Failure,
    Abort,
}

#[derive(Default)]
pub(crate) struct WorkflowState {
    pub(crate) context: Arc<Mutex<Option<WorkflowContext>>>,
    pending: VecDeque<CustomActionConfig>,
    running: Option<(mpsc::Receiver<UiRequest>, tokio::task::JoinHandle<()>)>,
}

impl Drop for WorkflowState {
    fn drop(&mut self) {
        if let Some((_, job)) = &self.running {
            job.abort();
        }
    }
}

enum UiRequest {
    Execute(UiAction, Instant, oneshot::Sender<StepOutcome>),
    CurrentDirectory(oneshot::Sender<String>),
    Toast(String),
}

enum UiAction {
    Builtin(String),
    Custom(Box<CustomActionConfig>),
}

impl WindowState {
    pub(crate) fn enqueue_workflow(&mut self, action: CustomActionConfig) -> bool {
        if self.workflow.pending.len() >= MAX_PENDING_WORKFLOWS {
            self.show_toast("Workflow: too many queued actions");
            return false;
        }
        self.workflow.pending.push_back(action);
        true
    }

    fn start_next_workflow(&mut self, waker: Option<WorkflowWake>) {
        if self.workflow.running.is_some() {
            return;
        }
        let Some(action) = self.workflow.pending.pop_front() else {
            return;
        };
        let (tx, rx) = mpsc::channel(1);
        let mut workflow = Workflow {
            config: self.config.load_full(),
            context: Arc::clone(&self.workflow.context),
            deadline: Instant::now() + WORKFLOW_TIMEOUT,
            delay_left: MAX_TOTAL_DELAY,
            steps_left: MAX_STEPS,
            visited: HashSet::new(),
            tx,
            waker: waker.clone(),
        };
        let job = self.runtime.spawn(async move {
            workflow.run(action, true).await;
            drop(workflow);
            wake(waker.as_ref());
        });
        self.workflow.running = Some((rx, job));
    }

    /// Process a bounded amount of UI work per wake, retaining window affinity.
    pub(crate) fn poll_workflow(&mut self, waker: Option<WorkflowWake>) {
        if self.is_shutting_down {
            return;
        }
        let Some((rx, _)) = self.workflow.running.as_mut() else {
            self.start_next_workflow(waker);
            return;
        };
        match rx.try_recv() {
            Ok(UiRequest::Execute(action, deadline, reply)) => {
                if !reply.is_closed() && Instant::now() < deadline {
                    let outcome = match action {
                        UiAction::Custom(action) => {
                            self.execute_custom_action_payload(&action);
                            StepOutcome::Success
                        }
                        UiAction::Builtin(id) => {
                            if self.execute_keybinding_action(&id) {
                                StepOutcome::Success
                            } else {
                                self.show_persistent_toast(format!(
                                    "Workflow: action '{id}' failed"
                                ));
                                StepOutcome::Abort
                            }
                        }
                    };
                    let _ = reply.send(outcome);
                }
            }
            Ok(UiRequest::CurrentDirectory(reply)) => {
                let _ = reply.send(self.badge_state.variables.read().path.clone());
            }
            Ok(UiRequest::Toast(message)) => self.show_toast(message),
            Err(mpsc::error::TryRecvError::Disconnected) => {
                self.workflow.running = None;
                self.start_next_workflow(waker);
            }
            Err(mpsc::error::TryRecvError::Empty) => {}
        }
    }
}

struct Workflow {
    config: Arc<crate::config::Config>,
    context: Arc<Mutex<Option<WorkflowContext>>>,
    deadline: Instant,
    delay_left: Duration,
    steps_left: usize,
    visited: HashSet<String>,
    tx: mpsc::Sender<UiRequest>,
    waker: Option<WorkflowWake>,
}

impl Workflow {
    async fn send(&self, request: UiRequest) -> Option<()> {
        self.tx.send(request).await.ok()?;
        wake(self.waker.as_ref());
        Some(())
    }

    async fn abort(&self, message: impl Into<String>) -> StepOutcome {
        let _ = self.send(UiRequest::Toast(message.into())).await;
        StepOutcome::Abort
    }

    fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    async fn delay(&mut self, ms: u64) -> bool {
        let duration = Duration::from_millis(ms);
        if duration > self.delay_left || duration >= self.remaining() {
            self.abort("Workflow: delay or time limit reached").await;
            return false;
        }
        self.delay_left -= duration;
        if !duration.is_zero() {
            tokio::time::sleep(duration).await;
        }
        true
    }

    async fn step(&mut self, id: String, direct: bool) -> StepOutcome {
        if self.remaining().is_zero() || self.steps_left == 0 {
            return self.abort("Workflow: step or time limit reached").await;
        }
        self.steps_left -= 1;
        if let Some(action) = self.config.actions.iter().find(|a| a.id() == id).cloned() {
            self.run(action, direct).await
        } else if builtin_step_id(&id) {
            self.execute(UiAction::Builtin(id)).await
        } else {
            self.abort(format!("Workflow: action '{id}' not found"))
                .await
        }
    }

    async fn execute(&self, action: UiAction) -> StepOutcome {
        let (reply, response) = oneshot::channel();
        match tokio::time::timeout(self.remaining(), async {
            self.send(UiRequest::Execute(action, self.deadline, reply))
                .await?;
            response.await.ok()
        })
        .await
        {
            Ok(Some(outcome)) => outcome,
            Ok(None) if self.remaining().is_zero() => {
                self.abort("Workflow: time limit reached").await
            }
            Ok(None) => StepOutcome::Abort,
            Err(_) => self.abort("Workflow: time limit reached").await,
        }
    }

    fn run(
        &mut self,
        action: CustomActionConfig,
        direct: bool,
    ) -> Pin<Box<dyn Future<Output = StepOutcome> + Send + '_>> {
        Box::pin(async move {
            let id = action.id().to_owned();
            if self.visited.len() >= MAX_DEPTH {
                return self.abort("Workflow: nesting limit reached").await;
            }
            if !self.visited.insert(id.clone()) {
                return self
                    .abort(format!("Workflow: circular reference detected ({id})"))
                    .await;
            }
            let outcome = self.run_action(action, direct).await;
            self.visited.remove(&id);
            outcome
        })
    }

    async fn run_action(&mut self, action: CustomActionConfig, direct: bool) -> StepOutcome {
        match action {
            CustomActionConfig::Sequence { steps, .. } => {
                for step in steps {
                    if !self.delay(step.delay_ms).await {
                        return StepOutcome::Abort;
                    }
                    match self.step(step.action_id.clone(), false).await {
                        StepOutcome::Success => {}
                        StepOutcome::Abort => return StepOutcome::Abort,
                        StepOutcome::Failure => match step.on_failure {
                            SequenceStepBehavior::Continue => {}
                            SequenceStepBehavior::Stop => return StepOutcome::Failure,
                            SequenceStepBehavior::Abort => {
                                return self
                                    .abort(format!(
                                        "Workflow: step '{}' failed, aborting sequence",
                                        step.action_id
                                    ))
                                    .await;
                            }
                        },
                    }
                }
                StepOutcome::Success
            }
            CustomActionConfig::Repeat {
                action_id,
                count,
                delay_ms,
                stop_on_success,
                stop_on_failure,
                ..
            } => {
                for i in 0..count.min(100) {
                    if i > 0 && !self.delay(delay_ms).await {
                        return StepOutcome::Abort;
                    }
                    match self.step(action_id.clone(), false).await {
                        StepOutcome::Abort => return StepOutcome::Abort,
                        StepOutcome::Success if stop_on_success => break,
                        StepOutcome::Failure if stop_on_failure => return StepOutcome::Failure,
                        _ => {}
                    }
                }
                StepOutcome::Success
            }
            CustomActionConfig::Condition {
                check,
                on_true_id,
                on_false_id,
                ..
            } => {
                let yes = self.check(check).await;
                if direct && let Some(id) = if yes { on_true_id } else { on_false_id } {
                    self.step(id, true).await
                } else if yes {
                    StepOutcome::Success
                } else {
                    StepOutcome::Failure
                }
            }
            CustomActionConfig::ShellCommand {
                capture_output: true,
                command,
                args,
                notify_on_success,
                timeout_secs,
                title,
                ..
            } => {
                let deadline = self.deadline;
                let result = tokio::task::spawn_blocking(move || {
                    let mut cmd = std::process::Command::new(command);
                    cmd.args(args);
                    let timeout = Duration::from_secs(timeout_secs)
                        .min(deadline.saturating_duration_since(Instant::now()));
                    if timeout.is_zero() {
                        return Err("time limit reached".to_string());
                    }
                    crate::process_timeout::output_with_timeout(&mut cmd, timeout)
                        .map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
                match result {
                    Ok(output) => {
                        let exit_code = output.status.code().unwrap_or(-1);
                        let combined = output.stdout + &output.stderr;
                        let output_text = truncate_chars(&combined, MAX_CAPTURED_OUTPUT_CHARS);
                        if let Ok(mut context) = self.context.lock() {
                            *context = Some(WorkflowContext {
                                last_exit_code: Some(exit_code),
                                last_output: (!output_text.is_empty())
                                    .then(|| output_text.to_string()),
                            });
                        }
                        if output.status.success() {
                            if notify_on_success {
                                log::info!("Command '{title}' output captured");
                            }
                            StepOutcome::Success
                        } else {
                            log::error!(
                                "Step ShellCommand '{title}' failed with exit code {exit_code}"
                            );
                            StepOutcome::Failure
                        }
                    }
                    Err(e) => {
                        log::error!("Step command '{title}' did not complete: {e}");
                        self.abort(format!("Workflow: step '{title}' did not complete: {e}"))
                            .await
                    }
                }
            }
            leaf => self.execute(UiAction::Custom(Box::new(leaf))).await,
        }
    }

    async fn cwd(&self) -> Option<String> {
        let (reply, response) = oneshot::channel();
        tokio::time::timeout(self.remaining(), async {
            self.send(UiRequest::CurrentDirectory(reply)).await?;
            response.await.ok()
        })
        .await
        .ok()
        .flatten()
    }

    async fn check(&self, check: ConditionCheck) -> bool {
        match check {
            ConditionCheck::ExitCode { value } => {
                self.context
                    .lock()
                    .ok()
                    .and_then(|ctx| ctx.as_ref().and_then(|ctx| ctx.last_exit_code))
                    == Some(value)
            }
            ConditionCheck::OutputContains {
                pattern,
                case_sensitive,
            } => self
                .context
                .lock()
                .ok()
                .and_then(|ctx| {
                    ctx.as_ref().map(|ctx| {
                        ctx.last_output.as_deref().is_some_and(|output| {
                            if case_sensitive {
                                output.contains(&pattern)
                            } else {
                                output.to_lowercase().contains(&pattern.to_lowercase())
                            }
                        })
                    })
                })
                .unwrap_or(false),
            ConditionCheck::EnvVar { name, value } => std::env::var(name)
                .is_ok_and(|actual| value.is_none_or(|expected| expected == actual)),
            ConditionCheck::DirMatches { pattern } => {
                let Some(cwd) = self.cwd().await else {
                    return false;
                };
                let cwd = if cwd.is_empty() {
                    std::env::current_dir()
                        .ok()
                        .and_then(|path| path.into_os_string().into_string().ok())
                        .unwrap_or_default()
                } else {
                    cwd
                };
                glob_match(&pattern, &cwd)
            }
            ConditionCheck::GitBranch { pattern } => {
                let Some(cwd) = self.cwd().await else {
                    return false;
                };
                let deadline = self.deadline;
                let branch = tokio::task::spawn_blocking(move || {
                    let mut cmd = std::process::Command::new("git");
                    cmd.args(["rev-parse", "--abbrev-ref", "HEAD"]);
                    if !cwd.is_empty() {
                        cmd.current_dir(cwd);
                    }
                    let timeout =
                        GIT_TIMEOUT.min(deadline.saturating_duration_since(Instant::now()));
                    if timeout.is_zero() {
                        return String::new();
                    }
                    crate::process_timeout::stdout_with_timeout(&mut cmd, timeout).unwrap_or_else(
                        |e| {
                            log::warn!("git rev-parse for GitBranch condition failed: {e}");
                            String::new()
                        },
                    )
                })
                .await
                .unwrap_or_default();
                glob_match(&pattern, &branch)
            }
        }
    }
}

/// Built-in action identifiers exclude prefixes that dispatch user content.
pub(crate) fn builtin_step_id(action_id: &str) -> bool {
    let id = par_term_config::config::keybindings_methods::current_action_id(action_id);
    super::super::keybinding_actions::ACTION_HANDLERS
        .iter()
        .any(|(name, _)| *name == id)
        || super::super::keybinding_display_actions::DISPLAY_ACTION_HANDLERS
            .iter()
            .any(|(name, _)| *name == id)
        || id.starts_with("layout:")
}

/// Simple glob matching with `*` as the only wildcard.
pub(crate) fn glob_match(pattern: &str, text: &str) -> bool {
    // Fast path: no wildcard
    if !pattern.contains('*') {
        return pattern == text;
    }
    // Split pattern on '*' and check all parts are present in order
    let parts: Vec<&str> = pattern.split('*').collect();
    let mut remaining = text;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if i == 0 {
            // First part must match the start
            if !remaining.starts_with(part) {
                return false;
            }
            remaining = &remaining[part.len()..];
        } else if i == parts.len() - 1 {
            // Last part must match the end
            return remaining.ends_with(part);
        } else {
            // Middle parts must appear somewhere
            if let Some(pos) = remaining.find(part) {
                remaining = &remaining[pos + part.len()..];
            } else {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
#[path = "workflow_tests.rs"]
mod tests;
