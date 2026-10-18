# w2-web-media: Dashboard, Movies and Shows pages

Agent kind: claude      Crate you own: `crates/web` (only the files listed below)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Stay there (don't `cd` into a crate): the permission rules are relative to it. Commit on your branch (`rm/w2-web-media`) with conventional-commit messages. Don't push.

The app shell is merged (W1-web-shell). Follow `crates/web/README.md` and the "How Wave 2 adds a page" section of `migration/reports/w1-web-shell.md` (including its "Review fixes": the API transport layer and testable flow functions).

## Read first
- `docs/specs/01-frontend-use-cases.md` §Global behaviour, §Dashboard (D1–D3), §Movies and TV Shows (M1–M11)
- `docs/specs/02-http-api.md` §Media, §Subtitle, §Translate (`/translate/file`, `/translate/bulk`), §Statistics, §Image proxy
- `docs/specs/03-realtime.md` (topics your pages subscribe to)
- `docs/specs/09-quirks-and-open-decisions.md` decision 13 (visual design free, same use cases), Q5
- `crates/types` (every payload), `crates/web/src/{api,components,events.rs,state}` (reuse, don't duplicate)
- Reference: `../Lingarr.Client/src/pages/{Dashboard,Movies,Shows}*`, `../Lingarr.Client/src/components/features/{dashboard,movies,shows}/**`, `../Lingarr.Client/src/store/{movie,show,statistics}*`
- Contract fixtures `tests/contract/fixtures/04-integrations-media.json` and `07-system.json`: real request/response bodies to build fakes from.

## Implement
D1–D3 and M1–M11 exactly as 01 says. D3's ChangeLog/Roadmap become one short static "About" card (no backend; decision 13 lets the design change). Images through the image proxy (02). Live active-translation badges (M10) from the existing global active-translations state, not a second stream.

Files you own: `pages/dashboard.rs`, `pages/media/*`, `api/media.rs`, `api/statistics.rs`, plus new components under `components/media/` if needed. If you need a change in a shared file (`components/*` outside `media/`, `state/*`, `events.rs`, `router.rs`, `api/mod.rs`), keep it minimal, say why in the report. Don't touch the other W2 web tasks' files (W2-web-translations: `pages/translations/*`, `api/translations.rs`; W2-web-settings: `pages/settings/*`, `api/{schedule,mapping,directory,logs,templates,translate}.rs`). The `/translate/file` and `/translate/bulk` calls go in `api/media.rs` for now, with a comment that W2-web-settings owns `api/translate.rs`.

## Tests required
Through the fake transport: one test per use-case id (D1, D2, M1–M11) checking the calls made and the resulting state, plus the pure helpers (badge text, cascade of include flags, debounce reset to page 1, active-translation aggregation for shows). Each test cites its id (`// 01 M6`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, other crates, `docs/`, other `migration/` files.
- Don't run podman, don't start the server.

## Done when
- `./ci.sh --quick -p lingarr-web` passes, and `./ci.sh` (full; includes the web release build) passes or fails only for reasons outside your files (say which).
- Report `migration/reports/w2-web-media.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
