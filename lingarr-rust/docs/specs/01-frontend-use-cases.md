# 01 – Frontend use cases

> **Decided (09 decision 13):** this document is the spec for the **Leptos UI that replaces the Vue SPA** (`crates/web`). The new UI covers every use case and behaviour below; its visual design differs from Vue (the theme list in G6 is kept). Mentions of “the SPA”, Vue components, axios or Pinia describe the original and serve as reference only. The REST API (02) and SSE stream (03) are the contract between UI and server. Where this document says “keep the SPA”, read “serve the Leptos app’s static build”.

The Leptos CSR app (built by Trunk into static `index.html`, `.wasm`, `.js` and CSS) is served by the server at `/` (or under `BASE_PATH`). The server falls back to `index.html` for any path not starting with `/api` (injecting `<base href="{BASE_PATH}/">` after `<head>` when `BASE_PATH` is set) and serves assets without the fallback. The app reads `document.baseURI` at startup and uses it as the router base and for every HTTP/EventSource URL (`crates/web/src/base.rs`).

Real-time updates use **SSE** (`GET /api/events`, see 03), replacing the original SignalR hubs. The web crate keeps one `EventSource` per tab (`crates/web/src/events.rs`); where this document says “real-time connection” or names an event, it refers to that stream.

Telemetry UI (onboarding step, Telemetry settings page/nav item, `telemetry_enabled` toggle) is **removed** from scope. Non-AI provider choices are removed from the services dropdown. The `locale` setting stays seeded but unused: the UI is English-only (09 decision 13).

## Global behaviour

| ID | Behaviour |
|---|---|
| G1 | **Route guard**: routes under `/` require auth (meta `authenticated`). Guard calls `GET /api/auth/authenticated` once (cached true afterwards); a `requiresOnboarding:true` answer redirects to `/auth/onboarding`, anything else that isn't `authenticated:true` to `/auth/login` (the original relied on a later 403). A cached `false` is cleared when the login/onboarding page mounts, so the next protected navigation checks again. |
| G2 | **HTTP interceptor**: response `403` with body `{onboardingRequired:true}` → hard-navigate to `/auth/onboarding`. Response `401` (and current path not login/onboarding) → hard-navigate to `/auth/login`. |
| G3 | **Main layout load** (on mount): load all settings + all encrypted settings (two bulk calls), apply theme; load version info; load active translations; open the shared event stream (`/api/events`, 03). On every (re)connect after the first the layout reloads active translations and the current page reloads what it shows (the first `open` follows the mount load). |
| G4 | **Settings sync**: `SettingUpdate {key,value}` events overwrite the local setting (so e.g. `radarr_settings_completed` flips live). Encrypted keys never arrive on the stream. |
| G5 | **Sidebar**: Dashboard, Movies, TV Shows, Translations (badge with count of active = Pending+InProgress), Settings. Shows poster of last-selected movie/show (`GET /api/image/{type}{imagePath}`), and a version badge: `Development` (amber) if `isDevelopment`, `Update X is available` (green) if `newVersion`, else `Version: X`. |
| G6 | **Theme** switcher (header): the 14 themes of the original client (`lingarr, solarized-light, solarized-dark, dracula, nord, monokai, material-dark, gotham, gruvbox, cyberpunk-neon, horizon, sonarr, radarr, bazarr`; `crates/web/src/state/theme.rs`); persisted as setting `theme` and in browser localStorage; applied as CSS class on `<html>`. |
| G7 | **Settings autosave pattern**: each input validates client-side; when valid it saves via setting API after a 1 s debounce and shows a transient “saved” notification. Invalid values are kept locally but not sent. URL settings for radarr/sonarr have trailing `/` stripped (so the slash disappears from the field after the save). Array-valued JSON settings are only saved if every object field is non-empty. |
| G8 | **Input validators**: `number` (JavaScript `Number()` semantics: blank/whitespace is not sent, `Infinity`, `1e3` and `0x1F` count as valid), `string` (min/max length), `url` (`^(http|https)://host(:port)?(/path)?`), `cron` (5-field, month/day names, `?` in one day field, no seconds, no `@daily`). |

## Onboarding & authentication

