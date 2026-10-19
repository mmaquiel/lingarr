# Upgrading from the .NET version

This page is for existing users of the .NET/Vue Lingarr who move to the Rust rewrite.
The REST API is largely the same, so Radarr/Sonarr webhooks and external scripts keep working
after the changes listed below.

## Fresh database — your data is not migrated

The Rust app starts with its **own migration history** (09 decision 12). It does **not** read,
recognise or upgrade a database created by the .NET version, and no data import is provided.
Point `SQLITE_DB_PATH` (or the PostgreSQL connection) at a **new, empty database**.

What is lost:

- **Translation request history** (requests, events, translated lines, failed/queued items).
- **Statistics** (counters and the daily chart).
- **All settings** (language choices, provider configuration, schedules, include flags and
  translation age delays per movie/episode).
- **The media library records** themselves; they are re-created on the first sync. Your files
  are untouched — only Lingarr's bookkeeping is rebuilt.

After the first start, run a Radarr/Sonarr sync (Settings → Tasks, or wait for the schedule)
and configure your libraries again.

If you want to keep the old instance reachable during the transition, run the Rust container
on a different port against its own `/app/config` until you are ready to switch.

## Re-enter your secrets

Secrets (API keys and provider credentials) are stored **AES-256-GCM** encrypted with a key
file in the `ENCRYPTION_KEYS` directory (default `/app/config/keys`, 09 decision 5; 08). The
key file is created with mode `0600` on first start. The .NET version's encrypted values are
**not** imported, so **re-enter every secret** after the upgrade:

- the Radarr and Sonarr API keys,
- the API key Lingarr itself issues (Settings → Authentication → Generate API Key),
- every provider API key (OpenAI, Anthropic, Gemini, DeepSeek, LocalAI).

Keep the whole `/app/config` volume across restarts and upgrades. If `ENCRYPTION_KEYS` changes
or the key file is lost, all encrypted settings read as empty and must be entered again (the
app logs a warning naming the affected key).

Environment variables can seed settings on first start as before (`RADARR_API_KEY`,
`OPENAI_API_KEY`, … plus the `<NAME>_FILE` secret-file variants); they are encrypted on write
(09 Q23).

## Removed: telemetry, non-AI providers and MySQL

- **Telemetry is gone** — the setting, the job, the endpoint, the onboarding step and the
  settings page. The update check (`GET /api/version`) is kept.
- **Non-AI providers are removed**: DeepL, LibreTranslate, Google, Bing, Microsoft and Yandex.
  Only OpenAI, Anthropic, Gemini, DeepSeek and OpenAI-compatible endpoints (Ollama, LocalAI, …)
  are supported. Removed provider ids are dropped from `service_type` when it is read, falling
  back to `["openai"]` (09 decision 9). The `LIBRE_TRANSLATE_*`, `DEEPL_API_KEY` and
  `TELEMETRY_ENABLED` variables and the matching settings are gone.
- **MySQL/MariaDB is not supported** (09 decision 15): `DB_CONNECTION=mysql` fails at startup
  with a clear message. Use SQLite or PostgreSQL.
- `DB_HANGFIRE_SQLITE_PATH` is ignored: jobs live in the application database (09 decision 3).

## Real-time: SignalR → SSE

The SignalR hubs are not ported. Every real-time event is now on **one SSE stream**,
`GET /api/events`, with the same auth rule as the rest of the API (09 decision 2, Q3/Q31). If
you scripted against `/signalr/TranslationRequests`, `/signalr/SettingUpdates` or
`/signalr/JobProgress`, switch to an SSE client:

- Events are named as before: `RequestProgress`, `LineTranslated`, `ActiveTranslations`,
  `SettingUpdate`, `JobStateUpdated`, each with a JSON `data:` payload.
- An optional `?topics=translation-requests,setting-updates,job-progress` filters the stream.
- The browser `EventSource` reconnects automatically; state is reloaded on reconnect (there is
  no replay of missed events).

