//! Shared HTTP and SSE data contracts for native and WebAssembly clients.
//!
//! JSON fields use camelCase; PascalCase input aliases support existing clients.
//! Absent optional fields are omitted on output, and unknown input fields are ignored.
//! No settings keys, persistence, runtime, or platform-specific behavior lives here.

pub mod auth;
pub mod directory;
pub mod enums;
pub mod error;
pub mod events;
pub mod logs;
pub mod mapping;
pub mod media;
pub mod paging;
pub mod requests;
pub mod schedule;
pub mod settings;
pub mod statistics;
pub mod templates;
pub mod translate;
pub mod version;
pub mod webhook;
