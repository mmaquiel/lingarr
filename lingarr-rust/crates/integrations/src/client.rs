use crate::models::*;
use futures::{Stream, StreamExt};
use lingarr_core::{
    error::{LingarrError, Result},
    settings::{self, SettingsStore},
};
use serde::de::DeserializeOwned;
use std::{pin::Pin, sync::Arc};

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
    pub fn new(settings: Arc<dyn SettingsStore>) -> Self {
        Self {
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("HTTP client initialization"),
            settings,
        }
    }

    async fn response(
        &self,
        kind: IntegrationKind,
        path: &str,
    ) -> Result<Option<reqwest::Response>> {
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
        Ok(Some(response))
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
        let path = format!("/api/v3/{}", &media_cover_path[index..]);
        let response = self.response(kind, &path).await?.ok_or_else(|| {
            LingarrError::ConfigurationMissing(format!(
                "{} settings are not configured correctly.",
                kind.name()
            ))
        })?;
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

#[derive(Clone)]
pub struct RadarrClient(pub(crate) IntegrationClient);
impl RadarrClient {
    pub fn new(settings: Arc<dyn SettingsStore>) -> Self {
        Self(IntegrationClient::new(settings))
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
    pub fn new(settings: Arc<dyn SettingsStore>) -> Self {
        Self(IntegrationClient::new(settings))
    }
    pub async fn get_shows(&self) -> Result<Option<Vec<SonarrShow>>> {
        self.0.get(IntegrationKind::Show, "/api/v3/series/").await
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
