//! One registration policy for startup and setting reactions (04; Q13, Q34).
use lingarr_core::{
    Result,
    jobs::{JobKind, JobQueue, RecurringJobSpec},
    settings::{self, SettingChanged, SettingsStore},
};

const AUTOMATION: &[&str] = &[
    settings::AUTOMATION_ENABLED,
    settings::TRANSLATION_SCHEDULE,
    settings::MAX_TRANSLATIONS_PER_RUN,
];
const SYNC: &[&str] = &[settings::MOVIE_SCHEDULE, settings::SHOW_SCHEDULE];

/// Reconcile all recurring jobs at startup, removing stale disabled automation.
/// RecurringJobSpec/JobQueue guarantee UTC for every registration (Q13).
pub async fn register_recurring(settings: &dyn SettingsStore, queue: &dyn JobQueue) -> Result<()> {
    reconcile(settings, queue, true, true, true).await
}
/// Call once with the actual changed keys after a committed settings write (Q34).
/// Other setting reactions (credentials, hashes, service/batch) remain with W2-api.
pub async fn recurring_settings_changed(
    settings: &dyn SettingsStore,
    queue: &dyn JobQueue,
    changes: &[SettingChanged],
) -> Result<()> {
    let changed = |keys: &[&str]| changes.iter().any(|c| keys.contains(&c.key.as_str()));
    let complete = |keys: &'static [&'static str]| async move {
        let values = settings.get_many(keys).await?;
        Ok::<_, lingarr_core::LingarrError>(
            keys.iter()
                .all(|key| values.get(*key).is_some_and(|v| !v.is_empty())),
        )
    };
    reconcile(
        settings,
        queue,
        changed(SYNC) && complete(SYNC).await?,
        changed(AUTOMATION) && complete(AUTOMATION).await?,
        false,
    )
    .await
}
async fn reconcile(
    settings: &dyn SettingsStore,
    queue: &dyn JobQueue,
    sync: bool,
    automation: bool,
    system: bool,
) -> Result<()> {
    if sync {
        for (kind, key) in [
            (JobKind::SyncMovie, settings::MOVIE_SCHEDULE),
            (JobKind::SyncShow, settings::SHOW_SCHEDULE),
        ] {
            let cron = settings
                .get(key)
                .await?
                .unwrap_or_else(|| settings::default_value(key).unwrap().into());
            queue
                .add_or_update_recurring(RecurringJobSpec::for_kind(kind, cron))
                .await?;
        }
    }
    if automation {
        if settings.get_bool(settings::AUTOMATION_ENABLED).await? {
            let cron = settings
                .get(settings::TRANSLATION_SCHEDULE)
                .await?
                .unwrap_or_else(|| {
                    settings::default_value(settings::TRANSLATION_SCHEDULE)
                        .unwrap()
                        .into()
                });
            queue
                .add_or_update_recurring(RecurringJobSpec::for_kind(
                    JobKind::AutomatedTranslation,
                    cron,
                ))
                .await?;
        } else {
            queue
                .remove_recurring(JobKind::AutomatedTranslation.name())
                .await?;
        }
    }
    if system {
        for kind in [JobKind::Cleanup, JobKind::Statistics] {
            queue
                .add_or_update_recurring(RecurringJobSpec::for_kind(
                    kind,
                    kind.fixed_cron().unwrap(),
                ))
                .await?;
        }
    }
    Ok(())
}
