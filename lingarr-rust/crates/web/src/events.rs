//! The shared real-time stream `GET /api/events` (03; 01 G3, G4).
//!
//! One `EventSource` per tab (03 §Connection budget), opened by the main layout. Pages
//! subscribe with [`EventStream::subscribe`] and get typed [`Event`]s; they reload what
//! they show in [`EventStream::on_reconnect`], because the stream has no replay (03
//! §Reconnect). Subscriptions end when the subscribing component is cleaned up.
//!
//! ```ignore
//! let events = use_events();
//! events.subscribe(&[Topic::TranslationRequests], move |event| {
//!     if let Event::RequestProgress(p) = event { /* update the row with id p.id */ }
//! });
//! events.on_reconnect(move || reload());
//! ```

use leptos::prelude::*;
use lingarr_types::events::{Event, Topic};
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

/// SSE `event:` names of 03 §Events.
pub const EVENT_NAMES: [&str; 5] = [
    "RequestProgress",
    "LineTranslated",
    "ActiveTranslations",
    "SettingUpdate",
    "JobStateUpdated",
];

/// Delay before reopening a stream the browser gave up on (e.g. after a 401 or a proxy
/// error, where `EventSource` doesn't retry by itself).
const MANUAL_RETRY: Duration = Duration::from_secs(5);

/// An SSE message that isn't a known event with a valid payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    UnknownEvent(String),
    InvalidPayload { event: String, error: String },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownEvent(name) => write!(f, "unknown event `{name}`"),
            Self::InvalidPayload { event, error } => {
                write!(f, "invalid `{event}` payload: {error}")
            }
        }
    }
}

/// Decodes one SSE message (`event:` name and `data:` JSON) into a typed event (03 §Framing).
pub fn decode(event_name: &str, data: &str) -> Result<Event, DecodeError> {
    fn parse<T: serde::de::DeserializeOwned>(name: &str, data: &str) -> Result<T, DecodeError> {
        serde_json::from_str(data).map_err(|e| DecodeError::InvalidPayload {
            event: name.to_owned(),
            error: e.to_string(),
        })
    }
    match event_name {
        "RequestProgress" => parse(event_name, data).map(Event::RequestProgress),
        "LineTranslated" => parse(event_name, data).map(Event::LineTranslated),
        "ActiveTranslations" => parse(event_name, data).map(Event::ActiveTranslations),
        "SettingUpdate" => parse(event_name, data).map(Event::SettingUpdate),
        "JobStateUpdated" => parse(event_name, data).map(Event::JobStateUpdated),
        other => Err(DecodeError::UnknownEvent(other.to_owned())),
    }
}

type Handler = Rc<dyn Fn(&Event)>;
type ReconnectHandler = Rc<dyn Fn()>;

#[derive(Default)]
struct Registry {
    next_id: u64,
    handlers: Vec<(u64, Vec<Topic>, Handler)>,
    reconnect: Vec<(u64, ReconnectHandler)>,
    source: Option<web_sys::EventSource>,
    // Kept alive as long as the source.
    closures: Vec<Closure<dyn FnMut(web_sys::Event)>>,
}

thread_local! {
    static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());
}

fn next_id() -> u64 {
    REGISTRY.with_borrow_mut(|r| {
        r.next_id += 1;
        r.next_id
    })
}

/// Handle to the shared stream; get it with [`use_events`].
#[derive(Debug, Clone, Copy)]
pub struct EventStream {
    opens: RwSignal<u64>,
    connected: RwSignal<bool>,
}

impl EventStream {
    fn new() -> Self {
        Self {
            opens: RwSignal::new(0),
            connected: RwSignal::new(false),
        }
    }

    /// Calls `handler` for every event of `topics` (all topics if empty) until the current
    /// component is cleaned up.
    pub fn subscribe(&self, topics: &[Topic], handler: impl Fn(&Event) + 'static) {
        let id = next_id();
        let topics = topics.to_vec();
        REGISTRY.with_borrow_mut(|r| r.handlers.push((id, topics, Rc::new(handler))));
        on_cleanup(move || REGISTRY.with_borrow_mut(|r| r.handlers.retain(|(i, ..)| *i != id)));
    }

