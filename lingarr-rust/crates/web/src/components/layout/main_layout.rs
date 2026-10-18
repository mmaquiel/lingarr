//! The main layout (01 G3): loads settings, version and active translations, opens the
//! shared event stream, and frames every authenticated page.

use super::header::Header;
use super::sidebar::Sidebar;
use crate::components::notifications::NotificationArea;
use crate::events::use_events;
use crate::state::use_app;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::Outlet;
use lingarr_types::events::{Event, Topic};

#[component]
pub fn MainLayout() -> impl IntoView {
    let app = use_app();
    let events = use_events();

    // 01 G3: both bulk setting loads (+ theme), version, active translations.
    spawn_local(async move {
        if let Err(e) = app.settings.load().await {
            app.notifications
                .error(format!("Failed to load settings: {}", e.message()));
        }
    });
    spawn_local(async move { app.version.load().await });
    spawn_local(async move { app.translations.load().await });

    // 01 G4 and 03 §ActiveTranslations.
    events.subscribe(
        &[Topic::SettingUpdates, Topic::TranslationRequests],
        move |event| match event {
            Event::SettingUpdate(s) => app.settings.apply_update(&s.key, &s.value),
            Event::ActiveTranslations(list) => app.translations.set(list.clone()),
            _ => {}
        },
    );
    // 01 G3: reload on every reconnect (no replay, 03 §Reconnect).
    events.on_reconnect(move || spawn_local(async move { app.translations.load().await }));
    events.connect();

    view! {
        <div class="flex min-h-screen bg-primary text-primary-content">
            <Sidebar />
            <div class="flex min-w-0 flex-1 flex-col">
                <Header />
                <main class="flex-1">
                    <Outlet />
                </main>
            </div>
            <NotificationArea />
        </div>
    }
}
