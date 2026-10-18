//! Form inputs with the G8 validators and the G7 autosave behaviour (01).
//!
//! Two layers:
//! - plain inputs ([`TextInput`], [`Toggle`], [`SelectInput`]) take a value signal and a
//!   change callback, for forms with their own submit (login, users, …);
//! - setting inputs ([`SettingInput`], [`SettingToggle`], [`SettingSelect`]) bind to one
//!   setting key and autosave through [`crate::state::Settings`] (validate → keep locally →
//!   save when valid → "Saved" toast).
//!
//! The kinds of 01 G8 map to props: text (`Validator::Length`), number (`kind=Number`,
//! `Validator::Number`), url (`Validator::Url`), cron (`Validator::Cron`), password
//! (`kind=Password`, with a show/hide button).

use super::icons::{Icon, IconKind};
use crate::state::use_settings;
use crate::validation::Validator;
use leptos::prelude::*;
use std::time::Duration;

/// Default autosave debounce of setting inputs (the original's 1 s).
pub const SETTING_DEBOUNCE_MS: u64 = 1000;

/// HTML input type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputKind {
    #[default]
    Text,
    Password,
    Number,
}

impl InputKind {
    const fn html_type(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Password => "password",
            Self::Number => "number",
        }
    }
}

/// A validated text input. `on_change` gets `(value, valid)` after each edit (debounced by
/// `debounce_ms`); invalid values still reach it, so callers can keep them locally (G7).
#[component]
pub fn TextInput(
    #[prop(into)] value: Signal<String>,
    #[prop(into)] on_change: Callback<(String, bool)>,
    #[prop(optional)] validator: Validator,
    #[prop(optional)] kind: InputKind,
    #[prop(optional, into)] id: MaybeProp<String>,
    #[prop(optional, into)] label: MaybeProp<String>,
    #[prop(optional, into)] placeholder: MaybeProp<String>,
    /// Replaces the validator's default message.
    #[prop(optional, into)]
    error_message: MaybeProp<String>,
    #[prop(optional)] debounce_ms: u64,
    #[prop(optional, into)] disabled: MaybeProp<bool>,
    #[prop(optional, into)] autocomplete: MaybeProp<String>,
) -> impl IntoView {
    let text = RwSignal::new(value.get_untracked());
    // Follow outside changes (bulk load, G4 events) while the user isn't typing.
    let editing = RwSignal::new(false);
    Effect::new(move |_| {
        let outside = value.get();
        if !editing.get_untracked() {
            text.set(outside);
        }
    });
    let error = RwSignal::new(None::<String>);
    let validated = !matches!(validator, Validator::None);
    let touched = RwSignal::new(false);
    let pending = StoredValue::new(None::<TimeoutHandle>);
    let show_password = RwSignal::new(false);

    let emit = move |v: String| {
        editing.set(false);
        let valid = error.get_untracked().is_none();
        on_change.run((v, valid));
    };
    let on_input = move |ev: leptos::ev::Event| {
        let v = event_target_value(&ev);
        editing.set(true);
        touched.set(true);
        text.set(v.clone());
        error.set(
            validator
                .validate(&v)
                .err()
                .map(|default| error_message.get_untracked().unwrap_or(default)),
        );
        if let Some(handle) = pending.get_value() {
            handle.clear();
        }
        if debounce_ms == 0 {
            emit(v);
        } else {
            let handle =
                set_timeout_with_handle(move || emit(v), Duration::from_millis(debounce_ms)).ok();
            pending.set_value(handle);
        }
    };

    let input_type = move || {
        if kind == InputKind::Password && show_password.get() {
            "text"
        } else {
            kind.html_type()
        }
    };
    let border = move || {
        if !validated || !touched.get() {
            "border-accent"
        } else if error.get().is_some() {
            "border-red-500"
        } else {
            "border-green-500"
        }
    };
    let class = move || {
        format!(
            "w-full rounded-md border bg-transparent px-4 py-2 outline-none transition-colors {} {}",
            border(),
            if kind == InputKind::Password {
                "pr-10"
            } else {
                ""
            }
        )
    };

    view! {
        <div class="relative">
            {move || label.get().map(|l| view! { <label for=id.get() class="mb-1 block text-sm">{l}</label> })}
            <div class="relative">
                <input
                    id=move || id.get()
                    type=input_type
                    class=class
                    placeholder=move || placeholder.get()
                    autocomplete=move || autocomplete.get().unwrap_or_else(|| "off".to_owned())
                    disabled=move || disabled.get().unwrap_or(false)
                    prop:value=move || text.get()
                    on:input=on_input
                />
                {(kind == InputKind::Password).then(|| view! {
                    <button
                        type="button"
                        class="absolute inset-y-0 right-0 flex items-center pr-3"
                        title="Show or hide"
                        on:click=move |_| show_password.update(|s| *s = !*s)
                    >
                        {move || {
                            let icon = if show_password.get() { IconKind::Eye } else { IconKind::EyeOff };
                            view! { <Icon kind=icon class="h-5 w-5" /> }
                        }}
                    </button>
                })}
            </div>
            {move || error.get().map(|e| view! { <p class="mt-1 text-sm text-red-500">{e}</p> })}
        </div>
    }
}

