# 07 – Data model

Engines: **SQLite (default) and PostgreSQL**, chosen by `DB_CONNECTION` (`sqlite|postgres|postgresql`). *(MySQL/MariaDB, supported by the original, is dropped: 09 decision 15.)* Names are `snake_case`. All DB access must work on both engines. Timestamps are stored as UTC datetimes (on Postgres always normalise to UTC). Every “BaseEntity” table has `id` (auto-increment int PK), `created_at`, `updated_at`; both are maintained by the persistence layer on insert/update (`created_at` set on insert, `updated_at` on every save). Long strings are `TEXT`.

**Decided (09 decision 12): the original migration history is ignored.** The Rust port starts with its own migration history whose **first migration (version 1) creates the current data model** described in this document (the result of all original migrations) and seeds the settings catalogue below. Later Rust migrations are numbered 2, 3, … and tracked in the Rust migrator’s own table (`crates/db/src/migration/m0001_baseline.rs` builds every table, index and seed).

Not required: recognising databases created by the original app, its `version_info` table, the legacy-ORM detection (`__EFMigrationsHistory`), or running the original migrations. Table and column names stay as documented here, so the schema looks the same, but adopting an existing database in place is not a goal.

### Original migration history (reference only)

Kept to explain where each table, column and seed came from. **Do not port these as migrations.**

| Version | Effect |
|---|---|
| 1 | Initial schema: `settings`, `movies` (with `exclude_from_translation`), `shows`, `seasons`, `episodes`, `images`, `path_mappings`, `translation_requests`, `statistics`, `daily_statistics`, `users`. |
| 2 | Seed settings (the bulk of the catalogue below, incl. now-dropped `libretranslate_*`, `deepl_api_key`, `custom_ai_parameters`, `api_key_enabled`, `telemetry_*`; `service_type="libretranslate"`). |
| 3 | `translation_requests.error_message/stack_trace`; tables `translation_request_events` and `translation_request_lines` (cascade FKs); seed `navigate_to_details_on_request="true"`. |
| 4 | Long string columns altered to `TEXT`. |
| 5 | Seed the six `*_request_template` keys (empty); delete `custom_ai_parameters`. |
| 6 | `translation_requests.media_id` (nullable int). |
| 7 | Seed `language_code_format="false"`. |
| 8 | Add `include_in_translation` to movies/shows/seasons/episodes, set to `NOT exclude_from_translation`, drop the old column (except on SQLite). |
| 9 | Seed `radarr_default_include` and `sonarr_default_include` = `"true"`. |
| 10 | SQLite only: drop the legacy `exclude_from_translation` column. |
| 11 | Seed `preserve_line_breaks="false"`. |
| 12 | `translation_request_lines.service`, `matched_source`, `matched_target` (VARCHAR 50), `tier` (int), all nullable. |
| 13 | Seed `max_concurrent_requests="1"`. |
| 14 | Delete `max_concurrent_requests`. |
| 15 | Seed `ai_translated_before="2"`. |
| 16 | `translation_request_lines.start_time`, `end_time` (nullable int, ms). |

The Rust baseline migration seeds only the keys in the catalogue below: none of the dropped keys (`libretranslate_*`, `deepl_api_key`, `custom_ai_parameters`, `api_key_enabled`, `telemetry_*`, `max_concurrent_requests`), and `service_type = ["openai"]`. Whether to keep `statistics.translations_by_model_json` is up to the implementer (nothing reads it).

## Tables

### settings
`key` VARCHAR(255) PK, `value` TEXT NOT NULL. No timestamps. Rows are pre-seeded; the API never creates keys (see catalogue below).

### movies
`id, radarr_id INT NOT NULL, title TEXT, file_name TEXT null, path TEXT null, media_hash TEXT null, date_added DATETIME null, include_in_translation BOOL NOT NULL DEFAULT true, translation_age_threshold INT null (hours), created_at, updated_at`.
(The original’s legacy `exclude_from_translation` column is not part of the Rust schema.)

### shows
`id, sonarr_id, title, path (NOT NULL), date_added null, include_in_translation, translation_age_threshold null, created_at, updated_at`.

### seasons
`id, season_number INT, path TEXT null, show_id FK→shows (CASCADE) idx, include_in_translation, created_at, updated_at`.

### episodes
`id, sonarr_id, episode_number, title, file_name null, path null, media_hash null, season_id FK→seasons (CASCADE) idx, include_in_translation, date_added null, created_at, updated_at`.

### images
`id, type TEXT, path TEXT, show_id FK→shows null CASCADE idx, movie_id FK→movies null CASCADE idx`. No timestamps.

