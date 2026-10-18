# lingarr-web

The Lingarr UI: a Leptos 0.8 client-side (WASM) app built with Trunk (09 decision 13). It talks to the server only through the REST API (`docs/specs/02-http-api.md`) and the SSE stream (`03-realtime.md`), using `lingarr-types` payloads. `docs/specs/01-frontend-use-cases.md` is the spec.

## Run

Prerequisites: the `wasm32-unknown-unknown` target and `trunk`. Trunk downloads the standalone Tailwind binary (v4, pinned in `Trunk.toml`) and `wasm-opt` itself, so no npm is needed.

```sh
cd crates/web

# Dev server on http://127.0.0.1:8080, proxying /api (incl. SSE) to a Lingarr server on :9876
trunk serve

# Release build into crates/web/dist (what the server serves as WEB_ROOT; also run by ./ci.sh)
trunk build --release
```

**`BASE_PATH`**: the build uses relative asset URLs (`public_url = "./"`), and `index.html` contains `<base href="/">`. The server rewrites that tag to `{BASE_PATH}/`, so the same `dist/` works at `/` and under e.g. `/lingarr/`. At startup the app reads `document.baseURI` once ([`src/base.rs`](src/base.rs)) and derives from it the router base, API URLs, the event-stream URL and hard-navigation targets.

Tests: `cargo test -p lingarr-web` runs the pure-logic unit tests natively (validators, save rules, error parsing, event decoding, …). `./ci.sh --quick -p lingarr-web` runs fmt and the WASM Clippy check.

## Module map

| Path | What |
|---|---|
| `src/lib.rs` | `start()`: panic hook, stored theme, mount |
| `src/router.rs` | `App` root: provides state + event stream; the route table; G1 guard (`ProtectedParentRoute`) |
| `src/base.rs` | `<base href>`: `href()` for links, `api_url()`, `hard_navigate()` |
| `src/api/` | `Client` (typed `get/post/put/delete` over gloo-net, `ApiError` with the body's `message`, G2 interceptor) and one module per API area |
| `src/events.rs` | `EventStream`: the one shared `EventSource` on `api/events`; `subscribe(topics, f)`, `on_reconnect(f)` |
| `src/state/` | `AppState` context: `settings` (bulk load, G4 sync, G7 autosave), `theme` (G6), `auth` (G1 cache), `version`, `translations` (active), `notifications` (toasts), `poster` |
| `src/state/keys.rs` | setting key constants (copy of the 07 catalogue) |
| `src/validation.rs` | G8 validators (`Validator`), G7 save rules |
| `src/components/` | `layout/` (main layout, sidebar, header, settings sub-nav, auth layout), `inputs` (text/number/url/cron/password, toggle, select; plain and `Setting*` autosave versions), `ui` (button, card, badge, status message, loading/error/empty), `dialog` (modal, confirm), `table` (table, sort header, pagination), `icons`, `notifications` |
| `src/pages/` | one file per page; placeholders carry `// TODO(W2-web-…)` |
| `style/main.css` | Tailwind entry and the theme tokens (one class per G6 theme) |

## How to add a page (Wave 2)

Each Wave 2 task owns its page files and its API modules, so tasks don't touch each other's files:

| Task | Files |
|---|---|
| W2-web-media | `pages/dashboard.rs`, `pages/media/*`, `api/media.rs`, `api/statistics.rs` |
| W2-web-translations | `pages/translations/*`, `api/translations.rs` (keep `active()`) |
| W2-web-settings | `pages/settings/*` except `authentication.rs`; `api/{schedule,mapping,directory,logs,templates}.rs`; add the `translate/languages` and `translate/models` calls in a new `api/translate.rs` (declare it in `api/mod.rs`) |

1. **Replace the placeholder** in your page file (search for `TODO(W2-web-…)`). The route already exists in `src/router.rs`; you only edit the router to add a route that's missing. Split a big page into more files next to it (e.g. `pages/media/shows/season.rs`) and declare them in that folder's `mod.rs`.
2. **API calls**: add typed functions to your area's module in `src/api/`, using `Client::new()` and `lingarr-types` payloads, e.g.
   ```rust
   pub async fn movies(q: &ListQuery) -> ApiResult<PagedResult<MovieResponse>> {
       let query = query_string(&[("pageNumber", q.page_number.to_string()), /* … */]);
       Client::new().get(&format!("api/media/movies{query}")).await
   }
   ```
   Paths are relative (`api/...`), never `/api/...`. Errors are `ApiError`; show `e.message()`. 401/403-onboarding are already handled (G2).
3. **Loading data**: `spawn_local(async move { … })` from `leptos::task`, writing into `RwSignal`s; show `<Loading/>`, `<ErrorState/>`, `<EmptyState/>` as needed.
4. **Real time**: `let events = use_events();` then `events.subscribe(&[Topic::TranslationRequests], move |e| …)` for live updates and `events.on_reconnect(move || reload())` to reload on every `open`, the first included (G3; the stream has no replay). Both unsubscribe when your component is dropped. Don't open another `EventSource` (except the Logs page's own `/api/logs/stream`).
5. **Settings**: read with `use_settings().get(keys::X)` / `.signal(keys::X)`; for autosaving forms use `<SettingInput key=keys::X validator=Validator::Url .../>`, `<SettingToggle/>`, `<SettingSelect/>` (G7: validated, kept locally, saved when valid, "Saved" toast). Encrypted keys: `encrypted=true`. JSON array settings: `settings.autosave_json(key, &value, valid)`.
6. **Navigation**: links use `href(app_path)` from `crate::base` (adds `BASE_PATH`); programmatic navigation uses `use_navigate()` with app paths (`"/translations/12"`); the router adds the base.
7. **Shared UI**: use `crate::components::*`. The sidebar poster: `use_app().set_poster(ImageSource::Movie, &movie.images)`. Toasts: `use_notifications().success(…)`.
8. **Tests**: put pure logic (sorting rules, merges of `RequestProgress`, formatting) in plain functions with `#[cfg(test)]` tests citing the spec (`// 01 T1`), so `cargo test -p lingarr-web` covers them natively. Flows that call the API (login, saves, call order) go in plain `async fn`s over `crate::api`; tests script the responses with `crate::api::transport::fake` (`respond`, then `block_on(flow)`, then check `fake::lines()`/`calls()`) and build stores with `AppState::for_tests()`.
