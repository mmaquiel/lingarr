# w1-web-shell

## Status

Complete within `crates/web`. `./ci.sh --quick -p lingarr-web` passes, and so does the full `./ci.sh` web release build (`trunk build --release`). With `--keep-going`, the full `./ci.sh` passes every step except **Dependency policy**. That step fails on advisory RUSTSEC-2024-0436 (`paste` is unmaintained), which comes in only through the required `leptos =0.8.22`. See Requested changes. The app was not run in a browser: no server is available, and the browser tools aren't permitted for this task.

## Implemented

- **Build**: `index.html` (Trunk entry, `<base href="/">` first in `<head>`), `Trunk.toml` (`public_url = "./"`, hashed files, Tailwind 4.1.13 standalone binary, `trunk serve` proxy to `127.0.0.1:9876/api`), and `style/main.css` (Tailwind v4 `@theme` tokens plus one class per G6 theme, with colours from the original `style.css`). `wasm-opt -Oz` runs on release with rustc's default wasm features enabled (bulk memory etc.); without them, binaryen 123 rejects the module. The built `dist/index.html` references only `./main-*.css`, `./lingarr-web-*.js` and `./lingarr-web-*_bg.wasm`, and the JS loader is given the wasm path explicitly. Everything therefore resolves against the `<base href="/lingarr/">` that the server injects. Release sizes: wasm 1.4 MB, JS 52 KB, CSS 36 KB.
- **`base`**: reads `document.baseURI` once. From it come the router base (`/lingarr` or empty), `href(app_path)` for links, `api_url()` for REST and SSE, `current_app_path()` and `hard_navigate()` (G2).
- **`api::Client`**: typed `get`/`get_text`/`post`/`post_empty`/`post_text`/`put`/`delete`, plus a general `send(method, path, body, headers)` for things like the M6 no-cache headers. Empty 2xx bodies decode as `null`, so `()` and `Option` work.
  - `ApiError` takes its text from `message`, `Message`, `error` (translate bulk/content) or a JSON string, or uses a short plain-text body. If none fits, it falls back to "Request failed with status N".
  - G2 interceptor: a 403 with `onboardingRequired:true` hard-navigates to `auth/onboarding`; a 401 hard-navigates to `auth/login` unless the app is already on login or onboarding. `Client::without_interceptor()` is used by the G1 check.
  - Areas `auth`, `settings`, `version` and `translations::active` are filled; `images` builds URLs and finds posters. `media`, `statistics`, `schedule`, `mapping`, `directory`, `logs` and `templates` are present but empty, each with a doc comment naming its Wave 2 owner and endpoints. `query_string`/`encode_component` are included.
- **`events::EventStream`**: one shared `EventSource` on `api/events`.
  - Each SSE event name gets a listener. `decode(name, data)` turns it into a `lingarr_types::events::Event`; bad messages are logged and dropped.
  - `subscribe(&[Topic], f)` filters on `Event::topic()`, and `on_reconnect(f)` fires on every `open` after the first. Both unsubscribe when the owning component is cleaned up.
  - The `opens()` and `connected()` signals are exposed.
  - If the browser closes the stream for good (e.g. a 401, or a non-SSE proxy error), it is reopened after 5 s.
  - `disconnect()` is called on logout.
- **`state`**: an `AppState` context of `Copy` handles.
  - **Settings**: bulk plain plus encrypted load, with theme applied (G3). `apply_update` handles `SettingUpdate` (G4). `get`/`signal`/`is_true` read values; `set`/`set_encrypted` save them. `autosave`, `autosave_encrypted` and `autosave_json` implement G7: the value is always kept locally, radarr/sonarr URLs lose their trailing `/`, and it is saved only when valid. JSON arrays are saved only when every object field is non-empty. Each save shows a "Saved" toast, or the server message on error.
  - **Theme** (G6): the `<html>` class, plus localStorage applied before mount so the default theme never flashes; the header also saves the `theme` setting.
  - **Auth** (G1): a cached `Option<bool>`. A `requiresOnboarding` answer redirects to onboarding.
  - **Version** (G5 badge), **active translations** (count of Pending + InProgress), **notifications** (3 s toasts), **poster**, and mobile sidebar state.
  - `state::keys` is a copy of the 07 key catalogue: 60 plain keys loaded, 8 encrypted, and `locale`/`translation_cycle` left out.
