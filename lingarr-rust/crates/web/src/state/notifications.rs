//! Transient toasts (01 G7 "saved" notification, A5 success messages).
//!
//! Rendered by [`crate::components::notifications::NotificationArea`] in the main layout.

use leptos::prelude::*;
use std::time::Duration;

/// How long a toast stays (01 A5: success messages clear after 3 s).
pub const TOAST_DURATION: Duration = Duration::from_secs(3);

/// Toast style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Info,
}

/// One toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub message: String,
}

/// The toast list.
#[derive(Debug, Clone, Copy)]
pub struct Notifications {
    items: RwSignal<Vec<Toast>>,
    next_id: StoredValue<u64>,
}

impl Notifications {
    pub(super) fn new() -> Self {
        Self {
            items: RwSignal::new(Vec::new()),
            next_id: StoredValue::new(0),
        }
    }

    /// Shows a toast for [`TOAST_DURATION`].
    pub fn push(&self, kind: ToastKind, message: impl Into<String>) {
        let id = self.next_id.get_value() + 1;
        self.next_id.set_value(id);
        self.items.update(|items| {
            items.push(Toast {
                id,
                kind,
                message: message.into(),
            })
        });
        let this = *self;
        set_timeout(move || this.dismiss(id), TOAST_DURATION);
    }

    /// The G7 "saved" toast.
    pub fn saved(&self) {
        self.push(ToastKind::Success, "Saved");
    }

    pub fn success(&self, message: impl Into<String>) {
        self.push(ToastKind::Success, message);
    }

    pub fn error(&self, message: impl Into<String>) {
        self.push(ToastKind::Error, message);
    }

    pub fn info(&self, message: impl Into<String>) {
        self.push(ToastKind::Info, message);
    }

    /// Removes a toast.
    pub fn dismiss(&self, id: u64) {
        self.items.update(|items| items.retain(|t| t.id != id));
    }

    /// The current toasts. Tracked.
    pub fn items(&self) -> Signal<Vec<Toast>> {
        self.items.into()
    }
}
