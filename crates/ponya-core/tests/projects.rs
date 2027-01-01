//! Ticket 02: private storage, project persistence, locks and revision safety.

use ponya_core::api::Error;
use ponya_core::model::{ProjectId, TurnState};
use ponya_core::store::{resolve_state_dir, Revision, Store};
use ponya_core::Core;
use rusqlite::{params, Connection};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);

struct TempHome {
    root: PathBuf,
}

impl TempHome {
    fn new() -> Self {
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("ponya-projects-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&root)
            .unwrap();
        Self { root }
    }
    fn state_dir(&self) -> PathBuf {
        self.root.join("state")
    }
    fn work_dir(&self, name: &str) -> PathBuf {
        let dir = self.root.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn assert_private_dir(path: &Path) {
    let metadata = fs::metadata(path).unwrap();
    assert!(metadata.is_dir());
    assert_eq!(
        metadata.mode() & 0o777,
        0o700,
        "{} must be 0700",
        path.display()
    );
}

fn assert_private_files(path: &Path) {
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        let metadata = fs::symlink_metadata(entry.path()).unwrap();
        if metadata.is_file() {
            assert!(!metadata.file_type().is_symlink());
            assert_eq!(
                metadata.mode() & 0o777,
                0o600,
                "{} must be 0600",
                entry.path().display()
            );
        }
    }
}

#[test]
fn resolves_xdg_and_fallback_state_directories_and_rejects_relative_roots() {
    assert_eq!(
        resolve_state_dir(
            Some("/var/lib/alice-state".as_ref()),
            Some("/home/alice".as_ref())
        )
        .unwrap(),
        PathBuf::from("/var/lib/alice-state/ponya")
    );
    assert_eq!(
        resolve_state_dir(None, Some("/home/alice".as_ref())).unwrap(),
        PathBuf::from("/home/alice/.local/state/ponya")
    );
    assert_eq!(
        resolve_state_dir(Some("".as_ref()), Some("/home/alice".as_ref())).unwrap(),
        PathBuf::from("/home/alice/.local/state/ponya")
    );
    assert!(resolve_state_dir(
        Some("relative/state".as_ref()),
        Some("/home/alice".as_ref())
    )
    .is_err());
    assert!(resolve_state_dir(None, None).is_err());
}

#[test]
fn creates_private_store_and_persists_two_projects_without_duplicates() {
    let home = TempHome::new();
    let state = home.state_dir();
    let store_one = home.work_dir("store-one");
    let notes_one = home.work_dir("notes-one");
    {
        let core = Core::open_sync(&state).unwrap();
        assert_private_dir(&state);
        assert_private_files(&state);
        assert!(core.projects_sync().unwrap().is_empty());

        let store = core
            .save_project_sync(None, "Store".into(), store_one.clone())
            .unwrap();
        let notes = core
            .save_project_sync(None, "Notes".into(), notes_one.clone())
            .unwrap();
        assert_eq!(store.name, "Store");
        assert_eq!(store.default_dir, fs::canonicalize(&store_one).unwrap());
        assert_eq!(notes.name, "Notes");
        assert_eq!(notes.default_dir, fs::canonicalize(&notes_one).unwrap());
        assert_eq!(core.projects_sync().unwrap().len(), 2);
    }
    assert_private_files(&state);

    let reopened = Core::open_sync(&state).unwrap();
    let projects = reopened.projects_sync().unwrap();
    assert_eq!(projects.len(), 2);
    assert_eq!(projects[0].name, "Notes");
    assert_eq!(
        projects[0].default_dir,
        fs::canonicalize(&notes_one).unwrap()
    );
    assert_eq!(projects[1].name, "Store");
    assert_eq!(
        projects[1].default_dir,
        fs::canonicalize(&store_one).unwrap()
    );

    // Updating a default directory affects future launches; identity is stable.
    let notes_id = projects[0].id;
    let updated_dir = home.work_dir("notes-two");
    let updated = reopened
        .save_project_sync(Some(notes_id), "Notebook".into(), updated_dir.clone())
        .unwrap();
    assert_eq!(updated.id, notes_id);
    assert_eq!(updated.default_dir, fs::canonicalize(updated_dir).unwrap());
    assert_eq!(reopened.projects_sync().unwrap()[0].name, "Notebook");
}

#[test]
fn rejects_invalid_projects_and_duplicate_names_without_partial_writes() {
    let home = TempHome::new();
    let state = home.state_dir();
    let core = Core::open_sync(&state).unwrap();
    let dir = home.work_dir("work");
    assert!(matches!(
        core.save_project_sync(None, "   ".into(), dir.clone()),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        core.save_project_sync(None, "Missing".into(), home.root.join("absent")),
        Err(Error::Invalid(_))
    ));
    let file = home.root.join("file");
    fs::write(&file, b"not a directory").unwrap();
    assert!(matches!(
        core.save_project_sync(None, "File".into(), file),
        Err(Error::Invalid(_))
    ));
    core.save_project_sync(None, "Store".into(), dir.clone())
        .unwrap();
    assert!(matches!(
        core.save_project_sync(None, "Store".into(), dir.clone()),
        Err(Error::Invalid(_))
    ));
    assert_eq!(core.projects_sync().unwrap().len(), 1);
    assert!(matches!(
        core.save_project_sync(Some(ProjectId(9999)), "Other".into(), dir),
        Err(Error::Missing)
    ));
    assert_eq!(core.projects_sync().unwrap().len(), 1);
}

#[test]
fn refuses_unsafe_paths_and_permissions() {
    let home = TempHome::new();
    let state = home.state_dir();
    fs::create_dir(&state).unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        Core::open_sync(&state).is_err(),
        "world-readable state dir must be rejected"
    );

    let home2 = TempHome::new();
    let state2 = home2.state_dir();
    let real = home2.work_dir("real-state");
    std::os::unix::fs::symlink(&real, &state2).unwrap();
    assert!(
        Core::open_sync(&state2).is_err(),
        "symlink state dir must be rejected"
    );

    let home3 = TempHome::new();
    let state3 = home3.state_dir();
    {
        let core = Core::open_sync(&state3).unwrap();
        core.save_project_sync(None, "Notes".into(), home3.work_dir("notes"))
            .unwrap();
    }
    let db = state3.join("history.sqlite");
    fs::set_permissions(&db, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(
        Core::open_sync(&state3).is_err(),
        "broad database mode must be rejected"
    );

    let home4 = TempHome::new();
    let state4 = home4.state_dir();
    fs::create_dir(&state4).unwrap();
    fs::set_permissions(&state4, fs::Permissions::from_mode(0o700)).unwrap();
    let target = home4.root.join("elsewhere.sqlite");
    fs::write(&target, b"").unwrap();
    std::os::unix::fs::symlink(&target, state4.join("history.sqlite")).unwrap();
    assert!(
        Core::open_sync(&state4).is_err(),
        "symlink history file must be rejected"
    );

    let not_dir = home4.root.join("just-a-file");
    fs::write(&not_dir, b"x").unwrap();
    assert!(
        Core::open_sync(&not_dir).is_err(),
        "non-directory state path must fail"
    );
}

#[test]
fn exclusive_lock_prevents_a_second_owner_and_releases_on_drop() {
    let home = TempHome::new();
    let state = home.state_dir();
    let first = Core::open_sync(&state).unwrap();
    assert!(matches!(Core::open_sync(&state), Err(Error::AlreadyOpen)));
    drop(first);
    let reopened = Core::open_sync(&state).unwrap();
    reopened
        .save_project_sync(None, "Notes".into(), home.work_dir("notes"))
        .unwrap();
    assert_eq!(reopened.projects_sync().unwrap().len(), 1);
}

#[test]
fn refuses_newer_schema_without_changing_it() {
    let home = TempHome::new();
    let state = home.state_dir();
    fs::create_dir(&state).unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
    let db = state.join("history.sqlite");
    {
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch("CREATE TABLE future_only (id INTEGER); PRAGMA user_version = 999;")
            .unwrap();
    }
    fs::set_permissions(&db, fs::Permissions::from_mode(0o600)).unwrap();
    let error = match Core::open_sync(&state) {
        Ok(_) => panic!("newer schema must be refused"),
        Err(error) => error,
    };
    assert!(
        error.to_string().contains("newer"),
        "unexpected error: {error}"
    );
    let conn = Connection::open(&db).unwrap();
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 999, "a newer schema is never downgraded");
}

#[test]
fn conflicting_revisions_and_failed_commits_leave_state_unchanged() {
    let home = TempHome::new();
    let state = home.state_dir();
    let mut store = Store::open_private_at(&state).unwrap();
    let (_, revision) = store.read(|_| Ok(())).unwrap();
    assert_eq!(revision, Revision(0));
    let (_, next) = store
        .commit(revision, |tx| {
            tx.execute(
                "INSERT INTO projects (name, default_dir) VALUES ('One', '/work/one')",
                [],
            )
            .map_err(|_| Error::Store("insert failed".into()))?;
            Ok(())
        })
        .unwrap();
    assert_eq!(next, Revision(1));
    assert!(matches!(
        store.commit(revision, |_| Ok(())),
        Err(Error::Conflict)
    ));
    let before: i64 = store
        .read(|conn| {
            conn.query_row("SELECT count(*) FROM projects", [], |r| r.get(0))
                .map_err(|_| Error::Store("count failed".into()))
        })
        .unwrap()
        .0;
    let failed = store.commit(next, |tx| -> Result<(), Error> {
        tx.execute(
            "INSERT INTO projects (name, default_dir) VALUES ('Two', '/work/two')",
            [],
        )
        .map_err(|_| Error::Store("insert failed".into()))?;
        Err(Error::Invalid("intentional rollback".into()))
    });
    assert!(matches!(failed, Err(Error::Invalid(_))));
    let after: i64 = store
        .read(|conn| {
            conn.query_row("SELECT count(*) FROM projects", [], |r| r.get(0))
                .map_err(|_| Error::Store("count failed".into()))
        })
        .unwrap()
        .0;
    assert_eq!(before, after);
    assert_eq!(
        store.revision().unwrap(),
        next,
        "a failed commit must not advance the revision or revision row"
    );
}

#[test]
fn startup_marks_previously_active_turns_unknown_before_reads() {
    let home = TempHome::new();
    let state = home.state_dir();
    {
        let core = Core::open_sync(&state).unwrap();
        core.save_project_sync(None, "Store".into(), home.work_dir("store"))
            .unwrap();
    }
    let db = state.join("history.sqlite");
    {
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        conn.execute(
            "INSERT INTO tasks (project_id, title, dir, preset_id, created_at) VALUES (1, 'Active', '/work/store', 'opencode', 1)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at) VALUES (1, 1, 'sub-1', 'stopping', 1000, 4500)",
            params![],
        ).unwrap();
    }
    let core = Core::open_sync(&state).unwrap();
    drop(core);
    let conn = Connection::open(&db).unwrap();
    let (state, partial, elapsed): (String, i64, i64) = conn
        .query_row(
            "SELECT state, partial, elapsed_ms FROM turns WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(TurnState::parse(&state).unwrap(), TurnState::Unknown);
    assert_eq!(partial, 1);
    assert_eq!(elapsed, 3500);
}
