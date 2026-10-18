//! `/api/media` and `/api/subtitle` (02 §Media, §Subtitle).
//!
//! Empty in the shell. W2-web-media adds the movie/show lists, include toggles, include
//! summary, thresholds and `subtitle/all` (01 M1–M7) here, using [`super::Client`] and the
//! `lingarr_types::media` payloads. `subtitle/all` needs no-cache headers (01 M6): pass them
//! through [`super::Client::send`].
