//! Settings → Subtitle `/settings/subtitle` (01 S4).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-settings): subtitle toggles and the validation card.
#[component]
pub fn SubtitlePage() -> impl IntoView {
    view! { <Placeholder title="Subtitle" task="W2-web-settings" use_cases="S4" /> }
}
