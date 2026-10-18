//! UI pieces both media pages use: the settings gate, toolbar, list status, pagination,
//! subtitle badges with the "Translate to …" menu, activity badges and the delay input.

use super::common::{
    Activity, Language, Library, MediaStore, SEARCH_DEBOUNCE_MS, SORT_OPTIONS, badge_text,
    details_path, parse_hours, set_open_details, target_languages, translate_subtitle,
};
use crate::api::ApiResult;
use crate::base::href;
use crate::components::{
    Badge, BadgeVariant, Button, ButtonVariant, EmptyState, ErrorState, Icon, IconKind, InputKind,
    Loading, Pagination, SelectInput, SelectOption, SortState, StatusMessage, TextInput, Toggle,
};
use crate::state::{AppState, keys, use_app, use_settings};
use crate::validation::Validator;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_navigate;
use lingarr_types::enums::MediaType;
use lingarr_types::media::Subtitle;
use std::future::Future;

/// Runs an action in the background; a failure shows the server's message as a toast.
pub(crate) fn run(app: AppState, action: impl Future<Output = ApiResult<()>> + 'static) {
    spawn_local(async move {
        if let Err(e) = action.await {
            app.notifications.error(e.message());
        }
    });
}

/// Loads the list on mount and whenever search, sort or page change, and again on every
/// (re)connect of the event stream (01 G3, M1).
pub(crate) fn load_list<T: Library>(store: MediaStore<T>) {
    Effect::new(move |_| {
        store.search.track();
        store.sort.track();
        store.page.track();
        spawn_local(async move { store.fetch().await });
    });
    crate::events::use_events()
        .on_reconnect(move || spawn_local(async move { store.fetch().await }));
}

/// Shows `children` once `{radarr|sonarr}_settings_completed` is `"true"`, otherwise the
/// "No Media Found" panel (01 §Movies and TV Shows).
#[component]
pub(crate) fn CompletedGate(
    /// `radarr_settings_completed` or `sonarr_settings_completed`.
    key: &'static str,
    /// `Radarr` or `Sonarr`.
    service: &'static str,
    children: ChildrenFn,
) -> impl IntoView {
    let settings = use_settings();
    let loaded = settings.loaded();
    // A memo, so changes to other settings don't rebuild (and refetch) the list.
    let completed = Memo::new(move |_| settings.is_true(key));
    move || {
        if !loaded.get() {
            view! { <Loading /> }.into_any()
        } else if completed.get() {
            children().into_any()
        } else {
            view! {
                <EmptyState message="No Media Found">
                    <p class="text-sm">
                        {format!("Connect {service} in the integration settings to see your library here.")}
                    </p>
                    <a
                        href=href("/settings/integration")
                        class="rounded-md border border-accent bg-accent px-4 py-2 text-sm font-medium text-accent-content"
                    >
                        "Go to Integration Settings"
                    </a>
                </EmptyState>
            }
            .into_any()
        }
    }
}

