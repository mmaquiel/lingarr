//! 02 §Request templates: share the providers' actual defaults.
use crate::app::AppState;
use axum::{Json, Router, routing::get};
use lingarr_types::templates::TemplateDefaults;
pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/defaults",
        get(|| async {
            Json::<TemplateDefaults>(lingarr_providers::templates::default_templates())
        }),
    )
}
