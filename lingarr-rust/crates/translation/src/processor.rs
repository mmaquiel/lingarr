//! Automatic subtitle selection and duplicate guards (05 §5; Q25, Q26, Q39).
use crate::{TranslationRequestService, chain::check};
use lingarr_core::{LingarrError, Result, hash::media_hash, settings};
use lingarr_db::entities::{
    enums::TranslationStatus as Status, episodes, movies, translation_requests as requests,
};
use lingarr_subtitles::create_file_path;
use lingarr_types::{enums::MediaType, translate::FileTranslationRequest};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, Set, TransactionTrait};
use std::{collections::BTreeSet, path::Path};
use tokio_util::sync::CancellationToken;

/// Clone the application's request service; all mutations share its lifecycle gate.
#[derive(Clone)]
pub struct MediaSubtitleProcessor {
    requests: TranslationRequestService,
}
impl MediaSubtitleProcessor {
    pub fn new(requests: TranslationRequestService) -> Self {
        Self { requests }
    }
    /// Source-language setting reaction: invalidate both media inventories atomically.
    /// W2-api may use this instead of duplicating its existing reset queries.
    pub async fn reset_hashes(&self) -> Result<()> {
        let _guard = self.requests.inner.gate.lock().await;
        let tx = self
            .requests
            .inner
            .deps
            .db
            .begin()
            .await
            .map_err(LingarrError::database)?;
        movies::Entity::update_many()
            .set(movies::ActiveModel {
                media_hash: Set(None),
                ..Default::default()
            })
            .exec(&tx)
            .await
            .map_err(LingarrError::database)?;
        episodes::Entity::update_many()
            .set(episodes::ActiveModel {
                media_hash: Set(None),
                ..Default::default()
            })
            .exec(&tx)
            .await
            .map_err(LingarrError::database)?;
        tx.commit().await.map_err(LingarrError::database)
    }
    /// Reload the media row, discover subtitles, and return whether work was created.
    /// Explicit calls (webhooks) ignore inclusion and age flags, as in 05 §5.
    pub async fn process(
        &self,
        id: i32,
        kind: MediaType,
        cancel: &CancellationToken,
    ) -> Result<bool> {
        check(cancel)?;
        let deps = &self.requests.inner.deps;
        let (path, name, _) = self.row(id, kind).await?;
        // Step 1: neither absent field may change the hash.
        let (Some(path), Some(name)) = (path, name) else {
            tracing::warn!(id, ?kind, "Media has no path or file name");
            return Ok(false);
        };
        let subtitles = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(LingarrError::Cancelled),
            result = deps.media.subtitles_for_media(&path, &name) => result?,
        };
        // Step 2: no subtitles means no hash change.
        if subtitles.is_empty() {
            return Ok(false);
        }
        let values = deps
            .settings
            .get_many(&[
                settings::SOURCE_LANGUAGES,
                settings::TARGET_LANGUAGES,
                settings::IGNORE_CAPTIONS,
                settings::REMOVE_LANGUAGE_TAG,
                settings::USE_SUBTITLE_TAGGING,
                settings::SUBTITLE_TAG,
            ])
            .await?;
        let text = |key: &str| values.get(key).map(String::as_str).unwrap_or("");
        let sources = settings::parse_languages(text(settings::SOURCE_LANGUAGES));
        let targets = settings::parse_languages(text(settings::TARGET_LANGUAGES));
        let ignore = text(settings::IGNORE_CAPTIONS);
        let paths: Vec<_> = subtitles.iter().map(|s| s.path.as_str()).collect();
        // Hash raw setting codes per step 4; normalize comparisons per Q25.
        let hash = media_hash(&paths, &sources, &targets, ignore);
        let normalize = |code: &str| {
            deps.languages
                .normalize(code)
                .unwrap_or_else(|| code.to_lowercase())
        };
        let targets: BTreeSet<_> = targets.iter().map(|s| normalize(s)).collect();
        // Serialize guards, hash persistence and enqueue with API mutations and worker
        // completion. A fast failed worker can only clear the hash AFTER this write.
        let _guard = self.requests.inner.gate.lock().await;
        check(cancel)?;
        let (current_path, current_name, old_hash) = self.row(id, kind).await?;
        if current_path.as_deref() != Some(&path) || current_name.as_deref() != Some(&name) {
            return Ok(false); // a sync changed the media during discovery; scan next run
        }
        if old_hash.as_deref() == Some(&hash) {
            return Ok(false);
        }
        if sources.is_empty() || targets.is_empty() {
            tracing::warn!(id, ?kind, "No source or target languages configured");
            self.store_hash(id, kind, Some(hash)).await?;
            return Ok(false);
        }
        let Some(selected) = deps
            .media
            .select_source_subtitle(&subtitles, &sources, ignore)
        else {
            tracing::warn!(id, ?kind, "No configured source subtitle found");
            self.store_hash(id, kind, Some(hash)).await?;
            return Ok(false);
        };
        let mut remaining: BTreeSet<_> = targets
            .iter()
            .filter(|t| !selected.available_languages.contains(t))
            .cloned()
            .collect();
        // Step 8 deliberately skips the entire media, even if another target is missing.
        if ignore == "true"
            && subtitles
                .iter()
                .any(|s| !s.caption.is_empty() && targets.contains(&normalize(&s.language)))
        {
            tracing::info!(id, ?kind, "Target caption already exists; skipping media");
            self.store_hash(id, kind, Some(hash)).await?;
            return Ok(false);
        }
        // Step 9: final failure/cancellation/interruption does not prevent retries.
        let existing = requests::Entity::find()
            .filter(requests::Column::MediaId.eq(id))
            .filter(
                requests::Column::MediaType.eq(lingarr_db::entities::enums::MediaType::from(kind)),
            )
            .filter(requests::Column::Status.is_in([
                Status::Pending,
                Status::InProgress,
                Status::Completed,
            ]))
            .all(&deps.db)
            .await
            .map_err(LingarrError::database)?;
        for row in existing {
            remaining.remove(&normalize(&row.target_language));
        }
        // Q26/Q37: after retention removes Completed rows, a single language-less
        // output still proves the target exists. Do not mistake the source for output.
        if text(settings::REMOVE_LANGUAGE_TAG) == "true" && targets.len() == 1 {
            let output = create_file_path(
                &selected.subtitle.path,
                "",
                if text(settings::USE_SUBTITLE_TAGGING) == "true" {
                    text(settings::SUBTITLE_TAG)
                } else {
                    ""
                },
                &deps.cache_root,
                deps.languages.as_ref(),
            );
            if output != Path::new(&selected.subtitle.path) {
                match tokio::fs::metadata(&output).await {
                    Ok(metadata) if metadata.is_file() => remaining.clear(),
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        let mut created = false;
        for target in remaining {
            // create_locked returns an existing active id on path deduplication.
            // Such a row (possibly with a different media id) is not initiated work.
            if requests::Entity::find()
                .filter(requests::Column::SubtitleToTranslate.eq(&selected.subtitle.path))
                .filter(requests::Column::TargetLanguage.eq(&target))
                .filter(requests::Column::Status.is_in([Status::Pending, Status::InProgress]))
                .one(&deps.db)
                .await
                .map_err(LingarrError::database)?
                .is_some()
            {
                continue;
            }
            let result = async {
                check(cancel)?;
                self.requests
                    .create_locked(FileTranslationRequest {
                        media_id: id,
                        media_type: kind,
                        subtitle_path: selected.subtitle.path.clone(),
                        subtitle_format: selected.subtitle.format.clone(),
                        source_language: selected.source_language.clone(),
                        target_language: target,
                    })
                    .await
            }
            .await;
            if let Err(error) = result {
                // Enqueue failures leave recoverable Pending rows; don't memoize a
                // partially processed media item (05 §5 hash reset semantics).
                self.store_hash(id, kind, None).await?;
                return Err(error);
            }
            created = true;
        }
        self.store_hash(id, kind, Some(hash)).await?;
        Ok(created)
    }
    async fn row(
        &self,
        id: i32,
        kind: MediaType,
    ) -> Result<(Option<String>, Option<String>, Option<String>)> {
        let db = &self.requests.inner.deps.db;
        match kind {
            MediaType::Movie => movies::Entity::find_by_id(id)
                .one(db)
                .await
                .map_err(LingarrError::database)?
                .map(|r| (r.path, r.file_name, r.media_hash)),
            MediaType::Episode => episodes::Entity::find_by_id(id)
                .one(db)
                .await
                .map_err(LingarrError::database)?
                .map(|r| (r.path, r.file_name, r.media_hash)),
            _ => {
                return Err(LingarrError::InvalidInput(
                    "Processor requires Movie or Episode".into(),
                ));
            }
        }
        .ok_or_else(|| LingarrError::NotFound(format!("{kind:?} {id}")))
    }
    async fn store_hash(&self, id: i32, kind: MediaType, hash: Option<String>) -> Result<()> {
        let db = &self.requests.inner.deps.db;
        match kind {
            MediaType::Movie => {
                movies::Entity::update_many()
                    .set(movies::ActiveModel {
                        media_hash: Set(hash),
                        ..Default::default()
                    })
                    .filter(movies::Column::Id.eq(id))
                    .exec(db)
                    .await
                    .map_err(LingarrError::database)?;
            }
            MediaType::Episode => {
                episodes::Entity::update_many()
                    .set(episodes::ActiveModel {
                        media_hash: Set(hash),
                        ..Default::default()
                    })
                    .filter(episodes::Column::Id.eq(id))
                    .exec(db)
                    .await
                    .map_err(LingarrError::database)?;
            }
            _ => {
                return Err(LingarrError::InvalidInput(
                    "Processor requires Movie or Episode".into(),
                ));
            }
        }
        Ok(())
    }
}
