//! Synthetic-injection tests for the par-mux drain (`mux_drain.rs`),
//! split out to keep the drain under the 800-line production gate.

#[cfg(test)]
mod tests {
    use crate::app::tmux_handler::tmux_state::TmuxTransport;
    use par_term_emu_core_rust::tmux_control::{TmuxControlParser, TmuxNotification as Core};
    use std::cell::RefCell;

    struct NotificationTransport(RefCell<Vec<Core>>);

    impl TmuxTransport for NotificationTransport {
        fn drain(&self) -> (Vec<Core>, bool) {
            (self.0.take(), false)
        }

        fn send_command(&self, _command: &str) -> std::io::Result<Vec<String>> {
            panic!("an untargeted notification must not send a pane command")
        }
    }

    /// A pin-core drain: the telemetry push arrives as `Unknown { line }`
    /// (the newer core's named variant emits the same wire line), the
    /// reaction is the `list-agents` re-query, and the reply's rows land
    /// in the roster cache.
    struct TelemetryTransport {
        parser: RefCell<TmuxControlParser>,
        commands: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    }

    impl TmuxTransport for TelemetryTransport {
        fn drain(&self) -> (Vec<Core>, bool) {
            (
                self.parser
                    .borrow_mut()
                    .parse(b"%agent-telemetry-changed %5 claude\n"),
                false,
            )
        }

        fn send_command(&self, command: &str) -> std::io::Result<Vec<String>> {
            self.commands.borrow_mut().push(command.to_string());
            Ok(vec!["%5 claude question hook".to_string()])
        }
    }

    #[test]
    fn telemetry_push_triggers_a_roster_refetch() {
        let commands = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        ws.tmux_state.transport = Some(Box::new(TelemetryTransport {
            parser: RefCell::new(TmuxControlParser::new(true)),
            commands: std::rc::Rc::clone(&commands),
        }));
        // The push QUEUES the re-fetch (QA-015; the default trait impl of
        // `send_command_deferred` answers the one-shot inline) — the drain
        // that saw the push reports no change yet, and the NEXT drain
        // collects the reply into the roster cache.
        assert!(
            !ws.check_mux_notifications_with(|_, _, _| ()),
            "the push only queues the re-fetch; no roster change lands yet"
        );
        assert_eq!(
            commands.borrow().as_slice(),
            ["list-agents"],
            "the push carries no values, so the reaction is the re-fetch"
        );
        assert!(
            ws.check_mux_notifications_with(|_, _, _| ()),
            "the collected refill is the roster change"
        );
        let snapshot: Vec<_> = ws
            .tmux_state
            .agent_roster
            .iter()
            .map(|e| (e.pane, e.state.clone()))
            .collect();
        assert_eq!(
            snapshot,
            vec![(5, "question".to_string())],
            "the fresh reply replaced the roster wholesale"
        );
    }

    /// A transport that yields one batch of pushes, records every command,
    /// and answers `list-agents` with fixed rows.
    struct PushTransport {
        pushes: RefCell<Vec<Core>>,
        commands: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
        reply: Vec<&'static str>,
    }

    impl TmuxTransport for PushTransport {
        fn drain(&self) -> (Vec<Core>, bool) {
            (self.pushes.take(), false)
        }

        fn send_command(&self, command: &str) -> std::io::Result<Vec<String>> {
            self.commands.borrow_mut().push(command.to_string());
            Ok(self.reply.iter().map(|row| row.to_string()).collect())
        }
    }

    /// Parse wire lines into notifications. Each line gets its newline
    /// back: the wire parser buffers a line until it sees one.
    fn parse_pushes(lines: &[&str]) -> Vec<Core> {
        let mut parser = TmuxControlParser::new(true);
        lines
            .iter()
            .flat_map(|line| parser.parse(format!("{line}\n").as_bytes()))
            .collect()
    }

    /// A hook-reported roster row in the shape a state push carries it: no
    /// presence tokens and no claim marker.
    fn pushed(pane: u64, agent: &str, state: &str) -> par_term_mux::AgentEntry {
        par_term_mux::AgentEntry {
            pane,
            agent: agent.to_string(),
            state: state.to_string(),
            source: par_term_mux::AgentSource::Hook,
            reason: None,
            last_input_at: None,
            stalled: None,
            superseded: None,
        }
    }

