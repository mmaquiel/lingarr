//! App-wide state, provided once by the app root as an [`AppState`] context.
//!
//! Every store is a `Copy` handle over signals, so components take it from context
//! ([`use_app`] or the `use_*` shortcuts) and move it into closures freely.

pub mod auth;
pub mod keys;
pub mod notifications;
pub mod settings;
pub mod theme;
pub mod translations;
pub mod version;

use crate::api::images::{ImageSource, poster_url};
use leptos::prelude::*;
use lingarr_types::media::ImageResponse;

pub use auth::AuthState;
pub use notifications::Notifications;
pub use settings::Settings;
pub use theme::ThemeState;
pub use translations::ActiveTranslations;
pub use version::VersionState;

/// All stores.
#[derive(Debug, Clone, Copy)]
pub struct AppState {
    pub settings: Settings,
    pub theme: ThemeState,
    pub auth: AuthState,
    pub version: VersionState,
    pub translations: ActiveTranslations,
    pub notifications: Notifications,
    /// Image URL of the last-selected movie/show poster, shown in the sidebar (01 G5).
    pub poster: RwSignal<Option<String>>,
    /// Mobile sidebar open/closed.
    pub sidebar_open: RwSignal<bool>,
}

impl AppState {
    fn new() -> Self {
        Self::with_theme(ThemeState::new())
    }

    /// The stores of native tests: there is no `window`, so no stored theme.
    #[cfg(test)]
    pub(crate) fn for_tests() -> Self {
        Self::with_theme(ThemeState::for_tests())
    }

    fn with_theme(theme: ThemeState) -> Self {
        let notifications = Notifications::new();
        Self {
            settings: Settings::new(theme, notifications),
            theme,
            auth: AuthState::new(),
            version: VersionState::new(),
            translations: ActiveTranslations::new(),
            notifications,
            poster: RwSignal::new(None),
            sidebar_open: RwSignal::new(false),
        }
    }

    /// Shows the poster of `images` in the sidebar (01 G5); W2-web-media calls this when a
    /// movie or show is selected.
    pub fn set_poster(&self, source: ImageSource, images: &[ImageResponse]) {
        self.poster.set(poster_url(source, images));
    }
}

/// Creates the stores and provides them as context (called once by the app root).
pub fn provide_state() -> AppState {
    let state = AppState::new();
    provide_context(state);
    state
}

/// All stores.
pub fn use_app() -> AppState {
    expect_context()
}

/// The settings store.
pub fn use_settings() -> Settings {
    use_app().settings
}

/// Transient toasts.
pub fn use_notifications() -> Notifications {
    use_app().notifications
}
