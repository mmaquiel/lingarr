# w3-e2e: browser smoke report

**Status:** continuation incomplete: groups 1–3 below are committed; final SSE/inherited-finding re-check is blocked by a stalled Chrome MCP tool call. No replacement-reproduced application defect. Inherited flows 1–5 passed for the described actions; remaining coverage is itemized below.

## Evidence provenance

- Flows 1–6 and screenshots `01`–`10` are inherited from the original implementer. Replacement evidence starts at screenshot `11`; checks are explicitly identified below.
- Replacement run: 2026-10-19, branch `rm/w3-e2e`, starting at `cb01b43`. Read both briefs, this report and specs 01, 03, 09; consulted 02 for Tasks.
- Resolved infrastructure issues: the orchestrator supplied scoped MCP tool approval configuration after navigation was denied, then explained the MCP's allowed temporary root after repository screenshot writes were denied. Earlier stop/configuration instructions came from the orchestrator. Captures now use that allowed temp root and are copied into this report directory; restrictions remain unchanged.
- Only the configured isolated localhost-only Chrome MCP drives browser checks. Disposable credentials remain untracked. No app source changes or rebuilds.
- Orchestrator-provided validation: full CI **PASS**; contract replay **94 passed / 84 allowed / 0 pending / 0 failed**. Reported from handoff, not rerun here.

## Environment
- Image `localhost/lingarr:ci (rust-migration fac0557+)`, app at http://127.0.0.1:19877/ (fresh SQLite, no `BASE_PATH`), version endpoint `0.0.0-dev` (`isDevelopment: true`).
- Offline upstream mocks from `target/e2e/env.json`: Radarr `:51965`, Sonarr `:51966`, OpenAI-compatible `:51967`, typed as `http://host.containers.internal:<port>`.
- Headless Chrome 154 through the Chrome DevTools MCP. Run on 2026-10-19, 09:38–09:50 UTC (server log times).
- Screenshots: `migration/reports/w3-e2e/`.

## Flow 1 – Onboarding and auth: PASS (G1, A1, A2, A3)
- The first visit to `/` redirected to `/auth/onboarding` (G1). Turning authentication on changed the steps to "Step 1 of 3"; the account step blocked Continue with "Passwords do not match" until the confirmation matched; the summary step led to "Go to Dashboard". Calls were `signup` → `apikey/generate` → `onboarding` → settings reload, all 200 (A1). Signup also set the session cookie, so the dashboard loaded without a login.
- A reload kept the session. Logout (settings sidebar, shown because auth is on) went to `/auth/login` (A3). Afterwards `/movies` redirected to login (G1). A wrong password showed "Invalid username or password"; the right one went to the dashboard (A2).
- The sidebar version badge shows "Development" (G5, `isDevelopment`).
- Console: only the expected 401s (the guard check after logout and the wrong-password login), a Chrome `integrity`/preload warning and a "password field not in a form" verbose note.
- Evidence: `01-onboarding-step1.png`, `02-dashboard-after-onboarding.png`.

## Flow 2 – Settings: inherited PASS with an intermittent observation pending re-check (S1, S2, S2a, G4, G7)
- Integrations: entered the Radarr/Sonarr URLs and keys. The trailing `/` typed in the Radarr URL was removed after the save (G7). "Saved" notifications appeared; the key fields are `type=password` (masked, with a show/hide button). The webhook card shows `http://127.0.0.1:19877/api/webhook/radarr|sonarr` and the `X-Api-Key` note because auth is on (S1, Q36). There is no "test connection" button; the per-integration status line ("Connected") comes from `*_settings_completed`.
- **Inherited intermittent observation, S1/G4:** on the first configuration both status lines stayed "Complete the URL and API key to connect" for more than 10 s, although the server stored `radarr_settings_completed="true"` and `sonarr_settings_completed="true"` (checked with `POST /api/setting/multiple/get`). The original implementer recorded both reactions at 09:40:33 ("Integration settings completed; scheduling sync") and statuses flipping at 09:41:17 after another setting change. A second attempt (setting `radarr_settings_completed=false`, reloading, then changing the API key in the UI) flipped live as expected. A diagnostic `EventSource` received `SettingUpdate` promptly. Expected: 01 G4 applies received setting events to local state; 03 requires derived settings to be emitted. This discrepancy needs reproduction with the app stream and network evidence before assigning a cause. The original buffering/delivery hypothesis was unverified; response headers were not inspected. Candidate investigation paths from the inherited report are `crates/server/src/api/events.rs`, `crates/server/src/api/settings.rs`, and `crates/web/src/state/settings.rs`; none is established as faulty. Replacement re-check reached a Connected baseline but the MCP stalled during stream inspection; reproduction remains pending.
- Services: switched the primary to "OpenAI-compatible (Custom)". The credentials panel shows API key (optional, password), Address and Model (S2a). I set the address to `http://host.containers.internal:51967/v1/chat/completions` and the model to `e2e-model`. Source English; targets Dutch and German (searchable checkbox pickers, 164 entries). After a reload the server holds `service_type=["localai"]`, `source_languages=[{en}]`, `target_languages=[{nl},{de}]` and the endpoint/model, and the UI shows the same values.
- Evidence: `03-settings-integrations.png`, `04-settings-services.png`.

