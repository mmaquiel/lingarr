# 04 – Background jobs, scheduling, startup & recovery

## Execution model (requirements)

- A persistent job store (survives restart) with **named queues** processed by a worker pool. Queue priority order: `movies, shows, system, translation, webhook, default`. Worker count = env `MAX_CONCURRENT_JOBS` (default **1**, so by default all jobs run strictly one after another).
- Jobs: fire-and-forget (enqueue), delayed (“run in 1 minute”), recurring (5-field cron; UTC unless stated), cancel/delete queued or running job by id, trigger recurring job on demand, per-job “disable concurrent execution” lock with a timeout, per-job automatic retry count.
- Job store must expose: recurring job list (id, cron, queue, method, next/last execution, last job id/state, created, timezone), processing jobs, per-job state lookup (Succeeded/Failed/Scheduled/Enqueued else Planned).
- In the original the job store is a library-owned schema (separate sqlite file `Hangfire.db`; `_hangfire*` tables on MySQL/Postgres).
- **Decided (09 decision 3): an in-house queue stored in the app database** (same engine and connection pool, no separate file, `DB_HANGFIRE_SQLITE_PATH` dropped). Schema in 07 §Job tables. Requirements it must meet:
  - **Claiming:** a worker atomically claims the oldest `Enqueued` job whose `run_at <= now`, ordered by queue priority (`movies, shows, system, translation, webhook, default`), then `run_at`, then `id`. Use `UPDATE … WHERE id = (SELECT … LIMIT 1)` with a compare-and-set on `state`; `FOR UPDATE SKIP LOCKED` on Postgres. SQLite relies on its single writer.
  - **Per-job-type locks** (“disable concurrent execution” with timeout): a row in `job_locks(name, locked_until, owner)`. A job whose lock is held is not started; it is re-queued with `run_at = now + a few seconds` until the timeout passes. A lock past `locked_until` is considered stale and can be taken.
  - **Retries:** on failure, if `attempt < max_attempts` set `Enqueued` with an exponential `run_at`; else `Failed` with the error text. The default backoff is 1, 2, 4, … seconds (exponent capped at 20).
  - **Cancellation:** `cancel(job_id)` sets `state = Cancelled` for a queued job. For a running job it also fires that job’s in-process cancellation token; jobs check it between units and pass it into HTTP calls.
  - **Recurring jobs:** `recurring_jobs(id, cron, queue, job_type, args, time_zone='UTC', next_run_at, last_run_at, last_job_id)`. A scheduler loop (every ~15 s) enqueues each due recurring job once and advances `next_run_at` with a 5-field cron parser. “Trigger now” enqueues immediately and records `last_job_id`.
  - **Restart-survival:** everything above lives in the DB. A running job has `heartbeat_at` refreshed every ~30 s.
  - **Retention:** delete final-state jobs older than 7 days (in `CleanupJob`); the age is measured from `finished_at`.
- Job context: each job knows its own type name and job id (used for `JobStateUpdated` and stored as `translation_requests.job_id`).
- Job arguments: the original serialises the **whole `TranslationRequest` entity** (a snapshot taken at enqueue time) and the webhook payload as job arguments. The Rust job carries only the request id (and reloads the row) and the minimal webhook ids (09 Q30).
- **Implementation note (`crates/jobs`):** the baseline schema has no columns for unique keys or lock policy, so these policies (plus an optional caller id) are stored in a versioned `args` JSON envelope (`lingarr_job_v1` + the original args); handlers see only the original arguments. Pending coalescing uses a pending-row scan inside a producer transaction (Postgres: transaction-scoped advisory lock) instead of a unique index. Shutdown allows 30 s of cooperative completion and a further bounded 30 s for DB finalisation; if that fails, startup orphan recovery handles the remaining `Processing` rows.

## Job catalogue

