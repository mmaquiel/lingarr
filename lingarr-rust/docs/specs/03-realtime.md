# 03 – Real-time channels

> **Decided (09 decision 2): Server-Sent Events.** The original SignalR hubs (`/signalr/TranslationRequests`, `/signalr/SettingUpdates`, `/signalr/JobProgress`) are **not** ported. The SPA’s `useSignalR.ts` is replaced by an `EventSource`-based client in the web crate (`crates/web/src/events.rs`). Event names and payloads below are the same as the original hub events, so SPA handlers only changed their subscription code.

## Event stream endpoint

`GET /api/events` (below `BASE_PATH` like every route) → `Content-Type: text/event-stream`, `Cache-Control: no-cache`, kept open.

- **Auth:** same rule as REST (02 §Authorization, incl. the onboarding 403). Browsers send the session cookie with `EventSource`; API clients can use `X-Api-Key`. This replaces the unauthenticated hubs (resolves 09 Q3).
- **Framing:** the stream opens with `retry: 5000`, then one SSE message per event: `event: <EventName>\ndata: <compact JSON>\n\n`. JSON is camelCase, enums as strings.
- **Heartbeat:** a comment line `: ping\n\n` every 20 s so proxies don’t close idle connections.
- **No groups, no join/leave:** every connected client receives every event (the original groups always had the same name as the hub, so they filtered nothing useful). Optional query `?topics=` (comma-separated `translation-requests`, `setting-updates`, `job-progress`; absent or blank = all) lets a client ask for less; names are trimmed, unknown names are ignored, and a value naming only unknown topics receives only heartbeats.
- **Reconnect:** `EventSource` reconnects automatically (the server sends `retry: 5000`). There is no replay (`Last-Event-ID` is ignored); on every `open` event the SPA reloads the state it shows (active translations, the current list/detail page, recurring jobs). This resolves 09 Q31 (live updates stopping after a reconnect). An `EventSource` does not retry after an HTTP error such as a 401 (expired session); the client reopens after 5 s, and the next REST call’s 401 triggers the login redirect (01 G2).
- **Back-pressure:** a slow client must never block the translation pipeline. The bus uses a bounded broadcast channel per subscriber; a lagging subscriber’s stream ends (it reconnects and reloads).
- **Connection budget:** browsers allow ~6 HTTP/1.1 connections per origin. The SPA keeps **one** `/api/events` connection per tab (shared by all components) plus the logs stream on the Logs page.

## Events

### Topic `translation-requests`

| Event | Payload | When |
|---|---|---|
| `RequestProgress` | `{id, jobId, completedAt, errorMessage, stackTrace, status, progress}` — `status` is the enum string (`Pending, InProgress, Completed, Failed, Cancelled, Interrupted`), `progress` int 0-100; absent optionals are omitted | Whenever progress % changes while translating (rounded `done*100/total`, de-duplicated against last emitted), on every terminal transition (Completed→100; Failed/Cancelled→0), and as an initial `Pending` and `InProgress` progress=0 event when a request is created/started (09 Q46 ACCEPT) |
| `LineTranslated` | `{id (request id), position, source, target, service, startTime, endTime, matchedSource, matchedTarget, tier}`; `startTime/endTime` ms or omitted; `matched*`/`tier` only present when a fallback language variant was used (`tier` string: `Exact|AliasEquivalent|ScriptEquivalent|NeutralEquivalent`) | After each line (or each batch of lines) is persisted |
| `ActiveTranslations` | `[{mediaId, mediaType, status}]` (Pending + InProgress requests) | After create / start / finish / cancel / resume / **remove** of any request, and after the startup resume of pending requests (the original skipped the last two; the Rust server sends them) |

### Topic `setting-updates`

| Event | Payload | When |
|---|---|---|
| `SettingUpdate` | `{key, value}` | For every changed **non-secret** setting, including derived writes (e.g. `radarr_settings_completed:"true"` when Radarr url+key become complete, or `use_batch_translation:"false"` from the Q9 reaction). Encrypted keys never produce an event (no value, not even `""`). The original sent only the `*_settings_completed` case; the extra events are additive (01 G4 overwrites the local value). |

### Topic `job-progress`

| Event | Payload | When |
|---|---|---|
| `JobStateUpdated` | `{jobId: string, state: string}` (the original sent two positional args; SSE uses one object). `jobId` is the job **type name** (e.g. `SyncMovieJob`, `AutomatedTranslationJob`, `TranslationJob`), `state` ∈ `Processing, Succeeded, Failed, Cancelled` (the job-status enum also contains `Enqueued, Planned, Scheduled`, which only appear in `GET /api/schedule/jobs`) | Job start/finish. The Tasks page matches by recurring-job id, which equals the job type name for recurring jobs. Every job run sends `Processing` and exactly one final state (fixes 09 Q40). |

The original hub method `UpdateJobState` (callable by any client) has no SSE equivalent: only the server emits job states.

## SSE log stream

Unchanged: see `GET /api/logs/stream` in 02. Reconnect and filtering are client-side.

## Frontend event handling rules worth preserving

- A request list row that is already in a final state (Cancelled/Failed/Completed/Interrupted) ignores a later `RequestProgress` with a non-final status.
- Detail page appends `LineTranslated` rows in arrival order and highlights the two newest rows (right after load: the two highest positions).
- Detail and list pages filter `RequestProgress`/`LineTranslated` by request id client-side (the stream is not filtered per request).
- On every reconnect the pages reload their state; there is no replay of missed events.