/// 01 M1, M3, M4, M9, M11: search, "Open details on request", bulk translate, include or
/// exclude all, "X/Y included", sort and reload.
#[component]
pub(crate) fn Toolbar<T: Library>(store: MediaStore<T>) -> impl IntoView {
    let app = use_app();
    let settings = app.settings;
    let bulk_open = RwSignal::new(false);

    let on_search = Callback::new(move |(v, _): (String, bool)| store.set_search(v));
    let open_details =
        Signal::derive(move || settings.is_true(keys::NAVIGATE_TO_DETAILS_ON_REQUEST));
    let on_open_details = Callback::new(move |on: bool| {
        spawn_local(async move {
            match set_open_details(settings, on).await {
                Ok(()) => app.notifications.saved(),
                Err(e) => app.notifications.error(e.message()),
            }
        });
    });
    let on_bulk = Callback::new(move |language: Language| {
        let count = store.selected.with_untracked(Vec::len);
        spawn_local(async move {
            match store.bulk_translate(app.translations, &language.code).await {
                Ok(()) => app.notifications.success(format!(
                    "Translation to {} requested for {count} item{}",
                    language.name,
                    if count == 1 { "" } else { "s" }
                )),
                Err(e) => app.notifications.error(e.message()),
            }
        });
    });
    let sort_options = Signal::derive(|| {
        SORT_OPTIONS
            .iter()
            .map(|(value, label)| SelectOption::new(*value, *label))
            .collect::<Vec<_>>()
    });
    let sort_by = Signal::derive(move || store.sort.with(|s| s.order_by.clone()));
    let on_sort = Callback::new(move |order_by: String| {
        let ascending = store.sort.with_untracked(|s| s.ascending);
        store.sort.set(SortState::new(order_by, ascending));
    });
    let flip_direction = move |_| store.sort.update(|s| s.ascending = !s.ascending);
    let selected_count = move || store.selected.with(Vec::len);

    view! {
        <div class="flex flex-wrap items-center justify-between gap-3 bg-tertiary p-4">
            <div class="w-full md:w-64">
                <TextInput
                    value=store.search
                    on_change=on_search
                    placeholder="Search..."
                    debounce_ms=SEARCH_DEBOUNCE_MS
                />
            </div>
            <div class="flex flex-wrap items-center gap-2">
                <Toggle checked=open_details on_change=on_open_details label="Open details on request" />
                {move || (store.select_mode.get() && selected_count() > 0).then(|| view! {
                    <LanguageMenu open=bulk_open on_select=on_bulk>
                        <Button small=true>{move || format!("Translate ({})", selected_count())}</Button>
                    </LanguageMenu>
                })}
                <Button small=true on_click=move |_| store.toggle_select_mode()>
                    {move || if store.select_mode.get() { "Cancel" } else { "Translate multiple" }}
                </Button>
                <Button small=true on_click=move |_| run(app, async move { store.include_all(true).await })>
                    "Include All"
                </Button>
                <Button small=true on_click=move |_| run(app, async move { store.include_all(false).await })>
                    "Exclude All"
                </Button>
                <span class="text-sm">
                    {move || store.summary.with(|s| format!("{}/{} included", s.included, s.total))}
                </span>
                <div class="w-40">
                    <SelectInput options=sort_options value=sort_by on_change=on_sort />
                </div>
                <Button small=true variant=ButtonVariant::Primary title="Sort direction" on_click=flip_direction>
                    {move || {
                        let kind = if store.sort.with(|s| s.ascending) { IconKind::ChevronUp } else { IconKind::ChevronDown };
                        view! { <Icon kind=kind /> }
                    }}
                </Button>
                <Button
                    small=true
                    variant=ButtonVariant::Primary
                    title="Reload"
                    loading=store.loading
                    on_click=move |_| spawn_local(async move { store.fetch().await })
                >
                    <Icon kind=IconKind::Reload />
                </Button>
            </div>
        </div>
    }
}

/// Loading, error and empty states of the list.
#[component]
pub(crate) fn ListStatus<T: Library>(store: MediaStore<T>) -> impl IntoView {
    let retry = Callback::new(move |()| spawn_local(async move { store.fetch().await }));
    move || {
        let error = store.error.get();
        let loaded = store.list.with(Option::is_some);
        if !error.is_empty() && !loaded {
            view! { <ErrorState message=error on_retry=retry /> }.into_any()
        } else if !error.is_empty() {
            view! { <div class="py-2"><StatusMessage message=error /></div> }.into_any()
        } else if !loaded {
            view! { <Loading /> }.into_any()
        } else if store
            .list
            .with(|l| l.as_ref().is_some_and(|l| l.items.is_empty()))
        {
            view! { <EmptyState message="Nothing found" /> }.into_any()
        } else {
            ().into_any()
        }
    }
}

/// "Page x of y / n items" (01 M1), shown when there are results.
#[component]
pub(crate) fn ListPagination<T: Library>(store: MediaStore<T>) -> impl IntoView {
    let total =
        Signal::derive(move || store.list.with(|l| l.as_ref().map_or(0, |l| l.total_count)));
    let size = Signal::derive(move || store.list.with(|l| l.as_ref().map_or(20, |l| l.page_size)));
    move || {
        (total.get() > 0)
            .then(|| view! { <Pagination page=store.page total_count=total page_size=size /> })
    }
}

/// A checkbox of select mode (01 M9).
#[component]
pub(crate) fn Checkbox(
    #[prop(into)] checked: Signal<bool>,
    #[prop(into)] on_toggle: Callback<()>,
    #[prop(optional, into)] label: Option<String>,
) -> impl IntoView {
    view! {
        <input
            type="checkbox"
            class="h-4 w-4 cursor-pointer accent-current"
            aria-label=label
            prop:checked=move || checked.get()
            on:click=|ev| ev.stop_propagation()
            on:change=move |_| on_toggle.run(())
        />
    }
}

