//! First-run onboarding `/auth/onboarding` (01 A1; telemetry step removed).

use super::{MIN_PASSWORD, MIN_USERNAME, new_account_valid};
use crate::api::{self, ApiResult};
use crate::components::{Button, ButtonVariant, Card, InputKind, StatusMessage, TextInput, Toggle};
use crate::state::{Settings, use_app};
use crate::validation::Validator;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::NavigateOptions;
use leptos_router::hooks::use_navigate;

/// Onboarding steps (01 A1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Authentication on/off.
    Choose,
    /// First user (only when authentication is on).
    Account,
    /// Summary and "Go to Dashboard".
    Final,
}

/// The step sequence for the chosen authentication mode.
pub fn steps(enable_auth: bool) -> Vec<Step> {
    if enable_auth {
        vec![Step::Choose, Step::Account, Step::Final]
    } else {
        vec![Step::Choose, Step::Final]
    }
}

/// The completion calls of 01 A1, in order: signup (auth on), API key, onboarding, then
/// reload settings (a failed reload doesn't fail onboarding; the main layout loads them
/// again on mount).
async fn complete(
    settings: Settings,
    enable_auth: bool,
    username: &str,
    password: &str,
) -> ApiResult<()> {
    if enable_auth {
        api::auth::signup(username, password).await?;
    }
    api::auth::generate_api_key().await?;
    api::auth::complete_onboarding(enable_auth).await?;
    let _ = settings.load().await;
    Ok(())
}

