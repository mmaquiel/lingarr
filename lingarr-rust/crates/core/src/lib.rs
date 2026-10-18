//! lingarr-core: the shared domain contract (10 §3 `core`).
//!
//! Setting keys and typed parsing, the domain error, the event bus, and the traits
//! every Wave 1 crate builds against (settings store, language catalog, translation
//! services, job queue, media sync), each with an in-memory fake for tests.
//! No I/O lives here: implementations belong to `db`, `languages`, `providers`,
//! `jobs` and `integrations`.

#![deny(missing_docs)]

pub mod arr;
pub mod error;
pub mod events;
pub mod hash;
pub mod jobs;
pub mod languages;
pub mod settings;
pub mod translation;

pub use error::{LingarrError, Result};