## Flow 3 – Sync and library: PASS (S7, M1, M6, M7, G5)
- Tasks → Run on `SyncMovieJob` and `SyncShowJob`. Both reached `Succeeded` (the page also reloads the jobs list after Run). The log shows movies inserted 3 / skipped 1 (the movie without a file) and shows 2 / seasons 4 / episodes 3.
- Movies: Arrival, Inception and The Matrix with sidecar badges `EN`/`HI`, `EN`/`EN - SDH`/`FR`, `EN`/`ES - FORCED` (M7); "3/3 included" (M4). Clicking a row shows the poster in the sidebar (`/api/image/movie/MediaCover/3/poster.jpg`, loaded) (G5). The list itself has no posters, as specified.
- Search "matr" → The Matrix only (debounced, `searchQuery=matr`); clearing it by keyboard → all 3. (A first attempt that cleared the field through the MCP `fill("")` fired no input event; that is a test-tool artifact, not a bug.) Sort by Added ascending → Matrix, Inception, Arrival; the direction toggle reverses it (M1).
- TV Shows: Breaking Bad and Dark. Dark expands to "Specials" (season 0) and "Season 1"; Season 1 loads `POST /api/subtitle/all` → episode "Secrets" with `DE` and `EN - CC`. Breaking Bad Season 1 → "Pilot" `EN`, "Cat's in the Bag..." `DE` and `EN`; Season 2 has 0 episodes (M6).
- Console: no errors.
- Evidence: `05-movies.png`, `06-shows-drilldown.png`.

## Flow 4 – Translate one subtitle: PASS (M8, M10, T4, T1, D1, G5)
- Inception `EN` badge → menu (Dutch, German) → Dutch. With "Open details on request" on, the app went to `/translations/1` (M8). The sidebar Translations badge showed `1` live (ActiveTranslations).
- The detail page went In Progress → Completed (100 %) **without reloading**: the network log shows only one `GET /api/translationRequest/1`, and the rest came over SSE. The finished request shows 3 lines, newest first, with `hh:mm:ss.mmm` times, e.g. `[hold] We need to go deeper.` → `[Dutch] [hold] We need to go deeper.`, service `localai` (T4).
- Dashboard afterwards: Movies translated 1, Lines Translated 4, Files Processed 1, Characters 118, Translation Services "Localai 1", and a daily chart with an `Oct 19` bar (D1).
- Note: the Movies/TV Shows totals read 0 until `StatisticsJob` ran. After I ran it from Tasks, `/api/statistics` reported totalMovies 3, totalEpisodes 3, totalSubtitles 14 and `subtitlesByLanguage` filled, with pairs in `languagePairs` (Q10). This matches the daily statistics job design, so it is not a defect.
- Note: "Lines Translated" is 4 for a 3-cue file (cue 3 has two text lines). Not verified against the original's counting rule.
- Note (observation, not a spec violation): a Translations list tab that was already open did not show the new request until a reload. `apply_progress` ignores unknown ids (`crates/web/src/pages/translations/list.rs:57`), which is the original's id-matching behaviour, but it makes "watch the Translations page live" work only for rows that were already loaded.
- Evidence: `07-request-detail-completed.png`, `08-dashboard-after-translation.png`.

