//! The local core facade: private storage, projects, presets and preflight.
//! Dispatch, streaming, control, usage and retention extend this same handle
//! in later tickets.

use crate::adapter::{
    Adapter, AgentHandle, CheckResult, ConnectTarget, ControlResult, Observation, RequestResolution,
};
use crate::api::{BoxFuture, CoreApi, CoreEvent, Error, Subscription, Target};
use crate::model::{
    AppliedHistoryChange, Binding, Capabilities, Conflict, Delivery, Denial, EffectiveSelection,
    Event, Evidence, HistoryChange, HistoryPage, HistoryPreview, ModelOption, PreparedLaunch,
    Preset, PresetList, Project, ProjectId, Request, RequestKind, Retention, Selection,
    SendReceipt, Task, TaskDetail, TaskId, TaskMetrics, TaskSummary, Turn, TurnId, TurnState,
    Usage, UsageKey, WorkspaceOverview,
};
use crate::presets::{default_presets, resolve_executable, validate_trusted_preset};
use crate::sanitize::{sanitize_event, sanitize_summary};
use crate::store::{Revision, Store};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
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
    pub(crate) preset_diagnostics: Vec<String>,
    pub(crate) adapters: HashMap<String, Arc<dyn Adapter>>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) handles: Mutex<HashMap<(TaskId, TurnId), Arc<dyn AgentHandle>>>,
    pub(crate) submissions: Mutex<HashMap<Uuid, Arc<Mutex<()>>>>,
    pub(crate) subscribers: Mutex<Vec<Subscriber>>,
    pub(crate) previews: Mutex<HashMap<Uuid, HistoryPreview>>,
    pub(crate) suspend_sends: AtomicBool,
}

pub(crate) struct Subscriber {
    task: Option<TaskId>,
    sender: mpsc::SyncSender<CoreEvent>,
}

#[derive(Clone)]
pub struct Core {
    pub(crate) inner: Arc<CoreInner>,
}

impl Core {
    /// Open with the shipped presets. Adapters are registered by tickets 20–23.
    pub fn open_sync(state_dir: &Path) -> Result<Self, Error> {
        let config_path = crate::presets::default_user_preset_path();
        Self::open_sync_with_config(state_dir, config_path.as_deref())
    }

