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

    /// The cached answer, without starting a check. Untracked.
    pub fn cached(&self) -> Option<bool> {
        self.status.get_untracked()
    }

    fn check(&self) {
        if self.checking.get_value() {
            return;
        }
        self.checking.set_value(true);
        let this = *self;
        spawn_local(async move {
            this.refresh().await;
            this.checking.set_value(false);
        });
    }

    /// Asks the server and caches the answer (01 G1).
    pub async fn refresh(&self) {
        let result = authenticated().await;
        self.requires_onboarding
            .set(result == AuthCheck::RequiresOnboarding);
        self.status.set(Some(result == AuthCheck::Authenticated));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::transport::fake;

    // 01 G1: `GET /api/auth/authenticated` once; a true answer is cached, so later guarded
    // navigations don't call it again.
    #[test]
    fn caches_authenticated() {
        let auth = AuthState::new();
        assert_eq!(auth.cached(), None);
        fake::respond(
            "GET api/auth/authenticated",
            200,
            r#"{"authenticated":true,"requiresOnboarding":false}"#,
        );
        fake::block_on(auth.refresh());
        assert_eq!(auth.condition(), Some(true));
        assert_eq!(auth.condition(), Some(true));
        assert_eq!(fake::lines(), ["GET api/auth/authenticated"]);
        // Logout forgets it, so the next protected route asks again.
        auth.reset();
        assert_eq!(auth.cached(), None);
    }

    // 01 G1: a failed check redirects to login; onboarding first if required; the check
    // never hard-navigates itself (no G2 interceptor).
    #[test]
    fn redirects_when_not_authenticated() {
        fake::set_location("/movies");
        let auth = AuthState::new();
        fake::respond("GET api/auth/authenticated", 401, "");
        fake::block_on(auth.refresh());
        assert_eq!(auth.cached(), Some(false));
        assert_eq!(auth.redirect_path(), "/auth/login");
        assert!(fake::navigations().is_empty());

        fake::respond(
            "GET api/auth/authenticated",
            200,
            r#"{"authenticated":false,"requiresOnboarding":true}"#,
        );
        fake::block_on(auth.refresh());
        assert_eq!(auth.cached(), Some(false));
        assert_eq!(auth.redirect_path(), "/auth/onboarding");

        auth.set_authenticated();
        assert_eq!(auth.cached(), Some(true));
    }
}