| Job | Queue | Trigger | Retries | Lock (timeout) | Behaviour |
|---|---|---|---|---|---|
| `SyncMovieJob` | movies | recurring `movie_schedule` (default `0 4 * * *`); on-demand; delayed 1 min after Radarr settings complete | 0 | 5 min | Push `Processing`; fetch all movies from Radarr (`GET /api/v3/movie/`); if fetch returned nothing return; in **one DB transaction**: upsert each movie (batches of 100 saved), then delete movies whose Radarr id no longer exists (and their images); push `Succeeded`. Any exception → push `Failed`, log. |
| `SyncShowJob` | shows | recurring `show_schedule`; on-demand; delayed 1 min after Sonarr settings complete | 0 | 5 min | Same pattern with Sonarr (`GET /api/v3/series/`), upsert shows/seasons/episodes (batches of 100 shows), then delete shows not in Sonarr (cascade seasons, episodes, images). |
| `AutomatedTranslationJob` | translation | recurring `translation_schedule` (UTC) **only while** `automation_enabled=="true"`; on-demand | 0 | 10 min | See §Automated translation. |
| `TranslationJob` | translation | one per translation request | 0 | – | See 05 §7. |
| `WebhookJob` | webhook | webhook endpoints | 3 | 2 min | See §Webhook processing. |
| `StatisticsJob` | system | recurring daily, cron `0 0 * * *` (UTC) | 0 | – | Recompute `statistics.total_movies`, `total_episodes`, `total_subtitles`, `subtitles_by_language`: for each movie with a path count sidecar subtitles in its folder (language bucket by parsed language; embedded MKV tracks are **not** counted here – uses the sidecar scan only); for each show season with a path (skipping seasons whose path starts with an already processed path) count sidecar subtitles; `total_episodes` = episode row count. Directory-not-found → push `Failed` but continue. Overwrites `subtitles_by_language` entirely; translation pair counters live in `language_pairs_json` and are not touched (09 Q10). |
| `CleanupJob` | system | recurring weekly, cron `0 0 * * 0` (Sunday 00:00 UTC) | 0 | – | Delete translation requests whose status is final (Completed/Failed/Cancelled/Interrupted) and whose `completed_at`/`updated_at` is older than 7 days (events/lines cascade); Pending/InProgress rows are never deleted (09 Q26 FIX). Also prune extracted embedded subtitles whose MKV no longer exists (09 Q33). |
| ~~`TelemetryJob`~~ | – | **removed** | | | |

Jobs report `Processing` at start and `Succeeded`/`Failed`/`Cancelled` at the end via `JobStateUpdated` (03). The original had gaps (`WebhookJob` reported nothing; `AutomatedTranslationJob` stayed `Processing` when disabled or on error; `CleanupJob` stayed `Processing` on error; `StatisticsJob` could send `Failed` then `Succeeded`). **Rust (09 Q40 FIX):** every job run sends `Processing` and exactly one final state, including webhook jobs.

Recurring jobs registered at startup: `SyncMovieJob`, `SyncShowJob` (cron from settings, default `0 4 * * *`), `AutomatedTranslationJob` (only while enabled), `CleanupJob`, `StatisticsJob`. All run in UTC (09 Q13 FIX). If automation is disabled at startup, an existing recurring `AutomatedTranslationJob` registration is removed (the original left it behind; the Rust server reconciles registrations).

## Startup sequence

1. Create DB schema/migrate (07). *(The original then re-encrypted plaintext secrets; dropped: the Rust app never stores plaintext secrets because env overrides are encrypted on write — 09 Q23.)*
2. **Startup service** (before serving): (a) normalise `service_type` to a JSON array. Parsing rules: blank → `[<default>]`; a value not starting with `[` (after leading whitespace) → `[value]`; a JSON array with ≥1 entry → as is; `[]` or malformed JSON → `[<default>]` (warning logged). The original default is `libretranslate`, which is out of scope — the new default is `openai`, and stored values that name removed providers are dropped (09 decision 9); (b) apply environment variable overrides to existing setting rows (08 table; `<VAR>_FILE` wins over `<VAR>`; file content right-trimmed of CR/LF; `SERVICE_TYPE` is normalised; only existing keys are updated; values for encrypted keys are **encrypted on write**, 09 Q23); (c) for radarr and sonarr: if both url and api-key settings are non-empty set `*_settings_completed="true"`.
3. After the server has started (**schedule initialisation**): register recurring jobs (above); then **delete every job stuck in “processing”** (orphans from a crash; in Rust: every job with `state = Processing`, since a single process owns the queue); then **resume translation requests**: every request with status Pending/InProgress: if it has no `job_id` (it was a synchronous `/translate/content` call) mark it `Interrupted` (+event); otherwise enqueue a fresh `TranslationJob` and set status Pending with the new job id. (Persisted lines let the job resume where it left off.)

## Setting reactions (executed after any setting write)