    /// Calls `handler` on every reconnect, i.e. every `open` after the first (01 G3; 03
    /// §Reconnect), until the current component is cleaned up.
    pub fn on_reconnect(&self, handler: impl Fn() + 'static) {
        let id = next_id();
        REGISTRY.with_borrow_mut(|r| r.reconnect.push((id, Rc::new(handler))));
        on_cleanup(move || REGISTRY.with_borrow_mut(|r| r.reconnect.retain(|(i, _)| *i != id)));
    }

    /// Number of `open` events so far (1 after the first connect); changes on every reconnect.
    pub fn opens(&self) -> Signal<u64> {
        self.opens.into()
    }

    /// True while the stream is open.
    pub fn connected(&self) -> Signal<bool> {
        self.connected.into()
    }

    /// Opens the stream if it isn't open yet. Called by the main layout (01 G3).
    pub fn connect(&self) {
        if REGISTRY.with_borrow(|r| r.source.is_some()) {
            return;
        }
        let Ok(source) = web_sys::EventSource::new(&crate::base::api_url("api/events")) else {
            leptos::logging::error!("Unable to open the event stream");
            return;
        };
        let mut closures = Vec::new();

        for name in EVENT_NAMES {
            let on_message = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
                let Some(data) = e
                    .dyn_ref::<web_sys::MessageEvent>()
                    .and_then(|m| m.data().as_string())
                else {
                    return;
                };
                match decode(name, &data) {
                    Ok(event) => dispatch(&event),
                    Err(err) => leptos::logging::warn!("Ignoring SSE message: {err}"),
                }
            });
            let _ =
                source.add_event_listener_with_callback(name, on_message.as_ref().unchecked_ref());
            closures.push(on_message);
        }

        let this = *self;
        let on_open = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            this.connected.set(true);
            this.opens.update(|n| *n += 1);
            if this.opens.get_untracked() > 1 {
                let handlers: Vec<ReconnectHandler> =
                    REGISTRY.with_borrow(|r| r.reconnect.iter().map(|(_, h)| h.clone()).collect());
                for handler in handlers {
                    handler();
                }
            }
        });
        let _ = source.add_event_listener_with_callback("open", on_open.as_ref().unchecked_ref());
        closures.push(on_open);

        let on_error = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            this.connected.set(false);
            let closed = REGISTRY.with_borrow(|r| {
                r.source
                    .as_ref()
                    .is_some_and(|s| s.ready_state() == web_sys::EventSource::CLOSED)
            });
            if closed {
                // The browser won't retry (e.g. 401/403 or a non-SSE response): reopen later.
                set_timeout(
                    move || {
                        this.disconnect();
                        this.connect();
                    },
                    MANUAL_RETRY,
                );
            }
        });
        let _ = source.add_event_listener_with_callback("error", on_error.as_ref().unchecked_ref());
        closures.push(on_error);

        REGISTRY.with_borrow_mut(|r| {
            r.source = Some(source);
            r.closures = closures;
        });
    }

    /// Closes the stream (e.g. on logout).
    pub fn disconnect(&self) {
        let (source, closures) =
            REGISTRY.with_borrow_mut(|r| (r.source.take(), std::mem::take(&mut r.closures)));
        if let Some(source) = source {
            source.close();
        }
        drop(closures);
        self.connected.set(false);
    }
}

fn dispatch(event: &Event) {
    let topic = event.topic();
    // Clone out first: handlers may subscribe or unsubscribe while running.
    let handlers: Vec<Handler> = REGISTRY.with_borrow(|r| {
        r.handlers
            .iter()
            .filter(|(_, topics, _)| topics.is_empty() || topics.contains(&topic))
            .map(|(_, _, h)| h.clone())
            .collect()
    });
    for handler in handlers {
        handler(event);
    }
}

/// Creates the stream handle and provides it as context (called once by the app root).
pub fn provide_events() -> EventStream {
    let events = EventStream::new();
    provide_context(events);
    events
}

