//! Shared, versioned contracts and foundational errors for Quant Execution Engine.

pub mod error;
pub mod event;

pub use error::{CoreError, Result};
pub use event::{EventEnvelope, ExecutionMode};
