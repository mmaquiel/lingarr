# 02 – HTTP API contract

All routes are under `/api`. Responses JSON (camelCase, nulls omitted, enums as strings) unless noted. Frontend reads error text from `data.message` on failure.

## Authorization model (applies to every controller unless stated)

Order of checks per request:
1. Endpoint marked **Anonymous** → allow.
2. If setting `onboarding_completed != "true"` → **403** `{message:"Onboarding required", onboardingRequired:true}`.
3. If `auth_enabled == "false"` → allow.
4. Allow if the session cookie is valid **or** header `X-Api-Key` equals the stored API key (decrypted; non-empty).
5. Else **401** `{message:"Authentication required", authenticated:false}`.

Cookie `Lingarr.Auth`: HttpOnly, SameSite=Lax, secure policy “same as request”, 7 days sliding expiry (renewed, like ASP.NET, only on a request made after more than half of the lifetime has passed), persistent; a cookie whose user no longer exists is rejected (09 Q45). Login redirects must be 401 (never a 302).

Note: webhook endpoints are protected like everything else (Radarr/Sonarr must be configured with the API key header if auth is on).

## Auth — `/api/auth`

| Method & path | Anon | Body → Response |
|---|---|---|
| POST `/login` | yes | `{username,password}` → 200 + sets cookie; 400 `{message}` if either blank; 401 `{message:"Invalid username or password"}`. Updates `lastLoginAt`. Cookie principal carries user id + name. |
| POST `/signup` | yes | `{username,password}` (username ≥2, password ≥4 else 400 `{message}`) → creates user, signs in, 200. Unhandled error → 500 `{message:"An error occurred during signup"}`. Original: anonymous even after onboarding. **Decided (09 Q2):** anonymous only until onboarding is completed; same for `/onboarding` and `/apikey/generate`. |
| GET `/authenticated` | yes | If onboarding not completed → 200 `{authenticated:false, requiresOnboarding:true}`. If `auth_enabled=="false"` → 200 `{authenticated:true, authType:"disabled", requiresOnboarding:false}`. If no valid cookie → 401 `{authenticated:false, requiresOnboarding:false}`. Else 200 `{authenticated:true, authType:"Cookie", requiresOnboarding:false}`. |
| POST `/logout` | no | clears cookie → 200 `{message}` |
| POST `/onboarding` | yes | `{enableUserAuth:"true"|"false"}` (extra fields ignored) → sets `auth_enabled` and `onboarding_completed="true"` → 200 |
| POST `/apikey/generate` | yes | → `{apiKey}`; key = 43 URL-safe chars from 32 random bytes (base64 with `/`→`_`, `+`→`-`, truncated to 43); stored encrypted in setting `api_key`. |
| GET `/users/any` | yes | → `true/false` |
| GET `/users` | no | → `[{id,username,createdAt,lastLoginAt}]` |
| PUT `/users/{id}` | no | `{username?,password?}`; 404 `{message:"User not found"}`; username <2 → 400; duplicate username (other user) → 400 `"Username already exists"`; password <4 → 400; → 200 `{message}` |
| DELETE `/users/{id}` | no | 404; 400 `"Cannot delete the last user"`; 200 `{message}` |

## Settings — `/api/setting`

Setting keys must pre-exist (seeded by migrations); writes to unknown keys fail.

| Method & path | Body → Response |
|---|---|
| GET `/{key}` | 200 raw string value; 400 `"Setting not found"` if absent |
| POST `/multiple/get` | `["key",…]` → `{key:value}` (missing keys omitted) |
| POST `/` | `{key,value}` → 200, or 400 if key unknown |
| POST `/multiple/set` | `{key:value,…}` → 200; 400 if **any** key unknown (nothing written) |
| POST `/encrypted` | `{key,value}` (PascalCase `Key`/`Value` also accepted) → stores encrypted value |
| POST `/multiple/encrypted/get` | `["key",…]` → `{key:decryptedValue}` |

Every successful write raises the *setting-changed side effects* (04 §Setting reactions) and a cache invalidation. **New validation (09 Q37):** writing `remove_language_tag="true"` while `target_languages` has more than one entry (or adding a second target while it is on) → 400 `{message}`; nothing is written. Reads are cached ≤30 min sliding/1 h absolute but always invalidated on write.

## Media — `/api/media`

