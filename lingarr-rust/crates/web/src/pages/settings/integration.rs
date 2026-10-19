//! Integrations (01 S1; 09 Q36).
use crate::{
    base::{base_uri, href},
    components::*,
    state::{keys::*, use_settings},
    validation::Validator,
};
use leptos::prelude::*;

pub fn webhook_url(base: &str, service: &str) -> String {
    format!("{}/api/webhook/{service}", base.trim_end_matches('/'))
}

#[component]
pub fn IntegrationPage() -> impl IntoView {
    let settings = use_settings();
    view! {
        <div class="flex flex-col gap-6">
            <IntegrationCard name="Radarr" url=RADARR_URL api_key=RADARR_API_KEY include=RADARR_DEFAULT_INCLUDE completed=RADARR_SETTINGS_COMPLETED />
            <IntegrationCard name="Sonarr" url=SONARR_URL api_key=SONARR_API_KEY include=SONARR_DEFAULT_INCLUDE completed=SONARR_SETTINGS_COMPLETED />
            <a href=href("/settings/tasks") class="underline">"Open Tasks to run indexing jobs"</a>
            <Card title="Webhook instructions">
                <p>"In Radarr or Sonarr, add a Webhook connection for imports and upgrades using the matching URL:"</p>
                <p class="mt-3">"Radarr: "<code>{webhook_url(base_uri(), "radarr")}</code></p>
                <p>"Sonarr: "<code>{webhook_url(base_uri(), "sonarr")}</code></p>
                <p class="mt-3">{move || if settings.is_true(AUTH_ENABLED) { "Authentication is on: the X-Api-Key header is required. Use the API key from Authentication settings." } else { "When authentication is on, the X-Api-Key header is required. Generate the key in Authentication settings." }}</p>
                <a class="underline" href=href("/settings/authentication")>"Authentication settings"</a>
            </Card>
        </div>
    }
}

#[component]
fn IntegrationCard(
    name: &'static str,
    url: &'static str,
    api_key: &'static str,
    include: &'static str,
    completed: &'static str,
) -> impl IntoView {
    let settings = use_settings();
    view! {
        <Card title=name>
            <div class="grid gap-4">
                <SettingInput key=url label="URL" validator=Validator::Url />
                <SettingInput key=api_key label="API key (32 characters)" encrypted=true kind=InputKind::Password validator=Validator::Length { min: 32, max: Some(32) } />
                <SettingToggle key=include label="Include new imports by default" />
                <p role="status">{move || if settings.is_true(completed) { "Connected" } else { "Complete the URL and API key to connect" }}</p>
            </div>
        </Card>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::transport::fake, components::settings::save_value, state::AppState};
    // 01 S1 / G7: valid URLs normalize, secrets use the encrypted endpoint; invalid keys stay local.
    #[test]
    fn integration_saves() {
        let s = AppState::for_tests().settings;
        fake::respond("POST api/setting", 200, "");
        fake::respond("POST api/setting/encrypted", 200, "");
        fake::block_on(save_value(
            s,
            RADARR_URL,
            "http://radarr:7878/",
            true,
            false,
        ))
        .unwrap();
        fake::block_on(save_value(s, RADARR_API_KEY, "short", false, true)).unwrap();
        let key = "a".repeat(32);
        fake::block_on(save_value(s, RADARR_API_KEY, &key, true, true)).unwrap();
        assert_eq!(s.get(RADARR_URL), "http://radarr:7878");
        assert_eq!(s.get_encrypted(RADARR_API_KEY), key);
        assert_eq!(
            fake::lines(),
            ["POST api/setting", "POST api/setting/encrypted"]
        );
        assert_eq!(fake::calls()[1].json()["key"], RADARR_API_KEY);
    }
    // 09 Q36: retain BASE_PATH, including nested prefixes.
    #[test]
    fn webhook_base_path() {
        assert_eq!(
            webhook_url("https://host/", "radarr"),
            "https://host/api/webhook/radarr"
        );
        assert_eq!(
            webhook_url("https://host/a/lingarr/", "sonarr"),
            "https://host/a/lingarr/api/webhook/sonarr"
        );
    }
}