    /// Open with the built-in registries plus a trusted user preset file, if
    /// present at `config_path`. Invalid entries become diagnostics; an
    /// unreadable file fails closed with `Config`.
    pub fn open_sync_with_config(
        state_dir: &Path,
        config_path: Option<&Path>,
    ) -> Result<Self, Error> {
        let mut presets = default_presets();
        let mut diagnostics = Vec::new();
        if let Some(path) = config_path {
            let (user_presets, user_diagnostics) = crate::presets::load_presets_file(path)?;
            diagnostics.extend(user_diagnostics);
            for preset in user_presets {
                if let Some(existing) = presets.iter_mut().find(|p| p.id == preset.id) {
                    *existing = preset;
                } else {
                    presets.push(preset);
                }
            }
        }
        Self::open_with_registry_and_diagnostics(
            state_dir,
            presets,
            crate::default_adapters(),
            Arc::new(SystemClock),
            diagnostics,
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
        Self::open_with_registry_and_diagnostics(state_dir, presets, adapters, clock, Vec::new())
    }

    fn open_with_registry_and_diagnostics(
        state_dir: &Path,
        presets: Vec<Preset>,
        adapters: Vec<Arc<dyn Adapter>>,
        clock: Arc<dyn Clock>,
        preset_diagnostics: Vec<String>,
    ) -> Result<Self, Error> {
        let mut store = Store::open_private_at(state_dir)?;
        prune_store(&mut store, clock.now_ms())?;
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
                preset_diagnostics,
                adapters: adapter_map,
                clock,
                handles: Mutex::new(HashMap::new()),
                submissions: Mutex::new(HashMap::new()),
                subscribers: Mutex::new(Vec::new()),
                previews: Mutex::new(HashMap::new()),
                suspend_sends: AtomicBool::new(false),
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
        let mut diagnostics = self.inner.preset_diagnostics.clone();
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
        let resolved_executable = resolve_executable(&preset.executable, &dir)?;
        let adapter = self.adapter(preset.adapter.as_str())?;
        let capabilities = adapter.probe(&preset, &dir, None)?;
        let effective = effective_selection(&capabilities, selection)?;
        let (conflicts, existing_task) = store
            .read(|conn| {
                Ok((
                    conflicts_for_dir(conn, &dir, None)?,
                    existing_task(conn, project_id, preset_id.as_str(), &dir)?,
                ))
            })?
            .0;
        Ok(PreparedLaunch {
            target_project: project_id,
            dir,
            preset: preset.id,
            transport: preset.transport,
            resolved_executable,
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
        validate_trusted_preset(&preset)?;
        let resolved_executable = resolve_executable(&preset.executable, &dir)?;
        if binding.args != preset.args
            || (binding.executable != preset.executable
                && binding.executable != resolved_executable)
        {
            return Err(Error::ResumeUnavailable(
                "the launch configuration no longer matches the recorded binding".into(),
            ));
        }
        if !resolved_executable.is_absolute() {
            return Err(Error::ResumeUnavailable(
                "the executable could not be resolved to an absolute path".into(),
            ));
        }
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
            resolved_executable,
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

    pub fn receipt_sync(&self, submission: Uuid) -> Result<SendReceipt, Error> {
        let store = self.lock_store()?;
        store.read(|conn| {
            let row: Option<(i64, i64, String, String)> = conn
                .query_row(
                    "SELECT t.task_id, t.id, t.delivery, k.dir FROM turns t JOIN tasks k ON k.id = t.task_id WHERE t.submission = ?1",
                    params![submission.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()
                .map_err(project_error)?;
            let Some((task_raw, turn_raw, delivery, dir)) = row else { return Err(Error::Missing) };
            let task_id = TaskId::new(task_raw).map_err(|_| Error::Store("invalid task id".into()))?;
            let turn_id = TurnId::new(turn_raw).map_err(|_| Error::Store("invalid turn id".into()))?;
            let delivery = Delivery::parse(&delivery).map_err(|_| Error::Store("invalid delivery state".into()))?;
            let conflicts = conflicts_for_dir(conn, Path::new(&dir), Some(task_id))?;
            Ok(SendReceipt { submission, task_id, turn_id, delivery, conflicts })
        }).map(|(receipt, _)| receipt)
    }

    pub fn send_sync(
        &self,
        submission: Uuid,
        target: Target,
        selection: Selection,
        prompt: String,
    ) -> Result<SendReceipt, Error> {
        if prompt.trim().is_empty() {
            return Err(Error::Invalid("Enter a message to send.".into()));
        }
        if self.inner.suspend_sends.load(Ordering::SeqCst) {
            return Err(Error::Store(
                "local history could not be saved after a send; restart Ponya before sending again"
                    .into(),
            ));
        }
        let submission_lock = {
            let mut locks = self
                .inner
                .submissions
                .lock()
                .map_err(|_| Error::Store("submission lock poisoned".into()))?;
            locks
                .entry(submission)
                .or_insert_with(|| Arc::new(Mutex::new(())))
                .clone()
        };
        let _submission_guard = submission_lock
            .lock()
            .map_err(|_| Error::Store("submission lock poisoned".into()))?;
        match self.receipt_sync(submission) {
            Ok(receipt) => return Ok(receipt),
            Err(Error::Missing) => {}
            Err(error) => return Err(error),
        }
        let now = self.now_ms();
        let sanitized_prompt = sanitize_event(&prompt);
        if sanitized_prompt.text.trim().is_empty() {
            return Err(Error::Invalid("Enter a message to send.".into()));
        }
        enum Kind {
            New {
                project: ProjectId,
                title: Option<String>,
            },
            Resume {
                task: TaskId,
                binding: Binding,
            },
        }
        let (kind, prepared) = match target {
            Target::New {
                project,
                preset,
                dir,
                title,
            } => {
                let prepared = self.prepare_sync(
                    Target::New {
                        project,
                        preset,
                        dir,
                        title: None,
                    },
                    selection.clone(),
                )?;
                (Kind::New { project, title }, prepared)
            }
            Target::Resume { task, previous } => {
                let prepared =
                    self.prepare_sync(Target::Resume { task, previous }, selection.clone())?;
                let binding = {
                    let store = self.lock_store()?;
                    store
                        .read(|conn| fetch_binding(conn, task))?
                        .0
                        .ok_or_else(|| {
                            Error::ResumeUnavailable("no session binding exists".into())
                        })?
                };
                (Kind::Resume { task, binding }, prepared)
            }
        };
        let preset = self.preset(prepared.preset.as_str())?;
        let adapter = self.adapter(preset.adapter.as_str())?;
        let mut spawn_preset = preset.clone();
        spawn_preset.executable = prepared.resolved_executable.clone();
        let connect_target = match &kind {
            Kind::New { .. } => ConnectTarget::New {
                preset: spawn_preset.clone(),
                dir: prepared.dir.clone(),
            },
            Kind::Resume { binding, .. } => ConnectTarget::Resume {
                preset: spawn_preset.clone(),
                dir: prepared.dir.clone(),
                binding: binding.clone(),
            },
        };
        let connected = adapter.connect(connect_target, &selection, &prepared.capabilities)?;
        let mut prepared = prepared;
        if let Some(model) = &connected.selected_model {
            prepared.selection.model = Some(model.clone());
            prepared.selection.model_is_default = false;
        }
        if let Some(effort) = &connected.selected_effort {
            prepared.selection.effort = Some(effort.clone());
            prepared.selection.effort_is_default = false;
        }
        if let Kind::Resume { binding, .. } = &kind {
            if connected.binding.session_id != binding.session_id
                || connected.binding.session_key != binding.session_key
                || connected.binding.adapter != binding.adapter
                || connected.binding.transport != binding.transport
            {
                connected.handle.close();
                return Err(Error::ResumeUnavailable(
                    "the connected session did not match the recorded binding".into(),
                ));
            }
        }
        if connected.binding.session_id.is_some() != connected.binding.session_key.is_some() {
            connected.handle.close();
            return Err(Error::SetupFailed(
                "the adapter returned an incomplete session identity".into(),
            ));
        }
        let explicit_title = match &kind {
            Kind::New { title, .. } => title.as_deref(),
            _ => None,
        };
        let title_from_prompt = explicit_title
            .map(|value| sanitize_summary(value).text.trim().is_empty())
            .unwrap_or(true);
        let title = derive_title(explicit_title, &sanitized_prompt.text);
        let policy = policy_label(&prepared.capabilities);
        let commit_result = (|| -> Result<(TaskId, TurnId, Turn, Vec<Conflict>), Error> {
            let mut store = self.lock_store()?;
            let (_, revision) = store.read(|_| Ok(()))?;
            store.commit(revision, |tx| {
                let (task_id, existing_binding) = match &kind {
                    Kind::New { project, .. } => {
                        let unknown = conflicts_for_dir(tx, &prepared.dir, None)?;
                        if !unknown.is_empty() { /* warnings never block dispatch */ }
                        tx.execute(
                            "INSERT INTO tasks (project_id, title, dir, preset_id, next_seq, omitted_through, created_at) VALUES (?1, ?2, ?3, ?4, 1, 0, ?5)",
                            params![project.get(), title, prepared.dir.to_string_lossy(), prepared.preset.as_str(), now],
                        ).map_err(project_error)?;
                        let task_id = TaskId::new(tx.last_insert_rowid()).map_err(|_| Error::Store("invalid task id".into()))?;
                        insert_binding(tx, task_id, &connected.binding)?;
                        (task_id, None)
                    }
                    Kind::Resume { task, binding } => {
                        let existing = fetch_binding(tx, *task)?;
                        if existing.is_none() { return Err(Error::ResumeUnavailable("no session binding exists".into())); }
                        if existing.as_ref() != Some(binding) {
                            return Err(Error::ResumeUnavailable("the recorded session binding changed before dispatch".into()));
                        }
                        (*task, Some(binding.clone()))
                    }
                };
                let _ = existing_binding;
                let turn_id = insert_turn_and_prompt(
                    tx, task_id, submission, &prepared, &policy, &sanitized_prompt, &prompt, now,
                    title_from_prompt || matches!(kind, Kind::Resume { .. }),
                )?;
                let conflicts = conflicts_for_dir(tx, &prepared.dir, Some(task_id))?;
                let turn = fetch_turn(tx, turn_id)?;
                Ok((task_id, turn_id, turn, conflicts))
            }).map(|(value, _)| value)
        })();
        let (task_id, turn_id, turn, conflicts) = match commit_result {
            Ok(value) => value,
            Err(error) => {
                connected.handle.close();
                return Err(error);
            }
        };
        // The single delivery permission is consumed here, after durable commit.
        let delivery_result = adapter.deliver(&connected.handle, &turn, &prompt);
        let delivery = match delivery_result {
            Ok(value) => value,
            // An adapter error after the durable commit cannot prove the
            // provider did not receive any part of the instruction.
            Err(_) => Delivery::Uncertain,
        };
        match delivery {
            Delivery::Sent => {
                // Start monitoring before updating the delivery receipt: a
                // persistence failure afterwards must not leave the live
                // provider handle unobserved or allow a duplicate resend.
                let registered = (|| -> Result<(), Error> {
                    self.inner
                        .handles
                        .lock()
                        .map_err(|_| Error::Store("handle map poisoned".into()))?
                        .insert((task_id, turn_id), connected.handle.clone());
                    self.spawn_worker(task_id, turn_id, adapter.clone(), connected.handle.clone());
                    Ok(())
                })();
                if let Err(error) = registered {
                    self.inner.suspend_sends.store(true, Ordering::SeqCst);
                    connected.handle.close();
                    return Err(error);
                }
                let record = (|| -> Result<(), Error> {
                    let mut store = self.lock_store()?;
                    let (_, revision) = store.read(|_| Ok(()))?;
                    store.commit(revision, |tx| {
                        tx.execute(
                            "UPDATE turns SET delivery = 'sent' WHERE id = ?1",
                            params![turn_id.get()],
                        )
                        .map_err(project_error)?;
                        Ok(())
                    })?;
                    Ok(())
                })();
                if let Err(error) = record {
                    self.inner.suspend_sends.store(true, Ordering::SeqCst);
                    return Err(error);
                }
                self.publish(CoreEvent::TaskChanged(task_id));
            }
            Delivery::DefinitelyFailed | Delivery::Uncertain => {
                connected.handle.close();
                if let Err(error) = self.record_dispatch_failure(task_id, turn_id, delivery, now) {
                    self.inner.suspend_sends.store(true, Ordering::SeqCst);
                    return Err(error);
                }
            }
        }
        let _ = self.prune_now_sync();
        Ok(SendReceipt {
            submission,
            task_id,
            turn_id,
            delivery,
            conflicts,
        })
    }

    pub(crate) fn publish(&self, event: CoreEvent) {
        let Ok(mut subscribers) = self.inner.subscribers.lock() else {
            return;
        };
        subscribers.retain(|subscriber| subscriber.sender.try_send(event.clone()).is_ok());
    }

    pub(crate) fn publish_event(&self, task_id: TaskId, event: &Event) {
        let Ok(subscribers) = self.inner.subscribers.lock() else {
            return;
        };
        for subscriber in subscribers.iter() {
            if subscriber.task.is_some_and(|task| task != task_id) {
                continue;
            }
            if let Err(mpsc::TrySendError::Full(_)) =
                subscriber.sender.try_send(CoreEvent::Event(event.clone()))
            {
                let _ = subscriber.sender.try_send(CoreEvent::Resync);
            }
        }
    }

    fn spawn_worker(
        &self,
        task_id: TaskId,
        turn_id: TurnId,
        adapter: Arc<dyn Adapter>,
        handle: Arc<dyn AgentHandle>,
    ) {
        let core = self.clone();
        std::thread::spawn(move || {
            let mut live = false;
            for observation in adapter.observe(handle.clone()) {
                match observation {
                    Observation::ReplayBoundary => {
                        live = true;
                        continue;
                    }
                    _ if !live => continue,
                    other => {
                        let stop = matches!(other, Observation::Terminal { .. });
                        let _ = core.apply_observation(task_id, turn_id, other);
                        if stop {
                            break;
                        }
                    }
                }
            }
            if let Ok(mut handles) = core.inner.handles.lock() {
                handles.remove(&(task_id, turn_id));
            }
            handle.close();
        });
    }

    pub(crate) fn apply_observation(
        &self,
        task_id: TaskId,
        turn_id: TurnId,
        observation: Observation,
    ) -> Result<(), Error> {
        let now = self.now_ms();
        let mut store = self.lock_store()?;
        let (_, revision) = store.read(|_| Ok(()))?;
        let mut changed_event: Option<Event> = None;
        store.commit(revision, |tx| {
            let turn = fetch_turn(tx, turn_id)?;
            if turn.task_id != task_id { return Err(Error::Missing); }
            if turn.state.is_terminal() { return Ok(()); }
            match observation {
                Observation::Output { source, text } => {
                    let clean = sanitize_event(&text);
                    let source_name = match source { crate::model::Source::Stdout => "stdout", crate::model::Source::Stderr => "stderr", crate::model::Source::Acp => "acp", crate::model::Source::Core => "core", crate::model::Source::User => "user" };
                    let seq = append_event_tx(tx, task_id, turn_id, now, source_name, "output", &clean.text, clean.truncated)?;
                    let summary = sanitize_summary(&clean.text).text;
                    tx.execute("UPDATE turns SET current = ?1, current_origin_seq = ?2, current_origin_at = ?3, last_live_at = ?4, elapsed_ms = CASE WHEN ?4 > started_at THEN ?4 - started_at ELSE 0 END WHERE id = ?5", params![summary, seq, now, now, turn_id.get()]).map_err(project_error)?;
                    changed_event = fetch_event(tx, task_id, seq).ok();
                }
                Observation::Tool { name, text } => {
                    let name = crate::sanitize::sanitize_tool_name(&name);
                    let clean = sanitize_event(&format!("{} {}", name.text, text));
                    let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "tool", &clean.text, clean.truncated)?;
                    let summary = sanitize_summary(&clean.text).text;
                    tx.execute("UPDATE turns SET current = ?1, current_origin_seq = ?2, current_origin_at = ?3, last_live_at = ?4, elapsed_ms = CASE WHEN ?4 > started_at THEN ?4 - started_at ELSE 0 END WHERE id = ?5", params![summary, seq, now, now, turn_id.get()]).map_err(project_error)?;
                    changed_event = fetch_event(tx, task_id, seq).ok();
                }
                Observation::Activity { text } => {
                    let clean = sanitize_summary(&text);
                    let seq = append_event_tx(tx, task_id, turn_id, now, "core", "state", &clean.text, clean.truncated)?;
                    tx.execute("UPDATE turns SET current = ?1, current_origin_seq = ?2, current_origin_at = ?3, last_live_at = ?4, elapsed_ms = CASE WHEN ?4 > started_at THEN ?4 - started_at ELSE 0 END WHERE id = ?5", params![clean.text, seq, now, now, turn_id.get()]).map_err(project_error)?;
                    changed_event = fetch_event(tx, task_id, seq).ok();
                }
                Observation::Diagnostic { text, truncated } => {
                    let clean = sanitize_event(&text);
                    let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "diagnostic", &clean.text, truncated || clean.truncated)?;
                    changed_event = fetch_event(tx, task_id, seq).ok();
                }
                Observation::Malformed { text } => {
                    let clean = sanitize_event(&format!("[unparsed output] {text}"));
                    let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "diagnostic", &clean.text, true)?;
                    changed_event = fetch_event(tx, task_id, seq).ok();
                }
                Observation::ContactLost { reason } => {
                    let clean = sanitize_summary(&reason);
                    let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "diagnostic", &clean.text, clean.truncated)?;
                    tx.execute("UPDATE turns SET state = 'unknown', partial = 1, elapsed_ms = CASE WHEN last_live_at > started_at THEN last_live_at - started_at ELSE 0 END WHERE id = ?1", params![turn_id.get()]).map_err(project_error)?;
                    changed_event = fetch_event(tx, task_id, seq).ok();
                }
                Observation::Denial { tool, reason } => {
                    let tool_clean = tool.as_deref().map(crate::sanitize::sanitize_tool_name).map(|s| s.text);
                    let reason_clean = sanitize_summary(&reason).text;
                    let mut outcome = turn.outcome.clone();
                    outcome.insert(Evidence::Denial { tool: tool_clean.clone(), reason: reason_clean.clone() });
                    let text = format!("Denied {}: {}", tool_clean.as_deref().unwrap_or("tool"), reason_clean);
                    let clean = sanitize_event(&text);
                    let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "tool", &clean.text, clean.truncated)?;
                    let evidence_json = serde_json::to_string(&outcome).unwrap_or_else(|_| "[]".into());
                    tx.execute("UPDATE turns SET evidence_json = ?1, evidence_origin_seq = ?2, evidence_origin_at = ?3, last_live_at = ?4, elapsed_ms = CASE WHEN ?4 > started_at THEN ?4 - started_at ELSE 0 END WHERE id = ?5", params![evidence_json, seq, now, now, turn_id.get()]).map_err(project_error)?;
                    changed_event = fetch_event(tx, task_id, seq).ok();
                }
                Observation::Terminal { state, text, reason } => {
                    if !matches!(state, TurnState::Completed | TurnState::Failed | TurnState::Killed | TurnState::Interrupted) {
                        return Ok(());
                    }
                    let mut outcome = turn.outcome.clone();
                    let had_requests = !turn.requests.is_empty();
                    if had_requests { outcome.insert(Evidence::UnresolvedInput); }
                    let mut final_text = None;
                    let mut final_seq = None;
                    let mut failure = None;
                    let mut failure_seq = None;
                    let mut elapsed = if state == TurnState::Interrupted {
                        if turn.last_live_at > turn.started_at { turn.last_live_at - turn.started_at } else { 0 }
                    } else if now > turn.started_at { now - turn.started_at } else { 0 };
                    let mut partial = state == TurnState::Interrupted;
                    let detail = reason.or(text.clone()).unwrap_or_default();
                    if state == TurnState::Completed {
                        if let Some(text) = text {
                            let clean = sanitize_event(&text);
                            if !clean.text.trim().is_empty() {
                                let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "output", &clean.text, clean.truncated)?;
                                outcome.insert(Evidence::AgentClaim { text: sanitize_summary(&clean.text).text });
                                final_text = Some(clean.text);
                                final_seq = Some(seq);
                            }
                        } else if let Ok(rows) = tx
                            .prepare("SELECT seq, text FROM events WHERE task_id = ?1 AND turn_id = ?2 AND kind = 'output' ORDER BY seq")
                            .and_then(|mut statement| {
                                let mapped = statement.query_map(params![task_id.get(), turn_id.get()], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
                                mapped.collect::<Result<Vec<_>, _>>()
                            })
                        {
                            let output = rows.iter().map(|(_, text)| text.as_str()).collect::<String>();
                            if !output.trim().is_empty() {
                                outcome.insert(Evidence::AgentClaim { text: sanitize_summary(&output).text });
                                final_text = Some(output);
                                final_seq = rows.last().map(|(seq, _)| *seq);
                            }
                        }
                        outcome.insert(Evidence::Unverified);
                    } else if state == TurnState::Failed {
                        let clean = sanitize_summary(if detail.trim().is_empty() { "The agent reported a terminal failure." } else { &detail });
                        let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "diagnostic", &clean.text, clean.truncated)?;
                        failure = Some(clean.text.clone());
                        failure_seq = Some(seq);
                        outcome.insert(Evidence::Limitation { text: clean.text });
                    } else if state == TurnState::Killed {
                        let clean = sanitize_summary(if detail.trim().is_empty() { "Cancellation confirmed." } else { &detail });
                        let seq = append_event_tx(tx, task_id, turn_id, now, "core", "state", &clean.text, clean.truncated)?;
                        failure_seq = Some(seq);
                    } else if state == TurnState::Interrupted {
                        let clean = sanitize_summary(if detail.trim().is_empty() { "The turn ended without a final result." } else { &detail });
                        let seq = append_event_tx(tx, task_id, turn_id, now, "core", "diagnostic", &clean.text, clean.truncated)?;
                        failure_seq = Some(seq);
                        outcome.insert(Evidence::Unverified);
                    }
                    let state_seq = append_event_tx(tx, task_id, turn_id, now, "core", "state", state.label(), false)?;
                    let evidence_json = serde_json::to_string(&outcome).unwrap_or_else(|_| "[]".into());
                    tx.execute(
                        "UPDATE turns SET state = ?1, ended_at = ?2, elapsed_ms = ?3, partial = ?4, current = ?5, final_text = ?6, final_origin_seq = ?7, final_origin_at = ?8, failure = ?9, failure_origin_seq = ?10, failure_origin_at = ?11, evidence_json = ?12, evidence_origin_seq = ?13, evidence_origin_at = ?14 WHERE id = ?15",
                        params![state.as_str(), now, elapsed, if partial { 1 } else { 0 }, state.label(), final_text, final_seq, final_seq.map(|_| now), failure, failure_seq, failure_seq.map(|_| now), evidence_json, state_seq, now, turn_id.get()],
                    ).map_err(project_error)?;
                    tx.execute("DELETE FROM requests WHERE turn_id = ?1", params![turn_id.get()]).map_err(project_error)?;
                    let _ = &mut elapsed;
                    let _ = &mut partial;
                    changed_event = fetch_event(tx, task_id, state_seq).ok();
                }
                Observation::PermissionRequest { key, kind, reason } => {
                    if matches!(turn.state, TurnState::Stopping | TurnState::Unknown) { return Ok(()); }
                    let reason = sanitize_summary(&reason).text;
                    let event_text = sanitize_summary(&format!("Waiting for you: {reason}"));
                    let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "request", &event_text.text, event_text.truncated)?;
                    tx.execute(
                        "INSERT INTO requests (turn_id, key, kind, reason, origin_seq, origin_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)                          ON CONFLICT(turn_id, key) DO UPDATE SET kind = excluded.kind, reason = excluded.reason, origin_seq = excluded.origin_seq, origin_at = excluded.origin_at",
                        params![turn_id.get(), key.as_str(), kind.as_str(), reason, seq, now],
                    ).map_err(project_error)?;
                    tx.execute("UPDATE turns SET state = 'waiting-on-you', current = ?1, current_origin_seq = ?2, current_origin_at = ?3, last_live_at = ?4, elapsed_ms = CASE WHEN ?4 > started_at THEN ?4 - started_at ELSE 0 END WHERE id = ?5", params![reason, seq, now, now, turn_id.get()]).map_err(project_error)?;
                    changed_event = fetch_event(tx, task_id, seq).ok();
                }
                Observation::RequestResolved { key, resolution } => {
                    let had: Option<String> = tx.query_row("SELECT kind FROM requests WHERE turn_id = ?1 AND key = ?2", params![turn_id.get(), key.as_str()], |r| r.get(0)).optional().map_err(project_error)?;
                    if had.is_none() { return Ok(()); }
                    tx.execute("DELETE FROM requests WHERE turn_id = ?1 AND key = ?2", params![turn_id.get(), key.as_str()]).map_err(project_error)?;
                    let remaining: i64 = tx.query_row("SELECT count(*) FROM requests WHERE turn_id = ?1", params![turn_id.get()], |r| r.get(0)).map_err(project_error)?;
                    let mut outcome = turn.outcome.clone();
                    let label = match resolution {
                        RequestResolution::Continued => "continued",
                        RequestResolution::Cancelled => "cancelled",
                        RequestResolution::Denied => { outcome.insert(Evidence::Denial { tool: Some(key.as_str().to_owned()), reason: "request denied".into() }); "denied" }
                        RequestResolution::Expired => { let prior = outcome.iter().filter_map(|e| if let Evidence::ExpiredRequest { count } = e { Some(*count) } else { None }).sum::<u32>(); outcome.retain(|e| !matches!(e, Evidence::ExpiredRequest { .. })); outcome.insert(Evidence::ExpiredRequest { count: prior + 1 }); "expired" }
                    };
                    let clean = sanitize_summary(&format!("Request {key} {label}"));
                    let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "request", &clean.text, clean.truncated)?;
                    let next_state = if remaining == 0 && turn.state == TurnState::WaitingOnYou && resolution != RequestResolution::Cancelled { Some("running") } else { None };
                    if let Some(next) = next_state {
                        tx.execute("UPDATE turns SET state = ?1, last_live_at = ?2, elapsed_ms = CASE WHEN ?2 > started_at THEN ?2 - started_at ELSE 0 END WHERE id = ?3", params![next, now, turn_id.get()]).map_err(project_error)?;
                    } else {
                        tx.execute("UPDATE turns SET last_live_at = ?1, elapsed_ms = CASE WHEN ?1 > started_at THEN ?1 - started_at ELSE 0 END WHERE id = ?2", params![now, turn_id.get()]).map_err(project_error)?;
                    }
                    if matches!(resolution, RequestResolution::Denied | RequestResolution::Expired) {
                        tx.execute("UPDATE turns SET evidence_json = ?1, evidence_origin_seq = ?2, evidence_origin_at = ?3 WHERE id = ?4", params![serde_json::to_string(&outcome).unwrap_or_else(|_| "[]".into()), seq, now, turn_id.get()]).map_err(project_error)?;
                    }
                    changed_event = fetch_event(tx, task_id, seq).ok();
                }
                Observation::Usage(sample) => {
                    if sample.observed_seq < 1 { return Ok(()); }
                    let binding = fetch_binding(tx, task_id)?;
                    let valid_scope = match sample.scope {
                        crate::model::UsageScope::Turn => sample.scope_id.as_str() == turn_id.get().to_string(),
                        crate::model::UsageScope::Session | crate::model::UsageScope::SessionWithChildren => binding.as_ref().is_some_and(|b| b.session_key.as_ref().is_some_and(|k| k == &sample.scope_id) || b.session_id.as_ref().is_some_and(|k| k == &sample.scope_id)),
                        crate::model::UsageScope::Context | crate::model::UsageScope::Quota => true,
                    };
                    if !valid_scope { return Ok(()); }
                    let changed = tx.execute(
                        "INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
                         ON CONFLICT(task_id, scope, scope_id, metric, unit, basis, source) DO UPDATE SET amount = excluded.amount, observed_seq = excluded.observed_seq, partial = excluded.partial WHERE excluded.observed_seq >= usage.observed_seq",
                        params![task_id.get(), sample.scope.as_str(), sample.scope_id.as_str(), sample.metric.as_str(), sample.unit.as_str(), sample.basis.as_str(), sample.source.as_str(), sample.amount.as_str(), sample.observed_seq, if sample.partial { 1 } else { 0 }],
                    ).map_err(project_error)?;
                    if changed > 0 {
                        let text = format!("Usage {} {} · {} · {}", sample.amount, sample.unit, sample.basis.as_str(), sample.scope.as_str());
                        let clean = sanitize_summary(&text);
                        let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "usage", &clean.text, clean.truncated)?;
                        tx.execute("UPDATE turns SET last_live_at = ?1, elapsed_ms = CASE WHEN ?1 > started_at THEN ?1 - started_at ELSE 0 END WHERE id = ?2", params![now, turn_id.get()]).map_err(project_error)?;
                        changed_event = fetch_event(tx, task_id, seq).ok();
                    }
                }
                Observation::Limitation { text } => {
                    let clean = sanitize_summary(&text);
                    let mut outcome = turn.outcome.clone();
                    outcome.insert(Evidence::Limitation { text: clean.text.clone() });
                    let seq = append_event_tx(tx, task_id, turn_id, now, "acp", "diagnostic", &clean.text, clean.truncated)?;
                    tx.execute("UPDATE turns SET evidence_json = ?1, evidence_origin_seq = ?2, evidence_origin_at = ?3, last_live_at = ?4 WHERE id = ?5", params![serde_json::to_string(&outcome).unwrap_or_else(|_| "[]".into()), seq, now, now, turn_id.get()]).map_err(project_error)?;
                    changed_event = fetch_event(tx, task_id, seq).ok();
                }
                Observation::ReplayBoundary => {}
            }
            Ok(())
        })?;
        drop(store);
        if let Some(event) = changed_event {
            self.publish_event(task_id, &event);
            self.publish(CoreEvent::TaskChanged(task_id));
        }
        let _ = self.prune_now_sync();
        Ok(())
    }

    pub fn overview_sync(&self, project: Option<ProjectId>) -> Result<WorkspaceOverview, Error> {
        let store = self.lock_store()?;
        store.read(|conn| {
            let retention = retention_from(conn)?;
            let mut statement = conn.prepare("SELECT id FROM tasks WHERE (?1 IS NULL OR project_id = ?1) ORDER BY id").map_err(project_error)?;
            let rows = statement.query_map(params![project.map(ProjectId::get)], |row| row.get::<_, i64>(0)).map_err(project_error)?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(TaskId::new(row.map_err(project_error)?).map_err(|_| Error::Store("invalid task id".into()))?);
            }
            let mut tasks = Vec::new();
            for id in ids {
                let task = fetch_task(conn, id)?;
                let project = fetch_project(conn, task.project)?;
                let binding = fetch_binding(conn, id)?;
                let turns = fetch_turns(conn, id)?;
                let usage = fetch_usage(conn, id)?;
                let metrics = compute_metrics(&turns, &usage);
                let latest = turns.last();
                let latest_output: Option<String> = conn.query_row("SELECT text FROM events WHERE task_id = ?1 AND kind IN ('output','tool') ORDER BY seq DESC LIMIT 1", params![id.get()], |r| r.get(0)).optional().map_err(project_error)?;
                let elapsed_ms = turns.iter().fold(0i64, |total, turn| total.saturating_add(turn.elapsed_ms));
                let timestamp_partial = turns.iter().any(|turn| turn.partial);
                let outcome = latest.map(|turn| &turn.outcome);
                let denials: Vec<Denial> = outcome.map(|set| set.iter().filter_map(|item| match item {
                    Evidence::Denial { tool, reason } => Some(Denial { tool: tool.clone(), reason: reason.clone() }),
                    _ => None,
                }).collect()).unwrap_or_default();
                let unverified = outcome.is_some_and(|set| set.contains(&Evidence::Unverified));
                let attention_reason = match latest {
                    Some(turn) if turn.state == TurnState::WaitingOnYou => turn.current.clone().or_else(|| turn.requests.first().map(|r| r.reason.clone())).or_else(|| Some("Waiting for your permission or answer".into())),
                    Some(turn) if turn.state == TurnState::Unknown => Some("Stop unconfirmed; the agent may still be working".into()),
                    Some(turn) if turn.state == TurnState::Failed => Some(turn.failure.clone().unwrap_or_else(|| "Turn failed".into())),
                    Some(turn) if turn.state == TurnState::Interrupted => Some("Turn ended without a final result".into()),
                    Some(turn) if turn.state == TurnState::Completed && !denials.is_empty() => Some("Permission denied; see outcome evidence".into()),
                    _ => None,
                };
                tasks.push(TaskSummary {
                    id, project_id: project.id, project_name: project.name, title: task.title, dir: task.dir,
                    preset_id: task.preset, adapter: binding.as_ref().map(|b| b.adapter.clone()),
                    transport: binding.as_ref().map(|b| b.transport),
                    model: latest.and_then(|turn| turn.model.clone()),
                    effort: latest.and_then(|turn| turn.effort.clone()),
                    state: latest.map(|turn| turn.state),
                    attention_reason, current_activity: latest.and_then(|turn| turn.current.clone()),
                    latest_output: latest_output.or_else(|| latest.and_then(|turn| turn.final_text.clone())),
                    last_live_at: latest.map(|turn| turn.last_live_at), elapsed_ms, timestamp_partial, metrics,
                    turn_count: turns.len() as i64, unverified, denials,
                });
            }
            Ok(WorkspaceOverview { tasks, retention })
        }).map(|(overview, _)| overview)
    }

    pub fn inspect_sync(&self, task: TaskId) -> Result<TaskDetail, Error> {
        let store = self.lock_store()?;
        store
            .read(|conn| {
                let task = fetch_task(conn, task)?;
                let binding = fetch_binding(conn, task.id)?;
                let turns = fetch_turns(conn, task.id)?;
                let usage = fetch_usage(conn, task.id)?;
                let metrics = compute_metrics(&turns, &usage);
                let history_omitted = task.omitted_through > 0;
                Ok(TaskDetail {
                    task,
                    binding,
                    turns,
                    usage,
                    metrics,
                    history_omitted,
                })
            })
            .map(|(detail, _)| detail)
    }

    pub fn stop_sync(&self, task_id: TaskId, turn_id: TurnId) -> Result<Turn, Error> {
        let now = self.now_ms();
        let (_task, turn, handle, adapter) = {
            let mut store = self.lock_store()?;
            let (task, turn, handle, preset_id) = store
                .read(|conn| {
                    let task = fetch_task(conn, task_id)?;
                    let turn = fetch_turn(conn, turn_id)?;
                    if turn.task_id != task_id {
                        return Err(Error::Missing);
                    }
                    let handle = self.inner_handle(task_id, turn_id)?;
                    let preset_id = task.preset.clone();
                    Ok((task, turn, handle, preset_id))
                })?
                .0;
            if turn.state.is_terminal() {
                return Err(Error::Inactive);
            }
            if turn.state == TurnState::Stopping {
                return Err(Error::Stopping);
            }
            if turn.state == TurnState::Unknown {
                return Err(Error::OwnershipUnknown);
            }
            if !matches!(turn.state, TurnState::Running | TurnState::WaitingOnYou) {
                return Err(Error::Inactive);
            }
            let handle = handle.ok_or(Error::OwnershipUnknown)?;
            let preset = self.preset(preset_id.as_str())?;
            let adapter = self.adapter(preset.adapter.as_str())?;
            let (_, revision) = store.read(|_| Ok(()))?;
            store.commit(revision, |tx| {
                let changed = tx.execute(
                    "UPDATE turns SET state = 'stopping', stop_requested_at = ?1, last_live_at = ?1, elapsed_ms = CASE WHEN ?1 > started_at THEN ?1 - started_at ELSE 0 END WHERE id = ?2 AND state IN ('running','waiting-on-you')",
                    params![now, turn_id.get()],
                ).map_err(project_error)?;
                if changed == 0 {
                    return Err(Error::StaleTurn);
                }
                append_event_tx(tx, task_id, turn_id, now, "core", "state", "Stop requested", false)?;
                Ok(())
            })?;
            (task, turn, handle, adapter)
        };
        let result = adapter.cancel(&handle, &turn);
        let mut store = self.lock_store()?;
        match result {
            ControlResult::Requested => {
                let stopping = store.read(|conn| fetch_turn(conn, turn_id))?.0;
                drop(store);
                self.publish(CoreEvent::TaskChanged(task_id));
                let weak = Arc::downgrade(&self.inner);
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(10_000));
                    if let Some(inner) = weak.upgrade() {
                        let core = Core { inner };
                        let _ = core.tick_deadlines_sync();
                    }
                });
                Ok(stopping)
            }
            ControlResult::OwnershipUnknown | ControlResult::ContactLost => {
                let (_, revision) = store.read(|_| Ok(()))?;
                store.commit(revision, |tx| {
                    let seq = append_event_tx(tx, task_id, turn_id, now, "core", "diagnostic", "Stop could not be confirmed; the agent may still be working.", true)?;
                    tx.execute("UPDATE turns SET state = 'unknown', partial = 1, elapsed_ms = CASE WHEN last_live_at > started_at THEN last_live_at - started_at ELSE 0 END WHERE id = ?1", params![turn_id.get()]).map_err(project_error)?;
                    let _ = seq;
                    Ok(())
                })?;
                let unknown = store.read(|conn| fetch_turn(conn, turn_id))?.0;
                drop(store);
                self.publish(CoreEvent::TaskChanged(task_id));
                Ok(unknown)
            }
        }
    }

    pub fn tick_deadlines_sync(&self) -> Result<usize, Error> {
        let now = self.now_ms();
        let mut store = self.lock_store()?;
        let expired: Vec<(TaskId, TurnId)> = store.read(|conn| {
            let mut stmt = conn.prepare("SELECT task_id, id FROM turns WHERE state = 'stopping' AND stop_requested_at IS NOT NULL AND stop_requested_at + 10000 <= ?1").map_err(project_error)?;
            let rows = stmt.query_map(params![now], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))).map_err(project_error)?;
            let mut out = Vec::new();
            for row in rows {
                let (task, turn) = row.map_err(project_error)?;
                out.push((TaskId::new(task).map_err(|_| Error::Store("invalid task id".into()))?, TurnId::new(turn).map_err(|_| Error::Store("invalid turn id".into()))?));
            }
            Ok(out)
        })?.0;
        let mut count = 0;
        for (task_id, turn_id) in expired {
            let (_, revision) = store.read(|_| Ok(()))?;
            store.commit(revision, |tx| {
                append_event_tx(tx, task_id, turn_id, now, "core", "diagnostic", "Stop confirmation deadline passed; the agent may still be working.", true)?;
                tx.execute("UPDATE turns SET state = 'unknown', partial = 1, elapsed_ms = CASE WHEN last_live_at > started_at THEN last_live_at - started_at ELSE 0 END WHERE id = ?1 AND state = 'stopping'", params![turn_id.get()]).map_err(project_error)?;
                Ok(())
            })?;
            if let Ok(mut handles) = self.inner.handles.lock() {
                if let Some(handle) = handles.remove(&(task_id, turn_id)) {
                    handle.close();
                }
            }
            self.publish(CoreEvent::TaskChanged(task_id));
            count += 1;
        }
        Ok(count)
    }

    fn inner_handle(
        &self,
        task: TaskId,
        turn: TurnId,
    ) -> Result<Option<Arc<dyn AgentHandle>>, Error> {
        let handles = self
            .inner
            .handles
            .lock()
            .map_err(|_| Error::Store("handle map poisoned".into()))?;
        Ok(handles.get(&(task, turn)).cloned())
    }

    pub fn reconcile_sync(&self, task_id: TaskId, turn_id: TurnId) -> Result<Turn, Error> {
        let (task, binding, turn) = {
            let store = self.lock_store()?;
            store
                .read(|conn| {
                    let task = fetch_task(conn, task_id)?;
                    let turn = fetch_turn(conn, turn_id)?;
                    if turn.task_id != task_id {
                        return Err(Error::Missing);
                    }
                    let binding = fetch_binding(conn, task_id)?;
                    Ok((task, binding, turn))
                })?
                .0
        };
        if turn.state.is_terminal() {
            return Ok(turn);
        }
        if !matches!(turn.state, TurnState::Unknown | TurnState::Stopping) {
            return Err(Error::StaleTurn);
        }
        let Some(binding) = binding else {
            return Err(Error::ResumeUnavailable("no session binding exists".into()));
        };
        let preset = self.preset(task.preset.as_str()).map_err(|_| {
            Error::ResumeUnavailable("the task preset is no longer configured".into())
        })?;
        let adapter = self.adapter(preset.adapter.as_str())?;
        let now = self.now_ms();
        match adapter.check(&preset, &binding, &task.dir, &turn) {
            CheckResult::Inconclusive => Ok(turn),
            CheckResult::Terminal {
                state,
                text,
                reason,
            } => {
                self.apply_observation(
                    task_id,
                    turn_id,
                    Observation::Terminal {
                        state,
                        text,
                        reason,
                    },
                )?;
                self.read_turn(task_id, turn_id)
            }
            CheckResult::InactiveWithoutResult => {
                let mut store = self.lock_store()?;
                let (_, revision) = store.read(|_| Ok(()))?;
                let mut changed = None;
                store.commit(revision, |tx| {
                    let old = fetch_turn(tx, turn_id)?;
                    let mut outcome = old.outcome.clone();
                    outcome.insert(Evidence::Unverified);
                    let seq = append_event_tx(tx, task_id, turn_id, now, "core", "state", "Interrupted", false)?;
                    let evidence_json = serde_json::to_string(&outcome).unwrap_or_else(|_| "[]".into());
                    let elapsed = if old.last_live_at > old.started_at { old.last_live_at - old.started_at } else { 0 };
                    tx.execute(
                        "UPDATE turns SET state = 'interrupted', ended_at = ?1, elapsed_ms = ?2, partial = 1, current = 'Interrupted', evidence_json = ?3, evidence_origin_seq = ?4, evidence_origin_at = ?5 WHERE id = ?6",
                        params![now, elapsed, evidence_json, seq, now, turn_id.get()],
                    ).map_err(project_error)?;
                    tx.execute("DELETE FROM requests WHERE turn_id = ?1", params![turn_id.get()]).map_err(project_error)?;
                    changed = fetch_event(tx, task_id, seq).ok();
                    Ok(())
                })?;
                drop(store);
                if let Some(event) = changed {
                    self.publish_event(task_id, &event);
                    self.publish(CoreEvent::TaskChanged(task_id));
                }
                self.read_turn(task_id, turn_id)
            }
            CheckResult::VerifiedLive {
                waiting,
                note,
                handle,
            } => {
                let mut store = self.lock_store()?;
                let (_, revision) = store.read(|_| Ok(()))?;
                let mut changed = None;
                let mut restored_stopping = false;
                store.commit(revision, |tx| {
                    let old = fetch_turn(tx, turn_id)?;
                    restored_stopping = old.stop_requested_at.is_some();
                    let state = if old.stop_requested_at.is_some() {
                        TurnState::Stopping
                    } else if waiting {
                        TurnState::WaitingOnYou
                    } else {
                        TurnState::Running
                    };
                    let current = sanitize_summary(note.as_deref().unwrap_or(if waiting { "Waiting on you" } else { "Verified live" })).text;
                    let seq = append_event_tx(tx, task_id, turn_id, now, "core", "state", "Status verified live", false)?;
                    tx.execute(
                        "UPDATE turns SET state = ?1, current = ?2, current_origin_seq = ?3, current_origin_at = ?4, last_live_at = ?5, elapsed_ms = CASE WHEN ?5 > started_at THEN ?5 - started_at ELSE 0 END, partial = CASE WHEN ?1 = 'running' OR ?1 = 'waiting-on-you' THEN 0 ELSE partial END, ended_at = NULL WHERE id = ?6",
                        params![state.as_str(), current, seq, now, now, turn_id.get()],
                    ).map_err(project_error)?;
                    if old.stop_requested_at.is_none() || handle.is_some() {
                        tx.execute("UPDATE turns SET partial = 0 WHERE id = ?1 AND state IN ('running','waiting-on-you')", params![turn_id.get()]).map_err(project_error)?;
                    }
                    changed = fetch_event(tx, task_id, seq).ok();
                    Ok(())
                })?;
                if let Some(handle) = handle {
                    self.inner
                        .handles
                        .lock()
                        .map_err(|_| Error::Store("handle map poisoned".into()))?
                        .insert((task_id, turn_id), handle.clone());
                    self.spawn_worker(task_id, turn_id, adapter.clone(), handle);
                }
                drop(store);
                if let Some(event) = changed {
                    self.publish_event(task_id, &event);
                    self.publish(CoreEvent::TaskChanged(task_id));
                }
                if restored_stopping {
                    // A restored stopping turn still needs its confirmation
                    // deadline; never replay the cancellation on startup.
                    let weak = Arc::downgrade(&self.inner);
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(10_000));
                        if let Some(inner) = weak.upgrade() {
                            let core = Core { inner };
                            let _ = core.tick_deadlines_sync();
                        }
                    });
                }
                self.read_turn(task_id, turn_id)
            }
        }
    }

    fn read_turn(&self, task_id: TaskId, turn_id: TurnId) -> Result<Turn, Error> {
        let store = self.lock_store()?;
        store
            .read(|conn| {
                let turn = fetch_turn(conn, turn_id)?;
                if turn.task_id != task_id {
                    return Err(Error::Missing);
                }
                Ok(turn)
            })
            .map(|(turn, _)| turn)
    }

    pub fn prune_now_sync(&self) -> Result<usize, Error> {
        let mut store = self.lock_store()?;
        let removed = prune_store(&mut store, self.now_ms())?;
        drop(store);
        if removed > 0 {
            let ids = {
                let store = self.lock_store()?;
                store.read(all_task_ids)?.0
            };
            self.publish(CoreEvent::HistoryChanged { task_ids: ids });
        }
        Ok(removed)
    }

    pub fn preview_history_sync(&self, change: HistoryChange) -> Result<HistoryPreview, Error> {
        let now = self.now_ms();
        match &change {
            HistoryChange::SetRetention(retention)
                if retention.content_bytes <= 0 || retention.days <= 0 =>
            {
                return Err(Error::Invalid("retention must be positive".into()));
            }
            HistoryChange::Clear(tasks) if tasks.is_empty() => {
                return Err(Error::Invalid("select at least one task to clear".into()));
            }
            _ => {}
        }
        let store = self.lock_store()?;
        let preview = store.read(|conn| {
            let before = retention_from(conn)?;
            let (selected_tasks, excluded, event_bytes_to_remove, affected_turns) = match &change {
                HistoryChange::SetRetention(retention) => {
                    let all = all_task_ids(conn)?;
                    let cutoff = now - retention.days.saturating_mul(DAY_MS);
                    let old_bytes: i64 = conn.query_row("SELECT COALESCE(SUM(length(CAST(text AS BLOB))), 0) FROM events WHERE at < ?1", params![cutoff], |r| r.get(0)).map_err(project_error)?;
                    let total_bytes = content_bytes(conn)?;
                    let total_event_bytes: i64 = conn.query_row("SELECT COALESCE(SUM(length(CAST(text AS BLOB))), 0) FROM events", [], |r| r.get(0)).map_err(project_error)?;
                    let overflow = (total_bytes - retention.content_bytes).max(0);
                    let event_bytes = old_bytes.max(overflow).min(total_event_bytes);
                    let affected: i64 = conn.query_row("SELECT COUNT(*) FROM turns WHERE task_id IN (SELECT id FROM tasks) AND (started_at >= 0)", [], |r| r.get(0)).map_err(project_error).unwrap_or(0);
                    let affected = if event_bytes > 0 { affected as usize } else { 0 };
                    (all, Vec::new(), event_bytes, affected)
                }
                HistoryChange::Clear(tasks) => {
                    let mut selected = Vec::new();
                    let mut excluded = Vec::new();
                    let mut seen = std::collections::BTreeSet::new();
                    for task in tasks {
                        if !seen.insert(*task) { continue; }
                        fetch_task(conn, *task)?;
                        if task_has_unresolved(conn, *task)? {
                            excluded.push((*task, "active or unresolved task; reconcile before clearing".into()));
                        } else {
                            selected.push(*task);
                        }
                    }
                    let mut bytes = 0i64;
                    let mut turns = 0usize;
                    for task in &selected {
                        bytes += conn.query_row("SELECT COALESCE(SUM(length(CAST(text AS BLOB))), 0) FROM events WHERE task_id = ?1", params![task.get()], |r| r.get::<_, i64>(0)).map_err(project_error)?;
                        turns += conn.query_row("SELECT COUNT(*) FROM turns WHERE task_id = ?1", params![task.get()], |r| r.get::<_, i64>(0)).map_err(project_error)? as usize;
                    }
                    (selected, excluded, bytes, turns)
                }
            };
            Ok(HistoryPreview {
                id: Uuid::new_v4(), change: change.clone(), selected_tasks, excluded, event_bytes_to_remove,
                affected_turns, before, after: match &change { HistoryChange::SetRetention(r) => Some(r.clone()), _ => None },
                expires_at: now + 300_000,
            })
        })?.0;
        self.inner
            .previews
            .lock()
            .map_err(|_| Error::Store("preview lock poisoned".into()))?
            .insert(preview.id, preview.clone());
        Ok(preview)
    }

    pub fn confirm_history_sync(&self, preview_id: Uuid) -> Result<AppliedHistoryChange, Error> {
        let now = self.now_ms();
        let preview = {
            let mut previews = self
                .inner
                .previews
                .lock()
                .map_err(|_| Error::Store("preview lock poisoned".into()))?;
            let Some(preview) = previews.get(&preview_id).cloned() else {
                return Err(Error::StalePreview);
            };
            if now > preview.expires_at {
                previews.remove(&preview_id);
                return Err(Error::StalePreview);
            }
            preview
        };
        let mut store = self.lock_store()?;
        let (_, revision) = store.read(|_| Ok(()))?;
        let (applied, _revision) = store.commit(revision, |tx| {
            let current = retention_from(tx)?;
            match &preview.change {
                HistoryChange::SetRetention(retention) => {
                    if retention.content_bytes <= 0 || retention.days <= 0 {
                        return Err(Error::Invalid("retention must be positive".into()));
                    }
                    tx.execute(
                        "UPDATE retention SET content_bytes = ?1, days = ?2 WHERE id = 1",
                        params![retention.content_bytes, retention.days],
                    )
                    .map_err(project_error)?;
                    let removed_events = prune_tx(tx, now, retention)?;
                    let retained_tasks = all_task_ids(tx)?;
                    Ok(AppliedHistoryChange {
                        retained_tasks,
                        cleared_tasks: Vec::new(),
                        excluded: Vec::new(),
                        retention: retention.clone(),
                        removed_events,
                    })
                }
                HistoryChange::Clear(requested) => {
                    let mut cleared = Vec::new();
                    let mut excluded = Vec::new();
                    let mut seen = std::collections::BTreeSet::new();
                    let mut removed_events = 0usize;
                    for task in requested {
                        if !seen.insert(*task) {
                            continue;
                        }
                        fetch_task(tx, *task)?;
                        if task_has_unresolved(tx, *task)? {
                            excluded.push((
                                *task,
                                "active or unresolved task; reconcile before clearing".into(),
                            ));
                            continue;
                        }
                        removed_events += clear_task_content(tx, *task)?;
                        cleared.push(*task);
                    }
                    let cleared_set: std::collections::BTreeSet<TaskId> =
                        cleared.iter().copied().collect();
                    let retained_tasks = all_task_ids(tx)?
                        .into_iter()
                        .filter(|id| !cleared_set.contains(id))
                        .collect();
                    Ok(AppliedHistoryChange {
                        retained_tasks,
                        cleared_tasks: cleared,
                        excluded,
                        retention: current.clone(),
                        removed_events,
                    })
                }
            }
        })?;
        if let Ok(mut previews) = self.inner.previews.lock() {
            previews.remove(&preview_id);
        }
        drop(store);
        let ids = {
            let store = self.lock_store()?;
            store.read(all_task_ids)?.0
        };
        self.publish(CoreEvent::HistoryChanged { task_ids: ids });
        Ok(applied)
    }

    pub fn latest_event_seq_sync(&self, task: TaskId) -> Result<i64, Error> {
        let store = self.lock_store()?;
        store
            .read(|conn| {
                let exists: Option<i64> = conn
                    .query_row(
                        "SELECT id FROM tasks WHERE id = ?1",
                        params![task.get()],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(project_error)?;
                if exists.is_none() {
                    return Err(Error::Missing);
                }
                conn.query_row(
                    "SELECT COALESCE(MAX(seq), 0) FROM events WHERE task_id = ?1",
                    params![task.get()],
                    |r| r.get(0),
                )
                .map_err(project_error)
            })
            .map(|(seq, _)| seq)
    }

    pub fn history_sync(&self, task: TaskId, after: i64, limit: u16) -> Result<HistoryPage, Error> {
        if after < 0 || limit == 0 || limit > 500 {
            return Err(Error::Invalid(
                "history cursor or page size is invalid".into(),
            ));
        }
        let store = self.lock_store()?;
        store.read(|conn| {
            let omitted_through: i64 = conn.query_row("SELECT omitted_through FROM tasks WHERE id = ?1", params![task.get()], |row| row.get(0)).map_err(|error| match error {
                rusqlite::Error::QueryReturnedNoRows => Error::Missing,
                other => project_error(other),
            })?;
            let mut statement = conn.prepare("SELECT task_id, seq, turn_id, at, source, kind, text, truncated FROM events WHERE task_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3").map_err(project_error)?;
            let rows = statement.query_map(params![task.get(), after, i64::from(limit) + 1], event_from_row).map_err(project_error)?;
            let mut events: Vec<Event> = rows.collect::<Result<Vec<_>, _>>().map_err(project_error)?;
            let has_more = events.len() > usize::from(limit);
            events.truncate(usize::from(limit));
            let next_after = events.last().map(|e| e.seq).unwrap_or(after);
            Ok(HistoryPage { events, omitted_through, next_after, has_more })
        }).map(|(page, _)| page)
    }

    pub fn subscribe_sync(
        &self,
        task: Option<TaskId>,
        after: BTreeMap<TaskId, i64>,
    ) -> Result<Subscription, Error> {
        let (sender, receiver) = mpsc::sync_channel(512);
        {
            let mut subscribers = self
                .inner
                .subscribers
                .lock()
                .map_err(|_| Error::Store("subscriber lock poisoned".into()))?;
            subscribers.push(Subscriber {
                task,
                sender: sender.clone(),
            });
        }
        let store = self.lock_store()?;
        let (catch_up, omitted) = store.read(|conn| {
            let tasks: Vec<TaskId> = if let Some(task) = task {
                let exists: Option<i64> = conn.query_row("SELECT id FROM tasks WHERE id = ?1", params![task.get()], |r| r.get(0)).optional().map_err(project_error)?;
                if exists.is_none() { return Err(Error::Missing); }
                vec![task]
            } else {
                let mut stmt = conn.prepare("SELECT id FROM tasks ORDER BY id").map_err(project_error)?;
                let ids = stmt.query_map([], |r| r.get::<_, i64>(0)).map_err(project_error)?;
                let mut tasks = Vec::new();
                for id in ids {
                    let raw = id.map_err(project_error)?;
                    tasks.push(TaskId::new(raw).map_err(|_| Error::Store("invalid task id".into()))?);
                }
                tasks
            };
            let mut events = Vec::new();
            let mut omitted = BTreeMap::new();
            for id in tasks {
                let omitted_through: i64 = conn.query_row("SELECT omitted_through FROM tasks WHERE id = ?1", params![id.get()], |row| row.get(0)).map_err(project_error)?;
                omitted.insert(id, omitted_through);
                let cursor = after.get(&id).copied().unwrap_or(0).max(omitted_through);
                let mut stmt = conn.prepare("SELECT task_id, seq, turn_id, at, source, kind, text, truncated FROM events WHERE task_id = ?1 AND seq > ?2 ORDER BY seq LIMIT 500").map_err(project_error)?;
                let rows = stmt.query_map(params![id.get(), cursor], event_from_row).map_err(project_error)?;
                events.extend(rows.collect::<Result<Vec<_>, _>>().map_err(project_error)?);
            }
            Ok((events, omitted))
        })?.0;
        for event in catch_up {
            if sender.try_send(CoreEvent::Event(event)).is_err() {
                break;
            }
        }
        Ok(Subscription { receiver, omitted })
    }

    fn record_dispatch_failure(
        &self,
        task_id: TaskId,
        turn_id: TurnId,
        delivery: Delivery,
        now: i64,
    ) -> Result<(), Error> {
        let mut store = self.lock_store()?;
        let (_, revision) = store.read(|_| Ok(()))?;
        store.commit(revision, |tx| {
            let text = if delivery == Delivery::DefinitelyFailed {
                "The agent did not accept the instruction."
            } else {
                "Delivery is uncertain. The agent may still act on this instruction; check status before sending again."
            };
            if delivery == Delivery::DefinitelyFailed {
                tx.execute(
                    "UPDATE turns SET delivery = ?1, state = 'failed', ended_at = ?2, elapsed_ms = CASE WHEN ?2 > started_at THEN ?2 - started_at ELSE 0 END, partial = 0, failure = ?3 WHERE id = ?4",
                    params![delivery.as_str(), now, text, turn_id.get()],
                ).map_err(project_error)?;
            } else {
                tx.execute(
                    "UPDATE turns SET delivery = ?1, state = 'unknown', partial = 1, elapsed_ms = CASE WHEN last_live_at > started_at THEN last_live_at - started_at ELSE 0 END WHERE id = ?2",
                    params![delivery.as_str(), turn_id.get()],
                ).map_err(project_error)?;
            }
            append_event_tx(tx, task_id, turn_id, now, "core", "diagnostic", text, false)?;
            Ok(())
        })?;
        Ok(())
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
                account: account.map(crate::model::Key::parse).transpose().map_err(|_| rusqlite::Error::InvalidQuery)?,
                session_id: session_id.map(crate::model::OpaqueId::new).transpose().map_err(|_| rusqlite::Error::InvalidQuery)?,
                session_key: session_key.map(crate::model::OpaqueId::new).transpose().map_err(|_| rusqlite::Error::InvalidQuery)?,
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

fn event_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Event> {
    let task_id = TaskId::new(row.get(0)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let turn_id = TurnId::new(row.get(2)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let source: String = row.get(4)?;
    let kind: String = row.get(5)?;
    let truncated: i64 = row.get(7)?;
    Ok(Event {
        task_id,
        seq: row.get(1)?,
        turn_id,
        at: row.get(3)?,
        source: match source.as_str() {
            "core" => crate::model::Source::Core,
            "user" => crate::model::Source::User,
            "acp" => crate::model::Source::Acp,
            "stdout" => crate::model::Source::Stdout,
            "stderr" => crate::model::Source::Stderr,
            _ => return Err(rusqlite::Error::InvalidQuery),
        },
        kind: match kind.as_str() {
            "prompt" => crate::model::EventKind::Prompt,
            "output" => crate::model::EventKind::Output,
            "tool" => crate::model::EventKind::Tool,
            "request" => crate::model::EventKind::Request,
            "usage" => crate::model::EventKind::Usage,
            "state" => crate::model::EventKind::State,
            "diagnostic" => crate::model::EventKind::Diagnostic,
            _ => return Err(rusqlite::Error::InvalidQuery),
        },
        text: row.get(6)?,
        truncated: truncated != 0,
    })
}

fn fetch_event(conn: &Connection, task: TaskId, seq: i64) -> Result<Event, Error> {
    conn.query_row("SELECT task_id, seq, turn_id, at, source, kind, text, truncated FROM events WHERE task_id = ?1 AND seq = ?2", params![task.get(), seq], event_from_row)
        .map_err(|error| match error { rusqlite::Error::QueryReturnedNoRows => Error::Missing, other => project_error(other) })
}

const DAY_MS: i64 = 86_400_000;

fn retention_from(conn: &Connection) -> Result<Retention, Error> {
    conn.query_row(
        "SELECT content_bytes, days FROM retention WHERE id = 1",
        [],
        |row| {
            Ok(Retention {
                content_bytes: row.get(0)?,
                days: row.get(1)?,
            })
        },
    )
    .map_err(project_error)
}

fn all_task_ids(conn: &Connection) -> Result<Vec<TaskId>, Error> {
    let mut stmt = conn
        .prepare("SELECT id FROM tasks ORDER BY id")
        .map_err(project_error)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, i64>(0))
        .map_err(project_error)?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(
            TaskId::new(row.map_err(project_error)?)
                .map_err(|_| Error::Store("invalid task id".into()))?,
        );
    }
    Ok(ids)
}

fn task_has_unresolved(conn: &Connection, task: TaskId) -> Result<bool, Error> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM turns WHERE task_id = ?1 AND state IN ('running','waiting-on-you','stopping','unknown')", params![task.get()], |r| r.get(0)).map_err(project_error)?;
    Ok(count > 0)
}

/// Bytes counted against retention include events and every stored content copy
/// whose originating event still exists (origin sequence is non-null).
pub(crate) fn content_bytes(conn: &Connection) -> Result<i64, Error> {
    let mut total: i64 = 0;
    let queries = [
        "SELECT COALESCE(SUM(length(CAST(text AS BLOB))), 0) FROM events",
        "SELECT COALESCE(SUM(length(CAST(title AS BLOB))), 0) FROM tasks WHERE title_origin_seq IS NOT NULL",
        "SELECT COALESCE(SUM(CASE WHEN current_origin_seq IS NOT NULL THEN length(CAST(current AS BLOB)) ELSE 0 END + CASE WHEN final_origin_seq IS NOT NULL THEN length(CAST(COALESCE(final_text, '') AS BLOB)) ELSE 0 END + CASE WHEN failure_origin_seq IS NOT NULL THEN length(CAST(COALESCE(failure, '') AS BLOB)) ELSE 0 END + CASE WHEN evidence_origin_seq IS NOT NULL THEN length(CAST(evidence_json AS BLOB)) ELSE 0 END), 0) FROM turns",
        "SELECT COALESCE(SUM(CASE WHEN origin_seq IS NOT NULL THEN length(CAST(reason AS BLOB)) ELSE 0 END), 0) FROM requests",
    ];
    for query in queries {
        total = total.saturating_add(
            conn.query_row(query, [], |row| row.get::<_, i64>(0))
                .map_err(project_error)?,
        );
    }
    Ok(total)
}

fn pruned_evidence(outcome: &std::collections::BTreeSet<Evidence>) -> Vec<Evidence> {
    let mut result = std::collections::BTreeSet::new();
    let mut expired = 0u32;
    let mut denials = 0usize;
    for item in outcome {
        match item {
            Evidence::Denial { tool, .. } => {
                if denials < 16 {
                    let tool = tool
                        .as_deref()
                        .map(|name| crate::sanitize::sanitize_tool_name(name).text)
                        .map(|name| name.chars().take(128).collect::<String>());
                    result.insert(Evidence::Denial {
                        tool,
                        reason: "Earlier reason omitted".into(),
                    });
                    denials += 1;
                }
            }
            Evidence::ExpiredRequest { count } => expired = expired.saturating_add(*count),
            Evidence::UnresolvedInput => {
                result.insert(Evidence::UnresolvedInput);
            }
            Evidence::Unverified => {
                result.insert(Evidence::Unverified);
            }
            Evidence::AgentClaim { .. } | Evidence::Limitation { .. } => {}
        }
    }
    if expired > 0 {
        result.insert(Evidence::ExpiredRequest { count: expired });
    }
    result.into_iter().collect()
}

fn genericize_task_copies(conn: &Connection, task: TaskId) -> Result<(), Error> {
    let omitted: i64 = conn
        .query_row(
            "SELECT omitted_through FROM tasks WHERE id = ?1",
            params![task.get()],
            |r| r.get(0),
        )
        .map_err(project_error)?;
    conn.execute("UPDATE tasks SET title = 'Task P' || id, title_origin_seq = NULL, title_origin_at = NULL WHERE id = ?1 AND title_origin_seq IS NOT NULL AND title_origin_seq <= ?2", params![task.get(), omitted]).map_err(project_error)?;
    conn.execute(
        "UPDATE turns SET \
         current = CASE WHEN current_origin_seq IS NOT NULL AND current_origin_seq <= ?1 THEN NULL ELSE current END, \
         current_origin_seq = CASE WHEN current_origin_seq IS NOT NULL AND current_origin_seq <= ?1 THEN NULL ELSE current_origin_seq END, \
         current_origin_at = CASE WHEN current_origin_seq IS NOT NULL AND current_origin_seq <= ?1 THEN NULL ELSE current_origin_at END, \
         final_text = CASE WHEN final_origin_seq IS NOT NULL AND final_origin_seq <= ?1 THEN NULL ELSE final_text END, \
         final_origin_seq = CASE WHEN final_origin_seq IS NOT NULL AND final_origin_seq <= ?1 THEN NULL ELSE final_origin_seq END, \
         final_origin_at = CASE WHEN final_origin_seq IS NOT NULL AND final_origin_seq <= ?1 THEN NULL ELSE final_origin_at END, \
         failure = CASE WHEN failure_origin_seq IS NOT NULL AND failure_origin_seq <= ?1 THEN NULL ELSE failure END, \
         failure_origin_seq = CASE WHEN failure_origin_seq IS NOT NULL AND failure_origin_seq <= ?1 THEN NULL ELSE failure_origin_seq END, \
         failure_origin_at = CASE WHEN failure_origin_seq IS NOT NULL AND failure_origin_seq <= ?1 THEN NULL ELSE failure_origin_at END \
         WHERE task_id = ?2",
        params![omitted, task.get()],
    ).map_err(project_error)?;
    let evidence_rows: Vec<(i64, String, Option<i64>)> = {
        let mut stmt = conn
            .prepare("SELECT id, evidence_json, evidence_origin_seq FROM turns WHERE task_id = ?1")
            .map_err(project_error)?;
        let rows = stmt
            .query_map(params![task.get()], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(project_error)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(project_error)?);
        }
        out
    };
    for (turn_id, evidence_json, origin) in evidence_rows {
        if origin.is_some_and(|seq| seq <= omitted) {
            let parsed: std::collections::BTreeSet<Evidence> =
                serde_json::from_str::<Vec<Evidence>>(&evidence_json)
                    .map(|v| v.into_iter().collect())
                    .unwrap_or_default();
            let pruned = pruned_evidence(&parsed);
            let json = serde_json::to_string(&pruned).unwrap_or_else(|_| "[]".into());
            conn.execute("UPDATE turns SET evidence_json = ?1, evidence_origin_seq = NULL, evidence_origin_at = NULL WHERE id = ?2", params![json, turn_id]).map_err(project_error)?;
        }
    }
    conn.execute(
        "UPDATE requests SET reason = 'Earlier request content omitted', origin_seq = NULL, origin_at = NULL \
         WHERE origin_seq IS NOT NULL AND origin_seq <= ?1 AND turn_id IN (SELECT id FROM turns WHERE task_id = ?2)",
        params![omitted, task.get()],
    ).map_err(project_error)?;
    Ok(())
}

