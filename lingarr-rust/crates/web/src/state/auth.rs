//! The G1 route guard state: `GET /api/auth/authenticated` once, cached while true (01 G1).

use crate::api::auth::{AuthCheck, authenticated};
use leptos::prelude::*;
use leptos::task::spawn_local;

/// Cached authentication state.
#[derive(Debug, Clone, Copy)]
pub struct AuthState {
    /// `None` = unknown (check pending), `Some(true)` = may enter, `Some(false)` = redirect.
    status: RwSignal<Option<bool>>,
    requires_onboarding: RwSignal<bool>,
    checking: StoredValue<bool>,
}

impl AuthState {
    pub(super) fn new() -> Self {
        Self {
            status: RwSignal::new(None),
            requires_onboarding: RwSignal::new(false),
            checking: StoredValue::new(false),
        }
    }

    /// The guard condition for protected routes: starts the check when the state is
    /// unknown and returns the cached answer (`None` while checking). Tracked.
    pub fn condition(&self) -> Option<bool> {
        let status = self.status.get();
        if status.is_none() {
            self.check();
        }
        status
    }

    /// Where the guard sends a visitor that may not enter.
    pub fn redirect_path(&self) -> &'static str {
        if self.requires_onboarding.get_untracked() {
            "/auth/onboarding"
        } else {
            "/auth/login"
        }
    }

    /// Marks the session as authenticated (after login or onboarding).
    pub fn set_authenticated(&self) {
        self.requires_onboarding.set(false);
        self.status.set(Some(true));
    }

    /// Forgets the cached answer, so the next protected route checks again (login and
    /// onboarding pages, logout).
    pub fn reset(&self) {
        self.status.set(None);
    }

    fn check(&self) {
        if self.checking.get_value() {
            return;
        }
        self.checking.set_value(true);
        let this = *self;
        spawn_local(async move {
            let result = authenticated().await;
            this.checking.set_value(false);
            this.requires_onboarding
                .set(result == AuthCheck::RequiresOnboarding);
            this.status.set(Some(result == AuthCheck::Authenticated));
        });
    }
}
