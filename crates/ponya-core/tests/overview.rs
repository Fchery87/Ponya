//! Ticket 14: read-only workspace overview across projects.

use ponya_core::model::*;
use ponya_core::{Core, ManualClock};
use rusqlite::{params, Connection};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static NEXT: AtomicU64 = AtomicU64::new(1);
struct Temp {
    root: PathBuf,
    state: PathBuf,
}
impl Temp {
    fn new() -> Self {
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("ponya-overview-{}-{id}", std::process::id()));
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

fn open(temp: &Temp) -> Core {
    Core::open_with_registry(
        &temp.state,
        Vec::new(),
        Vec::new(),
        Arc::new(ManualClock::new(50_000)),
    )
    .unwrap()
}

struct Seed<'a> {
    title: &'a str,
    state: &'a str,
    current: &'a str,
    partial: bool,
    elapsed: i64,
    evidence: &'a str,
    output: &'a str,
    tokens: Option<&'a str>,
    cost: Option<&'a str>,
    request: Option<&'a str>,
}
fn seed_task(
    conn: &Connection,
    project: ProjectId,
    dir: &Path,
    preset: &str,
    seed: &Seed<'_>,
) -> TaskId {
    conn.execute(
        "INSERT INTO tasks (project_id, title, dir, preset_id, next_seq, created_at) VALUES (?1, ?2, ?3, ?4, 4, 1)",
        params![project.get(), seed.title, dir.to_string_lossy(), preset],
    ).unwrap();
    let task = TaskId::new(conn.last_insert_rowid()).unwrap();
    conn.execute(
        "INSERT INTO bindings (task_id, adapter, transport, executable, args_json, version, session_id, session_key) VALUES (?1, 'fake', 'acp', '/bin/true', '[]', '1', ?2, ?3)",
        params![task.get(), format!("sess-{task}"), format!("fake:sess-{task}")],
    ).unwrap();
    let started = 1_000 + seed.elapsed;
    let ended = if seed.state == "running" || seed.state == "unknown" {
        None
    } else {
        Some(started + seed.elapsed)
    };
    conn.execute(
        "INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at, ended_at, elapsed_ms, partial, current, final_text, evidence_json, delivery) VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'sent')",
        params![task.get(), uuid::Uuid::from_u128(20_000 + task.get() as u128).to_string(), seed.state, started, started + 10, ended, seed.elapsed, if seed.partial { 1 } else { 0 }, seed.current, if seed.state == "completed" { Some(seed.output) } else { None }, seed.evidence],
    ).unwrap();
    let turn = TurnId::new(conn.last_insert_rowid()).unwrap();
    for (i, kind, text) in [
        (1, "prompt", "do work"),
        (2, "output", seed.output),
        (3, "state", "received"),
    ] {
        conn.execute("INSERT INTO events (task_id, seq, turn_id, at, source, kind, text, truncated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)", params![task.get(), i, turn.get(), started + i, if i == 2 { "stdout" } else { "core" }, kind, text]).unwrap();
    }
    if let Some(tokens) = seed.tokens {
        conn.execute("INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial) VALUES (?1, 'turn', ?2, 'tokens', 'tokens', 'reported', 'acp', ?3, 1, 0)", params![task.get(), turn.get().to_string(), tokens]).unwrap();
    }
    if let Some(cost) = seed.cost {
        conn.execute("INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial) VALUES (?1, 'turn', ?2, 'cost', 'USD', 'reported', 'acp', ?3, 1, 0)", params![task.get(), turn.get().to_string(), cost]).unwrap();
    }
    if let Some(request) = seed.request {
        conn.execute("INSERT INTO requests (turn_id, key, kind, reason, origin_seq, origin_at) VALUES (?1, 'perm-1', 'permission', ?2, 1, ?3)", params![turn.get(), request, started]).unwrap();
    }
    task
}

