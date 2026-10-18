//! Translations `/translations` (01 T1–T3).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-translations): request list, live progress, row actions, bulk delete.
#[component]
pub fn TranslationsPage() -> impl IntoView {
    view! { <Placeholder title="Translations" task="W2-web-translations" use_cases="T1–T3" /> }
}
