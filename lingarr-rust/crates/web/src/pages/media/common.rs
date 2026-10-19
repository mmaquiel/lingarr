//! What Movies and TV Shows share (01 M1–M11): the list store, the translate flows, and
//! the pure rules (search paging, include cascade, subtitle badges, activity counts).

use crate::api::{self, ApiResult};
use crate::components::SortState;
use crate::state::{ActiveTranslations, Settings, keys};
use leptos::prelude::*;
use lingarr_types::enums::{MediaType, TranslationStatus};
use lingarr_types::media::{IncludeSummary, MovieResponse, ShowResponse, Subtitle};
use lingarr_types::paging::{ListQuery, PagedResult};
use lingarr_types::requests::ActiveTranslation;
use lingarr_types::translate::{BulkTranslationRequest, FileTranslationRequest};
use serde::Deserialize;

/// Search debounce (01 M1).
pub const SEARCH_DEBOUNCE_MS: u64 = 300;

/// Sort columns of 01 M1.
pub const SORT_OPTIONS: [(&str, &str); 2] =
    [("Title", "Sort by Title"), ("DateAdded", "Sort by Added")];

/// A list the media pages show: movies or shows.
pub(crate) trait Library: Clone + Send + Sync + 'static {
    /// `Movie` or `Show`: include-all, summary, threshold and bulk translate use it.
    const MEDIA_TYPE: MediaType;

    fn id(&self) -> i32;

    /// `GET /api/media/movies|shows`.
    async fn fetch(q: &ListQuery) -> ApiResult<PagedResult<Self>>;

    /// Applies an include toggle locally (01 M2; the server cascades persistently).
    fn apply_include(items: &mut [Self], media_type: MediaType, id: i32, include: bool);

    fn set_threshold(&mut self, hours: i32);

    /// Prepares a fetched item for display.
    fn prepare(&mut self) {}
}

impl Library for MovieResponse {
    const MEDIA_TYPE: MediaType = MediaType::Movie;

    fn id(&self) -> i32 {
        self.id
    }

    async fn fetch(q: &ListQuery) -> ApiResult<PagedResult<Self>> {
        api::media::movies(q).await
    }

    fn apply_include(items: &mut [Self], media_type: MediaType, id: i32, include: bool) {
        if media_type == MediaType::Movie
            && let Some(movie) = items.iter_mut().find(|m| m.id == id)
        {
            movie.include_in_translation = include;
        }
    }

    fn set_threshold(&mut self, hours: i32) {
        self.translation_age_threshold = Some(hours);
    }

    /// 01 M7: movie rows show their subtitles sorted by language.
    fn prepare(&mut self) {
        sort_by_language(&mut self.subtitles);
    }
}

impl Library for ShowResponse {
    const MEDIA_TYPE: MediaType = MediaType::Show;

    fn id(&self) -> i32 {
        self.id
    }

    async fn fetch(q: &ListQuery) -> ApiResult<PagedResult<Self>> {
        api::media::shows(q).await
    }

    fn apply_include(items: &mut [Self], media_type: MediaType, id: i32, include: bool) {
        cascade_include(items, media_type, id, include);
    }

    fn set_threshold(&mut self, hours: i32) {
        self.translation_age_threshold = Some(hours);
    }
}

/// 01 M2: a show's flag cascades to all its loaded seasons and episodes, a season's to its
/// episodes; an episode toggle affects only that episode.
pub fn cascade_include(shows: &mut [ShowResponse], media_type: MediaType, id: i32, include: bool) {
    for show in shows {
        match media_type {
            MediaType::Show if show.id == id => {
                show.include_in_translation = include;
                for season in &mut show.seasons {
                    season.include_in_translation = include;
                    for episode in &mut season.episodes {
                        episode.include_in_translation = include;
                    }
                }
            }
            MediaType::Season => {
                for season in show.seasons.iter_mut().filter(|s| s.id == id) {
                    season.include_in_translation = include;
                    for episode in &mut season.episodes {
                        episode.include_in_translation = include;
                    }
                }
            }
            MediaType::Episode => {
                for episode in show
                    .seasons
                    .iter_mut()
                    .flat_map(|s| s.episodes.iter_mut())
                    .filter(|e| e.id == id)
                {
                    episode.include_in_translation = include;
                }
            }
            _ => {}
        }
    }
}

/// 01 M1: setting a non-empty search goes back to page 1; clearing it keeps the page.
pub fn page_after_search(page: i32, search: &str) -> i32 {
    if search.is_empty() { page } else { 1 }
}

/// The list state of the Movies or TV Shows page.
pub(crate) struct MediaStore<T: Library> {
    pub list: RwSignal<Option<PagedResult<T>>>,
    pub search: RwSignal<String>,
    pub sort: RwSignal<SortState>,
    /// 1-based.
    pub page: RwSignal<i32>,
    pub summary: RwSignal<IncludeSummary>,
    pub loading: RwSignal<bool>,
    pub error: RwSignal<String>,
    /// 01 M9 "Translate multiple".
    pub select_mode: RwSignal<bool>,
    pub selected: RwSignal<Vec<i32>>,
    generation: RwSignal<u64>,
    summary_generation: RwSignal<u64>,
}

impl<T: Library> Clone for MediaStore<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Library> Copy for MediaStore<T> {}

impl<T: Library> MediaStore<T> {
    pub fn new() -> Self {
        Self {
            list: RwSignal::new(None),
            search: RwSignal::new(String::new()),
            sort: RwSignal::new(SortState::new("Title", true)),
            page: RwSignal::new(1),
            summary: RwSignal::new(IncludeSummary::default()),
            loading: RwSignal::new(false),
            error: RwSignal::new(String::new()),
            select_mode: RwSignal::new(false),
            selected: RwSignal::new(Vec::new()),
            generation: RwSignal::new(0),
            summary_generation: RwSignal::new(0),
        }
    }

    /// The query of the current search, sort and page.
    pub fn query(&self) -> ListQuery {
        let sort = self.sort.get_untracked();
        ListQuery {
            search_query: Some(self.search.get_untracked()),
            order_by: Some(sort.order_by),
            ascending: sort.ascending,
            page_number: self.page.get_untracked(),
            ..ListQuery::default()
        }
    }

