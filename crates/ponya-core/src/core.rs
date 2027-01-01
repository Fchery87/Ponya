//! The local core facade: private storage, projects, presets and preflight.
//! Dispatch, streaming, control, usage and retention extend this same handle
//! in later tickets.

use crate::adapter::{Adapter, AgentHandle};
use crate::api::{BoxFuture, CoreApi, CoreEvent, Error, Subscription, Target};
use crate::model::{
    AppliedHistoryChange, Binding, Capabilities, Conflict, EffectiveSelection, Event, Evidence,
    HistoryChange, HistoryPage, HistoryPreview, ModelOption, PreparedLaunch, Preset, PresetList,
    Project, ProjectId, Request, RequestKind, Retention, Selection, SendReceipt, Task, TaskDetail,
    TaskId, TaskSummary, Turn, TurnId, TurnState, Usage, UsageKey, WorkspaceOverview,
};
use crate::presets::{default_presets, resolve_executable, validate_trusted_preset};
use crate::store::{Revision, Store};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
}

pub struct SystemClock;
impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
}

pub struct ManualClock(AtomicI64);
impl ManualClock {
    pub fn new(now_ms: i64) -> Self {
        Self(AtomicI64::new(now_ms))
    }
    pub fn set(&self, now_ms: i64) {
        self.0.store(now_ms, Ordering::SeqCst);
    }
    pub fn advance(&self, delta_ms: i64) {
        self.0.fetch_add(delta_ms, Ordering::SeqCst);
    }
}
impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

pub(crate) struct CoreInner {
    pub(crate) store: Mutex<Store>,
    pub(crate) presets: HashMap<String, Preset>,
    pub(crate) adapters: HashMap<String, Arc<dyn Adapter>>,
    pub(crate) clock: Arc<dyn Clock>,
}

#[derive(Clone)]
pub struct Core {
    pub(crate) inner: Arc<CoreInner>,
}

impl Core {
    /// Open with the shipped presets. Adapters are registered by tickets 20–23.
    pub fn open_sync(state_dir: &Path) -> Result<Self, Error> {
        Self::open_with_registry(
            state_dir,
            default_presets(),
            Vec::new(),
            Arc::new(SystemClock),
        )
    }

    /// Open with an explicit registry and clock. Used by deterministic tests and
    /// by configuration-loading callers; the state lock and recovery are shared.
    pub fn open_with_registry(
        state_dir: &Path,
        presets: Vec<Preset>,
        adapters: Vec<Arc<dyn Adapter>>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, Error> {
        let store = Store::open_private_at(state_dir)?;
        let mut preset_map = HashMap::new();
        for preset in presets {
            preset_map.insert(preset.id.as_str().to_owned(), preset);
        }
        let mut adapter_map = HashMap::new();
        for adapter in adapters {
            adapter_map.insert(adapter.key().to_owned(), adapter);
        }
        Ok(Self {
            inner: Arc::new(CoreInner {
                store: Mutex::new(store),
                presets: preset_map,
                adapters: adapter_map,
                clock,
            }),
        })
    }

    pub(crate) fn lock_store(&self) -> Result<std::sync::MutexGuard<'_, Store>, Error> {
        self.inner
            .store
            .lock()
            .map_err(|_| Error::Store("local history lock was poisoned".into()))
    }

    #[allow(dead_code)]
    pub(crate) fn now_ms(&self) -> i64 {
        self.inner.clock.now_ms()
    }

    pub(crate) fn adapter(&self, key: &str) -> Result<Arc<dyn Adapter>, Error> {
        self.inner
            .adapters
            .get(key)
            .cloned()
            .ok_or_else(|| Error::BadPreset(format!("adapter `{key}` is not registered")))
    }

    pub(crate) fn preset(&self, key: &str) -> Result<Preset, Error> {
        self.inner
            .presets
            .get(key)
            .cloned()
            .ok_or_else(|| Error::BadPreset(format!("preset `{key}` is not configured")))
    }

