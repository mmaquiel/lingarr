//! Prompt and raw JSON request editor (01 S3).
use super::services::{provider_keys, service_chain, service_label};
use crate::{
    api,
    base::href,
    components::settings::{DebouncedTextarea, NumberSetting, RequestGate, save_value},
    components::*,
    state::{Settings, keys::*, use_app, use_settings},
};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::hooks::use_params_map;
use lingarr_types::templates::TemplateDefaults;

pub fn valid_prompt(prompt: &str) -> bool {
    prompt.contains("{sourceLanguage}") && prompt.contains("{targetLanguage}")
}
pub fn template_key(service: &str, endpoint: &str) -> &'static str {
    match service {
        "anthropic" => ANTHROPIC_REQUEST_TEMPLATE,
        "gemini" => GEMINI_REQUEST_TEMPLATE,
        "deepseek" => DEEPSEEK_REQUEST_TEMPLATE,
        "localai"
            if endpoint
                .trim()
                .trim_end_matches('/')
                .to_ascii_lowercase()
                .ends_with("completions") =>
        {
            LOCAL_AI_CHAT_REQUEST_TEMPLATE
        }
        "localai" => LOCAL_AI_GENERATE_REQUEST_TEMPLATE,
        _ => OPENAI_REQUEST_TEMPLATE,
    }
}
pub fn compact_template(text: &str) -> Result<String, String> {
    serde_json::from_str::<serde_json::Value>(text)
        .map(|v| v.to_string())
        .map_err(|e| format!("Invalid JSON: {e}"))
}
/// Single-pass replacement: sample values containing braces must not become placeholders.
fn replace(text: &str, values: &[(&str, String)], escape: bool) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some((key, value)) = values.iter().find(|(k, _)| rest.starts_with(k)) {
            if escape {
                let quoted = serde_json::to_string(value).unwrap();
                out.push_str(&quoted[1..quoted.len() - 1]);
            } else {
                out.push_str(value);
            }
            rest = &rest[key.len()..];
        } else {
            out.push('{');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}
pub fn preview(template: &str, settings: Settings, service: &str) -> Result<String, String> {
    let (source, target) = if settings.is_true(LANGUAGE_CODE_FORMAT) {
        ("en", "nl")
    } else {
        ("English", "Dutch")
    };
    let languages = [
        ("{sourceLanguage}", source.to_owned()),
        ("{targetLanguage}", target.to_owned()),
    ];
    let system = replace(&settings.get(AI_PROMPT), &languages, false);
    let user = if settings.is_true(AI_CONTEXT_PROMPT_ENABLED)
        && !settings.is_true(USE_BATCH_TRANSLATION)
    {
        let mut values = languages.to_vec();
        values.extend([
            ("{lineToTranslate}", "The answer is 42.".into()),
            ("{contextBefore}", "What is the answer?".into()),
            ("{contextAfter}", "Thank you.".into()),
            ("{translatedBefore}", "Wat is het antwoord?".into()),
        ]);
        replace(&settings.get(AI_CONTEXT_PROMPT), &values, false)
    } else {
        "The answer is 42.".into()
    };
    let mut values = languages.to_vec();
    values.extend([
        ("{model}", settings.get(provider_keys(service).1)),
        ("{systemPrompt}", system),
        ("{userMessage}", user),
    ]);
    serde_json::from_str::<serde_json::Value>(&replace(template, &values, true))
        .and_then(|v| serde_json::to_string_pretty(&v))
        .map_err(|e| format!("Invalid JSON: {e}"))
}

