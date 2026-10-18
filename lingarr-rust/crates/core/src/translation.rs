//! Translation-service contract (06 §Common abstraction; 05 §7.3, §7.6, §8).
//!
//! Object-safe (boxed futures) so services are shared as `Arc<dyn TranslationService>`.

use crate::error::{LingarrError, Result};
use crate::settings::ProviderId;
use futures::future::BoxFuture;
use lingarr_types::enums::MatchTier;
use lingarr_types::translate::{LabelValue, ModelsResponse};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// One per-line translation call (06 §Common abstraction `translate`; 05 §7.2).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TranslateRequest {
    /// The text to translate (one unit, 05 §7.2 step 3).
    pub text: String,
    /// Service-side source code from [`LanguagePair::source`].
    pub source: String,
    /// Service-side target code from [`LanguagePair::target`].
    pub target: String,
    /// Neighbouring source lines before, oldest first; empty when context is off (05 §7.2
    /// step 5; 06 §Prompt building step 3).
    pub context_before: Vec<String>,
    /// Neighbouring source lines after (05 §7.2 step 5).
    pub context_after: Vec<String>,
    /// Already translated lines before, oldest first (05 §7.2 step 5).
    pub translated_before: Vec<String>,
}

impl TranslateRequest {
    /// A request without context (05 §7.7, `/translate/line` without context).
    pub fn new(
        text: impl Into<String>,
        source: impl Into<String>,
        target: impl Into<String>,
    ) -> Self {
        Self {
            text: text.into(),
            source: source.into(),
            target: target.into(),
            ..Self::default()
        }
    }
}

/// The codes a service will use for a requested pair, and how closely they match (05 §8
/// “Language pair for a service”; 05 §7.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguagePair {
    /// Service-side source code (substituted into prompts/requests).
    pub source: String,
    /// Service-side target code.
    pub target: String,
    /// The worse of the source and target match tiers.
    pub tier: MatchTier,
}

/// One entry of a batch request (06 §Structured batch protocol).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchItem {
    /// Subtitle position; results are keyed by it.
    pub position: i32,
    /// Unit lines joined with `\n` (preserve) or a space (05 §7.3).
    pub line: String,
}

/// A translation provider instance; one per job/request, lazily initialised on first
/// use (06 §Common abstraction).
pub trait TranslationService: Send + Sync {
    /// Which provider this is; used for stats, translator info and line rows (05 §7.1
    /// step 4, §11).
    fn provider(&self) -> ProviderId;

    /// The configured model, if the provider has one (05 §10.2 translator info).
    fn model_name(&self) -> BoxFuture<'_, Result<Option<String>>>;

    /// Translates one unit. Must return [`LingarrError::Cancelled`] promptly once `cancel`
    /// fires, also during retry waits and HTTP calls (06 §Retry policy; 05 §7.4).
    fn translate<'a>(
        &'a self,
        request: TranslateRequest,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<String>>;

    /// The service-side pair for a requested pair, or `None` if unsupported (05 §8
    /// “Language pair for a service”).
    fn language_pair(&self, source: &str, target: &str) -> Option<LanguagePair>;

    /// Model options for the settings UI; configuration problems go into `message`
    /// (06 per-provider “Models”; 06 §Model discovery endpoint behaviour).
    fn models(&self) -> BoxFuture<'_, Result<ModelsResponse>>;

    /// The batch interface if this provider supports it (06: all but DeepSeek).
    fn as_batch(&self) -> Option<&dyn BatchTranslationService> {
        None
    }
}

/// Batch translation (06 §Structured batch protocol; 05 §7.3).
pub trait BatchTranslationService: Send + Sync {
    /// Translates `items` in one call; returns position → text. Missing positions are
    /// allowed (the caller keeps the original lines, 05 §7.3).
    fn translate_batch<'a>(
        &'a self,
        items: &'a [BatchItem],
        source: &'a str,
        target: &'a str,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<BTreeMap<i32, String>>>;
}