#[test]
fn overview_lists_stable_distinct_tasks_across_projects_without_provider_calls() {
    let temp = Temp::new();
    let core = open(&temp);
    let store_dir = temp.dir("store");
    let notes_dir = temp.dir("notes");
    let store = core
        .save_project_sync(None, "Store".into(), store_dir.clone())
        .unwrap();
    let notes = core
        .save_project_sync(None, "Notes".into(), notes_dir.clone())
        .unwrap();
    let store_dir = fs::canonicalize(store_dir).unwrap();
    let notes_dir = fs::canonicalize(notes_dir).unwrap();
    let conn = Connection::open(temp.state.join("history.sqlite")).unwrap();
    let done_evidence = r#"[{"denial":{"tool":"shell","reason":"denied"}},{"agent_claim":{"text":"12 tests passed"}},{"unverified":null}]"#;
    let done = seed_task(
        &conn,
        store.id,
        &store_dir,
        "opencode",
        &Seed {
            title: "Same title",
            state: "completed",
            current: "Turn finished",
            partial: false,
            elapsed: 40_000,
            evidence: done_evidence,
            output: "12 tests passed",
            tokens: Some("860"),
            cost: Some("0.00"),
            request: None,
        },
    );
    let waiting = seed_task(
        &conn,
        store.id,
        &store_dir,
        "opencode",
        &Seed {
            title: "Check refunds",
            state: "waiting-on-you",
            current: "run refund tests",
            partial: false,
            elapsed: 30_000,
            evidence: "[]",
            output: "needs permission",
            tokens: None,
            cost: None,
            request: Some("run refund tests"),
        },
    );
    let unknown = seed_task(
        &conn,
        store.id,
        &store_dir,
        "opencode",
        &Seed {
            title: "Index notes",
            state: "unknown",
            current: "Last output before loss",
            partial: true,
            elapsed: 50_000,
            evidence: "[]",
            output: "last output",
            tokens: None,
            cost: None,
            request: None,
        },
    );
    let same_title_other_project = seed_task(
        &conn,
        notes.id,
        &notes_dir,
        "agy",
        &Seed {
            title: "Same title",
            state: "running",
            current: "Reading notes",
            partial: false,
            elapsed: 20_000,
            evidence: "[]",
            output: "Reading totals.rs",
            tokens: Some("2400"),
            cost: None,
            request: None,
        },
    );
    conn.execute("INSERT INTO tasks (project_id, title, dir, preset_id, next_seq, created_at) VALUES (?1, 'Blank new task', ?2, 'agy', 1, 1)", params![notes.id.get(), notes_dir.to_string_lossy()]).unwrap();
    let blank = TaskId::new(conn.last_insert_rowid()).unwrap();
    drop(conn);

    let overview = core.overview_sync(None).unwrap();
    assert_eq!(overview.tasks.len(), 5);
    assert_eq!(overview.retention, Retention::default());
    let find = |id: TaskId| overview.tasks.iter().find(|t| t.id == id).unwrap();

    let row = find(done);
    assert_eq!(row.title, "Same title");
    assert_eq!(row.project_name, "Store");
    assert_eq!(row.state, Some(TurnState::Completed));
    assert_eq!(
        (row.adapter.as_ref().map(Key::as_str), row.transport),
        (Some("fake"), Some(Transport::Acp))
    );
    assert_eq!(row.elapsed_ms, 40_000);
    assert!(!row.timestamp_partial);
    assert_eq!(row.metrics.tokens, Some(860));
    assert_eq!(row.metrics.cost.as_ref().map(Decimal::as_str), Some("0"));
    assert_eq!(row.metrics.currency.as_deref(), Some("USD"));
    assert_eq!(row.metrics.cost_basis, Some(Basis::Reported));
    assert!(row.unverified);
    assert_eq!(row.denials.len(), 1);
    assert_eq!(row.denials[0].tool.as_deref(), Some("shell"));
    assert_eq!(row.latest_output.as_deref(), Some("12 tests passed"));
    assert_eq!(
        row.attention_reason.as_deref(),
        Some("Permission denied; see outcome evidence")
    );

    let row = find(waiting);
    assert_eq!(row.state, Some(TurnState::WaitingOnYou));
    assert_eq!(row.attention_reason.as_deref(), Some("run refund tests"));
    assert_eq!(row.metrics.tokens, None);
    assert_eq!(row.metrics.cost, None);
    assert_eq!(row.turn_count, 1);

    let row = find(unknown);
    assert_eq!(row.state, Some(TurnState::Unknown));
    assert!(row.timestamp_partial);
    assert!(row
        .attention_reason
        .as_deref()
        .unwrap_or("")
        .contains("Stop unconfirmed"));
    assert_eq!(row.metrics.tokens, None);
    assert_eq!(row.metrics.cost, None);

    let other = find(same_title_other_project);
    assert_ne!(
        other.id, done,
        "identical titles in different projects keep distinct stable IDs"
    );
    assert_eq!(other.title, "Same title");
    assert_eq!(other.project_name, "Notes");
    assert_eq!(other.state, Some(TurnState::Running));
    assert_eq!(other.metrics.tokens, Some(2400));
    assert_eq!(other.metrics.cost, None);
    assert_eq!(other.latest_output.as_deref(), Some("Reading totals.rs"));
    assert!(other.attention_reason.is_none());

    let row = find(blank);
    assert_eq!(row.state, None);
    assert_eq!(row.turn_count, 0);
    assert_eq!(row.elapsed_ms, 0);
    assert_eq!(row.metrics.tokens, None);
    assert_eq!(row.attention_reason, None);

    let store_only = core.overview_sync(Some(store.id)).unwrap();
    assert_eq!(store_only.tasks.len(), 3);
    assert!(store_only.tasks.iter().all(|t| t.project_id == store.id));
    let notes_only = core.overview_sync(Some(notes.id)).unwrap();
    assert_eq!(notes_only.tasks.len(), 2);
    assert!(notes_only.tasks.iter().all(|t| t.project_id == notes.id));
    assert!(core
        .overview_sync(Some(ProjectId(9999)))
        .unwrap()
        .tasks
        .is_empty());

    let detail = core.inspect_sync(done).unwrap();
    assert_eq!(detail.metrics.tokens, Some(860));
    assert_eq!(detail.usage.len(), 2);
    assert_eq!(detail.turns.len(), 1);
    assert_eq!(detail.turns[0].outcome.len(), 3);
    assert!(matches!(
        core.inspect_sync(TaskId(9999)),
        Err(ponya_core::api::Error::Missing)
    ));

    // Filtering and ordering are read-only; no adapters/presets are registered,
    // so any provider probe or connection would have failed this test.
    let ids_before: Vec<TaskId> = overview.tasks.iter().map(|t| t.id).collect();
    drop(core);
    let reopened = open(&temp);
    let ids_after: Vec<TaskId> = reopened
        .overview_sync(None)
        .unwrap()
        .tasks
        .iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(
        ids_before, ids_after,
        "IDs and ordering are stable across restart"
    );
}
