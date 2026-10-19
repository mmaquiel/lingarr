# w3-docs report

Status: done

## What changed

Specs 01–08 were rewritten where they still described the original C#/Vue behaviour that 09
marks FIX/ACCEPT/removed, each with the 09 id; report spec gaps resolved by the orchestrator
were folded in. `docs/specs/README.md` now states that 01–08 describe the built Rust code.
`README.md` and `docs/upgrade.md` are new/rewritten. No code, no `Cargo.toml`, no 09/10 was
touched (`git diff --stat` against `rust-migration` shows only the files below).

Commits (one per spec, as requested):

- `01-frontend-use-cases.md`: Leptos/Trunk static build, G1 onboarding redirect and cache,
  G3 reload-on-reconnect, 14 G6 themes, G7 1 s debounce, G8 JS `Number()`/cron rules, A4–A6,
  D1 (UTC labels, fixed grouping, 7-day average), D3 About card, M1 search-only debounce,
  M2 optimistic toggle, M5 blank delay, M6 path-less season, M8 toast, M9 page-local
  select-all, M10 always-counted badge, T1–T4 (Q5, Q27/Q28, two-newest highlight, UTC times),
  S1 webhook card base path + `X-Api-Key` (Q36), S2/S2a per-service models (decision 10),
  S4 1 MiB seed, S6 mapping entry (decision 11), S7 `currentState` (Q32), S8 export,
  X1 Download-only webhooks (Q35).
- `02-http-api.md`: cross-site request check (w1-http gap) and deleted-user cookie (Q45),
  Q1/Q2 anonymous rules, setting write-error messages and Q37/Q34 events, omitted `ascending`
  = true (decision 18), media counts/poster order, Q24 models param, Q5/Q27/Q28/Q29/Q38/Q39
  requests, Q32/Q13 schedule, Q35 webhooks, directory symlinks and `TODO(Q21)`, image path
  validation, Q10 `languagePairs`, `/api/health`.
- `03-realtime.md`: `retry: 5000` + first-open semantics, heartbeat, unknown topics, 401
  reconnect behaviour, lag disconnect, Q46 extra lifecycle events, two-newest highlight rule.
- `04-background-jobs.md`: Q34 reaction de-duplication and Q9 batch reset, sync jobs return
  errors instead of swallowing, Q26 cleanup by final status, Q33 cache prune, Q40 one final
  state (incl. webhook), UTC registration everywhere, Q11 media-file mtime, Q35 Download-only,
  job-args/id policy and the queue's versioned args envelope.
- `05-domain-logic.md`: show path mapped, Q33 re-extract/prune, Q25 normalized source/target
  comparisons (selection, processor, bulk), Q37 naming validation, Q39 hash reset, Q30 persist
  before enqueue, Q29/Q27 remove/retry, Q12 booleans, Q6 format-aware validation with the
  1 MiB seed / 2 MiB fallback, Q15 blank-line SRT parsing, Q8 renumbering, Q7 truncate-rename
  writers, Q10 pair counters, ICU4X picker.
- `06-ai-providers.md`: Gemini batch has no output-token cap (Q18 keeps only existing caps;
  Anthropic still 1024), Gemini empty per-line text `""`, DeepSeek shared retry/timeout
  (Q16), Q19 logging rule, discovery endpoint with `?service=` (decision 10), async
  `model_name`.
- `07-data-model.md`: baseline migration pointer, job-table/`language_pairs_json`/args-envelope
  notes, PBKDF2 on password edit (Q1), `translations_by_model_json` unused, Leptos key list.
- `08-runtime-config.md`: `VERSION`/`RUST_LOG`, `_FILE` precedence, cross-site + HTTPS
  detection, Q45/Q12, anonymous `health`, Rust log filter defaults, Trunk/Containerfile
  build and uid-1000 deployment.
- `README.md`: what Lingarr is, features, container and source quick starts, env summary
  pointing at 08, SQLite/Postgres (no MySQL, decision 15), crate layout, `ci.sh`
  `--quick/--contract/--container/--keep-going`, GPL-3.0-only.
- `docs/upgrade.md`: fresh DB (decision 12) and what is lost, re-entering secrets (AES-GCM key
  file, 08), SSE instead of SignalR, removed providers/MySQL, user-visible FIX items one line
  each with ids, unchanged port/volume/env names.

## Verification

`./ci.sh --quick -p lingarr-types` passes. Claims were checked with `rg` against `crates/`
(`server`, `jobs`, `translation`, `media`, `subtitles`, `providers`, `db`, `core`, `web`).
Because W2-api is **not merged into the base branch** (`rust-migration`; `rm/w2-api` is an
unmerged branch), the route-level claims in 02/03/04/06 were checked against `rm/w2-api` via
`git show`, not against the working tree.

## Unresolved

- **Unmerged W2-api.** Every media/subtitle/translate/translationRequest/schedule/webhook/
  image/statistics route, the startup recovery and the SSE producers live on `rm/w2-api` only.
  The spec text follows the accepted decisions and that branch; it could not be verified
  against merged code. Any further W2-api change should be reflected back into 02–04.
- **Omitted `ascending` on `/translationRequest/requests`.** 09 decision 18: an omitted
  `ascending` is `true` on every list endpoint. `rm/w2-api`'s `api/requests.rs` still defaults
  it to `false`; the `w2-api-fix` brief orders that change. The spec states decision 18.
- **Unknown `jobName` on `POST /api/schedule/job/start`.** The original answered 200 (Hangfire
  ignores unknown names); the Rust route returns 404 `"Job not found"`. No 09 item settles
  this. The spec states the implemented 404; a decision is needed if API clients rely on 200.
- **`dateAdded` shape.** Original recordings serialised local-kind timestamps without an
  offset; `lingarr-types` uses `DateTime<Utc>` and emits RFC 3339 with `Z`. The convention
  table (UTC ISO-8601) and the contract replay tolerate this, but it is a client-visible
  difference not tied to a dedicated Q id.

## Not verified

- Contract replay is not green on `rm/w2-api` (44 failing steps, per its report); the docs
  describe the accepted decisions rather than the recorded .NET behaviour.
- `docs/container.md` (referenced by README/upgrade) is owned by W3-container and is not in
  this branch; links resolve once that task is merged.