fn prune_tx(conn: &Connection, now: i64, retention: &Retention) -> Result<usize, Error> {
    let cutoff = now.saturating_sub(retention.days.saturating_mul(DAY_MS));
    let mut removed = 0usize;
    loop {
        let bytes = content_bytes(conn)?;
        let oldest: Option<(i64, i64, i64)> = conn
            .query_row(
                "SELECT task_id, seq, at FROM events ORDER BY at ASC, task_id ASC, seq ASC LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(project_error)?;
        let Some((task_raw, seq, at)) = oldest else {
            break;
        };
        if bytes <= retention.content_bytes && at >= cutoff {
            break;
        }
        let task = TaskId::new(task_raw).map_err(|_| Error::Store("invalid task id".into()))?;
        conn.execute(
            "DELETE FROM events WHERE task_id = ?1 AND seq = ?2",
            params![task.get(), seq],
        )
        .map_err(project_error)?;
        conn.execute("UPDATE tasks SET omitted_through = CASE WHEN omitted_through < ?1 THEN ?1 ELSE omitted_through END WHERE id = ?2", params![seq, task.get()]).map_err(project_error)?;
        genericize_task_copies(conn, task)?;
        removed += 1;
    }
    Ok(removed)
}

fn prune_store(store: &mut Store, now: i64) -> Result<usize, Error> {
    let (_, revision) = store.read(|_| Ok(()))?;
    let (removed, _) = store.commit(revision, |tx| {
        let retention = retention_from(tx)?;
        prune_tx(tx, now, &retention)
    })?;
    Ok(removed)
}

fn clear_task_content(conn: &Connection, task: TaskId) -> Result<usize, Error> {
    let task_record = fetch_task(conn, task)?;
    let removed: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE task_id = ?1",
            params![task.get()],
            |r| r.get(0),
        )
        .map_err(project_error)?;
    conn.execute("DELETE FROM events WHERE task_id = ?1", params![task.get()])
        .map_err(project_error)?;
    let omitted = (task_record.next_seq - 1).max(0);
    conn.execute("UPDATE tasks SET omitted_through = ?1, title = 'Task P' || id, title_origin_seq = NULL, title_origin_at = NULL WHERE id = ?2", params![omitted, task.get()]).map_err(project_error)?;
    genericize_task_copies(conn, task)?;
    // Explicit clearing removes every stored evidence copy, including any
    // user-entered title, while preserving flags/tool names and usage.
    conn.execute("UPDATE requests SET reason = 'Earlier request content omitted', origin_seq = NULL, origin_at = NULL WHERE turn_id IN (SELECT id FROM turns WHERE task_id = ?1)", params![task.get()]).map_err(project_error)?;
    Ok(removed as usize)
}

