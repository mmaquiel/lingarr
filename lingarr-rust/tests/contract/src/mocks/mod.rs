//! Mock upstream servers: Radarr, Sonarr (v3 API) and an OpenAI-compatible chat API.
//!
//! Each mock listens on `127.0.0.1:0`, serves the fixed data set from [`data`], and records
//! every request it receives ([`MockServer::requests`]). Dropping a [`MockServer`] stops it.
//!
//! - [`start_radarr`]: `system/status`, `movie`, `movie/{id}`, `moviefile`, `tag`,
//!   `MediaCover/{id}/{file}` (05 §2, 02 §Image proxy).
//! - [`start_sonarr`]: `system/status`, `series`, `series/{id}`, `episode?seriesId&seasonNumber`,
//!   `episode/{id}` (with embedded `series` and `episodeFile`), `episodefile`, `tag`,
//!   `MediaCover/{id}/{file}`.
//! - [`start_openai`]: `POST /v1/chat/completions`, `GET /v1/models` (06 §OpenAI, §Structured
//!   batch protocol). Translations are deterministic, see [`openai::translate`].
//!
//! Radarr/Sonarr require the API key ([`data::RADARR_API_KEY`], [`data::SONARR_API_KEY`]) as
//! `apikey` query parameter or `X-Api-Key` header and answer 401 otherwise; unknown ids are 404.

pub mod arr;
pub mod data;
pub mod openai;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::http::{HeaderMap, Method, Uri};
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// A request received by a mock.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedRequest {
    pub method: String,
    pub path: String,
    /// Decoded query parameters.
    pub query: BTreeMap<String, String>,
    /// Header names lower-cased.
    pub headers: BTreeMap<String, String>,
    /// JSON body if it parsed, else the body as a string; `Null` when empty.
    pub body: Value,
}

impl RecordedRequest {
    pub(crate) fn new(method: &Method, uri: &Uri, headers: &HeaderMap, body: &Bytes) -> Self {
        let body = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(body)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(body).into_owned()))
        };
        Self {
            method: method.as_str().to_owned(),
            path: uri.path().to_owned(),
            query: parse_query(uri.query().unwrap_or_default()),
            headers: headers
                .iter()
                .filter_map(|(name, value)| {
                    Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
                })
                .collect(),
            body,
        }
    }
}

/// Shared request log of one mock.
#[derive(Debug, Clone, Default)]
pub struct RequestLog(Arc<Mutex<Vec<RecordedRequest>>>);

impl RequestLog {
    pub(crate) fn push(&self, request: RecordedRequest) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(request);
    }

    pub fn snapshot(&self) -> Vec<RecordedRequest> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// A running mock server.
#[derive(Debug)]
pub struct MockServer {
    addr: SocketAddr,
    log: RequestLog,
    task: JoinHandle<()>,
}

impl MockServer {
    pub(crate) async fn serve(router: Router, log: RequestLog) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let task = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                tracing::error!(%error, "mock server stopped");
            }
        });
        Ok(Self { addr, log, task })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// `http://127.0.0.1:<port>` (no trailing slash).
    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Requests received so far, oldest first.
    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.log.snapshot()
    }

    pub fn clear_requests(&self) {
        self.log.clear();
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub use arr::{start_radarr, start_sonarr};
pub use openai::start_openai;

pub(crate) fn parse_query(query: &str) -> BTreeMap<String, String> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(key), percent_decode(value))
        })
        .collect()
}

pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => out.push(b' '),
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(byte) => {
                        out.push(byte);
                        index += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mock request log (c1 brief §1): query strings are decoded.
    #[test]
    fn parses_and_decodes_queries() {
        let query = parse_query("seriesId=10&seasonNumber=1&title=Breaking%20Bad+x&flag&bad=%zz");
        assert_eq!(query["seriesId"], "10");
        assert_eq!(query["title"], "Breaking Bad x");
        assert_eq!(query["flag"], "");
        assert_eq!(query["bad"], "%zz");
        assert_eq!(percent_decode("%"), "%");
    }
}
