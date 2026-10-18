//! Public defaults for the request-template API (06 §Default request templates).

use lingarr_core::settings::ProviderId;
use lingarr_types::templates::TemplateDefaults;

pub const OPENAI_REQUEST_TEMPLATE: &str = r#"{"model":"{model}","messages":[{"role":"system","content":"{systemPrompt}"},{"role":"user","content":"{userMessage}"}]}"#;
pub const LOCAL_AI_CHAT_REQUEST_TEMPLATE: &str = OPENAI_REQUEST_TEMPLATE;
pub const DEEPSEEK_REQUEST_TEMPLATE: &str = r#"{"model":"{model}","messages":[{"role":"system","content":"{systemPrompt}"},{"role":"user","content":"{userMessage}"}],"stream":false}"#;
pub const ANTHROPIC_REQUEST_TEMPLATE: &str = r#"{"model":"{model}","max_tokens":1024,"system":"{systemPrompt}","messages":[{"role":"user","content":"{userMessage}"}]}"#;
pub const LOCAL_AI_GENERATE_REQUEST_TEMPLATE: &str =
    r#"{"model":"{model}","prompt":"{systemPrompt}\n\n{userMessage}","stream":false}"#;
pub const GEMINI_REQUEST_TEMPLATE: &str = r#"{"systemInstruction":{"parts":[{"text":"{systemPrompt}"}]},"contents":[{"parts":[{"text":"{userMessage}"}]}]}"#;

/// Setting-key → compact JSON template, including both LocalAI modes.
pub fn default_templates() -> TemplateDefaults {
    [
        (
            lingarr_core::settings::OPENAI_REQUEST_TEMPLATE,
            OPENAI_REQUEST_TEMPLATE,
        ),
        (
            lingarr_core::settings::ANTHROPIC_REQUEST_TEMPLATE,
            ANTHROPIC_REQUEST_TEMPLATE,
        ),
        (
            lingarr_core::settings::GEMINI_REQUEST_TEMPLATE,
            GEMINI_REQUEST_TEMPLATE,
        ),
        (
            lingarr_core::settings::DEEPSEEK_REQUEST_TEMPLATE,
            DEEPSEEK_REQUEST_TEMPLATE,
        ),
        (
            lingarr_core::settings::LOCAL_AI_CHAT_REQUEST_TEMPLATE,
            LOCAL_AI_CHAT_REQUEST_TEMPLATE,
        ),
        (
            lingarr_core::settings::LOCAL_AI_GENERATE_REQUEST_TEMPLATE,
            LOCAL_AI_GENERATE_REQUEST_TEMPLATE,
        ),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect()
}

pub(crate) fn template_key(provider: ProviderId, chat: bool) -> &'static str {
    use lingarr_core::settings as keys;
    match provider {
        ProviderId::OpenAi => keys::OPENAI_REQUEST_TEMPLATE,
        ProviderId::Anthropic => keys::ANTHROPIC_REQUEST_TEMPLATE,
        ProviderId::Gemini => keys::GEMINI_REQUEST_TEMPLATE,
        ProviderId::DeepSeek => keys::DEEPSEEK_REQUEST_TEMPLATE,
        ProviderId::LocalAi if chat => keys::LOCAL_AI_CHAT_REQUEST_TEMPLATE,
        ProviderId::LocalAi => keys::LOCAL_AI_GENERATE_REQUEST_TEMPLATE,
    }
}

/// Replace only placeholders present in the original text. Inserted subtitle text must
/// never itself be interpreted as a template (06 §Prompt building).
pub(crate) fn substitute(template: &str, replacements: &[(&str, &str)]) -> String {
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        output.push_str(&rest[..start]);
        rest = &rest[start..];
        if let Some((key, value)) = replacements.iter().find(|(key, _)| rest.starts_with(key)) {
            output.push_str(value);
            rest = &rest[key.len()..];
        } else {
            output.push('{');
            rest = &rest[1..];
        }
    }
    output.push_str(rest);
    output
}

pub(crate) fn render(template: &str, replacements: &[(&str, &str)]) -> Result<String, String> {
    let escaped: Vec<_> = replacements
        .iter()
        .map(|(key, value)| {
            let json = serde_json::to_string(value).expect("string serialization is infallible");
            (*key, json[1..json.len() - 1].to_owned())
        })
        .collect();
    let values: Vec<_> = escaped
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    let body = substitute(template, &values);
    serde_json::from_str::<serde_json::Value>(&body)
        .map_err(|e| format!("Invalid request template: {e}"))?;
    Ok(body)
}
