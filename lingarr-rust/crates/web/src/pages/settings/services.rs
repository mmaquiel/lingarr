//! Settings → Services `/settings/services` (01 S2, S2a, S2b; 09 decision 10).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-settings): service chain, provider panels, languages, request settings.
#[component]
pub fn ServicesPage() -> impl IntoView {
    view! { <Placeholder title="Services" task="W2-web-settings" use_cases="S2" /> }
}
