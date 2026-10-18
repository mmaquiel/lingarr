//! Active translations (Pending + InProgress), for the sidebar badge (01 G5) and the
//! per-media "N running / N pending" badges (01 M10).

use crate::api;
use leptos::prelude::*;
use lingarr_types::enums::TranslationStatus;
use lingarr_types::requests::ActiveTranslation;

/// The active-translations list, kept current by the layout (load on mount and on every
/// reconnect, `ActiveTranslations` events in between; 01 G3, 03).
#[derive(Debug, Clone, Copy)]
pub struct ActiveTranslations {
    items: RwSignal<Vec<ActiveTranslation>>,
}

impl ActiveTranslations {
    pub(super) fn new() -> Self {
        Self {
            items: RwSignal::new(Vec::new()),
        }
    }

    /// `GET /api/translationRequest/active`; a failure keeps the previous list.
    pub async fn load(&self) {
        if let Ok(items) = api::translations::active().await {
            self.items.set(items);
        }
    }

    /// Replaces the list (an `ActiveTranslations` event).
    pub fn set(&self, items: Vec<ActiveTranslation>) {
        self.items.set(items);
    }

    /// The list. Tracked.
    pub fn items(&self) -> Signal<Vec<ActiveTranslation>> {
        self.items.into()
    }

    /// Number of active requests. Tracked.
    pub fn count(&self) -> usize {
        self.items.with(|items| active_count(items))
    }
}

/// Requests that are Pending or InProgress (01 G5).
pub fn active_count(items: &[ActiveTranslation]) -> usize {
    items
        .iter()
        .filter(|t| {
            matches!(
                t.status,
                TranslationStatus::Pending | TranslationStatus::InProgress
            )
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lingarr_types::enums::MediaType;

    // 01 G5: badge counts Pending + InProgress.
    #[test]
    fn counts_active() {
        let item = |status| ActiveTranslation {
            media_id: Some(1),
            media_type: MediaType::Movie,
            status,
        };
        let items = [
            item(TranslationStatus::Pending),
            item(TranslationStatus::InProgress),
            item(TranslationStatus::Completed),
        ];
        assert_eq!(active_count(&items), 2);
        assert_eq!(active_count(&[]), 0);
    }
}
