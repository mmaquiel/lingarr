# 10 – Execution plan: multi-agent migration with Herdr

How to build the Rust version of Lingarr from specs 01–09 with several Codex and Claude agents running in parallel. **Herdr** manages their terminals, worktrees and lifecycle.

Status: plan only. Nothing here has been started.

---

## 1. Scope changes this plan introduces

| Change | Consequence |
|---|---|
| **The Vue SPA is replaced by a Leptos client-side app** (WASM, compiled to static files and served by the Rust server). | 01 becomes the **UI spec** for the Leptos app rather than a contract the server must satisfy. Every screen and use-case ID in 01 must be rebuilt. The Vue code in `Lingarr.Client/` is reference only. |
| **The REST API (02) and SSE stream (03) stay the public contract.** The Leptos app talks to the server over the same REST + SSE API, through a shared Rust types crate. | External clients (01 X2: subtitle tools calling `/api/translate/*`, Radarr/Sonarr webhooks) keep working. The UI doesn’t use Leptos server functions: they would tie the UI to the server build and bypass the documented API. |
| Several quirks were kept only because the Vue SPA depended on them. | Re-decided in 09 decision 13: Q4 no longer applies; Q5 (inverted sort) is fixed; Q36 (webhook URL card) is fixed in the new UI; Q31 (reconnect) is designed out by 03. |
| The UI must match Vue only in **use cases and behaviour** (09 decision 13). | Agents may change the visual design and keep the theme list (01 G6). They don’t copy Vue layouts pixel for pixel. |

These decisions are already recorded in 01 and 09.

---

## 2. Technology and dependency budget

Rule: **use the standard crate for each job, and nothing else.** Every crate must appear in `lingarr-rust/DEPENDENCIES.md` with a one-line reason. Agents **cannot** add a dependency themselves: they ask the orchestrator in their report, and the orchestrator decides and edits the workspace `Cargo.toml`. Use workspace dependency inheritance (`[workspace.dependencies]`) so versions are defined in one place. Turn off default features where the crate allows it.

### Server

| Need | Crate | Notes |
|---|---|---|
| Async runtime | `tokio` | `rt-multi-thread, macros, fs, process, signal, time, sync` |
| HTTP server | `axum` | includes SSE (`axum::response::sse`) |
| Static files, tracing, compression | `tower-http` | `fs, trace, compression-gzip` only |
| Cookies | `axum-extra` | `cookie-signed` feature: signed session cookie (user id + expiry). No session store crate. |
| Serialisation | `serde`, `serde_json` | |
| Database | `sea-orm` + `sea-orm-migration`, both pinned to **2.0.x** (2.0.4 at the time of writing) | **Decided (user):** a library that hides the differences between engines; SeaORM chosen over Diesel, sqlx and Toasty (comparison by GitHub stars and downloads, 2026-10-18). It is built on `sqlx`, picks the engine at runtime from the connection URL (`sqlite:`, `postgres:`; MySQL dropped, 09 decision 15), and writes portable migrations through its schema builder. Features: `runtime-tokio-rustls, sqlx-sqlite, sqlx-postgres, with-chrono, with-json, macros`, `default-features = false`. Entities are hand-written in `crates/db` (no `sea-orm-cli` codegen step). Raw SQL is allowed only where the query builder can’t express something (the job-claiming query, 04), and must have tests on every engine. |
| HTTP client | `reqwest` | `rustls-tls, json`, `default-features = false` |
| Errors | `thiserror` (libraries), `anyhow` (binary only) | |
| Logging | `tracing`, `tracing-subscriber` | in-memory log buffer for `/api/logs/stream` is a custom `tracing` layer |
| Time | `chrono` | matches SeaORM’s `with-chrono` |
| Cron (5-field) | `croner` | the `cron` crate requires a seconds field |
| Ids | `uuid` | `v4` |
| Cancellation, stream helpers | `tokio-util`, `tokio-stream` | `CancellationToken`; `BroadcastStream` for SSE |
| Crypto | `aes-gcm`, `pbkdf2`, `sha2`, `hmac`, `rand`, `base64` | RustCrypto family. `subtle` for the constant-time API-key comparison (already pulled in by RustCrypto). |
| Regex | `regex` | markup removal, SRT time lines |
| Language data | `icu_locale` (=2.3.x) + `icu_experimental` (pinned exactly, 0.6.x: display names) | **Decided (09 decision 4).** Server only; the web crate never links ICU4X. Start with compiled data; if it adds more than ~5 MB to the release binary, switch to English-only data generated with the `icu4x-datagen` tool (a tool, not a dependency). Rules in 05 §8. |

