# w2-web-translations: Translations list and detail pages

Agent kind: claude      Crate you own: `crates/web` (only the files listed below)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Stay there (don't `cd` into a crate): the permission rules are relative to it. Commit on your branch (`rm/w2-web-translations`) with conventional-commit messages. Don't push.

The app shell is merged (W1-web-shell). Follow `crates/web/README.md` and the "How Wave 2 adds a page" section of `migration/reports/w1-web-shell.md` (including its "Review fixes": the API transport layer and testable flow functions).

## Read first
- `docs/specs/01-frontend-use-cases.md` §Global behaviour, §Translations (T1–T4)
- `docs/specs/02-http-api.md` §Translation requests
- `docs/specs/03-realtime.md` topic `translation-requests` (`RequestProgress`, `LineTranslated`, `ActiveTranslations`)
- `docs/specs/09-quirks-and-open-decisions.md` decision 13, Q5 (sort direction FIX), Q27, Q28
- `crates/types` (every payload), `crates/web/src/{api,components,events.rs,state}` (reuse, don't duplicate)
- Reference: `../Lingarr.Client/src/pages/Translation*`, `../Lingarr.Client/src/components/features/translation/**`, `../Lingarr.Client/src/store/translationRequest*`
- Contract fixture `tests/contract/fixtures/05-translation.json`: real request/response bodies and event sequences to build fakes from.

## Implement
T1–T4 exactly as 01 says, including: a final status is never overwritten by a non-final one from a late event (T1); actions only for the allowed statuses (T2); bulk delete may select active rows (T3, Q27); detail page live lines newest first with the two latest highlighted, "Not Found" on 404 (T4). Live data through `use_events().subscribe(&[Topic::TranslationRequests], …)` plus `.on_reconnect(reload)`; no second stream.

Files you own: `pages/translations/*`, `api/translations.rs`, plus new components under `components/translations/` if needed. If you need a change in a shared file (`components/*` outside `translations/`, `state/*`, `events.rs`, `router.rs`, `api/mod.rs`), keep it minimal and say why in the report. Don't touch the other W2 web tasks' files (W2-web-media: `pages/dashboard.rs`, `pages/media/*`, `api/{media,statistics}.rs`; W2-web-settings: `pages/settings/*`, `api/{schedule,mapping,directory,logs,templates,translate}.rs`).

## Tests required
Through the fake transport: one test per use-case id (T1–T4) checking the calls made and the resulting state, plus the pure helpers (event merge rule, allowed actions per status, time formatting `hh:mm:ss.mmm`, progress display). Each test cites its id (`// 01 T2`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, other crates, `docs/`, other `migration/` files.
- Don't run podman, don't start the server.

## Done when
- `./ci.sh --quick -p lingarr-web` passes, and `./ci.sh` (full; includes the web release build) passes or fails only for reasons outside your files (say which).
- Report `migration/reports/w2-web-translations.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
