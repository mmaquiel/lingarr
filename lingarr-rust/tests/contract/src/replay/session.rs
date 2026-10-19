use super::{events::Observed, sse::Parser};
use crate::{
    fixture::{
        DEFAULT_WAIT_TIMEOUT_SECS, QUIET_MS, Response, Step, WaitFor, payload_matches, sse_mapping,
    },
    normalize::{self, Normalizer},
};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{
    Client, Method,
    header::{CONTENT_TYPE, SET_COOKIE},
};
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};
use tokio::{sync::mpsc, task::JoinHandle, time::Instant};
use tokio_util::sync::CancellationToken;

struct Subscription {
    task: JoinHandle<()>,
    cancel: CancellationToken,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.task.abort();
    }
}
pub struct Session {
    http: Client,
    base: String,
    pub normalizer: Normalizer,
    cookie: Option<String>,
    // Explicit fixture credentials can replay a rejected ticket (Q45 steps 29–31)
    // after its clearing response has ended the active SSE session.
    last_issued_cookie: Option<String>,
    api_key: Option<String>,
    onboarded: bool,
    subscription: Option<Subscription>,
    tx: mpsc::UnboundedSender<Result<Observed>>,
    rx: mpsc::UnboundedReceiver<Result<Observed>>,
}
impl Session {
    pub fn new(base: String, normalizer: Normalizer) -> Result<Self> {
        let (tx, rx) = mpsc::unbounded_channel();
        Ok(Self {
            http: Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            base,
            normalizer,
            cookie: None,
            last_issued_cookie: None,
            api_key: None,
            onboarded: false,
            subscription: None,
            tx,
            rx,
        })
    }
    async fn subscribe(&mut self) -> Result<()> {
        if self.subscription.is_some() {
            return Ok(());
        }
        let Some(cookie) = &self.cookie else {
            return Ok(());
        };
        let mut response = tokio::time::timeout(
            Duration::from_secs(15),
            self.http
                .get(format!("{}/api/events", self.base))
                .header("cookie", cookie)
                .send(),
        )
        .await??;
        // A signup cookie exists before onboarding, but normal SSE auth still rejects it.
        if response.status().as_u16() == 403 && !self.onboarded {
            return Ok(());
        }
        ensure!(
            response.status().is_success(),
            "SSE subscription returned {}",
            response.status()
        );
        ensure!(
            content_type(&response).as_deref() == Some("text/event-stream"),
            "SSE subscription has wrong content type"
        );
        let tx = self.tx.clone();
        let cancel = CancellationToken::new();
        let cancelled = cancel.clone();
        let task = tokio::spawn(async move {
            let result: Result<()> = async {
                let mut parser = Parser::new();
                loop {
                    let chunk = tokio::select! { _ = cancelled.cancelled() => return Ok(()), result = response.chunk() => result? };
                    let chunk = chunk.context("SSE connection ended; events may have been lost")?;
                    for frame in parser.push(&chunk)? {
                        let payload = serde_json::from_str(&frame.data).context("SSE payload is not JSON")?;
                        tx.send(Ok(Observed::new(frame.event,payload))).context("event receiver dropped")?;
                    }
                }
            }.await;
            if let Err(error) = result {
                let _ = tx.send(Err(error));
            }
        });
        self.subscription = Some(Subscription { task, cancel });
        Ok(())
    }
    pub async fn send(&mut self, step: &Step) -> Result<Response> {
        if let Err(error) = self.subscribe().await {
            let _ = self.tx.send(Err(error));
        }
        let request = &step.request;
        let path = self.normalizer.expand_str(&request.path);
        let path = path
            .split('/')
            .map(encode_component)
            .collect::<Vec<_>>()
            .join("/");
        let query: Vec<_> = request
            .query
            .iter()
            .map(|(k, v)| (k.clone(), self.normalizer.expand_str(v)))
            .collect();
        let query = query
            .iter()
            .map(|(k, v)| format!("{}={}", encode_component(k), encode_component(v)))
            .collect::<Vec<_>>()
            .join("&");
        let url = format!(
            "{}{path}{}{}",
            self.base,
            if query.is_empty() { "" } else { "?" },
            query
        );
        let mut call = self
            .http
            .request(Method::from_bytes(request.method.as_bytes())?, url)
            .timeout(Duration::from_secs(if step.response.stream {
                15
            } else {
                120
            }));
        if let Some(body) = &request.body {
            call = call.json(&self.normalizer.expand(body));
        }
        for (name, value) in &request.headers {
            let value = match (name.as_str(), value.as_str()) {
                ("cookie", "<cookie>") => self
                    .last_issued_cookie
                    .clone()
                    .context("fixture requires session cookie, none was set")?,
                ("x-api-key", "<apikey>") => self
                    .api_key
                    .clone()
                    .context("fixture requires API key, none was generated")?,
                _ => self.normalizer.expand_str(value),
            };
            call = call.header(name, value);
        }
        let mut response = call.send().await?;
        let status = response.status().as_u16();
        let content_type = content_type(&response);
        let mut headers = BTreeMap::new();
        let old_cookie = self.cookie.clone();
        for header in response.headers().get_all(SET_COOKIE) {
            let text = header.to_str()?;
            let pair = text.split(';').next().unwrap_or_default().trim();
            if let Some(value) = pair.strip_prefix("Lingarr.Auth=") {
                let cleared = value.is_empty() || text.to_ascii_lowercase().contains("max-age=0");
                self.cookie = (!cleared).then(|| pair.to_owned());
                if !cleared {
                    self.last_issued_cookie = self.cookie.clone();
                }
                headers.insert(
                    "set-cookie".into(),
                    if cleared {
                        normalize::COOKIE_CLEARED
                    } else {
                        normalize::COOKIE
                    }
                    .into(),
                );
            }
        }
        let body = if step.response.stream && status == 200 {
            let mut parser = Parser::new();
            loop {
                let chunk = response
                    .chunk()
                    .await?
                    .context("log stream ended before its first data event")?;
                if let Some(frame) = parser.push(&chunk)?.into_iter().next() {
                    break serde_json::from_str(&frame.data)
                        .context("log SSE payload is not JSON")?;
                }
            }
        } else {
            let bytes = response.bytes().await?;
            if bytes.is_empty() {
                Value::Null
            } else if content_type.as_deref().is_some_and(|s| s.contains("json")) {
                serde_json::from_slice(&bytes)
                    .context("response advertised JSON but could not be parsed")?
            } else if content_type
                .as_deref()
                .is_some_and(|s| s.starts_with("text/"))
            {
                Value::String(String::from_utf8_lossy(&bytes).into_owned())
            } else {
                Value::String(format!("<binary {} bytes>", bytes.len()))
            }
        };
        if let Some(key) = body
            .get("apiKey")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            self.api_key = Some(key.into());
            self.normalizer.add(key, normalize::APIKEY);
        }
        if request.path == "/api/auth/onboarding" && status == 200 {
            self.onboarded = true;
        }
        // Sliding renewal keeps the same principal: retain its live subscription
        // so settings published alongside the response cannot fall into a reconnect gap.
        if old_cookie.is_none() != self.cookie.is_none()
            || (status == 200
                && matches!(
                    request.path.as_str(),
                    "/api/auth/login" | "/api/auth/signup" | "/api/auth/onboarding"
                ))
        {
            self.subscription = None;
            if let Err(error) = self.subscribe().await {
                let _ = self.tx.send(Err(error));
            }
        }
        Ok(Response {
            status,
            content_type,
            headers,
            stream: step.response.stream,
            body: self.normalizer.normalize(&body),
        })
    }
    /// Reads all events through the wait and a full quiet period, with an upper bound
    /// so a noisy/broken stream fails instead of hanging CI indefinitely.
    pub async fn collect(&mut self, waits: &[WaitFor]) -> (Vec<Observed>, Vec<String>) {
        let started = Instant::now();
        let mut last = started;
        let deadline = started + Duration::from_secs(DEFAULT_WAIT_TIMEOUT_SECS);
        let quiet = Duration::from_millis(QUIET_MS);
        let mut events = Vec::new();
        let mut errors = Vec::new();
        loop {
            while let Ok(result) = self.rx.try_recv() {
                match result {
                    Ok(mut event) => {
                        event.payload = self.normalizer.normalize(&event.payload);
                        events.push(event);
                        last = Instant::now();
                    }
                    Err(error) => {
                        errors.push(format!("{error:#}"));
                        self.subscription = None;
                    }
                }
            }
            let satisfied = waits.iter().all(|w| {
                let mapping = sse_mapping(&w.channel, &w.name);
                events
                    .iter()
                    .filter(|e| {
                        mapping == Some((e.topic.as_str(), e.name.as_str()))
                            && w.payload
                                .as_ref()
                                .is_none_or(|p| payload_matches(p, &e.payload))
                    })
                    .count()
                    >= w.count
            });
            if satisfied && last.elapsed() >= quiet {
                break;
            }
            if Instant::now() >= deadline {
                if !satisfied {
                    errors.push(format!("timed out waiting for {waits:?}"));
                } else {
                    errors.push("SSE stream never reached 750 ms quiet".into());
                }
                break;
            }
            if !errors.is_empty() && !satisfied {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        (events, errors)
    }
}
fn content_type(response: &reqwest::Response) -> Option<String> {
    response
        .headers()
        .get(CONTENT_TYPE)?
        .to_str()
        .ok()?
        .split(';')
        .next()
        .map(|s| s.trim().to_ascii_lowercase())
}
fn encode_component(text: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            write!(out, "%{byte:02X}").expect("write String");
        }
    }
    out
}