Not allowed without a recorded reason: other ORMs or query builders (`diesel`, direct use of `sqlx` alongside SeaORM), extra web frameworks, `lazy_static`/`once_cell` (use `std::sync::LazyLock`), `dashmap`/`moka` (a `RwLock<HashMap>` with expiry covers the settings cache), `async-trait` (use native async traits, or boxed futures where `dyn` is needed), template engines, `openssl`.

Dev-only: `wiremock` (provider and integration HTTP tests), `tempfile`. Nothing else without approval.

### Web client (Leptos, CSR)

| Need | Crate / tool | Notes |
|---|---|---|
| UI framework | `leptos` **=0.8.22** (latest stable; pinned exactly, not the 0.9 beta), `leptos_router` (the matching 0.8 release) | `csr` feature |
| HTTP + EventSource | `gloo-net` | `http`, `eventsource` features |
| Browser APIs | `web-sys`, `wasm-bindgen` | only the `web-sys` features actually used (localStorage, document base URI, file download for log export) |
| Panic messages | `console_error_panic_hook` | |
| Shared types | the workspace `lingarr-types` crate | |
| Build | **Trunk** (tool, not a crate) | produces `dist/` (`index.html`, `.wasm`, `.js`, CSS) |
| CSS | Tailwind through Trunk’s built-in Tailwind support (standalone binary, **no npm**) | reuse the theme tokens from `Lingarr.Client` (G6 theme list) |
| Charts (dashboard D1) | hand-written SVG component | no chart crate |
| JSON tree editor (S3) | hand-written component over `serde_json::Value` | no editor crate |

`BASE_PATH`: the server injects `<base href>` (01); the app reads `document.baseURI` at startup and passes it to the router `base` and to the HTTP and EventSource clients.

### Tooling and CI (no runtime dependencies)

`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo machete` (finds unused dependencies), `cargo deny check` (licences, duplicate versions, advisories), `trunk build --release`. The Postgres test database runs with **podman**: `podman-compose -f lingarr-rust/dev/db.compose.yml up -d`.

---

## 3. Repository layout

The migrated project lives in **`./lingarr-rust/`**, which is **the new root of the project**: everything the Rust version needs to build, test, document and ship sits inside it, and nothing in it may reference paths outside `lingarr-rust/` (except the read-only references to the original code that briefs give during the migration). The work happens on the integration branch `rust-migration` (created from `main`). The .NET and Vue code at the repository root stays untouched for reference and contract recording until a final cut-over, which is a separate user decision after Gate 3 (e.g. promote `lingarr-rust/` to the repository root, or split it into its own repository).

Step 0.1 moves the specs into the new root with `git mv docs/rust-migration lingarr-rust/docs/specs`, so that from Wave 0 on, every brief refers to `lingarr-rust/docs/specs/<file>`. Spec references below use the short form `01`…`10`.

All agents run with their working directory set to `<worktree>/lingarr-rust`. Every command in briefs, CI and this plan is relative to that directory.

