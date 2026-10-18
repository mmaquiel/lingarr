# w1-providers: the five AI translation providers

Agent kind: codex      Crate you own: `crates/providers` (package `lingarr-providers`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/w1-providers`) with conventional-commit messages. Don't push.

## Read first
- `docs/specs/06-ai-providers.md` (whole)
- `docs/specs/05-domain-logic.md` §8 "Language pair for a service" (the pair rules; you call `LanguageCatalog::best_match`)
- `docs/specs/07-data-model.md` §Settings catalogue (provider keys, request templates, retry settings)
- `docs/specs/09-quirks-and-open-decisions.md` decisions 9, 10 and Q16, Q18, Q19, Q24
- `crates/core` (merged): `translation` (`TranslationService`, `BatchTranslationService`, `TranslationServiceFactory`, `TranslateRequest`, `LanguagePair`), `settings` (`SettingsStore`, keys, `ProviderId`), `languages` (`LanguageCatalog`, `FakeLanguageCatalog`), `error`
- `crates/types`: `ModelsResponse` and request-template payloads
- Reference: `../Lingarr.Server/Services/Translation/**` (OpenAI, Anthropic, Gemini, DeepSeek, LocalAI, base classes, retry), `../Lingarr.Server/Statics/ai_languages.json`

## Implement
1. **Shared machinery**: settings snapshot read once per instance on first use (06 §Common abstraction: lazily initialised, thread-safe, language replacements fixed by the first call); prompt building (06 §Prompt building, incl. context mode and English names via `LanguageCatalog`); request-template rendering with JSON-string escaping and parse check; retry policy (06 §Retry policy; cancellation aborts waits and requests); HTTP client with `request_timeout`; structured batch protocol (merge same positions).
2. **Providers** (06 §Per-provider wire protocol), each implementing `TranslationService`, the batch ones also `BatchTranslationService`: OpenAI (supported-language list from `ai_languages.json` → embed the file with `include_str!` from `crates/providers/data/ai_languages.json`, copied from `../Lingarr.Server/Statics/`), Anthropic, Gemini (key in query per Q19, never logged), DeepSeek (no batch; shared retry and timeout per Q16), LocalAI (chat vs generate endpoint detection, its broader retry rules).
3. **Model discovery** per provider (06 §Model discovery; returns `ModelsResponse` with `message` when empty or failing, never an error page).
4. **Default request templates** (06 §Default request templates) as public constants, used when the setting is empty and by `/api/requesttemplate/defaults` later.
5. **Factory**: `ProviderFactory` implementing `TranslationServiceFactory` (one instance per job; unknown ids skipped with a warning by the caller; constructor never fails, errors surface on first use).
6. Errors: `LingarrError::Translation` with status and body in the message; missing configuration → `LingarrError::ConfigurationMissing` with the message shown verbatim to users (06 §Error classes).

Dependencies (workspace versions only): `lingarr-core`, `lingarr-types`, `reqwest`, `serde`, `serde_json`, `tokio`, `tokio-util`, `futures`, `thiserror`, `tracing`; dev: `wiremock`. Ask in the report if something else is unavoidable.

## Quirks
- Q16: DeepSeek uses the shared retry policy and `request_timeout`; LocalAI keeps its broader retry rules.
- Q18: Anthropic/Gemini batch `max_tokens` stays 1024 with `// TODO(Q18): make configurable`.
- Q19: never log full request URLs (Gemini key, query strings).
- Decision 9: removed provider ids are not constructible (the factory only knows the five).

## Tests required (wiremock; no real network)
- Per provider: per-line request body exactly as the default template renders it (and with a custom template), response parsing, batch request + response merge, model listing (success, empty, failure → message), error text includes status and body.
- Retry: 429/503 retried with growing delays (use small settings values), other statuses not retried (except LocalAI), exhaustion message, cancellation during a wait returns promptly.
- Prompt building: codes vs English names, context prompt substitutions, JSON escaping of quotes/newlines in the user text, invalid template → error.
- Language pair: any-language providers vs OpenAI list matching with tiers.
- Each test cites its spec (`// 06 §Retry policy`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, other crates, `docs/`, other `migration/` files.
- Don't run podman. No real API calls.

## Done when
- `./ci.sh --quick -p lingarr-providers` passes.
- Report `migration/reports/w1-providers.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