    /// `pane`'s agent finished while the user was elsewhere — `working`,
    /// then `idle` — which the roster marks done-unseen.
    fn finish_unseen(ws: &mut crate::app::window_state::WindowState, pane: u64, agent: &str) {
        let roster = &mut ws.tmux_state.agent_roster;
        roster.apply_push(pushed(pane, agent, "working"));
        roster.apply_push(pushed(pane, agent, "idle"));
    }

    fn install_push_transport(
        ws: &mut crate::app::window_state::WindowState,
        pushes: &[&str],
        reply: &[&'static str],
    ) -> std::rc::Rc<std::cell::RefCell<Vec<String>>> {
        let commands = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        ws.tmux_state.transport = Some(Box::new(PushTransport {
            pushes: RefCell::new(parse_pushes(pushes)),
            commands: std::rc::Rc::clone(&commands),
            reply: reply.to_vec(),
        }));
        commands
    }

    /// Core 0.100.3 marks a displaced claim on `list-agents` rows only, so
    /// a state push between same-agent panes re-fetches the roster instead
    /// of trusting the push — no reattach, no wait on the event loop, at
    /// most one query in flight, and the re-fill keeps done-unseen marks.
    #[test]
    fn same_agent_contention_push_refreshes_the_roster_without_reattach() {
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        // Pane 0 runs claude and finished unseen; pane 1's first claude
        // report is the taking that may displace it.
        finish_unseen(&mut ws, 0, "claude");
        let commands = install_push_transport(
            &mut ws,
            &[
                "%agent-state-changed %1 claude working source=hook",
                "%agent-state-changed %1 claude blocked source=hook",
            ],
            &["%0 claude idle hook superseded=1", "%1 claude blocked hook"],
        );
        assert!(
            ws.check_mux_notifications_with(|_, _, _| ()),
            "the pushes landed on the roster"
        );
        assert_eq!(
            commands.borrow().as_slice(),
            ["list-agents"],
            "two contention pushes in one batch queue exactly one re-fetch"
        );
        assert_eq!(
            ws.tmux_state.agent_roster.iter().next().unwrap().superseded,
            None,
            "the push carries no marker; the reply has not landed yet"
        );

        assert!(
            ws.check_mux_notifications_with(|_, _, _| ()),
            "the collected reply is the roster change"
        );
        let markers: Vec<_> = ws
            .tmux_state
            .agent_roster
            .iter()
            .map(|e| (e.pane, e.superseded))
            .collect();
        assert_eq!(markers, vec![(0, Some(true)), (1, None)]);
        assert!(
            ws.tmux_state.agent_roster.is_done_unseen(0),
            "a re-fill is not a new view: the unseen finish survives it"
        );

        // The displaced pane's own routine push keeps the marker and
        // queues the re-fetch that learns the daemon cleared it.
        let commands = install_push_transport(
            &mut ws,
            &["%agent-state-changed %0 claude working source=hook"],
            &["%0 claude working hook", "%1 claude blocked hook"],
        );
        ws.check_mux_notifications_with(|_, _, _| ());
        assert_eq!(commands.borrow().as_slice(), ["list-agents"]);
        assert_eq!(
            ws.tmux_state.agent_roster.iter().next().unwrap().superseded,
            Some(true),
            "a state push never moves the marker"
        );
        ws.check_mux_notifications_with(|_, _, _| ());
        assert_eq!(
            ws.tmux_state.agent_roster.iter().next().unwrap().superseded,
            None,
            "the fresh row without the token is no longer displaced"
        );

        // A lone agent's routine push is not contention: no re-fetch.
        let commands = install_push_transport(
            &mut ws,
            &["%agent-state-changed %2 kimi working source=hook"],
            &[],
        );
        ws.check_mux_notifications_with(|_, _, _| ());
        assert!(
            commands.borrow().is_empty(),
            "only same-agent contention re-fetches the roster"
        );
        assert_eq!(ws.tmux_state.agent_roster.iter().count(), 3);
    }

    /// A telemetry re-fetch shares that collector, so it is not a new view
    /// either: the roster it replaces still owes the same unseen finishes.
    #[test]
    fn telemetry_refetch_keeps_done_unseen_marks() {
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        finish_unseen(&mut ws, 0, "claude");
        assert!(ws.tmux_state.agent_roster.is_done_unseen(0));
        let commands = install_push_transport(
            &mut ws,
            &["%agent-telemetry-changed %0 claude"],
            &["%0 claude idle hook"],
        );
        ws.check_mux_notifications_with(|_, _, _| ());
        assert_eq!(commands.borrow().as_slice(), ["list-agents"]);
        assert!(
            ws.check_mux_notifications_with(|_, _, _| ()),
            "the collected reply is the roster change"
        );
        assert!(
            ws.tmux_state.agent_roster.is_done_unseen(0),
            "a telemetry re-fetch is not a new view: the unseen finish survives it"
        );
    }

    #[test]
    fn mux_notification_drain_delivers_decoded_text_once_without_a_pane() {
        let mut parser = TmuxControlParser::new(true);
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        ws.tmux_state.transport = Some(Box::new(NotificationTransport(RefCell::new(
            parser.parse(b"%notification YnVpbGQgZmFpbGVk body=c2VlIGxvZw==\n%notification ZG9uZQ==\n%notification %%%\n"),
        ))));
        let mut delivered = Vec::new();
        assert!(ws.check_mux_notifications_with(|_, title, body| {
            delivered.push((title.to_owned(), body.to_owned()));
        }));
        assert_eq!(
            delivered,
            [
                ("build failed".into(), "see log".into()),
                ("done".into(), String::new())
            ]
        );
        assert!(!ws.check_mux_notifications_with(|_, _, _| panic!("delivered twice")));
    }

    /// Criterion 2 at the handler level (card "Mux reconnect: replay
    /// daemon event ring via `events --since`"): lifecycle lines replayed
    /// from the ring are queued as core notifications by the attach tail
    /// (`mux_replay_pending`) and the drain runs them through the SAME
    /// partition/handler path as live pushes — a `%pane-exited` that
    /// arrived during a disconnect sets `mux_exited_panes`, the state the
    /// exited-pane overlay and the restart key read.
    #[test]
    fn replayed_pane_exit_rides_the_drain_into_mux_exited_panes() {
        let mut parser = TmuxControlParser::new(true);
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        // The transport drains nothing: every notification below is the
        // replay, not a live push.
        ws.tmux_state.transport = Some(Box::new(NotificationTransport(RefCell::new(Vec::new()))));
        ws.tmux_state.mux_replay_pending = parser
            .parse(b"%pane-exited %3 7\n%agent-state-changed %3 claude working source=hook\n");

        assert!(
            ws.check_mux_notifications_with(|_, _, _| ()),
            "a replayed exit changes roster/overlay state"
        );
        assert!(
            ws.tmux_state.mux_exited_panes.contains_key(&3),
            "the replayed exit is reflected in the UI state: {:?}",
            ws.tmux_state.mux_exited_panes
        );
        assert_eq!(
            ws.tmux_state
                .agent_roster
                .iter()
                .find(|e| e.pane == 3)
                .map(|e| e.state.as_str()),
            Some("working"),
            "the replayed agent push feeds the roster cache"
        );
        // Consumed once: a second drain re-runs nothing.
        assert!(
            ws.tmux_state.mux_replay_pending.is_empty(),
            "the replay batch is consumed by its drain"
        );
    }

    /// Card 01a1a8b8: a liveness recovery ("responding again") must not
    /// clear the attach's stale-version verdict. An old daemon responds
    /// fine while still missing every daemon-side fix; `Connected` on the
    /// chip erased the only persistent stale-daemon signal while the
    /// mismatched daemon's tree was already grafted into tabs.
    #[test]
    fn responding_again_does_not_clear_version_stale() {
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        ws.tmux_state.mux_version_stale = true;
        ws.tmux_state.mux_health = crate::session_chip::MuxHealth::Stale;
        ws.apply_mux_health_event("par-mux daemon responding again".to_string());
        assert_eq!(
            ws.tmux_state.mux_health,
            crate::session_chip::MuxHealth::Stale,
            "a stale-version daemon that recovered liveness stays Stale"
        );
    }

    /// The control for the stale-guard: without a version mismatch the
    /// recovery transition still returns the chip to Connected.
    #[test]
    fn responding_again_recovers_to_connected_when_not_stale() {
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        ws.tmux_state.mux_version_stale = false;
        ws.tmux_state.mux_health = crate::session_chip::MuxHealth::Unresponsive;
        ws.apply_mux_health_event("par-mux daemon responding again".to_string());
        assert_eq!(
            ws.tmux_state.mux_health,
            crate::session_chip::MuxHealth::Connected
        );
    }

    /// QA-015 regression: a deferred command queued against a LIVE daemon
    /// completes through the drain alone — no notification, no user
    /// activity, just the poll loop draining the worker's reply. The queue
    /// goes to the worker (counted in flight), never inline.
    #[test]
    fn deferred_completion_lands_on_a_quiet_connection() {
        use super::super::mux_test_seams::{poll_until, quiesce};
        use crate::app::tmux_handler::notifications::mux::tests::{socket_path, spawn_daemon};
        let path = socket_path("deferred-quiet");
        spawn_daemon(&path);
        let core_client = par_term_emu_core_rust::mux::MuxClient::connect(&path).expect("connect");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(core_client)).unwrap();
        drop(tx);
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        ws.tmux_state.mux_attach_pending = Some(
            crate::app::tmux_handler::notifications::mux::MuxAttachPending {
                name: "deferred-quiet".to_string(),
                rx,
            },
        );
        ws.poll_mux_attach();
        assert!(ws.tmux_state.transport.is_some(), "attach must install");
        ws.handle_tmux_window_add(0);
        quiesce(&mut ws);

        ws.queue_deferred_mux_command("list-sessions", |ws, result| {
            debug_assert!(result.is_ok(), "the quiet daemon answered");
            ws.show_toast("DEFERRED-LANDED".to_string());
        });
        assert_eq!(
            ws.tmux_state.mux_queries_in_flight, 1,
            "the query is outstanding on the worker, not run inline"
        );

        let landed = poll_until(|| {
            ws.check_mux_notifications();
            ws.last_toast_text()
                .is_some_and(|t| t.contains("DEFERRED-LANDED"))
        });
        assert!(landed, "the deferred completion never ran on the drain");
        // The reply is applied: the queue drains back to empty (a live
        // daemon may legitimately queue a gone-session probe along the
        // way, so poll rather than assert an instant zero).
        let drained = poll_until(|| {
            ws.check_mux_notifications();
            ws.tmux_state.mux_queries_in_flight == 0
        });
        assert!(drained, "the applied reply never drained the queue");
        let _ = std::fs::remove_file(&path);
    }