/// Creates provider instances (06 §Common abstraction: one instance per job).
pub trait TranslationServiceFactory: Send + Sync {
    /// A new, not yet initialised instance. Never fails: configuration errors surface on
    /// first use (06 §Common abstraction).
    fn create(&self, provider: ProviderId) -> Arc<dyn TranslationService>;

    /// One instance per chain entry, in order (05 §7.1 step 4).
    fn create_chain(&self, chain: &[ProviderId]) -> Vec<Arc<dyn TranslationService>> {
        chain.iter().map(|p| self.create(*p)).collect()
    }
}

/// Configurable [`TranslationService`] for tests.
///
/// Translation echoes `prefix + text` (batch: `prefix + line` per position). The first
/// `fail_times` calls (per-line and batch together) fail with
/// [`LingarrError::Translation`]. An optional `delay` is applied before answering and is
/// interrupted by cancellation. Any pair is supported (tier `Exact`) unless one of its codes
/// is in `unsupported`. Every call is recorded.
#[derive(Debug)]
pub struct FakeTranslationService {
    provider: ProviderId,
    prefix: String,
    model: Option<String>,
    fail_remaining: AtomicU32,
    delay: Option<Duration>,
    batch: bool,
    unsupported: Vec<String>,
    calls: Mutex<Vec<TranslateRequest>>,
    batch_calls: Mutex<Vec<Vec<BatchItem>>>,
}

impl FakeTranslationService {
    /// An echo service with an empty prefix, no failures, no delay and batch support
    /// matching [`ProviderId::supports_batch`].
    pub fn new(provider: ProviderId) -> Self {
        Self {
            provider,
            prefix: String::new(),
            model: None,
            fail_remaining: AtomicU32::new(0),
            delay: None,
            batch: provider.supports_batch(),
            unsupported: Vec::new(),
            calls: Mutex::new(Vec::new()),
            batch_calls: Mutex::new(Vec::new()),
        }
    }

    /// Builder: prefix prepended to every translation.
    pub fn with_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = prefix.into();
        self
    }

    /// Builder: the value of [`TranslationService::model_name`].
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// Builder: the next `times` calls fail.
    pub fn failing(self, times: u32) -> Self {
        self.fail_remaining.store(times, Ordering::SeqCst);
        self
    }

    /// Builder: wait this long before answering each call.
    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = Some(delay);
        self
    }

    /// Builder: turn batch support on or off.
    pub fn with_batch(mut self, enabled: bool) -> Self {
        self.batch = enabled;
        self
    }

    /// Builder: language codes (case-insensitive) for which `language_pair` returns `None`.
    pub fn without_language(mut self, code: impl Into<String>) -> Self {
        self.unsupported.push(code.into());
        self
    }

    /// Per-line calls received so far.
    pub fn calls(&self) -> Vec<TranslateRequest> {
        self.calls.lock().unwrap().clone()
    }

    /// Batch calls received so far.
    pub fn batch_calls(&self) -> Vec<Vec<BatchItem>> {
        self.batch_calls.lock().unwrap().clone()
    }

    async fn answer(&self, cancel: &CancellationToken) -> Result<()> {
        if let Some(delay) = self.delay {
            tokio::select! {
                () = cancel.cancelled() => return Err(LingarrError::Cancelled),
                () = tokio::time::sleep(delay) => {}
            }
        }
        if cancel.is_cancelled() {
            return Err(LingarrError::Cancelled);
        }
        let failed = self
            .fail_remaining
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        if failed {
            return Err(LingarrError::translation(format!(
                "{} fake failure",
                self.provider
            )));
        }
        Ok(())
    }
}

impl TranslationService for FakeTranslationService {
    fn provider(&self) -> ProviderId {
        self.provider
    }

