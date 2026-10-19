# c2-replay report

## Status

Done: the replay harness is implemented. Gate 1 remains red on server differences; Gate 2 also
requires completing the explicitly pending W2-api routes. Server code and recorded JSON fixtures
were not changed. Branch: `rm/c2-replay`; nothing pushed.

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
  and multiplicity inside a topic are preserved. Only extra non-secret SettingUpdate events
  and the scoped Q27/Q40 alternatives are accepted.
- `tests/contract/allow.json`: 21 README rows plus default-provider, directory-error and dropped-provider-key entries,
  with exact file/step selectors, permitted changes and 09 citations. Mapping binding errors
  also use the frozen JSON error envelope. Capability-only rows exempt no response. Status,
  body and event changes remain narrowly constrained; no cookie-renewal or deleted-session
  exemption was added.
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

The final replay result and exhaustive failure list follow below. All indexes are zero-based.
Allowed transformations are applied before the listed comparisons. A failed step can therefore
exercise a permitted change (for example Q37) and still fail on its unrelated response cookie.

`./ci.sh --contract`: **FAIL**, exit 101, 141.21s (all seven fixtures completed).

| Fixture | Passed | Allowed | Pending | Failed |
|---|---:|---:|---:|---:|
| `01-onboarding-auth.json` | 25 | 3 | 2 | 14 |
| `02-settings.json` | 0 | 0 | 0 | 20 |
| `03-mapping-directory.json` | 0 | 0 | 2 | 9 |
| `04-integrations-media.json` | 0 | 0 | 29 | 5 |
| `05-translation.json` | 0 | 0 | 41 | 2 |
| `06-schedule-webhooks.json` | 0 | 0 | 17 | 0 |
| `07-system.json` | 2 | 0 | 5 | 2 |
| **Total** | **27** | **3** | **96** | **52** |

The 96 pending steps consist of 95 steps on unfinished route prefixes and `04` step 3's explicit sync-job wait dependency. No stream parsing, connection-health or event-comparison failures occurred.

The remaining differences have two causes:

1. **Sliding cookie renewal:** Rust sends `Set-Cookie` on each protected cookie-authenticated
   response; the short .NET recording renews only at sign-in. Expected `/headers` is `{}`;
   actual is `{"set-cookie":"<cookie>"}` for every renewal failure listed below. The deciding
   contract is 02 Authorization and 08 Authentication (seven-day sliding cookie), together with
   the recorded response-header contract. Sliding renewal is specified, but its renewal threshold
   is not. Review the timing with W1-http/the orchestrator; it has no dedicated 09 allowance.
2. **Deleted user's cookie:** `01` step 28 deletes the signed-in second user. Rust revalidates
   user existence on subsequent requests and returns 401; .NET keeps accepting its signed ticket.
   Steps 29–31 consequently differ in status/body and step 31 does not clear the cookie.
   02 Auth/Authorization and 08 specify cookie authentication and the endpoint responses, but
   do not decide whether deletion revokes an already-issued ticket. These are real, unallowed
   server differences requiring a decision or server correction; they are not W2 dependencies.

No additional unallowed response or event differences were observed in the final run. The
supported version endpoints pass; request-template and authorised log-stream bodies match after
allowances, but their extra cookies still fail. The unauthorised log stream passes. Q1 and Q2
alternatives are accepted, and extra non-secret SettingUpdate events are additive.

### Exhaustive failed steps

Each block is the actual final `Mismatch` output. `/headers` renewal failures all compare
expected `{}` against actual `{"set-cookie":"<cookie>"}`. The three deleted-user session
failures include their exact status/body and logout-header differences.

**01-onboarding-auth.json step 12 GET /api/auth/authenticated (signup cookie)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**01-onboarding-auth.json step 17 GET /api/auth/users**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**01-onboarding-auth.json step 20 PUT /api/auth/users/1 (username < 2 → 400)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**01-onboarding-auth.json step 21 PUT /api/auth/users/9999 (unknown user → 404)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**01-onboarding-auth.json step 23 GET /api/auth/users**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**01-onboarding-auth.json step 24 PUT /api/auth/users/2 (duplicate username → 400)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**01-onboarding-auth.json step 25 PUT /api/auth/users/2 (password < 4 → 400)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**01-onboarding-auth.json step 26 PUT /api/auth/users/2**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**01-onboarding-auth.json step 28 DELETE /api/auth/users/2**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**01-onboarding-auth.json step 29 DELETE /api/auth/users/1 (last user → 400)**

```text
/body: key sets differ: missing [], unexpected ["authenticated"] (expected {"message":"Cannot delete the last user"}, actual {"authenticated":false,"message":"Authentication required"})
/body/message: values differ (expected "Cannot delete the last user", actual "Authentication required")
/status: values differ (expected 400, actual 401)
```

**01-onboarding-auth.json step 30 DELETE /api/auth/users/9999 (unknown user → 404)**

```text
/body: key sets differ: missing [], unexpected ["authenticated"] (expected {"message":"User not found"}, actual {"authenticated":false,"message":"Authentication required"})
/body/message: values differ (expected "User not found", actual "Authentication required")
/status: values differ (expected 404, actual 401)
```

**01-onboarding-auth.json step 31 POST /api/auth/logout**

