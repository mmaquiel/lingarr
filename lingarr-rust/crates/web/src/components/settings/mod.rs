//! Settings-specific controls and testable save flows (01 G7).
use crate::{
    api::ApiResult,
    components::{InputKind, SettingInput, inputs::SETTING_DEBOUNCE_MS},
    state::{AppState, Settings, use_app},
    validation::{Validator, json_value_to_save, normalize_setting},
};
use leptos::{prelude::*, task::spawn_local};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

#[component]
pub fn NumberSetting(key: &'static str, label: &'static str) -> impl IntoView {
    view! { <SettingInput key=key label=label kind=InputKind::Number validator=Validator::Number /> }
}

/// Same validation/local retention rule as the shared setting controls, for compound editors.
pub async fn save_value(
    settings: Settings,
    key: &str,
    value: &str,
    valid: bool,
    encrypted: bool,
) -> ApiResult<bool> {
    let value = normalize_setting(key, value);
    if encrypted {
        settings.store_encrypted(key, &value);
    } else {
        settings.store(key, &value);
    }
    if !valid {
        return Ok(false);
    }
    if encrypted {
        settings.set_encrypted(key, &value).await?;
    } else {
        settings.set(key, &value).await?;
    }
    Ok(true)
}

pub async fn save_array(settings: Settings, key: &str, value: &Value) -> ApiResult<bool> {
    // G7's complete-object rule applies to languages. service_type is an array of ids,
    // so it cannot use the shell's object-array validator.
    let valid = if key == crate::state::keys::SERVICE_TYPE {
        value.as_array().is_some_and(|ids| {
            !ids.is_empty()
                && ids
                    .iter()
                    .all(|id| id.as_str().is_some_and(|id| !id.is_empty()))
        })
    } else {
        json_value_to_save(value, true).is_some()
    };
    save_value(settings, key, &value.to_string(), valid, false).await
}

/// A component-owned request generation. Tickets remain safe to inspect after disposal.
#[derive(Clone, Copy)]
pub struct RequestGate(StoredValue<std::sync::Arc<RequestLife>>);
#[derive(Default)]
struct RequestLife {
    disposed: std::sync::atomic::AtomicBool,
    generation: std::sync::atomic::AtomicU64,
}
pub struct RequestTicket {
    life: std::sync::Arc<RequestLife>,
    generation: u64,
}
impl Default for RequestGate {
    fn default() -> Self {
        Self::new()
    }
}
impl RequestGate {
    pub fn new() -> Self {
        let life = std::sync::Arc::new(RequestLife::default());
        let cleanup = life.clone();
        on_cleanup(move || {
            cleanup
                .disposed
                .store(true, std::sync::atomic::Ordering::SeqCst)
        });
        Self(StoredValue::new(life))
    }
    pub fn begin(self) -> RequestTicket {
        let life = self.0.get_value();
        let generation = life
            .generation
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        RequestTicket { life, generation }
    }
}
impl RequestTicket {
    pub fn is_current(&self) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        !self.life.disposed.load(SeqCst) && self.life.generation.load(SeqCst) == self.generation
    }
}

/// One save in flight per setting; edits made meanwhile coalesce into a single follow-up
/// save of the latest value (01 G7).
#[derive(Default)]
pub struct SaveQueue {
    slots: HashMap<&'static str, SaveSlot>,
}
#[derive(Default)]
struct SaveSlot {
    sending: Option<Value>,
    queued: Option<Value>,
}
impl SaveQueue {
    /// A new edit: the value to send now, or `None` when a save is in flight (the edit
    /// replaces any queued one).
    pub fn submit(&mut self, key: &'static str, value: Value) -> Option<Value> {
        let slot = self.slots.entry(key).or_default();
        if slot.sending.is_some() {
            slot.queued = Some(value);
            None
        } else {
            slot.sending = Some(value.clone());
            Some(value)
        }
    }
    /// The in-flight save finished: the queued value to send next, if any.
    pub fn finish(&mut self, key: &'static str) -> Option<Value> {
        let slot = self.slots.get_mut(key)?;
        slot.sending = slot.queued.take();
        let next = slot.sending.clone();
        if next.is_none() {
            self.slots.remove(key);
        }
        next
    }
    /// The newest value submitted and not yet finished.
    pub fn latest(&self, key: &'static str) -> Option<Value> {
        let slot = self.slots.get(key)?;
        slot.queued.clone().or_else(|| slot.sending.clone())
    }
}

