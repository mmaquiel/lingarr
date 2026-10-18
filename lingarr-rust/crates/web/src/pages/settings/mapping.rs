//! Settings → Mapping `/settings/mapping` (01 S6; 09 decision 11).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-settings): path mapping table and directory picker modal.
#[component]
pub fn MappingPage() -> impl IntoView {
    view! { <Placeholder title="Mapping" task="W2-web-settings" use_cases="S6" /> }
}
