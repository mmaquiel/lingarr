//! HTTP fixtures only: every request is directed to a local wiremock server.

use lingarr_core::{
    error::LingarrError,
    languages::FakeLanguageCatalog,
    settings::{self as keys, InMemorySettingsStore, ProviderId, SettingsStore},
    translation::{BatchItem, TranslateRequest, TranslationService, TranslationServiceFactory},
};
use lingarr_providers::{ProviderFactory, templates};
use lingarr_types::enums::MatchTier;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;
use wiremock::{
    Mock, MockServer, Request, ResponseTemplate,
    matchers::{method, path},
};

const CASES: [(ProviderId, bool); 6] = [
    (ProviderId::OpenAi, true),
    (ProviderId::Anthropic, true),
    (ProviderId::Gemini, true),
    (ProviderId::DeepSeek, true),
    (ProviderId::LocalAi, true),
    (ProviderId::LocalAi, false),
];

fn provider_keys(provider: ProviderId) -> (&'static str, &'static str) {
    match provider {
        ProviderId::OpenAi => (keys::OPENAI_MODEL, keys::OPENAI_API_KEY),
        ProviderId::Anthropic => (keys::ANTHROPIC_MODEL, keys::ANTHROPIC_API_KEY),
        ProviderId::Gemini => (keys::GEMINI_MODEL, keys::GEMINI_API_KEY),
        ProviderId::DeepSeek => (keys::DEEPSEEK_MODEL, keys::DEEPSEEK_API_KEY),
        ProviderId::LocalAi => (keys::LOCAL_AI_MODEL, keys::LOCAL_AI_API_KEY),
    }
}

fn template_key(provider: ProviderId, chat: bool) -> &'static str {
    match provider {
        ProviderId::OpenAi => keys::OPENAI_REQUEST_TEMPLATE,
        ProviderId::Anthropic => keys::ANTHROPIC_REQUEST_TEMPLATE,
        ProviderId::Gemini => keys::GEMINI_REQUEST_TEMPLATE,
        ProviderId::DeepSeek => keys::DEEPSEEK_REQUEST_TEMPLATE,
        ProviderId::LocalAi if chat => keys::LOCAL_AI_CHAT_REQUEST_TEMPLATE,
        ProviderId::LocalAi => keys::LOCAL_AI_GENERATE_REQUEST_TEMPLATE,
    }
}

fn translate_path(provider: ProviderId, chat: bool) -> &'static str {
    match provider {
        ProviderId::OpenAi => "/chat/completions",
        ProviderId::Anthropic => "/messages",
        ProviderId::Gemini => "/models/test-model:generateContent",
        ProviderId::DeepSeek => "/v1/chat/completions",
        ProviderId::LocalAi if chat => "/v1/CHAT/Completions///",
        ProviderId::LocalAi => "/api/generate",
    }
}

struct Fixture {
    server: MockServer,
    store: Arc<InMemorySettingsStore>,
    service: Arc<dyn TranslationService>,
}

impl Fixture {
    async fn new(provider: ProviderId, chat: bool, overrides: &[(&str, &str)]) -> Self {
        let server = MockServer::start().await;
        let (model, key) = provider_keys(provider);
        let endpoint = format!("{}{}", server.uri(), translate_path(provider, chat));
        let store = Arc::new(
            InMemorySettingsStore::new()
                .with(&[
                    (model, "test-model"),
                    (key, "secret &?key"),
                    (keys::ANTHROPIC_VERSION, "2023-06-01"),
                    (keys::LOCAL_AI_ENDPOINT, &endpoint),
                    (keys::AI_PROMPT, "From {sourceLanguage} to {targetLanguage}"),
                    (keys::LANGUAGE_CODE_FORMAT, "true"),
                    (keys::RETRY_DELAY, "0"),
                ])
                .with(overrides),
        );
        let service = factory(&store, &server).create(provider);
        Self {
            server,
            store,
            service,
        }
    }

    async fn answer(&self, response: ResponseTemplate) {
        Mock::given(method("POST"))
            .respond_with(response)
            .mount(&self.server)
            .await;
    }

    async fn translate(&self) -> lingarr_core::error::Result<String> {
        self.service
            .translate(
                TranslateRequest::new("Hello \"world\"\n{targetLanguage}", "en", "nl"),
                &CancellationToken::new(),
            )
            .await
    }
}

fn factory(store: &Arc<InMemorySettingsStore>, server: &MockServer) -> ProviderFactory {
    let mut factory = ProviderFactory::new(store.clone(), Arc::new(FakeLanguageCatalog));
    for provider in ProviderId::ALL {
        factory = factory.with_base_url(provider, server.uri());
    }
    factory
}

fn line_response(provider: ProviderId, chat: bool, text: &str) -> Value {
    match provider {
        ProviderId::Anthropic => {
            json!({"content":[{"type":"thinking","text":"ignore"},{"type":"text","text":text},{"type":"text","text":"later"}]})
        }
        ProviderId::Gemini => json!({"candidates":[{"content":{"parts":[{"text":text}]}}]}),
        ProviderId::LocalAi if !chat => json!({"response":text}),
        _ => json!({"choices":[{"message":{"content":text}}]}),
    }
}

