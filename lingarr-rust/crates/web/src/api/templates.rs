//! Request template presets (02 §Request templates).
use super::{ApiResult, Client};
use lingarr_types::templates::TemplateDefaults;
pub async fn defaults() -> ApiResult<TemplateDefaults> {
    Client::new().get("api/requesttemplate/defaults").await
}