- **Router**:
  - `/auth/onboarding` and `/auth/login` sit under `AuthLayout`.
  - Every other route is a `ProtectedParentRoute` under `MainLayout` (the G1 guard): `/`, `/movies`, `/shows`, `/translations`, `/translations/:id`, and `/settings` (redirects to `/settings/integration`).
  - The settings pages are `integration`, `mapping`, `authentication`, `services`, `request-template/:service`, `subtitle`, `automation`, `tasks` and `logs`. Unknown paths go to a not-found page.
  - Each placeholder page is its own file with a `// TODO(W2-web-media|translations|settings)` marker and a stand-in body.
- **Layout**:
  - `MainLayout` runs G3 on mount: settings, version and active translations load, `SettingUpdate` and `ActiveTranslations` are subscribed, active translations reload on every reconnect, and the stream opens.
  - Sidebar (G5): nav with active state, the translations count badge, the poster through `api/image/{movie|show}/…`, and the version badge (Development amber / Update green / Version).
  - Header: mobile menu and the theme dropdown listing all 14 themes.
  - Settings sub-nav (decision 11): Integrations, **Mapping**, Authentication, Services, Subtitle, Automation, Tasks, Logs, plus Logout when `auth_enabled == "true"` (A3).
  - The toast area is in both layouts.
- **Shared components**:
  - `TextInput`: debounced; validates with the G8 `Validator`; text, number and password kinds (password has show/hide); custom error message; green/red border.
  - `SettingInput` (G7 autosave, `encrypted` option), `Toggle`/`SettingToggle`, `SelectInput`/`SettingSelect`.
  - `Button`, `Card`, `Badge`, `StatusMessage`, `Loading`, `ErrorState` (with retry), `EmptyState`, `Modal`, `ConfirmDialog`.
  - `Table`, `SortHeader` over `SortState`, and `Pagination` ("Page x of y / n items").
  - `Icon` (inline SVG).
- **Pages**:
  - Onboarding (A1): choose auth (warning shown when off) → account (only when on; ≥2 / ≥4 / confirmation must match) → summary. Back works throughout. On completion: signup (if auth is on) → `apikey/generate` → `onboarding` → reload settings → dashboard. Errors come from `message`.
  - Login (A2), with the "Invalid username or password" fallback.
  - Logout (A3).
  - Settings → Authentication:
    - A4: enabling checks `users/any` and refuses with "There are currently no users. Create a user before enabling authentication."
    - A5: list (last login or "Never"); create (signup); edit with an optional new password; delete through the confirm dialog, hidden when only one user exists; success message cleared after 3 s.
    - A6: card shown only when auth is enabled; Generate API key, then saved via the encrypted `api_key` setting; shows the key and a `curl -H "X-Api-Key: …"` example built from the base URI.
- `crates/web/README.md`: how to run, the module map, and how to add a page.

## Not implemented

- Dashboard, Movies, Shows, Translations (list and detail) and every settings page except Authentication are placeholders, as the brief asks. They belong to W2-web-media, W2-web-translations and W2-web-settings.
- The version is not cached in localStorage (the original cached it for offline display); the badge appears once `GET /api/version` answers.
- Not checked in a browser (see Status). The pure logic is unit-tested and the release build output was inspected. A run under `/lingarr/` needs the Rust server (W3-e2e).

## Spec gaps

