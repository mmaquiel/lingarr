//! Transactional dashboard counters and UTC daily statistics (05 §11; Q10).
use chrono::{Duration, Utc};
use lingarr_core::{LingarrError, Result};
use lingarr_db::entities::{daily_statistics as daily, statistics as stats};
use lingarr_types::{
    enums::MediaType,
    statistics::{Counts, DailyStatistic, Statistics},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, DatabaseTransaction,
    DbBackend, EntityTrait, IntoActiveModel, QueryFilter, QueryOrder, QuerySelect, Set,
    SqliteTransactionMode, TransactionOptions, TransactionTrait, sea_query::OnConflict,
};

/// Counts for one successfully completed file/content request. Resumed cues are
/// excluded from `lines` and `characters` (05 §7.1 step 9).
#[derive(Debug, Clone)]
pub struct TranslationTotals {
    pub lines: i64,
    pub characters: i64,
    pub media_type: MediaType,
    pub service: String,
    pub source: String,
    pub target: String,
}

/// Transactional singleton and UTC daily counters. Separate instances are safe:
/// updates lock the singleton in the database before touching JSON maps/daily rows.
#[derive(Clone)]
pub struct StatisticsService {
    db: DatabaseConnection,
}
impl StatisticsService {
    /// Bind to the migrated application database.
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
    async fn begin(&self) -> Result<DatabaseTransaction> {
        self.db
            .begin_with_options(TransactionOptions {
                sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                ..Default::default()
            })
            .await
            .map_err(LingarrError::database)
    }
    async fn row(tx: &DatabaseTransaction) -> Result<stats::Model> {
        // Fixed PK plus ON CONFLICT makes concurrent first reads safe on both engines.
        stats::Entity::insert(stats::ActiveModel {
            id: Set(1),
            ..Default::default()
        })
        .on_conflict(
            OnConflict::column(stats::Column::Id)
                .do_nothing()
                .to_owned(),
        )
        .try_insert()
        .exec(tx)
        .await
        .map_err(LingarrError::database)?;
        let mut query = stats::Entity::find_by_id(1);
        if tx.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query
            .one(tx)
            .await
            .map_err(LingarrError::database)?
            .ok_or_else(|| LingarrError::Internal("Statistics singleton missing".into()))
    }
    /// Read the singleton, creating its zero-valued row on first use.
    pub async fn get(&self) -> Result<Statistics> {
        let tx = self.begin().await?;
        let row = Self::row(&tx).await?;
        tx.commit().await.map_err(LingarrError::database)?;
        Ok(to_api(row))
    }
    /// Update counters in an existing request-completion transaction.
    pub(crate) async fn record_in(
        tx: &DatabaseTransaction,
        totals: &TranslationTotals,
    ) -> Result<()> {
        let row = Self::row(tx).await?;
        let mut model = row.clone().into_active_model();
        model.total_lines_translated = Set(row.total_lines_translated + totals.lines);
        model.total_characters_translated =
            Set(row.total_characters_translated + totals.characters);
        model.total_files_translated = Set(row.total_files_translated + 1);
        model.translations_by_media_type_json = Set(increment(
            &row.translations_by_media_type_json,
            &format!("{:?}", totals.media_type),
        ));
        model.translations_by_service_json = Set(increment(
            &row.translations_by_service_json,
            &totals.service,
        ));
        model.language_pairs_json = Set(increment(
            &row.language_pairs_json,
            &format!("{}:{}", totals.source, totals.target),
        ));
        model.update(tx).await.map_err(LingarrError::database)?;
        let today = Utc::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc();
        let row = daily::Entity::find()
            .filter(daily::Column::Date.gte(today))
            .order_by_asc(daily::Column::Date)
            .order_by_asc(daily::Column::Id)
            .one(tx)
            .await
            .map_err(LingarrError::database)?;
        if let Some(row) = row {
            let count = row.translation_count + 1;
            let mut model = row.into_active_model();
            model.translation_count = Set(count);
            model.update(tx).await.map_err(LingarrError::database)?;
        } else {
            daily::ActiveModel {
                date: Set(today),
                translation_count: Set(1),
                ..Default::default()
            }
            .insert(tx)
            .await
            .map_err(LingarrError::database)?;
        }
        Ok(())
    }
    /// Record a successful translation atomically; language pairs never modify
    /// discovered subtitle counts (Q10). File jobs use the same update inside
    /// their request-completion transaction.
    pub async fn record(&self, totals: &TranslationTotals) -> Result<()> {
        let tx = self.begin().await?;
        Self::record_in(&tx, totals).await?;
        tx.commit().await.map_err(LingarrError::database)
    }
    /// Replace discovery counts without changing translation pairs (Q10). Used by
    /// the separate StatisticsJob owned by W2-automation.
    pub async fn update_inventory(
        &self,
        movies: i32,
        episodes: i32,
        subtitles: i32,
        languages: Counts,
    ) -> Result<()> {
        let tx = self.begin().await?;
        let row = Self::row(&tx).await?;
        let mut model = row.into_active_model();
        model.total_movies = Set(movies);
        model.total_episodes = Set(episodes);
        model.total_subtitles = Set(subtitles);
        model.subtitles_by_language_json = Set(serde_json::to_string(&languages).unwrap());
        model.update(&tx).await.map_err(LingarrError::database)?;
        tx.commit().await.map_err(LingarrError::database)
    }
    /// UTC rows from today - days + 1, in chronological order (02 §Statistics).
    /// The HTTP route supplies 30 when days is omitted.
    pub async fn daily(&self, days: i32) -> Result<Vec<DailyStatistic>> {
        let since = Utc::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .checked_sub_signed(Duration::days(i64::from(days) - 1))
            .ok_or_else(|| LingarrError::InvalidInput("Invalid day range".into()))?;
        let rows = daily::Entity::find()
            .filter(daily::Column::Date.gte(since))
            .order_by_asc(daily::Column::Date)
            .order_by_asc(daily::Column::Id)
            .all(&self.db)
            .await
            .map_err(LingarrError::database)?;
        Ok(rows
            .into_iter()
            .map(|r| DailyStatistic {
                id: r.id,
                date: r.date,
                translation_count: r.translation_count,
            })
            .collect())
    }
    /// Zero every singleton counter/map and delete all daily rows atomically.
    pub async fn reset(&self) -> Result<()> {
        let tx = self.begin().await?;
        Self::row(&tx).await?;
        stats::Entity::delete_many()
            .exec(&tx)
            .await
            .map_err(LingarrError::database)?;
        Self::row(&tx).await?;
        daily::Entity::delete_many()
            .exec(&tx)
            .await
            .map_err(LingarrError::database)?;
        tx.commit().await.map_err(LingarrError::database)
    }
}
fn counts(text: &str) -> Counts {
    serde_json::from_str(text).unwrap_or_default()
}
fn increment(text: &str, key: &str) -> String {
    let mut map = counts(text);
    *map.entry(key.into()).or_default() += 1;
    serde_json::to_string(&map).unwrap()
}
fn to_api(r: stats::Model) -> Statistics {
    Statistics {
        id: r.id,
        total_lines_translated: r.total_lines_translated,
        total_files_translated: r.total_files_translated,
        total_characters_translated: r.total_characters_translated,
        total_movies: r.total_movies,
        total_episodes: r.total_episodes,
        total_subtitles: r.total_subtitles,
        translations_by_media_type: counts(&r.translations_by_media_type_json),
        translations_by_service: counts(&r.translations_by_service_json),
        subtitles_by_language: counts(&r.subtitles_by_language_json),
        language_pairs: counts(&r.language_pairs_json),
        created_at: r.created_at,
        updated_at: r.updated_at,
    }
}
