//! `/api/translationRequest` and `/api/translate` (02 §Translation requests, §Translate).
//!
//! [`active`] serves the shell (01 G3, G5); the request list, detail and actions serve the
//! Translations pages (01 T1–T4). W2-web-media adds `translate/file` and `translate/bulk`
//! (01 M8, M9); W2-web-settings adds `translate/languages` and `translate/models` (01 S2).

use super::{ApiResult, Client, query_string};
use lingarr_types::paging::PagedResult;
use lingarr_types::requests::{ActiveTranslation, TranslationRequest, TranslationRequestDetail};

/// `GET /api/translationRequest/active`: Pending + InProgress requests.
pub async fn active() -> ApiResult<Vec<ActiveTranslation>> {
    Client::new().get("api/translationRequest/active").await
}

/// Query of the request list (01 T1). The page size is the server default (20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestsQuery {
    pub page_number: i32,
    pub search_query: String,
    /// `CreatedAt`, `CompletedAt` or `Title`.
    pub order_by: String,
    pub ascending: bool,
}

impl Default for RequestsQuery {
    /// Newest first: `CreatedAt`, `ascending=false` (01 T1; 09 Q5 fixed).
    fn default() -> Self {
        Self {
            page_number: 1,
            search_query: String::new(),
            order_by: "CreatedAt".to_owned(),
            ascending: false,
        }
    }
}

/// The request path with its query string; `searchQuery` only when non-empty.
pub fn requests_path(q: &RequestsQuery) -> String {
    let mut pairs = vec![("pageNumber", q.page_number.to_string())];
    if !q.search_query.is_empty() {
        pairs.push(("searchQuery", q.search_query.clone()));
    }
    pairs.push(("orderBy", q.order_by.clone()));
    pairs.push(("ascending", q.ascending.to_string()));
    format!("api/translationRequest/requests{}", query_string(&pairs))
}

/// `GET /api/translationRequest/requests`: one page of request rows.
pub async fn requests(q: &RequestsQuery) -> ApiResult<PagedResult<TranslationRequest>> {
    let result = Client::new().get(&requests_path(q)).await;
    #[cfg(test)]
    test_support::deliver_response().await;
    result
}

/// `GET /api/translationRequest/{id}`: the detail with events and lines (404 if absent).
pub async fn get(id: i32) -> ApiResult<TranslationRequestDetail> {
    let result = Client::new()
        .get(&format!("api/translationRequest/{id}"))
        .await;
    #[cfg(test)]
    test_support::deliver_response().await;
    result
}

/// A row action (01 T2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Cancel,
    Resume,
    Retry,
    Remove,
}

impl Action {
    const fn path(self) -> &'static str {
        match self {
            Self::Cancel => "api/translationRequest/cancel",
            Self::Resume => "api/translationRequest/resume",
            Self::Retry => "api/translationRequest/retry",
            Self::Remove => "api/translationRequest/remove",
        }
    }
}

/// `POST /api/translationRequest/{cancel|resume|retry|remove}` with the whole request
/// object, as the original sends it (the server only uses `id`). Returns the server's
/// plain-text message.
pub async fn perform(action: Action, request: &TranslationRequest) -> ApiResult<String> {
    let result = Client::new().post_text(action.path(), request).await;
    #[cfg(test)]
    test_support::deliver_response().await;
    result
}

/// The shared fake answers synchronously. These gates delay delivery of its scripted
/// responses so page tests can interleave real flow continuations, cleanup and SSE.
#[cfg(test)]
pub(crate) mod test_support {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::future::{Future, poll_fn};
    use std::pin::Pin;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    thread_local! {
        static GATES: RefCell<VecDeque<Rc<Cell<bool>>>> = const { RefCell::new(VecDeque::new()) };
    }

    pub fn hold_response() -> Rc<Cell<bool>> {
        let ready = Rc::new(Cell::new(false));
        GATES.with_borrow_mut(|gates| gates.push_back(ready.clone()));
        ready
    }

    pub async fn deliver_response() {
        if let Some(ready) = GATES.with_borrow_mut(VecDeque::pop_front) {
            poll_fn(|_| {
                if ready.get() {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await;
        }
    }

    /// Tests manually poll again after releasing the gate; no executor is needed.
    pub fn assert_pending(future: Pin<&mut impl Future>) {
        assert!(
            future
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
    }
}
