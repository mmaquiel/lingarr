//! Setting keys, seed values, typed parsing and the settings store contract
//! (07 §Settings catalogue, §Behaviours attached to storage; 04 §Setting reactions).
//!
//! All values are strings (README §Conventions). Parse them with the helpers here so
//! every crate reads them the same way (09 Q12, decision 9).

use crate::error::{LingarrError, Result};
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::str::FromStr;
use std::sync::Mutex;

pub use lingarr_types::settings::SettingsMap;

// --- Integrations (07 §Settings catalogue) ---

/// Radarr base URL (07 §Settings catalogue, Integrations).
pub const RADARR_URL: &str = "radarr_url";
/// Radarr API key, encrypted (07 §Settings catalogue, Integrations).
pub const RADARR_API_KEY: &str = "radarr_api_key";
/// Include flag for newly synced movies (07 §Settings catalogue, Integrations; 05 §2).
pub const RADARR_DEFAULT_INCLUDE: &str = "radarr_default_include";
/// Set once Radarr url and key are both non-empty (07 §Settings catalogue; 04 §Setting reactions).
pub const RADARR_SETTINGS_COMPLETED: &str = "radarr_settings_completed";
/// Sonarr base URL (07 §Settings catalogue, Integrations).
pub const SONARR_URL: &str = "sonarr_url";
/// Sonarr API key, encrypted (07 §Settings catalogue, Integrations).
pub const SONARR_API_KEY: &str = "sonarr_api_key";
/// Include flag for newly synced shows/episodes (07 §Settings catalogue, Integrations; 05 §2).
pub const SONARR_DEFAULT_INCLUDE: &str = "sonarr_default_include";
/// Set once Sonarr url and key are both non-empty (07 §Settings catalogue; 04 §Setting reactions).
pub const SONARR_SETTINGS_COMPLETED: &str = "sonarr_settings_completed";

// --- Languages & service ---

/// JSON array of `{"name","code"}` source languages (07 §Settings catalogue; see [`parse_languages`]).
pub const SOURCE_LANGUAGES: &str = "source_languages";
/// JSON array of `{"name","code"}` target languages (07 §Settings catalogue; see [`parse_languages`]).
pub const TARGET_LANGUAGES: &str = "target_languages";
/// JSON array of provider ids, primary first (07 §Settings catalogue; see [`parse_service_types`]).
pub const SERVICE_TYPE: &str = "service_type";
/// `"true"`: prompts get language codes instead of English names (07; 06 §Prompt building).
pub const LANGUAGE_CODE_FORMAT: &str = "language_code_format";
/// UI locale; seeded but unused (07 §Settings catalogue; 09 decision 13).
pub const LOCALE: &str = "locale";
/// UI theme name (07 §Settings catalogue; 01 G6).
pub const THEME: &str = "theme";

// --- Per provider ---

/// OpenAI model id (07 §Settings catalogue, Per provider; 06 §OpenAI).
pub const OPENAI_MODEL: &str = "openai_model";
/// OpenAI API key, encrypted (07 §Settings catalogue, Per provider).
pub const OPENAI_API_KEY: &str = "openai_api_key";
/// OpenAI request template; empty means the built-in default (06 §Default request templates).
pub const OPENAI_REQUEST_TEMPLATE: &str = "openai_request_template";
/// Anthropic model id (07 §Settings catalogue, Per provider; 06 §Anthropic).
pub const ANTHROPIC_MODEL: &str = "anthropic_model";
/// Anthropic API key, encrypted (07 §Settings catalogue, Per provider).
pub const ANTHROPIC_API_KEY: &str = "anthropic_api_key";
/// `anthropic-version` header value (06 §Anthropic).
pub const ANTHROPIC_VERSION: &str = "anthropic_version";
/// Anthropic request template; empty means the built-in default (06 §Default request templates).
pub const ANTHROPIC_REQUEST_TEMPLATE: &str = "anthropic_request_template";
/// Gemini model id (07 §Settings catalogue, Per provider; 06 §Gemini).
pub const GEMINI_MODEL: &str = "gemini_model";
/// Gemini API key, encrypted (07 §Settings catalogue, Per provider).
pub const GEMINI_API_KEY: &str = "gemini_api_key";
/// Gemini request template; empty means the built-in default (06 §Default request templates).
pub const GEMINI_REQUEST_TEMPLATE: &str = "gemini_request_template";
/// DeepSeek model id (07 §Settings catalogue, Per provider; 06 §DeepSeek).
pub const DEEPSEEK_MODEL: &str = "deepseek_model";
/// DeepSeek API key, encrypted (07 §Settings catalogue, Per provider).
pub const DEEPSEEK_API_KEY: &str = "deepseek_api_key";
/// DeepSeek request template; empty means the built-in default (06 §Default request templates).
pub const DEEPSEEK_REQUEST_TEMPLATE: &str = "deepseek_request_template";
/// OpenAI-compatible model name (07 §Settings catalogue, Per provider; 06 §LocalAI).
pub const LOCAL_AI_MODEL: &str = "local_ai_model";
/// Full URL posted to by the OpenAI-compatible provider (06 §LocalAI).
pub const LOCAL_AI_ENDPOINT: &str = "local_ai_endpoint";
/// Optional OpenAI-compatible API key, encrypted (07 §Settings catalogue, Per provider).
pub const LOCAL_AI_API_KEY: &str = "local_ai_api_key";
/// LocalAI chat-mode request template (06 §Default request templates).
pub const LOCAL_AI_CHAT_REQUEST_TEMPLATE: &str = "local_ai_chat_request_template";
/// LocalAI generate-mode request template (06 §Default request templates).
pub const LOCAL_AI_GENERATE_REQUEST_TEMPLATE: &str = "local_ai_generate_request_template";

// --- AI prompts ---

