//! Page modules live in one file or a folder per page. The route table is in
//! [`crate::router`].

pub mod auth;
pub mod dashboard;
pub mod media;
pub mod not_found;
pub mod settings;
pub mod translations;

use leptos::prelude::*;

/// Shared body used by routes whose screens are not implemented yet.
#[component]
pub fn Placeholder(
    title: &'static str,
    /// Identifier for the unfinished screen.
    task: &'static str,
    /// The 01 use cases it covers.
    use_cases: &'static str,
) -> impl IntoView {
    view! {
        <div class="p-4 md:p-6">
            <h1 class="mb-2 text-2xl font-semibold">{title}</h1>
            <p class="opacity-75">{format!("Not implemented yet ({task}: 01 {use_cases}).")}</p>
        </div>
    }
}
