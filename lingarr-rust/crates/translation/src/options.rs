use lingarr_core::{
    Result,
    settings::{self, SettingsMap, SettingsStore},
};

/// One immutable snapshot of pipeline settings per job/content request (05 §7.1).
#[derive(Clone)]
pub(crate) struct Options(pub SettingsMap);
impl Options {
    pub async fn read(store: &dyn SettingsStore) -> Result<Self> {
        let keys = [
            settings::SERVICE_TYPE,
            settings::FIX_OVERLAPPING_SUBTITLES,
            settings::STRIP_SUBTITLE_FORMATTING,
            settings::PRESERVE_LINE_BREAKS,
            settings::ADD_TRANSLATOR_INFO,
            settings::AI_CONTEXT_PROMPT_ENABLED,
            settings::AI_CONTEXT_BEFORE,
            settings::AI_CONTEXT_AFTER,
            settings::AI_TRANSLATED_BEFORE,
            settings::USE_BATCH_TRANSLATION,
            settings::MAX_BATCH_SIZE,
            settings::REMOVE_LANGUAGE_TAG,
            settings::USE_SUBTITLE_TAGGING,
            settings::SUBTITLE_TAG,
            settings::SUBTITLE_VALIDATION_ENABLED,
            settings::SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES,
            settings::SUBTITLE_VALIDATION_MAX_SUBTITLE_LENGTH,
            settings::SUBTITLE_VALIDATION_MIN_SUBTITLE_LENGTH,
            settings::SUBTITLE_VALIDATION_MIN_DURATION_MS,
            settings::SUBTITLE_VALIDATION_MAX_DURATION_SECS,
        ];
        Ok(Self(store.get_many(&keys).await?))
    }
    pub fn text(&self, key: &str) -> &str {
        self.0.get(key).map(String::as_str).unwrap_or("")
    }
    pub fn flag(&self, key: &str) -> bool {
        settings::parse_bool(self.text(key))
    }
    pub fn number(&self, key: &str, default: i64) -> i64 {
        settings::parse_i64_or(self.text(key), default)
    }
    pub fn context(&self, key: &str) -> usize {
        if self.flag(settings::AI_CONTEXT_PROMPT_ENABLED) {
            self.number(key, 0).max(0) as usize
        } else {
            0
        }
    }
    pub fn batch_size(&self, total: usize) -> usize {
        match self.number(settings::MAX_BATCH_SIZE, 10000) {
            n if n <= 0 => total.max(1),
            n => n as usize,
        }
    }
}
