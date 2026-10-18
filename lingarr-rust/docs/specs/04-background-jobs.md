# 04 – Background jobs, scheduling, startup & recovery

## Execution model (requirements)

- A persistent job store (survives restart) with **named queues** processed by a worker pool. Queue priority order: `movies, shows, system, translation, webhook, default`. Worker count = env `MAX_CONCURRENT_JOBS` (default **1**, so by default all jobs run strictly one after another).
- Jobs: fire-and-forget (enqueue), delayed (“run in 1 minute”), recurring (5-field cron; UTC unless stated), cancel/delete queued or running job by id, trigger recurring job on demand, per-job “disable concurrent execution” lock with a timeout, per-job automatic retry count.
- Job store must expose: recurring job list (id, cron, queue, method, next/last execution, last job id/state, created, timezone), processing jobs, per-job state lookup (Succeeded/Failed/Scheduled/Enqueued else Planned).
- In the original the job store is a library-owned schema (separate sqlite file `Hangfire.db`; `_hangfire*` tables on MySQL/Postgres).
- **Decided (09 decision 3): an in-house queue stored in the app database** (same engine and connection pool, no separate file, `DB_HANGFIRE_SQLITE_PATH` dropped). Schema in 07 §Job tables. Requirements it must meet:
  - **Claiming:** a worker atomically claims the oldest `Enqueued` job whose `run_at <= now`, ordered by queue priority (`movies, shows, system, translation, webhook, default`), then `run_at`, then `id`. Use `UPDATE … WHERE id = (SELECT … LIMIT 1)` with a compare-and-set on `state`; `FOR UPDATE SKIP LOCKED` on Postgres. SQLite relies on its single writer.
  - **Per-job-type locks** (“disable concurrent execution” with timeout): a row in `job_locks(name, locked_until, owner)`. A job whose lock is held is not started; it is re-queued with `run_at = now + a few seconds` until the timeout passes. A lock past `locked_until` is considered stale and can be taken.
  - **Retries:** on failure, if `attempt < max_attempts` set `Enqueued` with an exponential `run_at`; else `Failed` with the error text.
  - **Cancellation:** `cancel(job_id)` sets `state = Cancelled` for a queued job. For a running job it also fires that job’s in-process cancellation token; jobs check it between units and pass it into HTTP calls.
  - **Recurring jobs:** `recurring_jobs(id, cron, queue, job_type, args, time_zone='UTC', next_run_at, last_run_at, last_job_id)`. A scheduler loop (every ~15 s) enqueues each due recurring job once and advances `next_run_at` with a 5-field cron parser. “Trigger now” enqueues immediately and records `last_job_id`.
  - **Restart-survival:** everything above lives in the DB. A running job has `heartbeat_at` refreshed every ~30 s.
  - **Retention:** delete final-state jobs older than 7 days (in `CleanupJob`).
- Job context: each job knows its own type name and job id (used for `JobStateUpdated` and stored as `translation_requests.job_id`).
- Job arguments: the original serialises the **whole `TranslationRequest` entity** (a snapshot taken at enqueue time) and the webhook payload as job arguments. A Rust job should carry only the request id (and reload the row) and the minimal webhook ids.

## Job catalogue

