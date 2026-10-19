use super::reconcile;
use crate::{
    fixture::{CHANNELS, Event, Step, sse_mapping},
    normalize::{Mismatch, shape_eq},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct Observed {
    pub topic: String,
    pub name: String,
    pub payload: Value,
}
impl Observed {
    pub fn new(name: String, payload: Value) -> Self {
        let topic = CHANNELS
            .iter()
            .find_map(|channel| sse_mapping(channel, &name).map(|(topic, _)| topic))
            .unwrap_or("unknown")
            .into();
        Self {
            topic,
            name,
            payload,
        }
    }
    pub fn value(&self) -> Value {
        json!({"event": self.name, "payload": self.payload})
    }
}
fn setting_key(event: &Observed) -> Option<&str> {
    (event.topic == "setting-updates" && event.name == "SettingUpdate")
        .then(|| event.payload.get("key").and_then(Value::as_str))
        .flatten()
}

/// 03 and 04 setting reactions: only successful setting writes can add events.
fn extra_setting_keys(step: &Step, status: Option<u16>) -> BTreeSet<&str> {
    let request = &step.request;
    if request.method != "POST" || !status.is_some_and(|s| (200..300).contains(&s)) {
        return BTreeSet::new();
    }
    let Some(body) = &request.body else {
        return BTreeSet::new();
    };
    let mut keys = BTreeSet::new();
    match request.path.as_str() {
        "/api/setting" | "/api/setting/encrypted" => {
            if let Some(key) = body
                .get("key")
                .or_else(|| body.get("Key"))
                .and_then(Value::as_str)
            {
                keys.insert(key);
            }
        }
        "/api/setting/multiple/set" => {
            if let Some(body) = body.as_object() {
                keys.extend(body.keys().map(String::as_str));
            }
        }
        _ => return keys,
    }
    if keys.contains("radarr_url") || keys.contains("radarr_api_key") {
        keys.insert("radarr_settings_completed");
    }
    if keys.contains("sonarr_url") || keys.contains("sonarr_api_key") {
        keys.insert("sonarr_settings_completed");
    }
    if keys.contains("use_batch_translation") {
        keys.insert("ai_context_prompt_enabled");
    }
    // The service reaction sets batch to false, so it cannot trigger the
    // batch=true reaction that disables the context prompt.
    if keys.contains("service_type") {
        keys.insert("use_batch_translation");
    }
    keys.retain(|key| *key != "api_key" && !key.ends_with("_api_key"));
    keys
}

fn extra_setting(event: &Observed, keys: &BTreeSet<&str>) -> bool {
    event.topic == "setting-updates"
        && event.name == "SettingUpdate"
        && event.payload.as_object().is_some_and(|o| o.len() == 2)
        && event.payload.get("value").is_some_and(Value::is_string)
        && event
            .payload
            .get("key")
            .and_then(Value::as_str)
            .is_some_and(|k| keys.contains(k))
}
/// Event differences a step may use (09 decision 18); all off by default.
#[derive(Debug, Default, Clone, Copy)]
pub struct Reconcile {
    /// Decision 16/18: a missing payload field equals a recorded `null`.
    pub null_fields: bool,
    /// Q46: extra initial `RequestProgress`, a completion time and free-form error text.
    pub pipeline: bool,
    /// Q40/decision 18: extra `WebhookJob` state events.
    pub webhook_events: bool,
    /// Decision 3/Q30/18: queue ids in RequestProgress SSE fields.
    pub job_ids: bool,
    /// Decision 18: untimed `/api/translate/content` lines omit a recorded `0` time.
    pub untimed_lines: bool,
}

/// Q46: the initial `Pending`/`InProgress` progress=0 event, once per request and status.
fn request_progress_payload(payload: &Value) -> bool {
    let Some(object) = payload.as_object() else {
        return false;
    };
    let allowed = [
        "id",
        "jobId",
        "completedAt",
        "errorMessage",
        "stackTrace",
        "status",
        "progress",
    ];
    object.keys().all(|key| allowed.contains(&key.as_str()))
        && payload.get("id").is_some_and(|v| v.as_i64().is_some())
        && payload.get("status").and_then(Value::as_str).is_some()
        && payload
            .get("progress")
            .is_some_and(|v| v.as_i64().is_some())
        && ["jobId", "completedAt", "errorMessage", "stackTrace"]
            .iter()
            .all(|key| {
                payload
                    .get(*key)
                    .is_none_or(|v| v.is_null() || v.is_string())
            })
}

fn extra_initial_progress(
    event: &Observed,
    seen: &mut BTreeSet<(i64, String)>,
    recorded_progress: &BTreeSet<i64>,
) -> bool {
    let p = &event.payload;
    let (Some(id), Some(status)) = (
        p.get("id").and_then(Value::as_i64),
        p.get("status").and_then(Value::as_str),
    ) else {
        return false;
    };
    event.name == "RequestProgress"
        && request_progress_payload(p)
        && !recorded_progress.contains(&id)
        && !(status == "Pending" && seen.contains(&(id, "InProgress".to_owned())))
        && p.get("progress") == Some(&json!(0))
        && ["Pending", "InProgress"].contains(&status)
        && p.get("errorMessage").is_none_or(Value::is_null)
        && p.get("completedAt").is_none_or(Value::is_null)
        && seen.insert((id, status.to_owned()))
}

/// Q40: one `Processing` and one final `WebhookJob` state, in that order.
fn extra_webhook_state(event: &Observed, processing: &mut bool, finished: &mut bool) -> bool {
    if event.topic != "job-progress"
        || event.name != "JobStateUpdated"
        || event.payload.as_object().is_none_or(|o| o.len() != 2)
        || event.payload.get("jobId") != Some(&json!("WebhookJob"))
    {
        return false;
    }
    match event.payload.get("state").and_then(Value::as_str) {
        Some("Processing") if !*processing && !*finished => *processing = true,
        Some("Succeeded" | "Failed" | "Cancelled") if *processing && !*finished => *finished = true,
        _ => return false,
    }
    true
}

/// The recorded event with the allowed payload differences applied, if that makes it
/// equal to the observed one.
fn reconciled(expected: &Value, actual: &Value, rec: Reconcile) -> Option<Value> {
    let mut adapted = expected.clone();
    let (Some(e), Some(a)) = (adapted.get_mut("payload"), actual.get("payload")) else {
        return None;
    };
    if rec.null_fields {
        reconcile::drop_recorded_nulls(e, a);
    }
    if rec.pipeline {
        reconcile::pipeline(e, a);
    }
    if rec.untimed_lines && actual.get("event") == Some(&json!("LineTranslated")) {
        reconcile::untimed_line(e, a);
    }
    shape_eq(&adapted, actual).is_ok().then_some(adapted)
}

/// Topic interleaving has no significance; each topic's sequence and duplicates do.
/// Additive settings must be related to this successful write and unique by key,
/// including events already matched to the recording (09 Q34 / decision 16).
#[allow(clippy::too_many_arguments)]
pub fn compare_reconciled(
    expected: &[Event],
    actual: &[Observed],
    step: &Step,
    status: Option<u16>,
    automation_final: bool,
    remove_event: bool,
    rec: Reconcile,
) -> (Vec<Mismatch>, bool) {
    let extra_keys = extra_setting_keys(step, status);
    let mut key_counts = BTreeMap::new();
    for key in actual.iter().filter_map(setting_key) {
        *key_counts.entry(key).or_insert(0) += 1;
    }
    let mut want: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut got: BTreeMap<String, Vec<&Observed>> = BTreeMap::new();
    for event in expected {
        if let (Some(topic), Some(name)) = (&event.sse_topic, &event.sse_event) {
            let mut value = json!({"event":name,"payload":event.payload});
            if rec.job_ids {
                reconcile::tokenise_request_progress_job_id(&mut value);
            }
            want.entry(topic.clone()).or_default().push(value);
        }
    }
    for event in actual {
        got.entry(event.topic.clone()).or_default().push(event);
    }
    let topics: std::collections::BTreeSet<_> = want.keys().chain(got.keys()).cloned().collect();
    let mut mismatches = Vec::new();
    let mut allowed = false;
    for topic in topics {
        let mut expected = want.remove(&topic).unwrap_or_default();
        let actual = got.remove(&topic).unwrap_or_default();
        let mut position = 0;
        let mut retained = Vec::new();
        let mut final_count = 0;
        let mut remove_count = 0;
        let mut initial_progress = BTreeSet::new();
        let mut recorded_progress = BTreeSet::new();
        let (mut webhook_processing, mut webhook_finished) = (false, false);
        for event in actual {
            let mut value = event.value();
            if rec.job_ids {
                reconcile::tokenise_request_progress_job_id(&mut value);
            }
            let adapted = expected.get(position).and_then(|e| {
                if shape_eq(e, &value).is_ok() {
                    Some((e.clone(), false))
                } else {
                    reconciled(e, &value, rec).map(|e| (e, true))
                }
            });
            if let Some((matched, used_allowance)) = adapted {
                if event.name == "RequestProgress"
                    && let Some(id) = event.payload.get("id").and_then(Value::as_i64)
                {
                    recorded_progress.insert(id);
                }
                expected[position] = matched;
                allowed |= used_allowance || (rec.job_ids && value != event.value());
                retained.push(value);
                position += 1;
            } else if (rec.pipeline
                && extra_initial_progress(event, &mut initial_progress, &recorded_progress))
                || (rec.webhook_events
                    && extra_webhook_state(event, &mut webhook_processing, &mut webhook_finished))
                || (extra_setting(event, &extra_keys)
                    && setting_key(event).is_some_and(|key| key_counts[key] == 1))
            {
                allowed = true;
            } else if automation_final
                && topic == "job-progress"
                && position == expected.len()
                && expected
                    .last()
                    .is_some_and(|e| e["payload"]["state"] == "Processing")
                && event.name == "JobStateUpdated"
                && event.payload["jobId"] == "AutomatedTranslationJob"
                && event.payload["state"]
                    .as_str()
                    .is_some_and(|s| ["Succeeded", "Failed", "Cancelled"].contains(&s))
                && final_count == 0
            {
                final_count += 1;
                allowed = true;
            } else if remove_event
                && event.name == "ActiveTranslations"
                && event.payload.is_array()
                && remove_count == 0
            {
                remove_count += 1;
                allowed = true;
            } else {
                retained.push(value);
            }
        }
        if automation_final && topic == "job-progress" && final_count != 1 {
            mismatches.push(Mismatch {
                path: format!("/events/{topic}/final"),
                reason: "Q40 requires exactly one final state".into(),
                expected: json!(1),
                actual: json!(final_count),
            });
        }
        if rec.webhook_events
            && topic == "job-progress"
            && !(webhook_processing && webhook_finished)
        {
            mismatches.push(Mismatch {
                path: format!("/events/{topic}/webhook"),
                reason: "Q40 requires one Processing and one final webhook state".into(),
                expected: json!("Processing + final"),
                actual: json!({"processing":webhook_processing,"finished":webhook_finished}),
            });
        }
        if let Err(diff) = shape_eq(&json!(expected), &json!(retained)) {
            mismatches.extend(diff.mismatches.into_iter().map(|mut m| {
                m.path = format!("/events/{topic}{}", m.path);
                m
            }));
        }
    }
    (mismatches, allowed)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn recorded(channel: &str, name: &str, v: Value) -> Event {
        Event::from_invocation(channel, name, vec![v], 0)
    }
    fn observed(name: &str, v: Value) -> Observed {
        Observed::new(name.into(), v)
    }
    fn compare(
        expected: &[Event],
        actual: &[Observed],
        step: &Step,
        status: Option<u16>,
        automation_final: bool,
        remove_event: bool,
    ) -> (Vec<Mismatch>, bool) {
        compare_reconciled(
            expected,
            actual,
            step,
            status,
            automation_final,
            remove_event,
            Reconcile::default(),
        )
    }
    fn write(path: &str, body: Value) -> Step {
        serde_json::from_value(json!({
            "request":{"method":"POST", "path":path, "body":body},
            "response":{"status":200, "body":null}
        }))
        .unwrap()
    }
    fn compare_write(
        expected: &[Event],
        actual: &[Observed],
        automation_final: bool,
        remove_event: bool,
    ) -> (Vec<Mismatch>, bool) {
        compare(
            expected,
            actual,
            &write(
                "/api/setting/multiple/set",
                json!({"theme":"dark", "auth_enabled":"true"}),
            ),
            Some(200),
            automation_final,
            remove_event,
        )
    }
    #[test]
    fn topic_multiset_keeps_order_and_multiplicity_within_topics() {
        let e = vec![
            recorded("TranslationRequests", "LineTranslated", json!(1)),
            recorded("TranslationRequests", "LineTranslated", json!(2)),
            recorded(
                "JobProgress",
                "JobStateUpdated",
                json!({"state":"Processing"}),
            ),
        ];
        let mut a = vec![
            observed("LineTranslated", json!(1)),
            observed("JobStateUpdated", json!({"state":"Processing"})),
            observed("LineTranslated", json!(2)),
        ];
        assert!(compare_write(&e, &a, false, false).0.is_empty());
        a.swap(0, 2);
        assert!(!compare_write(&e, &a, false, false).0.is_empty());
        a.swap(0, 2);
        a.push(a[0].clone());
        assert!(!compare_write(&e, &a, false, false).0.is_empty());
    }
    #[test]
    fn only_extra_nonsecret_settings_are_additive() {
        let e = vec![recorded(
            "SettingUpdates",
            "SettingUpdate",
            json!({"key":"theme","value":"dark"}),
        )];
        let extra = observed(
            "SettingUpdate",
            json!({"key":"auth_enabled","value":"true"}),
        );
        let a = vec![
            extra,
            observed("SettingUpdate", json!({"key":"theme","value":"dark"})),
        ];
        assert_eq!(compare_write(&e, &a, false, false), (vec![], true));
        assert!(!compare_write(&e, &a[..1], false, false).0.is_empty());
        for key in ["api_key", "radarr_api_key", "local_ai_api_key"] {
            assert!(
                !compare_write(
                    &[],
                    &[observed("SettingUpdate", json!({"key":key,"value":""}))],
                    false,
                    false
                )
                .0
                .is_empty()
            );
        }
        assert!(
            !compare_write(&[], &[observed("Unknown", json!({}))], false, false)
                .0
                .is_empty()
        );
    }
    #[test]
    fn extras_require_successful_setting_set_routes() {
        let settings: crate::fixture::Fixture =
            serde_json::from_str(include_str!("../../fixtures/02-settings.json")).unwrap();
        let theme = observed("SettingUpdate", json!({"key":"theme","value":"dark"}));
        // GET and POST reads, unknown-key failures, atomic rejection and Q37 rejection.
        for (index, status) in [(0, 200), (1, 200), (2, 200), (6, 400), (8, 400), (15, 400)] {
            assert!(
                !compare(
                    &[],
                    std::slice::from_ref(&theme),
                    &settings.steps[index],
                    Some(status),
                    false,
                    false
                )
                .0
                .is_empty(),
                "step {index}"
            );
        }
        let mut step = write("/api/setting", json!({"key":"theme","value":"dark"}));
        for status in [None, Some(199), Some(300), Some(401), Some(500)] {
            assert!(
                !compare(
                    &[],
                    std::slice::from_ref(&theme),
                    &step,
                    status,
                    false,
                    false
                )
                .0
                .is_empty()
            );
        }
        for path in [
            "/api/auth/onboarding",
            "/api/setting/theme",
            "/api/setting/multiple/set/extra",
        ] {
            step.request.path = path.into();
            assert!(
                !compare(
                    &[],
                    std::slice::from_ref(&theme),
                    &step,
                    Some(200),
                    false,
                    false
                )
                .0
                .is_empty()
            );
        }
        step.request.path = "/api/setting".into();
        step.request.method = "GET".into();
        assert!(
            !compare(&[], &[theme], &step, Some(200), false, false)
                .0
                .is_empty()
        );
    }

    #[test]
    fn extras_must_be_written_or_derived_from_a_written_key() {
        for (path, body, allowed) in [
            (
                "/api/setting",
                json!({"key":"theme","value":"dark"}),
                vec!["theme"],
            ),
            (
                "/api/setting/multiple/set",
                json!({"theme":"dark","max_translations_per_run":"5"}),
                vec!["theme", "max_translations_per_run"],
            ),
            (
                "/api/setting/encrypted",
                json!({"Key":"radarr_api_key","Value":"secret"}),
                vec!["radarr_settings_completed"],
            ),
            (
                "/api/setting",
                json!({"key":"sonarr_url","value":"url"}),
                vec!["sonarr_url", "sonarr_settings_completed"],
            ),
            (
                "/api/setting",
                json!({"key":"service_type","value":"[\"deepseek\"]"}),
                vec!["service_type", "use_batch_translation"],
            ),
            (
                "/api/setting",
                json!({"key":"use_batch_translation","value":"true"}),
                vec!["use_batch_translation", "ai_context_prompt_enabled"],
            ),
        ] {
            let step = write(path, body);
            for key in [
                "theme",
                "max_translations_per_run",
                "radarr_settings_completed",
                "sonarr_settings_completed",
                "service_type",
                "use_batch_translation",
                "ai_context_prompt_enabled",
                "unrelated_settings_completed",
            ] {
                let event = observed("SettingUpdate", json!({"key":key,"value":"value"}));
                let (diff, used) = compare(&[], &[event], &step, Some(201), false, false);
                assert_eq!(diff.is_empty(), allowed.contains(&key), "{path}: {key}");
                assert_eq!(used, allowed.contains(&key));
            }
        }
    }

    #[test]
    fn secret_settings_and_malformed_payloads_are_never_additive() {
        for key in [
            "api_key",
            "radarr_api_key",
            "sonarr_api_key",
            "openai_api_key",
            "anthropic_api_key",
            "gemini_api_key",
            "deepseek_api_key",
            "local_ai_api_key",
            "deepl_api_key",
        ] {
            let step = write(
                "/api/setting/encrypted",
                json!({"Key":key,"Value":"secret"}),
            );
            assert!(
                !compare(
                    &[],
                    &[observed(
                        "SettingUpdate",
                        json!({"key":key,"value":"secret"})
                    )],
                    &step,
                    Some(200),
                    false,
                    false
                )
                .0
                .is_empty(),
                "{key}"
            );
        }
        for payload in [
            json!({"key":"theme"}),
            json!({"key":"theme","value":false}),
            json!({"key":"theme","value":"dark","extra":true}),
            json!({"key":4,"value":"dark"}),
        ] {
            assert!(
                !compare_write(&[], &[observed("SettingUpdate", payload)], false, false)
                    .0
                    .is_empty()
            );
        }
    }

    #[test]
    fn duplicate_keys_fail_even_when_one_event_matches_the_recording() {
        let first = observed("SettingUpdate", json!({"key":"theme","value":"dark"}));
        let different = observed("SettingUpdate", json!({"key":"theme","value":"light"}));
        let expected = [recorded(
            "SettingUpdates",
            "SettingUpdate",
            first.payload.clone(),
        )];
        for actual in [
            vec![first.clone(), first.clone()],
            vec![first.clone(), different.clone()],
            vec![different, first],
        ] {
            assert!(!compare_write(&[], &actual, false, false).0.is_empty());
            assert!(!compare_write(&expected, &actual, false, false).0.is_empty());
        }
    }

    fn reconciled_with(
        expected: &[Event],
        actual: &[Observed],
        rec: Reconcile,
    ) -> (Vec<Mismatch>, bool) {
        compare_reconciled(
            expected,
            actual,
            &write("/api/translate/file", json!({})),
            Some(200),
            false,
            false,
            rec,
        )
    }
    fn progress(id: i64, status: &str, progress: i64) -> Observed {
        observed(
            "RequestProgress",
            json!({"id":id,"progress":progress,"status":status}),
        )
    }
    const PIPELINE: Reconcile = Reconcile {
        null_fields: false,
        pipeline: true,
        webhook_events: false,
        job_ids: false,
        untimed_lines: false,
    };

    /// 09 decision 18/Q46: initial Pending and InProgress progress=0 events are extra, once each.
    #[test]
    fn q46_allows_each_initial_progress_event_once_per_request() {
        let line = json!({"id":1,"position":1,"service":"s","source":"a","target":"b"});
        let e = vec![recorded(
            "TranslationRequests",
            "LineTranslated",
            line.clone(),
        )];
        let a = vec![
            progress(1, "Pending", 0),
            progress(1, "InProgress", 0),
            progress(2, "InProgress", 0),
            observed("LineTranslated", line.clone()),
        ];
        assert_eq!(reconciled_with(&e, &a, PIPELINE), (vec![], true));
        assert!(!reconciled_with(&e, &a, Reconcile::default()).0.is_empty());
        for extra in [
            progress(1, "Pending", 0),
            progress(1, "InProgress", 10),
            progress(1, "Completed", 0),
            progress(1, "Failed", 0),
            observed(
                "RequestProgress",
                json!({"id":1,"progress":0,"status":"InProgress","errorMessage":"x"}),
            ),
            observed(
                "RequestProgress",
                json!({"id":1,"progress":0,"status":"InProgress","unexpected":"leaked"}),
            ),
            observed(
                "RequestProgress",
                json!({"id":"1","progress":0,"status":"InProgress"}),
            ),
            observed(
                "RequestProgress",
                json!({"id":1,"progress":"0","status":"InProgress"}),
            ),
            observed(
                "RequestProgress",
                json!({"id":1,"progress":0,"status":"InProgress","jobId":7}),
            ),
        ] {
            let mut a = a.clone();
            a.insert(1, extra);
            assert!(!reconciled_with(&e, &a, PIPELINE).0.is_empty());
        }
        let completed = [recorded(
            "TranslationRequests",
            "RequestProgress",
            json!({"id":1,"progress":100,"status":"Completed"}),
        )];
        assert!(
            !reconciled_with(
                &completed,
                &[
                    progress(1, "Pending", 0),
                    observed(
                        "RequestProgress",
                        json!({"id":1,"progress":100,"status":"Completed"})
                    ),
                    progress(1, "InProgress", 0)
                ],
                PIPELINE
            )
            .0
            .is_empty()
        );
        assert!(
            !reconciled_with(
                &e,
                &[
                    progress(1, "InProgress", 0),
                    progress(1, "Pending", 0),
                    observed("LineTranslated", line)
                ],
                PIPELINE
            )
            .0
            .is_empty()
        );
    }

    /// Q46 and decision 16: recorded nulls may be missing, completion time and
    /// error text on a failed request may differ; nothing else may.
    #[test]
    fn recorded_nulls_and_failure_details_reconcile_only_when_named() {
        let recorded_payload = json!({"completedAt":null,"errorMessage":"Could not find file 'x'.","id":5,"jobId":"<id>","progress":0,"stackTrace":null,"status":"Failed"});
        let e = vec![recorded(
            "TranslationRequests",
            "RequestProgress",
            recorded_payload,
        )];
        let failed = observed(
            "RequestProgress",
            json!({"completedAt":"<timestamp>","errorMessage":"I/O error","id":5,"jobId":"<uuid>","progress":0,"status":"Failed"}),
        );
        let both = Reconcile {
            null_fields: true,
            pipeline: true,
            webhook_events: false,
            job_ids: false,
            untimed_lines: false,
        };
        assert_eq!(
            reconciled_with(&e, std::slice::from_ref(&failed), both),
            (vec![], true)
        );
        assert!(
            !reconciled_with(&e, std::slice::from_ref(&failed), PIPELINE)
                .0
                .is_empty()
        );
        for (field, value) in [
            ("status", json!("Completed")),
            ("errorMessage", json!("")),
            ("progress", json!(7)),
            ("id", json!(6)),
        ] {
            let mut other = failed.clone();
            other.payload[field] = value;
            assert!(!reconciled_with(&e, &[other], both).0.is_empty(), "{field}");
        }
        let mut non_failed = failed;
        non_failed.payload["status"] = json!("Completed");
        let e = vec![recorded(
            "TranslationRequests",
            "RequestProgress",
            json!({"completedAt":null,"id":5,"progress":0,"status":"Completed"}),
        )];
        assert!(!reconciled_with(&e, &[non_failed], both).0.is_empty());
    }

    /// Decision 18: only a recorded 0 startTime/endTime of a LineTranslated may be missing.
    #[test]
    fn untimed_content_lines_omit_only_recorded_zero_times() {
        let untimed = Reconcile {
            untimed_lines: true,
            ..Reconcile::default()
        };
        let line = |extra: Value| {
            let mut p = json!({"id":2,"position":1,"service":"s","source":"a","target":"b"});
            p.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            p
        };
        let e = vec![recorded(
            "TranslationRequests",
            "LineTranslated",
            line(json!({"startTime":0,"endTime":0})),
        )];
        let a = vec![observed("LineTranslated", line(json!({})))];
        assert_eq!(reconciled_with(&e, &a, untimed), (vec![], true));
        assert!(!reconciled_with(&e, &a, Reconcile::default()).0.is_empty());
        for (recorded_times, actual) in [
            (json!({"startTime":1000,"endTime":0}), json!({})),
            (json!({"startTime":0,"endTime":0}), json!({"startTime":5})),
            (json!({"startTime":0,"endTime":0,"tier":0}), json!({})),
        ] {
            let e = vec![recorded(
                "TranslationRequests",
                "LineTranslated",
                line(recorded_times),
            )];
            let a = vec![observed("LineTranslated", line(actual))];
            assert!(!reconciled_with(&e, &a, untimed).0.is_empty());
        }
        let progress = |p: Value| vec![observed("RequestProgress", p)];
        let e = vec![recorded(
            "TranslationRequests",
            "RequestProgress",
            json!({"id":2,"progress":0,"status":"Failed","startTime":0}),
        )];
        assert!(
            !reconciled_with(
                &e,
                &progress(json!({"id":2,"progress":0,"status":"Failed"})),
                untimed
            )
            .0
            .is_empty()
        );
    }

    /// 09 decision 18/Q40: one extra Processing and one extra final WebhookJob state.
    #[test]
    fn q40_allows_one_processing_and_one_final_webhook_state() {
        let state = |job: &str, state: &str| {
            observed("JobStateUpdated", json!({"jobId":job,"state":state}))
        };
        let e = vec![recorded(
            "JobProgress",
            "JobStateUpdated",
            json!({"jobId":"TranslationJob","state":"Processing"}),
        )];
        let webhook = Reconcile {
            null_fields: false,
            pipeline: false,
            webhook_events: true,
            job_ids: false,
            untimed_lines: false,
        };
        let translation = state("TranslationJob", "Processing");
        let good = vec![
            state("WebhookJob", "Processing"),
            state("WebhookJob", "Succeeded"),
            translation.clone(),
        ];
        assert_eq!(reconciled_with(&e, &good, webhook), (vec![], true));
        assert!(
            !reconciled_with(&e, &good, Reconcile::default())
                .0
                .is_empty()
        );
        for bad in [
            vec![state("WebhookJob", "Succeeded"), translation.clone()],
            vec![
                state("WebhookJob", "Processing"),
                state("WebhookJob", "Processing"),
                translation.clone(),
            ],
            vec![
                state("WebhookJob", "Processing"),
                state("WebhookJob", "Succeeded"),
                state("WebhookJob", "Failed"),
                translation.clone(),
            ],
            vec![state("OtherJob", "Processing"), translation.clone()],
            vec![state("WebhookJob", "Enqueued"), translation.clone()],
            vec![
                observed(
                    "JobStateUpdated",
                    json!({"jobId":"WebhookJob","state":"Processing","unexpected":true}),
                ),
                state("WebhookJob", "Succeeded"),
                translation.clone(),
            ],
        ] {
            assert!(!reconciled_with(&e, &bad, webhook).0.is_empty());
        }
    }

    #[test]
    fn q40_requires_exactly_one_final_and_q27_allows_one_remove_event() {
        let e = vec![recorded(
            "JobProgress",
            "JobStateUpdated",
            json!({"jobId":"AutomatedTranslationJob","state":"Processing"}),
        )];
        let mut a = vec![observed("JobStateUpdated", e[0].payload.clone())];
        assert!(!compare_write(&e, &a, true, false).0.is_empty());
        a.push(observed(
            "JobStateUpdated",
            json!({"jobId":"AutomatedTranslationJob","state":"Succeeded"}),
        ));
        assert!(compare_write(&e, &a, true, false).0.is_empty());
        a.push(a[1].clone());
        assert!(!compare_write(&e, &a, true, false).0.is_empty());
        let a = vec![observed("ActiveTranslations", json!([]))];
        assert!(compare_write(&[], &a, false, true).0.is_empty());
        assert!(!compare_write(&[], &a, false, false).0.is_empty());
    }
}
