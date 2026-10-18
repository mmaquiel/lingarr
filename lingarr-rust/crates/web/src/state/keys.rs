//! Setting keys (07 §Settings catalogue).
//!
//! The catalogue lives in `lingarr-core`, which the web crate can't depend on; this is a
//! copy for the UI. The bulk loads of 01 G3 request exactly [`PLAIN_KEYS`] and
//! [`ENCRYPTED_KEYS`]. (Requested change in the w1-web-shell report: move the key constants
//! into `lingarr-types` so both sides share them.)

// Integrations
pub const RADARR_URL: &str = "radarr_url";
pub const RADARR_API_KEY: &str = "radarr_api_key";
pub const RADARR_DEFAULT_INCLUDE: &str = "radarr_default_include";
pub const RADARR_SETTINGS_COMPLETED: &str = "radarr_settings_completed";
pub const SONARR_URL: &str = "sonarr_url";
pub const SONARR_API_KEY: &str = "sonarr_api_key";
pub const SONARR_DEFAULT_INCLUDE: &str = "sonarr_default_include";
pub const SONARR_SETTINGS_COMPLETED: &str = "sonarr_settings_completed";
// Languages & service
pub const SOURCE_LANGUAGES: &str = "source_languages";
pub const TARGET_LANGUAGES: &str = "target_languages";
pub const SERVICE_TYPE: &str = "service_type";
pub const LANGUAGE_CODE_FORMAT: &str = "language_code_format";
pub const THEME: &str = "theme";
// Per provider
pub const OPENAI_MODEL: &str = "openai_model";
pub const OPENAI_API_KEY: &str = "openai_api_key";
pub const OPENAI_REQUEST_TEMPLATE: &str = "openai_request_template";
pub const ANTHROPIC_MODEL: &str = "anthropic_model";
pub const ANTHROPIC_API_KEY: &str = "anthropic_api_key";
pub const ANTHROPIC_VERSION: &str = "anthropic_version";
pub const ANTHROPIC_REQUEST_TEMPLATE: &str = "anthropic_request_template";
pub const GEMINI_MODEL: &str = "gemini_model";
pub const GEMINI_API_KEY: &str = "gemini_api_key";
pub const GEMINI_REQUEST_TEMPLATE: &str = "gemini_request_template";
pub const DEEPSEEK_MODEL: &str = "deepseek_model";
pub const DEEPSEEK_API_KEY: &str = "deepseek_api_key";
pub const DEEPSEEK_REQUEST_TEMPLATE: &str = "deepseek_request_template";
pub const LOCAL_AI_MODEL: &str = "local_ai_model";
pub const LOCAL_AI_ENDPOINT: &str = "local_ai_endpoint";
pub const LOCAL_AI_API_KEY: &str = "local_ai_api_key";
pub const LOCAL_AI_CHAT_REQUEST_TEMPLATE: &str = "local_ai_chat_request_template";
pub const LOCAL_AI_GENERATE_REQUEST_TEMPLATE: &str = "local_ai_generate_request_template";
// AI prompts
pub const AI_PROMPT: &str = "ai_prompt";
pub const AI_CONTEXT_PROMPT_ENABLED: &str = "ai_context_prompt_enabled";
pub const AI_CONTEXT_PROMPT: &str = "ai_context_prompt";
pub const AI_CONTEXT_BEFORE: &str = "ai_context_before";
pub const AI_CONTEXT_AFTER: &str = "ai_context_after";
pub const AI_TRANSLATED_BEFORE: &str = "ai_translated_before";
// Request behaviour
pub const USE_BATCH_TRANSLATION: &str = "use_batch_translation";
pub const MAX_BATCH_SIZE: &str = "max_batch_size";
pub const REQUEST_TIMEOUT: &str = "request_timeout";
pub const MAX_RETRIES: &str = "max_retries";
pub const RETRY_DELAY: &str = "retry_delay";
pub const RETRY_DELAY_MULTIPLIER: &str = "retry_delay_multiplier";
pub const NAVIGATE_TO_DETAILS_ON_REQUEST: &str = "navigate_to_details_on_request";
// Subtitle output
pub const FIX_OVERLAPPING_SUBTITLES: &str = "fix_overlapping_subtitles";
pub const STRIP_SUBTITLE_FORMATTING: &str = "strip_subtitle_formatting";
pub const PRESERVE_LINE_BREAKS: &str = "preserve_line_breaks";
pub const ADD_TRANSLATOR_INFO: &str = "add_translator_info";
pub const REMOVE_LANGUAGE_TAG: &str = "remove_language_tag";
pub const USE_SUBTITLE_TAGGING: &str = "use_subtitle_tagging";
pub const SUBTITLE_TAG: &str = "subtitle_tag";
pub const IGNORE_CAPTIONS: &str = "ignore_captions";
// Validation
pub const SUBTITLE_VALIDATION_ENABLED: &str = "subtitle_validation_enabled";
pub const SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES: &str = "subtitle_validation_maxfilesizebytes";
pub const SUBTITLE_VALIDATION_MAX_SUBTITLE_LENGTH: &str = "subtitle_validation_maxsubtitlelength";
pub const SUBTITLE_VALIDATION_MIN_SUBTITLE_LENGTH: &str = "subtitle_validation_minsubtitlelength";
pub const SUBTITLE_VALIDATION_MIN_DURATION_MS: &str = "subtitle_validation_mindurationms";
pub const SUBTITLE_VALIDATION_MAX_DURATION_SECS: &str = "subtitle_validation_maxdurationsecs";
// Automation
pub const AUTOMATION_ENABLED: &str = "automation_enabled";
pub const TRANSLATION_SCHEDULE: &str = "translation_schedule";
pub const MAX_TRANSLATIONS_PER_RUN: &str = "max_translations_per_run";
pub const MOVIE_SCHEDULE: &str = "movie_schedule";
pub const SHOW_SCHEDULE: &str = "show_schedule";
pub const MOVIE_AGE_THRESHOLD: &str = "movie_age_threshold";
pub const SHOW_AGE_THRESHOLD: &str = "show_age_threshold";
// Auth
pub const AUTH_ENABLED: &str = "auth_enabled";
pub const ONBOARDING_COMPLETED: &str = "onboarding_completed";
pub const API_KEY: &str = "api_key";

