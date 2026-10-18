//! Normalisation of values that change between runs, and the shape comparison used by replay.
//!
//! [`Normalizer::normalize`] applies these rules, in this order, to every JSON value (request
//! and response bodies, query strings, event payloads):
//!
//! 1. **By key** (object members whose value is not `null`):
//!    - [`TIMESTAMP_KEYS`] → `"<timestamp>"` (server clocks: `createdAt`, `completedAt`, …;
//!      `dateAdded` is *not* in the list because it comes from the fixed mock data);
//!    - [`JOB_ID_KEYS`] holding a string of digits → `"<id>"` (Hangfire/queue job ids; job type
//!      names such as `jobId: "SyncMovieJob"` and numeric request ids are kept);
//!    - `currentVersion`, `latestVersion` → `"<version>"`;
//!    - `apiKey` → `"<apikey>"`;
//!    - `traceId` → `"<uuid>"`;
//!    - `stackTrace` → `"<text>"`;
//!    - `mediaHash` (non-empty) → `"<hash>"` (it hashes absolute paths).
//! 2. **Every string**:
//!    - each registered literal (see [`Normalizer::add`]) is replaced by its placeholder, longest
//!      literal first. The recorder registers the media root (`"<media>"`), the mock base URLs
//!      (`"<radarr>"`, `"<sonarr>"`, `"<openai>"`), the server base URL (`"<server>"`) and every
//!      API key generated during the run (`"<apikey>"`);
//!    - every UUID (`8-4-4-4-12` hex digits) → `"<uuid>"`;
//!    - `new job id <digits>` → `new job id <id>` (messages of `retry`/`resume`).
//!
//! Database ids are **not** normalised: scenarios run in a fixed order against a fresh
//! database, so they are deterministic and later requests refer to them.
//!
//! [`shape_only`] additionally replaces every leaf by a kind placeholder (`"<text>"`,
//! `"<number>"`, `"<bool>"`); the recorder uses it for log-stream entries.
//!
//! [`shape_eq`] compares an expected (recorded) value with an actual one that went through the
//! same normalisation: object key sets must be equal, arrays are compared element-wise, and a
//! placeholder in the expected value matches any value of its kind (see [`placeholder_kind`]).

use std::fmt;

use serde_json::{Map, Value};

pub const ID: &str = "<id>";
pub const TIMESTAMP: &str = "<timestamp>";
pub const UUID: &str = "<uuid>";
pub const APIKEY: &str = "<apikey>";
pub const COOKIE: &str = "<cookie>";
pub const COOKIE_CLEARED: &str = "<cleared>";
pub const VERSION: &str = "<version>";
pub const TEXT: &str = "<text>";
pub const NUMBER: &str = "<number>";
pub const BOOL: &str = "<bool>";
pub const HASH: &str = "<hash>";
pub const MEDIA: &str = "<media>";
pub const RADARR: &str = "<radarr>";
pub const SONARR: &str = "<sonarr>";
pub const OPENAI: &str = "<openai>";
pub const SERVER: &str = "<server>";

/// Keys whose non-null values are server timestamps.
pub const TIMESTAMP_KEYS: [&str; 10] = [
    "createdAt",
    "updatedAt",
    "completedAt",
    "lastLoginAt",
    "nextExecution",
    "lastExecution",
    "timestamp",
    "date",
    "formattedTime",
    "formattedDate",
];

/// Keys that hold job-store ids.
pub const JOB_ID_KEYS: [&str; 3] = ["jobId", "lastJobId", "currentJobId"];

const JOB_ID_MESSAGE: &str = "new job id ";

/// What a placeholder in an expected value accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceholderKind {
    /// A number or a string.
    Id,
    String,
    Number,
    Bool,
}

/// Kind of a value-level placeholder, or `None` if `value` is not one. Environment tokens
/// (`<media>`, `<radarr>`, …) are not value placeholders: they appear inside strings and are
/// compared literally after normalisation.
pub fn placeholder_kind(value: &str) -> Option<PlaceholderKind> {
    match value {
        ID => Some(PlaceholderKind::Id),
        NUMBER => Some(PlaceholderKind::Number),
        BOOL => Some(PlaceholderKind::Bool),
        TIMESTAMP | UUID | APIKEY | COOKIE | COOKIE_CLEARED | VERSION | TEXT | HASH => {
            Some(PlaceholderKind::String)
        }
        _ => None,
    }
}

/// Replaces run-specific values by placeholders (see the module docs).
#[derive(Debug, Clone, Default)]
pub struct Normalizer {
    /// `(literal, placeholder)` in registration order.
    substitutions: Vec<(String, String)>,
}

