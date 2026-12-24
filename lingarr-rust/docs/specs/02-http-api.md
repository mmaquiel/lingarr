# 02 – HTTP API contract

All routes are under `/api`. Responses JSON (camelCase, nulls omitted, enums as strings) unless noted. Frontend reads error text from `data.message` on failure. Request bodies accept camelCase names plus PascalCase aliases (09 Q44); other spellings are unknown fields. Errors use the `{message}` envelope (`{error}` for the fixed bulk/content failures noted below).

## Authorization model (applies to every controller unless stated)

Order of checks per request:
1. Endpoint marked **Anonymous** → allow.
2. If setting `onboarding_completed != "true"` → **403** `{message:"Onboarding required", onboardingRequired:true}`.
3. If `auth_enabled == "false"` → allow.
4. Allow if the session cookie is valid **or** header `X-Api-Key` equals the stored API key (decrypted; non-empty; constant-time compare).
5. Else **401** `{message:"Authentication required", authenticated:false}`.

**Cross-site request check (Rust; 02 §Authorization, 08 §Authentication):** for cookie-authenticated requests with a state-changing method (anything but GET/HEAD/OPTIONS), a request is rejected with **403** `{message:"Cross-site request rejected"}` when `Sec-Fetch-Site` is `cross-site` or `same-site` or, when that header is absent, when `Origin` is present and its host[:port] matches neither `Host` nor `X-Forwarded-Host` (`Origin: null` is a mismatch). The check runs after the cookie lookup; a request that also carries a valid `X-Api-Key` is allowed. Anonymous routes (including the pre-onboarding ones) and API-key requests are exempt. `X-Forwarded-Host` is accepted for the same reverse-proxy reason as `X-Forwarded-Proto`.

Cookie `Lingarr.Auth`: HttpOnly, SameSite=Lax, secure policy “same as request”, 7 days sliding expiry (renewed, like ASP.NET, only on a request made after more than half of the lifetime has passed), persistent. Every cookie-authenticated request checks that the user still exists; a cookie whose user was deleted is rejected with 401 and cleared (09 Q45 FIX). Login redirects must be 401 (never a 302).

Note: webhook endpoints are protected like everything else (Radarr/Sonarr must be configured with the API key header if auth is on).

## Auth — `/api/auth`

| Method & path | Anon | Body → Response |
|---|---|---|
| POST `/login` | yes | `{username,password}` → 200 + sets cookie; 400 `{message}` if either blank; 401 `{message:"Invalid username or password"}`. Updates `lastLoginAt`. Cookie principal carries user id + name. A missing user still runs the full PBKDF2 check against a dummy hash, so timing does not reveal whether the username exists. |
| POST `/signup` | pre-onboarding only | `{username,password}` (username ≥2, password ≥4 else 400 `{message}`) → creates user, signs in, 200. Unhandled error → 500 `{message:"An error occurred during signup"}`. **Decided (09 Q2):** anonymous only until onboarding is completed; same for `/onboarding` and `/apikey/generate`. |
| GET `/authenticated` | yes | If onboarding not completed → 200 `{authenticated:false, requiresOnboarding:true}`. If `auth_enabled=="false"` → 200 `{authenticated:true, authType:"disabled", requiresOnboarding:false}`. If no valid cookie → 401 `{authenticated:false, requiresOnboarding:false}`. Else 200 `{authenticated:true, authType:"Cookie", requiresOnboarding:false}`. |
| POST `/logout` | no | clears cookie → 200 `{message}` |
| POST `/onboarding` | pre-onboarding only | `{enableUserAuth:"true"|"false"}` (extra fields ignored) → sets `auth_enabled` and `onboarding_completed="true"` → 200 |
| POST `/apikey/generate` | pre-onboarding only | → `{apiKey}`; key = 43 URL-safe chars from 32 random bytes (base64 with `/`→`_`, `+`→`-`, truncated to 43); stored encrypted in setting `api_key`. After onboarding it stays available to authenticated callers (the Authentication page regenerates the key, 09 Q2). |
| GET `/users/any` | yes | → `true/false` |
| GET `/users` | no | → `[{id,username,createdAt,lastLoginAt}]` |
| PUT `/users/{id}` | no | `{username?,password?}`; 404 `{message:"User not found"}`; username <2 → 400; duplicate username (other user) → 400 `"Username already exists"`; password <4 → 400; → 200 `{message}`. A changed password is hashed in the PBKDF2 `salt:hash` format, so the user can still log in (09 Q1 FIX). |
| DELETE `/users/{id}` | no | 404; 400 `"Cannot delete the last user"`; 200 `{message}` |

