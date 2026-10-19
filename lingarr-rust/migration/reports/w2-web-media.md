# w2-web-media

## Status

Complete within the owned files. `./ci.sh --quick -p lingarr-web` passes. The full `./ci.sh --keep-going` passes every step: formatting, native and WASM Clippy, native tests, unused dependencies, dependency policy and the web release build. Native `cargo clippy -p lingarr-web --all-targets -- -D warnings` also passes. `cargo test -p lingarr-web` runs 85 tests (60 before), all passing.

The app was not run in a browser: the brief rules out starting the server, and no browser harness exists (W3-e2e). The pages are covered by the use-case tests below. The release build output was checked: the SVG utility classes of the chart (`fill-accent`, `stroke-accent`, `stroke-accent-content`) are in the generated CSS.

No shared file was changed. Every change is in `pages/dashboard.rs`, `pages/media/*`, `api/media.rs` and `api/statistics.rs`.

## Implemented

- **`api/statistics.rs`**: `get()`, `daily(days)` (`DEFAULT_DAYS = 30`) and `reset()`.
- **`api/media.rs`**:
  - `movies`/`shows`, sending `?pageNumber&searchQuery&orderBy&ascending`. `searchQuery` is left out when empty, and the page size is left to the server (20).
  - `include`, `include_all`, `include_summary` and `threshold`.
  - `subtitles(path)`: `POST api/subtitle/all` through `Client::send`, with `Cache-Control: no-cache`, `Pragma: no-cache` and `Expires: 0`.
  - `translate_file` returns the request id (`jobId`). `translate_bulk` accepts the empty 200; a 500 `{error}` becomes the error message.
  - The two translate calls carry a comment saying that W2-web-settings owns `api/translate.rs`.
- **Dashboard** (`pages/dashboard.rs`):
  - D1:
    - "Media Overview" has two cards. Movies is `totalMovies` against `translationsByMediaType.Movie`. TV Shows is `totalEpisodes` against `.Episode`, as in the original. Each card has a progress bar capped at 100 %.
    - "Translation Activity" shows Lines Translated, Files Processed and Characters Translated, plus per-service tiles from `translationsByService` (service name capitalised).
    - "Language Statistics" holds the chart of `daily/30`: a hand-written SVG with one bar per date (tooltip with count and average), a 7-day moving average line, and at most 10 date labels. It also shows "Available Subtitles" from `subtitlesByLanguage`, codes uppercased.
    - Each section has loading, error (with retry) and "No statistics available" states. Numbers use `1,234,567` grouping.
  - D2: "Reset statistics" opens a `ConfirmDialog` (danger). Confirming sends `POST reset`, then reloads the daily data and the statistics. A failed reset shows the server message.
  - D3: one static "About Lingarr" card, as the brief asks.
  - The page reloads on every (re)connect (G3).
- **Movies and TV Shows** (`pages/media/`):
  - `common.rs` has the shared logic. `MediaStore<T>` is a `Copy` store generic over a crate-private `Library` trait (movies and shows), and the pure rules sit next to it.
  - `widgets.rs` has the shared components. `movies.rs` and `shows.rs` hold the pages.
  - Gate: until settings load, a spinner shows. After that, the "No Media Found" panel shows, with a link to Settings → Integration, unless `radarr_settings_completed` / `sonarr_settings_completed` is `"true"`. The gate reads the flag through a `Memo`, so other setting changes (e.g. M11) don't rebuild or refetch the list.
  - **M1**:
    - Search is debounced 300 ms (the shared `TextInput`), and a non-empty search resets to page 1.
    - Sort uses a select (`Title` / `DateAdded`, "Sort by Title" / "Sort by Added") plus a direction button.
    - `Pagination` shows "Page x of y / n items" and is hidden when there are no results.
    - There is a reload button.
    - The list loads through an `Effect` on search, sort and page (this is also the mount load) and again on every stream open (G3).
    - Each fetch also refreshes the include summary, as the original did.
    - Movie subtitles are sorted by language.
  - **M2**: toggles exist for movie, show, season (in the season table) and episode (in the episode table).
    - The flag changes locally at once, with the cascade: show → its seasons and episodes, season → its episodes, episode → only itself.
    - Then `POST include` is sent and the summary refreshed.
    - A failed save reloads the list and shows the message as a toast.
  - **M3**: "Include All" / "Exclude All" send `POST include/all`, then refetch the list (and the summary).
  - **M4**: "X/Y included".
  - **M5**: the "Delay" number input (hours, `Validator::Number`, 1 s debounce) sends `POST threshold` with `Movie`/`Show` and updates the item locally.
  - **M6**: clicking a show row expands it and sets the sidebar poster. Seasons are listed, with season 0 as "Specials" and "N episodes".
    - Clicking a season that has episodes expands it and loads `subtitle/all {path: season.path}` with the no-cache headers.
    - Episodes get the badges whose file name contains the episode's file name (case-insensitive) and whose language is non-empty, sorted by language.
    - A spinner shows while loading. An answer that arrives after another season was opened is ignored.
    - The expanded show and season are kept above the rows, so toggles don't collapse them.
  - **M7**: badges read `LANG` or `LANG - CAPTION`. Embedded subtitles use the accent badge, with "(embedded)" in the title.
  - **M8**: clicking a badge opens a "Translate to ..." menu over `target_languages`; it closes on an outside click, and shows "No target languages configured" when the list is empty.
    - Choosing a language sends `POST translate/file` (mediaId, path, format, source = subtitle language, target, `Movie`/`Episode`), then reloads active translations.
    - If `navigate_to_details_on_request == "true"` the page navigates to `/translations/{id}`; otherwise a "Translation to X requested" toast appears.
    - Clicking a movie badge (or title) sets the poster.
  - **M9**: "Translate multiple" turns on select mode, with checkboxes and a select-all for the current page. "Translate (N)" opens the language menu and sends `POST translate/bulk {mediaIds, targetLanguage, mediaType}`. On success, active translations reload, the selection clears and select mode ends; a toast confirms. "Cancel" leaves select mode and clears the selection.
  - **M10**: "N running" / "N pending" badges per movie, show and episode, from the global `ActiveTranslations` signal (no second stream). A show counts entries of its own id (`Show`), its seasons (`Season`) and its episodes (`Episode`).
  - **M11**: the "Open details on request" toggle saves `navigate_to_details_on_request` through `Settings::set`, then shows the "Saved" toast or the error.

