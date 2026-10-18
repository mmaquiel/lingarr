//! TV Shows `/shows` (01 M1–M11): shows expand into seasons, seasons into episodes (M6).

use super::common::{
    MediaStore, episode_subtitles, item_activity, season_label, season_subtitles, show_activity,
};
use super::widgets::{
    ActivityBadges, Checkbox, CompletedGate, ListPagination, ListStatus, SubtitleBadge,
    ThresholdInput, Toolbar, load_list, run,
};
use crate::api::images::ImageSource;
use crate::components::{Icon, IconKind, Table, Toggle};
use crate::state::{keys, use_app};
use leptos::prelude::*;
use leptos::task::spawn_local;
use lingarr_types::enums::MediaType;
use lingarr_types::media::{EpisodeResponse, SeasonResponse, ShowResponse, Subtitle};

#[component]
pub fn ShowsPage() -> impl IntoView {
    view! {
        <CompletedGate key=keys::SONARR_SETTINGS_COMPLETED service="Sonarr">
            <ShowList />
        </CompletedGate>
    }
}

/// What is expanded. Kept above the rows, so it survives the list re-rendering after a
/// toggle.
#[derive(Clone, Copy)]
struct Expanded {
    show: RwSignal<Option<i32>>,
    season: RwSignal<Option<i32>>,
    /// Subtitles of the expanded season (01 M6).
    subtitles: RwSignal<Vec<Subtitle>>,
    loading: RwSignal<bool>,
}

#[component]
fn ShowList() -> impl IntoView {
    let store = MediaStore::<ShowResponse>::new();
    let expanded = Expanded {
        show: RwSignal::new(None),
        season: RwSignal::new(None),
        subtitles: RwSignal::new(Vec::new()),
        loading: RwSignal::new(false),
    };
    load_list(store);

    view! {
        <div class="flex w-full flex-col">
            <Toolbar store=store />
            <div class="px-4">
                <Table>
                    <thead>
                        <tr>
                            {move || store.select_mode.get().then(|| view! {
                                <th class="w-8">
                                    <Checkbox
                                        label="Select all"
                                        checked=Signal::derive(move || store.all_selected())
                                        on_toggle=move |()| store.toggle_select_all()
                                    />
                                </th>
                            })}
                            <th>"Title"</th>
                            <th>"Include"</th>
                            <th>"Delay"</th>
                        </tr>
                    </thead>
                    <tbody>
                        {move || {
                            store
                                .list
                                .with(|l| l.as_ref().map(|l| l.items.clone()).unwrap_or_default())
                                .into_iter()
                                .map(|show| view! { <ShowRow store=store expanded=expanded show=show /> })
                                .collect_view()
                        }}
                    </tbody>
                </Table>
                <ListStatus store=store />
                <ListPagination store=store />
            </div>
        </div>
    }
}

#[component]
fn ShowRow(
    store: MediaStore<ShowResponse>,
    expanded: Expanded,
    show: ShowResponse,
) -> impl IntoView {
    let app = use_app();
    let id = show.id;
    let translations = app.translations.items();
    let aggregate = StoredValue::new(show.clone());
    let activity =
        Signal::derive(move || aggregate.with_value(|s| show_activity(&translations.get(), s)));
    let images = StoredValue::new(show.images);
    let is_open = move || expanded.show.get() == Some(id);
    // 01 M6: a click expands the show (and shows its poster) or collapses it.
    let toggle = move |_| {
        if expanded.show.get_untracked() == Some(id) {
            expanded.show.set(None);
        } else {
            app.set_poster(ImageSource::Show, &images.read_value());
            expanded.show.set(Some(id));
        }
    };
    let seasons = StoredValue::new(show.seasons);
    let columns = move || if store.select_mode.get() { 4 } else { 3 };

    view! {
        <tr class="cursor-pointer transition-colors hover:bg-accent/5" on:click=toggle>
            {move || store.select_mode.get().then(|| view! {
                <td>
                    <Checkbox
                        label="Select"
                        checked=Signal::derive(move || store.is_selected(id))
                        on_toggle=move |()| store.toggle_select(id)
                    />
                </td>
            })}
            <td>
                <div class="flex flex-wrap items-center gap-2">
                    {move || {
                        let kind = if is_open() { IconKind::ChevronDown } else { IconKind::ChevronRight };
                        view! { <Icon kind=kind /> }
                    }}
                    <span>{show.title}</span>
                    <ActivityBadges activity=activity />
                </div>
            </td>
            <td>
                <div class="inline-block" on:click=|ev| ev.stop_propagation()>
                    <Toggle
                        checked=show.include_in_translation
                        on_change=move |on| run(app, async move { store.include(MediaType::Show, id, on).await })
                    />
                </div>
            </td>
            <td>
                <ThresholdInput
                    value=show.translation_age_threshold
                    on_save=move |hours| run(app, async move { store.set_threshold(id, hours).await })
                />
            </td>
        </tr>
        {move || is_open().then(|| view! {
            <tr>
                <td colspan=columns() class="bg-secondary !p-2 md:!p-4">
                    <SeasonTable store=store expanded=expanded seasons=seasons.get_value() />
                </td>
            </tr>
        })}
    }
}

