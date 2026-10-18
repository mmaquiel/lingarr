//! Provider-specific structured wire protocols (06 §Per-provider wire protocol).

use lingarr_core::{settings::ProviderId, translation::BatchItem};
use lingarr_types::translate::ContentLine;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

use crate::snapshot::Snapshot;

pub(crate) fn chat_body(model: &str, prompt: &str, user: &str) -> Value {
    json!({"model":model,"messages":[{"role":"system","content":prompt},{"role":"user","content":user}]})
}

pub(crate) fn batch_body(
    provider: ProviderId,
    config: &Snapshot,
    prompt: &str,
    items: &[BatchItem],
) -> Value {
    let user = serde_json::to_string(
        &items
            .iter()
            .map(|i| ContentLine {
                position: i.position,
                line: i.line.clone(),
            })
            .collect::<Vec<_>>(),
    )
    .expect("batch JSON");
    let item_schema = json!({"type":"object","properties":{"position":{"type":"integer"},"line":{"type":"string"}},"required":["position","line"]});
    let mut schema = json!({"type":"object","properties":{"translations":{"type":"array","items":item_schema}},"required":["translations"]});
    match provider {
        ProviderId::OpenAi | ProviderId::LocalAi
            if config.chat || provider == ProviderId::OpenAi =>
        {
            schema["additionalProperties"] = json!(false);
            schema["properties"]["translations"]["items"]["additionalProperties"] = json!(false);
            let mut format = json!({"type":"json_schema","json_schema":{"name":"batch_translation_response","schema":schema}});
            if provider == ProviderId::LocalAi {
                format["json_schema"]["strict"] = json!(true);
                format["json_schema"]["schema"]["properties"]["translations"]["items"]["properties"]
                    ["position"]["description"] = json!("Position number of the subtitle item");
                format["json_schema"]["schema"]["properties"]["translations"]["items"]["properties"]
                    ["line"]["description"] = json!("Translated subtitle text");
            }
            let mut body = chat_body(&config.model, prompt, &user);
            body["response_format"] = format;
            body
        }
        ProviderId::Anthropic => {
            schema["properties"]["translations"]["description"] =
                json!("Array of translated subtitle items with their positions");
            schema["properties"]["translations"]["items"]["properties"]["position"]["description"] =
                json!("Position/index of the subtitle item");
            schema["properties"]["translations"]["items"]["properties"]["line"]["description"] =
                json!("Translated subtitle text");
            // TODO(Q18): make configurable.
            json!({"model":config.model,"max_tokens":1024,"system":prompt,
                "tools":[{"name":"record_translation_batch","description":"Record batch translation results using well-structured JSON.","input_schema":schema}],
                "tool_choice":{"type":"tool","name":"record_translation_batch"},"messages":[{"role":"user","content":user}]})
        }
        ProviderId::Gemini => {
            // TODO(Q18): make configurable. The original sends no output token cap for
            // Gemini, so none is added here (Q18 only keeps the existing caps).
            json!({"systemInstruction":{"parts":[{"text":prompt}]},"contents":[{"parts":[{"text":user}]}],
                "generationConfig":{"response_mime_type":"application/json","response_schema":{"type":"array","items":item_schema}}})
        }
        ProviderId::LocalAi => {
            json!({"model":config.model,"prompt":format!("{prompt}\n\nPlease return the response as a JSON array with objects containing 'position' and 'line' fields. Example: [{{\"position\": 1, \"line\": \"translated text\"}}]\n\n{user}"),"stream":false})
        }
        ProviderId::DeepSeek => unreachable!("DeepSeek has no batch interface"),
        ProviderId::OpenAi => unreachable!(),
    }
}

pub(crate) fn line(provider: ProviderId, chat: bool, response: &Value) -> Result<String, String> {
    let text = match provider {
        ProviderId::Anthropic => response["content"]
            .as_array()
            .and_then(|blocks| blocks.iter().find(|b| b["type"] == "text"))
            .and_then(|b| b["text"].as_str()),
        ProviderId::Gemini => response
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(Value::as_str),
        ProviderId::LocalAi if !chat => response["response"].as_str(),
        _ => response
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str),
    };
    let text = text.ok_or_else(|| {
        if provider == ProviderId::Anthropic {
            format!(
                "Invalid or empty response from {provider}; stop_reason: {}",
                response["stop_reason"]
            )
        } else {
            format!("Invalid or empty response from {provider}")
        }
    })?;
    let text = if provider == ProviderId::DeepSeek {
        text.trim()
    } else {
        text
    };
    // Gemini returns `Text ?? ""` in the original; only missing parts fail.
    if text.is_empty() && matches!(provider, ProviderId::DeepSeek | ProviderId::LocalAi) {
        return Err(format!("Invalid or empty response from {provider}"));
    }
    Ok(text.to_owned())
}

pub(crate) fn batch(
    provider: ProviderId,
    chat: bool,
    response: &Value,
    structured: bool,
) -> Result<BTreeMap<i32, String>, String> {
    let translations = if provider == ProviderId::Anthropic {
        response["content"]
            .as_array()
            .and_then(|blocks| blocks.iter().find(|b| b["type"] == "tool_use"))
            .and_then(|b| b.pointer("/input/translations"))
            .cloned()
            .ok_or_else(|| {
                format!(
                    "Missing tool_use translations; stop_reason: {}",
                    response["stop_reason"]
                )
            })?
    } else {
        let text = line(provider, chat, response)?;
        if provider == ProviderId::LocalAi && !structured {
            let start = text.find('[').ok_or("Response contains no JSON array")?;
            let end = text
                .rfind(']')
                .filter(|end| *end >= start)
                .ok_or("Response contains no complete JSON array")?;
            serde_json::from_str(&text[start..=end])
                .map_err(|e| format!("Invalid batch JSON: {e}"))?
        } else {
            let parsed: Value = serde_json::from_str(&text)
                .or_else(|original| {
                    let trimmed = text.trim();
                    if provider == ProviderId::Gemini
                        && trimmed.starts_with('[')
                        && !trimmed.ends_with(']')
                        && let Some(end) = trimmed.rfind('}')
                    {
                        let repaired = serde_json::from_str(&format!("{}]", &trimmed[..=end]));
                        if repaired.is_ok() {
                            tracing::warn!("Repaired truncated Gemini batch JSON");
                        }
                        return repaired;
                    }
                    Err(original)
                })
                .map_err(|e| format!("Invalid batch JSON: {e}"))?;
            if provider == ProviderId::Gemini {
                parsed
            } else {
                parsed
                    .get("translations")
                    .cloned()
                    .ok_or("Response does not contain 'translations' property")?
            }
        }
    };
    merge(translations, provider == ProviderId::LocalAi)
}

fn merge(mut translations: Value, case_insensitive: bool) -> Result<BTreeMap<i32, String>, String> {
    if case_insensitive && let Some(items) = translations.as_array_mut() {
        for item in items {
            if let Some(object) = item.as_object_mut() {
                *object = std::mem::take(object)
                    .into_iter()
                    .map(|(k, v)| (k.to_ascii_lowercase(), v))
                    .collect();
            }
        }
    }
    #[derive(Deserialize)]
    struct Entry {
        position: i32,
        line: String,
    }
    let entries: Vec<Entry> = serde_json::from_value(translations)
        .map_err(|e| format!("Invalid batch translations: {e}"))?;
    let mut merged: BTreeMap<i32, String> = BTreeMap::new();
    for entry in entries {
        let text = merged.entry(entry.position).or_default();
        if !entry.line.trim().is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&entry.line);
        }
    }
    Ok(merged)
}