fn batch_response(provider: ProviderId, chat: bool) -> Value {
    let rows = json!([{"position":3,"line":"first"},{"position":1,"line":"one"},{"position":3,"line":" \n"},{"position":3,"line":"second"},{"position":9,"line":""}]);
    match provider {
        ProviderId::Anthropic => {
            json!({"content":[{"type":"text","text":"ignored"},{"type":"tool_use","name":"record_translation_batch","input":{"translations":rows}}]})
        }
        ProviderId::Gemini => line_response(provider, chat, &rows.to_string()),
        ProviderId::LocalAi if !chat => line_response(
            provider,
            chat,
            &format!("Here is the result:\n```json\n{rows}\n```"),
        ),
        _ => line_response(provider, chat, &json!({"translations":rows}).to_string()),
    }
}

fn items() -> Vec<BatchItem> {
    vec![
        BatchItem {
            position: 3,
            line: "a\nb".into(),
        },
        BatchItem {
            position: 1,
            line: "quoted \"text\"".into(),
        },
    ]
}

async fn batch(
    service: &Arc<dyn TranslationService>,
    cancel: &CancellationToken,
) -> lingarr_core::error::Result<BTreeMap<i32, String>> {
    service
        .as_batch()
        .unwrap()
        .translate_batch(&items(), "en", "nl", cancel)
        .await
}

fn check_headers(request: &Request, provider: ProviderId, optional_key: bool) {
    assert_eq!(request.headers["accept"], "application/json");
    if request.method == "POST" {
        assert_eq!(request.headers["content-type"], "application/json");
    }
    match provider {
        ProviderId::Anthropic => {
            assert_eq!(request.headers["x-api-key"], "secret &?key");
            assert_eq!(request.headers["anthropic-version"], "2023-06-01");
            assert!(!request.headers.contains_key("authorization"));
        }
        ProviderId::Gemini => {
            assert_eq!(
                request.url.query_pairs().collect::<Vec<_>>(),
                vec![("key".into(), "secret &?key".into())]
            );
            assert!(!request.headers.contains_key("authorization"));
        }
        ProviderId::LocalAi if !optional_key => {
            assert!(!request.headers.contains_key("authorization"))
        }
        _ => assert_eq!(request.headers["authorization"], "Bearer secret &?key"),
    }
}

// 06 §Default request templates; §Prompt building; §Per-provider wire protocol.
#[tokio::test]
async fn every_default_per_line_body_is_exact_and_responses_keep_provider_whitespace_rules() {
    for (provider, chat) in CASES {
        let fixture = Fixture::new(provider, chat, &[]).await;
        fixture
            .answer(ResponseTemplate::new(200).set_body_json(line_response(
                provider,
                chat,
                "  vertaald\n",
            )))
            .await;
        let result = fixture.translate().await.unwrap();
        assert_eq!(
            result,
            if provider == ProviderId::DeepSeek {
                "vertaald"
            } else {
                "  vertaald\n"
            }
        );
        let requests = fixture.server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(request.url.path(), translate_path(provider, chat));
        check_headers(request, provider, true);
        // These expected bytes are independent of the implementation's template map.
        let expected = match (provider, chat) {
            (ProviderId::Anthropic, _) => {
                r#"{"model":"test-model","max_tokens":1024,"system":"From en to nl","messages":[{"role":"user","content":"Hello \"world\"\n{targetLanguage}"}]}"#
            }
            (ProviderId::Gemini, _) => {
                r#"{"systemInstruction":{"parts":[{"text":"From en to nl"}]},"contents":[{"parts":[{"text":"Hello \"world\"\n{targetLanguage}"}]}]}"#
            }
            (ProviderId::DeepSeek, _) => {
                r#"{"model":"test-model","messages":[{"role":"system","content":"From en to nl"},{"role":"user","content":"Hello \"world\"\n{targetLanguage}"}],"stream":false}"#
            }
            (ProviderId::LocalAi, false) => {
                r#"{"model":"test-model","prompt":"From en to nl\n\nHello \"world\"\n{targetLanguage}","stream":false}"#
            }
            _ => {
                r#"{"model":"test-model","messages":[{"role":"system","content":"From en to nl"},{"role":"user","content":"Hello \"world\"\n{targetLanguage}"}]}"#
            }
        };
        assert_eq!(request.body, expected.as_bytes(), "{provider} chat={chat}");
    }
}

// 06 §Prompt building: custom templates expose all six escaped placeholders.
#[tokio::test]
async fn every_provider_uses_custom_template_and_context_english_names() {
    let template = r#"{"m":"{model}","s":"{systemPrompt}","u":"{userMessage}","src":"{sourceLanguage}","tgt":"{targetLanguage}"}"#;
    for (provider, chat) in CASES {
        let fixture = Fixture::new(provider,chat,&[
            (template_key(provider,chat),template), (keys::LANGUAGE_CODE_FORMAT,"false"),
            (keys::AI_CONTEXT_PROMPT_ENABLED,"true"),
            (keys::AI_CONTEXT_PROMPT,"{sourceLanguage}>{targetLanguage}\n{contextBefore}\n{lineToTranslate}\n{contextAfter}\n{translatedBefore}"),
        ]).await;
        fixture
            .answer(ResponseTemplate::new(200).set_body_json(line_response(provider, chat, "ok")))
            .await;
        let mut request = TranslateRequest::new("a \"quote\"\n\\\t{sourceLanguage}", "en", "pt-BR");
        request.context_before = vec!["one".into(), "two".into()];
        request.context_after = vec!["after".into()];
        request.translated_before = vec!["translated".into()];
        fixture
            .service
            .translate(request, &CancellationToken::new())
            .await
            .unwrap();
        let requests = fixture.server.received_requests().await.unwrap();
        let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
        assert_eq!(
            body,
            json!({"m":"test-model","s":"From English to Portuguese (Brazil)","u":"English>Portuguese (Brazil)\none\ntwo\na \"quote\"\n\\\t{sourceLanguage}\nafter\ntranslated","src":"English","tgt":"Portuguese (Brazil)"})
        );
    }
}

