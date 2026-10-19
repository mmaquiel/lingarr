//! 09 decision 18: pure, narrow reconciliations of the recording with the accepted
//! differences. Each function edits only the *expected* (recorded) value, uses the
//! actual value as its evidence, and changes only the one difference it names; the
//! comparison afterwards is the unchanged `shape_eq`.
use serde_json::{Map, Value, json};
use std::collections::HashMap;

pub const JOB_ID: &str = "<job-id>";
/// 09 decision 17: the language picker has 164 entries.
pub const PICKER_ENTRIES: usize = 164;

type Object = Map<String, Value>;

/// Apply `f` to every pair of parallel objects (same key path, same array index).
fn zip_objects(expected: &mut Value, actual: &Value, f: &mut dyn FnMut(&mut Object, &Object)) {
    match (expected, actual) {
        (Value::Object(e), Value::Object(a)) => {
            f(e, a);
            for (key, value) in e.iter_mut() {
                if let Some(a) = a.get(key) {
                    zip_objects(value, a, f);
                }
            }
        }
        (Value::Array(e), Value::Array(a)) => {
            for (e, a) in e.iter_mut().zip(a) {
                zip_objects(e, a, f);
            }
        }
        _ => {}
    }
}

fn text(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str)
}

fn non_empty(value: Option<&Value>) -> Option<&str> {
    text(value).filter(|s| !s.is_empty())
}

pub fn is_message(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|o| o.len() == 1 && o.get("message").is_some_and(Value::is_string))
}

/// Image row ids are mapped by (parent media, cover type), never compared raw
/// (decision 18: integrations insert covers in their own order). The mapping is
/// remembered, so a recorded id must keep meaning the same actual row in every
/// later step and two recorded ids can never share one actual row.
#[derive(Debug, Default)]
pub struct ImageIds {
    forward: HashMap<i64, i64>,
    reverse: HashMap<i64, i64>,
}

fn image_key(image: &Value) -> Option<(String, i64)> {
    let object = image.as_object()?;
    let id = object.get("id")?.as_i64()?;
    let parent = if let Some(movie) = object.get("movieId").and_then(Value::as_i64) {
        format!("movie:{movie}")
    } else {
        format!("show:{}", object.get("showId")?.as_i64()?)
    };
    Some((format!("{parent}:{}", text(object.get("type"))?), id))
}

