//! The five AI translation providers (06), constructed once per job.
//!
//! Constructors do no I/O. Settings are frozen on first asynchronous use; prompt
//! language substitutions are frozen by the first translation's source/target pair.

mod engine;
mod protocol;
mod snapshot;
pub mod templates;

use futures::future::BoxFuture;
use lingarr_core::{
    error::Result,
    languages::LanguageCatalog,
    settings::{ProviderId, SettingsStore},
    translation::{
        BatchItem, BatchTranslationService, LanguagePair, TranslateRequest, TranslationService,
        TranslationServiceFactory,
    },
};
use lingarr_types::translate::ModelsResponse;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};
use tokio_util::sync::CancellationToken;

macro_rules! provider {
    ($name:ident, $id:ident) => {
        pub struct $name { engine: engine::Engine }
        impl $name {
            pub fn new(settings: Arc<dyn SettingsStore>, languages: Arc<dyn LanguageCatalog>) -> Self {
                Self { engine: engine::Engine::new(ProviderId::$id, settings, languages, None) }
            }
        }
        impl TranslationService for $name {
            fn provider(&self) -> ProviderId { self.engine.provider }
            fn model_name(&self) -> BoxFuture<'_, Result<Option<String>>> {
                Box::pin(async { let model = &self.engine.config().await?.model; Ok((!model.is_empty()).then(|| model.clone())) })
            }
            fn translate<'a>(&'a self, request: TranslateRequest, cancel: &'a CancellationToken) -> BoxFuture<'a, Result<String>> {
                Box::pin(self.engine.translate(request, cancel))
            }
            fn language_pair(&self, source: &str, target: &str) -> Option<LanguagePair> { self.engine.language_pair(source, target) }
            fn models(&self) -> BoxFuture<'_, Result<ModelsResponse>> { Box::pin(async { Ok(self.engine.models().await) }) }
            fn as_batch(&self) -> Option<&dyn BatchTranslationService> { provider!(@batch self, $id) }
        }
    };
    (@batch $self:ident, DeepSeek) => { None };
    (@batch $self:ident, $id:ident) => { Some($self) };
}

macro_rules! batch_provider {
    ($name:ident, $id:ident) => {
        provider!($name, $id);
        impl BatchTranslationService for $name {
            fn translate_batch<'a>(
                &'a self,
                items: &'a [BatchItem],
                source: &'a str,
                target: &'a str,
                cancel: &'a CancellationToken,
            ) -> BoxFuture<'a, Result<BTreeMap<i32, String>>> {
                Box::pin(self.engine.batch(items, source, target, cancel))
            }
        }
    };
}

batch_provider!(OpenAiProvider, OpenAi);
batch_provider!(AnthropicProvider, Anthropic);
batch_provider!(GeminiProvider, Gemini);
batch_provider!(LocalAiProvider, LocalAi);
provider!(DeepSeekProvider, DeepSeek);

/// Creates independent, lazy provider instances. Unknown/removed wire ids are filtered
/// by the caller using `core::settings::parse_service_types` (09 decision 9).
pub struct ProviderFactory {
    settings: Arc<dyn SettingsStore>,
    languages: Arc<dyn LanguageCatalog>,
    bases: HashMap<ProviderId, String>,
}

impl ProviderFactory {
    pub fn new(settings: Arc<dyn SettingsStore>, languages: Arc<dyn LanguageCatalog>) -> Self {
        Self {
            settings,
            languages,
            bases: HashMap::new(),
        }
    }

    /// Override a hosted provider's API base, e.g. for an HTTP fixture or API proxy.
    /// LocalAI always uses its full `local_ai_endpoint` setting.
    pub fn with_base_url(mut self, provider: ProviderId, base: impl Into<String>) -> Self {
        self.bases.insert(provider, base.into());
        self
    }
}

impl TranslationServiceFactory for ProviderFactory {
    fn create(&self, provider: ProviderId) -> Arc<dyn TranslationService> {
        let engine = engine::Engine::new(
            provider,
            self.settings.clone(),
            self.languages.clone(),
            self.bases.get(&provider).cloned(),
        );
        match provider {
            ProviderId::OpenAi => Arc::new(OpenAiProvider { engine }),
            ProviderId::Anthropic => Arc::new(AnthropicProvider { engine }),
            ProviderId::Gemini => Arc::new(GeminiProvider { engine }),
            ProviderId::DeepSeek => Arc::new(DeepSeekProvider { engine }),
            ProviderId::LocalAi => Arc::new(LocalAiProvider { engine }),
        }
    }
}
