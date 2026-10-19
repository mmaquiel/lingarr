//! Subtitle discovery, embedded extraction and source selection (05 §3).
//!
//! Share one [`MediaService`] across API and pipeline callers to share the
//! sliding probe memo and per-MKV extraction locks. Supply the configured
//! `SubtitleCache:RootPath` (08), or [`DEFAULT_CACHE_ROOT`].

#![deny(missing_docs)]

use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use futures::{StreamExt, stream::FuturesOrdered};
use lingarr_core::{LingarrError, Result, languages::LanguageCatalog};
use lingarr_types::media::Subtitle;
use tokio::{fs, sync::Mutex, time::Instant};

mod cache;
mod discovery;
mod runner;

pub use cache::prune_cache;
pub use runner::{FfmpegError, FfmpegRunner, ProcessFfmpegRunner, SubtitleStream};

/// Default embedded-subtitle cache root (05 §3.2; 08 `SubtitleCache:RootPath`).
pub const DEFAULT_CACHE_ROOT: &str = "/app/subtitle-cache";
const MEMO_LIFETIME: Duration = Duration::from_secs(10 * 60);

struct Memo {
    modified: SystemTime,
    touched: Instant,
    streams: Vec<SubtitleStream>,
}

/// Source-selection result with canonical codes for target comparisons (05 §3.4; Q25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedSourceSubtitle {
    /// First eligible subtitle, with caption preference applied (05 §3.4).
    pub subtitle: Subtitle,
    /// Catalog-normalized source language (05 §3.4; Q25).
    pub source_language: String,
    /// Distinct catalog-normalized languages in discovery order (05 §3.4; Q25).
    /// Invalid/empty values remain lower-cased for reporting, but cannot match.
    pub available_languages: Vec<String>,
}

/// API and pipeline facade over the catalog, runner and cache (05 §3.1–4).
/// Concurrent extraction of the same MKV is serialized, while different MKVs
/// remain independent. Directory listings run at most four MKVs concurrently.
pub struct MediaService {
    catalog: Arc<dyn LanguageCatalog>,
    runner: Arc<dyn FfmpegRunner>,
    cache_root: PathBuf,
    memo: Mutex<HashMap<PathBuf, Memo>>,
    locks: Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>,
    warned_missing: AtomicBool,
}

impl MediaService {
    /// Construct with a catalog, fakeable runner and configured cache root (05 §3).
    pub fn new(
        catalog: Arc<dyn LanguageCatalog>,
        runner: Arc<dyn FfmpegRunner>,
        cache_root: impl Into<PathBuf>,
    ) -> Self {
        Self {
            catalog,
            runner,
            cache_root: cache_root.into(),
            memo: Mutex::new(HashMap::new()),
            locks: Mutex::new(HashMap::new()),
            warned_missing: AtomicBool::new(false),
        }
    }

    /// Recursively discover sidecars, grouped `.srt`, `.ssa`, `.ass` (05 §3.1).
    /// A missing directory or file path yields an empty list and a reindex hint.
    pub async fn scan_sidecars(&self, dir: impl AsRef<Path>) -> Result<Vec<Subtitle>> {
        Ok(discovery::sidecars(
            &discovery::files(dir.as_ref()).await?,
            self.catalog.as_ref(),
        ))
    }

    /// Extract supported, valid, first-per-language MKV tracks (05 §3.2; Q33).
    /// `media_file_name` is the MKV base name without extension; it may contain
    /// dots but must be a single path component. Relative MKV paths are resolved
    /// against the current directory before mapping into the cache. Failed probes
    /// return no tracks; stream failures are logged and other streams continue.
    /// Cached files are reused only if at least as new as the MKV.
    pub async fn extract_subtitles(
        &self,
        mkv: impl AsRef<Path>,
        media_file_name: &str,
    ) -> Vec<Subtitle> {
        match self.extract_inner(mkv.as_ref(), media_file_name).await {
            Ok(subtitles) => subtitles,
            Err(error) => {
                tracing::warn!(path = %mkv.as_ref().display(), %error, "Failed to discover embedded subtitles");
                Vec::new()
            }
        }
    }

