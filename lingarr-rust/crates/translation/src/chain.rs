use lingarr_core::{
    LingarrError, Result,
    settings::{ProviderId, parse_service_types},
    translation::{
        BatchItem, LanguagePair, TranslateRequest, TranslationService, TranslationServiceFactory,
    },
};
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Mutex},
};
use tokio_util::sync::CancellationToken;

pub(crate) fn check(cancel: &CancellationToken) -> Result<()> {
    if cancel.is_cancelled() {
        Err(LingarrError::Cancelled)
    } else {
        Ok(())
    }
}

pub(crate) struct Chain {
    pub services: Vec<Arc<dyn TranslationService>>,
    candidates: Vec<(usize, LanguagePair)>,
    logged: Mutex<HashSet<usize>>,
}
impl Chain {
    pub fn new(
        factory: &dyn TranslationServiceFactory,
        configured: &str,
        source: &str,
        target: &str,
    ) -> Result<Self> {
        let services = factory.create_chain(&parse_service_types(configured));
        if services.is_empty() {
            return Err(LingarrError::translation(
                "No usable translation services configured",
            ));
        }
        let mut candidates = Vec::new();
        for (i, svc) in services.iter().enumerate() {
            if let Some(pair) = svc.language_pair(source, target) {
                candidates.push((i, pair));
            } else {
                tracing::warn!(service = %svc.provider(), source, target, "Translation service skipped: unsupported language pair");
            }
        }
        candidates.sort_by_key(|(i, p)| (p.tier, *i));
        Ok(Self {
            services,
            candidates,
            logged: Mutex::new(HashSet::new()),
        })
    }
    pub fn primary(&self) -> ProviderId {
        self.services[0].provider()
    }
    pub fn has_batch(&self) -> bool {
        self.services.iter().any(|s| s.as_batch().is_some())
    }
    fn used(&self, index: usize, pair: &LanguagePair) {
        if pair.tier != lingarr_types::enums::MatchTier::Exact
            && self.logged.lock().unwrap().insert(index)
        {
            tracing::warn!(service = %self.services[index].provider(), source = %pair.source, target = %pair.target, tier = ?pair.tier, "Using fallback language pair");
        }
    }
    pub async fn line(
        &self,
        request: TranslateRequest,
        cancel: &CancellationToken,
    ) -> Result<(String, String, LanguagePair)> {
        if self.candidates.is_empty() {
            return Err(LingarrError::translation(
                "All configured translation services were skipped, no service supports the requested pair.",
            ));
        }
        let mut last = None;
        for (i, pair) in &self.candidates {
            check(cancel)?;
            let mut request = request.clone();
            request.source.clone_from(&pair.source);
            request.target.clone_from(&pair.target);
            let result = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(LingarrError::Cancelled),
                result = self.services[*i].translate(request, cancel) => result,
            };
            match result {
                Ok(text) => {
                    check(cancel)?;
                    self.used(*i, pair);
                    return Ok((text, self.services[*i].provider().to_string(), pair.clone()));
                }
                Err(e) if e.is_cancelled() => return Err(e),
                Err(e) => {
                    tracing::warn!(service = %self.services[*i].provider(), error = %e, "Translation failed; trying next service");
                    last = Some(e);
                }
            }
        }
        Err(LingarrError::translation_with(
            "All configured translation services failed for subtitle line.",
            last.unwrap(),
        ))
    }
    pub async fn batch(
        &self,
        items: &[BatchItem],
        cancel: &CancellationToken,
    ) -> Result<(BTreeMap<i32, String>, String, LanguagePair)> {
        let mut last = None;
        for (i, pair) in &self.candidates {
            let Some(batch) = self.services[*i].as_batch() else {
                continue;
            };
            check(cancel)?;
            let result = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(LingarrError::Cancelled),
                result = batch.translate_batch(items, &pair.source, &pair.target, cancel) => result,
            };
            match result {
                Ok(map) => {
                    check(cancel)?;
                    self.used(*i, pair);
                    return Ok((map, self.services[*i].provider().to_string(), pair.clone()));
                }
                Err(e) if e.is_cancelled() => return Err(e),
                Err(e) => {
                    tracing::warn!(service = %self.services[*i].provider(), error = %e, "Batch failed; trying next service");
                    last = Some(e);
                }
            }
        }
        match last {
            Some(e) => Err(LingarrError::translation_with(
                "All configured translation services failed for subtitle batch.",
                e,
            )),
            None => Err(LingarrError::translation(
                "All configured batch translation services were skipped, no service supports the requested pair.",
            )),
        }
    }
}
