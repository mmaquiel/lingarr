//! Translation pipeline (05 §6–7, §11). Clone one service for API and workers so
//! request mutations, deduplication and content cancellation share their state.
//!
//! Register all handlers with [`wire_jobs`], then call
//! [`TranslationRequestService::recover`] after orphaned jobs have been removed,
//! before accepting translation traffic.

pub mod automation;
mod chain;
mod content;
mod job;
mod options;
pub mod processor;
mod requests;
pub mod statistics;
pub mod webhooks;

pub use automation::wire_jobs;
pub use job::TranslationJob;
pub use requests::{PipelineDependencies, TranslationRequestService};
pub use statistics::{StatisticsService, TranslationTotals};

#[cfg(test)]
mod tests;
