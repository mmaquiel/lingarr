//! Radarr/Sonarr clients and transactional media synchronization (05 §§1–2).
mod client;
pub mod models;
mod path;
mod sync;

pub use client::{ImageStream, IntegrationClient, IntegrationKind, RadarrClient, SonarrClient};
pub use path::{PathMapper, normalize};
pub use sync::{ArrMediaSync, MovieSync, ShowSync, SyncSummary};
