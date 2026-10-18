# f5-ci report

## Status

Done. Full CI and the required quick command pass on `rm/f5-ci`.
Rebased onto `rust-migration` at `d99c52c` without conflicts and reran `./ci.sh`
successfully with the SQLite/Postgres-only database policy.

## Implemented

- Executable `ci.sh` with strict Bash settings, step headers, final PASS/FAIL
  summaries, immediate failure propagation, and `--keep-going` aggregation.
- Full formatting, native Clippy excluding web, WASM web Clippy, native tests,
  cargo-machete, cargo-deny, and conditional Trunk release build gates.
- Package-scoped `--quick -p` checks, repeated package selection, and argument
  validation. Web selections use WASM Clippy and omit native web tests.
- Postgres test database default matching `dev/db.compose.yml`, exported only
  when `LINGARR_TEST_POSTGRES_URL` is unset; custom and explicitly empty values
  are preserved. SQLite and Postgres are the only supported database engines
  (spec 09, decision 15). No containers started.
- `deny.toml` with the requested license allowances, TLS crate bans, duplicate
  version warnings, and denial of unapproved registries and all git sources.
- `rustfmt.toml` with edition 2024 and width 100; `dev/README.md` with database
  orchestration, the Postgres URL, agent restrictions, tooling, and CI usage.

Validation:

- `./ci.sh`: PASS, including all four cargo-deny checks. Trunk correctly skipped
  because `crates/web/index.html` does not exist.
- `./ci.sh --quick -p lingarr-types`: PASS.
- `./ci.sh --quick -p lingarr-web`: PASS.
- `bash -n ci.sh` and `git diff --check`: PASS.
- An isolated temporary command-stub harness verified fail-fast exit status and
  summary, multiple failures with keep-going, exact full gate ordering and target
  separation, unset/custom/empty database configuration, multiple quick packages,
  web-only and mixed quick selection, conditional Trunk execution in `crates/web`,
  Trunk failure propagation, invalid arguments, and help. No harness fixtures
  remain in the repository.
- Rust tests: 0 in the current empty skeleton; no ported tests apply to this
  tooling brief. Live database connectivity was not exercised by these stubs.

## Not implemented

None of the required work is outstanding. Optional `clippy.toml` was unnecessary;
the existing web `main` already passes the WASM check. A real Trunk release build
awaits the web entry page, as required by the brief.

## Spec gaps

- The workspace declares `GPL-3.0-only`, which is absent from the brief's external
  license list. The policy also allows that license so cargo-deny checks the
  workspace's own declared license successfully without exempting local crates.
- Quick mode's treatment of web tests is unspecified. It follows the full gate's
  native web exclusion and runs WASM Clippy for an explicitly selected web crate.
- Cargo generated an untracked `Cargo.lock` during validation. It was removed
  afterward because the execution plan reserves that shared file for the
  orchestrator. No manifests, crate sources, or dependencies were changed.

## Requested changes

None. No interface or dependency changes are needed.