```
lingarr-rust/             # new project root
  README.md               # how to build, run and test the Rust version
  Cargo.toml              # workspace; only the orchestrator edits members/dependencies
  Cargo.lock
  DEPENDENCIES.md         # every crate + reason
  ci.sh                   # all gates (§6)
  Containerfile           # Wave 3
  docs/specs/             # specs 01–10 (moved here in step 0.1)
  migration/briefs/       # task briefs + review brief (removed at cut-over)
  migration/reports/      # implementer and reviewer reports (removed at cut-over)
  crates/
    types/                # lingarr-types: API DTOs, enums (status, media type, tier), event payloads. serde only. Shared by server and web.
    core/                 # settings keys + typed accessors, domain errors, shared traits (TranslationService, JobQueue, LanguageCatalog, MediaClient, EventBus)
    db/                   # pools, baseline migration (07), repositories, encrypted settings, settings cache
    subtitles/            # SRT/SSA parse+write, markup, karaoke, overlap fix, translator info, CreateFilePath (pure)
    languages/            # LanguageCatalog impl on ICU4X (05 §8)
    providers/            # five AI providers, prompts, templates, retry, batch (06)
    integrations/         # Radarr/Sonarr clients, path mapping, sync, images, get-or-sync (05 §1–2)
    media/                # subtitle discovery, ffprobe/ffmpeg extraction, embedded-subtitle cache (05 §3)
    jobs/                 # queue runtime, scheduler, locks, retries, recovery (04, 07 §Job tables)
    translation/          # request service, translation job, media processor, automation, webhooks, statistics (04, 05 §5–7, §11)
    server/               # axum binary: config, auth, routes (02), SSE (03), logs, static web, startup sequence (08)
    web/                  # Leptos CSR app (01)
  tests/contract/         # recorded HTTP fixtures + replay harness
  dev/                    # podman compose file for the Postgres test DB
```

Each crate has **one owning agent per wave**. Shared files (`Cargo.toml`, `Cargo.lock`, `crates/types`, `crates/core`) belong to the orchestrator after Wave 0. Agents that need a change there say so in their report instead of editing.

---

## 4. Agent roles and Herdr mechanics

### Roles

| Role | Who | Responsibilities |
|---|---|---|
| **Orchestrator** | this Claude session, in its own Herdr pane, on the `rust-migration` branch in the main checkout | writes briefs, creates worktrees, starts agents, waits on their state, reads reports, runs gates, merges, updates specs when gaps are found, escalates to the user |
| **Implementer** | Codex or Claude, one per task, each in its own worktree | implements exactly one brief, writes tests, writes a report |
| **Reviewer** | a fresh agent (never the implementer), kind assigned per task in §5 | checks the branch against the brief, the spec sections and the original C#/Vue code; reports findings, doesn’t edit |
| **User** | you | approves wave gates, answers escalations and approval prompts, decides open decisions |

### Agent mix: about even

**User decision (2026-10-19): spread the work evenly between Codex and Claude when possible and when quotas allow it.** This replaces the original ~75 % Codex target.

- **Model tier (user decision 2026-10-19): use the lighter models as much as possible.** `TIER=light` (default in `migration/dispatch.sh`): GPT-6 Luna for Codex, Sonnet 5.5 for Claude. `TIER=heavy` only for complex tasks: GPT-6.1-Sol (high effort) for Codex, Opus 5.5 for Claude. Heavy from here on: W2-automation, W2-api and their reviews, W2-pipeline's fix, W3-e2e. Everything else (fixes of small findings, web fixes, reviews of small diffs, W3-container, W3-todo-sweep, W3-docs) is light. The ledger records the tier.
- **OpenCode (user decision 2026-10-19)** is a third agent kind for lightweight work: `TIER=light` → `opencode/deepseek-v4.1-flash-free` (200k context), `TIER=medium` → `opencode-go/deepseek-v4.1-flash` (1M context; for medium-light tasks that read a lot, e.g. W3-docs or W3-todo-sweep). No heavy tier. Its permissions mirror the Claude allow-list (`migration/opencode-agent.jsonc`: unknown shell commands denied, no push/podman/web, no edits outside the worktree). A task that OpenCode can't finish goes back to Codex/Claude.
- The task tables in §5 name the planned kind per task; the orchestrator may swap a task to the other kind to keep the running tally near 50/50 or to work around an exhausted quota.
- Every task still gets a **cross-kind review** where possible (a Claude implementation gets a Codex review and vice versa). When the other kind has no quota, a fresh agent of the same kind reviews, and the ledger notes it.
- Fix loops reuse the reviewed worktree; a fixer counts as a dispatch of its kind.
- The orchestrator keeps its own Claude usage low: it reads reports and gate output, not full transcripts or diffs (that is the reviewer’s job), and uses `herdr agent read` only when an agent is blocked or stalled.
- **Tally:** the orchestrator keeps a dispatch tally in `migration/reports/ledger.md` (task, role, kind, outcome) and balances the next dispatches from it.