fn collect_images(value: &Value, out: &mut HashMap<String, i64>) {
    match value {
        Value::Object(o) => {
            if let Some(images) = o.get("images").and_then(Value::as_array) {
                out.extend(images.iter().filter_map(image_key));
            }
            o.values().for_each(|v| collect_images(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| collect_images(v, out)),
        _ => {}
    }
}

fn remap_images(value: &mut Value, f: &mut dyn FnMut(&str, i64) -> i64) {
    match value {
        Value::Object(o) => {
            if let Some(images) = o.get_mut("images").and_then(Value::as_array_mut) {
                for image in images {
                    if let Some((key, id)) = image_key(image) {
                        image["id"] = json!(f(&key, id));
                    }
                }
            }
            o.values_mut().for_each(|v| remap_images(v, f));
        }
        Value::Array(items) => items.iter_mut().for_each(|v| remap_images(v, f)),
        _ => {}
    }
}

impl ImageIds {
    pub fn map(&mut self, expected: &mut Value, actual: &Value) {
        let mut actual_ids = HashMap::new();
        collect_images(actual, &mut actual_ids);
        remap_images(expected, &mut |key, recorded| {
            let Some(&now) = actual_ids.get(key) else {
                return recorded;
            };
            if let Some(&known) = self.forward.get(&recorded) {
                if known == now {
                    return known;
                }
                // A conflict must never fall back to a coincidentally equal
                // recorded numeric id.
                return i64::MIN;
            }
            if self.reverse.contains_key(&now) {
                return i64::MIN;
            }
            self.forward.insert(recorded, now);
            self.reverse.insert(now, recorded);
            now
        });
    }
}

/// Decision 17/18: the picker is checked by shape (`[{code,name,targets:[]}]`),
/// uniqueness, English-name order and its 164 entries, not against the recording.
pub fn language_picker(expected: &mut Value, actual: &Value) {
    let name = |v: &Value| text(v.get("name")).map(str::to_owned);
    let valid = actual.as_array().is_some_and(|items| {
        items.len() == PICKER_ENTRIES
            && items.iter().all(|item| {
                item.as_object().is_some_and(|o| {
                    o.len() == 3
                        && non_empty(o.get("code")).is_some()
                        && non_empty(o.get("name")).is_some()
                        && o.get("targets") == Some(&json!([]))
                })
            })
            && items.windows(2).all(|w| name(&w[0]) <= name(&w[1]))
            && items
                .iter()
                .map(|i| text(i.get("code")).unwrap_or_default().to_lowercase())
                .collect::<std::collections::HashSet<_>>()
                .len()
                == items.len()
    });
    if expected.is_array() && valid {
        *expected = actual.clone();
    }
}

/// Decision 16/18: a field missing from the actual value equals a recorded `null`.
pub fn drop_recorded_nulls(expected: &mut Value, actual: &Value) {
    zip_objects(expected, actual, &mut |e, a| {
        e.retain(|key, value| !value.is_null() || a.contains_key(key));
    });
}

/// Decision 16/18: a missing episode `mediaHash` equals the recorded `""`.
pub fn drop_empty_episode_hash(expected: &mut Value, actual: &Value) {
    zip_objects(expected, actual, &mut |e, a| {
        if e.contains_key("episodeNumber")
            && e.get("mediaHash") == Some(&json!(""))
            && !a.contains_key("mediaHash")
        {
            e.remove("mediaHash");
        }
    });
}

/// Decision 18: the frozen `DailyStatistic` DTO has no `createdAt`/`updatedAt`.
pub fn daily_statistic(expected: &mut Value, actual: &Value) {
    zip_objects(expected, actual, &mut |e, a| {
        if e.contains_key("translationCount") && a.contains_key("translationCount") {
            for key in ["createdAt", "updatedAt"] {
                if !a.contains_key(key) {
                    e.remove(key);
                }
            }
        }
    });
}

/// Decision 18: a 4xx whose recording is a ProblemDetails or empty body is compared
/// by status only; the actual body must be the `{message}` JSON envelope.
pub fn is_problem_details(body: &Value) -> bool {
    body.as_object().is_some_and(|o| {
        o.len() == 4
            && ["status", "title", "traceId", "type"]
                .iter()
                .all(|k| o.contains_key(*k))
    })
}

/// Decision 3/Q30, decision 18: decimal and UUID job ids after `new job id` are one token.
pub fn tokenise_job_ids(value: &mut Value) {
    match value {
        Value::String(s) => *s = tokenise(s),
        Value::Array(items) => items.iter_mut().for_each(tokenise_job_ids),
        Value::Object(o) => o.values_mut().for_each(tokenise_job_ids),
        _ => {}
    }
}

fn tokenise(text: &str) -> String {
    const MARK: &str = "new job id ";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(found) = rest.find(MARK) {
        let after = found + MARK.len();
        out.push_str(&rest[..after]);
        rest = &rest[after..];
        let token_len = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let candidate = &rest[..token_len];
        if let Some(tail) = ["<id>", "<uuid>"]
            .iter()
            .find_map(|token| rest.strip_prefix(token))
        {
            out.push_str(JOB_ID);
            rest = tail;
        } else if is_decimal_id(candidate) || is_uuid(candidate) {
            out.push_str(JOB_ID);
            rest = &rest[token_len..];
        }
    }
    out.push_str(rest);
    out
}

fn is_decimal_id(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

/// Normalise queue identifiers only at job-id fields. The invalid marker makes
/// malformed string values fail shape comparison while preserving job type names
/// and numeric translation-request IDs.
pub fn tokenise_job_fields(value: &mut Value) {
    match value {
        Value::Object(o) => {
            for (key, child) in o.iter_mut() {
                if ["jobId", "currentJobId", "lastJobId"].contains(&key.as_str()) {
                    if let Some(s) = child.as_str() {
                        if s == "<id>" || s == "<uuid>" || is_decimal_id(s) || is_uuid(s) {
                            *child = json!(JOB_ID);
                        } else if key != "jobId" || !s.ends_with("Job") {
                            *child = json!("<invalid-job-id>");
                        }
                    } else if !child.is_null() && (key != "jobId" || !child.is_number()) {
                        *child = json!("<invalid-job-id>");
                    }
                } else {
                    tokenise_job_fields(child);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(tokenise_job_fields),
        _ => {}
    }
}

pub fn tokenise_request_progress_job_id(event: &mut Value) {
    if event.get("event").and_then(Value::as_str) == Some("RequestProgress")
        && let Some(payload) = event.get_mut("payload")
        && let Some(job_id) = payload.get_mut("jobId")
    {
        if let Some(s) = job_id.as_str() {
            *job_id = json!(
                if s == "<id>" || s == "<uuid>" || is_decimal_id(s) || is_uuid(s) {
                    JOB_ID
                } else {
                    "<invalid-job-id>"
                }
            );
        } else if !job_id.is_null() {
            *job_id = json!("<invalid-job-id>");
        }
    }
}

/// Q46: extra `Pending`/`Resumed` history entries (or messages on them), a completion
/// time on failed requests and free-form error text where the recording has C# text.
pub fn pipeline(expected: &mut Value, actual: &Value) {
    match (&mut *expected, actual) {
        (Value::Object(e), Value::Object(a)) => {
            if let (Some(Value::Array(e_events)), Some(Value::Array(a_events))) =
                (e.get_mut("events"), a.get("events"))
                && a_events.iter().all(|x| x.get("status").is_some())
            {
                align_history(e_events, a_events);
            }
            if text(e.get("status")) == Some("Failed") && text(a.get("status")) == Some("Failed") {
                failed_fields(e, a);
            }
            for (key, value) in e.iter_mut() {
                if let Some(a) = a.get(key) {
                    pipeline(value, a);
                }
            }
        }
        (Value::Array(e), Value::Array(a)) => {
            for (e, a) in e.iter_mut().zip(a) {
                pipeline(e, a);
            }
        }
        _ => {}
    }
}

fn failed_fields(e: &mut Object, a: &Object) {
    if e.get("completedAt").is_none_or(Value::is_null) && non_empty(a.get("completedAt")).is_some()
    {
        e.insert("completedAt".into(), a["completedAt"].clone());
    }
    if text(e.get("errorMessage")).is_some() && non_empty(a.get("errorMessage")).is_some() {
        e.insert("errorMessage".into(), a["errorMessage"].clone());
    }
}

fn align_history(expected: &mut Vec<Value>, actual: &[Value]) {
    let mut recorded = std::mem::take(expected).into_iter().peekable();
    for entry in actual {
        let status = text(entry.get("status"));
        if recorded
            .peek()
            .is_some_and(|e| text(e.get("status")) == status)
        {
            let mut matched = recorded.next().expect("peeked");
            history_entry(&mut matched, entry);
            expected.push(matched);
        } else if matches!(status, Some("Pending" | "Resumed")) && valid_history_entry(entry) {
            expected.push(entry.clone());
        } else if let Some(other) = recorded.next() {
            expected.push(other);
        }
    }
    expected.extend(recorded);
}

fn valid_history_entry(entry: &Value) -> bool {
    let Some(o) = entry.as_object() else {
        return false;
    };
    o.keys()
        .all(|k| ["id", "status", "message", "createdAt"].contains(&k.as_str()))
        && o.get("id").is_some_and(|v| v.as_i64().is_some())
        && o.get("status").and_then(Value::as_str).is_some()
        && o.get("createdAt").and_then(Value::as_str).is_some()
        && o.get("message")
            .is_none_or(|v| v.is_null() || v.is_string())
}

fn history_entry(e: &mut Value, a: &Value) {
    let (Some(e), Some(a)) = (e.as_object_mut(), a.as_object()) else {
        return;
    };
    match text(a.get("status")) {
        Some("Pending" | "Resumed") if !e.contains_key("message") => {
            if non_empty(a.get("message")).is_some() {
                e.insert("message".into(), a["message"].clone());
            }
        }
        Some("Failed") if non_empty(a.get("message")).is_some() && e.contains_key("message") => {
            e.insert("message".into(), a["message"].clone());
        }
        _ => {}
    }
}

/// Decision 18/03: a content line without timing omits `startTime`/`endTime`
/// where the original sent `0`.
pub fn untimed_line(expected: &mut Value, actual: &Value) {
    let (Some(e), Some(a)) = (expected.as_object_mut(), actual.as_object()) else {
        return;
    };
    for key in ["startTime", "endTime"] {
        if e.get(key) == Some(&json!(0)) && !a.contains_key(key) {
            e.remove(key);
        }
    }
}

/// Q28: .NET cancelled a Completed request; Rust answers 400, so the request `id`
/// stays Completed (without the cancellation error) in every later list view.
pub fn completed_cancel(expected: &mut Value, actual: &Value, id: i64) {
    zip_objects(expected, actual, &mut |e, a| {
        if e.get("id").and_then(Value::as_i64) == Some(id)
            && a.get("id") == e.get("id")
            && text(e.get("status")) == Some("Cancelled")
            && text(e.get("errorMessage")) == Some("Translation was cancelled")
            && text(a.get("status")) == Some("Completed")
            && !a.contains_key("errorMessage")
        {
            e.insert("status".into(), json!("Completed"));
            e.remove("errorMessage");
        }
    });
}

/// 04, Q32, decision 18: queue and method names, an absent `currentState` without a
/// `lastJobId`, and the Sunday cleanup cron may differ from the recording.
pub fn recurring_jobs(expected: &mut Value, actual: &Value) {
    let (Some(e), Some(a)) = (expected.as_array_mut(), actual.as_array()) else {
        return;
    };
    for (e, a) in e.iter_mut().zip(a) {
        let (Some(e), Some(a)) = (e.as_object_mut(), a.as_object()) else {
            continue;
        };
        if e.get("id") != a.get("id") {
            continue;
        }
        for key in ["queue", "jobMethod"] {
            if non_empty(e.get(key)).is_some() && non_empty(a.get(key)).is_some() {
                e.insert(key.into(), a[key].clone());
            }
        }
        if e.contains_key("currentState")
            && !a.contains_key("currentState")
            && a.get("lastJobId").is_none_or(Value::is_null)
        {
            e.remove("currentState");
        }
        if text(e.get("id")) == Some("CleanupJob")
            && text(e.get("cron")) == Some("0 0 * * 1")
            && text(a.get("cron")) == Some("0 0 * * 0")
        {
            e.insert("cron".into(), a["cron"].clone());
        }
    }
}

/// Q10, decision 18: pair counts follow the Rust totals; only the keys are compared.
pub fn statistics_pairs(expected: &mut Value, actual: &Value) {
    let (Some(e), Some(a)) = (
        expected
            .get_mut("languagePairs")
            .and_then(Value::as_object_mut),
        actual.get("languagePairs").and_then(Value::as_object),
    ) else {
        return;
    };
    if !e.keys().eq(a.keys()) {
        return;
    }
    for (key, value) in e.iter_mut() {
        if value.is_number() && a[key].is_number() {
            *value = a[key].clone();
        }
    }
}

/// Q5, decision 18: .NET returned `CreatedAt`/`CompletedAt` lists inverted, so the
/// recorded order is reversed. A recorded page is rebuilt from the last complete
/// recorded list with the same filters (`full`), because reversing one page would
/// pick the wrong rows.
pub fn reverse_requests(
    expected: &mut Value,
    query: &std::collections::BTreeMap<String, String>,
    full: Option<&Value>,
) {
    let paged = query.contains_key("pageSize") || query.contains_key("pageNumber");
    let source = if paged { full } else { Some(&*expected) };
    let Some(mut items) = source
        .and_then(|v| v.get("items"))
        .and_then(Value::as_array)
        .cloned()
    else {
        return;
    };
    items.reverse();
    if paged {
        let size = query
            .get("pageSize")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(20);
        let number = query
            .get("pageNumber")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1);
        items = items
            .into_iter()
            .skip(number.saturating_sub(1) * size)
            .take(size)
            .collect();
    }
    if let Some(slot) = expected.get_mut("items") {
        *slot = Value::Array(items);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(id: i64, movie: i64, kind: &str) -> Value {
        json!({"id":id,"movieId":movie,"type":kind,"path":"/p"})
    }

    /// Decision 18: ids map by (media, cover type) and stay consistent across steps.
    #[test]
    fn image_ids_follow_media_and_cover_type_consistently() {
        let mut map = ImageIds::default();
        let actual = json!({"items":[{"id":1,"images":[image(2,1,"poster"),image(1,1,"fanart")]}]});
        let mut expected =
            json!({"items":[{"id":1,"images":[image(1,1,"poster"),image(2,1,"fanart")]}]});
        map.map(&mut expected, &actual);
        assert_eq!(expected, actual);
        // A later step keeps the learned mapping.
        let mut expected = json!({"items":[{"id":1,"images":[image(1,1,"poster")]}]});
        map.map(
            &mut expected,
            &json!({"items":[{"id":1,"images":[image(2,1,"poster")]}]}),
        );
        assert_eq!(expected["items"][0]["images"][0]["id"], 2);
        // ...so a changed actual row, a different cover or another media is rejected.
        let mut expected = json!({"items":[{"id":1,"images":[image(1,1,"poster")]}]});
        let other_row = json!({"items":[{"id":1,"images":[image(7,1,"poster")]}]});
        map.map(&mut expected, &other_row);
        assert_ne!(expected, other_row);
        let mut expected = json!({"items":[{"id":3,"images":[image(5,3,"poster")]}]});
        let other_media = json!({"items":[{"id":3,"images":[image(2,3,"poster")]}]});
        map.map(&mut expected, &other_media);
        assert_ne!(
            expected, other_media,
            "actual row 2 already belongs to recorded 1"
        );
        let mut collision_map = ImageIds::default();
        let mut expected = json!({"images":[image(1,1,"poster"),image(2,1,"fanart")]});
        let actual = json!({"images":[image(2,1,"poster"),image(2,1,"fanart")]});
        collision_map.map(&mut expected, &actual);
        assert_ne!(
            expected, actual,
            "a reverse-map collision is a comparison failure"
        );
        let mut expected = json!({"items":[{"id":1,"images":[image(1,1,"banner")]}]});
        let no_cover = json!({"items":[{"id":1,"images":[image(2,1,"poster")]}]});
        map.map(&mut expected, &no_cover);
        assert_ne!(expected, no_cover);
    }

    /// Decision 17/18.
    #[test]
    fn language_picker_needs_shape_count_order_and_unique_codes() {
        let picker = |n: usize| {
            Value::Array(
                (0..n)
                    .map(|i| json!({"code":format!("c{i:03}"),"name":format!("N{i:03}"),"targets":[]}))
                    .collect(),
            )
        };
        let recorded = picker(393);
        let mut expected = recorded.clone();
        language_picker(&mut expected, &picker(164));
        assert_eq!(expected, picker(164));
        for bad in [picker(163), picker(165)] {
            let mut expected = recorded.clone();
            language_picker(&mut expected, &bad);
            assert_eq!(expected, recorded);
        }
        let mut unsorted = picker(164);
        unsorted.as_array_mut().unwrap().swap(0, 1);
        let mut duplicate = picker(164);
        duplicate[1]["code"] = json!("C000");
        let mut extra_key = picker(164);
        extra_key[3]["extra"] = json!(1);
        let mut targets = picker(164);
        targets[3]["targets"] = json!(["x"]);
        for bad in [unsorted, duplicate, extra_key, targets] {
            let mut expected = recorded.clone();
            language_picker(&mut expected, &bad);
            assert_eq!(expected, recorded);
        }
    }

    /// Decision 16/18: only a recorded null that is missing is dropped.
    #[test]
    fn missing_fields_equal_recorded_nulls_only() {
        let mut expected = json!({"a":null,"b":null,"c":1,"d":[{"e":null}]});
        drop_recorded_nulls(&mut expected, &json!({"b":null,"c":1,"d":[{}]}));
        assert_eq!(expected, json!({"b":null,"c":1,"d":[{}]}));
        let mut expected = json!({"c":1,"z":"x"});
        drop_recorded_nulls(&mut expected, &json!({"c":1}));
        assert_eq!(
            expected,
            json!({"c":1,"z":"x"}),
            "non-null fields stay required"
        );
    }

    #[test]
    fn empty_episode_hash_equals_missing_but_nothing_else_does() {
        let mut expected = json!({"items":[{"seasons":[{"episodes":[{"episodeNumber":1,"mediaHash":""}]}],"mediaHash":""}]});
        let actual =
            json!({"items":[{"seasons":[{"episodes":[{"episodeNumber":1}]}],"mediaHash":""}]});
        drop_empty_episode_hash(&mut expected, &actual);
        assert_eq!(expected, actual);
        let mut expected =
            json!({"episodes":[{"episodeNumber":1,"mediaHash":"abc"},{"mediaHash":""}]});
        let before = expected.clone();
        drop_empty_episode_hash(&mut expected, &json!({"episodes":[{"episodeNumber":1},{}]}));
        assert_eq!(expected, before, "only an empty hash on an episode");
    }

    #[test]
    fn daily_statistic_drops_only_its_two_timestamps() {
        let mut expected = json!([{"id":1,"translationCount":8,"createdAt":"<timestamp>","updatedAt":"<timestamp>","date":"<timestamp>"}]);
        daily_statistic(
            &mut expected,
            &json!([{"id":1,"translationCount":8,"date":"<timestamp>"}]),
        );
        assert_eq!(
            expected,
            json!([{"id":1,"translationCount":8,"date":"<timestamp>"}])
        );
        let mut expected = json!([{"id":1,"createdAt":"x","date":"d"}]);
        let before = expected.clone();
        daily_statistic(&mut expected, &json!([{"id":1}]));
        assert_eq!(expected, before, "only DailyStatistic rows");
        let mut expected = json!([{"translationCount":1,"date":"d"}]);
        let before = expected.clone();
        daily_statistic(&mut expected, &json!([{"translationCount":1}]));
        assert_eq!(expected, before, "date is not droppable");
    }

    #[test]
    fn problem_details_shape_is_exact() {
        let problem = json!({"status":404,"title":"Not Found","traceId":"<uuid>","type":"t"});
        assert!(is_problem_details(&problem));
        assert!(!is_problem_details(
            &json!({"status":404,"title":"Not Found","traceId":"<uuid>"})
        ));
        assert!(!is_problem_details(
            &json!({"status":404,"title":"x","traceId":"y","type":"t","extra":1})
        ));
        assert!(is_message(&json!({"message":"x"})));
        assert!(!is_message(&json!({"message":"x","extra":1})));
    }

    /// Decision 3, Q30.
    #[test]
    fn job_ids_become_one_token_whether_decimal_or_uuid() {
        for tail in ["<id>", "<uuid>"] {
            let mut value = json!(format!(
                "Translation request with id 4 has been resumed, new job id {tail}"
            ));
            tokenise_job_ids(&mut value);
            assert_eq!(
                value,
                "Translation request with id 4 has been resumed, new job id <job-id>"
            );
        }
        for tail in ["17", "550e8400-e29b-41d4-a716-446655440000"] {
            let mut value = json!(format!("new job id {tail}"));
            tokenise_job_ids(&mut value);
            assert_eq!(value, "new job id <job-id>");
        }
        let mut other = json!({"m":"job id <uuid>, new job id <text>, new job id 5","n":["new job id <id> and new job id <uuid>"]});
        tokenise_job_ids(&mut other);
        assert_eq!(
            other,
            json!({"m":"job id <uuid>, new job id <text>, new job id <job-id>","n":["new job id <job-id> and new job id <job-id>"]})
        );
        let mut fields = json!({"jobId":"17","currentJobId":"550e8400-e29b-41d4-a716-446655440000","lastJobId":"<uuid>","request":{"id":17},"kind":"TranslationJob"});
        tokenise_job_fields(&mut fields);
        assert_eq!(
            fields,
            json!({"jobId":"<job-id>","currentJobId":"<job-id>","lastJobId":"<job-id>","request":{"id":17},"kind":"TranslationJob"})
        );
        let mut bad = json!({"jobId":"not-a-job-id"});
        tokenise_job_fields(&mut bad);
        assert_eq!(bad["jobId"], "<invalid-job-id>");
        let mut bad_queue_field = json!({"currentJobId":17});
        tokenise_job_fields(&mut bad_queue_field);
        assert_eq!(bad_queue_field["currentJobId"], "<invalid-job-id>");
    }

    /// 09 decision 18 / decision 3 / Q30: only RequestProgress queue-id fields normalize.
    #[test]
    fn sse_job_id_fields_normalize_and_reject_invalid_values() {
        let mut valid = json!({"event":"RequestProgress","payload":{"id":17,"jobId":"550e8400-e29b-41d4-a716-446655440000"}});
        tokenise_request_progress_job_id(&mut valid);
        assert_eq!(valid["payload"]["id"], 17);
        assert_eq!(valid["payload"]["jobId"], JOB_ID);

        let mut invalid =
            json!({"event":"RequestProgress","payload":{"id":17,"jobId":"not-a-job-id"}});
        tokenise_request_progress_job_id(&mut invalid);
        assert_eq!(invalid["payload"]["jobId"], "<invalid-job-id>");
        let mut invalid_type = json!({"event":"RequestProgress","payload":{"id":17,"jobId":17}});
        tokenise_request_progress_job_id(&mut invalid_type);
        assert_eq!(invalid_type["payload"]["jobId"], "<invalid-job-id>");

        let mut job_type = json!({"event":"JobStateUpdated","payload":{"jobId":"TranslationJob","state":"Processing"}});
        tokenise_request_progress_job_id(&mut job_type);
        assert_eq!(job_type["payload"]["jobId"], "TranslationJob");
    }

    fn entry(id: i64, status: &str, message: Option<&str>) -> Value {
        let mut e = json!({"createdAt":"<timestamp>","id":id,"status":status});
        if let Some(m) = message {
            e["message"] = json!(m);
        }
        e
    }

    /// Q46.
    #[test]
    fn history_accepts_extra_pending_and_resumed_entries_only() {
        let recorded = json!({"events":[entry(1,"Pending",None),entry(2,"InProgress",None)]});
        let mut expected = recorded.clone();
        let actual = json!({"events":[entry(1,"Pending",Some("Pending")),entry(5,"Resumed",Some("Resumed")),entry(2,"InProgress",None)]});
        pipeline(&mut expected, &actual);
        assert_eq!(expected, actual);
        for bad in [
            json!({"events":[entry(1,"Pending",None),entry(9,"Cancelled",None),entry(2,"InProgress",None)]}),
            json!({"events":[entry(1,"Pending",None)]}),
            json!({"events":[entry(1,"Pending",None),entry(2,"Completed",None)]}),
            json!({"events":[{"status":"Resumed","unexpected":"leaked"}]}),
            json!({"events":[{"id":"bad","status":"Pending","createdAt":"now"}]}),
            json!({"events":[{"id":4,"status":"Pending","createdAt":4}]}),
        ] {
            let mut expected = recorded.clone();
            pipeline(&mut expected, &bad);
            assert_ne!(expected, bad);
        }
        let mut expected = json!({"events":[entry(1,"InProgress",None)]});
        pipeline(
            &mut expected,
            &json!({"events":[entry(1,"InProgress",Some("x"))]}),
        );
        assert_eq!(
            expected,
            json!({"events":[entry(1,"InProgress",None)]}),
            "message only on Pending/Resumed"
        );
    }

    #[test]
    fn failed_requests_take_a_completion_time_and_free_form_error_text() {
        let recorded = json!({"status":"Failed","errorMessage":"Could not find file 'x'.","completedAt":null,"id":5});
        let mut expected = recorded.clone();
        let actual = json!({"status":"Failed","errorMessage":"I/O error","completedAt":"<timestamp>","id":5});
        pipeline(&mut expected, &actual);
        assert_eq!(expected, actual);
        let mut absent = json!({"status":"Failed","id":5});
        pipeline(&mut absent, &actual);
        assert_eq!(absent["completedAt"], "<timestamp>");
        assert!(
            absent.get("errorMessage").is_none(),
            "no recorded text, no allowance"
        );
        for (status, error) in [("Completed", "I/O error"), ("Failed", "")] {
            let mut expected = recorded.clone();
            let mut other = actual.clone();
            other["status"] = json!(status);
            other["errorMessage"] = json!(error);
            pipeline(&mut expected, &other);
            assert_eq!(expected["errorMessage"], "Could not find file 'x'.");
        }
        let mut expected = json!({"status":"Failed","id":5,"completedAt":null});
        pipeline(
            &mut expected,
            &json!({"status":"Failed","id":6,"completedAt":"<timestamp>"}),
        );
        assert_eq!(expected["id"], 5);
        let mut completed = json!({"status":"Completed","completedAt":null});
        pipeline(
            &mut completed,
            &json!({"status":"Completed","completedAt":"<timestamp>"}),
        );
        assert_eq!(
            completed["completedAt"],
            Value::Null,
            "only failed requests"
        );
    }

    /// Q28.
    #[test]
    fn a_refused_cancel_leaves_only_that_request_completed() {
        let cancelled = |id: i64| json!({"id":id,"status":"Cancelled","errorMessage":"Translation was cancelled"});
        let completed = |id: i64| json!({"id":id,"status":"Completed"});
        let mut expected = json!({"items":[cancelled(3),cancelled(4)]});
        completed_cancel(
            &mut expected,
            &json!({"items":[completed(3),cancelled(4)]}),
            3,
        );
        assert_eq!(expected, json!({"items":[completed(3),cancelled(4)]}));
        for actual in [
            json!({"items":[completed(4),completed(3)]}),
            json!({"items":[cancelled(3),cancelled(4)]}),
            json!({"items":[{"id":3,"status":"Failed"},cancelled(4)]}),
            json!({"items":[{"id":3,"status":"Completed","errorMessage":"x"},cancelled(4)]}),
        ] {
            let mut expected = json!({"items":[cancelled(3),cancelled(4)]});
            completed_cancel(&mut expected, &actual, 3);
            assert_eq!(expected, json!({"items":[cancelled(3),cancelled(4)]}));
        }
        let mut other = json!({"items":[cancelled(4)]});
        completed_cancel(&mut other, &json!({"items":[completed(4)]}), 3);
        assert_eq!(
            other,
            json!({"items":[cancelled(4)]}),
            "only the refused id"
        );
    }

    fn job(id: &str, queue: &str, method: &str, cron: &str, state: Option<&str>) -> Value {
        let mut j = json!({"id":id,"queue":queue,"jobMethod":method,"cron":cron});
        if let Some(s) = state {
            j["currentState"] = json!(s);
        }
        j
    }

    /// 04, Q32.
    #[test]
    fn recurring_jobs_allow_only_names_state_and_cleanup_cron() {
        let recorded = json!([
            job(
                "CleanupJob",
                "default",
                "Execute",
                "0 0 * * 1",
                Some("Planned")
            ),
            job(
                "SyncMovieJob",
                "default",
                "Execute",
                "0 4 * * *",
                Some("Planned")
            )
        ]);
        let actual = json!([
            job("CleanupJob", "system", "CleanupJob", "0 0 * * 0", None),
            job("SyncMovieJob", "movies", "SyncMovieJob", "0 4 * * *", None)
        ]);
        let mut expected = recorded.clone();
        recurring_jobs(&mut expected, &actual);
        assert_eq!(expected, actual);
        // Other cron strings, ids and a present lastJobId state stay strict.
        let mut wrong_cron = actual.clone();
        wrong_cron[1]["cron"] = json!("0 5 * * *");
        let mut expected = recorded.clone();
        recurring_jobs(&mut expected, &wrong_cron);
        assert_ne!(expected, wrong_cron);
        let mut wrong_sunday = actual.clone();
        wrong_sunday[0]["cron"] = json!("0 0 * * 2");
        let mut expected = recorded.clone();
        recurring_jobs(&mut expected, &wrong_sunday);
        assert_ne!(expected, wrong_sunday);
        let mut with_last = actual.clone();
        with_last[0]["lastJobId"] = json!("<uuid>");
        let mut expected = recorded.clone();
        recurring_jobs(&mut expected, &with_last);
        assert!(expected[0].get("currentState").is_some());
        let mut reordered = actual.clone();
        reordered.as_array_mut().unwrap().swap(0, 1);
        let mut expected = recorded.clone();
        recurring_jobs(&mut expected, &reordered);
        assert_ne!(expected, reordered);
    }

    /// Q10.
    #[test]
    fn statistics_pairs_follow_totals_but_keys_must_match() {
        let mut expected = json!({"languagePairs":{"en:nl":2},"totalFilesTranslated":3});
        statistics_pairs(
            &mut expected,
            &json!({"languagePairs":{"en:nl":8},"totalFilesTranslated":4}),
        );
        assert_eq!(
            expected,
            json!({"languagePairs":{"en:nl":8},"totalFilesTranslated":3})
        );
        for actual in [
            json!({"languagePairs":{"en:de":8}}),
            json!({"languagePairs":{"en:nl":8,"en:de":1}}),
            json!({}),
        ] {
            let mut expected = json!({"languagePairs":{"en:nl":2}});
            statistics_pairs(&mut expected, &actual);
            assert_eq!(expected, json!({"languagePairs":{"en:nl":2}}));
        }
    }

    fn requests(ids: &[i64]) -> Value {
        json!({"items":ids.iter().map(|id| json!({"id":id})).collect::<Vec<_>>(),"totalCount":ids.len()})
    }

    /// Q5.
    #[test]
    fn recorded_order_is_reversed_and_pages_are_rebuilt_from_the_full_list() {
        let none = std::collections::BTreeMap::new();
        let mut expected = requests(&[4, 3, 2, 1]);
        reverse_requests(&mut expected, &none, None);
        assert_eq!(expected, requests(&[1, 2, 3, 4]));
        let query = [
            ("pageNumber".to_owned(), "2".to_owned()),
            ("pageSize".to_owned(), "1".to_owned()),
        ]
        .into();
        let mut page = json!({"items":[{"id":3}],"totalCount":4});
        reverse_requests(&mut page, &query, Some(&requests(&[4, 3, 2, 1])));
        assert_eq!(page["items"], json!([{"id":2}]));
        let mut page = json!({"items":[{"id":3}],"totalCount":4});
        reverse_requests(&mut page, &query, None);
        assert_eq!(page["items"], json!([{"id":3}]), "no full list, no change");
    }
}
