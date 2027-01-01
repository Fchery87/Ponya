//! Ticket 10: restart recovery and read-only reconciliation of uncertain turns.

use ponya_core::adapter::{
    Adapter, AgentHandle, CheckResult, ConnectResult, ConnectTarget, ControlResult, Observation,
};
use ponya_core::api::{Error, Target};
use ponya_core::model::*;
use ponya_core::{Core, ManualClock};
use std::collections::VecDeque;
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
        let root = std::env::temp_dir().join(format!("ponya-recovery-{}-{id}", std::process::id()));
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
    fn close(&self) {}
}
struct CheckAdapter {
    check: Mutex<CheckResult>,
    queue: Mutex<VecDeque<mpsc::Receiver<Observation>>>,
    connects: AtomicUsize,
    delivers: AtomicUsize,
    cancels: AtomicUsize,
    checks: AtomicUsize,
    session: AtomicUsize,
}
impl CheckAdapter {
    fn new(check: CheckResult) -> Arc<Self> {
        Arc::new(Self {
            check: Mutex::new(check),
            queue: Mutex::new(VecDeque::new()),
            connects: AtomicUsize::new(0),
            delivers: AtomicUsize::new(0),
            cancels: AtomicUsize::new(0),
            checks: AtomicUsize::new(0),
            session: AtomicUsize::new(0),
        })
    }
    fn make_stream(&self) -> mpsc::Sender<Observation> {
        let (tx, rx) = mpsc::channel();
        self.queue.lock().unwrap().push_back(rx);
        tx
    }
    fn set_check(&self, result: CheckResult) {
        *self.check.lock().unwrap() = result;
    }
    fn capabilities(&self) -> Capabilities {
        let k = |s| Key::parse(s).unwrap();
        Capabilities {
            adapter: k("fake"),
            transport: Transport::Acp,
            models: vec![],
            default_model: None,
            efforts: vec![],
            policy: PolicyInfo::unknown(),
            supports_resume: true,
            existing_session_only: true,
            supports_usage: true,
            supports_usage_cost: false,
        }
    }
}
impl Adapter for CheckAdapter {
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
            .ok_or_else(|| Error::SetupFailed("no stream queued".into()))?;
        let n = self.session.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(ConnectResult {
            handle: Arc::new(Handle {
                receiver: Mutex::new(Some(rx)),
            }),
            binding: Binding {
                task_id: target.binding().map(|b| b.task_id).unwrap_or(TaskId(1)),
                adapter: Key::parse("fake").unwrap(),
                transport: Transport::Acp,
                executable: target.preset().executable.clone(),
                args: target.preset().args.clone(),
                version: "fake-1".into(),
                account: None,
                session_id: Some(OpaqueId::new(format!("sess-{n}")).unwrap()),
                session_key: Some(OpaqueId::new(format!("fake:sess-{n}")).unwrap()),
            },
            selected_model: None,
            selected_effort: None,
        })
    }
    fn deliver(
        &self,
        _handle: &Arc<dyn AgentHandle>,
        _turn: &Turn,
        _prompt: &str,
    ) -> Result<Delivery, Error> {
        self.delivers.fetch_add(1, Ordering::SeqCst);
        Ok(Delivery::Sent)
    }
    fn observe(
        &self,
        handle: Arc<dyn AgentHandle>,
    ) -> Box<dyn Iterator<Item = Observation> + Send> {
        handle.observations()
    }
    fn cancel(&self, _handle: &Arc<dyn AgentHandle>, _turn: &Turn) -> ControlResult {
        self.cancels.fetch_add(1, Ordering::SeqCst);
        ControlResult::Requested
    }
    fn check(
        &self,
        _preset: &Preset,
        _binding: &Binding,
        _dir: &Path,
        _turn: &Turn,
    ) -> CheckResult {
        self.checks.fetch_add(1, Ordering::SeqCst);
        self.check.lock().unwrap().clone()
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
fn open_retry(state: &Path, adapter: Arc<CheckAdapter>, clock: Arc<ManualClock>) -> Core {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match Core::open_with_registry(
            state,
            vec![preset()],
            vec![adapter.clone() as Arc<dyn Adapter>],
            clock.clone(),
        ) {
            Ok(core) => return core,
            Err(Error::AlreadyOpen) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(error) => panic!("open failed: {error}"),
        }
    }
}
fn wait_events(core: &Core, task: TaskId, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while core
        .history_sync(task, 0, 100)
        .map(|p| p.events.len())
        .unwrap_or(0)
        < count
    {
        if Instant::now() > deadline {
            panic!("timed out waiting for events");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn crashed_turn(temp: &Temp, clock: Arc<ManualClock>) -> (TaskId, TurnId, Arc<CheckAdapter>) {
    let adapter = CheckAdapter::new(CheckResult::Inconclusive);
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
    let tx = adapter.make_stream();
    let receipt = core
        .send_sync(
            Uuid::from_u128(500),
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            Selection::default(),
            "work".into(),
        )
        .unwrap();
    tx.send(Observation::ReplayBoundary).unwrap();
    clock.advance(700);
    tx.send(Observation::Output {
        source: Source::Stdout,
        text: "partial output".into(),
    })
    .unwrap();
    wait_events(&core, receipt.task_id, 2);
    drop(tx);
    drop(core);
    (receipt.task_id, receipt.turn_id, adapter)
}

#[test]
fn restart_marks_active_turns_unknown_and_never_resubmits() {
    let temp = Temp::new();
    let clock = Arc::new(ManualClock::new(50_000));
    let (task, turn, _old) = crashed_turn(&temp, clock.clone());
    let adapter = CheckAdapter::new(CheckResult::Inconclusive);
    let core = open_retry(&temp.state, adapter.clone(), clock);
    let detail = core.inspect_sync(task).unwrap();
    let recovered = &detail.turns[0];
    assert_eq!(recovered.id, turn);
    assert_eq!(recovered.state, TurnState::Unknown);
    assert!(recovered.partial);
    assert_eq!(
        recovered.elapsed_ms, 700,
        "duration freezes at last confirmed live activity"
    );
    assert_eq!(recovered.current.as_deref(), Some("partial output"));
    assert_eq!(
        adapter.connects.load(Ordering::SeqCst),
        0,
        "opening history does not connect"
    );
    assert_eq!(
        adapter.delivers.load(Ordering::SeqCst),
        0,
        "opening history never resubmits a prompt"
    );
    assert_eq!(adapter.checks.load(Ordering::SeqCst), 0);
}

#[test]
fn reconcile_can_restore_a_verified_live_turn_with_its_exact_identity() {
    let temp = Temp::new();
    let clock = Arc::new(ManualClock::new(60_000));
    let (task, turn, _) = crashed_turn(&temp, clock.clone());
    let adapter = CheckAdapter::new(CheckResult::Inconclusive);
    let core = open_retry(&temp.state, adapter.clone(), clock.clone());
    adapter.set_check(CheckResult::VerifiedLive {
        waiting: false,
        note: Some("Session reattached and still running".into()),
        handle: None,
    });
    clock.advance(200);
    let restored = core.reconcile_sync(task, turn).unwrap();
    assert_eq!(restored.state, TurnState::Running);
    assert_eq!(
        restored.current.as_deref(),
        Some("Session reattached and still running")
    );
    assert!(!restored.partial);
    assert_eq!(restored.ended_at, None);
    assert_eq!(adapter.checks.load(Ordering::SeqCst), 1);
    assert_eq!(adapter.delivers.load(Ordering::SeqCst), 0);
    assert_eq!(adapter.cancels.load(Ordering::SeqCst), 0);
    assert!(
        matches!(core.stop_sync(task, turn), Err(Error::OwnershipUnknown)),
        "a verified state without a live handle cannot be stopped blindly"
    );
}

#[test]
fn reconcile_accepts_terminal_evidence_and_inactive_without_result() {
    let temp = Temp::new();
    let clock = Arc::new(ManualClock::new(70_000));
    let (task, turn, _) = crashed_turn(&temp, clock.clone());
    let adapter = CheckAdapter::new(CheckResult::Terminal {
        state: TurnState::Completed,
        text: Some("Recovered exact result".into()),
        reason: None,
    });
    let core = open_retry(&temp.state, adapter.clone(), clock.clone());
    let restored = core.reconcile_sync(task, turn).unwrap();
    assert_eq!(restored.state, TurnState::Completed);
    assert_eq!(
        restored.final_text.as_deref(),
        Some("Recovered exact result")
    );
    assert_eq!(adapter.delivers.load(Ordering::SeqCst), 0);
    assert_eq!(adapter.cancels.load(Ordering::SeqCst), 0);

    let temp2 = Temp::new();
    let clock2 = Arc::new(ManualClock::new(80_000));
    let (task2, turn2, _) = crashed_turn(&temp2, clock2.clone());
    let adapter2 = CheckAdapter::new(CheckResult::InactiveWithoutResult);
    let core2 = open_retry(&temp2.state, adapter2.clone(), clock2);
    let interrupted = core2.reconcile_sync(task2, turn2).unwrap();
    assert_eq!(interrupted.state, TurnState::Interrupted);
    assert!(interrupted.ended_at.is_some());
    assert!(interrupted.partial);
    assert!(interrupted.outcome.contains(&Evidence::Unverified));
    assert_eq!(adapter2.delivers.load(Ordering::SeqCst), 0);
}

#[test]
fn inconclusive_reconciliation_keeps_unknown_and_blocks_resume() {
    let temp = Temp::new();
    let clock = Arc::new(ManualClock::new(90_000));
    let (task, turn, _) = crashed_turn(&temp, clock.clone());
    let adapter = CheckAdapter::new(CheckResult::Inconclusive);
    let core = open_retry(&temp.state, adapter.clone(), clock);
    let still = core.reconcile_sync(task, turn).unwrap();
    assert_eq!(still.state, TurnState::Unknown);
    assert!(still.partial);
    assert_eq!(adapter.checks.load(Ordering::SeqCst), 1);
    assert!(matches!(
        core.prepare_sync(
            Target::Resume {
                task,
                previous: turn
            },
            Selection::default()
        ),
        Err(Error::OwnershipUnknown)
    ));
    let blocked = core
        .send_sync(
            Uuid::from_u128(600),
            Target::Resume {
                task,
                previous: turn,
            },
            Selection::default(),
            "should not send".into(),
        )
        .unwrap_err();
    assert!(matches!(blocked, Error::OwnershipUnknown));
    assert_eq!(
        adapter.delivers.load(Ordering::SeqCst),
        0,
        "reconciliation never sends a prompt"
    );
    assert_eq!(adapter.connects.load(Ordering::SeqCst), 0);
}

#[test]
fn recorded_stop_intent_stays_blocked_after_restart_and_never_replays_cancel() {
    let temp = Temp::new();
    let clock = Arc::new(ManualClock::new(100_000));
    let adapter1 = CheckAdapter::new(CheckResult::Inconclusive);
    let core1 = Core::open_with_registry(
        &temp.state,
        vec![preset()],
        vec![adapter1.clone() as Arc<dyn Adapter>],
        clock.clone(),
    )
    .unwrap();
    let project = core1
        .save_project_sync(None, "Store".into(), temp.dir())
        .unwrap();
    let tx = adapter1.make_stream();
    let receipt = core1
        .send_sync(
            Uuid::from_u128(700),
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            Selection::default(),
            "stop then crash".into(),
        )
        .unwrap();
    tx.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core1, receipt.task_id, 1);
    clock.advance(500);
    let stopping = core1.stop_sync(receipt.task_id, receipt.turn_id).unwrap();
    assert_eq!(stopping.state, TurnState::Stopping);
    assert_eq!(adapter1.cancels.load(Ordering::SeqCst), 1);
    drop(tx);
    drop(core1);

    let adapter2 = CheckAdapter::new(CheckResult::VerifiedLive {
        waiting: false,
        note: None,
        handle: Some(Arc::new(Handle {
            receiver: Mutex::new(None),
        })),
    });
    let core2 = open_retry(&temp.state, adapter2.clone(), clock.clone());
    let after_restart = core2.inspect_sync(receipt.task_id).unwrap().turns[0].clone();
    assert_eq!(after_restart.stop_requested_at, Some(100_500));
    assert_eq!(
        after_restart.state,
        TurnState::Unknown,
        "active turns are reconciled before dispatch"
    );
    let verified = core2
        .reconcile_sync(receipt.task_id, receipt.turn_id)
        .unwrap();
    assert_eq!(
        verified.state,
        TurnState::Stopping,
        "recorded Stop intent remains blocked pending confirmation"
    );
    assert_eq!(
        adapter2.cancels.load(Ordering::SeqCst),
        0,
        "Restart never replays cancellation"
    );
    assert_eq!(adapter2.delivers.load(Ordering::SeqCst), 0);
    assert!(matches!(
        core2.stop_sync(receipt.task_id, receipt.turn_id),
        Err(Error::Stopping)
    ));
    clock.advance(10_000);
    assert_eq!(core2.tick_deadlines_sync().unwrap(), 1);
    let expired = core2.inspect_sync(receipt.task_id).unwrap().turns[0].clone();
    assert_eq!(expired.state, TurnState::Unknown);
    assert!(expired.partial);
}