/// Sends `first`, then each coalesced follow-up, one request at a time.
pub async fn run_saves<F, Fut>(
    queue: &Mutex<SaveQueue>,
    key: &'static str,
    first: Value,
    mut save: F,
) where
    F: FnMut(Value) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let mut value = first;
    loop {
        save(value).await;
        let next = queue.lock().unwrap_or_else(|e| e.into_inner()).finish(key);
        match next {
            Some(next) => value = next,
            None => break,
        }
    }
}

/// Saves compound editors (service chain, language lists) through a [`SaveQueue`].
#[derive(Clone, Copy)]
pub struct ArraySaver {
    app: AppState,
    queue: StoredValue<Arc<Mutex<SaveQueue>>>,
}
impl ArraySaver {
    /// Keeps the value locally at once, then saves it (after any save in flight).
    pub fn run(self, (key, value): (&'static str, Value)) {
        self.app.settings.store(key, &value.to_string());
        let queue = self.queue.get_value();
        let first = queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .submit(key, value);
        let Some(first) = first else { return };
        let app = self.app;
        spawn_local(async move {
            run_saves(&queue, key, first, |value| async move {
                match save_array(app.settings, key, &value).await {
                    Ok(true) => app.notifications.saved(),
                    Ok(false) => (),
                    Err(e) => app.notifications.error(e.message()),
                }
            })
            .await;
        });
    }
    /// The newest unfinished edit of `key`: a `SettingUpdate` echo of an earlier save may
    /// have rolled the store back, so the next edit builds on this instead.
    pub fn latest(self, key: &'static str) -> Option<Value> {
        self.queue
            .get_value()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .latest(key)
    }
}

/// Capture context while mounting, then save compound editors without accessing disposed state.
pub fn array_saver() -> ArraySaver {
    ArraySaver {
        app: use_app(),
        queue: StoredValue::new(Arc::default()),
    }
}

/// The text of an editor next to the stored value: while the user is editing, outside
/// changes (`SettingUpdate` echoes, reloads) don't overwrite it (01 G4/G7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditText {
    text: String,
    editing: bool,
}
impl EditText {
    pub fn new(text: String) -> Self {
        Self {
            text,
            editing: false,
        }
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn typed(&mut self, text: String) {
        self.text = text;
        self.editing = true;
    }
    /// The edit was emitted (saved or kept locally).
    pub fn settled(&mut self) {
        self.editing = false;
    }
    /// A new text from outside, wholesale: always taken.
    pub fn replace(&mut self, text: String) {
        self.text = text;
        self.editing = false;
    }
    /// A stored value arrived; taken unless editing or `same` says the text already is it.
    pub fn outside(&mut self, value: &str, same: fn(&str, &str) -> bool) -> bool {
        if self.editing || same(&self.text, value) {
            return false;
        }
        self.text = value.to_owned();
        true
    }
}

type PendingText = Arc<Mutex<Option<(TimeoutHandle, String, bool)>>>;

/// A multi-line input with the debounce of the shared `SettingInput`: `on_change` gets
/// `(text, valid)` once the user paused for `debounce_ms`, and at once for a valid edit when
/// the editor is removed. `replace` sets the text wholesale and emits it.
#[component]
pub fn DebouncedTextarea(
    id: &'static str,
    #[prop(into)] value: Signal<String>,
    #[prop(into)] on_change: Callback<(String, bool)>,
    validate: fn(&str) -> Result<(), String>,
    #[prop(optional)] same: Option<fn(&str, &str) -> bool>,
    #[prop(optional)] replace: Option<RwSignal<Option<String>>>,
    rows: u32,
    class: &'static str,
    #[prop(default = SETTING_DEBOUNCE_MS)] debounce_ms: u64,
) -> impl IntoView {
    let same = same.unwrap_or(|a, b| a == b);
    let edit = RwSignal::new(EditText::new(value.get_untracked()));
    let error = RwSignal::new(None::<String>);
    let pending = PendingText::default();
    Effect::new(move |_| {
        let outside = value.get();
        edit.update(|e| {
            e.outside(&outside, same);
        });
    });
    let emit = move |text: String, valid: bool| {
        edit.update(|e| e.settled());
        on_change.run((text, valid));
    };
    on_cleanup({
        let pending = pending.clone();
        move || {
            let held = pending.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some((handle, text, valid)) = held {
                handle.clear();
                if valid {
                    on_change.run((text, true));
                }
            }
        }
    });
    if let Some(replace) = replace {
        let pending = pending.clone();
        Effect::new(move |_| {
            let Some(text) = replace.get() else { return };
            replace.set(None);
            let held = pending.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some((handle, ..)) = held {
                handle.clear();
            }
            let verdict = validate(&text);
            error.set(verdict.clone().err());
            edit.update(|e| e.replace(text.clone()));
            on_change.run((text, verdict.is_ok()));
        });
    }
    let on_input = {
        let pending = pending.clone();
        move |ev: leptos::ev::Event| {
            let text = event_target_value(&ev);
            let verdict = validate(&text);
            let valid = verdict.is_ok();
            error.set(verdict.err());
            edit.update(|e| e.typed(text.clone()));
            let previous = pending.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some((handle, ..)) = previous {
                handle.clear();
            }
            if debounce_ms == 0 {
                emit(text, valid);
                return;
            }
            let due = pending.clone();
            let fire = move || {
                let held = due.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some((_, text, valid)) = held {
                    emit(text, valid);
                }
            };
            match set_timeout_with_handle(fire, Duration::from_millis(debounce_ms)) {
                Ok(handle) => {
                    *pending.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some((handle, text, valid));
                }
                Err(_) => emit(text, valid),
            }
        }
    };
    view! {
        <textarea id=id rows=rows class=class prop:value=move || edit.with(|e| e.text().to_owned()) on:input=on_input />
        {move || error.get().map(|e| view! { <p class="mt-1 text-sm text-red-500">{e}</p> })}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::transport::fake, state::AppState};
    use serde_json::json;
    use std::{
        cell::Cell,
        future::Future,
        pin::pin,
        rc::Rc,
        task::{Context, Poll, Waker},
    };

    // 01 S2 / G7: one save in flight per key; rapid edits coalesce, latest wins.
    #[test]
    fn save_queue_coalesces_to_latest() {
        let mut q = SaveQueue::default();
        assert_eq!(q.submit("k", json!([1])), Some(json!([1])));
        assert_eq!(q.submit("k", json!([1, 2])), None);
        assert_eq!(q.submit("k", json!([1, 2, 3])), None);
        assert_eq!(q.latest("k"), Some(json!([1, 2, 3])));
        // Another key is independent.
        assert_eq!(q.submit("other", json!("x")), Some(json!("x")));
        assert_eq!(q.finish("k"), Some(json!([1, 2, 3])));
        assert_eq!(q.latest("k"), Some(json!([1, 2, 3])));
        assert_eq!(q.finish("k"), None);
        assert_eq!(q.latest("k"), None);
        assert_eq!(q.submit("k", json!([4])), Some(json!([4])));
    }

    // 01 S2 / G7: while the first POST is outstanding no second one is sent; its completion
    // (however late) sends only the latest value, once.
    #[test]
    fn rapid_array_edits_send_first_then_latest() {
        let s = AppState::for_tests().settings;
        fake::respond("POST api/setting", 200, "");
        fake::respond("POST api/setting", 200, "");
        let queue = Mutex::new(SaveQueue::default());
        let release = Rc::new(Cell::new(false));
        let first = queue
            .lock()
            .unwrap()
            .submit(TARGET_LANGUAGES_KEY, json!([{"name":"Dutch","code":"nl"}]))
            .unwrap();
        let gate = release.clone();
        let mut driver = pin!(run_saves(&queue, TARGET_LANGUAGES_KEY, first, |value| {
            let gate = gate.clone();
            async move {
                save_array(s, TARGET_LANGUAGES_KEY, &value).await.unwrap();
                std::future::poll_fn(|_| {
                    if gate.get() {
                        Poll::Ready(())
                    } else {
                        Poll::Pending
                    }
                })
                .await;
            }
        }));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(driver.as_mut().poll(&mut cx).is_pending());
        // German, then French, while the Dutch save has not completed.
        let german = json!([{"name":"Dutch","code":"nl"},{"name":"German","code":"de"}]);
        let french = json!([
            {"name":"Dutch","code":"nl"},{"name":"German","code":"de"},{"name":"French","code":"fr"}
        ]);
        assert!(
            queue
                .lock()
                .unwrap()
                .submit(TARGET_LANGUAGES_KEY, german)
                .is_none()
        );
        assert!(
            queue
                .lock()
                .unwrap()
                .submit(TARGET_LANGUAGES_KEY, french.clone())
                .is_none()
        );
        assert_eq!(fake::lines(), ["POST api/setting"]);
        release.set(true);
        assert!(driver.as_mut().poll(&mut cx).is_ready());
        assert_eq!(fake::lines(), ["POST api/setting", "POST api/setting"]);
        assert_eq!(fake::calls()[1].json()["value"], french.to_string());
        assert_eq!(s.get(TARGET_LANGUAGES_KEY), french.to_string());
    }

    const TARGET_LANGUAGES_KEY: &str = crate::state::keys::TARGET_LANGUAGES;

    // 01 G4/G7, S3: an echo of an earlier save never replaces text being edited.
    #[test]
    fn stale_echo_does_not_overwrite_editing() {
        let same: fn(&str, &str) -> bool = |a, b| a == b;
        let mut e = EditText::new("a".into());
        e.typed("ab".into());
        assert!(!e.outside("a", same), "echo of the older save while typing");
        assert_eq!(e.text(), "ab");
        e.typed("abc".into());
        e.settled();
        // Settled (saved), a later echo from elsewhere is followed again.
        assert!(e.outside("abc!", same));
        assert_eq!(e.text(), "abc!");
        // An equivalent value (e.g. the minified form) keeps the user's formatting.
        let loose: fn(&str, &str) -> bool = |a, b| a.replace(' ', "") == b;
        let mut e = EditText::new("{ \"a\": 1 }".into());
        assert!(!e.outside("{\"a\":1}", loose));
        assert_eq!(e.text(), "{ \"a\": 1 }");
        e.replace("preset".into());
        assert_eq!(e.text(), "preset");
    }
    // 01 G3 / S2/S6/S7: a pending load cannot write after navigation or a newer reload.
    #[test]
    fn pending_load_disposal_and_supersession() {
        use std::{
            future::Future,
            pin::pin,
            task::{Context, Poll, Waker},
        };
        let owner = Owner::new();
        let gate = owner.with(RequestGate::new);
        let first = gate.begin();
        let second = gate.begin();
        assert!(!first.is_current());
        assert!(second.is_current());
        let value = owner.with(|| RwSignal::new(0));
        let ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let response = ready.clone();
        let mut load = pin!(async move {
            std::future::poll_fn(|_| {
                if response.load(std::sync::atomic::Ordering::SeqCst) {
                    Poll::Ready(42)
                } else {
                    Poll::Pending
                }
            })
            .await;
            if second.is_current() {
                value.set(42);
            }
        });
        let mut cx = Context::from_waker(Waker::noop());
        assert!(load.as_mut().poll(&mut cx).is_pending());
        owner.cleanup();
        ready.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(load.as_mut().poll(&mut cx).is_ready());
        assert!(value.try_get_untracked().is_none());
    }
}