// 06 §Prompt building: invalid JSON is a local error; disabled/empty context uses raw text.
#[tokio::test]
async fn invalid_templates_fail_without_http_and_context_requires_exact_true_and_nonempty_prompt() {
    for (provider, chat) in CASES {
        let fixture = Fixture::new(
            provider,
            chat,
            &[(template_key(provider, chat), "{invalid")],
        )
        .await;
        let error = fixture.translate().await.unwrap_err();
        assert!(matches!(error, LingarrError::Translation { .. }));
        assert!(error.to_string().contains("Invalid request template"));
        assert!(fixture.server.received_requests().await.unwrap().is_empty());
    }
    for (enabled, context) in [("True", "WRONG"), ("true", "")] {
        let fixture = Fixture::new(
            ProviderId::OpenAi,
            true,
            &[
                (keys::AI_CONTEXT_PROMPT_ENABLED, enabled),
                (keys::AI_CONTEXT_PROMPT, context),
            ],
        )
        .await;
        fixture
            .answer(ResponseTemplate::new(200).set_body_json(line_response(
                ProviderId::OpenAi,
                true,
                "ok",
            )))
            .await;
        fixture.translate().await.unwrap();
        let requests = fixture.server.received_requests().await.unwrap();
        let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
        assert_eq!(
            body["messages"][1]["content"],
            "Hello \"world\"\n{targetLanguage}"
        );
    }
}

// 06 §Structured batch protocol; per-provider batch payloads; Q18 token caps.
#[tokio::test]
async fn every_batch_protocol_has_expected_schema_and_merges_duplicate_positions() {
    for (provider, chat) in CASES {
        if provider == ProviderId::DeepSeek {
            continue;
        }
        let fixture = Fixture::new(
            provider,
            chat,
            &[
                (keys::AI_CONTEXT_PROMPT_ENABLED, "true"),
                (keys::AI_CONTEXT_PROMPT, "MUST NOT BE USED"),
            ],
        )
        .await;
        fixture
            .answer(ResponseTemplate::new(200).set_body_json(batch_response(provider, chat)))
            .await;
        assert_eq!(
            batch(&fixture.service, &CancellationToken::new())
                .await
                .unwrap(),
            BTreeMap::from([
                (1, "one".into()),
                (3, "first\nsecond".into()),
                (9, "".into())
            ])
        );
        let requests = fixture.server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        check_headers(&requests[0], provider, true);
        let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
        let item_schema = json!({"type":"object","properties":{"position":{"type":"integer"},"line":{"type":"string"}},"required":["position","line"]});
        let envelope = json!({"type":"object","properties":{"translations":{"type":"array","items":item_schema}},"required":["translations"]});
        let user = r#"[{"position":3,"line":"a\nb"},{"position":1,"line":"quoted \"text\""}]"#;
        let expected = match provider {
            ProviderId::Anthropic => {
                let mut schema = envelope;
                schema["properties"]["translations"]["description"] =
                    json!("Array of translated subtitle items with their positions");
                schema["properties"]["translations"]["items"]["properties"]["position"]["description"] =
                    json!("Position/index of the subtitle item");
                schema["properties"]["translations"]["items"]["properties"]["line"]["description"] =
                    json!("Translated subtitle text");
                let envelope = schema;
                json!({"model":"test-model","max_tokens":1024,"system":"From en to nl","tools":[{"name":"record_translation_batch","description":"Record batch translation results using well-structured JSON.","input_schema":envelope}],"tool_choice":{"type":"tool","name":"record_translation_batch"},"messages":[{"role":"user","content":user}]})
            }
            ProviderId::Gemini => {
                json!({"systemInstruction":{"parts":[{"text":"From en to nl"}]},"contents":[{"parts":[{"text":user}]}],"generationConfig":{"response_mime_type":"application/json","response_schema":{"type":"array","items":item_schema}}})
            }
            ProviderId::LocalAi if !chat => {
                json!({"model":"test-model","prompt":format!("From en to nl\n\nPlease return the response as a JSON array with objects containing 'position' and 'line' fields. Example: [{{\"position\": 1, \"line\": \"translated text\"}}]\n\n{user}"),"stream":false})
            }
            _ => {
                let mut schema = envelope;
                schema["additionalProperties"] = json!(false);
                schema["properties"]["translations"]["items"]["additionalProperties"] =
                    json!(false);
                let mut format = json!({"type":"json_schema","json_schema":{"name":"batch_translation_response","schema":schema}});
                if provider == ProviderId::LocalAi {
                    format["json_schema"]["strict"] = json!(true);
                    format["json_schema"]["schema"]["properties"]["translations"]["items"]["properties"]
                        ["position"]["description"] = json!("Position number of the subtitle item");
                    format["json_schema"]["schema"]["properties"]["translations"]["items"]["properties"]
                        ["line"]["description"] = json!("Translated subtitle text");
                }
                json!({"model":"test-model","messages":[{"role":"system","content":"From en to nl"},{"role":"user","content":user}],"response_format":format})
            }
        };
        assert_eq!(body, expected, "{provider}, chat={chat}");
    }
}

