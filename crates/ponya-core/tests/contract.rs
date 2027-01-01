//! Contract tests for schema v1 and the shared Rust interfaces.

use ponya_core::adapter::{
    Adapter, AgentHandle, CheckResult, ConnectResult, ConnectTarget, ControlResult, Observation,
};
use ponya_core::api::{BoxFuture, CoreApi, Error, Subscription, Target};
use ponya_core::model::*;
use ponya_core::store::{migrate, Store, SCHEMA_VERSION};
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

fn fresh() -> Connection {
    let mut conn = Connection::open_in_memory().unwrap();
    migrate(&mut conn).unwrap();
    conn
}

fn key(value: &str) -> Key {
    Key::parse(value).unwrap()
}

fn seed_project(conn: &Connection) -> ProjectId {
    conn.execute(
        "INSERT INTO projects (name, default_dir) VALUES (?1, ?2)",
        params!["Notes", "/work/notes"],
    )
    .unwrap();
    ProjectId::new(conn.last_insert_rowid()).unwrap()
}

fn seed_task(conn: &Connection, project: ProjectId, preset: &str) -> TaskId {
    conn.execute(
        "INSERT INTO tasks (project_id, title, dir, preset_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![project.get(), "Review export format", "/work/notes", preset, 1_700_000_000_000_i64],
    ).unwrap();
    TaskId::new(conn.last_insert_rowid()).unwrap()
}

fn seed_turn(conn: &Connection, task: TaskId, submission: Uuid, state: &str) -> TurnId {
    conn.execute(
        "INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at) \
         SELECT ?1, COALESCE(MAX(number), 0) + 1, ?2, ?3, 1000, 1000 FROM turns WHERE task_id = ?1",
        params![task.get(), submission.to_string(), state],
    )
    .unwrap();
    TurnId::new(conn.last_insert_rowid()).unwrap()
}

