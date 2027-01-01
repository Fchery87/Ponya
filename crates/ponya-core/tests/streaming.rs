//! Ticket 07: ordered observation streaming, cursor history and subscriptions.

use ponya_core::adapter::{
    Adapter, AgentHandle, CheckResult, ConnectResult, ConnectTarget, ControlResult, Observation,
    RequestResolution,
};
use ponya_core::api::{CoreEvent, Error, Target};
use ponya_core::model::*;
use ponya_core::sanitize::MAX_EVENT_BYTES;
use ponya_core::{Core, ManualClock};
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

struct Temp {
    root: PathBuf,
    state: PathBuf,
}
impl Temp {
    fn new() -> Self {
        use std::sync::atomic::AtomicU64;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("ponya-stream-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)
            .unwrap();
        let state = root.join("state");
        Self { root, state }
    }
    fn dir(&self) -> PathBuf {
        let p = self.root.join("work");
        fs::create_dir_all(&p).unwrap();
        p
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct ReceiverIter(mpsc::Receiver<Observation>);
impl Iterator for ReceiverIter {
    type Item = Observation;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.recv().ok()
    }
}
struct Handle {
    receiver: Mutex<Option<mpsc::Receiver<Observation>>>,
    closed: AtomicUsize,
}
impl AgentHandle for Handle {
    fn deliver(&self, _turn: &Turn, _prompt: &str) -> Result<Delivery, Error> {
        Ok(Delivery::Sent)
    }
    fn observations(&self) -> Box<dyn Iterator<Item = Observation> + Send> {
        match self.receiver.lock().unwrap().take() {
            Some(rx) => Box::new(ReceiverIter(rx)),
            None => Box::new(std::iter::empty()),
        }
    }
    fn cancel(&self, _turn_id: TurnId) -> ControlResult {
        ControlResult::Requested
    }
    fn close(&self) {
        self.closed.fetch_add(1, Ordering::SeqCst);
    }
}
struct Scripted {
    queue: Mutex<VecDeque<mpsc::Receiver<Observation>>>,
    connects: AtomicUsize,
    delivered: AtomicUsize,
    cancels: AtomicUsize,
    cancel_result: Mutex<ControlResult>,
}
impl Scripted {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            queue: Mutex::new(VecDeque::new()),
            connects: AtomicUsize::new(0),
            delivered: AtomicUsize::new(0),
            cancels: AtomicUsize::new(0),
            cancel_result: Mutex::new(ControlResult::Requested),
        })
    }
    fn set_cancel(&self, result: ControlResult) {
        *self.cancel_result.lock().unwrap() = result;
    }
    fn add_stream(&self) -> mpsc::Sender<Observation> {
        let (tx, rx) = mpsc::channel();
        self.queue.lock().unwrap().push_back(rx);
        tx
    }
    fn capabilities(&self) -> Capabilities {
        let k = |s| Key::parse(s).unwrap();
        Capabilities {
            adapter: k("fake"),
            transport: Transport::Acp,
            models: vec![ModelOption {
                id: k("m1"),
                label: "One".into(),
                default_effort: None,
                efforts: vec![],
            }],
            default_model: Some(k("m1")),
            efforts: vec![],
            policy: PolicyInfo::unknown(),
            supports_resume: true,
            existing_session_only: true,
            supports_usage: true,
            supports_usage_cost: false,
        }
    }
}
impl Adapter for Scripted {
    fn key(&self) -> &str {
        "fake"
    }
    fn probe(
        &self,
        _preset: &Preset,
        _dir: &Path,
        _binding: Option<&Binding>,
    ) -> Result<Capabilities, Error> {
        Ok(self.capabilities())
    }
    fn connect(
        &self,
        target: ConnectTarget,
        _selection: &Selection,
        _caps: &Capabilities,
    ) -> Result<ConnectResult, Error> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        let rx = self
            .queue
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| Error::SetupFailed("no scripted stream queued".into()))?;
        let n = self.connects.load(Ordering::SeqCst);
        let binding = Binding {
            task_id: target.binding().map(|b| b.task_id).unwrap_or(TaskId(1)),
            adapter: Key::parse("fake").unwrap(),
            transport: Transport::Acp,
            executable: target.preset().executable.clone(),
            args: target.preset().args.clone(),
            version: "test".into(),
            account: None,
            session_id: Some(OpaqueId::new(format!("session-{n}")).unwrap()),
            session_key: Some(OpaqueId::new(format!("fake:session-{n}")).unwrap()),
        };
        Ok(ConnectResult {
            handle: Arc::new(Handle {
                receiver: Mutex::new(Some(rx)),
                closed: AtomicUsize::new(0),
            }),
            binding,
            selected_model: None,
            selected_effort: None,
        })
    }
    fn deliver(
        &self,
        handle: &Arc<dyn AgentHandle>,
        turn: &Turn,
        prompt: &str,
    ) -> Result<Delivery, Error> {
        self.delivered.fetch_add(1, Ordering::SeqCst);
        handle.deliver(turn, prompt)
    }
    fn observe(
        &self,
        handle: Arc<dyn AgentHandle>,
    ) -> Box<dyn Iterator<Item = Observation> + Send> {
        handle.observations()
    }
    fn cancel(&self, _handle: &Arc<dyn AgentHandle>, _turn: &Turn) -> ControlResult {
        self.cancels.fetch_add(1, Ordering::SeqCst);
        *self.cancel_result.lock().unwrap()
    }
    fn check(
        &self,
        _preset: &Preset,
        _binding: &Binding,
        _dir: &Path,
        _turn: &Turn,
    ) -> CheckResult {
        CheckResult::Inconclusive
    }
}