## Flow 5 – Request actions: PASS (M8 toast, M10, M11, T1, T2, T3)
- Turned "Open details on request" off ("Saved", M11). Inception `EN` → German showed the toast "Translation to German requested" and a "1 running" badge on the Inception row (M8, M10).
- Translations list (reloaded): row #2 In Progress with a 0 % progress bar. **Cancel** → Cancelled, with Resume/Retry/Remove offered. After waiting out the 15 s hold, no late event overwrote the Cancelled state (T1, 03).
- **Retry** → new row #3 In Progress → Completed live (no list refetch after the retry's reload) (T2).
- **Remove** on the cancelled #2 → row gone; `GET /api/translationRequest/2` → 404.
- **Bulk delete of an active row (T3, Q27):** Retry on #1 created #4 (In Progress, holding). Select → ticked #4 → Delete (1) → the row was removed and the sidebar badge cleared (ActiveTranslations). Statistics didn't count it (files stayed at 2).
- Not exercised: Resume (the button is shown for Cancelled rows).
- Evidence: `09-translations-in-progress.png`, `10-translations-after-actions.png`.

## Flow 6 – Other pages (partial)
- **Tasks (S7):** inherited PASS for Run → Succeeded. "Last execution" prints raw RFC 3339 with nanoseconds (`2026-10-19T09:44:02.262616957+00:00`): a cosmetic observation, since 01 S7 specifies no display format. Jobs that never ran show "Planned". Spec 02 requires the API to omit `currentState` without `lastJobId` (09 decision 18); 01 S7 does not prohibit a UI fallback label. The inherited label alone therefore establishes no API or UI violation. `AutomatedTranslationJob` is not listed (automation is off). Replacement browser re-check remains pending (MCP stalled before Tasks).
- **Logs (S8):** PASS for viewing. It shows "Connected", the level filter, Auto-scroll, Export and Clear, plus history since startup; no warnings or errors were logged during flows 1–5.
- **Webhook card (S1):** checked in flow 2.
- **Accessibility observations:** numeric inputs report `valuemin=0 valuemax=0` in the a11y tree (Services retry fields, Movies "hours"), and subtitle badges are not exposed as buttons (they are clickable but appear as plain text). These inherited observations do not establish a violated 01 requirement; keyboard behaviour and actual input bounds were not tested.

## Replacement group 1 – Theme and settings: PASS for exercised paths (G6, S4–S6)

- **Login/theme (A2, G6):** disposable admin login succeeded. The theme menu has all 14 specified entries. Solarized Light persisted across reload in the HTML class and localStorage; restored Lingarr and confirmed the HTML class. Evidence: `11-theme-solarized.png`.
- **Mapping (S6):** started empty; added a Movie mapping from `/e2e-unmatched-source` to `/media/movies`. Directory picker opened `/`, double-click entered `media`, single-click selected `movies`, and Select populated the destination. Save returned Saved; reload retained the row. Removed it and saved, restoring empty mappings. GET/POST mapping requests succeeded. Evidence: `12-mapping-picker.png`. Up/breadcrumb traversal and unsaved-edit reconnect remain pending.
- **Subtitle (S4):** verified all specified controls are present. Enabled overlap fixing, tagging and validation, changed tag to `e2e-smoke`, chose 1000 ms / 512 KB presets, and reloaded: values persisted. With Dutch+German targets, removing the language tag returned the expected “Removing the language tag requires exactly one target language”; reload confirmed the rejected setting stayed off. Restored original toggles, `lingarr`, 500 ms and 1 MiB. Evidence: `13-subtitle-settings.png` (validation error included).
- **Automation (S5):** enabled automation, changed indexing crons to `15 4 * * *` / `20 4 * * *`, translation cron to `30 4 * * *`, limit to 2 and ages to 12/24. After waiting for the 1 s debounce, reload retained every value. Restored automation off, all crons `0 4 * * *`, limit 10 and ages 0. No automated run triggered. Evidence: `14-automation-settings.png`. An initial reload before text debounces elapsed was a test timing artifact; the repeat waited and passed.
- Console/network: only the inherited Chrome preload-integrity warning and the expected 400 for the language-tag validation; no unexpected errors observed in this group. Detailed network review continues in later groups.

