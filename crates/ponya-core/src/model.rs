//! Shared domain types for Ponya. Every layer imports these definitions.

use serde::de::Error as DeError;
use serde::{Deserialize, Deserializer, Serialize};
use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use uuid::Uuid;

mod os_args {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    pub fn serialize<S: Serializer>(args: &[OsString], serializer: S) -> Result<S::Ok, S::Error> {
        let bytes: Vec<&[u8]> = args.iter().map(|a| a.as_bytes()).collect();
        bytes.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<OsString>, D::Error> {
        let bytes = Vec::<Vec<u8>>::deserialize(deserializer)?;
        Ok(bytes.into_iter().map(OsString::from_vec).collect())
    }
}

/// Persist literal process arguments as JSON arrays of bytes so non-UTF-8
/// values survive exactly as passed to the operating system.
pub fn encode_args(args: &[OsString]) -> String {
    let bytes: Vec<&[u8]> = args
        .iter()
        .map(|arg| {
            use std::os::unix::ffi::OsStrExt;
            arg.as_bytes()
        })
        .collect();
    serde_json::to_string(&bytes).unwrap_or_else(|_| "[]".into())
}

pub fn decode_args(encoded: &str) -> Result<Vec<OsString>, serde_json::Error> {
    use std::os::unix::ffi::OsStringExt;
    let bytes = serde_json::from_str::<Vec<Vec<u8>>>(encoded)?;
    Ok(bytes.into_iter().map(OsString::from_vec).collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    InvalidId(&'static str),
    InvalidKey(String),
    InvalidDecimal(String),
    InvalidField(&'static str),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(kind) => write!(f, "invalid {kind}"),
            Self::InvalidKey(value) => write!(f, "invalid key `{value}`"),
            Self::InvalidDecimal(value) => write!(f, "invalid decimal `{value}`"),
            Self::InvalidField(field) => write!(f, "invalid field `{field}`"),
        }
    }
}

impl std::error::Error for ModelError {}

macro_rules! local_id {
    ($($name:ident),* $(,)?) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(pub i64);

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = i64::deserialize(deserializer)?;
                Self::new(value).map_err(D::Error::custom)
            }
        }

        impl $name {
            pub fn new(value: i64) -> Result<Self, ModelError> {
                if value > 0 { Ok(Self(value)) } else { Err(ModelError::InvalidId(stringify!($name))) }
            }
            pub fn get(self) -> i64 { self.0 }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { self.0.fmt(f) }
        }

        impl FromStr for $name {
            type Err = ModelError;
            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::new(value.parse::<i64>().map_err(|_| ModelError::InvalidId(stringify!($name)))?)
            }
        }
    )*};
}

local_id!(ProjectId, TaskId, TurnId);

/// A validated identifier used for presets, models, efforts and source labels.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Key(String);

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(D::Error::custom)
    }
}

