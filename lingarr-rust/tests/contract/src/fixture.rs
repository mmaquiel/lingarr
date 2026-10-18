//! Fixture format.
//!
//! One JSON file per scenario under `fixtures/<NN>-<scenario>.json`, holding one [`Fixture`].
//!
//! **Execution model.** All scenarios run in file-name order against **one** server instance
//! that starts from a fresh database, with the mocks from [`crate::mocks`] and the media tree
//! from [`crate::media`]. Later scenarios depend on the state left by earlier ones (the
//! onboarding in `01` creates the user, `04` syncs the media that `05` translates, …), so a
//! replay must not reorder, skip or parallelise them. Inside a scenario, steps run in order:
//!
//! 1. Expand the placeholders of the request ([`crate::normalize::Normalizer::expand`]) and send
//!    it with the credentials named in [`Request::headers`] (see [`Request`]).
//! 2. If [`Step::wait_for`] is set, wait until every condition is met by events received since
//!    the step started (default timeout: [`DEFAULT_WAIT_TIMEOUT_SECS`]).
//! 3. Wait until the event stream has been quiet for [`QUIET_MS`] before the next step.
//!
//! Every event that arrived during a step (including its wait and quiet period) carries that
//! step's index in [`Event::after_step`]. Events are stored in arrival order per channel; across
//! channels they are grouped in [`CHANNELS`] order, because the original app delivered each hub
//! on its own connection and their relative order is not meaningful.
//!
//! Responses and event payloads are normalised ([`crate::normalize`]); compare them with
//! [`crate::normalize::shape_eq`] after normalising the actual values with the replay's own
//! [`crate::normalize::Normalizer`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Default timeout for [`Step::wait_for`].
pub const DEFAULT_WAIT_TIMEOUT_SECS: u64 = 240;

/// Quiet period after each step, before the next request is sent.
pub const QUIET_MS: u64 = 750;

/// The original SignalR hubs, in the order events are grouped within a step.
pub const CHANNELS: [&str; 3] = ["TranslationRequests", "SettingUpdates", "JobProgress"];

/// One scenario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fixture {
    /// Scenario name (the file name without number and extension).
    pub name: String,
    /// Spec sections (and 01 use-case ids) this scenario covers, e.g. `"02 §Auth"`, `"01 A1"`.
    pub spec: Vec<String>,
    pub steps: Vec<Step>,
    /// Real-time events received while the steps ran.
    pub events: Vec<Event>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// What the step demonstrates (free text, for humans).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub request: Request,
    pub response: Response,
    /// Conditions to wait for after the response, before the quiet period.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wait_for: Vec<WaitFor>,
}

/// A request as sent by the recorder.
///
/// `headers` holds only meaningful headers:
/// - `content-type`: the body's media type (JSON bodies only);
/// - `x-api-key`: `"<apikey>"` for the API key generated earlier in the run, or a literal wrong
///   key;
/// - `cookie`: `"<cookie>"` when the session cookie (the last one set by a response, see
///   [`Response::headers`]) was sent.
///
/// No header means no credentials.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub method: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub query: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
}

/// A response as received.
///
/// - `content_type`: the media type without parameters (`application/json`, `text/plain`, …).
/// - `headers`: only `set-cookie`, as `"<cookie>"` (session cookie set) or `"<cleared>"`
///   (session cookie removed).
/// - `body`: parsed JSON for JSON media types, a string for `text/*`, `"<binary N bytes>"` for
///   anything else, `null` when empty. With `stream` set, the body is the first event of a
///   `text/event-stream` (its JSON data, values replaced by kind placeholders) and the stream
///   was closed after it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub stream: bool,
    pub body: Value,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Wait until `count` events on `channel` named `name` whose payload contains `payload`
/// (see [`payload_matches`]) have been received since the step started.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitFor {
    pub channel: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
    pub count: usize,
}

impl WaitFor {
    pub fn matches(&self, event: &Event) -> bool {
        event.channel == self.channel
            && event.name == self.name
            && self
                .payload
                .as_ref()
                .is_none_or(|subset| payload_matches(subset, &event.payload))
    }
}

/// One hub invocation pushed by the server.
///
/// `channel` is the SignalR hub, `name` the hub method. `payload` is the SSE payload the Rust
/// server sends for it (03): the single argument as is, or for `JobStateUpdated` the object
/// `{jobId, state}` built from its two positional arguments. `sse_topic`/`sse_event` name the SSE
/// equivalent (see [`sse_mapping`]); they are absent for hub methods with no SSE equivalent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub channel: String,
    pub name: String,
    pub payload: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sse_topic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sse_event: Option<String>,
    pub after_step: usize,
}

impl Event {
    /// Builds an event from a hub invocation, applying the 03 mapping.
    pub fn from_invocation(
        channel: &str,
        name: &str,
        arguments: Vec<Value>,
        after_step: usize,
    ) -> Self {
        let mapping = sse_mapping(channel, name);
        Self {
            channel: channel.to_owned(),
            name: name.to_owned(),
            payload: sse_payload(name, arguments),
            sse_topic: mapping.map(|(topic, _)| topic.to_owned()),
            sse_event: mapping.map(|(_, event)| event.to_owned()),
            after_step,
        }
    }
}