/// System prompt with `{sourceLanguage}`/`{targetLanguage}` placeholders (06 §Prompt building).
pub const AI_PROMPT: &str = "ai_prompt";
/// `"true"` enables the context prompt in individual mode (06 §Prompt building step 3).
pub const AI_CONTEXT_PROMPT_ENABLED: &str = "ai_context_prompt_enabled";
/// Context prompt template (06 §Prompt building step 3).
pub const AI_CONTEXT_PROMPT: &str = "ai_context_prompt";
/// Number of context lines before (05 §7.2 step 5).
pub const AI_CONTEXT_BEFORE: &str = "ai_context_before";
/// Number of context lines after (05 §7.2 step 5).
pub const AI_CONTEXT_AFTER: &str = "ai_context_after";
/// Number of already translated lines passed as context (05 §7.2 step 5).
pub const AI_TRANSLATED_BEFORE: &str = "ai_translated_before";

// --- Request behaviour ---

/// `"true"` enables batch mode (05 §7.3).
pub const USE_BATCH_TRANSLATION: &str = "use_batch_translation";
/// Batch chunk size; `<= 0` is the whole file (05 §7.3).
pub const MAX_BATCH_SIZE: &str = "max_batch_size";
/// HTTP timeout in minutes (06 §Retry policy).
pub const REQUEST_TIMEOUT: &str = "request_timeout";
/// Attempts per provider call (06 §Retry policy).
pub const MAX_RETRIES: &str = "max_retries";
/// First retry delay in seconds (06 §Retry policy).
pub const RETRY_DELAY: &str = "retry_delay";
/// Integer multiplier applied to the retry delay after each wait (06 §Retry policy).
pub const RETRY_DELAY_MULTIPLIER: &str = "retry_delay_multiplier";
/// UI: open the request detail page after creating a request (07 §Settings catalogue).
pub const NAVIGATE_TO_DETAILS_ON_REQUEST: &str = "navigate_to_details_on_request";

// --- Subtitle output ---

/// `"true"` runs the overlap fix (05 §10.1).
pub const FIX_OVERLAPPING_SUBTITLES: &str = "fix_overlapping_subtitles";
/// `"true"` translates plaintext lines and strips styles (05 §7.2, §9.5).
pub const STRIP_SUBTITLE_FORMATTING: &str = "strip_subtitle_formatting";
/// `"true"` translates multi-line cues line by line (05 §7.2).
pub const PRESERVE_LINE_BREAKS: &str = "preserve_line_breaks";
/// `"true"` inserts the translator-info cue (05 §10.2).
pub const ADD_TRANSLATOR_INFO: &str = "add_translator_info";
/// `"true"` omits the target language from the output file name (05 §4; 09 Q37).
pub const REMOVE_LANGUAGE_TAG: &str = "remove_language_tag";
/// `"true"` appends [`SUBTITLE_TAG`] to the output file name (05 §4).
pub const USE_SUBTITLE_TAGGING: &str = "use_subtitle_tagging";
/// Tag appended to output file names (05 §4).
pub const SUBTITLE_TAG: &str = "subtitle_tag";
/// `"true"` prefers source subtitles without a caption token (05 §3.4, §5 step 8).
pub const IGNORE_CAPTIONS: &str = "ignore_captions";

// --- Validation ---

/// `"true"` validates the source subtitle before translating (05 §7.5).
pub const SUBTITLE_VALIDATION_ENABLED: &str = "subtitle_validation_enabled";
/// Maximum source file size in bytes (05 §7.5).
pub const SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES: &str = "subtitle_validation_maxfilesizebytes";
/// Maximum cue text length (05 §7.5).
pub const SUBTITLE_VALIDATION_MAX_SUBTITLE_LENGTH: &str = "subtitle_validation_maxsubtitlelength";
/// Minimum cue text length (05 §7.5).
pub const SUBTITLE_VALIDATION_MIN_SUBTITLE_LENGTH: &str = "subtitle_validation_minsubtitlelength";
/// Minimum cue duration in ms (05 §7.5).
pub const SUBTITLE_VALIDATION_MIN_DURATION_MS: &str = "subtitle_validation_mindurationms";
/// Maximum cue duration in seconds (05 §7.5).
pub const SUBTITLE_VALIDATION_MAX_DURATION_SECS: &str = "subtitle_validation_maxdurationsecs";

// --- Automation ---

/// `"true"` registers the recurring `AutomatedTranslationJob` (04 §Automated translation).
pub const AUTOMATION_ENABLED: &str = "automation_enabled";
/// Cron of the automated translation job, UTC (04; 09 Q13).
pub const TRANSLATION_SCHEDULE: &str = "translation_schedule";
/// Translations initiated per automated run; unparsable = 0 (04 §Automated translation).
pub const MAX_TRANSLATIONS_PER_RUN: &str = "max_translations_per_run";
/// Internal movies-first/shows-first toggle, flipped each run (04 §Automated translation).
pub const TRANSLATION_CYCLE: &str = "translation_cycle";
/// Cron of `SyncMovieJob` (04 §Job catalogue).
pub const MOVIE_SCHEDULE: &str = "movie_schedule";
/// Cron of `SyncShowJob` (04 §Job catalogue).
pub const SHOW_SCHEDULE: &str = "show_schedule";
/// Default movie age threshold in hours (04 §Automated translation `ShouldProcess`).
pub const MOVIE_AGE_THRESHOLD: &str = "movie_age_threshold";
/// Default show age threshold in hours (04 §Automated translation `ShouldProcess`).
pub const SHOW_AGE_THRESHOLD: &str = "show_age_threshold";

// --- Auth ---

/// `"false"` disables authentication after onboarding (02 §Authorization model).
pub const AUTH_ENABLED: &str = "auth_enabled";
/// `"true"` once onboarding is done (02 §Authorization model).
pub const ONBOARDING_COMPLETED: &str = "onboarding_completed";
/// API key compared with `X-Api-Key`, encrypted (08 §Authentication).
pub const API_KEY: &str = "api_key";

/// Keys whose values are stored encrypted (07 §Behaviours attached to storage).
pub const ENCRYPTED_KEYS: &[&str] = &[
    API_KEY,
    RADARR_API_KEY,
    SONARR_API_KEY,
    OPENAI_API_KEY,
    ANTHROPIC_API_KEY,
    GEMINI_API_KEY,
    DEEPSEEK_API_KEY,
    LOCAL_AI_API_KEY,
];