#[component]
fn SeasonTable(
    store: MediaStore<ShowResponse>,
    expanded: Expanded,
    seasons: Vec<SeasonResponse>,
) -> impl IntoView {
    let app = use_app();
    let rows = seasons
        .into_iter()
        .map(|season| {
            let id = season.id;
            let has_episodes = !season.episodes.is_empty();
            let path = season.path.clone();
            let is_open = move || expanded.season.get() == Some(id);
            // 01 M6: expanding a season loads its subtitles.
            let toggle = move |_| {
                if !has_episodes {
                    return;
                }
                if expanded.season.get_untracked() == Some(id) {
                    expanded.season.set(None);
                    return;
                }
                expanded.season.set(Some(id));
                expanded.subtitles.set(Vec::new());
                expanded.loading.set(true);
                let path = path.clone();
                spawn_local(async move {
                    match season_subtitles(path.as_deref()).await {
                        // Ignore the answer if another season was opened meanwhile.
                        Ok(list) if expanded.season.get_untracked() == Some(id) => {
                            expanded.subtitles.set(list)
                        }
                        Ok(_) => {}
                        Err(e) => app.notifications.error(e.message()),
                    }
                    expanded.loading.set(false);
                });
            };
            let episodes = StoredValue::new(season.episodes);
            let count = episodes.with_value(Vec::len);
            let row_class = if has_episodes {
                "cursor-pointer transition-colors hover:bg-accent/5"
            } else {
                ""
            };
            view! {
                <tr class=row_class on:click=toggle>
                    <td>
                        <div class="flex items-center gap-2">
                            {move || {
                                has_episodes.then(|| {
                                    let kind = if is_open() { IconKind::ChevronDown } else { IconKind::ChevronRight };
                                    view! { <Icon kind=kind /> }
                                })
                            }}
                            <span>{season_label(season.season_number)}</span>
                        </div>
                    </td>
                    <td>{format!("{count} episodes")}</td>
                    <td>
                        <div class="inline-block" on:click=|ev| ev.stop_propagation()>
                            <Toggle
                                checked=season.include_in_translation
                                on_change=move |on| run(app, async move { store.include(MediaType::Season, id, on).await })
                            />
                        </div>
                    </td>
                </tr>
                {move || is_open().then(|| view! {
                    <tr>
                        <td colspan="3" class="!p-0">
                            <EpisodeTable store=store expanded=expanded episodes=episodes.get_value() />
                        </td>
                    </tr>
                })}
            }
        })
        .collect_view();

    view! {
        <Table>
            <thead>
                <tr>
                    <th>"Season"</th>
                    <th>"Episodes"</th>
                    <th>"Include"</th>
                </tr>
            </thead>
            <tbody>{rows}</tbody>
        </Table>
    }
}

#[component]
fn EpisodeTable(
    store: MediaStore<ShowResponse>,
    expanded: Expanded,
    episodes: Vec<EpisodeResponse>,
) -> impl IntoView {
    let app = use_app();
    let translations = app.translations.items();
    let rows = episodes
        .into_iter()
        .map(|episode| {
            let id = episode.id;
            let activity =
                Signal::derive(move || item_activity(&translations.get(), MediaType::Episode, id));
            let file_name = episode.file_name.clone();
            // 01 M6, M7: the season's subtitles that belong to this episode.
            let badges = move || {
                let subtitles = expanded
                    .subtitles
                    .with(|all| episode_subtitles(all, file_name.as_deref()));
                subtitles
                    .into_iter()
                    .map(|subtitle| view! {
                        <SubtitleBadge subtitle=subtitle media_id=id media_type=MediaType::Episode />
                    })
                    .collect_view()
            };
            view! {
                <tr class="transition-colors hover:bg-accent/5">
                    <td>{episode.episode_number}</td>
                    <td>
                        <div class="flex flex-wrap items-center gap-2">
                            <span>{episode.title}</span>
                            <ActivityBadges activity=activity />
                        </div>
                    </td>
                    <td>
                        <div class="flex flex-wrap items-center gap-2">
                            {badges}
                            {move || expanded.loading.get().then(|| view! { <Icon kind=IconKind::Spinner /> })}
                        </div>
                    </td>
                    <td>
                        <Toggle
                            checked=episode.include_in_translation
                            on_change=move |on| run(app, async move { store.include(MediaType::Episode, id, on).await })
                        />
                    </td>
                </tr>
            }
        })
        .collect_view();

    view! {
        <div class="bg-tertiary">
            <Table>
                <thead>
                    <tr>
                        <th>"#"</th>
                        <th>"Title"</th>
                        <th>"Subtitles"</th>
                        <th>"Include"</th>
                    </tr>
                </thead>
                <tbody>{rows}</tbody>
            </Table>
        </div>
    }
}
