//! Dashboard `/` (01 D1–D3).

use super::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-media): statistics cards, daily chart (hand-written SVG), reset, changelog.
#[component]
pub fn DashboardPage() -> impl IntoView {
    view! { <Placeholder title="Dashboard" task="W2-web-media" use_cases="D1–D3" /> }
}