```text
/body: key sets differ: missing [], unexpected ["authenticated"] (expected {"message":"Logged out successfully"}, actual {"authenticated":false,"message":"Authentication required"})
/body/message: values differ (expected "Logged out successfully", actual "Authentication required")
/headers: key sets differ: missing ["set-cookie"], unexpected [] (expected {"set-cookie":"<cleared>"}, actual {})
/status: values differ (expected 200, actual 401)
```

**01-onboarding-auth.json step 35 POST /api/auth/apikey/generate (regenerate (Settings → Authentication))**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**01-onboarding-auth.json step 37 POST /api/setting (disable auth)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 0 POST /api/setting/multiple/get (G3: initial settings load)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 1 POST /api/setting/multiple/encrypted/get (G3: encrypted settings come back decrypted (api_key))**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 2 GET /api/setting/theme**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 3 GET /api/setting/no_such_key (unknown key → 400)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 4 POST /api/setting**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 5 GET /api/setting/theme**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 6 POST /api/setting (unknown key → 400)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 7 POST /api/setting/multiple/set**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 8 POST /api/setting/multiple/set (any unknown key → 400 and nothing written)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 9 POST /api/setting/multiple/get (theme unchanged; missing keys omitted)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 10 POST /api/setting/encrypted (PascalCase body (what the SPA sends))**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 11 POST /api/setting/encrypted (camelCase body)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 12 POST /api/setting/encrypted (unknown key → 400)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 13 POST /api/setting/multiple/encrypted/get**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 14 POST /api/setting/multiple/get (plain read of an encrypted key returns the ciphertext)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 15 POST /api/setting/multiple/set (09 Q37: accepted by .NET; the Rust server rejects it with 400)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 16 POST /api/setting/multiple/set**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 17 POST /api/setting (primary service LocalAI (OpenAI-compatible endpoint of the mock))**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 18 POST /api/setting/multiple/set (translation configuration used by 05)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**02-settings.json step 19 POST /api/setting/multiple/get**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**03-mapping-directory.json step 0 GET /api/mapping/get (empty)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**03-mapping-directory.json step 1 POST /api/mapping/set (mediaType as a number)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**03-mapping-directory.json step 2 GET /api/mapping/get**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**03-mapping-directory.json step 3 POST /api/mapping/set (replaces all rows)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**03-mapping-directory.json step 4 GET /api/mapping/get**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**03-mapping-directory.json step 5 POST /api/mapping/set (invalid mediaType → 400)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**03-mapping-directory.json step 6 GET /api/directory/get (sub-directories only, sorted)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**03-mapping-directory.json step 7 GET /api/directory/get**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**03-mapping-directory.json step 8 GET /api/directory/get (missing → 404)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**04-integrations-media.json step 0 POST /api/setting**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**04-integrations-media.json step 1 POST /api/setting/encrypted (url + key complete: radarr_settings_completed, SyncMovieJob scheduled in 1 min)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**04-integrations-media.json step 2 POST /api/setting**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**04-integrations-media.json step 4 POST /api/setting/multiple/get**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**04-integrations-media.json step 5 POST /api/setting/multiple/encrypted/get**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**05-translation.json step 5 POST /api/setting**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**05-translation.json step 7 POST /api/setting**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**07-system.json step 1 GET /api/requesttemplate/defaults**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

**07-system.json step 5 GET /api/logs/stream (first buffered entry, compared by shape)**

```text
/headers: key sets differ: missing [], unexpected ["set-cookie"] (expected {}, actual {"set-cookie":"<cookie>"})
```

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
- Cookie renewal threshold and revocation on user deletion need explicit decisions before
  broadening any allowance. They are intentionally still failures.

## Requested changes

- W1-http / orchestrator: decide the cookie-renewal threshold and deleted-user ticket semantics;
  align the server or add explicit 09 decisions that C2 can cite. The harness does not fix the
  server or suppress these differences.
- Orchestrator: reconcile the stale completed-cancel descriptions and make the indirect DTO/error
  allowance citations explicit in 09 if dedicated ids are desired.
- W2-api: implement the pending routes/job wiring, then remove the corresponding pending entries
  and resolve any newly exposed differences at Gate 2.
- No new workspace dependency or interface is requested. Only the already-declared workspace
  `tokio-util` dependency was added to this crate, for subscription cancellation, with its single
  Cargo.lock membership update. No workspace Cargo.toml change.

## Tests

- `./ci.sh --quick -p lingarr-contract`: PASS — formatting, Clippy on all crate targets with
  warnings denied, 36 unit tests, recorder target, ignored replay discovery and doc tests.
  Ten new unit tests cover allowance selectors/citations and strict scope, explicit pending
  matching and prefix boundaries, capability-only rows, SSE framing, per-topic ordering and
  duplicate counts, additive non-secret settings, Q27/Q40 events, and the removed-provider setting. Existing 26 tests retained.
- `./ci.sh --contract`: final result recorded in the summary above; expected nonzero while the
  listed unallowed server differences remain. This executes the documented ignored integration
  test against a real fresh Rust process, not an in-process router or .NET server.
- `cargo machete tests/contract`: PASS — no unused dependencies.
- `bash -n ci.sh` and `git diff --check`: PASS.
- No containers or .NET recorder were run. No tests were ported or recorded fixtures regenerated.
