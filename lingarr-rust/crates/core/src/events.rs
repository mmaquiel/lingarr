//! In-process event bus feeding the SSE stream (03 §Event stream endpoint, §Events).

use lingarr_types::events::{Event, Topic};
use std::collections::HashSet;
use tokio::sync::broadcast;

/// Default per-subscriber buffer of [`EventBus::new`] (03 §Back-pressure).
pub const DEFAULT_CAPACITY: usize = 1024;

/// Cloneable handle over a `tokio::sync::broadcast` channel of [`Event`]s (03).
///
/// Publishing never blocks: a subscriber that falls more than the capacity behind gets
/// `RecvError::Lagged` on its next receive, and the SSE handler then drops that
/// connection so the client reconnects and reloads (03 §Back-pressure).
#[derive(Debug, Clone)]
pub struct EventBus {
    sender: broadcast::Sender<Event>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }
}

impl EventBus {
    /// A bus whose subscribers each buffer up to `capacity` events (03 §Back-pressure).
    pub fn new(capacity: usize) -> Self {
        let (sender, _) = broadcast::channel(capacity.max(1));
        Self { sender }
    }

    /// Sends `event` to every current subscriber; returns how many received it. Having no
    /// subscriber isn't an error (03 §Events).
    pub fn publish(&self, event: Event) -> usize {
        self.sender.send(event).unwrap_or(0)
    }

    /// A new receiver that sees every event published from now on; no replay (03
    /// §Reconnect).
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.sender.subscribe()
    }

    /// Number of live subscribers.
    pub fn subscriber_count(&self) -> usize {
        self.sender.receiver_count()
    }
}

/// The topics a client asked for with `?topics=` (03 §Event stream endpoint).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicFilter {
    topics: HashSet<Topic>,
}

impl Default for TopicFilter {
    fn default() -> Self {
        Self::all()
    }
}

impl TopicFilter {
    /// Every topic (the default when `?topics=` is absent or blank).
    pub fn all() -> Self {
        Self {
            topics: [
                Topic::TranslationRequests,
                Topic::SettingUpdates,
                Topic::JobProgress,
            ]
            .into_iter()
            .collect(),
        }
    }

    /// Parses the comma-separated `?topics=` value (03 §Event stream endpoint). Absent or
    /// blank → all topics. Names are trimmed and matched exactly; unknown names are ignored,
    /// so a value naming only unknown topics receives no events (only heartbeats).
    pub fn parse(query: Option<&str>) -> Self {
        let Some(query) = query.filter(|q| !q.trim().is_empty()) else {
            return Self::all();
        };
        let topics = query
            .split(',')
            .filter_map(|name| {
                let name = name.trim();
                let topic = topic_from_str(name);
                if topic.is_none() && !name.is_empty() {
                    tracing::debug!("ignoring unknown event topic `{name}`");
                }
                topic
            })
            .collect();
        Self { topics }
    }

    /// True if `topic` is selected.
    pub fn contains(&self, topic: Topic) -> bool {
        self.topics.contains(&topic)
    }

    /// True if `event` belongs to a selected topic (03 §Events).
    pub fn matches(&self, event: &Event) -> bool {
        self.contains(event.topic())
    }
}

/// The [`Topic`] with wire name `name` (03 §Event stream endpoint).
pub fn topic_from_str(name: &str) -> Option<Topic> {
    [
        Topic::TranslationRequests,
        Topic::SettingUpdates,
        Topic::JobProgress,
    ]
    .into_iter()
    .find(|t| t.as_str() == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lingarr_types::enums::JobState;
    use lingarr_types::events::JobStateUpdated;
    use lingarr_types::settings::SettingRequest;

    fn job_event() -> Event {
        Event::JobStateUpdated(JobStateUpdated {
            job_id: "SyncMovieJob".into(),
            state: JobState::Processing,
        })
    }

    fn setting_event() -> Event {
        Event::SettingUpdate(SettingRequest {
            key: "radarr_settings_completed".into(),
            value: "true".into(),
        })
    }

    // 03: every subscriber receives every event; no subscriber is fine.
    #[tokio::test]
    async fn publish_and_subscribe() {
        let bus = EventBus::default();
        assert_eq!(bus.publish(job_event()), 0);
        let mut a = bus.subscribe();
        let mut b = bus.clone().subscribe();
        assert_eq!(bus.subscriber_count(), 2);
        assert_eq!(bus.publish(job_event()), 2);
        assert_eq!(a.recv().await.unwrap(), job_event());
        assert_eq!(b.recv().await.unwrap(), job_event());
    }

    // 03 §Back-pressure: a lagging subscriber is told so instead of blocking the sender.
    #[tokio::test]
    async fn lagging_subscriber() {
        let bus = EventBus::new(2);
        let mut rx = bus.subscribe();
        for _ in 0..5 {
            bus.publish(job_event());
        }
        assert!(matches!(
            rx.recv().await,
            Err(broadcast::error::RecvError::Lagged(_))
        ));
    }

    // 03 §Event stream endpoint: `?topics=` parsing.
    #[test]
    fn topic_filter() {
        assert_eq!(TopicFilter::parse(None), TopicFilter::all());
        assert_eq!(TopicFilter::parse(Some(" ")), TopicFilter::all());
        let f = TopicFilter::parse(Some("job-progress, setting-updates"));
        assert!(f.matches(&job_event()));
        assert!(f.matches(&setting_event()));
        assert!(!f.contains(Topic::TranslationRequests));
        let f = TopicFilter::parse(Some("job-progress,bogus,"));
        assert!(f.matches(&job_event()));
        assert!(!f.matches(&setting_event()));
        let none = TopicFilter::parse(Some("bogus"));
        assert!(!none.matches(&job_event()));
        assert_eq!(
            topic_from_str("translation-requests"),
            Some(Topic::TranslationRequests)
        );
    }
}