- **G1 / `GET /api/auth/authenticated`**: the original guard treated any 2xx as authenticated, including `{authenticated:false, requiresOnboarding:true}`; it then relied on the next API call's 403 to reach onboarding. The guard here sends `requiresOnboarding` straight to `/auth/onboarding` and everything else that isn't `authenticated:true` to login. It doesn't use the interceptor for this call, so there is no double redirect.
- **G1 cache**: `true` is cached as specified. A `false` answer is cleared when the login or onboarding page mounts, so the next protected navigation checks again; this avoids re-checking in a loop.
- **G3 "reload on every (re)connect"**: the layout reloads active translations on every `open` after the first. On the first `open` it has just loaded them on mount. Pages get the same split through `on_reconnect`.
- **G7 debounce**: setting inputs debounce 1 s (the original's default) before validating and saving. Because the trailing `/` of radarr/sonarr URLs is stripped on save, that slash disappears from the field after the debounce, as in the original.
- **G8 `number`**: implemented with JavaScript `Number()` semantics, so blank, whitespace, `Infinity`, `1e3` and `0x1F` count as valid. **`cron`**: the original `cron-validator` options (5 fields, month/day names, `?` in one day field, no seconds, no `@daily`).
- **A5 last login** is shown in UTC (`YYYY-MM-DD HH:MM UTC`). Showing local time would need `js-sys` (`Date`) or chrono's `wasmbind` feature, neither of which is allowed.
- **A6 curl example**: uses the real base URI instead of the original's hard-coded `http://lingarr:9876`.
- **03 reconnect**: `EventSource` doesn't retry after an HTTP error such as a 401 (session expired). The stream reopens after 5 s, and a 401 on the next REST call triggers G2.
- The `api_key` the server already stores in `POST /apikey/generate` is saved again through `POST /api/setting/encrypted`, as A6 says (harmless and redundant).

## Requested changes

1. **`deny.toml`** (orchestrator-owned; not edited): `leptos =0.8.22` brings in `paste 1.0.15` (through `either_of`, a compile-time proc macro), and the advisory check fails on RUSTSEC-2024-0436 (unmaintained). Proposed fix:
   ```toml
   [advisories]
   ignore = [
       { id = "RUSTSEC-2024-0436", reason = "paste: unmaintained proc-macro pulled in by leptos 0.8 (either_of); no runtime code; revisit when Leptos is upgraded" },
   ]
   ```
   Separately, `gloo-net` 0.6 (via `leptos_server`) and 0.7 (workspace) are both in the tree; that is only a `multiple-versions` warning.
2. **Setting keys in `lingarr-types`**: the web crate can't depend on `lingarr-core`, so `crates/web/src/state/keys.rs` copies the 07 catalogue. Moving the key constants (and `ENCRYPTED_KEYS`) into `lingarr-types::settings` would make them shared. This is not blocking.
3. `Cargo.lock` changed because of the new web dependencies (Leptos and friends were not locked before); the workspace `Cargo.toml` was not touched.
4. No extra crates were needed: `spawn_local` comes from `leptos::task`, the two bulk loads run concurrently with a small `poll_fn` join, and the `EventSource` closures use `wasm-bindgen`. The `web-sys` features listed are `Document`, `Element`, `DomTokenList`, `Event`, `EventSource`, `EventSourceInit`, `HtmlElement`, `Location`, `MessageEvent`, `Storage` and `Window`. W2-web-settings will need `Blob`, `Url` and `HtmlAnchorElement` for the log export (S8).

## Tests

- `cargo test -p lingarr-web` (native): 34 unit tests, all passing. Each cites its spec.
  - G8 validators: number, length, URL, cron.
  - G7 save rules: URL trailing slash; JSON arrays saved only when complete.
  - G6: the theme list, a CSS class for each theme, and normalisation.
  - 02 API errors: message, `error` and plain-text bodies plus defaults; body decoding; query encoding.
  - G2 interceptor: onboarding 403, and login 401 except on the auth pages.
  - 03 event decoding: all five events, unknown names and bad payloads.
  - 10 §2 base path and hrefs.
  - G5 version badge and active count.
  - Key catalogue coverage; A1 steps and the first-user rule; A5 save rule and last-login text; paging and sort; image routes; sidebar active state.
- `./ci.sh --quick -p lingarr-web`: PASS (fmt, WASM Clippy `-D warnings`). Native `cargo clippy -p lingarr-web --all-targets -D warnings` also passes.
- `./ci.sh --keep-going`: all steps pass except Dependency policy (above). The Web release build passes.
- Release output checked: every asset URL in `dist/index.html` is `./…` (relative to `<base>`), and the CSS contains the theme classes and the utilities used in `.rs` files.

## How Wave 2 adds a page

The full guide is in `crates/web/README.md`. In short:
1. Replace the placeholder in your file (`TODO(W2-web-…)`). The route already exists in `src/router.rs`.
2. Add typed calls to your area's module in `src/api/`, with relative paths `api/...`, `Client::new()` and `lingarr-types` payloads.
3. Load with `spawn_local` into signals, and show `Loading`/`ErrorState`/`EmptyState`.
4. For live data, call `use_events().subscribe(&[Topic::…], …)` and `.on_reconnect(reload)`. Don't open a second stream (except the Logs page's own log stream).
5. Use `SettingInput`/`SettingToggle`/`SettingSelect` for autosaved settings (G7/G8), `href()` for links, and `use_navigate()` with app paths.
6. Put pure logic in testable functions with `// 01 …` citations.

