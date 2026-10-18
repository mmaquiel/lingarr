//! Route table (every page of 01) and the G1 guard.
//!
//! Paths here are app paths; the router base is the `<base href>` path (10 §2), so the
//! same table works at `/` and under `BASE_PATH`.

use crate::components::layout::{AuthLayout, MainLayout, SettingsLayout};
use crate::components::ui::Loading;
use crate::events::provide_events;
use crate::pages::auth::{LoginPage, OnboardingPage};
use crate::pages::dashboard::DashboardPage;
use crate::pages::media::{MoviesPage, ShowsPage};
use crate::pages::not_found::NotFoundPage;
use crate::pages::settings::{
    AuthenticationPage, AutomationPage, IntegrationPage, LogsPage, MappingPage,
    RequestTemplatePage, ServicesPage, SubtitlePage, TasksPage,
};
use crate::pages::translations::{TranslationDetailPage, TranslationsPage};
use crate::state::provide_state;
use leptos::prelude::*;
use leptos_router::components::{
    ParentRoute, ProtectedParentRoute, Redirect, Route, Router, Routes,
};
use leptos_router::path;

/// The app root: provides state and the event stream, then routes.
#[component]
pub fn App() -> impl IntoView {
    let state = provide_state();
    provide_events();
    let auth = state.auth;

    view! {
        <Router base=crate::base::base_path()>
            <Routes fallback=NotFoundPage>
                // Anonymous pages (01 A1, A2).
                <ParentRoute path=path!("/auth") view=AuthLayout>
                    <Route path=path!("/onboarding") view=OnboardingPage />
                    <Route path=path!("/login") view=LoginPage />
                </ParentRoute>
                // Everything else requires auth (01 G1).
                <ProtectedParentRoute
                    path=path!("")
                    view=MainLayout
                    condition=move || auth.condition()
                    redirect_path=move || auth.redirect_path()
                    fallback=|| view! { <Loading /> }
                >
                    <Route path=path!("") view=DashboardPage />
                    <Route path=path!("/movies") view=MoviesPage />
                    <Route path=path!("/shows") view=ShowsPage />
                    <Route path=path!("/translations") view=TranslationsPage />
                    <Route path=path!("/translations/:id") view=TranslationDetailPage />
                    <ParentRoute path=path!("/settings") view=SettingsLayout>
                        <Route
                            path=path!("")
                            view=|| view! { <Redirect path="/settings/integration" /> }
                        />
                        <Route path=path!("/integration") view=IntegrationPage />
                        <Route path=path!("/mapping") view=MappingPage />
                        <Route path=path!("/authentication") view=AuthenticationPage />
                        <Route path=path!("/services") view=ServicesPage />
                        <Route path=path!("/request-template/:service") view=RequestTemplatePage />
                        <Route path=path!("/subtitle") view=SubtitlePage />
                        <Route path=path!("/automation") view=AutomationPage />
                        <Route path=path!("/tasks") view=TasksPage />
                        <Route path=path!("/logs") view=LogsPage />
                    </ParentRoute>
                </ProtectedParentRoute>
            </Routes>
        </Router>
    }
}