#[component]
pub fn RequestTemplatePage() -> impl IntoView {
    let settings = use_settings();
    let params = use_params_map();
    let defaults = RwSignal::new(TemplateDefaults::new());
    let error = RwSignal::new(String::new());
    let loading = RwSignal::new(false);
    let gate = RequestGate::new();
    let reload = move || {
        let ticket = gate.begin();
        loading.set(true);
        error.set(String::new());
        spawn_local(async move {
            let response = api::templates::defaults().await;
            if !ticket.is_current() {
                return;
            }
            match response {
                Ok(v) => defaults.set(v),
                Err(e) => error.set(e.message().into()),
            }
            loading.set(false);
        });
    };
    reload();
    crate::events::use_events().on_reconnect(reload);
    view! { <div class="flex flex-col gap-6">
        <nav aria-label="Provider request templates" class="flex flex-wrap gap-4">
            {move || service_chain(&settings.get(SERVICE_TYPE)).into_iter().map(|id| view! { <a class="underline" href=href(&format!("/settings/request-template/{id}"))>{service_label(&id)}</a> }).collect_view()}
        </nav>
        <StatusMessage message=error />
        <Show when=move || loading.get()><Loading /></Show>
        <Show when=move || !error.get().is_empty()><Button on_click=move |_| reload()>"Retry loading presets"</Button></Show>
        <Card title="System prompt"><PromptEditor setting=AI_PROMPT label="System prompt" /></Card>
        <Show when=move || !settings.is_true(USE_BATCH_TRANSLATION)>
            <Card title="Context prompt"><div class="grid gap-4">
                <SettingToggle key=AI_CONTEXT_PROMPT_ENABLED label="Enable context prompt" />
                <PromptEditor setting=AI_CONTEXT_PROMPT label="Context prompt" />
                <p class="text-sm">"Required: {sourceLanguage}, {targetLanguage}. Optional: {lineToTranslate}, {contextBefore}, {contextAfter}, {translatedBefore}."</p>
                <NumberSetting key=AI_CONTEXT_BEFORE label="Context lines before" />
                <NumberSetting key=AI_CONTEXT_AFTER label="Context lines after" />
                <NumberSetting key=AI_TRANSLATED_BEFORE label="Translated lines before" />
            </div></Card>
        </Show>
        <Card title="Language format"><SettingSelect key=LANGUAGE_CODE_FORMAT label="Language placeholders" options=Signal::derive(|| vec![SelectOption::new("true","Code (en)"),SelectOption::new("false","Name (English)")]) /></Card>
        <For each={move || {
            let service=params.get().get("service").unwrap_or_else(|| "openai".into());
            let key=template_key(&service,&settings.get(LOCAL_AI_ENDPOINT));
            vec![(service,key)]
        }} key={|(service,key)| (service.clone(),*key)} children={move |(service,key)| view! { <TemplateEditor service=service setting=key defaults=defaults /> }} />
    </div> }
}

#[component]
fn PromptEditor(setting: &'static str, label: &'static str) -> impl IntoView {
    let app = use_app();
    let rejected = RwSignal::new(String::new());
    // Debounced like SettingInput (G7); the local text wins over echoes while editing (G4).
    let on_change = Callback::new(move |(value, valid): (String, bool)| {
        rejected.try_set(String::new());
        spawn_local(async move {
            match save_value(app.settings, setting, &value, valid, false).await {
                Ok(true) => app.notifications.saved(),
                Ok(false) => (),
                Err(e) => {
                    rejected.try_set(e.message().into());
                }
            }
        });
    });
    view! { <div class="grid gap-2">
        <label for=setting>{label}</label>
        <DebouncedTextarea id=setting rows=5 class="w-full rounded border border-accent bg-primary p-3"
            value=app.settings.signal(setting) on_change=on_change validate=prompt_verdict />
        <StatusMessage message=rejected />
    </div> }
}

fn prompt_verdict(prompt: &str) -> Result<(), String> {
    if valid_prompt(prompt) {
        Ok(())
    } else {
        Err("Include both {sourceLanguage} and {targetLanguage}".into())
    }
}

fn template_verdict(text: &str) -> Result<(), String> {
    compact_template(text).map(drop)
}

/// The edited text is the stored (minified) body, however it is formatted.
fn same_template(text: &str, stored: &str) -> bool {
    match (compact_template(text), compact_template(stored)) {
        (Ok(a), Ok(b)) => a == b,
        _ => text == stored,
    }
}