/// Seed of `ai_prompt` (07 §Settings catalogue, AI prompts).
pub const DEFAULT_AI_PROMPT: &str = "Translate from {sourceLanguage} to {targetLanguage}, preserving the tone and meaning without censoring the content. Adjust punctuation as needed to make the translation sound natural. Provide only the translated text as output, with no additional comments.";

/// Seed of `ai_context_prompt`, with real newlines (07 §Settings catalogue, AI prompts).
pub const DEFAULT_AI_CONTEXT_PROMPT: &str = "Use the CONTEXT to translate the TARGET line.\n\n[TARGET] {lineToTranslate}\n\n[CONTEXT]\n{contextBefore}\n{lineToTranslate}\n{contextAfter}\n[/CONTEXT]";

/// Seed of `service_type` (07 §Settings catalogue; 09 decision 1).
pub const DEFAULT_SERVICE_TYPE_JSON: &str = r#"["openai"]"#;

/// The seed value of every setting, grouped like 07 §Settings catalogue. `crates/db`
/// seeds the `settings` table from this; no other key may be created.
pub const DEFAULTS: &[(&str, &str)] = &[
    // Integrations
    (RADARR_URL, ""),
    (RADARR_API_KEY, ""),
    (RADARR_DEFAULT_INCLUDE, "true"),
    (RADARR_SETTINGS_COMPLETED, "false"),
    (SONARR_URL, ""),
    (SONARR_API_KEY, ""),
    (SONARR_DEFAULT_INCLUDE, "true"),
    (SONARR_SETTINGS_COMPLETED, "false"),
    // Languages & service
    (SOURCE_LANGUAGES, "[]"),
    (TARGET_LANGUAGES, "[]"),
    (SERVICE_TYPE, DEFAULT_SERVICE_TYPE_JSON),
    (LANGUAGE_CODE_FORMAT, "false"),
    (LOCALE, "en"),
    (THEME, "lingarr"),
    // Per provider
    (OPENAI_MODEL, ""),
    (OPENAI_API_KEY, ""),
    (OPENAI_REQUEST_TEMPLATE, ""),
    (ANTHROPIC_MODEL, ""),
    (ANTHROPIC_API_KEY, ""),
    (ANTHROPIC_VERSION, ""),
    (ANTHROPIC_REQUEST_TEMPLATE, ""),
    (GEMINI_MODEL, ""),
    (GEMINI_API_KEY, ""),
    (GEMINI_REQUEST_TEMPLATE, ""),
    (DEEPSEEK_MODEL, ""),
    (DEEPSEEK_API_KEY, ""),
    (DEEPSEEK_REQUEST_TEMPLATE, ""),
    (LOCAL_AI_MODEL, ""),
    (LOCAL_AI_ENDPOINT, ""),
    (LOCAL_AI_API_KEY, ""),
    (LOCAL_AI_CHAT_REQUEST_TEMPLATE, ""),
    (LOCAL_AI_GENERATE_REQUEST_TEMPLATE, ""),
    // AI prompts
    (AI_PROMPT, DEFAULT_AI_PROMPT),
    (AI_CONTEXT_PROMPT_ENABLED, "false"),
    (AI_CONTEXT_PROMPT, DEFAULT_AI_CONTEXT_PROMPT),
    (AI_CONTEXT_BEFORE, "2"),
    (AI_CONTEXT_AFTER, "2"),
    (AI_TRANSLATED_BEFORE, "2"),
    // Request behaviour
    (USE_BATCH_TRANSLATION, "false"),
    (MAX_BATCH_SIZE, "0"),
    (REQUEST_TIMEOUT, "5"),
    (MAX_RETRIES, "5"),
    (RETRY_DELAY, "1"),
    (RETRY_DELAY_MULTIPLIER, "2"),
    (NAVIGATE_TO_DETAILS_ON_REQUEST, "true"),
    // Subtitle output
    (FIX_OVERLAPPING_SUBTITLES, "false"),
    (STRIP_SUBTITLE_FORMATTING, "false"),
    (PRESERVE_LINE_BREAKS, "false"),
    (ADD_TRANSLATOR_INFO, "false"),
    (REMOVE_LANGUAGE_TAG, "false"),
    (USE_SUBTITLE_TAGGING, "false"),
    (SUBTITLE_TAG, "lingarr"),
    (IGNORE_CAPTIONS, "false"),
    // Validation
    (SUBTITLE_VALIDATION_ENABLED, "false"),
    (SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES, "1048576"),
    (SUBTITLE_VALIDATION_MAX_SUBTITLE_LENGTH, "500"),
    (SUBTITLE_VALIDATION_MIN_SUBTITLE_LENGTH, "2"),
    (SUBTITLE_VALIDATION_MIN_DURATION_MS, "500"),
    (SUBTITLE_VALIDATION_MAX_DURATION_SECS, "10"),
    // Automation
    (AUTOMATION_ENABLED, "false"),
    (TRANSLATION_SCHEDULE, "0 4 * * *"),
    (MAX_TRANSLATIONS_PER_RUN, "10"),
    (TRANSLATION_CYCLE, "false"),
    (MOVIE_SCHEDULE, "0 4 * * *"),
    (SHOW_SCHEDULE, "0 4 * * *"),
    (MOVIE_AGE_THRESHOLD, "0"),
    (SHOW_AGE_THRESHOLD, "0"),
    // Auth
    (AUTH_ENABLED, "false"),
    (ONBOARDING_COMPLETED, "false"),
    (API_KEY, ""),
];

/// The seed value of `key`, or `None` if the key isn't in the catalogue (07).
pub fn default_value(key: &str) -> Option<&'static str> {
    DEFAULTS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// True if `key` is in the settings catalogue (07; 02 §Settings: writes to unknown keys fail).
pub fn is_known_key(key: &str) -> bool {
    default_value(key).is_some()
}

/// True if `key` is stored encrypted (07 §Behaviours attached to storage).
pub fn is_encrypted_key(key: &str) -> bool {
    ENCRYPTED_KEYS.contains(&key)
}

