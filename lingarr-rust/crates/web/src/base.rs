//! `<base href>` handling (01 intro; 10 §2 `BASE_PATH`).
//!
//! The server rewrites `<base href>` to `{BASE_PATH}/`. The app reads `document.baseURI`
//! once and derives from it the router base, API URLs and hard-navigation targets.
//!
//! Two kinds of path are used in the app:
//! - **app paths** such as `/movies`: what routes and [`leptos_router::hooks::use_navigate`]
//!   take (the router adds the base itself);
//! - **hrefs** such as `/lingarr/movies`: what `<a href>` needs ([`href`] builds them).

use std::sync::OnceLock;

static BASE_URI: OnceLock<String> = OnceLock::new();

/// `document.baseURI`, always ending with `/` (e.g. `http://host:9876/lingarr/`).
pub fn base_uri() -> &'static str {
    BASE_URI.get_or_init(|| {
        let uri = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.base_uri().ok().flatten())
            .unwrap_or_else(|| "/".to_owned());
        with_trailing_slash(&uri)
    })
}

/// The base path without trailing slash: `""` at the root, `/lingarr` under `BASE_PATH`.
pub fn base_path() -> &'static str {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| base_path_of(base_uri()))
}

/// The `href` for an app path (`/movies` → `{base_path}/movies`).
pub fn href(app_path: &str) -> String {
    join_base_path(base_path(), app_path)
}

/// Absolute URL of an API route (`api/setting` → `{baseURI}api/setting`).
pub fn api_url(path: &str) -> String {
    format!("{}{}", base_uri(), path.trim_start_matches('/'))
}

/// The current app path: `location.pathname` without the base path.
pub fn current_app_path() -> String {
    let pathname = web_sys::window()
        .and_then(|w| w.location().pathname().ok())
        .unwrap_or_default();
    strip_base_path(&pathname, base_path())
}

/// Full page load of an app path (G2 "hard-navigate").
pub fn hard_navigate(app_path: &str) {
    if let Some(window) = web_sys::window() {
        let _ = window.location().set_href(&format!(
            "{}{}",
            base_uri(),
            app_path.trim_start_matches('/')
        ));
    }
}

fn with_trailing_slash(uri: &str) -> String {
    if uri.ends_with('/') {
        uri.to_owned()
    } else {
        // `document.baseURI` of a page without `<base>` is the page URL; keep its directory.
        match uri.rfind('/') {
            Some(i) => uri[..=i].to_owned(),
            None => format!("{uri}/"),
        }
    }
}

/// Path part of a base URI, without trailing slash.
pub(crate) fn base_path_of(base_uri: &str) -> String {
    let after_scheme = match base_uri.find("://") {
        Some(i) => &base_uri[i + 3..],
        None => base_uri,
    };
    let path = if base_uri.contains("://") {
        after_scheme.find('/').map_or("/", |i| &after_scheme[i..])
    } else {
        after_scheme
    };
    let path = path.split(['?', '#']).next().unwrap_or_default();
    path.trim_end_matches('/').to_owned()
}

pub(crate) fn join_base_path(base_path: &str, app_path: &str) -> String {
    format!("{base_path}/{}", app_path.trim_start_matches('/'))
}

pub(crate) fn strip_base_path(pathname: &str, base_path: &str) -> String {
    let rest = pathname.strip_prefix(base_path).unwrap_or(pathname);
    if rest.starts_with('/') {
        rest.to_owned()
    } else {
        format!("/{rest}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 01 intro / 10 §2: `<base href>` drives the router base and API URLs.
    #[test]
    fn base_path_from_base_uri() {
        assert_eq!(base_path_of("http://localhost:9876/"), "");
        assert_eq!(base_path_of("http://localhost:9876/lingarr/"), "/lingarr");
        assert_eq!(base_path_of("https://x.example/a/b/"), "/a/b");
        assert_eq!(base_path_of("http://h"), "");
        assert_eq!(
            with_trailing_slash("http://h/lingarr/movies"),
            "http://h/lingarr/"
        );
        assert_eq!(
            with_trailing_slash("http://h/lingarr/"),
            "http://h/lingarr/"
        );
    }

    // 10 §2 `BASE_PATH`: hrefs carry the base, app paths don't.
    #[test]
    fn hrefs_and_app_paths() {
        assert_eq!(join_base_path("", "/movies"), "/movies");
        assert_eq!(join_base_path("/lingarr", "/movies"), "/lingarr/movies");
        assert_eq!(join_base_path("/lingarr", "/"), "/lingarr/");
        assert_eq!(
            strip_base_path("/lingarr/auth/login", "/lingarr"),
            "/auth/login"
        );
        assert_eq!(strip_base_path("/lingarr", "/lingarr"), "/");
        assert_eq!(strip_base_path("/auth/login", ""), "/auth/login");
    }
}
