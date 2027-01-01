//! The local core facade. Later tickets add adapters, dispatch and workers to
//! this same handle; ticket 02 establishes private storage and projects.

use crate::api::{BoxFuture, CoreApi, Error, Subscription, Target};
use crate::model::{
    AppliedHistoryChange, HistoryChange, HistoryPage, HistoryPreview, PreparedLaunch, PresetList,
    Project, ProjectId, Selection, SendReceipt, TaskDetail, TaskId, TaskSummary, Turn, TurnId,
    WorkspaceOverview,
};
use crate::store::{Revision, Store};
use rusqlite::{params, Connection};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

pub(crate) struct CoreInner {
    pub(crate) store: Mutex<Store>,
}

#[derive(Clone)]
pub struct Core {
    pub(crate) inner: Arc<CoreInner>,
}

impl Core {
    /// Open the private state directory synchronously. Async callers use
    /// `<Core as CoreApi>::open`.
    pub fn open_sync(state_dir: &Path) -> Result<Self, Error> {
        let store = Store::open_private_at(state_dir)?;
        Ok(Self {
            inner: Arc::new(CoreInner {
                store: Mutex::new(store),
            }),
        })
    }

    pub(crate) fn lock_store(&self) -> Result<std::sync::MutexGuard<'_, Store>, Error> {
        self.inner
            .store
            .lock()
            .map_err(|_| Error::Store("local history lock was poisoned".into()))
    }

    pub fn projects_sync(&self) -> Result<Vec<Project>, Error> {
        let store = self.lock_store()?;
        let (projects, _) = store.read(read_projects)?;
        Ok(projects)
    }

    pub fn save_project_sync(
        &self,
        id: Option<ProjectId>,
        name: String,
        dir: std::path::PathBuf,
    ) -> Result<Project, Error> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 128 {
            return Err(Error::Invalid(
                "project name must be 1–128 characters".into(),
            ));
        }
        let metadata = std::fs::metadata(&dir).map_err(|_| {
            Error::Invalid(format!(
                "working directory does not exist: {}",
                dir.display()
            ))
        })?;
        if !metadata.is_dir() {
            return Err(Error::Invalid(format!(
                "working directory is not a directory: {}",
                dir.display()
            )));
        }
        let canonical = std::fs::canonicalize(&dir).map_err(|_| {
            Error::Invalid(format!(
                "working directory cannot be resolved: {}",
                dir.display()
            ))
        })?;
        let mut store = self.lock_store()?;
        let (_, revision) = store.read(|_| Ok(()))?;
        let (project, _) = store.commit(revision, |tx| {
            if let Some(id) = id {
                let changed = tx
                    .execute(
                        "UPDATE projects SET name = ?1, default_dir = ?2 WHERE id = ?3",
                        params![name, canonical.to_string_lossy(), id.get()],
                    )
                    .map_err(project_error)?;
                if changed == 0 {
                    return Err(Error::Missing);
                }
                fetch_project(tx, id.get())
            } else {
                let inserted = tx.execute(
                    "INSERT INTO projects (name, default_dir) VALUES (?1, ?2)",
                    params![name, canonical.to_string_lossy()],
                );
                match inserted {
                    Ok(_) => fetch_project(tx, tx.last_insert_rowid()),
                    Err(error) if is_unique_violation(&error) => Err(Error::Invalid(
                        "a project with that name already exists".into(),
                    )),
                    Err(error) => Err(project_error(error)),
                }
            }
        })?;
        Ok(project)
    }
}