    /// QA-015 regression: against a daemon that accepts but never answers,
    /// a queued deferred command leaves the event loop free — drains
    /// return at once, the query stays outstanding, and the poll gate
    /// (`mux_jobs_in_flight`) keeps the loop polling for the reply.
    #[test]
    fn a_deferred_command_never_waits_on_a_silent_daemon() {
        use crate::app::tmux_handler::notifications::mux::tests::{
            connect, socket_path, spawn_silent_daemon,
        };
        let path = socket_path("deferred-silent");
        spawn_silent_daemon(&path);
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        ws.tmux_state.transport = Some(Box::new(connect(&path)));

        let started = std::time::Instant::now();
        ws.queue_deferred_mux_command("list-sessions", |_ws, _result| {
            panic!("a silent daemon must never answer");
        });
        for _ in 0..5 {
            ws.check_mux_notifications();
        }
        let took = started.elapsed();
        assert!(
            took < std::time::Duration::from_millis(500),
            "the deferred queue blocked the event loop for {took:?}"
        );
        assert!(
            ws.tmux_state.mux_jobs_in_flight(),
            "the outstanding reply keeps the poll loop polling"
        );
        let _ = std::fs::remove_file(&path);
    }

    /// QA-015 regression: a deferred reply that outlives its view is
    /// dropped — detach drops the transport, the pending counter clears,
    /// and the (never-arriving) reply cannot surface an error on the
    /// torn-down window.
    #[test]
    fn a_deferred_reply_after_detach_is_dropped_silently() {
        use super::super::mux_test_seams::quiesce;
        use crate::app::tmux_handler::notifications::mux::tests::{socket_path, spawn_daemon};
        let path = socket_path("deferred-detach");
        spawn_daemon(&path);
        let core_client = par_term_emu_core_rust::mux::MuxClient::connect(&path).expect("connect");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(core_client)).unwrap();
        drop(tx);
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        ws.tmux_state.mux_attach_pending = Some(
            crate::app::tmux_handler::notifications::mux::MuxAttachPending {
                name: "deferred-detach".to_string(),
                rx,
            },
        );
        ws.poll_mux_attach();
        assert!(ws.tmux_state.transport.is_some(), "attach must install");
        ws.handle_tmux_window_add(0);
        quiesce(&mut ws);

