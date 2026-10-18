//! Settings → Request template `/settings/request-template/:service` (01 S3).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-settings): prompts and request body editor; read `:service` with
// `leptos_router::hooks::use_params_map`.
#[component]
pub fn RequestTemplatePage() -> impl IntoView {
    view! { <Placeholder title="Request Template" task="W2-web-settings" use_cases="S3" /> }
}
