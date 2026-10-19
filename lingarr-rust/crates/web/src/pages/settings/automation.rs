//! Automation (01 S5).
use crate::{
    components::settings::NumberSetting, components::*, state::keys::*, validation::Validator,
};
use leptos::prelude::*;
#[component]
pub fn AutomationPage() -> impl IntoView {
    view! {
        <div class="flex flex-col gap-6">
            <Card title="Indexing schedules (UTC)"><div class="grid gap-4">
                <SettingInput key=MOVIE_SCHEDULE label="Movie indexing cron" validator=Validator::Cron />
                <SettingInput key=SHOW_SCHEDULE label="TV show indexing cron" validator=Validator::Cron />
            </div></Card>
            <Card title="Automation"><div class="grid gap-4">
                <SettingToggle key=AUTOMATION_ENABLED label="Enable automatic translation" />
                <SettingInput key=TRANSLATION_SCHEDULE label="Translation cron (UTC)" validator=Validator::Cron />
                <NumberSetting key=MAX_TRANSLATIONS_PER_RUN label="Maximum translations per run" />
                <NumberSetting key=MOVIE_AGE_THRESHOLD label="Movie age delay (hours)" />
                <NumberSetting key=SHOW_AGE_THRESHOLD label="TV show age delay (hours)" />
            </div></Card>
        </div>
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::transport::fake, components::settings::save_value, state::AppState};
    // 01 S5 / G8: invalid cron is kept locally without sending; valid cron and limits save.
    #[test]
    fn automation_validation() {
        let s = AppState::for_tests().settings;
        for (key, value, validator) in [
            (MOVIE_SCHEDULE, "* * * * * *", Validator::Cron),
            (SHOW_SCHEDULE, "0 2 * JAN MON", Validator::Cron),
            (MAX_TRANSLATIONS_PER_RUN, "20", Validator::Number),
        ] {
            fake::respond("POST api/setting", 200, "");
            fake::block_on(save_value(
                s,
                key,
                value,
                validator.validate(value).is_ok(),
                false,
            ))
            .unwrap();
            assert_eq!(s.get(key), value);
        }
        assert_eq!(fake::lines(), ["POST api/setting", "POST api/setting"]);
        assert!(Validator::Number.validate("abc").is_err());
        assert!(Validator::Cron.validate("61 * * * *").is_err());
    }
}
