//! Update check contracts (02 §Version).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionResponse {
    #[serde(alias = "NewVersion")]
    pub new_version: bool,
    #[serde(alias = "IsDevelopment")]
    pub is_development: bool,
    #[serde(alias = "CurrentVersion")]
    pub current_version: String,
    #[serde(alias = "LatestVersion")]
    pub latest_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestVersionResponse {
    #[serde(alias = "Version")]
    pub version: String,
}
