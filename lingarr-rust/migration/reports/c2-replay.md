# c2-replay report

## Status

Done: the replay harness and all four review fixes are implemented. Gate 1 remains red only
on three newly exposed settings error messages. Gate 2 also requires completing the explicitly
pending W2-api routes. Server code and recorded JSON fixtures were not changed.
Branch: `rm/c2-replay`; nothing pushed.

## Implemented

- Builds the real `lingarr-server` package, resolves both target directory and binary name from
  Cargo metadata, and launches its `lingarr` binary on a free localhost port. Uses fresh temp
  SQLite, key, cache and web directories, the recorder's three mocks and media tree, UTC, cleared
  setting overrides including `_FILE`, and a dead proxy for outbound version checks. Startup
  errors include child logs. Normal completion, errors and Ctrl-C kill/reap the process;
  kill-on-drop protects cancellation and unwinding.
- Runs all seven fixtures / 178 steps in filename order against one server. Expands placeholders,
  encodes paths/query values, sends only fixture-specified credentials, tracks the latest cookie
  and API key, normalises responses, and compares the complete response envelope through the
  unchanged `shape_eq`. Cookie set/clear markers also compare literally. Reads the first log
  stream data event and compares its recorded leaf types. Failures do not stop later steps.
- Authenticated all-topic SSE subscription, reconnect on sign-in/sign-out/onboarding, persistent
  subscription across sliding renewal, incremental byte framing (LF/CR/CRLF, fragmented UTF-8,
  BOM, multiline data, comments, retry/id), per-step waits and 750 ms quiet periods. Disconnects,
  malformed SSE/JSON and timed-out waits fail visibly. Topic interleaving is ignored; ordering
  and multiplicity inside a topic are preserved. Extra non-secret SettingUpdate events require
  a successful settings write, a written or related derived key, and at most one event per key
  per step (including matched recorded events). Scoped Q27/Q40 alternatives remain accepted.
- `tests/contract/allow.json`: 21 README rows plus default-provider, directory-error, dropped-provider-key and Q45 entries,
  with exact file/step selectors, permitted changes and 09 citations. Mapping binding errors
  also use the frozen JSON error envelope. Capability-only rows exempt no response. Status,
  body and event changes remain narrowly constrained. Q45 permits only the exact deleted-user
  401 response at `01` steps 29–31, with a mandatory cleared cookie on every step. Settings
  400 wrappers keep the recorded message text. The post-onboarding anonymous-signup allowance
  rejects the onboarding-required body. No cookie-renewal exemption was added.
- Separate `tests/contract/pending.json`: eight W2-api route prefixes and one explicit dependency
  (`04` step 3 waits for the unfinished sync job wiring). Supported setup requests with pending
  waits are still sent; comparison/waits for that dependent step are pending. Pending routes
  are skipped. Stream-health errors remain failures. No pending dependency is guessed from a
  failed response.
- Per-file passed / allowed / pending / failed summaries and every failure's JSON path,
  expected/actual values via Mismatch; any failed step fails the integration test. Ignored
  `tests/contract/tests/replay.rs`, opt-in `ci.sh --contract` (alone or after `--quick`), and
  documented commands / policy maintenance in the fixtures README.

## Not implemented

No requested harness feature is deferred. Wave 2 endpoints and server corrections are outside
this task's ownership. The pending prefixes and dependency must be removed when W2-api wires
those routes/jobs. Pending results provide no evidence of parity for those endpoints.

## Server differences

The merged w1-cookie fix resolves the prior renewal and clearing differences. Sliding renewal
still has no allowance: protected responses must not renew cookies before the half-lifetime threshold.
The deleted-user requests at `01` steps 29–31 each require 401 `application/json`, exactly
`{"message":"Authentication required","authenticated":false}`, and `set-cookie: "<cleared>"`.
Omitted or renewed cookies, different messages, extra fields and other response changes fail.

`./ci.sh --contract`: **FAIL**, exit 101, 140.51s (all seven fixtures / 178 steps completed).

| Fixture | Passed | Allowed | Pending | Failed |
|---|---:|---:|---:|---:|
| `01-onboarding-auth.json` | 35 | 7 | 2 | 0 |
| `02-settings.json` | 8 | 9 | 0 | 3 |
| `03-mapping-directory.json` | 7 | 2 | 2 | 0 |
| `04-integrations-media.json` | 3 | 2 | 29 | 0 |
| `05-translation.json` | 0 | 2 | 41 | 0 |
| `06-schedule-webhooks.json` | 0 | 0 | 17 | 0 |
| `07-system.json` | 3 | 1 | 5 | 0 |
| **Total** | **56** | **23** | **96** | **3** |

All allowed steps cite 09. The 96 pending steps remain 95 unfinished-route steps plus `04`
step 3's explicit sync-job wait dependency, all owned by W2-api. No SSE parsing, connection-health,
wait or event-comparison failures occurred.

### Exhaustive failed steps

All remaining differences are `02-settings.json` HTTP 400 message text. The message wrapper
is allowed; the recorded string is preserved exactly under fix brief decision 3 / 02 §Settings.
No additional allowance was added and server code was not changed.

