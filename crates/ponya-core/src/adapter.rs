//! Provider-independent adapter seam. Adapters normalize wire details into the
//! shared observations and model types; they never approve or submit content on
//! Ponya's behalf.

use crate::api::Error;
use crate::model::{
    Basis, Binding, Capabilities, Decimal, Delivery, Key, Metric, OpaqueId, Preset, RequestKind,
    Selection, Source, Turn, TurnId, TurnState, UsageScope,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A single normalized observation from a connection or a scripted peer.
#[derive(Debug, Clone)]
pub enum Observation {
    Output {
        source: Source,
        text: String,
    },
    Tool {
        name: String,
        text: String,
    },
    Activity {
        text: String,
    },
    PermissionRequest {
        key: Key,
        kind: RequestKind,
        reason: String,
    },
    RequestResolved {
        key: Key,
        resolution: RequestResolution,
    },
    Denial {
        tool: Option<String>,
        reason: String,
    },
    Usage(UsageSample),
    Terminal {
        state: TurnState,
        text: Option<String>,
        reason: Option<String>,
    },
    ContactLost {
        reason: String,
    },
    Diagnostic {
        text: String,
        truncated: bool,
    },
    Limitation {
        text: String,
    },
    Malformed {
        text: String,
    },
    ReplayBoundary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestResolution {
    Continued,
    Cancelled,
    Denied,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageSample {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlResult {
    Requested,
    OwnershipUnknown,
    ContactLost,
}

/// The outcome of a status check. A handle is only returned after the adapter
/// has verified the exact live execution; otherwise recovery stays uncertain.
#[derive(Clone)]
pub enum CheckResult {
    VerifiedLive {
        waiting: bool,
        note: Option<String>,
        handle: Option<Arc<dyn AgentHandle>>,
    },
    Terminal {
        state: TurnState,
        text: Option<String>,
        reason: Option<String>,
    },
    InactiveWithoutResult,
    Inconclusive,
}

/// The target is fixed before adapter work starts. `capabilities` passed to
/// `connect` must come from `probe` so only validated options are enabled.
#[derive(Debug, Clone)]
pub enum ConnectTarget {
    New {
        preset: Preset,
        dir: PathBuf,
    },
    Resume {
        preset: Preset,
        dir: PathBuf,
        binding: Binding,
    },
}

impl ConnectTarget {
    pub fn preset(&self) -> &Preset {
        match self {
            Self::New { preset, .. } | Self::Resume { preset, .. } => preset,
        }
    }
    pub fn dir(&self) -> &Path {
        match self {
            Self::New { dir, .. } | Self::Resume { dir, .. } => dir,
        }
    }
    pub fn binding(&self) -> Option<&Binding> {
        match self {
            Self::New { .. } => None,
            Self::Resume { binding, .. } => Some(binding),
        }
    }
}

pub struct ConnectResult {
    pub handle: Arc<dyn AgentHandle>,
    pub binding: Binding,
    pub selected_model: Option<Key>,
    pub selected_effort: Option<Key>,
}

/// Low-level connection implemented by each adapter. Ponya's core only calls
/// it through `Adapter` methods (`deliver`, `observe`, `cancel`, `check`).
pub trait AgentHandle: Send + Sync {
    fn deliver(&self, turn: &Turn, prompt: &str) -> Result<Delivery, Error>;
    fn observations(&self) -> Box<dyn Iterator<Item = Observation> + Send>;
    fn cancel(&self, turn_id: TurnId) -> ControlResult;
    fn close(&self);
}

/// A registered adapter. Presets select an adapter by key.
pub trait Adapter: Send + Sync {
    fn key(&self) -> &str;
    fn probe(
        &self,
        preset: &Preset,
        dir: &Path,
        binding: Option<&Binding>,
    ) -> Result<Capabilities, Error>;
    fn connect(
        &self,
        target: ConnectTarget,
        selection: &Selection,
        capabilities: &Capabilities,
    ) -> Result<ConnectResult, Error>;
    fn deliver(
        &self,
        handle: &Arc<dyn AgentHandle>,
        turn: &Turn,
        prompt: &str,
    ) -> Result<Delivery, Error>;
    fn observe(&self, handle: Arc<dyn AgentHandle>)
        -> Box<dyn Iterator<Item = Observation> + Send>;
    fn cancel(&self, handle: &Arc<dyn AgentHandle>, turn: &Turn) -> ControlResult;
    /// Read-only status check that never submits a prompt or a permission choice.
    fn check(&self, preset: &Preset, binding: &Binding, dir: &Path, turn: &Turn) -> CheckResult;
}