fn preset() -> Preset {
    Preset {
        id: Key::parse("fake").unwrap(),
        name: "Fake".into(),
        adapter: Key::parse("fake").unwrap(),
        transport: Transport::Acp,
        executable: "/bin/true".into(),
        args: vec![],
        model: None,
        effort: None,
    }
}
fn setup() -> (Temp, Core, Arc<Scripted>, ProjectId, Arc<ManualClock>) {
    let temp = Temp::new();
    let adapter = Scripted::new();
    let clock = Arc::new(ManualClock::new(10_000));
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset()],
        vec![adapter.clone() as Arc<dyn Adapter>],
        clock.clone(),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir())
        .unwrap();
    (temp, core, adapter, project.id, clock)
}

fn send(core: &Core, project: ProjectId, prompt: &str, seed: u128) -> SendReceipt {
    core.send_sync(
        Uuid::from_u128(seed),
        Target::New {
            project,
            preset: Key::parse("fake").unwrap(),
            dir: None,
            title: None,
        },
        Selection::default(),
        prompt.into(),
    )
    .unwrap()
}
fn wait_events(core: &Core, task: TaskId, count: usize) -> Vec<Event> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let events = core.history_sync(task, 0, 500).unwrap().events;
        if events.len() >= count {
            return events;
        }
        if Instant::now() > deadline {
            panic!("timed out waiting for {count} events; saw {}", events.len());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
#[test]
fn two_streams_keep_order_and_stay_isolated_when_one_closes() {
    let (temp, core, adapter, project, _clock) = setup();
    let tx1 = adapter.add_stream();
    let tx2 = adapter.add_stream();
    let first = send(&core, project, "first task", 1);
    let second = send(&core, project, "second task", 2);
    tx1.send(Observation::ReplayBoundary).unwrap();
    tx1.send(Observation::Output {
        source: Source::Stdout,
        text: "alpha".into(),
    })
    .unwrap();
    tx1.send(Observation::Output {
        source: Source::Stderr,
        text: "warning".into(),
    })
    .unwrap();
    tx1.send(Observation::Tool {
        name: "Read".into(),
        text: "src/totals.rs".into(),
    })
    .unwrap();
    tx1.send(Observation::Activity {
        text: "Checking totals".into(),
    })
    .unwrap();
    tx2.send(Observation::ReplayBoundary).unwrap();
    tx2.send(Observation::Output {
        source: Source::Stdout,
        text: "beta".into(),
    })
    .unwrap();
    let events1 = wait_events(&core, first.task_id, 5);
    let events2 = wait_events(&core, second.task_id, 2);
    assert_eq!(
        events1.iter().map(|e| e.kind).collect::<Vec<_>>(),
        vec![
            EventKind::Prompt,
            EventKind::Output,
            EventKind::Output,
            EventKind::Tool,
            EventKind::State
        ]
    );
    assert_eq!(events1[1].text, "alpha");
    assert_eq!(events1[2].source, Source::Stderr);
    assert_eq!(events1[3].text, "Read src/totals.rs");
    assert_eq!(events1[4].text, "Checking totals");
    assert!(events1.iter().all(|e| e.task_id == first.task_id));
    assert_eq!(events2[1].text, "beta");
    assert!(events2.iter().all(|e| e.task_id == second.task_id));
    assert!(events1.windows(2).all(|w| w[0].seq < w[1].seq));

    // Closing the first stream does not disturb the second task.
    drop(tx1);
    tx2.send(Observation::Output {
        source: Source::Stdout,
        text: "still alive".into(),
    })
    .unwrap();
    let events2 = wait_events(&core, second.task_id, 3);
    assert_eq!(events2[2].text, "still alive");
    let conn = Connection::open(temp.state.join("history.sqlite")).unwrap();
    let current: String = conn
        .query_row(
            "SELECT current FROM turns WHERE id = ?1",
            [first.turn_id.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(current, "Checking totals");
}

#[test]
fn replay_before_the_validated_boundary_is_discarded() {
    let (_temp, core, adapter, project, _clock) = setup();
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "fresh work", 3);
    tx.send(Observation::Output {
        source: Source::Stdout,
        text: "OLD REPLAY".into(),
    })
    .unwrap();
    tx.send(Observation::Usage(ponya_core::adapter::UsageSample {
        scope: UsageScope::Turn,
        scope_id: OpaqueId::new(receipt.turn_id.get().to_string()).unwrap(),
        metric: Metric::Tokens,
        unit: Key::parse("tokens").unwrap(),
        basis: Basis::Reported,
        source: Key::parse("acp").unwrap(),
        amount: Decimal::parse("99").unwrap(),
        observed_seq: 1,
        partial: false,
    }))
    .unwrap();
    tx.send(Observation::ReplayBoundary).unwrap();
    tx.send(Observation::Output {
        source: Source::Stdout,
        text: "NEW LIVE".into(),
    })
    .unwrap();
    let events = wait_events(&core, receipt.task_id, 2);
    assert_eq!(events.len(), 2);
    assert!(!events.iter().any(|e| e.text.contains("OLD REPLAY")));
    assert_eq!(events[1].text, "NEW LIVE");
    let conn = Connection::open(_temp.state.join("history.sqlite")).unwrap();
    let usage_count: i64 = conn
        .query_row(
            "SELECT count(*) FROM usage WHERE task_id = ?1",
            [receipt.task_id.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        usage_count, 0,
        "replayed usage before the boundary is ignored"
    );
}

#[test]
fn history_pagination_cursors_and_bounds_are_enforced() {
    let (_temp, core, adapter, project, _clock) = setup();
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "paginate", 4);
    tx.send(Observation::ReplayBoundary).unwrap();
    for i in 0..6 {
        tx.send(Observation::Output {
            source: Source::Stdout,
            text: format!("line-{i}"),
        })
        .unwrap();
    }
    wait_events(&core, receipt.task_id, 7);
    let page1 = core.history_sync(receipt.task_id, 0, 3).unwrap();
    assert_eq!(page1.events.len(), 3);
    assert!(page1.has_more);
    assert_eq!(page1.next_after, 3);
    assert_eq!(page1.omitted_through, 0);
    let page2 = core
        .history_sync(receipt.task_id, page1.next_after, 3)
        .unwrap();
    assert_eq!(
        page2.events.iter().map(|e| e.seq).collect::<Vec<_>>(),
        vec![4, 5, 6]
    );
    assert!(page2.has_more);
    let page3 = core
        .history_sync(receipt.task_id, page2.next_after, 3)
        .unwrap();
    assert_eq!(
        page3.events.iter().map(|e| e.seq).collect::<Vec<_>>(),
        vec![7]
    );
    assert!(!page3.has_more);
    assert_eq!(page3.next_after, 7);
    assert!(matches!(
        core.history_sync(receipt.task_id, -1, 10),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        core.history_sync(receipt.task_id, 0, 0),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        core.history_sync(receipt.task_id, 0, 501),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        core.history_sync(TaskId(9999), 0, 10),
        Err(Error::Missing)
    ));
}

#[test]
fn subscription_catches_up_then_streams_live_events_without_gaps_or_duplicates() {
    let (_temp, core, adapter, project, _clock) = setup();
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "subscribe", 5);
    tx.send(Observation::ReplayBoundary).unwrap();
    tx.send(Observation::Output {
        source: Source::Stdout,
        text: "one".into(),
    })
    .unwrap();
    tx.send(Observation::Output {
        source: Source::Stdout,
        text: "two".into(),
    })
    .unwrap();
    wait_events(&core, receipt.task_id, 3);
    let mut after = BTreeMap::new();
    after.insert(receipt.task_id, 1);
    let subscription = core.subscribe_sync(Some(receipt.task_id), after).unwrap();
    let mut seen: BTreeSet<i64> = BTreeSet::new();
    // Catch-up events for seq 2 and 3 are already in the receiver.
    for _ in 0..2 {
        match subscription
            .receiver
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
        {
            CoreEvent::Event(event) => assert!(seen.insert(event.seq)),
            other => panic!("unexpected catch-up {other:?}"),
        }
    }
    assert_eq!(seen.iter().copied().collect::<Vec<_>>(), vec![2, 3]);
    tx.send(Observation::Output {
        source: Source::Stdout,
        text: "three".into(),
    })
    .unwrap();
    loop {
        match subscription
            .receiver
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
        {
            CoreEvent::Event(event) => {
                if seen.insert(event.seq) && event.seq >= 4 {
                    break;
                }
            }
            CoreEvent::TaskChanged(_) => {}
            other => panic!("unexpected live item {other:?}"),
        }
    }
    assert_eq!(seen.iter().copied().collect::<Vec<_>>(), vec![2, 3, 4]);
    assert_eq!(subscription.omitted.get(&receipt.task_id), Some(&0));
    assert!(matches!(
        core.subscribe_sync(Some(TaskId(9999)), BTreeMap::new()),
        Err(Error::Missing)
    ));
}

#[test]
fn malformed_oversized_and_binary_events_are_bounded_while_another_stream_advances() {
    let (_temp, core, adapter, project, _clock) = setup();
    let bad = adapter.add_stream();
    let good = adapter.add_stream();
    let bad_receipt = send(&core, project, "bad stream", 6);
    let good_receipt = send(&core, project, "good stream", 7);
    bad.send(Observation::ReplayBoundary).unwrap();
    bad.send(Observation::Malformed {
        text: "broken\u{0}frame".into(),
    })
    .unwrap();
    bad.send(Observation::Output {
        source: Source::Stdout,
        text: "z".repeat(MAX_EVENT_BYTES + 200),
    })
    .unwrap();
    good.send(Observation::ReplayBoundary).unwrap();
    good.send(Observation::Output {
        source: Source::Stdout,
        text: "healthy".into(),
    })
    .unwrap();
    let bad_events = wait_events(&core, bad_receipt.task_id, 3);
    let good_events = wait_events(&core, good_receipt.task_id, 2);
    assert!(bad_events[1].text.contains("[unparsed output]"));
    assert!(bad_events[1].truncated);
    assert!(bad_events[2].truncated);
    assert!(bad_events[2].text.len() <= MAX_EVENT_BYTES);
    assert_eq!(good_events[1].text, "healthy");
    assert!(!good_events[1].truncated);
    assert!(bad_events.iter().all(|e| !e.text.contains('\0')));
}

fn wait_terminal(core: &Core, task: TaskId) -> Turn {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Ok(detail) = core.inspect_sync(task) {
            if let Some(turn) = detail.turns.last() {
                if turn.state.is_terminal() {
                    return turn.clone();
                }
            }
        }
        if Instant::now() > deadline {
            panic!("timed out waiting for terminal state");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn completed_turn_retains_final_response_claim_evidence_and_elapsed_time() {
    let (_temp, core, adapter, project, clock) = setup();
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "Review tests", 100);
    tx.send(Observation::ReplayBoundary).unwrap();
    let events = wait_events(&core, receipt.task_id, 1);
    assert_eq!(events[0].kind, EventKind::Prompt);
    clock.advance(3_000);
    tx.send(Observation::Terminal {
        state: TurnState::Completed,
        text: Some("12 tests passed. I changed src/export.rs.".into()),
        reason: None,
    })
    .unwrap();
    let turn = wait_terminal(&core, receipt.task_id);
    assert_eq!(turn.state, TurnState::Completed);
    assert_eq!(turn.ended_at, Some(13_000));
    assert_eq!(turn.elapsed_ms, 3_000);
    assert!(!turn.partial);
    assert_eq!(
        turn.final_text.as_deref(),
        Some("12 tests passed. I changed src/export.rs.")
    );
    assert!(turn
        .outcome
        .iter()
        .any(|e| matches!(e, Evidence::AgentClaim { text } if text.contains("12 tests passed"))));
    assert!(
        turn.outcome.contains(&Evidence::Unverified),
        "a finished turn still labels the claim unverified"
    );
    let events = core.history_sync(receipt.task_id, 0, 50).unwrap().events;
    assert!(events
        .iter()
        .any(|e| e.kind == EventKind::Output && e.text.contains("12 tests passed")));
    let terminal_event = events.last().unwrap();
    assert_eq!(terminal_event.kind, EventKind::State);
    assert_eq!(terminal_event.text, "Turn finished");
}

#[test]
fn failure_interruption_and_terminal_immutability_stay_distinct() {
    let (_temp, core, adapter, project, clock) = setup();
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "Fail this", 101);
    tx.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core, receipt.task_id, 1);
    clock.advance(1_500);
    tx.send(Observation::Terminal {
        state: TurnState::Failed,
        text: None,
        reason: Some("Provider rejected the request".into()),
    })
    .unwrap();
    let turn = wait_terminal(&core, receipt.task_id);
    assert_eq!(turn.state, TurnState::Failed);
    assert_eq!(turn.elapsed_ms, 1_500);
    assert!(turn
        .failure
        .as_deref()
        .unwrap_or("")
        .contains("Provider rejected"));
    assert!(turn
        .outcome
        .iter()
        .any(|e| matches!(e, Evidence::Limitation { .. })));

    let temp2 = Temp::new();
    let adapter2 = Scripted::new();
    let clock2 = Arc::new(ManualClock::new(20_000));
    let core2 = Core::open_with_registry(
        &temp2.state,
        vec![preset()],
        vec![adapter2.clone() as Arc<dyn Adapter>],
        clock2.clone(),
    )
    .unwrap();
    let project2 = core2
        .save_project_sync(None, "Store".into(), temp2.dir())
        .unwrap();
    let tx2 = adapter2.add_stream();
    let r2 = send(&core2, project2.id, "Interrupt", 102);
    tx2.send(Observation::ReplayBoundary).unwrap();
    tx2.send(Observation::Activity {
        text: "working".into(),
    })
    .unwrap();
    wait_events(&core2, r2.task_id, 2);
    clock2.advance(400);
    tx2.send(Observation::Output {
        source: Source::Stdout,
        text: "still working".into(),
    })
    .unwrap();
    wait_events(&core2, r2.task_id, 3);
    clock2.advance(600);
    tx2.send(Observation::Terminal {
        state: TurnState::Interrupted,
        text: None,
        reason: Some("Agent closed without final evidence".into()),
    })
    .unwrap();
    let interrupted = wait_terminal(&core2, r2.task_id);
    assert_eq!(interrupted.state, TurnState::Interrupted);
    assert_eq!(
        interrupted.elapsed_ms, 400,
        "interrupted time freezes at the last live evidence"
    );
    assert!(interrupted.partial);
    assert!(interrupted.outcome.contains(&Evidence::Unverified));

    // Completed wins a tie and later terminal observations never rewrite it.
    let temp3 = Temp::new();
    let adapter3 = Scripted::new();
    let core3 = Core::open_with_registry(
        &temp3.state,
        vec![preset()],
        vec![adapter3.clone() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(30_000)),
    )
    .unwrap();
    let project3 = core3
        .save_project_sync(None, "Store".into(), temp3.dir())
        .unwrap();
    let tx3 = adapter3.add_stream();
    let r3 = send(&core3, project3.id, "Win race", 103);
    tx3.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core3, r3.task_id, 1);
    tx3.send(Observation::Terminal {
        state: TurnState::Completed,
        text: Some("Normal result".into()),
        reason: None,
    })
    .unwrap();
    let won = wait_terminal(&core3, r3.task_id);
    assert_eq!(won.state, TurnState::Completed);
    let _ = tx3.send(Observation::Terminal {
        state: TurnState::Failed,
        text: None,
        reason: Some("late failure".into()),
    });
    let after = core3.inspect_sync(r3.task_id).unwrap();
    assert_eq!(after.turns.last().unwrap().state, TurnState::Completed);
    assert_eq!(
        after.turns.last().unwrap().final_text.as_deref(),
        Some("Normal result")
    );
}