fn read_projects(conn: &Connection) -> Result<Vec<Project>, Error> {
    let mut statement = conn
        .prepare("SELECT id, name, default_dir FROM projects ORDER BY name COLLATE NOCASE, id")
        .map_err(project_error)?;
    let rows = statement
        .query_map([], project_from_row)
        .map_err(project_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(project_error)
}

fn fetch_project(conn: &Connection, id: i64) -> Result<Project, Error> {
    conn.query_row(
        "SELECT id, name, default_dir FROM projects WHERE id = ?1",
        params![id],
        project_from_row,
    )
    .map_err(|error| match error {
        rusqlite::Error::QueryReturnedNoRows => Error::Missing,
        other => project_error(other),
    })
}

fn project_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    let id = ProjectId::new(row.get(0)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let dir: String = row.get(2)?;
    Ok(Project {
        id,
        name: row.get(1)?,
        default_dir: std::path::PathBuf::from(dir),
    })
}

fn project_error(_error: rusqlite::Error) -> Error {
    Error::Store("project operation failed".into())
}

fn is_unique_violation(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(code, _) if code.code == rusqlite::ErrorCode::ConstraintViolation
    )
}

fn unavailable<T: Send + 'static>() -> BoxFuture<'static, Result<T, Error>> {
    Box::pin(std::future::ready(Err(Error::Store(
        "this core operation is not available in this slice".into(),
    ))))
}

impl CoreApi for Core {
    fn open(state_dir: std::path::PathBuf) -> BoxFuture<'static, Result<Self, Error>>
    where
        Self: Sized,
    {
        Box::pin(async move { Core::open_sync(&state_dir) })
    }

    fn projects(&self) -> BoxFuture<'_, Result<Vec<Project>, Error>> {
        Box::pin(async move { self.projects_sync() })
    }

    fn save_project(
        &self,
        id: Option<ProjectId>,
        name: String,
        dir: std::path::PathBuf,
    ) -> BoxFuture<'_, Result<Project, Error>> {
        Box::pin(async move { self.save_project_sync(id, name, dir) })
    }

    fn presets(&self) -> BoxFuture<'_, Result<PresetList, Error>> {
        unavailable()
    }

    fn prepare(
        &self,
        _target: Target,
        _selection: Selection,
    ) -> BoxFuture<'_, Result<PreparedLaunch, Error>> {
        unavailable()
    }

    fn send(
        &self,
        _submission: Uuid,
        _target: Target,
        _selection: Selection,
        _prompt: String,
    ) -> BoxFuture<'_, Result<SendReceipt, Error>> {
        unavailable()
    }

    fn receipt(&self, _submission: Uuid) -> BoxFuture<'_, Result<SendReceipt, Error>> {
        unavailable()
    }

    fn overview(
        &self,
        _project: Option<ProjectId>,
    ) -> BoxFuture<'_, Result<WorkspaceOverview, Error>> {
        unavailable()
    }

    fn inspect(&self, _task: TaskId) -> BoxFuture<'_, Result<TaskDetail, Error>> {
        unavailable()
    }

    fn history(
        &self,
        _task: TaskId,
        _after: i64,
        _limit: u16,
    ) -> BoxFuture<'_, Result<HistoryPage, Error>> {
        unavailable()
    }

    fn subscribe(
        &self,
        _task: Option<TaskId>,
        _after: BTreeMap<TaskId, i64>,
    ) -> BoxFuture<'_, Result<Subscription, Error>> {
        unavailable()
    }

    fn stop(&self, _task: TaskId, _turn: TurnId) -> BoxFuture<'_, Result<Turn, Error>> {
        unavailable()
    }

    fn reconcile(&self, _task: TaskId, _turn: TurnId) -> BoxFuture<'_, Result<Turn, Error>> {
        unavailable()
    }

    fn preview_history(
        &self,
        _change: HistoryChange,
    ) -> BoxFuture<'_, Result<HistoryPreview, Error>> {
        unavailable()
    }

    fn confirm_history(
        &self,
        _preview: Uuid,
    ) -> BoxFuture<'_, Result<AppliedHistoryChange, Error>> {
        unavailable()
    }
}

// Keep clippy honest about the intentionally unused Revision import until the
// first read/write feature in ticket 05 asks for the revision directly.
#[allow(dead_code)]
fn _revision_type(_: Revision) {}
#[allow(dead_code)]
fn _summary_type(_: Vec<TaskSummary>) {}
