//! Settings → Authentication `/settings/authentication` (01 A4, A5, A6).

use crate::api::{self, ApiResult};
use crate::base::base_uri;
use crate::components::{
    Button, ButtonVariant, Card, ConfirmDialog, InputKind, Loading, StatusKind, StatusMessage,
    Table, TextInput, Toggle,
};
use crate::pages::auth::{MIN_PASSWORD, MIN_USERNAME};
use crate::state::keys::{API_KEY, AUTH_ENABLED};
use crate::state::notifications::TOAST_DURATION;
use crate::state::{Settings, use_app};
use crate::validation::Validator;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lingarr_types::auth::UserResponse;

/// A4 refusal text.
const NO_USERS: &str =
    "There are currently no users. Create a user before enabling authentication.";

#[component]
pub fn AuthenticationPage() -> impl IntoView {
    view! {
        <div class="flex flex-col gap-6">
            <AuthenticationToggle />
            <UserManagement />
            <ApiKeyCard />
        </div>
    }
}

/// 01 A4: enabling first calls `GET /api/auth/users/any` and refuses without users;
/// otherwise (and always when disabling) `auth_enabled` is saved.
async fn set_auth_enabled(settings: Settings, enable: bool) -> Result<(), String> {
    if enable {
        match api::auth::any_users().await {
            Ok(true) => {}
            Ok(false) => return Err(NO_USERS.to_owned()),
            Err(_) => return Err("Failed to verify users. Please try again.".to_owned()),
        }
    }
    settings
        .set(AUTH_ENABLED, &enable.to_string())
        .await
        .map_err(|e| e.message().to_owned())
}

/// 01 A6: `POST /api/auth/apikey/generate`, then the key is saved as the encrypted
/// `api_key` setting.
async fn regenerate_api_key(settings: Settings) -> ApiResult<()> {
    let key = api::auth::generate_api_key().await?;
    settings.set_encrypted(API_KEY, &key).await
}

/// 01 A4: enabling needs at least one user (`GET /api/auth/users/any`).
#[component]
fn AuthenticationToggle() -> impl IntoView {
    let app = use_app();
    let settings = app.settings;
    let error = RwSignal::new(String::new());

    let on_change = move |enable: bool| {
        error.set(String::new());
        spawn_local(async move {
            match set_auth_enabled(settings, enable).await {
                Ok(()) => app.notifications.saved(),
                Err(message) => error.set(message),
            }
        });
    };

    view! {
        <Card title="Authentication Settings">
            <div class="flex flex-col gap-4">
                <StatusMessage message=error />
                <div class="flex items-center gap-3">
                    <span>"Authentication enabled:"</span>
                    <Toggle
                        checked=Signal::derive(move || settings.is_true(AUTH_ENABLED))
                        on_change=on_change
                        label=Signal::derive(move || {
                            if settings.is_true(AUTH_ENABLED) { "Enabled" } else { "Disabled" }.to_owned()
                        })
                    />
                </div>
                {move || (!settings.is_true(AUTH_ENABLED)).then(|| view! {
                    <p class="text-sm opacity-70">
                        "Note: at least one user must exist before authentication can be enabled."
                    </p>
                })}
            </div>
        </Card>
    }
}

/// Which row is being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Editing {
    New,
    User(i32),
}

/// 01 A5 save rule: username ≥2; a new user needs a password ≥4 with matching confirmation;
/// an existing user keeps the password when both fields are empty.
pub fn can_save_user(creating: bool, username: &str, password: &str, confirm: &str) -> bool {
    if username.chars().count() < MIN_USERNAME {
        return false;
    }
    if !creating && password.is_empty() && confirm.is_empty() {
        return true;
    }
    password.chars().count() >= MIN_PASSWORD && password == confirm
}

/// `lastLoginAt` or "Never" (01 A5). Shown in UTC: the web crate has no time-zone source.
fn last_login(user: &UserResponse) -> String {
    user.last_login_at.map_or_else(
        || "Never".to_owned(),
        |t| t.format("%Y-%m-%d %H:%M UTC").to_string(),
    )
}

