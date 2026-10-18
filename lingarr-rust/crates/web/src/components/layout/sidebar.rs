//! Sidebar (01 G5): navigation, active-translations badge, poster, version badge.

use super::is_active;
use crate::base::href;
use crate::components::icons::{Icon, IconKind};
use crate::components::ui::{Badge, BadgeVariant};
use crate::state::use_app;
use crate::state::version::VersionBadge;
use leptos::prelude::*;
use leptos_router::hooks::use_location;

struct NavItem {
    label: &'static str,
    icon: IconKind,
    /// Link target (app path).
    target: &'static str,
    /// Highlighted for this path and below.
    section: &'static str,
}

const NAV: [NavItem; 5] = [
    NavItem {
        label: "Dashboard",
        icon: IconKind::Home,
        target: "/",
        section: "/",
    },
    NavItem {
        label: "Movies",
        icon: IconKind::Movie,
        target: "/movies",
        section: "/movies",
    },
    NavItem {
        label: "TV Shows",
        icon: IconKind::Show,
        target: "/shows",
        section: "/shows",
    },
    NavItem {
        label: "Translations",
        icon: IconKind::Language,
        target: "/translations",
        section: "/translations",
    },
    NavItem {
        label: "Settings",
        icon: IconKind::Settings,
        target: "/settings/integration",
        section: "/settings",
    },
];

#[component]
pub fn Sidebar() -> impl IntoView {
    let app = use_app();
    let location = use_location();
    let open = app.sidebar_open;

    let items = NAV
        .iter()
        .map(|item| {
            let section = item.section;
            let is_translations = item.target == "/translations";
            let active = move || is_active(&location.pathname.get(), section);
            view! {
                <li>
                    <a
                        href=href(item.target)
                        class=move || format!(
                            "flex w-full items-center hover:brightness-150 {}",
                            if active() { "brightness-150 font-semibold" } else { "" }
                        )
                        aria-current=move || active().then_some("page")
                        on:click=move |_| open.set(false)
                    >
                        <Icon kind=item.icon class="mr-2 h-4 w-4" />
                        <span class="relative">
                            {item.label}
                            {is_translations.then(|| view! {
                                {move || {
                                    let count = app.translations.count();
                                    (count > 0).then(|| view! {
                                        <span class="absolute -right-5 -top-1 inline-flex items-center justify-center \
                                                     rounded-full bg-accent px-1.5 py-0.5 text-xs font-bold leading-none \
                                                     text-accent-content">
                                            {count}
                                        </span>
                                    })
                                }}
                            })}
                        </span>
                    </a>
                </li>
            }
        })
        .collect_view();

    let version_badge = move || {
        app.version.badge().map(|badge| {
            let variant = match badge {
                VersionBadge::Development => BadgeVariant::Warning,
                VersionBadge::Update(_) => BadgeVariant::Success,
                VersionBadge::Current(_) => BadgeVariant::Neutral,
            };
            view! { <Badge variant=variant>{badge.text()}</Badge> }
        })
    };

    view! {
        <div class="relative">
            // Backdrop (mobile)
            {move || open.get().then(|| view! {
                <div class="fixed inset-0 z-40 bg-black/50 md:hidden" on:click=move |_| open.set(false)></div>
            })}
            <aside class=move || format!(
                "fixed left-0 top-0 z-50 flex h-full w-64 flex-col overflow-hidden border-r border-accent \
                 bg-secondary text-secondary-content transition-transform duration-300 md:sticky md:h-screen {}",
                if open.get() { "translate-x-0" } else { "-translate-x-full md:translate-x-0" }
            )>
                <button
                    type="button"
                    class="absolute right-1 top-1 md:hidden"
                    title="Close menu"
                    on:click=move |_| open.set(false)
                >
                    <Icon kind=IconKind::Close class="h-6 w-6" />
                </button>
                <div class="flex h-16 items-center justify-center">
                    <h1 class="text-xl font-bold">"Lingarr"</h1>
                </div>
                <nav class="grow overflow-y-auto p-6">
                    <ul class="space-y-4">{items}</ul>
                </nav>
                <div class="pointer-events-none relative h-64 w-full">
                    {move || app.poster.get().map(|src| view! {
                        <img src=src class="mask-gradient h-full w-full object-cover" alt="poster" />
                    })}
                    <div class="absolute bottom-0 right-0 flex w-full justify-center p-4">
                        {version_badge}
                    </div>
                </div>
            </aside>
        </div>
    }
}
