//! Narrow, decision-cited allowances; unfinished routes are a separate data set.
use super::reconcile::{self, ImageIds};
use crate::{
    fixture::{Fixture, Response, Step},
    mocks::data::MOVIES,
};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Mutex;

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
    /// Decision 18: image row ids learned across steps, by (media, cover type).
    images: Mutex<ImageIds>,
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
            images: Mutex::default(),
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
    /// The actual response as compared: only decision 3/Q30 touches it, by turning
    /// the actual job id of a resume/retry message into the same `<job-id>` token.
    pub fn actual(&self, file: &str, index: usize, step: &Step, actual: &Response) -> Response {
        let mut actual = actual.clone();
        if self.applies("job-ids", file, index, step) {
            reconcile::tokenise_job_ids(&mut actual.body);
            reconcile::tokenise_job_fields(&mut actual.body);
        }
        actual
    }
    /// Learn and validate image identities before the raw response shortcut.
    pub fn image_identity_matches(
        &self,
        file: &str,
        index: usize,
        fixture: &Fixture,
        actual: &Response,
    ) -> bool {
        let step = &fixture.steps[index];
        if !self.applies("image-ids", file, index, step) {
            return true;
        }
        let mut expected = step.response.body.clone();
        self.images
            .lock()
            .expect("image id map")
            .map(&mut expected, &actual.body);
        expected == actual.body
    }
    /// The event differences a step may use (Q40, Q46, decision 16/18).
    pub fn event_reconciliation(
        &self,
        file: &str,
        index: usize,
        step: &Step,
    ) -> super::events::Reconcile {
        super::events::Reconcile {
            null_fields: self.applies("null-fields", file, index, step),
            pipeline: self.applies("pipeline", file, index, step),
            webhook_events: self.applies("webhook-events", file, index, step),
            job_ids: self.applies("job-ids", file, index, step),
            untimed_lines: step.request.path == "/api/translate/content"
                && self.applies("untimed-lines", file, index, step),
        }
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
                // Later list views of the request whose cancel step 28 now refuses (Q28).
                "completed-cancel" if index != 28 && index != 29 => {
                    if let Some(id) = refused_cancel_id() {
                        reconcile::completed_cancel(&mut expected.body, &actual.body, id)
                    }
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
                    let full = full_list(fixture, index);
                    reconcile::reverse_requests(&mut expected.body, &step.request.query, full);
                }
                "image-ids" => self
                    .images
                    .lock()
                    .expect("image id map")
                    .map(&mut expected.body, &actual.body),
                "language-picker" => reconcile::language_picker(&mut expected.body, &actual.body),
                "null-fields" => reconcile::drop_recorded_nulls(&mut expected.body, &actual.body),
                "episode-hash" => {
                    reconcile::drop_empty_episode_hash(&mut expected.body, &actual.body)
                }
                "daily-statistic" => reconcile::daily_statistic(&mut expected.body, &actual.body),
                "error-envelope"
                    if (400..500).contains(&actual.status)
                        && actual.status == expected.status
                        && (expected.body.is_null()
                            || reconcile::is_problem_details(&expected.body))
                        && reconcile::is_message(&actual.body)
                        && actual.content_type.as_deref() == Some("application/json") =>
                {
                    message_error(&mut expected, actual.status)
                }
                "job-ids" => {
                    reconcile::tokenise_job_ids(&mut expected.body);
                    reconcile::tokenise_job_fields(&mut expected.body);
                }
                "pipeline" => reconcile::pipeline(&mut expected.body, &actual.body),
                "recurring-jobs" => reconcile::recurring_jobs(&mut expected.body, &actual.body),
                "statistics-pairs" => reconcile::statistics_pairs(&mut expected.body, &actual.body),
                "webhook-test"
                    if step
                        .request
                        .body
                        .as_ref()
                        .and_then(|b| b.get("eventType"))
                        .and_then(Value::as_str)
                        == Some("Test")
                        && actual.status == 200
                        && message(&actual.body) =>
                {
                    expected.status = 200;
                    expected.content_type = Some("application/json".into());
                    expected.body = json!({"message":"<text>"});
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
/// The request id of 05 step 28, the cancel of a Completed request (Q28).
fn refused_cancel_id() -> Option<i64> {
    let fixture: Fixture =
        serde_json::from_str(include_str!("../../fixtures/05-translation.json")).ok()?;
    fixture.steps.get(28)?.request.body.as_ref()?["id"].as_i64()
}
/// The last earlier request in `fixture` for the same list without paging whose
/// recorded response holds every row; Q5 rebuilds a recorded page from it.
fn full_list(fixture: &Fixture, index: usize) -> Option<&Value> {
    let step = &fixture.steps[index];
    let unpaged = |s: &Step| {
        let mut query = s.request.query.clone();
        query.remove("pageNumber");
        query.remove("pageSize");
        query
    };
    fixture.steps[..index]
        .iter()
        .rev()
        .find(|earlier| {
            earlier.request.method == step.request.method
                && earlier.request.path == step.request.path
                && earlier.request.query == unpaged(step)
                && earlier.response.body["items"]
                    .as_array()
                    .is_some_and(|items| {
                        earlier.response.body["totalCount"].as_u64() == Some(items.len() as u64)
                    })
        })
        .map(|earlier| &earlier.response.body)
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
    fn fixture(file: &str) -> Fixture {
        serde_json::from_slice(
            &std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("fixtures")
                    .join(file),
            )
            .unwrap(),
        )
        .unwrap()
    }
    /// W2-api finished every route: nothing is pending, and the machinery still works.
    #[test]
    fn no_route_is_pending_and_prefixes_have_boundaries() {
        let mut p = Policy::load().unwrap();
        assert!(prefix_matches("/api/translate/file", "/api/translate"));
        assert!(!prefix_matches("/api/translationRequest", "/api/translate"));
        assert!(p.pending.routes.is_empty() && p.pending.dependencies.is_empty());
        for file in ["04-integrations-media.json", "05-translation.json"] {
            let fixture = fixture(file);
            for (index, step) in fixture.steps.iter().enumerate() {
                assert!(p.pending(file, index, step).is_none(), "{file} {index}");
            }
        }
        let fixture = fixture("05-translation.json");
        p.pending.routes.push(Route {
            prefix: "/api/translate".into(),
            owner: "W2-api".into(),
        });
        p.pending.dependencies.push(Dependency {
            file: "05-translation.json".into(),
            step: 15,
            prefix: "/api/translate".into(),
            reason: "waitFor".into(),
        });
        assert!(
            p.pending("05-translation.json", 0, &fixture.steps[0])
                .unwrap()
                .contains("W2-api")
        );
        assert!(
            p.pending("05-translation.json", 15, &fixture.steps[15])
                .unwrap()
                .contains("waitFor")
        );
        assert!(
            p.pending("05-translation.json", 16, &fixture.steps[16])
                .is_none()
        );
    }
    #[test]
    fn allowances_are_scoped_and_cite_decisions() {
        let p = Policy::load().unwrap();
        // README rows, default, directory envelope, dropped provider key, Q45 and decision 18.
        assert_eq!(p.allow.len(), 37);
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

    fn matches(expected: &Response, actual: &Response) -> bool {
        crate::normalize::shape_eq(&json!(expected), &json!(actual)).is_ok()
    }
    fn response(status: u16, content_type: Option<&str>, body: Value) -> Response {
        Response {
            status,
            content_type: content_type.map(Into::into),
            headers: Default::default(),
            stream: false,
            body,
        }
    }

    /// 09 decision 18 (image rows): the first sighting fixes the mapping for later steps.
    #[test]
    fn image_ids_are_mapped_through_later_steps() {
        let p = Policy::load().unwrap();
        let file = "04-integrations-media.json";
        let f = fixture(file);
        let swap = |step: usize| {
            let mut actual = f.steps[step].response.clone();
            walk(&mut actual.body, &mut |v| {
                if let Some(images) = v.get_mut("images").and_then(Value::as_array_mut) {
                    for image in images {
                        let id = image["id"].as_i64().unwrap();
                        image["id"] = json!(if id % 2 == 1 { id + 1 } else { id - 1 });
                        image.as_object_mut().unwrap().remove("movie");
                    }
                }
                // The other, already accepted differences (UTC dates, show paths).
                if let Some(date) = v.get_mut("dateAdded")
                    && let Some(s) = date.as_str()
                    && !s.ends_with('Z')
                {
                    *date = json!(format!("{s}Z"));
                }
                if let Some(path) = v.get_mut("path")
                    && let Some(s) = path.as_str()
                    && s.starts_with("/media/tv")
                {
                    *path = json!(s.replacen("/media/tv", "<media>/tv", 1));
                }
            });
            actual
        };
        for step in [6, 7, 11, 27] {
            let actual = swap(step);
            let (expected, used) = p.expected(file, step, &f, &actual);
            assert!(matches(&expected, &actual), "step {step}");
            assert!(used.iter().any(|u| u.starts_with("image-ids")), "{used:?}");
        }
        // The mapping learned at step 6 rejects a different row at step 7 and a changed cover.
        let mut actual = swap(7);
        actual.body["items"][0]["images"][0]["id"] = json!(99);
        let (expected, _) = p.expected(file, 7, &f, &actual);
        assert!(!matches(&expected, &actual));
        let mut actual = swap(7);
        actual.body["items"][0]["images"][0]["type"] = json!("banner");
        let (expected, _) = p.expected(file, 7, &f, &actual);
        assert!(!matches(&expected, &actual));
        assert!(!p.applies("image-ids", file, 13, &f.steps[13]));
    }

    /// 09 decision 18: even a raw response match must respect an earlier learned map.
    #[test]
    fn image_identity_is_checked_before_a_raw_match_shortcut() {
        let p = Policy::load().unwrap();
        let file = "04-integrations-media.json";
        let f = fixture(file);
        let mut first = f.steps[6].response.clone();
        walk(&mut first.body, &mut |v| {
            if let Some(images) = v.get_mut("images").and_then(Value::as_array_mut) {
                for image in images {
                    let id = image["id"].as_i64().unwrap();
                    image["id"] = json!(if id % 2 == 1 { id + 1 } else { id - 1 });
                }
            }
        });
        assert!(p.image_identity_matches(file, 6, &f, &first));

        // This response exactly matches the recording, but contradicts the map
        // established above. It must not take the raw shape-equality shortcut.
        let later_raw_match = f.steps[7].response.clone();
        assert_eq!(later_raw_match.body, f.steps[7].response.body);
        assert!(!p.image_identity_matches(file, 7, &f, &later_raw_match));
    }

    /// 09 decision 17/18.
    #[test]
    fn language_picker_is_checked_by_shape_and_count() {
        let p = Policy::load().unwrap();
        let file = "05-translation.json";
        let f = fixture(file);
        let picker = |n: usize| {
            json!((0..n)
                .map(|i| json!({"code":format!("c{i:03}"),"name":format!("N{i:03}"),"targets":[]}))
                .collect::<Vec<_>>())
        };
        let actual = response(200, Some("application/json"), picker(164));
        let (expected, used) = p.expected(file, 2, &f, &actual);
        assert!(matches(&expected, &actual));
        assert_eq!(used.len(), 1);
        let actual = response(200, Some("application/json"), picker(163));
        let (expected, _) = p.expected(file, 2, &f, &actual);
        assert!(!matches(&expected, &actual));
        assert!(!p.applies("language-picker", file, 3, &f.steps[3]));
    }

    /// 09 decision 16/18: status decides, the body must be `{message}` JSON.
    #[test]
    fn error_envelope_compares_status_and_requires_message_json() {
        let p = Policy::load().unwrap();
        let file = "05-translation.json";
        let f = fixture(file);
        for step in [31, 32] {
            let recorded = &f.steps[step].response;
            let actual = response(
                recorded.status,
                Some("application/json"),
                json!({"message":"Translation request 9999"}),
            );
            let (expected, used) = p.expected(file, step, &f, &actual);
            assert!(matches(&expected, &actual), "step {step}");
            assert_eq!(
                used,
                vec!["error-envelope (09 decision 16; 09 decision 18)"]
            );
            for bad in [
                response(500, Some("application/json"), actual.body.clone()),
                response(recorded.status, Some("text/plain"), actual.body.clone()),
                response(
                    recorded.status,
                    Some("application/json"),
                    json!({"message":"x","extra":1}),
                ),
                response(recorded.status, Some("application/json"), json!("plain")),
                response(200, Some("application/json"), actual.body.clone()),
            ] {
                let (expected, _) = p.expected(file, step, &f, &bad);
                assert!(!matches(&expected, &bad), "step {step}: {bad:?}");
            }
        }
        assert!(!p.applies("error-envelope", file, 30, &f.steps[30]));
    }

    /// Q30/decision 18: a UUID or decimal id is one token; other text still differs.
    #[test]
    fn job_ids_normalise_on_both_sides_only_after_new_job_id() {
        let p = Policy::load().unwrap();
        let file = "05-translation.json";
        let f = fixture(file);
        for tail in ["<uuid>", "<id>"] {
            let actual = response(
                200,
                f.steps[22].response.content_type.as_deref(),
                json!(format!(
                    "Translation request with id 4 has been resumed, new job id {tail}"
                )),
            );
            let adapted = p.actual(file, 22, &f.steps[22], &actual);
            let (expected, used) = p.expected(file, 22, &f, &adapted);
            assert!(matches(&expected, &adapted), "{tail}");
            assert_eq!(used.len(), 1);
        }
        let actual = response(
            200,
            f.steps[22].response.content_type.as_deref(),
            json!("Translation request with id 5 has been resumed, new job id <uuid>"),
        );
        let adapted = p.actual(file, 22, &f.steps[22], &actual);
        let (expected, _) = p.expected(file, 22, &f, &adapted);
        assert!(!matches(&expected, &adapted));
        let untouched = p.actual(file, 23, &f.steps[23], &actual);
        assert_eq!(
            untouched, actual,
            "steps without the allowance are not rewritten"
        );
    }

    /// Q5/decision 18: step 20's recorded page is rebuilt from step 15's complete list.
    #[test]
    fn request_order_reverses_lists_and_rebuilds_pages() {
        let p = Policy::load().unwrap();
        let file = "05-translation.json";
        let f = fixture(file);
        let ids = |step: usize| -> Vec<i64> {
            f.steps[step].response.body["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| i["id"].as_i64().unwrap())
                .collect()
        };
        let mut oldest_first = ids(15);
        oldest_first.reverse();
        assert_eq!(oldest_first, [1, 2, 3, 4]);
        let mut actual = f.steps[15].response.clone();
        actual.body["items"].as_array_mut().unwrap().reverse();
        let (expected, used) = p.expected(file, 15, &f, &actual);
        assert!(matches(&expected, &actual));
        assert_eq!(used.len(), 1);
        // Page 2 of 1 in oldest-first order is request 2, not the recorded request 3.
        let mut page = f.steps[20].response.clone();
        page.body["items"] = json!([f.steps[15].response.body["items"][2]]);
        let (expected, _) = p.expected(file, 20, &f, &page);
        assert!(matches(&expected, &page));
        let mut recorded_page = f.steps[20].response.clone();
        let (expected, _) = p.expected(file, 20, &f, &recorded_page);
        assert!(
            !matches(&expected, &recorded_page),
            "the unreversed page is rejected"
        );
        recorded_page.body["items"] = json!([]);
        let (expected, _) = p.expected(file, 20, &f, &recorded_page);
        assert!(!matches(&expected, &recorded_page));
        // Title ordering is not inverted by the allowance.
        assert!(!p.applies("request-order", file, 16, &f.steps[16]));
    }

    /// Decision 18: untimed lines are limited to the content step and its path.
    #[test]
    fn untimed_lines_apply_only_to_the_content_step() {
        let p = Policy::load().unwrap();
        let file = "05-translation.json";
        let f = fixture(file);
        assert_eq!(f.steps[6].request.path, "/api/translate/content");
        assert!(p.event_reconciliation(file, 6, &f.steps[6]).untimed_lines);
        assert!(!p.event_reconciliation(file, 4, &f.steps[4]).untimed_lines);
        let mut other = f.steps[6].clone();
        other.request.path = "/api/translate/file".into();
        assert!(!p.event_reconciliation(file, 6, &other).untimed_lines);
    }

    /// Q28: the refused cancel of step 28 shows in the later lists as a Completed request.
    #[test]
    fn later_lists_keep_the_request_whose_cancel_was_refused_completed() {
        let p = Policy::load().unwrap();
        let file = "05-translation.json";
        let f = fixture(file);
        let mut actual = f.steps[40].response.clone();
        let mut changed = 0;
        for item in actual.body["items"].as_array_mut().unwrap() {
            if item["id"] == 3 {
                item["status"] = json!("Completed");
                item.as_object_mut().unwrap().remove("errorMessage");
                changed += 1;
            }
        }
        assert_eq!(changed, 1, "step 40 lists the cancelled request 3");
        let (expected, used) = p.expected(file, 40, &f, &actual);
        assert!(matches(&expected, &actual));
        assert!(used.iter().any(|u| u.starts_with("completed-cancel")));
        // Only that one difference is accepted; the rest of the recorded list is unchanged.
        let mut rest = actual.clone();
        rest.body["items"][0]["title"] = json!("Other");
        let (expected_rest, _) = p.expected(file, 40, &f, &rest);
        assert!(!matches(&expected_rest, &rest));
        let mut other = actual.clone();
        for item in other.body["items"].as_array_mut().unwrap() {
            if item["id"] == 3 {
                item["status"] = json!("Failed");
            }
        }
        let (expected_other, _) = p.expected(file, 40, &f, &other);
        assert!(
            !matches(&expected_other, &other),
            "only a Completed request replaces the recorded cancellation"
        );
    }

    /// 04, Q32/decision 18.
    #[test]
    fn recurring_jobs_allow_only_the_named_differences() {
        let p = Policy::load().unwrap();
        let file = "06-schedule-webhooks.json";
        let f = fixture(file);
        let mut actual = f.steps[0].response.clone();
        for job in actual.body.as_array_mut().unwrap() {
            job.as_object_mut().unwrap().remove("currentState");
            job["queue"] = json!("system");
            job["jobMethod"] = json!(job["id"].clone());
            if job["id"] == "CleanupJob" {
                job["cron"] = json!("0 0 * * 0");
            }
        }
        let (expected, used) = p.expected(file, 0, &f, &actual);
        assert!(matches(&expected, &actual));
        assert!(used.iter().any(|u| u.starts_with("recurring-jobs")));
        actual.body[1]["cron"] = json!("5 5 * * *");
        let (expected, _) = p.expected(file, 0, &f, &actual);
        assert!(!matches(&expected, &actual));
    }

    /// Q35 and Q10/decision 18.
    #[test]
    fn webhook_test_and_statistics_pairs_are_narrow() {
        let p = Policy::load().unwrap();
        let file = "06-schedule-webhooks.json";
        let f = fixture(file);
        let ok = response(
            200,
            Some("application/json"),
            json!({"message":"Test webhook received successfully"}),
        );
        let (expected, used) = p.expected(file, 12, &f, &ok);
        assert!(matches(&expected, &ok));
        assert_eq!(used, vec!["webhook-test (09 Q35)"]);
        for bad in [
            response(500, Some("application/json"), ok.body.clone()),
            response(200, Some("application/json"), json!({"message":"x","a":1})),
            response(200, Some("application/json"), json!("x")),
        ] {
            let (expected, _) = p.expected(file, 12, &f, &bad);
            assert!(!matches(&expected, &bad));
        }
        let non_test = f
            .steps
            .iter()
            .position(|s| {
                s.request.path.starts_with("/api/webhook")
                    && s.request
                        .body
                        .as_ref()
                        .is_some_and(|b| b["eventType"] != "Test")
            })
            .unwrap();
        assert!(!p.applies("webhook-test", file, non_test, &f.steps[non_test]));

        let stats_file = "07-system.json";
        let s = fixture(stats_file);
        let mut actual = s.steps[2].response.clone();
        actual
            .body
            .as_object_mut()
            .unwrap()
            .remove("translationsByModel");
        actual
            .body
            .as_object_mut()
            .unwrap()
            .retain(|k, _| !k.ends_with("Json"));
        let pairs: Vec<String> = actual.body["subtitlesByLanguage"]
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| k.contains(':'))
            .cloned()
            .collect();
        assert!(!pairs.is_empty());
        let mut languages = serde_json::Map::new();
        let mut by_language = actual.body["subtitlesByLanguage"]
            .as_object()
            .unwrap()
            .clone();
        for pair in &pairs {
            languages.insert(pair.clone(), json!(8));
            by_language.remove(pair);
        }
        actual.body["subtitlesByLanguage"] = Value::Object(by_language);
        actual.body["languagePairs"] = Value::Object(languages);
        let (expected, _) = p.expected(stats_file, 2, &s, &actual);
        assert!(matches(&expected, &actual));
        actual.body["languagePairs"]["xx:yy"] = json!(1);
        let (expected, _) = p.expected(stats_file, 2, &s, &actual);
        assert!(!matches(&expected, &actual), "pair keys are still compared");
    }

    /// Decision 18: DailyStatistic and episode hashes.
    #[test]
    fn daily_statistic_and_episode_hash_are_scoped() {
        let p = Policy::load().unwrap();
        let s = fixture("07-system.json");
        let mut actual = s.steps[3].response.clone();
        for row in actual.body.as_array_mut().unwrap() {
            let row = row.as_object_mut().unwrap();
            row.remove("createdAt");
            row.remove("updatedAt");
        }
        let (expected, used) = p.expected("07-system.json", 3, &s, &actual);
        assert!(matches(&expected, &actual));
        assert_eq!(used, vec!["daily-statistic (09 decision 18)"]);
        actual.body[0]["translationCount"] = json!(999);
        let (expected, _) = p.expected("07-system.json", 3, &s, &actual);
        assert!(!matches(&expected, &actual));

        let m = fixture("04-integrations-media.json");
        let mut actual = m.steps[12].response.clone();
        let mut seen = 0;
        walk(&mut actual.body, &mut |v| {
            if let Some(o) = v.as_object_mut()
                && o.contains_key("episodeNumber")
            {
                o.remove("mediaHash");
                seen += 1;
            }
        });
        assert!(seen > 0);
        let (mut expected, _) = p.expected("04-integrations-media.json", 12, &m, &actual);
        let mut hashes = 0;
        walk(&mut expected.body, &mut |v| {
            if let Some(o) = v.as_object()
                && o.contains_key("episodeNumber")
                && o.contains_key("mediaHash")
            {
                hashes += 1;
            }
        });
        assert_eq!(hashes, 0, "an empty episode hash is dropped");
        // Only an absent actual hash equals the recorded empty one.
        let mut hashed = m.steps[12].response.clone();
        walk(&mut hashed.body, &mut |v| {
            if let Some(o) = v.as_object_mut()
                && o.contains_key("episodeNumber")
            {
                o.insert("mediaHash".into(), json!("<hash>"));
            }
        });
        let (expected, _) = p.expected("04-integrations-media.json", 12, &m, &hashed);
        assert!(!matches(&expected, &hashed));
    }
}