## Replacement group 2 – Authentication, templates, logs and reset: PASS for exercised paths (A4–A6, S3, S8, D2)

- **Authentication/users:** mismatched confirmation disabled Create; created `e2e-user` (Never), edited to `e2e-edited` with a new password, then logged in with that password (Q1 regression check). Last-login formatting was UTC to the minute. Disabled auth: Logout and API-key card disappeared. Re-enabled: `GET /auth/users/any` then setting save both 200. Regenerated API key; card changed and curl example used the app's actual base URL. Returned to admin, confirmed deletion of the test user, and verified only admin remains with no Delete button. Auth remains on; the disposable API key remains rotated. No key is included in committed evidence. Evidence: `15-auth-users.png` (card hidden while auth off).
- **Request templates (LocalAI S3):** only configured service tab shown; defaults GET 200. Missing system-prompt placeholders and invalid raw JSON displayed validation errors. Valid system prompt, raw JSON, Code format, context enabled and counts 3/1/1 survived reload; JSON was minified. Preview substituted sample text/model. Default preset restored chat-completions body; restored original system prompt, Name format, context off and counts 2/2/2. Context template text was left unchanged. Evidence: `16-request-template.png`. Other providers/generate endpoint remain outside this configured-service smoke check.
- **Logs:** All/Information showed history; Warning/Error showed no rows (fixture has no such entries). Auto-scroll toggled off/on. Export button created a text Blob with 12 information entries; browser instrumentation inspected the Blob then restored `URL.createObjectURL`. Every exported entry had Information level; no colour markers were present in the input or export, so marker stripping with coloured input is untested. Clear showed “Waiting for log entries”. Restored All + auto-scroll on. `/api/logs/stream` 200. Evidence: `17-logs-filter-export.png`.
- **Dashboard reset:** confirmation dialog → Reset sent POST 200 and reloaded daily/statistics GETs (200). Counts changed from 8 lines / 2 files / 236 characters to zero, with “No statistics available”. Reset is intentionally retained in disposable test data. Evidence: `18-dashboard-reset.png`.
- Console/network: no unexpected failures; preload-integrity warning persists. Logout's guard 401 is expected. Auth CRUD, template saves, defaults and reset/refetch calls succeeded.

## Replacement group 3 – Media controls, bulk and Resume: PASS for exercised paths (M2–M5, M9, T2)

- **Include/exclude:** Movie Arrival off changed 3/3 → 2/3; Exclude All → 0/3; Include All → 3/3. Breaking Bad off changed 2/2 → 1/2 and both loaded seasons/episodes switched off; restored show. Season 1 off cascaded to both episodes without changing season 2; restored season. Pilot alone off left sibling/parent on. Show Exclude All → 0/2, Include All → 2/2; final state all included. POST include/all and summary/list reloads all 200. Evidence: `19-show-episode-include.png`.
- **Age delay:** Arrival 24 and Breaking Bad 12 saved via debounced threshold POSTs and were retained by list reload. A tool-typed decimal became `5`; that request was not evidence of decimal acceptance. Repeated using DOM input events through the MCP, retaining actual value `1.5`, then blank: each produced zero threshold requests after waiting 1.5 s. Zero sent one request. Final Arrival/Breaking Bad thresholds are explicitly 0 (originally null; 01 M5/API cannot clear to null); other thresholds unchanged.
- **Bulk Movie:** Select all, deselect Inception → Translate (2) → Dutch sent `{mediaIds:[3,2],targetLanguage:"nl",mediaType:"Movie"}` (200); selection cleared and toast named 2 items. New requests #5 Matrix and #6 Arrival completed. **Bulk Show:** selected Dark → Dutch sent `{mediaIds:[2],targetLanguage:"nl",mediaType:"Show"}` (200); request #8 Secrets completed. Evidence: `20-bulk-movie-results.png`, `22-resume-and-show-results.png`.
- **Resume:** retried inherited Inception request #3 → #7; cancelled during the hold, then Resume (200) kept id 7. Refetched list response was InProgress; history added Pending/Resumed and InProgress, then Completed (100%, three lines). Completion appeared live in the list. No lines had persisted at cancellation, so reuse of a non-empty partial result remains unverified. Evidence: `21-resume-action.png` (immediate snapshot precedes asynchronous list refresh), `22-resume-and-show-results.png`.
- Console: no unexpected errors, only preload-integrity warning. All application requests in this group succeeded. Stale element ids after list rerenders were tool interaction errors; fresh snapshots resolved them.

