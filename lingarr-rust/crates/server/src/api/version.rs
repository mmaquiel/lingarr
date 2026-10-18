//! 02 §Version: one update check per 24 hours, including failed checks.
use crate::app::AppState;
use axum::{Json, Router, extract::State, routing::get};
use lingarr_types::version::{LatestVersionResponse, VersionResponse};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub struct VersionCheck {
    url: String,
    client: reqwest::Client,
    cached: Mutex<Option<(Instant, String)>>,
}
impl Default for VersionCheck {
    fn default() -> Self {
        Self::new("https://api.lingarr.com/version/latest".into())
    }
}
impl VersionCheck {
    pub fn new(url: String) -> Self {
        Self {
            url,
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .expect("HTTP client"),
            cached: Mutex::new(None),
        }
    }
    pub async fn check(&self, version: &str) -> VersionResponse {
        let current = version.split('+').next().unwrap_or(version);
        let mut cache = self.cached.lock().await;
        let latest = if let Some((_, latest)) = cache
            .as_ref()
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(24 * 3600))
        {
            latest.clone()
        } else {
            let latest = match self
                .client
                .get(&self.url)
                .header(reqwest::header::USER_AGENT, format!("Lingarr/{current}"))
                .send()
                .await
            {
                Ok(response) => match response.error_for_status() {
                    Ok(response) => response
                        .json::<LatestVersionResponse>()
                        .await
                        .ok()
                        .map(|v| v.version),
                    Err(_) => None,
                },
                Err(_) => None,
            }
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| current.into());
            *cache = Some((Instant::now(), latest.clone()));
            latest
        };
        let parsed = numeric(current);
        let is_development = parsed.is_none();
        let new_version = parsed
            .zip(numeric(latest.trim_start_matches('v')))
            .is_some_and(|(mut a, mut b)| {
                let len = a.len().max(b.len());
                a.resize(len, 0);
                b.resize(len, 0);
                b > a
            });
        VersionResponse {
            new_version,
            is_development,
            current_version: current.into(),
            latest_version: latest,
        }
    }
}
fn numeric(version: &str) -> Option<Vec<u64>> {
    let parts = version
        .split('.')
        .map(|s| {
            if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
                s.parse().ok()
            } else {
                None
            }
        })
        .collect::<Option<Vec<_>>>()?;
    (parts.len() >= 2 && parts.len() <= 4).then_some(parts)
}
pub fn routes() -> Router<AppState> {
    Router::new().route("/", get(version))
}
pub(crate) async fn version(State(state): State<AppState>) -> Json<VersionResponse> {
    Json(state.version_check.check(&state.config.version).await)
}
