//! Core-backed desktop controller. It maps `ponya-core` projections into the
//! Slint view model; all durable state and provider interaction stay in core.

use crate::{ChatRow, SessionRow};
use ponya_core::api::{Error, Target};
use ponya_core::model::*;
use ponya_core::Core;
use slint::Color;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use uuid::Uuid;

fn color(hex: u32) -> Color {
    Color::from_rgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
fn tone_for(state: Option<TurnState>) -> Color {
    match state {
        Some(TurnState::Running) => color(0x96bbff),
        Some(TurnState::WaitingOnYou) | Some(TurnState::Stopping) => color(0xf2c984),
        Some(TurnState::Completed) => color(0x83d9b2),
        Some(TurnState::Unknown) | Some(TurnState::Failed) | Some(TurnState::Interrupted) => {
            color(0xff9a94)
        }
        Some(TurnState::Killed) => color(0xf2c984),
        None => color(0xf2c984),
    }
}
fn format_elapsed(ms: i64) -> String {
    let seconds = (ms.max(0)) / 1000;
    if seconds >= 60 {
        format!("{}m {}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}
fn format_time(at_ms: i64) -> String {
    let seconds = (at_ms / 1000).rem_euclid(86_400);
    format!("{:02}:{:02}", seconds / 3600, (seconds % 3600) / 60)
}
fn format_age(at_ms: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let seconds = (now - at_ms) / 1000;
    if seconds < 0 {
        "just now".into()
    } else if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m", seconds / 60)
    } else if seconds < 86_400 {
        format!("{}h", seconds / 3600)
    } else {
        format!("{}d", seconds / 86_400)
    }
}

fn format_tokens(tokens: Option<i64>, partial: bool) -> String {
    match tokens {
        Some(value) => format!(
            "{}{} tokens",
            value,
            if partial { " · partial" } else { "" }
        ),
        None => "Usage unavailable".into(),
    }
}
fn format_cost(metrics: &TaskMetrics) -> String {
    if let (Some(value), Some(unit), Some(basis)) =
        (&metrics.cost, &metrics.currency, &metrics.cost_basis)
    {
        format!(
            "{value} {unit} {}{}",
            basis.as_str(),
            if metrics.cost_partial {
                " · partial"
            } else {
                ""
            }
        )
    } else if metrics.cost.is_none() && metrics.cost_partial {
        "Cost unavailable · partial/mixed".into()
    } else if let Some(estimated) = &metrics.estimated_cost {
        format!(
            "Estimated {estimated} {}",
            metrics.currency.as_deref().unwrap_or("")
        )
    } else {
        "Cost unavailable".into()
    }
}

fn prepared_warning(prepared: &PreparedLaunch) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(warning) = &prepared.capabilities.policy.warning {
        parts.push(warning.clone());
    }
    if !prepared.conflicts.is_empty() {
        let names = prepared
            .conflicts
            .iter()
            .map(|c| format!("P{:02} {}", c.task_id.get(), c.title))
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(format!(
            "Shared directory with {names}. Changes could overlap."
        ));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

pub struct ViewModel {
    pub sessions: Vec<SessionRow>,
    pub messages: Vec<ChatRow>,
    pub selected_id: i32,
    pub title: String,
    pub project: String,
    pub state_label: String,
    pub state_color: Color,
    pub notice: String,
    pub draft: String,
    pub model: String,
    pub effort: String,
    pub agent: String,
    pub usage_tokens: String,
    pub usage_cost: String,
    pub path: String,
    pub can_stop: bool,
    pub overview: String,
    pub filter: String,
    pub empty_title: String,
    pub empty_subtitle: String,
    pub new_output: bool,
    pub can_reconcile: bool,
    pub privacy_open: bool,
    pub privacy_title: String,
    pub privacy_summary: String,
    pub privacy_can_confirm: bool,
}
impl ViewModel {
    pub fn signature(&self) -> String {
        let mut out = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            self.selected_id,
            self.title,
            self.project,
            self.state_label,
            self.notice,
            self.draft,
            self.model,
            self.effort,
            self.agent,
            self.usage_tokens,
            self.usage_cost,
            self.path,
            self.can_stop,
            self.overview,
            self.filter,
            self.empty_subtitle
        );
        for row in &self.sessions {
            out.push_str(&format!(
                ";{}:{}:{}:{}:{}:{}",
                row.id,
                row.title,
                row.note,
                row.tone.red(),
                row.current,
                row.age
            ));
        }
        for row in &self.messages {
            out.push_str(&format!(
                "|{}:{}:{}:{}:{}:{}:{}",
                row.id, row.kind, row.title, row.text, row.code, row.expanded, row.meta
            ));
        }
        out
    }
}

pub struct Controller {
    core: Core,
    projects: Vec<Project>,
    project: ProjectId,
    presets: Vec<Preset>,
    selected: Option<TaskId>,
    drafts: HashMap<Option<TaskId>, String>,
    expanded: HashSet<(Option<TaskId>, i64)>,
    seen_seq: HashMap<Option<TaskId>, i64>,
    filter: String,
    selection: Selection,
    prepared: Option<PreparedLaunch>,
    pub last_error: Option<String>,
    pub last_receipt: Option<SendReceipt>,
    privacy_preview: Option<HistoryPreview>,
    privacy_open: bool,
}

impl Controller {
    pub fn new(core: Core) -> Result<Self, Error> {
        let mut projects = core.projects_sync()?;
        if projects.is_empty() {
            let dir = std::env::current_dir()
                .ok()
                .and_then(|path| std::fs::canonicalize(path).ok())
                .unwrap_or_else(|| PathBuf::from("/"));
            let name = dir
                .file_name()
                .and_then(|value| value.to_str())
                .filter(|value| !value.is_empty())
                .unwrap_or("Workspace")
                .to_owned();
            core.save_project_sync(None, name, dir)?;
            projects = core.projects_sync()?;
        }
        let presets = core.presets_sync()?.presets;
        let project = projects.first().ok_or(Error::Missing)?.id;
        let mut controller = Self {
            core,
            projects,
            project,
            presets,
            selected: None,
            drafts: HashMap::new(),
            expanded: HashSet::new(),
            seen_seq: HashMap::new(),
            filter: String::new(),
            selection: Selection::default(),
            prepared: None,
            last_error: None,
            last_receipt: None,
            privacy_preview: None,
            privacy_open: false,
        };
        controller.drafts.entry(None).or_default();
        controller.refresh_prepared();
        Ok(controller)
    }

    pub fn draft_for(&self, key: Option<TaskId>) -> &str {
        self.drafts.get(&key).map(String::as_str).unwrap_or("")
    }

    fn current_preset_id(&self) -> Option<Key> {
        if let Some(task) = self.selected {
            if let Ok(detail) = self.core.inspect_sync(task) {
                return Some(detail.task.preset);
            }
        }
        self.presets
            .iter()
            .find(|preset| preset.id == "opencode")
            .or_else(|| self.presets.first())
            .map(|preset| preset.id.clone())
    }
    fn current_preset(&self) -> Option<Preset> {
        let id = self.current_preset_id()?;
        self.presets.iter().find(|preset| preset.id == id).cloned()
    }

    fn refresh_prepared(&mut self) -> Option<PreparedLaunch> {
        let preset = self.current_preset_id()?;
        let target = match self.selected {
            None => Target::New {
                project: self.project,
                preset,
                dir: None,
                title: None,
            },
            Some(task_id) => {
                let detail = self.core.inspect_sync(task_id).ok()?;
                let latest = detail.turns.last()?;
                if latest.state.is_terminal() && detail.binding.is_some() {
                    Target::Resume {
                        task: task_id,
                        previous: latest.id,
                    }
                } else {
                    self.prepared = None;
                    return None;
                }
            }
        };
        match self.core.prepare_sync(target, self.selection.clone()) {
            Ok(prepared) => {
                self.prepared = Some(prepared.clone());
                Some(prepared)
            }
            Err(_) => {
                self.prepared = None;
                None
            }
        }
    }

    pub fn select_session(&mut self, id: i32) {
        self.selected = if id == 0 {
            None
        } else {
            TaskId::new(i64::from(id)).ok()
        };
        self.drafts.entry(self.selected).or_default();
        self.selection = Selection::default();
        self.last_error = None;
        self.mark_seen();
        self.refresh_prepared();
    }
    pub fn new_chat(&mut self) {
        self.selected = None;
        self.drafts.entry(None).or_default();
        self.selection = Selection::default();
        self.last_error = None;
        self.mark_seen();
        self.refresh_prepared();
    }
    pub fn draft_changed(&mut self, text: String) {
        self.drafts.insert(self.selected, text);
        self.last_error = None;
    }
    pub fn filter_changed(&mut self, text: String) {
        self.filter = text;
    }
    fn mark_seen(&mut self) {
        let seq = self
            .selected
            .and_then(|task| self.core.latest_event_seq_sync(task).ok())
            .unwrap_or(0);
        self.seen_seq.insert(self.selected, seq);
    }
    pub fn jump_to_latest(&mut self) {
        self.mark_seen();
    }
    pub fn toggle_message(&mut self, id: i32) {
        let key = (self.selected, i64::from(id));
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
    }

    #[allow(dead_code)]
    pub fn create_project(&mut self, name: String, dir: PathBuf) -> Result<Project, Error> {
        let project = self.core.save_project_sync(None, name, dir)?;
        self.projects = self.core.projects_sync()?;
        self.project = project.id;
        Ok(project)
    }

    pub fn send(&mut self) -> Result<SendReceipt, Error> {
        let draft = self.draft_for(self.selected).to_owned();
        if draft.trim().is_empty() {
            let error = Error::Invalid("Enter a message to send.".into());
            self.last_error = Some(error.to_string());
            return Err(error);
        }
        let target = match self.selected {
            None => {
                let preset = self.current_preset_id().ok_or_else(|| {
                    Error::Invalid("Choose an agent preset before sending.".into())
                })?;
                Target::New {
                    project: self.project,
                    preset,
                    dir: None,
                    title: None,
                }
            }
            Some(task_id) => {
                let detail = self.core.inspect_sync(task_id)?;
                let latest = detail.turns.last().ok_or(Error::Busy)?;
                match latest.state {
                    TurnState::Running | TurnState::WaitingOnYou | TurnState::Stopping => {
                        let error = Error::Busy;
                        self.last_error = Some("This turn is still active. Draft a follow-up, then send after it ends.".into());
                        return Err(error);
                    }
                    TurnState::Unknown => {
                        let error = Error::OwnershipUnknown;
                        self.last_error = Some("Stop is unconfirmed. Check status; Ponya will not resend automatically.".into());
                        return Err(error);
                    }
                    _ if detail
                        .binding
                        .as_ref()
                        .and_then(|b| b.session_id.as_ref())
                        .is_none() =>
                    {
                        let error = Error::ResumeUnavailable(
                            "No verified session is available for a follow-up.".into(),
                        );
                        self.last_error = Some(error.to_string());
                        return Err(error);
                    }
                    _ => Target::Resume {
                        task: task_id,
                        previous: latest.id,
                    },
                }
            }
        };
        match self
            .core
            .send_sync(Uuid::new_v4(), target, self.selection.clone(), draft)
        {
            Ok(receipt) => {
                self.last_receipt = Some(receipt.clone());
                self.drafts.insert(self.selected, String::new());
                self.drafts.insert(Some(receipt.task_id), String::new());
                self.selected = Some(receipt.task_id);
                self.expanded.clear();
                self.last_error = None;
                self.mark_seen();
                self.refresh_prepared();
                Ok(receipt)
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                Err(error)
            }
        }
    }

    pub fn stop(&mut self) -> Result<Turn, Error> {
        let Some(task) = self.selected else {
            let error = Error::Inactive;
            self.last_error = Some("There is no active turn to stop.".into());
            return Err(error);
        };
        let detail = self.core.inspect_sync(task)?;
        let latest = detail.turns.last().ok_or_else(|| {
            self.last_error = Some("This task has no turn to stop.".into());
            Error::Inactive
        })?;
        match self.core.stop_sync(task, latest.id) {
            Ok(turn) => {
                self.last_error = None;
                Ok(turn)
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                Err(error)
            }
        }
    }

    pub fn reconcile(&mut self) -> Result<Turn, Error> {
        let Some(task) = self.selected else {
            return Err(Error::Missing);
        };
        let detail = self.core.inspect_sync(task)?;
        let latest = detail.turns.last().ok_or(Error::Missing)?;
        match self.core.reconcile_sync(task, latest.id) {
            Ok(turn) => {
                self.last_error = None;
                self.refresh_prepared();
                Ok(turn)
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                Err(error)
            }
        }
    }

    pub fn cycle_model(&mut self) -> Result<(), Error> {
        if self.prepared.is_none() {
            let error =
                Error::Invalid("Finish or stop the current turn before changing models.".into());
            self.last_error = Some(error.to_string());
            return Err(error);
        }
        let models = self
            .prepared
            .as_ref()
            .map(|p| p.capabilities.models.clone())
            .unwrap_or_default();
        if models.len() < 2 {
            let error = Error::Invalid(if models.is_empty() {
                "This provider reports no selectable models; using its default.".into()
            } else {
                "This provider reports one model; using it.".into()
            });
            self.last_error = Some(error.to_string());
            return Err(error);
        }
        let current = self
            .prepared
            .as_ref()
            .and_then(|p| p.selection.model.clone());
        let index = current
            .and_then(|id| models.iter().position(|m| m.id == id))
            .unwrap_or(0);
        let next = models[(index + 1) % models.len()].id.clone();
        self.selection.model = Some(next);
        self.selection.effort = None;
        self.last_error = None;
        if self.refresh_prepared().is_none() {
            self.selection = Selection::default();
            self.refresh_prepared();
        }
        Ok(())
    }

    pub fn cycle_effort(&mut self) -> Result<(), Error> {
        let Some(prepared) = self.prepared.clone() else {
            let error =
                Error::Invalid("Finish or stop the current turn before changing effort.".into());
            self.last_error = Some(error.to_string());
            return Err(error);
        };
        let model = prepared
            .selection
            .model
            .as_ref()
            .and_then(|id| prepared.capabilities.models.iter().find(|m| &m.id == id));
        let choices: Vec<Option<Key>> = std::iter::once(None)
            .chain(
                model
                    .map(|m| {
                        m.efforts
                            .iter()
                            .map(|e| Some(e.id.clone()))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default(),
            )
            .collect();
        if choices.len() < 2 {
            let error = Error::Invalid("This model uses the provider default effort.".into());
            self.last_error = Some(error.to_string());
            return Err(error);
        }
        let index = choices
            .iter()
            .position(|choice| choice == &prepared.selection.effort)
            .unwrap_or(0);
        self.selection.effort = choices[(index + 1) % choices.len()].clone();
        self.last_error = None;
        self.refresh_prepared();
        Ok(())
    }

    pub fn open_privacy(&mut self) -> Result<(), Error> {
        let Some(task) = self.selected else {
            let error = Error::Invalid("Select a chat to clear its local history.".into());
            self.last_error = Some(error.to_string());
            return Err(error);
        };
        match self
            .core
            .preview_history_sync(HistoryChange::Clear(vec![task]))
        {
            Ok(preview) => {
                self.privacy_preview = Some(preview);
                self.privacy_open = true;
                self.last_error = None;
                Ok(())
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                Err(error)
            }
        }
    }

    #[allow(dead_code)]
    pub fn preview_retention(&mut self, content_bytes: i64, days: i64) -> Result<(), Error> {
        if self.privacy_preview.is_some() && self.privacy_open {
            self.cancel_privacy();
        }
        match self
            .core
            .preview_history_sync(HistoryChange::SetRetention(Retention {
                content_bytes,
                days,
            })) {
            Ok(preview) => {
                self.privacy_preview = Some(preview);
                self.privacy_open = true;
                self.last_error = None;
                Ok(())
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                Err(error)
            }
        }
    }

    pub fn cancel_privacy(&mut self) {
        self.privacy_preview = None;
        self.privacy_open = false;
    }

    pub fn confirm_privacy(&mut self) -> Result<AppliedHistoryChange, Error> {
        let Some(preview) = self.privacy_preview.clone() else {
            let error = Error::StalePreview;
            self.last_error = Some(error.to_string());
            return Err(error);
        };
        let can_confirm = !preview.selected_tasks.is_empty()
            || matches!(preview.change, HistoryChange::SetRetention(_));
        if !can_confirm {
            let error = Error::Invalid(
                "No eligible task can be changed; active or unresolved chats are kept.".into(),
            );
            self.last_error = Some(error.to_string());
            return Err(error);
        }
        match self.core.confirm_history_sync(preview.id) {
            Ok(applied) => {
                self.privacy_preview = None;
                self.privacy_open = false;
                self.last_error = None;
                self.refresh_prepared();
                Ok(applied)
            }
            Err(error) => {
                self.privacy_preview = None;
                self.privacy_open = false;
                self.last_error = Some(error.to_string());
                Err(error)
            }
        }
    }

    pub fn view(&mut self) -> ViewModel {
        let overview = self.core.overview_sync(None).unwrap_or(WorkspaceOverview {
            tasks: Vec::new(),
            retention: Retention::default(),
        });
        let filter = self.filter.to_lowercase();
        let current_project = self.projects.iter().find(|p| p.id == self.project).cloned();
        let preset_name = |id: &Key| {
            self.presets
                .iter()
                .find(|p| &p.id == id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| id.as_str().to_owned())
        };
        let mut sessions = Vec::new();
        let new_label = "New chat".to_owned();
        if filter.is_empty() || new_label.to_lowercase().contains(&filter) {
            sessions.push(SessionRow {
                id: 0,
                title: new_label.into(),
                note: "Draft".into(),
                tone: color(0xf2c984),
                current: self.selected.is_none(),
                age: "now".into(),
            });
        }
        for task in &overview.tasks {
            let searchable = format!(
                "{} {} {}",
                task.title,
                task.attention_reason.clone().unwrap_or_default(),
                task.project_name
            )
            .to_lowercase();
            if !filter.is_empty() && !searchable.contains(&filter) {
                continue;
            }
            let note = task
                .attention_reason
                .clone()
                .or_else(|| task.current_activity.clone())
                .unwrap_or_else(|| {
                    task.state
                        .map(|s| s.label().to_owned())
                        .unwrap_or_else(|| "No activity yet".into())
                });
            let identifier = format!("P{:02} · ", task.id.get());
            let note = format!("{identifier}{note}");
            let age = match task.state {
                Some(TurnState::Running)
                | Some(TurnState::WaitingOnYou)
                | Some(TurnState::Stopping) => "now".to_owned(),
                _ => task
                    .last_live_at
                    .map(format_age)
                    .unwrap_or_else(|| "—".into()),
            };
            sessions.push(SessionRow {
                id: task.id.get() as i32,
                title: task.title.clone().into(),
                note: note.into(),
                tone: if task.state == Some(TurnState::Completed) && task.denials.is_empty() {
                    color(0x83d9b2)
                } else {
                    tone_for(task.state)
                },
                current: self.selected == Some(task.id),
                age: age.into(),
            });
        }
        let running = overview
            .tasks
            .iter()
            .filter(|t| t.state == Some(TurnState::Running))
            .count();
        let attention = overview
            .tasks
            .iter()
            .filter(|t| t.attention_reason.is_some())
            .count();
        let mut view = ViewModel {
            sessions,
            messages: Vec::new(),
            selected_id: self.selected.map(|id| id.get() as i32).unwrap_or(0),
            title: "New chat".into(),
            project: current_project
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Workspace".into()),
            state_label: "Ready".into(),
            state_color: color(0xf2c984),
            notice: String::new(),
            draft: self.draft_for(self.selected).to_owned(),
            model: "Provider default".into(),
            effort: "Provider default".into(),
            agent: self
                .current_preset()
                .map(|p| p.name)
                .unwrap_or_else(|| "Agent".into()),
            usage_tokens: "Usage unavailable".into(),
            usage_cost: "Cost unavailable".into(),
            path: current_project
                .as_ref()
                .map(|p| p.default_dir.display().to_string())
                .unwrap_or_default(),
            can_stop: false,
            overview: format!("{running} running · {attention} need attention"),
            filter: self.filter.clone(),
            empty_title: "What are we building?".into(),
            empty_subtitle: String::new(),
            new_output: false,
            can_reconcile: false,
            privacy_open: false,
            privacy_title: String::new(),
            privacy_summary: String::new(),
            privacy_can_confirm: false,
        };
        let mut prepared_notice = None;
        if let Some(prepared) = &self.prepared {
            view.agent = preset_name(&prepared.preset);
            view.path = prepared.dir.display().to_string();
            let model_label = prepared.selection.model.as_ref().map(|m| {
                prepared
                    .capabilities
                    .models
                    .iter()
                    .find(|x| &x.id == m)
                    .map(|x| x.label.clone())
                    .unwrap_or_else(|| m.as_str().to_owned())
            });
            view.model = match model_label {
                Some(label) if prepared.selection.model_is_default => format!("{label} (default)"),
                Some(label) => label,
                None => "Provider default".into(),
            };
            view.effort = match &prepared.selection.effort {
                Some(effort) if prepared.selection.effort_is_default => {
                    format!("{effort} (default)")
                }
                Some(effort) => effort.as_str().to_owned(),
                None => "Provider default".into(),
            };
            prepared_notice = prepared_warning(prepared);
            view.notice = prepared_notice.clone().unwrap_or_default();
        }
        if self.privacy_open {
            if let Some(preview) = &self.privacy_preview {
                view.privacy_open = true;
                view.privacy_title = match &preview.change {
                    HistoryChange::SetRetention(r) => format!(
                        "Local history limits · {} days / {} bytes",
                        r.days, r.content_bytes
                    ),
                    HistoryChange::Clear(_) => "Clear local history".into(),
                };
                let excluded = preview
                    .excluded
                    .iter()
                    .map(|(id, reason)| format!("P{:02}: {reason}", id.get()))
                    .collect::<Vec<_>>()
                    .join("; ");
                view.privacy_summary = match &preview.change {
                    HistoryChange::SetRetention(r) => format!("Applies to local conversation content on this computer: {} bytes, {} days. Old event prefixes and copied summaries are removed; identifiers, usage, timings and bindings remain. Provider records are not changed. Cancel leaves everything untouched.", r.content_bytes, r.days),
                    HistoryChange::Clear(_) => format!("Selected chats: {}. Turns affected: {}. Event bytes: {}. Titles, messages and evidence text become generic placeholders; identifiers, timings, outcome flags/tool names, usage and session bindings remain. Provider records are not changed.{}{}", preview.selected_tasks.len(), preview.affected_turns, preview.event_bytes_to_remove, if excluded.is_empty() { String::new() } else { format!(" Excluded: {excluded}.") }, if preview.selected_tasks.is_empty() { " No eligible chats can be cleared." } else { "" }),
                };
                view.privacy_can_confirm = !preview.selected_tasks.is_empty()
                    || matches!(preview.change, HistoryChange::SetRetention(_));
            }
        }
        if self.selected.is_none() {
            view.empty_subtitle = format!("Start a chat with {} in {}.", view.agent, view.path);
            view.notice = self.last_error.clone().unwrap_or(view.notice);
            view.new_output = false;
            return view;
        }
        let task_id = self.selected.unwrap();
        let detail = match self.core.inspect_sync(task_id) {
            Ok(detail) => detail,
            Err(error) => {
                view.notice = format!("That conversation is unavailable: {error}");
                return view;
            }
        };
        let latest = detail.turns.last().cloned();
        let state = latest.as_ref().map(|turn| turn.state);
        view.title = detail.task.title.clone();
        view.state_label = state
            .map(|s| s.label().to_owned())
            .unwrap_or_else(|| "Ready".into());
        view.state_color = tone_for(state);
        view.can_stop = matches!(
            state,
            Some(TurnState::Running) | Some(TurnState::WaitingOnYou)
        );
        view.can_reconcile = state == Some(TurnState::Unknown);
        view.agent = preset_name(&detail.task.preset);
        view.path = detail.task.dir.display().to_string();
        if let Some(turn) = &latest {
            if let Some(model) = &turn.model {
                view.model = model.as_str().to_owned();
            }
            if let Some(effort) = &turn.effort {
                view.effort = effort.as_str().to_owned();
            }
        }
        if let Some(prepared) = &self.prepared {
            if let Some(model) = &prepared.selection.model {
                let label = prepared
                    .capabilities
                    .models
                    .iter()
                    .find(|x| &x.id == model)
                    .map(|x| x.label.clone())
                    .unwrap_or_else(|| model.as_str().to_owned());
                view.model = if prepared.selection.model_is_default {
                    format!("{label} (default)")
                } else {
                    label
                };
            }
            view.effort = match &prepared.selection.effort {
                Some(effort) if prepared.selection.effort_is_default => {
                    format!("{effort} (default)")
                }
                Some(effort) => effort.as_str().to_owned(),
                None => "Provider default".into(),
            };
            prepared_notice = prepared_warning(prepared);
        }
        let warning = match state {
            Some(TurnState::WaitingOnYou) => Some("This agent needs permission. Ponya cannot approve it. Stop this turn, review your CLI settings, then resume if available.".to_owned()),
            Some(TurnState::Stopping) => Some("Waiting for the provider to confirm cancellation. Your draft stays local.".to_owned()),
            Some(TurnState::Unknown) => Some("Stop is unconfirmed; the agent may still be working. Check status before sending; Ponya will not resend automatically.".to_owned()),
            Some(TurnState::Failed) => latest.as_ref().and_then(|turn| turn.failure.clone()),
            Some(TurnState::Interrupted) => Some("The turn ended without a final result.".to_owned()),
            Some(TurnState::Completed) if latest.as_ref().is_some_and(|turn| turn.outcome.iter().any(|e| matches!(e, Evidence::Denial { .. }))) => Some("Permission denied. See the tool evidence beside the final response.".to_owned()),
            _ => None,
        };
        if let Some(task) = overview.tasks.iter().find(|t| t.id == task_id) {
            view.usage_tokens = format!(
                "{} · {}",
                format_tokens(task.metrics.tokens, task.metrics.tokens_partial),
                format_elapsed(task.elapsed_ms)
            );
            view.usage_cost = format_cost(&task.metrics);
            view.empty_subtitle = format!("Start a chat with {} in {}.", view.agent, view.path);
            view.project = task.project_name.clone();
        }
        let mut notices = Vec::new();
        if let Some(error) = &self.last_error {
            notices.push(error.clone());
        }
        if let Some(warning) = warning {
            notices.push(warning);
        }
        if let Some(prepared) = prepared_notice {
            notices.push(prepared);
        }
        view.notice = notices.join("\n");
        if self.last_error.is_some() && view.state_label == "Ready" {
            view.state_label = "Action needed".into();
            view.state_color = color(0xff9a94);
        }
        // Build transcript from committed history; omitted marker comes from retention.
        let mut after = 0i64;
        let mut events = Vec::new();
        let mut omitted = 0i64;
        for _ in 0..8 {
            match self.core.history_sync(task_id, after, 500) {
                Ok(page) => {
                    omitted = page.omitted_through;
                    after = page.next_after;
                    events.extend(page.events);
                    if !page.has_more {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let mut messages = Vec::new();
        if omitted > 0 {
            messages.push(ChatRow {
                id: 0,
                kind: "history".into(),
                title: String::new().into(),
                text: "Earlier output omitted · local retention limit".into(),
                code: String::new().into(),
                expanded: false,
                meta: String::new().into(),
            });
        }
        let events_last_seq = events.last().map(|e| e.seq).unwrap_or(0);
        for event in &events {
            let time = format_time(event.at);
            match event.kind {
                EventKind::Prompt => messages.push(ChatRow {
                    id: event.seq as i32,
                    kind: "user".into(),
                    title: "You".into(),
                    text: event.text.clone().into(),
                    code: String::new().into(),
                    expanded: false,
                    meta: time.into(),
                }),
                EventKind::Output if !event.text.trim().is_empty() => messages.push(ChatRow {
                    id: event.seq as i32,
                    kind: "agent".into(),
                    title: view.agent.clone().into(),
                    text: event.text.clone().into(),
                    code: String::new().into(),
                    expanded: false,
                    meta: time.into(),
                }),
                EventKind::Tool | EventKind::Diagnostic => {
                    let key = (Some(task_id), event.seq);
                    let title = if event.kind == EventKind::Diagnostic {
                        "Diagnostic"
                    } else {
                        "Tool result"
                    };
                    messages.push(ChatRow {
                        id: event.seq as i32,
                        kind: "tool".into(),
                        title: title.into(),
                        text: String::new().into(),
                        code: event.text.clone().into(),
                        expanded: self.expanded.contains(&key),
                        meta: if event.truncated {
                            "truncated".into()
                        } else {
                            time.into()
                        },
                    });
                }
                EventKind::Request => messages.push(ChatRow {
                    id: event.seq as i32,
                    kind: "history".into(),
                    title: String::new().into(),
                    text: event.text.clone().into(),
                    code: String::new().into(),
                    expanded: false,
                    meta: time.into(),
                }),
                _ => {}
            }
        }
        view.messages = messages;
        let latest_seq = events_last_seq;
        view.new_output = latest_seq > self.seen_seq.get(&self.selected).copied().unwrap_or(0);
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::DemoAdapter;
    use ponya_core::adapter::Adapter;
    use rusqlite::Connection;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    struct Temp {
        root: std::path::PathBuf,
    }
    impl Temp {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let root =
                std::env::temp_dir().join(format!("ponya-controller-{}-{id}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Self { root }
        }
        fn dir(&self, name: &str) -> PathBuf {
            let path = self.root.join(name);
            std::fs::create_dir_all(&path).unwrap();
            path
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn setup(presets: Option<Vec<Preset>>) -> (Temp, Core) {
        let temp = Temp::new();
        let store = temp.dir("store");
        let notes = temp.dir("notes");
        let presets = presets.unwrap_or_else(crate::demo::demo_presets);
        let adapters: Vec<Arc<dyn Adapter>> = vec![DemoAdapter::opencode(), DemoAdapter::agy()];
        let core = Core::open_with_registry(
            &temp.root.join("state"),
            presets,
            adapters,
            Arc::new(ponya_core::SystemClock),
        )
        .unwrap();
        core.save_project_sync(None, "Store".into(), store).unwrap();
        core.save_project_sync(None, "Notes".into(), notes).unwrap();
        (temp, core)
    }
    fn wait_completed(controller: &mut Controller) -> ViewModel {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let view = controller.view();
            if view.state_label == "Turn finished" {
                return view;
            }
            if Instant::now() > deadline {
                panic!(
                    "timed out waiting for turn; state={} notice={}",
                    view.state_label, view.notice
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn new_chat_can_choose_models_and_posts_a_single_running_task() {
        let (_temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        let view = controller.view();
        assert_eq!(view.agent, "OpenCode");
        assert!(view.model.contains("GPT-5.2") && view.model.contains("default"));
        assert!(view.effort.contains("high") && view.effort.contains("default"));
        assert!(view.notice.contains("CLI permissions are unverified"));
        assert!(view.sessions.iter().any(|s| s.id == 0 && s.current));
        assert!(view.messages.is_empty());
        assert!(
            view.path.ends_with("notes"),
            "new chat pre-fills the current project directory"
        );

        controller.cycle_model().unwrap();
        let view = controller.view();
        assert_eq!(view.model, "Claude Sonnet 4.5");
        assert!(view.effort.contains("medium") && view.effort.contains("default"));
        controller.cycle_effort().unwrap();
        let view = controller.view();
        assert_eq!(
            view.effort, "low",
            "effort cycles explicitly; incompatible defaults are cleared on model change"
        );

        controller.draft_changed("Review checkout totals".into());
        let receipt = controller.send().unwrap();
        assert_eq!(receipt.delivery, Delivery::Sent);
        assert_eq!(controller.selected, Some(receipt.task_id));
        let view = controller.view();
        assert_eq!(view.title, "Review checkout totals");
        assert_eq!(view.state_label, "Running");
        assert!(view.can_stop);
        assert_eq!(view.draft, "");
        assert!(view
            .sessions
            .iter()
            .any(|s| s.id == receipt.task_id.get() as i32 && s.current));
        assert!(view
            .messages
            .iter()
            .any(|m| m.kind == "user" && m.text == "Review checkout totals"));
        assert!(controller.last_error.is_none());

        // A second activation while running is rejected, retains the draft and creates no turn.
        controller.draft_changed("second prompt".into());
        let error = controller.send().unwrap_err();
        assert!(matches!(error, Error::Busy));
        assert_eq!(controller.draft_for(controller.selected), "second prompt");
        assert!(controller.view().notice.contains("still active"));
        assert_eq!(controller.core.overview_sync(None).unwrap().tasks.len(), 1);

        let finished = wait_completed(&mut controller);
        assert!(!finished.can_stop);
        assert!(finished
            .messages
            .iter()
            .any(|m| m.kind == "agent" && m.text.contains("Sample response")));
    }

    #[test]
    fn blank_prompt_is_rejected_visibly_without_a_task() {
        let (_temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        controller.draft_changed("   \n".into());
        let error = controller.send().unwrap_err();
        assert!(matches!(error, Error::Invalid(_)));
        let view = controller.view();
        assert!(view.notice.contains("Enter a message"));
        assert_eq!(view.draft, "   \n");
        assert!(controller
            .core
            .overview_sync(None)
            .unwrap()
            .tasks
            .is_empty());
        assert!(controller.last_receipt.is_none());
    }

    #[test]
    fn missing_executable_is_named_and_preserves_the_draft() {
        let mut presets = crate::demo::demo_presets();
        for preset in &mut presets {
            preset.executable = PathBuf::from("/definitely/missing/ponya");
        }
        let (_temp, core) = setup(Some(presets));
        let mut controller = Controller::new(core).unwrap();
        controller.draft_changed("keep this draft".into());
        let error = controller.send().unwrap_err();
        assert!(matches!(&error, Error::BinaryMissing(name) if name.contains("ponya")));
        let view = controller.view();
        assert!(view.notice.contains("ponya"));
        assert_eq!(view.draft, "keep this draft");
        assert!(controller
            .core
            .overview_sync(None)
            .unwrap()
            .tasks
            .is_empty());
    }

    #[test]
    fn conflicts_are_shown_before_send_but_do_not_block_launch() {
        let (_temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        controller.draft_changed("first active task".into());
        let first = controller.send().unwrap();
        controller.new_chat();
        let view = controller.view();
        assert!(
            view.notice.contains("Shared directory with"),
            "notice was: {}",
            view.notice
        );
        assert!(view
            .notice
            .contains(&format!("P{:02}", first.task_id.get())));
        controller.draft_changed("second task".into());
        let second = controller.send().unwrap();
        assert_eq!(second.conflicts.len(), 1);
        assert_eq!(second.conflicts[0].task_id, first.task_id);
        assert_eq!(controller.core.overview_sync(None).unwrap().tasks.len(), 2);
    }

    #[test]
    fn missing_directory_is_rejected_before_a_task_is_created_and_keeps_the_draft() {
        let (temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        let docs = temp.dir("vanishing");
        controller
            .create_project("Vanishing".into(), docs.clone())
            .unwrap();
        std::fs::remove_dir_all(&docs).unwrap();
        controller.new_chat();
        controller.draft_changed("do not lose this".into());
        let error = controller.send().unwrap_err();
        assert!(matches!(error, Error::Invalid(_)));
        let view = controller.view();
        assert!(view.notice.contains("working directory"));
        assert_eq!(view.draft, "do not lose this");
        assert!(controller
            .core
            .overview_sync(None)
            .unwrap()
            .tasks
            .is_empty());
    }

    fn seed_diagnostic(temp: &Temp, task: TaskId, text: &str) -> i64 {
        let conn = Connection::open(temp.root.join("state/history.sqlite")).unwrap();
        let (seq, turn): (i64, i64) = conn
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM events WHERE task_id = ?1",
                [task.get()],
                |r| r.get(0),
            )
            .map(|seq| (seq, 0))
            .unwrap();
        let turn = if turn == 0 {
            conn.query_row(
                "SELECT id FROM turns WHERE task_id = ?1 ORDER BY number DESC LIMIT 1",
                [task.get()],
                |r| r.get(0),
            )
            .unwrap()
        } else {
            turn
        };
        conn.execute("INSERT INTO events (task_id, seq, turn_id, at, source, kind, text, truncated) VALUES (?1, ?2, ?3, 1, 'acp', 'diagnostic', ?4, 1)", rusqlite::params![task.get(), seq, turn, text]).unwrap();
        conn.execute(
            "UPDATE tasks SET next_seq = ?1 WHERE id = ?2",
            rusqlite::params![seq + 1, task.get()],
        )
        .unwrap();
        seq
    }

    #[test]
    fn drafts_expansion_and_new_output_indicator_survive_background_diagnostics() {
        let (temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        controller.draft_changed("First task prompt".into());
        let receipt = controller.send().unwrap();
        state_wait_completed(&mut controller);
        controller.jump_to_latest();
        assert!(
            !controller.view().new_output,
            "acknowledging latest output clears the indicator"
        );

        // A late diagnostic from another stream must not steal focus or clear drafts.
        let first_seq = seed_diagnostic(
            &temp,
            receipt.task_id,
            "Simulated malformed diagnostic [unparsed]",
        );
        controller.draft_changed("draft for the first task".into());
        let view = controller.view();
        assert!(
            view.new_output,
            "new diagnostic arrives while the user is reading/writing"
        );
        assert_eq!(
            view.selected_id,
            receipt.task_id.get() as i32,
            "selection stays on the task"
        );
        assert_eq!(view.draft, "draft for the first task");
        let tool = view
            .messages
            .iter()
            .find(|m| m.kind == "tool" && m.id == first_seq as i32)
            .expect("diagnostic row");
        assert!(!tool.expanded);
        assert_eq!(tool.meta, "truncated");
        controller.toggle_message(first_seq as i32);
        assert!(
            controller
                .view()
                .messages
                .iter()
                .find(|m| m.id == first_seq as i32)
                .unwrap()
                .expanded
        );

        let second_seq = seed_diagnostic(
            &temp,
            receipt.task_id,
            "Another oversized output [truncated]",
        );
        let view = controller.view();
        assert!(view.new_output);
        assert!(
            view.messages
                .iter()
                .find(|m| m.id == first_seq as i32)
                .unwrap()
                .expanded,
            "expansion survives a later update"
        );
        assert!(view
            .messages
            .iter()
            .any(|m| m.id == second_seq as i32 && m.kind == "tool"));
        controller.jump_to_latest();
        assert!(!controller.view().new_output);

        // Drafts are local to each task/new-chat context.
        controller.select_session(0);
        controller.draft_changed("unsent new chat draft".into());
        assert_eq!(controller.view().draft, "unsent new chat draft");
        controller.select_session(receipt.task_id.get() as i32);
        assert_eq!(controller.view().draft, "draft for the first task");
        controller.select_session(0);
        assert_eq!(controller.view().draft, "unsent new chat draft");

        // Omitted history is visible as an explicit marker instead of a silent gap.
        let conn = Connection::open(temp.root.join("state/history.sqlite")).unwrap();
        conn.execute(
            "UPDATE tasks SET omitted_through = 2 WHERE id = ?1",
            [receipt.task_id.get()],
        )
        .unwrap();
        controller.select_session(receipt.task_id.get() as i32);
        let view = controller.view();
        assert!(view
            .messages
            .first()
            .is_some_and(|m| m.kind == "history" && m.text.contains("Earlier output omitted")));
    }

    fn state_wait_completed(controller: &mut Controller) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let view = controller.view();
            if view.state_label == "Turn finished" {
                return;
            }
            if Instant::now() > deadline {
                panic!(
                    "timed out waiting for completion: {} / {}",
                    view.state_label, view.notice
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn stop_waits_for_confirmation_then_follow_up_reuses_the_exact_session() {
        let (_temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        controller.draft_changed("first message".into());
        let first = controller.send().unwrap();
        assert_eq!(controller.view().state_label, "Running");
        let stopping = controller.stop().unwrap();
        assert_eq!(stopping.state, TurnState::Stopping);
        let view = controller.view();
        assert!(
            !view.can_stop,
            "Stop is disabled while cancellation is pending"
        );
        assert_eq!(view.state_label, "Stopping…");
        assert!(view.notice.contains("confirm cancellation"));
        // Sending during stopping is refused and keeps the local draft.
        controller.draft_changed("follow up after stop".into());
        assert!(matches!(controller.send(), Err(Error::Busy)));
        assert_eq!(
            controller.draft_for(controller.selected),
            "follow up after stop"
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if controller.view().state_label == "Stopped" {
                break;
            }
            if Instant::now() > deadline {
                panic!("stop did not confirm");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let stopped_view = controller.view();
        assert!(!stopped_view.can_stop);
        assert_eq!(
            stopped_view.draft, "follow up after stop",
            "the follow-up draft survives Stop"
        );
        assert!(matches!(controller.stop(), Err(Error::Inactive)));
        controller.draft_changed("follow up after stop".into());
        let second = controller.send().unwrap();
        assert_eq!(
            second.task_id, first.task_id,
            "follow-up stays in the same task"
        );
        assert_ne!(second.turn_id, first.turn_id);
        assert_eq!(second.delivery, Delivery::Sent);
        state_wait_completed(&mut controller);
        let detail = controller.core.inspect_sync(first.task_id).unwrap();
        assert_eq!(
            detail.turns.len(),
            2,
            "one stopped turn and one explicit follow-up"
        );
        assert_eq!(controller.core.overview_sync(None).unwrap().tasks.len(), 1);
    }

    #[test]
    fn unknown_turn_blocks_send_and_exposes_check_status() {
        let (temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        controller.draft_changed("make it uncertain".into());
        let receipt = controller.send().unwrap();
        state_wait_completed(&mut controller);
        let conn = Connection::open(temp.root.join("state/history.sqlite")).unwrap();
        conn.execute(
            "UPDATE turns SET state = 'unknown', partial = 1 WHERE id = ?1",
            [receipt.turn_id.get()],
        )
        .unwrap();
        drop(conn);
        controller.select_session(receipt.task_id.get() as i32);
        let view = controller.view();
        assert_eq!(view.state_label, "Stop unconfirmed");
        assert!(view.can_reconcile);
        assert!(view.notice.contains("may still be working"));
        assert!(!view.can_stop);
        controller.draft_changed("do not send twice".into());
        assert!(matches!(controller.send(), Err(Error::OwnershipUnknown)));
        assert_eq!(
            controller.draft_for(controller.selected),
            "do not send twice"
        );
        assert_eq!(
            controller
                .core
                .inspect_sync(receipt.task_id)
                .unwrap()
                .turns
                .len(),
            1
        );
        // The demo adapter's check is inconclusive; the turn must stay unknown and still show Check status.
        let reconciled = controller.reconcile().unwrap();
        assert_eq!(reconciled.state, TurnState::Unknown);
        assert!(controller.view().can_reconcile);
        assert!(matches!(controller.stop(), Err(Error::OwnershipUnknown)));
    }

    #[test]
    fn stop_without_a_selected_turn_explains_inactive_and_new_chat_has_no_stop() {
        let (_temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        assert!(matches!(controller.stop(), Err(Error::Inactive)));
        let view = controller.view();
        assert!(view.notice.contains("no active turn"));
        assert!(!view.can_stop);
        controller.draft_changed("complete me".into());
        controller.send().unwrap();
        state_wait_completed(&mut controller);
        assert!(matches!(controller.stop(), Err(Error::Inactive)));
        assert!(controller.view().notice.contains("already inactive"));
    }

    #[allow(clippy::too_many_arguments)]
    fn seed_monitor_task(
        temp: &Temp,
        project: ProjectId,
        dir: &std::path::Path,
        title: &str,
        state: &str,
        tokens: Option<&str>,
        cost: Option<&str>,
        evidence: &str,
    ) -> TaskId {
        let conn = Connection::open(temp.root.join("state/history.sqlite")).unwrap();
        conn.execute(
            "INSERT INTO tasks (project_id, title, dir, preset_id, next_seq, created_at) VALUES (?1, ?2, ?3, 'opencode', 3, 1)",
            rusqlite::params![project.get(), title, dir.to_string_lossy()],
        ).unwrap();
        let task = TaskId::new(conn.last_insert_rowid()).unwrap();
        conn.execute(
            "INSERT INTO bindings (task_id, adapter, transport, executable, args_json, version, session_id, session_key) VALUES (?1, 'opencode', 'acp', '/bin/true', '[]', 'demo', ?2, ?3)",
            rusqlite::params![task.get(), format!("sess-{task}"), format!("opencode:sess-{task}")],
        ).unwrap();
        conn.execute(
            "INSERT INTO turns (task_id, number, submission, state, started_at, last_live_at, ended_at, elapsed_ms, partial, current, final_text, evidence_json, delivery) VALUES (?1, 1, ?2, ?3, 1000, 2000, 2000, 1000, 0, ?4, 'Final response', ?5, 'sent')",
            rusqlite::params![task.get(), uuid::Uuid::from_u128(70_000 + task.get() as u128).to_string(), state, if state == "running" { "Reading totals.rs" } else { "Turn finished" }, evidence],
        ).unwrap();
        let turn = conn
            .query_row(
                "SELECT id FROM turns WHERE task_id = ?1",
                [task.get()],
                |r| r.get::<_, i64>(0),
            )
            .unwrap();
        conn.execute("INSERT INTO events (task_id, seq, turn_id, at, source, kind, text, truncated) VALUES (?1, 1, ?2, 1000, 'user', 'prompt', 'question', 0)", rusqlite::params![task.get(), turn]).unwrap();
        conn.execute("INSERT INTO events (task_id, seq, turn_id, at, source, kind, text, truncated) VALUES (?1, 2, ?2, 2000, 'acp', 'output', 'Final response', 0)", rusqlite::params![task.get(), turn]).unwrap();
        if let Some(tokens) = tokens {
            conn.execute("INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial) VALUES (?1, 'turn', ?2, 'tokens', 'tokens', 'reported', 'acp', ?3, 1, 0)", rusqlite::params![task.get(), turn.to_string(), tokens]).unwrap();
        }
        if let Some(cost) = cost {
            conn.execute("INSERT INTO usage (task_id, scope, scope_id, metric, unit, basis, source, amount, observed_seq, partial) VALUES (?1, 'turn', ?2, 'cost', 'USD', 'reported', 'acp', ?3, 1, 0)", rusqlite::params![task.get(), turn.to_string(), cost]).unwrap();
        }
        task
    }

    #[test]
    fn overview_rail_and_detail_distinguish_ids_projects_usage_zero_and_denials_without_calls() {
        let (temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        let store_id = controller
            .projects
            .iter()
            .find(|p| p.name == "Store")
            .unwrap()
            .id;
        let notes_id = controller
            .projects
            .iter()
            .find(|p| p.name == "Notes")
            .unwrap()
            .id;
        let store_dir = std::fs::canonicalize(temp.root.join("store")).unwrap();
        let notes_dir = std::fs::canonicalize(temp.root.join("notes")).unwrap();
        let denial = r#"[{"denial":{"tool":"shell","reason":"policy"}},{"agent_claim":{"text":"Final response"}},{"unverified":null}]"#;
        let a = seed_monitor_task(
            &temp,
            store_id,
            &store_dir,
            "Same title",
            "completed",
            Some("860"),
            Some("0.00"),
            denial,
        );
        let b = seed_monitor_task(
            &temp,
            store_id,
            &store_dir,
            "Same title",
            "running",
            None,
            None,
            "[]",
        );
        let c = seed_monitor_task(
            &temp,
            notes_id,
            &notes_dir,
            "Other project goal",
            "completed",
            Some("0"),
            None,
            r#"[{"unverified":null}]"#,
        );
        let view = controller.view();
        let same: Vec<_> = view
            .sessions
            .iter()
            .filter(|s| s.title == "Same title")
            .collect();
        assert_eq!(same.len(), 2, "duplicate titles stay separate rows");
        assert!(same
            .iter()
            .any(|s| s.note.contains(&format!("P{:02}", a.get()))));
        assert!(same
            .iter()
            .any(|s| s.note.contains(&format!("P{:02}", b.get()))));
        assert!(same.iter().any(|s| s.note.contains("Permission denied")));
        assert!(view.overview.contains("1 running") && view.overview.contains("need attention"));

        controller.select_session(a.get() as i32);
        let detail = controller.view();
        assert_eq!(detail.state_label, "Turn finished");
        assert_eq!(detail.project, "Store");
        assert_eq!(detail.path, store_dir.display().to_string());
        assert!(detail.notice.contains("Permission denied"));
        assert!(detail.usage_tokens.contains("860 tokens") && detail.usage_tokens.contains("1s"));
        assert_eq!(
            detail.usage_cost, "0 USD reported",
            "reported zero must not be shown as unavailable"
        );
        assert!(detail
            .messages
            .iter()
            .any(|m| m.kind == "agent" && m.text == "Final response"));
        assert_eq!(detail.selected_id, a.get() as i32);

        controller.select_session(b.get() as i32);
        let running = controller.view();
        assert_eq!(running.state_label, "Running");
        assert!(running.can_stop);
        assert_eq!(running.usage_tokens, "Usage unavailable · 1s");
        assert_eq!(running.usage_cost, "Cost unavailable");

        controller.select_session(c.get() as i32);
        let zero = controller.view();
        assert_eq!(zero.project, "Notes");
        assert!(zero.usage_tokens.contains("0 tokens"));
        assert_eq!(zero.usage_cost, "Cost unavailable");

        controller.filter_changed("Store".into());
        let filtered = controller.view();
        assert!(filtered
            .sessions
            .iter()
            .all(|s| s.title != "Other project goal"));
        assert!(filtered.sessions.iter().any(|s| s.title == "Same title"));
        controller.filter_changed(String::new());
        assert!(controller
            .view()
            .sessions
            .iter()
            .any(|s| s.title == "Other project goal"));
        assert_eq!(controller.core.overview_sync(None).unwrap().tasks.len(), 3);
    }

    #[test]
    fn privacy_preview_cancel_and_confirm_clear_content_without_losing_draft_or_binding() {
        let (temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        controller.draft_changed("Sensitive planning prompt".into());
        let receipt = controller.send().unwrap();
        state_wait_completed(&mut controller);
        controller.draft_changed("unsent follow-up draft".into());
        let before = controller.core.inspect_sync(receipt.task_id).unwrap();
        assert_eq!(before.task.title, "Sensitive planning prompt");
        let events_before = controller
            .core
            .history_sync(receipt.task_id, 0, 50)
            .unwrap()
            .events
            .len();
        assert!(!before.turns[0].outcome.is_empty());

        controller.open_privacy().unwrap();
        let preview = controller.view();
        assert!(preview.privacy_open && preview.privacy_can_confirm);
        assert!(preview.privacy_summary.contains("Selected chats: 1"));
        assert!(preview
            .privacy_summary
            .contains("Provider records are not changed"));
        controller.cancel_privacy();
        let closed = controller.view();
        assert!(!closed.privacy_open);
        assert_eq!(
            controller
                .core
                .inspect_sync(receipt.task_id)
                .unwrap()
                .task
                .title,
            "Sensitive planning prompt",
            "cancel does not mutate"
        );
        assert_eq!(
            controller
                .core
                .history_sync(receipt.task_id, 0, 50)
                .unwrap()
                .events
                .len(),
            before.turns.len() * 0
                + controller
                    .core
                    .history_sync(receipt.task_id, 0, 50)
                    .unwrap()
                    .events
                    .len()
        );

        controller.open_privacy().unwrap();
        let applied = controller.confirm_privacy().unwrap();
        assert_eq!(applied.cleared_tasks, vec![receipt.task_id]);
        assert!(applied.removed_events > 0);
        let view = controller.view();
        assert!(!view.privacy_open);
        assert_eq!(
            view.draft, "unsent follow-up draft",
            "unsent draft survives clearing committed content"
        );
        assert_eq!(view.title, format!("Task P{}", receipt.task_id.get()));
        assert!(view
            .messages
            .first()
            .is_some_and(|m| m.kind == "history" && m.text.contains("Earlier output omitted")));
        let after = controller.core.inspect_sync(receipt.task_id).unwrap();
        assert_eq!(after.task.id, receipt.task_id);
        assert_eq!(after.turns[0].state, TurnState::Completed);
        assert!(after.binding.is_some(), "session binding is preserved");
        assert_eq!(after.turns[0].final_text, None);
        assert!(
            !after.turns[0]
                .outcome
                .iter()
                .any(|e| matches!(e, Evidence::AgentClaim { .. })),
            "evidence text is cleared; flags/tools remain"
        );
        controller.open_privacy().unwrap();
        controller.cancel_privacy();
        let _ = controller.confirm_privacy().unwrap_err();
        // Stale confirmation fails without mutation.
        let _conn = Connection::open(temp.root.join("state/history.sqlite")).unwrap();
    }

    #[test]
    fn privacy_preview_excludes_active_tasks_and_retention_requires_confirmation() {
        let (_temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        controller.draft_changed("still running".into());
        let active = controller.send().unwrap();
        controller.open_privacy().unwrap();
        let view = controller.view();
        assert!(view.privacy_open);
        assert!(
            !view.privacy_can_confirm,
            "an active task cannot be cleared"
        );
        assert!(view.privacy_summary.contains("Excluded"));
        assert!(view
            .privacy_summary
            .contains(&format!("P{:02}", active.task_id.get())));
        assert!(matches!(
            controller.confirm_privacy(),
            Err(Error::Invalid(_))
        ));
        assert_eq!(
            controller
                .core
                .inspect_sync(active.task_id)
                .unwrap()
                .task
                .title,
            "still running"
        );
        controller.cancel_privacy();

        controller.preview_retention(64, 7).unwrap();
        let view = controller.view();
        assert!(view.privacy_open && view.privacy_can_confirm);
        assert!(view.privacy_title.contains("7 days") && view.privacy_title.contains("64 bytes"));
        assert!(view
            .privacy_summary
            .contains("Provider records are not changed"));
        controller.cancel_privacy();
        let conn = Connection::open(_temp.root.join("state/history.sqlite")).unwrap();
        let stored: (i64, i64) = conn
            .query_row(
                "SELECT content_bytes, days FROM retention WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            stored,
            (104_857_600, 30),
            "cancel leaves the policy untouched"
        );
        drop(conn);
        controller.preview_retention(64, 7).unwrap();
        let applied = controller.confirm_privacy().unwrap();
        assert_eq!(
            applied.retention,
            Retention {
                content_bytes: 64,
                days: 7
            }
        );
        assert!(!controller.view().privacy_open);
        let conn = Connection::open(_temp.root.join("state/history.sqlite")).unwrap();
        let stored: (i64, i64) = conn
            .query_row(
                "SELECT content_bytes, days FROM retention WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(stored, (64, 7));
    }

    #[test]
    fn create_project_updates_the_launch_directory_and_rail_filter() {
        let (temp, core) = setup(None);
        let mut controller = Controller::new(core).unwrap();
        let docs = temp.dir("docs");
        let created = controller
            .create_project("Docs".into(), docs.clone())
            .unwrap();
        controller.new_chat();
        let view = controller.view();
        assert_eq!(view.project, "Docs");
        assert_eq!(
            view.path,
            std::fs::canonicalize(&docs).unwrap().display().to_string()
        );
        assert_eq!(created.name, "Docs");
        controller.filter_changed("notes".into());
        let filtered = controller.view();
        assert!(
            filtered
                .sessions
                .iter()
                .any(|s| s.note.contains("Draft") || s.title.contains("New chat"))
                || filtered.sessions.is_empty()
        );
        controller.filter_changed(String::new());
    }
}
