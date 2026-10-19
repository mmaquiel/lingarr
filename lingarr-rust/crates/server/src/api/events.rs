//! 03 §Event stream endpoint: no replay, bounded broadcast, disconnect on lag.
use super::ApiQuery as Query;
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
use lingarr_core::events::TopicFilter;
use lingarr_types::events::Event as DomainEvent;
use std::{collections::HashMap, convert::Infallible, time::Duration};

pub fn routes() -> Router<AppState> {
    Router::new().route("/events", get(events))
}
async fn events(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Sse<impl Stream<Item = std::result::Result<Event, Infallible>>> {
    let filter = TopicFilter::parse(query.get("topics").map(String::as_str));
    let receiver = state.events.subscribe();
    let stream = stream::unfold(
        (receiver, filter, true, state.shutdown),
        |(mut receiver, filter, first, shutdown)| async move {
            if first {
                return Some((
                    Ok(Event::default().retry(Duration::from_secs(5))),
                    (receiver, filter, false, shutdown),
                ));
            }
            loop {
                let event = tokio::select! { biased;
                    () = shutdown.cancelled() => return None,
                    event = receiver.recv() => event.ok()?,
                }; // Lagged or Closed ends this connection.
                if filter.matches(&event) {
                    let payload = match &event {
                        DomainEvent::RequestProgress(v) => serde_json::to_string(v),
                        DomainEvent::LineTranslated(v) => serde_json::to_string(v),
                        DomainEvent::ActiveTranslations(v) => serde_json::to_string(v),
                        DomainEvent::SettingUpdate(v) => serde_json::to_string(v),
                        DomainEvent::JobStateUpdated(v) => serde_json::to_string(v),
                    }
                    .expect("event payload");
                    return Some((
                        Ok(Event::default().event(event.event_name()).data(payload)),
                        (receiver, filter, false, shutdown),
                    ));
                }
            }
        },
    );
    Sse::new(stream).keep_alive(KeepAlive::new().interval(state.heartbeat).text("ping"))
}