#[test]
fn denial_is_preserved_alongside_a_successful_final_response() {
    let (_temp, core, adapter, project, _clock) = setup();
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "Run examples", 104);
    tx.send(Observation::ReplayBoundary).unwrap();
    tx.send(Observation::Denial {
        tool: Some("shell".into()),
        reason: "command permission denied".into(),
    })
    .unwrap();
    tx.send(Observation::Terminal {
        state: TurnState::Completed,
        text: Some("Could not run the examples; I reviewed them instead.".into()),
        reason: None,
    })
    .unwrap();
    let turn = wait_terminal(&core, receipt.task_id);
    assert_eq!(turn.state, TurnState::Completed);
    assert!(turn
        .outcome
        .iter()
        .any(|e| matches!(e, Evidence::Denial { tool: Some(tool), .. } if tool == "shell")));
    assert!(turn
        .outcome
        .iter()
        .any(|e| matches!(e, Evidence::AgentClaim { text } if text.contains("Could not run"))));
    assert!(turn.outcome.contains(&Evidence::Unverified));
    let events = core.history_sync(receipt.task_id, 0, 50).unwrap().events;
    assert!(events
        .iter()
        .any(|e| e.kind == EventKind::Tool && e.text.contains("Denied shell")));
    let detail = core.inspect_sync(receipt.task_id).unwrap();
    assert_eq!(detail.turns.len(), 1);
    assert_eq!(
        detail
            .binding
            .as_ref()
            .unwrap()
            .session_id
            .as_ref()
            .unwrap()
            .as_str(),
        "session-1"
    );
}

