//! Header: mobile menu button and the theme switcher (01 G6).

use crate::components::icons::{Icon, IconKind};
use crate::state::keys::THEME;
use crate::state::theme::{THEMES, label};
use crate::state::use_app;
use leptos::prelude::*;
use leptos::task::spawn_local;

#[component]
pub fn Header() -> impl IntoView {
    let app = use_app();
    let menu_open = RwSignal::new(false);

    let choose = move |theme: &'static str| {
        menu_open.set(false);
        app.theme.apply(theme);
        spawn_local(async move {
            if let Err(e) = app.settings.set(THEME, theme).await {
                app.notifications.error(e.message());
            }
        });
    };

    let options = THEMES
        .iter()
        .map(|&theme| {
            let current = move || app.theme.current() == theme;
            view! {
                <button
                    type="button"
                    role="menuitemradio"
                    aria-checked=move || current().to_string()
                    class="flex w-full items-center justify-between px-4 py-2 text-left text-sm hover:bg-accent/30"
                    on:click=move |_| choose(theme)
                >
                    {label(theme)}
                    {move || current().then(|| view! { <Icon kind=IconKind::Check /> })}
                </button>
            }
        })
        .collect_view();

    view! {
        <header class="bg-secondary px-4 py-2 text-secondary-content shadow-lg sm:px-6 lg:px-8">
            <div class="flex w-full items-center justify-between md:justify-end">
                <button
                    type="button"
                    class="md:hidden"
                    title="Open menu"
                    on:click=move |_| app.sidebar_open.update(|o| *o = !*o)
                >
                    <Icon kind=IconKind::Menu class="h-5 w-5" />
                </button>
                <div class="relative">
                    <button
                        type="button"
                        class="flex items-center p-1"
                        title="Theme"
                        aria-haspopup="menu"
                        aria-expanded=move || menu_open.get().to_string()
                        on:click=move |_| menu_open.update(|o| *o = !*o)
                    >
                        <Icon kind=IconKind::Theme class="h-5 w-5" />
                    </button>
                    <div
                        class=move || format!(
                            "absolute right-0 z-30 mt-2 max-h-96 w-56 overflow-y-auto rounded-md border \
                             border-accent bg-secondary py-1 shadow-lg {}",
                            if menu_open.get() { "" } else { "hidden" }
                        )
                        role="menu"
                    >
                        {options}
                    </div>
                </div>
            </div>
        </header>
    }
}
