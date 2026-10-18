use futures::future::BoxFuture;
use lingarr_core::{
    error::{LingarrError, Result},
    languages::FakeLanguageCatalog,
    settings::{
        self as keys, InMemorySettingsStore, ProviderId, SettingChanged, SettingsMap, SettingsStore,
    },
    translation::{BatchItem, TranslateRequest, TranslationServiceFactory},
};
use lingarr_providers::ProviderFactory;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use tokio_util::sync::CancellationToken;
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method};

struct CountingStore {
    inner: InMemorySettingsStore,
    plain_reads: AtomicUsize,
    secret_reads: AtomicUsize,
    fail: AtomicBool,
}

impl CountingStore {
    fn new() -> Self {
        Self {
            inner: InMemorySettingsStore::new().with(&[
                (keys::OPENAI_MODEL, "model"),
                (keys::OPENAI_API_KEY, "key"),
                (keys::AI_PROMPT, "{sourceLanguage}>{targetLanguage}"),
                (keys::LANGUAGE_CODE_FORMAT, "true"),
            ]),
            plain_reads: AtomicUsize::new(0),
            secret_reads: AtomicUsize::new(0),
            fail: AtomicBool::new(false),
        }
    }
}

impl SettingsStore for CountingStore {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        self.inner.get(key)
    }
    fn get_many<'a>(&'a self, keys: &'a [&'a str]) -> BoxFuture<'a, Result<SettingsMap>> {
        Box::pin(async move {
            self.plain_reads.fetch_add(1, Ordering::SeqCst);
            // Force overlapping initialization attempts.
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            if self.fail.load(Ordering::SeqCst) {
                return Err(LingarrError::Internal("settings unavailable".into()));
            }
            self.inner.get_many(keys).await
        })
    }
    fn get_decrypted<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        self.secret_reads.fetch_add(1, Ordering::SeqCst);
        self.inner.get_decrypted(key)
    }
    fn get_many_decrypted<'a>(&'a self, keys: &'a [&'a str]) -> BoxFuture<'a, Result<SettingsMap>> {
        self.secret_reads.fetch_add(1, Ordering::SeqCst);
        self.inner.get_many_decrypted(keys)
    }
    fn set<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<Option<SettingChanged>>> {
        self.inner.set(key, value)
    }
    fn set_many<'a>(
        &'a self,
        values: &'a SettingsMap,
    ) -> BoxFuture<'a, Result<Vec<SettingChanged>>> {
        self.inner.set_many(values)
    }
    fn set_encrypted<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<Option<SettingChanged>>> {
        self.inner.set_encrypted(key, value)
    }
}

// 06 §Common abstraction: concurrent first use reads a single settings snapshot and
// fixes one complete source/target pair, across both individual and batch requests.
#[tokio::test]
async fn concurrent_first_use_reads_settings_once_and_freezes_one_language_pair() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({"choices":[{"message":{"content":"{\"translations\":[]}"}}]}),
            ),
        )
        .mount(&server)
        .await;
    let store = Arc::new(CountingStore::new());
    let factory = ProviderFactory::new(store.clone(), Arc::new(FakeLanguageCatalog))
        .with_base_url(ProviderId::OpenAi, server.uri());
    let service = factory.create(ProviderId::OpenAi);
    assert_eq!(store.plain_reads.load(Ordering::SeqCst), 0);
    assert_eq!(store.secret_reads.load(Ordering::SeqCst), 0);
    let mut tasks = Vec::new();
    for index in 0..24 {
        let service = service.clone();
        tasks.push(tokio::spawn(async move {
            let cancel = CancellationToken::new();
            if index % 2 == 0 {
                service
                    .translate(TranslateRequest::new("line", "en", "nl"), &cancel)
                    .await
                    .unwrap();
            } else {
                service
                    .as_batch()
                    .unwrap()
                    .translate_batch(
                        &[BatchItem {
                            position: 1,
                            line: "batch".into(),
                        }],
                        "fr",
                        "de",
                        &cancel,
                    )
                    .await
                    .unwrap();
            }
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(store.plain_reads.load(Ordering::SeqCst), 1);
    assert_eq!(store.secret_reads.load(Ordering::SeqCst), 1);
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 24);
    let prompts: Vec<String> = requests
        .iter()
        .map(|request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            body["messages"][0]["content"].as_str().unwrap().to_owned()
        })
        .collect();
    assert!(prompts[0] == "en>nl" || prompts[0] == "fr>de");
    assert!(prompts.iter().all(|prompt| prompt == &prompts[0]));
    service.models().await.unwrap();
    service.model_name().await.unwrap();
    assert_eq!(store.plain_reads.load(Ordering::SeqCst), 1);
    assert_eq!(store.secret_reads.load(Ordering::SeqCst), 1);
    assert_eq!(
        factory
            .create(ProviderId::OpenAi)
            .model_name()
            .await
            .unwrap()
            .as_deref(),
        Some("model")
    );
    assert_eq!(store.plain_reads.load(Ordering::SeqCst), 2);
    assert_eq!(store.secret_reads.load(Ordering::SeqCst), 2);
}

// 06 §Common abstraction; §Model discovery: initialization failures surface only on
// first use, stay in that instance, and become a discovery message rather than an error.
#[tokio::test]
async fn failed_settings_initialization_is_cached_and_new_jobs_can_recover() {
    let store = Arc::new(CountingStore::new());
    store.fail.store(true, Ordering::SeqCst);
    let factory = ProviderFactory::new(store.clone(), Arc::new(FakeLanguageCatalog));
    let service = factory.create(ProviderId::OpenAi);
    assert_eq!(store.plain_reads.load(Ordering::SeqCst), 0);
    let error = service.model_name().await.unwrap_err();
    assert!(matches!(error, LingarrError::Translation { .. }));
    assert_eq!(error.to_string(), "settings unavailable");
    store.fail.store(false, Ordering::SeqCst);
    assert_eq!(
        service.models().await.unwrap().message.as_deref(),
        Some("settings unavailable")
    );
    assert!(service.model_name().await.is_err());
    assert_eq!(store.plain_reads.load(Ordering::SeqCst), 1);
    assert_eq!(
        factory
            .create(ProviderId::OpenAi)
            .model_name()
            .await
            .unwrap()
            .as_deref(),
        Some("model")
    );
    assert_eq!(store.plain_reads.load(Ordering::SeqCst), 2);
}
