//! 02 §Media: cycle-free graphs, paged lists and transactional inclusion cascades.
use super::{ApiJson, ApiQuery, Result, invalid};
use crate::app::AppState;
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use lingarr_db::entities::{episodes, images, movies, seasons, shows};
use lingarr_types::{
    enums::MediaType,
    media::*,
    paging::{ListQuery, PagedResult},
};
use sea_orm::{
    ExprTrait, QueryOrder, QuerySelect, TransactionTrait,
    entity::prelude::*,
    sea_query::{Expr, Func},
};
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/movies", get(movie_list))
        .route("/shows", get(show_list))
        .route("/include", post(include))
        .route("/include/all", post(include_all))
        .route("/include/summary", get(summary))
        .route("/threshold", post(threshold))
}
fn validate(q: &ListQuery) -> Result<()> {
    if q.page_size <= 0 || q.page_number <= 0 {
        return Err(invalid("Page size and page number must be positive"));
    }
    Ok(())
}
fn image(i: images::Model) -> ImageResponse {
    ImageResponse {
        id: i.id,
        image_type: i.r#type,
        path: i.path,
        show_id: i.show_id,
        movie_id: i.movie_id,
    }
}
macro_rules! page {
    ($entity:ident,$db:expr,$q:expr) => {{
        let q = $q;
        validate(q)?;
        let mut select = $entity::Entity::find();
        if let Some(search) = &q.search_query {
            let escaped = search
                .to_lowercase()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            select = select.filter(
                Expr::expr(Func::lower(Expr::col($entity::Column::Title)))
                    .like(sea_orm::sea_query::LikeExpr::new(format!("%{escaped}%")).escape('\\')),
            );
        }
        let count = select.clone().count($db).await? as i64;
        let col = match q
            .order_by
            .as_deref()
            .unwrap_or("Title")
            .to_ascii_lowercase()
            .as_str()
        {
            "id" => $entity::Column::Id,
            "dateadded" => $entity::Column::DateAdded,
            _ => $entity::Column::Title,
        };
        let order = if q.ascending {
            sea_orm::Order::Asc
        } else {
            sea_orm::Order::Desc
        };
        let rows = select
            .order_by(col, order)
            .order_by_asc($entity::Column::Id)
            .offset((i64::from(q.page_number - 1) * i64::from(q.page_size)) as u64)
            .limit(q.page_size as u64)
            .all($db)
            .await?;
        (rows, count)
    }};
}
async fn movie_list(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> Result<Json<PagedResult<MovieResponse>>> {
    let db = s.db.as_ref();
    let (rows, total_count) = page!(movies, db, &q);
    let mut items = Vec::new();
    for m in rows {
        if let Some(path) = m.path {
            let subtitles = super::subtitle::discover(s.media.clone(), path.clone()).await?;
            let mut images: Vec<_> = images::Entity::find()
                .filter(images::Column::MovieId.eq(m.id))
                .order_by_asc(images::Column::Id)
                .all(db)
                .await?
                .into_iter()
                .map(image)
                .collect();
            images.sort_by_key(|image| image.image_type != "poster");
            items.push(MovieResponse {
                id: m.id,
                radarr_id: m.radarr_id,
                title: m.title,
                file_name: m.file_name,
                path,
                date_added: m.date_added,
                images,
                subtitles,
                include_in_translation: m.include_in_translation,
                translation_age_threshold: m.translation_age_threshold,
            });
        }
    }
    Ok(Json(PagedResult {
        items,
        total_count,
        page_number: q.page_number,
        page_size: q.page_size,
    }))
}
async fn show_list(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> Result<Json<PagedResult<ShowResponse>>> {
    let db = s.db.as_ref();
    let (rows, total_count) = page!(shows, db, &q);
    let mut items = Vec::new();
    for m in rows {
        let mut images: Vec<_> = images::Entity::find()
            .filter(images::Column::ShowId.eq(m.id))
            .order_by_asc(images::Column::Id)
            .all(db)
            .await?
            .into_iter()
            .map(image)
            .collect();
        images.sort_by_key(|image| image.image_type != "poster");
        let mut season_responses = Vec::new();
        for season in seasons::Entity::find()
            .filter(seasons::Column::ShowId.eq(m.id))
            .order_by_asc(seasons::Column::SeasonNumber)
            .all(db)
            .await?
        {
            let episodes = episodes::Entity::find()
                .filter(episodes::Column::SeasonId.eq(season.id))
                .order_by_asc(episodes::Column::EpisodeNumber)
                .all(db)
                .await?
                .into_iter()
                .map(|e| EpisodeResponse {
                    id: e.id,
                    sonarr_id: e.sonarr_id,
                    episode_number: e.episode_number,
                    title: e.title,
                    file_name: e.file_name,
                    path: e.path,
                    include_in_translation: e.include_in_translation,
                    date_added: e.date_added,
                    media_hash: e.media_hash,
                    season_id: Some(e.season_id),
                    created_at: Some(e.created_at),
                    updated_at: Some(e.updated_at),
                })
                .collect();
            season_responses.push(SeasonResponse {
                id: season.id,
                season_number: season.season_number,
                path: season.path,
                include_in_translation: season.include_in_translation,
                episodes,
                show_id: Some(season.show_id),
                created_at: Some(season.created_at),
                updated_at: Some(season.updated_at),
            });
        }
        items.push(ShowResponse {
            id: m.id,
            sonarr_id: m.sonarr_id,
            title: m.title,
            path: m.path,
            date_added: m.date_added,
            images,
            seasons: season_responses,
            include_in_translation: m.include_in_translation,
            translation_age_threshold: m.translation_age_threshold,
            created_at: Some(m.created_at),
            updated_at: Some(m.updated_at),
        });
    }
    Ok(Json(PagedResult {
        items,
        total_count,
        page_number: q.page_number,
        page_size: q.page_size,
    }))
}
async fn include(
    State(s): State<AppState>,
    ApiJson(a): ApiJson<IncludeRequest>,
) -> Result<Json<bool>> {
    Ok(Json(
        set_include(&s, a.media_type, Some(a.id), a.include).await?,
    ))
}
async fn include_all(
    State(s): State<AppState>,
    ApiJson(a): ApiJson<IncludeAllRequest>,
) -> Result<Json<bool>> {
    if !matches!(a.media_type, MediaType::Movie | MediaType::Show) {
        return Ok(Json(false));
    }
    Ok(Json(set_include(&s, a.media_type, None, a.include).await?))
}
async fn set_include(
    s: &AppState,
    kind: MediaType,
    id: Option<i32>,
    include: bool,
) -> Result<bool> {
    let tx = s.db.begin().await?;
    let (table, ids) = match kind {
        MediaType::Movie => ("movies", Vec::new()),
        MediaType::Show => {
            let mut q = seasons::Entity::find();
            if let Some(id) = id {
                q = q.filter(seasons::Column::ShowId.eq(id));
            }
            (
                "shows",
                q.all(&tx)
                    .await?
                    .into_iter()
                    .map(|s| s.id)
                    .collect::<Vec<_>>(),
            )
        }
        MediaType::Season => ("seasons", id.into_iter().collect()),
        MediaType::Episode => ("episodes", Vec::new()),
    };
    // Table names are fixed above, values remain bound on both engines.
    let sql = format!(
        "UPDATE {table} SET include_in_translation = $1, updated_at = $2{}",
        if id.is_some() { " WHERE id = $3" } else { "" }
    );
    let mut values: Vec<sea_orm::Value> = vec![include.into(), chrono::Utc::now().into()];
    if let Some(id) = id {
        values.push(id.into());
    }
    let updated = tx
        .execute_raw(sea_orm::Statement::from_sql_and_values(
            tx.get_database_backend(),
            sql,
            values,
        ))
        .await?
        .rows_affected();
    if updated > 0 && matches!(kind, MediaType::Show | MediaType::Season) {
        let mut q = episodes::Entity::update_many()
            .col_expr(episodes::Column::IncludeInTranslation, Expr::value(include))
            .col_expr(episodes::Column::UpdatedAt, Expr::value(chrono::Utc::now()));
        if id.is_some() {
            q = q.filter(episodes::Column::SeasonId.is_in(ids));
        }
        q.exec(&tx).await?;
        if kind == MediaType::Show {
            let mut q = seasons::Entity::update_many()
                .col_expr(seasons::Column::IncludeInTranslation, Expr::value(include))
                .col_expr(seasons::Column::UpdatedAt, Expr::value(chrono::Utc::now()));
            if let Some(id) = id {
                q = q.filter(seasons::Column::ShowId.eq(id));
            }
            q.exec(&tx).await?;
        }
    }
    tx.commit().await?;
    Ok(id.is_none() || updated > 0)
}
async fn summary(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<IncludeSummaryQuery>,
) -> Result<Json<IncludeSummary>> {
    let db = s.db.as_ref();
    let (included, total) = match q.media_type {
        MediaType::Movie => (
            movies::Entity::find()
                .filter(movies::Column::IncludeInTranslation.eq(true))
                .count(db)
                .await?,
            movies::Entity::find().count(db).await?,
        ),
        MediaType::Show => (
            shows::Entity::find()
                .filter(shows::Column::IncludeInTranslation.eq(true))
                .count(db)
                .await?,
            shows::Entity::find().count(db).await?,
        ),
        _ => (0, 0),
    };
    Ok(Json(IncludeSummary {
        included: included as i32,
        total: total as i32,
    }))
}
async fn threshold(
    State(s): State<AppState>,
    ApiJson(a): ApiJson<ThresholdRequest>,
) -> Result<Json<bool>> {
    let db = s.db.as_ref();
    let result = match a.media_type {
        MediaType::Movie => {
            movies::Entity::update_many()
                .col_expr(
                    movies::Column::TranslationAgeThreshold,
                    Expr::value(a.hours),
                )
                .filter(movies::Column::Id.eq(a.id))
                .exec(db)
                .await?
        }
        MediaType::Show => {
            shows::Entity::update_many()
                .col_expr(shows::Column::TranslationAgeThreshold, Expr::value(a.hours))
                .filter(shows::Column::Id.eq(a.id))
                .exec(db)
                .await?
        }
        _ => return Ok(Json(false)),
    };
    Ok(Json(result.rows_affected > 0))
}
