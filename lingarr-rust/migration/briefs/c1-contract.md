# c1-contract: record the .NET app's HTTP and real-time contract

Agent kind: claude      Crate you own: `tests/contract` (package `lingarr-contract`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/c1-contract`) with conventional-commit messages. Don't push.

The fixtures you record are the acceptance test for the Rust server: C2 (later, Codex) writes a replay harness that boots the Rust server against the **same mocks and the same media tree** and replays your fixtures in order. So the recording must be reproducible, and the mocks must be reusable from Rust tests.

## Read first
- `docs/specs/02-http-api.md` (whole), `docs/specs/03-realtime.md` (whole), `docs/specs/01-frontend-use-cases.md` (the flows: which calls the SPA makes, in which order)
- `docs/specs/04-background-jobs.md` §Startup sequence, `docs/specs/05-domain-logic.md` §1–§5 (what Radarr/Sonarr data and media files the app needs)
- `docs/specs/06-ai-providers.md` §Per-provider wire protocol (OpenAI) and §Structured batch protocol (what the OpenAI mock must answer)
- `docs/specs/09-quirks-and-open-decisions.md` (to know which differences the Rust side will have on purpose; don't record around them, just note them)
- The original app: `../Lingarr.Server/**`, `../Lingarr.Core/**`, `../Lingarr.Client/src/**` (to find exact calls and hub method names)

## Implement
1. **Library** (`src/lib.rs` + modules), usable from tests of other crates:
   - `fixture`: the fixture format (serde). One file per scenario under `fixtures/<NN>-<scenario>.json`: `{ name, spec: ["02 §Auth", ...], steps: [ { request: { method, path, query, headers (only meaningful ones: content-type, X-Api-Key, cookie marker), body }, response: { status, contentType, body } } ], events: [ { channel, name, payload, afterStep } ] }`. Scenarios run in file order against one server instance from a fresh DB; document this in the module doc.
   - `normalize`: replace values that change per run with placeholders (`"<id>"`, `"<timestamp>"`, `"<uuid>"`, `"<apikey>"`, `"<cookie>"`, `"<version>"`) in a documented, deterministic way, plus a `shape_eq(expected, actual) -> Result<(), Diff>` helper (key sets, types, placeholders match any value of the right kind; arrays compared element-wise) that C2 will use.
   - `mocks`: axum servers on 127.0.0.1:0 — a Radarr mock and a Sonarr mock (v3 API: system/status, movie, series, episode, episodefile, moviefile, tag, MediaCover images; whatever the sync and the image proxy call), driven by a fixed data set in `src/mocks/data.rs`; an OpenAI-compatible mock (`/v1/chat/completions` incl. `response_format` batch requests, `/v1/models`) whose translation is deterministic (e.g. `"[nl] " + text`). Each mock records the requests it received (C2 asserts on some).
   - `media`: builds the media tree in a temp dir that matches the mock data (movie and episode folders with `.srt`/`.ass` sidecars in a few languages, captions like `.en.sdh.srt`). No `.mkv` (ffmpeg is out of scope here).
2. **Recorder binary** (`src/bin/record.rs`): starts the mocks and the media tree, builds and starts the .NET app as a child process (`dotnet run --project ../Lingarr.Server -c Release` or the built dll) on a free port with a temp `SQLITE_DB_PATH`, `DB_HANGFIRE_SQLITE_PATH`, `ENCRYPTION_KEYS`, `RADARR_URL`/`SONARR_URL`/`*_API_KEY` pointing at the mocks (via the settings API where the SPA does it, so those calls get recorded too), waits for readiness, runs the scenarios, normalises, writes `fixtures/*.json`, and always kills the child. `cargo run -p lingarr-contract --bin record` regenerates everything; running it twice gives byte-identical fixtures.
3. **Scenarios**, at least:
   - onboarding + auth (pre-onboarding 403s, signup, login/logout, authenticated, API key generate and use, 401 without credentials);
   - settings get/set (single and many, encrypted keys come back decrypted, unknown key behaviour);
   - Radarr/Sonarr connection + sync + media lists (paging, search, ordering, include/exclude, thresholds) + subtitle discovery on the media tree;
   - mapping, directory browsing, version, statistics, logs (non-streaming parts), request templates;
   - a translation run end to end with the OpenAI mock: translate content, translate file, translation request via media (job), progress, completion, request list/details/lines, cancel, retry, remove;
   - schedule/jobs endpoints; webhook endpoints (Radarr/Sonarr payloads);
   - the main error path for each controller (404, 400 validation, 409 where it exists).
   Every endpoint in 02 appears in at least one step; list any you can't record (and why) in the report.
4. **Real-time**: subscribe to the three SignalR hubs (`/signalr/TranslationRequests`, `/signalr/SettingUpdates`, `/signalr/JobProgress`; see `../Lingarr.Client/src` for group joins) using the **long-polling transport over HTTP with `reqwest`** (negotiate → handshake `{"protocol":"json","version":1}\u001e` → poll), so no websocket crate is needed. Record every invocation (`target`, `arguments`) with the step after which it arrived. The Rust side uses SSE (09 decision 2): name the mapping from hub method to SSE event per 03 in the fixture (`channel` = hub, `name` = method, plus `sseEvent` from 03 when one exists).
5. **`fixtures/README.md`**: how to regenerate, the normalisation rules, the scenario list with the 01/02 ids each covers, and the known .NET-only behaviours that C2's allow-list will need (each pointing at its 09 Q/decision id).

Dependencies (workspace versions only): `tokio`, `axum`, `reqwest`, `serde`, `serde_json`, `anyhow`, `tempfile` (normal dependency here: the recorder and the replay need the temp media tree), `futures`, `tracing`, `tracing-subscriber`, `chrono`. Nothing else; ask in the report if something is unavoidable. Don't depend on other `lingarr-*` crates (they're being written in parallel).

## Tools you may run
`cargo`, `./ci.sh`, `dotnet build` / `dotnet run` (for `../Lingarr.Server` only), `curl` against `127.0.0.1`. The .NET build writes `bin/`/`obj/` inside your worktree: don't commit them. Make sure no `dotnet` process you started is left running when you finish.

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/**`, `docs/`, other `migration/` files, and anything in `../Lingarr.*` (read-only reference).
- Don't run podman.

## Done when
- `cargo run -p lingarr-contract --bin record` regenerates the fixtures deterministically (run it twice, `git diff --exit-code tests/contract/fixtures`).
- `./ci.sh --quick -p lingarr-contract` passes; unit tests cover `normalize`, `shape_eq` and the mocks (each cites the spec it serves).
- Fixtures, README and report `migration/reports/c1-contract.md` (Status / Implemented / Not implemented / Spec gaps — every place where the recorded .NET behaviour contradicts 01–09 — / Requested changes / Tests) committed.