| ID | Use case | Flow / rules |
|---|---|---|
| A1 | **First-run onboarding** (`/auth/onboarding`) | Steps: (1) choose authentication on/off (default off, warning text when off) → (2, only if on) create first user (username ≥2 chars, password ≥4, confirmation must match) → (final) summary → “Go to Dashboard”. *(The telemetry step is removed.)* On completion: if auth on → `POST /api/auth/signup`; then `POST /api/auth/apikey/generate`; then `POST /api/auth/onboarding {enableUserAuth:"true"/"false"}`; reload settings (a failed reload does not fail onboarding); go to dashboard. Back button supported; errors displayed from `message`. |
| A2 | **Login** (`/auth/login`) | username+password → `POST /api/auth/login`; success → dashboard; failure shows `message` or “Invalid username or password”. |
| A3 | **Logout** | Visible in settings sidebar only if `auth_enabled=="true"`; `POST /api/auth/logout` then go to login. |
| A4 | **Enable/disable authentication** (Settings → Authentication) | Toggling on first calls `GET /api/auth/users/any`; if no users, refuse with message “There are currently no users. Create a user before enabling authentication.” Otherwise saves `auth_enabled`. Disabling needs no check. |
| A5 | **User management** | List users (username, last login in UTC (`YYYY-MM-DD HH:MM UTC`) or “Never”); create (username ≥2, password ≥4+confirm); edit (username, optional new password); delete with confirm dialog (Delete button hidden when only one user exists; server also refuses). Success toast auto-clears after 3 s. |
| A6 | **API key** | Card visible only when auth enabled. Button “Generate API Key” (re)generates and stores it (`POST /api/auth/apikey/generate` then saves it again through the encrypted setting `api_key`, which the server already stored); shows key and a curl example using header `X-Api-Key` and the real base URI. |

## Dashboard (`/`)

| ID | Use case |
|---|---|
| D1 | **View statistics**: cards “Movies” and “TV Shows” (total vs translated count, from `translationsByMediaType.Movie` / `.Episode`); metrics Lines Translated, Files Processed, Characters Translated; per-service counts (`translationsByService`); language chart of last N days (`GET /api/statistics/daily/30` default, bars of `translationCount` per date plus a 7-day moving-average line; date labels are UTC `Oct 19`, numbers group as `1,234,567`); “Available Subtitles” counts per language (`subtitlesByLanguage`, uppercased code). Loading/error/“No statistics available” states. |
| D2 | **Reset statistics** (confirm dialog) → `POST /api/statistics/reset`, then reload. |
| D3 | Dashboard also contains a static About card (the original ChangeLog/Roadmap components, no backend). |

## Movies (`/movies`) and TV Shows (`/shows`)

Both pages show the “No Media Found” panel (button → integration settings) unless `radarr_settings_completed` / `sonarr_settings_completed` is `"true"`.