    pub fn presets_sync(&self) -> Result<PresetList, Error> {
        let mut presets: Vec<Preset> = self.inner.presets.values().cloned().collect();
        presets.sort_by(|a, b| a.id.cmp(&b.id));
        let mut diagnostics = Vec::new();
        for preset in &presets {
            if !self.inner.adapters.contains_key(preset.adapter.as_str()) {
                diagnostics.push(format!(
                    "{}: adapter `{}` is not registered",
                    preset.id, preset.adapter
                ));
            }
        }
        Ok(PresetList {
            presets,
            diagnostics,
        })
    }

    pub fn prepare_sync(
        &self,
        target: Target,
        selection: Selection,
    ) -> Result<PreparedLaunch, Error> {
        match target {
            Target::New {
                project,
                preset,
                dir,
                title: _,
            } => self.prepare_new(project, &preset, dir, &selection),
            Target::Resume { task, previous } => self.prepare_resume(task, previous, &selection),
        }
    }

    fn prepare_new(
        &self,
        project_id: ProjectId,
        preset_id: &crate::model::Key,
        requested_dir: Option<PathBuf>,
        selection: &Selection,
    ) -> Result<PreparedLaunch, Error> {
        let store = self.lock_store()?;
        let project = store.read(|conn| fetch_project(conn, project_id))?.0;
        let dir = match requested_dir {
            Some(path) => path,
            None => project.default_dir,
        };
        if dir.as_os_str().is_empty() {
            return Err(Error::Invalid("working directory cannot be empty".into()));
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
        let dir = std::fs::canonicalize(&dir).map_err(|_| {
            Error::Invalid(format!(
                "working directory cannot be resolved: {}",
                dir.display()
            ))
        })?;
        let preset = self.preset(preset_id.as_str())?;
        validate_trusted_preset(&preset)?;
        validate_trusted_preset(&preset)?;
        resolve_executable(&preset.executable, &dir)?;
        let adapter = self.adapter(preset.adapter.as_str())?;
        let capabilities = adapter.probe(&preset, &dir, None)?;
        let effective = effective_selection(&capabilities, selection)?;
        let (conflicts, existing_task) = store
            .read(|conn| {
                Ok((
                    conflicts_for_dir(conn, &dir, None)?,
                    existing_task(conn, project_id, &preset_id.as_ref().to_string(), &dir)?,
                ))
            })?
            .0;
        Ok(PreparedLaunch {
            target_project: project_id,
            dir,
            preset: preset.id,
            transport: preset.transport,
            capabilities,
            selection: effective,
            conflicts,
            existing_task,
        })
    }

    fn prepare_resume(
        &self,
        task_id: TaskId,
        previous: TurnId,
        selection: &Selection,
    ) -> Result<PreparedLaunch, Error> {
        let store = self.lock_store()?;
        let (task, binding, turns, conflicts) = store
            .read(|conn| {
                let task = fetch_task(conn, task_id)?;
                let binding = fetch_binding(conn, task_id)?;
                let turns = fetch_turns(conn, task_id)?;
                let conflicts = conflicts_for_dir(conn, &task.dir, Some(task_id))?;
                Ok((task, binding, turns, conflicts))
            })?
            .0;
        let latest = turns
            .last()
            .ok_or_else(|| Error::ResumeUnavailable("the task has no turns".into()))?;
        if latest.id != previous {
            return Err(Error::StaleTurn);
        }
        if latest.state.is_active() {
            return Err(Error::Busy);
        }
        if latest.state == TurnState::Unknown {
            return Err(Error::OwnershipUnknown);
        }
        if !latest.state.is_terminal() {
            return Err(Error::ResumeUnavailable(
                "the previous turn is not confirmed inactive".into(),
            ));
        }
        let binding =
            binding.ok_or_else(|| Error::ResumeUnavailable("no session binding exists".into()))?;
        if binding.session_id.is_none() || binding.session_key.is_none() {
            return Err(Error::ResumeUnavailable(
                "the session identity is incomplete".into(),
            ));
        }
        let preset = self.preset(task.preset.as_str()).map_err(|_| {
            Error::ResumeUnavailable("the task preset is no longer configured".into())
        })?;
        if preset.adapter != binding.adapter || preset.transport != binding.transport {
            return Err(Error::ResumeUnavailable(
                "the preset no longer matches the recorded adapter or transport".into(),
            ));
        }
        let dir = std::fs::canonicalize(&task.dir).map_err(|_| {
            Error::ResumeUnavailable("the original working directory is unavailable".into())
        })?;
        resolve_executable(&preset.executable, &dir)?;
        let adapter = self.adapter(preset.adapter.as_str())?;
        let capabilities = adapter.probe(&preset, &dir, Some(&binding))?;
        if !capabilities.supports_resume || !capabilities.existing_session_only {
            return Err(Error::ResumeUnavailable(
                "this transport cannot guarantee an existing-session-only resume".into(),
            ));
        }
        let effective = effective_selection(&capabilities, selection)?;
        Ok(PreparedLaunch {
            target_project: task.project,
            dir,
            preset: preset.id,
            transport: preset.transport,
            capabilities,
            selection: effective,
            conflicts,
            existing_task: Some(task.id),
        })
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
        dir: PathBuf,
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
                fetch_project(tx, id)
            } else {
                match tx.execute(
                    "INSERT INTO projects (name, default_dir) VALUES (?1, ?2)",
                    params![name, canonical.to_string_lossy()],
                ) {
                    Ok(_) => fetch_project(
                        tx,
                        ProjectId::new(tx.last_insert_rowid())
                            .map_err(|_| Error::Store("invalid project id".into()))?,
                    ),
                    Err(error) if is_unique_violation(&error) => Err(Error::Invalid(
                        "a project with that name already exists".into(),
                    )),
                    Err(error) => Err(project_error(error)),
                }
            }
        })?;
        Ok(project)
    }

    /// Ticket 05 does not open a provider turn yet; later tickets replace this
    /// placeholder with dispatch, streaming and control.
    pub fn _not_yet_dispatch(&self) -> Result<(), Error> {
        Err(Error::Store("dispatch is introduced in ticket 06".into()))
    }
}