#[test]
fn schema_v1_round_trips_domain_records() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    let conn = fresh();
    let project = seed_project(&conn);
    let task = seed_task(&conn, project, "opencode");
    let submission = Uuid::from_u128(1);
    let turn = seed_turn(&conn, task, submission, "running");
    // Include a non-UTF-8 argument to prove literal arguments survive the contract.
    let binding = Binding {
        task_id: task,
        adapter: key("opencode"),
        transport: Transport::Acp,
        executable: PathBuf::from("/usr/bin/opencode"),
        args: vec![
            OsString::from("acp"),
            OsString::from_vec(vec![b'x', 0x80, b'y']),
        ],
        version: "2.7.0".into(),
        account: Some(key("acct-a")),
        session_id: Some(OpaqueId::new("session-a").unwrap()),
        session_key: Some(OpaqueId::new("opencode:session-a").unwrap()),
    };
    conn.execute(
        "INSERT INTO bindings (task_id, adapter, transport, executable, args_json, version, account, session_id, session_key) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            binding.task_id.get(), binding.adapter.as_str(), binding.transport.as_str(),
            binding.executable.to_string_lossy(), encode_args(&binding.args),
            binding.version, binding.account.as_ref().map(Key::as_str),
            binding.session_id.as_ref().map(OpaqueId::as_str),
            binding.session_key.as_ref().map(OpaqueId::as_str),
        ],
    ).unwrap();
    conn.execute(
        "INSERT INTO requests (turn_id, key, kind, reason, origin_seq, origin_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![turn.get(), "perm-1", "permission", "run refund tests", 2, 1002],
    ).unwrap();
    conn.execute(
        "INSERT INTO events (task_id, seq, turn_id, at, source, kind, text, truncated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![task.get(), 1, turn.get(), 1001, "stdout", "output", "worked", 0],
    ).unwrap();
    conn.execute(
        "INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial) \
         VALUES (?1, 'turn', ?2, 'tokens', 'tokens', 'reported', 'acp', '2400', 2, 0)",
        params![task.get(), turn.get().to_string()],
    ).unwrap();

    let (adapter, transport, args, session_key, state): (String, String, String, String, String) = conn.query_row(
        "SELECT b.adapter, b.transport, b.args_json, b.session_key, t.state FROM bindings b JOIN turns t ON t.task_id = b.task_id WHERE b.task_id = ?1",
        params![task.get()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    ).unwrap();
    assert_eq!(
        (adapter.as_str(), transport.as_str(), state.as_str()),
        ("opencode", "acp", "running")
    );
    assert_eq!(decode_args(&args).unwrap(), binding.args);
    // Binding JSON round-trips literal arguments including non-UTF-8 bytes.
    let binding_json = serde_json::to_string(&binding).unwrap();
    assert_eq!(
        serde_json::from_str::<Binding>(&binding_json).unwrap(),
        binding
    );
    assert_eq!(session_key, "opencode:session-a");
    let account: String = conn
        .query_row(
            "SELECT account FROM bindings WHERE task_id = ?1",
            params![task.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(account, "acct-a");

    let usage = Usage {
        task_id: task,
        scope: UsageScope::Turn,
        scope_id: OpaqueId::new(turn.get().to_string()).unwrap(),
        metric: Metric::Tokens,
        unit: key("tokens"),
        basis: Basis::Reported,
        source: key("acp"),
        amount: Decimal::parse("2400").unwrap(),
        observed_seq: 2,
        partial: false,
    };
    assert_eq!(usage.amount.as_str(), "2400");
    assert_eq!(
        Decimal::parse("0.10").unwrap(),
        Decimal::parse("0.1").unwrap()
    );
    assert!(Decimal::parse("$1.20").is_err());
    assert_eq!(
        TurnState::parse("waiting-on-you").unwrap(),
        TurnState::WaitingOnYou
    );
    assert_eq!(
        RequestKind::parse("permission").unwrap(),
        RequestKind::Permission
    );
    // Serde must not be able to construct invalid domain values.
    assert!(serde_json::from_str::<ProjectId>("0").is_err());
    assert!(serde_json::from_str::<Key>("\"\"").is_err());
    assert!(serde_json::from_str::<OpaqueId>("\"\"").is_err());
    assert!(serde_json::from_str::<Decimal>("\"-1\"").is_err());
}

#[test]
fn schema_enforces_identity_ordering_and_foreign_keys() {
    let conn = fresh();
    let project = seed_project(&conn);
    let task = seed_task(&conn, project, "opencode");
    let submission = Uuid::from_u128(2);
    seed_turn(&conn, task, submission, "running");
    assert!(conn.execute(
        "INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at) VALUES (?1, 2, ?2, 'running', 1, 1)",
        params![task.get(), Uuid::from_u128(3).to_string()],
    ).is_err(), "only one unresolved turn per task");
    assert!(conn.execute(
        "INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at) VALUES (?1, 2, ?2, 'completed', 1, 1)",
        params![task.get(), submission.to_string()],
    ).is_err(), "submission is unique");

    // Another task can have its own active turn.
    let task2 = seed_task(&conn, project, "agy");
    let turn2 = seed_turn(&conn, task2, Uuid::from_u128(4), "running");
    assert!(conn.execute(
        "INSERT INTO events (task_id, seq, turn_id, at, source, kind, text) VALUES (?1, 1, ?2, 1, 'stdout', 'output', 'x')",
        params![task2.get(), turn2.get()],
    ).is_ok());
    assert!(conn.execute(
        "INSERT INTO events (task_id, seq, turn_id, at, source, kind, text) VALUES (?1, 1, ?2, 1, 'stdout', 'output', 'duplicate')",
        params![task2.get(), turn2.get()],
    ).is_err(), "event sequence is unique per task");
    assert!(conn.execute(
        "INSERT INTO events (task_id, seq, turn_id, at, source, kind, text) VALUES (?1, 2, ?2, 1, 'stdout', 'output', 'x')",
        params![task.get(), turn2.get()],
    ).is_err(), "turn must belong to the same task");
    assert!(conn.execute(
        "INSERT INTO events (task_id, seq, turn_id, at, source, kind, text) VALUES (9999, 1, 9999, 1, 'stdout', 'output', 'x')",
        [],
    ).is_err(), "foreign keys are enforced");

    // Late session assignment is protected by a unique canonical key and a paired-null check.
    conn.execute("INSERT INTO bindings (task_id, adapter, transport, executable, args_json, version) VALUES (?1, 'a', 'acp', '/bin/a', '[]', '1')", params![task.get()]).unwrap();
    conn.execute("INSERT INTO bindings (task_id, adapter, transport, executable, args_json, version) VALUES (?1, 'a', 'acp', '/bin/a', '[]', '1')", params![task2.get()]).unwrap();
    assert!(
        conn.execute(
            "UPDATE bindings SET session_id = 's1' WHERE task_id = ?1",
            params![task.get()]
        )
        .is_err(),
        "session id and key are assigned together"
    );
    assert!(
        conn.execute(
            "UPDATE bindings SET session_key = 'a:s1' WHERE task_id = ?1",
            params![task.get()]
        )
        .is_err(),
        "session key without id is rejected"
    );
    conn.execute(
        "UPDATE bindings SET session_id = 's1', session_key = 'a:s1' WHERE task_id = ?1",
        params![task.get()],
    )
    .unwrap();
    assert!(conn
        .execute(
            "UPDATE bindings SET session_id = 's1', session_key = 'a:s1' WHERE task_id = ?1",
            params![task2.get()]
        )
        .is_err());

    // Usage snapshot key includes scope identity and basis.
    let insert_usage = |scope_id: &str, basis: &str| {
        conn.execute(
        "INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq) VALUES (?1, 'turn', ?2, 'cost', 'USD', ?3, 'acp', '0.04', 1)",
        params![task.get(), scope_id, basis],
    )
    };
    insert_usage("1", "reported").unwrap();
    assert!(insert_usage("1", "reported").is_err());
    insert_usage("1", "estimated").unwrap();
    insert_usage("2", "reported").unwrap();

    // Deleting history removes children and never reuses IDs.
    conn.execute("DELETE FROM tasks WHERE id = ?1", params![task2.get()])
        .unwrap();
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM events WHERE task_id = ?1",
            params![task2.get()],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    let task3 = seed_task(&conn, project, "opencode");
    assert!(
        task3.get() > task2.get(),
        "AUTOINCREMENT ids are not reused"
    );
}

#[test]
fn content_copies_keep_their_origin_event_and_schema_excludes_drafts() {
    let conn = fresh();
    let project = seed_project(&conn);
    let task = seed_task(&conn, project, "opencode");
    let turn = seed_turn(&conn, task, Uuid::from_u128(5), "completed");
    conn.execute(
        "UPDATE tasks SET title_origin_seq = 1, title_origin_at = 10 WHERE id = ?1",
        params![task.get()],
    )
    .unwrap();
    conn.execute("UPDATE turns SET current_origin_seq = 2, current_origin_at = 20, final_origin_seq = 2, final_origin_at = 20, failure_origin_seq = 3, failure_origin_at = 30, evidence_origin_seq = 2, evidence_origin_at = 20 WHERE id = ?1", params![turn.get()]).unwrap();
    type Origins = (Option<i64>, Option<i64>, Option<i64>, Option<i64>);
    let origin: Origins = conn.query_row(
        "SELECT k.title_origin_seq, k.title_origin_at, t.current_origin_seq, t.current_origin_at FROM tasks k JOIN turns t ON t.task_id = k.id WHERE k.id = ?1",
        params![task.get()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    ).unwrap();
    assert_eq!(origin, (Some(1), Some(10), Some(2), Some(20)));
    let more: Origins = conn.query_row(
        "SELECT final_origin_seq, final_origin_at, failure_origin_seq, failure_origin_at FROM turns WHERE id = ?1",
        params![turn.get()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    ).unwrap();
    assert_eq!(more, (Some(2), Some(20), Some(3), Some(30)));

    let all_tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for table in all_tables {
        let cols: Vec<String> = conn
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for forbidden in ["draft", "credential", "password", "secret"] {
            assert!(
                !cols.iter().any(|c| c.to_lowercase().contains(forbidden)),
                "{table} must not store {forbidden}"
            );
        }
    }
}

#[test]
fn interfaces_compile_against_a_minimal_fake_adapter_and_core() {
    struct FakeHandle;
    impl AgentHandle for FakeHandle {
        fn deliver(&self, _turn: &Turn, _prompt: &str) -> Result<Delivery, Error> {
            Ok(Delivery::Sent)
        }
        fn observations(&self) -> Box<dyn Iterator<Item = Observation> + Send> {
            Box::new(std::iter::empty())
        }
        fn cancel(&self, _turn_id: TurnId) -> ControlResult {
            ControlResult::Requested
        }
        fn close(&self) {}
    }
    struct FakeAdapter;
    impl Adapter for FakeAdapter {
        fn key(&self) -> &str {
            "fake"
        }
        fn probe(
            &self,
            preset: &Preset,
            _dir: &Path,
            _binding: Option<&Binding>,
        ) -> Result<Capabilities, Error> {
            Ok(Capabilities {
                adapter: preset.adapter.clone(),
                transport: preset.transport,
                models: vec![],
                default_model: None,
                efforts: vec![],
                policy: PolicyInfo::unknown(),
                supports_resume: true,
                existing_session_only: true,
                supports_usage: false,
                supports_usage_cost: false,
            })
        }
        fn connect(
            &self,
            _target: ConnectTarget,
            _selection: &Selection,
            _capabilities: &Capabilities,
        ) -> Result<ConnectResult, Error> {
            Err(Error::SetupFailed("fake does not connect".into()))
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
    struct FakeCore;
    impl CoreApi for FakeCore {
        fn open(_state_dir: PathBuf) -> BoxFuture<'static, Result<Self, Error>>
        where
            Self: Sized,
        {
            Box::pin(std::future::ready(Ok(FakeCore)))
        }
        fn projects(&self) -> BoxFuture<'_, Result<Vec<Project>, Error>> {
            Box::pin(std::future::ready(Ok(vec![])))
        }
        fn save_project(
            &self,
            _id: Option<ProjectId>,
            _name: String,
            _dir: PathBuf,
        ) -> BoxFuture<'_, Result<Project, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
        fn presets(&self) -> BoxFuture<'_, Result<PresetList, Error>> {
            Box::pin(std::future::ready(Ok(PresetList {
                presets: vec![],
                diagnostics: vec![],
            })))
        }
        fn prepare(
            &self,
            _target: Target,
            _selection: Selection,
        ) -> BoxFuture<'_, Result<PreparedLaunch, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
        fn send(
            &self,
            _submission: Uuid,
            _target: Target,
            _selection: Selection,
            _prompt: String,
        ) -> BoxFuture<'_, Result<SendReceipt, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
        fn receipt(&self, _submission: Uuid) -> BoxFuture<'_, Result<SendReceipt, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
        fn overview(
            &self,
            _project: Option<ProjectId>,
        ) -> BoxFuture<'_, Result<WorkspaceOverview, Error>> {
            Box::pin(std::future::ready(Ok(WorkspaceOverview {
                tasks: vec![],
                retention: Retention::default(),
            })))
        }
        fn inspect(&self, _task: TaskId) -> BoxFuture<'_, Result<TaskDetail, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
        fn history(
            &self,
            _task: TaskId,
            _after: i64,
            _limit: u16,
        ) -> BoxFuture<'_, Result<HistoryPage, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
        fn subscribe(
            &self,
            _task: Option<TaskId>,
            _after: BTreeMap<TaskId, i64>,
        ) -> BoxFuture<'_, Result<Subscription, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
        fn stop(&self, _task: TaskId, _turn: TurnId) -> BoxFuture<'_, Result<Turn, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
        fn reconcile(&self, _task: TaskId, _turn: TurnId) -> BoxFuture<'_, Result<Turn, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
        fn preview_history(
            &self,
            _change: HistoryChange,
        ) -> BoxFuture<'_, Result<HistoryPreview, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
        fn confirm_history(
            &self,
            _preview: Uuid,
        ) -> BoxFuture<'_, Result<AppliedHistoryChange, Error>> {
            Box::pin(std::future::ready(Err(Error::Missing)))
        }
    }
    let core: &dyn CoreApi = &FakeCore;
    drop(core.projects());
    let adapter: Arc<dyn Adapter> = Arc::new(FakeAdapter);
    assert_eq!(adapter.key(), "fake");
    let handle: Arc<dyn AgentHandle> = Arc::new(FakeHandle);
    assert_eq!(
        adapter.deliver(&handle, &dummy_turn(), "").unwrap(),
        Delivery::Sent
    );
}

fn dummy_turn() -> Turn {
    Turn {
        id: TurnId(1),
        task_id: TaskId(1),
        number: 1,
        submission: Uuid::from_u128(9),
        execution_id: None,
        stop_requested_at: None,
        state: TurnState::Running,
        started_at: 0,
        last_live_at: 0,
        ended_at: None,
        elapsed_ms: 0,
        partial: false,
        model: None,
        effort: None,
        policy: None,
        current: None,
        final_text: None,
        failure: None,
        outcome: BTreeSet::new(),
        requests: vec![],
    }
}
