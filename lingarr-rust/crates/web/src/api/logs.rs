//! `/api/logs` (02 §Logs).
//!
//! Empty in the shell. W2-web-settings adds the `GET /stream` SSE client for the Logs page
//! (01 S8) here: a second `EventSource`, separate from the shared one in
//! [`crate::events`] (03 §Connection budget), with `lingarr_types::logs::LogEntry` payloads
//! and its own 5 s reconnect.
