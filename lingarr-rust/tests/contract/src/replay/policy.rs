//! Narrow, decision-cited allowances; unfinished routes are a separate data set.
use crate::{
    fixture::{Fixture, Response, Step},
    mocks::data::MOVIES,
};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
pub struct Allowance {
    pub id: String,
    pub steps: std::collections::BTreeMap<String, Vec<usize>>,
    pub path: Option<String>,
    pub effect: String,
    pub decision: String,
}
#[derive(Debug, Deserialize)]
pub struct Route {
    pub prefix: String,
    pub owner: String,
}
#[derive(Debug, Deserialize)]
pub struct Dependency {
    pub file: String,
    pub step: usize,
    pub prefix: String,
    pub reason: String,
}
#[derive(Debug, Deserialize)]
pub struct Pending {
    pub routes: Vec<Route>,
    pub dependencies: Vec<Dependency>,
}
pub struct Policy {
    pub allow: Vec<Allowance>,
    pub pending: Pending,
}

pub fn prefix_matches(path: &str, prefix: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|tail| tail.starts_with('/'))
}
impl Policy {
    pub fn load() -> Result<Self> {
        let policy = Self {
            allow: serde_json::from_str(include_str!("../../allow.json"))?,
            pending: serde_json::from_str(include_str!("../../pending.json"))?,
        };
        let mut ids = std::collections::HashSet::new();
        for row in &policy.allow {
            ensure!(ids.insert(&row.id), "duplicate allowance {}", row.id);
            ensure!(
                !row.steps.is_empty()
                    && !row.effect.is_empty()
                    && (row.decision.starts_with("09 Q")
                        || row.decision.starts_with("09 decision ")),
                "allowance {} must cite 09",
                row.id
            );
        }
        for dependency in &policy.pending.dependencies {
            ensure!(
                policy
                    .pending
                    .routes
                    .iter()
                    .any(|r| r.prefix == dependency.prefix),
                "dependency without pending route"
            );
        }
        Ok(policy)
    }
    pub fn applies(&self, id: &str, file: &str, index: usize, step: &Step) -> bool {
        self.allow.iter().any(|a| {
            a.id == id
                && a.steps
                    .get(file)
                    .is_some_and(|indices| indices.contains(&index))
                && a.path
                    .as_ref()
                    .is_none_or(|p| prefix_matches(&step.request.path, p))
        })
    }
    pub fn pending(&self, file: &str, index: usize, step: &Step) -> Option<String> {
        if let Some(route) = self
            .pending
            .routes
            .iter()
            .find(|r| prefix_matches(&step.request.path, &r.prefix))
        {
            return Some(format!("{}: pending route {}", route.owner, route.prefix));
        }
        self.pending
            .dependencies
            .iter()
            .find(|d| d.file == file && d.step == index)
            .map(|d| {
                let owner = &self
                    .pending
                    .routes
                    .iter()
                    .find(|r| r.prefix == d.prefix)
                    .unwrap()
                    .owner;
                format!("{owner}: dependency {}: {}", d.prefix, d.reason)
            })
    }
    /// Adapt the expectation only for a permitted alternative. The final comparison
    /// still uses the unchanged shape_eq, including the entire response envelope.
    pub fn expected(
        &self,
        file: &str,
        index: usize,
        fixture: &Fixture,
        actual: &Response,
    ) -> (Response, Vec<String>) {
        let step = &fixture.steps[index];
        let mut expected = step.response.clone();
        let mut used = Vec::new();
        for row in &self.allow {
            if !self.applies(&row.id, file, index, step) {
                continue;
            }
            let before = expected.clone();
            match row.id.as_str() {
                "anonymous-signup"
                    if [401, 403].contains(&actual.status)
                        && actual.headers.is_empty()
                        && (actual.body.is_null()
                            || message(&actual.body)
                            || actual.body
                                == json!({"message":"Authentication required","authenticated":false})) =>
                {
                    expected.status = actual.status;
                    expected.headers.clear();
                    expected.content_type = if actual.body.is_null() {
                        None
                    } else {
                        Some("application/json".into())
                    };
                    expected.body = if actual.body.is_null() {
                        Value::Null
                    } else if message(&actual.body) {
                        json!({"message":"<text>"})
                    } else {
                        actual.body.clone()
                    };
                }
                "edited-password" if actual.status == 200 => {
                    expected.status = 200;
                    expected.content_type = None;
                    expected.body = Value::Null;
                    expected
                        .headers
                        .insert("set-cookie".into(), "<cookie>".into());
                }
                "deleted-user-cookie" if actual.status == 401 => {
                    expected.status = 401;
                    expected.content_type = Some("application/json".into());
                    expected.body =
                        json!({"message":"Authentication required","authenticated":false});
                    expected.headers.clear();
                    expected
                        .headers
                        .insert("set-cookie".into(), "<cleared>".into());
                }
                "single-target" if actual.status == 400 && message(&actual.body) => {
                    message_error(&mut expected, 400)
                }
                "completed-cancel"
                    if index == 28 && actual.status == 400 && message(&actual.body) =>
                {
                    message_error(&mut expected, 400)
                }
                "completed-cancel"
                    if index == 29 && actual.body.get("status") == Some(&json!("Completed")) =>
                {
                    expected.body = fixture.steps[27].response.body.clone();
                }
                "active-remove"
                    if step
                        .request
                        .body
                        .as_ref()
                        .and_then(|v| v.get("status"))
                        .and_then(Value::as_str)
                        .is_some_and(|s| s == "Pending" || s == "InProgress")
                        && actual.status == 400
                        && message(&actual.body) =>
                {
                    message_error(&mut expected, 400)
                }
                "binding-errors"
                    if expected.status == 400
                        && expected.body.get("errors").is_some()
                        && actual.status == 400
                        && actual
                            .content_type
                            .as_deref()
                            .is_some_and(|s| s.contains("json")) =>
                {
                    expected.content_type = actual.content_type.clone();
                    expected.body = actual.body.clone();
                }
                "setting-envelope"
                    if expected.content_type.as_deref() == Some("text/plain")
                        && actual.content_type.as_deref() == Some("application/json") =>
                {
                    if expected.status == 400 && message(&actual.body) {
                        expected.content_type = Some("application/json".into());
                        expected.body = json!({"message":expected.body});
                    } else if expected.status == 200 && step.request.method == "GET" {
                        expected.content_type = Some("application/json".into());
                        if message(&actual.body) {
                            expected.body = json!({"message":expected.body});
                        }
                    }
                }
                "removed-provider-key" if index == 11 && actual.status == 400 => {
                    message_error(&mut expected, 400);
                    expected.body = json!({"message":"Setting could not be updated."});
                }
                "removed-provider-key" if index == 13 => {
                    if let Some(body) = expected.body.as_object_mut() {
                        body.remove("deepl_api_key");
                    }
                }
                "directory-error"
                    if expected.status == 404
                        && actual.content_type.as_deref() == Some("application/json") =>
                {
                    expected.content_type = Some("application/json".into());
                    expected.body = json!({"message":expected.body});
                }
                "request-order" => {
                    if let Some(items) =
                        expected.body.get_mut("items").and_then(Value::as_array_mut)
                    {
                        items.reverse();
                    }
                }
                "image-parent" => walk(&mut expected.body, &mut |v| {
                    if let Some(images) = v.get_mut("images").and_then(Value::as_array_mut) {
                        for image in images {
                            if let Some(o) = image.as_object_mut() {
                                o.remove("movie");
                            }
                        }
                    }
                }),
                "movie-count" => {
                    let search = step
                        .request
                        .query
                        .get("searchQuery")
                        .map(|s| s.to_lowercase())
                        .unwrap_or_default();
                    let missing = MOVIES
                        .iter()
                        .filter(|m| m.file.is_none() && m.title.to_lowercase().contains(&search))
                        .count() as u64;
                    if let Some(count) = expected.body.get_mut("totalCount")
                        && let Some(n) = count.as_u64()
                    {
                        *count = json!(n + missing);
                    }
                }
                "show-path" => {
                    if let Some(items) =
                        expected.body.get_mut("items").and_then(Value::as_array_mut)
                    {
                        for item in items {
                            if let Some(path) = item.get_mut("path")
                                && let Some(s) = path.as_str()
                                && s.starts_with("/media/tv")
                            {
                                *path = json!(s.replacen("/media/tv", "<media>/tv", 1));
                            }
                        }
                    }
                }
                "utc-date" => walk(&mut expected.body, &mut |v| {
                    if let Some(date) = v.get_mut("dateAdded")
                        && let Some(s) = date.as_str()
                        && !s.ends_with('Z')
                    {
                        *date = json!(format!("{s}Z"));
                    }
                }),
                "unknown-job" if actual.status == 404 && actual.body.is_null() => {
                    expected.status = 404;
                }
                "unknown-job" if actual.status == 404 && message(&actual.body) => {
                    message_error(&mut expected, 404)
                }
                "statistics" => {
                    if let Some(o) = expected.body.as_object_mut() {
                        o.remove("translationsByModel");
                        o.retain(|key, _| !key.ends_with("Json"));
                        let mut pairs = serde_json::Map::new();
                        if let Some(languages) = o
                            .get_mut("subtitlesByLanguage")
                            .and_then(Value::as_object_mut)
                        {
                            languages.retain(|key, value| {
                                if key.contains(':') {
                                    pairs.insert(key.clone(), value.clone());
                                    false
                                } else {
                                    true
                                }
                            });
                        }
                        o.insert("languagePairs".into(), Value::Object(pairs));
                    }
                }
                "log-level" => {
                    if let Some(o) = expected.body.as_object_mut() {
                        o.remove("LogLevel");
                    }
                }
                "job-state" => copy_states(&mut expected.body, &actual.body),
                "default-provider" => {
                    if let Some(v) = expected.body.get_mut("service_type") {
                        *v = json!("[\"openai\"]");
                    }
                }
                _ => {}
            }
            if expected != before {
                used.push(format!("{} ({})", row.id, row.decision));
            }
        }
        (expected, used)
    }
}
fn message(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == 1 && o.get("message").is_some_and(Value::is_string))
}
fn message_error(response: &mut Response, status: u16) {
    response.status = status;
    response.content_type = Some("application/json".into());
    response.body = json!({"message":"<text>"});
    response.headers.clear();
}
fn walk(value: &mut Value, f: &mut impl FnMut(&mut Value)) {
    f(value);
    match value {
        Value::Object(o) => {
            for v in o.values_mut() {
                walk(v, f);
            }
        }
        Value::Array(a) => {
            for v in a {
                walk(v, f);
            }
        }
        _ => {}
    }
}
fn copy_states(expected: &mut Value, actual: &Value) {
    match (expected, actual) {
        (Value::Object(e), Value::Object(a)) => {
            if let Some(state) = a.get("currentState").and_then(Value::as_str)
                && [
                    "Enqueued",
                    "Planned",
                    "Scheduled",
                    "Processing",
                    "Succeeded",
                    "Failed",
                    "Cancelled",
                ]
                .contains(&state)
                && e.contains_key("currentState")
            {
                e.insert("currentState".into(), json!(state));
            }
            for (key, v) in e {
                if let Some(a) = a.get(key) {
                    copy_states(v, a);
                }
            }
        }
        (Value::Array(e), Value::Array(a)) => {
            for (e, a) in e.iter_mut().zip(a) {
                copy_states(e, a);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pending_is_explicit_and_prefixes_have_boundaries() {
        let p = Policy::load().unwrap();
        assert!(prefix_matches("/api/translate/file", "/api/translate"));
        assert!(!prefix_matches("/api/translationRequest", "/api/translate"));
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../fixtures/04-integrations-media.json"))
                .unwrap();
        assert!(
            p.pending("04-integrations-media.json", 3, &fixture.steps[3])
                .unwrap()
                .contains("waitFor")
        );
        assert!(
            p.pending("04-integrations-media.json", 4, &fixture.steps[4])
                .is_none()
        );
        assert!(
            p.pending("04-integrations-media.json", 6, &fixture.steps[6])
                .unwrap()
                .contains("W2-api")
        );
    }
    #[test]
    fn allowances_are_scoped_and_cite_decisions() {
        let p = Policy::load().unwrap();
        assert_eq!(p.allow.len(), 25); // README rows, default, directory envelope, dropped provider key, Q45.
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../fixtures/01-onboarding-auth.json")).unwrap();
        assert!(p.applies(
            "anonymous-signup",
            "01-onboarding-auth.json",
            42,
            &fixture.steps[42]
        ));
        assert!(!p.applies(
            "anonymous-signup",
            "01-onboarding-auth.json",
            7,
            &fixture.steps[7]
        ));
        let mut actual = fixture.steps[42].response.clone();
        actual.status = 500;
        let (expected, used) = p.expected("01-onboarding-auth.json", 42, &fixture, &actual);
        assert!(used.is_empty());
        assert_eq!(expected.status, 200);
        actual.status = 401;
        actual.headers.clear();
        let (expected, used) = p.expected("01-onboarding-auth.json", 42, &fixture, &actual);
        assert_eq!(used.len(), 1);
        assert_eq!(expected.status, 401);
    }
    /// 09 Q37 and decision 16: scope and envelope changes must not hide regressions.
    #[test]
    fn setting_allowances_keep_status_and_other_fields_strict() {
        let p = Policy::load().unwrap();
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../fixtures/02-settings.json")).unwrap();
        let mut actual = fixture.steps[15].response.clone();
        actual.status = 400;
        actual.content_type = Some("application/json".into());
        actual.body = json!({"message":"single target required"});
        let (expected, used) = p.expected("02-settings.json", 15, &fixture, &actual);
        assert_eq!(used.len(), 1);
        assert!(crate::normalize::shape_eq(&json!(expected), &json!(actual)).is_ok());
        actual.body["unexpected"] = json!(true);
        let (expected, _) = p.expected("02-settings.json", 15, &fixture, &actual);
        assert!(crate::normalize::shape_eq(&json!(expected), &json!(actual)).is_err());
        actual.status = 500;
        let (expected, _) = p.expected("02-settings.json", 15, &fixture, &actual);
        assert_eq!(expected.status, 200);
    }
    #[test]
    fn settings_error_envelopes_preserve_the_recorded_message() {
        let p = Policy::load().unwrap();
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../fixtures/02-settings.json")).unwrap();
        for index in [3, 6, 8, 12] {
            let mut actual = fixture.steps[index].response.clone();
            actual.content_type = Some("application/json".into());
            actual.body = json!({"message":actual.body});
            let (expected, used) = p.expected("02-settings.json", index, &fixture, &actual);
            assert_eq!(expected, actual);
            assert_eq!(used.len(), 1);
            actual.body = json!({"message":"Internal error"});
            let (expected, _) = p.expected("02-settings.json", index, &fixture, &actual);
            assert!(crate::normalize::shape_eq(&json!(expected), &json!(actual)).is_err());
        }
    }

    #[test]
    fn anonymous_signup_does_not_allow_lost_onboarding_state() {
        let p = Policy::load().unwrap();
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../fixtures/01-onboarding-auth.json")).unwrap();
        let mut actual = fixture.steps[42].response.clone();
        actual.status = 403;
        actual.content_type = Some("application/json".into());
        actual.headers.clear();
        actual.body = json!({"message":"Onboarding required","onboardingRequired":true});
        let (expected, used) = p.expected("01-onboarding-auth.json", 42, &fixture, &actual);
        assert!(used.is_empty());
        assert!(crate::normalize::shape_eq(&json!(expected), &json!(actual)).is_err());
    }

    /// Capability-only rows never exempt their recorded response (09 Q2 / decision 10).
    #[test]
    fn capability_rows_grant_no_response_bypass_and_selectors_exist() {
        let p = Policy::load().unwrap();
        for row in &p.allow {
            for (file, indices) in &row.steps {
                let fixture: Fixture = serde_json::from_slice(
                    &std::fs::read(
                        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("fixtures")
                            .join(file),
                    )
                    .unwrap(),
                )
                .unwrap();
                assert!(!indices.is_empty(), "{} has no selected steps", row.id);
                for index in indices {
                    assert!(
                        *index < fixture.steps.len(),
                        "{} selector out of bounds",
                        row.id
                    );
                }
            }
        }
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../fixtures/01-onboarding-auth.json")).unwrap();
        let mut actual = fixture.steps[35].response.clone();
        actual.status = 500;
        let (expected, used) = p.expected("01-onboarding-auth.json", 35, &fixture, &actual);
        assert_eq!(expected.status, 200);
        assert!(used.is_empty());
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../fixtures/06-schedule-webhooks.json")).unwrap();
        let mut actual = fixture.steps[9].response.clone();
        actual.status = 404;
        let (expected, used) = p.expected("06-schedule-webhooks.json", 9, &fixture, &actual);
        assert_eq!(expected, actual);
        assert_eq!(used.len(), 1);
    }
    /// 09 decisions 9/12 and 07: dropped DeepL settings cannot survive the baseline.
    #[test]
    fn removed_provider_key_allowance_preserves_other_settings() {
        let p = Policy::load().unwrap();
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../fixtures/02-settings.json")).unwrap();
        let mut actual = fixture.steps[11].response.clone();
        actual.status = 400;
        actual.content_type = Some("application/json".into());
        actual.body = json!({"message":"Setting could not be updated."});
        let (expected, used) = p.expected("02-settings.json", 11, &fixture, &actual);
        assert_eq!(used.len(), 1);
        assert_eq!(expected, actual);
        let actual = fixture.steps[13].response.clone();
        let (expected, _) = p.expected("02-settings.json", 13, &fixture, &actual);
        assert_eq!(
            expected.body,
            json!({"local_ai_api_key":"contract-local-key"})
        );
    }
    /// 09 Q45: every deleted-session rejection must clear the cookie.
    #[test]
    fn deleted_user_cookie_allowance_is_exact_and_scoped() {
        let p = Policy::load().unwrap();
        let file = "01-onboarding-auth.json";
        let fixture: Fixture =
            serde_json::from_str(include_str!("../../fixtures/01-onboarding-auth.json")).unwrap();
        for index in 29..=31 {
            assert!(p.applies("deleted-user-cookie", file, index, &fixture.steps[index]));
            let mut actual = fixture.steps[index].response.clone();
            actual.status = 401;
            actual.content_type = Some("application/json".into());
            actual.body = json!({"message":"Authentication required","authenticated":false});
            actual.headers.clear();
            actual
                .headers
                .insert("set-cookie".into(), "<cleared>".into());
            let (expected, used) = p.expected(file, index, &fixture, &actual);
            assert_eq!(expected, actual);
            assert_eq!(used, vec!["deleted-user-cookie (09 Q45)"]);
            for marker in [None, Some("<cookie>")] {
                actual.headers.clear();
                if let Some(marker) = marker {
                    actual.headers.insert("set-cookie".into(), marker.into());
                }
                let (expected, _) = p.expected(file, index, &fixture, &actual);
                assert_eq!(expected.headers["set-cookie"], "<cleared>");
                assert_ne!(expected.headers, actual.headers, "Q45 requires clearing");
            }
            actual
                .headers
                .insert("set-cookie".into(), "<cleared>".into());
            for body in [
                json!({"message":"different","authenticated":false}),
                json!({"message":"Authentication required","authenticated":true}),
                json!({"message":"Authentication required","authenticated":false,"extra":true}),
            ] {
                actual.body = body;
                let (expected, _) = p.expected(file, index, &fixture, &actual);
                assert!(crate::normalize::shape_eq(&json!(expected), &json!(actual)).is_err());
            }
            actual.body = json!({"message":"Authentication required","authenticated":false});
            actual.content_type = Some("text/plain".into());
            let (expected, _) = p.expected(file, index, &fixture, &actual);
            assert!(crate::normalize::shape_eq(&json!(expected), &json!(actual)).is_err());
            actual.status = 500;
            let (expected, used) = p.expected(file, index, &fixture, &actual);
            assert_eq!(expected, fixture.steps[index].response);
            assert!(used.is_empty());
        }
        for index in [28, 32, 33] {
            assert!(!p.applies("deleted-user-cookie", file, index, &fixture.steps[index]));
        }
        assert!(!p.applies(
            "deleted-user-cookie",
            "02-settings.json",
            29,
            &fixture.steps[29]
        ));
    }
}
