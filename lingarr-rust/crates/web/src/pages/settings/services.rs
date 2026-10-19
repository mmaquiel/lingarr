//! Service chain, provider configuration and language selection (01 S2/S2a/S2b).
use crate::{
    api,
    base::href,
    components::settings::{NumberSetting, RequestGate, array_saver},
    components::*,
    state::{keys::*, use_settings},
    validation::Validator,
};
use leptos::{prelude::*, task::spawn_local};
use lingarr_types::translate::{LanguageInfo, ModelsResponse};
use serde::{Deserialize, Serialize};

pub const SERVICES: [(&str, &str); 5] = [
    ("openai", "OpenAI"),
    ("anthropic", "Anthropic"),
    ("localai", "OpenAI-compatible (Custom)"),
    ("gemini", "Gemini"),
    ("deepseek", "DeepSeek"),
];
pub fn service_label(id: &str) -> &'static str {
    SERVICES
        .iter()
        .find(|(s, _)| *s == id)
        .map_or("Unknown service", |(_, l)| *l)
}

/// 09 decision 9: ignore removed/unknown providers; preserve order and avoid duplicate rows.
pub fn service_chain(raw: &str) -> Vec<String> {
    let raw = raw.trim();
    let input = if raw.starts_with('[') {
        serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
    } else {
        vec![raw.to_owned()]
    };
    let mut result = Vec::new();
    for id in input {
        if SERVICES.iter().any(|(s, _)| *s == id) && !result.contains(&id) {
            result.push(id);
        }
    }
    if result.is_empty() {
        result.push("openai".into());
    }
    result
}
pub fn remove_service(chain: &mut Vec<String>, index: usize) {
    if chain.len() > 1 && index < chain.len() {
        chain.remove(index);
    }
}
pub fn move_service(chain: &mut [String], from: usize, to: usize) {
    if from < chain.len() && to < chain.len() {
        chain.swap(from, to);
    }
}
pub fn batch_supported(primary: &str) -> bool {
    matches!(primary, "openai" | "anthropic" | "gemini" | "localai")
}
pub fn provider_keys(id: &str) -> (&'static str, &'static str) {
    match id {
        "anthropic" => (ANTHROPIC_API_KEY, ANTHROPIC_MODEL),
        "gemini" => (GEMINI_API_KEY, GEMINI_MODEL),
        "deepseek" => (DEEPSEEK_API_KEY, DEEPSEEK_MODEL),
        "localai" => (LOCAL_AI_API_KEY, LOCAL_AI_MODEL),
        _ => (OPENAI_API_KEY, OPENAI_MODEL),
    }
}