    fn model_name(&self) -> BoxFuture<'_, Result<Option<String>>> {
        Box::pin(async move { Ok(self.model.clone()) })
    }

    fn translate<'a>(
        &'a self,
        request: TranslateRequest,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let text = format!("{}{}", self.prefix, request.text);
            self.calls.lock().unwrap().push(request);
            self.answer(cancel).await?;
            Ok(text)
        })
    }

    fn language_pair(&self, source: &str, target: &str) -> Option<LanguagePair> {
        let blocked = |code: &str| {
            self.unsupported
                .iter()
                .any(|u| u.eq_ignore_ascii_case(code))
        };
        if blocked(source) || blocked(target) {
            return None;
        }
        Some(LanguagePair {
            source: source.to_owned(),
            target: target.to_owned(),
            tier: MatchTier::Exact,
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<ModelsResponse>> {
        Box::pin(async move {
            Ok(ModelsResponse {
                options: self
                    .model
                    .iter()
                    .map(|m| LabelValue {
                        label: m.clone(),
                        value: m.clone(),
                    })
                    .collect(),
                message: None,
            })
        })
    }

    fn as_batch(&self) -> Option<&dyn BatchTranslationService> {
        self.batch.then_some(self as &dyn BatchTranslationService)
    }
}

impl BatchTranslationService for FakeTranslationService {
    fn translate_batch<'a>(
        &'a self,
        items: &'a [BatchItem],
        _source: &'a str,
        _target: &'a str,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<BTreeMap<i32, String>>> {
        Box::pin(async move {
            self.batch_calls.lock().unwrap().push(items.to_vec());
            self.answer(cancel).await?;
            Ok(items
                .iter()
                .map(|i| (i.position, format!("{}{}", self.prefix, i.line)))
                .collect())
        })
    }
}

/// [`TranslationServiceFactory`] returning registered fakes; unregistered providers get a
/// fresh `FakeTranslationService::new(provider)` with prefix `"[<id>] "` per create call
/// (06 §Common abstraction). Explicitly registered services remain shared for inspection.
#[derive(Debug, Default)]
pub struct FakeTranslationServiceFactory {
    services: Mutex<HashMap<ProviderId, Arc<FakeTranslationService>>>,
}

impl FakeTranslationServiceFactory {
    /// An empty factory.
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder: always return `service` for its provider (shared, so tests can inspect
    /// its calls).
    pub fn with(self, service: Arc<FakeTranslationService>) -> Self {
        self.services
            .lock()
            .unwrap()
            .insert(service.provider(), service);
        self
    }
}

impl TranslationServiceFactory for FakeTranslationServiceFactory {
    fn create(&self, provider: ProviderId) -> Arc<dyn TranslationService> {
        let services = self.services.lock().unwrap();
        match services.get(&provider) {
            Some(service) => service.clone(),
            None => Arc::new(
                FakeTranslationService::new(provider).with_prefix(format!("[{provider}] ")),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 06 §Common abstraction: echo, failures, model, pairs.
    #[tokio::test]
    async fn fake_translate() {
        let svc = FakeTranslationService::new(ProviderId::Anthropic)
            .with_prefix("nl:")
            .with_model("m1")
            .failing(2)
            .without_language("ja");
        let svc: Arc<dyn TranslationService> = Arc::new(svc);
        let cancel = CancellationToken::new();
        let req = TranslateRequest::new("hello", "en", "nl");
        assert!(matches!(
            svc.translate(req.clone(), &cancel).await,
            Err(LingarrError::Translation { .. })
        ));
        assert!(svc.translate(req.clone(), &cancel).await.is_err());
        assert_eq!(svc.translate(req, &cancel).await.unwrap(), "nl:hello");
        assert_eq!(svc.provider(), ProviderId::Anthropic);
        assert_eq!(svc.model_name().await.unwrap().as_deref(), Some("m1"));
        assert_eq!(svc.models().await.unwrap().options[0].value, "m1");
        assert_eq!(
            svc.language_pair("en", "nl").unwrap().tier,
            MatchTier::Exact
        );
        assert!(svc.language_pair("JA", "nl").is_none());
    }

    // 05 §7.4: cancellation interrupts a delayed call.
    #[tokio::test]
    async fn fake_cancel_during_delay() {
        let svc =
            FakeTranslationService::new(ProviderId::OpenAi).with_delay(Duration::from_secs(30));
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        tokio::spawn(async move { c2.cancel() });
        let err = svc
            .translate(TranslateRequest::new("x", "en", "nl"), &cancel)
            .await
            .unwrap_err();
        assert!(err.is_cancelled());
        assert_eq!(svc.calls().len(), 1);
    }

    // 06 §Structured batch protocol; batch on/off.
    #[tokio::test]
    async fn fake_batch() {
        let cancel = CancellationToken::new();
        assert!(
            FakeTranslationService::new(ProviderId::DeepSeek)
                .as_batch()
                .is_none()
        );
        assert!(
            FakeTranslationService::new(ProviderId::OpenAi)
                .with_batch(false)
                .as_batch()
                .is_none()
        );
        let svc = FakeTranslationService::new(ProviderId::Gemini).with_prefix(">");
        let items = [
            BatchItem {
                position: 2,
                line: "b".into(),
            },
            BatchItem {
                position: 1,
                line: "a".into(),
            },
        ];
        let out = svc
            .as_batch()
            .unwrap()
            .translate_batch(&items, "en", "nl", &cancel)
            .await
            .unwrap();
        assert_eq!(out, BTreeMap::from([(1, ">a".into()), (2, ">b".into())]));
        assert_eq!(svc.batch_calls().len(), 1);
    }

    // 06 §Common abstraction: default instances are per request; explicit overrides
    // remain shared so a test can inspect calls and configure failure state.
    #[tokio::test]
    async fn fake_factory_instance_isolation() {
        let shared = Arc::new(FakeTranslationService::new(ProviderId::LocalAi).failing(1));
        let factory = FakeTranslationServiceFactory::new().with(shared.clone());
        for provider in [
            ProviderId::OpenAi,
            ProviderId::Anthropic,
            ProviderId::Gemini,
            ProviderId::DeepSeek,
        ] {
            let a = factory.create(provider);
            let b = factory.create(provider);
            assert!(!Arc::ptr_eq(&a, &b));
            assert_eq!(a.provider(), provider);
            assert_eq!(b.provider(), provider);
        }
        assert_eq!(factory.services.lock().unwrap().len(), 1);
        let a = factory.create(ProviderId::LocalAi);
        let b = factory.create(ProviderId::LocalAi);
        let registered: Arc<dyn TranslationService> = shared.clone();
        assert!(Arc::ptr_eq(&a, &b));
        assert!(Arc::ptr_eq(&a, &registered));
        let cancel = CancellationToken::new();
        let request = TranslateRequest::new("hi", "en", "de");
        assert!(a.translate(request.clone(), &cancel).await.is_err());
        assert_eq!(b.translate(request, &cancel).await.unwrap(), "hi");
        assert_eq!(shared.calls().len(), 2);
    }

    // 06 §Common abstraction: factory and chain.
    #[tokio::test]
    async fn fake_factory() {
        let shared = Arc::new(FakeTranslationService::new(ProviderId::LocalAi).with_prefix("L:"));
        let factory = FakeTranslationServiceFactory::new().with(shared.clone());
        let chain = factory.create_chain(&[ProviderId::LocalAi, ProviderId::OpenAi]);
        assert_eq!(chain.len(), 2);
        let cancel = CancellationToken::new();
        let t = chain[1]
            .translate(TranslateRequest::new("hi", "en", "de"), &cancel)
            .await
            .unwrap();
        assert_eq!(t, "[openai] hi");
        chain[0]
            .translate(TranslateRequest::new("hi", "en", "de"), &cancel)
            .await
            .unwrap();
        assert_eq!(shared.calls()[0].text, "hi");
    }
}
