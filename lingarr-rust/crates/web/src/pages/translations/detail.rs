//! Translation detail `/translations/:id` (01 T4).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-translations): request detail with live lines; read `:id` with
// `leptos_router::hooks::use_params_map`.
#[component]
pub fn TranslationDetailPage() -> impl IntoView {
    view! { <Placeholder title="Translation" task="W2-web-translations" use_cases="T4" /> }
}
