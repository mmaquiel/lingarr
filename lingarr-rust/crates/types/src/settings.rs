//! String-valued settings contracts (02 §Settings); keys belong to lingarr-core.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingRequest {
    #[serde(alias = "Key")]
    pub key: String,
    #[serde(alias = "Value")]
    pub value: String,
}

pub type EncryptedSettingRequest = SettingRequest;
pub type MultipleGetRequest = Vec<String>;
pub type SettingsMap = BTreeMap<String, String>;
pub type MultipleGetResponse = SettingsMap;
pub type MultipleSetRequest = SettingsMap;
pub type MultipleEncryptedGetRequest = MultipleGetRequest;
pub type MultipleEncryptedGetResponse = SettingsMap;
