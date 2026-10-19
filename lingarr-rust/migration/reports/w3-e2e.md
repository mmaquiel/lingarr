# w3-e2e: browser smoke report

**Status:** continuation stopped on a screenshot workspace-root refusal, as instructed by the user. Browser task remains incomplete. Inherited flows 1–5 passed for the actions described below (Resume was not exercised); flow 6 remains partial. Replacement login and a theme persistence check succeeded.

## Evidence provenance and continuation blocker

- Flows 1–6 below and screenshots `01`–`10` are inherited from the original implementer. Their observations are retained; they have not been re-verified by the replacement implementer.
- Replacement run: 2026-10-19, branch `rm/w3-e2e`, starting at `cb01b43`. Read the continuation brief, original brief, existing report, and specs 01, 03 and 09; consulted 02 for the Tasks API contract.
- The configured `chrome-devtools` MCP accepted `list_pages`, returning only page 1 at `about:blank`. `new_page` for `http://127.0.0.1:19877/` and then `navigate_page` of page 1 to that same URL both returned the tool error **`MCP tool call requires approval, but approval policy is never`**. Neither navigation executed. This is a tool permission blocker, not an application failure.
- During the first blocked attempt no replacement login, application requests, console/network inspection, screenshots, or setting changes were possible. No alternate browser, browser-control mechanism, direct HTTP smoke checks, or permission bypass was used. The disposable credentials remain untracked.
- Orchestrator-provided validation: full CI **PASS**; contract replay **94 passed / 84 allowed / 0 pending / 0 failed**. These results are reported from the handoff, not rerun here. No rebuild was performed.
- At 10:03 UTC the replacement recorded the blocker. The user subsequently confirmed that per-tool approval defaults need scoped configuration and requested a stop before resuming the same session. This is a progress report, not completion of W3-e2e.
- On the next resume the user supplied scoped approval configuration for the same isolated Chrome MCP. Navigation of page 1 to the authorized app succeeded and redirected to login. The disposable admin login succeeded, resolving the original navigation approval blocker.
- The replacement then selected Solarized Light from the theme menu (all 14 specified options were present), reloaded, and read `document.documentElement.className` and `localStorage.getItem('theme')`: both were `solarized-light`. Login survived the reload. G6 persistence is partially verified; no server-setting request inspection or restoration was completed.
- Screenshot capture refused the required report path with this exact tool error: `Error: Access denied: path "/Users/mmaquiel/.herdr/worktrees/lingarr/rm-w3-e2e/lingarr-rust/migration/reports/w3-e2e/11-theme-solarized.png" (canonical: "/Users/mmaquiel/.herdr/worktrees/lingarr/rm-w3-e2e/lingarr-rust/migration/reports/w3-e2e/11-theme-solarized.png") is not within any of the configured workspace roots.` No screenshot was saved. The user required stopping if any tool still refused, so browser work stopped without trying alternate paths or permissions. One final read-only snapshot in the already-submitted tool batch completed after the screenshot refusal; no further browser calls were issued.
- **State for resume:** one authenticated page (id 1) at `/`; theme remains `solarized-light` instead of the inherited `lingarr`. Restore it when browser work resumes. No other settings were changed by the replacement.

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
- **Inherited intermittent observation, S1/G4:** on the first configuration both status lines stayed "Complete the URL and API key to connect" for more than 10 s, although the server stored `radarr_settings_completed="true"` and `sonarr_settings_completed="true"` (checked with `POST /api/setting/multiple/get`). The original implementer recorded both reactions at 09:40:33 ("Integration settings completed; scheduling sync") and statuses flipping at 09:41:17 after another setting change. A second attempt (setting `radarr_settings_completed=false`, reloading, then changing the API key in the UI) flipped live as expected. A diagnostic `EventSource` received `SettingUpdate` promptly. Expected: 01 G4 applies received setting events to local state; 03 requires derived settings to be emitted. This discrepancy needs reproduction with the app stream and network evidence before assigning a cause. The original buffering/delivery hypothesis was unverified; response headers were not inspected. Candidate investigation paths from the inherited report are `crates/server/src/api/events.rs`, `crates/server/src/api/settings.rs`, and `crates/web/src/state/settings.rs`; none is established as faulty. Replacement re-check remains blocked.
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
- **Tasks (S7):** inherited PASS for Run → Succeeded. "Last execution" prints raw RFC 3339 with nanoseconds (`2026-10-19T09:44:02.262616957+00:00`): a cosmetic observation, since 01 S7 specifies no display format. Jobs that never ran show "Planned". Spec 02 requires the API to omit `currentState` without `lastJobId` (09 decision 18); 01 S7 does not prohibit a UI fallback label. The inherited label alone therefore establishes no API or UI violation. `AutomatedTranslationJob` is not listed (automation is off). Replacement browser re-check remains pending.
- **Logs (S8):** PASS for viewing. It shows "Connected", the level filter, Auto-scroll, Export and Clear, plus history since startup; no warnings or errors were logged during flows 1–5.
- **Webhook card (S1):** checked in flow 2.
- **Accessibility observations:** numeric inputs report `valuemin=0 valuemax=0` in the a11y tree (Services retry fields, Movies "hours"), and subtitle badges are not exposed as buttons (they are clickable but appear as plain text). These inherited observations do not establish a violated 01 requirement; keyboard behaviour and actual input bounds were not tested.

## Broken use cases

No defects have been reproduced by the replacement. The inherited intermittent finding below remains pending browser re-check; cosmetic/accessibility observations are retained above and excluded from this table.

| id | severity | summary |
|---|---|---|
| S1 / G4 | minor (inherited, unconfirmed) | Initial integration status was delayed; 01 G4 requires received setting events to update local state and 03 requires derived settings events. Original second attempt passed. App-stream delivery, response headers and root cause remain unverified; replacement reproduction is blocked by MCP permissions. |

## Not tested
- Flow 6 remainder: Mapping page (S6, directory picker), Automation (S5), Subtitle (S4), Authentication page (A4–A6: users, API key card), request template page (S3), Logs export/filter/clear (S8), dashboard reset (D2). G6 menu and DOM/localStorage persistence passed; server-setting inspection, restoration and screenshot evidence remain pending. Originally deferred for quota; replacement execution is now stopped on the screenshot workspace-root refusal.
- Resume (T2), bulk translate (M9), include/exclude toggles and Include/Exclude all (M2, M3), age delay (M5), pagination beyond one page (the mock library has fewer than 20 items).
- Webhooks (X1) and external API clients (X2): outside browser scope; covered by the orchestrator's reported contract replay, not independently exercised here.
- The SSE reconnect reload (G3): not forced.
- Reproduction of inherited S1/G4 integration delay with network/SSE evidence; replacement console/network inspection on every remaining page. No new screenshots exist: the initial attempt was blocked before login, and the resumed screenshot capture was denied by the MCP workspace-root configuration.
