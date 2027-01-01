//! Provider-independent adapter seam. Adapters normalize wire details into the
//! shared observations and model types; they never approve or submit content on
//! Ponya's behalf.

use crate::api::Error;
use crate::model::{
    Basis, Binding, Capabilities, Decimal, Delivery, Key, Metric, OpaqueId, Preset, RequestKind,
    Selection, Source, Turn, TurnId, TurnState, UsageScope,
};
use std::path::Path;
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

pub struct ConnectResult {
    pub handle: Arc<dyn AgentHandle>,
    pub binding: Binding,
}

/// A provider process or test peer bound to one exact session/execution.
pub trait AgentHandle: Send + Sync {
    /// Consume the single permission to deliver this turn's prompt. The core
    /// commits the turn before calling this exactly once.
    fn deliver(&self, turn: &Turn, prompt: &str) -> Result<Delivery, Error>;
    /// Return the observation stream. Implementations normally allow one call.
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
        preset: &Preset,
        dir: &Path,
        selection: &Selection,
        binding: Option<&Binding>,
    ) -> Result<ConnectResult, Error>;
    /// Read-only status check that never submits a prompt or a permission choice.
    fn check(&self, preset: &Preset, binding: &Binding, turn: &Turn) -> CheckResult;
}

// Keep the public alias here so downstream crates do not need to import the
// internal placeholder above. It is removed in the first implementation ticket.
pub type ObservationType = Observation;