// --- Typed parsing ---

/// Boolean setting: exactly `"true"` is on, everything else is off (09 Q12; 08).
pub fn parse_bool(value: &str) -> bool {
    value == "true"
}

/// Integer setting: the trimmed value parsed as `i64`, or `default` if it doesn't parse
/// (04 §Automated translation, 05 §7.3, §7.5, 06 §Retry policy).
pub fn parse_i64_or(value: &str, default: i64) -> i64 {
    value.trim().parse().unwrap_or(default)
}

#[derive(Deserialize)]
struct LanguageEntry {
    #[serde(default)]
    code: Option<String>,
}

/// Codes of a `source_languages`/`target_languages` value: a JSON array of
/// `{"name","code"}` (07 §Settings catalogue; 05 §5 step 3). Entries without a string
/// `code` are skipped; malformed JSON yields an empty list (logged). Codes keep their
/// picker casing; compare them through the language catalog (09 Q25).
pub fn parse_languages(value: &str) -> Vec<String> {
    if value.trim().is_empty() {
        return Vec::new();
    }
    match serde_json::from_str::<Vec<serde_json::Value>>(value) {
        Ok(entries) => entries
            .into_iter()
            .filter_map(|entry| serde_json::from_value::<LanguageEntry>(entry).ok()?.code)
            .collect(),
        Err(err) => {
            tracing::warn!("Language setting is not a valid JSON array: {err}");
            Vec::new()
        }
    }
}

/// The five in-scope translation providers and their wire ids (06; README §Scope).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ProviderId {
    /// `openai` (06 §OpenAI).
    #[serde(rename = "openai")]
    OpenAi,
    /// `anthropic` (06 §Anthropic).
    #[serde(rename = "anthropic")]
    Anthropic,
    /// `gemini` (06 §Gemini).
    #[serde(rename = "gemini")]
    Gemini,
    /// `deepseek` (06 §DeepSeek).
    #[serde(rename = "deepseek")]
    DeepSeek,
    /// `localai`, the OpenAI-compatible API (06 §LocalAI).
    #[serde(rename = "localai")]
    LocalAi,
}

impl ProviderId {
    /// Every provider, in the order of 06.
    pub const ALL: [ProviderId; 5] = [
        ProviderId::OpenAi,
        ProviderId::Anthropic,
        ProviderId::Gemini,
        ProviderId::DeepSeek,
        ProviderId::LocalAi,
    ];

    /// The default `service_type` entry (09 decision 1).
    pub const DEFAULT: ProviderId = ProviderId::OpenAi;

    /// The wire id stored in `service_type` and accepted by `?service=` (06; 02 §Translate).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
            Self::DeepSeek => "deepseek",
            Self::LocalAi => "localai",
        }
    }

    /// True if the provider implements batch translation (06 §Common abstraction:
    /// all but DeepSeek; 04 §Setting reactions `service_type`).
    pub const fn supports_batch(self) -> bool {
        !matches!(self, Self::DeepSeek)
    }

    /// True if the provider accepts any valid language pair; OpenAI uses its own
    /// language list instead (05 §8 “Language pair for a service”).
    pub const fn accepts_any_language(self) -> bool {
        !matches!(self, Self::OpenAi)
    }
}

impl fmt::Display for ProviderId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ProviderId {
    type Err = LingarrError;

    /// Exact (case-sensitive) wire id; anything else is [`LingarrError::InvalidInput`]
    /// (02 §Translate `?service=`: unknown → 400).
    fn from_str(s: &str) -> Result<Self> {
        ProviderId::ALL
            .into_iter()
            .find(|p| p.as_str() == s)
            .ok_or_else(|| LingarrError::InvalidInput(format!("Unknown translation service: {s}")))
    }
}

/// Provider ids that existed in the original and are dropped when parsing (09 decision 9).
pub const REMOVED_PROVIDER_IDS: &[&str] = &[
    "libretranslate",
    "deepl",
    "google",
    "bing",
    "microsoft",
    "yandex",
];

/// The `service_type` chain (primary first), parsed with the rules of 04 §Startup
/// sequence 2a and 09 decision 9 / Q41:
///
/// - blank → `[openai]`;
/// - a value not starting with `[` (after leading whitespace) is one bare id → `[value]`
///   (trimmed);
/// - a JSON array of strings → as is; `[]`, malformed JSON or non-string entries →
///   `[openai]` (warning);
/// - removed or unknown ids are dropped (warning); if nothing is left → `[openai]` (warning).
///
/// Ids match exactly (case-sensitive). Duplicates are kept: the chain is used as given.
pub fn parse_service_types(value: &str) -> Vec<ProviderId> {
    let default = || vec![ProviderId::DEFAULT];
    let trimmed = value.trim_start();
    if trimmed.trim_end().is_empty() {
        return default();
    }
    let raw: Vec<String> = if trimmed.starts_with('[') {
        match serde_json::from_str::<Vec<String>>(trimmed) {
            Ok(ids) if !ids.is_empty() => ids,
            Ok(_) => {
                tracing::warn!("service_type is an empty list, using the default `openai`");
                return default();
            }
            Err(err) => {
                tracing::warn!("service_type is not a valid JSON array ({err}), using `openai`");
                return default();
            }
        }
    } else {
        vec![trimmed.trim_end().to_owned()]
    };

    let chain: Vec<ProviderId> = raw
        .iter()
        .filter_map(|id| match id.parse::<ProviderId>() {
            Ok(provider) => Some(provider),
            Err(_) if REMOVED_PROVIDER_IDS.contains(&id.as_str()) => {
                tracing::warn!("service_type: dropping removed translation service `{id}`");
                None
            }
            Err(_) => {
                tracing::warn!("service_type: dropping unknown translation service `{id}`");
                None
            }
        })
        .collect();
    if chain.is_empty() {
        tracing::warn!("service_type names no usable translation service, using `openai`");
        return default();
    }
    chain
}