/// The shared stream.
pub fn use_events() -> EventStream {
    expect_context()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lingarr_types::enums::{JobState, MediaType, TranslationStatus};

    // 03 §Topic translation-requests: RequestProgress payload.
    #[test]
    fn decodes_request_progress() {
        let event = decode(
            "RequestProgress",
            r#"{"id":7,"jobId":"j1","status":"InProgress","progress":42}"#,
        )
        .unwrap();
        let Event::RequestProgress(p) = &event else {
            panic!("{event:?}")
        };
        assert_eq!(
            (p.id, p.progress, p.status),
            (7, 42, TranslationStatus::InProgress)
        );
        assert_eq!(event.topic(), Topic::TranslationRequests);
    }

    // 03 §Topic translation-requests: LineTranslated with null times and a tier.
    #[test]
    fn decodes_line_translated() {
        let event = decode(
            "LineTranslated",
            r#"{"id":3,"position":12,"source":"Hi","target":"Hola","service":"openai","startTime":null,"endTime":1500,"tier":"ScriptEquivalent"}"#,
        )
        .unwrap();
        let Event::LineTranslated(l) = event else {
            panic!()
        };
        assert_eq!(
            (l.id, l.position, l.start_time, l.end_time),
            (3, 12, None, Some(1500))
        );
    }

    // 03 §Topic translation-requests: ActiveTranslations is a bare array.
    #[test]
    fn decodes_active_translations() {
        let Event::ActiveTranslations(list) = decode(
            "ActiveTranslations",
            r#"[{"mediaId":1,"mediaType":"Movie","status":"Pending"},{"mediaId":2,"mediaType":"Episode","status":"InProgress"}]"#,
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].media_type, MediaType::Episode);
        assert!(matches!(
            decode("ActiveTranslations", "[]"),
            Ok(Event::ActiveTranslations(v)) if v.is_empty()
        ));
    }

    // 03 §Topic setting-updates and §Topic job-progress.
    #[test]
    fn decodes_setting_and_job_events() {
        let event = decode(
            "SettingUpdate",
            r#"{"key":"radarr_settings_completed","value":"true"}"#,
        )
        .unwrap();
        assert_eq!(event.topic(), Topic::SettingUpdates);
        let Event::SettingUpdate(s) = event else {
            panic!()
        };
        assert_eq!(
            (s.key.as_str(), s.value.as_str()),
            ("radarr_settings_completed", "true")
        );

        let event = decode(
            "JobStateUpdated",
            r#"{"jobId":"SyncMovieJob","state":"Succeeded"}"#,
        )
        .unwrap();
        assert_eq!(event.topic(), Topic::JobProgress);
        let Event::JobStateUpdated(j) = event else {
            panic!()
        };
        assert_eq!(
            (j.job_id.as_str(), j.state),
            ("SyncMovieJob", JobState::Succeeded)
        );
    }

    // 03 §Framing: every name in EVENT_NAMES round-trips with `Event::event_name`.
    #[test]
    fn event_names_match_types() {
        for name in EVENT_NAMES {
            assert!(!matches!(
                decode(name, "{}"),
                Err(DecodeError::UnknownEvent(_))
            ));
        }
        let event = decode("SettingUpdate", r#"{"key":"k","value":"v"}"#).unwrap();
        assert_eq!(event.event_name(), "SettingUpdate");
    }

    // 03 §Framing: unknown names and bad payloads are errors, not panics.
    #[test]
    fn rejects_bad_messages() {
        assert_eq!(
            decode("Ping", "{}"),
            Err(DecodeError::UnknownEvent("Ping".into()))
        );
        assert!(matches!(
            decode(
                "RequestProgress",
                r#"{"id":1,"status":"Nope","progress":0}"#
            ),
            Err(DecodeError::InvalidPayload { .. })
        ));
        assert!(matches!(
            decode("JobStateUpdated", "not json"),
            Err(DecodeError::InvalidPayload { .. })
        ));
    }
}