pub fn transport_mismatch(error: &anyhow::Error) -> crate::normalize::Mismatch {
    crate::normalize::Mismatch {
        path: "/transport".into(),
        reason: "request/subscription failed".into(),
        expected: Value::String("successful HTTP exchange".into()),
        actual: Value::String(format!("{error:#}")),
    }
}

pub fn ensure_no_failures(failed: usize) -> Result<()> {
    if failed > 0 {
        bail!("contract replay: {failed} failed step(s); see per-file differences above");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, http::HeaderMap, routing::post};

    /// Q45 must still exercise every explicitly recorded cookie request after clearing.
    #[tokio::test]
    async fn explicit_fixture_cookie_replays_rejected_ticket_after_clearing() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().route("/probe", post(|headers: HeaderMap| async move {
            assert_eq!(headers["cookie"], "Lingarr.Auth=rejected-ticket");
            (
                axum::http::StatusCode::UNAUTHORIZED,
                [("set-cookie", "Lingarr.Auth=; Max-Age=0; Path=/")],
                axum::Json(serde_json::json!({"message":"Authentication required","authenticated":false})),
            )
        }));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let mut session = Session::new(base, Normalizer::new()).unwrap();
        session.last_issued_cookie = Some("Lingarr.Auth=rejected-ticket".into());
        let mut step: Step = serde_json::from_value(serde_json::json!({
            "request":{"method":"POST","path":"/probe","headers":{"cookie":"<cookie>"}},
            "response":{"status":401,"body":null}
        }))
        .unwrap();
        for _ in 0..3 {
            let response = session.send(&step).await.unwrap();
            assert_eq!(response.status, 401);
            assert_eq!(response.headers["set-cookie"], normalize::COOKIE_CLEARED);
            assert!(session.cookie.is_none());
            assert!(session.subscription.is_none());
            assert!(session.rx.try_recv().is_err());
        }
        // An anonymous fixture request must not inherit the saved ticket.
        step.request.headers.clear();
        let anonymous = Router::new().route(
            "/anonymous",
            post(|headers: HeaderMap| async move {
                assert!(!headers.contains_key("cookie"));
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        session.base = format!("http://{}", listener.local_addr().unwrap());
        let anonymous_server =
            tokio::spawn(async move { axum::serve(listener, anonymous).await.unwrap() });
        step.request.path = "/anonymous".into();
        assert_eq!(session.send(&step).await.unwrap().status, 200);
        server.abort();
        anonymous_server.abort();
    }
}
