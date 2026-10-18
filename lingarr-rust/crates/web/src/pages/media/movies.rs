//! Movies `/movies` (01 M1–M11).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-media): list/search/sort/page, include toggles, subtitles, translate actions.
#[component]
pub fn MoviesPage() -> impl IntoView {
    view! { <Placeholder title="Movies" task="W2-web-media" use_cases="M1–M11" /> }
}
