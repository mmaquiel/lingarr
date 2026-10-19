//! Subtitle output and validation (01 S4; 09 Q37).
use crate::{components::settings::NumberSetting, components::*, state::keys::*};
use leptos::prelude::*;
#[component]
pub fn SubtitlePage() -> impl IntoView {
    let toggles = [
        (
            IGNORE_CAPTIONS,
            "Skip translation if target subtitles with caption tags exist",
        ),
        (FIX_OVERLAPPING_SUBTITLES, "Fix overlapping subtitles"),
        (STRIP_SUBTITLE_FORMATTING, "Strip subtitle formatting"),
        (PRESERVE_LINE_BREAKS, "Preserve line breaks"),
        (ADD_TRANSLATOR_INFO, "Add translator information"),
        (
            REMOVE_LANGUAGE_TAG,
            "Remove language tag (requires exactly one target language)",
        ),
        (USE_SUBTITLE_TAGGING, "Use subtitle tagging"),
    ];
    view! {
        <div class="flex flex-col gap-6">
            <Card title="Subtitle output"><div class="grid gap-4">
                {toggles.into_iter().map(|(key, label)| view! { <SettingToggle key=key label=label /> }).collect_view()}
                <SettingInput key=SUBTITLE_TAG label="Subtitle tag" />
            </div></Card>
            <Card title="Validation"><div class="grid gap-4">
                <SettingToggle key=SUBTITLE_VALIDATION_ENABLED label="Enable subtitle validation" />
                <NumberSetting key=SUBTITLE_VALIDATION_MIN_DURATION_MS label="Minimum duration (ms)" />
                <Presets key=SUBTITLE_VALIDATION_MIN_DURATION_MS values=vec![("100", "100 ms"), ("500", "500 ms"), ("1000", "1000 ms"), ("1500", "1500 ms")] />
                <NumberSetting key=SUBTITLE_VALIDATION_MAX_DURATION_SECS label="Maximum duration (seconds)" />
                <NumberSetting key=SUBTITLE_VALIDATION_MIN_SUBTITLE_LENGTH label="Minimum length (characters)" />
                <NumberSetting key=SUBTITLE_VALIDATION_MAX_SUBTITLE_LENGTH label="Maximum length (characters)" />
                <NumberSetting key=SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES label="Maximum file size (bytes)" />
                <Presets key=SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES values=vec![("524288", "512 KB"), ("1048576", "1 MB"), ("1572864", "1.5 MB"), ("2097152", "2 MB")] />
            </div></Card>
        </div>
    }
}
#[component]
fn Presets(key: &'static str, values: Vec<(&'static str, &'static str)>) -> impl IntoView {
    let s = crate::state::use_settings();
    view! { <div class="flex flex-wrap gap-2">{values.into_iter().map(|(v,l)| view! { <Button small=true on_click=move |_| s.autosave(key, v.into(), true)>{l}</Button> }).collect_view()}</div> }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::transport::fake, components::settings::save_value, state::AppState};
    // 01 S4 / 09 Q37: show the server's 400 reason, including for changes to target languages.
    #[test]
    fn subtitle_save_and_rejection_reason() {
        let s = AppState::for_tests().settings;
        fake::respond("POST api/setting", 200, "");
        fake::block_on(save_value(s, SUBTITLE_TAG, "lingarr", true, false)).unwrap();
        fake::respond(
            "POST api/setting",
            400,
            r#"{"message":"Removing the language tag requires exactly one target language"}"#,
        );
        let e =
            fake::block_on(save_value(s, REMOVE_LANGUAGE_TAG, "true", true, false)).unwrap_err();
        assert_eq!(
            e.message(),
            "Removing the language tag requires exactly one target language"
        );
        assert_eq!(s.get(SUBTITLE_TAG), "lingarr");
        assert_eq!(fake::calls()[1].json()["value"], "true");
    }
}
