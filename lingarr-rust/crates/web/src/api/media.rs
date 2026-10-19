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
    deliver(
        "movies",
        Client::new().get(&format!("api/media/movies{}", list_query(q))),
    )
    .await
}

/// `GET /api/media/shows` (01 M1): each show with its seasons and episodes.
pub async fn shows(q: &ListQuery) -> ApiResult<PagedResult<ShowResponse>> {
    deliver(
        "shows",
        Client::new().get(&format!("api/media/shows{}", list_query(q))),
    )
    .await
}

/// `POST /api/media/include` (01 M2); `false` when the item doesn't exist.
pub async fn include(media_type: MediaType, id: i32, include: bool) -> ApiResult<bool> {
    let body = IncludeRequest {
        media_type,
        id,
        include,
    };
    deliver("include", Client::new().post("api/media/include", &body)).await
}

/// `POST /api/media/include/all` (01 M3), `Movie` or `Show`.
pub async fn include_all(media_type: MediaType, include: bool) -> ApiResult<bool> {
    let body = IncludeAllRequest {
        media_type,
        include,
    };
    deliver(
        "include_all",
        Client::new().post("api/media/include/all", &body),
    )
    .await
}

/// `GET /api/media/include/summary?mediaType=` (01 M4).
pub async fn include_summary(media_type: MediaType) -> ApiResult<IncludeSummary> {
    let query = query_string(&[("mediaType", media_type_name(media_type).to_owned())]);
    deliver(
        "summary",
        Client::new().get(&format!("api/media/include/summary{query}")),
    )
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
    let text = deliver(
        "subtitles",
        Client::new().send(Method::POST, "api/subtitle/all", Some(body), &NO_CACHE),
    )
    .await?;
    super::decode(&text)
}

/// `POST /api/translate/file` (01 M8); returns the translation-request id (`jobId`).
pub async fn translate_file(request: &FileTranslationRequest) -> ApiResult<i32> {
    deliver(
        "translate_file",
        Client::new().post::<_, TranslationJobResponse>("api/translate/file", request),
    )
    .await
    .map(|r| r.job_id)
}

/// `POST /api/translate/bulk` (01 M9); 200 with an empty body.
pub async fn translate_bulk(request: &BulkTranslationRequest) -> ApiResult<()> {
    deliver(
        "translate_bulk",
        Client::new().post_text("api/translate/bulk", request),
    )
    .await
    .map(drop)
}

/// Pass-through in production; tests may hold a response after the fake transport has
/// recorded the request. This exercises real flows with out-of-order completions.
pub(crate) async fn deliver<T>(
    _endpoint: &'static str,
    request: impl std::future::Future<Output = ApiResult<T>>,
) -> ApiResult<T> {
    #[cfg(test)]
    let pending = test_support::take(_endpoint);
    let result = request.await;
    #[cfg(test)]
    if let Some(pending) = pending {
        std::future::poll_fn(|_| {
            if pending.get() {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        })
        .await;
    }
    result
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::{
        cell::{Cell, RefCell},
        future::Future,
        pin::Pin,
        rc::Rc,
        task::{Context, Poll, Waker},
    };

    type PendingResponses = Vec<(&'static str, Rc<Cell<bool>>)>;

    thread_local! {
        static PENDING: RefCell<PendingResponses> = const { RefCell::new(Vec::new()) };
    }

    /// Hold the next response from an endpoint until `release.set(true)`.
    pub fn hold(endpoint: &'static str) -> Rc<Cell<bool>> {
        let release = Rc::new(Cell::new(false));
        PENDING.with_borrow_mut(|pending| pending.push((endpoint, release.clone())));
        release
    }

    pub(super) fn take(endpoint: &str) -> Option<Rc<Cell<bool>>> {
        PENDING.with_borrow_mut(|pending| {
            let index = pending.iter().position(|(name, _)| *name == endpoint)?;
            Some(pending.remove(index).1)
        })
    }

    /// Manually poll so tests control precisely which response completes first.
    pub fn poll<F: Future>(future: Pin<&mut F>) -> Poll<F::Output> {
        future.poll(&mut Context::from_waker(Waker::noop()))
    }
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