pub(crate) fn derive_title(explicit: Option<&str>, prompt: &str) -> String {
    let raw = explicit.unwrap_or_else(|| prompt.lines().next().unwrap_or(""));
    let sanitized = sanitize_summary(raw);
    let line = sanitized.text.lines().next().unwrap_or("").trim();
    let title: String = line.chars().take(80).collect();
    if title.is_empty() {
        "New chat".into()
    } else {
        title
    }
}

pub(crate) fn policy_label(capabilities: &Capabilities) -> String {
    let warning = "CLI permissions are unverified; automatic actions may be possible";
    match (&capabilities.policy.mode, capabilities.policy.verified) {
        (Some(mode), true) => mode.clone(),
        (Some(mode), false) => format!("{mode} (unverified; {warning})"),
        (None, _) => format!("unknown; {warning}"),
    }
}

fn insert_binding(conn: &Connection, task_id: TaskId, binding: &Binding) -> Result<(), Error> {
    if binding.session_id.is_some() != binding.session_key.is_some() {
        return Err(Error::SetupFailed(
            "session id and canonical key must be assigned together".into(),
        ));
    }
    conn.execute(
        "INSERT INTO bindings (task_id, adapter, transport, executable, args_json, version, account, session_id, session_key) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            task_id.get(), binding.adapter.as_str(), binding.transport.as_str(),
            binding.executable.to_string_lossy(), crate::model::encode_args(&binding.args),
            binding.version, binding.account.as_ref().map(crate::model::Key::as_str),
            binding.session_id.as_ref().map(crate::model::OpaqueId::as_str),
            binding.session_key.as_ref().map(crate::model::OpaqueId::as_str),
        ],
    ).map_err(project_error)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn insert_turn_and_prompt(
    tx: &rusqlite::Transaction<'_>,
    task_id: TaskId,
    submission: Uuid,
    prepared: &PreparedLaunch,
    policy: &str,
    sanitized_prompt: &crate::sanitize::Sanitized,
    raw_prompt: &str,
    now: i64,
    title_origin_is_prompt: bool,
) -> Result<TurnId, Error> {
    let number: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(number), 0) + 1 FROM turns WHERE task_id = ?1",
            params![task_id.get()],
            |row| row.get(0),
        )
        .map_err(project_error)?;
    let _ = raw_prompt;
    tx.execute(
        "INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at, elapsed_ms, partial, model, effort, policy, evidence_json, delivery) VALUES (?1, ?2, ?3, 'running', ?4, ?4, 0, 0, ?5, ?6, ?7, '[]', 'uncertain')",
        params![task_id.get(), number, submission.to_string(), now, prepared.selection.model.as_ref().map(crate::model::Key::as_str), prepared.selection.effort.as_ref().map(crate::model::Key::as_str), policy],
    ).map_err(project_error)?;
    let turn_id =
        TurnId::new(tx.last_insert_rowid()).map_err(|_| Error::Store("invalid turn id".into()))?;
    let prompt_seq = append_event_tx(
        tx,
        task_id,
        turn_id,
        now,
        "user",
        "prompt",
        &sanitized_prompt.text,
        sanitized_prompt.truncated,
    )?;
    if title_origin_is_prompt {
        tx.execute(
            "UPDATE tasks SET title_origin_seq = ?1, title_origin_at = ?2 WHERE id = ?3",
            params![prompt_seq, now, task_id.get()],
        )
        .map_err(project_error)?;
    }
    Ok(turn_id)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn append_event_tx(
    conn: &Connection,
    task_id: TaskId,
    turn_id: TurnId,
    at: i64,
    source: &str,
    kind: &str,
    text: &str,
    truncated: bool,
) -> Result<i64, Error> {
    let seq: i64 = conn
        .query_row(
            "SELECT next_seq FROM tasks WHERE id = ?1",
            params![task_id.get()],
            |row| row.get(0),
        )
        .map_err(project_error)?;
    conn.execute(
        "INSERT INTO events (task_id, seq, turn_id, at, source, kind, text, truncated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![task_id.get(), seq, turn_id.get(), at, source, kind, text, if truncated { 1 } else { 0 }],
    ).map_err(project_error)?;
    conn.execute(
        "UPDATE tasks SET next_seq = ?1 WHERE id = ?2",
        params![seq + 1, task_id.get()],
    )
    .map_err(project_error)?;
    Ok(seq)
}

