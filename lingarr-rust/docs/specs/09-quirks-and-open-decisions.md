# 09 – Quirks, defects and decisions

Each item is behaviour of the current system. Mark every one as **PRESERVE** (needed for compatibility with existing data/SPA) or **FIX** when implementing; suggested choice given.

## Defects / surprises in the original

| # | Quirk | Suggested |
|---|---|---|
| Q1 | `PUT /api/auth/users/{id}` hashes a changed password with **bcrypt**, while login verifies the PBKDF2 `salt:hash` format → a user whose password was edited can no longer log in. | FIX: hash with the PBKDF2 format; optionally accept bcrypt hashes on login and rehash. |
| Q2 | `POST /api/auth/signup`, `/apikey/generate` and `/onboarding` are anonymous **forever** (not only during onboarding): anyone can create users or rotate the API key. | FIX: anonymous only while `onboarding_completed != "true"`; afterwards apply the normal REST rule. Do **not** block `/apikey/generate` outright: the Authentication page (A6) calls it to regenerate the key (and then also saves it through the encrypted-setting call), so it must stay available to authenticated callers. |
| Q3 | SignalR hubs have no authentication at all (REST and the log stream do). Anyone who can reach the server can receive translation, setting and job events, and can call `JobProgress.UpdateJobState` to fake job states for every client. | FIX: authenticate hubs with the same rule as REST; drop `UpdateJobState` from the client-callable methods. |
| Q4 | Frontend onboarding sends `enableApiKey` which the API ignores. | harmless |
| Q5 | `/api/translationRequest/requests` sorts `CreatedAt`/`CompletedAt` inverted (ascending=true ⇒ newest first). | PRESERVE (SPA depends on it). |
| Q6 | Subtitle validation always uses the SRT parser ⇒ `.ass/.ssa` sources always fail when validation is on; validation failure is reported as *Cancelled* (“Translation was cancelled”) not Failed. | FIX: validate per format; report as Failed with the real reason. |
| Q7 | Both the SRT and the SSA/ASS writer open the output without truncating: overwriting a longer existing file leaves stale trailing bytes. | FIX: truncate (write to a temp file and rename). |
| Q8 | `add_translator_info` inserts a cue with position 0, which is written as cue number `0` in SRT. | FIX or PRESERVE (renumber is safer). |
| Q9 | Changing `service_type` forces `use_batch_translation=false` whenever the primary is openai/anthropic/localai/gemini (even if unchanged); enabling batch forces context prompt off. | PRESERVE or make less aggressive (decision). |
| Q10 | `subtitles_by_language` is overwritten daily by the statistics job with sidecar subtitle counts, but each translation adds `"src:tgt"` keys to the same map, which the dashboard prints as “Available Subtitles”. | FIX: separate maps (`languagePairs`). |
| Q11 | `ShouldProcessMedia` checks for a **file** at `media.path`, which is a directory, so the check always fails and age is always now − `date_added`. For movies that is when the movie was added to Radarr, so upgraded files ignore the age threshold. | FIX: use the media file’s mtime (`{path}/{file_name}.*`), falling back to `date_added`. |
| Q12 | `remove_language_tag` and `subtitle_validation_enabled` are read as `value != "false"` (anything else is true) while other booleans are `== "true"`. | FIX consistently, keep seeded `false` meaning off. |
| Q13 | Recurring sync jobs are registered without an explicit timezone (server local). `AutomatedTranslationJob` uses UTC at startup but server-local time when re-registered after a setting change. Cleanup/Statistics use UTC. | use UTC everywhere. |
| Q14 | `CreateFilePath` strips the first path segment (from the right) that parses as a language code; a title word that is also an ISO code (e.g. `it`, `de`) can be removed. Sidecar language detection has the same weakness. | PRESERVE unless a better rule is specified. |
| Q15 | SRT parser treats any all-numeric text line as the start of the next cue (cue text like `42` breaks parsing); blank lines are ignored. | improve (use blank-line separation) but keep tolerant parsing of malformed files. |
| Q16 | DeepSeek has no retry/timeout logic; LocalAI chat retries on any non-2xx; others retry only 429/503. | decision (06). |
| Q17 | Prompt placeholders `{sourceLanguage}/{targetLanguage}` are bound from the first call of a service instance. | OK because one instance per job. |
| Q18 | Anthropic/Gemini batch `max_tokens` is hard-coded at 1024 (large batches can truncate). | consider making configurable. |
| Q19 | Radarr/Sonarr API key is sent as `apikey` query parameter (can leak in logs). Gemini also sends its key in the URL query. | PRESERVE protocol; avoid logging URLs. |
| Q20 | A hard-coded HMAC secret exists in the original telemetry submission code. | Out of scope; do **not** carry over. |
| Q21 | `/api/directory/get` lets any authenticated user list any directory. | consider restricting to configured media roots. |
| Q22 | `TranslationRequest` payloads posted to cancel/retry/resume/remove contain the whole entity but only `id` is read. | Accept `{id}` and ignore the rest. |
| Q23 | Env-var API keys are stored plain (see 08). | encrypt on write. |
| Q24 | `GET /api/translate/models` always lists the **primary** service’s models; the model dropdown of a provider configured as a fallback shows the wrong list. | FIX: decision 10. |
| Q25 | Language codes from settings keep picker casing (`pt-BR`) while discovered subtitle languages are lower-cased (`pt-br`). Source selection and the processor’s `targets − available` compare case-sensitively, so regional **source** languages never match and regional **targets** are never seen as existing. The bulk path lower-cases the target; the automation path doesn’t. | FIX: compare normalised codes (05 §8) everywhere. |
| Q26 | `CleanupJob` deletes every request older than 7 days regardless of status: Pending/InProgress rows (resumed ones keep their old `created_at`) are deleted while queued or running, and deleting Completed rows removes the processor’s “already requested” guard, which allows re-translation (see Q25, Q37). | FIX: delete only final-status rows (Completed/Failed/Cancelled/Interrupted) by `completed_at`/`updated_at`. |
| Q27 | `remove` deletes the row without cancelling its job and without pushing `ActiveTranslations`; bulk delete in the SPA allows selecting active rows. The orphaned job later fails with “not found”. | FIX: cancel first (or refuse active rows with 400). |
| Q28 | `cancel` has no status check: the API can turn a Completed/Failed request into Cancelled. | FIX: only Pending/InProgress; otherwise 400. |
| Q29 | `retry` on a `/translate/content` request (no subtitle path) skips dedup and queues a job that always fails. The SPA offers Retry for those rows. | FIX: 400 for requests without `subtitle_to_translate`. |
| Q30 | Create/resume enqueue the job **before** saving its job id and status Pending; a fast worker can set InProgress, then get overwritten back to Pending. Job arguments are a snapshot of the whole request entity. | FIX: persist before the job can start; pass only the id. |
| Q31 | SignalR auto-reconnect doesn’t re-join groups, so live updates stop silently after any reconnect until reload. | FIX: re-join on reconnect, or broadcast without groups (03). |
| Q32 | The job-state lookup for the Tasks page checks only the **first** entry of each state list and only the `default` queue (all jobs use named queues), so `currentState` almost always reads `Planned`. | FIX: look up the actual state of `lastJobId`. |
| Q33 | Extracted embedded subtitles are never refreshed or pruned: after an MKV upgrade the old track is reused, and the cache only grows. | FIX: re-extract if the MKV is newer; prune orphans (e.g. from `CleanupJob`). |
| Q34 | Setting reactions run once per written key: `multiple/set` of Radarr URL+key schedules two syncs, and every valid autosave schedules another one. | FIX: de-duplicate reactions per request (and coalesce scheduled syncs). |
| Q35 | Webhooks ignore the event type: Test, Grab, Rename and Delete events trigger processing like an import. | FIX: process only `Download` (import/upgrade); answer `Test` with 200 and do nothing. |
| Q36 | The SPA’s webhook card builds URLs from `window.location.origin` (drops `BASE_PATH`) and doesn’t mention that `X-Api-Key` is required when auth is on. | FIX in SPA. |
| Q37 | With `remove_language_tag` on, every target writes to the same `Movie.srt`, and a language-less file is never recognised as an existing target. Combined with Q26 this means repeated re-translation. | FIX: allow it only with a single target language (validate in settings), or document it as a single-target option. |
| Q38 | Sorting requests by `CompletedAt` places null values first on SQLite (and MySQL, no longer supported) and last on Postgres. | FIX: explicit `NULLS LAST`/`FIRST`. |
| Q39 | Cancelling a **Pending** request deletes its job before it runs, so `media_hash` is not reset and automation won’t retry that media. | FIX: reset the hash in the cancel endpoint too. |
| Q40 | Job state reporting gaps: `WebhookJob` sends none; `AutomatedTranslationJob` stays `Processing` when disabled or on error; `CleanupJob` stays `Processing` on error; `StatisticsJob` can send `Failed` then `Succeeded`. | FIX: exactly one final state per run. |
| Q41 | `service_type` parsing falls back to `libretranslate` for blank, `[]` or malformed values, and existing DBs may store removed providers (`libretranslate`, `deepl`, `google`, `bing`, `microsoft`, `yandex`). Those installs fail with “No usable translation services configured”, and `/translate/line` and `/translate/models` fail on an unknown primary. | FIX: decision 9. |
| Q42 | `POST /api/translate/file` accepts `subtitleFormat` but ignores it. | harmless; keep accepting it. |
| Q43 | The .NET culture data accepts only ISO 639-2/**T** 3-letter codes (`deu`, `fra`, `zho`), so bibliographic codes common in subtitle file names and MKV track tags (`ger`, `fre`, `dut`, `chi`, `cze`, `gre`, …) are probably rejected: such sidecars get no language and such embedded tracks are skipped (not verified against a real file). | FIX: accept them via CLDR alias data (decision 4); normalised to the 2-letter code (`ger` → `de`). |
| Q44 | ASP.NET binds JSON and query names case-insensitively (`USERNAME`, `pagesize` both work). The only clients are the SPA and Radarr/Sonarr webhooks, which send camelCase. | FIX: accept camelCase plus PascalCase aliases only; other spellings are unknown fields. |
| Q45 | A signed session cookie stays valid after its user is deleted: ASP.NET only checks the ticket's signature and expiry, so a deleted user keeps access until the cookie expires (C2 replay, `01` steps 29–31). | FIX: every cookie-authenticated request checks that the user still exists; otherwise 401 and the cookie is cleared. |
| Q46 | The Rust request service emits an initial `Pending` and an `InProgress` progress=0 event, records `Pending`/`Resumed` history entries, sets `completed_at` on failure, and reports native error text; the C# recording has none of these (W2-api replay). | ACCEPT: extra lifecycle events and history entries are additive, failed requests carry a completion time (sorting by CompletedAt, Q38), error text is free-form. |
| Q47 | `POST /api/schedule/job/start` with an unknown `jobName` answered 200 (Hangfire ignored it silently); the Rust route answers 404 `Job not found` (W3-docs). | ACCEPT: the only client is the SPA, which sends known names; a 404 surfaces typos in scripts. |
| Q48 | The original serialised local-kind timestamps (e.g. `dateAdded`) without an offset; `lingarr-types` emits RFC 3339 UTC with `Z` (W3-docs). | ACCEPT: matches the UTC ISO-8601 convention in 02; the SPA parses both. |

## Decision log

Status as of 2026-10-19. **Decided** items are binding for implementers; **Open** items must not be implemented until decided.

| # | Topic | Status | Decision |
|---|---|---|---|
| 1 | Default `service_type` | Decided | `["openai"]`. Unconfigured OpenAI → translation fails with the provider’s “not configured” error. SPA fallback on an empty list changes to `openai`. |
| 2 | Real-time transport | Decided | **SSE**: one stream `GET /api/events` with all events, same auth as REST, no groups, client reloads state on reconnect (03). SignalR is not ported; the SPA replaces `useSignalR.ts` (Wave 3). Resolves Q3 and Q31. |
| 3 | Job store/scheduler | Decided | In-house queue in the app database: tables `jobs`, `recurring_jobs`, `job_locks` (07), worker pool of `MAX_CONCURRENT_JOBS`, queue priorities, per-type locks with timeout, retries, cancel, cron recurring jobs in UTC, restart-survival (04). `DB_HANGFIRE_SQLITE_PATH` dropped. Resolves Q13 and Q32. |
| 4 | Culture/language database (05 §8) | Decided | **ICU4X** (Unicode CLDR data): `icu_locale` (stable 2.x) for parsing, canonicalisation and parent chains (locale fallback); English display names from `icu_experimental` (0.x, pinned exactly because its API is unstable). Rules in 05 §8 “Implementation with ICU4X”. Exact parity with .NET is **not** required; the differences are reviewed through a parity report (05 §8). Accepting ISO 639-2/B codes (`ger`, `fre`, …) follows from CLDR’s alias data (Q43). |
| 5 | Encryption | Decided | AES-256-GCM, key file under `ENCRYPTION_KEYS`, stored as `v1:` + base64(nonce ‖ ciphertext ‖ tag). Undecryptable values read as empty with a warning. **Importing values encrypted by the original app is not a concern.** No startup re-encryption step (07, 08). |
| 6 | Password hashes | Decided | Keep the PBKDF2 format (07 §users). Fix Q1 (hash edited passwords with the same format). |
| 7 | FFmpeg integration | Decided | Shell out to `ffprobe -show_streams -of json` and `ffmpeg -map 0:N` (05 §3.2). |
| 8 | Test strategy | Decided | Port the existing C# tests as the acceptance suite; add contract tests recorded from the original app running under podman and replayed against the Rust server. |
| 9 | Removed provider ids in `service_type` (Q41) | Decided | Parsing drops unknown/removed ids (`libretranslate`, `deepl`, `google`, `bing`, `microsoft`, `yandex`); if nothing is left, use the default from #1 and log a warning (visible on the Logs page). Same rule for the stored value, the parse fallback and the `SERVICE_TYPE` env override. |
| 10 | Per-service model listing (Q24) | Decided | `GET /api/translate/models?service=<id>` (default: primary); each SPA provider panel passes its own id. |
| 11 | Mapping page discoverability | Decided | Add a “Mapping” entry to the settings sidebar after Integrations (Wave 3). |
| 12 | Migration baseline | Decided | **The original migrations are ignored.** The Rust migrator’s first migration creates the current data model (07) and its seeds; later Rust migrations follow from there. Recognising or upgrading databases created by the original app is not required. |
| 13 | Frontend | Decided | **A Leptos client-side (WASM) app replaces the Vue SPA**; the REST API (02) and SSE stream (03) stay the public contract, and the UI uses them through a shared Rust types crate (no Leptos server functions). 01 is the UI spec: **same use cases and behaviour, visual design free to change**, keeping the theme list (G6). The `locale` setting stays seeded but unused (English-only UI, no i18n). The Vue code stays until cut-over (it is needed for contract recording). Q4 and Q31 no longer apply; Q36 is fixed in the new settings page; Q5 is fixed (below). |
| 14 | Agent permissions (10 §4) | Decided | Codex `-s workspace-write -a never` with network on; Claude `--permission-mode dontAsk` with an allow-list. No push, no podman, no bypass flags. Details in 10 §4. |
| 15 | Database engines | Decided | **SQLite (default) and PostgreSQL only.** MySQL/MariaDB support from the original is dropped: not in the SeaORM features, the CI or the test containers; `DB_CONNECTION=mysql` fails at startup with a clear message. |
| 16 | Gate 0: frozen interfaces | Decided | User approved (2026-10-19) `types`, `core` and the `db` API as merged, including: setting writes return the changed keys and reactions run only for real changes (Q34); callers choose job ids and persist the request first (Q30); Postgres database/username/password have no defaults (08); request names camelCase plus PascalCase aliases (Q44). Later changes go through the orchestrator (10 §8). |
| 17 | Gate 1: language data | Decided | User accepted the W1-languages parity report (2026-10-19): ICU4X/CLDR data as is, language picker of 164 entries (modern/moderate coverage, language-only, plus the allow-list) instead of the original 393; codes outside the picker stay valid for matching. |
| 18 | Contract replay reconciliation (W2-api) | Decided | Orchestrator (2026-10-19). The replay accepts these differences through narrow, cited transformations: image row ids are mapped by (media, cover type) instead of compared (integrations insert order is not the C# order); the language picker is checked by shape and count 164 (decision 17); a missing field equals a recorded `null`, and a missing episode `mediaHash` equals `""` (decision 16); 4xx bodies compare status only when the recording has a ProblemDetails or empty body (decision 16, `{message}` envelope); `DailyStatistic` drops `createdAt`/`updatedAt` (frozen DTO); job ids in messages normalise to one `<job-id>` token whether decimal or UUID (decision 3, Q30); Q5 reverses the recorded order for `CreatedAt`/`CompletedAt`; recurring jobs may differ in queue name, method name, `currentState` absent without `lastJobId`, and the cleanup cron is Sunday (04, Q32); webhook Test returns 200 (Q35) and webhook job events are extra (Q40); statistics pair counts follow Q10; Q46; `LineTranslated` from `/api/translate/content` (lines without timing) omits `startTime`/`endTime` where the original sent `0` (03: ms or null). **An omitted `ascending` query means `true` on every list endpoint** (02); the SPA sends it explicitly. |

### Resolution of the quirks (Q1–Q48)

Unless listed here, each quirk takes the **Suggested** column of the table above. Where that column left a choice open:

| Quirk | Resolution |
|---|---|
| Q4 | No longer applies: the Leptos onboarding doesn’t send `enableApiKey` (decision 13). |
| Q5 | **FIX** (decision 13): `ascending=true` means oldest first for `CreatedAt`/`CompletedAt`; the default stays `CreatedAt`, newest first, i.e. the UI sends `ascending=false`. |
| Q8 | Renumber cues when writing SRT (the translator-info cue becomes 1). |
| Q9 | Reset `use_batch_translation` only when the primary **changes** to a service without batch support (04 §Setting reactions). |
| Q10 | Separate the counters: `subtitlesByLanguage` holds only discovered-subtitle counts; translation pairs go to a new `languagePairs` map (Statistics response + new column `language_pairs_json`). The dashboard keeps reading `subtitlesByLanguage`. |
| Q11 | Use the media file’s mtime, falling back to `date_added`. |
| Q12 | `== "true"` for every boolean setting. |
| Q14 | PRESERVE. |
| Q15 | Split SRT cues on blank lines, keeping tolerant parsing of malformed files; port the existing parser tests and add a numeric-text case. |
| Q16 | DeepSeek uses the shared retry policy and `request_timeout`; LocalAI keeps its broader retry rules (06). |
| Q18 | Keep 1024 for now; mark with `TODO(Q18)`. |
| Q19 | PRESERVE the protocols; never log full request URLs. |
| Q21 | Deferred: `TODO(Q21)`. Restricting to configured roots would break picking mapping destinations, so it needs its own design. |
| Q23 | Encrypt env-var secrets on write. |
| Q37 | Allow `remove_language_tag` only when exactly one target language is configured (reject the setting write with 400 otherwise, and show the reason in the SPA). |
| Q44 | Request names: camelCase, plus PascalCase aliases; no general case-insensitive matching (orchestrator decision during F1 review). |
| Q45 | FIX as suggested (orchestrator decision on the C2 replay). |

Anything deliberately postponed is marked in code as `TODO(Qnn)` so it can be found and traced back to this table.
