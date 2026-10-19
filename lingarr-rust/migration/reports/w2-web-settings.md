# w2-web-settings report

## Status

Complete on `rm/w2-web-settings`. Full CI, the release web build, all 78 native web tests and native web Clippy pass. No server or containers were started; no push was performed.

## Implemented

- **01 S1:** Radarr/Sonarr URL inputs, encrypted 32-character API keys, default-include toggles, live completion indicators, and the Tasks link. The webhook card preserves `BASE_PATH` and explains the required `X-Api-Key` header when authentication is enabled (09 Q36).
- **01 S2:** Ordered primary/fallback service chain, duplicate-free choices, add, reorder, configure and remove actions, with removal disabled for the final service. Unknown and removed providers are filtered; empty/invalid chains display OpenAI (decision 9). Source/target languages have searchable checkbox pickers, persisted `{name,code}` arrays, loading feedback and retry on failure.
- **01 S2a:** Panels for OpenAI, Anthropic, Gemini, DeepSeek and OpenAI-compatible/Custom. Keys are encrypted; Anthropic exposes its required version; Custom exposes its full endpoint, model and optional key. Model loading happens when the selected panel opens and explicitly passes `?service=<id>` (decision 10), with empty-list/provider messages and a reload action. The services page warns about AI costs and automation.
- **01 S2b:** Primary-provider batch capability controls visibility; DeepSeek has no batch switch. Batch size, request timeout in minutes, retries, delay and multiplier use shared validated setting inputs.
- **01 S3:** Provider navigation, system/context prompt editors with required language placeholders, context counts, batch-dependent context visibility, language-code/name selection, raw JSON request-body editing, default presets and escaped sample-value previews. Valid request bodies save minified; malformed JSON stays in the editor without a request. Custom template selection follows the trimmed endpoint's case-insensitive `completions` suffix.
- **01 S4:** All subtitle output/tagging and validation controls, duration/file-size presets, and an explicit single-target explanation for removing language tags. Rejected setting and target-language writes retain the server's 400 reason (Q37), through the shared notifications or editor error display.
- **01 S5:** Movie/show indexing and translation crons, automation toggle, per-run limit and default age thresholds.
- **01 S6:** Mapping load/add/edit/remove/replace-all, including saving an empty list. Directory browsing supports root and parent navigation, breadcrumbs, single-click highlighting, double-click entry, confirmation, reload and server errors. Failed initial loads cannot accidentally enable an empty replacement save.
- **01 S7:** Recurring task table, reload, run actions and live `JobStateUpdated` handling on the existing shared event stream. Events received during a pending job snapshot are merged into its response before display.
- **01 S8:** A separate mount-owned logs EventSource, five-second retry, connection status, level filter, text export through Blob/object URL/anchor, auto-scroll and clear. Known colour tags and quoted tokens render as escaped text spans. Replayed entries are deduplicated and the viewer retains at most 1,000 entries. Cleanup closes the source, detaches listeners, cancels retry and invalidates old callbacks.
- All page-owned asynchronous continuations use request tickets backed by disposal flags and request generations. Reloads discard superseded responses; cleanup invalidates tickets without reading disposed signals or StoredValues. Provider ids are captured before awaiting their model responses.

The Mapping sidebar entry immediately after Integrations was already present on the base and required no edit (decision 11). `api/media.rs` contained no translation calls to move.

Shared-file changes are limited to one module declaration each in `api/mod.rs` and `components/mod.rs`, and the requested browser features in `crates/web/Cargo.toml` (`Blob`, `BlobPropertyBag`, `Url`, `HtmlAnchorElement`). All other source changes are in the owned settings pages, API modules or new `components/settings/` directory.

## Not implemented

No numbered use case remains unimplemented. S3 uses the permitted raw JSON editor. Browser end-to-end interaction checks remain with the migration's browser verification work; this task did not start the server.

## Spec gaps

