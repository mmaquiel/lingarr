//! Persistent job runtime (04 §Execution model; 09 decision 3).
//!
//! Recover orphaned Processing rows before starting the runner. Share the same
//! `DbJobQueue` (or its clones) with producers so cancellation and wakeups reach
//! workers. Handlers receive their original JSON arguments, not storage metadata,
//! and use [`JobContextExt::is_shutdown`] to tell shutdown from a user cancel.

mod queue;
mod runner;
mod storage;

pub use queue::DbJobQueue;
pub use runner::{HandlerRegistry, JobContextExt, JobRunner, RunnerConfig};

#[cfg(test)]
mod tests;