    /// A (debounced) search edit (01 M1).
    pub fn set_search(&self, search: String) {
        self.page
            .set(page_after_search(self.page.get_untracked(), &search));
        self.search.set(search);
    }

    pub fn is_disposed(&self) -> bool {
        self.loading.is_disposed()
    }

    /// 01 M1, M4: only the latest request may change the list or its status.
    /// Returns true when a current list was refreshed (for reconnect drill-down reloads).
    pub async fn fetch(&self) -> bool {
        if self.is_disposed() {
            return false;
        }
        let generation = self.generation.get_untracked().wrapping_add(1);
        self.generation.set(generation);
        // Invalidate an older summary even while this list request is still pending.
        self.summary_generation.update(|n| *n = n.wrapping_add(1));
        self.loading.set(true);
        let result = T::fetch(&self.query()).await;
        if self.generation.try_get_untracked() != Some(generation) {
            return false;
        }
        let refreshed = match result {
            Ok(mut page) => {
                page.items.iter_mut().for_each(T::prepare);
                self.list.set(Some(page));
                self.error.set(String::new());
                self.fetch_summary().await;
                true
            }
            Err(e) => {
                self.error.set(e.message().to_owned());
                false
            }
        };
        if self.generation.try_get_untracked() != Some(generation) {
            return false;
        }
        self.loading.set(false);
        refreshed
    }

    /// 01 M4: a failed or superseded summary keeps the last current value.
    pub async fn fetch_summary(&self) {
        if self.is_disposed() {
            return;
        }
        let generation = self.summary_generation.get_untracked().wrapping_add(1);
        self.summary_generation.set(generation);
        let result = api::media::include_summary(T::MEDIA_TYPE).await;
        if self.summary_generation.try_get_untracked() == Some(generation)
            && let Ok(summary) = result
        {
            self.summary.set(summary);
        }
    }

    /// 01 M2: the flag changes locally at once, then `POST /api/media/include`, then the
    /// summary is refreshed. A failed save reloads the list so it shows the stored flags.
    pub async fn include(&self, media_type: MediaType, id: i32, include: bool) -> ApiResult<()> {
        if self.is_disposed() {
            return Ok(());
        }
        self.list.update(|list| {
            if let Some(list) = list {
                T::apply_include(&mut list.items, media_type, id, include);
            }
        });
        match api::media::include(media_type, id, include).await {
            Ok(_) => {
                self.fetch_summary().await;
                Ok(())
            }
            Err(e) => {
                self.fetch().await;
                Err(e)
            }
        }
    }

    /// 01 M3: `POST /api/media/include/all`, then the list is fetched again.
    pub async fn include_all(&self, include: bool) -> ApiResult<()> {
        if self.is_disposed() {
            return Ok(());
        }
        api::media::include_all(T::MEDIA_TYPE, include).await?;
        self.fetch().await;
        Ok(())
    }

    /// 01 M5: `POST /api/media/threshold`.
    pub async fn set_threshold(&self, id: i32, hours: i32) -> ApiResult<()> {
        if self.is_disposed() {
            return Ok(());
        }
        self.list.update(|list| {
            if let Some(item) = list
                .as_mut()
                .and_then(|l| l.items.iter_mut().find(|i| i.id() == id))
            {
                item.set_threshold(hours);
            }
        });
        api::media::threshold(T::MEDIA_TYPE, id, hours)
            .await
            .map(drop)
    }

    /// Ids on the current page.
    fn page_ids(&self) -> Vec<i32> {
        self.list.with_untracked(|l| {
            l.as_ref()
                .map(|l| l.items.iter().map(T::id).collect())
                .unwrap_or_default()
        })
    }

    pub fn is_selected(&self, id: i32) -> bool {
        self.selected.with(|s| s.contains(&id))
    }

    /// True when every item on the page is selected. Tracked.
    pub fn all_selected(&self) -> bool {
        let selected = self.selected.get();
        let ids: Vec<i32> = self.list.with(|l| {
            l.as_ref()
                .map(|l| l.items.iter().map(T::id).collect())
                .unwrap_or_default()
        });
        !ids.is_empty() && ids.iter().all(|id| selected.contains(id))
    }

    pub fn toggle_select(&self, id: i32) {
        self.selected
            .update(|s| match s.iter().position(|x| *x == id) {
                Some(i) => {
                    s.remove(i);
                }
                None => s.push(id),
            });
    }

    /// The select-all checkbox: selects the page, or clears when all are selected.
    pub fn toggle_select_all(&self) {
        if self.all_selected() {
            self.selected.set(Vec::new());
        } else {
            self.selected.set(self.page_ids());
        }
    }

    /// Enters or leaves select mode; leaving clears the selection.
    pub fn toggle_select_mode(&self) {
        let on = !self.select_mode.get_untracked();
        self.select_mode.set(on);
        if !on {
            self.selected.set(Vec::new());
        }
    }

    /// 01 M9: `POST /api/translate/bulk` for the selection, then active translations are
    /// reloaded and select mode ends. A failure keeps the selection.
    pub async fn bulk_translate(
        &self,
        translations: ActiveTranslations,
        target_language: &str,
    ) -> ApiResult<()> {
        if self.is_disposed() {
            return Ok(());
        }
        let request = BulkTranslationRequest {
            media_ids: self.selected.get_untracked(),
            target_language: target_language.to_owned(),
            media_type: T::MEDIA_TYPE,
        };
        api::translate::translate_bulk(&request).await?;
        if self.is_disposed() {
            return Ok(());
        }
        refresh_active(translations).await;
        if self.is_disposed() {
            return Ok(());
        }
        self.selected.set(Vec::new());
        self.select_mode.set(false);
        Ok(())
    }
}

/// A `{name, code}` entry of the `target_languages` setting (07).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Language {
    pub name: String,
    pub code: String,
}

/// The `target_languages` setting, parsed; invalid JSON reads as none.
pub fn parse_languages(json: &str) -> Vec<Language> {
    serde_json::from_str(json).unwrap_or_default()
}

/// The "Translate to …" choices (01 M8, M9). Tracked.
pub fn target_languages(settings: Settings) -> Vec<Language> {
    parse_languages(&settings.get(keys::TARGET_LANGUAGES))
}

