//! Page frames: the main layout (sidebar, header, G3 loading), the auth layout and the
//! settings sub-navigation.

mod auth_layout;
mod header;
mod main_layout;
mod settings_layout;
mod sidebar;

pub use auth_layout::AuthLayout;
pub use main_layout::MainLayout;
pub use settings_layout::{SETTINGS_NAV, SettingsLayout};

use crate::base::{base_path, strip_base_path};

/// True when the current pathname is on `app_path` or below it (`/` matches only itself).
pub(crate) fn is_active(pathname: &str, app_path: &str) -> bool {
    let current = strip_base_path(pathname, base_path());
    path_matches(&current, app_path)
}

fn path_matches(current: &str, app_path: &str) -> bool {
    let current = current.trim_end_matches('/');
    let app_path = app_path.trim_end_matches('/');
    if app_path.is_empty() {
        return current.is_empty();
    }
    current == app_path
        || current
            .strip_prefix(app_path)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::path_matches;

    // 01 G5: sidebar highlights the current section.
    #[test]
    fn active_sections() {
        assert!(path_matches("/", "/"));
        assert!(!path_matches("/movies", "/"));
        assert!(path_matches("/settings/logs", "/settings"));
        assert!(path_matches("/translations/12", "/translations"));
        assert!(!path_matches("/translationsx", "/translations"));
        assert!(path_matches("/movies/", "/movies"));
    }
}
