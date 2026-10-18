//! Step engine: sends one request, records it with its normalised response, waits for the
//! requested real-time events and the quiet period, and attributes events to the step
//! (see `lingarr_contract::fixture` for the execution model).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use lingarr_contract::fixture::{
    CHANNELS, DEFAULT_WAIT_TIMEOUT_SECS, Event, Fixture, QUIET_MS, Request, Response, Step, WaitFor,
};
use lingarr_contract::normalize::{self, Normalizer, shape_only};
use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, SET_COOKIE};
use serde_json::Value;

use crate::signalr::EventLog;

const COOKIE_NAME: &str = "Lingarr.Auth";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const STREAM_TIMEOUT: Duration = Duration::from_secs(15);

/// Credentials sent with a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Auth {
    /// The session cookie, if one is set (the SPA's behaviour).
    Cookie,
    /// Nothing.
    None,
    /// `X-Api-Key` with the API key generated during the run.
    ApiKey,
    /// `X-Api-Key` with a literal (wrong) key.
    Key(&'static str),
}

/// Recording state for one run against one server.
pub struct Session {
    http: reqwest::Client,
    base: String,
    pub normalizer: Normalizer,
    cookie: Option<String>,
    api_key: Option<String>,
    events: EventLog,
    current: Option<(String, Fixture)>,
    pub fixtures: Vec<(String, Fixture)>,
    pub warnings: Vec<String>,
}

impl Session {
    pub fn new(base: String, normalizer: Normalizer, events: EventLog) -> Result<Self> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            http,
            base,
            normalizer,
            cookie: None,
            api_key: None,
            events,
            current: None,
            fixtures: Vec::new(),
            warnings: Vec::new(),
        })
    }

    /// Starts scenario `file_stem` (`NN-name`).
    pub fn begin(&mut self, file_stem: &str, spec: &[&str]) {
        self.finish();
        let name = file_stem
            .split_once('-')
            .map_or(file_stem, |(_, name)| name)
            .to_owned();
        tracing::info!(scenario = file_stem, "scenario");
        self.current = Some((
            file_stem.to_owned(),
            Fixture {
                name,
                spec: spec.iter().map(|s| (*s).to_owned()).collect(),
                steps: Vec::new(),
                events: Vec::new(),
            },
        ));
    }

    /// Closes the current scenario.
    pub fn finish(&mut self) {
        if let Some(current) = self.current.take() {
            self.fixtures.push(current);
        }
    }

    /// Makes `key` the API key sent by [`Auth::ApiKey`] and normalised to `<apikey>`.
    pub fn set_api_key(&mut self, key: &str) {
        self.normalizer.add(key, normalize::APIKEY);
        self.api_key = Some(key.to_owned());
    }

    /// Replaces the last step's response body by its shape (for values that change per run
    /// and have no placeholder, such as ciphertext).
    pub fn redact_last_body(&mut self) {
        if let Some(step) = self
            .current
            .as_mut()
            .and_then(|(_, fixture)| fixture.steps.last_mut())
        {
            step.response.body = shape_only(&step.response.body);
        }
    }

    pub fn warn(&mut self, message: String) {
        tracing::warn!("{message}");
        self.warnings.push(message);
    }

    pub fn call(&mut self, method: Method, path: impl Into<String>) -> Call<'_> {
        Call {
            session: self,
            method,
            path: path.into(),
            query: Vec::new(),
            body: None,
            auth: Auth::Cookie,
            waits: Vec::new(),
            wait_timeout: Duration::from_secs(DEFAULT_WAIT_TIMEOUT_SECS),
            note: None,
            stream: false,
            expect: None,
        }
    }

    pub fn get(&mut self, path: impl Into<String>) -> Call<'_> {
        self.call(Method::GET, path)
    }

    pub fn post(&mut self, path: impl Into<String>) -> Call<'_> {
        self.call(Method::POST, path)
    }

    pub fn put(&mut self, path: impl Into<String>) -> Call<'_> {
        self.call(Method::PUT, path)
    }

    pub fn delete(&mut self, path: impl Into<String>) -> Call<'_> {
        self.call(Method::DELETE, path)
    }

    fn step_index(&self) -> usize {
        self.current.as_ref().map_or(0, |(_, f)| f.steps.len())
    }

    fn events_since(&self, start: usize, after_step: usize) -> Vec<Event> {
        self.events
            .since(start)
            .into_iter()
            .map(|raw| Event::from_invocation(&raw.channel, &raw.name, raw.arguments, after_step))
            .collect()
    }
}