fn wait_state(core: &Core, task: TaskId, state: TurnState) -> Turn {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Ok(detail) = core.inspect_sync(task) {
            if let Some(turn) = detail.turns.last() {
                if turn.state == state {
                    return turn.clone();
                }
            }
        }
        if Instant::now() > deadline {
            panic!("timed out waiting for {state:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn permission_request_waits_dedupes_and_clears_with_evidence() {
    let (_temp, core, adapter, project, clock) = setup();
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "Run refund tests", 200);
    tx.send(Observation::ReplayBoundary).unwrap();
    clock.advance(200);
    tx.send(Observation::PermissionRequest {
        key: Key::parse("perm-1").unwrap(),
        kind: RequestKind::Permission,
        reason: "run cargo test checkout::refunds".into(),
    })
    .unwrap();
    let waiting = wait_state(&core, receipt.task_id, TurnState::WaitingOnYou);
    assert_eq!(waiting.requests.len(), 1);
    assert_eq!(
        waiting.requests[0].reason,
        "run cargo test checkout::refunds"
    );
    // Repeated notification for the same key stays a single request.
    tx.send(Observation::PermissionRequest {
        key: Key::parse("perm-1").unwrap(),
        kind: RequestKind::Permission,
        reason: "run cargo test checkout::refunds".into(),
    })
    .unwrap();
    tx.send(Observation::Activity {
        text: "still waiting".into(),
    })
    .unwrap();
    let events = wait_events(&core, receipt.task_id, 4);
    let requests = core.inspect_sync(receipt.task_id).unwrap().turns[0]
        .requests
        .clone();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        core.inspect_sync(receipt.task_id).unwrap().turns[0].state,
        TurnState::WaitingOnYou
    );
    assert!(
        events
            .iter()
            .filter(|e| e.kind == EventKind::Request)
            .count()
            == 2,
        "duplicate notification updates one row but is observable once per event"
    );
    // A denial resolves the request, clears waiting and keeps evidence.
    tx.send(Observation::RequestResolved {
        key: Key::parse("perm-1").unwrap(),
        resolution: RequestResolution::Denied,
    })
    .unwrap();
    let running = wait_state(&core, receipt.task_id, TurnState::Running);
    assert!(running.requests.is_empty());
    assert!(running
        .outcome
        .iter()
        .any(|e| matches!(e, Evidence::Denial { tool: Some(tool), .. } if tool == "perm-1")));
    tx.send(Observation::Terminal {
        state: TurnState::Completed,
        text: Some("Could not run tests; reviewed instead.".into()),
        reason: None,
    })
    .unwrap();
    let finished = wait_terminal(&core, receipt.task_id);
    assert!(finished
        .outcome
        .iter()
        .any(|e| matches!(e, Evidence::Denial { .. })));

    // Expired request also becomes evidence and clears the wait.
    let tx2 = adapter.add_stream();
    let r2 = send(&core, project, "Ask then expire", 201);
    tx2.send(Observation::ReplayBoundary).unwrap();
    tx2.send(Observation::PermissionRequest {
        key: Key::parse("q-1").unwrap(),
        kind: RequestKind::Question,
        reason: "choose a path".into(),
    })
    .unwrap();
    wait_state(&core, r2.task_id, TurnState::WaitingOnYou);
    tx2.send(Observation::RequestResolved {
        key: Key::parse("q-1").unwrap(),
        resolution: RequestResolution::Expired,
    })
    .unwrap();
    let resumed = wait_state(&core, r2.task_id, TurnState::Running);
    assert!(resumed
        .outcome
        .iter()
        .any(|e| matches!(e, Evidence::ExpiredRequest { count: 1 })));
}

