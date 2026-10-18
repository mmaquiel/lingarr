//! Login `/auth/login` (01 A2).

use crate::api;
use crate::components::{Button, Card, StatusMessage, TextInput};
use crate::state::{AuthState, use_app};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::NavigateOptions;
use leptos_router::hooks::use_navigate;

const DEFAULT_ERROR: &str = "Invalid username or password";

/// 01 A2: `POST /api/auth/login`, then the session counts as authenticated (G1). The error
/// is the server's `message`, or [`DEFAULT_ERROR`] when the response has none.
async fn sign_in(auth: AuthState, username: &str, password: &str) -> Result<(), String> {
    match api::auth::login(username, password).await {
        Ok(()) => {
            auth.set_authenticated();
            Ok(())
        }
        Err(e) if e.has_server_message() => Err(e.message().to_owned()),
        Err(_) => Err(DEFAULT_ERROR.to_owned()),
    }
}

#[component]
pub fn LoginPage() -> impl IntoView {
    let app = use_app();
    let navigate = use_navigate();
    // A visitor here has no session (or just logged out): check again on the next page.
    app.auth.reset();

    let username = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let error = RwSignal::new(String::new());
    let loading = RwSignal::new(false);

    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let (user, pass) = (username.get_untracked(), password.get_untracked());
        if user.is_empty() || pass.is_empty() {
            error.set("Please enter your username and password".to_owned());
            return;
        }
        loading.set(true);
        error.set(String::new());
        let navigate = navigate.clone();
        spawn_local(async move {
            match sign_in(app.auth, &user, &pass).await {
                Ok(()) => navigate(
                    "/",
                    NavigateOptions {
                        replace: true,
                        ..Default::default()
                    },
                ),
                Err(message) => error.set(message),
            }
            loading.set(false);
        });
    };

    view! {
        <div class="flex min-h-screen items-center justify-center px-4">
            <div class="w-full max-w-sm">
                <Card title="Sign in to Lingarr">
                    <form class="space-y-6" on:submit=submit>
                        <StatusMessage message=error />
                        <TextInput
                            id="username"
                            label="Username"
                            placeholder="Enter your username"
                            autocomplete="username"
                            value=username
                            on_change=move |(v, _): (String, bool)| username.set(v)
                        />
                        <TextInput
                            id="password"
                            label="Password"
                            placeholder="Enter your password"
                            autocomplete="current-password"
                            kind=crate::components::InputKind::Password
                            value=password
                            on_change=move |(v, _): (String, bool)| password.set(v)
                        />
                        <div class="flex justify-end">
                            <Button kind="submit" loading=loading>
                                {move || if loading.get() { "Signing in..." } else { "Sign In" }}
                            </Button>
                        </div>
                    </form>
                </Card>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::transport::fake;
    use crate::state::AppState;
    use serde_json::json;

    // 01 A2: success logs in and the G1 guard lets the dashboard through.
    #[test]
    fn login_success() {
        fake::respond(
            "POST api/auth/login",
            200,
            r#"{"message":"Login successful"}"#,
        );
        let app = AppState::for_tests();
        fake::block_on(sign_in(app.auth, "admin", "secret")).unwrap();
        let calls = fake::calls();
        assert_eq!(fake::lines(), ["POST api/auth/login"]);
        assert_eq!(
            calls[0].json(),
            json!({"username": "admin", "password": "secret"})
        );
        assert_eq!(app.auth.cached(), Some(true));
    }

    // 01 A2: failure shows `message`, or "Invalid username or password" without one; a 401
    // on the login page doesn't hard-navigate (G2).
    #[test]
    fn login_failure_messages() {
        fake::set_location("/auth/login");
        let app = AppState::for_tests();
        fake::respond(
            "POST api/auth/login",
            401,
            r#"{"message":"Account locked"}"#,
        );
        assert_eq!(
            fake::block_on(sign_in(app.auth, "admin", "x")),
            Err("Account locked".to_owned())
        );
        fake::respond("POST api/auth/login", 401, "");
        assert_eq!(
            fake::block_on(sign_in(app.auth, "admin", "x")),
            Err(DEFAULT_ERROR.to_owned())
        );
        assert_eq!(app.auth.cached(), None);
        assert!(fake::navigations().is_empty());
    }
}