| Step / request | Expected `/body/message` | Actual `/body/message` |
|---|---|---|
| 6 — `POST /api/setting` | `Setting not found or could not be updated.` | `Setting not found` |
| 8 — `POST /api/setting/multiple/set` | `Some settings were not found or could not be updated.` | `Setting not found` |
| 12 — `POST /api/setting/encrypted` | `Setting could not be updated.` | `Setting not found` |

## Spec gaps

- The brief calls the executable `target/debug/lingarr-server`; the package's declared binary is
  `lingarr`. Resolve both its name and target directory through metadata, without changing the
  package or assuming a global target directory.
- The README's completed-cancel row says to keep .NET's 200/Cancelled behaviour, and 02's cancel
  row still describes it. Binding 09 Q28 says only Pending/InProgress can be cancelled, otherwise
  400. Follow 09: accept the 400 message, expect no cancel events, and retain the pre-cancel detail
  at the next read. This allowance is currently pending with the rest of translation requests.
- Several required README allowances have no dedicated 09 Q id: DTO parent omission, movie
  counts, mapped show paths, UTC dates, HTTP error envelopes and log-level shape. Entries cite
  09 decision 16's approved frozen interfaces plus the specific 02/03/05 contract. These are
  indirect decision citations, not blanket permission to ignore DTO/error differences. The
  mapping binding error at `03` step 5 and exact directory message wrapper at step 8 are scoped
  under that same frozen HTTP error contract.
- C1 still writes and reads `deepl_api_key` in `02` steps 11/13, although 07's Rust baseline
  explicitly drops it (09 decisions 9/12). Accept 400 `Setting not found` for that write and
  omit only that key from the expected decrypted read. The LocalAI key stays strictly checked.
- Resolved by the orchestrator and merged server fix: 02/08 require renewal only after more
  than half the cookie lifetime; 09 Q45 requires checking that the user still exists and clearing
  rejected tickets. The harness now enforces clearing on all three deleted-user steps.

## Requested changes

- Server owner: preserve the three recorded settings write-error messages listed above
  (fix brief decision 3 / 02 §Settings). They remain failures under the exact wrapper allowance.
- Orchestrator: reconcile the stale completed-cancel descriptions and make the indirect DTO/error
  allowance citations explicit in 09 if dedicated ids are desired.
- W2-api: implement the pending routes/job wiring, then remove the corresponding pending entries
  and resolve any newly exposed differences at Gate 2.
- No new workspace dependency or interface is requested. Only the already-declared workspace
  `tokio-util` dependency was added to this crate, for subscription cancellation, with its single
  Cargo.lock membership update. No workspace Cargo.toml change.

## Tests

- `./ci.sh --quick -p lingarr-contract`: PASS — formatting, Clippy on all crate targets with
  warnings denied, 44 unit tests, recorder target, ignored replay discovery and doc tests.
- `./ci.sh --contract`: FAIL — final per-file result and all three failures above; real fresh
  Rust process. The new exact-message check exposes server differences previously hidden
  by `<text>`; no cookie, SSE or infrastructure failures remain.
- `git diff --check`: PASS.
- No containers or .NET recorder were run. No recorded JSON fixtures regenerated; no server,
  workspace dependency, pending list or `shape_eq` changes.

## Review fixes

All four findings in `c2-replay.review.md` are addressed:

1. **Q45:** require `<cleared>` on `01` steps 29, 30 and 31, alongside the exact 401 JSON
   envelope. Regression coverage rejects missing/renewed cookies, wrong body fields, wrong
   content type and unrelated statuses, and checks selectors stay limited to those three steps.
   The session keeps the last issued ticket for explicitly recorded `<cookie>` requests so the
   second and third rejection still reach the server after clearing; the active SSE session
   ends on clearing. A loopback HTTP test checks repeated clearing and anonymous requests.
2. **Extra SettingUpdate:** pass the actual response status and step request to the event
   comparator. Only 2xx `POST /api/setting`, `/api/setting/encrypted` and `/api/setting/multiple/set`
   can add events. Keys must be written or derived by 04's reactions (Radarr/Sonarr completion,
   service-to-batch, batch-to-context); secret keys are excluded. Count every observed key before
   matching so duplicates fail even if one copy matched the recording or arrived later.
   Tests reject GET/POST reads, unrelated routes, unsuccessful or absent responses, unknown-key
   and atomic failed writes, Q37 rejection, unrelated keys, every secret key, malformed payloads,
   and duplicates in either arrival order. Successful writes and related derived keys pass.
3. **Settings 400 envelope:** wrap the recorded string as `{"message": <recorded string>}`.
   Each of `02` steps 3, 6, 8 and 12 rejects a substituted `Internal error` message.
4. **Anonymous signup:** remove the onboarding-required alternative. A regression test rejects
   that 403 body after onboarding (09 Q2).

Updated the fixture README and allow-list descriptions to match these constraints. The prior
reviewed replay had 27 passed / 6 allowed / 96 pending / 49 failed; all 49 cookie-renewal
failures are resolved by the merged server fix without adding a renewal allowance.