/// A text input bound to a setting, with G7 autosave.
#[component]
pub fn SettingInput(
    /// The setting key (`crate::state::keys`).
    key: &'static str,
    #[prop(optional)] validator: Validator,
    #[prop(optional)] kind: InputKind,
    /// Stored with `POST /api/setting/encrypted` (API keys).
    #[prop(optional)]
    encrypted: bool,
    #[prop(optional, into)] label: MaybeProp<String>,
    #[prop(optional, into)] placeholder: MaybeProp<String>,
    #[prop(optional, into)] error_message: MaybeProp<String>,
    #[prop(default = SETTING_DEBOUNCE_MS)] debounce_ms: u64,
) -> impl IntoView {
    let settings = use_settings();
    let value = if encrypted {
        settings.encrypted_signal(key)
    } else {
        settings.signal(key)
    };
    let on_change = Callback::new(move |(v, valid): (String, bool)| {
        if encrypted {
            settings.autosave_encrypted(key, v, valid);
        } else {
            settings.autosave(key, v, valid);
        }
    });
    view! {
        <TextInput
            value=value
            on_change=on_change
            validator=validator
            kind=kind
            id=key
            label=label
            placeholder=placeholder
            error_message=error_message
            debounce_ms=debounce_ms
        />
    }
}

/// An on/off switch.
#[component]
pub fn Toggle(
    #[prop(into)] checked: Signal<bool>,
    #[prop(into)] on_change: Callback<bool>,
    #[prop(optional, into)] label: MaybeProp<String>,
    #[prop(optional, into)] disabled: MaybeProp<bool>,
) -> impl IntoView {
    let track = move || {
        if checked.get() {
            "bg-accent"
        } else {
            "bg-primary"
        }
    };
    let knob = move || {
        if checked.get() {
            "translate-x-5"
        } else {
            "translate-x-0"
        }
    };
    view! {
        <span class="inline-flex items-center gap-3">
            <button
                type="button"
                role="switch"
                aria-checked=move || checked.get().to_string()
                aria-label=move || label.get()
                disabled=move || disabled.get().unwrap_or(false)
                class=move || format!(
                    "relative inline-flex h-6 w-11 shrink-0 items-center rounded-full border \
                     border-accent px-0.5 transition-colors disabled:opacity-50 {}", track()
                )
                on:click=move |_| on_change.run(!checked.get_untracked())
            >
                <span class=move || format!(
                    "pointer-events-none inline-block h-4 w-4 rounded-full bg-secondary-content \
                     shadow transition-transform {}", knob()
                )></span>
            </button>
            {move || label.get().map(|l| view! { <span class="text-sm">{l}</span> })}
        </span>
    }
}

/// A toggle bound to a boolean setting (`"true"`/`"false"`), with G7 autosave.
#[component]
pub fn SettingToggle(
    key: &'static str,
    #[prop(optional, into)] label: MaybeProp<String>,
) -> impl IntoView {
    let settings = use_settings();
    let checked = Signal::derive(move || settings.is_true(key));
    let on_change = Callback::new(move |on: bool| settings.autosave(key, on.to_string(), true));
    view! { <Toggle checked=checked on_change=on_change label=label /> }
}

/// One `<option>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

impl SelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

/// A dropdown.
#[component]
pub fn SelectInput(
    #[prop(into)] options: Signal<Vec<SelectOption>>,
    #[prop(into)] value: Signal<String>,
    #[prop(into)] on_change: Callback<String>,
    #[prop(optional, into)] id: MaybeProp<String>,
    #[prop(optional, into)] label: MaybeProp<String>,
    /// Shown as an empty first option.
    #[prop(optional, into)]
    placeholder: MaybeProp<String>,
    #[prop(optional, into)] disabled: MaybeProp<bool>,
) -> impl IntoView {
    view! {
        <div>
            {move || label.get().map(|l| view! { <label for=id.get() class="mb-1 block text-sm">{l}</label> })}
            <select
                id=move || id.get()
                class="w-full rounded-md border border-accent bg-primary px-4 py-2 outline-none"
                disabled=move || disabled.get().unwrap_or(false)
                prop:value=move || value.get()
                on:change=move |ev| on_change.run(event_target_value(&ev))
            >
                {move || placeholder.get().map(|p| view! { <option value="">{p}</option> })}
                {move || {
                    let current = value.get();
                    options
                        .get()
                        .into_iter()
                        .map(|o| {
                            let selected = o.value == current;
                            view! { <option value=o.value selected=selected>{o.label}</option> }
                        })
                        .collect_view()
                }}
            </select>
        </div>
    }
}

/// A dropdown bound to a setting, with G7 autosave.
#[component]
pub fn SettingSelect(
    key: &'static str,
    #[prop(into)] options: Signal<Vec<SelectOption>>,
    #[prop(optional, into)] label: MaybeProp<String>,
    #[prop(optional, into)] placeholder: MaybeProp<String>,
) -> impl IntoView {
    let settings = use_settings();
    let on_change = Callback::new(move |v: String| settings.autosave(key, v, true));
    view! {
        <SelectInput
            options=options
            value=settings.signal(key)
            on_change=on_change
            id=key
            label=label
            placeholder=placeholder
        />
    }
}
