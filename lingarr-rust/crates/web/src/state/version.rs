//! Version info for the sidebar badge (01 G3, G5).

use crate::api;
use leptos::prelude::*;
use lingarr_types::version::VersionResponse;

/// The sidebar badge (01 G5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionBadge {
    /// `Development`, amber.
    Development,
    /// `Update X is available`, green.
    Update(String),
    /// `Version: X`.
    Current(String),
}

impl VersionBadge {
    /// The badge for a version response; `None` before the version is known.
    pub fn of(version: &VersionResponse) -> Option<Self> {
        if version.current_version.is_empty() {
            None
        } else if version.is_development {
            Some(Self::Development)
        } else if version.new_version {
            Some(Self::Update(version.latest_version.clone()))
        } else {
            Some(Self::Current(version.current_version.clone()))
        }
    }

    /// Badge text.
    pub fn text(&self) -> String {
        match self {
            Self::Development => "Development".to_owned(),
            Self::Update(v) => format!("Update {v} is available"),
            Self::Current(v) => format!("Version: {v}"),
        }
    }
}

/// Version info loaded on layout mount.
#[derive(Debug, Clone, Copy)]
pub struct VersionState {
    info: RwSignal<Option<VersionResponse>>,
}

impl VersionState {
    pub(super) fn new() -> Self {
        Self {
            info: RwSignal::new(None),
        }
    }

    /// `GET /api/version`; failures leave the badge hidden.
    pub async fn load(&self) {
        if let Ok(version) = api::version::get().await {
            self.info.set(Some(version));
        }
    }

    /// The badge to show. Tracked.
    pub fn badge(&self) -> Option<VersionBadge> {
        self.info.with(|v| v.as_ref().and_then(VersionBadge::of))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(new: bool, dev: bool, current: &str, latest: &str) -> VersionResponse {
        VersionResponse {
            new_version: new,
            is_development: dev,
            current_version: current.into(),
            latest_version: latest.into(),
        }
    }

    // 01 G5: Development (amber) / Update X is available (green) / Version: X.
    #[test]
    fn version_badge() {
        assert_eq!(
            VersionBadge::of(&version(false, true, "dev-abc", "1.2.0")),
            Some(VersionBadge::Development)
        );
        let update = VersionBadge::of(&version(true, false, "1.1.0", "1.2.0")).unwrap();
        assert_eq!(update.text(), "Update 1.2.0 is available");
        let current = VersionBadge::of(&version(false, false, "1.2.0", "1.2.0")).unwrap();
        assert_eq!(current.text(), "Version: 1.2.0");
        assert_eq!(VersionBadge::of(&version(false, false, "", "")), None);
    }
}
