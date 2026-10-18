# Lingarr (Rust)

Rust rewrite of Lingarr: subtitle translation for Radarr/Sonarr libraries using AI providers.

This directory is the root of the new project. Specs live in `docs/specs/` (start with `docs/specs/README.md`); the migration plan is `docs/specs/10-execution-plan.md`.

## Layout

- `crates/` — workspace crates (see `docs/specs/10-execution-plan.md` §3)
- `docs/specs/` — use-case specs 01–10
- `migration/` — task briefs and reports used during the migration (removed at cut-over)
- `dev/` — podman compose files for test databases
- `tests/contract/` — recorded API fixtures and replay harness

## Development

```sh
./ci.sh                                   # all quality gates
podman-compose -f dev/db.compose.yml up -d  # Postgres for DB tests (SQLite needs nothing)
```

Build and run instructions are completed during Wave 3.
