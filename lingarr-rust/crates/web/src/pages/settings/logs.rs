//! Settings → Logs `/settings/logs` (01 S8).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-settings): log stream (own EventSource), filters, export, auto-scroll.
#[component]
pub fn LogsPage() -> impl IntoView {
    view! { <Placeholder title="Logs" task="W2-web-settings" use_cases="S8" /> }
}
