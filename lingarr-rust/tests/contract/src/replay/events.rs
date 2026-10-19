use crate::{
    fixture::{CHANNELS, Event, sse_mapping},
    normalize::{Mismatch, shape_eq},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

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
fn extra_setting(event: &Observed) -> bool {
    event.topic == "setting-updates"
        && event.name == "SettingUpdate"
        && event.payload.as_object().is_some_and(|o| o.len() == 2)
        && event.payload.get("value").is_some_and(Value::is_string)
        && event
            .payload
            .get("key")
            .and_then(Value::as_str)
            .is_some_and(|k| {
                ![
                    "api_key",
                    "radarr_api_key",
                    "sonarr_api_key",
                    "openai_api_key",
                    "anthropic_api_key",
                    "gemini_api_key",
                    "deepseek_api_key",
                    "local_ai_api_key",
                ]
                .contains(&k)
            })
}
/// Topic interleaving has no significance; each topic's sequence and duplicates do.
/// Only extra non-secret SettingUpdate events may be skipped while matching.
pub fn compare(
    expected: &[Event],
    actual: &[Observed],
    automation_final: bool,
    remove_event: bool,
) -> (Vec<Mismatch>, bool) {
    let mut want: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut got: BTreeMap<String, Vec<&Observed>> = BTreeMap::new();
    for event in expected {
        if let (Some(topic), Some(name)) = (&event.sse_topic, &event.sse_event) {
            want.entry(topic.clone())
                .or_default()
                .push(json!({"event":name,"payload":event.payload}));
        }
    }
    for event in actual {
        got.entry(event.topic.clone()).or_default().push(event);
    }
    let topics: std::collections::BTreeSet<_> = want.keys().chain(got.keys()).cloned().collect();
    let mut mismatches = Vec::new();
    let mut allowed = false;
    for topic in topics {
        let expected = want.remove(&topic).unwrap_or_default();
        let actual = got.remove(&topic).unwrap_or_default();
        let mut position = 0;
        let mut retained = Vec::new();
        let mut final_count = 0;
        let mut remove_count = 0;
        for event in actual {
            let value = event.value();
            if expected
                .get(position)
                .is_some_and(|e| shape_eq(e, &value).is_ok())
            {
                retained.push(value);
                position += 1;
            } else if extra_setting(event) {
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
        assert!(compare(&e, &a, false, false).0.is_empty());
        a.swap(0, 2);
        assert!(!compare(&e, &a, false, false).0.is_empty());
        a.swap(0, 2);
        a.push(a[0].clone());
        assert!(!compare(&e, &a, false, false).0.is_empty());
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
        assert_eq!(compare(&e, &a, false, false), (vec![], true));
        assert!(!compare(&e, &a[..1], false, false).0.is_empty());
        for key in ["api_key", "radarr_api_key", "local_ai_api_key"] {
            assert!(
                !compare(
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
            !compare(&[], &[observed("Unknown", json!({}))], false, false)
                .0
                .is_empty()
        );
    }
    #[test]
    fn q40_requires_exactly_one_final_and_q27_allows_one_remove_event() {
        let e = vec![recorded(
            "JobProgress",
            "JobStateUpdated",
            json!({"jobId":"AutomatedTranslationJob","state":"Processing"}),
        )];
        let mut a = vec![observed("JobStateUpdated", e[0].payload.clone())];
        assert!(!compare(&e, &a, true, false).0.is_empty());
        a.push(observed(
            "JobStateUpdated",
            json!({"jobId":"AutomatedTranslationJob","state":"Succeeded"}),
        ));
        assert!(compare(&e, &a, true, false).0.is_empty());
        a.push(a[1].clone());
        assert!(!compare(&e, &a, true, false).0.is_empty());
        let a = vec![observed("ActiveTranslations", json!([]))];
        assert!(compare(&[], &a, false, true).0.is_empty());
        assert!(!compare(&[], &a, false, false).0.is_empty());
    }
}
