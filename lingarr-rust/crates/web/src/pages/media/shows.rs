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
    generation: RwSignal<u64>,
}

impl Expanded {
    fn new() -> Self {
        Self {
            show: RwSignal::new(None),
            season: RwSignal::new(None),
            subtitles: RwSignal::new(Vec::new()),
            loading: RwSignal::new(false),
            generation: RwSignal::new(0),
        }
    }

    async fn load(&self, id: i32, path: Option<&str>) -> crate::api::ApiResult<()> {
        if self.loading.is_disposed() || self.season.get_untracked() != Some(id) {
            return Ok(());
        }
        let generation = self.generation.get_untracked().wrapping_add(1);
        self.generation.set(generation);
        self.subtitles.set(Vec::new());
        self.loading.set(true);
        let result = season_subtitles(path).await;
        if self.generation.try_get_untracked() != Some(generation)
            || self.season.try_get_untracked() != Some(Some(id))
        {
            return Ok(());
        }
        self.loading.set(false);
        self.subtitles.set(result?);
        Ok(())
    }

    /// 01 G3/M6: use the refreshed graph's path, never a captured season row.
    async fn reconnect(&self, store: MediaStore<ShowResponse>) -> crate::api::ApiResult<()> {
        if !store.fetch().await || self.loading.is_disposed() {
            return Ok(());
        }
        let show_id = self.show.get_untracked();
        let season_id = self.season.get_untracked();
        let season = store.list.with_untracked(|list| {
            list.as_ref()?
                .items
                .iter()
                .find(|show| Some(show.id) == show_id)?
                .seasons
                .iter()
                .find(|season| Some(season.id) == season_id)
                .cloned()
        });
        match season {
            Some(season) => self.load(season.id, season.path.as_deref()).await,
            None => {
                // The expanded item may have disappeared or moved off this page.
                self.season.set(None);
                self.subtitles.set(Vec::new());
                self.loading.set(false);
                Ok(())
            }
        }
    }
}