/// Keys loaded with `POST /api/setting/multiple/get` (01 G3). Internal keys the UI never
/// shows (`locale`, `translation_cycle`) are left out.
pub const PLAIN_KEYS: &[&str] = &[
    RADARR_URL,
    RADARR_DEFAULT_INCLUDE,
    RADARR_SETTINGS_COMPLETED,
    SONARR_URL,
    SONARR_DEFAULT_INCLUDE,
    SONARR_SETTINGS_COMPLETED,
    SOURCE_LANGUAGES,
    TARGET_LANGUAGES,
    SERVICE_TYPE,
    LANGUAGE_CODE_FORMAT,
    THEME,
    OPENAI_MODEL,
    OPENAI_REQUEST_TEMPLATE,
    ANTHROPIC_MODEL,
    ANTHROPIC_VERSION,
    ANTHROPIC_REQUEST_TEMPLATE,
    GEMINI_MODEL,
    GEMINI_REQUEST_TEMPLATE,
    DEEPSEEK_MODEL,
    DEEPSEEK_REQUEST_TEMPLATE,
    LOCAL_AI_MODEL,
    LOCAL_AI_ENDPOINT,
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
    MOVIE_SCHEDULE,
    SHOW_SCHEDULE,
    MOVIE_AGE_THRESHOLD,
    SHOW_AGE_THRESHOLD,
    AUTH_ENABLED,
    ONBOARDING_COMPLETED,
];

/// Keys loaded with `POST /api/setting/multiple/encrypted/get` (01 G3; 07 encrypted keys).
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

/// Keys whose value is a JSON array (01 G7 array rule applies).
pub const JSON_ARRAY_KEYS: &[&str] = &[SOURCE_LANGUAGES, TARGET_LANGUAGES, SERVICE_TYPE];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    // 07 §Settings catalogue: 70 keys, of which 8 encrypted; the UI loads all but the two
    // internal ones (01 G3).
    #[test]
    fn catalogue_coverage() {
        let plain: HashSet<_> = PLAIN_KEYS.iter().collect();
        let encrypted: HashSet<_> = ENCRYPTED_KEYS.iter().collect();
        assert_eq!(plain.len(), PLAIN_KEYS.len());
        assert_eq!(encrypted.len(), 8);
        assert!(plain.is_disjoint(&encrypted));
        assert_eq!(plain.len() + encrypted.len() + 2, 70);
        assert!(!PLAIN_KEYS.contains(&"telemetry_enabled"));
    }
}
