//! The toast area (renders [`crate::state::Notifications`]).

use crate::state::notifications::ToastKind;
use crate::state::use_notifications;
use leptos::prelude::*;

/// Fixed bottom-right stack of toasts.
#[component]
pub fn NotificationArea() -> impl IntoView {
    let notifications = use_notifications();
    view! {
        <div class="pointer-events-none fixed bottom-4 right-4 z-[60] flex flex-col gap-2" aria-live="polite">
            <For
                each=move || notifications.items().get()
                key=|toast| toast.id
                children=move |toast| {
                    let colour = match toast.kind {
                        ToastKind::Success => "border-green-500 bg-green-900/80 text-green-100",
                        ToastKind::Error => "border-red-500 bg-red-900/80 text-red-100",
                        ToastKind::Info => "border-accent bg-secondary text-secondary-content",
                    };
                    let id = toast.id;
                    view! {
                        <div
                            class=format!("pointer-events-auto max-w-sm cursor-pointer rounded-md border px-4 py-2 text-sm shadow-lg {colour}")
                            on:click=move |_| notifications.dismiss(id)
                        >
                            {toast.message}
                        </div>
                    }
                }
            />
        </div>
    }
}