/// The JSON array stored in `service_type` for a chain (04 §Startup sequence 2a).
pub fn service_types_json(chain: &[ProviderId]) -> String {
    serde_json::to_string(chain).unwrap_or_else(|_| DEFAULT_SERVICE_TYPE_JSON.to_owned())
}

/// Normalises a raw `service_type` value (stored or from `SERVICE_TYPE`) to its stored
/// JSON form: [`parse_service_types`] then [`service_types_json`] (04 §Startup sequence
/// 2a/2b; 08 §Environment; 09 decision 9).
pub fn normalize_service_type(value: &str) -> String {
    service_types_json(&parse_service_types(value))
}

// --- Store contract ---

/// One setting whose stored value changed in a write (04 §Setting reactions).
///
/// **Subscription model:** the store's write methods *return* the changed keys; the
/// caller (the server's settings service) runs the 04 reactions for them after the
/// write, fire-and-forget. Keys are not sent on the [`crate::events::EventBus`]: that bus
/// carries only the SSE events of 03.
///
/// A key counts as changed only if its value differs from the stored one (compared in
/// plaintext for encrypted keys); rewriting the same value triggers no reaction, which
/// de-duplicates autosaves (09 Q34).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingChanged {
    /// The written key.
    pub key: String,
    /// The stored value before the write (ciphertext for encrypted keys), e.g. so the
    /// `service_type` reaction can tell whether the primary changed (09 Q9).
    pub previous: String,
}

/// Read/write access to the `settings` table (07 §Behaviours attached to storage; 02
/// §Settings). Implemented in `crates/db` with caching and AES-GCM; object-safe so it can
/// be shared as `Arc<dyn SettingsStore>`.
pub trait SettingsStore: Send + Sync {
    /// The stored value of `key` as is (ciphertext for encrypted keys); `None` if the key
    /// doesn't exist (02 §Settings `GET /{key}`).
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>>>;

    /// Stored values of `keys`; missing keys are omitted (02 §Settings `multiple/get`).
    fn get_many<'a>(&'a self, keys: &'a [&'a str]) -> BoxFuture<'a, Result<SettingsMap>>;

    /// Writes one value as is. Unknown key → [`LingarrError::UnknownSetting`]. Returns the
    /// change, if the value differed (02 §Settings `POST /`).
    fn set<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<Option<SettingChanged>>>;

    /// Writes several values atomically: if any key is unknown nothing is written and the
    /// result is [`LingarrError::UnknownSetting`] (02 §Settings `multiple/set`). Returns
    /// the changed keys in map order.
    fn set_many<'a>(
        &'a self,
        values: &'a SettingsMap,
    ) -> BoxFuture<'a, Result<Vec<SettingChanged>>>;

    /// The decrypted value of `key`. A value that can't be decrypted reads as `""` with a
    /// warning naming the key; empty stays empty (07 §Behaviours; 09 decision 5).
    fn get_decrypted<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>>>;

    /// Decrypted values of `keys`; missing keys are omitted (02 §Settings
    /// `multiple/encrypted/get`).
    fn get_many_decrypted<'a>(&'a self, keys: &'a [&'a str]) -> BoxFuture<'a, Result<SettingsMap>>;

    /// Encrypts and writes one value (empty is stored as empty). Unknown key →
    /// [`LingarrError::UnknownSetting`] (02 §Settings `POST /encrypted`; 08 Q23).
    fn set_encrypted<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<Option<SettingChanged>>>;

    /// `parse_bool` of the stored value; a missing key is `false` (09 Q12).
    fn get_bool<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move { Ok(self.get(key).await?.is_some_and(|v| parse_bool(&v))) })
    }

    /// `parse_i64_or` of the stored value; a missing key is `default`.
    fn get_i64_or<'a>(&'a self, key: &'a str, default: i64) -> BoxFuture<'a, Result<i64>> {
        Box::pin(async move {
            Ok(self
                .get(key)
                .await?
                .map_or(default, |v| parse_i64_or(&v, default)))
        })
    }
}

/// Prefix the in-memory store uses to mark "encrypted" values.
const FAKE_CIPHER_PREFIX: &str = "fake-enc:";

/// In-memory [`SettingsStore`] for tests, seeded from [`DEFAULTS`]. "Encryption" is the
/// visible prefix `fake-enc:`; a non-empty value without it decrypts to `""` like a
/// corrupt value would (07 §Behaviours).
#[derive(Debug)]
pub struct InMemorySettingsStore {
    values: Mutex<HashMap<String, String>>,
}

impl Default for InMemorySettingsStore {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemorySettingsStore {
    /// A store holding exactly the 07 seeds.
    pub fn new() -> Self {
        let values = DEFAULTS
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Self {
            values: Mutex::new(values),
        }
    }

    /// Builder: overrides seeded values (known keys only; panics on an unknown key, which
    /// is a test bug). Encrypted keys are stored encrypted.
    pub fn with(self, pairs: &[(&str, &str)]) -> Self {
        {
            let mut values = self.values.lock().unwrap();
            for (key, value) in pairs {
                assert!(is_known_key(key), "unknown setting key in test: {key}");
                let stored = if is_encrypted_key(key) {
                    fake_encrypt(value)
                } else {
                    (*value).to_owned()
                };
                values.insert((*key).to_owned(), stored);
            }
        }
        self
    }

    fn write(&self, pairs: &[(&str, String)], compare_plain: bool) -> Result<Vec<SettingChanged>> {
        let mut values = self.values.lock().unwrap();
        if let Some((unknown, _)) = pairs.iter().find(|(k, _)| !values.contains_key(*k)) {
            return Err(LingarrError::UnknownSetting((*unknown).to_owned()));
        }
        let mut changed = Vec::new();
        for (key, new) in pairs {
            let old = values.get(*key).cloned().unwrap_or_default();
            let differs = if compare_plain {
                fake_decrypt(&old) != fake_decrypt(new)
            } else {
                old != *new
            };
            values.insert((*key).to_owned(), new.clone());
            if differs {
                changed.push(SettingChanged {
                    key: (*key).to_owned(),
                    previous: old,
                });
            }
        }
        Ok(changed)
    }
}

fn fake_encrypt(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        format!("{FAKE_CIPHER_PREFIX}{value}")
    }
}