impl Key {
    pub fn parse(value: impl AsRef<str>) -> Result<Self, ModelError> {
        let value = value.as_ref();
        if value.is_empty()
            || value.len() > 96
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'/'))
        {
            return Err(ModelError::InvalidKey(value.to_owned()));
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for Key {
    type Err = ModelError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl AsRef<str> for Key {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for Key {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for Key {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for Key {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// Opaque provider identifiers are stored and compared, never interpreted.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct OpaqueId(String);

impl<'de> Deserialize<'de> for OpaqueId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(D::Error::custom)
    }
}

impl OpaqueId {
    pub fn new(value: impl Into<String>) -> Result<Self, ModelError> {
        let value = value.into();
        if value.is_empty() || value.len() > 1024 || value.chars().any(char::is_control) {
            return Err(ModelError::InvalidField("opaque_id"));
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OpaqueId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Exact base-10 amount. No binary floating point is permitted for money.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Decimal(String);

impl<'de> Deserialize<'de> for Decimal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(D::Error::custom)
    }
}

impl Decimal {
    pub fn parse(value: impl AsRef<str>) -> Result<Self, ModelError> {
        let raw = value.as_ref();
        if raw.is_empty() || raw.len() > 40 || raw.starts_with('-') || raw.starts_with('+') {
            return Err(ModelError::InvalidDecimal(raw.to_owned()));
        }
        let mut parts = raw.split('.');
        let whole = parts.next().unwrap_or("");
        let fraction = parts.next();
        if parts.next().is_some() || whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(ModelError::InvalidDecimal(raw.to_owned()));
        }
        if let Some(f) = fraction {
            if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ModelError::InvalidDecimal(raw.to_owned()));
            }
        }
        let canonical = match fraction {
            Some(f) => format!(
                "{}.{}",
                whole.trim_start_matches('0').if_empty("0"),
                f.trim_end_matches('0').if_empty("0")
            ),
            None => whole.trim_start_matches('0').if_empty("0").to_owned(),
        };
        let canonical = if canonical.ends_with(".0") {
            canonical[..canonical.len() - 2].to_owned()
        } else {
            canonical
        };
        Ok(Self(canonical))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

trait EmptyFallback {
    fn if_empty(&self, fallback: &str) -> String;
}
impl EmptyFallback for str {
    fn if_empty(&self, fallback: &str) -> String {
        if self.is_empty() {
            fallback.to_owned()
        } else {
            self.to_owned()
        }
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Acp,
    StructuredCli,
}

impl Transport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Acp => "acp",
            Self::StructuredCli => "structured_cli",
        }
    }
    pub fn parse(value: &str) -> Result<Self, ModelError> {
        match value {
            "acp" => Ok(Self::Acp),
            "structured_cli" => Ok(Self::StructuredCli),
            _ => Err(ModelError::InvalidField("transport")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnState {
    Running,
    WaitingOnYou,
    Stopping,
    Completed,
    Failed,
    Killed,
    Interrupted,
    Unknown,
}

impl TurnState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::WaitingOnYou => "waiting-on-you",
            Self::Stopping => "stopping",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Killed => "killed",
            Self::Interrupted => "interrupted",
            Self::Unknown => "unknown",
        }
    }
    pub fn parse(value: &str) -> Result<Self, ModelError> {
        Ok(match value {
            "running" => Self::Running,
            "waiting-on-you" => Self::WaitingOnYou,
            "stopping" => Self::Stopping,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "killed" => Self::Killed,
            "interrupted" => Self::Interrupted,
            "unknown" => Self::Unknown,
            _ => return Err(ModelError::InvalidField("state")),
        })
    }
    pub fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::WaitingOnYou | Self::Stopping)
    }
    pub fn is_unresolved(self) -> bool {
        self.is_active() || self == Self::Unknown
    }
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Killed | Self::Interrupted
        )
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::WaitingOnYou => "Waiting on you",
            Self::Stopping => "Stopping…",
            Self::Completed => "Turn finished",
            Self::Failed => "Failed",
            Self::Killed => "Stopped",
            Self::Interrupted => "Interrupted",
            Self::Unknown => "Stop unconfirmed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Sent,
    DefinitelyFailed,
    Uncertain,
}

