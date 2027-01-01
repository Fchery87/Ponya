//! Ticket 13: explicit scoped history clearing and bounded retention.

use ponya_core::api::Error;
use ponya_core::model::*;
use ponya_core::{Core, ManualClock};
use rusqlite::{params, Connection};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static NEXT: AtomicU64 = AtomicU64::new(1);
const DAY: i64 = 86_400_000;
const NOW: i64 = 10_000_000_000;

struct Temp {
    root: PathBuf,
    state: PathBuf,
}
impl Temp {
    fn new() -> Self {
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let root =
            std::env::temp_dir().join(format!("ponya-retention-{}-{id}", std::process::id()));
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
    fn db(&self) -> PathBuf {
        self.state.join("history.sqlite")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn open(temp: &Temp, clock: Arc<ManualClock>) -> Core {
    Core::open_with_registry(&temp.state, Vec::new(), Vec::new(), clock).unwrap()
}

struct Seeded {
    task: TaskId,
    turn: TurnId,
    session: String,
}

fn seed_task(
    conn: &Connection,
    project: ProjectId,
    dir: &Path,
    title: &str,
    state: &str,
    at: i64,
    session_suffix: &str,
) -> Seeded {
    conn.execute(
        "INSERT INTO tasks (project_id, title, title_origin_seq, title_origin_at, dir, preset_id, next_seq, omitted_through, created_at) VALUES (?1, ?2, 1, ?3, ?4, 'fake', 4, 0, ?3)",
        params![project.get(), title, at, dir.to_string_lossy()],
    ).unwrap();
    let task = TaskId::new(conn.last_insert_rowid()).unwrap();
    let session = format!("fake:sess-{session_suffix}");
    conn.execute(
        "INSERT INTO bindings (task_id, adapter, transport, executable, args_json, version, session_id, session_key) VALUES (?1, 'fake', 'acp', '/bin/true', '[]', '1', ?2, ?3)",
        params![task.get(), format!("sess-{session_suffix}"), session],
    ).unwrap();
    let ended: Option<i64> = if state == "unknown" {
        None
    } else {
        Some(at + 100)
    };
    let evidence = r#"[{"denial":{"tool":"shell","reason":"Sensitive policy reason"}},{"agent_claim":{"text":"Sensitive agent claim text"}},{"unverified":null}]"#;
    conn.execute(
        "INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at, ended_at, elapsed_ms, partial, current, current_origin_seq, current_origin_at, final_text, final_origin_seq, final_origin_at, evidence_json, evidence_origin_seq, evidence_origin_at, delivery) VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, 100, 0, 'Sensitive current activity', 1, ?4, 'Sensitive final response', 2, ?4, ?7, 1, ?4, 'sent')",
        params![task.get(), uuid::Uuid::from_u128(10_000 + task.get() as u128).to_string(), state, at, at + 50, ended, evidence],
    ).unwrap();
    let turn = TurnId::new(conn.last_insert_rowid()).unwrap();
    for (seq, kind, text) in [
        (
            1,
            "prompt",
            format!("Sensitive prompt text {session_suffix}"),
        ),
        (2, "output", "Sensitive final response".to_string()),
        (3, "state", "Turn finished".to_string()),
    ] {
        conn.execute("INSERT INTO events (task_id, seq, turn_id, at, source, kind, text, truncated) VALUES (?1, ?2, ?3, ?4, 'user', ?5, ?6, 0)", params![task.get(), seq, turn.get(), at + seq, kind, text]).unwrap();
    }
    conn.execute("INSERT INTO requests (turn_id, key, kind, reason, origin_seq, origin_at) VALUES (?1, 'perm-1', 'permission', 'Sensitive permission detail', 1, ?2)", params![turn.get(), at]).unwrap();
    conn.execute("INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial) VALUES (?1, 'turn', ?2, 'tokens', 'tokens', 'reported', 'acp', '420', 1, 0)", params![task.get(), turn.get().to_string()]).unwrap();
    conn.execute("INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial) VALUES (?1, 'turn', ?2, 'cost', 'USD', 'reported', 'acp', '0.04', 1, 0)", params![task.get(), turn.get().to_string()]).unwrap();
    Seeded { task, turn }
}

fn raw(temp: &Temp) -> Connection {
    Connection::open(temp.db()).unwrap()
}
fn event_count(conn: &Connection, task: TaskId) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM events WHERE task_id = ?1",
        params![task.get()],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn clear_preview_is_read_only_and_confirmation_removes_only_eligible_content_and_preserves_records()
{
    let temp = Temp::new();
    let clock = Arc::new(ManualClock::new(NOW));
    let core = open(&temp, clock.clone());
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir())
        .unwrap();
    let dir = fs::canonicalize(temp.dir()).unwrap();
    let conn = raw(&temp);
    let active = seed_task(
        &conn,
        project.id,
        &dir,
        "Active unknown title",
        "unknown",
        NOW - 1_000,
        "active",
    );
    let done = seed_task(
        &conn,
        project.id,
        &dir,
        "Private done title",
        "completed",
        NOW - 2_000,
        "done",
    );
    drop(conn);

    let preview = core
        .preview_history_sync(HistoryChange::Clear(vec![active.task, done.task]))
        .unwrap();
    assert_eq!(preview.selected_tasks, vec![done.task]);
    assert_eq!(preview.excluded.len(), 1);
    assert!(
        preview.excluded[0].0 == active.task
            && preview.excluded[0].1.contains("active or unresolved")
    );
    assert_eq!(preview.affected_turns, 1);
    assert!(preview.event_bytes_to_remove > 0);
    // Preview must not mutate any content.
    let conn = raw(&temp);
    let title: String = conn
        .query_row(
            "SELECT title FROM tasks WHERE id = ?1",
            params![done.task.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(title, "Private done title");
    assert_eq!(event_count(&conn, done.task), 3);
    assert_eq!(event_count(&conn, active.task), 3);
    drop(conn);

    let applied = core.confirm_history_sync(preview.id).unwrap();
    assert_eq!(applied.cleared_tasks, vec![done.task]);
    assert_eq!(applied.excluded.len(), 1);
    assert_eq!(applied.removed_events, 3);
    assert!(applied.retained_tasks.contains(&active.task));
    assert!(!applied.retained_tasks.contains(&done.task));
    let conn = raw(&temp);
    // Cleared task: all content removed/genericized, metadata and usage kept.
    let (title, omitted, title_origin): (String, i64, Option<i64>) = conn
        .query_row(
            "SELECT title, omitted_through, title_origin_seq FROM tasks WHERE id = ?1",
            params![done.task.get()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(title, format!("Task P{}", done.task.get()));
    assert_eq!(omitted, 3);
    assert_eq!(title_origin, None);
    assert_eq!(event_count(&conn, done.task), 0);
    let (state, final_text, current, evidence, started, ended): (String, Option<String>, Option<String>, String, i64, Option<i64>) = conn.query_row("SELECT state, final_text, current, evidence_json, started_at, ended_at FROM turns WHERE id = ?1", params![done.turn.get()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).unwrap();
    assert_eq!(state, "completed");
    assert_eq!((started, ended), (NOW - 2_000, Some(NOW - 1_900)));
    assert_eq!(final_text, None);
    assert_eq!(current, None);
    assert!(!evidence.contains("Sensitive agent claim"));
    assert!(!evidence.contains("Sensitive policy reason"));
    assert!(evidence.contains("shell") && evidence.contains("unverified"));
    let reason: String = conn
        .query_row(
            "SELECT reason FROM requests WHERE turn_id = ?1",
            params![done.turn.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(reason, "Earlier request content omitted");
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM usage WHERE task_id = ?1",
            params![done.task.get()],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    assert!(conn
        .query_row(
            "SELECT session_key FROM bindings WHERE task_id = ?1",
            params![done.task.get()],
            |r| r.get::<_, String>(0)
        )
        .unwrap()
        .ends_with("done"));
    // The active/unknown task was not touched.
    let active_title: String = conn
        .query_row(
            "SELECT title FROM tasks WHERE id = ?1",
            params![active.task.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(active_title, "Active unknown title");
    assert_eq!(event_count(&conn, active.task), 3);
    assert!(conn
        .query_row(
            "SELECT final_text FROM turns WHERE id = ?1",
            params![active.turn.get()],
            |r| r.get::<_, Option<String>>(0)
        )
        .unwrap()
        .is_some());
    drop(conn);

    // A preview is single-use and scoped; expired/invalid changes fail closed.
    assert!(matches!(
        core.confirm_history_sync(preview.id),
        Err(Error::StalePreview)
    ));
    assert!(matches!(
        core.preview_history_sync(HistoryChange::Clear(Vec::new())),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        core.preview_history_sync(HistoryChange::SetRetention(Retention {
            content_bytes: 0,
            days: 30
        })),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        core.preview_history_sync(HistoryChange::Clear(vec![TaskId(9999)])),
        Err(Error::Missing)
    ));
    let expiring = core
        .preview_history_sync(HistoryChange::Clear(vec![done.task]))
        .unwrap();
    clock.advance(300_001);
    assert!(matches!(
        core.confirm_history_sync(expiring.id),
        Err(Error::StalePreview)
    ));
}

#[test]
fn policy_preview_confirms_policy_and_prunes_by_age_and_volume_without_losing_metadata() {
    let temp = Temp::new();
    let clock = Arc::new(ManualClock::new(NOW));
    let core = open(&temp, clock.clone());
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir())
        .unwrap();
    let dir = fs::canonicalize(temp.dir()).unwrap();
    let conn = raw(&temp);
    let old = seed_task(
        &conn,
        project.id,
        &dir,
        "Old private title",
        "completed",
        NOW - 40 * DAY,
        "old",
    );
    let recent = seed_task(
        &conn,
        project.id,
        &dir,
        "Recent private title",
        "unknown",
        NOW - DAY,
        "recent",
    );
    drop(conn);

    let policy = Retention {
        content_bytes: 100_000,
        days: 30,
    };
    let preview = core
        .preview_history_sync(HistoryChange::SetRetention(policy.clone()))
        .unwrap();
    assert_eq!(preview.after, Some(policy.clone()));
    assert!(preview.event_bytes_to_remove > 0);
    let applied = core.confirm_history_sync(preview.id).unwrap();
    assert_eq!(applied.retention, policy);
    assert!(applied.removed_events >= 3, "all old events are pruned");
    let conn = raw(&temp);
    let stored: (i64, i64) = conn
        .query_row(
            "SELECT content_bytes, days FROM retention WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(stored, (100_000, 30));
    assert_eq!(event_count(&conn, old.task), 0);
    let old_title: String = conn
        .query_row(
            "SELECT title FROM tasks WHERE id = ?1",
            params![old.task.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(old_title, format!("Task P{}", old.task.get()));
    assert_eq!(
        conn.query_row(
            "SELECT final_text FROM turns WHERE id = ?1",
            params![old.turn.get()],
            |r| r.get::<_, Option<String>>(0)
        )
        .unwrap(),
        None
    );
    let evidence: String = conn
        .query_row(
            "SELECT evidence_json FROM turns WHERE id = ?1",
            params![old.turn.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(evidence.contains("shell") && !evidence.contains("Sensitive"));
    assert!(
        conn.query_row(
            "SELECT omitted_through FROM tasks WHERE id = ?1",
            params![old.task.get()],
            |r| r.get::<_, i64>(0)
        )
        .unwrap()
            >= 3
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM usage WHERE task_id = ?1",
            params![old.task.get()],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    assert!(conn
        .query_row(
            "SELECT session_key FROM bindings WHERE task_id = ?1",
            params![old.task.get()],
            |r| r.get::<_, String>(0)
        )
        .unwrap()
        .contains("old"));
    assert_eq!(
        event_count(&conn, recent.task),
        3,
        "recent content within the age limit is kept when under the volume cap"
    );
    drop(conn);

    // A tiny volume cap prunes events by oldest first and preserves unknown bindings.
    let tiny = Retention {
        content_bytes: 40,
        days: 30,
    };
    let preview = core
        .preview_history_sync(HistoryChange::SetRetention(tiny.clone()))
        .unwrap();
    let applied = core.confirm_history_sync(preview.id).unwrap();
    assert_eq!(applied.retention, tiny);
    assert!(applied.removed_events > 0);
    let conn = raw(&temp);
    assert!(event_count(&conn, recent.task) < 3);
    let recent_title: String = conn
        .query_row(
            "SELECT title FROM tasks WHERE id = ?1",
            params![recent.task.get()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!recent_title.contains("Sensitive") && recent_title != "Recent private title");
    assert_eq!(
        conn.query_row(
            "SELECT state FROM turns WHERE id = ?1",
            params![recent.turn.get()],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "unknown"
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM usage WHERE task_id = ?1",
            params![recent.task.get()],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    assert!(conn
        .query_row(
            "SELECT session_key FROM bindings WHERE task_id = ?1",
            params![recent.task.get()],
            |r| r.get::<_, String>(0)
        )
        .unwrap()
        .contains("recent"));
    drop(conn);

    // The chosen policy survives reopening, and old content is pruned at startup.
    drop(core);
    let reopened = open(&temp, clock.clone());
    let conn = raw(&temp);
    let stored: (i64, i64) = conn
        .query_row(
            "SELECT content_bytes, days FROM retention WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(stored, (40, 30));
    assert!(conn
        .query_row(
            "SELECT session_key FROM bindings WHERE task_id = ?1",
            params![recent.task.get()],
            |r| r.get::<_, String>(0)
        )
        .unwrap()
        .contains("recent"));
    drop(conn);
    assert!(reopened.inspect_sync(old.task).unwrap().usage.len() == 2);
}

#[test]
fn startup_prunes_expired_events_without_touching_recent_ones_or_usage() {
    let temp = Temp::new();
    let clock = Arc::new(ManualClock::new(NOW));
    let core = open(&temp, clock.clone());
    let project = core
        .save_project_sync(None, "Store".into(), temp.dir())
        .unwrap();
    let dir = fs::canonicalize(temp.dir()).unwrap();
    let conn = raw(&temp);
    let expired = seed_task(
        &conn,
        project.id,
        &dir,
        "Expired title",
        "completed",
        NOW - 31 * DAY,
        "expired",
    );
    let fresh = seed_task(
        &conn,
        project.id,
        &dir,
        "Fresh title",
        "completed",
        NOW - 2 * DAY,
        "fresh",
    );
    drop(conn);
    drop(core);
    let reopened = open(&temp, clock.clone());
    let conn = raw(&temp);
    assert_eq!(event_count(&conn, expired.task), 0);
    assert_eq!(
        conn.query_row(
            "SELECT title FROM tasks WHERE id = ?1",
            params![expired.task.get()],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        format!("Task P{}", expired.task.get())
    );
    assert_eq!(event_count(&conn, fresh.task), 3);
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM usage WHERE task_id = ?1",
            params![expired.task.get()],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    drop(conn);
    let detail = reopened.inspect_sync(expired.task).unwrap();
    assert_eq!(detail.turns[0].state, TurnState::Completed);
    assert_eq!(detail.metrics.tokens, Some(420));
    assert!(detail.history_omitted);
}