/// 01 M8: `POST /api/translate/file` from a subtitle badge, then active translations are
/// reloaded. Returns the translation-request id.
pub async fn translate_subtitle(
    translations: ActiveTranslations,
    media_id: i32,
    media_type: MediaType,
    subtitle: &Subtitle,
    target_language: &str,
) -> ApiResult<i32> {
    let request = FileTranslationRequest {
        media_id,
        subtitle_path: subtitle.path.clone(),
        subtitle_format: subtitle.format.clone(),
        source_language: subtitle.language.clone(),
        target_language: target_language.to_owned(),
        media_type,
    };
    let id = api::translate::translate_file(&request).await?;
    refresh_active(translations).await;
    Ok(id)
}

/// Refresh global badges safely even if the app owner is disposed while awaiting.
async fn refresh_active(translations: ActiveTranslations) {
    if let Ok(items) = api::media::deliver("active", api::translations::active()).await {
        translations.set(items);
    }
}

/// 01 M8: where to go after a request, when `navigate_to_details_on_request` is on.
pub fn details_path(navigate: bool, request_id: i32) -> Option<String> {
    navigate.then(|| format!("/translations/{request_id}"))
}

/// 01 M11: the "Open details on request" toggle saves the setting.
pub async fn set_open_details(settings: Settings, on: bool) -> ApiResult<()> {
    settings
        .set(keys::NAVIGATE_TO_DETAILS_ON_REQUEST, &on.to_string())
        .await
}

/// 01 M7: `LANG`, plus ` - CAPTION` when there is a caption.
pub fn badge_text(subtitle: &Subtitle) -> String {
    let language = subtitle.language.to_uppercase();
    if subtitle.caption.is_empty() {
        language
    } else {
        format!("{language} - {}", subtitle.caption.to_uppercase())
    }
}

fn sort_by_language(subtitles: &mut [Subtitle]) {
    subtitles.sort_by_key(|s| s.language.to_lowercase());
}

/// 01 M6: the season's subtitles that belong to an episode: the file name contains the
/// episode's file name (case-insensitive) and the language is non-empty; by language.
pub fn episode_subtitles(subtitles: &[Subtitle], file_name: Option<&str>) -> Vec<Subtitle> {
    let Some(file_name) = file_name.filter(|f| !f.is_empty()) else {
        return Vec::new();
    };
    let file_name = file_name.to_lowercase();
    let mut matched: Vec<Subtitle> = subtitles
        .iter()
        .filter(|s| {
            s.file_name.to_lowercase().contains(&file_name) && !s.language.trim().is_empty()
        })
        .cloned()
        .collect();
    sort_by_language(&mut matched);
    matched
}

/// 01 M6: `POST /api/subtitle/all` for an expanded season; a season without a path has
/// nothing to load.
pub async fn season_subtitles(path: Option<&str>) -> ApiResult<Vec<Subtitle>> {
    match path.filter(|p| !p.is_empty()) {
        Some(path) => api::media::subtitles(path).await,
        None => Ok(Vec::new()),
    }
}

/// 01 M6: season 0 is "Specials".
pub fn season_label(season_number: i32) -> String {
    if season_number == 0 {
        "Specials".to_owned()
    } else {
        format!("Season {season_number}")
    }
}

/// Running and pending translations of one item (01 M10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Activity {
    pub running: usize,
    pub pending: usize,
}

impl Activity {
    fn of<'a>(items: impl Iterator<Item = &'a ActiveTranslation>) -> Self {
        items.fold(Self::default(), |mut a, t| {
            match t.status {
                TranslationStatus::InProgress => a.running += 1,
                TranslationStatus::Pending => a.pending += 1,
                _ => {}
            }
            a
        })
    }

    /// The badges: `(text, title)` for "N running" and "N pending", when non-zero.
    pub fn badges(&self) -> Vec<(String, String)> {
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        let mut out = Vec::new();
        if self.running > 0 {
            out.push((
                format!("{} running", self.running),
                format!(
                    "{} translation{} in progress",
                    self.running,
                    plural(self.running)
                ),
            ));
        }
        if self.pending > 0 {
            out.push((
                format!("{} pending", self.pending),
                format!(
                    "{} translation{} pending",
                    self.pending,
                    plural(self.pending)
                ),
            ));
        }
        out
    }
}

/// 01 M10: active translations of one movie or episode.
pub fn item_activity(items: &[ActiveTranslation], media_type: MediaType, id: i32) -> Activity {
    Activity::of(
        items
            .iter()
            .filter(|t| t.media_type == media_type && t.media_id == Some(id)),
    )
}

/// 01 M10: a show aggregates its own entries and those of its seasons and episodes.
pub fn show_activity(items: &[ActiveTranslation], show: &ShowResponse) -> Activity {
    let belongs = |t: &&ActiveTranslation| {
        let Some(id) = t.media_id else {
            return false;
        };
        match t.media_type {
            MediaType::Show => id == show.id,
            MediaType::Season => show.seasons.iter().any(|s| s.id == id),
            MediaType::Episode => show
                .seasons
                .iter()
                .flat_map(|s| &s.episodes)
                .any(|e| e.id == id),
            MediaType::Movie => false,
        }
    };
    Activity::of(items.iter().filter(belongs))
}