/// 01 A5: list, create, edit, delete (with confirm; hidden for the last user).
#[component]
fn UserManagement() -> impl IntoView {
    let users = RwSignal::new(Vec::<UserResponse>::new());
    let loading = RwSignal::new(true);
    let saving = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let success = RwSignal::new(String::new());
    let editing = RwSignal::new(None::<Editing>);
    let edit_username = RwSignal::new(String::new());
    let edit_password = RwSignal::new(String::new());
    let edit_confirm = RwSignal::new(String::new());
    let confirm_open = RwSignal::new(false);
    let to_delete = RwSignal::new(None::<UserResponse>);

    let reload = move || {
        spawn_local(async move {
            loading.set(true);
            match api::auth::users().await {
                Ok(list) => users.set(list),
                Err(e) => error.set(e.message().to_owned()),
            }
            loading.set(false);
        });
    };
    reload();

    let flash_success = move |message: &str| {
        success.set(message.to_owned());
        set_timeout(move || success.set(String::new()), TOAST_DURATION);
    };
    let start_edit = move |target: Editing, username: String| {
        error.set(String::new());
        editing.set(Some(target));
        edit_username.set(username);
        edit_password.set(String::new());
        edit_confirm.set(String::new());
    };
    let cancel = move || {
        editing.set(None);
        edit_username.set(String::new());
        edit_password.set(String::new());
        edit_confirm.set(String::new());
        error.set(String::new());
    };
    let can_save = Signal::derive(move || {
        editing.get().is_some_and(|e| {
            can_save_user(
                e == Editing::New,
                &edit_username.get(),
                &edit_password.get(),
                &edit_confirm.get(),
            )
        })
    });
    let save = move || {
        let Some(target) = editing.get_untracked() else {
            return;
        };
        if !can_save.get_untracked() {
            return;
        }
        let (name, pass) = (edit_username.get_untracked(), edit_password.get_untracked());
        saving.set(true);
        error.set(String::new());
        spawn_local(async move {
            let result = match target {
                Editing::New => api::auth::signup(&name, &pass)
                    .await
                    .map(|()| "User created successfully"),
                Editing::User(id) => api::auth::update_user(id, &name, &pass)
                    .await
                    .map(|_| "User updated successfully"),
            };
            match result {
                Ok(message) => {
                    flash_success(message);
                    cancel();
                    reload();
                }
                Err(e) => error.set(e.message().to_owned()),
            }
            saving.set(false);
        });
    };
    let delete = move || {
        let Some(user) = to_delete.get_untracked() else {
            return;
        };
        error.set(String::new());
        spawn_local(async move {
            match api::auth::delete_user(user.id).await {
                Ok(_) => {
                    flash_success("User deleted successfully");
                    reload();
                }
                Err(e) => error.set(e.message().to_owned()),
            }
            to_delete.set(None);
        });
    };

    // The username/password editor shown below the edited (or new) row.
    let editor = move |creating: bool| {
        let (pass_label, confirm_label, placeholder) = if creating {
            (
                "Password (required)",
                "Confirm Password (required)",
                "Enter password",
            )
        } else {
            (
                "New Password (optional)",
                "Confirm New Password (optional)",
                "Leave blank to keep current password",
            )
        };
        view! {
            <tr class="bg-accent/5">
                <td colspan="3">
                    <div class="grid gap-3 md:grid-cols-3">
                        <TextInput
                            id="user-username"
                            label="Username"
                            validator=Validator::min_length(MIN_USERNAME)
                            error_message="Username must be at least 2 characters long"
                            value=edit_username
                            on_change=move |(v, _): (String, bool)| edit_username.set(v)
                        />
                        <TextInput
                            id="user-password"
                            label=pass_label
                            placeholder=placeholder
                            kind=InputKind::Password
                            autocomplete="new-password"
                            value=edit_password
                            on_change=move |(v, _): (String, bool)| edit_password.set(v)
                        />
                        <TextInput
                            id="user-confirm"
                            label=confirm_label
                            kind=InputKind::Password
                            autocomplete="new-password"
                            value=edit_confirm
                            on_change=move |(v, _): (String, bool)| edit_confirm.set(v)
                        />
                    </div>
                    <p class="mt-2 text-xs opacity-70">
                        "Username at least 2 characters; password at least 4 characters and both password fields must match."
                    </p>
                    <div class="mt-3 flex justify-end gap-2">
                        <Button variant=ButtonVariant::Primary small=true disabled=saving on_click=move |_| cancel()>
                            "Cancel"
                        </Button>
                        <Button
                            small=true
                            loading=saving
                            disabled=Signal::derive(move || !can_save.get())
                            on_click=move |_| save()
                        >
                            {if creating { "Create" } else { "Save" }}
                        </Button>
                    </div>
                </td>
            </tr>
        }
    };

    let rows = move || {
        let list = users.get();
        let can_delete = list.len() >= 2;
        list.into_iter()
            .map(|user| {
                let id = user.id;
                let name = user.username.clone();
                let delete_target = user.clone();
                let is_editing = move || editing.get() == Some(Editing::User(id));
                view! {
                    <tr>
                        <td>{user.username.clone()}</td>
                        <td class="hidden whitespace-nowrap md:table-cell">{last_login(&user)}</td>
                        <td>
                            <div class="flex justify-end gap-2">
                                <Button
                                    small=true
                                    disabled=Signal::derive(move || editing.get().is_some())
                                    on_click=move |_| start_edit(Editing::User(id), name.clone())
                                >
                                    "Edit"
                                </Button>
                                {can_delete.then(|| view! {
                                    <Button
                                        small=true
                                        variant=ButtonVariant::Danger
                                        on_click=move |_| {
                                            to_delete.set(Some(delete_target.clone()));
                                            confirm_open.set(true);
                                        }
                                    >
                                        "Delete"
                                    </Button>
                                })}
                            </div>
                        </td>
                    </tr>
                    {move || is_editing().then(|| editor(false))}
                }
            })
            .collect_view()
    };

    view! {
        <Card title="User Management">
            <div class="flex flex-col gap-3">
                <StatusMessage message=error />
                <StatusMessage message=success kind=StatusKind::Success />
                <div class="flex justify-end">
                    <Button
                        small=true
                        disabled=Signal::derive(move || editing.get().is_some())
                        on_click=move |_| start_edit(Editing::New, String::new())
                    >
                        "Create User"
                    </Button>
                </div>
                <Table>
                    <thead>
                        <tr>
                            <th>"Username"</th>
                            <th class="hidden md:table-cell">"Last Login"</th>
                            <th class="text-right">"Actions"</th>
                        </tr>
                    </thead>
                    <tbody>
                        {move || (editing.get() == Some(Editing::New)).then(|| editor(true))}
                        {rows}
                    </tbody>
                </Table>
                {move || loading.get().then(|| view! { <Loading /> })}
                {move || (!loading.get() && users.with(Vec::is_empty) && editing.get().is_none()).then(|| view! {
                    <p class="py-6 text-center opacity-70">"No users found"</p>
                })}
            </div>
            <ConfirmDialog
                open=confirm_open
                title="Delete user"
                message=Signal::derive(move || {
                    to_delete
                        .get()
                        .map(|u| format!("Are you sure you want to delete user \u{201c}{}\u{201d}?", u.username))
                        .unwrap_or_default()
                })
                confirm_label="Delete"
                danger=true
                on_confirm=move |_| delete()
            />
        </Card>
    }
}

