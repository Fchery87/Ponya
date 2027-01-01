//! Ponya's local supervisor and its single source of truth for task records.

pub mod acp;
pub mod adapter;
pub mod api;
pub mod cli;
pub mod core;
pub mod model;
pub mod presets;
pub mod sanitize;
pub mod store;

pub use core::{Clock, Core, ManualClock, SystemClock};

/// First-party ACP adapters shipped with Ponya. Structured CLI presets resolve
/// by their explicit adapter keys and are registered alongside these.
pub fn default_adapters() -> Vec<std::sync::Arc<dyn adapter::Adapter>> {
    vec![
        acp::AcpAdapter::opencode(),
        acp::AcpAdapter::antigravity(),
        cli::CliAdapter::opencode(),
        cli::CliAdapter::agy(),
    ]
}