## Settings — `/api/setting`

Setting keys must pre-exist (seeded by migrations); writes to unknown keys fail with the original's messages: `"Setting not found or could not be updated."` (`POST /`), `"Setting could not be updated."` (`POST /encrypted`) and `"Some settings were not found or could not be updated."` (`POST /multiple/set`). Reads of an unknown key answer 400 `"Setting not found"` (`GET /{key}`) or omit the key (`multiple/get`).

| Method & path | Body → Response |
|---|---|
| GET `/{key}` | 200 raw string value; 400 `"Setting not found"` if absent |
| POST `/multiple/get` | `["key",…]` → `{key:value}` (missing keys omitted) |
| POST `/` | `{key,value}` → 200, or 400 if key unknown |
| POST `/multiple/set` | `{key:value,…}` → 200; 400 if **any** key unknown (nothing written) |
| POST `/encrypted` | `{key,value}` (PascalCase `Key`/`Value` also accepted) → stores encrypted value |
| POST `/multiple/encrypted/get` | `["key",…]` → `{key:decryptedValue}` |

`service_type` is normalised to its JSON-array form on every write (09 decision 9). **Validation (09 Q37):** writing `remove_language_tag="true"` while `target_languages` does not hold exactly one entry (or adding a second target while it is on) → 400 `{message}`, nothing written.

Every successful write raises the *setting-changed side effects* (04 §Setting reactions) and a cache invalidation; reactions run once per request for the changed keys (09 Q34 FIX) and only for keys whose value really changed. A successful write also publishes one `SettingUpdate` per changed non-secret key, including derived writes; encrypted keys publish nothing (03). Reads are cached ≤30 min sliding/1 h absolute but always invalidated on write.

## Media — `/api/media`

