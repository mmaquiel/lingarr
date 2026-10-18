//! Settings → Integrations `/settings/integration` (01 S1; Q36 fixed).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-settings): Radarr/Sonarr URL + API key, default-include toggles, webhook card.
#[component]
pub fn IntegrationPage() -> impl IntoView {
    view! { <Placeholder title="Integrations" task="W2-web-settings" use_cases="S1" /> }
}