pub(crate) fn fetch_turn(conn: &Connection, turn_id: TurnId) -> Result<Turn, Error> {
    let task_raw: i64 = conn
        .query_row(
            "SELECT task_id FROM turns WHERE id = ?1",
            params![turn_id.get()],
            |row| row.get(0),
        )
        .map_err(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => Error::Missing,
            other => project_error(other),
        })?;
    let task_id = TaskId::new(task_raw).map_err(|_| Error::Store("invalid task id".into()))?;
    fetch_turns(conn, task_id)?
        .into_iter()
        .find(|turn| turn.id == turn_id)
        .ok_or(Error::Missing)
}

fn basis_priority(basis: &crate::model::Basis) -> u8 {
    match basis {
        crate::model::Basis::Charged => 2,
        crate::model::Basis::Reported => 1,
        crate::model::Basis::Estimated => 0,
    }
}

fn pick_usage<'a>(map: &mut BTreeMap<TurnId, &'a Usage>, usage: &'a Usage) {
    let Ok(raw) = usage.scope_id.as_str().parse::<i64>() else {
        return;
    };
    let Ok(turn) = TurnId::new(raw) else { return };
    match map.get(&turn) {
        Some(existing)
            if existing.observed_seq > usage.observed_seq
                || (existing.observed_seq == usage.observed_seq
                    && basis_priority(&existing.basis) >= basis_priority(&usage.basis)) => {}
        _ => {
            map.insert(turn, usage);
        }
    }
}

