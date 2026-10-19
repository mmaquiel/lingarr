# w2-api: remaining HTTP routes, startup wiring and recovery, full contract replay

Agent kind: codex      Crate you own: `crates/server` (package `lingarr-server`), plus deleting entries from `tests/contract/pending.json`      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Stay there (don't `cd` into a crate). Commit on your branch (`rm/w2-api`) with conventional-commit messages. Don't push.

Everything below the HTTP layer is merged: W2-pipeline and W2-automation (`crates/translation`), W2-media, W1-integrations, W1-jobs. Read their reports' "API for W2-api" sections and use those APIs; don't reimplement behaviour in route handlers. W1-http built the server structure: add one module per area under `src/api/` the same way.

## Read first
- `migration/reports/{w2-pipeline,w2-automation,w2-media,w1-integrations,w1-http,c2-replay}.md`
- `docs/specs/02-http-api.md` §Media, §Subtitle, §Translate, §Translation requests, §Schedule, §Webhooks, §Image proxy, §Statistics (and the intro: errors, auth)
- `docs/specs/03-realtime.md` (every event must now be emitted by something; check each one)
- `docs/specs/04-background-jobs.md` §Startup sequence (whole), §Setting reactions
- `docs/specs/08-runtime-config.md` (`MAX_CONCURRENT_JOBS`, subtitle cache root, …)
- `docs/specs/09-quirks-and-open-decisions.md` decisions 9, 10 and Q5, Q21 (deferred), Q24, Q27–Q29, Q35, Q37, Q41, Q44
- `tests/contract/fixtures/README.md` (§Replay), `tests/contract/pending.json`, `tests/contract/allow.json`

## Implement
1. **Routes**: media (movies/shows list, include, include/all, include/summary, threshold), subtitle (`/all`), translate (`/file`, `/bulk`, `/content` with its fixed 500 `{error}` mapping, `/languages`, `/models?service=` per decision 10), translationRequest (list/get/active/cancel/retry/resume/remove), schedule (list/start job), webhook (`/radarr`, `/sonarr`: validation 400s, `Test` → 200 and nothing queued per Q35, else enqueue `WebhookJob`), image proxy (02 §Image proxy over `lingarr-integrations`'s `fetch_image`, invalid path → 404), statistics (get, daily/{days}, reset).
2. **Startup wiring** (04 §Startup sequence, in order): migrate, settings overrides (already there), build one of each service (job queue, event bus, settings store, language catalog, media service, provider factory, media sync, request service), `wire_jobs`, register recurring jobs, `delete_orphaned_processing`, request recovery, then start the job runner with `MAX_CONCURRENT_JOBS` workers and the HTTP listener; graceful shutdown stops the runner (bounded) and the listener.
3. **Setting reactions**: switch them to W2-automation's single registration helper (see its report) so there's one place that (re)registers recurring jobs.
4. **Contract replay**: delete your entries from `tests/contract/pending.json` and make `./ci.sh --contract` pass with **no pending and no failed steps**. Every difference you can't fix must be a real decision: add it to `allow.json` only if a 09 id already justifies it; otherwise list it in the report under "Spec gaps" for the orchestrator (don't invent allowances).

Dependencies (workspace versions only): add `lingarr-translation`, `lingarr-media`, `lingarr-integrations`, `lingarr-languages` as needed. Ask in the report if something else is unavoidable.

## Tests required (real listener + `reqwest`, DB on every engine via `test_databases()`, fakes for providers and Radarr/Sonarr via wiremock)
- Every route's status codes, validation messages and response shapes (02), including auth on each.
- Startup order (orphans deleted before recovery; recovery before workers), graceful shutdown.
- An end-to-end test: configure a fake provider and media tree, create a translation, observe `RequestProgress`/`LineTranslated`/`ActiveTranslations`/`JobStateUpdated` on `/api/events`, file written.
- Each test cites its spec (`// 02 §Translate`) or Q id.

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, `crates/db`, other crates, `docs/`, other `migration/` files, the recorded fixture JSON. In `tests/contract`, only `pending.json` (deleting entries) and `allow.json` (entries justified by an existing 09 id).
- Don't run podman.

## Done when
- `./ci.sh --quick -p lingarr-server` passes with Postgres exercised, and `./ci.sh --contract` passes (paste its summary table into the report).
- Report `migration/reports/w2-api.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