| Method & path | Notes |
|---|---|
| GET `/movies` query `searchQuery?, orderBy? (Id|Title|DateAdded; default Title), ascending=true, pageSize=20, pageNumber=1` | Case-insensitive substring match on title. Response `{items:[MovieResponse], totalCount, pageNumber, pageSize}`; `totalCount` counts movies matching the query, but a movie with null `path` is dropped from `items`. Each item: `{id,radarrId,title,fileName,path,dateAdded,images:[{id,type,path,…}],subtitles:[Subtitle],includeInTranslation,translationAgeThreshold}`. Subtitles per movie come from `SubtitleService.GetSubtitles(path)` (embedded + sidecar, see 05 §3). |
| GET `/shows` same query | Items are full show graph: `{id,sonarrId,title,path,dateAdded,images,seasons:[{id,seasonNumber,path,includeInTranslation,episodes:[{id,sonarrId,episodeNumber,title,fileName,path,includeInTranslation,dateAdded,mediaHash?…}]}],includeInTranslation,translationAgeThreshold}`. (Cycles are ignored in serialization: children do not embed parents.) |
| POST `/include` | `{mediaType:Movie|Show|Season|Episode, id, include}` → returns bool; true only if the item exists. Show→cascades to its seasons and episodes; Season→its episodes (each cascade in a DB transaction). |
| POST `/include/all` | `{mediaType:Movie|Show, include}` → bool; Show cascades to all seasons/episodes. |
| GET `/include/summary?mediaType=Movie|Show` | `{included,total}` (0/0 for unsupported types) |
| POST `/threshold` | `{mediaType:Movie|Show,id,hours}` → bool |

`Subtitle`: `{path,fileName,language,caption,format,isEmbedded}` — `format` is the extension with dot (`.srt`, `.ass`, `.ssa`).

## Subtitle — `/api/subtitle`

POST `/all` `{path}` → `[Subtitle]` for that directory (recursive, plus embedded MKV tracks; see 05 §3). Returns `[]` if the directory does not exist.

## Translate — `/api/translate`

| Method & path | Body → Response |
|---|---|
| POST `/file` | `{mediaId, subtitlePath, subtitleFormat, sourceLanguage, targetLanguage, mediaType: Movie|Episode}` → `{jobId: <translationRequestId>}`. Creates (or dedups, see 05 §6) a request and enqueues a translation job. `subtitleFormat` is accepted but **ignored** (the format is taken from the file extension). |
| POST `/bulk` | `{mediaIds:[int], targetLanguage, mediaType: Movie|Show}` → 200 empty; any exception → 500 `{error:message}`. Server-side subtitle discovery per item (05 §6). |
| POST `/line` | `{subtitleLine, sourceLanguage, targetLanguage, contextLinesBefore?, contextLinesAfter?, translatedLinesBefore?}` → raw string (not JSON-wrapped) translation using the **primary** service only; empty input returns empty string. |
| POST `/content` | `{arrMediaId, title, sourceLanguage, targetLanguage, mediaType: Movie|Episode, lines:[{position,line}]}` → `[{position,line}]`. Synchronous translation of arbitrary content (used by external tools); creates a visible translation request, see 05 §7. 500 `{error}` on failure. |
| GET `/languages` | → `[{code,name,targets:[]}]` canonical culture list (05 §8), same for every service. |
| GET `/models` | → `[{label,value}]` or `{options,message}`-shaped object: the controller returns the **provider’s** `ModelsResponse` object `{options:[{label,value}], message?}` (the SPA reads `.options` and `.message`). In the original: primary service only (no query parameter), so the SPA’s fallback-provider panels show the primary’s models (09 Q24). **Decided (09 decision 10):** optional query `?service=<id>` (one of the five provider ids; unknown → 400 `{message}`); omitted → primary, as before. 500 `"Failed to retrieve available models"` on exception. For providers without model listing (LocalAI) `options` is empty and `message` absent. |

## Translation requests — `/api/translationRequest`

| Method & path | Notes |
|---|---|
| GET `/{id}` | `TranslationRequestDetail` or 404. Fields: request columns (`id,jobId,mediaId,title,sourceLanguage,targetLanguage,subtitleToTranslate,translatedSubtitle,mediaType,status,completedAt,errorMessage,stackTrace,createdAt,updatedAt`), `progress` (100 if Completed else 0), `events:[{id,status,message,createdAt}]` ordered by time, `lines:[{position,source,target,service,startTime,endTime}]` ordered by position. |
| GET `/active` | `[{mediaId,mediaType,status}]` for Pending+InProgress. |
| GET `/requests` query like media (`orderBy`: `Title`, `CreatedAt`, `CompletedAt`; default CreatedAt) | Page of request rows. Original sort-direction quirk: for `CreatedAt`/`CompletedAt`, `ascending=true` returned *newest first*. **Decided (09 Q5, decision 13): fixed**, so `ascending` means ascending for every column. The Leptos UI defaults to `CreatedAt, ascending=false` (newest first). Where null `completedAt` rows land depends on the DB engine (09 Q38). |
| POST `/cancel` | body: request object (`id`) → 200 message string / 404. **No status check**: a Completed/Failed request can be turned into Cancelled via the API (09 Q28). |
| POST `/remove` | → 200 message / 404 (deletes row; events and lines cascade). Does **not** cancel a queued/running job and does not push `ActiveTranslations` (09 Q27). |
| POST `/retry` | → 200 message / 404 (creates a **new** request for same subtitle+target; the old row is kept). For a `/translate/content` request (no subtitle path) this queues a job that can only fail (09 Q29). |
| POST `/resume` | → 200 message / 404 (also 404 when status not in Failed/Cancelled/Interrupted) |