## Not implemented

- Nothing from D1–D3 or M1–M11 is missing.
- Not checked in a browser (see Status). The visual result, the menu placement inside the scrollable table, and keyboard use of the menus need a look in W3-e2e.

## Spec gaps

1. **M1 paging while searching**: the original debounced the whole filter (search, sort and page) and reset to page 1 whenever the search was non-empty, so paging through search results was impossible. Here only search edits are debounced, and only a non-empty search edit resets to page 1. Sort and page changes apply at once and keep the page.
2. **M1 / G3 double load**: the list loads on mount and on every stream `open`, the first included (as the layout does). On a cold start the first open can therefore load the list a second time. This is harmless.
3. **M2 order**: the flag is updated locally before the POST, so the toggle responds at once; the original updated after. A failed POST reloads the list instead of trying to undo the cascade.
4. **M5 empty value**: a blank or non-integer delay is not sent. `ThresholdRequest.hours` is an `i32`, so the API can't clear a threshold. The original sent the raw string.
5. **M6 season without path**: no request is made and no badges show. The original skipped the request but kept showing the previous season's subtitles.
6. **M8 feedback**: the original's tooltip next to the badge is replaced by a toast (decision 13). Errors are shown as toasts; the original had no error display.
7. **M10 text**: the badges always show the count ("1 running"), as 01 words it. The original left out the number when it was 1.
8. **D1 dates and numbers**: chart labels are the UTC date (`Oct 19`). Number grouping is fixed `1,234,567`; the original used the browser locale. The web crate has no time-zone or locale source (see w1-web-shell A5).
9. **D1 errors**: a failed `daily/30` only leaves the chart empty, as in the original (which logged it). A failed `GET /api/statistics` shows the message with a retry.
10. **D2**: a `ConfirmDialog` replaces `window.confirm`.
11. **Select-all (M9)** covers the current page. The selection is a list of ids, so it survives paging, as the original's object list did.

## Requested changes

1. **Timestamps without offset**: the contract fixtures record the original server's `dateAdded` as `"2020-01-02T03:04:05"`, with no offset. `lingarr-types` decodes `dateAdded` as `Option<DateTime<Utc>>`, which needs an offset (RFC 3339). If the Rust server ever sent the original's naive form, the whole movie/show list would fail to decode in the UI. Please make sure W2-media / the contract comparison keeps RFC 3339 with `Z`, or give the types a lenient deserializer. The web tests here use `...Z` timestamps.
2. **`api/translate.rs`**: once W2-web-settings has merged, move `translate_file`/`translate_bulk` from `api/media.rs` into its `api/translate.rs`. They are three-line functions, and the comment in `api/media.rs` says so.
3. **Optional**: `Settings::is_true`/`get` track the whole settings map, so any setting change re-runs every reader. The media pages work around this with a `Memo`. A per-key memo in `state/settings.rs` would help every page. This is not blocking, and nothing was changed here.
4. No new dependencies or `web-sys` features. `Cargo.lock` is unchanged.

## Tests

`cargo test -p lingarr-web`: 85 passed (25 new). Each test cites its use case.

