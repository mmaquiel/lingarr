# w3-todo-sweep: TODO markers, stale placeholders, one flaky test

Agent kind: codex (light)      Files you own: any file under `crates/` and `tests/` for the items below only      Base branch: rust-migration

Stay in the project root (don't `cd`), one command per call. Commit on your branch (`rm/w3-todo-sweep`) with conventional-commit messages. Don't push.

## Do
1. **Markers.** `rg -n 'TODO|FIXME|todo!|unimplemented!' crates tests -g '*.rs' -g '*.md'`. For each `TODO(Qnn)`, confirm 09's resolution table defers it (today: Q18 keeps the 1024 cap, Q21 needs its own design) and leave it; any other TODO is either done now (if it is a few lines and its spec is clear) or listed in the report for the orchestrator.
2. **Stale Wave 2 notes.** `crates/web/src/pages/mod.rs` and `crates/web/README.md` still describe `TODO(W2-web-…)` placeholder pages that no longer exist: rewrite those passages to describe the pages as they are now (one file or folder per page, routes in `src/router.rs`).
3. **Flaky test** (orchestrator saw it fail once in a full `./ci.sh`, then pass; it passes alone): `crates/integrations/tests/integrations.rs` `get_or_sync_warnings_are_diagnostic_and_secret_free`. In the failed run the `get_or_sync_episode(2)` call (Sonarr 404 → resync) emitted **no event at all**, not even "Sonarr returned 404; resyncing all shows":
   ```
   message=Movie get-or-sync failed radarr_id=1 error="Http" status=401 message=Episode get-or-sync failed sonarr_id=1 error="Http" status=503 message=Movie get-or-sync failed radarr_id=2 error="InvalidInput" status=400
   ```
   Likely cause: the per-future `with_subscriber` capture racing with tracing's global callsite-interest cache while other tests in the same binary hit the same callsites without a subscriber. Find the real cause (read the tracing-core callsite/dispatcher code in `~/.cargo/registry`) and fix the **test** so the capture is deterministic (e.g. a single process-wide capturing subscriber installed once, filtered by a task-local or span tag; or `tracing::callsite::rebuild_interest_cache()` if it really closes the race; or moving the test to its own test binary). Don't change production logging. Check the other tests that capture logs with the same pattern (`rg -n 'with_subscriber|set_default' crates`) and fix them the same way.
   Prove it: run the integrations test binary under load 20 times (`cargo test -p lingarr-integrations --test integrations -- --test-threads=16`, in a loop of separate calls) and report the count.

## Done when
- `./ci.sh` passes.
- Report `migration/reports/w3-todo-sweep.md` (Status / Markers table: file:line, id, 09 status, action / Flaky test: cause, fix, loop result / Left for the orchestrator), committed.
