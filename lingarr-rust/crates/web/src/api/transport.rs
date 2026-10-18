//! Where [`super::Client`] sends requests: the browser's `fetch` through `gloo-net`, or, in
//! native tests, [`fake`], which records every call and answers from a script. The flows of
//! 01 (A1–A6, G1, G3, G4) are plain async functions over the API modules, so tests run them
//! against the fake and check the order of calls and the outcome without a browser.

use super::ApiResult;
use gloo_net::http::Method;

/// Sends one request; returns the status and body text of any response.
#[cfg(not(test))]
pub(super) async fn fetch(
    method: Method,
    path: &str,
    body: Option<String>,
    headers: &[(&str, &str)],
) -> ApiResult<(u16, String)> {
    use super::ApiError;
    use gloo_net::http::RequestBuilder;

    let mut builder = RequestBuilder::new(&crate::base::api_url(path))
        .method(method)
        .header("Accept", "application/json");
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    let request = match body {
        Some(json) => builder
            .header("Content-Type", "application/json")
            .body(json),
        None => builder.build(),
    }
    .map_err(|e| ApiError::Network(e.to_string()))?;

    let response = request
        .send()
        .await
        .map_err(|e| ApiError::Network(format!("Network error: {e}")))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    Ok((status, text))
}

#[cfg(not(test))]
pub(super) use crate::base::{current_app_path, hard_navigate};

#[cfg(test)]
pub(super) use fake::{current_app_path, fetch, hard_navigate};

/// The scripted transport of native tests (one per test thread).
#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    /// One recorded request.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Call {
        pub method: String,
        pub path: String,
        pub body: Option<String>,
    }

    impl Call {
        /// `"POST api/auth/login"`.
        pub fn line(&self) -> String {
            format!("{} {}", self.method, self.path)
        }

        /// The JSON body.
        pub fn json(&self) -> serde_json::Value {
            serde_json::from_str(self.body.as_deref().unwrap_or("null")).unwrap()
        }
    }

    #[derive(Default)]
    struct Fake {
        responses: Vec<(String, VecDeque<(u16, String)>)>,
        calls: Vec<Call>,
        location: String,
        navigations: Vec<String>,
    }

    thread_local! {
        static FAKE: RefCell<Fake> = RefCell::new(Fake {
            location: "/".to_owned(),
            ..Fake::default()
        });
    }

    /// Queues the response to the next `"METHOD path"` request; requests without a queued
    /// response get a 404.
    pub fn respond(request: &str, status: u16, body: &str) {
        FAKE.with_borrow_mut(
            |f| match f.responses.iter_mut().find(|(r, _)| r == request) {
                Some((_, queue)) => queue.push_back((status, body.to_owned())),
                None => f.responses.push((
                    request.to_owned(),
                    VecDeque::from([(status, body.to_owned())]),
                )),
            },
        );
    }

    /// Every request so far.
    pub fn calls() -> Vec<Call> {
        FAKE.with_borrow(|f| f.calls.clone())
    }

    /// Every request so far as `"METHOD path"`.
    pub fn lines() -> Vec<String> {
        FAKE.with_borrow(|f| f.calls.iter().map(Call::line).collect())
    }

    /// The app path the interceptor sees.
    pub fn set_location(app_path: &str) {
        FAKE.with_borrow_mut(|f| f.location = app_path.to_owned());
    }

    /// Hard navigations made by the interceptor.
    pub fn navigations() -> Vec<String> {
        FAKE.with_borrow(|f| f.navigations.clone())
    }

    pub(in crate::api) async fn fetch(
        method: Method,
        path: &str,
        body: Option<String>,
        _headers: &[(&str, &str)],
    ) -> ApiResult<(u16, String)> {
        let call = Call {
            method: method.as_str().to_owned(),
            path: path.to_owned(),
            body,
        };
        let line = call.line();
        Ok(FAKE.with_borrow_mut(|f| {
            f.calls.push(call);
            f.responses
                .iter_mut()
                .find(|(r, _)| *r == line)
                .and_then(|(_, queue)| queue.pop_front())
                .unwrap_or((404, String::new()))
        }))
    }

    pub(in crate::api) fn current_app_path() -> String {
        FAKE.with_borrow(|f| f.location.clone())
    }

    pub(in crate::api) fn hard_navigate(app_path: &str) {
        FAKE.with_borrow_mut(|f| f.navigations.push(app_path.to_owned()));
    }

    /// Runs a flow to completion; the fake answers at once, so it never waits.
    pub fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(output) => output,
            Poll::Pending => panic!("a flow waited on something other than the fake transport"),
        }
    }
}
