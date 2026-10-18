# w1-web-shell: Leptos app shell (layout, router, HTTP/SSE clients, auth pages, shared UI)

Agent kind: claude      Crate you own: `crates/web` (package `lingarr-web`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/w1-web-shell`) with conventional-commit messages. Don't push.

This task builds the frame every Wave 2 page task plugs into, in parallel: three agents will add pages (media, translations, settings) without touching each other's files. So the shell must give them a clear place for each page, shared components, and one way to call the API and get events.

## Read first
- `docs/specs/01-frontend-use-cases.md`: intro, §Global behaviour (G1–G8), §Onboarding & authentication (A1–A6); skim the rest to know which pages and shared components will be needed
- `docs/specs/03-realtime.md` (whole: SSE stream, topics, reconnect rules)
- `docs/specs/02-http-api.md` intro, §Authorization model, §Auth, §Setting, §Version
- `docs/specs/10-execution-plan.md` §2 (web rows: Leptos =0.8.22 CSR, gloo-net, Trunk, Tailwind through Trunk, no npm, hand-written SVG charts) and the `BASE_PATH` paragraph
- `docs/specs/09-quirks-and-open-decisions.md` decision 13 (UI may differ visually; keep use cases and the G6 theme list), decision 2 (SSE)
- `crates/types` (merged): every payload you send or receive comes from there
- Reference: `../Lingarr.Client/src/**` (`router`, `store`, `services`, `components/layout`, `pages/auth`, `ts/store/instance.ts` for themes, the Tailwind theme config/CSS for the colour tokens)

## Implement
1. **Build**: `crates/web/index.html` (Trunk entry, `<base href="/">` in `<head>`), `Trunk.toml` with relative asset URLs so the app works under any `BASE_PATH` (verify that `trunk build --release` output references assets relative to `<base>`), Tailwind via Trunk's `rel="tailwind-css"` (standalone, no npm) with the theme tokens. `./ci.sh` then runs `trunk build --release` automatically.
2. **Core modules** (`src/api/`, `src/state/`, `src/components/`, `src/pages/`, `src/router.rs`):
   - `api::Client`: base URL from `document.baseURI`; typed `get/post/put/delete` over `gloo-net` with `lingarr-types` payloads; error type carrying `message` from the body; G2 interceptor (403 `onboardingRequired` → hard navigation to `auth/onboarding`; 401 → `auth/login` unless already there). One module per API area with the calls the pages need (`api::auth`, `api::settings`, `api::version`, and empty-but-present modules with a doc comment for media, translations, statistics, schedule, mapping, directory, logs, templates, images; Wave 2 fills them).
   - `events::EventStream`: one shared `EventSource` on `api/events` (03) with topic subscription, typed events from `lingarr-types`, and a "reconnected" signal pages use to reload (G3).
   - `state`: settings store (bulk load + encrypted bulk load, G3; live `SettingUpdate` sync, G4; `set(key, value)` used by the autosave pattern, G7), active translations count, version info, theme (G6: setting `theme` + localStorage + class on `<html>`), notifications (transient toasts).
   - Router with `BASE_PATH` base, G1 guard (cached `authenticated` check), routes for every 01 page with **placeholder pages** for Dashboard, Movies, Shows, Translations (list + detail) and every Settings sub-page, each in its own file under `src/pages/…` with a `// TODO(W2-web-…)` marker naming the task that fills it.
   - Layout: sidebar (G5, incl. active-translations badge, poster of last-selected media via the image route, version badge), header with theme switcher, settings sub-navigation (incl. the mapping entry from decision 11), notifications area.
   - Shared components Wave 2 will need: form inputs with the G8 validators and the G7 autosave behaviour (text, number, url, cron, toggle, select, password), confirm dialog, card, table with paging/sort header, loading/error/empty states, badge, modal.
3. **Pages implemented now**: onboarding (A1), login (A2), logout (A3), authentication settings incl. A4/A5/A6 (they're auth, so here, not in W2-web-settings).
4. **`crates/web/README.md`**: how to run (`trunk serve` with a proxy to a running server; `trunk build --release`), the module map, and "how to add a page" for Wave 2 agents.

Dependencies (workspace versions only): `lingarr-types`, `leptos`, `leptos_router`, `gloo-net`, `web-sys` (only the features you use, listed in the crate's `Cargo.toml`), `wasm-bindgen`, `console_error_panic_hook`, `serde`, `serde_json`, `chrono` (if needed for dates). Ask in the report if something else is unavoidable (e.g. `wasm-bindgen-futures`, `js-sys`).

## Tests required
- Unit tests (native `cargo test -p lingarr-web` where possible, or `wasm-bindgen-test` only if you request it) for: G8 validators, G7 save rules (URL trailing slash, array JSON settings only saved when complete), theme list, API error parsing, event decoding.
- `trunk build --release` succeeds; the built `index.html` works when served under `/lingarr/` (check the generated asset URLs).
- Each test cites its spec (`// 01 G8`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, other crates, `docs/`, other `migration/` files.
- Don't run podman. You can't run the Rust server yet (it's being written); build against `lingarr-types` and the specs.

## Done when
- `./ci.sh --quick -p lingarr-web` passes and the full `./ci.sh` trunk step passes.
- Report `migration/reports/w1-web-shell.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests / How Wave 2 adds a page), committed.