#[test]
fn stop_targets_only_the_intended_turn_and_confirms_cancellation() {
    let (_temp, core, adapter, project, clock) = setup();
    let tx1 = adapter.add_stream();
    let tx2 = adapter.add_stream();
    let first = send(&core, project, "stop me", 202);
    let second = send(&core, project, "leave me running", 203);
    tx1.send(Observation::ReplayBoundary).unwrap();
    tx2.send(Observation::ReplayBoundary).unwrap();
    tx1.send(Observation::PermissionRequest {
        key: Key::parse("perm-1").unwrap(),
        kind: RequestKind::Permission,
        reason: "run tests".into(),
    })
    .unwrap();
    tx2.send(Observation::Output {
        source: Source::Stdout,
        text: "unaffected".into(),
    })
    .unwrap();
    wait_state(&core, first.task_id, TurnState::WaitingOnYou);
    wait_events(&core, second.task_id, 2);
    clock.advance(500);
    let stopping = core.stop_sync(first.task_id, first.turn_id).unwrap();
    assert_eq!(stopping.state, TurnState::Stopping);
    assert_eq!(stopping.stop_requested_at, Some(10_500));
    assert_eq!(adapter.cancels.load(Ordering::SeqCst), 1);
    // Late request cannot override stopping or enable a second Stop.
    tx1.send(Observation::PermissionRequest {
        key: Key::parse("late").unwrap(),
        kind: RequestKind::Permission,
        reason: "late".into(),
    })
    .unwrap();
    let still_stopping = wait_state(&core, first.task_id, TurnState::Stopping);
    assert!(!still_stopping.requests.iter().any(|r| r.key == "late"));
    assert!(matches!(
        core.stop_sync(first.task_id, first.turn_id),
        Err(Error::Stopping)
    ));
    assert_eq!(adapter.cancels.load(Ordering::SeqCst), 1);
    // Pending ACP permissions receive only cancelled when the user stops.
    tx1.send(Observation::RequestResolved {
        key: Key::parse("perm-1").unwrap(),
        resolution: RequestResolution::Cancelled,
    })
    .unwrap();
    tx1.send(Observation::Terminal {
        state: TurnState::Killed,
        text: None,
        reason: Some("Cancelled by user".into()),
    })
    .unwrap();
    let killed = wait_terminal(&core, first.task_id);
    assert_eq!(killed.state, TurnState::Killed);
    assert_eq!(killed.ended_at, Some(10_500));
    assert!(!killed.partial);
    assert!(killed.requests.is_empty());
    assert!(matches!(
        core.stop_sync(first.task_id, first.turn_id),
        Err(Error::Inactive)
    ));
    // The other task and its stream continue.
    tx2.send(Observation::Output {
        source: Source::Stdout,
        text: "still working".into(),
    })
    .unwrap();
    let events2 = wait_events(&core, second.task_id, 3);
    assert_eq!(events2.last().unwrap().text, "still working");
    assert_eq!(
        core.inspect_sync(second.task_id).unwrap().turns[0].state,
        TurnState::Running
    );
    assert!(matches!(
        core.stop_sync(TaskId(9999), first.turn_id),
        Err(Error::Missing)
    ));
}