**Concurrency:** at most **4 implementers + 2 reviewers** running at once. More than that mostly produces merge conflicts and more for the orchestrator to read.

### Per-task lifecycle in Herdr

All commands run from the orchestrator’s pane, inside Herdr (`test "$HERDR_ENV" = 1`). Every ID is read from the JSON responses, never guessed.

1. **Brief:** the orchestrator writes `lingarr-rust/migration/briefs/<task-id>.md` (template in §7) and commits it to `rust-migration`.
2. **Worktree:**
   `herdr worktree create --branch rm/<task-id> --base rust-migration --label <task-id> --no-focus`
   Read the new workspace and root pane ids from the response. Then move the pane into the project root before starting anything there: `herdr pane run <pane-id> "cd lingarr-rust"`.
3. **Start the agent** in that pane, with a name equal to the task id (lowercase, ≤32 chars, e.g. `w1-subtitles`) and the kind §5 assigns:
   `herdr agent start w1-subtitles --kind codex --pane <pane-id> -- <agent args>`
   The `<agent args>` are the permission flags in “Agent permissions” below; never start an agent without them.
4. **Prompt:**
   `herdr agent prompt w1-subtitles "Your working directory is the project root. Read migration/briefs/w1-subtitles.md and implement it. When finished, write migration/reports/w1-subtitles.md as the brief describes and stop." --wait --timeout 3600000`
5. **Monitor:** if the wait returns `blocked`, read the screen with `herdr agent read w1-subtitles --source recent-unwrapped --lines 150`. Approval prompts and questions **go to the user**; the orchestrator never approves on the agent’s behalf. If it returns `idle`/`done`, go to the gates. If the wait times out while the agent is still `working`, wait again; after two timeouts, read the screen and decide whether to intervene.
6. **Gates** (§6): the orchestrator runs them in a separate pane in that worktree (`herdr pane split … --no-focus`, then `herdr pane run`, `herdr pane wait-output`).
7. **Review:** split a new pane in the same worktree workspace with `--cwd <worktree>/lingarr-rust`, then start the reviewer with the review kind §5 assigns:
   `herdr agent start w1-subtitles-rev --kind <codex|claude> --pane <pane-id>`, prompting it with `lingarr-rust/migration/briefs/review.md` + the task id. Findings go to `lingarr-rust/migration/reports/<task-id>.review.md`.
8. **Fix loop:** the orchestrator forwards the findings that must be fixed to the implementer (`herdr agent prompt w1-subtitles "…" --wait`). The loop runs at most twice; after that, escalate to the user.
9. **Merge:** rebase `rm/<task-id>` on `rust-migration`, run the gates again, then merge. Exit the agents (`herdr agent send-keys <name> ctrl+c` or the agent’s exit command). Remove the worktree with `herdr worktree remove --workspace <id>` **only once the branch is merged**.

Notifications: when an agent finishes in the background, Herdr shows it as `done`. The orchestrator checks `herdr agent list` between steps and never relies on the focused UI.

### Agent permissions (09 decision 14)

Goal: no agent ever stops at an approval prompt, and no agent can change anything outside its own worktree. Versions checked: codex-cli 0.163.0, Claude Code 2.1.302. Paths: `<repo>` = the main checkout (`/Users/mmaquiel/Developer/lingarr`), `<wt>` = the task’s worktree.

