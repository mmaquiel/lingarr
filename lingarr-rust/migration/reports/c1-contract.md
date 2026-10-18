# c1-contract report

## Status

done

## Implemented

Crate `tests/contract` (package `lingarr-contract`). Its dependencies are all workspace versions:
tokio, axum, reqwest, serde, serde_json, anyhow, tempfile, tracing and tracing-subscriber. It uses
neither futures nor chrono, both of which were allowed but not needed. It depends on no other
`lingarr-*` crate.

- **`fixture`.** The serde fixture format, with the execution model documented in the module docs:
  - scenarios run in file order against one server that starts from a fresh database;
  - after each step, wait for its `waitFor` conditions, then for a 750 ms quiet period;
  - every event carries the step it arrived during;
  - within a step, events are grouped by channel.

  Also includes the 03 hub-method → SSE mapping (`sseTopic`/`sseEvent`), the SSE payload
  conversion (`JobStateUpdated(jobId, state)` → `{jobId, state}`) and `payload_matches` for waits.
- **`normalize`.**
  - `Normalizer` replaces values by key (timestamps, Hangfire job ids, versions, `apiKey`,
    `traceId`, `stackTrace`, `mediaHash`) and inside strings (registered literals, UUIDs,
    `new job id N`).
  - `expand` reverses the environment substitutions for replay.
  - `shape_only` reduces a value to its shape; `shape_eq(expected, actual) -> Result<(), Diff>`
    compares two values.
  - Placeholders: `<id> <timestamp> <uuid> <apikey> <cookie> <version>`, plus
    `<cleared> <text> <number> <bool> <hash>` and the environment tokens
    `<media> <radarr> <sonarr> <openai> <server>`.
- **`mocks`.** Radarr and Sonarr v3 mocks:
  - endpoints: `system/status`, `movie[/id]`, `moviefile[/id]`, `series[/id]`,
    `episode?seriesId&seasonNumber`, `episode/{id}` (with embedded series and file),
    `episodefile[/id]`, `tag` and `MediaCover` images;
  - the API key is accepted as the `apikey` query parameter or the `X-Api-Key` header, otherwise 401.

  The OpenAI-compatible mock serves `/v1/chat/completions` (per line, or a structured batch when
  `response_format` is set; camelCase or PascalCase items) and `/v1/models`. Translation is
  deterministic: `"[<target>] <text>"`. Any message containing `[hold]` is held for 15 s. Every
  mock records the requests it receives. The fixed data set lives in `src/mocks/data.rs`.
- **`media`.** `MediaTree` builds a temp directory matching the mock data: `.srt`/`.ass`
  sidecars in several languages, the captions `.en.sdh.srt`, `.en.cc.srt` and `.es.forced.srt`,
  and no video files. It also provides the two path mappings.
- **Recorder `record` binary** (`src/bin/record/`):
  - `app.rs`: `dotnet build -c Release` and the child process (temp database, Hangfire store, key
    ring and web root; override variables removed; dead proxy for the version check; killed on
    every exit path, including Ctrl-C).
  - `signalr.rs`: SignalR over long polling with reqwest (negotiate → handshake
    `{"protocol":"json","version":1}\u001e` → `JoinGroup` → poll and ping).
  - `session.rs`: the step engine.
  - `scenarios.rs`: seven scenarios.
- **Fixtures** `tests/contract/fixtures/01…07-*.json` and `fixtures/README.md` (regeneration,
  normalisation, scenario → spec ids, .NET-only allow-list).

## Not implemented

Endpoints from 02 that no fixture records:

- `GET /api/events`: Rust-only (09 decision 2). The hub events are recorded with their SSE names
  instead.
- `DELETE /api/schedule/job/remove/{jobId}`, 200 path: a job id is only known for translation
  jobs, and deleting one races the worker. Only the 404 path is recorded.
- `GET /api/image/*` with range requests: only plain GETs are recorded.
- `GET /api/directory/get` 403 and 500 paths: they need permission errors on the host. Only 200
  and 404 are recorded.
- 500 paths of `/api/auth/signup`, `/api/translate/bulk`, `/api/translate/content` and
  `/api/translate/models`: they need internal failures that can't be triggered through the API.
- Telemetry controller: out of scope (01, removed).
- `/api/translate/models?service=`: Rust-only (09 decision 10).

## Spec gaps

These are places where the recorded .NET behaviour contradicts or goes beyond 01–09. They are
also listed in the fixtures README allow-list.

- 02 §Logs: each stream entry also has a PascalCase `LogLevel` (int) next to `logLevel`.
- 02 §Settings: `GET /setting/{key}` answers `text/plain` (not JSON), and the 400 bodies of the
  setting endpoints are plain strings, not `{message}`.
