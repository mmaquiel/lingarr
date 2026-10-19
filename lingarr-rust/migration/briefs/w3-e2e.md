# w3-e2e: browser smoke test of the main flows against the built container

Agent kind: claude (heavy)      Files you own: `migration/reports/w3-e2e.md`, `migration/reports/w3-e2e/` (screenshots)      Branch: `rm/w3-e2e`

Stay in the project root (don't `cd`), one command per call. **Don't edit code**: you test and report; fixes are separate tasks. Commit only your report and screenshots.

## Environment (prepared by the orchestrator)
- The app runs in the container built from `rust-migration` at **http://127.0.0.1:19877/** (fresh SQLite DB, auth not yet set up, no `BASE_PATH`).
- Offline upstreams on the host (contract mocks, `tests/contract/src/mocks/`): the URLs and API keys are in `target/e2e/env.json`. **Inside the container** the host is `host.containers.internal`, so type URLs as `http://host.containers.internal:<port>` (same ports). The OpenAI-compatible mock answers any model; a translation is `[<target>] <text>` (`tests/contract/src/mocks/openai.rs`). Lines containing `[hold]` are held 15 s (useful to watch live progress).
- Media: the upstream roots `/media/movies` and `/media/tv` are mounted into the container at the same paths, so **no path mappings are needed**; the sidecar subtitles are listed in `tests/contract/src/mocks/data.rs`.
- Browser: the Chrome DevTools MCP (`mcp__chrome-devtools__*`) drives an isolated headless Chrome that can only load `http://127.0.0.1:19877/*`. Use snapshots for structure and screenshots as evidence (save them under `migration/reports/w3-e2e/` with `filePath`).

## Read first
- `docs/specs/01-frontend-use-cases.md` (use-case ids G*, A*, D*, M*, T*, S*, X*), `docs/specs/03-realtime.md`, `docs/specs/09-quirks-and-open-decisions.md` (decisions, so you don't report an accepted difference as a bug).

## Flows (in order; each step names the 01 ids it covers)
1. Onboarding: first visit redirects to onboarding; create the admin user; log in; reload keeps the session; log out and back in.
2. Settings: integrations (Radarr and Sonarr URL + key from `env.json`, test connection), languages (source English; targets Dutch and German), AI service (OpenAI-compatible/LocalAI pointed at the mock with any model name), and confirm the values survive a reload; secrets are masked.
3. Sync: run the movie and show sync from Tasks; Movies and Shows pages list the mock library with posters, search and sorting work, a show expands to seasons and episodes, subtitles are listed per item.
4. Translate one subtitle from a movie (manual translate to Dutch); watch the Translations page and the request detail update live (RequestProgress / LineTranslated over SSE) without reloading; the finished request shows the translated lines; the dashboard statistics change.
5. Request actions: start a translation whose subtitle has a `[hold]` line if one exists (otherwise any), cancel it while it runs, retry it, remove it.
6. Anything else in 01 you can reach in the remaining time (mapping page, schedules, webhook card, theme switch, logs page). Note the console errors and failed network requests on each page (`list_console_messages`, `list_network_requests`).

## Report: `migration/reports/w3-e2e.md`
- Status, environment (image tag, time).
- Per flow: PASS / FAIL with the 01 ids, the steps you did, evidence (screenshot file names), and for each failure: expected (spec reference), actual, console/network evidence, and your best guess of the crate/file at fault.
- `## Broken use cases`: table `id | severity (blocking/major/minor) | summary`.
- `## Not tested` with reasons.

Commit as `test(e2e): w3-e2e browser smoke report`.