### path_mappings
`id, source_path TEXT, destination_path TEXT, media_type INT (enum ordinal: Movie=0, Show=1, Season=2, Episode=3), created_at, updated_at`. API exposes `mediaType` as the enum **name**.

### translation_requests
`id, job_id TEXT null, media_id INT null, title TEXT, source_language TEXT, target_language TEXT, subtitle_to_translate TEXT null, translated_subtitle TEXT null, media_type INT (enum ordinal), status INT (enum ordinal: Pending=0, InProgress=1, Completed=2, Failed=3, Cancelled=4, Interrupted=5), completed_at null, error_message TEXT null, stack_trace TEXT null, created_at, updated_at`. (`media_id` references movies/episodes by local id depending on `media_type`; no FK.)

### translation_request_events
`id, translation_request_id FK CASCADE idx, status INT, message TEXT null, created_at, updated_at`. Append-only status history; **no consecutive duplicates** — before inserting, if the latest event (by `created_at`, then `id`) has the same status, skip.

### translation_request_lines
`id, translation_request_id FK CASCADE idx, position INT, source TEXT, target TEXT, service VARCHAR(50) null, matched_source VARCHAR(50) null, matched_target VARCHAR(50) null, tier INT null (MatchTier ordinal: Exact=0, AliasEquivalent=1, ScriptEquivalent=2, NeutralEquivalent=3), start_time INT null (ms), end_time INT null (ms), created_at, updated_at`. Written during translation; used for resume and the detail page. Fallback columns are only filled when the tier is not Exact.

### statistics (singleton) / daily_statistics
`statistics`: `total_lines_translated, total_files_translated, total_characters_translated BIGINT default 0; total_movies, total_episodes, total_subtitles INT default 0; translations_by_media_type_json, translations_by_service_json, subtitles_by_language_json, translations_by_model_json TEXT (JSON objects name→int); created_at, updated_at`, plus new `language_pairs_json TEXT` (`"src:tgt"`→count, 09 Q10). `translations_by_model_json` exists in the baseline but is not read or written (optional).
`daily_statistics`: `date DATETIME (UTC midnight), translation_count INT default 0, created_at, updated_at`.
`daily_statistics`: `date DATETIME (UTC midnight), translation_count INT default 0, created_at, updated_at`.

### users
`id, username TEXT (≤100 logical), password_hash TEXT, created_at, last_login_at null`. No `updated_at`. Hash format: `base64(salt16):base64(PBKDF2-HMAC-SHA256(password, salt, 100000 iterations, 32 bytes))`. A password edited through `PUT /api/auth/users/{id}` uses the same format (09 Q1 FIX; the original wrote a bcrypt hash and the user could no longer log in).

### Job tables (new; 09 decision 3)
The original used a library-owned store. The Rust port adds these tables to the app schema in the baseline migration (behaviour in 04 §Execution model):
- `jobs`: `id` (TEXT PK, UUID — stored as `translation_requests.job_id`), `job_type` TEXT, `queue` TEXT, `args` TEXT (JSON; ids only, plus the versioned policy envelope described in 04 §Execution model), `state` INT (`Enqueued=0, Processing=1, Succeeded=2, Failed=3, Cancelled=4`), `attempt` INT, `max_attempts` INT, `run_at` DATETIME, `started_at`/`finished_at`/`heartbeat_at` DATETIME null, `error` TEXT null, `recurring_job_id` TEXT null, `created_at`, `updated_at`. Index `(state, queue, run_at)`. There is no `unique_key` column: pending-job coalescing works by scanning pending rows inside a producer transaction (09 Q34).
- `recurring_jobs`: `id` TEXT PK (= job type name, e.g. `SyncMovieJob`), `cron` TEXT, `queue` TEXT, `job_type` TEXT, `args` TEXT null, `time_zone` TEXT default `UTC`, `next_run_at`, `last_run_at` null, `last_job_id` null, `created_at`, `updated_at`.
- `job_locks`: `name` TEXT PK, `owner` TEXT, `locked_until` DATETIME.

`GET /api/schedule/jobs` is built from `recurring_jobs` joined with each row’s `last_job_id` job state (fixes 09 Q32 FIX). All job times are UTC (09 Q13).

## Settings catalogue

`E` = value stored **encrypted** (reversible symmetric encryption with an app key, 08). Defaults are the migration seeds. Booleans are the strings `"true"/"false"`.

**Integrations**: `radarr_url` ``, `radarr_api_key` E ``, `radarr_default_include` `true`, `radarr_settings_completed` `false`; same four for `sonarr_*`.

**Languages & service**: `source_languages` `[]` and `target_languages` `[]` (JSON arrays of `{"name","code"}`); `service_type` JSON array of provider ids, default **`["openai"]`** (09 decision 1; the original default `libretranslate` is out of scope), `language_code_format` `false`, `locale` `en`, `theme` `lingarr`.

