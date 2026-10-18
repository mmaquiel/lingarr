//! TV Shows `/shows` (01 M1–M11).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-media): list/search/sort/page, season/episode drill-down, translate actions.
#[component]
pub fn ShowsPage() -> impl IntoView {
    view! { <Placeholder title="TV Shows" task="W2-web-media" use_cases="M1–M11" /> }
}
