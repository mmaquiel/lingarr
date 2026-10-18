//! Fallback for unknown paths.

use crate::base::href;
use leptos::prelude::*;

#[component]
pub fn NotFoundPage() -> impl IntoView {
    view! {
        <div class="flex min-h-screen flex-col items-center justify-center gap-4 bg-primary text-primary-content">
            <h1 class="text-2xl font-semibold">"Page not found"</h1>
            <a class="underline" href=href("/")>"Go to Dashboard"</a>
        </div>
    }
}