/// The "Translate to …" menu over `target_languages` (01 M8, M9). Clicking `children`
/// opens it; clicking outside closes it.
#[component]
pub(crate) fn LanguageMenu(
    open: RwSignal<bool>,
    #[prop(into)] on_select: Callback<Language>,
    children: Children,
) -> impl IntoView {
    let settings = use_settings();
    let choices = move || {
        let languages = target_languages(settings);
        if languages.is_empty() {
            return view! {
                <p class="px-3 py-2 text-sm opacity-70">"No target languages configured"</p>
            }
            .into_any();
        }
        languages
            .into_iter()
            .map(|language| {
                let name = language.name.clone();
                view! {
                    <button
                        type="button"
                        role="menuitem"
                        class="block w-full px-3 py-2 text-left text-sm hover:bg-accent/20"
                        on:click=move |ev| {
                            ev.stop_propagation();
                            open.set(false);
                            on_select.run(language.clone());
                        }
                    >
                        {name}
                    </button>
                }
            })
            .collect_view()
            .into_any()
    };
    view! {
        <div class="relative inline-block">
            <div class="cursor-pointer" on:click=move |_| open.update(|o| *o = !*o)>
                {children()}
            </div>
            <Show when=move || open.get()>
                <div class="fixed inset-0 z-10" on:click=move |_| open.set(false)></div>
                <div
                    class="absolute left-0 top-full z-20 mt-1 max-h-72 w-56 overflow-y-auto rounded-md border \
                           border-accent bg-primary text-primary-content shadow-lg"
                    role="menu"
                >
                    <p class="px-3 py-1 text-xs opacity-70">"Translate to ..."</p>
                    {choices}
                </div>
            </Show>
        </div>
    }
}

/// A subtitle badge (01 M7); clicking it opens the "Translate to …" menu (01 M8).
/// Embedded subtitles (from the MKV) are highlighted.
#[component]
pub(crate) fn SubtitleBadge(
    subtitle: Subtitle,
    media_id: i32,
    /// `Movie` or `Episode`.
    media_type: MediaType,
    /// Runs when the badge is clicked (e.g. to show the movie poster).
    #[prop(optional, into)]
    on_open: Option<Callback<()>>,
) -> impl IntoView {
    let app = use_app();
    let navigate = use_navigate();
    let open = RwSignal::new(false);
    let text = badge_text(&subtitle);
    let variant = if subtitle.is_embedded {
        BadgeVariant::Accent
    } else {
        BadgeVariant::Neutral
    };
    let title = if subtitle.is_embedded {
        format!("{} (embedded)", subtitle.file_name)
    } else {
        format!("{}{}", subtitle.file_name, subtitle.format)
    };
    let subtitle = StoredValue::new(subtitle);
    let on_select = Callback::new(move |language: Language| {
        let navigate = navigate.clone();
        let subtitle = subtitle.get_value();
        spawn_local(async move {
            match translate_subtitle(
                app.translations,
                media_id,
                media_type,
                &subtitle,
                &language.code,
            )
            .await
            {
                Ok(id) => {
                    let on = app.settings.is_true(keys::NAVIGATE_TO_DETAILS_ON_REQUEST);
                    match details_path(on, id) {
                        Some(path) => navigate(&path, Default::default()),
                        None => app
                            .notifications
                            .success(format!("Translation to {} requested", language.name)),
                    }
                }
                Err(e) => app.notifications.error(e.message()),
            }
        });
    });
    view! {
        <LanguageMenu open=open on_select=on_select>
            <span on:click=move |_| {
                if let Some(cb) = on_open {
                    cb.run(());
                }
            }>
                <Badge variant=variant title=title>{text}</Badge>
            </span>
        </LanguageMenu>
    }
}

/// "N running" / "N pending" (01 M10).
#[component]
pub(crate) fn ActivityBadges(#[prop(into)] activity: Signal<Activity>) -> impl IntoView {
    move || {
        activity
            .get()
            .badges()
            .into_iter()
            .map(|(text, title)| view! { <Badge variant=BadgeVariant::Warning title=title>{text}</Badge> })
            .collect_view()
    }
}

/// The per-item translation delay in hours (01 M5); saved when it is a whole number.
#[component]
pub(crate) fn ThresholdInput(
    value: Option<i32>,
    #[prop(into)] on_save: Callback<i32>,
) -> impl IntoView {
    let on_change = Callback::new(move |(v, valid): (String, bool)| {
        if valid && let Some(hours) = parse_hours(&v) {
            on_save.run(hours);
        }
    });
    view! {
        <div class="w-24" on:click=|ev| ev.stop_propagation()>
            <TextInput
                value=Signal::stored(value.map(|v| v.to_string()).unwrap_or_default())
                on_change=on_change
                kind=InputKind::Number
                validator=Validator::Number
                placeholder="hours"
                debounce_ms=1000
            />
        </div>
    }
}
