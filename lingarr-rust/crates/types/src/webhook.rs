//! Permissive Radarr/Sonarr webhook payloads (02 §Webhooks; Q35).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarrWebhookPayload {
    #[serde(alias = "Movie", skip_serializing_if = "Option::is_none")]
    pub movie: Option<RadarrWebhookMovie>,
    #[serde(alias = "EventType", skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct RadarrWebhookMovie {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "Title")]
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SonarrWebhookPayload {
    #[serde(alias = "Series", skip_serializing_if = "Option::is_none")]
    pub series: Option<SonarrWebhookSeries>,
    #[serde(alias = "Episodes", skip_serializing_if = "Option::is_none")]
    pub episodes: Option<Vec<SonarrWebhookEpisode>>,
    #[serde(alias = "EventType", skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct SonarrWebhookSeries {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "Title")]
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct SonarrWebhookEpisode {
    #[serde(alias = "Id")]
    pub id: i32,
}