The log viewer stream (`GET /api/logs/stream`) is unchanged.

## Changed behaviour you will notice

Each item is fixed in the Rust version (09 id in brackets):

- **Sorting**: `ascending` now really means ascending for every column; the Translations list
  still defaults to newest first because the UI asks for `ascending=false` (Q5). Rows without a
  completion time always sort last (Q38).
- **Cancelling / removing requests**: only Pending/InProgress requests can be cancelled, others
  answer 400 (Q28); removing an active request cancels its job first (Q27); retrying a
  `/translate/content` request is refused with 400 (Q29).
- **Cleanup**: only finished requests are deleted after 7 days, so queued or running
  translations are never removed under you (Q26).
- **Schedules run in UTC** in every case, also after changing a cron (Q13).
- **ASS/SSA validation** now parses the file's own format, so enabling validation no longer
  makes every `.ass`/`.ssa` translation fail; validation errors are `Failed` with the real
  reason instead of “Translation was cancelled” (Q6).
- **Batch mode** is no longer switched off whenever you save the service chain; it is only
  reset when the primary changes to a provider without batch support (DeepSeek) (Q9).
- **Saving settings** reacts once per save and only for values that really changed, so
  autosaving no longer schedules repeated syncs (Q34).
- **Automation age**: the translation age threshold uses the media file's modification time
  (falling back to the date the item was added), so an upgraded file waits for its threshold
  again (Q11).
- **Webhooks** process only import/upgrade (`Download`) events; other events, including
  `Test`, answer 200 without work (Q35). The webhook cards show the correct URL under a
  `BASE_PATH` and mention the `X-Api-Key` header (Q36).
- **Model dropdowns** list the models of the provider you are configuring, not always the
  primary's (Q24).
- **Regional languages** (e.g. `pt-BR`, `zh-Hant`) now match discovered subtitles and settings
  consistently, so sources and existing targets are recognised (Q25).
- **`remove_language_tag`** is only accepted while exactly one target language is configured,
  because every target would otherwise write the same file (Q37).
- **Extracted subtitles** are re-extracted when the video file is newer and pruned when it is
  gone, instead of reusing a stale track forever (Q33).
- **Jobs** report exactly one final state, including webhook and cleanup jobs (Q40).
- **Language codes** accept the bibliographic ISO 639-2/B forms (`ger`, `fre`, `chi`, …) and map
  them to their normalised code (Q43).
- **Deleted users** lose access immediately: a session cookie whose user no longer exists is
  rejected and cleared (Q45).
- **The directory browser** is still unrestricted for any authenticated user (Q21 deferred).

## What did not change

- The default port **9876** and the `LISTEN_ADDR` variable (`ASPNETCORE_URLS` is still accepted
  as an alias when `LISTEN_ADDR` is unset).
- The **`/app/config`** volume (SQLite database + encryption keys), `WEB_ROOT`, `BASE_PATH`,
  `MAX_CONCURRENT_JOBS`, `DB_CONNECTION`, `SQLITE_DB_PATH`, `ENCRYPTION_KEYS` and
  `SubtitleCache__RootPath`, and the media path mappings.
- The settings env overrides that remain in scope (`RADARR_URL`, `RADARR_API_KEY`,
  `SONARR_URL`, `SONARR_API_KEY`, `SOURCE_LANGUAGES`, `TARGET_LANGUAGES`, `SERVICE_TYPE`,
  `AI_PROMPT`, the per-provider `*_MODEL`/`*_API_KEY`/… and `AUTH_ENABLED`), including their
  `<NAME>_FILE` secret-file variants.
- The REST API surface used by Radarr/Sonarr webhooks and tools such as `/api/translate/*`,
  with the fixes above.

See [`docs/container.md`](container.md) for building/running the image and
[`docs/specs/08-runtime-config.md`](specs/08-runtime-config.md) for every variable.
