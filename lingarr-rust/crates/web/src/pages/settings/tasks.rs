//! Settings → Tasks `/settings/tasks` (01 S7).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-settings): recurring jobs table, Run button, live `JobStateUpdated` states.
#[component]
pub fn TasksPage() -> impl IntoView {
    view! { <Placeholder title="Tasks" task="W2-web-settings" use_cases="S7" /> }
}
