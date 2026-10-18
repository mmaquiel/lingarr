//! The main layout (01 G3): loads settings, version and active translations, opens the
//! shared event stream, and frames every authenticated page.

use super::header::Header;
use super::sidebar::Sidebar;
use crate::components::notifications::NotificationArea;
use crate::events::use_events;
use crate::state::{AppState, use_app};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::Outlet;
use lingarr_types::events::{Event, Topic};

/// 01 G4 and 03 §ActiveTranslations: a `SettingUpdate` overwrites the local setting; an
/// `ActiveTranslations` list replaces the sidebar's.
fn apply_event(app: AppState, event: &Event) {
    match event {
        Event::SettingUpdate(s) => app.settings.apply_update(&s.key, &s.value),
        Event::ActiveTranslations(list) => app.translations.set(list.clone()),
        _ => {}
    }
}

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

    events.subscribe(
        &[Topic::SettingUpdates, Topic::TranslationRequests],
        move |event| apply_event(app, event),
    );
    // 01 G3: reload on every open, the first included (no replay, 03 §Reconnect).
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::decode;

    // 01 G4: a `SettingUpdate` event overwrites the local setting, so e.g.
    // `radarr_settings_completed` flips live.
    #[test]
    fn setting_update_overwrites_local_value() {
        let app = AppState::for_tests();
        app.settings.store("radarr_settings_completed", "false");
        let event = decode(
            "SettingUpdate",
            r#"{"key":"radarr_settings_completed","value":"true"}"#,
        )
        .unwrap();
        apply_event(app, &event);
        assert!(app.settings.is_true("radarr_settings_completed"));
    }

    // 01 G3 / 03 §ActiveTranslations: the event replaces the sidebar list.
    #[test]
    fn active_translations_event_replaces_list() {
        let app = AppState::for_tests();
        let event = decode(
            "ActiveTranslations",
            r#"[{"mediaId":1,"mediaType":"Movie","status":"InProgress"}]"#,
        )
        .unwrap();
        apply_event(app, &event);
        assert_eq!(app.translations.count(), 1);
        apply_event(app, &decode("ActiveTranslations", "[]").unwrap());
        assert_eq!(app.translations.count(), 0);
    }
}
