//! Translation pipeline (05 §6–7, §11). Clone one service for API and workers so
//! request mutations, deduplication and content cancellation share their state.
//!
//! Register [`TranslationJob::new`] with the job registry, then call
//! [`TranslationRequestService::recover`] after orphaned jobs have been removed,
//! before accepting translation traffic. Automation can add its own sibling modules.

mod chain;
mod content;
mod job;
mod options;
mod requests;
pub mod statistics;

pub use job::TranslationJob;
pub use requests::{PipelineDependencies, TranslationRequestService};
pub use statistics::{StatisticsService, TranslationTotals};

#[cfg(test)]
mod tests;
