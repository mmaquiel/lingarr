//! Themes (01 G6): setting `theme`, browser localStorage, and a class on `<html>`.
//!
//! The CSS for each theme is in `style/main.css`; the list below must match it.

use leptos::prelude::*;

/// Every theme of the original client (`ts/store/instance.ts`), in the order of 01 G6.
pub const THEMES: [&str; 14] = [
    "lingarr",
    "solarized-light",
    "solarized-dark",
    "dracula",
    "nord",
    "monokai",
    "material-dark",
    "gotham",
    "gruvbox",
    "cyberpunk-neon",
    "horizon",
    "sonarr",
    "radarr",
    "bazarr",
];

/// The default theme (07 seed of `theme`).
pub const DEFAULT_THEME: &str = "lingarr";

const STORAGE_KEY: &str = "theme";

/// A known theme name, or the default.
pub fn normalize(name: &str) -> &'static str {
    THEMES
        .iter()
        .find(|t| **t == name.trim())
        .copied()
        .unwrap_or(DEFAULT_THEME)
}

/// Display name: `solarized-light` → `Solarized Light`.
pub fn label(name: &str) -> String {
    name.split('-')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The current theme.
#[derive(Debug, Clone, Copy)]
pub struct ThemeState {
    current: RwSignal<&'static str>,
}

impl ThemeState {
    pub(super) fn new() -> Self {
        Self {
            current: RwSignal::new(normalize(&stored().unwrap_or_default())),
        }
    }

    #[cfg(test)]
    pub(super) fn for_tests() -> Self {
        Self {
            current: RwSignal::new(DEFAULT_THEME),
        }
    }

    /// The current theme name. Tracked.
    pub fn current(&self) -> &'static str {
        self.current.get()
    }

    /// Applies a theme locally: `<html>` class and localStorage. Saving the `theme` setting
    /// is the caller's job (the header switcher does both).
    pub fn apply(&self, name: &str) {
        let theme = normalize(name);
        self.current.set(theme);
        set_html_class(theme);
        if let Some(storage) = local_storage() {
            let _ = storage.set_item(STORAGE_KEY, theme);
        }
    }
}

/// Applies the theme saved in localStorage, before anything renders (no flash of the
/// default theme while settings load).
pub fn apply_stored() {
    set_html_class(normalize(&stored().unwrap_or_default()));
}

fn stored() -> Option<String> {
    local_storage()?.get_item(STORAGE_KEY).ok().flatten()
}

fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn set_html_class(theme: &str) {
    if let Some(html) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        html.set_class_name(theme);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 01 G6: the theme list of the original client.
    #[test]
    fn theme_list() {
        assert_eq!(THEMES.len(), 14);
        for name in [
            "lingarr",
            "solarized-light",
            "solarized-dark",
            "dracula",
            "nord",
            "monokai",
            "material-dark",
            "gotham",
            "gruvbox",
        ] {
            assert!(THEMES.contains(&name), "{name}");
        }
        assert_eq!(THEMES[0], DEFAULT_THEME);
        let unique: std::collections::HashSet<_> = THEMES.iter().collect();
        assert_eq!(unique.len(), THEMES.len());
    }

    // 01 G6: every theme has a CSS class in style/main.css.
    #[test]
    fn every_theme_has_css() {
        let css = include_str!("../../style/main.css");
        for name in THEMES {
            assert!(css.contains(&format!(".{name} {{")), "{name}");
        }
    }

    // 01 G6: unknown names fall back to the default.
    #[test]
    fn normalize_and_label() {
        assert_eq!(normalize("dracula"), "dracula");
        assert_eq!(normalize(" nord "), "nord");
        assert_eq!(normalize("Dracula"), DEFAULT_THEME);
        assert_eq!(normalize(""), DEFAULT_THEME);
        assert_eq!(label("solarized-light"), "Solarized Light");
        assert_eq!(label("lingarr"), "Lingarr");
    }
}