#[component]
pub fn ServicesPage() -> impl IntoView {
    let settings = use_settings();
    let save = array_saver();
    let save_chain = move |chain: Vec<String>| save.run((SERVICE_TYPE, serde_json::json!(chain)));
    let gate = RequestGate::new();
    let chain = Signal::derive(move || service_chain(&settings.get(SERVICE_TYPE)));
    // Edits build on the newest unsaved chain: an echo of an earlier save can roll the store back.
    let edited_chain = move || {
        save.latest(SERVICE_TYPE)
            .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
            .unwrap_or_else(|| chain.get_untracked())
    };
    let panel = RwSignal::new(None::<String>);
    let languages = RwSignal::new(Vec::<LanguageInfo>::new());
    let loading = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let reload = move || {
        loading.set(true);
        error.set(String::new());
        let ticket = gate.begin();
        spawn_local(async move {
            let result = api::translate::languages().await;
            if !ticket.is_current() {
                return;
            }
            match result {
                Ok(v) => languages.set(v),
                Err(e) => error.set(e.message().into()),
            }
            loading.set(false);
        });
    };
    reload();
    crate::events::use_events().on_reconnect(reload);
    view! {
        <div class="flex flex-col gap-6">
            <Card title="Translation services" description="The primary service is tried first, followed by fallbacks in order.">
                <div class="grid gap-4">
                    <For each={move || chain.get().into_iter().enumerate().collect::<Vec<_>>()} key={|(i,s)| (*i,s.clone())} children=move |(index, id)| {
                        let current = id.clone();
                        let selected = id.clone();
                        let configure = id.clone();
                        view! { <div class="flex flex-wrap items-end gap-2 rounded border border-accent p-3">
                            <SelectInput label=if index == 0 { "Primary".to_owned() } else { format!("Fallback {index}") }
                                value=Signal::derive(move || current.clone())
                                options=Signal::derive(move || SERVICES.iter().filter(|(s,_)| *s == selected || !chain.get().iter().any(|v| v == s)).map(|(s,l)| SelectOption::new(*s,*l)).collect())
                                on_change=move |v| { let mut c = edited_chain(); c[index] = v; save_chain(c); } />
                            <Button small=true on_click=move |_| panel.set(Some(configure.clone()))>"Configure credentials"</Button>
                            <Button small=true disabled={index == 0} on_click=move |_| { let mut c=edited_chain(); move_service(&mut c,index,index.saturating_sub(1)); save_chain(c); }>"Move up"</Button>
                            <Button small=true disabled=Signal::derive(move || index + 1 >= chain.get().len()) on_click=move |_| { let mut c=edited_chain(); move_service(&mut c,index,index+1); save_chain(c); }>"Move down"</Button>
                            <Button small=true disabled=Signal::derive(move || chain.get().len() == 1) on_click=move |_| { let mut c=edited_chain(); remove_service(&mut c,index); save_chain(c); }>"Remove"</Button>
                            <a class="text-sm underline" href=href(&format!("/settings/request-template/{id}"))>"Open Request Settings"</a>
                        </div> }
                    } />
                    <Button disabled=Signal::derive(move || chain.get().len() >= SERVICES.len()) on_click=move |_| {
                        let mut c=edited_chain();
                        if let Some((id,_)) = SERVICES.iter().find(|(s,_)| !c.iter().any(|v| v == s)) { c.push((*id).into()); save_chain(c); }
                    }>"Add fallback service"</Button>
                    <p class="text-amber-500">"AI translation can be costly. Keep automation off until you have checked your provider, model and costs."</p>
                </div>
            </Card>
            {move || panel.get().map(|service| view! { <ProviderPanel service=service /> })}
            <Card title="Source and target languages">
                <StatusMessage message=error />
                <Show when=move || loading.get()><Loading /></Show>
                <Show when=move || !error.get().is_empty()><Button on_click=move |_| reload()>"Retry loading languages"</Button></Show>
                <div class="grid gap-4 md:grid-cols-2">
                    <LanguagePicker setting=SOURCE_LANGUAGES title="Source languages" languages=languages />
                    <LanguagePicker setting=TARGET_LANGUAGES title="Target languages" languages=languages />
                </div>
            </Card>
            <TranslationSettings primary=Signal::derive(move || chain.get()[0].clone()) />
        </div>
    }
}

