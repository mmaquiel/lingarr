use crate::models::*;
use futures::{Stream, StreamExt};
use lingarr_core::{
    error::{LingarrError, Result},
    settings::{self, SettingsStore},
};
use serde::de::DeserializeOwned;
use std::{pin::Pin, sync::Arc, time::Duration};

#[derive(Clone, Copy, Debug)]
pub enum IntegrationKind {
    Movie,
    Show,
}

impl IntegrationKind {
    fn keys(self) -> (&'static str, &'static str) {
        match self {
            Self::Movie => (settings::RADARR_URL, settings::RADARR_API_KEY),
            Self::Show => (settings::SONARR_URL, settings::SONARR_API_KEY),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Movie => "Radarr",
            Self::Show => "Sonarr",
        }
    }
}

/// Chunks are read on demand; the response is never buffered in full (02 §Image proxy).
pub type ImageStream = Pin<Box<dyn Stream<Item = Result<Vec<u8>>> + Send>>;

#[derive(Clone)]
pub struct IntegrationClient {
    http: reqwest::Client,
    settings: Arc<dyn SettingsStore>,
}

impl IntegrationClient {
    /// Use `http_client` for the default 100 s request / 10 s connect timeouts.
    /// Accepting a prebuilt client lets startup propagate TLS initialization errors
    /// and callers inject a different timeout policy when necessary (e.g. tests).
    pub fn new(settings: Arc<dyn SettingsStore>, http: reqwest::Client) -> Self {
        Self { http, settings }
    }

    /// Build the shared integration transport without panicking or exposing URLs.
    pub fn http_client() -> Result<reqwest::Client> {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(100))
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| LingarrError::Internal("HTTP client initialization failed".into()))
    }

    async fn url(&self, kind: IntegrationKind, path: &str) -> Result<Option<reqwest::Url>> {
        let (url_key, api_key) = kind.keys();
        let base = self.settings.get(url_key).await?.unwrap_or_default();
        let key = self
            .settings
            .get_decrypted(api_key)
            .await?
            .unwrap_or_default();
        if base.is_empty() || key.is_empty() {
            return Ok(None);
        }
        let mut url = reqwest::Url::parse(&format!("{}{}", base.trim_end_matches('/'), path))
            .map_err(|_| LingarrError::InvalidInput(format!("Invalid {} base URL", kind.name())))?;
        url.query_pairs_mut().append_pair("apikey", &key);
        Ok(Some(url))
    }

    async fn response(
        &self,
        kind: IntegrationKind,
        path: &str,
    ) -> Result<Option<reqwest::Response>> {
        match self.url(kind, path).await? {
            Some(url) => self.send(kind, url).await.map(Some),
            None => Ok(None),
        }
    }

    async fn send(&self, kind: IntegrationKind, url: reqwest::Url) -> Result<reqwest::Response> {
        // Q19: never log requests or retain reqwest errors (which contain secret URLs).
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|_| LingarrError::Internal(format!("{} request failed", kind.name())))?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.map_err(|_| {
                LingarrError::Internal("Integration error body could not be read".into())
            })?;
            return Err(LingarrError::Http {
                status: status.as_u16(),
                body,
            });
        }
        Ok(response)
    }

    async fn get<T: DeserializeOwned>(
        &self,
        kind: IntegrationKind,
        path: &str,
    ) -> Result<Option<T>> {
        match self.response(kind, path).await? {
            None => Ok(None),
            Some(response) => response.json::<Option<T>>().await.map_err(|_| {
                LingarrError::Internal(format!("Invalid {} JSON response", kind.name()))
            }),
        }
    }

    /// Strip everything before the first case-insensitive MediaCover (02 §Image proxy).
    /// Decode and validate cover segments before appending them to the upstream URL.
    /// Missing settings are a configuration error here, unlike JSON requests.
    pub async fn fetch_image(
        &self,
        kind: IntegrationKind,
        media_cover_path: &str,
    ) -> Result<(String, ImageStream)> {
        let index = media_cover_path
            .to_ascii_lowercase()
            .find("mediacover")
            .ok_or_else(|| {
                LingarrError::InvalidInput("Image path has no MediaCover component".into())
            })?;
        let path = decode_cover_path(&media_cover_path[index..])?;
        let mut url = self.url(kind, "/api/v3/").await?.ok_or_else(|| {
            LingarrError::ConfigurationMissing(format!(
                "{} settings are not configured correctly.",
                kind.name()
            ))
        })?;
        url.path_segments_mut()
            .map_err(|_| LingarrError::InvalidInput("Invalid integration base URL".into()))?
            .pop_if_empty()
            .extend(path.split('/'));
        let response = self.send(kind, url).await?;
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_owned();
        let stream = response.bytes_stream().map(|chunk| {
            chunk
                .map(|b| b.to_vec())
                .map_err(|_| LingarrError::Internal("Integration image stream failed".into()))
        });
        Ok((content_type, Box::pin(stream)))
    }
}

