# w3-todo-sweep

## Status

Complete. Updated the web page module, API module docs, and README to describe the current page layout and route registration in `src/router.rs`. No production logging was changed.

## Markers

| File:line | ID | 09 status | Action |
|---|---|---|---|
| `crates/providers/src/protocol.rs:58` | Q18 | Keep 1024 for now; mark with `TODO(Q18)`. | Kept the Anthropic 1024 cap and marker. |
| `crates/providers/src/protocol.rs:64` | Q18 | Keep 1024 for now; mark with `TODO(Q18)`. | Kept the marker; Gemini retains no output cap because the original protocol had none. |
| `crates/server/src/api/directory.rs:1` | Q21 | Deferred: restricting directories needs a separate design. | Kept the deferred marker. |

No other TODO/FIXME/`todo!`/`unimplemented!` markers were found in the requested Rust and Markdown files under `crates/` and `tests/`.

## Flaky test

**Cause:** `tracing-core` keeps callsite interest in a global cache. Scoped `with_subscriber` futures created and dropped per call raced with other parallel tests reaching the same callsites under a different dispatcher. A callsite can be skipped using its cached `Interest::never` before the intended scoped subscriber gets a chance to record the event. `tracing-core` documents that dispatch registration and callsite registration/rebuild update this shared cache; its default `register_callsite` implementation caches the result of `enabled` as always or never.

**Fix:** The test binary now installs one capturing subscriber process-wide. Warning callsites use `Interest::sometimes()` because the capture is task-local and changes at runtime; `enabled` and `event` consult that task-local capture. This removes per-future subscriber registration and routes only events inside the test's capture scope to its buffer. No other `with_subscriber` or `set_default` capture patterns were found under `crates/`.

**Loop result:** `cargo test -p lingarr-integrations --test integrations -- --test-threads=16` passed 20/20 separate runs, with 17/17 tests passing in every run.

## Left for the orchestrator

None. The remaining Q18 and Q21 markers are explicitly deferred by 09.
