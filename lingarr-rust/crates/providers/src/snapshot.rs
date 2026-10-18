use std::time::Duration;

use lingarr_core::settings::{self as keys, ProviderId, SettingsStore};
use reqwest::Client;

use crate::templates;

pub(crate) struct Snapshot {
    pub model: String,
    pub key: String,
    pub version: String,
    pub endpoint: String,
    pub chat: bool,
    pub template: String,
    pub prompt: String,
    pub context: Option<String>,
    pub codes: bool,
    pub attempts: u64,
    pub delay: Duration,
    pub multiplier: u32,
    pub client: Client,
}

pub(crate) fn provider_keys(provider: ProviderId) -> (&'static str, &'static str) {
    match provider {
        ProviderId::OpenAi => (keys::OPENAI_MODEL, keys::OPENAI_API_KEY),
        ProviderId::Anthropic => (keys::ANTHROPIC_MODEL, keys::ANTHROPIC_API_KEY),
        ProviderId::Gemini => (keys::GEMINI_MODEL, keys::GEMINI_API_KEY),
        ProviderId::DeepSeek => (keys::DEEPSEEK_MODEL, keys::DEEPSEEK_API_KEY),
        ProviderId::LocalAi => (keys::LOCAL_AI_MODEL, keys::LOCAL_AI_API_KEY),
    }
}

impl Snapshot {
    pub async fn load(provider: ProviderId, store: &dyn SettingsStore) -> Result<Self, String> {
        let (model_key, api_key) = provider_keys(provider);
        let requested = [
            model_key,
            keys::ANTHROPIC_VERSION,
            keys::LOCAL_AI_ENDPOINT,
            keys::AI_PROMPT,
            keys::AI_CONTEXT_PROMPT,
            keys::AI_CONTEXT_PROMPT_ENABLED,
            keys::LANGUAGE_CODE_FORMAT,
            keys::REQUEST_TIMEOUT,
            keys::MAX_RETRIES,
            keys::RETRY_DELAY,
            keys::RETRY_DELAY_MULTIPLIER,
            templates::template_key(provider, true),
            templates::template_key(provider, false),
        ];
        let values = store
            .get_many(&requested)
            .await
            .map_err(|e| e.to_string())?;
        let key = store
            .get_decrypted(api_key)
            .await
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        let get = |key: &str| {
            values
                .get(key)
                .map(String::as_str)
                .or_else(|| keys::default_value(key))
                .unwrap_or_default()
        };
        let number = |key, default, min| keys::parse_i64_or(get(key), default).max(min) as u64;
        let endpoint = get(keys::LOCAL_AI_ENDPOINT).to_owned();
        let chat = endpoint
            .trim_end_matches('/')
            .to_ascii_lowercase()
            .ends_with("completions");
        let template_key = templates::template_key(provider, chat);
        let template = if get(template_key).is_empty() {
            templates::default_templates()
                .remove(template_key)
                .expect("known provider template")
        } else {
            get(template_key).to_owned()
        };
        let timeout = Duration::from_secs(number(keys::REQUEST_TIMEOUT, 5, 1).saturating_mul(60));
        let client = Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|e| format!("Could not create provider HTTP client: {}", e.without_url()))?;
        Ok(Self {
            model: get(model_key).to_owned(),
            key,
            version: get(keys::ANTHROPIC_VERSION).to_owned(),
            endpoint,
            chat,
            template,
            prompt: get(keys::AI_PROMPT).to_owned(),
            context: (get(keys::AI_CONTEXT_PROMPT_ENABLED) == "true"
                && !get(keys::AI_CONTEXT_PROMPT).is_empty())
            .then(|| get(keys::AI_CONTEXT_PROMPT).to_owned()),
            codes: get(keys::LANGUAGE_CODE_FORMAT) == "true",
            attempts: number(keys::MAX_RETRIES, 5, 1),
            delay: Duration::from_secs(number(keys::RETRY_DELAY, 1, 0)),
            multiplier: number(keys::RETRY_DELAY_MULTIPLIER, 2, 1).min(u32::MAX as u64) as u32,
            client,
        })
    }

    pub fn validate(&self, provider: ProviderId) -> lingarr_core::error::Result<()> {
        let missing =
            self.model.is_empty() || (provider != ProviderId::LocalAi && self.key.is_empty());
        let message = match provider {
            ProviderId::OpenAi if missing => Some("OpenAI API key or model is not configured."),
            ProviderId::Anthropic if missing || self.version.is_empty() => {
                Some("Anthropic API key, model or version is not configured.")
            }
            ProviderId::Gemini if missing => Some("Gemini API key or model is not configured."),
            ProviderId::DeepSeek if missing => Some("DeepSeek API key or model is not configured."),
            ProviderId::LocalAi if missing || self.endpoint.is_empty() => Some(
                "Local AI service requires both endpoint address and model name to be configured in settings.",
            ),
            _ => None,
        };
        match message {
            Some(message) => Err(lingarr_core::error::LingarrError::ConfigurationMissing(
                message.to_owned(),
            )),
            None => Ok(()),
        }
    }
}