**Codex**
```
herdr agent start <name> --kind codex --pane <pane-id> -- \
  -s workspace-write -a never \
  -c sandbox_workspace_write.network_access=true \
  --add-dir <repo>/.git --add-dir ~/.cargo
```
- `workspace-write`: writes only inside its working directory (`<wt>/lingarr-rust`) plus the added dirs; reading the original code elsewhere still works.
- `-a never`: never asks; a failed command is reported back to the model.
- Network on, so `cargo` can download crates (and talk to the test databases on localhost).
- `<repo>/.git`: a worktree’s git data lives there, so commits need it. `~/.cargo`: the shared crate download cache.

**Claude Code**
```
herdr agent start <name> --kind claude --pane <pane-id> -- \
  --permission-mode dontAsk \
  --add-dir <repo>/.git \
  --settings <repo>/lingarr-rust/migration/agent-settings.json
```
`dontAsk` refuses anything not explicitly allowed instead of prompting, so the agent never ends up `blocked`. `agent-settings.json` (written by the orchestrator in step 0.0) allows:
- the file read, search and edit tools;
- `Bash(cargo:*)`, `Bash(trunk:*)`, `Bash(rustup:*)`, `Bash(rg:*)`, `Bash(ls:*)`, `Bash(mkdir:*)`;
- `Bash(git status:*)`, `Bash(git diff:*)`, `Bash(git log:*)`, `Bash(git add:*)`, `Bash(git commit:*)`, `Bash(git show:*)`.

It denies `Bash(git push:*)`, `Bash(podman:*)`, `Bash(rm -rf:*)`, `WebFetch` and `WebSearch`. Only W3-e2e also gets the Chrome DevTools MCP tools, and only for `localhost`.

**Rules for both**
- **Never** `--dangerously-bypass-approvals-and-sandbox` (Codex) or `--dangerously-skip-permissions` / `bypassPermissions` (Claude).
- **No push, no podman** for agents. The orchestrator starts the Postgres test container once (`podman-compose -f dev/db.compose.yml up -d`, step 0.1) and agents connect over localhost. W3-container builds images through the orchestrator: the agent writes the `Containerfile`, the orchestrator runs `podman build`.
- **Folder trust:** both CLIs ask once whether to trust a new folder, and each worktree is new. Pre-trust the worktree folders in each CLI’s own config before starting the agent, where the CLI supports it (step 0.0 finds out how). If a trust prompt still appears, it goes to the user like every other prompt; the orchestrator doesn’t answer it.
- **Build output:** each worktree has its own `target/` (no shared `CARGO_TARGET_DIR`, so parallel builds don’t wait on each other’s lock). The orchestrator deletes `target/` when a task is merged; expect several GB per active worktree.
- If the smoke test (step 0.0) shows a flag behaving differently, the orchestrator fixes this section before the first real task.

---

## 5. Waves

Each wave ends with a **user gate**: you review the merged result and approve the next wave.

Columns: **Impl** = implementer kind, **Review** = reviewer kind (see §4 agent mix). Totals: 25 tasks; Claude implements 6 and reviews 6.

### Wave 0 — Foundation (mostly sequential; the orchestrator + Codex/Claude implementers)

