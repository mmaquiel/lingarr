# w3-docs: specs describe what was built, README, upgrade note

Agent kind: opencode (medium)      Files you own: `docs/specs/01..08*.md`, `docs/specs/README.md`, `README.md`, `docs/upgrade.md` (new)      Base branch: rust-migration

Stay in the project root (don't `cd`), one command per call. Commit on your branch (`rm/w3-docs`) with conventional-commit messages. Don't push. You can't run podman or reach the web.

## Read first
- `docs/specs/README.md`, `docs/specs/09-quirks-and-open-decisions.md` (whole: decisions 1–18, Q1–Q46 with resolutions), `docs/specs/10-execution-plan.md` §5.
- Every `## Spec gaps` section in `migration/reports/*.md` (use `rg -n '## Spec gaps' migration/reports` and read each section to its end), plus `docs/container.md` if present.

## Do
1. **Specs 01–08: describe the Rust implementation.** Where a spec still describes original (C#/Vue) behaviour that 09 marks FIX/ACCEPT/removed, rewrite the sentence to state the Rust behaviour and cite the 09 id; keep the "original did X" note only where it helps understanding. Fold in each report's spec gap that the orchestrator resolved (in 09 or in a later review/fix section of the same report). Known ones: the Gemini batch wording (w1-providers), `subtitle_validation` 1 MiB vs 2 MiB (w1-subtitles), CSRF/Origin rules for 02 and 08 (w1-http), decision 18's `ascending` default (02). Verify every claim against the code (`rg` in `crates/`): when spec and code disagree and 09 doesn't settle it, **don't pick**: list it under `## Unresolved` in your report.
2. Don't edit `09` or `10` (orchestrator files). Don't touch code.
3. **`README.md`**: what Lingarr is, features, quick start with the container (`docs/container.md`) and from source (`./ci.sh`, `trunk`, `cargo run -p lingarr-server`), configuration (env table pointing to 08), databases (SQLite default, Postgres; no MySQL, decision 15), development (crates layout, `./ci.sh` flags `--quick`, `--contract`, `--container`), license GPL-3.0-only.
4. **`docs/upgrade.md`**: for users of the .NET Lingarr: fresh database (decision 12: no data migration; what is lost: requests history, statistics, settings), re-enter secrets (API keys are AES-GCM encrypted with the new key file; where it lives, 08), SignalR → SSE (`/api/events`) for anyone scripting against the hub, removed providers and MySQL, changed behaviours users will notice (pick the user-visible FIX items from 09, one line each, with the id), same port/volume/env names where unchanged.

## Done when
- `./ci.sh --quick -p lingarr-types` passes (sanity; nothing in crates changed), `git diff --stat` touches only your files.
- Report `migration/reports/w3-docs.md` (Status / Changed per spec / Unresolved / Not verified), committed.
