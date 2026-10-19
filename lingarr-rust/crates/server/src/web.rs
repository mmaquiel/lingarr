//! Static assets and the in-memory SPA entry point (01 intro).

use axum::{
    Router,
    body::{Body, Bytes},
    extract::{Path, Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use std::{path::PathBuf, sync::Arc};
use tower_http::services::ServeDir;

pub struct WebAssets {
    root: PathBuf,
    index: Option<Bytes>,
    available: bool,
}

impl WebAssets {
    /// Read once before serving. A deployment without web assets still serves API.
    pub async fn load(root: PathBuf, base_path: Option<&str>) -> Self {
        let available = tokio::fs::metadata(&root).await.is_ok_and(|m| m.is_dir());
        if !available {
            tracing::warn!(web_root = %root.display(), "WEB_ROOT is missing or not a directory; non-API routes return 404");
            return Self {
                root,
                index: None,
                available,
            };
        }
        let index = match tokio::fs::read_to_string(root.join("index.html")).await {
            Ok(html) => Some(Bytes::from(inject_base(&html, base_path))),
            Err(error) => {
                tracing::warn!(%error, "Unable to load WEB_ROOT/index.html; SPA fallback returns 404");
                None
            }
        };
        Self {
            root,
            index,
            available,
        }
    }
}

pub(crate) fn router(assets: Arc<WebAssets>) -> Router {
    if !assets.available {
        return Router::new().fallback(|| async { StatusCode::NOT_FOUND });
    }
    Router::new()
        .route("/", get(index))
        .route("/{*path}", get(asset))
        .with_state(assets)
}

async fn asset(
    State(assets): State<Arc<WebAssets>>,
    Path(path): Path<String>,
    request: Request,
) -> Response {
    // Path extraction decodes percent escapes. Always use the cached entry point,
    // including /%69ndex.html and /./index.html; never expose the original base href.
    if normalized_path(&path) == std::path::Path::new("index.html") {
        return index(State(assets)).await;
    }
    let fallback = get(index).with_state(assets.clone());
    match ServeDir::new(&assets.root)
        .append_index_html_on_directories(false)
        .fallback(fallback)
        .try_call(request)
        .await
    {
        Ok(response) => response.map(Body::new),
        Err(error) => {
            tracing::error!(%error, "Unable to serve static asset");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

fn normalized_path(path: &str) -> PathBuf {
    std::path::Path::new(path)
        .components()
        .filter(|c| matches!(c, std::path::Component::Normal(_)))
        .collect()
}

async fn index(State(assets): State<Arc<WebAssets>>) -> Response {
    match &assets.index {
        Some(index) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            index.clone(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Replace an existing base element, or insert immediately after the opening head.
/// Tag names are ASCII case insensitive; quoted '>' characters aren't tag endings.
pub fn inject_base(html: &str, base_path: Option<&str>) -> String {
    let href = format!("{}/", base_path.unwrap_or_default())
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let base = format!("<base href=\"{href}\">");
    let bytes = html.as_bytes();
    let mut cursor = 0;
    let mut head_end = None;
    while cursor < bytes.len() {
        let Some(relative) = html[cursor..].find('<') else {
            break;
        };
        let start = cursor + relative;
        if html[start..].starts_with("<!--") {
            cursor = html[start + 4..]
                .find("-->")
                .map_or(bytes.len(), |n| start + 4 + n + 3);
            continue;
        }
        let mut end = start + 1;
        let mut quote = None;
        while end < bytes.len() {
            let b = bytes[end];
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
            } else if b == b'\'' || b == b'"' {
                quote = Some(b);
            } else if b == b'>' {
                break;
            }
            end += 1;
        }
        if end == bytes.len() {
            break;
        }
        let name_end = bytes[start + 1..end]
            .iter()
            .position(|b| !b.is_ascii_alphanumeric())
            .map_or(end, |n| start + 1 + n);
        let name = &html[start + 1..name_end];
        if name.eq_ignore_ascii_case("base") {
            return format!("{}{base}{}", &html[..start], &html[end + 1..]);
        }
        if name.eq_ignore_ascii_case("head") {
            head_end = Some(end + 1);
        }
        cursor = end + 1;
    }
    if let Some(end) = head_end {
        format!("{}{base}{}", &html[..end], &html[end..])
    } else {
        // A valid SPA has <head>; still give malformed/custom builds a usable base.
        format!("{base}{html}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 01 intro: replace or insert the base element for both root and nested deploys.
    #[test]
    fn base_element() {
        assert_eq!(
            inject_base("<head><title>SPA</title></head>", Some("/lingarr")),
            "<head><base href=\"/lingarr/\"><title>SPA</title></head>"
        );
        assert_eq!(
            inject_base("<HEAD data-x='>'><BASE href='/old/'></HEAD>", None),
            "<HEAD data-x='>'><base href=\"/\"></HEAD>"
        );
        assert_eq!(
            inject_base(
                "<!-- <base href='wrong'> --><head><base target=\"_self\" href=\"old\"></head>",
                Some("/x")
            ),
            "<!-- <base href='wrong'> --><head><base href=\"/x/\"></head>"
        );
        assert!(
            inject_base("<head></head>", Some("/a\"&<")).contains("href=\"/a&quot;&amp;&lt;/\"")
        );
        assert_eq!(inject_base("body", None), "<base href=\"/\">body");
    }
}