| Id | Task | Impl | Review | Output |
|---|---|---|---|---|
| 0.0 | Permission smoke test (§4 “Agent permissions”): one Codex and one Claude agent in a throwaway worktree build a hello-world crate and commit; confirm no prompts, no `blocked` state, cargo downloads work, nothing written outside the worktree; then delete the worktree | orchestrator | – | confirmed flags |
| 0.1 | `git mv docs/rust-migration lingarr-rust/docs/specs`; create the `rust-migration` branch and the `lingarr-rust/` workspace with its README; one-off dump of the .NET culture data for the W1-languages parity report (05 §8); start the shared Postgres test container | create the `rust-migration` branch and the `lingarr-rust/` workspace with its README | orchestrator | – | specs in the new root, empty workspace |
| F1 | `types` crate: every DTO, enum and event payload from 02/03, with serde attributes (camelCase, enums as strings, nulls omitted) | Codex | Codex | crate + JSON round-trip tests against examples in 02/03 |
| F2 | `core` crate: settings keys with typed accessors (09 Q12 booleans), error model, traits (`TranslationService`, `BatchTranslationService`, `LanguageCatalog`, `MediaClient`, `JobQueue`, `EventBus`) and test fakes for each | **Claude** | Codex | crate; trait docs reference spec sections |
| F3 | `db` crate: SeaORM entities for every table in 07, then the baseline migration (`sea-orm-migration`, 07 incl. job tables and `language_pairs_json`), seeds, repositories, settings cache, AES-GCM encrypted settings | Codex | **Claude** | crate + tests on SQLite and Postgres (podman) |
| F4 | `server` skeleton: config/env (08), startup sequence stubs, health route, static file serving with `<base href>` injection and the `index.html` fallback | Codex | Codex | binary that boots on both DBs |
| F5 | CI script `ci.sh` (all gates in §6) and `dev/db.compose.yml` | Codex | Codex | |
| 0.2 | Write the Wave 1 briefs | orchestrator | – | `migration/briefs/w1-*.md` |

Order: 0.0 and 0.1 first; then F1 and F5 in parallel; then F2 (it needs `types`); then F3 and F4 in parallel.

**Gate 0 (user):** approve the frozen interfaces (`types`, `core`, the `db` repository API). After this they change only through the orchestrator.

### Wave C — Contract recording (in parallel with Waves 0–1)

Independent of the Rust code; start it on day 1.

| Id | Task | Impl | Review |
|---|---|---|---|
| C1 | Run the current .NET app with `dotnet run` (SQLite; agents can’t run podman), with mocked Radarr/Sonarr (fixture HTTP server) and a mocked OpenAI-compatible endpoint. Record request/response pairs for every endpoint in 02 and every SPA flow in 01, plus the real-time event sequences for a translation run. Store them as JSON fixtures in `tests/contract/fixtures/`, with fields that change per run (ids, timestamps) normalised. | **Claude** | Codex |
| C2 | Replay harness: a test that boots the Rust server against a fresh DB and replays the fixtures, comparing status and JSON shape. Differences that the decisions in 09 justify (FIX items, SSE instead of hubs) go in an allow-list, each pointing at its Q/decision id. | Codex | Codex |

### Wave 1 — Independent modules (parallel, ≤4 at a time)

| Id | Crate | Spec | Impl | Review | Needs |
|---|---|---|---|---|---|
| W1-subtitles | `subtitles` | 05 §4, §9, §10; Q7, Q8, Q15 | Codex | Codex | `core` |
| W1-providers | `providers` | 06; Q16, Q18 (TODO), Q19 | Codex | **Claude** | `core` (`LanguageCatalog` fake) |
| W1-integrations | `integrations` | 05 §1–2 | Codex | Codex | `db` |
| W1-jobs | `jobs` | 04 §Execution model, 07 §Job tables; Q13, Q32, Q40 | Codex | **Claude** | `db` |
| W1-http | `server` | 02 §Authorization + auth/setting/mapping/directory/version/requesttemplate endpoints, 03 SSE broadcaster, logs stream, 08; Q1, Q2, Q3, Q12, Q23 | Codex | **Claude** | `db`, `core` |
| W1-web-shell | `web` | 01 G1–G8, A1–A6; app layout, router + `BASE_PATH`, HTTP client, shared EventSource client with reload-on-reconnect (03), theme switcher, notifications, form validators | **Claude** | Codex | `types` |
| W1-languages | `languages` | 05 §8 incl. “Implementation with ICU4X”; Q43 | Codex | Codex | `core`; the .NET culture dump from 0.1 for the **parity report** (user reviews it at Gate 1) |

Order: start subtitles, jobs, http and web-shell first (the most work, or other tasks depend on them). Providers and integrations go into the first free slots.

**Gate 1 (user):** all crates merged; gates green; contract replay green for the auth/settings/mapping/directory/version endpoints; the W1-languages parity report reviewed and accepted.