File ownership: W2-web-media owns `pages/dashboard.rs`, `pages/media/*`, `api/media.rs` and `api/statistics.rs`. W2-web-translations owns `pages/translations/*` and `api/translations.rs`. W2-web-settings owns `pages/settings/*` (except `authentication.rs`), `api/{schedule,mapping,directory,logs,templates}.rs` and a new `api/translate.rs`.

## Review fixes

These fix the findings of `w1-web-shell.review.md` as the fix brief decided. Where they conflict with the sections above, this section is current: reload handlers now also run on the first `open`, and there are 60 tests.

1. **[blocking] Debounce after cleanup** (`components/inputs.rs`). The pending edit is no longer a `StoredValue`. It is a `PendingEdit` of plain data (timer handle, value, validity), shared by the timer and an `on_cleanup` hook. Validity is worked out on input, so the timer callback doesn't read the `error` signal any more. On cleanup the timer is cancelled. A pending edit that passed validation is passed to `on_change` at once, so navigating away within the 1 s debounce still saves a valid edit (01 G7). An invalid edit is dropped. The cleanup reads no signals. It only calls `on_change`, which belongs to the same owner or a parent, and Leptos runs cleanups before it disposes that owner's arena (children → cleanups → arena). Tests: `cleanup_flushes_valid_edit`, `cleanup_drops_invalid_edit`, `debounce_keeps_latest_edit`.
2. **Reload on every open** (`events.rs`). `on_reconnect` handlers now run on every `open`, including the first (03 §Reconnect; 01 G3). The open handling is `EventStream::opened`. The main layout's active-translations reload therefore also covers the gap between its mount load and the first open. Docs and README are updated. Tests: `reloads_on_every_open`, and `reload_replaces_list` (a request that finished before the stream opened is cleared by the open's reload).
3. **Retry timer** (`events.rs`). The registry keeps the retry's `TimeoutHandle`, and `disconnect()` cancels it. The registry also has a connection generation, bumped by every connect and disconnect. A retry runs only if its generation is still current, so a stale timer can't reopen the stream after logout or close a newer connection. A new retry replaces and cancels an older one. Tests: `logout_invalidates_pending_retry`, plus the A3 test below. The browser timer itself can't run natively.
4. **Use-case tests**. `api::Client::send` now goes through `api::transport`. In the browser that is the old `gloo-net` code, unchanged. Under `cfg(test)` it is `transport::fake`, which records each request (method, path, JSON body), answers from scripted responses (404 if none), records G2 hard navigations, and provides `block_on`. `AppState::for_tests()` builds the stores without `window`. Each flow is a small async function, and its component calls it:
   - A1 `onboarding::complete` (now includes the settings reload): `completion_order_with_auth` (signup → apikey/generate → onboarding `{"enableUserAuth":"true"}` → both bulk loads), `completion_order_without_auth`, `completion_stops_on_error`.
   - A2 `login::sign_in`: `login_success`, `login_failure_messages`. This fixed a bug: the "Invalid username or password" fallback was unreachable, because `ApiError` always carries a non-empty generic message. The new `ApiError::has_server_message` is tested in `default_messages`.
   - A3 `settings_layout::log_out`: `logout_closes_stream_and_resets_guard`, `failed_logout_keeps_session`.
   - A4 `authentication::set_auth_enabled`: `enable_refused_without_users`, `enable_checks_users_then_saves`, `disable_saves_without_check`. Saving now goes through `Settings::set`, which is awaited: a save error shows in the card, and success shows the "Saved" toast.
   - A6 `authentication::regenerate_api_key`: `api_key_generated_then_saved_encrypted`, `api_key_not_saved_when_generation_fails`.
   - G1 `AuthState::refresh` (the guard's check, now `async`): `caches_authenticated` (one call, `true` cached, logout resets it) and `redirects_when_not_authenticated` (login/onboarding targets, no interceptor navigation). G2: `interceptor_navigates`.
   - G3: `bulk_load` and `bulk_load_failure` (both bulk calls with the 07 key lists), `reloads_on_every_open`, `reload_replaces_list`.
   - G4: `main_layout::apply_event` (the layout's subscriber) is tested by `setting_update_overwrites_local_value` and `active_translations_event_replaces_list`, and topic filtering by `dispatches_by_topic`.

   No browser harness was added; browser e2e stays with W3-e2e.

Verification: `cargo test -p lingarr-web` passes 60 tests (34 before). `./ci.sh --quick -p lingarr-web` passes. Native `cargo clippy -p lingarr-web --all-targets -- -D warnings` passes. `trunk build --release` in `crates/web` passes.
