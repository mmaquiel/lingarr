//! Settings-specific controls and testable save flows (01 G7).
use crate::{
    api::ApiResult,
    components::{InputKind, SettingInput},
    state::{Settings, use_app},
    validation::{Validator, json_value_to_save, normalize_setting},
};
use leptos::{prelude::*, task::spawn_local};
use serde_json::Value;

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

/// Capture context while mounting, then save compound editors without accessing disposed state.
pub fn array_saver() -> Callback<(&'static str, Value)> {
    let app = use_app();
    let gate = RequestGate::new();
    Callback::new(move |(key, value): (&'static str, Value)| {
        let ticket = gate.begin();
        spawn_local(async move {
            let result = save_array(app.settings, key, &value).await;
            if !ticket.is_current() {
                return;
            }
            match result {
                Ok(true) => app.notifications.saved(),
                Ok(false) => (),
                Err(e) => app.notifications.error(e.message()),
            }
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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
