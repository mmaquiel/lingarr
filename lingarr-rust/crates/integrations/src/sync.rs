use crate::{PathMapper, RadarrClient, SonarrClient, models::*, normalize};
use chrono::{DateTime, NaiveDateTime, Utc};
use futures::future::BoxFuture;
use lingarr_core::{
    arr::MediaSync,
    error::{LingarrError, Result},
    settings::{self, SettingsStore},
};
use lingarr_db::entities::{episodes, images, movies, seasons, shows};
use lingarr_types::enums::MediaType;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, DatabaseTransaction, EntityTrait,
    IntoActiveModel, JoinType, QueryFilter, QuerySelect, RelationTrait, Set, TransactionTrait,
};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

const BATCH_SIZE: usize = 100;

/// Counts for a committed sync. Parent counts refer to movies or shows; child
/// upserts are counted separately. Unconfigured syncs have `configured == false`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncSummary {
    pub configured: bool,
    pub inserted: u64,
    pub updated: u64,
    pub removed: u64,
    pub skipped: u64,
    pub seasons: u64,
    pub episodes: u64,
    pub episodes_removed: u64,
    pub images_inserted: u64,
    pub images_updated: u64,
    pub images_removed: u64,
    pub batches: u64,
}

fn date(value: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .map(|v| v.with_timezone(&Utc))
        .or_else(|_| {
            NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.f").map(|v| v.and_utc())
        })
        .map_err(|_| LingarrError::InvalidInput("Invalid integration date".into()))
}

fn directory(path: &str) -> String {
    match path.rsplit_once('/') {
        Some(("", _)) => "/".into(),
        Some((dir, _)) => dir.into(),
        None => String::new(),
    }
}
fn file_name(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or_default();
    name.rsplit_once('.').map_or(name, |(stem, _)| stem).into()
}

async fn finish<T>(tx: DatabaseTransaction, result: Result<T>) -> Result<T> {
    match result {
        Ok(value) => {
            tx.commit().await.map_err(LingarrError::database)?;
            Ok(value)
        }
        Err(err) => {
            tx.rollback().await.map_err(LingarrError::database)?;
            Err(err)
        }
    }
}

