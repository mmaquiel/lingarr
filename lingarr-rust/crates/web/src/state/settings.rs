//! Settings store: bulk load (01 G3), live sync (G4) and autosave (G7).
//!
//! Values are strings, as on the wire. JSON-valued settings (`source_languages`, …) are
//! stored as their JSON text; parse them where they are used.

use super::keys;
use super::notifications::Notifications;
use super::theme::ThemeState;
use crate::api::{self, ApiResult};
use crate::validation::{json_value_to_save, normalize_setting};
use leptos::prelude::*;
use leptos::task::spawn_local;
use lingarr_types::settings::SettingsMap;
use serde_json::Value;

/// The settings store.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    values: RwSignal<SettingsMap>,
    encrypted: RwSignal<SettingsMap>,
    loaded: RwSignal<bool>,
    theme: ThemeState,
    notifications: Notifications,
}

impl Settings {
    pub(super) fn new(theme: ThemeState, notifications: Notifications) -> Self {
        Self {
            values: RwSignal::new(SettingsMap::new()),
            encrypted: RwSignal::new(SettingsMap::new()),
            loaded: RwSignal::new(false),
            theme,
            notifications,
        }
    }

    /// The value of a plain setting (`""` if unknown or not loaded). Tracked.
    pub fn get(&self, key: &str) -> String {
        self.values
            .with(|v| v.get(key).cloned().unwrap_or_default())
    }

    /// [`Self::get`] without tracking.
    pub fn get_untracked(&self, key: &str) -> String {
        self.values
            .with_untracked(|v| v.get(key).cloned().unwrap_or_default())
    }

    /// The decrypted value of an encrypted setting. Tracked.
    pub fn get_encrypted(&self, key: &str) -> String {
        self.encrypted
            .with(|v| v.get(key).cloned().unwrap_or_default())
    }

    /// A reactive view of one plain setting.
    pub fn signal(&self, key: &'static str) -> Signal<String> {
        let this = *self;
        Signal::derive(move || this.get(key))
    }

    /// A reactive view of one encrypted setting.
    pub fn encrypted_signal(&self, key: &'static str) -> Signal<String> {
        let this = *self;
        Signal::derive(move || this.get_encrypted(key))
    }

    /// True when the setting is exactly `"true"` (09 Q12). Tracked.
    pub fn is_true(&self, key: &str) -> bool {
        self.values
            .with(|v| v.get(key).is_some_and(|v| v == "true"))
    }

    /// True once [`Self::load`] has succeeded.
    pub fn loaded(&self) -> Signal<bool> {
        self.loaded.into()
    }

    /// Loads every setting with the two bulk calls and applies the theme (01 G3).
    pub async fn load(&self) -> ApiResult<()> {
        let (plain, encrypted) = futures_join(
            api::settings::get_many(keys::PLAIN_KEYS),
            api::settings::get_many_encrypted(keys::ENCRYPTED_KEYS),
        )
        .await;
        let plain = plain?;
        let encrypted = encrypted?;
        if let Some(theme) = plain.get(keys::THEME) {
            self.theme.apply(theme);
        }
        self.values.set(plain);
        self.encrypted.set(encrypted);
        self.loaded.set(true);
        Ok(())
    }

    /// Overwrites a local value from a `SettingUpdate` event (01 G4).
    pub fn apply_update(&self, key: &str, value: &str) {
        self.store(key, value);
    }

    /// Sets a value locally only.
    pub fn store(&self, key: &str, value: &str) {
        self.values.update(|v| {
            v.insert(key.to_owned(), value.to_owned());
        });
    }

    /// Sets an encrypted value locally only.
    pub fn store_encrypted(&self, key: &str, value: &str) {
        self.encrypted.update(|v| {
            v.insert(key.to_owned(), value.to_owned());
        });
    }

    /// Stores and saves a plain setting (`POST /api/setting`).
    pub async fn set(&self, key: &str, value: &str) -> ApiResult<()> {
        self.store(key, value);
        api::settings::set(key, value).await
    }

    /// Stores and saves an encrypted setting (`POST /api/setting/encrypted`).
    pub async fn set_encrypted(&self, key: &str, value: &str) -> ApiResult<()> {
        self.store_encrypted(key, value);
        api::settings::set_encrypted(key, value).await
    }