/// The threshold input's value: a whole number of hours (01 M5); blank or not a whole
/// number sends nothing.
pub fn parse_hours(value: &str) -> Option<i32> {
    value.trim().parse().ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::api::media::test_support::{hold, poll};
    use crate::api::transport::fake;
    use crate::state::AppState;
    use serde_json::json;
    use std::{pin::pin, task::Poll};

    pub const MOVIES: &str = r#"{
        "items": [
            {"id": 1, "radarrId": 1, "title": "Inception", "fileName": "Inception.2010",
             "path": "/movies/Inception (2010)", "dateAdded": "2021-03-04T05:06:07Z",
             "images": [{"id": 1, "type": "poster", "path": "/MediaCover/1/poster.jpg", "movieId": 1}],
             "subtitles": [
                {"path": "/movies/Inception (2010)/Inception.2010.fr.ass", "fileName": "Inception.2010.fr",
                 "language": "fr", "caption": "", "format": ".ass", "isEmbedded": false},
                {"path": "/movies/Inception (2010)/Inception.2010.en.sdh.srt", "fileName": "Inception.2010.en.sdh",
                 "language": "en", "caption": "sdh", "format": ".srt", "isEmbedded": false}
             ],
             "includeInTranslation": true, "translationAgeThreshold": 12},
            {"id": 2, "radarrId": 2, "title": "The Matrix", "fileName": "The.Matrix.1999",
             "path": "/movies/The Matrix (1999)", "images": [], "subtitles": [],
             "includeInTranslation": false}
        ],
        "totalCount": 2, "pageNumber": 1, "pageSize": 20
    }"#;

    pub const SHOWS: &str = r#"{
        "items": [
            {"id": 1, "sonarrId": 10, "title": "Breaking Bad", "path": "/tv/Breaking Bad",
             "images": [{"id": 7, "type": "poster", "path": "/MediaCover/10/poster.jpg", "showId": 1}],
             "includeInTranslation": true,
             "seasons": [
                {"id": 1, "seasonNumber": 1, "path": "/tv/Breaking Bad/Season 01", "includeInTranslation": true,
                 "episodes": [
                    {"id": 1, "sonarrId": 101, "episodeNumber": 1, "title": "Pilot",
                     "fileName": "Breaking.Bad.S01E01", "path": "/tv/Breaking Bad/Season 01", "includeInTranslation": true},
                    {"id": 2, "sonarrId": 102, "episodeNumber": 2, "title": "Cat's in the Bag...",
                     "fileName": "Breaking.Bad.S01E02", "path": "/tv/Breaking Bad/Season 01", "includeInTranslation": true}
                 ]},
                {"id": 2, "seasonNumber": 0, "path": "", "includeInTranslation": true, "episodes": []}
             ]},
            {"id": 2, "sonarrId": 11, "title": "Dark", "path": "/tv/Dark", "images": [],
             "includeInTranslation": true,
             "seasons": [
                {"id": 4, "seasonNumber": 1, "path": "/tv/Dark/Season 01", "includeInTranslation": true,
                 "episodes": [
                    {"id": 3, "sonarrId": 301, "episodeNumber": 1, "title": "Secrets",
                     "fileName": "Dark.S01E01", "includeInTranslation": true}
                 ]}
             ]}
        ],
        "totalCount": 2, "pageNumber": 1, "pageSize": 20
    }"#;

    fn subtitle(file_name: &str, language: &str, caption: &str, embedded: bool) -> Subtitle {
        Subtitle {
            path: format!("/media/{file_name}.srt"),
            file_name: file_name.to_owned(),
            language: language.to_owned(),
            caption: caption.to_owned(),
            format: ".srt".to_owned(),
            is_embedded: embedded,
        }
    }

    fn active(
        media_type: MediaType,
        id: Option<i32>,
        status: TranslationStatus,
    ) -> ActiveTranslation {
        ActiveTranslation {
            media_id: id,
            media_type,
            status,
        }
    }

    pub fn shows() -> Vec<ShowResponse> {
        serde_json::from_str::<PagedResult<ShowResponse>>(SHOWS)
            .unwrap()
            .items
    }

    // 01 M1: the list call carries page, search, sort and direction; then the summary.
    #[test]
    fn m1_fetch_list_then_summary() {
        fake::respond(
            "GET api/media/movies?pageNumber=1&searchQuery=incep&orderBy=DateAdded&ascending=false",
            200,
            MOVIES,
        );
        fake::respond(
            "GET api/media/include/summary?mediaType=Movie",
            200,
            r#"{"included":1,"total":2}"#,
        );
        let store = MediaStore::<MovieResponse>::new();
        store.page.set(3);
        store.sort.set(SortState::new("DateAdded", false));
        store.set_search("incep".to_owned());
        assert_eq!(store.page.get_untracked(), 1);
        fake::block_on(store.fetch());
        assert_eq!(
            fake::lines(),
            [
                "GET api/media/movies?pageNumber=1&searchQuery=incep&orderBy=DateAdded&ascending=false",
                "GET api/media/include/summary?mediaType=Movie"
            ]
        );
        let list = store.list.get_untracked().unwrap();
        assert_eq!(list.total_count, 2);
        assert_eq!(list.items[0].title, "Inception");
        assert_eq!(
            store.summary.get_untracked(),
            IncludeSummary {
                included: 1,
                total: 2
            }
        );
        assert!(!store.loading.get_untracked());
        assert_eq!(store.error.get_untracked(), "");
    }

    // 01 M1/G3: old success AND failure responses must not replace a newer page.
    #[test]
    fn m1_out_of_order_list_responses() {
        for status in [200, 500] {
            let owner = Owner::new();
            let store = owner.with(MediaStore::<MovieResponse>::new);
            fake::respond(
                "GET api/media/movies?pageNumber=1&orderBy=Title&ascending=true",
                status,
                if status == 200 {
                    MOVIES
                } else {
                    r#"{"message":"obsolete error"}"#
                },
            );
            let old_release = hold("movies");
            let mut old = pin!(store.fetch());
            assert!(poll(old.as_mut()).is_pending());

            store.page.set(2);
            let latest = MOVIES
                .replace("Inception", "Newest result")
                .replace("\"pageNumber\": 1", "\"pageNumber\": 2");
            fake::respond(
                "GET api/media/movies?pageNumber=2&orderBy=Title&ascending=true",
                200,
                &latest,
            );
            fake::respond(
                "GET api/media/include/summary?mediaType=Movie",
                200,
                r#"{"included":2,"total":2}"#,
            );
            assert!(fake::block_on(store.fetch()));
            old_release.set(true);
            assert_eq!(poll(old.as_mut()), Poll::Ready(false));
            let page = store.list.get_untracked().unwrap();
            assert_eq!(page.page_number, 2);
            assert_eq!(page.items[0].title, "Newest result");
            assert_eq!(store.summary.get_untracked().included, 2);
            assert_eq!(store.error.get_untracked(), "");
            assert!(!store.loading.get_untracked());
            owner.cleanup();
        }
    }

    // 01 M1: superseded responses cannot clear a current request's loading/error state.
    #[test]
    fn m1_obsolete_response_keeps_current_status() {
        let store = MediaStore::<MovieResponse>::new();
        fake::respond(
            "GET api/media/movies?pageNumber=1&orderBy=Title&ascending=true",
            500,
            r#"{"message":"old error"}"#,
        );
        let old_release = hold("movies");
        let mut old = pin!(store.fetch());
        assert!(poll(old.as_mut()).is_pending());
        store.set_search("new search".to_owned());
        fake::respond(
            "GET api/media/movies?pageNumber=1&searchQuery=new%20search&orderBy=Title&ascending=true",
            500,
            r#"{"message":"current error"}"#,
        );
        let new_release = hold("movies");
        let mut new = pin!(store.fetch());
        assert!(poll(new.as_mut()).is_pending());
        store.error.set("existing error".to_owned());
        old_release.set(true);
        assert_eq!(poll(old.as_mut()), Poll::Ready(false));
        assert!(store.loading.get_untracked());
        assert_eq!(store.error.get_untracked(), "existing error");
        new_release.set(true);
        assert_eq!(poll(new.as_mut()), Poll::Ready(false));
        assert!(!store.loading.get_untracked());
        assert_eq!(store.error.get_untracked(), "current error");
    }

    // 01 M1/M4: an older summary cannot overwrite the latest list's summary or status.
    #[test]
    fn m4_obsolete_summary_is_discarded() {
        let store = MediaStore::<MovieResponse>::new();
        for included in [1, 2] {
            fake::respond(
                "GET api/media/movies?pageNumber=1&orderBy=Title&ascending=true",
                200,
                MOVIES,
            );
            fake::respond(
                "GET api/media/include/summary?mediaType=Movie",
                200,
                &format!(r#"{{"included":{included},"total":2}}"#),
            );
        }
        let release = hold("summary");
        let mut old = pin!(store.fetch());
        assert!(poll(old.as_mut()).is_pending());
        assert!(fake::block_on(store.fetch()));
        release.set(true);
        assert_eq!(poll(old.as_mut()), Poll::Ready(false));
        assert_eq!(store.summary.get_untracked().included, 2);
        assert!(!store.loading.get_untracked());
    }

    // 01 M1/M4: navigation during either stage of a pending load disposes its signals.
    #[test]
    fn media_load_survives_disposal() {
        for endpoint in ["movies", "summary"] {
            let owner = Owner::new();
            let store = owner.with(MediaStore::<MovieResponse>::new);
            fake::respond(
                "GET api/media/movies?pageNumber=1&orderBy=Title&ascending=true",
                200,
                MOVIES,
            );
            if endpoint == "summary" {
                fake::respond(
                    "GET api/media/include/summary?mediaType=Movie",
                    200,
                    r#"{"included":1,"total":2}"#,
                );
            }
            let release = hold(endpoint);
            let mut load = pin!(store.fetch());
            assert!(poll(load.as_mut()).is_pending());
            let count = fake::calls().len();
            owner.cleanup();
            assert!(store.is_disposed());
            release.set(true);
            assert_eq!(poll(load.as_mut()), Poll::Ready(false));
            assert_eq!(fake::calls().len(), count);
        }
    }

    // 01 M2/M3/M9: pending actions must not reload or access selection after navigation.
    #[test]
    fn media_actions_survive_disposal() {
        for action in ["include", "include_all", "translate_bulk"] {
            for status in [200, 500] {
                let owner = Owner::new();
                let (store, app) =
                    owner.with(|| (MediaStore::<MovieResponse>::new(), AppState::for_tests()));
                store.selected.set(vec![1]);
                let path = match action {
                    "include" => "POST api/media/include",
                    "include_all" => "POST api/media/include/all",
                    _ => "POST api/translate/bulk",
                };
                fake::respond(
                    path,
                    status,
                    if status == 200 {
                        "true"
                    } else {
                        r#"{"message":"failed"}"#
                    },
                );
                let release = hold(action);
                let mut pending = pin!(async {
                    match action {
                        "include" => store.include(MediaType::Movie, 1, true).await,
                        "include_all" => store.include_all(true).await,
                        _ => store.bulk_translate(app.translations, "nl").await,
                    }
                });
                assert!(poll(pending.as_mut()).is_pending());
                let count = fake::calls().len();
                owner.cleanup();
                release.set(true);
                assert!(poll(pending.as_mut()).is_ready());
                assert_eq!(fake::calls().len(), count);
            }
        }
    }

    // 01 M8/M9: the page and even the app can disappear during active badge refresh.
    #[test]
    fn translation_refresh_survives_disposal() {
        for bulk in [false, true] {
            let owner = Owner::new();
            let (store, app) =
                owner.with(|| (MediaStore::<MovieResponse>::new(), AppState::for_tests()));
            store.selected.set(vec![1]);
            fake::respond("POST api/translate/file", 200, r#"{"jobId":42}"#);
            fake::respond("POST api/translate/bulk", 200, "");
            fake::respond("GET api/translationRequest/active", 200, "[]");
            let release = hold("active");
            let subtitle = subtitle("film.en", "en", "", false);
            let mut request = pin!(async {
                if bulk {
                    store.bulk_translate(app.translations, "nl").await
                } else {
                    translate_subtitle(app.translations, 1, MediaType::Movie, &subtitle, "nl")
                        .await
                        .map(drop)
                }
            });
            assert!(poll(request.as_mut()).is_pending());
            owner.cleanup();
            release.set(true);
            assert!(matches!(poll(request.as_mut()), Poll::Ready(Ok(()))));
        }
    }

    // 01 M1: a failed list shows the server message and keeps the last list.
    #[test]
    fn m1_fetch_error_shows_message() {
        fake::set_location("/movies");
        fake::respond(
            "GET api/media/shows?pageNumber=1&orderBy=Title&ascending=true",
            500,
            r#"{"message":"Sonarr unreachable"}"#,
        );
        let store = MediaStore::<ShowResponse>::new();
        fake::block_on(store.fetch());
        assert_eq!(store.error.get_untracked(), "Sonarr unreachable");
        assert!(store.list.get_untracked().is_none());
        assert_eq!(fake::lines().len(), 1);
    }

    // 01 M1: a non-empty search resets to page 1; clearing it (or paging) keeps the page.
    #[test]
    fn search_resets_to_first_page() {
        assert_eq!(page_after_search(4, "dark"), 1);
        assert_eq!(page_after_search(4, ""), 4);
        let store = MediaStore::<ShowResponse>::new();
        store.page.set(5);
        store.set_search(String::new());
        assert_eq!(store.page.get_untracked(), 5);
        store.set_search("d".to_owned());
        assert_eq!(store.page.get_untracked(), 1);
        store.page.set(2);
        assert_eq!(store.query().page_number, 2);
        assert_eq!(store.query().search_query.as_deref(), Some("d"));
    }

    // 01 M2: a movie toggle saves `{mediaType,id,include}` and refreshes the summary.
    #[test]
    fn m2_include_one_movie() {
        fake::respond(
            "GET api/media/movies?pageNumber=1&orderBy=Title&ascending=true",
            200,
            MOVIES,
        );
        fake::respond("POST api/media/include", 200, "true");
        fake::respond(
            "GET api/media/include/summary?mediaType=Movie",
            200,
            r#"{"included":2,"total":2}"#,
        );
        fake::respond(
            "GET api/media/include/summary?mediaType=Movie",
            200,
            r#"{"included":2,"total":2}"#,
        );
        let store = MediaStore::<MovieResponse>::new();
        fake::block_on(store.fetch());
        fake::block_on(store.include(MediaType::Movie, 2, true)).unwrap();
        let calls = fake::calls();
        assert_eq!(calls[2].line(), "POST api/media/include");
        assert_eq!(
            calls[2].json(),
            json!({"mediaType": "Movie", "id": 2, "include": true})
        );
        assert_eq!(
            calls[3].line(),
            "GET api/media/include/summary?mediaType=Movie"
        );
        assert!(store.list.get_untracked().unwrap().items[1].include_in_translation);
        assert_eq!(store.summary.get_untracked().included, 2);
    }

    // 01 M2: show, season and episode toggles cascade locally as the server does.
    #[test]
    fn m2_include_cascades_for_shows() {
        fake::respond(
            "GET api/media/shows?pageNumber=1&orderBy=Title&ascending=true",
            200,
            SHOWS,
        );
        for _ in 0..3 {
            fake::respond("POST api/media/include", 200, "true");
        }
        let store = MediaStore::<ShowResponse>::new();
        fake::block_on(store.fetch());
        fake::block_on(store.include(MediaType::Show, 1, false)).unwrap();
        fake::block_on(store.include(MediaType::Season, 1, true)).unwrap();
        fake::block_on(store.include(MediaType::Episode, 2, false)).unwrap();
        let bodies: Vec<_> = fake::calls()
            .into_iter()
            .filter(|c| c.line() == "POST api/media/include")
            .map(|c| c.json())
            .collect();
        assert_eq!(
            bodies,
            [
                json!({"mediaType": "Show", "id": 1, "include": false}),
                json!({"mediaType": "Season", "id": 1, "include": true}),
                json!({"mediaType": "Episode", "id": 2, "include": false}),
            ]
        );
        let show = &store.list.get_untracked().unwrap().items[0];
        assert!(!show.include_in_translation);
        assert!(show.seasons[0].include_in_translation);
        assert!(show.seasons[0].episodes[0].include_in_translation);
        assert!(!show.seasons[0].episodes[1].include_in_translation);
        assert!(!show.seasons[1].include_in_translation);
    }

    // 01 M2: a failed save reloads the list so the toggle shows the stored flag.
    #[test]
    fn m2_failed_include_reloads() {
        fake::set_location("/movies");
        let list = "GET api/media/movies?pageNumber=1&orderBy=Title&ascending=true";
        fake::respond(list, 200, MOVIES);
        fake::respond("POST api/media/include", 500, r#"{"message":"db locked"}"#);
        fake::respond(list, 200, MOVIES);
        let store = MediaStore::<MovieResponse>::new();
        fake::block_on(store.fetch());
        let err = fake::block_on(store.include(MediaType::Movie, 1, false)).unwrap_err();
        assert_eq!(err.message(), "db locked");
        assert!(store.list.get_untracked().unwrap().items[0].include_in_translation);
        assert_eq!(fake::lines().iter().filter(|l| *l == list).count(), 2);
    }

    // 01 M2: the pure cascade rules.
    #[test]
    fn cascade_rules() {
        let mut items = shows();
        cascade_include(&mut items, MediaType::Season, 4, false);
        assert!(!items[1].seasons[0].include_in_translation);
        assert!(!items[1].seasons[0].episodes[0].include_in_translation);
        assert!(items[1].include_in_translation);
        assert!(items[0].seasons[0].episodes[0].include_in_translation);
        cascade_include(&mut items, MediaType::Show, 2, true);
        assert!(items[1].seasons[0].episodes[0].include_in_translation);
        cascade_include(&mut items, MediaType::Episode, 1, false);
        assert!(!items[0].seasons[0].episodes[0].include_in_translation);
        assert!(items[0].seasons[0].include_in_translation);
        assert!(items[0].seasons[0].episodes[1].include_in_translation);
        // Ids are per type: show 1 is not season 1.
        cascade_include(&mut items, MediaType::Show, 1, false);
        assert!(items[1].include_in_translation);
    }

    // 01 M3: include all / exclude all, then the list is fetched again.
    #[test]
    fn m3_include_all_refetches() {
        fake::respond("POST api/media/include/all", 200, "true");
        fake::respond(
            "GET api/media/shows?pageNumber=1&orderBy=Title&ascending=true",
            200,
            SHOWS,
        );
        fake::respond(
            "GET api/media/include/summary?mediaType=Show",
            200,
            r#"{"included":0,"total":2}"#,
        );
        let store = MediaStore::<ShowResponse>::new();
        fake::block_on(store.include_all(false)).unwrap();
        assert_eq!(
            fake::lines(),
            [
                "POST api/media/include/all",
                "GET api/media/shows?pageNumber=1&orderBy=Title&ascending=true",
                "GET api/media/include/summary?mediaType=Show"
            ]
        );
        assert_eq!(
            fake::calls()[0].json(),
            json!({"mediaType": "Show", "include": false})
        );
        assert_eq!(
            store.summary.get_untracked(),
            IncludeSummary {
                included: 0,
                total: 2
            }
        );
    }

    // 01 M4: "X/Y included" from the summary of the page's media type.
    #[test]
    fn m4_include_summary() {
        fake::respond(
            "GET api/media/include/summary?mediaType=Show",
            200,
            r#"{"included":1,"total":2}"#,
        );
        let store = MediaStore::<ShowResponse>::new();
        fake::block_on(store.fetch_summary());
        assert_eq!(
            fake::lines(),
            ["GET api/media/include/summary?mediaType=Show"]
        );
        assert_eq!(
            store.summary.get_untracked(),
            IncludeSummary {
                included: 1,
                total: 2
            }
        );
        // A failed summary keeps the last one.
        fake::set_location("/shows");
        fake::respond("GET api/media/include/summary?mediaType=Show", 500, "");
        fake::block_on(store.fetch_summary());
        assert_eq!(store.summary.get_untracked().total, 2);
    }

    // 01 M5: per-item delay in hours (Movie or Show).
    #[test]
    fn m5_threshold() {
        fake::respond(
            "GET api/media/movies?pageNumber=1&orderBy=Title&ascending=true",
            200,
            MOVIES,
        );
        fake::respond(
            "GET api/media/include/summary?mediaType=Movie",
            200,
            r#"{"included":1,"total":2}"#,
        );
        fake::respond("POST api/media/threshold", 200, "true");
        fake::respond("POST api/media/threshold", 200, "true");
        let store = MediaStore::<MovieResponse>::new();
        fake::block_on(store.fetch());
        fake::block_on(store.set_threshold(2, 48)).unwrap();
        assert_eq!(
            fake::calls()[2].json(),
            json!({"mediaType": "Movie", "id": 2, "hours": 48})
        );
        assert_eq!(
            store.list.get_untracked().unwrap().items[1].translation_age_threshold,
            Some(48)
        );
        let shows = MediaStore::<ShowResponse>::new();
        fake::block_on(shows.set_threshold(1, 12)).unwrap();
        assert_eq!(
            fake::calls()[3].json(),
            json!({"mediaType": "Show", "id": 1, "hours": 12})
        );
        assert_eq!(parse_hours(" 24 "), Some(24));
        assert_eq!(parse_hours(""), None);
        assert_eq!(parse_hours("1.5"), None);
    }

    // 01 M6: expanding a season loads its subtitles (no call without a path); episodes get
    // the badges whose file name contains theirs, with a language, sorted by language.
    #[test]
    fn m6_season_subtitles() {
        fake::respond(
            "POST api/subtitle/all",
            200,
            r#"[
                {"path": "/tv/BB/Season 01/Breaking.Bad.S01E02.en.srt", "fileName": "Breaking.Bad.S01E02.en",
                 "language": "en", "caption": "", "format": ".srt", "isEmbedded": false},
                {"path": "/tv/BB/Season 01/Breaking.Bad.S01E01.en.srt", "fileName": "Breaking.Bad.S01E01.en",
                 "language": "en", "caption": "", "format": ".srt", "isEmbedded": false},
                {"path": "/tv/BB/Season 01/breaking.bad.s01e02.de.ass", "fileName": "breaking.bad.s01e02.de",
                 "language": "de", "caption": "", "format": ".ass", "isEmbedded": false},
                {"path": "/tv/BB/Season 01/Breaking.Bad.S01E02.srt", "fileName": "Breaking.Bad.S01E02",
                 "language": " ", "caption": "", "format": ".srt", "isEmbedded": false}
            ]"#,
        );
        let subs = fake::block_on(season_subtitles(Some("/tv/BB/Season 01"))).unwrap();
        assert_eq!(fake::lines(), ["POST api/subtitle/all"]);
        assert_eq!(fake::calls()[0].json(), json!({"path": "/tv/BB/Season 01"}));
        let e2 = episode_subtitles(&subs, Some("Breaking.Bad.S01E02"));
        assert_eq!(
            e2.iter().map(|s| s.language.as_str()).collect::<Vec<_>>(),
            ["de", "en"]
        );
        assert_eq!(
            episode_subtitles(&subs, Some("Breaking.Bad.S01E01")).len(),
            1
        );
        assert!(episode_subtitles(&subs, None).is_empty());

        assert!(
            fake::block_on(season_subtitles(Some("")))
                .unwrap()
                .is_empty()
        );
        assert!(fake::block_on(season_subtitles(None)).unwrap().is_empty());
        assert_eq!(fake::lines().len(), 1);

        assert_eq!(season_label(0), "Specials");
        assert_eq!(season_label(2), "Season 2");
    }

    // 01 M7: `LANG` plus ` - CAPTION`; movie subtitles come sorted by language.
    #[test]
    fn m7_badge_text() {
        assert_eq!(badge_text(&subtitle("a", "en", "", false)), "EN");
        assert_eq!(
            badge_text(&subtitle("a", "pt-br", "sdh", true)),
            "PT-BR - SDH"
        );
        let mut list: PagedResult<MovieResponse> = serde_json::from_str(MOVIES).unwrap();
        list.items[0].prepare();
        let langs: Vec<_> = list.items[0]
            .subtitles
            .iter()
            .map(|s| s.language.clone())
            .collect();
        assert_eq!(langs, ["en", "fr"]);
    }

    // 01 M8: translate one subtitle, reload active translations, then the details route
    // only when `navigate_to_details_on_request` is on.
    #[test]
    fn m8_translate_one_subtitle() {
        fake::respond("POST api/translate/file", 200, r#"{"jobId":42}"#);
        fake::respond(
            "GET api/translationRequest/active",
            200,
            r#"[{"mediaId":3,"mediaType":"Episode","status":"Pending"}]"#,
        );
        let app = AppState::for_tests();
        let sub = Subtitle {
            path: "/tv/Dark/Season 01/Dark.S01E01.en.cc.srt".into(),
            file_name: "Dark.S01E01.en.cc".into(),
            language: "en".into(),
            caption: "cc".into(),
            format: ".srt".into(),
            is_embedded: false,
        };
        let id = fake::block_on(translate_subtitle(
            app.translations,
            3,
            MediaType::Episode,
            &sub,
            "nl",
        ))
        .unwrap();
        assert_eq!(id, 42);
        assert_eq!(
            fake::lines(),
            [
                "POST api/translate/file",
                "GET api/translationRequest/active"
            ]
        );
        assert_eq!(
            fake::calls()[0].json(),
            json!({
                "mediaId": 3,
                "subtitlePath": "/tv/Dark/Season 01/Dark.S01E01.en.cc.srt",
                "subtitleFormat": ".srt",
                "sourceLanguage": "en",
                "targetLanguage": "nl",
                "mediaType": "Episode"
            })
        );
        assert_eq!(app.translations.count(), 1);
        assert_eq!(details_path(true, 42).as_deref(), Some("/translations/42"));
        assert_eq!(details_path(false, 42), None);

        app.settings.store(
            keys::TARGET_LANGUAGES,
            r#"[{"name":"Dutch","code":"nl"},{"name":"German","code":"de"}]"#,
        );
        let codes: Vec<_> = target_languages(app.settings)
            .into_iter()
            .map(|l| l.code)
            .collect();
        assert_eq!(codes, ["nl", "de"]);
        assert!(parse_languages("not json").is_empty());
    }

    // 01 M9: select mode, select-all, bulk translate, then the selection is cleared.
    #[test]
    fn m9_bulk_translate() {
        fake::respond(
            "GET api/media/movies?pageNumber=1&orderBy=Title&ascending=true",
            200,
            MOVIES,
        );
        fake::respond("POST api/translate/bulk", 200, "");
        fake::respond("GET api/translationRequest/active", 200, "[]");
        let app = AppState::for_tests();
        let store = MediaStore::<MovieResponse>::new();
        fake::block_on(store.fetch());
        store.toggle_select_mode();
        store.toggle_select(2);
        assert!(!store.all_selected());
        store.toggle_select_all();
        assert!(store.all_selected());
        assert_eq!(store.selected.get_untracked(), [1, 2]);
        store.toggle_select_all();
        assert!(store.selected.get_untracked().is_empty());
        store.toggle_select(2);
        store.toggle_select(1);
        fake::block_on(store.bulk_translate(app.translations, "de")).unwrap();
        let calls = fake::calls();
        let bulk = calls
            .iter()
            .find(|c| c.line() == "POST api/translate/bulk")
            .unwrap();
        assert_eq!(
            bulk.json(),
            json!({"mediaIds": [2, 1], "targetLanguage": "de", "mediaType": "Movie"})
        );
        assert_eq!(
            calls.last().unwrap().line(),
            "GET api/translationRequest/active"
        );
        assert!(store.selected.get_untracked().is_empty());
        assert!(!store.select_mode.get_untracked());
    }

    // 01 M9: a failed bulk request (500 `{error}`) keeps the selection and select mode.
    #[test]
    fn m9_bulk_translate_failure_keeps_selection() {
        fake::set_location("/shows");
        fake::respond(
            "POST api/translate/bulk",
            500,
            r#"{"error":"no subtitles"}"#,
        );
        let app = AppState::for_tests();
        let store = MediaStore::<ShowResponse>::new();
        store.toggle_select_mode();
        store.toggle_select(1);
        let err = fake::block_on(store.bulk_translate(app.translations, "de")).unwrap_err();
        assert_eq!(err.message(), "no subtitles");
        assert_eq!(fake::calls()[0].json()["mediaType"], "Show");
        assert_eq!(store.selected.get_untracked(), [1]);
        assert!(store.select_mode.get_untracked());
        // Leaving select mode clears the selection.
        store.toggle_select_mode();
        assert!(store.selected.get_untracked().is_empty());
    }

    // 01 M10: per-item counts match type and id.
    #[test]
    fn m10_item_activity() {
        let items = [
            active(MediaType::Movie, Some(1), TranslationStatus::InProgress),
            active(MediaType::Movie, Some(1), TranslationStatus::Pending),
            active(MediaType::Movie, Some(1), TranslationStatus::Pending),
            active(MediaType::Episode, Some(1), TranslationStatus::Pending),
            active(MediaType::Movie, Some(2), TranslationStatus::Pending),
            active(MediaType::Movie, None, TranslationStatus::Pending),
        ];
        assert_eq!(
            item_activity(&items, MediaType::Movie, 1),
            Activity {
                running: 1,
                pending: 2
            }
        );
        assert_eq!(item_activity(&items, MediaType::Episode, 1).pending, 1);
        assert_eq!(
            item_activity(&items, MediaType::Movie, 3),
            Activity::default()
        );
    }

    // 01 M10: a show aggregates its own, its seasons' and its episodes' entries.
    #[test]
    fn m10_show_activity_aggregates() {
        let shows = shows();
        let items = [
            active(MediaType::Show, Some(1), TranslationStatus::Pending),
            active(MediaType::Season, Some(2), TranslationStatus::Pending),
            active(MediaType::Episode, Some(1), TranslationStatus::InProgress),
            active(MediaType::Episode, Some(2), TranslationStatus::InProgress),
            // Dark's episode, and a movie with the same id as the show.
            active(MediaType::Episode, Some(3), TranslationStatus::InProgress),
            active(MediaType::Movie, Some(1), TranslationStatus::InProgress),
            active(MediaType::Episode, None, TranslationStatus::Pending),
        ];
        assert_eq!(
            show_activity(&items, &shows[0]),
            Activity {
                running: 2,
                pending: 2
            }
        );
        assert_eq!(
            show_activity(&items, &shows[1]),
            Activity {
                running: 1,
                pending: 0
            }
        );
    }

    // 01 M10: "N running / N pending" badges, hidden at zero.
    #[test]
    fn m10_badge_texts() {
        assert!(Activity::default().badges().is_empty());
        assert_eq!(
            Activity {
                running: 1,
                pending: 3
            }
            .badges(),
            [
                (
                    "1 running".to_owned(),
                    "1 translation in progress".to_owned()
                ),
                ("3 pending".to_owned(), "3 translations pending".to_owned()),
            ]
        );
    }

    // 01 M11: the toggle saves `navigate_to_details_on_request`.
    #[test]
    fn m11_open_details_toggle() {
        fake::respond("POST api/setting", 200, "");
        let app = AppState::for_tests();
        fake::block_on(set_open_details(app.settings, true)).unwrap();
        assert_eq!(fake::lines(), ["POST api/setting"]);
        assert_eq!(
            fake::calls()[0].json(),
            json!({"key": "navigate_to_details_on_request", "value": "true"})
        );
        assert!(app.settings.is_true(keys::NAVIGATE_TO_DETAILS_ON_REQUEST));
    }
}