- 02 general: model-binding failures (missing required fields, invalid enum values, non-numeric
  route values) answer ASP.NET ProblemDetails `{type,title,status,errors,traceId}`. 02 doesn't
  describe this shape.
- 02 §Media: every `images[]` item embeds its parent `movie` object. 02 says children don't
  embed parents.
- 02 §Media: `dateAdded` is serialised as a local-kind timestamp without `Z`
  (`2021-03-04T05:06:07`). The other timestamps are normalised, so this shows only there.
- 02 §Media: a Radarr movie without a file is never synced, so it isn't counted in `totalCount`.
  02 implies it is counted and dropped only from `items`.
- 02 §Statistics: besides the 02 fields, the response has `translationsByModel` and the raw
  `*Json` string columns (`subtitlesByLanguageJson`, …). The `src:tgt` pairs sit in
  `subtitlesByLanguage` (09 Q10).
- 02 §Schedule: `job/start` with an unknown `jobName` answers 200, because Hangfire ignores it.
- 03 §job-progress: with automation off, `AutomatedTranslationJob` sends `Processing` and no final
  state (09 Q40).
- 03 §translation-requests: `remove` sends no `ActiveTranslations` (09 Q27).
- 05 §1: a show's `path` is not mapped (the raw Sonarr path is stored), while season and episode
  paths are.
- 06 §OpenAI: the .NET OpenAI provider has a hard-coded `https://api.openai.com/v1/` base, so it
  can't be pointed at a mock. The recording uses the LocalAI provider in chat mode against the
  OpenAI mock.
- 09 Q1, Q2, Q5, Q10, Q27, Q28, Q32, Q35 and Q37 are recorded as the .NET app behaves (see the
  README allow-list).

## Requested changes

None to other crates.

- **`.gitignore`.** Its `bin/` rule, meant for .NET build output, also matches
  `tests/contract/src/bin/`. The recorder sources were committed with `git add -f`. A negation
  (`!tests/contract/src/bin/`) would keep later edits visible to `git status`. I didn't make that
  change because `.gitignore` is outside my crate.
- **Binary layout.** The brief names the binary `src/bin/record.rs`. It is
  `src/bin/record/main.rs` plus modules, which is still the binary `record`.

- **C2 replay.** C2 should start the Rust server the way the recorder starts .NET: same mocks,
  same media tree, Radarr and Sonarr configured through the settings API, one translation worker.
  It should honour `waitFor` and the 750 ms quiet period.
- **Fixed sync delay.** The Rust server's setting reaction schedules the sync one minute after
  url+key are complete (04), so the `04` replay waits about that long.

## Tests

- 26 unit tests across `fixture`, `normalize` (including `shape_eq`), `mocks`, `data` and `media`,
  each citing the spec it serves.
- `./ci.sh --quick -p lingarr-contract` passes (fmt, clippy `-D warnings`, tests).
- The recorder was run twice, and `git diff --exit-code tests/contract/fixtures` was clean.

## Review fixes

Rebased onto `rust-migration` (its `.gitignore` fix covers the review's nit; `Cargo.lock` taken
from the base and updated by cargo).

- **Second user (blocking).** `01` now creates `second` with the admin cookie, which both .NET
  and 09 Q2 allow, so the `GET /users`, `PUT /users/{id}`, login and `DELETE` steps that follow
  replay on a server that follows 09 Q2. The anonymous post-onboarding signup is a separate step
  (`stray`) near the end of `01`. A login as `admin` follows it, so the session cookie is the same
  whatever that signup answers, and nothing reads the user list after it. Its README allow-list row
  is updated.
- **Allow-list.** `fixtures/README.md` has the two missing rows: a movie without a file is
  missing from `totalCount` (02 §Media), and a show's `path` is unmapped (05 §1).
- **Auth disabled.** `01` sets `auth_enabled` to `"false"`, calls `GET /authenticated` and
  `GET /setting/theme` anonymously (200 `{authenticated:true, authType:"disabled"}` and 200),
  sets it back to `"true"`, and checks that the same anonymous call is 401 again (02
  §Authorization model step 3, §Auth `/authenticated`). .NET sends no `SettingUpdate` for
  `auth_enabled`.
- **Dead hub.** When a hub's poll loop stops (request error, non-200, 204, body error or a close
  frame), it now records the reason in the shared `EventLog`. The next step, or the end of the
  run, turns that into a session warning, so the recorder exits 1. Aborting the connections at
  shutdown doesn't trigger it.

Re-recorded twice: only `01` changed, and the two runs were byte-identical
(`git diff --exit-code tests/contract/fixtures`). `./ci.sh --quick -p lingarr-contract` passes.