    /// The G7 autosave of a plain setting: the value is kept locally (radarr/sonarr URLs
    /// without trailing `/`); when `valid`, it is saved and a "saved" toast is shown;
    /// failures show the server's message.
    pub fn autosave(&self, key: &'static str, value: String, valid: bool) {
        let value = normalize_setting(key, &value);
        self.store(key, &value);
        if valid {
            self.save_in_background(key, value, false);
        }
    }

    /// The G7 autosave of an encrypted setting (API keys).
    pub fn autosave_encrypted(&self, key: &'static str, value: String, valid: bool) {
        self.store_encrypted(key, &value);
        if valid {
            self.save_in_background(key, value, true);
        }
    }

    /// The G7 autosave of an array-valued JSON setting: stored locally always, saved only
    /// when valid and every object field is non-empty.
    pub fn autosave_json(&self, key: &'static str, value: &Value, valid: bool) {
        self.store(key, &value.to_string());
        if let Some(json) = json_value_to_save(value, valid) {
            self.save_in_background(key, json, false);
        }
    }

    fn save_in_background(&self, key: &'static str, value: String, encrypted: bool) {
        let this = *self;
        spawn_local(async move {
            let result = if encrypted {
                api::settings::set_encrypted(key, &value).await
            } else {
                api::settings::set(key, &value).await
            };
            match result {
                Ok(()) => this.notifications.saved(),
                Err(e) => this.notifications.error(e.message()),
            }
        });
    }
}

/// Runs two futures concurrently (the bulk loads of 01 G3) without an extra crate.
async fn futures_join<A, B>(a: A, b: B) -> (A::Output, B::Output)
where
    A: std::future::Future,
    B: std::future::Future,
{
    use std::pin::pin;
    use std::task::Poll;

    let mut a = pin!(a);
    let mut b = pin!(b);
    let mut out_a = None;
    let mut out_b = None;
    std::future::poll_fn(move |cx| {
        if out_a.is_none()
            && let Poll::Ready(v) = a.as_mut().poll(cx)
        {
            out_a = Some(v);
        }
        if out_b.is_none()
            && let Poll::Ready(v) = b.as_mut().poll(cx)
        {
            out_b = Some(v);
        }
        if out_a.is_some() && out_b.is_some() {
            Poll::Ready((out_a.take().unwrap(), out_b.take().unwrap()))
        } else {
            Poll::Pending
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use crate::api::transport::fake;
    use crate::state::AppState;
    use crate::state::keys;
    use leptos::prelude::GetUntracked;
    use serde_json::json;

    // 01 G3: all settings come from the two bulk calls, plain and encrypted.
    #[test]
    fn bulk_load() {
        fake::respond(
            "POST api/setting/multiple/get",
            200,
            r#"{"auth_enabled":"true","radarr_url":"http://radarr:7878"}"#,
        );
        fake::respond(
            "POST api/setting/multiple/encrypted/get",
            200,
            r#"{"api_key":"k1"}"#,
        );
        let settings = AppState::for_tests().settings;
        fake::block_on(settings.load()).unwrap();
        assert_eq!(
            fake::lines(),
            [
                "POST api/setting/multiple/get",
                "POST api/setting/multiple/encrypted/get"
            ]
        );
        let calls = fake::calls();
        assert_eq!(calls[0].json(), json!(keys::PLAIN_KEYS));
        assert_eq!(calls[1].json(), json!(keys::ENCRYPTED_KEYS));
        assert!(settings.loaded().get_untracked());
        assert!(settings.is_true(keys::AUTH_ENABLED));
        assert_eq!(settings.get_untracked("radarr_url"), "http://radarr:7878");
        assert_eq!(settings.get_encrypted(keys::API_KEY), "k1");
    }

    // 01 G3: a failed bulk call fails the load and nothing counts as loaded.
    #[test]
    fn bulk_load_failure() {
        fake::set_location("/");
        fake::respond("POST api/setting/multiple/get", 200, "{}");
        fake::respond(
            "POST api/setting/multiple/encrypted/get",
            500,
            r#"{"message":"boom"}"#,
        );
        let settings = AppState::for_tests().settings;
        let error = fake::block_on(settings.load()).unwrap_err();
        assert_eq!(error.message(), "boom");
        assert!(!settings.loaded().get_untracked());
    }
}