fn add_amounts(rows: &[&Usage]) -> Option<crate::model::Decimal> {
    let mut scale = 0usize;
    for row in rows {
        if let Some((_, fraction)) = row.amount.as_str().split_once('.') {
            scale = scale.max(fraction.len());
        }
    }
    let factor = 10i128.checked_pow(scale as u32)?;
    let mut total = 0i128;
    for row in rows {
        let text = row.amount.as_str();
        let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
        let whole: i128 = whole.parse().ok()?;
        let fraction_num: i128 = if fraction.is_empty() {
            0
        } else {
            fraction.parse().ok()?
        };
        let fraction_factor = 10i128.checked_pow((scale - fraction.len()) as u32)?;
        total = total.checked_add(
            whole
                .checked_mul(factor)?
                .checked_add(fraction_num.checked_mul(fraction_factor)?)?,
        )?;
    }
    let digits = total.to_string();
    let text = if scale == 0 {
        digits
    } else {
        let padded = format!("{digits:0>width$}", width = scale + 1);
        let split = padded.len() - scale;
        format!("{}.{}", &padded[..split], &padded[split..])
    };
    crate::model::Decimal::parse(text).ok()
}

pub(crate) fn compute_metrics(turns: &[Turn], usage: &[Usage]) -> TaskMetrics {
    let mut tokens_by_turn = BTreeMap::new();
    let mut actual_by_turn = BTreeMap::new();
    let mut estimated_by_turn = BTreeMap::new();
    for row in usage {
        if row.scope != crate::model::UsageScope::Turn {
            continue;
        }
        if row.metric == crate::model::Metric::Tokens && row.unit == "tokens" {
            pick_usage(&mut tokens_by_turn, row);
        } else if row.metric == crate::model::Metric::Cost {
            match row.basis {
                crate::model::Basis::Estimated => pick_usage(&mut estimated_by_turn, row),
                _ => pick_usage(&mut actual_by_turn, row),
            }
        }
    }
    let mut metrics = TaskMetrics::default();
    if !tokens_by_turn.is_empty() {
        let mut total: i64 = 0;
        let mut partial = tokens_by_turn.values().any(|row| row.partial);
        for row in tokens_by_turn.values() {
            match row.amount.as_str().parse::<i64>() {
                Ok(value) if value >= 0 => total = total.saturating_add(value),
                _ => partial = true,
            }
        }
        if tokens_by_turn.len() < turns.len() {
            partial = true;
        }
        metrics.tokens = Some(total);
        metrics.tokens_partial = partial;
    }
    let sum_group = |rows: &BTreeMap<TurnId, &Usage>,
                     check_coverage: bool|
     -> (Option<crate::model::Decimal>, Option<String>, bool) {
        if rows.is_empty() {
            return (None, None, false);
        }
        let units: std::collections::BTreeSet<&str> =
            rows.values().map(|row| row.unit.as_str()).collect();
        let mut partial = rows.values().any(|row| row.partial);
        if check_coverage && rows.len() < turns.len() {
            partial = true;
        }
        if units.len() != 1 {
            return (None, None, true);
        }
        let values: Vec<&Usage> = rows.values().copied().collect();
        (
            add_amounts(&values),
            units.into_iter().next().map(str::to_owned),
            partial,
        )
    };
    let (cost, currency, cost_partial) = sum_group(&actual_by_turn, true);
    metrics.cost = cost;
    metrics.currency = currency;
    metrics.cost_partial = cost_partial;
    if !actual_by_turn.is_empty() {
        metrics.cost_basis = Some(
            if actual_by_turn
                .values()
                .all(|row| row.basis == crate::model::Basis::Charged)
            {
                crate::model::Basis::Charged
            } else {
                crate::model::Basis::Reported
            },
        );
    }
    let (estimated, _, _) = sum_group(&estimated_by_turn, false);
    metrics.estimated_cost = estimated;
    metrics.usage_complete = metrics.tokens.is_some()
        && !metrics.tokens_partial
        && metrics.cost.is_some()
        && !metrics.cost_partial;
    metrics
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
        submission: Uuid,
        target: Target,
        selection: Selection,
        prompt: String,
    ) -> BoxFuture<'_, Result<SendReceipt, Error>> {
        Box::pin(async move { self.send_sync(submission, target, selection, prompt) })
    }
    fn receipt(&self, submission: Uuid) -> BoxFuture<'_, Result<SendReceipt, Error>> {
        Box::pin(async move { self.receipt_sync(submission) })
    }
    fn overview(
        &self,
        project: Option<ProjectId>,
    ) -> BoxFuture<'_, Result<WorkspaceOverview, Error>> {
        Box::pin(async move { self.overview_sync(project) })
    }
    fn inspect(&self, task: TaskId) -> BoxFuture<'_, Result<TaskDetail, Error>> {
        Box::pin(async move { self.inspect_sync(task) })
    }
    fn history(
        &self,
        task: TaskId,
        after: i64,
        limit: u16,
    ) -> BoxFuture<'_, Result<HistoryPage, Error>> {
        Box::pin(async move { self.history_sync(task, after, limit) })
    }
    fn subscribe(
        &self,
        task: Option<TaskId>,
        after: BTreeMap<TaskId, i64>,
    ) -> BoxFuture<'_, Result<Subscription, Error>> {
        Box::pin(async move { self.subscribe_sync(task, after) })
    }
    fn stop(&self, task: TaskId, turn: TurnId) -> BoxFuture<'_, Result<Turn, Error>> {
        Box::pin(async move { self.stop_sync(task, turn) })
    }
    fn reconcile(&self, task: TaskId, turn: TurnId) -> BoxFuture<'_, Result<Turn, Error>> {
        Box::pin(async move { self.reconcile_sync(task, turn) })
    }
    fn preview_history(
        &self,
        change: HistoryChange,
    ) -> BoxFuture<'_, Result<HistoryPreview, Error>> {
        Box::pin(async move { self.preview_history_sync(change) })
    }
    fn confirm_history(&self, preview: Uuid) -> BoxFuture<'_, Result<AppliedHistoryChange, Error>> {
        Box::pin(async move { self.confirm_history_sync(preview) })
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
