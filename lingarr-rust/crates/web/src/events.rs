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
    /// Bumped by every connect and disconnect: a retry scheduled for an older generation
    /// is stale and does nothing.
    generation: u64,
    /// The pending manual retry, cancelled by `disconnect`.
    retry: Option<TimeoutHandle>,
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

/// Starts a new connection generation and returns it.
pub(crate) fn next_generation() -> u64 {
    REGISTRY.with_borrow_mut(|r| {
        r.generation += 1;
        r.generation
    })
}

/// True while no connect or disconnect happened since `generation` started.
pub(crate) fn is_current(generation: u64) -> bool {
    REGISTRY.with_borrow(|r| r.generation == generation)
}

/// Handle to the shared stream; get it with [`use_events`].
#[derive(Debug, Clone, Copy)]
pub struct EventStream {
    opens: RwSignal<u64>,
    connected: RwSignal<bool>,
}

impl EventStream {
    pub(crate) fn new() -> Self {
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

    /// Calls `handler` on every `open`, the first included (01 G3; 03 §Reconnect), until
    /// the current component is cleaned up. The stream has no replay, so whatever changed
    /// between a page's own load and the open is only seen by reloading here.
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
        let on_open = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| this.opened());
        let _ = source.add_event_listener_with_callback("open", on_open.as_ref().unchecked_ref());
        closures.push(on_open);

        let generation = next_generation();
        let on_error = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            this.connected.set(false);
            let closed = REGISTRY.with_borrow(|r| {
                r.source
                    .as_ref()
                    .is_some_and(|s| s.ready_state() == web_sys::EventSource::CLOSED)
            });
            if closed && is_current(generation) {
                // The browser won't retry (e.g. 401/403 or a non-SSE response): reopen later,
                // unless this connection was closed or replaced meanwhile (logout).
                let handle = set_timeout_with_handle(
                    move || {
                        REGISTRY.with_borrow_mut(|r| r.retry = None);
                        if is_current(generation) {
                            this.disconnect();
                            this.connect();
                        }
                    },
                    MANUAL_RETRY,
                )
                .ok();
                let previous =
                    REGISTRY.with_borrow_mut(|r| std::mem::replace(&mut r.retry, handle));
                if let Some(previous) = previous {
                    previous.clear();
                }
            }
        });
        let _ = source.add_event_listener_with_callback("error", on_error.as_ref().unchecked_ref());
        closures.push(on_error);

        REGISTRY.with_borrow_mut(|r| {
            r.source = Some(source);
            r.closures = closures;
        });
    }

    /// Closes the stream and cancels a pending retry (e.g. on logout, 01 A3).
    pub fn disconnect(&self) {
        let (source, closures, retry) = REGISTRY.with_borrow_mut(|r| {
            r.generation += 1;
            (
                r.source.take(),
                std::mem::take(&mut r.closures),
                r.retry.take(),
            )
        });
        if let Some(retry) = retry {
            retry.clear();
        }
        if let Some(source) = source {
            source.close();
        }
        drop(closures);
        self.connected.set(false);
    }

    /// An `open`: count it and run the reload handlers (01 G3; 03 §Reconnect).
    fn opened(&self) {
        self.connected.set(true);
        self.opens.update(|n| *n += 1);
        let handlers: Vec<ReconnectHandler> =
            REGISTRY.with_borrow(|r| r.reconnect.iter().map(|(_, h)| h.clone()).collect());
        for handler in handlers {
            handler();
        }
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

    // 01 G3 / 03 §Reconnect: reload handlers run on every `open`, the first included: an
    // event between a page's mount load and the first open has no replay.
    #[test]
    fn reloads_on_every_open() {
        let events = EventStream::new();
        let reloads = Rc::new(std::cell::Cell::new(0));
        let counter = Rc::clone(&reloads);
        events.on_reconnect(move || counter.set(counter.get() + 1));
        events.opened();
        assert_eq!(reloads.get(), 1);
        assert_eq!(events.opens().get_untracked(), 1);
        assert!(events.connected().get_untracked());
        events.opened();
        assert_eq!(reloads.get(), 2);
    }

    // 01 G4 / 03 §Topics: a subscriber gets the events of its topics only.
    #[test]
    fn dispatches_by_topic() {
        let events = EventStream::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&seen);
        events.subscribe(&[Topic::SettingUpdates], move |e| {
            log.borrow_mut().push(e.event_name())
        });
        dispatch(&decode("SettingUpdate", r#"{"key":"theme","value":"nord"}"#).unwrap());
        dispatch(&decode("ActiveTranslations", "[]").unwrap());
        assert_eq!(*seen.borrow(), ["SettingUpdate"]);
    }

    // 01 A3 / 03 §Reconnect: a logout while a retry is pending makes that retry stale, and a
    // stale retry can't close the connection opened after the next login.
    #[test]
    fn logout_invalidates_pending_retry() {
        let events = EventStream::new();
        let first = next_generation(); // connect; the stream then fails and a retry waits
        assert!(is_current(first));
        events.disconnect(); // logout
        assert!(!is_current(first));
        assert!(!events.connected().get_untracked());
        let second = next_generation(); // login, connect again
        assert!(!is_current(first));
        assert!(is_current(second));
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
