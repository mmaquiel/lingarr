//! One registration policy for startup and setting reactions (04; Q13, Q34).
use lingarr_core::{
    jobs::{JobKind, JobQueue, RecurringJobSpec},
    settings::{self, SettingChanged, SettingsStore},
};

const AUTOMATION: &[&str] = &[
    settings::AUTOMATION_ENABLED,
    settings::TRANSLATION_SCHEDULE,
    settings::MAX_TRANSLATIONS_PER_RUN,
];
const SYNC: &[&str] = &[settings::MOVIE_SCHEDULE, settings::SHOW_SCHEDULE];

/// A recurring job that could not be reconciled. Callers can report the summary,
/// but registration failures never prevent startup recovery from continuing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecurringFailure {
    pub job: &'static str,
    pub reason: String,
}

/// Reconcile all recurring jobs at startup, removing stale disabled automation.
/// RecurringJobSpec/JobQueue guarantee UTC for every registration (Q13).
pub async fn register_recurring(
    settings: &dyn SettingsStore,
    queue: &dyn JobQueue,
) -> Vec<RecurringFailure> {
    reconcile(settings, queue, true, true, true, None).await
}
/// Call once with the actual changed keys after a committed settings write (Q34).
/// Other setting reactions (credentials, hashes, service/batch) remain with W2-api.
pub async fn recurring_settings_changed(
    settings: &dyn SettingsStore,
    queue: &dyn JobQueue,
    changes: &[SettingChanged],
) -> Vec<RecurringFailure> {
    let changed = |keys: &[&str]| changes.iter().any(|c| keys.contains(&c.key.as_str()));
    reconcile(
        settings,
        queue,
        changed(SYNC),
        changed(AUTOMATION),
        false,
        Some(changes),
    )
    .await
}
async fn reconcile(
    settings: &dyn SettingsStore,
    queue: &dyn JobQueue,
    sync: bool,
    automation: bool,
    system: bool,
    changes: Option<&[SettingChanged]>,
) -> Vec<RecurringFailure> {
    let mut failures = Vec::new();
    if sync {
        for (kind, key) in [
            (JobKind::SyncMovie, settings::MOVIE_SCHEDULE),
            (JobKind::SyncShow, settings::SHOW_SCHEDULE),
        ] {
            let startup = changes.is_none();
            if changes.is_some_and(|changes| !changes.iter().any(|change| change.key == key)) {
                continue;
            }
            let cron = match settings.get(key).await {
                Ok(Some(value)) if startup && value.is_empty() => default_cron(key),
                Ok(Some(value)) if !value.is_empty() => value,
                Ok(Some(_)) => continue,
                Ok(None) if startup => default_cron(key),
                Ok(None) => continue,
                Err(error) => {
                    record(&mut failures, kind, error);
                    continue;
                }
            };
            if let Err(error) = queue
                .add_or_update_recurring(RecurringJobSpec::for_kind(kind, cron))
                .await
            {
                record(&mut failures, kind, error);
            }
        }
    }
    if automation {
        let complete = match settings.get_many(AUTOMATION).await {
            Ok(values) => AUTOMATION
                .iter()
                .all(|key| values.get(*key).is_some_and(|value| !value.is_empty())),
            Err(error) => {
                record(&mut failures, JobKind::AutomatedTranslation, error);
                false
            }
        };
        if complete || changes.is_none() {
            match settings.get_bool(settings::AUTOMATION_ENABLED).await {
                Ok(true) => {
                    let cron = match settings.get(settings::TRANSLATION_SCHEDULE).await {
                        Ok(Some(value)) if !value.is_empty() => value,
                        Ok(_) => default_cron(settings::TRANSLATION_SCHEDULE),
                        Err(error) => {
                            record(&mut failures, JobKind::AutomatedTranslation, error);
                            String::new()
                        }
                    };
                    if !cron.is_empty()
                        && let Err(error) = queue
                            .add_or_update_recurring(RecurringJobSpec::for_kind(
                                JobKind::AutomatedTranslation,
                                cron,
                            ))
                            .await
                    {
                        record(&mut failures, JobKind::AutomatedTranslation, error);
                    }
                }
                Ok(false) => {
                    if let Err(error) = queue
                        .remove_recurring(JobKind::AutomatedTranslation.name())
                        .await
                    {
                        record(&mut failures, JobKind::AutomatedTranslation, error);
                    }
                }
                Err(error) => record(&mut failures, JobKind::AutomatedTranslation, error),
            }
        }
    }
    if system {
        for kind in [JobKind::Cleanup, JobKind::Statistics] {
            if let Err(error) = queue
                .add_or_update_recurring(RecurringJobSpec::for_kind(
                    kind,
                    kind.fixed_cron()
                        .expect("system recurring job has a fixed cron"),
                ))
                .await
            {
                record(&mut failures, kind, error);
            }
        }
    }
    failures
}

fn default_cron(key: &str) -> String {
    settings::default_value(key)
        .expect("recurring schedule key has a seeded default")
        .into()
}

fn record(failures: &mut Vec<RecurringFailure>, kind: JobKind, error: impl std::fmt::Display) {
    let failure = RecurringFailure {
        job: kind.name(),
        reason: error.to_string(),
    };
    tracing::error!(job = failure.job, reason = %failure.reason, "Recurring job registration failed");
    failures.push(failure);
}
