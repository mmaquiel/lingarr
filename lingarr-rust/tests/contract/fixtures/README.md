# Contract fixtures

Recorded from the original .NET server (`../Lingarr.Server`). They are the acceptance test for
the Rust server: a replay boots it against the **same mocks and media tree**
(`lingarr_contract::mocks`, `lingarr_contract::media`), sends the steps of every file in order
and compares the results with `lingarr_contract::normalize::shape_eq`.

## Regenerate

```sh
cargo run -p lingarr-contract --bin record
```

What it does:

1. Builds `../Lingarr.Server` with `dotnet build -c Release`. Set `LINGARR_CONTRACT_SKIP_BUILD=1`
   to reuse an existing build, or `LINGARR_DOTNET_PROJECT` to point at another checkout. A Release
   build is required because the in-memory log buffer behind `/api/logs/stream` exists only there.
2. Starts the Radarr, Sonarr and OpenAI-compatible mocks and builds the media tree, both in temp
   directories.
3. Runs `Lingarr.Server.dll` on a free port. It gets a fresh `SQLITE_DB_PATH`,
   `DB_HANGFIRE_SQLITE_PATH`, `ENCRYPTION_KEYS` and web root in a temp directory, plus
   `MAX_CONCURRENT_JOBS=1` and `TZ=UTC`. Outbound HTTP goes through a dead proxy, so the version
   check fails fast and `latestVersion = currentVersion`. Setting override variables
   (`RADARR_URL`, …) are removed from its environment.
4. Subscribes to the three SignalR hubs over long polling, runs the scenarios and writes
   `NN-*.json`. It always kills the child.

The recorder exits with status 1 if any step returned an unexpected status, a wait timed out or
a hub connection stopped polling (its later events would be missing).
The files are still written in that case. Two runs produce byte-identical files; check with
`git diff --exit-code tests/contract/fixtures`. A full run takes about 5 minutes, mostly waiting
for Hangfire, which polls queues every 15 s and starts the setting-triggered syncs one minute later.

## Format

See the `lingarr_contract::fixture` docs. In short, each file is
`{name, spec[], steps[{note?, request{method,path,query?,headers?,body?}, response{status,contentType?,headers?,stream?,body}, waitFor?[]}], events[{channel,name,payload,sseTopic?,sseEvent?,afterStep}]}`.

- **Order.** All files run in name order against **one** server that starts from an empty
  database. Later files rely on state from earlier ones: `01` creates the user and API key, `03`
  the path mappings, `04` the synced media that `05` translates.
- **Credentials.** `request.headers` holds `cookie: "<cookie>"` when the session cookie was sent,
  and `x-api-key: "<apikey>"` (or a literal wrong key). No header means no credentials. The
  cookie is the last one a response set. `response.headers["set-cookie"]` is `"<cookie>"` when a
  session cookie was set and `"<cleared>"` when it was removed.
- **Waits.** After a step, wait until each `waitFor` condition has matched `count` events received
  since the step started. The payload is a subset match. Then wait until no event has arrived for
  750 ms.
- **Events.** Every hub invocation is recorded with `afterStep`, the step during which it arrived.
  Within a step, events are grouped by channel in the order `TranslationRequests`,
  `SettingUpdates`, `JobProgress`, and keep their arrival order inside each channel. The hubs used
  separate connections, so their relative order carries no meaning.
- **SSE mapping (03).** `channel` is the hub and `name` the hub method. `sseTopic`/`sseEvent` name
  the event on `/api/events`. `payload` is the SSE payload: the single argument, or
  `{jobId, state}` for `JobStateUpdated(jobId, state)`. `JoinedGroup` replies are not recorded.
- **Bodies.** JSON is parsed. `text/*` is kept as a string. Other types become
  `"<binary N bytes>"`, and an empty body is `null`. `contentType` has no parameters.
- **Streams.** `stream: true` marks `/api/logs/stream`. Its body is the first event's JSON with
  every leaf replaced by `<text>`, `<number>` or `<bool>`.

## Normalisation

Applied to request and response bodies, query values, paths and event payloads. The full rules
are in the `lingarr_contract::normalize` docs.

| Value | Placeholder |
|---|---|
| `createdAt`, `updatedAt`, `completedAt`, `lastLoginAt`, `nextExecution`, `lastExecution`, `timestamp`, `date`, `formattedTime`, `formattedDate` | `<timestamp>` |
| `jobId`, `lastJobId`, `currentJobId` that are digit strings (Hangfire ids) | `<id>` |
| `new job id N` in messages | `new job id <id>` |
| `currentVersion`, `latestVersion` | `<version>` |
| `apiKey`, and every API key generated during the run wherever it appears | `<apikey>` |
| `traceId`, and any UUID in a string | `<uuid>` |
| `stackTrace` | `<text>` |
| non-empty `mediaHash` (hashes absolute paths) | `<hash>` |
| session cookie | `<cookie>` / `<cleared>` |
| temp media root | `<media>` (inside strings) |
| mock and server base URLs | `<radarr>`, `<sonarr>`, `<openai>`, `<server>` (inside strings) |