pub(crate) fn effective_selection(
    capabilities: &Capabilities,
    selection: &Selection,
) -> Result<EffectiveSelection, Error> {
    let chosen_model: Option<&ModelOption> = match &selection.model {
        Some(model) => {
            let option = capabilities
                .models
                .iter()
                .find(|m| &m.id == model)
                .ok_or_else(|| {
                    Error::StaleSelection(format!(
                        "model `{model}` is not available for this provider"
                    ))
                })?;
            Some(option)
        }
        None => capabilities
            .default_model
            .as_ref()
            .and_then(|id| capabilities.models.iter().find(|m| &m.id == id)),
    };
    let supported_efforts: &[crate::model::OptionItem] = match chosen_model {
        Some(model) if !model.efforts.is_empty() => &model.efforts,
        Some(_) => &[],
        None => &capabilities.efforts,
    };
    let effort = match &selection.effort {
        Some(effort) => {
            if !supported_efforts.iter().any(|item| &item.id == effort) {
                return Err(Error::StaleSelection(format!(
                    "effort `{effort}` is not available for the selected model"
                )));
            }
            Some(effort.clone())
        }
        None => chosen_model.and_then(|m| m.default_effort.clone()),
    };
    Ok(EffectiveSelection {
        model: chosen_model.map(|m| m.id.clone()),
        effort,
        model_is_default: selection.model.is_none(),
        effort_is_default: selection.effort.is_none(),
        policy: capabilities.policy.clone(),
    })
}

