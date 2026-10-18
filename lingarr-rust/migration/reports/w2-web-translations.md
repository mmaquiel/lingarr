# w2-web-translations

## Status

Complete within the owned files (`pages/translations/*`, `api/translations.rs`). No shared file was changed.

- `cargo test -p lingarr-web`: 77 tests pass (60 before, 17 new).
- `./ci.sh --quick -p lingarr-web`: passes (fmt and WASM Clippy).
- Native `cargo clippy -p lingarr-web --all-targets -- -D warnings`: passes.
- `./ci.sh --keep-going`: every step passed except **Tests (native workspace)** in one run. The failure was in `lingarr-integrations --test integrations`, a crate this task doesn't touch. Re-running that test binary alone (17/17) and then `cargo test --workspace` both passed, so it looks timing-dependent under the full CI load. I didn't capture which test failed. The Web release build and Dependency policy both pass.

The app was not run in a browser, because the brief says not to start the server.

## Implemented

- **`api/translations.rs`**
  - `active()` is unchanged.
  - `RequestsQuery` defaults to `pageNumber=1`, `orderBy=CreatedAt`, `ascending=false` (newest first; 09 Q5 fixed).
  - `requests_path` sends `searchQuery` only when it is non-empty, and leaves the page size to the server default (20).
  - `requests()` and `get(id)`.
  - `Action::{Cancel, Resume, Retry, Remove}` and `perform(action, &TranslationRequest)`. This POSTs the **whole request object**, as the original does and as the contract fixture records, and returns the server's plain-text message.
- **`pages/translations/common.rs`** (shared rules and small views)
  - `is_final`.
  - `allowed_actions` (T2): Cancel for Pending/InProgress; Resume, Retry and Remove for Failed/Cancelled/Interrupted; Retry and Remove for Completed.
  - `format_time`: `hh:mm:ss.mmm`, or `-` when there is no time.
  - `format_date_time`, `clamp_progress`.
  - Views: `StatusBadge`, `LanguageBadge` (uppercased code), `ProgressBar`.
- **List `/translations`** (T1–T3), in `list.rs`
  - **State:** `RequestList` holds `Copy` signals and the flow methods.
  - **Loading:** an `Effect` over the query (search, sort, page) does the first load and reloads on every change. A sequence number drops out-of-date responses, e.g. from fast typing.
  - **Search:** debounced 300 ms; a non-empty search goes back to page 1 (as M1).
  - **Sort:** by Added (`CreatedAt`), Completed or Title, plus an asc/desc toggle.
  - **Other controls:** reload button; "Page x of y / n items" pagination; loading, error-with-retry and "No translation requests found" states.
  - **Columns:** title (full title as a tooltip for episodes), source, target, status, progress bar (only when InProgress), completed-at, and actions (View link plus the allowed actions; spinner while one is running).
  - **Live updates:** `use_events().subscribe(&[Topic::TranslationRequests], …)` applies `RequestProgress` through `apply_progress`. A row in a final state ignores a non-final status. A final status may still replace another final one (e.g. Cancelled→Failed). Error text and stack trace keep their old values when the event has none.
  - **Reconnect:** `.on_reconnect(reload)` reloads the page. No second stream is opened.
  - **Actions (T2):** POST the whole row, then reload the page, whether the call succeeded or failed. Errors show as a toast with the server message.
  - **Bulk delete (T3):** "Select" turns on select mode, with per-row checkboxes and a select-all for the page. Any row can be selected, including Pending/InProgress ones (Q27). "Delete (N)" calls `remove` for each selected row in turn, collects the failures into one toast, clears the selection and reloads.
