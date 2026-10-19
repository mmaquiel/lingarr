//! The Logs page's separate SSE connection (01 S8; 03 connection budget).
use leptos::prelude::*;
use lingarr_types::logs::LogEntry;
use std::{cell::RefCell, rc::Rc, time::Duration};
use wasm_bindgen::{JsCast, closure::Closure};

pub const STREAM_PATH: &str = "api/logs/stream";
pub const RETRY_DELAY: Duration = Duration::from_secs(5);
pub fn decode(data: &str) -> Result<LogEntry, serde_json::Error> {
    serde_json::from_str(data)
}
type Listener = Closure<dyn FnMut(web_sys::Event)>;
struct Connection {
    id: u64,
    source: Option<web_sys::EventSource>,
    listeners: Vec<Listener>,
    retry: Option<TimeoutHandle>,
    entry: Rc<dyn Fn(LogEntry)>,
    status: Rc<dyn Fn(&str)>,
}
impl Connection {
    fn close_source(&mut self) {
        if let Some(source) = self.source.take() {
            for (name, listener) in ["message", "open", "error"]
                .into_iter()
                .zip(&self.listeners)
            {
                let _ = source
                    .remove_event_listener_with_callback(name, listener.as_ref().unchecked_ref());
            }
            source.close();
        }
        self.listeners.clear();
    }
}
thread_local! {
    static CONNECTION: RefCell<Option<Connection>> = const { RefCell::new(None) };
    static NEXT_ID: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
fn current(id: u64) -> bool {
    CONNECTION.with_borrow(|c| c.as_ref().is_some_and(|c| c.id == id))
}
fn status(id: u64, text: &str) {
    let callback =
        CONNECTION.with_borrow(|c| c.as_ref().filter(|c| c.id == id).map(|c| c.status.clone()));
    if let Some(callback) = callback {
        callback(text);
    }
}
fn retry(id: u64) {
    if !current(id) {
        return;
    }
    CONNECTION.with_borrow_mut(|c| {
        if let Some(c) = c.as_mut() {
            if let Some(source) = &c.source {
                source.close();
            }
            if let Some(previous) = c.retry.take() {
                previous.clear();
            }
        }
    });
    status(id, "Connection lost; reconnecting in 5 seconds");
    let handle = set_timeout_with_handle(
        move || {
            if !current(id) {
                return;
            }
            CONNECTION.with_borrow_mut(|c| {
                if let Some(c) = c.as_mut() {
                    c.retry = None;
                    c.close_source();
                }
            });
            connect(id);
        },
        RETRY_DELAY,
    )
    .ok();
    CONNECTION.with_borrow_mut(|c| {
        if let Some(c) = c.as_mut().filter(|c| c.id == id) {
            c.retry = handle;
        }
    });
}
fn connect(id: u64) {
    if !current(id) {
        return;
    }
    status(id, "Connecting");
    let Ok(source) = web_sys::EventSource::new(&crate::base::api_url(STREAM_PATH)) else {
        retry(id);
        return;
    };
    let message = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
        if !current(id) {
            return;
        }
        let Some(data) = e
            .dyn_ref::<web_sys::MessageEvent>()
            .and_then(|m| m.data().as_string())
        else {
            return;
        };
        match decode(&data) {
            Ok(entry) => {
                let callback = CONNECTION.with_borrow(|c| c.as_ref().map(|c| c.entry.clone()));
                if let Some(callback) = callback {
                    callback(entry);
                }
            }
            Err(e) => status(id, &format!("Unable to read log entry: {e}")),
        }
    });
    let open = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| status(id, "Connected"));
    let error = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| retry(id));
    let _ = source.add_event_listener_with_callback("message", message.as_ref().unchecked_ref());
    let _ = source.add_event_listener_with_callback("open", open.as_ref().unchecked_ref());
    let _ = source.add_event_listener_with_callback("error", error.as_ref().unchecked_ref());
    CONNECTION.with_borrow_mut(|c| {
        if let Some(c) = c.as_mut().filter(|c| c.id == id) {
            c.source = Some(source);
            c.listeners = vec![message, open, error];
        }
    });
}
fn disconnect(id: u64) {
    let connection = CONNECTION.with_borrow_mut(|c| {
        if c.as_ref().is_some_and(|c| c.id == id) {
            c.take()
        } else {
            None
        }
    });
    if let Some(mut c) = connection {
        if let Some(retry) = c.retry.take() {
            retry.clear();
        }
        c.close_source();
    }
}
/// Mount-owned: cleanup closes the source and cancels any pending retry. Callbacks are
/// removed before signals are disposed, and stale connection generations are ignored.
pub fn subscribe(on_entry: impl Fn(LogEntry) + 'static, on_status: impl Fn(&str) + 'static) {
    if let Some(id) = CONNECTION.with_borrow(|c| c.as_ref().map(|c| c.id)) {
        disconnect(id);
    }
    let id = NEXT_ID.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    CONNECTION.with_borrow_mut(|c| {
        *c = Some(Connection {
            id,
            source: None,
            listeners: Vec::new(),
            retry: None,
            entry: Rc::new(on_entry),
            status: Rc::new(on_status),
        })
    });
    on_cleanup(move || disconnect(id));
    connect(id);
}

#[cfg(test)]
mod tests {
    use super::*;
    // 01 S8 / 03 connection budget: cleanup invalidates callbacks, and old cleanup cannot close a new mount.
    #[test]
    fn stale_cleanup_preserves_new_stream() {
        CONNECTION.with_borrow_mut(|c| {
            *c = Some(Connection {
                id: 2,
                source: None,
                listeners: Vec::new(),
                retry: None,
                entry: Rc::new(|_| {}),
                status: Rc::new(|_| {}),
            })
        });
        assert!(current(2));
        disconnect(1);
        assert!(current(2));
        disconnect(2);
        assert!(!current(2));
        assert!(CONNECTION.with_borrow(Option::is_none));
    }
}
