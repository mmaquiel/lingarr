//! Frame of the onboarding and login pages (no sidebar, no event stream).

use crate::components::notifications::NotificationArea;
use leptos::prelude::*;
use leptos_router::components::Outlet;

#[component]
pub fn AuthLayout() -> impl IntoView {
    view! {
        <div class="min-h-screen bg-primary text-primary-content">
            <Outlet />
            <NotificationArea />
        </div>
    }
}
