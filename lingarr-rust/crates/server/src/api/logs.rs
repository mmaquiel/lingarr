//! 02 §Logs: last 100 entries, then live entries without polling.
use crate::app::AppState;
use axum::{
    Router,
    extract::State,
    response::{
        Sse,
        sse::{Event, KeepAlive},
    },
    routing::get,
};
use futures::{Stream, stream};
use std::convert::Infallible;
pub fn routes() -> Router<AppState> {
    Router::new().route("/stream", get(logs))
}
async fn logs(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = std::result::Result<Event, Infallible>>> {
    let (recent, receiver) = state.logs.subscribe();
    let stream = stream::unfold(
        (recent, receiver, state.shutdown),
        |(mut recent, mut receiver, shutdown)| async move {
            let entry = match recent.pop_front() {
                Some(entry) => entry,
                None => tokio::select! { biased;
                    () = shutdown.cancelled() => return None,
                    entry = receiver.recv() => entry.ok()?,
                },
            };
            Some((
                Ok(Event::default().json_data(entry).expect("log payload")),
                (recent, receiver, shutdown),
            ))
        },
    );
    Sse::new(stream).keep_alive(KeepAlive::new().interval(state.heartbeat).text("ping"))
}