#[component]
pub fn OnboardingPage() -> impl IntoView {
    let app = use_app();
    let navigate = use_navigate();
    app.auth.reset();

    let enable_auth = RwSignal::new(false);
    let step_index = RwSignal::new(0usize);
    let username = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let confirm = RwSignal::new(String::new());
    let error = RwSignal::new(String::new());
    let loading = RwSignal::new(false);

    let step_list = Memo::new(move |_| steps(enable_auth.get()));
    let step = move || step_list.with(|s| s[step_index.get().min(s.len() - 1)]);
    let can_proceed = move || {
        step() != Step::Account
            || new_account_valid(&username.get(), &password.get(), &confirm.get())
    };

    let next = move |_| {
        if !can_proceed() {
            error.set("Please fill in all required fields correctly".to_owned());
            return;
        }
        error.set(String::new());
        step_index.update(|i| *i += 1);
    };
    let back = move |_| {
        error.set(String::new());
        step_index.update(|i| *i = i.saturating_sub(1));
    };
    let finish = move |_| {
        loading.set(true);
        error.set(String::new());
        let navigate = navigate.clone();
        spawn_local(async move {
            let auth = enable_auth.get_untracked();
            let result = complete(
                app.settings,
                auth,
                &username.get_untracked(),
                &password.get_untracked(),
            )
            .await;
            match result {
                Ok(()) => {
                    app.auth.set_authenticated();
                    navigate(
                        "/",
                        NavigateOptions {
                            replace: true,
                            ..Default::default()
                        },
                    );
                }
                Err(e) => error.set(e.message().to_owned()),
            }
            loading.set(false);
        });
    };

    let step_view = move || {
        match step() {
        Step::Choose => view! {
            <div class="space-y-4">
                <h3 class="text-lg font-semibold">"Authentication"</h3>
                <p class="text-sm">
                    "Require a username and password to use Lingarr. You can change this later \
                     in Settings → Authentication."
                </p>
                <Toggle
                    checked=enable_auth
                    on_change=move |on: bool| enable_auth.set(on)
                    label=Signal::derive(move || {
                        if enable_auth.get() { "Authentication enabled" } else { "Authentication disabled" }
                            .to_owned()
                    })
                />
                {move || (!enable_auth.get()).then(|| view! {
                    <p class="rounded-md border border-amber-500/50 bg-amber-900/20 p-3 text-sm text-amber-300">
                        "Without authentication anyone who can reach Lingarr can use it and change its \
                         settings. Only disable it on a trusted network."
                    </p>
                })}
            </div>
        }
        .into_any(),
        Step::Account => view! {
            <div class="space-y-4">
                <h3 class="text-lg font-semibold">"Create your account"</h3>
                <TextInput
                    id="onboarding-username"
                    label="Username"
                    autocomplete="username"
                    validator=Validator::min_length(MIN_USERNAME)
                    error_message="Username must be at least 2 characters long"
                    value=username
                    on_change=move |(v, _): (String, bool)| username.set(v)
                />
                <TextInput
                    id="onboarding-password"
                    label="Password"
                    kind=InputKind::Password
                    autocomplete="new-password"
                    validator=Validator::min_length(MIN_PASSWORD)
                    error_message="Password must be at least 4 characters long"
                    value=password
                    on_change=move |(v, _): (String, bool)| password.set(v)
                />
                <TextInput
                    id="onboarding-confirm"
                    label="Confirm password"
                    kind=InputKind::Password
                    autocomplete="new-password"
                    value=confirm
                    on_change=move |(v, _): (String, bool)| confirm.set(v)
                />
                {move || (!confirm.get().is_empty() && confirm.get() != password.get()).then(|| view! {
                    <p class="text-sm text-red-500">"Passwords do not match"</p>
                })}
            </div>
        }
        .into_any(),
        Step::Final => view! {
            <div class="space-y-3">
                <h3 class="text-lg font-semibold">"All set"</h3>
                <ul class="list-inside list-disc text-sm">
                    <li>
                        {move || if enable_auth.get() {
                            format!("Authentication is enabled; you will sign in as \u{201c}{}\u{201d}.", username.get())
                        } else {
                            "Authentication is disabled.".to_owned()
                        }}
                    </li>
                    <li>"An API key is generated for external tools (Settings → Authentication)."</li>
                </ul>
            </div>
        }
        .into_any(),
    }
    };

    view! {
        <div class="flex min-h-screen items-center justify-center px-4">
            <div class="w-full max-w-3xl">
                <Card title="Welcome to Lingarr" description="Let's set up your authentication preferences">
                    <div class="space-y-6">
                        <StatusMessage message=error />
                        <p class="text-xs uppercase tracking-wide opacity-60">
                            {move || format!("Step {} of {}", step_index.get() + 1, step_list.with(Vec::len))}
                        </p>
                        {step_view}
                        <div class=move || format!(
                            "flex items-center {}",
                            if step() == Step::Choose { "justify-end" } else { "justify-between" }
                        )>
                            {move || (step() != Step::Choose).then(|| view! {
                                <Button variant=ButtonVariant::Primary disabled=loading on_click=back>
                                    "Back"
                                </Button>
                            })}
                            {move || if step() == Step::Final {
                                view! {
                                    <Button loading=loading on_click=finish.clone()>
                                        {move || if loading.get() { "Completing..." } else { "Go to Dashboard" }}
                                    </Button>
                                }
                                .into_any()
                            } else {
                                view! {
                                    <Button disabled=Signal::derive(move || !can_proceed()) on_click=next>
                                        "Continue"
                                    </Button>
                                }
                                .into_any()
                            }}
                        </div>
                    </div>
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

    // 01 A1: choose → (user, only if auth on) → final; telemetry step removed.
    #[test]
    fn step_sequence() {
        assert_eq!(steps(false), [Step::Choose, Step::Final]);
        assert_eq!(steps(true), [Step::Choose, Step::Account, Step::Final]);
    }

    fn respond_completion() {
        fake::respond("POST api/auth/signup", 200, "");
        fake::respond("POST api/auth/apikey/generate", 200, r#"{"apiKey":"k1"}"#);
        fake::respond("POST api/auth/onboarding", 200, "");
        fake::respond("POST api/setting/multiple/get", 200, "{}");
        fake::respond("POST api/setting/multiple/encrypted/get", 200, "{}");
    }

    // 01 A1 completion with auth on: signup → apikey/generate → onboarding {"true"} →
    // reload settings, in that order.
    #[test]
    fn completion_order_with_auth() {
        respond_completion();
        let app = AppState::for_tests();
        fake::block_on(complete(app.settings, true, "admin", "secret")).unwrap();
        assert_eq!(
            fake::lines(),
            [
                "POST api/auth/signup",
                "POST api/auth/apikey/generate",
                "POST api/auth/onboarding",
                "POST api/setting/multiple/get",
                "POST api/setting/multiple/encrypted/get",
            ]
        );
        let calls = fake::calls();
        assert_eq!(
            calls[0].json(),
            json!({"username": "admin", "password": "secret"})
        );
        assert_eq!(calls[2].json(), json!({"enableUserAuth": "true"}));
        assert!(app.settings.loaded().get_untracked());
    }

    // 01 A1 completion with auth off: no signup; onboarding {"false"}.
    #[test]
    fn completion_order_without_auth() {
        respond_completion();
        let app = AppState::for_tests();
        fake::block_on(complete(app.settings, false, "", "")).unwrap();
        let lines = fake::lines();
        assert_eq!(lines[0], "POST api/auth/apikey/generate");
        assert_eq!(lines[1], "POST api/auth/onboarding");
        assert_eq!(fake::calls()[1].json(), json!({"enableUserAuth": "false"}));
    }

    // 01 A1: a failing step stops the sequence and its `message` is shown.
    #[test]
    fn completion_stops_on_error() {
        fake::set_location("/auth/onboarding");
        fake::respond(
            "POST api/auth/signup",
            400,
            r#"{"message":"Username already exists"}"#,
        );
        let app = AppState::for_tests();
        let error = fake::block_on(complete(app.settings, true, "admin", "secret")).unwrap_err();
        assert_eq!(error.message(), "Username already exists");
        assert_eq!(fake::lines(), ["POST api/auth/signup"]);
    }
}
