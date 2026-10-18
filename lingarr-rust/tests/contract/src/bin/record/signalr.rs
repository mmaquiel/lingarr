//! Minimal SignalR client over the long-polling transport (JSON hub protocol), enough to
//! receive server invocations: negotiate → poll loop → handshake `{"protocol":"json","version":1}`
//! → `JoinGroup` → pings every 10 s.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

const RECORD_SEPARATOR: char = '\u{1e}';
const POLL_TIMEOUT: Duration = Duration::from_secs(120);
const PING_INTERVAL: Duration = Duration::from_secs(10);

/// A hub invocation received from the server.
#[derive(Debug, Clone)]
pub struct RawEvent {
    pub channel: String,
    pub name: String,
    pub arguments: Vec<Value>,
}

#[derive(Debug)]
struct Log {
    events: Vec<RawEvent>,
    last_arrival: Instant,
    /// Hubs whose poll loop stopped, with the reason, not yet reported.
    dead: Vec<String>,
}

/// Events from every hub connection, in arrival order.
#[derive(Debug, Clone)]
pub struct EventLog(Arc<Mutex<Log>>);

impl EventLog {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Log {
            events: Vec::new(),
            last_arrival: Instant::now(),
            dead: Vec::new(),
        })))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Log> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, event: RawEvent) {
        tracing::debug!(channel = %event.channel, name = %event.name, "hub event");
        let mut log = self.lock();
        log.events.push(event);
        log.last_arrival = Instant::now();
    }

    pub fn len(&self) -> usize {
        self.lock().events.len()
    }

    pub fn since(&self, start: usize) -> Vec<RawEvent> {
        self.lock().events.get(start..).unwrap_or_default().to_vec()
    }

    pub fn last_arrival(&self) -> Instant {
        self.lock().last_arrival
    }

    /// Records that `hub` stopped receiving events.
    fn mark_dead(&self, hub: &str, reason: String) {
        tracing::error!(hub, reason, "hub events stop");
        self.lock()
            .dead
            .push(format!("{hub} hub: {reason}; later events are missing"));
    }

    /// Hubs that died since the last call.
    pub fn take_dead(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().dead)
    }
}

/// Control messages from the poll loop to the connecting task.
enum Control {
    Handshake(Result<(), String>),
    Completion { id: String, error: Option<String> },
}

/// An open hub connection; dropping it stops polling and pinging.
pub struct HubConnection {
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for HubConnection {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

async fn send(http: &reqwest::Client, url: &str, payload: String) -> Result<()> {
    let response = http
        .post(url)
        .header("content-type", "text/plain;charset=UTF-8")
        .body(payload)
        .send()
        .await?;
    if !response.status().is_success() {
        bail!("send to {url} failed with {}", response.status());
    }
    Ok(())
}

fn frame(value: Value) -> String {
    format!("{value}{RECORD_SEPARATOR}")
}

/// Connects to `{base}/signalr/{hub}`, joins the group named like the hub (what the SPA does),
/// and appends every server invocation to `log` with `channel = hub`.
pub async fn connect(base: &str, hub: &'static str, log: EventLog) -> Result<HubConnection> {
    let http = reqwest::Client::builder().timeout(POLL_TIMEOUT).build()?;
    let negotiate: Value = http
        .post(format!("{base}/signalr/{hub}/negotiate?negotiateVersion=1"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
        .with_context(|| format!("negotiate {hub}"))?;
    let token = negotiate["connectionToken"]
        .as_str()
        .or_else(|| negotiate["connectionId"].as_str())
        .ok_or_else(|| anyhow!("negotiate {hub}: no connection token in {negotiate}"))?;
    let transports = negotiate["availableTransports"].to_string();
    if !transports.contains("LongPolling") {
        bail!("{hub} does not offer long polling: {transports}");
    }
    let url = format!("{base}/signalr/{hub}?id={token}");

    let (control_tx, mut control_rx) = mpsc::unbounded_channel();
    let poll = tokio::spawn(poll_loop(http.clone(), url.clone(), hub, log, control_tx));

    send(
        &http,
        &url,
        frame(json!({"protocol": "json", "version": 1})),
    )
    .await?;
    match tokio::time::timeout(Duration::from_secs(15), control_rx.recv()).await {
        Ok(Some(Control::Handshake(Ok(())))) => {}
        Ok(Some(Control::Handshake(Err(error)))) => bail!("{hub} handshake failed: {error}"),
        other => bail!("{hub} handshake: no response ({})", other.is_ok()),
    }

    send(
        &http,
        &url,
        frame(json!({
            "type": 1,
            "invocationId": "1",
            "target": "JoinGroup",
            "arguments": [{"group": hub}],
        })),
    )
    .await?;
    loop {
        match tokio::time::timeout(Duration::from_secs(15), control_rx.recv()).await {
            Ok(Some(Control::Completion { id, error })) if id == "1" => {
                if let Some(error) = error {
                    bail!("{hub} JoinGroup failed: {error}");
                }
                break;
            }
            Ok(Some(_)) => {}
            _ => bail!("{hub} JoinGroup: no completion"),
        }
    }

    let ping = tokio::spawn(async move {
        let mut interval = tokio::time::interval(PING_INTERVAL);
        interval.tick().await;
        loop {
            interval.tick().await;
            if let Err(error) = send(&http, &url, frame(json!({"type": 6}))).await {
                tracing::warn!(hub, %error, "ping failed");
            }
        }
    });
    tracing::info!(hub, "hub connected (long polling)");
    Ok(HubConnection {
        tasks: vec![poll, ping],
    })
}

async fn poll_loop(
    http: reqwest::Client,
    url: String,
    hub: &'static str,
    log: EventLog,
    control: mpsc::UnboundedSender<Control>,
) {
    loop {
        let response = match http.get(&url).send().await {
            Ok(response) => response,
            Err(error) => {
                log.mark_dead(hub, format!("poll failed: {error}"));
                return;
            }
        };
        match response.status().as_u16() {
            200 => {}
            204 => {
                log.mark_dead(hub, "server closed the connection".to_owned());
                return;
            }
            status => {
                log.mark_dead(hub, format!("poll failed with {status}"));
                return;
            }
        }
        let body = match response.text().await {
            Ok(body) => body,
            Err(error) => {
                log.mark_dead(hub, format!("poll body failed: {error}"));
                return;
            }
        };
        for message in body
            .split(RECORD_SEPARATOR)
            .filter(|m| !m.trim().is_empty())
        {
            let Ok(message) = serde_json::from_str::<Value>(message) else {
                tracing::warn!(hub, message, "unparsable hub message");
                continue;
            };
            match message.get("type").and_then(Value::as_i64) {
                None => {
                    let result = match message.get("error").and_then(Value::as_str) {
                        Some(error) => Err(error.to_owned()),
                        None => Ok(()),
                    };
                    let _ = control.send(Control::Handshake(result));
                }
                Some(1) => log.push(RawEvent {
                    channel: hub.to_owned(),
                    name: message["target"].as_str().unwrap_or_default().to_owned(),
                    arguments: message["arguments"].as_array().cloned().unwrap_or_default(),
                }),
                Some(3) => {
                    let _ = control.send(Control::Completion {
                        id: message["invocationId"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                        error: message["error"].as_str().map(str::to_owned),
                    });
                }
                Some(7) => {
                    log.mark_dead(hub, format!("server sent close {message}"));
                    return;
                }
                Some(_) => {}
            }
        }
    }
}