- **Detail `/translations/:id`** (T4), in `detail.rs`
  - **State:** `RequestDetail` is either `Loading`, `NotFound`, `Error(msg)` (with retry) or `Loaded`.
  - **Not Found:** shown on a 404, and for an id that isn't a number (no request is sent).
  - **Fields:** status, source/target, media type, created and completed times, subtitle path, and the error message with a collapsible stack trace.
  - **Progress:** `display_progress` gives 100 when Completed, the live value while InProgress (once above 0), and nothing otherwise.
  - **Translated Lines table:** #, start, end (`hh:mm:ss.mmm`), source, target, and service (`unknown` when absent). Newest first; the two latest rows are highlighted with two strengths.
  - **Live updates:** `RequestProgress` and `LineTranslated` are filtered by request id. A line arriving for a position already shown replaces it and becomes the newest.
  - **Reconnect:** `.on_reconnect(load)` reloads the detail. A failed reload keeps the detail already shown.
  - **Back:** a link to `/translations`.

## Not implemented

- No actions on the detail page. T4 doesn't list any, and the original had none.
- Not checked in a browser (see Status).

## Spec gaps

- **Highlight rule**: 01 T4 says "the latest two rows highlighted", and 03 says "highlights the highest position". The original highlighted the last live position and the one before it, and only after a live line had arrived. Here the two newest rows by arrival order are always highlighted, including right after load (where they are the two highest positions).
- **Final-status guard on the detail page**: T1 requires the guard only for the list, and the original detail page had none. The detail page follows the original and applies every `RequestProgress` for its id. This means a resume started from another tab is shown live.
- **List after an action**: the original reloaded only after Retry/Resume. Cancel relied on events, and Remove dropped the row locally. Here every action reloads the page. With the Q27/Q28 fixes, the server can refuse a cancel or remove, and a reload shows what actually happened.
- **List progress at 0 %**: the original hid the bar while progress was 0. Here the bar is shown whenever the status is InProgress, as T1 says.
- **Times** are shown in UTC (`YYYY-MM-DD HH:MM:SS UTC`), for the same reason as A5: no time-zone source without `js-sys`.
- **Duplicate first load**: the query effect loads on mount, and the first `open` reloads again (as the layout does, G3). The sequence number makes this harmless.
- **Bulk delete has no confirmation dialog**, as in the original. The spec asks for none.

## Requested changes

None. No shared file, dependency or `web-sys` feature was added. Action buttons use text labels rather than new icons, so `components/icons.rs` stays untouched.

## Tests

All tests are native and use the fake transport. Each one cites its spec id.

- **T1**
  - `t1_list_query`: default path `?pageNumber=1&orderBy=CreatedAt&ascending=false`; search, sort and page go into the query; a non-empty search resets to page 1; an empty search keeps the page.
  - `t1_live_progress`: progress and status update; a late non-final event after Completed is ignored; final→final is applied with the error text kept; other ids and other events change nothing.
  - `t1_load_error`: the server message is shown.
- **T2**
  - `t2_cancel_posts_request_then_reloads`: call order GET → POST cancel → GET; the body is the whole row (`id`, `title`, `status`, `mediaType`); the resulting status is shown and the busy flag is cleared.
  - `t2_other_actions`: resume, retry and remove go to their endpoints with `id`; a 404 is returned as an error and the page still reloads.
- **T3**
  - `t3_bulk_delete_includes_active_rows`: an InProgress row and a Pending row are removed one after the other, then the page reloads; one failure is reported; the selection is cleared.
  - `t3_select_all`.
- **T4**
  - `t4_detail_live`: lines newest first with highlights `[(3,2),(2,1),(1,0)]`; other request ids are ignored; progress 67 while InProgress, then 100 when Completed; `completedAt` is set.
  - `t4_repeated_position_replaces_line`.
  - `t4_not_found_and_errors`: 404 and a non-numeric id show "Not Found"; a 500 shows its message; a failed reload keeps the detail.
  - `t4_reload_replaces_detail`.
- **Pure helpers** (`common.rs`): `final_statuses`, `actions_per_status` (T2), `time_format` (`hh:mm:ss.mmm`, `-`, more than 99 hours, negative values), `date_time_format`, `progress_clamped`, `status_labels`.

Test payloads come from `tests/contract/fixtures/05-translation.json`, with real timestamps put in place of the fixture's placeholders.
