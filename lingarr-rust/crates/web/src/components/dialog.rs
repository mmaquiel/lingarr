//! Modal and confirm dialog.

use super::icons::{Icon, IconKind};
use super::ui::{Button, ButtonVariant};
use leptos::prelude::*;

/// A modal over the page, shown while `open` is true. Clicking the backdrop or the close
/// button closes it.
#[component]
pub fn Modal(
    open: RwSignal<bool>,
    #[prop(optional, into)] title: Option<String>,
    children: ChildrenFn,
) -> impl IntoView {
    let title = StoredValue::new(title);
    view! {
        <Show when=move || open.get()>
            <div
                class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
                on:click=move |_| open.set(false)
            >
                <div
                    class="max-h-[90vh] w-full max-w-2xl overflow-y-auto rounded-lg border border-accent \
                           bg-secondary p-6 text-secondary-content shadow-xl"
                    role="dialog"
                    aria-modal="true"
                    on:click=|ev| ev.stop_propagation()
                >
                    <div class="mb-4 flex items-start justify-between gap-4">
                        <h2 class="text-lg font-semibold">{title.get_value()}</h2>
                        <button type="button" title="Close" on:click=move |_| open.set(false)>
                            <Icon kind=IconKind::Close class="h-5 w-5" />
                        </button>
                    </div>
                    {children()}
                </div>
            </div>
        </Show>
    }
}

/// A yes/no dialog. `on_confirm` runs when confirmed; the dialog closes either way.
#[component]
pub fn ConfirmDialog(
    open: RwSignal<bool>,
    #[prop(into)] title: String,
    #[prop(into)] message: Signal<String>,
    #[prop(into)] on_confirm: Callback<()>,
    #[prop(default = "Confirm")] confirm_label: &'static str,
    #[prop(default = "Cancel")] cancel_label: &'static str,
    /// Red confirm button (deletions).
    #[prop(optional)]
    danger: bool,
) -> impl IntoView {
    let variant = if danger {
        ButtonVariant::Danger
    } else {
        ButtonVariant::Accent
    };
    view! {
        <Modal open=open title=title>
            <p class="mb-6">{move || message.get()}</p>
            <div class="flex justify-end gap-2">
                <Button variant=ButtonVariant::Primary on_click=move |_| open.set(false)>
                    {cancel_label}
                </Button>
                <Button
                    variant=variant
                    on_click=move |_| {
                        open.set(false);
                        on_confirm.run(());
                    }
                >
                    {confirm_label}
                </Button>
            </div>
        </Modal>
    }
}