/// A request being built; [`Call::send`] runs it as one step.
pub struct Call<'a> {
    session: &'a mut Session,
    method: Method,
    path: String,
    query: Vec<(String, String)>,
    body: Option<Value>,
    auth: Auth,
    waits: Vec<WaitFor>,
    wait_timeout: Duration,
    note: Option<String>,
    stream: bool,
    expect: Option<u16>,
}

impl Call<'_> {
    pub fn query(mut self, key: &str, value: impl ToString) -> Self {
        self.query.push((key.to_owned(), value.to_string()));
        self
    }

    pub fn json(mut self, body: Value) -> Self {
        self.body = Some(body);
        self
    }

    pub fn auth(mut self, auth: Auth) -> Self {
        self.auth = auth;
        self
    }

    pub fn anon(self) -> Self {
        self.auth(Auth::None)
    }

    pub fn note(mut self, note: &str) -> Self {
        self.note = Some(note.to_owned());
        self
    }

    pub fn wait(mut self, wait: WaitFor) -> Self {
        self.waits.push(wait);
        self
    }

    pub fn wait_timeout(mut self, secs: u64) -> Self {
        self.wait_timeout = Duration::from_secs(secs);
        self
    }

    pub fn stream(mut self) -> Self {
        self.stream = true;
        self
    }

    /// Status the step is expected to return; a mismatch is reported as a warning.
    pub fn expect(mut self, status: u16) -> Self {
        self.expect = Some(status);
        self
    }

    /// Sends the request and records the step; returns the live (not normalised) body.
    pub async fn send(self) -> Result<Value> {
        let Call {
            session,
            method,
            path,
            query,
            body,
            auth,
            waits,
            wait_timeout,
            note,
            stream,
            expect,
        } = self;
        let after_step = session.step_index();
        let start = session.events.len();
        let started = Instant::now();

        let mut url = format!("{}{}", session.base, encode_path(&path));
        for (index, (key, value)) in query.iter().enumerate() {
            url.push(if index == 0 { '?' } else { '&' });
            url.push_str(&encode_component(key));
            url.push('=');
            url.push_str(&encode_component(value));
        }
        let mut request = session
            .http
            .request(method.clone(), url)
            .timeout(if stream {
                STREAM_TIMEOUT
            } else {
                REQUEST_TIMEOUT
            });
        let mut headers = BTreeMap::new();
        if let Some(body) = &body {
            request = request.json(body);
            headers.insert("content-type".to_owned(), "application/json".to_owned());
        }
        match auth {
            Auth::Cookie => {
                if let Some(cookie) = &session.cookie {
                    request = request.header("cookie", cookie);
                    headers.insert("cookie".to_owned(), normalize::COOKIE.to_owned());
                }
            }
            Auth::None => {}
            Auth::ApiKey => {
                if let Some(key) = &session.api_key {
                    request = request.header("x-api-key", key);
                    headers.insert("x-api-key".to_owned(), normalize::APIKEY.to_owned());
                }
            }
            Auth::Key(key) => {
                request = request.header("x-api-key", key);
                headers.insert("x-api-key".to_owned(), key.to_owned());
            }
        }

        let mut response = request
            .send()
            .await
            .with_context(|| format!("{method} {path}"))?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .map(|v| v.trim().to_ascii_lowercase())
            .filter(|v| !v.is_empty());
        let mut response_headers = BTreeMap::new();
        for value in response.headers().get_all(SET_COOKIE) {
            let Ok(value) = value.to_str() else { continue };
            let pair = value.split(';').next().unwrap_or_default().trim();
            let Some(cookie_value) = pair.strip_prefix(&format!("{COOKIE_NAME}=")) else {
                continue;
            };
            if cookie_value.is_empty() {
                session.cookie = None;
                response_headers.insert("set-cookie".to_owned(), normalize::COOKIE_CLEARED.into());
            } else {
                session.cookie = Some(pair.to_owned());
                response_headers.insert("set-cookie".to_owned(), normalize::COOKIE.into());
            }
        }

        let (live, recorded) = if stream && status == 200 {
            let first = first_sse_event(&mut response).await;
            drop(response);
            match first {
                Ok(value) => (value.clone(), shape_only(&value)),
                Err(error) => {
                    session.warn(format!("{method} {path}: no stream event: {error:#}"));
                    (Value::Null, Value::Null)
                }
            }
        } else {
            let bytes = response.bytes().await?;
            let live = parse_body(content_type.as_deref(), &bytes);
            let recorded = session.normalizer.normalize(&live);
            (live, recorded)
        };
        tracing::info!(%method, %path, status, "step {after_step}");
        if let Some(expected) = expect
            && expected != status
        {
            session.warn(format!(
                "{method} {path}: expected {expected}, got {status}: {live}"
            ));
        }

        // Wait for the requested events.
        if !waits.is_empty() {
            let deadline = Instant::now() + wait_timeout;
            loop {
                let events = session.events_since(start, after_step);
                let pending: Vec<&WaitFor> = waits
                    .iter()
                    .filter(|w| events.iter().filter(|e| w.matches(e)).count() < w.count)
                    .collect();
                if pending.is_empty() {
                    break;
                }
                if Instant::now() > deadline {
                    let message = format!("{method} {path}: timed out waiting for {pending:?}");
                    session.warn(message);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        // Quiet period.
        let quiet = Duration::from_millis(QUIET_MS);
        loop {
            let last = session.events.last_arrival().max(started);
            let since = last.elapsed();
            if since >= quiet {
                break;
            }
            tokio::time::sleep(quiet - since).await;
        }
        for dead in session.events.take_dead() {
            session.warn(format!("{method} {path}: {dead}"));
        }

        let mut events = session.events_since(start, after_step);
        for event in &mut events {
            event.payload = session.normalizer.normalize(&event.payload);
        }
        events.sort_by_key(|e| CHANNELS.iter().position(|c| *c == e.channel));

        let step = Step {
            note,
            request: Request {
                method: method.to_string(),
                path: session.normalizer.normalize_str(&path),
                query: query
                    .iter()
                    .map(|(k, v)| (k.clone(), session.normalizer.normalize_str(v)))
                    .collect(),
                headers,
                body: body.as_ref().map(|b| session.normalizer.normalize(b)),
            },
            response: Response {
                status,
                content_type,
                headers: response_headers,
                stream: stream && status == 200,
                body: recorded,
            },
            wait_for: waits,
        };
        if let Some((_, fixture)) = session.current.as_mut() {
            fixture.steps.push(step);
            fixture.events.extend(events);
        }
        Ok(live)
    }
}

/// Percent-encodes a query component (RFC 3986 unreserved characters are kept).
fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Percent-encodes each segment of a path, keeping the `/` separators.
fn encode_path(path: &str) -> String {
    path.split('/')
        .map(encode_component)
        .collect::<Vec<_>>()
        .join("/")
}

fn parse_body(content_type: Option<&str>, bytes: &[u8]) -> Value {
    if bytes.is_empty() {
        return Value::Null;
    }
    let text = || String::from_utf8_lossy(bytes).into_owned();
    match content_type {
        Some(ct) if ct.contains("json") => {
            serde_json::from_slice(bytes).unwrap_or_else(|_| Value::String(text()))
        }
        Some(ct) if ct.starts_with("text/") => Value::String(text()),
        _ => Value::String(format!("<binary {} bytes>", bytes.len())),
    }
}

/// Reads a `text/event-stream` until its first event and returns the event's JSON data.
async fn first_sse_event(response: &mut reqwest::Response) -> Result<Value> {
    let mut buffer = String::new();
    loop {
        let chunk = response
            .chunk()
            .await?
            .context("stream ended before the first event")?;
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        if let Some(end) = buffer.find("\n\n") {
            let data: String = buffer[..end]
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(str::trim_start)
                .collect::<Vec<_>>()
                .join("\n");
            return serde_json::from_str(&data).context("event data is not JSON");
        }
    }
}

/// `WaitFor` with count 1.
pub fn wait(channel: &str, name: &str, payload: Option<Value>) -> WaitFor {
    WaitFor {
        channel: channel.to_owned(),
        name: name.to_owned(),
        payload,
        count: 1,
    }
}
