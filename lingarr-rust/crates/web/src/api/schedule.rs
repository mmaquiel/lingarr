//! `/api/schedule` (02 §Schedule).
//!
//! Empty in the shell. W2-web-settings adds `GET /jobs` and `POST /job/start` (01 S7) here,
//! with the `lingarr_types::schedule` payloads. Live job states come from
//! `JobStateUpdated` on [`crate::events::EventStream`].