#[component]
fn ProviderPanel(service: String) -> impl IntoView {
    let (api_key, model) = provider_keys(&service);
    let local = service == "localai";
    let anthropic = service == "anthropic";
    let result = RwSignal::new(ModelsResponse::default());
    let loading = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let service = StoredValue::new(service);
    let gate = RequestGate::new();
    let reload = move || {
        if local {
            return;
        }
        loading.set(true);
        error.set(String::new());
        let ticket = gate.begin();
        let service = service.get_value();
        spawn_local(async move {
            let response = api::translate::models(&service).await;
            if !ticket.is_current() {
                return;
            }
            match response {
                Ok(v) => result.set(v),
                Err(e) => error.set(e.message().into()),
            }
            loading.set(false);
        });
    };
    reload();
    view! {
        <Card title=format!("Configure {}", service_label(&service.get_value()))><div class="grid gap-4">
            <SettingInput key=api_key label=if local { "API key (optional)" } else { "API key (required)" } encrypted=true kind=InputKind::Password validator=if local { Validator::None } else { Validator::min_length(1) } />
            {local.then(|| view! {
                <SettingInput key=LOCAL_AI_ENDPOINT label="Address (full chat/completions or api/generate URL)" validator=Validator::Url />
                <SettingInput key=model label="Model" validator=Validator::min_length(1) />
            })}
            {anthropic.then(|| view! { <SettingInput key=ANTHROPIC_VERSION label="Anthropic version (required)" validator=Validator::min_length(1) /> })}
            {(!local).then(|| view! {
                <SettingSelect key=model label="Model" placeholder="Choose a model" options=Signal::derive(move || result.get().options.into_iter().map(|o| SelectOption::new(o.value,o.label)).collect()) />
                <Show when=move || loading.get()><Loading /></Show>
                <StatusMessage message=error />
                <p role="status">{move || if !loading.get() && result.get().options.is_empty() { result.get().message.unwrap_or_else(|| "No models available. Check credentials and reload models.".into()) } else { String::new() }}</p>
                <Button on_click=move |_| reload()>"Reload models"</Button>
            })}
        </div></Card>
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectedLanguage {
    pub name: String,
    pub code: String,
}

#[component]
fn LanguagePicker(
    setting: &'static str,
    title: &'static str,
    languages: RwSignal<Vec<LanguageInfo>>,
) -> impl IntoView {
    let settings = use_settings();
    let search = RwSignal::new(String::new());
    let save = array_saver();
    let selected = Signal::derive(move || {
        serde_json::from_str::<Vec<SelectedLanguage>>(&settings.get(setting)).unwrap_or_default()
    });
    view! { <div class="grid gap-2">
        <h3>{title}</h3>
        <TextInput label=format!("Search {title}") value=search on_change=move |(v,_): (String,bool)| search.set(v) />
        <p class="text-sm">{move || selected.get().iter().map(|l| l.name.clone()).collect::<Vec<_>>().join(", ")}</p>
        <div class="max-h-64 overflow-auto rounded border border-accent p-2">
            <For each=move || { let q=search.get().to_lowercase(); languages.get().into_iter().filter(|l| l.name.to_lowercase().contains(&q) || l.code.to_lowercase().contains(&q)).collect::<Vec<_>>() }
                key=|l| l.code.clone() children=move |l| {
                    let code=l.code.clone();
                    let label=format!("{} ({})", l.name, l.code);
                    view! { <label class="flex items-center gap-2 p-1">
                        <input type="checkbox" prop:checked=move || selected.get().iter().any(|v| v.code == code)
                            on:change=move |ev| {
                                let mut next=save.latest(setting)
                                    .and_then(|v| serde_json::from_value::<Vec<SelectedLanguage>>(v).ok())
                                    .unwrap_or_else(|| selected.get_untracked());
                                next.retain(|v| v.code != l.code);
                                if event_target_checked(&ev) { next.push(SelectedLanguage { name:l.name.clone(), code:l.code.clone() }); }
                                save.run((setting, serde_json::json!(next)));
                            } />{label}
                    </label> }
                } />
        </div>
    </div> }
}

#[component]
fn TranslationSettings(primary: Signal<String>) -> impl IntoView {
    let settings = use_settings();
    view! { <Card title="Translation request"><div class="grid gap-4">
        <Show when=move || batch_supported(&primary.get())><SettingToggle key=USE_BATCH_TRANSLATION label="Use batch translation" /></Show>
        <Show when=move || batch_supported(&primary.get()) && settings.is_true(USE_BATCH_TRANSLATION)><NumberSetting key=MAX_BATCH_SIZE label="Batch size" /></Show>
        <NumberSetting key=REQUEST_TIMEOUT label="Request timeout (minutes)" />
        <NumberSetting key=MAX_RETRIES label="Maximum retries" />
        <NumberSetting key=RETRY_DELAY label="Retry delay (seconds)" />
        <NumberSetting key=RETRY_DELAY_MULTIPLIER label="Retry delay multiplier" />
    </div></Card> }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::transport::fake,
        components::settings::{save_array, save_value},
        state::AppState,
    };
    // 01 S2 / decision 9: chain order, removed ids, duplicates and last-row removal.
    #[test]
    fn chain_rules() {
        assert_eq!(
            service_chain(r#"["deepl","gemini","openai","gemini","bing"]"#),
            ["gemini", "openai"]
        );
        for raw in ["", "[]", "oops", r#"["google"]"#] {
            assert_eq!(service_chain(raw), ["openai"]);
        }
        assert_eq!(service_chain(" anthropic "), ["anthropic"]);
        let mut c = service_chain(r#"["openai","gemini"]"#);
        move_service(&mut c, 1, 0);
        assert_eq!(c, ["gemini", "openai"]);
        remove_service(&mut c, 0);
        remove_service(&mut c, 0);
        assert_eq!(c, ["openai"]);
    }
    // 01 S2: service chain and selected languages use JSON strings with name/code objects.
    #[test]
    fn save_services_and_languages() {
        let s = AppState::for_tests().settings;
        fake::respond(
            "GET api/translate/languages",
            200,
            r#"[{"code":"en","name":"English","targets":["nl"]}]"#,
        );
        let languages = fake::block_on(api::translate::languages()).unwrap();
        fake::respond("POST api/setting", 200, "");
        fake::respond("POST api/setting", 200, "");
        fake::block_on(save_array(
            s,
            SERVICE_TYPE,
            &serde_json::json!(["gemini", "openai"]),
        ))
        .unwrap();
        let v = serde_json::json!([{"name":languages[0].name,"code":languages[0].code}]);
        fake::block_on(save_array(s, TARGET_LANGUAGES, &v)).unwrap();
        assert_eq!(s.get(TARGET_LANGUAGES), v.to_string());
        assert_eq!(
            fake::lines(),
            [
                "GET api/translate/languages",
                "POST api/setting",
                "POST api/setting"
            ]
        );
        assert_eq!(fake::calls()[2].json()["value"], v.to_string());
        assert!(
            !fake::block_on(save_array(
                s,
                TARGET_LANGUAGES,
                &serde_json::json!([{"name":"","code":"en"}])
            ))
            .unwrap()
        );
        assert_eq!(fake::lines().len(), 3);
    }
    // 01 S2a / decision 10: fallback panel explicitly requests its own models and retains server messages.
    #[test]
    fn provider_models_and_secret() {
        fake::respond(
            "GET api/translate/models?service=anthropic",
            200,
            r#"{"options":[],"message":"Anthropic version is not configured."}"#,
        );
        let models = fake::block_on(api::translate::models("anthropic")).unwrap();
        assert_eq!(
            models.message.as_deref(),
            Some("Anthropic version is not configured.")
        );
        let s = AppState::for_tests().settings;
        fake::respond("POST api/setting/encrypted", 200, "");
        fake::block_on(save_value(s, ANTHROPIC_API_KEY, "secret", true, true)).unwrap();
        assert_eq!(s.get_encrypted(ANTHROPIC_API_KEY), "secret");
        assert_eq!(
            fake::lines(),
            [
                "GET api/translate/models?service=anthropic",
                "POST api/setting/encrypted"
            ]
        );
    }
    // 01 S2 / 09 Q37: language failures can be retried; a rejected target edit exposes the reason.
    #[test]
    fn language_retry_and_target_rejection() {
        fake::respond(
            "GET api/translate/languages",
            500,
            r#"{"message":"Language catalog unavailable"}"#,
        );
        let e = fake::block_on(api::translate::languages()).unwrap_err();
        assert_eq!(e.message(), "Language catalog unavailable");
        fake::respond(
            "GET api/translate/languages",
            200,
            r#"[{"name":"English","code":"en","targets":[]}]"#,
        );
        assert_eq!(
            fake::block_on(api::translate::languages()).unwrap().len(),
            1
        );
        fake::respond(
            "POST api/setting",
            400,
            r#"{"message":"Disable remove_language_tag before adding a second target language"}"#,
        );
        let s = AppState::for_tests().settings;
        let value =
            serde_json::json!([{"name":"English","code":"en"},{"name":"Dutch","code":"nl"}]);
        let e = fake::block_on(save_array(s, TARGET_LANGUAGES, &value)).unwrap_err();
        assert_eq!(
            e.message(),
            "Disable remove_language_tag before adding a second target language"
        );
        assert_eq!(
            fake::lines(),
            [
                "GET api/translate/languages",
                "GET api/translate/languages",
                "POST api/setting"
            ]
        );
        assert_eq!(s.get_untracked(TARGET_LANGUAGES), value.to_string());
    }
    // 01 S2b / 06: DeepSeek has no batch support; request settings save numeric values.
    #[test]
    fn translation_request() {
        assert!(!batch_supported("deepseek"));
        assert!(!batch_supported("deepl"));
        for id in ["openai", "anthropic", "gemini", "localai"] {
            assert!(batch_supported(id));
        }
        let s = AppState::for_tests().settings;
        fake::respond("POST api/setting", 200, "");
        fake::block_on(save_value(
            s,
            REQUEST_TIMEOUT,
            "5",
            Validator::Number.validate("5").is_ok(),
            false,
        ))
        .unwrap();
        assert_eq!(s.get(REQUEST_TIMEOUT), "5");
        assert_eq!(
            fake::calls()[0].json(),
            serde_json::json!({"key":REQUEST_TIMEOUT,"value":"5"})
        );
    }
}