- The shell's JSON-array validator accepts complete objects only. Language arrays reuse that validation, while service-id arrays have a narrow string-array validation in the new settings save flow. This preserves the specified `service_type` wire format without changing the shared validator or other tasks' files.
- Existing bare service ids are accepted for compatibility with the core parser. The editor deduplicates its displayed chain because S2 prohibits duplicate selections.
- Logs export contains the currently selected level, with colour markup stripped. Error filtering includes Critical entries. Replayed log entries are compared by their full typed payload.
- Request generations guard independent load/save operations. Task events that arrive during a load are overlaid on that snapshot so the page retains newer event state.

## Requested changes

None. No dependencies, frozen payloads, workspace files or other crates were changed.

## Tests

- `./ci.sh --quick -p lingarr-web`: PASS (formatting and WASM Clippy with warnings denied).
- `cargo test -p lingarr-web`: PASS (78 tests; the existing events documentation example remains ignored).
- `cargo clippy -p lingarr-web --all-targets -- -D warnings`: PASS.
- `./ci.sh --keep-going`: PASS for every full-CI step — workspace formatting, native/WASM Clippy, workspace tests (including the configured PostgreSQL checks), unused dependencies, dependency policy and the Trunk release web build.
- `git diff --check`: PASS.

Spec-cited native tests cover S1–S8, S2a and S2b through the fake transport, including HTTP paths, JSON bodies and resulting state. Pure tests cover chain ordering/deduplication/final-row protection, prompt placeholders, template compaction and escaped preview, Custom endpoint detection, cron/number validation, directory breadcrumbs, colour parsing, level filtering and base-path-aware webhooks. Additional tests cover retry/error messages, Q37 target rejection, pending-load disposal, superseded request tickets and stale log-stream cleanup.

## Review fixes

Fixes for `migration/reports/w2-web-settings.review.md`, as decided in `migration/briefs/w2-web-settings-fix.md`.

1. **Prompt/template editors saved per keystroke (blocking).** New `DebouncedTextarea` (`components/settings/mod.rs`) has the shared `SettingInput` behaviour: `SETTING_DEBOUNCE_MS`, a valid pending edit flushed on cleanup, an invalid one kept locally. While the user is editing, a `SettingUpdate` echo or reload never overwrites the text (`EditText`), and the raw JSON editor keeps the user's formatting when the stored minified body is equivalent. `PromptEditor` and `TemplateEditor` use it; "Use default preset" goes through the same path. Server rejections are still shown. Tests: `stale_echo_does_not_overwrite_editing`.
2. **Array saves raced (should-fix).** `array_saver()` now returns `ArraySaver`, backed by `SaveQueue`: one POST in flight per setting, edits meanwhile coalesce into one follow-up save of the latest value. `ArraySaver::latest` lets the service-chain and language edits build on the newest unsaved value, so an echo of an earlier save that rolled the store back cannot drop a click. Tests: `save_queue_coalesces_to_latest`, `rapid_array_edits_send_first_then_latest` (3 rapid edits, one held response: 2 POSTs, the second carries the latest value).
3. **Mapping reload vs edits (should-fix).** `MappingSync` (one generation shared by load and save, dirty/saving flags). A reconnect reload is skipped while the table is dirty or a save is in flight and runs after the next successful save; an edit or a save makes any GET in flight stale. The Reload button is disabled while saving. Tests: `reconnect_keeps_unsaved_edits`, `stale_get_cannot_overwrite_newer_save`, `reconnect_during_save_sends_get_after_save`.
4. **Logs after Clear (nit).** `LogBuffer` tracks the newest timestamp seen (kept across Clear) and drops entries at or before it; this replaces the previous full-payload dedupe, so entries sharing the newest timestamp are treated as replays. Test: `replay_after_clear_is_dropped`.
5. **Auto-scroll (nit).** The log container's `scrollTop` is set to its `scrollHeight`; the sentinel and `scroll_into_view` are gone.
6. **web-media leftover.** `translate_file`/`translate_bulk` moved from `api/media.rs` to `api/translate.rs` (still through `media::deliver`, so the media tests' held responses keep working); `pages/media/common.rs` callers updated (this move only).

Deviations: the template preview follows the text after the debounce rather than per keystroke.

Tests: `./ci.sh --quick -p lingarr-web` PASS; `cargo test -p lingarr-web` PASS (148 tests).