Database ids are **not** normalised, because a fresh database and a fixed order make them
deterministic. `Normalizer::expand` turns the environment placeholders back into the replay's
own values before sending a request. In `shape_eq`, `<id>` matches any number or string;
`<number>` and `<bool>` match their kind; every other placeholder matches any string.

One step body is shape-only: the plain `multiple/get` of an encrypted key in `02`, whose value is
ciphertext.

## Scenarios

| File | Covers (02 / 03 / 01 / 09) |
|---|---|
| `01-onboarding-auth` | 02 §Authorization model, §Auth, §Version · 01 G1, G2, A1–A6 · 09 Q1, Q2 |
| `02-settings` | 02 §Settings · 03 setting-updates · 01 G3, G4, G6, S2, S2b, S4 · 09 Q37 |
| `03-mapping-directory` | 02 §Mapping, §Directory, §Image proxy (not configured) · 05 §1 · 01 S6 |
| `04-integrations-media` | 02 §Settings, §Media, §Subtitle, §Image proxy · 03 setting-updates, job-progress · 04 §Setting reactions · 05 §2–§3 · 01 G4, G5, S1, M1–M7 |
| `05-translation` | 02 §Translate, §Translation requests · 03 translation-requests, job-progress · 05 §6–§7 · 06 LocalAI and structured batch · 01 M8–M10, T1–T4, X2 · 09 Q5, Q27, Q28 |
| `06-schedule-webhooks` | 02 §Schedule, §Webhooks · 03 job-progress · 04 · 01 S5, S7, X1, X3 · 09 Q32, Q35 |
| `07-system` | 02 §Version, §Request templates, §Statistics, §Logs · 01 G5, D1, D2, S3, S8 · 09 Q10 |

Translation goes through the **LocalAI** provider (`service_type ["localai"]`) pointed at the
OpenAI mock's `/v1/chat/completions`, because the .NET OpenAI provider has a hard-coded base URL.
The mock answers `"[<target>] <text>"`. Its first Inception line contains `[hold]`, which the mock
holds for 15 s, so request B stays Pending and can be cancelled deterministically.

## .NET-only behaviour (C2 allow-list)

The Rust server deliberately differs from these recordings at the points below. A replay should
allow these differences instead of failing.

| Where | Recorded .NET behaviour | Rust (decision) |
|---|---|---|
| `01` anonymous signup after onboarding (`stray`, the step before the last login; nothing depends on it) | 200, sets a cookie | 403 or 401, no cookie: anonymous only until onboarding (09 Q2) |
| `01` `apikey/generate` after onboarding | anonymous | requires credentials after onboarding (09 Q2) |
| `01` login after `PUT users/{id}` with a password | 401 (hash scheme mismatch) | 200 (09 Q1) |
| `02` `multiple/set` with two targets + `remove_language_tag=true` | 200 | 400 `{message}` (09 Q37) |
| `05` requests `orderBy=CreatedAt&ascending=true` | newest first | oldest first (09 Q5) |
| `05` cancel of a Completed request | 200, becomes Cancelled | unchanged in the spec (09 Q28); keep |
| `05` remove of an active request | job keeps running, no `ActiveTranslations` | 09 Q27 |
| `04`–`07` 400s from model binding | ASP.NET ProblemDetails (`type,title,status,errors,traceId`) | any 400 with a JSON body |
| `02` setting endpoints | `GET /setting/{key}` is `text/plain`; 400 bodies are plain strings | may answer `{message}` JSON |
| `04`/`05` media lists | each `images[]` item embeds its parent `movie` (without images) | children do not embed parents (02 §Media) |
| `04`/`05` movie lists | the Radarr movie without a file is never synced, so `totalCount` excludes it | counted in `totalCount`, dropped only from `items` (02 §Media) |
| `04`/`05` show lists | a show's `path` is the raw Sonarr path; season and episode paths are mapped | the show path is mapped too (05 §1) |
| `04`/`05` `dateAdded` | local-kind timestamps without `Z` (`2021-03-04T05:06:07`) | UTC with `Z` (f1-types) |
| `06` `job/start` with an unknown `jobName` | 200 (Hangfire ignores it) | 200 or 404 |
| `06` `job/automation` with automation off | only `JobStateUpdated Processing`, no final state | `Processing` + exactly one final state (09 Q40) |
| `05` remove | no `ActiveTranslations` event | `ActiveTranslations` after remove (03, 09 Q27) |
| `07` statistics | `subtitlesByLanguage` also holds `src:tgt` pairs; extra `translationsByModel` and `*Json` string copies | `languagePairs` map (09 Q10) |
| `07` log stream entry | also has a PascalCase `LogLevel` (int) next to `logLevel` | `logLevel` only |
| `06` `jobs` | `currentState` mostly `Planned` | 09 Q32 |
| `05` `translate/models` (LocalAI) | `{options:[]}` | also accepts `?service=` (09 decision 10) |
| all | SignalR hubs | `/api/events` SSE (09 decision 2); compare by `sseTopic`/`sseEvent` |
