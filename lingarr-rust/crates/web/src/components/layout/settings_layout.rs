//! Settings sub-navigation (01 §Settings; 09 decision 11) and logout (01 A3).

use super::is_active;
use crate::api::{self, ApiResult};
use crate::base::href;
use crate::components::icons::{Icon, IconKind};
use crate::events::{EventStream, use_events};
use crate::state::keys::AUTH_ENABLED;
use crate::state::{AuthState, use_app};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::NavigateOptions;
use leptos_router::components::Outlet;
use leptos_router::hooks::{use_location, use_navigate};

/// Settings pages in sidebar order: (label, icon, app path). "Mapping" follows
/// "Integrations" (09 decision 11); Telemetry is removed (01 intro).
pub const SETTINGS_NAV: [(&str, IconKind, &str); 8] = [
    (
        "Integrations",
        IconKind::Integration,
        "/settings/integration",
    ),
    ("Mapping", IconKind::Folder, "/settings/mapping"),
    ("Authentication", IconKind::Key, "/settings/authentication"),
    ("Services", IconKind::Services, "/settings/services"),
    ("Subtitle", IconKind::Subtitle, "/settings/subtitle"),
    ("Automation", IconKind::Automation, "/settings/automation"),
    ("Tasks", IconKind::Tasks, "/settings/tasks"),
    ("Logs", IconKind::Logs, "/settings/logs"),
];

/// 01 A3: `POST /api/auth/logout`, then close the event stream (cancelling a pending
/// retry) and forget the G1 answer, so the next protected route checks again.
async fn log_out(auth: AuthState, events: EventStream) -> ApiResult<()> {
    api::auth::logout().await?;
    events.disconnect();
    auth.reset();
    Ok(())
}

#[component]
pub fn SettingsLayout() -> impl IntoView {
    let app = use_app();
    let events = use_events();
    let location = use_location();
    let navigate = use_navigate();

    // 01 A3: logout, then the login page.
    let logout = move |_| {
        let navigate = navigate.clone();
        spawn_local(async move {
            match log_out(app.auth, events).await {
                Ok(()) => navigate("/auth/login", NavigateOptions::default()),
                Err(e) => app
                    .notifications
                    .error(format!("Logout failed: {}", e.message())),
            }
        });
    };

    let items = SETTINGS_NAV
        .iter()
        .map(|&(label, icon, path)| {
            let active = move || is_active(&location.pathname.get(), path);
            view! {
                <li>
                    <a
                        href=href(path)
                        title=label
                        aria-label=label
                        aria-current=move || active().then_some("page")
                        class=move || format!(
                            "flex w-full items-center justify-center hover:brightness-150 md:justify-start {}",
                            if active() { "brightness-150 font-semibold" } else { "" }
                        )
                    >
                        <Icon kind=icon class="h-4 w-4 md:mr-3" />
                        <span class="hidden text-sm md:inline-block">{label}</span>
                    </a>
                </li>
            }
        })
        .collect_view();

    view! {
        <div class="grid min-h-full grid-cols-[auto_1fr]">
            <aside class="w-[3.175rem] shrink-0 bg-secondary text-secondary-content md:w-44">
                <nav class="flex h-full flex-col pt-4 md:pl-4 md:pt-8">
                    <ul class="flex flex-col space-y-4">
                        {items}
                        {move || app.settings.is_true(AUTH_ENABLED).then(|| view! {
                            <li>
                                <button
                                    type="button"
                                    class="flex w-full items-center justify-center opacity-60 hover:opacity-100 md:justify-start"
                                    title="Logout"
                                    on:click=logout.clone()
                                >
                                    <Icon kind=IconKind::Logout class="h-4 w-4 md:mr-3" />
                                    <span class="hidden text-sm md:inline-block">"Logout"</span>
                                </button>
                            </li>
                        })}
                    </ul>
                </nav>
            </aside>
            <div class="min-w-0 p-4 md:p-6">
                <Outlet />
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::transport::fake;
    use crate::events::{is_current, next_generation};
    use crate::state::AppState;

    // 01 A3: logout calls the API, then closes the stream so a retry pending from before
    // can't reopen it, and the guard checks again.
    #[test]
    fn logout_closes_stream_and_resets_guard() {
        fake::respond("POST api/auth/logout", 200, "");
        let app = AppState::for_tests();
        let events = EventStream::new();
        app.auth.set_authenticated();
        let connection = next_generation();
        fake::block_on(log_out(app.auth, events)).unwrap();
        assert_eq!(fake::lines(), ["POST api/auth/logout"]);
        assert_eq!(app.auth.cached(), None);
        assert!(!is_current(connection));
    }

    // 01 A3: a failed logout keeps the session and the stream.
    #[test]
    fn failed_logout_keeps_session() {
        fake::set_location("/settings/authentication");
        fake::respond("POST api/auth/logout", 500, r#"{"message":"boom"}"#);
        let app = AppState::for_tests();
        let events = EventStream::new();
        app.auth.set_authenticated();
        let connection = next_generation();
        let error = fake::block_on(log_out(app.auth, events)).unwrap_err();
        assert_eq!(error.message(), "boom");
        assert_eq!(app.auth.cached(), Some(true));
        assert!(is_current(connection));
    }
}