    async fn extract_inner(&self, mkv: &Path, media_file_name: &str) -> Result<Vec<Subtitle>> {
        if media_file_name.is_empty()
            || media_file_name == "."
            || media_file_name == ".."
            || media_file_name.contains(['/', '\\'])
        {
            return Err(LingarrError::InvalidInput(
                "Expected a media base name".into(),
            ));
        }
        let mkv = cache::absolute(mkv)?;
        let lock = {
            let mut locks = self.locks.lock().await;
            locks.retain(|_, lock| lock.strong_count() > 0);
            let lock = locks
                .get(&mkv)
                .and_then(Weak::upgrade)
                .unwrap_or_else(|| Arc::new(Mutex::new(())));
            locks.insert(mkv.clone(), Arc::downgrade(&lock));
            lock
        };
        let _guard = lock.lock().await;
        let modified = match fs::metadata(&mkv).await {
            Ok(metadata) if metadata.is_file() => metadata.modified()?,
            Ok(_) => return Ok(Vec::new()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let streams = match self.probe(&mkv, modified).await {
            Ok(streams) => streams,
            Err(error) => {
                self.warn_runner(&error, &mkv);
                return Ok(Vec::new());
            }
        };
        let directory = cache::output_directory(&self.cache_root, &mkv);
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for stream in streams {
            let ext = match stream.codec.to_ascii_lowercase().as_str() {
                "subrip" => ".srt",
                "ssa" => ".ssa",
                "ass" => ".ass",
                _ => continue,
            };
            let Some(language) = self.catalog.normalize(&stream.language) else {
                continue;
            };
            if !seen.insert(language.clone()) {
                continue;
            }
            let file_name = format!("{media_file_name}.{language}");
            let output = directory.join(format!("{file_name}{ext}"));
            match self
                .extract_stream(&mkv, modified, stream.index, &output)
                .await
            {
                Ok(()) => result.push(Subtitle {
                    path: output.to_string_lossy().into_owned(),
                    file_name,
                    language,
                    caption: String::new(),
                    format: ext.into(),
                    is_embedded: true,
                }),
                Err(error) => {
                    self.warn_runner(&error, &mkv);
                    if matches!(error, FfmpegError::MissingBinary(_)) {
                        return Ok(Vec::new());
                    }
                }
            }
        }
        Ok(result)
    }

    async fn probe(
        &self,
        mkv: &Path,
        modified: SystemTime,
    ) -> std::result::Result<Vec<SubtitleStream>, FfmpegError> {
        {
            let mut memo = self.memo.lock().await;
            let now = Instant::now();
            memo.retain(|_, entry| now.duration_since(entry.touched) < MEMO_LIFETIME);
            if let Some(entry) = memo.get_mut(mkv)
                && entry.modified == modified
            {
                entry.touched = now;
                return Ok(entry.streams.clone());
            }
            memo.remove(mkv);
        }
        let streams = self.runner.probe(mkv).await?;
        self.memo.lock().await.insert(
            mkv.to_path_buf(),
            Memo {
                modified,
                touched: Instant::now(),
                streams: streams.clone(),
            },
        );
        Ok(streams)
    }

    async fn extract_stream(
        &self,
        mkv: &Path,
        modified: SystemTime,
        index: u32,
        output: &Path,
    ) -> std::result::Result<(), FfmpegError> {
        match fs::metadata(output).await {
            Ok(metadata) if metadata.is_file() && metadata.modified()? >= modified => return Ok(()),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        fs::create_dir_all(output.parent().expect("cache parent")).await?;
        if let Err(error) = self.runner.extract(mkv, index, output).await {
            // ffmpeg can leave a partial output even on timeout/failure. Never
            // let that file become a successful cache hit on the next request.
            let _ = fs::remove_file(output).await;
            return Err(error);
        }
        if !fs::metadata(output).await?.is_file() {
            return Err(io::Error::other("Extraction did not produce a subtitle file").into());
        }
        Ok(())
    }

    fn warn_runner(&self, error: &FfmpegError, mkv: &Path) {
        if matches!(error, FfmpegError::MissingBinary(_)) {
            if !self.warned_missing.swap(true, Ordering::Relaxed) {
                tracing::warn!(%error, "Embedded subtitles unavailable; install ffprobe and ffmpeg");
            }
        } else {
            tracing::warn!(path = %mkv.display(), %error, "Subtitle probe or extraction failed");
        }
    }

    /// Combined single-media view: embedded tracks precede matching sidecars;
    /// embedded languages suppress all same-language sidecars (05 §3.3).
    pub async fn subtitles_for_media(
        &self,
        dir: impl AsRef<Path>,
        file_name: &str,
    ) -> Result<Vec<Subtitle>> {
        let dir = dir.as_ref();
        let mut embedded = self
            .extract_subtitles(dir.join(format!("{file_name}.mkv")), file_name)
            .await;
        let languages: HashSet<_> = embedded
            .iter()
            .map(|s| s.language.to_ascii_lowercase())
            .collect();
        let prefix = format!("{file_name}.");
        embedded.extend(
            self.scan_sidecars(dir)
                .await?
                .into_iter()
                .filter(|sidecar| {
                    (sidecar.file_name == file_name || sidecar.file_name.starts_with(&prefix))
                        && !languages.contains(&sidecar.language.to_ascii_lowercase())
                }),
        );
        Ok(embedded)
    }

    /// Embedded tracks of one MKV, keyed by its lowercase base name.
    async fn mkv_group(&self, path: &Path) -> (String, Vec<Subtitle>) {
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let subtitles = self.extract_subtitles(path, &name).await;
        (name.to_ascii_lowercase(), subtitles)
    }

    /// Recursive directory view for `POST /subtitle/all` (05 §3.3; 02 §Subtitle).
    /// Up to four MKVs are processed in parallel, preserving traversal order.
    /// Caption sidecars are retained; other sidecars are suppressed only when
    /// a matching base-name prefix and embedded language supersede them.
    /// A missing directory or file path yields an empty list.
    pub async fn subtitles_in_directory(&self, dir: impl AsRef<Path>) -> Result<Vec<Subtitle>> {
        let paths = discovery::files(dir.as_ref()).await?;
        // An explicit sliding window of named-fn futures: a closure inside a
        // buffered stream makes this future non-Send ("FnOnce is not general enough").
        let mut mkvs = paths
            .iter()
            .filter(|path| discovery::extension(path) == "mkv");
        let mut running = FuturesOrdered::new();
        let mut groups = Vec::new();
        loop {
            while running.len() < 4 {
                match mkvs.next() {
                    Some(path) => running.push_back(self.mkv_group(path)),
                    None => break,
                }
            }
            match running.next().await {
                Some(group) => groups.push(group),
                None => break,
            }
        }
        let sidecars = discovery::sidecars(&paths, self.catalog.as_ref());
        let mut result: Vec<_> = groups
            .iter()
            .flat_map(|(_, tracks)| tracks.iter().cloned())
            .collect();
        result.extend(sidecars.into_iter().filter(|sidecar| {
            !sidecar.caption.is_empty()
                || !groups.iter().any(|(base, tracks)| {
                    sidecar
                        .file_name
                        .to_ascii_lowercase()
                        .starts_with(&format!("{base}."))
                        && tracks
                            .iter()
                            .any(|track| track.language.eq_ignore_ascii_case(&sidecar.language))
                })
        }));
        Ok(result)
    }

    /// Pick the first discovered language in `source_codes`, using catalog
    /// normalization on both sides (05 §3.4, §8; 09 Q25 FIX). Source settings
    /// order does not override discovery order. With `ignore_captions == "true"`,
    /// prefer a caption-free subtitle of that language, then fall back to its
    /// first captioned subtitle. Other setting strings leave order unchanged.
    pub fn select_source_subtitle(
        &self,
        subtitles: &[Subtitle],
        source_codes: &[String],
        ignore_captions: &str,
    ) -> Option<SelectedSourceSubtitle> {
        let codes: HashSet<_> = source_codes
            .iter()
            .filter_map(|code| self.catalog.normalize(code))
            .collect();
        let normalized: Vec<_> = subtitles
            .iter()
            .map(|s| self.catalog.normalize(&s.language))
            .collect();
        let mut seen = HashSet::new();
        let available_languages: Vec<_> = subtitles
            .iter()
            .zip(&normalized)
            .map(|(subtitle, code)| {
                code.clone()
                    .unwrap_or_else(|| subtitle.language.to_ascii_lowercase())
            })
            .filter(|code| seen.insert(code.clone()))
            .collect();
        let source_language = available_languages
            .iter()
            .find(|code| codes.contains(*code))?
            .clone();
        let matching: Vec<_> = subtitles
            .iter()
            .zip(&normalized)
            .filter(|(_, language)| language.as_ref() == Some(&source_language))
            .map(|(subtitle, _)| subtitle)
            .collect();
        let subtitle = if ignore_captions == "true" {
            matching
                .iter()
                .find(|s| s.caption.is_empty())
                .copied()
                .or_else(|| matching.first().copied())
        } else {
            matching.first().copied()
        }?;
        Some(SelectedSourceSubtitle {
            subtitle: subtitle.clone(),
            source_language,
            available_languages,
        })
    }

    /// Delete orphaned extraction files and empty cache directories (05 §3.2; Q33).
    /// Returns the number of deleted files; see [`prune_cache`] for ownership rules.
    pub async fn prune_cache(&self) -> Result<usize> {
        prune_cache(&self.cache_root).await
    }
}

#[cfg(test)]
mod tests;