### Wave 2 — Integration (parallel, ≤4 at a time)

| Id | Scope | Spec | Impl | Review | Needs |
|---|---|---|---|---|---|
| W2-media | `media`: sidecar discovery, ffprobe/ffmpeg extraction, combined views, source selection, cache refresh/prune | 05 §3; Q25, Q33 | Codex | Codex | subtitles, languages (fake ok) |
| W2-pipeline | `translation`: request service (create/dedup/retry/resume/remove/cancel), translation job (individual + batch, context, duplicate cache, fallback chain, validation), `/translate/content`, statistics | 05 §6–7, §11; Q6, Q10, Q22, Q26–Q30, Q37–Q39, Q41 | **Claude** | Codex | subtitles, providers, jobs, media |
| W2-automation | media processor, automated translation job, webhooks, sync/cleanup/statistics jobs wired into `jobs` | 04, 05 §5; Q9, Q11, Q34, Q35 | Codex | **Claude** | pipeline API (trait), integrations, media |
| W2-api | remaining routes: media, subtitle, translate, translationRequest, schedule, webhook, image, statistics; startup recovery; all SSE events emitted | 02, 03, 04 §Startup | Codex | **Claude** | the crates above |
| W2-web-media | Dashboard, Movies, Shows pages | 01 D1–D3, M1–M11 | Codex | Codex | web-shell, types |
| W2-web-translations | Translations list and detail pages | 01 T1–T4 | Codex | Codex | web-shell, types |
| W2-web-settings | Settings pages incl. request-template editor, mapping (with new sidebar entry), tasks, logs | 01 S1–S8; decisions 10, 11; Q36 | **Claude** | Codex | web-shell, types |

Order: pipeline before automation and api (they call its API). The web tasks don’t depend on the backend tasks, so they fill free slots, building against `types` and the contract fixtures.

**Gate 2 (user):** whole app runs locally; full contract replay green; a manual smoke test of each 01 use-case group.

### Wave 3 — Hardening and release (parallel, ≤3)

| Id | Scope | Impl | Review |
|---|---|---|---|
| W3-e2e | End-to-end smoke tests of the main flows (onboarding → login → configure → sync → translate one subtitle → see live progress) with the Chrome DevTools MCP against the built container; report broken use-case IDs | **Claude** | Codex |
| W3-container | `Containerfile` (multi-stage: cargo + trunk build → slim runtime with ffmpeg/ffprobe), multi-arch (amd64/arm64), volumes `/app/config` and media mounts (08); built and run with podman | Codex | Codex |
| W3-todo-sweep | List every `TODO(Qnn)` with its status and either fix it or confirm it is deferred in 09 | Codex | Codex |
| W3-docs | Update the specs in `docs/specs/` so they describe what was actually built; finish `README.md`; write the user-facing upgrade note (fresh DB, re-enter secrets, SSE) | Codex | Codex |

**Gate 3 (user):** release decision, and the cut-over decision (promote `lingarr-rust/` to the repository root, or split it into its own repository; remove `migration/`).

---

## 6. Definition of done (gates run by the orchestrator for every task)

1. `lingarr-rust/ci.sh` passes in the task’s worktree: fmt, clippy `-D warnings`, `cargo test` (incl. Postgres when the crate touches the DB), `cargo machete`, `cargo deny check`, and `trunk build --release` for web tasks.
2. Every use-case ID and Q item in the brief has at least one test whose name or doc comment cites it (e.g. `// UC: M8`, `// Q25 FIX`). The orchestrator checks with `rg 'UC: |Q[0-9]+'`.
3. Ported C# tests listed in the brief exist and pass (05 parser/writer tests, CreateFilePath, language codes, processor, MKV extraction, env mapping, include/threshold, LocalAI/Gemini).
4. No new dependency appears outside `DEPENDENCIES.md`, and the shared crates (`types`, `core`, workspace `Cargo.toml`) are unchanged unless the orchestrator approved it.
5. The report `lingarr-rust/migration/reports/<task-id>.md` exists (template in §7).
6. The reviewer’s blocking findings are fixed, or the user has accepted them.

