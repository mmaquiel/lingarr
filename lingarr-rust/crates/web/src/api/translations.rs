//! `/api/translationRequest` and `/api/translate` (02 §Translation requests, §Translate).
//!
//! The shell only needs [`active`] (01 G3, G5). W2-web-translations adds the request list,
//! detail and actions (01 T1–T4); W2-web-media adds `translate/file` and `translate/bulk`
//! (01 M8, M9); W2-web-settings adds `translate/languages` and `translate/models` (01 S2).

use super::{ApiResult, Client};
use lingarr_types::requests::ActiveTranslation;

/// `GET /api/translationRequest/active`: Pending + InProgress requests.
pub async fn active() -> ApiResult<Vec<ActiveTranslation>> {
    Client::new().get("api/translationRequest/active").await
}