| Job | Queue | Trigger | Retries | Lock (timeout) | Behaviour |
|---|---|---|---|---|---|
| `SyncMovieJob` | movies | recurring `movie_schedule` (default `0 4 * * *`); on-demand; delayed 1 min after Radarr settings complete | 0 | 5 min | Push `Processing`; fetch all movies from Radarr (`GET /api/v3/movie/`); if fetch returned nothing return; in **one DB transaction**: upsert each movie (batches of 100 saved), then delete movies whose Radarr id no longer exists (and their images); push `Succeeded`. Any exception → push `Failed`, log, swallow. |
| `SyncShowJob` | shows | recurring `show_schedule`; on-demand; delayed 1 min after Sonarr settings complete | 0 | 5 min | Same pattern with Sonarr (`GET /api/v3/series/`), upsert shows/seasons/episodes (batches of 100 shows), then delete shows not in Sonarr (cascade seasons, episodes, images). |
| `AutomatedTranslationJob` | translation | recurring `translation_schedule` (UTC) **only while** `automation_enabled=="true"`; on-demand | 0 | 10 min | See §Automated translation. |
| `TranslationJob` | translation | one per translation request | 0 | – | See 05 §7. |
| `WebhookJob` | webhook | webhook endpoints | 3 | 2 min | See §Webhook processing. |
| `StatisticsJob` | system | recurring daily, cron `0 0 * * *` (UTC) | 0 | – | Recompute `statistics.total_movies`, `total_episodes`, `total_subtitles`, `subtitles_by_language`: for each movie with a path count sidecar subtitles in its folder (language bucket by parsed language; embedded MKV tracks are **not** counted here – uses the sidecar scan only); for each show season with a path (skipping seasons whose path starts with an already processed path) count sidecar subtitles; `total_episodes` = episode row count. Directory-not-found → push `Failed` but continue. Overwrites `subtitles_by_language` entirely (this erases `src:tgt` pair counters – see quirks). |
| `CleanupJob` | system | recurring weekly, cron `0 0 * * 0` (Sunday 00:00 UTC) | 0 | – | Delete translation requests with `created_at` older than 7 days (events/lines cascade), **whatever their status** — Pending/InProgress rows (e.g. long-resumed ones, which keep their original `created_at`) are deleted too, and deleting Completed rows removes the media processor’s duplicate guard (09 Q26). |
| ~~`TelemetryJob`~~ | – | **removed** | | | |

Jobs report `Processing` at start and `Succeeded`/`Failed`/`Cancelled` at the end via `JobStateUpdated` (03), with these exceptions in the original: `WebhookJob` reports nothing; `AutomatedTranslationJob` stays at `Processing` when automation is disabled or when it throws; `CleanupJob` stays at `Processing` when it throws; `StatisticsJob` may push `Failed` (directory not found) and later `Succeeded` in the same run (09 Q40). A Rust port should always send exactly one final state.

Recurring jobs registered at startup: `SyncMovieJob`, `SyncShowJob` (cron from settings, *default timezone* i.e. server local), `AutomatedTranslationJob` (if enabled; UTC at startup, but **server local** when re-registered after a setting change), `CleanupJob`, `StatisticsJob`. Use UTC for all of them in Rust (09 Q13). If automation is disabled at startup, a recurring `AutomatedTranslationJob` left in the persistent store from an earlier run is not removed (it then exits immediately because automation is off).

## Startup sequence

1. Create DB schema/migrate (07). *(The original then re-encrypted plaintext secrets; dropped: the Rust app never stores plaintext secrets because env overrides are encrypted on write — 09 Q23.)*
2. **Startup service** (before serving): (a) normalise `service_type` to a JSON array. Parsing rules: blank → `[<default>]`; a value not starting with `[` (after leading whitespace) → `[value]`; a JSON array with ≥1 entry → as is; `[]` or malformed JSON → `[<default>]` (warning logged). The original default is `libretranslate`, which is out of scope — replace it with the new default and also migrate stored values that name removed providers (09 decision 9); (b) apply environment variable overrides to existing setting rows (08 table; `<VAR>_FILE` wins over `<VAR>`; file content right-trimmed of CR/LF; `SERVICE_TYPE` is normalised; only existing keys are updated; values for encrypted keys are **encrypted on write**, 09 Q23; the original wrote them as plain text); (c) for radarr and sonarr: if both url and api-key settings are non-empty set `*_settings_completed="true"`.
3. After the server has started (**schedule initialisation**): register recurring jobs (above); then **delete every job stuck in “processing”** (orphans from a crash; in Rust: every job with `state = Processing`, since a single process owns the queue); then **resume translation requests**: every request with status Pending/InProgress: if it has no `job_id` (it was a synchronous `/translate/content` call) mark it `Interrupted` (+event); otherwise enqueue a fresh `TranslationJob` and set status Pending with the new job id. (Persisted lines let the job resume where it left off.)

## Setting reactions (executed after any setting write)

Triggered with the key that changed; first matching group wins:

| Changed key(s) | Reaction (only if **all** keys of the group are non-empty) |
|---|---|
| `radarr_url`, `radarr_api_key` | log; push `SettingUpdate{radarr_settings_completed:"true"}`; persist that setting; schedule `SyncMovieJob` in 1 minute |
| `sonarr_url`, `sonarr_api_key` | same for Sonarr / `SyncShowJob` |
| `automation_enabled`, `translation_schedule`, `max_translations_per_run` | if `automation_enabled=="true"` (re)register recurring `AutomatedTranslationJob` with `translation_schedule`; else remove it |
| `source_languages` | clear `media_hash` on **all** movies and episodes (forces reprocessing) |
| `movie_schedule`, `show_schedule` | re-register both sync recurring jobs with the new crons |
| `service_type` | Original: if the **primary** service is one of `openai, anthropic, localai, gemini` set `use_batch_translation="false"` (disables batch every time the service type is saved, even if the primary didn’t change – 09 Q9). **Decided:** set `use_batch_translation="false"` only when the primary **changes** to a service without batch support (`deepseek`); otherwise leave it. |
| `use_batch_translation` | if now `"true"` set `ai_context_prompt_enabled="false"` |
| `telemetry_enabled` | **removed** |

(“Non-empty” check reads the DB for the group’s keys: e.g. clearing the Radarr url does nothing.)

Reactions run **once per written key**: a `multiple/set` that writes `radarr_url` and `radarr_api_key` together triggers the Radarr reaction twice (two delayed syncs), and every valid autosave of either field schedules another sync (09 Q34). Reactions run fire-and-forget after the write; their errors are only logged. The `automation` re-registration uses the server-local timezone (see above).

## Automated translation (`AutomatedTranslationJob`)

Settings read: `automation_enabled, translation_cycle, max_translations_per_run, movie_age_threshold, show_age_threshold`.

1. If `automation_enabled=="false"` → log and return (no state push beyond `Processing`).
2. Cycle alternation: `translation_cycle=="true"` → movies first, else shows first; flip the stored value at the start of each run. After the first phase, if translations initiated < max, run the other phase with the remaining budget. (`max_translations_per_run` is parsed with default 0 on error.)
3. **Movies phase**: candidates = movies with `include_in_translation`, ordered by id. Keep an in-memory (process lifetime, not persisted) rotating index; if index ≥ count reset to 0. Scan circularly from the index, at most `count` items or until `limit` translations were *initiated*. For each: skip unless `ShouldProcess` (below); call media processor (05 §5); count it if it returned true. Exceptions per item are logged and skipped. Store the new index (`index mod count`) at the end.
4. **Shows phase**: candidates = episodes with `include_in_translation` whose season is included and whose show is included, ordered by id; same rotation (separate index) and per-item processing. The per-show `translation_age_threshold` overrides the default.
5. Push `Succeeded`.

`ShouldProcess(media, type, customThreshold)`: requires `path` non-null. The code checks for a **file** at `media.path` and uses its last-write time if it exists, else now − `date_added` (false if no `date_added`). Because `media.path` is always a **directory**, the file check always fails, so the effective rule is: **age = now − `date_added`**. For movies `date_added` is when the movie was added to Radarr (not when the file was imported), so an upgraded file never waits for the threshold (09 Q11). Threshold = per-item hours if set else default hours setting. Process if age ≥ threshold (hours). A limit of 0 (`max_translations_per_run` is 0 or unparsable) processes nothing.

## Webhook processing (`WebhookJob`)

- The payload’s event type is ignored: Test, Grab, Rename, Delete etc. are processed like an import (09 Q35). A Rust port should process only import/upgrade events (Radarr `Download`, Sonarr `Download`) and answer 200 to `Test` without doing anything.
- `WebhookJob` sends no `JobStateUpdated` events.

- **Radarr** `{movie:{id,title}}`: resolve local movie id via “get-or-sync” (05 §2); 0 → warn and stop. Load movie; run media processor for it. Errors logged and rethrown (job retry ×3).
- **Sonarr** `{series, episodes:[{id}]}`: for each episode id: get-or-sync episode (05 §2), skip if 0, load episode, run media processor. Errors rethrown.
- Only one webhook job executes at a time (lock 2 min).
