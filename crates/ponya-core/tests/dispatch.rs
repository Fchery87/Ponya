//! Ticket 06: exactly-once dispatch and explicit send receipts.

use ponya_core::adapter::{
    Adapter, AgentHandle, CheckResult, ConnectResult, ConnectTarget, ControlResult, Observation,
};
use ponya_core::api::{Error, Target};
use ponya_core::model::*;
use ponya_core::presets::load_presets_file;
use ponya_core::{Core, ManualClock};
use rusqlite::Connection;
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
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
        let root = std::env::temp_dir().join(format!("ponya-dispatch-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)
            .unwrap();
        let state = root.join("state");
        Self { root, state }
    }
    fn dir(&self, name: &str) -> PathBuf {
        let p = self.root.join(name);
        fs::create_dir_all(&p).unwrap();
        p
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

type TargetRecord = (Vec<String>, PathBuf);

#[derive(Clone)]
struct Shared {
    connects: Arc<AtomicUsize>,
    delivers: Arc<AtomicUsize>,
    prompts: Arc<Mutex<Vec<String>>>,
    targets: Arc<Mutex<Vec<TargetRecord>>>,
    delivery: Delivery,
    session: u32,
}
struct Handle {
    shared: Shared,
}
impl AgentHandle for Handle {
    fn deliver(&self, _turn: &Turn, prompt: &str) -> Result<Delivery, Error> {
        self.shared.delivers.fetch_add(1, Ordering::SeqCst);
        self.shared.prompts.lock().unwrap().push(prompt.to_owned());
        Ok(self.shared.delivery)
    }
    fn observations(&self) -> Box<dyn Iterator<Item = Observation> + Send> {
        Box::new(std::iter::empty())
    }
    fn cancel(&self, _turn_id: TurnId) -> ControlResult {
        ControlResult::Requested
    }
    fn close(&self) {}
}
struct Fake {
    shared: Shared,
    key: &'static str,
    sessions: AtomicUsize,
}
impl Fake {
    fn new(key: &'static str, delivery: Delivery) -> (Arc<Self>, Shared) {
        let shared = Shared {
            connects: Arc::new(AtomicUsize::new(0)),
            delivers: Arc::new(AtomicUsize::new(0)),
            prompts: Arc::new(Mutex::new(Vec::new())),
            targets: Arc::new(Mutex::new(Vec::new())),
            delivery,
            session: 1,
        };
        let adapter = Arc::new(Self {
            shared: shared.clone(),
            key,
            sessions: AtomicUsize::new(0),
        });
        (adapter, shared)
    }
    fn capabilities(&self) -> Capabilities {
        let k = |s| Key::parse(s).unwrap();
        Capabilities {
            adapter: Key::parse(self.key).unwrap(),
            transport: Transport::Acp,
            models: vec![ModelOption {
                id: k("m1"),
                label: "Model One".into(),
                default_effort: Some(k("high")),
                efforts: vec![
                    OptionItem {
                        id: k("high"),
                        label: "High".into(),
                    },
                    OptionItem {
                        id: k("low"),
                        label: "Low".into(),
                    },
                ],
            }],
            default_model: Some(k("m1")),
            efforts: vec![],
            policy: PolicyInfo::unknown(),
            supports_resume: true,
            existing_session_only: true,
            supports_usage: false,
            supports_usage_cost: false,
        }
    }
}
impl Adapter for Fake {
    fn key(&self) -> &str {
        self.key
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
        self.shared.connects.fetch_add(1, Ordering::SeqCst);
        let preset = target.preset().clone();
        let dir = target.dir().to_path_buf();
        self.shared.targets.lock().unwrap().push((
            preset
                .args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect(),
            dir,
        ));
        let n = self.sessions.fetch_add(1, Ordering::SeqCst) as u32 + self.shared.session;
        let binding = Binding {
            task_id: match target.binding() {
                Some(b) => b.task_id,
                None => TaskId(1),
            },
            adapter: Key::parse(self.key).unwrap(),
            transport: Transport::Acp,
            executable: preset.executable.clone(),
            args: preset.args.clone(),
            version: "test-1".into(),
            account: None,
            session_id: Some(OpaqueId::new(format!("session-{n}")).unwrap()),
            session_key: Some(OpaqueId::new(format!("{}:session-{n}", self.key)).unwrap()),
        };
        Ok(ConnectResult {
            handle: Arc::new(Handle {
                shared: self.shared.clone(),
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
        handle.deliver(turn, prompt)
    }
    fn observe(
        &self,
        handle: Arc<dyn AgentHandle>,
    ) -> Box<dyn Iterator<Item = Observation> + Send> {
        handle.observations()
    }
    fn cancel(&self, handle: &Arc<dyn AgentHandle>, turn: &Turn) -> ControlResult {
        handle.cancel(turn.id)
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

fn preset(id: &str, adapter: &str, executable: &str, args: &[&str]) -> Preset {
    Preset {
        id: Key::parse(id).unwrap(),
        name: format!("Preset {id}"),
        adapter: Key::parse(adapter).unwrap(),
        transport: Transport::Acp,
        executable: PathBuf::from(executable),
        args: args.iter().map(|a| (*a).into()).collect(),
        model: None,
        effort: None,
    }
}
fn selection() -> Selection {
    Selection::default()
}
fn dbfile(state: &Path) -> PathBuf {
    state.join("history.sqlite")
}
fn count(state: &Path, sql: &str) -> i64 {
    let conn = Connection::open(dbfile(state)).unwrap();
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn send_creates_one_running_turn_and_delivers_one_literal_prompt() {
    let temp = Temp::new();
    let (adapter, shared) = Fake::new("fake", Delivery::Sent);
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter],
        Arc::new(ManualClock::new(5_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir("store"))
        .unwrap();
    let prompt = "Check checkout totals\nwith a second line and $HOME; echo not-a-shell";
    let submission = Uuid::from_u128(1);
    let receipt = core
        .send_sync(
            submission,
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            selection(),
            prompt.into(),
        )
        .unwrap();
    assert_eq!(receipt.delivery, Delivery::Sent);
    assert_eq!(receipt.submission, submission);
    assert_eq!(shared.connects.load(Ordering::SeqCst), 1);
    assert_eq!(shared.delivers.load(Ordering::SeqCst), 1);
    assert_eq!(
        shared.prompts.lock().unwrap().as_slice(),
        &[prompt.to_string()]
    );
    assert_eq!(count(&temp.state, "SELECT count(*) FROM tasks"), 1);
    assert_eq!(count(&temp.state, "SELECT count(*) FROM turns"), 1);
    let conn = Connection::open(dbfile(&temp.state)).unwrap();
    let (state, model, effort, policy, delivery, title, prompt_event): (String, String, String, String, String, String, String) = conn.query_row(
        "SELECT u.state, u.model, u.effort, u.policy, u.delivery, k.title, e.text FROM turns u JOIN tasks k ON k.id = u.task_id JOIN events e ON e.task_id = k.id AND e.kind = 'prompt' WHERE u.id = ?1",
        [receipt.turn_id.get()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
    ).unwrap();
    assert_eq!(state, "running");
    assert_eq!(model, "m1");
    assert_eq!(effort, "high");
    assert!(policy.contains("unverified") && policy.contains("automatic actions"));
    assert_eq!(delivery, "sent");
    assert_eq!(title, "Check checkout totals");
    assert_eq!(prompt_event, prompt);
    let again = core
        .send_sync(
            submission,
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            selection(),
            "different prompt".into(),
        )
        .unwrap();
    assert_eq!(again.turn_id, receipt.turn_id);
    assert_eq!(
        shared.delivers.load(Ordering::SeqCst),
        1,
        "duplicate submission never delivers twice"
    );
    assert_eq!(
        core.receipt_sync(submission).unwrap().task_id,
        receipt.task_id
    );
    assert!(matches!(
        core.receipt_sync(Uuid::from_u128(999)),
        Err(Error::Missing)
    ));
}

#[test]
fn empty_prompt_is_rejected_before_any_task_or_process() {
    let temp = Temp::new();
    let (adapter, shared) = Fake::new("fake", Delivery::Sent);
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter],
        Arc::new(ManualClock::new(5_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir("store"))
        .unwrap();
    for prompt in ["", "   ", "\n\t "] {
        let error = core
            .send_sync(
                Uuid::from_u128(2),
                Target::New {
                    project: project.id,
                    preset: Key::parse("fake").unwrap(),
                    dir: None,
                    title: None,
                },
                selection(),
                prompt.into(),
            )
            .unwrap_err();
        assert!(matches!(error, Error::Invalid(_)));
    }
    assert_eq!(shared.connects.load(Ordering::SeqCst), 0);
    assert_eq!(shared.delivers.load(Ordering::SeqCst), 0);
    assert_eq!(count(&temp.state, "SELECT count(*) FROM tasks"), 0);
}

#[test]
fn missing_binary_and_bad_directory_never_connect_or_create_tasks() {
    let temp = Temp::new();
    let (adapter, shared) = Fake::new("fake", Delivery::Sent);
    let core = Core::open_with_registry(
        &temp.state,
        vec![
            preset("fake", "fake", "/bin/true", &[]),
            preset("missing", "fake", "/definitely/absent/ponya", &[]),
        ],
        vec![adapter],
        Arc::new(ManualClock::new(5_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir("store"))
        .unwrap();
    let missing = core
        .send_sync(
            Uuid::from_u128(3),
            Target::New {
                project: project.id,
                preset: Key::parse("missing").unwrap(),
                dir: None,
                title: None,
            },
            selection(),
            "hello".into(),
        )
        .unwrap_err();
    assert!(matches!(missing, Error::BinaryMissing(_)));
    let bad_dir = core
        .send_sync(
            Uuid::from_u128(4),
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: Some(temp.root.join("absent")),
                title: None,
            },
            selection(),
            "hello".into(),
        )
        .unwrap_err();
    assert!(matches!(bad_dir, Error::Invalid(_)));
    assert_eq!(shared.connects.load(Ordering::SeqCst), 0);
    assert_eq!(count(&temp.state, "SELECT count(*) FROM tasks"), 0);
}

#[test]
fn racing_duplicate_activations_create_at_most_one_turn() {
    let temp = Temp::new();
    let (adapter, shared) = Fake::new("fake", Delivery::Sent);
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter],
        Arc::new(ManualClock::new(5_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir("store"))
        .unwrap();
    let submission = Uuid::from_u128(5);
    let target = Target::New {
        project: project.id,
        preset: Key::parse("fake").unwrap(),
        dir: None,
        title: Some("Same launch".into()),
    };
    let barrier = Arc::new(std::sync::Barrier::new(3));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let core = core.clone();
        let target = target.clone();
        let barrier = barrier.clone();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            core.send_sync(
                submission,
                target,
                Selection::default(),
                "Race prompt".into(),
            )
        }));
    }
    barrier.wait();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert!(
        results.iter().all(Result::is_ok),
        "both activations return the same receipt"
    );
    assert_eq!(
        results[0].as_ref().unwrap().turn_id,
        results[1].as_ref().unwrap().turn_id
    );
    assert_eq!(shared.delivers.load(Ordering::SeqCst), 1);
    assert_eq!(count(&temp.state, "SELECT count(*) FROM tasks"), 1);
    assert_eq!(count(&temp.state, "SELECT count(*) FROM turns"), 1);
}

#[test]
fn user_preset_args_are_literal_and_directory_override_is_recorded() {
    let temp = Temp::new();
    let file = temp.root.join("presets.json");
    fs::write(&file, r#"{"presets":[{"id":"custom","name":"Custom","adapter":"fake","transport":"acp","executable":"/bin/true","args":["--label","a;b $(not-a-shell)","--value=with spaces"]}]}"#).unwrap();
    let (presets, diagnostics) = load_presets_file(&file).unwrap();
    assert!(diagnostics.is_empty());
    let (adapter, shared) = Fake::new("fake", Delivery::Sent);
    let core = Core::open_with_registry(
        &temp.state,
        presets,
        vec![adapter],
        Arc::new(ManualClock::new(5_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir("store"))
        .unwrap();
    let override_dir = temp.dir("override");
    let receipt = core
        .send_sync(
            Uuid::from_u128(6),
            Target::New {
                project: project.id,
                preset: Key::parse("custom").unwrap(),
                dir: Some(override_dir.clone()),
                title: None,
            },
            selection(),
            "Use this directory".into(),
        )
        .unwrap();
    assert_eq!(receipt.delivery, Delivery::Sent);
    let targets = shared.targets.lock().unwrap();
    assert_eq!(targets.len(), 1);
    assert_eq!(
        targets[0].0,
        vec![
            "--label".to_string(),
            "a;b $(not-a-shell)".into(),
            "--value=with spaces".into()
        ]
    );
    assert_eq!(targets[0].1, fs::canonicalize(override_dir).unwrap());
    let conn = Connection::open(dbfile(&temp.state)).unwrap();
    let stored_dir: String = conn
        .query_row(
            "SELECT dir FROM tasks WHERE id = ?1",
            [receipt.task_id.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        PathBuf::from(stored_dir),
        fs::canonicalize(temp.root.join("override")).unwrap()
    );
}

#[test]
fn failed_and_uncertain_delivery_are_distinct_and_receipts_are_durable() {
    let temp = Temp::new();
    let (adapter, _shared) = Fake::new("fake", Delivery::DefinitelyFailed);
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter],
        Arc::new(ManualClock::new(5_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir("store"))
        .unwrap();
    let receipt = core
        .send_sync(
            Uuid::from_u128(7),
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            selection(),
            "fail".into(),
        )
        .unwrap();
    assert_eq!(receipt.delivery, Delivery::DefinitelyFailed);
    let conn = Connection::open(dbfile(&temp.state)).unwrap();
    let (state, delivery): (String, String) = conn
        .query_row(
            "SELECT state, delivery FROM turns WHERE id = ?1",
            [receipt.turn_id.get()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (state.as_str(), delivery.as_str()),
        ("failed", "definitely_failed")
    );
    assert_eq!(
        core.receipt_sync(receipt.submission).unwrap().delivery,
        Delivery::DefinitelyFailed
    );

    let temp2 = Temp::new();
    let (adapter2, _) = Fake::new("fake", Delivery::Uncertain);
    let core2 = Core::open_with_registry(
        &temp2.state,
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter2],
        Arc::new(ManualClock::new(5_000)),
    )
    .unwrap();
    let project2 = core2
        .save_project_sync(None, "Store".into(), temp2.dir("store"))
        .unwrap();
    let receipt2 = core2
        .send_sync(
            Uuid::from_u128(8),
            Target::New {
                project: project2.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            selection(),
            "uncertain".into(),
        )
        .unwrap();
    assert_eq!(receipt2.delivery, Delivery::Uncertain);
    let conn2 = Connection::open(dbfile(&temp2.state)).unwrap();
    let (state2, partial, delivery2): (String, i64, String) = conn2
        .query_row(
            "SELECT state, partial, delivery FROM turns WHERE id = ?1",
            [receipt2.turn_id.get()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (state2.as_str(), partial, delivery2.as_str()),
        ("unknown", 1, "uncertain")
    );
    assert_eq!(
        core2.receipt_sync(receipt2.submission).unwrap().delivery,
        Delivery::Uncertain
    );
}

#[test]
fn dispatch_returns_rechecked_directory_conflicts_but_launches() {
    let temp = Temp::new();
    let (adapter, shared) = Fake::new("fake", Delivery::Sent);
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter],
        Arc::new(ManualClock::new(5_000)),
    )
    .unwrap();
    let dir = temp.dir("store");
    let project = core
        .save_project_sync(None, "Store".into(), dir.clone())
        .unwrap();
    let first = core
        .send_sync(
            Uuid::from_u128(9),
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            selection(),
            "first".into(),
        )
        .unwrap();
    let second = core
        .send_sync(
            Uuid::from_u128(10),
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            selection(),
            "second".into(),
        )
        .unwrap();
    assert_eq!(shared.delivers.load(Ordering::SeqCst), 2);
    assert_eq!(second.conflicts.len(), 1);
    assert_eq!(second.conflicts[0].task_id, first.task_id);
    assert!(second.conflicts[0].state.is_unresolved());
}

#[test]
fn derived_titles_and_prompt_events_are_sanitized_before_storage() {
    let temp = Temp::new();
    let (adapter, shared) = Fake::new("fake", Delivery::Sent);
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter],
        Arc::new(ManualClock::new(5_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir("store"))
        .unwrap();
    let prompt = "token=super-secret-value first line\nsecond line";
    let receipt = core
        .send_sync(
            Uuid::from_u128(11),
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            selection(),
            prompt.into(),
        )
        .unwrap();
    assert_eq!(
        shared.prompts.lock().unwrap()[0],
        prompt,
        "the provider receives the user's literal instruction"
    );
    let conn = Connection::open(dbfile(&temp.state)).unwrap();
    let title: String = conn
        .query_row(
            "SELECT title FROM tasks WHERE id = ?1",
            [receipt.task_id.get()],
            |r| r.get(0),
        )
        .unwrap();
    let event: String = conn
        .query_row(
            "SELECT text FROM events WHERE task_id = ?1 AND kind = 'prompt'",
            [receipt.task_id.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(title.contains("[REDACTED]"));
    assert!(!title.contains("super-secret-value"));
    assert!(!event.contains("super-secret-value"));
    assert!(event.contains("[REDACTED]"));
    let missing = core
        .send_sync(
            Uuid::from_u128(12),
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            selection(),
            "ghp_abcdefghijklmnopqrstuvwxyz only".into(),
        )
        .unwrap();
    assert!(missing.task_id.get() > receipt.task_id.get());
}