#[component]
fn ShowList() -> impl IntoView {
    let store = MediaStore::<ShowResponse>::new();
    let expanded = Expanded::new();
    load_list(store);
    let app = use_app();
    crate::events::use_events().on_reconnect(move || {
        run(app, store, async move { expanded.reconnect(store).await });
    });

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
        expanded.season.set(None);
        expanded.subtitles.set(Vec::new());
        expanded.loading.set(false);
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
                        on_change=move |on| run(app, store, async move { store.include(MediaType::Show, id, on).await })
                    />
                </div>
            </td>
            <td>
                <ThresholdInput
                    value=show.translation_age_threshold
                    on_save=move |hours| run(app, store, async move { store.set_threshold(id, hours).await })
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
                let path = path.clone();
                run(app, store, async move { expanded.load(id, path.as_deref()).await });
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
                                on_change=move |on| run(app, store, async move { store.include(MediaType::Season, id, on).await })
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
                            on_change=move |on| run(app, store, async move { store.include(MediaType::Episode, id, on).await })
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

#[cfg(test)]
mod tests {
    use super::super::common::tests::SHOWS;
    use super::*;
    use crate::api::{
        media::test_support::{hold, poll},
        transport::fake,
    };
    use std::pin::pin;

    fn script_list(shows: &str) {
        fake::respond(
            "GET api/media/shows?pageNumber=1&orderBy=Title&ascending=true",
            200,
            shows,
        );
        fake::respond(
            "GET api/media/include/summary?mediaType=Show",
            200,
            r#"{"included":2,"total":2}"#,
        );
    }

    const SUBTITLES: &str = r#"[{"path":"/fresh/Breaking.Bad.S01E01.nl.srt","fileName":"Breaking.Bad.S01E01.nl","language":"nl","caption":"","format":".srt","isEmbedded":false}]"#;

    // 01 G3/M6: a reconnect refreshes the graph, summary AND expanded-season badges
    // using the newly returned season path; it also removes subtitles that disappeared.
    #[test]
    fn reconnect_refreshes_expanded_season() {
        let store = MediaStore::<ShowResponse>::new();
        let expanded = Expanded::new();
        store.list.set(Some(serde_json::from_str(SHOWS).unwrap()));
        expanded.show.set(Some(1));
        expanded.season.set(Some(1));
        expanded
            .subtitles
            .set(serde_json::from_str(SUBTITLES).unwrap());
        script_list(&SHOWS.replace("/tv/Breaking Bad/Season 01", "/fresh/season"));
        fake::respond("POST api/subtitle/all", 200, SUBTITLES);
        fake::block_on(expanded.reconnect(store)).unwrap();
        assert_eq!(
            fake::lines(),
            [
                "GET api/media/shows?pageNumber=1&orderBy=Title&ascending=true",
                "GET api/media/include/summary?mediaType=Show",
                "POST api/subtitle/all",
            ]
        );
        assert_eq!(
            fake::calls()[2].json(),
            serde_json::json!({"path":"/fresh/season"})
        );
        assert_eq!(expanded.subtitles.get_untracked()[0].language, "nl");
        assert_eq!(expanded.season.get_untracked(), Some(1));
        assert!(!expanded.loading.get_untracked());
        script_list(SHOWS);
        fake::respond("POST api/subtitle/all", 200, "[]");
        fake::block_on(expanded.reconnect(store)).unwrap();
        assert!(expanded.subtitles.get_untracked().is_empty());
    }

    // 01 G3/M6: reconnect doesn't fetch a collapsed/missing season, or an empty path.
    #[test]
    fn reconnect_handles_missing_season_or_path() {
        let store = MediaStore::<ShowResponse>::new();
        let expanded = Expanded::new();
        for (show, season, graph) in [
            (None, None, SHOWS.to_owned()),
            (Some(1), Some(99), SHOWS.to_owned()),
            (
                Some(1),
                Some(1),
                SHOWS.replace("/tv/Breaking Bad/Season 01", ""),
            ),
        ] {
            expanded.show.set(show);
            expanded.season.set(season);
            expanded
                .subtitles
                .set(serde_json::from_str(SUBTITLES).unwrap());
            let count = fake::calls().len();
            script_list(&graph);
            fake::block_on(expanded.reconnect(store)).unwrap();
            assert_eq!(fake::calls().len(), count + 2);
            assert!(expanded.subtitles.get_untracked().is_empty());
            assert!(!expanded.loading.get_untracked());
        }
    }

    // 01 M6/G3: late success/error from a previous load of even the SAME season
    // cannot clear the current spinner, overwrite badges or show an obsolete error.
    #[test]
    fn season_requests_discard_superseded_responses() {
        for status in [200, 500] {
            let expanded = Expanded::new();
            expanded.season.set(Some(1));
            fake::respond(
                "POST api/subtitle/all",
                status,
                if status == 200 {
                    SUBTITLES
                } else {
                    r#"{"message":"obsolete"}"#
                },
            );
            let old_release = hold("subtitles");
            let mut old = pin!(expanded.load(1, Some("/old")));
            assert!(poll(old.as_mut()).is_pending());
            fake::respond("POST api/subtitle/all", 200, "[]");
            let new_release = hold("subtitles");
            let mut new = pin!(expanded.load(1, Some("/new")));
            assert!(poll(new.as_mut()).is_pending());
            old_release.set(true);
            assert!(matches!(poll(old.as_mut()), std::task::Poll::Ready(Ok(()))));
            assert!(expanded.loading.get_untracked());
            assert!(expanded.subtitles.get_untracked().is_empty());
            new_release.set(true);
            assert!(matches!(poll(new.as_mut()), std::task::Poll::Ready(Ok(()))));
            assert!(!expanded.loading.get_untracked());
        }
    }

    // 01 M6/G3: navigating away while subtitles are pending must not access signals.
    #[test]
    fn season_load_survives_disposal() {
        for status in [200, 500] {
            let owner = Owner::new();
            let expanded = owner.with(Expanded::new);
            expanded.season.set(Some(1));
            fake::respond(
                "POST api/subtitle/all",
                status,
                if status == 200 { SUBTITLES } else { "" },
            );
            let release = hold("subtitles");
            let mut pending = pin!(expanded.load(1, Some("/season")));
            assert!(poll(pending.as_mut()).is_pending());
            owner.cleanup();
            assert!(expanded.loading.is_disposed());
            release.set(true);
            assert!(matches!(
                poll(pending.as_mut()),
                std::task::Poll::Ready(Ok(()))
            ));
        }
    }
}
