//! `/api/setting` (02 §Settings). Pages use [`crate::state::settings::Settings`] rather
//! than these calls, so local state, G4 sync and G7 rules stay in one place.

use super::{ApiResult, Client};
use lingarr_types::settings::{EncryptedSettingRequest, SettingRequest, SettingsMap};

/// `POST /api/setting/multiple/get`.
pub async fn get_many(keys: &[&str]) -> ApiResult<SettingsMap> {
    Client::new().post("api/setting/multiple/get", keys).await
}

/// `POST /api/setting/multiple/encrypted/get`.
pub async fn get_many_encrypted(keys: &[&str]) -> ApiResult<SettingsMap> {
    Client::new()
        .post("api/setting/multiple/encrypted/get", keys)
        .await
}

/// `POST /api/setting`.
pub async fn set(key: &str, value: &str) -> ApiResult<()> {
    let body = SettingRequest {
        key: key.to_owned(),
        value: value.to_owned(),
    };
    Client::new()
        .post_text("api/setting", &body)
        .await
        .map(drop)
}

/// `POST /api/setting/multiple/set` (all or nothing).
pub async fn set_many(values: &SettingsMap) -> ApiResult<()> {
    Client::new()
        .post_text("api/setting/multiple/set", values)
        .await
        .map(drop)
}

/// `POST /api/setting/encrypted`.
pub async fn set_encrypted(key: &str, value: &str) -> ApiResult<()> {
    let body = EncryptedSettingRequest {
        key: key.to_owned(),
        value: value.to_owned(),
    };
    Client::new()
        .post_text("api/setting/encrypted", &body)
        .await
        .map(drop)
}