async fn sync_images(
    tx: &DatabaseTransaction,
    kind: MediaType,
    id: i32,
    source: Option<&[IntegrationImage]>,
    counts: &mut SyncSummary,
) -> Result<()> {
    let Some(source) = source.filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    let column = if kind == MediaType::Movie {
        images::Column::MovieId
    } else {
        images::Column::ShowId
    };
    let existing = images::Entity::find()
        .filter(column.eq(id))
        .all(tx)
        .await
        .map_err(LingarrError::database)?;
    let wanted: BTreeMap<_, _> = source
        .iter()
        .filter_map(|image| {
            let kind = image.cover_type.as_deref().filter(|s| !s.is_empty())?;
            let url = image.url.as_deref().filter(|s| !s.is_empty())?;
            Some((kind, url.split('?').next().unwrap_or_default()))
        })
        .collect();
    let mut seen = HashSet::new();
    for image in existing {
        if let Some(path) = wanted
            .get(image.r#type.as_str())
            .filter(|_| seen.insert(image.r#type.clone()))
        {
            let mut row = image.into_active_model();
            row.path = Set((*path).to_owned());
            row.update(tx).await.map_err(LingarrError::database)?;
            counts.images_updated += 1;
        } else {
            images::Entity::delete_by_id(image.id)
                .exec(tx)
                .await
                .map_err(LingarrError::database)?;
            counts.images_removed += 1;
        }
    }
    for (cover, path) in wanted {
        if seen.contains(cover) {
            continue;
        }
        images::ActiveModel {
            r#type: Set(cover.to_owned()),
            path: Set(path.to_owned()),
            movie_id: Set((kind == MediaType::Movie).then_some(id)),
            show_id: Set((kind == MediaType::Show).then_some(id)),
            ..Default::default()
        }
        .insert(tx)
        .await
        .map_err(LingarrError::database)?;
        counts.images_inserted += 1;
    }
    Ok(())
}

#[derive(Clone)]
pub struct MovieSync {
    db: DatabaseConnection,
    client: RadarrClient,
    settings: Arc<dyn SettingsStore>,
}
impl MovieSync {
    /// The shared HTTP client should be built with `IntegrationClient::http_client`.
    pub fn new(
        db: DatabaseConnection,
        settings: Arc<dyn SettingsStore>,
        http: reqwest::Client,
    ) -> Self {
        Self {
            db,
            client: RadarrClient::new(settings.clone(), http),
            settings,
        }
    }

    /// Fetch then upsert in chunks of 100, and remove absent movies, in one
    /// transaction. A missing configuration/JSON null makes no changes (04, 05 §2).
    pub async fn sync_all(&self) -> Result<SyncSummary> {
        let Some(source) = self.client.get_movies().await? else {
            return Ok(SyncSummary::default());
        };
        let include = self
            .settings
            .get_bool(settings::RADARR_DEFAULT_INCLUDE)
            .await?;
        let tx = self.db.begin().await.map_err(LingarrError::database)?;
        let result = async {
            let mapper = PathMapper::load(&tx, MediaType::Movie).await?;
            let mut counts = SyncSummary {
                configured: true,
                ..Default::default()
            };
            for batch in source.chunks(BATCH_SIZE) {
                for movie in batch {
                    Self::upsert(&tx, movie, &mapper, include, &mut counts).await?;
                }
                counts.batches += 1;
            }
            let ids: HashSet<_> = source.iter().map(|m| m.id).collect();
            let obsolete: Vec<_> = movies::Entity::find()
                .all(&tx)
                .await
                .map_err(LingarrError::database)?
                .into_iter()
                .filter(|m| !ids.contains(&m.radarr_id))
                .map(|m| m.id)
                .collect();
            for batch in obsolete.chunks(BATCH_SIZE) {
                counts.removed += movies::Entity::delete_many()
                    .filter(movies::Column::Id.is_in(batch.iter().copied()))
                    .exec(&tx)
                    .await
                    .map_err(LingarrError::database)?
                    .rows_affected;
            }
            Ok(counts)
        }
        .await;
        finish(tx, result).await
    }

    /// Upsert just one fetched movie; unrelated rows are preserved (05 §2).
    pub async fn sync_movie(&self, movie: &RadarrMovie) -> Result<Option<i32>> {
        if !movie.has_file {
            return Ok(None);
        }
        let include = self
            .settings
            .get_bool(settings::RADARR_DEFAULT_INCLUDE)
            .await?;
        let tx = self.db.begin().await.map_err(LingarrError::database)?;
        let result = async {
            let mapper = PathMapper::load(&tx, MediaType::Movie).await?;
            Self::upsert(&tx, movie, &mapper, include, &mut SyncSummary::default()).await
        }
        .await;
        finish(tx, result).await
    }

    async fn upsert(
        tx: &DatabaseTransaction,
        movie: &RadarrMovie,
        mapper: &PathMapper,
        include: bool,
        counts: &mut SyncSummary,
    ) -> Result<Option<i32>> {
        if !movie.has_file {
            counts.skipped += 1;
            return Ok(None);
        }
        let existing = movies::Entity::find()
            .filter(movies::Column::RadarrId.eq(movie.id))
            .one(tx)
            .await
            .map_err(LingarrError::database)?;
        let is_new = existing.is_none();
        let mut row = existing
            .map(IntoActiveModel::into_active_model)
            .unwrap_or_default();
        let path = mapper.convert_and_map(
            movie
                .movie_file
                .as_ref()
                .and_then(|file| file.path.as_deref())
                .unwrap_or_default(),
        );
        row.radarr_id = Set(movie.id);
        row.title = Set(movie.title.clone());
        row.file_name = Set(Some(file_name(&path)));
        row.path = Set(Some(directory(&path)));
        row.date_added = Set(Some(date(&movie.added)?));
        if is_new {
            row.include_in_translation = Set(include);
        }
        let saved = row.save(tx).await.map_err(LingarrError::database)?;
        let id = *saved.id.as_ref();
        if is_new {
            counts.inserted += 1;
        } else {
            counts.updated += 1;
        }
        sync_images(tx, MediaType::Movie, id, movie.images.as_deref(), counts).await?;
        Ok(Some(id))
    }
}

struct FetchedSeason {
    number: i32,
    ids: HashSet<i32>,
    files: Vec<(SonarrEpisode, SonarrEpisodeFile)>,
}

struct FetchedShow<'a> {
    show: &'a SonarrShow,
    seasons: Vec<FetchedSeason>,
}

#[derive(Clone)]
pub struct ShowSync {
    db: DatabaseConnection,
    client: SonarrClient,
    settings: Arc<dyn SettingsStore>,
}
impl ShowSync {
    /// The shared HTTP client should be built with `IntegrationClient::http_client`.
    pub fn new(
        db: DatabaseConnection,
        settings: Arc<dyn SettingsStore>,
        http: reqwest::Client,
    ) -> Self {
        Self {
            db,
            client: SonarrClient::new(settings.clone(), http),
            settings,
        }
    }

    pub async fn sync_all(&self) -> Result<SyncSummary> {
        let Some(source) = self.client.get_shows().await? else {
            return Ok(SyncSummary::default());
        };
        self.sync(&source, true).await
    }

    /// Sync the whole embedded series, including every season (05 §2).
    pub async fn sync_show(&self, show: &SonarrShow) -> Result<SyncSummary> {
        self.sync(std::slice::from_ref(show), false).await
    }

    async fn sync(&self, source: &[SonarrShow], remove_absent: bool) -> Result<SyncSummary> {
        // 04 / 05 §2: all upstream work completes before opening the single
        // DB transaction, including sync_show and get-or-sync's full resync.
        let mut fetched = Vec::with_capacity(source.len());
        for show in source {
            let mut seasons = Vec::with_capacity(show.seasons.len());
            for season in &show.seasons {
                let episodes = self
                    .client
                    .get_episodes(show.id, season.season_number)
                    .await?
                    .ok_or_else(|| {
                        LingarrError::Internal("Sonarr season response is missing".into())
                    })?;
                let ids = episodes.iter().map(|e| e.id).collect();
                let mut files = Vec::new();
                // Fetch once; the first file also determines the season path.
                for episode in episodes.into_iter().filter(|e| e.has_file) {
                    let file =
                        self.client
                            .get_episode_path(episode.id)
                            .await?
                            .ok_or_else(|| {
                                LingarrError::Internal(
                                    "Sonarr episode file response is missing".into(),
                                )
                            })?;
                    files.push((episode, file.episode_file));
                }
                seasons.push(FetchedSeason {
                    number: season.season_number,
                    ids,
                    files,
                });
            }
            fetched.push(FetchedShow { show, seasons });
        }
        let include = self
            .settings
            .get_bool(settings::SONARR_DEFAULT_INCLUDE)
            .await?;
        let tx = self.db.begin().await.map_err(LingarrError::database)?;
        let result = async {
            let mapper = PathMapper::load(&tx, MediaType::Show).await?;
            let mut counts = SyncSummary {
                configured: true,
                ..Default::default()
            };
            for batch in fetched.chunks(BATCH_SIZE) {
                for show in batch {
                    Self::upsert(&tx, show, &mapper, include, &mut counts).await?;
                }
                counts.batches += 1;
            }
            if remove_absent {
                let ids: HashSet<_> = source.iter().map(|s| s.id).collect();
                let obsolete: Vec<_> = shows::Entity::find()
                    .all(&tx)
                    .await
                    .map_err(LingarrError::database)?
                    .into_iter()
                    .filter(|s| !ids.contains(&s.sonarr_id))
                    .map(|s| s.id)
                    .collect();
                for batch in obsolete.chunks(BATCH_SIZE) {
                    counts.removed += shows::Entity::delete_many()
                        .filter(shows::Column::Id.is_in(batch.iter().copied()))
                        .exec(&tx)
                        .await
                        .map_err(LingarrError::database)?
                        .rows_affected;
                }
            }
            Ok(counts)
        }
        .await;
        finish(tx, result).await
    }

    async fn upsert(
        tx: &DatabaseTransaction,
        fetched: &FetchedShow<'_>,
        mapper: &PathMapper,
        include: bool,
        counts: &mut SyncSummary,
    ) -> Result<()> {
        let show = fetched.show;
        let existing = shows::Entity::find()
            .filter(shows::Column::SonarrId.eq(show.id))
            .one(tx)
            .await
            .map_err(LingarrError::database)?;
        let is_new = existing.is_none();
        let mut row = existing
            .map(IntoActiveModel::into_active_model)
            .unwrap_or_default();
        row.sonarr_id = Set(show.id);
        row.title = Set(show.title.clone());
        row.path = Set(mapper.convert_and_map(&show.path));
        row.date_added = Set(Some(
            match show.added.as_deref().filter(|s| !s.is_empty()) {
                Some(added) => date(added)?,
                None => Utc::now(),
            },
        ));
        if is_new {
            row.include_in_translation = Set(include);
        }
        let saved = row.save(tx).await.map_err(LingarrError::database)?;
        let id = *saved.id.as_ref();
        if is_new {
            counts.inserted += 1;
        } else {
            counts.updated += 1;
        }
        sync_images(tx, MediaType::Show, id, show.images.as_deref(), counts).await?;
        for season in &fetched.seasons {
            let files = &season.files;
            let path = if let Some((_, first)) = files.first() {
                let dir = directory(&normalize(first.path.as_deref().unwrap_or_default()));
                mapper.convert_and_map(&format!("/{}", dir.trim_start_matches('/')))
            } else {
                String::new()
            };
            let existing = seasons::Entity::find()
                .filter(seasons::Column::ShowId.eq(id))
                .filter(seasons::Column::SeasonNumber.eq(season.number))
                .one(tx)
                .await
                .map_err(LingarrError::database)?;
            let is_new = existing.is_none();
            let mut row = existing
                .map(IntoActiveModel::into_active_model)
                .unwrap_or_default();
            row.show_id = Set(id);
            row.season_number = Set(season.number);
            row.path = Set(Some(path));
            if is_new {
                row.include_in_translation = Set(include);
            }
            let saved = row.save(tx).await.map_err(LingarrError::database)?;
            let season_id = *saved.id.as_ref();
            counts.seasons += 1;
            for (episode, file) in files {
                let existing = episodes::Entity::find()
                    .filter(episodes::Column::SeasonId.eq(season_id))
                    .filter(episodes::Column::SonarrId.eq(episode.id))
                    .one(tx)
                    .await
                    .map_err(LingarrError::database)?;
                let is_new = existing.is_none();
                let mut row = existing
                    .map(IntoActiveModel::into_active_model)
                    .unwrap_or_default();
                let path = mapper.convert_and_map(file.path.as_deref().unwrap_or_default());
                row.sonarr_id = Set(episode.id);
                row.season_id = Set(season_id);
                row.episode_number = Set(episode.episode_number);
                row.title = Set(episode.title.clone());
                row.path = Set(Some(directory(&path)));
                row.file_name = Set(Some(file_name(&path)));
                row.date_added = Set(file.date_added.as_deref().map(date).transpose()?);
                if is_new {
                    row.include_in_translation = Set(include);
                }
                row.save(tx).await.map_err(LingarrError::database)?;
                counts.episodes += 1;
            }
            // All current IDs, including hasFile=false, protect an existing episode.
            let obsolete: Vec<_> = episodes::Entity::find()
                .filter(episodes::Column::SeasonId.eq(season_id))
                .all(tx)
                .await
                .map_err(LingarrError::database)?
                .into_iter()
                .filter(|e| !season.ids.contains(&e.sonarr_id))
                .map(|e| e.id)
                .collect();
            for batch in obsolete.chunks(BATCH_SIZE) {
                counts.episodes_removed += episodes::Entity::delete_many()
                    .filter(episodes::Column::Id.is_in(batch.iter().copied()))
                    .exec(tx)
                    .await
                    .map_err(LingarrError::database)?
                    .rows_affected;
            }
        }
        Ok(())
    }
}

/// Shared implementation for webhooks, content translation and sync jobs (core::arr).
pub struct ArrMediaSync {
    db: DatabaseConnection,
    pub movies: MovieSync,
    pub shows: ShowSync,
}
impl ArrMediaSync {
    /// The shared HTTP client should be built with `IntegrationClient::http_client`.
    pub fn new(
        db: DatabaseConnection,
        settings: Arc<dyn SettingsStore>,
        http: reqwest::Client,
    ) -> Self {
        Self {
            movies: MovieSync::new(db.clone(), settings.clone(), http.clone()),
            shows: ShowSync::new(db.clone(), settings, http),
            db,
        }
    }
    async fn movie(&self, id: i32) -> Result<Option<i32>> {
        if let Some(row) = movies::Entity::find()
            .filter(movies::Column::RadarrId.eq(id))
            .one(&self.db)
            .await
            .map_err(LingarrError::database)?
        {
            return Ok(Some(row.id));
        }
        self.refresh_imported_movie(id).await
    }
    async fn episode_id(&self, id: i32) -> Result<Option<i32>> {
        Ok(episodes::Entity::find()
            .filter(episodes::Column::SonarrId.eq(id))
            .one(&self.db)
            .await
            .map_err(LingarrError::database)?
            .map(|e| e.id))
    }
    async fn episode(&self, id: i32) -> Result<Option<i32>> {
        if let Some(local) = self.episode_id(id).await? {
            return Ok(Some(local));
        }
        let attempt = async {
            let Some(episode) = self.shows.client.get_episode(id).await? else {
                return Ok(None);
            };
            let Some(show) = episode.series else {
                return Ok(None);
            };
            self.shows.sync_show(&show).await?;
            self.episode_id(id).await
        }
        .await;
        match attempt {
            Err(error @ LingarrError::Http { status: 404, .. }) => {
                tracing::warn!(
                    sonarr_id = id,
                    error = error_variant(&error),
                    status = error_status(&error),
                    "Sonarr returned 404; resyncing all shows"
                );
                self.shows.sync_all().await?;
                self.episode_id(id).await
            }
            result => result,
        }
    }
}
// Q19: log diagnostics without displaying messages, upstream bodies or sources.
fn error_variant(error: &LingarrError) -> &'static str {
    match error {
        LingarrError::NotFound(_) => "NotFound",
        LingarrError::InvalidInput(_) => "InvalidInput",
        LingarrError::UnknownSetting(_) => "UnknownSetting",
        LingarrError::Unauthorized => "Unauthorized",
        LingarrError::OnboardingRequired => "OnboardingRequired",
        LingarrError::Forbidden(_) => "Forbidden",
        LingarrError::Conflict(_) => "Conflict",
        LingarrError::ConfigurationMissing(_) => "ConfigurationMissing",
        LingarrError::Translation { .. } => "Translation",
        LingarrError::Http { .. } => "Http",
        LingarrError::Database(_) => "Database",
        LingarrError::Io(_) => "Io",
        LingarrError::Cancelled => "Cancelled",
        LingarrError::Internal(_) => "Internal",
    }
}

fn error_status(error: &LingarrError) -> u16 {
    match error {
        LingarrError::Http { status, .. } => *status,
        error => error.status_code(),
    }
}

impl MediaSync for ArrMediaSync {
    fn get_or_sync_movie(&self, id: i32) -> BoxFuture<'_, Option<i32>> {
        Box::pin(async move {
            match self.movie(id).await {
                Ok(id) => id,
                Err(error) => {
                    tracing::warn!(
                        radarr_id = id,
                        error = error_variant(&error),
                        status = error_status(&error),
                        "Movie get-or-sync failed"
                    );
                    None
                }
            }
        })
    }
    fn get_or_sync_episode(&self, id: i32) -> BoxFuture<'_, Option<i32>> {
        Box::pin(async move {
            match self.episode(id).await {
                Ok(id) => id,
                Err(error) => {
                    tracing::warn!(
                        sonarr_id = id,
                        error = error_variant(&error),
                        status = error_status(&error),
                        "Episode get-or-sync failed"
                    );
                    None
                }
            }
        })
    }
    fn refresh_imported_movie(&self, id: i32) -> BoxFuture<'_, Result<Option<i32>>> {
        Box::pin(async move {
            match self.movies.client.get_movie(id).await {
                Ok(Some(movie)) => self.movies.sync_movie(&movie).await,
                Ok(None) | Err(LingarrError::Http { status: 404, .. }) => Ok(None),
                Err(error) => Err(error),
            }
        })
    }
    fn refresh_imported_episodes(
        &self,
        series_id: i32,
        episode_ids: Vec<i32>,
    ) -> BoxFuture<'_, Result<Vec<i32>>> {
        Box::pin(async move {
            let show = match self.shows.client.get_show(series_id).await {
                Ok(Some(show)) => show,
                Ok(None) | Err(LingarrError::Http { status: 404, .. }) => return Ok(Vec::new()),
                Err(error) => return Err(error),
            };
            self.shows.sync_show(&show).await?;

            episodes::Entity::find()
                .join(JoinType::InnerJoin, episodes::Relation::Seasons.def())
                .join(JoinType::InnerJoin, seasons::Relation::Shows.def())
                .filter(shows::Column::SonarrId.eq(series_id))
                .filter(episodes::Column::SonarrId.is_in(episode_ids))
                .select_only()
                .column(episodes::Column::Id)
                .into_tuple::<i32>()
                .all(&self.db)
                .await
                .map_err(LingarrError::database)
        })
    }
    fn sync_movies(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { self.movies.sync_all().await.map(|_| ()) })
    }
    fn sync_shows(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { self.shows.sync_all().await.map(|_| ()) })
    }
}
