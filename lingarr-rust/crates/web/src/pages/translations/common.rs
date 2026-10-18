//! Rules and small views shared by the list and the detail page (01 T1–T4).

use crate::api::translations::Action;
use crate::components::{Badge, BadgeVariant};
use chrono::{DateTime, Utc};
use leptos::prelude::*;
use lingarr_types::enums::TranslationStatus;

/// Cancelled, Failed, Completed or Interrupted (03 §Frontend event handling rules).
pub fn is_final(status: TranslationStatus) -> bool {
    !matches!(
        status,
        TranslationStatus::Pending | TranslationStatus::InProgress
    )
}

/// 01 T2: Cancel while Pending/InProgress; otherwise Resume (only Failed, Cancelled or
/// Interrupted), Retry and Remove.
pub fn allowed_actions(status: TranslationStatus) -> &'static [Action] {
    match status {
        TranslationStatus::Pending | TranslationStatus::InProgress => &[Action::Cancel],
        TranslationStatus::Failed
        | TranslationStatus::Cancelled
        | TranslationStatus::Interrupted => &[Action::Resume, Action::Retry, Action::Remove],
        TranslationStatus::Completed => &[Action::Retry, Action::Remove],
    }
}

/// Button text and tooltip of an action.
pub const fn action_label(action: Action) -> (&'static str, &'static str) {
    match action {
        Action::Cancel => ("Cancel", "Cancel the translation"),
        Action::Resume => ("Resume", "Resume — reuse already-translated lines"),
        Action::Retry => ("Retry", "Retry — start over"),
        Action::Remove => ("Remove", "Remove the request"),
    }
}

/// A subtitle time in ms as `hh:mm:ss.mmm`; `-` when unknown (01 T4).
pub fn format_time(ms: Option<i32>) -> String {
    let Some(ms) = ms else {
        return "-".to_owned();
    };
    let ms = i64::from(ms.max(0));
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms % 3_600_000 / 60_000,
        ms % 60_000 / 1000,
        ms % 1000
    )
}

/// Created/completed time. Shown in UTC: the web crate has no time-zone source (as A5).
pub fn format_date_time(t: DateTime<Utc>) -> String {
    t.format("%Y-%m-%d %H:%M:%S UTC").to_string()
}

/// A progress value clamped to 0–100.
pub fn clamp_progress(progress: i32) -> i32 {
    progress.clamp(0, 100)
}

/// Status text and badge colour.
pub const fn status_display(status: TranslationStatus) -> (&'static str, BadgeVariant) {
    match status {
        TranslationStatus::Pending => ("Pending", BadgeVariant::Neutral),
        TranslationStatus::InProgress => ("In Progress", BadgeVariant::Accent),
        TranslationStatus::Completed => ("Completed", BadgeVariant::Success),
        TranslationStatus::Failed => ("Failed", BadgeVariant::Error),
        TranslationStatus::Cancelled => ("Cancelled", BadgeVariant::Warning),
        TranslationStatus::Interrupted => ("Interrupted", BadgeVariant::Warning),
    }
}

#[component]
pub fn StatusBadge(status: TranslationStatus) -> impl IntoView {
    let (label, variant) = status_display(status);
    view! { <Badge variant=variant>{label}</Badge> }
}

/// An uppercased language code.
#[component]
pub fn LanguageBadge(#[prop(into)] code: String) -> impl IntoView {
    view! { <Badge class="bg-primary">{code.to_uppercase()}</Badge> }
}

/// A horizontal bar for a 0–100 value.
#[component]
pub fn ProgressBar(progress: i32) -> impl IntoView {
    let progress = clamp_progress(progress);
    view! {
        <div
            class="h-2 w-full overflow-hidden rounded-full bg-primary"
            role="progressbar"
            aria-valuemin="0"
            aria-valuemax="100"
            aria-valuenow=progress
            title=format!("{progress}%")
        >
            <div class="h-full rounded-full bg-accent transition-all" style=format!("width: {progress}%")></div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TranslationStatus::*;
    use chrono::TimeZone;

    // 03 §Frontend event handling rules: the four final statuses.
    #[test]
    fn final_statuses() {
        assert!(!is_final(Pending));
        assert!(!is_final(InProgress));
        for s in [Completed, Failed, Cancelled, Interrupted] {
            assert!(is_final(s));
        }
    }

    // 01 T2: actions only for the allowed statuses.
    #[test]
    fn actions_per_status() {
        assert_eq!(allowed_actions(Pending), [Action::Cancel]);
        assert_eq!(allowed_actions(InProgress), [Action::Cancel]);
        assert_eq!(allowed_actions(Completed), [Action::Retry, Action::Remove]);
        for s in [Failed, Cancelled, Interrupted] {
            assert_eq!(
                allowed_actions(s),
                [Action::Resume, Action::Retry, Action::Remove]
            );
        }
    }

    // 01 T4: start/end as `hh:mm:ss.mmm`, `-` when absent.
    #[test]
    fn time_format() {
        assert_eq!(format_time(None), "-");
        assert_eq!(format_time(Some(0)), "00:00:00.000");
        assert_eq!(format_time(Some(3500)), "00:00:03.500");
        assert_eq!(format_time(Some(61_001)), "00:01:01.001");
        assert_eq!(format_time(Some(3_723_045)), "01:02:03.045");
        assert_eq!(format_time(Some(100 * 3_600_000)), "100:00:00.000");
        assert_eq!(format_time(Some(-5)), "00:00:00.000");
    }

    // 01 T1/T4: created/completed times.
    #[test]
    fn date_time_format() {
        let t = Utc.with_ymd_and_hms(2024, 5, 6, 7, 8, 9).unwrap();
        assert_eq!(format_date_time(t), "2024-05-06 07:08:09 UTC");
    }

    // 01 T1/T4: the bar never leaves 0–100.
    #[test]
    fn progress_clamped() {
        assert_eq!(clamp_progress(-1), 0);
        assert_eq!(clamp_progress(42), 42);
        assert_eq!(clamp_progress(250), 100);
    }

    // 01 T1: status labels.
    #[test]
    fn status_labels() {
        assert_eq!(status_display(InProgress).0, "In Progress");
        assert_eq!(status_display(Failed).1, BadgeVariant::Error);
    }
}
