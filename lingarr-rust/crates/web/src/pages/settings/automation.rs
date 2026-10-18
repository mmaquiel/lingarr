//! Settings → Automation `/settings/automation` (01 S5).

use crate::pages::Placeholder;
use leptos::prelude::*;

// TODO(W2-web-settings): schedules (cron), automation toggle, limits and age thresholds.
#[component]
pub fn AutomationPage() -> impl IntoView {
    view! { <Placeholder title="Automation" task="W2-web-settings" use_cases="S5" /> }
}
