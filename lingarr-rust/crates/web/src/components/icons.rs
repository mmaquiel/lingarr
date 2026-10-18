//! Inline SVG icons (stroke style, `currentColor`).

use leptos::prelude::*;

/// The icon set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Menu,
    Close,
    Home,
    Movie,
    Show,
    Language,
    Settings,
    Logout,
    Key,
    Theme,
    Integration,
    Automation,
    Tasks,
    Logs,
    Folder,
    Subtitle,
    Services,
    Eye,
    EyeOff,
    Spinner,
    ChevronUp,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Check,
    Reload,
}

impl IconKind {
    const fn path(self) -> &'static str {
        match self {
            Self::Menu => "M4 6h16M4 12h16M4 18h16",
            Self::Close => "M6 6l12 12M18 6L6 18",
            Self::Home => "M3 11l9-8 9 8M5 10v10h5v-6h4v6h5V10",
            Self::Movie => "M4 5h16v14H4zM8 5v14M16 5v14M4 9h4M4 15h4M16 9h4M16 15h4",
            Self::Show => "M3 7h18v12H3zM8 3l4 4 4-4",
            Self::Language => {
                "M4 5h8M8 3v2M6 5c0 4 2 7 5 9M10 5c-1 4-3 7-6 9M13 21l4-9 4 9M14.5 18h5"
            }
            Self::Settings => {
                "M12 9a3 3 0 100 6 3 3 0 000-6zM12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9L7 7M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1"
            }
            Self::Logout => "M15 12H3M7 8l-4 4 4 4M11 4h8v16h-8",
            Self::Key => {
                "M15 4a5 5 0 11-4.6 7L4 17.4V20h3v-2h2v-2h2l1.4-1.4A5 5 0 0115 4zM16 8h.01"
            }
            Self::Theme => "M12 3a9 9 0 100 18 9 9 0 000-18zM12 3v18M12 8h7M12 13h9M12 18h6",
            Self::Integration => "M9 2v6M15 2v6M6 8h12v4a6 6 0 01-12 0zM12 18v4",
            Self::Automation => "M13 2L4 14h7l-1 8 9-12h-7z",
            Self::Tasks => "M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01",
            Self::Logs => "M6 3h9l4 4v14H6zM15 3v4h4M9 12h7M9 16h7",
            Self::Folder => "M3 6h6l2 2h10v11H3z",
            Self::Subtitle => "M3 5h18v14H3zM7 11h4M13 11h4M7 15h10",
            Self::Services => "M4 4h16v6H4zM4 14h16v6H4zM8 7h.01M8 17h.01",
            Self::Eye => {
                "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 100 6 3 3 0 000-6z"
            }
            Self::EyeOff => {
                "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 100 6 3 3 0 000-6zM3 3l18 18"
            }
            Self::Spinner => "M12 3a9 9 0 109 9",
            Self::ChevronUp => "M6 15l6-6 6 6",
            Self::ChevronDown => "M6 9l6 6 6-6",
            Self::ChevronLeft => "M15 6l-6 6 6 6",
            Self::ChevronRight => "M9 6l6 6-6 6",
            Self::Check => "M5 12l5 5 9-10",
            Self::Reload => "M20 12a8 8 0 11-2.3-5.7M20 4v4h-4",
        }
    }
}

/// An icon; `class` sets its size (default `h-4 w-4`).
#[component]
pub fn Icon(kind: IconKind, #[prop(optional, into)] class: Option<String>) -> impl IntoView {
    let mut class = class.unwrap_or_else(|| "h-4 w-4".to_owned());
    if kind == IconKind::Spinner {
        class.push_str(" animate-spin");
    }
    view! {
        <svg
            class=class
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            <path d=kind.path()></path>
        </svg>
    }
}
