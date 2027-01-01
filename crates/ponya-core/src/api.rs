//! Internal core API. The desktop imports these types; provider errors stay
//! inside adapters and are translated to the broad, safe variants below.

use crate::model::{
    AppliedHistoryChange, Event, HistoryChange, HistoryPage, HistoryPreview, PreparedLaunch,
    PresetList, Project, ProjectId, Selection, SendReceipt, TaskDetail, TaskId, TaskSummary, Turn,
    TurnId, WorkspaceOverview,
};
use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::mpsc::Receiver;

/// A future returned by the core API. The desktop can poll it from its event
/// loop or run it on a worker; provider I/O never belongs on the render thread.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Store(String),
    Invalid(String),
    Missing,
    AlreadyOpen,
    Config(String),
    BadPreset(String),
    BinaryMissing(String),
    SignInRequired(String),
    UnsupportedTransport(String),
    StaleSelection(String),
    StaleTurn,
    Busy,
    OwnershipUnknown,
    ResumeUnavailable(String),
    SetupFailed(String),
    Duplicate(String),
    Inactive,
    Stopping,
    Conflict,
    StalePreview,
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Store(_) => "store",
            Self::Invalid(_) => "invalid",
            Self::Missing => "missing",
            Self::AlreadyOpen => "already_open",
            Self::Config(_) => "config",
            Self::BadPreset(_) => "bad_preset",
            Self::BinaryMissing(_) => "binary_missing",
            Self::SignInRequired(_) => "sign_in_required",
            Self::UnsupportedTransport(_) => "unsupported_transport",
            Self::StaleSelection(_) => "stale_selection",
            Self::StaleTurn => "stale_turn",
            Self::Busy => "busy",
            Self::OwnershipUnknown => "ownership_unknown",
            Self::ResumeUnavailable(_) => "resume_unavailable",
            Self::SetupFailed(_) => "setup_failed",
            Self::Duplicate(_) => "duplicate",
            Self::Inactive => "inactive",
            Self::Stopping => "stopping",
            Self::Conflict => "conflict",
            Self::StalePreview => "stale_preview",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(message) => {
                write!(f, "local history could not be read or written: {message}")
            }
            Self::Invalid(message) => write!(f, "{message}"),
            Self::Missing => write!(f, "the requested item no longer exists"),
            Self::AlreadyOpen => write!(f, "another Ponya window already owns this history"),
            Self::Config(message) => write!(f, "configuration could not be loaded: {message}"),
            Self::BadPreset(message) => write!(f, "this preset is not supported: {message}"),
            Self::BinaryMissing(binary) => write!(f, "The {binary} executable could not be found."),
            Self::SignInRequired(provider) => {
                write!(f, "Sign in to {provider} in your terminal, then try again.")
            }
            Self::UnsupportedTransport(message) => write!(f, "{message}"),
            Self::StaleSelection(message) => write!(f, "{message}"),
            Self::StaleTurn => write!(
                f,
                "that turn has already changed; inspect the conversation again"
            ),
            Self::Busy => write!(f, "this task already has an active or unresolved turn"),
            Self::OwnershipUnknown => write!(f, "Ponya cannot verify that this turn is still live"),
            Self::ResumeUnavailable(message) => {
                write!(f, "this conversation cannot be resumed: {message}")
            }
            Self::SetupFailed(message) => write!(f, "the agent did not finish setup: {message}"),
            Self::Duplicate(message) => write!(f, "{message}"),
            Self::Inactive => write!(f, "this turn is already inactive"),
            Self::Stopping => write!(f, "this turn is already stopping"),
            Self::Conflict => write!(f, "local state changed; review it and try again"),
            Self::StalePreview => {
                write!(f, "the history preview changed or expired; review it again")
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(_error: rusqlite::Error) -> Self {
        Self::Store("database operation failed".into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    New {
        project: ProjectId,
        preset: crate::model::Key,
        dir: Option<PathBuf>,
        title: Option<String>,
    },
    Resume {
        task: TaskId,
        previous: TurnId,
    },
}

#[derive(Debug, Clone)]
pub enum CoreEvent {
    TaskChanged(TaskId),
    Event(Event),
    HistoryChanged { task_ids: Vec<TaskId> },
    Resync,
}

pub struct Subscription {
    pub receiver: Receiver<CoreEvent>,
    pub omitted: BTreeMap<TaskId, i64>,
}

/// The internal asynchronous API described in the specification. `Core`
/// implements it; tests and desktop code talk only to this seam.
pub trait CoreApi: Send + Sync {
    fn open(state_dir: PathBuf) -> BoxFuture<'static, Result<Self, Error>>
    where
        Self: Sized;

    fn projects(&self) -> BoxFuture<'_, Result<Vec<Project>, Error>>;
    fn save_project(
        &self,
        id: Option<ProjectId>,
        name: String,
        dir: PathBuf,
    ) -> BoxFuture<'_, Result<Project, Error>>;
    fn presets(&self) -> BoxFuture<'_, Result<PresetList, Error>>;
    fn prepare(
        &self,
        target: Target,
        selection: Selection,
    ) -> BoxFuture<'_, Result<PreparedLaunch, Error>>;
    fn send(
        &self,
        submission: uuid::Uuid,
        target: Target,
        selection: Selection,
        prompt: String,
    ) -> BoxFuture<'_, Result<SendReceipt, Error>>;
    fn receipt(&self, submission: uuid::Uuid) -> BoxFuture<'_, Result<SendReceipt, Error>>;
    fn overview(
        &self,
        project: Option<ProjectId>,
    ) -> BoxFuture<'_, Result<WorkspaceOverview, Error>>;
    fn inspect(&self, task: TaskId) -> BoxFuture<'_, Result<TaskDetail, Error>>;
    fn history(
        &self,
        task: TaskId,
        after: i64,
        limit: u16,
    ) -> BoxFuture<'_, Result<HistoryPage, Error>>;
    fn subscribe(
        &self,
        task: Option<TaskId>,
        after: BTreeMap<TaskId, i64>,
    ) -> BoxFuture<'_, Result<Subscription, Error>>;
    fn stop(&self, task: TaskId, turn: TurnId) -> BoxFuture<'_, Result<Turn, Error>>;
    fn reconcile(&self, task: TaskId, turn: TurnId) -> BoxFuture<'_, Result<Turn, Error>>;
    fn preview_history(
        &self,
        change: HistoryChange,
    ) -> BoxFuture<'_, Result<HistoryPreview, Error>>;
    fn confirm_history(
        &self,
        preview: uuid::Uuid,
    ) -> BoxFuture<'_, Result<AppliedHistoryChange, Error>>;
}

/// A read-only helper used by overview-style callers.
pub fn summarize(tasks: Vec<TaskSummary>) -> usize {
    tasks.len()
}
