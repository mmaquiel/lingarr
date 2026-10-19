//! Contract fixtures recorded from the original .NET app (10 §Wave C).
//!
//! - [`fixture`]: the on-disk fixture format (`fixtures/<NN>-<scenario>.json`).
//! - [`normalize`]: placeholders for per-run values and the [`normalize::shape_eq`] comparison.
//! - [`mocks`]: Radarr, Sonarr and OpenAI-compatible mock servers shared by the recorder and
//!   the replay harness.
//! - [`media`]: the media tree on disk that matches the mock data.
//!
//! The recorder lives in `src/bin/record.rs` (`cargo run -p lingarr-contract --bin record`);
//! `fixtures/README.md` describes the scenarios and the known .NET-only behaviours.

pub mod fixture;
pub mod media;
pub mod mocks;
pub mod normalize;

pub mod replay;