// 06 §Gemini: recover a truncated array only after a complete entry.
#[tokio::test]
async fn gemini_repairs_truncated_batch_but_rejects_unrepairable_json() {
    for (text, valid) in [
        (
            "  [{\"position\":3,\"line\":\"kept\"}, {\"position\":",
            true,
        ),
        ("[", false),
        ("not json", false),
        ("[{\"position\":1,\"line\":]", false),
    ] {
        let fixture = Fixture::new(ProviderId::Gemini, true, &[]).await;
        fixture
            .answer(ResponseTemplate::new(200).set_body_json(line_response(
                ProviderId::Gemini,
                true,
                text,
            )))
            .await;
        let result = batch(&fixture.service, &CancellationToken::new()).await;
        if valid {
            assert_eq!(result.unwrap(), BTreeMap::from([(3, "kept".into())]));
        } else {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("Invalid batch JSON")
            );
        }
    }
}

// 06 §LocalAI: any structured failure falls back; plain output has case-insensitive keys.
#[tokio::test]
async fn localai_structured_falls_back_after_http_or_parse_failure() {
    for status in [200, 400, 429, 503] {
        let fixture = Fixture::new(ProviderId::LocalAi, true, &[]).await;
        Mock::given(method("POST")).respond_with(move |request: &Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            if body.get("response_format").is_some() {
                ResponseTemplate::new(status).set_body_json(json!({"choices":[]}))
            } else {
                ResponseTemplate::new(200).set_body_json(line_response(ProviderId::LocalAi,true,"```json\n[{\"POSITION\":1,\"LINE\":\"one\"},{\"Position\":1,\"Line\":\"two\"}]\n```"))
            }
        }).expect(2).mount(&fixture.server).await;
        assert_eq!(
            batch(&fixture.service, &CancellationToken::new())
                .await
                .unwrap(),
            BTreeMap::from([(1, "one\ntwo".into())])
        );
        let requests = fixture.server.received_requests().await.unwrap();
        let first: Value = serde_json::from_slice(&requests[0].body).unwrap();
        let mut expected = first;
        expected.as_object_mut().unwrap().remove("response_format");
        assert_eq!(
            serde_json::from_slice::<Value>(&requests[1].body).unwrap(),
            expected
        );
    }
}

// 06 §Model discovery: all remote protocols, empty/malformed responses and HTTP failures.
#[tokio::test]
async fn models_are_provider_specific_and_always_return_options_or_message() {
    for provider in ProviderId::ALL {
        let fixture = Fixture::new(provider, true, &[]).await;
        if provider == ProviderId::LocalAi {
            let result = fixture.service.models().await.unwrap();
            assert!(result.options.is_empty());
            assert!(result.message.is_some());
            assert!(fixture.server.received_requests().await.unwrap().is_empty());
            continue;
        }
        let valid = if provider == ProviderId::Gemini {
            json!({"models":[{"name":"models/ignored","supportedGenerationMethods":["embedContent"]},{"name":"models/m1","supportedGenerationMethods":["generateContent"]},{"name":"models/m2","supportedGenerationMethods":["generateMessage"]},{"name":"models/m3","supportedGenerationMethods":["generateText"]}]})
        } else {
            json!({"data":[{"id":"m1"},{"id":"m2"},{"id":"m3"}]})
        };
        for (status, body, success) in [
            (200, valid, true),
            (200, json!({"data":[],"models":[]}), false),
            (200, json!({"unexpected":true}), false),
            (200, json!("not the expected object"), false),
            (502, json!({"error":"unavailable"}), false),
        ] {
            fixture.server.reset().await;
            Mock::given(method("GET"))
                .and(path("/models"))
                .respond_with(ResponseTemplate::new(status).set_body_json(body))
                .expect(1)
                .mount(&fixture.server)
                .await;
            let result = fixture.service.models().await.unwrap();
            if success {
                assert_eq!(
                    result
                        .options
                        .iter()
                        .map(|m| m.value.as_str())
                        .collect::<Vec<_>>(),
                    vec!["m1", "m2", "m3"]
                );
                assert_eq!(
                    result.options[0].label,
                    if provider == ProviderId::Gemini {
                        "models/m1"
                    } else {
                        "m1"
                    }
                );
                assert!(result.message.is_none());
            } else {
                assert!(result.options.is_empty());
                assert!(result.message.is_some());
                if status == 502 {
                    assert_eq!(
                        result.message.unwrap(),
                        "Failed to fetch models. Status: 502"
                    );
                }
            }
            let requests = fixture.server.received_requests().await.unwrap();
            check_headers(&requests[0], provider, true);
        }
        fixture.server.reset().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_string("<html>invalid</html>"))
            .mount(&fixture.server)
            .await;
        assert!(fixture.service.models().await.unwrap().message.is_some());
    }
}

