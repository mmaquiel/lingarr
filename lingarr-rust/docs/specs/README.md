# Lingarr → Rust: Use-Case Specification

Purpose: a language-neutral description of everything Lingarr does, so an agent can re-implement it in Rust without reading the original source. Documents are ordered **top-down: UI → API → real-time → jobs → domain logic → providers → data**.

**Status (2026-10-19):** specs **01–08 now describe the Rust implementation that was built** (`crates/`), each FIX/ACCEPT/removed item citing its 09 id. Sentences that still mention the original (C#/Vue) behaviour do so as reference; the original source is **not** the behavioural truth any more. 09–10 are the decision log and execution plan.

## Scope decisions (from the product owner)

| In scope | Out of scope |
|---|---|
| Web UI, rebuilt as a Leptos app with the same use cases (01; the Vue SPA is reference only — 09 decision 13) | Telemetry in every form (setting, job, endpoint, onboarding step, settings page, payload) |
| Radarr/Sonarr integration (sync, webhooks, images) | Non-AI translation providers: DeepL, LibreTranslate, Google, Bing, Microsoft, Yandex |
| **AI translation providers only**: OpenAI, Anthropic, Gemini, DeepSeek, OpenAI-compatible/“LocalAI” (incl. Ollama) | Hangfire dashboard / Swagger (dev-only tooling) |
| Auth (cookie sessions + API key), onboarding | Any implementation detail specific to .NET (EF, DI, Hangfire, SignalR classes, etc.) |
| Subtitle parsing/writing (SRT, SSA/ASS), embedded MKV extraction | The removed “max concurrent requests” feature (translation is strictly sequential) |

Deliberate removals imply these spec changes (all flagged where they occur):
- `service_type` allowed values: `openai`, `anthropic`, `gemini`, `deepseek`, `localai`.
- The seeded default of `service_type` was `libretranslate`; **the new default is `["openai"]`** (09 decision 1). Removed provider ids are dropped when parsing (09 decision 9). Change the SPA and backend fallbacks accordingly.
- The real-time channel is **SSE** (`/api/events`), not SignalR (09 decision 2, doc 03).
- The Rust app starts with its **own migration history** based on the current data model; databases and encrypted values from the original app are not imported (09 decisions 5 and 12).

- The UI is a **Leptos** app replacing the Vue SPA (09 decision 13); language data comes from **ICU4X** (decision 4).

All decisions and their status are in [09 §Decision log](09-quirks-and-open-decisions.md#decision-log). None are open.
- Drop settings: `telemetry_*`, `libretranslate_*`, `deepl_api_key`. Drop env vars `TELEMETRY_ENABLED`, `LIBRE_TRANSLATE_*`, `DEEPL_API_KEY`.
- Statistics column `translations_by_model_json` existed only to feed telemetry: optional.
- Update check (`GET /api/version`) is **not** telemetry; it is kept (see 02-http-api).

## Documents

1. [01-frontend-use-cases.md](01-frontend-use-cases.md) – every screen and user action, UC-numbered.
2. [02-http-api.md](02-http-api.md) – complete REST contract (paths, bodies, status codes, auth).
3. [03-realtime.md](03-realtime.md) – push channels (SSE event stream, SSE log stream) and event payloads.
4. [04-background-jobs.md](04-background-jobs.md) – queues, recurring jobs, webhooks, startup/recovery.
5. [05-domain-logic.md](05-domain-logic.md) – media sync, subtitle discovery, translation pipeline, subtitle formats, language matching, path mapping.
6. [06-ai-providers.md](06-ai-providers.md) – per-provider wire protocols, prompts, templates, retries, batch mode.
7. [07-data-model.md](07-data-model.md) – tables, relations, settings catalogue (keys, defaults, encryption), migration/DB rules.
8. [08-runtime-config.md](08-runtime-config.md) – env vars, startup sequence, auth mechanics, logging, deployment.
9. [09-quirks-and-open-decisions.md](09-quirks-and-open-decisions.md) – existing bugs/inconsistencies and decisions the implementer must make.
10. [10-execution-plan.md](10-execution-plan.md) – multi-agent execution plan (Herdr, Codex/Claude, waves, dependency budget, Leptos UI).

## Conventions

- JSON property names are **camelCase** in all REST/real-time payloads; nulls are omitted from REST responses; enums serialize as **strings** (`"InProgress"`). Requests accept camelCase names plus PascalCase aliases (the original matched any casing; 09 Q44).
- Timestamps: UTC, ISO-8601.
- “Setting” = a row in the key/value `settings` table; all values are strings (`"true"`/`"false"`, numbers as text, JSON as text).
- Original source for cross-checking during the migration only: `Lingarr.Server/**`, `Lingarr.Core/**`, `Lingarr.Migrations/**`, `Lingarr.Client/src/**`, tests in `Lingarr.Server.Tests/**`. After Wave 3 the Rust code and these specs are the source of truth.
- Acceptance reference: the existing unit tests were ported as the Rust test suite (subtitle parsing/writing, CreateFilePath, language codes, media-subtitle processor, MKV extraction, startup env mapping, include/threshold logic, LocalAI/Gemini providers); tests cite the spec section or Q id they cover.
