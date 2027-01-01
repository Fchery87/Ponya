//! Ponya's local supervisor and its single source of truth for task records.

pub mod acp;
pub mod adapter;
pub mod api;
pub mod core;
pub mod model;
pub mod presets;
pub mod sanitize;
pub mod store;

pub use core::{Clock, Core, ManualClock, SystemClock};

/// First-party adapters shipped with Ponya. OpenCode is registered here;
/// Antigravity is added in ticket 22 and structured CLI presets resolve by
/// their explicit adapter keys.
pub fn default_adapters() -> Vec<std::sync::Arc<dyn adapter::Adapter>> {
    vec![acp::AcpAdapter::opencode()]
}