#[component]
fn TemplateEditor(
    service: String,
    setting: &'static str,
    defaults: RwSignal<TemplateDefaults>,
) -> impl IntoView {
    let app = use_app();
    let error = RwSignal::new(String::new());
    let replace = RwSignal::new(None::<String>);
    // The stored body, or the preset while nothing is stored.
    let outside = Signal::derive(move || {
        let stored = app.settings.get(setting);
        if stored.is_empty() {
            defaults.with(|d| d.get(setting).cloned().unwrap_or_default())
        } else {
            stored
        }
    });
    // The text shown, for the live preview (follows the typing, valid or not).
    let shown = RwSignal::new(outside.get_untracked());
    Effect::new(move |_| {
        let outside = outside.get();
        if !same_template(&shown.get_untracked(), &outside) {
            shown.set(outside);
        }
    });
    let save = Callback::new(move |(text, valid): (String, bool)| {
        shown.set(text.clone());
        error.set(String::new());
        let Ok(compact) = compact_template(&text) else {
            debug_assert!(!valid);
            return;
        };
        spawn_local(async move {
            match save_value(app.settings, setting, &compact, true, false).await {
                Ok(_) => app.notifications.saved(),
                Err(e) => {
                    error.try_set(e.message().into());
                }
            }
        });
    });
    let preview_service = service.clone();
    view! { <Card title=format!("{} request body",service_label(&service))>
        <div class="grid gap-4">
            <Button disabled=Signal::derive(move || !defaults.with(|d| d.contains_key(setting))) on_click=move |_| {
                if let Some(preset)=defaults.with_untracked(|d| d.get(setting).cloned()) { replace.set(Some(preset)); }
            }>"Use default preset"</Button>
            <label for=setting>"Raw JSON (valid edits are saved automatically)"</label>
            <DebouncedTextarea id=setting rows=14 class="w-full rounded border border-accent bg-primary p-3 font-mono text-sm"
                value=outside on_change=save validate=template_verdict same=same_template replace=replace />
            <StatusMessage message=error />
            <h3>"Live preview with sample values"</h3>
            <pre class="overflow-auto whitespace-pre-wrap rounded bg-primary p-3 text-xs">{move || preview(&shown.get(),app.settings,&preview_service).unwrap_or_else(|e| e)}</pre>
        </div>
    </Card> }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::transport::fake, state::AppState};
    // 01 S3: defaults load, valid raw JSON saves minified; malformed edits send nothing.
    #[test]
    fn template_flow() {
        fake::respond(
            "GET api/requesttemplate/defaults",
            200,
            r#"{"openai_request_template":"{\"model\":\"{model}\"}"}"#,
        );
        let defaults = fake::block_on(api::templates::defaults()).unwrap();
        assert!(defaults.contains_key(OPENAI_REQUEST_TEMPLATE));
        assert!(compact_template("{").is_err());
        let compact = compact_template("{ \"model\": \"{model}\" }").unwrap();
        let s = AppState::for_tests().settings;
        fake::respond("POST api/setting", 200, "");
        fake::block_on(save_value(
            s,
            OPENAI_REQUEST_TEMPLATE,
            &compact,
            true,
            false,
        ))
        .unwrap();
        assert_eq!(s.get(OPENAI_REQUEST_TEMPLATE), r#"{"model":"{model}"}"#);
        assert_eq!(
            fake::lines(),
            ["GET api/requesttemplate/defaults", "POST api/setting"]
        );
    }
    // 01 S3: prompt placeholders, LocalAI mode selection and safe JSON escaping in preview.
    #[test]
    fn prompt_and_preview() {
        assert!(valid_prompt("From {sourceLanguage} to {targetLanguage}"));
        assert!(!valid_prompt("To {targetLanguage}"));
        assert_eq!(
            template_key("localai", " https://host/v1/CHAT/COMPLETIONS/// "),
            LOCAL_AI_CHAT_REQUEST_TEMPLATE
        );
        assert_eq!(
            template_key("localai", "http://host/api/generate/"),
            LOCAL_AI_GENERATE_REQUEST_TEMPLATE
        );
        let s = AppState::for_tests().settings;
        s.store(
            AI_PROMPT,
            "Translate \"{sourceLanguage}\"\nto {targetLanguage}",
        );
        s.store(LANGUAGE_CODE_FORMAT, "true");
        let rendered = preview(r#"{"system":"{systemPrompt}"}"#, s, "openai").unwrap();
        let v: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(v["system"], "Translate \"en\"\nto nl");
    }
}