---

## 7. Templates

### Brief (`lingarr-rust/migration/briefs/<task-id>.md`)

```
# <task-id>: <title>
Agent kind: codex|claude      Crate(s) you own: <list>      Base: rust-migration
## Read first
- docs/specs/<file> §<sections>  (only these; paths are relative to the project root lingarr-rust/)
- Original code for reference: <paths in Lingarr.Server / Lingarr.Client>
## Implement
- <use-case / section ids, one per line>
## Quirks
- Q<n>: PRESERVE|FIX — <one line>   (from 09 decision log)
- Deferred: leave `TODO(Q<n>)` at <place>
## Interfaces you must use (frozen)
- <trait/type paths in crates/core, crates/types>
## Tests required
- Ported: <C# test files> → <Rust test module>
- New: one test per id above, citing it
## Off limits
- Don’t edit: Cargo.toml (workspace), crates/types, crates/core, other crates’ src
- Don’t add dependencies; ask in the report
## Done when
- lingarr-rust/ci.sh passes; report written to lingarr-rust/migration/reports/<task-id>.md
```

### Report (`lingarr-rust/migration/reports/<task-id>.md`)

```
# <task-id> report
Status: done | partial | blocked
Implemented: <ids>
Not implemented / deferred: <ids + why>
Spec gaps or contradictions found: <file §, what, what I assumed>
Requested interface/dependency changes: <...>
Tests: <count>, ported: <list>
```

### Review (`lingarr-rust/migration/briefs/review.md`)

The reviewer reads the task brief, its spec sections and the diff (`git diff rust-migration...rm/<task-id>`). It writes only findings that need action, each with file:line, the spec reference, the failure scenario and a severity (blocking / should-fix / nit). It doesn’t edit code.

---

## 8. Coordination rules

- **The specs are the source of truth.** When an agent reports a gap or contradiction, the orchestrator fixes the spec (and 09 if a decision is needed, asking the user) **before** the fix loop, so later tasks inherit it.
- **Interfaces are frozen after Gate 0.** Changes go through the orchestrator: change `core`/`types` on `rust-migration`, then rebase the affected open branches.
- **One owner per crate per wave**, which keeps merge conflicts down. `Cargo.lock` conflicts are resolved by the orchestrator by regenerating it.
- **Agents never answer approval prompts for each other**, and the orchestrator doesn’t answer them on the user’s behalf.
- **Cleanup:** the orchestrator closes only the panes, tabs and worktrees it created, and only after the branch is merged or abandoned with the user’s agreement.
- **Commits:** agents commit on their own branch with conventional-commit messages. The orchestrator does the merging. Nothing is pushed to a remote unless the user asks.

---

## 9. Open items before starting

| # | Item | Blocks |
|---|---|---|
| — | Confirm the agent permission flags with the smoke test (step 0.0) | first real agent start |
| — | Cut-over: promote `lingarr-rust/` to the repository root, or split it into its own repository (and remove the .NET/Vue code and `migration/`) | after Gate 3 only |

## 10. Risks

| Risk | Mitigation |
|---|---|
| Supporting two DB engines doubles the bugs | SeaORM hides most engine differences; raw SQL kept to a minimum; CI runs the DB tests on SQLite and Postgres |
| Leptos API changes between versions | pin `=0.8.22`; upgrades are a deliberate orchestrator task; the web crates depend only on `types`, not on server internals |
| WASM bundle size / first load | release profile `opt-level = "z"`, `lto = true`; check the size at Gate 2 |
| Agents drifting from the spec | small briefs naming exact sections; cross-kind review; tests must cite ids |
| The UI rewrite is the biggest piece of work | the web shell starts in Wave 1, pages run in parallel in Wave 2 against fixtures |
| Contract recording against the .NET app is brittle | normalise run-specific fields; allow-list documented differences |
