# Rust feature parity with Lingarr .NET

Assessed 2026-12-24 on `rust-migration` at `632ee37`, including the working-tree Radarr and Sonarr refresh changes in both implementations. Telemetry is excluded by request. Rust-only features do not count against parity.

## Verdict

The retained application workflows have Rust implementations. The main obstacle to switching an existing installation is state transfer. Rust starts with a fresh database and requires new credentials. Six translation services and MySQL/MariaDB are also absent by design. A user of those features cannot switch transparently. For a fresh SQLite or PostgreSQL installation using the five retained providers, I found two localized gaps in language management and webhook responses. The embedded ASS import flow passed an end-to-end file test.

## What remains

| Priority | Finding | Work and acceptance criterion |
| --- | --- | --- |
| Fix | Users cannot remove a saved language outside the Rust picker from the Services page. I saved Norwegian Bokmål (`nb`) through the API and read it back, while the 164 picker entries excluded it. Code inspection shows Vue provides a remove button per selection. Leptos displays the saved names as text and binds removal only to checkboxes in the returned list. | Provide a remove action for every saved source and target, independent of catalogue membership. Seed `nb` and `sv`, remove `nb`, reload and confirm only `sv` remains. This preserves the agreed picker size. [Vue](../../../Lingarr.Client/src/components/features/settings/LanguageSelect.vue) · [Leptos](../../crates/web/src/pages/settings/services.rs) |

### Resolved after the assessment

- Both webhook endpoints now use the enqueue result to distinguish queued and ignored events. The HTTP regression test checks response bodies and queue counts for `Test`, missing event type, `Rename` and `Download`. [Handlers](../../crates/server/src/api/webhook.rs) · [Regression test](../../crates/server/src/api/runtime_tests.rs)
- The migration specs describe import refresh, content translation lookup and the webhook response contract. [HTTP API](../../docs/specs/02-http-api.md) · [Background jobs](../../docs/specs/04-background-jobs.md) · [Domain logic](../../docs/specs/05-domain-logic.md)

### Compatibility work only if the migration scope expands

| Existing .NET capability | Rust behavior and impact |
| --- | --- |
| Existing installation data | A library resync restores media records. It cannot restore user accounts, path mappings, per-item inclusion and age overrides, settings, translation history, queued work or statistics. A continuity requirement would need an importer with ID remapping and explicit secret re-entry or re-encryption. The documented upgrade uses a fresh database. [Upgrade guide](../../docs/upgrade.md) |
| Translation providers | OpenAI, Anthropic, Gemini, DeepSeek and LocalAI/OpenAI-compatible endpoints are present. LibreTranslate, DeepL, Google Translate, Bing, Microsoft and Yandex are absent. Restoring them requires provider adapters, configuration, UI and fallback tests. Removed IDs drop out of the service chain. An empty chain defaults to OpenAI, which needs configuration. [.NET factory](../../../Lingarr.Server/Services/Translation/TranslationFactory.cs) · [Rust catalogue](../../crates/core/src/settings.rs) |
| Database engines | Rust supports SQLite and PostgreSQL. MySQL/MariaDB deployments need a different database or a new backend implementation and migration tests. [Runtime config](../../crates/server/src/config.rs) |
| Language selection | The accepted catalogue comparison reports 164 picker options versus 393 in the .NET snapshot. This affects selectable languages. Some omitted codes such as `nb` still work in settings and matching. The report also records 31 validity differences across 1,228 comparison inputs. [Language comparison](w1-languages.parity.md) |
| External clients and development tools | SignalR consumers need SSE at `/api/events`. Scripts should use canonical route casing and camelCase fields. Valid ID-only webhook calls used to trigger .NET processing. Rust requires `Download`. The development-only Hangfire dashboard and Swagger UI have no direct equivalents. The app’s Tasks page and scheduling API remain available. [Upgrade guide](../../docs/upgrade.md) · [.NET middleware](../../../Lingarr.Server/Extensions/ApplicationBuilderExtensions.cs) · [Rust routes](../../crates/server/src/app.rs) |

These differences follow the [migration decisions](../../docs/specs/09-quirks-and-open-decisions.md). Restoring the previous technologies is unnecessary for the agreed fresh-install scope.

## Evidence

- Compared the .NET controller method and path inventory with the Rust router and fixture requests. All 57 in-scope actions have counterparts and appear in the fixtures after normalizing casing and path parameters. Route coverage alone cannot establish equivalent responses or side effects.
- Compared .NET setting constants against Rust’s catalogue. Of 71 in-scope .NET keys, 68 are present. The three absent keys are `deepl_api_key`, `libretranslate_url` and `libretranslate_api_key`. The default service value was excluded from the key count. [Original keys](../../../Lingarr.Core/Configuration/SettingKeys.cs)
- Compared [Vue routes](../../../Lingarr.Client/src/router/index.ts) with [Leptos routes](../../crates/web/src/router.rs). Both cover onboarding, login, dashboard, movies, shows, translation list and detail, integrations, mapping, authentication, services, request templates, subtitles, automation, tasks and logs.
- Ran the native workspace suite with SQLite. 461 tests passed, zero failed, three opt-in tests were skipped. Ran the web library suite separately with 148 passing. Ran the opt-in real FFmpeg MKV test separately and it passed. The language report generator was left out because it rewrites the checked-in report.
- Tested the current Rust binary with a disposable SQLite database, real FFmpeg/ffprobe and local mock Radarr, Sonarr and LocalAI servers. Indexed a movie and an episode under old filenames, changed the upstream paths to MKVs containing only an English ASS subtitle track alongside video, and sent Download webhooks. Both requests completed and wrote Swedish text beside the media in `Movie.sv.ass` and `Episode.sv.ass`. This checks the file and job pipeline independently of translation quality.

## Contract replay and verification limits

The current Rust binary completed all 178 recorded .NET steps with zero failures and zero pending. Of those, 94 passed without a scoped allowance and 84 used at least one approved difference. A step may cover multiple behaviors. The fixtures predate the current working-tree webhook fix, which is why the separate import test matters. [Fixture methodology](../../tests/contract/fixtures/README.md) · [Allowed differences](../../tests/contract/allow.json)

| Scenario | Passed | Allowed differences |
| --- | ---: | ---: |
| Onboarding and authentication | 37 | 7 |
| Settings | 8 | 12 |
| Mapping and directories | 7 | 4 |
| Integrations and media | 22 | 12 |
| Translation | 7 | 36 |
| Scheduling and webhooks | 9 | 8 |
| System | 4 | 5 |

The translation allowances include lifecycle events, history entries, sort order, language catalogue, IDs and error responses. Existing clients that consume detailed response fields or events need compatibility checks.

This assessment used SQLite and mock upstreams. PostgreSQL, live provider behavior and the release container were outside this run. The web tests ran natively. The [prior browser review](w3-e2e.md) covers the main flows, with gaps around real network loss and reconnection, multi-page selection, resuming a partially translated file in the browser, and alternate provider panels. Those are verification tasks. The [migration handover](../HANDOVER.md) records manual acceptance and the release decision as outstanding.