/// 01 A6: shown only when authentication is enabled.
#[component]
fn ApiKeyCard() -> impl IntoView {
    let app = use_app();
    let settings = app.settings;
    let loading = RwSignal::new(false);

    let generate = move |_| {
        loading.set(true);
        spawn_local(async move {
            match regenerate_api_key(settings).await {
                Ok(()) => app.notifications.saved(),
                Err(e) => app.notifications.error(e.message()),
            }
            loading.set(false);
        });
    };
    let api_key = move || settings.get_encrypted(API_KEY);
    let curl = move || {
        let key = api_key();
        let key = if key.is_empty() {
            "API-KEY".to_owned()
        } else {
            key
        };
        format!("curl -H \"X-Api-Key: {key}\" {}api/endpoint", base_uri())
    };

    move || {
        settings.is_true(AUTH_ENABLED).then(|| view! {
            <Card title="API Key" description="Click the button below to (re)generate your API key">
                <div class="flex flex-col gap-4">
                    <div>
                        <Button variant=ButtonVariant::Primary loading=loading on_click=generate>
                            {move || if loading.get() { "Generating..." } else { "Generate API Key" }}
                        </Button>
                    </div>
                    <div class="rounded-lg bg-primary p-4">
                        <p class="mb-2 text-sm font-medium opacity-70">"API Key"</p>
                        <code class="block break-all rounded bg-tertiary p-3 font-mono text-sm text-green-400">
                            {api_key}
                        </code>
                    </div>
                    <div class="rounded-lg border border-accent bg-primary p-4">
                        <h3 class="mb-3 font-semibold">"How to Use"</h3>
                        <p class="mb-3 text-sm opacity-70">
                            "Include the API key in your HTTP requests using the "
                            <code class="rounded bg-tertiary px-2 py-1 text-green-400">"X-Api-Key"</code>
                            " header:"
                        </p>
                        <code class="block break-all rounded bg-tertiary p-3 font-mono text-xs text-green-400">
                            {curl}
                        </code>
                    </div>
                </div>
            </Card>
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::transport::fake;
    use crate::state::AppState;
    use chrono::{TimeZone, Utc};
    use serde_json::json;

    // 01 A4: enabling with no users is refused and nothing is saved.
    #[test]
    fn enable_refused_without_users() {
        fake::respond("GET api/auth/users/any", 200, "false");
        let app = AppState::for_tests();
        assert_eq!(
            fake::block_on(set_auth_enabled(app.settings, true)),
            Err(NO_USERS.to_owned())
        );
        assert_eq!(fake::lines(), ["GET api/auth/users/any"]);
        assert!(!app.settings.is_true(AUTH_ENABLED));
    }

    // 01 A4: with users, enabling checks first, then saves `auth_enabled` = "true".
    #[test]
    fn enable_checks_users_then_saves() {
        fake::respond("GET api/auth/users/any", 200, "true");
        fake::respond("POST api/setting", 200, "");
        let app = AppState::for_tests();
        fake::block_on(set_auth_enabled(app.settings, true)).unwrap();
        assert_eq!(
            fake::lines(),
            ["GET api/auth/users/any", "POST api/setting"]
        );
        assert_eq!(
            fake::calls()[1].json(),
            json!({"key": "auth_enabled", "value": "true"})
        );
        assert!(app.settings.is_true(AUTH_ENABLED));
    }

    // 01 A4: disabling needs no check; a failed check refuses enabling.
    #[test]
    fn disable_saves_without_check() {
        fake::respond("POST api/setting", 200, "");
        let app = AppState::for_tests();
        fake::block_on(set_auth_enabled(app.settings, false)).unwrap();
        assert_eq!(fake::lines(), ["POST api/setting"]);
        assert_eq!(
            fake::calls()[0].json(),
            json!({"key": "auth_enabled", "value": "false"})
        );

        fake::set_location("/settings/authentication");
        fake::respond("GET api/auth/users/any", 500, "");
        assert!(fake::block_on(set_auth_enabled(app.settings, true)).is_err());
        assert_eq!(fake::lines().len(), 2);
    }

    // 01 A6: generate, then save the new key as the encrypted `api_key` setting.
    #[test]
    fn api_key_generated_then_saved_encrypted() {
        fake::respond(
            "POST api/auth/apikey/generate",
            200,
            r#"{"apiKey":"new-key"}"#,
        );
        fake::respond("POST api/setting/encrypted", 200, "");
        let app = AppState::for_tests();
        fake::block_on(regenerate_api_key(app.settings)).unwrap();
        assert_eq!(
            fake::lines(),
            [
                "POST api/auth/apikey/generate",
                "POST api/setting/encrypted"
            ]
        );
        assert_eq!(
            fake::calls()[1].json(),
            json!({"key": "api_key", "value": "new-key"})
        );
        assert_eq!(app.settings.get_encrypted(API_KEY), "new-key");
    }

    // 01 A6: a failed generation saves nothing.
    #[test]
    fn api_key_not_saved_when_generation_fails() {
        fake::set_location("/settings/authentication");
        fake::respond(
            "POST api/auth/apikey/generate",
            500,
            r#"{"message":"boom"}"#,
        );
        let app = AppState::for_tests();
        let error = fake::block_on(regenerate_api_key(app.settings)).unwrap_err();
        assert_eq!(error.message(), "boom");
        assert_eq!(fake::lines(), ["POST api/auth/apikey/generate"]);
        assert_eq!(app.settings.get_encrypted(API_KEY), "");
    }

    // 01 A5: create needs username ≥2 and password ≥4 + confirmation; edit may keep the password.
    #[test]
    fn user_save_rules() {
        assert!(can_save_user(true, "ab", "abcd", "abcd"));
        assert!(!can_save_user(true, "ab", "", ""));
        assert!(!can_save_user(true, "a", "abcd", "abcd"));
        assert!(!can_save_user(true, "ab", "abcd", "abcx"));
        assert!(can_save_user(false, "ab", "", ""));
        assert!(!can_save_user(false, "ab", "abc", "abc"));
        assert!(!can_save_user(false, "ab", "abcd", ""));
        assert!(can_save_user(false, "ab", "abcd", "abcd"));
        assert!(!can_save_user(false, "", "", ""));
    }

    // 01 A5: last login or "Never".
    #[test]
    fn last_login_text() {
        let mut user = UserResponse {
            id: 1,
            username: "admin".into(),
            created_at: Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap(),
            last_login_at: None,
        };
        assert_eq!(last_login(&user), "Never");
        user.last_login_at = Some(Utc.with_ymd_and_hms(2024, 5, 6, 7, 8, 9).unwrap());
        assert_eq!(last_login(&user), "2024-05-06 07:08 UTC");
    }
}
