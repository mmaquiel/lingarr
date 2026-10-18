//! Pages, one file each. The route table is in [`crate::router`].
//!
//! Placeholder pages carry a `// TODO(W2-web-…)` marker naming the Wave 2 task that
//! replaces them; that task owns the file (and may add files next to it).

pub mod auth;
pub mod dashboard;
pub mod media;
pub mod not_found;
pub mod settings;
pub mod translations;

use leptos::prelude::*;

/// Stand-in body of a page that a Wave 2 task implements.
#[component]
pub fn Placeholder(
    title: &'static str,
    /// The Wave 2 task that fills the page.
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