#[test]
fn stop_deadline_and_contact_loss_become_unknown_not_killed() {
    let (_temp, core, adapter, project, clock) = setup();
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "stop timeout", 204);
    tx.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core, receipt.task_id, 1);
    clock.advance(500);
    let stopping = core.stop_sync(receipt.task_id, receipt.turn_id).unwrap();
    assert_eq!(stopping.state, TurnState::Stopping);
    clock.advance(9_999);
    assert_eq!(core.tick_deadlines_sync().unwrap(), 0);
    assert_eq!(
        core.inspect_sync(receipt.task_id).unwrap().turns[0].state,
        TurnState::Stopping
    );
    clock.advance(1);
    assert_eq!(core.tick_deadlines_sync().unwrap(), 1);
    let unknown = core.inspect_sync(receipt.task_id).unwrap().turns[0].clone();
    assert_eq!(unknown.state, TurnState::Unknown);
    assert!(unknown.partial);
    assert_eq!(
        unknown.elapsed_ms, 500,
        "duration freezes at last live evidence"
    );
    assert!(matches!(
        core.stop_sync(receipt.task_id, receipt.turn_id),
        Err(Error::OwnershipUnknown)
    ));

    // A stop that loses contact immediately is also unknown, never killed.
    let temp2 = Temp::new();
    let adapter2 = Scripted::new();
    adapter2.set_cancel(ControlResult::ContactLost);
    let core2 = Core::open_with_registry(
        &temp2.state,
        vec![preset()],
        vec![adapter2.clone() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(20_000)),
    )
    .unwrap();
    let project2 = core2
        .save_project_sync(None, "Store".into(), temp2.dir())
        .unwrap();
    let tx2 = adapter2.add_stream();
    let r2 = send(&core2, project2.id, "lost cancel", 205);
    tx2.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core2, r2.task_id, 1);
    let lost = core2.stop_sync(r2.task_id, r2.turn_id).unwrap();
    assert_eq!(lost.state, TurnState::Unknown);
    assert!(lost.partial);
    assert!(lost.outcome.is_empty());
}