impl Normalizer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder form of [`Normalizer::add`].
    pub fn with(mut self, literal: impl Into<String>, placeholder: &str) -> Self {
        self.add(literal, placeholder);
        self
    }

    /// Registers a literal that every string replaces by `placeholder`. Several literals may
    /// share a placeholder; [`Normalizer::expand`] uses the one registered last.
    pub fn add(&mut self, literal: impl Into<String>, placeholder: &str) {
        let literal = literal.into();
        if literal.is_empty() || self.substitutions.iter().any(|(l, _)| *l == literal) {
            return;
        }
        self.substitutions.push((literal, placeholder.to_owned()));
    }

    pub fn normalize(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.normalize_str(text)),
            Value::Array(items) => Value::Array(items.iter().map(|v| self.normalize(v)).collect()),
            Value::Object(members) => Value::Object(
                members
                    .iter()
                    .map(|(key, value)| (key.clone(), self.normalize_member(key, value)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn normalize_member(&self, key: &str, value: &Value) -> Value {
        if value.is_null() {
            return Value::Null;
        }
        let placeholder = match key {
            _ if TIMESTAMP_KEYS.contains(&key) => Some(TIMESTAMP),
            _ if JOB_ID_KEYS.contains(&key) => value
                .as_str()
                .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
                .map(|_| ID),
            "currentVersion" | "latestVersion" => Some(VERSION),
            "apiKey" => Some(APIKEY),
            "traceId" => Some(UUID),
            "stackTrace" => Some(TEXT),
            "mediaHash" => value.as_str().filter(|hash| !hash.is_empty()).map(|_| HASH),
            _ => None,
        };
        match placeholder {
            Some(placeholder) => Value::String(placeholder.to_owned()),
            None => self.normalize(value),
        }
    }

    pub fn normalize_str(&self, text: &str) -> String {
        let mut substitutions: Vec<&(String, String)> = self.substitutions.iter().collect();
        substitutions.sort_by_key(|(literal, _)| std::cmp::Reverse(literal.len()));
        let mut out = text.to_owned();
        for (literal, placeholder) in substitutions {
            if out.contains(literal.as_str()) {
                out = out.replace(literal.as_str(), placeholder);
            }
        }
        replace_job_id_messages(&replace_uuids(&out))
    }

    /// Inverse of the literal substitutions: replaces placeholders by the literal registered
    /// last for them. Use it on recorded requests before sending them.
    pub fn expand(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.expand_str(text)),
            Value::Array(items) => Value::Array(items.iter().map(|v| self.expand(v)).collect()),
            Value::Object(members) => Value::Object(
                members
                    .iter()
                    .map(|(key, value)| (key.clone(), self.expand(value)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    pub fn expand_str(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for (literal, placeholder) in self.substitutions.iter().rev() {
            if out.contains(placeholder.as_str()) {
                out = out.replace(placeholder.as_str(), literal);
            }
        }
        out
    }
}

fn is_uuid_at(bytes: &[u8], start: usize) -> bool {
    const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
    let mut index = start;
    for (n, len) in GROUPS.iter().enumerate() {
        if n > 0 {
            if bytes.get(index) != Some(&b'-') {
                return false;
            }
            index += 1;
        }
        for _ in 0..*len {
            if !bytes.get(index).is_some_and(u8::is_ascii_hexdigit) {
                return false;
            }
            index += 1;
        }
    }
    let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
    let after_ok = bytes.get(index).is_none_or(|b| !b.is_ascii_alphanumeric());
    before_ok && after_ok
}

fn replace_uuids(text: &str) -> String {
    const LEN: usize = 36;
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut index = 0;
    while index + LEN <= bytes.len() {
        if text.is_char_boundary(index) && is_uuid_at(bytes, index) {
            out.push_str(&text[last..index]);
            out.push_str(UUID);
            index += LEN;
            last = index;
        } else {
            index += 1;
        }
    }
    out.push_str(&text[last..]);
    out
}

fn replace_job_id_messages(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(found) = rest.find(JOB_ID_MESSAGE) {
        let after = found + JOB_ID_MESSAGE.len();
        let digits = rest[after..].bytes().take_while(u8::is_ascii_digit).count();
        out.push_str(&rest[..after]);
        if digits > 0 {
            out.push_str(ID);
        }
        rest = &rest[after + digits..];
    }
    out.push_str(rest);
    out
}

/// Replaces every leaf by a kind placeholder, keeping the structure (and `null`s).
pub fn shape_only(value: &Value) -> Value {
    match value {
        Value::String(_) => Value::String(TEXT.to_owned()),
        Value::Number(_) => Value::String(NUMBER.to_owned()),
        Value::Bool(_) => Value::String(BOOL.to_owned()),
        Value::Array(items) => Value::Array(items.iter().map(shape_only).collect()),
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(key, value)| (key.clone(), shape_only(value)))
                .collect::<Map<_, _>>(),
        ),
        Value::Null => Value::Null,
    }
}

/// One difference found by [`shape_eq`].
#[derive(Debug, Clone, PartialEq)]
pub struct Mismatch {
    /// JSON-pointer-like path, e.g. `/items/0/title`.
    pub path: String,
    pub reason: String,
    pub expected: Value,
    pub actual: Value,
}

/// All differences between two values.
#[derive(Debug, Clone, PartialEq)]
pub struct Diff {
    pub mismatches: Vec<Mismatch>,
}

impl fmt::Display for Diff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for mismatch in &self.mismatches {
            writeln!(
                f,
                "{}: {} (expected {}, actual {})",
                if mismatch.path.is_empty() {
                    "/"
                } else {
                    &mismatch.path
                },
                mismatch.reason,
                mismatch.expected,
                mismatch.actual
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for Diff {}

/// Compares `expected` with `actual` (both normalised): same object keys, same array lengths,
/// equal scalars, and placeholders in `expected` matching any value of their kind.
pub fn shape_eq(expected: &Value, actual: &Value) -> Result<(), Diff> {
    let mut mismatches = Vec::new();
    compare(expected, actual, String::new(), &mut mismatches);
    if mismatches.is_empty() {
        Ok(())
    } else {
        Err(Diff { mismatches })
    }
}

fn compare(expected: &Value, actual: &Value, path: String, out: &mut Vec<Mismatch>) {
    let mut mismatch = |reason: String| {
        out.push(Mismatch {
            path: path.clone(),
            reason,
            expected: expected.clone(),
            actual: actual.clone(),
        })
    };
    if let Value::String(text) = expected
        && let Some(kind) = placeholder_kind(text)
    {
        let ok = match (kind, actual) {
            (_, Value::String(actual)) if actual == text => true,
            (PlaceholderKind::Id, Value::Number(_) | Value::String(_)) => true,
            (PlaceholderKind::String, Value::String(_)) => true,
            (PlaceholderKind::Number, Value::Number(_)) => true,
            (PlaceholderKind::Bool, Value::Bool(_)) => true,
            _ => false,
        };
        if !ok {
            mismatch(format!("placeholder {text} does not match"));
        }
        return;
    }
    match (expected, actual) {
        (Value::Object(expected), Value::Object(actual)) => {
            let missing: Vec<&String> = expected
                .keys()
                .filter(|k| !actual.contains_key(*k))
                .collect();
            let extra: Vec<&String> = actual
                .keys()
                .filter(|k| !expected.contains_key(*k))
                .collect();
            if !missing.is_empty() || !extra.is_empty() {
                out.push(Mismatch {
                    path: path.clone(),
                    reason: format!("key sets differ: missing {missing:?}, unexpected {extra:?}"),
                    expected: Value::Object(expected.clone()),
                    actual: Value::Object(actual.clone()),
                });
            }
            for (key, value) in expected {
                if let Some(actual) = actual.get(key) {
                    compare(value, actual, format!("{path}/{key}"), out);
                }
            }
        }
        (Value::Array(expected_items), Value::Array(actual_items)) => {
            if expected_items.len() != actual_items.len() {
                mismatch(format!(
                    "array length {} != {}",
                    expected_items.len(),
                    actual_items.len()
                ));
                return;
            }
            for (index, (e, a)) in expected_items.iter().zip(actual_items).enumerate() {
                compare(e, a, format!("{path}/{index}"), out);
            }
        }
        _ if expected == actual => {}
        _ => mismatch("values differ".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn normalizer() -> Normalizer {
        Normalizer::new()
            .with("/tmp/media-abc", MEDIA)
            .with("http://127.0.0.1:4100", RADARR)
            .with("old-key", APIKEY)
            .with("new-key", APIKEY)
    }

    /// 02 §Translation requests: server timestamps and job ids change per run, request ids don't.
    #[test]
    fn normalizes_timestamps_and_job_ids_by_key() {
        let value = json!({
            "id": 4,
            "jobId": "17",
            "createdAt": "2026-10-18T10:00:00Z",
            "completedAt": null,
            "dateAdded": "2020-01-02T03:04:05Z",
            "events": [{"createdAt": "2026-10-18T10:00:01Z"}]
        });
        let normalized = normalizer().normalize(&value);
        assert_eq!(
            normalized,
            json!({
                "id": 4,
                "jobId": "<id>",
                "createdAt": "<timestamp>",
                "completedAt": null,
                "dateAdded": "2020-01-02T03:04:05Z",
                "events": [{"createdAt": "<timestamp>"}]
            })
        );
    }

    /// 03 §job-progress: `jobId` is the job type name there and must survive; the
    /// `/translate/file` response's numeric `jobId` is a request id and survives too.
    #[test]
    fn keeps_job_type_names_and_numeric_job_ids() {
        let n = normalizer();
        assert_eq!(
            n.normalize(&json!({"jobId": "SyncMovieJob"}))["jobId"],
            "SyncMovieJob"
        );
        assert_eq!(n.normalize(&json!({"jobId": 3}))["jobId"], 3);
    }

    /// 02 §Auth (`apiKey`), §Version, §Media (paths under the temp media root, 05 §1).
    #[test]
    fn substitutes_literals_and_keys() {
        let n = normalizer();
        let value = json!({
            "apiKey": "whatever",
            "currentVersion": "1.2.3",
            "path": "/tmp/media-abc/movies/Inception (2010)",
            "radarr_url": "http://127.0.0.1:4100",
            "api_key": "new-key",
            "stackTrace": "at Foo()",
            "mediaHash": "abc=",
            "traceId": "00-abc-def-00"
        });
        assert_eq!(
            n.normalize(&value),
            json!({
                "apiKey": "<apikey>",
                "currentVersion": "<version>",
                "path": "<media>/movies/Inception (2010)",
                "radarr_url": "<radarr>",
                "api_key": "<apikey>",
                "stackTrace": "<text>",
                "mediaHash": "<hash>",
                "traceId": "<uuid>"
            })
        );
        assert_eq!(n.normalize(&json!({"mediaHash": ""}))["mediaHash"], "");
    }

    /// Normalisation rules: UUIDs anywhere in strings, and job ids in retry/resume messages
    /// (02 §Translation requests).
    #[test]
    fn replaces_uuids_and_job_id_messages() {
        let n = Normalizer::new();
        assert_eq!(
            n.normalize_str("id 3fa85f64-5717-4562-b3fc-2c963f66afa6."),
            "id <uuid>."
        );
        assert_eq!(
            n.normalize_str("x3fa85f64-5717-4562-b3fc-2c963f66afa6"),
            "x3fa85f64-5717-4562-b3fc-2c963f66afa6"
        );
        assert_eq!(
            n.normalize_str("Translation request with id 2 has been resumed, new job id 41"),
            "Translation request with id 2 has been resumed, new job id <id>"
        );
        assert_eq!(n.normalize_str("ünïcode ok"), "ünïcode ok");
    }

    /// Replay support: placeholders expand back to the latest literal (the current API key).
    #[test]
    fn expand_uses_latest_literal() {
        let n = normalizer();
        assert_eq!(
            n.expand(&json!({"path": "<media>/tv", "key": "<apikey>"})),
            json!({"path": "/tmp/media-abc/tv", "key": "new-key"})
        );
    }

    /// 02 §Logs: stream entries are compared by shape only.
    #[test]
    fn shape_only_replaces_leaves() {
        assert_eq!(
            shape_only(&json!({"a": "x", "b": 2, "c": [true, null]})),
            json!({"a": "<text>", "b": "<number>", "c": ["<bool>", null]})
        );
    }

    /// shape_eq (c1 brief §1): placeholders match values of their kind.
    #[test]
    fn shape_eq_accepts_placeholders() {
        let expected = json!({"id": "<id>", "at": "<timestamp>", "n": "<number>", "ok": "<bool>", "path": "<media>/x"});
        let actual = json!({"id": 7, "at": "2026-01-01T00:00:00Z", "n": 1.5, "ok": false, "path": "<media>/x"});
        assert!(shape_eq(&expected, &actual).is_ok());
        assert!(shape_eq(&json!("<id>"), &json!("12")).is_ok());
        assert!(shape_eq(&json!("<timestamp>"), &json!("<timestamp>")).is_ok());
    }

    /// shape_eq (c1 brief §1): key sets, kinds, array lengths and scalars must match.
    #[test]
    fn shape_eq_reports_differences() {
        let diff = shape_eq(
            &json!({"a": 1, "b": "<timestamp>", "c": [1, 2], "d": "x"}),
            &json!({"a": 1, "b": 5, "c": [1], "e": "x"}),
        )
        .unwrap_err();
        let paths: Vec<&str> = diff.mismatches.iter().map(|m| m.path.as_str()).collect();
        assert_eq!(paths, ["", "/b", "/c"]);
        assert!(diff.to_string().contains("key sets differ"));
        assert!(shape_eq(&json!([{"a": 1}]), &json!([{"a": 2}])).is_err());
        assert!(shape_eq(&json!(null), &json!("x")).is_err());
    }
}