**Per provider**: `openai_model`, `openai_api_key` E, `openai_request_template`; `anthropic_model`, `anthropic_api_key` E, `anthropic_version`, `anthropic_request_template`; `gemini_model`, `gemini_api_key` E, `gemini_request_template`; `deepseek_model`, `deepseek_api_key` E, `deepseek_request_template`; `local_ai_model`, `local_ai_endpoint`, `local_ai_api_key` E, `local_ai_chat_request_template`, `local_ai_generate_request_template`. All seeded as empty strings. *(Dropped: `libretranslate_url`, `libretranslate_api_key`, `deepl_api_key`, `custom_ai_parameters`.)*

**AI prompts**: `ai_prompt` = `Translate from {sourceLanguage} to {targetLanguage}, preserving the tone and meaning without censoring the content. Adjust punctuation as needed to make the translation sound natural. Provide only the translated text as output, with no additional comments.`; `ai_context_prompt_enabled` `false`; `ai_context_prompt` = `Use the CONTEXT to translate the TARGET line.\n\n[TARGET] {lineToTranslate}\n\n[CONTEXT]\n{contextBefore}\n{lineToTranslate}\n{contextAfter}\n[/CONTEXT]` (the `\n` are real newlines); `ai_context_before` `2`; `ai_context_after` `2`; `ai_translated_before` `2`.

**Request behaviour**: `use_batch_translation` `false`, `max_batch_size` `0`, `request_timeout` `5`, `max_retries` `5`, `retry_delay` `1`, `retry_delay_multiplier` `2`, `navigate_to_details_on_request` `true`.

**Subtitle output**: `fix_overlapping_subtitles` `false`, `strip_subtitle_formatting` `false`, `preserve_line_breaks` `false`, `add_translator_info` `false`, `remove_language_tag` `false`, `use_subtitle_tagging` `false`, `subtitle_tag` `lingarr`, `ignore_captions` `false`.

**Validation**: `subtitle_validation_enabled` `false`, `…_maxfilesizebytes` `1048576`, `…_maxsubtitlelength` `500`, `…_minsubtitlelength` `2`, `…_mindurationms` `500`, `…_maxdurationsecs` `10`.

**Automation**: `automation_enabled` `false`, `translation_schedule` `0 4 * * *`, `max_translations_per_run` `10`, `translation_cycle` `false` (internal toggle), `movie_schedule` `0 4 * * *`, `show_schedule` `0 4 * * *`, `movie_age_threshold` `0`, `show_age_threshold` `0`.

**Auth**: `auth_enabled` `false`, `onboarding_completed` `false`, `api_key` E ``. *(Legacy `api_key_enabled` is not seeded.)*

**Removed**: `telemetry_enabled`, `telemetry_last_submission`, `telemetry_last_reported_*`, `max_concurrent_requests` (already deleted by migration 14).

The SPA requests this exact list on load (the Leptos `crates/web/src/state/keys.rs` mirrors it); missing keys come back absent. Remove the dropped keys from the list, otherwise the UI shows undefined values. `source_languages`/`target_languages` are parsed as JSON by the UI and must therefore always hold valid JSON.

## Behaviours attached to storage

- Setting reads are cached (30 min sliding / 1 h absolute) and invalidated on write for that key only.
- Encrypted settings: values written via the “encrypted” API or env overrides; reads decrypt. Encrypted keys: `api_key, radarr_api_key, sonarr_api_key, openai_api_key, anthropic_api_key, gemini_api_key, deepseek_api_key, local_ai_api_key`.
- **Decided (09 decision 5):** AES-256-GCM. Stored value = `v1:` + base64(12-byte random nonce ‖ ciphertext ‖ tag); key = 32 random bytes in a key file under `ENCRYPTION_KEYS` (default `/app/config/keys`), created with mode 0600 on first start if missing. Empty string is stored as empty (not encrypted).
- **Decryption failure** (wrong key, missing `v1:` prefix, corrupt value): log a warning naming the key and treat the value as **empty**. Never return ciphertext to the SPA. *(The original returned the stored value unchanged and re-encrypted plaintext values at startup; both are dropped. Importing values encrypted by the original app is out of scope.)*
- `GET /api/setting/{key}` and `multiple/get` return stored values as is (ciphertext for encrypted keys), like the original; the SPA reads secrets only through `multiple/encrypted/get`.
- Cascade rules: deleting a show removes seasons, episodes, images; deleting a season removes episodes; deleting a request removes events and lines.
- Search is case-insensitive substring on `title`.
- Pagination: `skip = (page-1)*pageSize`, default page size 20; total count taken before paging.