| ID | Use case | Rules |
|---|---|---|
| M1 | **List/search/sort/paginate** | `GET /api/media/movies|shows?pageNumber&searchQuery&orderBy&ascending` (page size fixed server default 20). Only search edits are debounced (300 ms); sort and page changes apply at once. Setting a non-empty search resets to page 1; clearing it keeps the page. Sort by `Title` or `DateAdded`, asc/desc. Pagination component shows “Page x of y / n items”. Manual reload button. |
| M2 | **Include/exclude one item** | Toggle → `POST /api/media/include {mediaType,id,include}` with `mediaType` `Movie`, `Show`, `Season` or `Episode` (episodes have their own toggle in the expanded season table). The flag changes locally before the POST (the original updated after; a failed POST reloads the list). For shows the UI cascades the flag to all loaded seasons/episodes locally (server cascades persistently); seasons cascade to episodes; an episode toggle affects only that episode. Then refresh include summary. |
| M3 | **Include all / Exclude all** | Buttons → `POST /api/media/include/all {mediaType,include}` then refetch list. |
| M4 | **Include summary** “X/Y included” | `GET /api/media/include/summary?mediaType=Movie|Show`. |
| M5 | **Per-item translation age delay (hours)** | Numeric input → `POST /api/media/threshold {mediaType,id,hours}` (Movie or Show only). A blank or non-integer value sends nothing (the request's `hours` is an `i32`, so the API cannot clear a threshold; the original sent the raw string). |
| M6 | **Show drill-down** | Click show row to expand seasons (season 0 labelled “Specials”); expanding a season loads its subtitles via `POST /api/subtitle/all {path: season.path}` (sent with no-cache headers) and renders episodes with subtitle badges whose file name contains the episode file name (case-insensitive) and have a non-empty language, sorted by language. A season without a path makes no request and shows no badges. Season include toggle cascades to its episodes. |
| M7 | **Subtitle badges** | `LANG` uppercased plus ` - CAPTION` when present; **embedded** (extracted from MKV) badges are visually highlighted. Movie rows get subtitles inline from the list response. |
| M8 | **Translate one subtitle** | Click badge → menu “Translate to …” listing `target_languages` setting → `POST /api/translate/file`. Response `{jobId}` is the *translation-request id*. If `navigate_to_details_on_request=="true"` navigate to `/translations/{id}`, else show a toast (the original's tooltip). Refreshes active translations. |
| M9 | **Bulk translate** | “Translate multiple” enters select mode with checkboxes (+ select-all for the current page; the id selection survives paging). “Translate (N)” menu picks a target language → `POST /api/translate/bulk {mediaIds,targetLanguage,mediaType}` (Movie or Show). Selection cleared afterwards; a failure keeps it. |
| M10 | **Active translation badges** | Per movie/show/episode shows “N running / N pending” from the global active-translations list (a show aggregates its seasons’ and episodes’ entries); the count is always shown, also for 1. |
| M11 | Toggle “Open details on request” persists `navigate_to_details_on_request`. |

## Translations (`/translations`, `/translations/:id`)

| ID | Use case | Rules |
|---|---|---|
| T1 | **List requests** | `GET /api/translationRequest/requests?pageNumber&searchQuery&orderBy&ascending` (default `CreatedAt`, `ascending=false` = newest first; 09 Q5 FIX); columns title, source, target, status, progress bar (shown whenever the status is InProgress), completed-at, actions. Sort by CreatedAt / CompletedAt / Title; search by title. Live-updated by `RequestProgress` events (a finished status is never overwritten by a non-final status). |
| T2 | **Actions per row** | View details; **Cancel** (when Pending/InProgress); when not Pending/InProgress: **Resume** (only if Failed/Cancelled/Interrupted; reuses translated lines), **Retry** (start over), **Remove**. All POST the whole request object (only `id` is used). Every action reloads the page, so the result of a server-side refusal (Q27/Q28) is what is shown. |
| T3 | **Bulk delete** | Select mode + “Delete (N)” loops `remove` then refetch. Any row can be selected, **including Pending/InProgress ones**; the server cancels an active request first and pushes `ActiveTranslations` (09 Q27 FIX). |
| T4 | **Detail page** | `GET /api/translationRequest/{id}` shows status, languages, media type, created/completed time, subtitle path, error message + collapsible stack trace, progress (100 % when Completed), and a live “Translated Lines” table (#, start, end as `hh:mm:ss.mmm`, source, target, service) newest first, with the latest two rows by arrival order highlighted (also right after load). Live via `RequestProgress` and `LineTranslated` events filtered by request id; every event for the id is applied (also a resume started in another tab). “Not Found” on 404. |

## Settings (`/settings/*`)

Settings sidebar: Integrations, Mapping, Authentication, Services, Subtitle, Automation, Tasks, Logs *(Telemetry removed)*; Logout when auth is on. **Decided (09 decision 11):** “Mapping” is a sidebar entry after Integrations (implemented in `crates/web/src/components/layout/settings_layout.rs`).

| ID | Page | Use cases |
|---|---|---|
| S1 | Integrations | Radarr/Sonarr: URL (validated), API key (exactly 32 chars, stored encrypted), “Include new imports by default” toggles (`radarr_default_include`, `sonarr_default_include`). Link to Tasks. **Webhook instructions** card: URLs `{base}/api/webhook/radarr` and `/sonarr`, built from `document.baseURI` (so they **include `BASE_PATH`**), and a note that the `X-Api-Key` header is required when auth is on (09 Q36 FIX). |
| S2 | Services | Ordered list of translation services: row 0 “Primary”, others “Fallback n”; each row: select service (no duplicates across rows), configure-credentials button, move up/down, remove (disabled when only one), “Add fallback service”. Saved as `service_type` JSON array. Per-provider config panel (below). “Open Request Settings” button (AI providers only) → S3. Source/target language pickers (multi-select, searchable; list from `GET /api/translate/languages`; retry panel if loading fails) saved as JSON arrays of `{name,code}` in `source_languages` / `target_languages`. Adding a second target while `remove_language_tag` is on is rejected by the server and the reason is shown (09 Q37). |
| S2a | Provider panels | **OpenAI / Anthropic / Gemini / DeepSeek**: API key (password, required) + model dropdown (lazy-loaded from `GET /api/translate/models?service=<id>` on open; message shown if empty), so every panel lists its own models (09 Q24, decision 10); Anthropic additionally has **Version** (required text, the `anthropic-version` header). **OpenAI-compatible (“LocalAI”)**: Address (URL, e.g. `http://ollama:11434/v1/chat/completions` or `/api/generate`), Model (free text), API key (optional). Warning text: AI is costly; keep automation off. |
| S2b | Translation request | Batch toggle (shown only if the **primary** service is an AI provider with batch support; see 06), batch size, request timeout (minutes), max retries, retry delay (s), delay multiplier. |
| S3 | Request template page (`/settings/request-template/:service`) | Tabs per configured AI service (OpenAI, Anthropic, Custom, Gemini, DeepSeek). (a) **System prompt** (`ai_prompt`, must contain `{sourceLanguage}` and `{targetLanguage}`); (b) **Context prompt** (only when batch is off): enable toggle, prompt template (`ai_context_prompt`, placeholders `{sourceLanguage}`/`{targetLanguage}` required; `{lineToTranslate}`, `{contextBefore}`, `{contextAfter}`, `{translatedBefore}` optional), counts for context before/after/translated-before; (c) **Request body template** editor (visual JSON tree builder or raw JSON), presets loaded from `GET /api/requesttemplate/defaults`, live preview with sample values, “Language format” toggle (`language_code_format`: `Code (en)` vs `Name (English)`). Raw JSON is saved only when it parses, minified. Text editors save after the 1 s debounce and never overwrite the text the user is editing. LocalAI picks the chat template if endpoint (trimmed, no trailing `/`) ends with `completions`, else the generate template. |
| S4 | Subtitle | Toggles: ignore_captions (“skip translation if target subtitle with caption tags exist”), fix_overlapping_subtitles, strip_subtitle_formatting, preserve_line_breaks, add_translator_info, remove_language_tag, use_subtitle_tagging (+ `subtitle_tag` text). **Validation** card: enable + min duration ms (presets 100/500/1000/1500), max duration s, min length, max length, max file bytes (presets 512 KB, 1 MB, 1.5 MB, 2 MB; the seeded value is 1 MiB, 07). |
| S5 | Automation | Indexing crons `movie_schedule`, `show_schedule`; automation toggle `automation_enabled`; `translation_schedule` cron; `max_translations_per_run`; default age delay hours `movie_age_threshold`, `show_age_threshold`. |
| S6 | Mapping | Table of path mappings {sourcePath, destinationPath, mediaType Movie|Show}; add/remove rows; directory-picker modal (`GET /api/directory/get?path=`) navigating folders with breadcrumbs (root `/`, “...” = up, double-click enters, single-click highlights, Select confirms); Save → `POST /api/mapping/set` (replaces all). A reconnect reload never overwrites unsaved edits. |
| S7 | Tasks | Table of recurring jobs (id, current state, last/next execution) with reload and per-row “Run” → `POST /api/schedule/job/start {jobName}`; state cell updates live from `JobStateUpdated` events on the shared stream. `currentState` is the state of `lastJobId` when there is one (09 Q32 FIX). |
| S8 | Logs | Opens SSE `/api/logs/stream`; filter by level (all/information/warning/error), Export to text file (current level, colour markup stripped), toggle auto-scroll, clear; log message highlighting: `|Green|x|/Green|`, `|Red|`, `|Orange|` colour tags and quoted `'ENV_VAR'` tokens; auto-reconnect after 5 s on error. |

## Non-UI actors (use cases outside the SPA)

| ID | Actor | Use case |
|---|---|---|
| X1 | Radarr/Sonarr webhook | Intended for “On import/upgrade”. The original never checked the event type, so Test, Grab, Rename and Delete events triggered processing too. **Rust (09 Q35 FIX):** only `Download` (import/upgrade) events with a valid movie id (Radarr) or series id plus episodes (Sonarr) are processed; `Test` answers 200 and does nothing. |
| X2 | External API clients (e.g. a subtitle-fetching tool) | Use `X-Api-Key` to call `/api/translate/content|line|file|bulk`, etc. |
| X3 | Scheduler | Periodic sync of Radarr/Sonarr and automated translation (04). |