fn fake_decrypt(value: &str) -> String {
    value
        .strip_prefix(FAKE_CIPHER_PREFIX)
        .unwrap_or_default()
        .to_owned()
}

impl SettingsStore for InMemorySettingsStore {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        let value = self.values.lock().unwrap().get(key).cloned();
        Box::pin(async move { Ok(value) })
    }

    fn get_many<'a>(&'a self, keys: &'a [&'a str]) -> BoxFuture<'a, Result<SettingsMap>> {
        let values = self.values.lock().unwrap();
        let map: BTreeMap<_, _> = keys
            .iter()
            .filter_map(|k| values.get(*k).map(|v| ((*k).to_owned(), v.clone())))
            .collect();
        Box::pin(async move { Ok(map) })
    }

    fn set<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<Option<SettingChanged>>> {
        let result = self
            .write(&[(key, value.to_owned())], false)
            .map(|c| c.into_iter().next());
        Box::pin(async move { result })
    }

    fn set_many<'a>(
        &'a self,
        values: &'a SettingsMap,
    ) -> BoxFuture<'a, Result<Vec<SettingChanged>>> {
        let pairs: Vec<(&str, String)> = values
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        let result = self.write(&pairs, false);
        Box::pin(async move { result })
    }

    fn get_decrypted<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        let value = self
            .values
            .lock()
            .unwrap()
            .get(key)
            .map(|v| fake_decrypt(v));
        Box::pin(async move { Ok(value) })
    }

    fn get_many_decrypted<'a>(&'a self, keys: &'a [&'a str]) -> BoxFuture<'a, Result<SettingsMap>> {
        let values = self.values.lock().unwrap();
        let map: BTreeMap<_, _> = keys
            .iter()
            .filter_map(|k| values.get(*k).map(|v| ((*k).to_owned(), fake_decrypt(v))))
            .collect();
        Box::pin(async move { Ok(map) })
    }

    fn set_encrypted<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<Option<SettingChanged>>> {
        let result = self
            .write(&[(key, fake_encrypt(value))], true)
            .map(|c| c.into_iter().next());
        Box::pin(async move { result })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Every key of 07 §Settings catalogue, typed from the spec independently of the
    /// constants above.
    const CATALOGUE_07: &[&str] = &[
        "radarr_url",
        "radarr_api_key",
        "radarr_default_include",
        "radarr_settings_completed",
        "sonarr_url",
        "sonarr_api_key",
        "sonarr_default_include",
        "sonarr_settings_completed",
        "source_languages",
        "target_languages",
        "service_type",
        "language_code_format",
        "locale",
        "theme",
        "openai_model",
        "openai_api_key",
        "openai_request_template",
        "anthropic_model",
        "anthropic_api_key",
        "anthropic_version",
        "anthropic_request_template",
        "gemini_model",
        "gemini_api_key",
        "gemini_request_template",
        "deepseek_model",
        "deepseek_api_key",
        "deepseek_request_template",
        "local_ai_model",
        "local_ai_endpoint",
        "local_ai_api_key",
        "local_ai_chat_request_template",
        "local_ai_generate_request_template",
        "ai_prompt",
        "ai_context_prompt_enabled",
        "ai_context_prompt",
        "ai_context_before",
        "ai_context_after",
        "ai_translated_before",
        "use_batch_translation",
        "max_batch_size",
        "request_timeout",
        "max_retries",
        "retry_delay",
        "retry_delay_multiplier",
        "navigate_to_details_on_request",
        "fix_overlapping_subtitles",
        "strip_subtitle_formatting",
        "preserve_line_breaks",
        "add_translator_info",
        "remove_language_tag",
        "use_subtitle_tagging",
        "subtitle_tag",
        "ignore_captions",
        "subtitle_validation_enabled",
        "subtitle_validation_maxfilesizebytes",
        "subtitle_validation_maxsubtitlelength",
        "subtitle_validation_minsubtitlelength",
        "subtitle_validation_mindurationms",
        "subtitle_validation_maxdurationsecs",
        "automation_enabled",
        "translation_schedule",
        "max_translations_per_run",
        "translation_cycle",
        "movie_schedule",
        "show_schedule",
        "movie_age_threshold",
        "show_age_threshold",
        "auth_enabled",
        "onboarding_completed",
        "api_key",
    ];

    /// Every key constant defined in this module.
    const CONSTANTS: &[&str] = &[
        RADARR_URL,
        RADARR_API_KEY,
        RADARR_DEFAULT_INCLUDE,
        RADARR_SETTINGS_COMPLETED,
        SONARR_URL,
        SONARR_API_KEY,
        SONARR_DEFAULT_INCLUDE,
        SONARR_SETTINGS_COMPLETED,
        SOURCE_LANGUAGES,
        TARGET_LANGUAGES,
        SERVICE_TYPE,
        LANGUAGE_CODE_FORMAT,
        LOCALE,
        THEME,
        OPENAI_MODEL,
        OPENAI_API_KEY,
        OPENAI_REQUEST_TEMPLATE,
        ANTHROPIC_MODEL,
        ANTHROPIC_API_KEY,
        ANTHROPIC_VERSION,
        ANTHROPIC_REQUEST_TEMPLATE,
        GEMINI_MODEL,
        GEMINI_API_KEY,
        GEMINI_REQUEST_TEMPLATE,
        DEEPSEEK_MODEL,
        DEEPSEEK_API_KEY,
        DEEPSEEK_REQUEST_TEMPLATE,
        LOCAL_AI_MODEL,
        LOCAL_AI_ENDPOINT,
        LOCAL_AI_API_KEY,
        LOCAL_AI_CHAT_REQUEST_TEMPLATE,
        LOCAL_AI_GENERATE_REQUEST_TEMPLATE,
        AI_PROMPT,
        AI_CONTEXT_PROMPT_ENABLED,
        AI_CONTEXT_PROMPT,
        AI_CONTEXT_BEFORE,
        AI_CONTEXT_AFTER,
        AI_TRANSLATED_BEFORE,
        USE_BATCH_TRANSLATION,
        MAX_BATCH_SIZE,
        REQUEST_TIMEOUT,
        MAX_RETRIES,
        RETRY_DELAY,
        RETRY_DELAY_MULTIPLIER,
        NAVIGATE_TO_DETAILS_ON_REQUEST,
        FIX_OVERLAPPING_SUBTITLES,
        STRIP_SUBTITLE_FORMATTING,
        PRESERVE_LINE_BREAKS,
        ADD_TRANSLATOR_INFO,
        REMOVE_LANGUAGE_TAG,
        USE_SUBTITLE_TAGGING,
        SUBTITLE_TAG,
        IGNORE_CAPTIONS,
        SUBTITLE_VALIDATION_ENABLED,
        SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES,
        SUBTITLE_VALIDATION_MAX_SUBTITLE_LENGTH,
        SUBTITLE_VALIDATION_MIN_SUBTITLE_LENGTH,
        SUBTITLE_VALIDATION_MIN_DURATION_MS,
        SUBTITLE_VALIDATION_MAX_DURATION_SECS,
        AUTOMATION_ENABLED,
        TRANSLATION_SCHEDULE,
        MAX_TRANSLATIONS_PER_RUN,
        TRANSLATION_CYCLE,
        MOVIE_SCHEDULE,
        SHOW_SCHEDULE,
        MOVIE_AGE_THRESHOLD,
        SHOW_AGE_THRESHOLD,
        AUTH_ENABLED,
        ONBOARDING_COMPLETED,
        API_KEY,
    ];

    fn set_of<'a>(items: impl IntoIterator<Item = &'a str>) -> HashSet<&'a str> {
        items.into_iter().collect()
    }

    // 07 §Settings catalogue: no dropped key, no duplicate, constants == catalogue == DEFAULTS.
    #[test]
    fn defaults_cover_every_key() {
        let defaults: Vec<&str> = DEFAULTS.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            defaults.len(),
            set_of(defaults.clone()).len(),
            "duplicate in DEFAULTS"
        );
        assert_eq!(CONSTANTS.len(), set_of(CONSTANTS.iter().copied()).len());
        assert_eq!(
            set_of(defaults.clone()),
            set_of(CATALOGUE_07.iter().copied())
        );
        assert_eq!(
            set_of(CONSTANTS.iter().copied()),
            set_of(CATALOGUE_07.iter().copied())
        );
        assert_eq!(defaults.len(), 70);
        for key in ENCRYPTED_KEYS {
            assert!(is_known_key(key), "{key}");
        }
        assert_eq!(ENCRYPTED_KEYS.len(), 8);
    }

    // 07 §Settings catalogue / README: dropped keys are never seeded.
    #[test]
    fn dropped_keys_absent() {
        for key in [
            "libretranslate_url",
            "libretranslate_api_key",
            "deepl_api_key",
            "custom_ai_parameters",
            "api_key_enabled",
            "telemetry_enabled",
            "telemetry_last_submission",
            "telemetry_last_reported_lines",
            "telemetry_last_reported_files",
            "telemetry_last_reported_characters",
            "max_concurrent_requests",
        ] {
            assert!(!is_known_key(key), "{key}");
        }
    }

    // 07 §Settings catalogue: seed values that matter downstream.
    #[test]
    fn seed_values() {
        assert_eq!(default_value(SERVICE_TYPE), Some(r#"["openai"]"#));
        assert_eq!(default_value(SUBTITLE_TAG), Some("lingarr"));
        assert_eq!(
            default_value(SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES),
            Some("1048576")
        );
        let ctx = default_value(AI_CONTEXT_PROMPT).unwrap();
        assert!(ctx.contains("line.\n\n[TARGET] {lineToTranslate}\n\n[CONTEXT]\n"));
        assert!(ctx.ends_with("{contextAfter}\n[/CONTEXT]"));
        assert!(!ctx.contains("\\n"));
        assert!(
            default_value(AI_PROMPT)
                .unwrap()
                .starts_with("Translate from {sourceLanguage}")
        );
        assert_eq!(
            parse_service_types(default_value(SERVICE_TYPE).unwrap()),
            [ProviderId::OpenAi]
        );
        assert!(parse_languages(default_value(SOURCE_LANGUAGES).unwrap()).is_empty());
    }

    // 09 Q12: only the literal "true" is on.
    #[test]
    fn parse_bool_is_literal_true() {
        assert!(parse_bool("true"));
        for v in ["false", "", "True", "TRUE", " true", "true ", "1", "yes"] {
            assert!(!parse_bool(v), "{v:?}");
        }
    }

    // 04, 05 §7.3, 06 §Retry policy: integer parsing with fallback.
    #[test]
    fn parse_i64_with_default() {
        assert_eq!(parse_i64_or("10", 0), 10);
        assert_eq!(parse_i64_or(" -3 ", 0), -3);
        assert_eq!(parse_i64_or("abc", 10000), 10000);
        assert_eq!(parse_i64_or("", 5), 5);
        assert_eq!(parse_i64_or("1.5", 7), 7);
    }

    // 07 §Settings catalogue: `[{name,code}]` → codes.
    #[test]
    fn parse_languages_codes() {
        let v = r#"[{"name":"English","code":"en"},{"name":"Portuguese (Brazil)","code":"pt-BR"}]"#;
        assert_eq!(parse_languages(v), ["en", "pt-BR"]);
        assert_eq!(
            parse_languages(r#"[{"name":"x"},{"code":"nl"},{"code":5}]"#),
            ["nl"]
        );
        assert!(parse_languages("[]").is_empty());
        assert!(parse_languages("").is_empty());
        assert!(parse_languages("not json").is_empty());
        assert!(parse_languages(r#"{"code":"en"}"#).is_empty());
    }

    // 09 decision 9 / Q41, 04 §Startup sequence 2a: every rule.
    #[test]
    fn parse_service_types_table() {
        use ProviderId::*;
        let cases: &[(&str, &[ProviderId])] = &[
            // blank → default
            ("", &[OpenAi]),
            ("   ", &[OpenAi]),
            // `[]` → default
            ("[]", &[OpenAi]),
            (" [ ] ", &[OpenAi]),
            // malformed JSON → default
            ("[\"openai\"", &[OpenAi]),
            ("[1, 2]", &[OpenAi]),
            ("[null]", &[OpenAi]),
            // bare string → one-element list
            ("anthropic", &[Anthropic]),
            ("  gemini ", &[Gemini]),
            ("localai", &[LocalAi]),
            // valid arrays as is (order kept)
            (r#"["deepseek","openai"]"#, &[DeepSeek, OpenAi]),
            (
                r#"  ["openai","anthropic","gemini","deepseek","localai"]"#,
                &[OpenAi, Anthropic, Gemini, DeepSeek, LocalAi],
            ),
            // removed ids dropped
            (r#"["libretranslate","anthropic"]"#, &[Anthropic]),
            (r#"["gemini","deepl","google","bing"]"#, &[Gemini]),
            // unknown ids dropped
            (r#"["OpenAI","foo","localai"]"#, &[LocalAi]),
            // empty after dropping → default
            (r#"["libretranslate"]"#, &[OpenAi]),
            (r#"["microsoft","yandex"]"#, &[OpenAi]),
            ("libretranslate", &[OpenAi]),
            ("deepl", &[OpenAi]),
            ("unknown", &[OpenAi]),
        ];
        for (input, expected) in cases {
            assert_eq!(&parse_service_types(input), expected, "input {input:?}");
        }
    }

    // 04 §Startup sequence 2a: normalised stored form.
    #[test]
    fn normalize_service_type_json() {
        assert_eq!(normalize_service_type("anthropic"), r#"["anthropic"]"#);
        assert_eq!(normalize_service_type(""), r#"["openai"]"#);
        assert_eq!(
            normalize_service_type(r#"["deepl","localai","gemini"]"#),
            r#"["localai","gemini"]"#
        );
    }

    // 06: the five wire ids and batch support.
    #[test]
    fn provider_ids() {
        let ids: Vec<&str> = ProviderId::ALL.iter().map(|p| p.as_str()).collect();
        assert_eq!(
            ids,
            ["openai", "anthropic", "gemini", "deepseek", "localai"]
        );
        for p in ProviderId::ALL {
            assert_eq!(p.as_str().parse::<ProviderId>().unwrap(), p);
            assert_eq!(serde_json::to_string(&p).unwrap(), format!("\"{p}\""));
            assert_eq!(p.supports_batch(), p != ProviderId::DeepSeek);
            assert_eq!(p.accepts_any_language(), p != ProviderId::OpenAi);
        }
        assert!(matches!(
            "OpenAI".parse::<ProviderId>(),
            Err(LingarrError::InvalidInput(_))
        ));
    }

    // 02 §Settings, 04 §Setting reactions: the fake store's contract.
    #[tokio::test]
    async fn in_memory_store() {
        let store = InMemorySettingsStore::new().with(&[(OPENAI_API_KEY, "sk-1")]);
        let dyn_store: &dyn SettingsStore = &store;

        assert_eq!(
            dyn_store.get(THEME).await.unwrap().as_deref(),
            Some("lingarr")
        );
        assert_eq!(dyn_store.get("nope").await.unwrap(), None);
        assert_eq!(
            dyn_store.get(OPENAI_API_KEY).await.unwrap().as_deref(),
            Some("fake-enc:sk-1")
        );
        assert_eq!(
            dyn_store
                .get_decrypted(OPENAI_API_KEY)
                .await
                .unwrap()
                .as_deref(),
            Some("sk-1")
        );
        let many = dyn_store.get_many(&[THEME, "nope", LOCALE]).await.unwrap();
        assert_eq!(many.len(), 2);

        // unchanged write → no change reported (09 Q34)
        assert_eq!(dyn_store.set(THEME, "lingarr").await.unwrap(), None);
        let changed = dyn_store.set(THEME, "dark").await.unwrap().unwrap();
        assert_eq!(
            changed,
            SettingChanged {
                key: THEME.into(),
                previous: "lingarr".into()
            }
        );
        assert!(matches!(
            dyn_store.set("nope", "x").await,
            Err(LingarrError::UnknownSetting(k)) if k == "nope"
        ));

        // all-or-nothing
        let mut batch = SettingsMap::new();
        batch.insert(RADARR_URL.into(), "http://radarr".into());
        batch.insert("bogus".into(), "x".into());
        assert!(dyn_store.set_many(&batch).await.is_err());
        assert_eq!(
            dyn_store.get(RADARR_URL).await.unwrap().as_deref(),
            Some("")
        );
        batch.remove("bogus");
        batch.insert(LOCALE.into(), "en".into());
        let changed = dyn_store.set_many(&batch).await.unwrap();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].key, RADARR_URL);

        // encrypted writes compare plaintext
        assert_eq!(
            dyn_store
                .set_encrypted(OPENAI_API_KEY, "sk-1")
                .await
                .unwrap(),
            None
        );
        assert!(
            dyn_store
                .set_encrypted(OPENAI_API_KEY, "sk-2")
                .await
                .unwrap()
                .is_some()
        );
        dyn_store.set_encrypted(API_KEY, "").await.unwrap();
        assert_eq!(dyn_store.get(API_KEY).await.unwrap().as_deref(), Some(""));
        // undecryptable → empty
        dyn_store.set(RADARR_API_KEY, "plain").await.unwrap();
        let dec = dyn_store
            .get_many_decrypted(&[RADARR_API_KEY, OPENAI_API_KEY])
            .await
            .unwrap();
        assert_eq!(dec[RADARR_API_KEY], "");
        assert_eq!(dec[OPENAI_API_KEY], "sk-2");

        // typed defaults
        assert!(!dyn_store.get_bool(AUTH_ENABLED).await.unwrap());
        assert_eq!(dyn_store.get_i64_or(MAX_RETRIES, 1).await.unwrap(), 5);
        assert_eq!(dyn_store.get_i64_or("nope", 7).await.unwrap(), 7);
    }
}