fn usage(
    scope: UsageScope,
    scope_id: &str,
    metric: Metric,
    unit: &str,
    basis: Basis,
    amount: &str,
    observed_seq: i64,
) -> Observation {
    Observation::Usage(ponya_core::adapter::UsageSample {
        scope,
        scope_id: OpaqueId::new(scope_id).unwrap(),
        metric,
        unit: Key::parse(unit).unwrap(),
        basis,
        source: Key::parse("acp").unwrap(),
        amount: Decimal::parse(amount).unwrap(),
        observed_seq,
        partial: false,
    })
}
fn wait_metric(core: &Core, task: TaskId, condition: impl Fn(&TaskMetrics) -> bool) -> TaskDetail {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let detail = core.inspect_sync(task).unwrap();
        if condition(&detail.metrics) {
            return detail;
        }
        if Instant::now() > deadline {
            panic!("timed out waiting for metrics: {:?}", detail.metrics);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn usage_snapshots_replace_duplicate_stale_and_overlap_without_double_counting() {
    let (_temp, core, adapter, project, _clock) = setup();
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "Measure work", 300);
    tx.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core, receipt.task_id, 1);
    let turn_scope = receipt.turn_id.get().to_string();
    tx.send(usage(
        UsageScope::Turn,
        &turn_scope,
        Metric::Tokens,
        "tokens",
        Basis::Reported,
        "2400",
        1,
    ))
    .unwrap();
    tx.send(usage(
        UsageScope::Turn,
        &turn_scope,
        Metric::Tokens,
        "tokens",
        Basis::Reported,
        "2500",
        2,
    ))
    .unwrap();
    tx.send(usage(
        UsageScope::Turn,
        &turn_scope,
        Metric::Tokens,
        "tokens",
        Basis::Reported,
        "99999",
        1,
    ))
    .unwrap();
    tx.send(usage(
        UsageScope::Turn,
        &turn_scope,
        Metric::Cost,
        "USD",
        Basis::Reported,
        "0.04",
        2,
    ))
    .unwrap();
    tx.send(usage(
        UsageScope::Turn,
        &turn_scope,
        Metric::Cost,
        "USD",
        Basis::Estimated,
        "0.01",
        3,
    ))
    .unwrap();
    tx.send(usage(
        UsageScope::SessionWithChildren,
        "fake:session-1",
        Metric::Tokens,
        "tokens",
        Basis::Reported,
        "99999",
        5,
    ))
    .unwrap();
    tx.send(usage(
        UsageScope::Context,
        "context-1",
        Metric::Used,
        "tokens",
        Basis::Reported,
        "1200",
        1,
    ))
    .unwrap();
    tx.send(usage(
        UsageScope::Quota,
        "quota-1",
        Metric::Capacity,
        "tokens",
        Basis::Reported,
        "100000",
        1,
    ))
    .unwrap();
    tx.send(usage(
        UsageScope::Turn,
        "not-this-turn",
        Metric::Tokens,
        "tokens",
        Basis::Reported,
        "77777",
        9,
    ))
    .unwrap();
    wait_metric(&core, receipt.task_id, |m| {
        m.tokens == Some(2500) && m.cost.is_some() && m.estimated_cost.is_some()
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while core.inspect_sync(receipt.task_id).unwrap().usage.len() < 6 {
        if Instant::now() > deadline {
            panic!("timed out waiting for all fixture usage rows");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let detail = core.inspect_sync(receipt.task_id).unwrap();
    let metrics = &detail.metrics;
    assert_eq!(
        metrics.tokens,
        Some(2500),
        "the latest snapshot replaces earlier and overlapping session rows are not summed"
    );
    assert!(!metrics.tokens_partial);
    assert_eq!(metrics.cost.as_ref().map(Decimal::as_str), Some("0.04"));
    assert_eq!(
        metrics.estimated_cost.as_ref().map(Decimal::as_str),
        Some("0.01")
    );
    assert_eq!(metrics.currency.as_deref(), Some("USD"));
    assert_eq!(metrics.cost_basis, Some(Basis::Reported));
    assert_eq!(detail.usage.len(), 6, "turn tokens, turn cost (two bases), session, context, quota; stale/invalid rows were ignored");
    assert!(detail
        .usage
        .iter()
        .any(|row| row.scope == UsageScope::SessionWithChildren && row.amount.as_str() == "99999"));
    assert!(!detail
        .usage
        .iter()
        .any(|row| row.amount.as_str() == "77777"));
}

#[test]
fn missing_usage_is_unavailable_while_reported_zero_is_an_actual_zero() {
    let (_temp, core, adapter, project, _clock) = setup();
    let tx_missing = adapter.add_stream();
    let missing = send(&core, project, "No usage reported", 301);
    tx_missing.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core, missing.task_id, 1);
    let detail = core.inspect_sync(missing.task_id).unwrap();
    assert_eq!(detail.metrics.tokens, None);
    assert_eq!(detail.metrics.cost, None);
    assert!(!detail.metrics.usage_complete);
    assert_eq!(
        detail.turns[0].state,
        TurnState::Running,
        "elapsed time is still shown while usage is unavailable"
    );

    let tx_zero = adapter.add_stream();
    let zero = send(&core, project, "Reported zero", 302);
    tx_zero.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core, zero.task_id, 1);
    let turn_scope = zero.turn_id.get().to_string();
    tx_zero
        .send(usage(
            UsageScope::Turn,
            &turn_scope,
            Metric::Tokens,
            "tokens",
            Basis::Reported,
            "0",
            1,
        ))
        .unwrap();
    tx_zero
        .send(usage(
            UsageScope::Turn,
            &turn_scope,
            Metric::Cost,
            "USD",
            Basis::Reported,
            "0.00",
            1,
        ))
        .unwrap();
    let zero_detail = wait_metric(&core, zero.task_id, |m| {
        m.tokens.is_some() && m.cost.is_some()
    });
    assert_eq!(zero_detail.metrics.tokens, Some(0));
    assert_eq!(
        zero_detail.metrics.cost.as_ref().map(Decimal::as_str),
        Some("0")
    );
    assert_eq!(zero_detail.metrics.currency.as_deref(), Some("USD"));
    assert!(!zero_detail.metrics.tokens_partial);
    assert!(!zero_detail.metrics.cost_partial);
}

fn seed_second_turn(state: &Path, task: TaskId) -> TurnId {
    let conn = Connection::open(state.join("history.sqlite")).unwrap();
    conn.execute(
        "INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at, ended_at, elapsed_ms, partial, evidence_json, delivery) VALUES (?1, 2, ?2, 'completed', 100, 300, 300, 200, 0, '[]', 'sent')",
        rusqlite::params![task.get(), Uuid::from_u128(999).to_string()],
    ).unwrap();
    TurnId::new(conn.last_insert_rowid()).unwrap()
}

#[test]
fn per_turn_metrics_sum_across_turns_mark_partial_coverage_and_reject_mixed_currencies() {
    let (temp, core, adapter, project, _clock) = setup();
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "Two turns", 303);
    tx.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core, receipt.task_id, 1);
    let turn1_scope = receipt.turn_id.get().to_string();
    tx.send(usage(
        UsageScope::Turn,
        &turn1_scope,
        Metric::Tokens,
        "tokens",
        Basis::Reported,
        "120",
        1,
    ))
    .unwrap();
    tx.send(usage(
        UsageScope::Turn,
        &turn1_scope,
        Metric::Cost,
        "USD",
        Basis::Reported,
        "0.10",
        1,
    ))
    .unwrap();
    wait_metric(&core, receipt.task_id, |m| {
        m.tokens == Some(120) && m.cost.is_some()
    });
    let turn2 = seed_second_turn(&temp.state, receipt.task_id);
    let conn = Connection::open(temp.state.join("history.sqlite")).unwrap();
    conn.execute("INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial) VALUES (?1, 'turn', ?2, 'tokens', 'tokens', 'reported', 'acp', '240', 1, 0)", rusqlite::params![receipt.task_id.get(), turn2.get().to_string()]).unwrap();
    conn.execute("INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial) VALUES (?1, 'turn', ?2, 'cost', 'EUR', 'reported', 'acp', '0.20', 1, 0)", rusqlite::params![receipt.task_id.get(), turn2.get().to_string()]).unwrap();
    let detail = core.inspect_sync(receipt.task_id).unwrap();
    assert_eq!(detail.turns.len(), 2);
    assert_eq!(detail.metrics.tokens, Some(360));
    assert!(
        !detail.metrics.tokens_partial,
        "both turns have a token total"
    );
    assert_eq!(
        detail.metrics.cost, None,
        "mixed USD and EUR amounts are never added"
    );
    assert!(detail.metrics.cost_partial);
    assert_eq!(detail.metrics.currency, None);
    conn.execute(
        "DELETE FROM usage WHERE task_id = ?1 AND unit = 'tokens' AND scope_id = ?2",
        rusqlite::params![receipt.task_id.get(), turn2.get().to_string()],
    )
    .unwrap();
    let partial = core.inspect_sync(receipt.task_id).unwrap();
    assert_eq!(partial.metrics.tokens, Some(120));
    assert!(
        partial.metrics.tokens_partial,
        "a missing turn total marks coverage partial instead of inventing zero"
    );
}

