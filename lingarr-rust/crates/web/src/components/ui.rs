//! Basic building blocks: button, card, badge, status message, loading/error/empty states.

use super::icons::{Icon, IconKind};
use leptos::prelude::*;

/// Button style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    #[default]
    Accent,
    Primary,
    Secondary,
    Ghost,
    Danger,
}

impl ButtonVariant {
    const fn classes(self) -> &'static str {
        match self {
            Self::Accent => "bg-accent text-accent-content border-accent",
            Self::Primary => "bg-primary text-primary-content border-accent",
            Self::Secondary => "bg-secondary text-secondary-content border-accent",
            Self::Ghost => "bg-transparent text-primary-content border-transparent",
            Self::Danger => "bg-red-700 text-white border-red-700",
        }
    }
}

/// A button. `small` gives the compact size used in tables.
#[component]
pub fn Button(
    #[prop(optional)] variant: ButtonVariant,
    #[prop(optional)] small: bool,
    #[prop(optional, into)] disabled: MaybeProp<bool>,
    #[prop(optional, into)] loading: MaybeProp<bool>,
    /// `button` (default) or `submit`.
    #[prop(default = "button")]
    kind: &'static str,
    #[prop(optional, into)] title: Option<String>,
    #[prop(optional, into)] on_click: Option<Callback<()>>,
    children: Children,
) -> impl IntoView {
    let size = if small {
        "px-2 py-1 text-xs"
    } else {
        "px-4 py-2 text-sm"
    };
    let class = format!(
        "inline-flex items-center justify-center gap-2 rounded-md border font-medium \
         transition hover:brightness-125 disabled:cursor-not-allowed disabled:opacity-50 {size} {}",
        variant.classes()
    );
    let is_loading = move || loading.get().unwrap_or(false);
    view! {
        <button
            type=kind
            class=class
            title=title
            disabled=move || disabled.get().unwrap_or(false) || is_loading()
            on:click=move |_| {
                if let Some(cb) = on_click {
                    cb.run(());
                }
            }
        >
            {move || is_loading().then(|| view! { <Icon kind=IconKind::Spinner /> })}
            {children()}
        </button>
    }
}

/// A titled card.
#[component]
pub fn Card(
    #[prop(optional, into)] title: Option<String>,
    #[prop(optional, into)] description: Option<String>,
    children: Children,
) -> impl IntoView {
    view! {
        <section class="rounded-lg border border-accent bg-secondary p-4 text-secondary-content shadow md:p-6">
            {title.map(|t| view! { <h2 class="mb-1 text-lg font-semibold">{t}</h2> })}
            {description.map(|d| view! { <p class="mb-4 text-sm opacity-75">{d}</p> })}
            <div>{children()}</div>
        </section>
    }
}

/// Badge colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BadgeVariant {
    #[default]
    Neutral,
    Accent,
    Success,
    Warning,
    Error,
}

impl BadgeVariant {
    const fn classes(self) -> &'static str {
        match self {
            Self::Neutral => "border-accent text-primary-content",
            Self::Accent => "border-accent bg-accent text-accent-content",
            Self::Success => "border-green-200 bg-green-500/50 text-white",
            Self::Warning => "border-amber-200 bg-amber-500/50 text-white",
            Self::Error => "border-red-300 bg-red-600/50 text-white",
        }
    }
}

/// A small pill.
#[component]
pub fn Badge(
    #[prop(optional)] variant: BadgeVariant,
    #[prop(optional, into)] class: Option<String>,
    #[prop(optional, into)] title: Option<String>,
    children: Children,
) -> impl IntoView {
    let class = format!(
        "inline-flex items-center rounded-md border px-2 py-0.5 text-xs font-medium {} {}",
        variant.classes(),
        class.unwrap_or_default()
    );
    view! { <span class=class title=title>{children()}</span> }
}

/// Style of a [`StatusMessage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusKind {
    #[default]
    Error,
    Success,
    Info,
}

/// An inline message box; hidden while the message is empty.
#[component]
pub fn StatusMessage(
    #[prop(into)] message: Signal<String>,
    #[prop(optional)] kind: StatusKind,
) -> impl IntoView {
    let class = match kind {
        StatusKind::Error => "border-red-700/50 bg-red-900/20 text-red-400",
        StatusKind::Success => "border-green-700/50 bg-green-900/20 text-green-400",
        StatusKind::Info => "border-accent bg-accent/10 text-primary-content",
    };
    let class = format!("rounded-md border p-3 text-sm {class}");
    move || {
        let text = message.get();
        (!text.is_empty()).then(|| view! { <div class=class.clone() role="status">{text}</div> })
    }
}

/// Loading state.
#[component]
pub fn Loading(#[prop(optional, into)] message: Option<String>) -> impl IntoView {
    view! {
        <div class="flex items-center justify-center gap-2 py-8 opacity-75">
            <Icon kind=IconKind::Spinner class="h-6 w-6" />
            {message}
        </div>
    }
}

/// Error state with an optional retry button.
#[component]
pub fn ErrorState(
    #[prop(into)] message: Signal<String>,
    #[prop(optional, into)] on_retry: Option<Callback<()>>,
) -> impl IntoView {
    view! {
        <div class="flex flex-col items-center gap-3 py-8 text-center">
            <p class="text-red-400">{move || message.get()}</p>
            {on_retry.map(|cb| view! {
                <Button variant=ButtonVariant::Primary small=true on_click=cb>
                    <Icon kind=IconKind::Reload />
                    "Retry"
                </Button>
            })}
        </div>
    }
}

/// Empty state.
#[component]
pub fn EmptyState(
    #[prop(into)] message: String,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    view! {
        <div class="flex flex-col items-center gap-3 py-8 text-center opacity-75">
            <p>{message}</p>
            {children.map(|c| c())}
        </div>
    }
}