List endpoints take `searchQuery?, orderBy?, ascending=true, pageSize=20, pageNumber=1`. An omitted `ascending` means `true` on every list endpoint (09 decision 18); the UI sends the direction it wants explicitly. Search is a case-insensitive substring match on title (`%`/`_`/`\` are literal). Page size and number must be positive (400 otherwise). Movies and shows are ordered by the requested column, with the id as a tie-breaker.

| Method & path | Notes |
|---|---|
| GET `/movies` query `orderBy? (Id|Title|DateAdded; default Title)` | Response `{items:[MovieResponse], totalCount, pageNumber, pageSize}`; `totalCount` counts movies matching the query, but a movie with null `path` is dropped from `items` (as is a movie without a file: the sync never stores one). Each item: `{id,radarrId,title,fileName,path,dateAdded,images:[{id,type,path,…}],subtitles:[Subtitle],includeInTranslation,translationAgeThreshold}`. Subtitles per movie come from the shared subtitle discovery (embedded + sidecar, see 05 §3); the poster image is listed first. |
| GET `/shows` same query | Items are full show graph: `{id,sonarrId,title,path,dateAdded,images,seasons:[{id,seasonNumber,path,includeInTranslation,episodes:[{id,sonarrId,episodeNumber,title,fileName,path,includeInTranslation,dateAdded,mediaHash?…}]}],includeInTranslation,translationAgeThreshold}`. Seasons are ordered by number and episodes by number; children do not embed their parents. |
| POST `/include` | `{mediaType:Movie|Show|Season|Episode, id, include}` → returns bool; true only if the item exists. Show→cascades to its seasons and episodes; Season→its episodes (each cascade in a DB transaction). |
| POST `/include/all` | `{mediaType:Movie|Show, include}` → bool; Show cascades to all seasons/episodes; any other type → `false`. |
| GET `/include/summary?mediaType=Movie|Show` | `{included,total}` (0/0 for unsupported types) |
| POST `/threshold` | `{mediaType:Movie|Show,id,hours}` → bool |

`Subtitle`: `{path,fileName,language,caption,format,isEmbedded}` — `format` is the extension with dot (`.srt`, `.ass`, `.ssa`).

## Subtitle — `/api/subtitle`

POST `/all` `{path}` → `[Subtitle]` for that directory (recursive, plus embedded MKV tracks; see 05 §3). Returns `[]` if the directory does not exist.

## Translate — `/api/translate`

| Method & path | Body → Response |
|---|---|
| POST `/file` | `{mediaId, subtitlePath, subtitleFormat, sourceLanguage, targetLanguage, mediaType: Movie|Episode}` → `{jobId: <translationRequestId>}`. Creates (or dedups, see 05 §6) a request and enqueues a translation job. `subtitleFormat` is accepted but **ignored** (the format is taken from the file extension; 09 Q42). |
| POST `/bulk` | `{mediaIds:[int], targetLanguage, mediaType: Movie|Show}` → 200 empty; any exception → 500 `{error:message}`. Server-side subtitle discovery per item (05 §6). |
| POST `/line` | `{subtitleLine, sourceLanguage, targetLanguage, contextLinesBefore?, contextLinesAfter?, translatedLinesBefore?}` → raw string (not JSON-wrapped) translation using the **primary** service only; empty input returns empty string. An unsupported pair is 400. |
| POST `/content` | `{arrMediaId, title, sourceLanguage, targetLanguage, mediaType: Movie|Episode, lines:[{position,line}]}` → `[{position,line}]`. Synchronous translation of arbitrary content (used by external tools); creates a visible translation request, see 05 §7. 500 `{error}` on failure. |
| GET `/languages` | → `[{code,name,targets:[]}]` language picker (05 §8, ICU4X; 164 entries, 09 decision 17), same for every service. |
| GET `/models` | → the provider’s `ModelsResponse` object `{options:[{label,value}], message?}`. Optional query `?service=<id>` (one of the five provider ids; unknown → 400 `{message}`); omitted → primary (09 decision 10). The SPA’s provider panels pass their own id, so a fallback panel lists its own models (09 Q24 FIX). 500 `"Failed to retrieve available models"` on exception. For LocalAI `options` is empty and `message` absent. |

## Translation requests — `/api/translationRequest`

| Method & path | Notes |
|---|---|
| GET `/{id}` | `TranslationRequestDetail` or 404. Fields: request columns (`id,jobId,mediaId,title,sourceLanguage,targetLanguage,subtitleToTranslate,translatedSubtitle,mediaType,status,completedAt,errorMessage,stackTrace,createdAt,updatedAt`), `progress` (100 if Completed else 0), `events:[{id,status,message,createdAt}]` ordered by time, `lines:[{position,source,target,service,startTime,endTime}]` ordered by position. |
| GET `/active` | `[{mediaId,mediaType,status}]` for Pending+InProgress, in request-id order. |
| GET `/requests` query like media (`orderBy`: `Title`, `CreatedAt`, `CompletedAt`; default CreatedAt) | Page of request rows. `ascending` means ascending for every column (09 Q5 FIX); an omitted `ascending` is `true` (09 decision 18), and the UI sends `ascending=false` for its newest-first default. Null `completedAt` rows always sort last, on both engines (09 Q38 FIX). |
| POST `/cancel` | body: request object (`id`) → 200 message string / 404. Only Pending/InProgress can be cancelled; otherwise 400 `{message}` (09 Q28 FIX). Cancelling also resets the media hash, so automation can retry the media (09 Q39 FIX). |
| POST `/remove` | → 200 message / 404 (deletes row; events and lines cascade). An active request is cancelled first (09 Q27 FIX); `ActiveTranslations` is pushed. |
| POST `/retry` | → 200 message / 404 (creates a **new** request for same subtitle+target; the old row is kept). A `/translate/content` request (no subtitle path) is rejected with 400 (09 Q29 FIX). |
| POST `/resume` | → 200 message / 404 (also 404 when status not in Failed/Cancelled/Interrupted, and 400 for a content request) |

## Schedule — `/api/schedule`

| Method & path | Notes |
|---|---|
| GET `/jobs` | `[RecurringJobStatus]` sorted by id, excluding nothing else (telemetry job no longer exists). Fields: `id,cron,queue,jobMethod,nextExecution,lastJobId,lastJobState,lastExecution,createdAt,timeZoneId,currentState (Planned|Enqueued|Scheduled|Processing|Succeeded|Failed|Cancelled),isCurrentlyRunning,currentJobId` — `currentState` is the actual state of `lastJobId` (or `Processing` while a job with that recurring id runs) and is omitted when there is no `lastJobId` (09 Q32 FIX). All times are UTC (09 Q13). |
| POST `/job/start` | `{jobName}` → trigger the recurring job now; 404 `{message:"Job not found"}` for an unknown name |
| GET `/job/automation`, `/job/movie`, `/job/show` | enqueue the respective job once |
| POST `/job/index/movies`, `/job/index/shows` | enqueue sync job once (the SPA store wraps them but **no component calls them**; keep for API clients) |
| DELETE `/job/remove/{jobId}` | cancel/delete a queued job; 200 message or 404 |

## Webhooks — `/api/webhook`

Only `eventType: "Download"` queues an import or upgrade (09 Q35). The response describes whether the server queued a webhook job. Subtitle discovery and translation run asynchronously.

| Event | HTTP response |
|---|---|
| `Test`, even without media IDs | 200 `{"message":"Test webhook received successfully"}` |
| `Download` with valid IDs and successful enqueue | 200 `{"message":"Webhook received and queued for processing"}` |
| Other or missing `eventType` with a valid media payload | 200 `{"message":"Webhook ignored. Only Download events trigger processing."}` |

For every event except `Test`, the handlers validate the media payload before checking whether to enqueue. Invalid payloads return 400 with a `message` field.

- `POST /radarr` requires a positive `movie.id`.
- `POST /sonarr` requires a positive `series.id` and a nonempty `episodes` array. For `Download`, the job receives only positive episode IDs. If none qualify, the request returns 400.

## Mapping — `/api/mapping`
GET `/get` → `[{sourcePath,destinationPath,mediaType:"Movie"|"Show"}]`, in ascending primary-key order. POST `/set` with the same shape list (mediaType accepted as enum string or number) → **replaces all rows** → 200.

## Directory — `/api/directory`
GET `/get?path=` → `[{name,fullPath}]` of immediate **sub-directories** only, sorted by name. Symlinks are followed: a symlinked directory is listed, an entry whose metadata can't be read is skipped. 404 `Directory not found: {path}`; 403 on permission error; 500 otherwise. No path sandboxing exists (auth is the only guard; `TODO(Q21)`).

## Image proxy — `/api/image`
GET `/show/{*path}` and `/movie/{*path}`: take everything from the first (case-insensitive) occurrence of `MediaCover` in `path`, then fetch `{sonarr_url|radarr_url}/api/v3/{thatPath}?apikey={key}` and stream the bytes back with the upstream content-type (single byte ranges supported). The path is percent-decoded and validated; `.`/`..` segments, backslashes, query/fragment delimiters and encoded slashes are rejected as 400 (the path is never joined as an untrusted URL). 400 `"Sonarr|Radarr settings are not configured correctly."` if url/key missing; 404 on any upstream failure.

## Statistics — `/api/statistics`
GET `` → `Statistics` `{id,totalLinesTranslated,totalFilesTranslated,totalCharactersTranslated,totalMovies,totalEpisodes,totalSubtitles,translationsByMediaType:{},translationsByService:{},subtitlesByLanguage:{},languagePairs:{},createdAt,updatedAt}` (singleton row, created on first read). `subtitlesByLanguage` holds discovered-subtitle counts only and is labelled “Available Subtitles”; translation pairs are counted in `languagePairs` (`"src:tgt"`, new column `language_pairs_json`, 09 Q10 FIX). `translationsByModel` is dropped. GET `/daily/{days}` (default 30) → `[{id,date,translationCount}]` where `date >= today(UTC) - days + 1`, ascending. POST `/reset` → `{message}`.

## Events — `/api/events`
GET → `text/event-stream` carrying all real-time events (replaces the SignalR hubs; 09 decision 2). Same auth rule as every protected route. Optional `?topics=translation-requests,setting-updates,job-progress`. Full contract in 03.

## Logs — `/api/logs`
GET `/stream` → `text/event-stream`. On connect, emits the last 100 buffered entries, then polls every 2 s for newer ones; each event `data: <json>\n\n` with `{logLevel:"Information|Warning|Error|…", message, timestamp, category, formattedTime:"HH:mm:ss", formattedDate:"yyyy-MM-dd", formattedSource: last dotted segment of category}`. Entries with exceptions append `\nException: …` to the message. The in-memory buffer holds ≤1000 entries and ≤24 h.

## Request templates — `/api/requesttemplate`
GET `/defaults` → `{ "<setting_key>": "<json string>" }` for keys `openai_request_template, anthropic_request_template, local_ai_chat_request_template, local_ai_generate_request_template, deepseek_request_template, gemini_request_template` (default bodies in 06 §Templates).

## Version — `/api/version`
**Anonymous.** GET → `{newVersion,isDevelopment,currentVersion,latestVersion}`. `currentVersion` = build version without `+metadata`. `isDevelopment` = version string does not parse as dotted numeric version. `latestVersion` from `GET https://api.lingarr.com/version/latest` → `{version}` (User-Agent `Lingarr/<version>`), cached 24 h; on failure latest = current. `newVersion` = !isDevelopment && latest (leading `v` stripped) > current. This is an update check, not telemetry.

## Health — `/api/health`
**Anonymous** (not in the original). GET → 200 `{"status":"ok"}` once the server is serving; used by the container healthcheck (08).
