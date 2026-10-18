# Development test databases and quality checks

From the project root, the orchestrator starts the shared Postgres test database:

```sh
podman-compose -f dev/db.compose.yml up -d
```

The orchestrator waits for Postgres to accept connections before running
DB tests. Agents must not run `podman` or `podman-compose`; they connect to the
existing database over localhost. `ci.sh` never starts or stops containers.

| Environment variable | Default URL from `db.compose.yml` |
| --- | --- |
| `LINGARR_TEST_POSTGRES_URL` | `postgres://lingarr:lingarr@127.0.0.1:55432/lingarr` |

`ci.sh` exports this default only when `LINGARR_TEST_POSTGRES_URL` is unset.
Existing values, including explicitly empty values, are preserved. When running
`cargo test` directly, export the URL yourself to enable the Postgres
tests; tests skip Postgres when its variable is unset. SQLite tests use temporary
files and always run. Database storage in the compose file is ephemeral.
SQLite and Postgres are the only supported database engines (spec 09, decision 15).

Run all quality gates from the project root:

```sh
./ci.sh
./ci.sh --keep-going
```

Full runs check formatting, native Clippy (excluding `lingarr-web`), WASM Clippy
for `lingarr-web`, native tests, unused dependencies, and dependency policy.
The final `trunk build --release` runs inside `crates/web` when its `index.html`
exists; otherwise the step is reported as skipped. Failures stop the script
immediately unless `--keep-going` is given. Both modes print a final summary and
exit nonzero if any check fails.

For a faster iteration, select one or more packages:

```sh
./ci.sh --quick -p lingarr-types
./ci.sh --quick -p lingarr-types -p lingarr-core --keep-going
```

Quick runs only formatting, Clippy, and tests for the selected packages. Native
Clippy includes all targets. Selecting `lingarr-web` runs WASM Clippy and skips
native tests for that package. Quick runs omit dependency audits and Trunk.

The pinned toolchain in `rust-toolchain.toml` supplies rustfmt, Clippy, and the
`wasm32-unknown-unknown` target. The other required tools are `cargo-machete`,
`cargo-deny`, and (once the web entry page exists) `trunk`. Dependency advisory
checks may need network access to update the RustSec database.