Triggered once per write request with the keys that really changed; the first matching group wins. Independent groups each run at most once per request (09 Q34 FIX: a `multiple/set` of Radarr URL+key schedules one sync, and an autosave that does not change the value schedules none).

| Changed key(s) | Reaction (only if **all** keys of the group are non-empty) |
|---|---|
| `radarr_url`, `radarr_api_key` | log; push `SettingUpdate{radarr_settings_completed:"true"}`; persist that setting; schedule `SyncMovieJob` in 1 minute (coalesced with an already pending sync) |
| `sonarr_url`, `sonarr_api_key` | same for Sonarr / `SyncShowJob` |
| `automation_enabled`, `translation_schedule`, `max_translations_per_run` | if `automation_enabled=="true"` (re)register recurring `AutomatedTranslationJob` with `translation_schedule`; else remove it |
| `source_languages` | clear `media_hash` on **all** movies and episodes (forces reprocessing) |
| `movie_schedule`, `show_schedule` | re-register both sync recurring jobs with the new crons |
| `service_type` | Set `use_batch_translation="false"` only when the primary **changes** to a service without batch support (`deepseek`); otherwise leave it (09 Q9 FIX; the original reset it on every save for openai/anthropic/localai/gemini). |
| `use_batch_translation` | if now `"true"` set `ai_context_prompt_enabled="false"` |
| `telemetry_enabled` | **removed** |

(“Non-empty” check reads the DB for the group’s keys: e.g. clearing the Radarr url does nothing.)

Reactions run fire-and-forget after the write; their errors are only logged. All recurring registrations use UTC (09 Q13).

## Automated translation (`AutomatedTranslationJob`)

Settings read: `automation_enabled, translation_cycle, max_translations_per_run, movie_age_threshold, show_age_threshold`.

1. If `automation_enabled=="false"` → log and return; the run reports `Succeeded` (09 Q40 FIX; the original stayed `Processing`).
2. Cycle alternation: `translation_cycle=="true"` → movies first, else shows first; flip the stored value at the start of each run. After the first phase, if translations initiated < max, run the other phase with the remaining budget. (`max_translations_per_run` is parsed with default 0 on error.)
3. **Movies phase**: candidates = movies with `include_in_translation`, ordered by id. Keep an in-memory (process lifetime, not persisted) rotating index; if index ≥ count reset to 0. Scan circularly from the index, at most `count` items or until `limit` translations were *initiated*. For each: skip unless `ShouldProcess` (below); call media processor (05 §5); count it if it returned true. Exceptions per item are logged and skipped. Store the new index (`index mod count`) at the end.
4. **Shows phase**: candidates = episodes with `include_in_translation` whose season is included and whose show is included, ordered by id; same rotation (separate index) and per-item processing. The per-show `translation_age_threshold` overrides the default.
5. Push `Succeeded`.

`ShouldProcess(media, type, customThreshold)`: requires `path` non-null. **Rust (09 Q11 FIX):** the age is taken from the media file’s mtime — the newest video file `{path}/{file_name}.*` in the media directory (subtitle sidecars are ignored) — falling back to `now − date_added` (false if no `date_added`). The original checked for a *file* at `media.path`, which is always a directory, so it always used `date_added`; an upgraded file therefore never waited for the threshold. Threshold = per-item hours if set else default hours setting. Process if age ≥ threshold (hours). A limit of 0 (`max_translations_per_run` is 0 or unparsable) processes nothing.

## Webhook processing (`WebhookJob`)

Only `Download` events enqueue a job. See [webhook responses](02-http-api.md) for validation and ignored events.

1. Refresh the imported media even when the previous library sync already indexed it. Radarr refreshes one movie. Sonarr refreshes the series once per job attempt, then selects the episodes listed in the webhook that belong to that series. See [import refresh](05-domain-logic.md).
2. Run the media subtitle processor for each resolved local ID. It reloads the mapped path and filename, discovers embedded MKV tracks (including ASS) and sidecars, and applies source selection and duplicate checks before queuing translations. Webhooks bypass scheduled inclusion and age filters.
3. If no local IDs resolve, log a warning and finish without translation. A missing upstream movie or series (404) counts as unresolved. Other refresh or processing errors fail the attempt and allow up to three retries.

- `WebhookJob` reports `Processing` and exactly one final state per attempt (09 Q40).
- Only one webhook job executes at a time (lock 2 min).
