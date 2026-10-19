# c2-replay: contract replay harness

Agent kind: codex      Crate you own: `tests/contract` (package `lingarr-contract`), plus one opt-in step in `ci.sh`      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Stay there (don't `cd` into a crate). Commit on your branch (`rm/c2-replay`) with conventional-commit messages. Don't push.

C1 recorded the original .NET server into `tests/contract/fixtures/` together with the mocks, media tree, normaliser and `shape_eq` it used. C2 replays those fixtures against the **Rust** server and reports every difference that isn't justified by a decision.

## Read first
- `tests/contract/fixtures/README.md` (whole: order, credentials, waits, events, SSE mapping, normalisation, the C2 allow-list table)
- `tests/contract/src/**` (`fixture`, `normalize`, `mocks`, `media`, `bin/record` for how the recorder drives a server)
- `docs/specs/10-execution-plan.md` §5 Wave C (C2) and Gate 1 / Gate 2
- `docs/specs/03-realtime.md` (the SSE stream the replay subscribes to instead of the hubs; `SettingUpdate` is now sent for every changed non-secret key)
- `docs/specs/09-quirks-and-open-decisions.md` decision log and quirk resolutions (every allow-list entry must cite one)
- `docs/specs/08-runtime-config.md` (env vars to boot the Rust server: `DB_CONNECTION=sqlite`, `SQLITE_DB_PATH`, `ENCRYPTION_KEYS`, `LISTEN_ADDR`, `WEB_ROOT`, `MAX_CONCURRENT_JOBS`, …)
- `crates/server/src/{main.rs,lib.rs,config.rs,startup}` (how the server boots)

## Implement
1. **Boot**: build and spawn the real `lingarr-server` binary (`cargo build -p lingarr-server`, then run `target/debug/lingarr-server`; find the target dir via `cargo metadata` or `CARGO_TARGET_DIR`), on a free port, with a fresh SQLite DB, encryption key dir and web root in a temp dir, the same mocks and media tree as the recorder, `TZ=UTC`, and setting-override env vars removed. Outbound version checks must fail fast (point the latest-version URL at a dead address the same way the recorder does, or via the server's config if it has one). Kill the child at the end in every case.
2. **Replay**: run every fixture file in name order against the one server: expand placeholders (`Normalizer::expand`), send each step's request with the credentials rules from the README (track the latest session cookie and the generated API key), honour `waitFor` and the 750 ms quiet period, normalise the response and compare with `shape_eq` (status, content type, set-cookie placeholder, body; `stream: true` for the log stream).
3. **Events**: subscribe to `GET /api/events` (all topics) with the session cookie once one exists (reconnect after login; before that, events are not expected). Map recorded events by `sseTopic`/`sseEvent` and compare per step (`afterStep`) as a multiset per topic with arrival order kept within a topic. Extra `SettingUpdate` events for non-secret keys are allowed (03); everything else extra or missing is a difference.
4. **Allow-list** as data (`tests/contract/allow.json` or a Rust table), one entry per row of the README's C2 table, each with: fixture file, step selector (index or note), what may differ (status set, body shape, events), and the justifying 09 id. Nothing may be allowed without an id.
5. **Pending list** (separate from the allow-list): routes the Rust server doesn't have yet (Wave 2: media, subtitle, translate, translationRequest, schedule, webhook, image, statistics) are listed by path prefix with the owning task (`W2-api`). Steps on pending routes, and steps whose `waitFor` depends on them, are reported as `PENDING` and don't fail the run. Steps that only fail because earlier pending steps didn't create state should also be `PENDING` (mark the dependency explicitly, don't guess). W2 tasks will delete their entries.
6. **Report**: print a summary per file (passed / allowed / pending / failed) and each failure's path, expected vs actual (via `Mismatch`). Exit status / test result fails on any `failed`.
7. **Entry points**: an `#[ignore]`d integration test `tests/contract/tests/replay.rs` (`cargo test -p lingarr-contract --test replay -- --ignored --nocapture`) and a `--contract` flag in `ci.sh` that runs it (opt-in: not part of the default run, because it takes minutes). Document both in `tests/contract/fixtures/README.md` (new "Replay" section).

Dependencies (workspace versions only): what `lingarr-contract` already uses, plus `futures`, `eventsource-stream` only if it's already in the workspace (otherwise parse SSE by hand over `reqwest`'s byte stream; it's a few lines), `tokio-util`. Ask in the report if something else is unavoidable.

## Expected state when you finish
W1-http is merged, so auth, settings, mapping, directory, version, request templates, events and logs exist. **Gate 1 requires the replay green for those endpoints** (`01`, `02`, `03`, and the version/templates/logs steps of `07`). Everything that fails there is either a real server bug (list each in the report under "Server differences", with file/step, expected vs actual, and the spec that decides; don't fix the server) or a missing allow-list/pending entry (add it with its id). Don't weaken `shape_eq` to make things pass.

## Tests required
- Unit tests for the allow-list and pending matching, SSE parsing (multi-line `data:`, comments, `retry:`), and event comparison (multiset per topic, order within topic, allowed extra `SettingUpdate`).
- The replay itself is the integration test.

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/**`, the recorded fixture JSON files, `docs/`, other `migration/` files. In `ci.sh`, only add the `--contract` flag and its step.
- Don't run podman, don't run the .NET recorder.

## Done when
- `./ci.sh --quick -p lingarr-contract` passes; `./ci.sh --contract` runs the replay, and its result is in the report (per-file summary, every failure listed).
- Report `migration/reports/c2-replay.md` (Status / Implemented / Not implemented / Server differences / Spec gaps / Requested changes / Tests), committed.
