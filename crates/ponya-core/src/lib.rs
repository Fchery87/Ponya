//! Ponya's local supervisor and its single source of truth for task records.

pub mod adapter;
pub mod api;
pub mod core;
pub mod model;
pub mod sanitize;
pub mod store;

pub use core::Core;