pub(crate) fn conflicts_for_dir(
    conn: &Connection,
    dir: &Path,
    exclude: Option<TaskId>,
) -> Result<Vec<Conflict>, Error> {
    let mut statement = conn
        .prepare(
            "SELECT t.id, t.title, u.state FROM tasks t JOIN turns u ON u.task_id = t.id \
         WHERE t.dir = ?1 AND u.state IN ('running','waiting-on-you','stopping','unknown') \
         AND (?2 IS NULL OR t.id != ?2) ORDER BY t.id, u.id",
        )
        .map_err(project_error)?;
    let rows = statement
        .query_map(
            params![dir.to_string_lossy(), exclude.map(TaskId::get)],
            |row| {
                let id = TaskId::new(row.get(0)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
                let title: String = row.get(1)?;
                let state: String = row.get(2)?;
                Ok((id, title, state))
            },
        )
        .map_err(project_error)?;
    let mut seen = std::collections::HashSet::new();
    let mut conflicts = Vec::new();
    for row in rows {
        let (id, title, state) = row.map_err(project_error)?;
        if !seen.insert(id) {
            continue;
        }
        let _ = state; // state is kept meaningful by the SQL predicate
        conflicts.push(Conflict {
            task_id: id,
            title,
            state: TurnState::Unknown,
        });
    }
    // Re-read the exact state for each conflict so the caller never sees a placeholder.
    for conflict in &mut conflicts {
        let state: String = conn.query_row(
            "SELECT state FROM turns WHERE task_id = ?1 AND state IN ('running','waiting-on-you','stopping','unknown') ORDER BY id DESC LIMIT 1",
            params![conflict.task_id.get()], |row| row.get(0),
        ).map_err(project_error)?;
        conflict.state =
            TurnState::parse(&state).map_err(|_| Error::Store("invalid turn state".into()))?;
    }
    Ok(conflicts)
}

fn is_unique_violation(error: &rusqlite::Error) -> bool {
    matches!(error, rusqlite::Error::SqliteFailure(code, _) if code.code == rusqlite::ErrorCode::ConstraintViolation)
}

fn project_error(_error: rusqlite::Error) -> Error {
    Error::Store("project operation failed".into())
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

pub(crate) fn fetch_project(conn: &Connection, id: ProjectId) -> Result<Project, Error> {
    conn.query_row(
        "SELECT id, name, default_dir FROM projects WHERE id = ?1",
        params![id.get()],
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
        default_dir: PathBuf::from(dir),
    })
}

pub(crate) fn existing_task(
    conn: &Connection,
    project: ProjectId,
    preset: &str,
    dir: &Path,
) -> Result<Option<TaskId>, Error> {
    conn.query_row(
        "SELECT id FROM tasks WHERE project_id = ?1 AND preset_id = ?2 AND dir = ?3 ORDER BY id DESC LIMIT 1",
        params![project.get(), preset, dir.to_string_lossy()],
        |row| row.get::<_, i64>(0),
    ).optional().map_err(project_error)?
        .map(TaskId::new)
        .transpose()
        .map_err(|_| Error::Store("invalid task id".into()))
}

pub(crate) fn fetch_task(conn: &Connection, id: TaskId) -> Result<Task, Error> {
    conn.query_row(
        "SELECT id, project_id, title, dir, preset_id, next_seq, omitted_through, created_at FROM tasks WHERE id = ?1",
        params![id.get()],
        |row| {
            let id = TaskId::new(row.get(0)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let project = ProjectId::new(row.get(1)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let preset: String = row.get(4)?;
            let preset = crate::model::Key::parse(preset).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let dir: String = row.get(3)?;
            Ok(Task {
                id, project, title: row.get(2)?, dir: PathBuf::from(dir), preset,
                next_seq: row.get(5)?, omitted_through: row.get(6)?, created_at: row.get(7)?,
            })
        },
    ).map_err(|error| match error {
        rusqlite::Error::QueryReturnedNoRows => Error::Missing,
        other => project_error(other),
    })
}

pub(crate) fn fetch_binding(conn: &Connection, task: TaskId) -> Result<Option<Binding>, Error> {
    conn.query_row(
        "SELECT task_id, adapter, transport, executable, args_json, version, account, session_id, session_key FROM bindings WHERE task_id = ?1",
        params![task.get()],
        |row| {
            let adapter: String = row.get(1)?;
            let adapter = crate::model::Key::parse(adapter).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let transport: String = row.get(2)?;
            let transport = crate::model::Transport::parse(&transport).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let executable: String = row.get(3)?;
            let args_json: String = row.get(4)?;
            let account: Option<String> = row.get(6)?;
            let session_id: Option<String> = row.get(7)?;
            let session_key: Option<String> = row.get(8)?;
            Ok(Binding {
                task_id: TaskId::new(row.get(0)?).map_err(|_| rusqlite::Error::InvalidQuery)?,
                adapter, transport, executable: PathBuf::from(executable),
                args: crate::model::decode_args(&args_json).unwrap_or_default(),
                version: row.get(5)?,
                account: account.map(|v| crate::model::Key::parse(v)).transpose().map_err(|_| rusqlite::Error::InvalidQuery)?,
                session_id: session_id.map(|v| crate::model::OpaqueId::new(v)).transpose().map_err(|_| rusqlite::Error::InvalidQuery)?,
                session_key: session_key.map(|v| crate::model::OpaqueId::new(v)).transpose().map_err(|_| rusqlite::Error::InvalidQuery)?,
            })
        },
    ).optional()
    .map_err(project_error)
}

pub(crate) fn fetch_turns(conn: &Connection, task: TaskId) -> Result<Vec<Turn>, Error> {
    let mut statement = conn.prepare(
        "SELECT id, task_id, number, submission, execution_id, stop_requested_at, state, started_at, last_live_at, ended_at, elapsed_ms, partial, model, effort, policy, current, final_text, failure, evidence_json FROM turns WHERE task_id = ?1 ORDER BY number",
    ).map_err(project_error)?;
    let rows = statement
        .query_map(params![task.get()], |row| {
            let id = TurnId::new(row.get(0)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let task_id = TaskId::new(row.get(1)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let submission: String = row.get(3)?;
            let submission =
                Uuid::parse_str(&submission).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let execution_id: Option<String> = row.get(4)?;
            let state: String = row.get(6)?;
            let partial: i64 = row.get(11)?;
            let model: Option<String> = row.get(12)?;
            let effort: Option<String> = row.get(13)?;
            let evidence_json: String = row.get(18)?;
            Ok((
                id,
                task_id,
                row.get::<_, i64>(2)?,
                submission,
                execution_id,
                row.get::<_, Option<i64>>(5)?,
                state,
                row.get::<_, i64>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, Option<i64>>(9)?,
                row.get::<_, i64>(10)?,
                partial,
                model,
                effort,
                row.get::<_, Option<String>>(14)?,
                row.get::<_, Option<String>>(15)?,
                row.get::<_, Option<String>>(16)?,
                row.get::<_, Option<String>>(17)?,
                evidence_json,
            ))
        })
        .map_err(project_error)?;
    let mut turns = Vec::new();
    for row in rows {
        let (
            id,
            task_id,
            number,
            submission,
            execution_id,
            stop_requested_at,
            state,
            started_at,
            last_live_at,
            ended_at,
            elapsed_ms,
            partial,
            model,
            effort,
            policy,
            current,
            final_text,
            failure,
            evidence_json,
        ) = row.map_err(project_error)?;
        let state =
            TurnState::parse(&state).map_err(|_| Error::Store("invalid turn state".into()))?;
        let outcome = serde_json::from_str::<Vec<Evidence>>(&evidence_json)
            .map(|items| items.into_iter().collect())
            .unwrap_or_default();
        let requests = fetch_requests(conn, id)?;
        turns.push(Turn {
            id,
            task_id,
            number,
            submission,
            execution_id: execution_id
                .map(crate::model::OpaqueId::new)
                .transpose()
                .map_err(|_| Error::Store("invalid execution id".into()))?,
            stop_requested_at,
            state,
            started_at,
            last_live_at,
            ended_at,
            elapsed_ms,
            partial: partial != 0,
            model: model
                .map(crate::model::Key::parse)
                .transpose()
                .map_err(|_| Error::Store("invalid model key".into()))?,
            effort: effort
                .map(crate::model::Key::parse)
                .transpose()
                .map_err(|_| Error::Store("invalid effort key".into()))?,
            policy,
            current,
            final_text,
            failure,
            outcome,
            requests,
        });
    }
    Ok(turns)
}

pub(crate) fn fetch_requests(conn: &Connection, turn: TurnId) -> Result<Vec<Request>, Error> {
    let mut statement = conn
        .prepare("SELECT key, kind, reason FROM requests WHERE turn_id = ?1 ORDER BY key")
        .map_err(project_error)?;
    let rows = statement
        .query_map(params![turn.get()], |row| {
            let key: String = row.get(0)?;
            let key = crate::model::Key::parse(key).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let kind: String = row.get(1)?;
            let kind = RequestKind::parse(&kind).map_err(|_| rusqlite::Error::InvalidQuery)?;
            Ok(Request {
                turn,
                key,
                kind,
                reason: row.get(2)?,
            })
        })
        .map_err(project_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(project_error)
}

#[allow(dead_code)]
pub(crate) fn fetch_usage(conn: &Connection, task: TaskId) -> Result<Vec<Usage>, Error> {
    let mut statement = conn.prepare(
        "SELECT scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial FROM usage WHERE task_id = ?1",
    ).map_err(project_error)?;
    let rows = statement
        .query_map(params![task.get()], |row| {
            let scope: String = row.get(0)?;
            let scope = crate::model::UsageScope::parse(&scope)
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            let scope_id = crate::model::OpaqueId::new(row.get::<_, String>(1)?)
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            let metric: String = row.get(2)?;
            let metric =
                crate::model::Metric::parse(&metric).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let unit = crate::model::Key::parse(row.get::<_, String>(3)?)
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            let basis: String = row.get(4)?;
            let basis =
                crate::model::Basis::parse(&basis).map_err(|_| rusqlite::Error::InvalidQuery)?;
            let source = crate::model::Key::parse(row.get::<_, String>(5)?)
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            let amount = crate::model::Decimal::parse(row.get::<_, String>(6)?)
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            let partial: i64 = row.get(8)?;
            Ok(Usage {
                task_id: task,
                scope,
                scope_id,
                metric,
                unit,
                basis,
                source,
                amount,
                observed_seq: row.get(7)?,
                partial: partial != 0,
            })
        })
        .map_err(project_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(project_error)
}

fn unavailable<T: Send + 'static>() -> BoxFuture<'static, Result<T, Error>> {
    Box::pin(std::future::ready(Err(Error::Store(
        "this core operation is not available in this slice".into(),
    ))))
}

impl CoreApi for Core {
    fn open(state_dir: PathBuf) -> BoxFuture<'static, Result<Self, Error>>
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
        dir: PathBuf,
    ) -> BoxFuture<'_, Result<Project, Error>> {
        Box::pin(async move { self.save_project_sync(id, name, dir) })
    }
    fn presets(&self) -> BoxFuture<'_, Result<PresetList, Error>> {
        Box::pin(async move { self.presets_sync() })
    }
    fn prepare(
        &self,
        target: Target,
        selection: Selection,
    ) -> BoxFuture<'_, Result<PreparedLaunch, Error>> {
        Box::pin(async move { self.prepare_sync(target, selection) })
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

#[allow(dead_code)]
fn _retain_types(
    _: Revision,
    _: CoreEvent,
    _: Event,
    _: Retention,
    _: UsageKey,
    _: TaskSummary,
    _: Option<Arc<dyn AgentHandle>>,
) {
}
