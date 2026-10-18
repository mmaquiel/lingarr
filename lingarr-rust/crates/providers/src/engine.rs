use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
    time::Duration,
};

use std::future::Future;

use lingarr_core::{
    error::{LingarrError, Result},
    languages::{LanguageCatalog, tier_rank},
    settings::{ProviderId, SettingsStore},
    translation::{BatchItem, LanguagePair, TranslateRequest},
};
use lingarr_types::{
    enums::MatchTier,
    translate::{LabelValue, ModelsResponse},
};
use reqwest::{Method, RequestBuilder};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

use crate::{protocol, snapshot::Snapshot, templates};

pub(crate) struct Engine {
    pub provider: ProviderId,
    store: Arc<dyn SettingsStore>,
    catalog: Arc<dyn LanguageCatalog>,
    base: String,
    snapshot: OnceCell<std::result::Result<Snapshot, String>>,
    languages: OnceLock<(String, String)>,
}

struct Response {
    status: u16,
    body: String,
}

#[derive(Clone, Copy)]
enum FailureKind {
    Http,
    Network,
    Response,
}
struct Failure {
    kind: FailureKind,
    status: Option<u16>,
    message: String,
}

impl Engine {
    pub fn new(
        provider: ProviderId,
        store: Arc<dyn SettingsStore>,
        catalog: Arc<dyn LanguageCatalog>,
        base: Option<String>,
    ) -> Self {
        let default = match provider {
            ProviderId::OpenAi => "https://api.openai.com/v1",
            ProviderId::Anthropic => "https://api.anthropic.com/v1",
            ProviderId::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            ProviderId::DeepSeek => "https://api.deepseek.com",
            ProviderId::LocalAi => "",
        };
        Self {
            provider,
            store,
            catalog,
            base: base
                .unwrap_or_else(|| default.to_owned())
                .trim_end_matches('/')
                .to_owned(),
            snapshot: OnceCell::new(),
            languages: OnceLock::new(),
        }
    }

    pub async fn config(&self) -> Result<&Snapshot> {
        self.snapshot
            .get_or_init(|| Snapshot::load(self.provider, self.store.as_ref()))
            .await
            .as_ref()
            .map_err(|message| LingarrError::translation(message.clone()))
    }