## Schedule — `/api/schedule`

| Method & path | Notes |
|---|---|
| GET `/jobs` | `[RecurringJobStatus]` sorted by id, excluding nothing else (telemetry job no longer exists). Fields: `id,cron,queue,jobMethod,nextExecution,lastJobId,lastJobState,lastExecution,createdAt,timeZoneId,currentState (Planned|Enqueued|Scheduled|Processing|Succeeded|Failed|Cancelled),isCurrentlyRunning,currentJobId` — `currentState` is set only when `lastJobId` exists: `Processing` if that job (or a processing job whose args contain the recurring id) is running, else the state lookup, which in the original almost always yields `Planned` (09 Q32). |
| POST `/job/start` | `{jobName}` → trigger the recurring job now |
| GET `/job/automation`, `/job/movie`, `/job/show` | enqueue the respective job once |
| POST `/job/index/movies`, `/job/index/shows` | enqueue sync job once (the SPA store wraps them but **no component calls them**; keep for API clients) |
| DELETE `/job/remove/{jobId}` | cancel/delete a queued job; 200 message or 404 |

## Webhooks — `/api/webhook`

The `eventType` field of the Radarr/Sonarr payload is not read: any event that passes the checks below is processed (09 Q35).

| POST `/radarr` | body `{movie:{id,title}}`; 400 `{message}` if movie missing or `id<=0`; else enqueue webhook job (queue `webhook`) → 200 `{message:"Webhook received and queued for processing"}` |
|---|---|
| POST `/sonarr` | body `{series:{id,title}, episodes:[{id}]}`; 400 if series missing/id<=0 or no episodes; else enqueue → 200 same message |

## Mapping — `/api/mapping`
GET `/get` → `[{sourcePath,destinationPath,mediaType:"Movie"|"Show"}]`. POST `/set` with the same shape list (mediaType accepted as enum string or number) → **replaces all rows** → 200.

## Directory — `/api/directory`
GET `/get?path=` → `[{name,fullPath}]` of immediate **sub-directories** only, sorted by name. 404 `Directory not found: {path}`; 403 on permission error; 500 otherwise. No path sandboxing exists (auth is the only guard).

## Image proxy — `/api/image`
GET `/show/{*path}` and `/movie/{*path}`: take everything from the first (case-insensitive) occurrence of `MediaCover` in `path`, then fetch `{sonarr_url|radarr_url}/api/v3/{thatPath}?apikey={key}` and stream the bytes back with the upstream content-type (range requests supported). 400 `"Sonarr|Radarr settings are not configured correctly."` if url/key missing; 404 on any upstream failure.

## Statistics — `/api/statistics`
GET `` → `Statistics` `{id,totalLinesTranslated,totalFilesTranslated,totalCharactersTranslated,totalMovies,totalEpisodes,totalSubtitles,translationsByMediaType:{},translationsByService:{},subtitlesByLanguage:{},createdAt,updatedAt}` (singleton row, created on first read). The frontend labels `subtitlesByLanguage` as “Available Subtitles”. The original also wrote `"src:tgt"` pair keys into it; **decided (09 Q10):** those go to a new `languagePairs` map in the same response, and `subtitlesByLanguage` holds discovered-subtitle counts only. GET `/daily/{days}` (default 30) → `[{id,date,translationCount}]` where `date >= today(UTC) - days + 1`, ascending. POST `/reset` → `{message}`.

## Events — `/api/events`
GET → `text/event-stream` carrying all real-time events (replaces the SignalR hubs; 09 decision 2). Same auth rule as every protected route. Optional `?topics=translation-requests,setting-updates,job-progress`. Full contract in 03.

## Logs — `/api/logs`
GET `/stream` → `text/event-stream`. On connect, emits the last 100 buffered entries, then polls every 2 s for newer ones; each event `data: <json>\n\n` with `{logLevel:"Information|Warning|Error|…", message, timestamp, category, formattedTime:"HH:mm:ss", formattedDate:"yyyy-MM-dd", formattedSource: last dotted segment of category}`. Entries with exceptions append `\nException: …` to the message. The in-memory buffer holds ≤1000 entries and ≤24 h.

## Request templates — `/api/requesttemplate`
GET `/defaults` → `{ "<setting_key>": "<json string>" }` for keys `openai_request_template, anthropic_request_template, local_ai_chat_request_template, local_ai_generate_request_template, deepseek_request_template, gemini_request_template` (default bodies in 06 §Templates).

## Version — `/api/version`
**Anonymous.** GET → `{newVersion,isDevelopment,currentVersion,latestVersion}`. `currentVersion` = build version without `+metadata`. `isDevelopment` = version string does not parse as dotted numeric version. `latestVersion` from `GET https://api.lingarr.com/version/latest` → `{version}` (User-Agent `Lingarr/<version>`), cached 24 h; on failure latest = current. `newVersion` = !isDevelopment && latest (leading `v` stripped) > current. This is an update check, not telemetry.