impl Delivery {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::DefinitelyFailed => "definitely_failed",
            Self::Uncertain => "uncertain",
        }
    }
    pub fn parse(value: &str) -> Result<Self, ModelError> {
        match value {
            "sent" => Ok(Self::Sent),
            "definitely_failed" => Ok(Self::DefinitelyFailed),
            "uncertain" => Ok(Self::Uncertain),
            _ => Err(ModelError::InvalidField("delivery")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Core,
    User,
    Acp,
    Stdout,
    Stderr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Prompt,
    Output,
    Tool,
    Request,
    Usage,
    State,
    Diagnostic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    pub default_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub id: Key,
    pub name: String,
    pub adapter: Key,
    pub transport: Transport,
    pub executable: PathBuf,
    #[serde(with = "os_args")]
    pub args: Vec<OsString>,
    pub model: Option<Key>,
    pub effort: Option<Key>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionItem {
    pub id: Key,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelOption {
    pub id: Key,
    pub label: String,
    pub default_effort: Option<Key>,
    pub efforts: Vec<OptionItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyInfo {
    pub mode: Option<String>,
    pub verified: bool,
    pub warning: Option<String>,
}

impl PolicyInfo {
    pub fn unknown() -> Self {
        Self {
            mode: None,
            verified: false,
            warning: Some(
                "CLI permissions are unverified. Automatic actions may be possible.".into(),
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub adapter: Key,
    pub transport: Transport,
    pub models: Vec<ModelOption>,
    pub default_model: Option<Key>,
    pub efforts: Vec<OptionItem>,
    pub policy: PolicyInfo,
    pub supports_resume: bool,
    pub existing_session_only: bool,
    pub supports_usage: bool,
    pub supports_usage_cost: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub model: Option<Key>,
    pub effort: Option<Key>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveSelection {
    pub model: Option<Key>,
    pub effort: Option<Key>,
    pub model_is_default: bool,
    pub effort_is_default: bool,
    pub policy: PolicyInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub task_id: TaskId,
    pub adapter: Key,
    pub transport: Transport,
    pub executable: PathBuf,
    #[serde(with = "os_args")]
    pub args: Vec<OsString>,
    pub version: String,
    pub account: Option<Key>,
    pub session_id: Option<OpaqueId>,
    pub session_key: Option<OpaqueId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestKind {
    Permission,
    Question,
}

impl RequestKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Question => "question",
        }
    }
    pub fn parse(value: &str) -> Result<Self, ModelError> {
        match value {
            "permission" => Ok(Self::Permission),
            "question" => Ok(Self::Question),
            _ => Err(ModelError::InvalidField("request_kind")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub turn: TurnId,
    pub key: Key,
    pub kind: RequestKind,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Denial {
    pub tool: Option<String>,
    pub reason: String,
}

/// Durable outcome evidence. Claims, limitations and reasons are attributed to
/// the agent or the observed tool; a finished turn alone is never proof of work.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    AgentClaim {
        text: String,
    },
    Denial {
        tool: Option<String>,
        reason: String,
    },
    ExpiredRequest {
        count: u32,
    },
    UnresolvedInput,
    Limitation {
        text: String,
    },
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub id: TurnId,
    pub task_id: TaskId,
    pub number: i64,
    pub submission: Uuid,
    pub execution_id: Option<OpaqueId>,
    pub stop_requested_at: Option<i64>,
    pub state: TurnState,
    pub started_at: i64,
    pub last_live_at: i64,
    pub ended_at: Option<i64>,
    pub elapsed_ms: i64,
    pub partial: bool,
    pub model: Option<Key>,
    pub effort: Option<Key>,
    pub policy: Option<String>,
    pub current: Option<String>,
    pub final_text: Option<String>,
    pub failure: Option<String>,
    pub outcome: BTreeSet<Evidence>,
    pub requests: Vec<Request>,
}

impl Turn {
    pub fn has_active_request(&self) -> bool {
        !self.requests.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub task_id: TaskId,
    pub seq: i64,
    pub turn_id: TurnId,
    pub at: i64,
    pub source: Source,
    pub kind: EventKind,
    pub text: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageScope {
    Turn,
    Session,
    SessionWithChildren,
    Context,
    Quota,
}

impl UsageScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Turn => "turn",
            Self::Session => "session",
            Self::SessionWithChildren => "session_with_children",
            Self::Context => "context",
            Self::Quota => "quota",
        }
    }
    pub fn parse(value: &str) -> Result<Self, ModelError> {
        Ok(match value {
            "turn" => Self::Turn,
            "session" => Self::Session,
            "session_with_children" => Self::SessionWithChildren,
            "context" => Self::Context,
            "quota" => Self::Quota,
            _ => return Err(ModelError::InvalidField("scope")),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    Tokens,
    Cost,
    Used,
    Capacity,
}

impl Metric {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Tokens => "tokens",
            Self::Cost => "cost",
            Self::Used => "used",
            Self::Capacity => "capacity",
        }
    }
    pub fn parse(value: &str) -> Result<Self, ModelError> {
        match value {
            "tokens" => Ok(Self::Tokens),
            "cost" => Ok(Self::Cost),
            "used" => Ok(Self::Used),
            "capacity" => Ok(Self::Capacity),
            _ => Err(ModelError::InvalidField("metric")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    Reported,
    Estimated,
    Charged,
}

impl Basis {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Reported => "reported",
            Self::Estimated => "estimated",
            Self::Charged => "charged",
        }
    }
    pub fn parse(value: &str) -> Result<Self, ModelError> {
        match value {
            "reported" => Ok(Self::Reported),
            "estimated" => Ok(Self::Estimated),
            "charged" => Ok(Self::Charged),
            _ => Err(ModelError::InvalidField("basis")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub task_id: TaskId,
    pub scope: UsageScope,
    pub scope_id: OpaqueId,
    pub metric: Metric,
    pub unit: Key,
    pub basis: Basis,
    pub source: Key,
    pub amount: Decimal,
    pub observed_seq: i64,
    pub partial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retention {
    pub content_bytes: i64,
    pub days: i64,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            content_bytes: 104_857_600,
            days: 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: TaskId,
    pub project: ProjectId,
    pub title: String,
    pub dir: PathBuf,
    pub preset: Key,
    pub next_seq: i64,
    pub omitted_through: i64,
    pub created_at: i64,
}

/// Compatibility name used by callers that distinguish the raw task row.
pub type TaskRecord = Task;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TaskMetrics {
    pub tokens: Option<i64>,
    pub tokens_partial: bool,
    pub cost: Option<Decimal>,
    pub currency: Option<String>,
    pub cost_basis: Option<Basis>,
    pub estimated_cost: Option<Decimal>,
    pub cost_partial: bool,
    pub usage_complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskDetail {
    pub task: Task,
    pub binding: Option<Binding>,
    pub turns: Vec<Turn>,
    pub usage: Vec<Usage>,
    pub metrics: TaskMetrics,
    pub history_omitted: bool,
}

impl TaskDetail {
    pub fn latest_turn(&self) -> Option<&Turn> {
        self.turns.last()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSummary {
    pub id: TaskId,
    pub project_id: ProjectId,
    pub project_name: String,
    pub title: String,
    pub dir: PathBuf,
    pub preset_id: Key,
    pub adapter: Option<Key>,
    pub transport: Option<Transport>,
    pub model: Option<Key>,
    pub effort: Option<Key>,
    pub state: Option<TurnState>,
    pub attention_reason: Option<String>,
    pub current_activity: Option<String>,
    pub latest_output: Option<String>,
    pub last_live_at: Option<i64>,
    pub elapsed_ms: i64,
    pub timestamp_partial: bool,
    pub metrics: TaskMetrics,
    pub turn_count: i64,
    pub unverified: bool,
    pub denials: Vec<Denial>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    pub task_id: TaskId,
    pub title: String,
    pub state: TurnState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendReceipt {
    pub submission: Uuid,
    pub task_id: TaskId,
    pub turn_id: TurnId,
    pub delivery: Delivery,
    pub conflicts: Vec<Conflict>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPage {
    pub events: Vec<Event>,
    pub omitted_through: i64,
    pub next_after: i64,
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryChange {
    SetRetention(Retention),
    Clear(Vec<TaskId>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPreview {
    pub id: Uuid,
    pub change: HistoryChange,
    pub selected_tasks: Vec<TaskId>,
    pub excluded: Vec<(TaskId, String)>,
    pub event_bytes_to_remove: i64,
    pub affected_turns: usize,
    pub before: Retention,
    pub after: Option<Retention>,
    pub expires_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedHistoryChange {
    pub retained_tasks: Vec<TaskId>,
    pub cleared_tasks: Vec<TaskId>,
    pub excluded: Vec<(TaskId, String)>,
    pub retention: Retention,
    pub removed_events: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedLaunch {
    pub target_project: ProjectId,
    pub dir: PathBuf,
    pub preset: Key,
    pub transport: Transport,
    pub resolved_executable: PathBuf,
    pub capabilities: Capabilities,
    pub selection: EffectiveSelection,
    pub conflicts: Vec<Conflict>,
    pub existing_task: Option<TaskId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceOverview {
    pub tasks: Vec<TaskSummary>,
    pub retention: Retention,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetList {
    pub presets: Vec<Preset>,
    pub diagnostics: Vec<String>,
}

/// A small bridge between model code and SQLite rows.
pub type UsageKey = (UsageScope, OpaqueId, Metric, Key, Basis, Key);

pub fn canonical_usage_map(rows: Vec<Usage>) -> BTreeMap<UsageKey, Usage> {
    rows.into_iter()
        .map(|u| {
            (
                (
                    u.scope.clone(),
                    u.scope_id.clone(),
                    u.metric.clone(),
                    u.unit.clone(),
                    u.basis.clone(),
                    u.source.clone(),
                ),
                u,
            )
        })
        .collect()
}
