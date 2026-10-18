# f5-ci: quality gate script and tool config

Agent kind: codex      Files you own: `ci.sh`, `deny.toml`, `rustfmt.toml`, `clippy.toml` (optional), `dev/README.md`      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/f5-ci`). Don't push.

## Read first
- `docs/specs/10-execution-plan.md` §2 (“Tooling and CI”), §6 (Definition of done)
- `Cargo.toml` (workspace; read-only for you), `rust-toolchain.toml`, `dev/db.compose.yml`

## Implement
1. `ci.sh` (bash, `set -euo pipefail`, runnable from the project root, prints a clear header per step and a final PASS/FAIL summary; exits non-zero on the first failure unless `--keep-going` is given). Steps:
   1. `cargo fmt --all --check`
   2. `cargo clippy --workspace --all-targets -- -D warnings` (native; `web` is excluded via `default-members`, so pass `--workspace` with `--exclude lingarr-web`)
   3. `cargo clippy -p lingarr-web --target wasm32-unknown-unknown -- -D warnings`
   4. `cargo test --workspace --exclude lingarr-web` (DB tests read `LINGARR_TEST_POSTGRES_URL` / `LINGARR_TEST_MYSQL_URL`; `ci.sh` exports the defaults from `dev/db.compose.yml` **only if** the variables are unset, and never starts containers itself)
   5. `cargo machete` (unused dependencies)
   6. `cargo deny check` (licenses, bans, advisories, sources)
   7. `trunk build --release` inside `crates/web` **only if** `crates/web/index.html` exists (it doesn’t yet; print “skipped” otherwise)
   Options: `--quick` runs only fmt + clippy + test for the crates given after `-p` (e.g. `./ci.sh --quick -p lingarr-types`), so task agents can iterate fast.
2. `deny.toml`: allow licences compatible with GPL-3.0 distribution (MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0, Unicode-DFS-2016, MPL-2.0, CC0-1.0, CDLA-Permissive-2.0, BSL-1.0); deny `openssl`, `openssl-sys`, `native-tls`; warn (don’t fail) on duplicate versions; deny unknown registries and git sources.
3. `rustfmt.toml`: `edition = "2024"`, `max_width = 100`. Nothing exotic.
4. `dev/README.md`: how the orchestrator starts the test DBs, the env var names and URLs, and that agents must not run podman.
5. Run `./ci.sh` once on the current skeleton and make it pass (the crates are empty stubs; the web crate stub may need a `#![cfg(target_arch = "wasm32")]`-safe `main` — if so, only touch `crates/web/src/main.rs`).

## Off limits
- Don't edit the workspace `Cargo.toml`, crate sources other than `crates/web/src/main.rs`, `docs/`, other files in `migration/`.
- No new dependencies (tools are already installed: `trunk`, `cargo-machete`, `cargo-deny`).

## Done when
- `./ci.sh` passes on this branch; `./ci.sh --quick -p lingarr-types` works.
- Report `migration/reports/f5-ci.md` written (format: Status / Implemented / Not implemented / Spec gaps / Requested changes), committed.