## Replacement group 4 – SSE investigation: BLOCKED, no application verdict (G3, G4, S1, S7)

- Opened Integrations with read-only EventSource instrumentation (subclass calls the native constructor and records open/error/SettingUpdate/JobStateUpdated events). Both integrations showed Connected. Exactly one app EventSource existed, readyState 1, with one open event; network request #306 `/api/events` was 200. No extra diagnostic stream had been opened at that point.
- `get_network_request(pageId:1, reqid:306)` never returned. Its `functions.exec` cell was cancelled after waiting; subsequent browser evaluation and reload (`timeout:5000`) also never returned and their waiting cells were cancelled. There was no refusal/error text from these browser calls, only unresolved waits. No SSE headers or body were obtained, and no offline/reconnect emulation was issued.
- Read-only inspection of the installed MCP source found `ToolHandler.handle` holds `toolMutex` across handling/response generation and `formatters/NetworkFormatter.js` awaits `response.buffer()`. This is consistent with a live-body inspection holding the serialized tool queue. It is evidence about the testing tool, not the application's delayed integration status. Recovery requires the orchestrator to restart the same configured MCP; no external browser control, process kill or restriction changes were attempted.
- The planned `*_settings_completed=false` setup and screenshot in the same script were **after** the hung request and were not reached by that script. A later queued diagnostic fetch of `/api/events` and a reload have no observed results; their execution state cannot be confirmed after cancellation. Last observed state: authenticated page 1 at Integrations, both Connected; all test settings restored as described in groups 1–3.
- Resume instructions: restart the configured isolated MCP, log in if necessary, avoid requesting a live SSE body through `get_network_request`, and finish G3 reconnect/refetch, S1/G4 reproduction with bounded/cancelled header inspection, S7 API/UI re-check, and Mapping unsaved-edit reconnect/traversal.

## Broken use cases

No application defect was reproduced by the replacement. The inherited intermittent finding remains unconfirmed; cosmetic/accessibility observations are excluded from this table.

| id | severity | summary |
|---|---|---|
| S1 / G4 | minor (inherited, unconfirmed) | Initial integration status was delayed; 01 G4 requires received setting events to update local state and 03 requires derived settings events. Original second attempt passed. Replacement baseline was Connected; reproduction, app-stream delivery and headers remain unverified because the MCP stalled. No application root cause is established. |

## Not tested

- **Remaining continuation work (tool blocker):** forced SSE reconnect and active/current-page refetch (G3); integration-status delay reproduction with stream/header evidence (S1/G4); replacement Tasks re-check (S7); Mapping up/breadcrumb traversal and protection of unsaved edits on reconnect (S6). The prior S7 cosmetic/API-vs-UI assessment remains valid, but is not new browser verification.
- **Fixture/branch limits:** multi-page pagination and selection across pages (fewer than 20 items); Resume reuse of non-empty partial results (cancelled fixture had zero persisted lines); auth enable refusal with no users (admin intentionally retained); log marker stripping/highlighting with coloured input and positive Warning/Error entries (fixture history only Information); logs stream reconnect; alternate AI provider panels/tabs and LocalAI generate-endpoint preset selection (only LocalAI chat configured).
- Subtitle smoke covered control presence and selected saves/presets, not every toggle combination or downstream format/output behaviour. Context-prompt text validation was not edited; context enable/count persistence was checked. Cron invalid-value branches were not exercised. These do not turn the completed smoke paths into exhaustive feature coverage.
- Webhooks (X1) and external API clients (X2): outside browser scope, covered by orchestrator-reported contract replay (94 passed / 84 allowed / 0 pending / 0 failed), not independently exercised here. Scheduler periodic firing (X3) was not waited for; automation was restored off.
- The final browser report remains pending; no final completion claim is made. All inherited screenshots remain unchanged, and replacement screenshots `11`–`22` are committed.
