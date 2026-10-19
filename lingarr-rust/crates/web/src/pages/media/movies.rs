//! Movies `/movies` (01 M1–M11).

use super::common::{MediaStore, item_activity};
use super::widgets::{
    ActivityBadges, Checkbox, CompletedGate, ListPagination, ListStatus, SubtitleBadge,
    ThresholdInput, Toolbar, load_list, run,
};
use crate::api::images::ImageSource;
use crate::components::{Table, Toggle};
use crate::state::{keys, use_app};
use leptos::prelude::*;
use lingarr_types::enums::MediaType;
use lingarr_types::media::MovieResponse;

#[component]
pub fn MoviesPage() -> impl IntoView {
    view! {
        <CompletedGate key=keys::RADARR_SETTINGS_COMPLETED service="Radarr">
            <MovieList />
        </CompletedGate>
    }
}

#[component]
fn MovieList() -> impl IntoView {
    let store = MediaStore::<MovieResponse>::new();
    load_list(store);
    crate::events::use_events().on_reconnect(move || {
        leptos::task::spawn_local(async move {
            store.fetch().await;
        });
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
                            <th>"Subtitles"</th>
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
                                .map(|movie| view! { <MovieRow store=store movie=movie /> })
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
fn MovieRow(store: MediaStore<MovieResponse>, movie: MovieResponse) -> impl IntoView {
    let app = use_app();
    let id = movie.id;
    let translations = app.translations.items();
    let activity = Signal::derive(move || item_activity(&translations.get(), MediaType::Movie, id));
    let images = StoredValue::new(movie.images);
    let show_poster =
        Callback::new(move |()| app.set_poster(ImageSource::Movie, &images.read_value()));
    let include = movie.include_in_translation;

    view! {
        <tr class="transition-colors hover:bg-accent/5">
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
                    <span class="cursor-pointer" on:click=move |_| show_poster.run(())>{movie.title}</span>
                    <ActivityBadges activity=activity />
                </div>
            </td>
            <td>
                <div class="flex flex-wrap items-center gap-2">
                    {movie
                        .subtitles
                        .into_iter()
                        .map(|subtitle| view! {
                            <SubtitleBadge
                                subtitle=subtitle
                                media_id=id
                                media_type=MediaType::Movie
                                on_open=show_poster
                            />
                        })
                        .collect_view()}
                </div>
            </td>
            <td>
                <Toggle
                    checked=include
                    on_change=move |on| run(app, store, async move { store.include(MediaType::Movie, id, on).await })
                />
            </td>
            <td>
                <ThresholdInput
                    value=movie.translation_age_threshold
                    on_save=move |hours| run(app, store, async move { store.set_threshold(id, hours).await })
                />
            </td>
        </tr>
    }
}
