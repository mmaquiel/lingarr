//! Typed REST client (02) over `gloo-net`, with the G2 interceptor (01).
//!
//! Every call goes through [`Client`]: URLs are resolved against `document.baseURI`
//! ([`crate::base::api_url`]), bodies and responses use `lingarr-types` payloads, and a
//! non-2xx response becomes an [`ApiError`] carrying the body's `message`. Requests go
//! through `transport` (the browser's `fetch`, or a scripted fake in native tests).
//!
//! One module per API area holds the calls pages need. Wave 2 tasks add their calls to the
//! module of their area (and only there).

pub mod auth;
pub mod directory;
mod error;
pub mod images;
pub mod logs;
pub mod mapping;
pub mod media;
pub mod schedule;
pub mod settings;
pub mod statistics;
pub mod templates;
pub mod translate;
pub mod translations;
pub(crate) mod transport;
pub mod version;

pub use error::{ApiError, Intercept, intercept};

use gloo_net::http::Method;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Result of an API call.
pub type ApiResult<T> = Result<T, ApiError>;

/// The HTTP client. Cheap to copy; there is no connection state.
#[derive(Debug, Clone, Copy)]
pub struct Client {
    intercept: bool,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    /// A client with the G2 interceptor (the normal case).
    pub const fn new() -> Self {
        Self { intercept: true }
    }

    /// A client that never hard-navigates; used by the G1 guard, which redirects itself.
    pub const fn without_interceptor() -> Self {
        Self { intercept: false }
    }

    /// `GET`, JSON response.
    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> ApiResult<T> {
        decode(&self.send(Method::GET, path, None, &[]).await?)
    }

    /// `GET`, raw text response (e.g. `GET /api/setting/{key}`).
    pub async fn get_text(&self, path: &str) -> ApiResult<String> {
        self.send(Method::GET, path, None, &[]).await
    }

    /// `POST` with a JSON body, JSON response. Use `T = ()` for empty responses.
    pub async fn post<B, T>(&self, path: &str, body: &B) -> ApiResult<T>
    where
        B: Serialize + ?Sized,
        T: DeserializeOwned,
    {
        decode(
            &self
                .send(Method::POST, path, Some(encode(body)?), &[])
                .await?,
        )
    }

    /// `POST` without a body, JSON response.
    pub async fn post_empty<T: DeserializeOwned>(&self, path: &str) -> ApiResult<T> {
        decode(&self.send(Method::POST, path, None, &[]).await?)
    }

    /// `POST` with a JSON body, raw text response.
    pub async fn post_text<B: Serialize + ?Sized>(
        &self,
        path: &str,
        body: &B,
    ) -> ApiResult<String> {
        self.send(Method::POST, path, Some(encode(body)?), &[])
            .await
    }

    /// `PUT` with a JSON body, JSON response.
    pub async fn put<B, T>(&self, path: &str, body: &B) -> ApiResult<T>
    where
        B: Serialize + ?Sized,
        T: DeserializeOwned,
    {
        decode(
            &self
                .send(Method::PUT, path, Some(encode(body)?), &[])
                .await?,
        )
    }

    /// `DELETE`, JSON response.
    pub async fn delete<T: DeserializeOwned>(&self, path: &str) -> ApiResult<T> {
        decode(&self.send(Method::DELETE, path, None, &[]).await?)
    }

    /// The general form: `path` is relative to the base (`api/...`), `body` is JSON text,
    /// `headers` are extra request headers (e.g. no-cache for 01 M6). Returns the body text
    /// of a 2xx response.
    pub async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<String>,
        headers: &[(&str, &str)],
    ) -> ApiResult<String> {
        let (status, text) = transport::fetch(method, path, body, headers).await?;
        if (200..300).contains(&status) {
            return Ok(text);
        }
        if self.intercept
            && let Some(target) = intercept(status, &text, &transport::current_app_path()).target()
        {
            transport::hard_navigate(target);
        }
        Err(ApiError::from_response(status, &text))
    }
}

fn encode<B: Serialize + ?Sized>(body: &B) -> ApiResult<String> {
    serde_json::to_string(body).map_err(|e| ApiError::Decode(e.to_string()))
}

/// Parses a 2xx body; an empty body reads as JSON `null` (so `T = ()` and `Option<_>` work).
pub(crate) fn decode<T: DeserializeOwned>(text: &str) -> ApiResult<T> {
    let text = if text.trim().is_empty() { "null" } else { text };
    serde_json::from_str(text)
        .map_err(|e| ApiError::Decode(format!("Unexpected response from the server: {e}")))
}

/// `?a=1&b=x%20y` from key/value pairs (form-style percent-encoding); `""` when empty.
pub fn query_string(pairs: &[(&str, String)]) -> String {
    if pairs.is_empty() {
        return String::new();
    }
    let joined: Vec<String> = pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode_component(k), encode_component(v)))
        .collect();
    format!("?{}", joined.join("&"))
}

/// Percent-encodes everything but RFC 3986 unreserved characters.
pub fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lingarr_types::version::VersionResponse;

    // 02 intro: empty 200 bodies (e.g. `POST /api/setting`) decode as unit.
    #[test]
    fn decode_bodies() {
        assert_eq!(decode::<()>(""), Ok(()));
        assert_eq!(decode::<Option<bool>>("  "), Ok(None));
        assert_eq!(decode::<bool>("true"), Ok(true));
        let v: VersionResponse = decode(
            r#"{"newVersion":false,"isDevelopment":true,"currentVersion":"dev","latestVersion":"1.0"}"#,
        )
        .unwrap();
        assert!(v.is_development);
        assert!(matches!(decode::<bool>("nope"), Err(ApiError::Decode(_))));
    }

    // 01 G2: a 401 outside the auth pages hard-navigates to login; the G1 check's client
    // (without interceptor) never navigates.
    #[test]
    fn interceptor_navigates() {
        use transport::fake;
        fake::set_location("/movies");
        fake::respond("GET api/version", 401, "");
        let result = fake::block_on(Client::new().get::<()>("api/version"));
        assert_eq!(result.unwrap_err().status(), Some(401));
        assert_eq!(fake::navigations(), ["/auth/login"]);

        fake::respond("GET api/version", 401, "");
        let result = fake::block_on(Client::without_interceptor().get::<()>("api/version"));
        assert!(result.is_err());
        assert_eq!(fake::navigations().len(), 1);
    }

    // 02 §Media / §Directory: query parameters are encoded.
    #[test]
    fn query_strings() {
        assert_eq!(query_string(&[]), "");
        assert_eq!(
            query_string(&[("pageNumber", "2".into()), ("searchQuery", "a b&c".into())]),
            "?pageNumber=2&searchQuery=a%20b%26c"
        );
        assert_eq!(encode_component("/media/é"), "%2Fmedia%2F%C3%A9");
    }
}
