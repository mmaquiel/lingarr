# Development test databases and quality checks

From the project root, the orchestrator starts the shared test databases:

```sh
podman-compose -f dev/db.compose.yml up -d
```

The orchestrator waits for both databases to accept connections before running
DB tests. Agents must not run `podman` or `podman-compose`; they connect to the
existing databases over localhost. `ci.sh` never starts or stops containers.

| Environment variable | Default URL from `db.compose.yml` |
| --- | --- |
| `LINGARR_TEST_POSTGRES_URL` | `postgres://lingarr:lingarr@127.0.0.1:55432/lingarr` |
| `LINGARR_TEST_MYSQL_URL` | `mysql://lingarr:lingarr@127.0.0.1:53306/lingarr` |

`ci.sh` exports these defaults only when the corresponding variable is unset.
Existing values, including explicitly empty values, are preserved. When running
`cargo test` directly, export the URLs yourself to enable the external database
tests; tests skip an engine when its variable is unset. SQLite tests use temporary
files and always run. Database storage in the compose file is ephemeral.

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
