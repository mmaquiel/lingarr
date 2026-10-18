//! Path mapping contracts (02 §Mapping).

use crate::enums::MediaType;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathMapping {
    #[serde(alias = "SourcePath")]
    pub source_path: String,
    #[serde(alias = "DestinationPath")]
    pub destination_path: String,
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
}

pub type MappingsResponse = Vec<PathMapping>;
pub type SetMappingsRequest = Vec<PathMapping>;