// 06 §Error classes; §Model discovery: missing configuration is user-visible, not a constructor failure.
#[tokio::test]
async fn lazy_configuration_errors_and_discovery_messages_are_verbatim() {
    let store = Arc::new(InMemorySettingsStore::new());
    let factory = ProviderFactory::new(store.clone(), Arc::new(FakeLanguageCatalog));
    let expected = [
        (
            ProviderId::OpenAi,
            "OpenAI API key or model is not configured.",
            "OpenAI API key is not configured.",
        ),
        (
            ProviderId::Anthropic,
            "Anthropic API key, model or version is not configured.",
            "Anthropic API key is not configured.",
        ),
        (
            ProviderId::Gemini,
            "Gemini API key or model is not configured.",
            "Gemini API key is not configured.",
        ),
        (
            ProviderId::DeepSeek,
            "DeepSeek API key or model is not configured.",
            "DeepSeek API key is not configured.",
        ),
        (
            ProviderId::LocalAi,
            "Local AI service requires both endpoint address and model name to be configured in settings.",
            "Local AI model discovery is not supported.",
        ),
    ];
    for (provider, translation_message, models_message) in expected {
        let service = factory.create(provider);
        assert_eq!(service.model_name().await.unwrap(), None);
        let error = service
            .translate(
                TranslateRequest::new("x", "en", "nl"),
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(matches!(error, LingarrError::ConfigurationMissing(_)));
        assert_eq!(error.to_string(), translation_message);
        assert_eq!(
            service.models().await.unwrap().message.as_deref(),
            Some(models_message)
        );
    }
    store
        .set_encrypted(keys::ANTHROPIC_API_KEY, "present")
        .await
        .unwrap();
    assert_eq!(
        factory
            .create(ProviderId::Anthropic)
            .models()
            .await
            .unwrap()
            .message
            .as_deref(),
        Some("Anthropic version is not configured.")
    );
}

// 06 §Retry policy: only 429/503, max_retries counts attempts; Q16 includes DeepSeek.
#[tokio::test]
async fn retry_status_matrix_per_line() {
    for (provider, chat) in CASES {
        for status in [400, 401, 429, 500, 503] {
            let fixture = Fixture::new(provider, chat, &[(keys::MAX_RETRIES, "3")]).await;
            fixture
                .answer(ResponseTemplate::new(status).set_body_string("specific error body"))
                .await;
            let error = fixture.translate().await.unwrap_err();
            let message = error.to_string();
            assert!(matches!(error, LingarrError::Translation { .. }));
            assert!(message.contains(&status.to_string()), "{message}");
            assert!(message.contains("specific error body"));
            let retryable = if provider == ProviderId::LocalAi {
                chat
            } else {
                status == 429 || status == 503
            };
            assert_eq!(
                fixture.server.received_requests().await.unwrap().len(),
                if retryable { 3 } else { 1 },
                "{provider} chat={chat} status={status}"
            );
            assert_eq!(message.contains("Retry limit reached after"), retryable);
        }
    }
}

// 06 §Retry policy: actual delays grow by multiplier, then successful parsing ends retries.
#[tokio::test]
async fn retries_429_then_503_with_growing_delays() {
    let fixture = Fixture::new(
        ProviderId::OpenAi,
        true,
        &[
            (keys::MAX_RETRIES, "3"),
            (keys::RETRY_DELAY, "1"),
            (keys::RETRY_DELAY_MULTIPLIER, "2"),
        ],
    )
    .await;
    let times = Arc::new(Mutex::new(Vec::new()));
    let captured = times.clone();
    Mock::given(method("POST"))
        .respond_with(move |_: &Request| {
            let mut times = captured.lock().unwrap();
            times.push(Instant::now());
            match times.len() {
                1 => ResponseTemplate::new(429).set_body_string("rate limited"),
                2 => ResponseTemplate::new(503).set_body_string("busy"),
                _ => ResponseTemplate::new(200).set_body_json(line_response(
                    ProviderId::OpenAi,
                    true,
                    "success",
                )),
            }
        })
        .expect(3)
        .mount(&fixture.server)
        .await;
    assert_eq!(fixture.translate().await.unwrap(), "success");
    let times = times.lock().unwrap();
    assert!(times[1].duration_since(times[0]) >= Duration::from_millis(950));
    assert!(times[2].duration_since(times[1]) >= Duration::from_millis(1950));
}

// 06 §Retry policy: batch retries only HTTP 429/503, even for LocalAI.
#[tokio::test]
async fn batch_retries_only_shared_statuses() {
    for (provider, chat) in CASES {
        if provider == ProviderId::DeepSeek {
            continue;
        }
        for status in [400, 429, 503] {
            let fixture = Fixture::new(provider, chat, &[(keys::MAX_RETRIES, "2")]).await;
            fixture
                .answer(ResponseTemplate::new(status).set_body_string("batch error"))
                .await;
            let message = batch(&fixture.service, &CancellationToken::new())
                .await
                .unwrap_err()
                .to_string();
            assert!(message.contains(&status.to_string()));
            assert!(message.contains("batch error"));
            let attempts = if status == 400 { 1 } else { 2 };
            let fallback = if provider == ProviderId::LocalAi && chat {
                2
            } else {
                1
            };
            assert_eq!(
                fixture.server.received_requests().await.unwrap().len(),
                attempts * fallback
            );
            assert_eq!(message.contains("Retry limit reached after"), status != 400);
        }
    }
}

// 06 §Per-provider wire protocol: malformed/empty responses; LocalAI chat retries them.
#[tokio::test]
async fn response_failures_are_validated_and_localai_chat_retries() {
    for (provider, chat) in CASES {
        for body in [
            json!({"choices":[],"content":[],"candidates":[],"stop_reason":"max_tokens"})
                .to_string(),
            "not-json".into(),
        ] {
            let fixture = Fixture::new(provider, chat, &[(keys::MAX_RETRIES, "2")]).await;
            fixture
                .answer(ResponseTemplate::new(200).set_body_string(body.clone()))
                .await;
            let error = fixture.translate().await.unwrap_err().to_string();
            assert!(error.contains("200"));
            assert!(error.contains(&body));
            assert_eq!(
                fixture.server.received_requests().await.unwrap().len(),
                if provider == ProviderId::LocalAi && chat {
                    2
                } else {
                    1
                }
            );
            if body != "not-json" {
                assert_eq!(
                    error.contains("; stop_reason:"),
                    provider == ProviderId::Anthropic,
                    "{error}"
                );
            }
            if provider == ProviderId::Anthropic && body != "not-json" {
                assert!(error.contains("stop_reason: \"max_tokens\""));
            }
            if provider == ProviderId::LocalAi && chat {
                assert!(
                    error.contains("Retry limit reached after invalid response:"),
                    "{error}"
                );
            }
        }
    }
    for (provider, chat) in [
        (ProviderId::DeepSeek, true),
        (ProviderId::LocalAi, true),
        (ProviderId::LocalAi, false),
    ] {
        let fixture = Fixture::new(provider, chat, &[(keys::MAX_RETRIES, "2")]).await;
        fixture
            .answer(ResponseTemplate::new(200).set_body_json(line_response(provider, chat, "")))
            .await;
        assert!(fixture.translate().await.is_err());
        assert_eq!(
            fixture.server.received_requests().await.unwrap().len(),
            if provider == ProviderId::LocalAi && chat {
                2
            } else {
                1
            }
        );
    }
    // The original Gemini per-line call returns `Text ?? ""`; only missing parts fail.
    let fixture = Fixture::new(ProviderId::Gemini, true, &[]).await;
    fixture
        .answer(ResponseTemplate::new(200).set_body_json(line_response(
            ProviderId::Gemini,
            true,
            "",
        )))
        .await;
    assert_eq!(fixture.translate().await.unwrap(), "");
}

// 06 §Retry policy: cancellation interrupts waits and in-flight requests, including batch fallback.
#[tokio::test]
async fn cancellation_is_prompt_during_waits_and_requests() {
    for provider in ProviderId::ALL {
        for waiting in [false, true] {
            for is_batch in [false, true] {
                if is_batch && provider == ProviderId::DeepSeek {
                    continue;
                }
                let fixture = Fixture::new(provider, true, &[(keys::RETRY_DELAY, "30")]).await;
                let response = if waiting {
                    ResponseTemplate::new(429)
                } else {
                    ResponseTemplate::new(200).set_delay(Duration::from_secs(30))
                };
                fixture.answer(response).await;
                let cancel = CancellationToken::new();
                let cancel_task = cancel.clone();
                let service = fixture.service.clone();
                let task = tokio::spawn(async move {
                    if is_batch {
                        batch(&service, &cancel_task).await.map(|_| ())
                    } else {
                        service
                            .translate(TranslateRequest::new("x", "en", "nl"), &cancel_task)
                            .await
                            .map(|_| ())
                    }
                });
                let expected = if waiting && is_batch && provider == ProviderId::LocalAi {
                    2
                } else {
                    1
                };
                tokio::time::timeout(Duration::from_secs(2), async {
                    while fixture.server.received_requests().await.unwrap().len() < expected {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                })
                .await
                .unwrap();
                tokio::time::sleep(Duration::from_millis(10)).await;
                cancel.cancel();
                let result = tokio::time::timeout(Duration::from_millis(200), task)
                    .await
                    .unwrap()
                    .unwrap();
                assert!(result.unwrap_err().is_cancelled());
                assert_eq!(
                    fixture.server.received_requests().await.unwrap().len(),
                    expected
                );
            }
        }
    }
}

// 06 §Common abstraction: per-job snapshots and first translation's language replacements.
#[tokio::test]
async fn settings_and_languages_are_frozen_and_factory_instances_are_isolated() {
    for (provider, chat) in CASES {
        let fixture = Fixture::new(provider, chat, &[]).await;
        fixture
            .answer(ResponseTemplate::new(200).set_body_json(line_response(provider, chat, "ok")))
            .await;
        // Construction is lazy: edits before first use must be visible.
        let (model_key, api_key) = provider_keys(provider);
        fixture.store.set(model_key, "first-model").await.unwrap();
        assert_eq!(
            fixture.service.model_name().await.unwrap().as_deref(),
            Some("first-model")
        );
        fixture.store.set(model_key, "changed-model").await.unwrap();
        fixture
            .store
            .set_encrypted(api_key, "changed-key")
            .await
            .unwrap();
        fixture
            .store
            .set(keys::AI_PROMPT, "changed prompt")
            .await
            .unwrap();
        fixture
            .store
            .set(keys::LANGUAGE_CODE_FORMAT, "false")
            .await
            .unwrap();
        // Model lookup did not have a language pair: the first translation supplies it.
        fixture
            .service
            .translate(
                TranslateRequest::new("first", "en", "nl"),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        fixture
            .service
            .translate(
                TranslateRequest::new("second", "fr", "de"),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        let requests = fixture.server.received_requests().await.unwrap();
        for request in &requests {
            let body = String::from_utf8(request.body.clone()).unwrap();
            assert!(body.contains("From en to nl"));
            assert!(!body.contains("changed prompt"));
            assert!(!body.contains("changed-model"));
            check_headers(request, provider, true);
        }
        let next = factory(&fixture.store, &fixture.server).create(provider);
        assert!(!Arc::ptr_eq(&next, &fixture.service));
        assert_eq!(
            next.model_name().await.unwrap().as_deref(),
            Some("changed-model")
        );
        assert_eq!(fixture.service.provider(), provider);
        assert_eq!(
            fixture.service.as_batch().is_some(),
            provider != ProviderId::DeepSeek
        );
    }
}

// 05 §8 “Language pair for a service”: exact passthrough vs OpenAI supported-list tiers.
#[test]
fn language_pairs_use_the_catalog_and_openai_list() {
    let factory = ProviderFactory::new(
        Arc::new(InMemorySettingsStore::new()),
        Arc::new(FakeLanguageCatalog),
    );
    for provider in ProviderId::ALL {
        let service = factory.create(provider);
        assert!(service.language_pair("xx", "nl").is_none());
        assert!(service.language_pair("en", "xx").is_none());
        let pair = service.language_pair("en", "nl").unwrap();
        assert_eq!(
            (pair.source.as_str(), pair.target.as_str(), pair.tier),
            ("en", "nl", MatchTier::Exact)
        );
        if provider != ProviderId::OpenAi {
            let pair = service.language_pair("ENG", "pt-BR").unwrap();
            assert_eq!(
                (pair.source.as_str(), pair.target.as_str(), pair.tier),
                ("ENG", "pt-BR", MatchTier::Exact)
            );
            assert!(service.language_pair("en", "en").is_some());
        } else {
            assert!(service.language_pair("en", "en").is_none());
            assert_eq!(
                service.language_pair("eng", "nl").unwrap().tier,
                MatchTier::AliasEquivalent
            );
            let pair = service.language_pair("en", "pt-BR").unwrap();
            assert_eq!(
                (pair.target.as_str(), pair.tier),
                ("pt-BR", MatchTier::Exact)
            );
            assert_eq!(
                service.language_pair("en", "pt").unwrap().tier,
                MatchTier::NeutralEquivalent
            );
            let pair = service.language_pair("zh-TW", "nl").unwrap();
            assert_eq!(
                (pair.source.as_str(), pair.tier),
                ("zh", MatchTier::NeutralEquivalent)
            );
        }
    }
}

// 06 §LocalAI: optional Bearer key; endpoint suffix detection tolerates casing and slashes.
#[tokio::test]
async fn localai_api_key_is_optional_in_both_modes() {
    for chat in [true, false] {
        let fixture =
            Fixture::new(ProviderId::LocalAi, chat, &[(keys::LOCAL_AI_API_KEY, "")]).await;
        fixture
            .answer(ResponseTemplate::new(200).set_body_json(line_response(
                ProviderId::LocalAi,
                chat,
                "ok",
            )))
            .await;
        assert_eq!(fixture.translate().await.unwrap(), "ok");
        let requests = fixture.server.received_requests().await.unwrap();
        check_headers(&requests[0], ProviderId::LocalAi, false);
    }
}

// 06 §Default request templates: exact six public defaults, keyed for the future API.
#[test]
fn public_defaults_cover_all_template_settings() {
    let defaults = templates::default_templates();
    assert_eq!(defaults.len(), 6);
    for (provider, chat) in CASES {
        let template = &defaults[template_key(provider, chat)];
        assert!(serde_json::from_str::<Value>(template).is_ok());
    }
    assert_eq!(
        defaults[keys::OPENAI_REQUEST_TEMPLATE],
        templates::OPENAI_REQUEST_TEMPLATE
    );
    assert_eq!(
        defaults[keys::LOCAL_AI_CHAT_REQUEST_TEMPLATE],
        templates::LOCAL_AI_CHAT_REQUEST_TEMPLATE
    );
    assert_eq!(
        defaults[keys::LOCAL_AI_GENERATE_REQUEST_TEMPLATE],
        templates::LOCAL_AI_GENERATE_REQUEST_TEMPLATE
    );
    assert_eq!(
        defaults[keys::DEEPSEEK_REQUEST_TEMPLATE],
        templates::DEEPSEEK_REQUEST_TEMPLATE
    );
    assert_eq!(
        defaults[keys::ANTHROPIC_REQUEST_TEMPLATE],
        templates::ANTHROPIC_REQUEST_TEMPLATE
    );
    assert_eq!(
        defaults[keys::GEMINI_REQUEST_TEMPLATE],
        templates::GEMINI_REQUEST_TEMPLATE
    );
}

// 06 §Retry policy; Q16: request_timeout is in minutes for every provider. LocalAI
// retries client timeouts in both per-line modes; batch and other providers do not.
#[tokio::test]
async fn configured_timeout_applies_and_network_retry_rules_are_distinct() {
    for (provider, chat) in CASES {
        for is_batch in [false, true] {
            if provider == ProviderId::DeepSeek && is_batch {
                continue;
            }
            let fixture = Fixture::new(
                provider,
                chat,
                &[(keys::REQUEST_TIMEOUT, "1"), (keys::MAX_RETRIES, "2")],
            )
            .await;
            fixture
                .answer(ResponseTemplate::new(200).set_delay(Duration::from_secs(600)))
                .await;
            let service = fixture.service.clone();
            let task = tokio::spawn(async move {
                if is_batch {
                    batch(&service, &CancellationToken::new()).await.map(|_| ())
                } else {
                    service
                        .translate(
                            TranslateRequest::new("x", "en", "nl"),
                            &CancellationToken::new(),
                        )
                        .await
                        .map(|_| ())
                }
            });
            // Let the first request reach wiremock using the real clock, then move only
            // Tokio's clock. There are no actual minute-long waits in this test.
            tokio::time::timeout(Duration::from_secs(2), async {
                while fixture.server.received_requests().await.unwrap().is_empty() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
            tokio::time::pause();
            tokio::time::advance(Duration::from_secs(59)).await;
            assert!(
                !task.is_finished(),
                "{provider}: timeout fired before one minute"
            );
            // LocalAI per-line has 2 timed-out attempts; chat batch tries structured and
            // plain once. Other providers end on the first client timeout.
            let expected = if provider == ProviderId::LocalAi && (!is_batch || chat) {
                2
            } else {
                1
            };
            tokio::time::advance(Duration::from_secs(2)).await;
            tokio::time::resume();
            if expected == 2 {
                // Keep real I/O running until the retry/fallback has reached wiremock;
                // advancing an idle clock can otherwise time out an unsent request.
                tokio::time::timeout(Duration::from_secs(2), async {
                    while fixture.server.received_requests().await.unwrap().len() < 2 {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                })
                .await
                .unwrap();
                tokio::time::pause();
                tokio::time::advance(Duration::from_secs(61)).await;
                tokio::time::resume();
            }
            let result = tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap();
            let error = result.unwrap_err().to_string();
            assert!(error.contains("HTTP request failed"), "{error}");
            assert_eq!(
                error.contains("Retry limit reached"),
                provider == ProviderId::LocalAi && !is_batch
            );
            assert!(!error.contains("secret"));
            assert!(!error.contains("http://"));
            assert_eq!(
                fixture.server.received_requests().await.unwrap().len(),
                expected,
                "{provider} chat={chat} batch={is_batch}"
            );
        }
    }
}

// 06 §Model discovery; Q19: connection errors return messages without URLs/API keys.
#[tokio::test]
async fn discovery_network_errors_do_not_retain_secret_urls() {
    // This invalid local URL fails in reqwest before making any network request.
    for provider in ProviderId::ALL {
        if provider == ProviderId::LocalAi {
            continue;
        }
        let store = Arc::new(InMemorySettingsStore::new().with(&[
            (provider_keys(provider).1, "secret-api-key"),
            (keys::ANTHROPIC_VERSION, "2023-06-01"),
        ]));
        let factory = ProviderFactory::new(store, Arc::new(FakeLanguageCatalog))
            .with_base_url(provider, "http://[invalid");
        let response = factory.create(provider).models().await.unwrap();
        assert!(response.options.is_empty());
        let message = response.message.unwrap();
        assert!(!message.contains("secret-api-key"));
        assert!(!message.contains("http://"));
    }
}

// 06 §Retry policy: zero/negative attempt settings still perform exactly one attempt.
#[tokio::test]
async fn attempt_count_is_at_least_one_and_precancelled_calls_make_no_request() {
    for attempts in ["0", "-2"] {
        let fixture =
            Fixture::new(ProviderId::OpenAi, true, &[(keys::MAX_RETRIES, attempts)]).await;
        fixture
            .answer(ResponseTemplate::new(503).set_body_string("one attempt"))
            .await;
        assert!(
            fixture
                .translate()
                .await
                .unwrap_err()
                .to_string()
                .contains("Retry limit reached after 503")
        );
        assert_eq!(fixture.server.received_requests().await.unwrap().len(), 1);
    }
    for provider in ProviderId::ALL {
        let fixture = Fixture::new(provider, true, &[]).await;
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(
            fixture
                .service
                .translate(TranslateRequest::new("x", "en", "nl"), &cancel)
                .await
                .unwrap_err()
                .is_cancelled()
        );
        if provider != ProviderId::DeepSeek {
            assert!(
                batch(&fixture.service, &cancel)
                    .await
                    .unwrap_err()
                    .is_cancelled()
            );
        }
        assert!(fixture.server.received_requests().await.unwrap().is_empty());
    }
}

// 06 §Structured batch protocol; §Anthropic: malformed entries/missing tool blocks fail.
#[tokio::test]
async fn invalid_batches_fail_without_silently_losing_positions() {
    for (provider, chat) in CASES {
        if provider == ProviderId::DeepSeek {
            continue;
        }
        for rows in [
            json!([{"position":1}]),
            json!([{"position":"bad","line":"x"}]),
            json!({"position":1,"line":"x"}),
        ] {
            let fixture = Fixture::new(provider, chat, &[]).await;
            let response = match provider {
                ProviderId::Anthropic => {
                    json!({"content":[{"type":"tool_use","input":{"translations":rows}}]})
                }
                ProviderId::Gemini => line_response(provider, chat, &rows.to_string()),
                ProviderId::LocalAi if !chat => line_response(provider, chat, &rows.to_string()),
                _ => line_response(provider, chat, &json!({"translations":rows}).to_string()),
            };
            fixture
                .answer(ResponseTemplate::new(200).set_body_json(response))
                .await;
            assert!(
                batch(&fixture.service, &CancellationToken::new())
                    .await
                    .is_err()
            );
            let requests = fixture.server.received_requests().await.unwrap();
            assert_eq!(
                requests.len(),
                if provider == ProviderId::LocalAi && chat {
                    2
                } else {
                    1
                }
            );
        }
    }
    let fixture = Fixture::new(ProviderId::Anthropic, true, &[]).await;
    fixture
        .answer(ResponseTemplate::new(200).set_body_json(
            json!({"content":[{"type":"text","text":"no tool"}],"stop_reason":"max_tokens"}),
        ))
        .await;
    let error = batch(&fixture.service, &CancellationToken::new())
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("Missing tool_use translations"));
    assert!(error.contains("max_tokens"));
}