#[test]
fn turn_timing_outcome_and_usage_survive_reopen() {
    let (_temp, core, adapter, project, _clock) = setup();
    let state = _temp.state.join("history.sqlite");
    let tx = adapter.add_stream();
    let receipt = send(&core, project, "Persist evidence", 304);
    tx.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core, receipt.task_id, 1);
    let turn_scope = receipt.turn_id.get().to_string();
    tx.send(usage(
        UsageScope::Turn,
        &turn_scope,
        Metric::Tokens,
        "tokens",
        Basis::Reported,
        "780",
        1,
    ))
    .unwrap();
    tx.send(Observation::Terminal {
        state: TurnState::Completed,
        text: Some("Done and reported".into()),
        reason: None,
    })
    .unwrap();
    wait_metric(&core, receipt.task_id, |m| {
        m.tokens == Some(780)
            && core.inspect_sync(receipt.task_id).unwrap().turns[0].state == TurnState::Completed
    });
    drop(tx);
    drop(core);
    let state_dir = _temp.state.clone();
    let adapter2 = Scripted::new();
    let core2 = {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match Core::open_with_registry(
                &state_dir,
                vec![preset()],
                vec![adapter2.clone() as Arc<dyn Adapter>],
                Arc::new(ManualClock::new(20_000)),
            ) {
                Ok(core) => break core,
                Err(Error::AlreadyOpen) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(error) => panic!("reopen failed: {error}"),
            }
        }
    };
    let detail = core2.inspect_sync(receipt.task_id).unwrap();
    assert_eq!(detail.turns.len(), 1);
    let turn = &detail.turns[0];
    assert_eq!(turn.state, TurnState::Completed);
    assert_eq!(turn.final_text.as_deref(), Some("Done and reported"));
    assert!(turn.ended_at.is_some() && turn.elapsed_ms >= 0);
    assert!(turn.outcome.contains(&Evidence::Unverified));
    assert_eq!(detail.metrics.tokens, Some(780));
    assert!(detail
        .usage
        .iter()
        .any(|row| row.scope == UsageScope::Turn && row.amount.as_str() == "780"));
    assert!(Connection::open(&state).is_ok());
}
