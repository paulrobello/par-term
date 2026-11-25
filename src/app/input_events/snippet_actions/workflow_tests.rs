use super::{StepOutcome, UiAction, UiRequest, Workflow};
use crate::config::snippets::{CustomActionConfig, SequenceStep, SequenceStepBehavior};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

fn sequence(id: &str, steps: &[(&str, u64)]) -> CustomActionConfig {
    CustomActionConfig::Sequence {
        id: id.to_owned(),
        title: id.to_owned(),
        keybinding: None,
        prefix_char: None,
        keybinding_enabled: true,
        description: None,
        steps: steps
            .iter()
            .map(|(id, delay_ms)| SequenceStep {
                action_id: (*id).to_owned(),
                delay_ms: *delay_ms,
                on_failure: SequenceStepBehavior::Continue,
            })
            .collect(),
    }
}

fn engine(actions: Vec<CustomActionConfig>) -> (Workflow, mpsc::Receiver<UiRequest>) {
    let (tx, rx) = mpsc::channel(4);
    (
        Workflow {
            config: Arc::new(crate::config::Config {
                actions,
                ..Default::default()
            }),
            context: Default::default(),
            deadline: Instant::now() + Duration::from_secs(5),
            delay_left: Duration::from_millis(15),
            steps_left: 10,
            visited: HashSet::new(),
            tx,
            waker: None,
        },
        rx,
    )
}

#[tokio::test]
async fn nested_workflows_share_one_delay_budget() {
    let root = sequence("root", &[("nested", 10)]);
    let nested = sequence("nested", &[("missing", 10)]);
    let (mut workflow, mut rx) = engine(vec![nested]);
    assert_eq!(workflow.run(root, true).await, StepOutcome::Abort);
    assert!(matches!(rx.try_recv(), Ok(UiRequest::Toast(message)) if message.contains("delay")));
}

#[tokio::test]
async fn cycle_aborts_even_with_continue_on_failure() {
    let root = sequence("root", &[("nested", 0), ("missing", 0)]);
    let nested = sequence("nested", &[("root", 0)]);
    let (mut workflow, mut rx) = engine(vec![root.clone(), nested]);
    assert_eq!(workflow.run(root, true).await, StepOutcome::Abort);
    assert!(matches!(rx.try_recv(), Ok(UiRequest::Toast(message)) if message.contains("circular")));
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn waits_for_each_ui_step_before_sending_the_next() {
    let root = sequence("root", &[("split_right", 0), ("equalize_panes", 0)]);
    let (mut workflow, mut rx) = engine(Vec::new());
    let job = tokio::spawn(async move { workflow.run(root, true).await });
    let Some(UiRequest::Execute(UiAction::Builtin(first), _, ack)) = rx.recv().await else {
        panic!("first UI step missing");
    };
    assert_eq!(first, "split_right");
    assert!(matches!(
        rx.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));
    ack.send(StepOutcome::Success).unwrap();
    let Some(UiRequest::Execute(UiAction::Builtin(second), _, ack)) = rx.recv().await else {
        panic!("second UI step missing");
    };
    assert_eq!(second, "equalize_panes");
    ack.send(StepOutcome::Success).unwrap();
    assert_eq!(job.await.unwrap(), StepOutcome::Success);
}
