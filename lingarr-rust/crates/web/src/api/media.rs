//! `/api/media` and `/api/subtitle` (02 §Media, §Subtitle; 01 M1–M9).
//!
//! `translate/file` and `translate/bulk` (01 M8, M9) live here for now: W2-web-settings
//! owns `api/translate.rs`, and they can move there once both tasks are merged.

use super::{ApiResult, Client, query_string};
use gloo_net::http::Method;
use lingarr_types::enums::MediaType;
use lingarr_types::media::{
    IncludeAllRequest, IncludeRequest, IncludeSummary, MovieResponse, ShowResponse, Subtitle,
    SubtitleRequest, ThresholdRequest,
};
use lingarr_types::paging::{ListQuery, PagedResult};
use lingarr_types::translate::{
    BulkTranslationRequest, FileTranslationRequest, TranslationJobResponse,
};

/// Headers of `POST /api/subtitle/all`, so a re-expanded season shows new files (01 M6).
const NO_CACHE: [(&str, &str); 3] = [
    ("Cache-Control", "no-cache"),
    ("Pragma", "no-cache"),
    ("Expires", "0"),
];

/// `?pageNumber&searchQuery&orderBy&ascending` of a list query (01 M1). The page size is
/// left to the server default (20).
pub fn list_query(q: &ListQuery) -> String {
    let mut pairs = vec![("pageNumber", q.page_number.to_string())];
    if let Some(search) = q.search_query.as_deref().filter(|s| !s.is_empty()) {
        pairs.push(("searchQuery", search.to_owned()));
    }
    if let Some(order_by) = &q.order_by {
        pairs.push(("orderBy", order_by.clone()));
    }
    pairs.push(("ascending", q.ascending.to_string()));
    query_string(&pairs)
}

/// `GET /api/media/movies` (01 M1).
pub async fn movies(q: &ListQuery) -> ApiResult<PagedResult<MovieResponse>> {
    Client::new()
        .get(&format!("api/media/movies{}", list_query(q)))
        .await
}

/// `GET /api/media/shows` (01 M1): each show with its seasons and episodes.
pub async fn shows(q: &ListQuery) -> ApiResult<PagedResult<ShowResponse>> {
    Client::new()
        .get(&format!("api/media/shows{}", list_query(q)))
        .await
}

/// `POST /api/media/include` (01 M2); `false` when the item doesn't exist.
pub async fn include(media_type: MediaType, id: i32, include: bool) -> ApiResult<bool> {
    let body = IncludeRequest {
        media_type,
        id,
        include,
    };
    Client::new().post("api/media/include", &body).await
}

/// `POST /api/media/include/all` (01 M3), `Movie` or `Show`.
pub async fn include_all(media_type: MediaType, include: bool) -> ApiResult<bool> {
    let body = IncludeAllRequest {
        media_type,
        include,
    };
    Client::new().post("api/media/include/all", &body).await
}

/// `GET /api/media/include/summary?mediaType=` (01 M4).
pub async fn include_summary(media_type: MediaType) -> ApiResult<IncludeSummary> {
    let query = query_string(&[("mediaType", media_type_name(media_type).to_owned())]);
    Client::new()
        .get(&format!("api/media/include/summary{query}"))
        .await
}

/// `POST /api/media/threshold` (01 M5), `Movie` or `Show`.
pub async fn threshold(media_type: MediaType, id: i32, hours: i32) -> ApiResult<bool> {
    let body = ThresholdRequest {
        media_type,
        id,
        hours,
    };
    Client::new().post("api/media/threshold", &body).await
}

/// `POST /api/subtitle/all {path}` with no-cache headers (01 M6).
pub async fn subtitles(path: &str) -> ApiResult<Vec<Subtitle>> {
    let body = SubtitleRequest {
        path: path.to_owned(),
    };
    let body = serde_json::to_string(&body).map_err(|e| super::ApiError::Decode(e.to_string()))?;
    let text = Client::new()
        .send(Method::POST, "api/subtitle/all", Some(body), &NO_CACHE)
        .await?;
    super::decode(&text)
}

/// `POST /api/translate/file` (01 M8); returns the translation-request id (`jobId`).
pub async fn translate_file(request: &FileTranslationRequest) -> ApiResult<i32> {
    Client::new()
        .post::<_, TranslationJobResponse>("api/translate/file", request)
        .await
        .map(|r| r.job_id)
}

/// `POST /api/translate/bulk` (01 M9); 200 with an empty body.
pub async fn translate_bulk(request: &BulkTranslationRequest) -> ApiResult<()> {
    Client::new()
        .post_text("api/translate/bulk", request)
        .await
        .map(drop)
}

/// The wire name of a media type (`Movie`, `Show`, `Season`, `Episode`).
pub const fn media_type_name(media_type: MediaType) -> &'static str {
    match media_type {
        MediaType::Movie => "Movie",
        MediaType::Show => "Show",
        MediaType::Season => "Season",
        MediaType::Episode => "Episode",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 01 M1: page, search (only when non-empty), sort column and direction.
    #[test]
    fn list_query_parameters() {
        let q = ListQuery {
            search_query: Some("the matrix".into()),
            order_by: Some("DateAdded".into()),
            ascending: false,
            page_number: 3,
            ..ListQuery::default()
        };
        assert_eq!(
            list_query(&q),
            "?pageNumber=3&searchQuery=the%20matrix&orderBy=DateAdded&ascending=false"
        );
        let q = ListQuery {
            search_query: Some(String::new()),
            order_by: Some("Title".into()),
            ..ListQuery::default()
        };
        assert_eq!(list_query(&q), "?pageNumber=1&orderBy=Title&ascending=true");
    }
}