- **Through the fake transport** (calls made, request bodies and resulting state):
  - D1 `d1_load_statistics` (`daily/30` then `statistics`, card counts), `d1_load_errors`.
  - D2 `d2_reset_then_reload` (reset → daily → statistics; a failed reset reloads nothing).
  - M1 `m1_fetch_list_then_summary` (query string, then summary, state), `m1_fetch_error_shows_message`.
  - M2 `m2_include_one_movie`, `m2_include_cascades_for_shows` (show/season/episode bodies and local cascade), `m2_failed_include_reloads`.
  - M3 `m3_include_all_refetches`.
  - M4 `m4_include_summary`.
  - M5 `m5_threshold` (Movie and Show bodies, local update, hour parsing).
  - M6 `m6_season_subtitles` (`subtitle/all` body, no call without a path, episode matching and sorting, "Specials").
  - M8 `m8_translate_one_subtitle` (file body, active reload, details route rule, `target_languages` parsing).
  - M9 `m9_bulk_translate` (select mode, select-all, body, active reload, selection cleared), `m9_bulk_translate_failure_keeps_selection` (500 `{error}` message).
  - M11 `m11_open_details_toggle`.
- **Pure helpers**:
  - Badge text: `m7_badge_text`, `m10_badge_texts`.
  - Include cascade: `cascade_rules`.
  - Search resets to page 1: `search_resets_to_first_page`.
  - Show activity aggregation: `m10_show_activity_aggregates`, `m10_item_activity`.
  - Dashboard: `stat_percentages`, `daily_chart` (moving average, scale, labels).
  - API query: `list_query_parameters`.
- `./ci.sh --quick -p lingarr-web`: PASS. `./ci.sh --keep-going`: all 7 steps PASS.

## Review fixes

All four findings in `w2-web-media-fix.md` are addressed. This section supersedes the earlier notes about menu clipping and request lifetimes.

1. **Stale list responses (M1/M4):** each media list has a request generation. Superseded successes and errors cannot change its rows, loading flag or error. Include summaries have a separate generation, also invalidated when a new list load starts. The dashboard and expanded-season subtitle loads use the same latest-request rule. Regression tests hold fake-transport responses and release them out of order, including stale failures, a still-loading current search and a superseded summary.
2. **Reconnect refresh (G3/M6):** the shows reconnect flow reloads the list and include summary, then resolves the still-expanded season from the refreshed graph and fetches subtitles using its new path. Missing seasons or empty paths clear old badges. Tests check call order, the refreshed path, removed subtitles, collapsed/missing seasons and obsolete subtitle completions.
3. **Clipped language menus (M8/M9):** both subtitle and bulk menus now render through a body `Portal`, with fixed viewport coordinates measured from the trigger. They flip above bottom-row triggers, clamp to the viewport and retain an internal scroll area. Outside clicks, captured ancestor/table scrolls and window resizes close them; scrolling the menu itself does not. Listeners are removed on cleanup. Geometry tests cover a short movie table, bottom/right episode placement and a small viewport. Local DOM bindings avoid manifest or web-sys feature changes. `components/table.rs` is unchanged. Browser interaction remains unverified: no server was started, as required by the brief.
4. **Disposal during pending requests:** every page continuation that reads or writes page state checks its signal lifetime or uses `try_*` accessors. This covers dashboard loads/reset, media lists/summaries, include actions, bulk selection, subtitle requests, saved/error/success toasts and post-request navigation. Tests dispose real Leptos owners during list, summary, daily/statistics/reset, season, include/include-all/bulk and active-badge requests. A pending failure also exercises the toast path after its signal and `StoredValue` have been disposed.

The only shared change is in `state/translations.rs`: its two active-list writers use `try_set` so a late action refresh after app disposal cannot panic. This is needed because the shared setter hides its underlying signal. All other changes stay in the originally owned files. The owned API modules include a response-delivery test seam over the existing fake transport; production calls pass through unchanged. No dependency, lockfile, shared transport or other W2 page files changed.

Validation: `cargo test -p lingarr-web` passes **98 tests** (13 added); native `cargo clippy -p lingarr-web --all-targets -- -D warnings` passes.

`./ci.sh --quick -p lingarr-web` passes on the final code. The full `./ci.sh --keep-going` run reports three failures outside these files, all in `crates/jobs/src/tests.rs`: `delayed_jobs_and_enqueue_wakeup` (line 860: `Enqueued` instead of `Scheduled`), `bounded_shutdown_for_uncooperative_handler` (line 1024: shutdown lock still present), and `heartbeat_renews_long_running_lock` (line 1196: "second run took over a live lock"). No jobs files were changed.

The full CI run completed: workspace formatting, native and WASM Clippy, unused dependencies, dependency policy and the web release build all pass. Only the native workspace test step fails, for the three jobs assertions above.