        ws.queue_deferred_mux_command("list-sessions", |ws, _result| {
            ws.record_mux_error("a dead session's reply must not run".to_string());
        });
        assert!(ws.detach_mux_session(), "detach drops the attach");
        assert_eq!(
            ws.tmux_state.mux_queries_in_flight, 0,
            "detach clears the outstanding deferred queries"
        );
        ws.check_mux_notifications();
        assert!(
            ws.tmux_state.mux_last_error.is_none(),
            "no completion ran after the view ended: {:?}",
            ws.tmux_state.mux_last_error
        );
        let _ = std::fs::remove_file(&path);
    }

    /// QA-015 regression, the gone-session probe end to end: a
    /// `%sessions-changed` push queues the re-verification on the worker,
    /// and the verdict — the session really was killed — ends the view
    /// through the drain, on a connection that sends nothing else.
    #[test]
    fn the_gone_session_verdict_ends_the_view_through_the_drain() {
        use super::super::mux_test_seams::{poll_until, quiesce};
        use crate::app::tmux_handler::notifications::mux::tests::{socket_path, spawn_daemon};
        // A distinct socket tag: `socket_path` UNLINKS on every call, so a
        // tag shared with the sibling gone-session test in tab_ops would
        // delete its live socket when the suite runs the two in parallel.
        let path = socket_path("deferred-gone-session");
        spawn_daemon(&path);
        let core_client = par_term_emu_core_rust::mux::MuxClient::connect(&path).expect("connect");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(core_client)).unwrap();
        drop(tx);
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        ws.tmux_state.mux_attach_pending = Some(
            crate::app::tmux_handler::notifications::mux::MuxAttachPending {
                name: "gone-session".to_string(),
                rx,
            },
        );
        ws.poll_mux_attach();
        assert!(ws.tmux_state.transport.is_some(), "attach must install");
        ws.handle_tmux_window_add(0);
        quiesce(&mut ws);
        let session_id = ws.tmux_state.mux_session_id.expect("attached session id");

        // Another client kills the attached session: the push reaches the
        // drain, the deferred re-query proves it, the view ends.
        let mut killer = par_term_mux::MuxSessionClient::connect(&path).expect("killer client");
        killer
            .send(&format!("kill-session -t ${session_id}"))
            .expect("kill the attached session");

        let ended = poll_until(|| {
            ws.check_mux_notifications();
            ws.tmux_state.transport.is_none()
        });
        assert!(
            ended,
            "the deferred gone-session verdict never ended the view"
        );
        let _ = std::fs::remove_file(&path);
    }

    /// The control: a `%sessions-changed` for a session created ELSEWHERE
    /// (the attached session survives) ends nothing — the deferred verdict
    /// proves the session present and the attach stays.
    #[test]
    fn a_session_created_elsewhere_does_not_end_the_view() {
        use super::super::mux_test_seams::{poll_until, quiesce};
        use crate::app::tmux_handler::notifications::mux::tests::{socket_path, spawn_daemon};
        let path = socket_path("other-session");
        spawn_daemon(&path);
        let core_client = par_term_emu_core_rust::mux::MuxClient::connect(&path).expect("connect");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(core_client)).unwrap();
        drop(tx);
        let mut ws = crate::app::tmux_handler::notifications::mux::tests::manners_state();
        ws.tmux_state.mux_attach_pending = Some(
            crate::app::tmux_handler::notifications::mux::MuxAttachPending {
                name: "other-session".to_string(),
                rx,
            },
        );
        ws.poll_mux_attach();
        assert!(ws.tmux_state.transport.is_some(), "attach must install");
        ws.handle_tmux_window_add(0);
        quiesce(&mut ws);

        let mut bystander =
            par_term_mux::MuxSessionClient::connect(&path).expect("bystander client");
        bystander
            .send("new-session -s other")
            .expect("create a session");

        let probed = poll_until(|| {
            ws.check_mux_notifications();
            ws.tmux_state.mux_snapshot_supported.is_some()
        });
        assert!(
            probed,
            "the deferred re-query never resolved the capability"
        );
        assert!(
            ws.tmux_state.transport.is_some(),
            "a surviving attached session must not end the view"
        );
        let _ = std::fs::remove_file(&path);
    }
}
