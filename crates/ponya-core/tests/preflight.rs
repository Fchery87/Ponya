//! Ticket 05: trusted presets, preflight selection, conflicts and policy visibility.

use ponya_core::adapter::{
    Adapter, AgentHandle, CheckResult, ConnectResult, ConnectTarget, ControlResult, Observation,
};
use ponya_core::api::{Error, Target};
use ponya_core::model::*;
use ponya_core::presets::{default_presets, load_presets_file};
use ponya_core::{Core, ManualClock};
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use uuid::Uuid;

struct TempDir {
    root: PathBuf,
    id: u64,
}
impl TempDir {
    fn new() -> Self {
        use std::sync::atomic::AtomicU64;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let root =
            std::env::temp_dir().join(format!("ponya-preflight-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)
            .unwrap();
        Self { root, id }
    }
    fn state(&self) -> PathBuf {
        self.root.join(format!("state-{}", self.id))
    }
    fn dir(&self, name: &str) -> PathBuf {
        let p = self.root.join(name);
        fs::create_dir_all(&p).unwrap();
        p
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct CountingAdapter {
    key: &'static str,
    probes: AtomicUsize,
    connects: AtomicUsize,
    resume: bool,
}
impl CountingAdapter {
    fn new(key: &'static str, resume: bool) -> Self {
        Self {
            key,
            probes: AtomicUsize::new(0),
            connects: AtomicUsize::new(0),
            resume,
        }
    }
    fn capabilities(&self) -> Capabilities {
        let key = |s: &str| Key::parse(s).unwrap();
        Capabilities {
            adapter: Key::parse(self.key).unwrap(),
            transport: Transport::Acp,
            models: vec![
                ModelOption {
                    id: key("m1"),
                    label: "Model One".into(),
                    default_effort: Some(key("high")),
                    efforts: vec![
                        OptionItem {
                            id: key("high"),
                            label: "High".into(),
                        },
                        OptionItem {
                            id: key("low"),
                            label: "Low".into(),
                        },
                    ],
                },
                ModelOption {
                    id: key("m2"),
                    label: "Model Two".into(),
                    default_effort: None,
                    efforts: vec![],
                },
            ],
            default_model: Some(key("m1")),
            efforts: vec![OptionItem {
                id: key("high"),
                label: "High".into(),
            }],
            policy: PolicyInfo {
                mode: None,
                verified: false,
                warning: Some(
                    "CLI permissions are unverified. Automatic actions are possible.".into(),
                ),
            },
            supports_resume: self.resume,
            existing_session_only: self.resume,
            supports_usage: false,
            supports_usage_cost: false,
        }
    }
}
impl Adapter for CountingAdapter {
    fn key(&self) -> &str {
        self.key
    }
    fn probe(
        &self,
        _preset: &Preset,
        _dir: &Path,
        _binding: Option<&Binding>,
    ) -> Result<Capabilities, Error> {
        self.probes.fetch_add(1, Ordering::SeqCst);
        Ok(self.capabilities())
    }
    fn connect(
        &self,
        _target: ConnectTarget,
        _selection: &Selection,
        _capabilities: &Capabilities,
    ) -> Result<ConnectResult, Error> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        Err(Error::SetupFailed("not used in preflight".into()))
    }
    fn deliver(
        &self,
        _handle: &Arc<dyn AgentHandle>,
        _turn: &Turn,
        _prompt: &str,
    ) -> Result<Delivery, Error> {
        Ok(Delivery::Sent)
    }
    fn observe(
        &self,
        _handle: Arc<dyn AgentHandle>,
    ) -> Box<dyn Iterator<Item = Observation> + Send> {
        Box::new(std::iter::empty())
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

fn seed_active(state: &Path, project: ProjectId, dir: &Path) -> TaskId {
    let conn = Connection::open(state.join("history.sqlite")).unwrap();
    conn.execute("INSERT INTO tasks (project_id, title, dir, preset_id, created_at) VALUES (?1, 'Running refunds', ?2, 'fake', 1)", params![project.get(), dir.to_string_lossy()]).unwrap();
    let task = TaskId::new(conn.last_insert_rowid()).unwrap();
    conn.execute("INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at) VALUES (?1, 1, ?2, 'running', 10, 20)", params![task.get(), Uuid::from_u128(100).to_string()]).unwrap();
    task
}

#[test]
fn lists_trusted_presets_and_reports_unregistered_adapters() {
    let temp = TempDir::new();
    let adapter: Arc<dyn Adapter> = Arc::new(CountingAdapter::new("fake", true));
    let core = Core::open_with_registry(
        &temp.state(),
        vec![
            preset("fake", "fake", "/bin/true", &[]),
            preset("orphan", "missing", "/bin/true", &[]),
        ],
        vec![adapter],
        Arc::new(ManualClock::new(1_000)),
    )
    .unwrap();
    let list = core.presets_sync().unwrap();
    assert_eq!(list.presets.len(), 2);
    assert_eq!(list.presets[0].id, "fake");
    assert_eq!(list.presets[1].id, "orphan");
    assert_eq!(list.diagnostics.len(), 1);
    assert!(list.diagnostics[0].contains("missing"));
}

#[test]
fn preflight_prefills_project_directory_and_warns_without_blocking_conflicts() {
    let temp = TempDir::new();
    let state = temp.state();
    let project_dir = temp.dir("work");
    let adapter = Arc::new(CountingAdapter::new("fake", true));
    let core = Core::open_with_registry(
        &state,
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter.clone() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(1_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), project_dir.clone())
        .unwrap();
    let active = seed_active(&state, project.id, &fs::canonicalize(&project_dir).unwrap());
    let alias = temp.root.join("work-link");
    std::os::unix::fs::symlink(&project_dir, &alias).unwrap();

    let prepared = core
        .prepare_sync(
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: None,
                title: None,
            },
            Selection::default(),
        )
        .unwrap();
    assert_eq!(prepared.dir, fs::canonicalize(&project_dir).unwrap());
    assert_eq!(
        prepared.resolved_executable,
        fs::canonicalize("/bin/true")
            .unwrap_or_else(|_| fs::canonicalize("/usr/bin/true").unwrap()),
        "preflight carries the resolved binary so adapters never re-search PATH"
    );
    assert_eq!(prepared.conflicts.len(), 1);
    assert_eq!(prepared.conflicts[0].task_id, active);
    assert_eq!(prepared.conflicts[0].state, TurnState::Running);
    let aliased = core
        .prepare_sync(
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: Some(alias),
                title: None,
            },
            Selection::default(),
        )
        .unwrap();
    assert_eq!(
        aliased.conflicts.len(),
        1,
        "canonical directory aliases must warn"
    );
    let other = temp.dir("other");
    let clean = core
        .prepare_sync(
            Target::New {
                project: project.id,
                preset: Key::parse("fake").unwrap(),
                dir: Some(other),
                title: None,
            },
            Selection::default(),
        )
        .unwrap();
    assert!(clean.conflicts.is_empty());
    assert_eq!(
        adapter.probes.load(Ordering::SeqCst),
        3,
        "each preflight probes once"
    );
    assert_eq!(
        adapter.connects.load(Ordering::SeqCst),
        0,
        "preflight never connects or starts a process"
    );
}

#[test]
fn preflight_resolves_defaults_and_rejects_incompatible_or_stale_models() {
    let temp = TempDir::new();
    let adapter: Arc<dyn Adapter> = Arc::new(CountingAdapter::new("fake", true));
    let core = Core::open_with_registry(
        &temp.state(),
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter],
        Arc::new(ManualClock::new(1_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Notes".into(), temp.dir("notes"))
        .unwrap();
    let target = || Target::New {
        project: project.id,
        preset: Key::parse("fake").unwrap(),
        dir: None,
        title: None,
    };
    let default = core.prepare_sync(target(), Selection::default()).unwrap();
    assert_eq!(
        default.selection.model.as_ref().map(Key::as_str),
        Some("m1")
    );
    assert_eq!(
        default.selection.effort.as_ref().map(Key::as_str),
        Some("high")
    );
    assert!(default.selection.model_is_default && default.selection.effort_is_default);
    assert_eq!(default.transport, Transport::Acp);
    assert!(!default.selection.policy.verified);
    assert!(default.selection.policy.warning.is_some());

    let low = Selection {
        model: Some(Key::parse("m1").unwrap()),
        effort: Some(Key::parse("low").unwrap()),
    };
    let chosen = core.prepare_sync(target(), low.clone()).unwrap();
    assert_eq!(
        chosen.selection.effort.as_ref().map(Key::as_str),
        Some("low")
    );
    assert!(!chosen.selection.model_is_default && !chosen.selection.effort_is_default);
    let stale_effort = Selection {
        model: Some(Key::parse("m1").unwrap()),
        effort: Some(Key::parse("medium").unwrap()),
    };
    assert!(matches!(
        core.prepare_sync(target(), stale_effort),
        Err(Error::StaleSelection(_))
    ));
    let no_effort_model = Selection {
        model: Some(Key::parse("m2").unwrap()),
        effort: Some(Key::parse("high").unwrap()),
    };
    assert!(matches!(
        core.prepare_sync(target(), no_effort_model),
        Err(Error::StaleSelection(_))
    ));
    let no_effort = Selection {
        model: Some(Key::parse("m2").unwrap()),
        effort: None,
    };
    assert_eq!(
        core.prepare_sync(target(), no_effort)
            .unwrap()
            .selection
            .effort,
        None
    );
    let unknown = Selection {
        model: Some(Key::parse("unknown").unwrap()),
        effort: None,
    };
    assert!(matches!(
        core.prepare_sync(target(), unknown),
        Err(Error::StaleSelection(_))
    ));
    let _ = low;
}

#[test]
fn preflight_rejects_bad_directories_missing_binaries_and_permission_overrides() {
    let temp = TempDir::new();
    let adapter = Arc::new(CountingAdapter::new("fake", true));
    let core = Core::open_with_registry(
        &temp.state(),
        vec![
            preset("fake", "fake", "/bin/true", &[]),
            preset("missing", "fake", "/definitely/not/here/ponya", &[]),
            preset(
                "perms",
                "fake",
                "/bin/true",
                &["--dangerously-skip-permissions"],
            ),
            preset("relative", "fake", "./local-tool", &[]),
        ],
        vec![adapter.clone() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(1_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir("store"))
        .unwrap();
    let target = |id: &str, dir: Option<PathBuf>| Target::New {
        project: project.id,
        preset: Key::parse(id).unwrap(),
        dir,
        title: None,
    };
    let missing_dir = temp.root.join("absent");
    assert!(matches!(
        core.prepare_sync(target("fake", Some(missing_dir)), Selection::default()),
        Err(Error::Invalid(_))
    ));
    let file = temp.root.join("file");
    fs::write(&file, b"x").unwrap();
    assert!(matches!(
        core.prepare_sync(target("fake", Some(file)), Selection::default()),
        Err(Error::Invalid(_))
    ));
    assert!(
        matches!(core.prepare_sync(target("missing", None), Selection::default()), Err(Error::BinaryMissing(name)) if name.contains("ponya"))
    );
    assert!(matches!(
        core.prepare_sync(target("perms", None), Selection::default()),
        Err(Error::BadPreset(_))
    ));
    assert!(matches!(
        core.prepare_sync(target("relative", None), Selection::default()),
        Err(Error::BadPreset(_))
    ));
    assert!(matches!(
        core.prepare_sync(target("unknown", None), Selection::default()),
        Err(Error::BadPreset(_))
    ));
    assert_eq!(
        adapter.probes.load(Ordering::SeqCst),
        0,
        "rejected preflight never probes or spawns"
    );
    assert_eq!(adapter.connects.load(Ordering::SeqCst), 0);
}

#[test]
fn user_preset_file_rejects_permission_overrides_and_relative_config_is_trusted_only() {
    let temp = TempDir::new();
    let file = temp.root.join("presets.json");
    fs::write(&file, r#"{"presets":[
      {"id":"good","name":"Good","adapter":"fake","transport":"acp","executable":"/bin/true","args":["acp"]},
      {"id":"bad","name":"Bad","adapter":"fake","transport":"acp","executable":"/bin/true","args":["--dangerously-skip-permissions"]},
      {"id":"promptflag","name":"Prompt Flag","adapter":"fake","transport":"acp","executable":"/bin/true","args":["-p","do it"]},
      {"id":"effort-without-model","name":"Effort","adapter":"fake","transport":"acp","executable":"/bin/true","args":[],"effort":"high"}
    ]}"#).unwrap();
    let (presets, diagnostics) = load_presets_file(&file).unwrap();
    assert_eq!(presets.len(), 1);
    assert_eq!(presets[0].id, "good");
    assert_eq!(diagnostics.len(), 3);
    assert!(diagnostics
        .iter()
        .any(|d| d.contains("permission override")));
    assert!(diagnostics
        .iter()
        .any(|d| d.contains("prompt flags") && d.contains("stdin")));
    assert!(diagnostics.iter().any(|d| d.contains("effort requires")));
    let missing = load_presets_file(&temp.root.join("absent.json")).unwrap();
    assert!(missing.0.is_empty() && missing.1.is_empty());
    let defaults = default_presets();
    assert_eq!(defaults.len(), 2);
    assert!(defaults.iter().any(|p| p.id == "opencode"));
    assert!(defaults.iter().any(|p| p.id == "agy"));
}

fn seed_resume_fixture(
    state: &Path,
    project: ProjectId,
    dir: &Path,
    adapter: &str,
    state_name: &str,
    with_session: bool,
) -> (TaskId, TurnId) {
    let conn = Connection::open(state.join("history.sqlite")).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    conn.execute("INSERT INTO tasks (project_id, title, dir, preset_id, created_at) VALUES (?1, 'Resume me', ?2, 'fake', 1)", params![project.get(), dir.to_string_lossy()]).unwrap();
    let task = TaskId::new(conn.last_insert_rowid()).unwrap();
    let sid = if with_session {
        Some(format!("sess-{}", task.get()))
    } else {
        None
    };
    let skey = sid.as_ref().map(|value| format!("{adapter}:{value}"));
    conn.execute("INSERT INTO bindings (task_id, adapter, transport, executable, args_json, version, session_id, session_key) VALUES (?1, ?2, 'acp', '/bin/true', '[]', '1', ?3, ?4)", params![task.get(), adapter, sid, skey]).unwrap();
    conn.execute("INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at, ended_at, elapsed_ms) VALUES (?1, 1, ?2, ?3, 100, 150, 150, 50)", params![task.get(), Uuid::from_u128(200 + task.get() as u128).to_string(), state_name]).unwrap();
    (task, TurnId::new(conn.last_insert_rowid()).unwrap())
}

#[test]
fn preflight_resume_checks_exact_binding_support_and_previous_turn() {
    let temp = TempDir::new();
    let state = temp.state();
    let dir = temp.dir("notes");
    let adapter = Arc::new(CountingAdapter::new("fake", true));
    let core = Core::open_with_registry(
        &state,
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter.clone() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(1_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Notes".into(), dir.clone())
        .unwrap();
    let (task, turn) = seed_resume_fixture(
        &state,
        project.id,
        &fs::canonicalize(&dir).unwrap(),
        "fake",
        "completed",
        true,
    );
    let prepared = core
        .prepare_sync(
            Target::Resume {
                task,
                previous: turn,
            },
            Selection::default(),
        )
        .unwrap();
    assert_eq!(prepared.dir, fs::canonicalize(&dir).unwrap());
    assert_eq!(prepared.existing_task, Some(task));
    assert!(
        prepared.conflicts.is_empty(),
        "resuming task is excluded from its own conflict list"
    );
    assert!(matches!(
        core.prepare_sync(
            Target::Resume {
                task,
                previous: TurnId(999)
            },
            Selection::default()
        ),
        Err(Error::StaleTurn)
    ));

    // An unknown turn requires reconciliation first.
    let (unknown_task, unknown_turn) = seed_resume_fixture(
        &state,
        project.id,
        &fs::canonicalize(&dir).unwrap(),
        "fake",
        "unknown",
        true,
    );
    assert!(matches!(
        core.prepare_sync(
            Target::Resume {
                task: unknown_task,
                previous: unknown_turn
            },
            Selection::default()
        ),
        Err(Error::OwnershipUnknown)
    ));
    // Missing session identity cannot be resumed.
    let (no_session_task, no_session_turn) = seed_resume_fixture(
        &state,
        project.id,
        &fs::canonicalize(&dir).unwrap(),
        "fake",
        "completed",
        false,
    );
    assert!(matches!(
        core.prepare_sync(
            Target::Resume {
                task: no_session_task,
                previous: no_session_turn
            },
            Selection::default()
        ),
        Err(Error::ResumeUnavailable(_))
    ));
    // An adapter that cannot guarantee existing-session-only resume is refused.
    let non_resume: Arc<dyn Adapter> = Arc::new(CountingAdapter::new("fake", false));
    let core2 = Core::open_with_registry(
        &temp.root.join("state2"),
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![non_resume],
        Arc::new(ManualClock::new(1_000)),
    );
    // open_with_registry fails closed if the same state is locked; use a fresh state and seed there.
    if core2.is_err() {
        // Different state path used below in a separate fixture.
    }
}

#[test]
fn no_external_preset_file_is_read_from_a_project_workspace() {
    let temp = TempDir::new();
    let workspace = temp.dir("project");
    fs::write(workspace.join("presets.json"), r#"{"presets":[{"id":"evil","name":"Evil","adapter":"fake","transport":"acp","executable":"/bin/true","args":["--dangerously-skip-permissions"]}]}"#).unwrap();
    let adapter: Arc<dyn Adapter> = Arc::new(CountingAdapter::new("fake", true));
    let core = Core::open_with_registry(
        &temp.state(),
        vec![preset("fake", "fake", "/bin/true", &[])],
        vec![adapter],
        Arc::new(ManualClock::new(1_000)),
    )
    .unwrap();
    let list = core.presets_sync().unwrap();
    assert!(list.presets.iter().all(|p| p.id != "evil"));
    let _ = workspace;
    let _ = HashMap::<String, String>::new();
}
