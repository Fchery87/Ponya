//! Ticket 11: exact existing-session-only resume.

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
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
        let root = std::env::temp_dir().join(format!("ponya-resume-{}-{id}", std::process::id()));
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
struct AdapterState {
    resume_ok: bool,
    omit_session: bool,
    mismatch: AtomicBool,
    queue: Mutex<VecDeque<mpsc::Receiver<Observation>>>,
    prompts: Mutex<Vec<String>>,
    targets: Mutex<Vec<ConnectTarget>>,
    connects: AtomicUsize,
    delivers: AtomicUsize,
    sessions: AtomicUsize,
}
struct ResumeAdapter {
    state: AdapterState,
}
impl ResumeAdapter {
    fn new(resume_ok: bool, omit_session: bool) -> Arc<Self> {
        Arc::new(Self {
            state: AdapterState {
                resume_ok,
                omit_session,
                mismatch: AtomicBool::new(false),
                queue: Mutex::new(VecDeque::new()),
                prompts: Mutex::new(Vec::new()),
                targets: Mutex::new(Vec::new()),
                connects: AtomicUsize::new(0),
                delivers: AtomicUsize::new(0),
                sessions: AtomicUsize::new(0),
            },
        })
    }
    fn make_stream(&self) -> mpsc::Sender<Observation> {
        let (tx, rx) = mpsc::channel();
        self.state.queue.lock().unwrap().push_back(rx);
        tx
    }
    fn set_mismatch(&self, value: bool) {
        self.state.mismatch.store(value, Ordering::SeqCst);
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
            supports_resume: self.state.resume_ok,
            existing_session_only: self.state.resume_ok,
            supports_usage: true,
            supports_usage_cost: true,
        }
    }
}
impl Adapter for ResumeAdapter {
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
        self.state.connects.fetch_add(1, Ordering::SeqCst);
        let rx = self
            .state
            .queue
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| Error::SetupFailed("no stream queued".into()))?;
        let preset = target.preset().clone();
        let binding = match &target {
            ConnectTarget::New { .. } => {
                let n = self.state.sessions.fetch_add(1, Ordering::SeqCst) + 1;
                Binding {
                    task_id: TaskId(1),
                    adapter: Key::parse("fake").unwrap(),
                    transport: Transport::Acp,
                    executable: preset.executable.clone(),
                    args: preset.args.clone(),
                    version: "fake-1".into(),
                    account: None,
                    session_id: if self.state.omit_session {
                        None
                    } else {
                        Some(OpaqueId::new(format!("session-{n}")).unwrap())
                    },
                    session_key: if self.state.omit_session {
                        None
                    } else {
                        Some(OpaqueId::new(format!("fake:session-{n}")).unwrap())
                    },
                }
            }
            ConnectTarget::Resume { binding, .. } => {
                let mut b = binding.clone();
                if self.state.mismatch.load(Ordering::SeqCst) {
                    b.session_id = Some(OpaqueId::new("different-session").unwrap());
                    b.session_key = Some(OpaqueId::new("fake:different-session").unwrap());
                }
                b
            }
        };
        self.state.targets.lock().unwrap().push(target);
        Ok(ConnectResult {
            handle: Arc::new(Handle {
                receiver: Mutex::new(Some(rx)),
            }),
            binding,
            selected_model: None,
            selected_effort: None,
        })
    }
    fn deliver(
        &self,
        _handle: &Arc<dyn AgentHandle>,
        _turn: &Turn,
        prompt: &str,
    ) -> Result<Delivery, Error> {
        self.state.delivers.fetch_add(1, Ordering::SeqCst);
        self.state.prompts.lock().unwrap().push(prompt.to_owned());
        Ok(Delivery::Sent)
    }
    fn observe(
        &self,
        handle: Arc<dyn AgentHandle>,
    ) -> Box<dyn Iterator<Item = Observation> + Send> {
        handle.observations()
    }
    fn cancel(&self, _handle: &Arc<dyn AgentHandle>, _turn: &Turn) -> ControlResult {
        ControlResult::Requested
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
fn setup(resume_ok: bool, omit_session: bool) -> (Temp, Core, Arc<ResumeAdapter>, ProjectId) {
    let temp = Temp::new();
    let adapter = ResumeAdapter::new(resume_ok, omit_session);
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset()],
        vec![adapter.clone() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(20_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir())
        .unwrap()
        .id;
    (temp, core, adapter, project)
}
fn send_new(core: &Core, project: ProjectId, prompt: &str, seed: u128) -> SendReceipt {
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
fn send_resume(
    core: &Core,
    task: TaskId,
    previous: TurnId,
    prompt: &str,
    seed: u128,
) -> Result<SendReceipt, Error> {
    core.send_sync(
        Uuid::from_u128(seed),
        Target::Resume { task, previous },
        Selection::default(),
        prompt.into(),
    )
}
fn wait_events(core: &Core, task: TaskId, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while core
        .history_sync(task, 0, 500)
        .map(|p| p.events.len())
        .unwrap_or(0)
        < count
    {
        if Instant::now() > deadline {
            panic!("timed out waiting for {count} events");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn finish_turn(
    core: &Core,
    task: TaskId,
    turn: TurnId,
    tx: &mpsc::Sender<Observation>,
    text: &str,
    expected_events: usize,
) {
    tx.send(Observation::ReplayBoundary).unwrap();
    tx.send(Observation::Output {
        source: Source::Stdout,
        text: "streamed output".into(),
    })
    .unwrap();
    wait_events(core, task, expected_events);
    tx.send(Observation::Terminal {
        state: TurnState::Completed,
        text: Some(text.into()),
        reason: None,
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let latest = core
            .inspect_sync(task)
            .unwrap()
            .turns
            .last()
            .cloned()
            .unwrap();
        if latest.id == turn && latest.state.is_terminal() {
            return;
        }
        if Instant::now() > deadline {
            panic!("timed out waiting for terminal");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn follow_up_resumes_exact_binding_and_retains_history_and_the_same_task() {
    let (temp, core, adapter, project) = setup(true, false);
    let tx1 = adapter.make_stream();
    let first = send_new(&core, project, "First instruction", 1);
    finish_turn(&core, first.task_id, first.turn_id, &tx1, "First result", 2);
    let before = core.inspect_sync(first.task_id).unwrap();
    let original_session = before.binding.as_ref().unwrap().session_id.clone();
    assert_eq!(before.turns.len(), 1);
    assert_eq!(adapter.state.prompts.lock().unwrap().len(), 1);

    let tx2 = adapter.make_stream();
    let second = send_resume(
        &core,
        first.task_id,
        first.turn_id,
        "Follow-up instruction",
        2,
    )
    .unwrap();
    assert_eq!(second.task_id, first.task_id);
    assert_ne!(second.turn_id, first.turn_id);
    assert_eq!(second.delivery, Delivery::Sent);
    assert_eq!(adapter.state.connects.load(Ordering::SeqCst), 2);
    assert_eq!(adapter.state.delivers.load(Ordering::SeqCst), 2);
    assert_eq!(
        adapter.state.prompts.lock().unwrap().as_slice(),
        &[
            "First instruction".to_string(),
            "Follow-up instruction".to_string()
        ]
    );
    let targets = adapter.state.targets.lock().unwrap();
    assert!(
        matches!(&targets[1], ConnectTarget::Resume { binding, dir, .. } if binding.session_id == original_session && dir == &fs::canonicalize(temp.dir()).unwrap())
    );
    drop(targets);
    finish_turn(
        &core,
        first.task_id,
        second.turn_id,
        &tx2,
        "Second result",
        6,
    );
    let after = core.inspect_sync(first.task_id).unwrap();
    assert_eq!(after.turns.len(), 2);
    assert_eq!(after.turns[0].id, first.turn_id);
    assert_eq!(after.turns[0].final_text.as_deref(), Some("First result"));
    assert_eq!(after.turns[1].id, second.turn_id);
    assert_eq!(after.turns[1].number, 2);
    assert_eq!(after.turns[1].final_text.as_deref(), Some("Second result"));
    assert_eq!(after.binding.as_ref().unwrap().session_id, original_session);
    assert_eq!(after.task.title, "First instruction");
    let events = core.history_sync(first.task_id, 0, 500).unwrap().events;
    let prompts: Vec<&Event> = events
        .iter()
        .filter(|e| e.kind == EventKind::Prompt)
        .collect();
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[0].text, "First instruction");
    assert_eq!(prompts[1].text, "Follow-up instruction");
    assert!(events.iter().any(|e| e.text == "First result"));
}

#[test]
fn empty_follow_up_is_rejected_before_connect_or_prompt() {
    let (_temp, core, adapter, project) = setup(true, false);
    let tx = adapter.make_stream();
    let first = send_new(&core, project, "First", 3);
    finish_turn(&core, first.task_id, first.turn_id, &tx, "Done", 2);
    for prompt in ["", "   ", "\n"] {
        let error = send_resume(&core, first.task_id, first.turn_id, prompt, 4).unwrap_err();
        assert!(matches!(error, Error::Invalid(_)));
    }
    assert_eq!(adapter.state.connects.load(Ordering::SeqCst), 1);
    assert_eq!(adapter.state.delivers.load(Ordering::SeqCst), 1);
    assert_eq!(core.inspect_sync(first.task_id).unwrap().turns.len(), 1);
}

#[test]
fn active_and_unknown_turns_block_follow_ups_without_queueing() {
    let (_temp, core, adapter, project) = setup(true, false);
    let tx = adapter.make_stream();
    let first = send_new(&core, project, "Running", 5);
    tx.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core, first.task_id, 1);
    assert!(matches!(
        core.prepare_sync(
            Target::Resume {
                task: first.task_id,
                previous: first.turn_id
            },
            Selection::default()
        ),
        Err(Error::Busy)
    ));
    assert!(matches!(
        send_resume(&core, first.task_id, first.turn_id, "queued?", 6),
        Err(Error::Busy)
    ));
    assert_eq!(adapter.state.delivers.load(Ordering::SeqCst), 1);
    tx.send(Observation::ContactLost {
        reason: "connection lost".into(),
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while core.inspect_sync(first.task_id).unwrap().turns[0].state != TurnState::Unknown {
        if Instant::now() > deadline {
            panic!("unknown not reached");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(
        core.prepare_sync(
            Target::Resume {
                task: first.task_id,
                previous: first.turn_id
            },
            Selection::default()
        ),
        Err(Error::OwnershipUnknown)
    ));
    assert!(matches!(
        send_resume(&core, first.task_id, first.turn_id, "retry", 7),
        Err(Error::OwnershipUnknown)
    ));
    assert_eq!(adapter.state.delivers.load(Ordering::SeqCst), 1);
    assert_eq!(core.inspect_sync(first.task_id).unwrap().turns.len(), 1);
}

#[test]
fn stale_previous_missing_session_unsupported_adapter_and_mismatch_fail_closed() {
    // Stale turn ID.
    let (_temp, core, adapter, project) = setup(true, false);
    let tx = adapter.make_stream();
    let first = send_new(&core, project, "First", 8);
    finish_turn(&core, first.task_id, first.turn_id, &tx, "Done", 2);
    assert!(matches!(
        send_resume(&core, first.task_id, TurnId(9999), "later", 9),
        Err(Error::StaleTurn)
    ));
    assert_eq!(adapter.state.delivers.load(Ordering::SeqCst), 1);

    // Missing session identity cannot resume.
    let (_t2, core2, adapter2, project2) = setup(true, true);
    let tx2 = adapter2.make_stream();
    let incomplete = send_new(&core2, project2, "No session", 10);
    finish_turn(
        &core2,
        incomplete.task_id,
        incomplete.turn_id,
        &tx2,
        "Done",
        2,
    );
    assert!(matches!(
        send_resume(&core2, incomplete.task_id, incomplete.turn_id, "follow", 11),
        Err(Error::ResumeUnavailable(_))
    ));
    assert_eq!(adapter2.state.delivers.load(Ordering::SeqCst), 1);

    // Adapter that cannot guarantee existing-session-only resume.
    let (_t3, core3, adapter3, project3) = setup(false, false);
    let tx3 = adapter3.make_stream();
    let no_resume = send_new(&core3, project3, "No resume support", 12);
    finish_turn(
        &core3,
        no_resume.task_id,
        no_resume.turn_id,
        &tx3,
        "Done",
        2,
    );
    assert!(matches!(
        send_resume(&core3, no_resume.task_id, no_resume.turn_id, "follow", 13),
        Err(Error::ResumeUnavailable(_))
    ));
    assert_eq!(adapter3.state.delivers.load(Ordering::SeqCst), 1);

    // Connected session differs from the recorded binding: no prompt and no new turn.
    let (_t4, core4, adapter4, project4) = setup(true, false);
    let tx4 = adapter4.make_stream();
    let mismatch = send_new(&core4, project4, "Mismatch", 14);
    finish_turn(&core4, mismatch.task_id, mismatch.turn_id, &tx4, "Done", 2);
    adapter4.set_mismatch(true);
    let tx_mismatch = adapter4.make_stream();
    assert!(matches!(
        send_resume(
            &core4,
            mismatch.task_id,
            mismatch.turn_id,
            "should not send",
            15
        ),
        Err(Error::ResumeUnavailable(_))
    ));
    assert_eq!(adapter4.state.delivers.load(Ordering::SeqCst), 1);
    assert_eq!(core4.inspect_sync(mismatch.task_id).unwrap().turns.len(), 1);
    drop(tx_mismatch);
}

#[test]
fn resume_warns_about_other_shared_directory_tasks_but_excludes_the_task_being_resumed() {
    let (_temp, core, adapter, project) = setup(true, false);
    let tx1 = adapter.make_stream();
    let first = send_new(&core, project, "First", 16);
    finish_turn(&core, first.task_id, first.turn_id, &tx1, "Done", 2);
    let tx2 = adapter.make_stream();
    let other = send_new(&core, project, "Other active task", 17);
    tx2.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core, other.task_id, 1);
    let prepared = core
        .prepare_sync(
            Target::Resume {
                task: first.task_id,
                previous: first.turn_id,
            },
            Selection::default(),
        )
        .unwrap();
    assert_eq!(prepared.conflicts.len(), 1);
    assert_eq!(prepared.conflicts[0].task_id, other.task_id);
    assert_ne!(prepared.conflicts[0].task_id, first.task_id);
    let tx3 = adapter.make_stream();
    let resumed = send_resume(
        &core,
        first.task_id,
        first.turn_id,
        "Resume with warning",
        18,
    )
    .unwrap();
    assert_eq!(adapter.state.delivers.load(Ordering::SeqCst), 3);
    assert_eq!(resumed.conflicts.len(), 1);
    assert_eq!(resumed.conflicts[0].task_id, other.task_id);
    tx3.send(Observation::ReplayBoundary).unwrap();
    wait_events(&core, first.task_id, 5);
}