// 02 §Image proxy: encoded separators must not create new path segments, and
// decoded dot segments or URL delimiters must never escape the cover endpoint.
fn decode_cover_path(path: &str) -> Result<String> {
    let invalid = || LingarrError::InvalidInput("Invalid MediaCover path".into());
    let mut decoded = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(byte) = bytes.next() {
        let byte = if byte == b'%' {
            let high = bytes.next().and_then(|b| (b as char).to_digit(16));
            let low = bytes.next().and_then(|b| (b as char).to_digit(16));
            let byte = match (high, low) {
                (Some(high), Some(low)) => (high * 16 + low) as u8,
                _ => return Err(invalid()),
            };
            if byte == b'/' {
                return Err(invalid());
            }
            byte
        } else {
            byte
        };
        if matches!(byte, b'\\' | b'?' | b'#') {
            return Err(invalid());
        }
        decoded.push(byte);
    }
    let decoded = String::from_utf8(decoded).map_err(|_| invalid())?;
    if decoded
        .split('/')
        .any(|segment| matches!(segment, "." | ".."))
    {
        return Err(invalid());
    }
    Ok(decoded)
}

#[derive(Clone)]
pub struct RadarrClient(pub(crate) IntegrationClient);
impl RadarrClient {
    /// Accepts the shared transport built by `IntegrationClient::http_client`.
    pub fn new(settings: Arc<dyn SettingsStore>, http: reqwest::Client) -> Self {
        Self(IntegrationClient::new(settings, http))
    }
    pub async fn get_movies(&self) -> Result<Option<Vec<RadarrMovie>>> {
        self.0.get(IntegrationKind::Movie, "/api/v3/movie/").await
    }
    pub async fn get_movie(&self, id: i32) -> Result<Option<RadarrMovie>> {
        self.0
            .get(IntegrationKind::Movie, &format!("/api/v3/movie/{id}"))
            .await
    }
    pub async fn fetch_image(&self, path: &str) -> Result<(String, ImageStream)> {
        self.0.fetch_image(IntegrationKind::Movie, path).await
    }
}

#[derive(Clone)]
pub struct SonarrClient(pub(crate) IntegrationClient);
impl SonarrClient {
    /// Accepts the shared transport built by `IntegrationClient::http_client`.
    pub fn new(settings: Arc<dyn SettingsStore>, http: reqwest::Client) -> Self {
        Self(IntegrationClient::new(settings, http))
    }
    pub async fn get_shows(&self) -> Result<Option<Vec<SonarrShow>>> {
        self.0.get(IntegrationKind::Show, "/api/v3/series/").await
    }
    pub async fn get_show(&self, id: i32) -> Result<Option<SonarrShow>> {
        self.0
            .get(IntegrationKind::Show, &format!("/api/v3/series/{id}"))
            .await
    }
    pub async fn get_episodes(
        &self,
        series: i32,
        season: i32,
    ) -> Result<Option<Vec<SonarrEpisode>>> {
        self.0
            .get(
                IntegrationKind::Show,
                &format!(
                    "/api/v3/episode?seriesId={series}&seasonNumber={season}&includeImages=true"
                ),
            )
            .await
    }
    pub async fn get_episode(&self, id: i32) -> Result<Option<SonarrEpisode>> {
        self.0
            .get(
                IntegrationKind::Show,
                &format!("/api/v3/episode/{id}?includeImages=true"),
            )
            .await
    }
    pub async fn get_episode_path(&self, id: i32) -> Result<Option<SonarrEpisodePath>> {
        self.0
            .get(IntegrationKind::Show, &format!("/api/v3/episode/{id}"))
            .await
    }
    pub async fn fetch_image(&self, path: &str) -> Result<(String, ImageStream)> {
        self.0.fetch_image(IntegrationKind::Show, path).await
    }
}