/// Hub method → SSE `(topic, event)` (03 §Events). `None` for methods without an SSE
/// equivalent (`JoinedGroup`/`LeftGroup` replies, which the recorder doesn't keep).
pub fn sse_mapping(channel: &str, name: &str) -> Option<(&'static str, &'static str)> {
    match (channel, name) {
        ("TranslationRequests", "RequestProgress") => {
            Some(("translation-requests", "RequestProgress"))
        }
        ("TranslationRequests", "LineTranslated") => {
            Some(("translation-requests", "LineTranslated"))
        }
        ("TranslationRequests", "ActiveTranslations") => {
            Some(("translation-requests", "ActiveTranslations"))
        }
        ("SettingUpdates", "SettingUpdate") => Some(("setting-updates", "SettingUpdate")),
        ("JobProgress", "JobStateUpdated") => Some(("job-progress", "JobStateUpdated")),
        _ => None,
    }
}

/// SSE payload for a hub invocation's arguments (03): `JobStateUpdated(jobId, state)` becomes
/// `{jobId, state}`, a single argument is used as is, anything else stays an array.
pub fn sse_payload(name: &str, mut arguments: Vec<Value>) -> Value {
    if name == "JobStateUpdated" && arguments.len() == 2 {
        let state = arguments.pop().unwrap_or(Value::Null);
        let job_id = arguments.pop().unwrap_or(Value::Null);
        let mut object = Map::new();
        object.insert("jobId".to_owned(), job_id);
        object.insert("state".to_owned(), state);
        return Value::Object(object);
    }
    if arguments.len() == 1 {
        return arguments.pop().unwrap_or(Value::Null);
    }
    Value::Array(arguments)
}

/// True when every key of `subset` (recursively for objects) has an equal value in `actual`.
/// Non-object values must be equal.
pub fn payload_matches(subset: &Value, actual: &Value) -> bool {
    match (subset, actual) {
        (Value::Object(subset), Value::Object(actual)) => subset.iter().all(|(key, value)| {
            actual
                .get(key)
                .is_some_and(|actual| payload_matches(value, actual))
        }),
        _ => subset == actual,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// 03 §Topic job-progress: two positional arguments become `{jobId, state}`.
    #[test]
    fn job_state_updated_maps_to_object() {
        let event = Event::from_invocation(
            "JobProgress",
            "JobStateUpdated",
            vec![json!("SyncMovieJob"), json!("Succeeded")],
            3,
        );
        assert_eq!(
            event.payload,
            json!({"jobId": "SyncMovieJob", "state": "Succeeded"})
        );
        assert_eq!(event.sse_topic.as_deref(), Some("job-progress"));
        assert_eq!(event.sse_event.as_deref(), Some("JobStateUpdated"));
    }

    /// 03 §Events: single-argument hub methods keep their argument as the payload.
    #[test]
    fn single_argument_is_payload() {
        let event = Event::from_invocation(
            "SettingUpdates",
            "SettingUpdate",
            vec![json!({"key": "radarr_settings_completed", "value": "true"})],
            0,
        );
        assert_eq!(event.payload["key"], "radarr_settings_completed");
        assert_eq!(event.sse_topic.as_deref(), Some("setting-updates"));
        assert!(sse_mapping("TranslationRequests", "JoinedGroup").is_none());
    }

    /// Fixture format (c1 brief §1): wait conditions match on a payload subset.
    #[test]
    fn wait_for_matches_payload_subset() {
        let wait = WaitFor {
            channel: "TranslationRequests".into(),
            name: "RequestProgress".into(),
            payload: Some(json!({"status": "Completed"})),
            count: 1,
        };
        let done = Event::from_invocation(
            "TranslationRequests",
            "RequestProgress",
            vec![json!({"id": 1, "status": "Completed", "progress": 100})],
            0,
        );
        let running = Event::from_invocation(
            "TranslationRequests",
            "RequestProgress",
            vec![json!({"id": 1, "status": "InProgress", "progress": 50})],
            0,
        );
        assert!(wait.matches(&done));
        assert!(!wait.matches(&running));
    }

    /// Fixture format (c1 brief §1): camelCase keys, empty collections omitted.
    #[test]
    fn fixture_round_trips_in_camel_case() {
        let fixture = Fixture {
            name: "example".into(),
            spec: vec!["02 §Version".into()],
            steps: vec![Step {
                note: None,
                request: Request {
                    method: "GET".into(),
                    path: "/api/version".into(),
                    query: BTreeMap::new(),
                    headers: BTreeMap::new(),
                    body: None,
                },
                response: Response {
                    status: 200,
                    content_type: Some("application/json".into()),
                    headers: BTreeMap::new(),
                    stream: false,
                    body: json!({"currentVersion": "<version>"}),
                },
                wait_for: vec![],
            }],
            events: vec![Event::from_invocation(
                "JobProgress",
                "JobStateUpdated",
                vec![],
                0,
            )],
        };
        let text = serde_json::to_value(&fixture).unwrap();
        assert_eq!(
            text["steps"][0]["response"]["contentType"],
            "application/json"
        );
        assert!(text["steps"][0]["request"].get("query").is_none());
        assert_eq!(text["events"][0]["afterStep"], 0);
        let back: Fixture = serde_json::from_value(text).unwrap();
        assert_eq!(back, fixture);
    }
}