    fn replacements<'a>(
        &'a self,
        config: &Snapshot,
        source: &str,
        target: &str,
    ) -> &'a (String, String) {
        self.languages.get_or_init(|| {
            let name = |code: &str| {
                if config.codes {
                    code.to_owned()
                } else {
                    self.catalog.english_name(code)
                }
            };
            (name(source), name(target))
        })
    }

    fn prompt(&self, config: &Snapshot, source: &str, target: &str) -> String {
        templates::substitute(
            &config.prompt,
            &[("{sourceLanguage}", source), ("{targetLanguage}", target)],
        )
    }

    pub fn language_pair(&self, source: &str, target: &str) -> Option<LanguagePair> {
        if self.provider.accepts_any_language() {
            return (self.catalog.is_valid(source) && self.catalog.is_valid(target)).then(|| {
                LanguagePair {
                    source: source.to_owned(),
                    target: target.to_owned(),
                    tier: MatchTier::Exact,
                }
            });
        }
        #[derive(Deserialize)]
        struct Language {
            code: String,
        }
        static LANGUAGES: OnceLock<Vec<Language>> = OnceLock::new();
        let languages = LANGUAGES.get_or_init(|| {
            serde_json::from_str(include_str!("../data/ai_languages.json"))
                .expect("embedded language list")
        });
        let mut best: Option<LanguagePair> = None;
        for language in languages {
            let Some(src) = self.catalog.best_match(source, &[&language.code]) else {
                continue;
            };
            let targets: Vec<_> = languages
                .iter()
                .filter(|l| l.code != language.code)
                .map(|l| l.code.as_str())
                .collect();
            let Some(tgt) = self.catalog.best_match(target, &targets) else {
                continue;
            };
            let tier = if tier_rank(src.tier) >= tier_rank(tgt.tier) {
                src.tier
            } else {
                tgt.tier
            };
            if best
                .as_ref()
                .is_some_and(|pair| tier_rank(pair.tier) <= tier_rank(tier))
            {
                continue;
            }
            best = Some(LanguagePair {
                source: src.code,
                target: tgt.code,
                tier,
            });
            if tier == MatchTier::Exact {
                break;
            }
        }
        best
    }

    fn request(&self, config: &Snapshot, models: bool) -> RequestBuilder {
        let url = if self.provider == ProviderId::LocalAi {
            config.endpoint.clone()
        } else if models {
            format!("{}/models", self.base)
        } else {
            match self.provider {
                ProviderId::OpenAi => format!("{}/chat/completions", self.base),
                ProviderId::Anthropic => format!("{}/messages", self.base),
                ProviderId::Gemini => {
                    format!("{}/models/{}:generateContent", self.base, config.model)
                }
                ProviderId::DeepSeek => format!("{}/v1/chat/completions", self.base),
                ProviderId::LocalAi => unreachable!(),
            }
        };
        let url = if self.provider == ProviderId::Gemini {
            reqwest::Url::parse(&url)
                .map(|mut parsed| {
                    parsed.query_pairs_mut().append_pair("key", &config.key);
                    parsed.to_string()
                })
                .unwrap_or(url)
        } else {
            url
        };
        let mut request = config
            .client
            .request(if models { Method::GET } else { Method::POST }, url)
            .header("Accept", "application/json");
        request = match self.provider {
            ProviderId::Gemini => request,
            ProviderId::Anthropic => request
                .header("x-api-key", &config.key)
                .header("anthropic-version", &config.version),
            ProviderId::LocalAi if config.key.is_empty() => request,
            _ => request.bearer_auth(&config.key),
        };
        request
    }

    async fn send(
        &self,
        config: &Snapshot,
        body: Option<&str>,
    ) -> std::result::Result<Response, Failure> {
        let mut request = self.request(config, body.is_none());
        if let Some(body) = body {
            request = request
                .header("Content-Type", "application/json")
                .body(body.to_owned());
        }
        let response = request.send().await.map_err(network_failure)?;
        let status = response.status().as_u16();
        let body = response.text().await.map_err(network_failure)?;
        if !(200..300).contains(&status) {
            return Err(Failure {
                kind: FailureKind::Http,
                status: Some(status),
                message: format!(
                    "{} API request failed. HTTP {status}: {body}",
                    self.provider
                ),
            });
        }
        Ok(Response { status, body })
    }

    async fn attempt<T>(
        &self,
        config: &Snapshot,
        body: &str,
        parse: impl FnOnce(&Value) -> std::result::Result<T, String>,
    ) -> std::result::Result<T, Failure> {
        let response = self.send(config, Some(body)).await?;
        let invalid = |message| Failure {
            kind: FailureKind::Response,
            status: Some(response.status),
            message: format!("{message}. HTTP {}: {}", response.status, response.body),
        };
        let value = serde_json::from_str(&response.body)
            .map_err(|e| invalid(format!("Invalid provider JSON: {e}")))?;
        parse(&value).map_err(invalid)
    }

    async fn retry<T, F, Fut>(
        &self,
        config: &Snapshot,
        batch: bool,
        cancel: &CancellationToken,
        mut attempt: F,
    ) -> Result<T>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = std::result::Result<T, Failure>>,
    {
        let mut delay = config.delay;
        for index in 0..config.attempts {
            let result = tokio::select! { biased;
                () = cancel.cancelled() => return Err(LingarrError::Cancelled),
                result = attempt() => result,
            };
            match result {
                Ok(value) => return Ok(value),
                Err(failure) => {
                    let retryable = if !batch && self.provider == ProviderId::LocalAi {
                        matches!(failure.kind, FailureKind::Network) || config.chat
                    } else {
                        matches!(failure.kind, FailureKind::Http)
                            && matches!(failure.status, Some(429 | 503))
                    };
                    if !retryable || index + 1 == config.attempts {
                        // Q19: don't log the body, URL, request headers, or reqwest error.
                        tracing::warn!(provider = %self.provider, status = failure.status, "Provider translation failed");
                        let message = if retryable {
                            let after = match (failure.kind, failure.status) {
                                (FailureKind::Response, _) => "invalid response".to_owned(),
                                (_, Some(status)) => status.to_string(),
                                (_, None) => "network error".to_owned(),
                            };
                            format!("Retry limit reached after {after}: {}", failure.message)
                        } else {
                            failure.message
                        };
                        return Err(LingarrError::translation(message));
                    }
                    tracing::warn!(provider = %self.provider, status = failure.status, attempt = index + 1, delay_seconds = delay.as_secs(), "Retrying provider translation");
                    tokio::select! { biased;
                        () = cancel.cancelled() => return Err(LingarrError::Cancelled),
                        () = tokio::time::sleep(delay) => {}
                    }
                    // Keep pathological settings from overflowing Duration/Instant.
                    delay = delay
                        .saturating_mul(config.multiplier)
                        .min(Duration::from_secs(86400 * 365));
                }
            }
        }
        unreachable!("attempt count is clamped to at least one")
    }

    pub async fn translate(
        &self,
        request: TranslateRequest,
        cancel: &CancellationToken,
    ) -> Result<String> {
        let config = tokio::select! { biased;
            () = cancel.cancelled() => return Err(LingarrError::Cancelled),
            config = self.config() => config?,
        };
        config.validate(self.provider)?;
        let (source, target) = self.replacements(config, &request.source, &request.target);
        let prompt = self.prompt(config, source, target);
        let before = request.context_before.join("\n");
        let after = request.context_after.join("\n");
        let translated = request.translated_before.join("\n");
        let user = config.context.as_ref().map_or_else(
            || request.text.clone(),
            |context| {
                templates::substitute(
                    context,
                    &[
                        ("{sourceLanguage}", source),
                        ("{targetLanguage}", target),
                        ("{contextBefore}", &before),
                        ("{lineToTranslate}", &request.text),
                        ("{contextAfter}", &after),
                        ("{translatedBefore}", &translated),
                    ],
                )
            },
        );
        let body = templates::render(
            &config.template,
            &[
                ("{model}", &config.model),
                ("{systemPrompt}", &prompt),
                ("{userMessage}", &user),
                ("{sourceLanguage}", source),
                ("{targetLanguage}", target),
            ],
        )
        .map_err(LingarrError::translation)?;
        self.retry(config, false, cancel, || async {
            self.attempt(config, &body, |value| {
                protocol::line(self.provider, config.chat, value)
            })
            .await
        })
        .await
    }

    pub async fn batch(
        &self,
        items: &[BatchItem],
        source: &str,
        target: &str,
        cancel: &CancellationToken,
    ) -> Result<BTreeMap<i32, String>> {
        let config = tokio::select! { biased;
            () = cancel.cancelled() => return Err(LingarrError::Cancelled),
            config = self.config() => config?,
        };
        config.validate(self.provider)?;
        let (source, target) = self.replacements(config, source, target);
        let prompt = self.prompt(config, source, target);
        let body = protocol::batch_body(self.provider, config, &prompt, items);
        let structured = self.provider != ProviderId::LocalAi || config.chat;
        let plain = if self.provider == ProviderId::LocalAi && config.chat {
            let mut fallback = body.clone();
            fallback
                .as_object_mut()
                .expect("batch object")
                .remove("response_format");
            Some(fallback.to_string())
        } else {
            None
        };
        let body = body.to_string();
        self.retry(config, true, cancel, || async {
            let result = self
                .attempt(config, &body, |value| {
                    protocol::batch(self.provider, config.chat, value, structured)
                })
                .await;
            if result.is_err()
                && let Some(plain) = &plain
            {
                // Cancellation drops this entire attempt; it never triggers fallback.
                tracing::warn!("LocalAI structured batch failed; falling back to plain chat");
                self.attempt(config, plain, |value| {
                    protocol::batch(self.provider, config.chat, value, false)
                })
                .await
            } else {
                result
            }
        })
        .await
    }

    pub async fn models(&self) -> ModelsResponse {
        let message = |message: String| ModelsResponse {
            options: vec![],
            message: Some(message),
        };
        let config = match self.config().await {
            Ok(config) => config,
            Err(error) => return message(error.to_string()),
        };
        if self.provider == ProviderId::LocalAi {
            return message("Local AI model discovery is not supported.".to_owned());
        }
        let name = match self.provider {
            ProviderId::OpenAi => "OpenAI",
            ProviderId::Anthropic => "Anthropic",
            ProviderId::Gemini => "Gemini",
            ProviderId::DeepSeek => "DeepSeek",
            ProviderId::LocalAi => unreachable!(),
        };
        if config.key.is_empty() {
            return message(format!("{name} API key is not configured."));
        }
        if self.provider == ProviderId::Anthropic && config.version.is_empty() {
            return message("Anthropic version is not configured.".to_owned());
        }
        let response = match self.send(config, None).await {
            Ok(response) => response,
            Err(error) => {
                return message(error.status.map_or_else(
                    || format!("Error fetching models from {name} API: {}", error.message),
                    |status| format!("Failed to fetch models. Status: {status}"),
                ));
            }
        };
        let parsed: Value = match serde_json::from_str(&response.body) {
            Ok(parsed) => parsed,
            Err(_) => return message(format!("Invalid response format from {name} API.")),
        };
        let rows = if self.provider == ProviderId::Gemini {
            &parsed["models"]
        } else {
            &parsed["data"]
        };
        let Some(rows) = rows.as_array() else {
            return message(format!("No models data returned from {name} API."));
        };
        let options: Vec<_> = rows
            .iter()
            .filter_map(|row| {
                if self.provider == ProviderId::Gemini {
                    let methods = row["supportedGenerationMethods"].as_array()?;
                    if !methods.iter().any(|method| {
                        matches!(
                            method.as_str(),
                            Some("generateMessage" | "generateContent" | "generateText")
                        )
                    }) {
                        return None;
                    }
                    let label = row["name"].as_str()?.to_owned();
                    let value = label.strip_prefix("models/").unwrap_or(&label).to_owned();
                    (!value.is_empty()).then_some(LabelValue { label, value })
                } else {
                    let id = row["id"].as_str()?.to_owned();
                    (!id.is_empty()).then(|| LabelValue {
                        label: id.clone(),
                        value: id,
                    })
                }
            })
            .collect();
        if options.is_empty() {
            message(format!("No models data returned from {name} API."))
        } else {
            ModelsResponse {
                options,
                message: None,
            }
        }
    }
}

fn network_failure(error: reqwest::Error) -> Failure {
    // Never retain the original error as a source: its URL contains the Gemini key.
    Failure {
        kind: FailureKind::Network,
        status: None,
        message: format!("Provider HTTP request failed: {}", error.without_url()),
    }
}
