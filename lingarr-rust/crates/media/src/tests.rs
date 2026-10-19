use super::*;
use futures::future::BoxFuture;
use lingarr_core::languages::FakeLanguageCatalog;
use std::sync::{Mutex as StdMutex, atomic::AtomicUsize};
use tempfile::TempDir;

#[derive(Default)]
struct FakeRunner {
    streams: Vec<SubtitleStream>,
    probes: AtomicUsize,
    extractions: StdMutex<Vec<(PathBuf, u32, PathBuf)>>,
    failed: HashSet<u32>,
    probe_failure: bool,
    missing_binary: bool,
    missing_extract: bool,
    delays: HashMap<PathBuf, Duration>,
    active: AtomicUsize,
    max_active: AtomicUsize,
    completed: StdMutex<Vec<PathBuf>>,
}

impl FfmpegRunner for FakeRunner {
    fn probe<'a>(
        &'a self,
        mkv: &'a Path,
    ) -> BoxFuture<'a, std::result::Result<Vec<SubtitleStream>, FfmpegError>> {
        Box::pin(async move {
            self.probes.fetch_add(1, Ordering::SeqCst);
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_active.fetch_max(active, Ordering::SeqCst);
            if let Some(delay) = self.delays.get(mkv) {
                tokio::time::sleep(*delay).await;
            }
            self.active.fetch_sub(1, Ordering::SeqCst);
            self.completed.lock().unwrap().push(mkv.to_path_buf());
            if self.missing_binary {
                return Err(FfmpegError::MissingBinary("ffprobe"));
            }
            if self.probe_failure {
                return Err(io::Error::other("bad probe").into());
            }
            Ok(self.streams.clone())
        })
    }

    fn extract<'a>(
        &'a self,
        mkv: &'a Path,
        index: u32,
        output: &'a Path,
    ) -> BoxFuture<'a, std::result::Result<(), FfmpegError>> {
        Box::pin(async move {
            if self.missing_extract {
                return Err(FfmpegError::MissingBinary("ffmpeg"));
            }
            self.extractions
                .lock()
                .unwrap()
                .push((mkv.into(), index, output.into()));
            if self.failed.contains(&index) {
                fs::write(output, "partial").await?;
                return Err(io::Error::other("stream failed").into());
            }
            fs::write(output, format!("stream {index}")).await?;
            Ok(())
        })
    }
}

fn track(index: u32, codec: &str, language: &str) -> SubtitleStream {
    SubtitleStream {
        index,
        codec: codec.into(),
        language: language.into(),
    }
}

fn service(temp: &TempDir, runner: Arc<FakeRunner>) -> MediaService {
    MediaService::new(
        Arc::new(FakeLanguageCatalog),
        runner,
        temp.path().join("cache"),
    )
}

async fn write(path: impl AsRef<Path>) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).await.unwrap();
    fs::write(path, "").await.unwrap();
}

fn modified(path: impl AsRef<Path>, seconds_ago: u64) {
    std::fs::File::open(path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(seconds_ago))
        .unwrap();
}

// 05 §3.1, §8: reversed parts, all caption tokens, Hindi ambiguity, ISO/region casing.
#[tokio::test]
async fn sidecar_parsing_table() {
    let temp = TempDir::new().unwrap();
    let media = service(&temp, Arc::new(FakeRunner::default()));
    let cases = [
        ("Movie.en.srt", "en", "", ".srt"),
        ("Movie.eng.SRT", "en", "", ".srt"),
        ("Movie.PT-br.SSA", "pt-br", "", ".ssa"),
        ("Movie.zh-TW.ass", "zh-tw", "", ".ass"),
        ("Movie.deu.srt", "de", "", ".srt"),
        ("Movie.ger.srt", "de", "", ".srt"),
        ("Movie.en.SDH.srt", "en", "sdh", ".srt"),
        ("Movie.Cc.en.srt", "en", "cc", ".srt"),
        ("Movie.fr.FORCED.ass", "fr", "forced", ".ass"),
        ("Movie.en.HI.srt", "en", "hi", ".srt"),
        ("Movie.HI.srt", "hi", "", ".srt"),
        ("Movie.hi.hi.srt", "hi", "hi", ".srt"),
        ("Movie.forced.srt", "", "forced", ".srt"),
        ("Movie.srt", "", "", ".srt"),
        ("Movie.zzzzz.srt", "", "", ".srt"),
        ("Movie.With.Many.Dots.en.de.srt", "de", "", ".srt"),
        ("Movie.en.cc.sdh.srt", "en", "sdh", ".srt"),
        ("it.srt", "it", "", ".srt"), // Q14: a title word can also be a language.
    ];
    for (name, _, _, _) in cases {
        write(temp.path().join("media").join(name)).await;
    }
    let results = media
        .scan_sidecars(temp.path().join("media"))
        .await
        .unwrap();
    assert_eq!(results.len(), cases.len());
    for (name, language, caption, format) in cases {
        let found = results
            .iter()
            .find(|s| Path::new(&s.path).file_name().unwrap() == name)
            .unwrap();
        assert_eq!(
            found.file_name,
            Path::new(name).file_stem().unwrap().to_str().unwrap()
        );
        assert_eq!(found.language, language, "{name}");
        assert_eq!(found.caption, caption, "{name}");
        assert_eq!(found.format, format, "{name}");
        assert!(!found.is_embedded);
    }
}

// 05 §3.1: grouping is global by extension; recursion and absent directories.
#[tokio::test]
async fn sidecar_order_recursion_and_missing_directory() {
    let temp = TempDir::new().unwrap();
    let media = service(&temp, Arc::new(FakeRunner::default()));
    let dir = temp.path().join("media");
    for name in [
        "root.ass",
        "a/one.ssa",
        "a/two.srt",
        "b/deep/three.ASS",
        "b/four.SRT",
        "ignored.vtt",
        "unrelated.mkv",
    ] {
        write(dir.join(name)).await;
    }
    let results = media.scan_sidecars(&dir).await.unwrap();
    assert_eq!(
        results
            .iter()
            .map(|s| s.format.as_str())
            .collect::<Vec<_>>(),
        [".srt", ".srt", ".ssa", ".ass", ".ass"]
    );
    assert!(results.iter().any(|s| s.path.ends_with("b/deep/three.ASS")));
    assert!(
        media
            .scan_sidecars(dir.join("absent"))
            .await
            .unwrap()
            .is_empty()
    );
}

// 05 §3.1, §3.3: file paths aren't directories and yield empty discovery views.
#[tokio::test]
async fn scan_path_is_a_file() {
    let temp = TempDir::new().unwrap();
    let runner = Arc::new(FakeRunner::default());
    let media = service(&temp, runner.clone());
    let file = temp.path().join("Movie.mkv");
    write(&file).await;
    assert!(media.scan_sidecars(&file).await.unwrap().is_empty());
    assert!(
        media
            .subtitles_in_directory(&file)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(runner.probes.load(Ordering::SeqCst), 0);
}

// 05 §3.1, §8; Q14, Q43: real ICU catalog, including aliases absent from the fake.
#[tokio::test]
async fn real_catalog_integration() {
    let temp = TempDir::new().unwrap();
    let media = MediaService::new(
        Arc::new(lingarr_languages::IcuLanguageCatalog::new()),
        Arc::new(FakeRunner {
            streams: vec![
                track(1, "subrip", "fre"),
                track(2, "ass", "pt_BR"),
                track(3, "ssa", "chi"),
            ],
            ..Default::default()
        }),
        temp.path().join("cache"),
    );
    let dir = temp.path().join("media");
    for name in [
        "Movie.fre.srt",
        "Movie.pt_BR.srt",
        "Movie.chi.srt",
        "Movie.hi.srt",
        "Movie.hi.forced.srt",
        "Movie.it.srt",
        "Movie.und.srt",
    ] {
        write(dir.join(name)).await;
    }
    let results = media.scan_sidecars(&dir).await.unwrap();
    for (name, language, caption) in [
        ("Movie.fre", "fr", ""),
        ("Movie.pt_BR", "pt-br", ""),
        ("Movie.chi", "zh", ""),
        ("Movie.hi", "hi", ""),
        ("Movie.hi.forced", "hi", "forced"),
        ("Movie.it", "it", ""),
        ("Movie.und", "", ""),
    ] {
        let subtitle = results.iter().find(|s| s.file_name == name).unwrap();
        assert_eq!(
            (&*subtitle.language, &*subtitle.caption),
            (language, caption)
        );
    }
    write(dir.join("Movie.mkv")).await;
    let extracted = media
        .extract_subtitles(dir.join("Movie.mkv"), "Movie")
        .await;
    assert_eq!(
        extracted
            .iter()
            .map(|s| s.language.as_str())
            .collect::<Vec<_>>(),
        ["fr", "pt-br", "zh"]
    );
    let selected = media
        .select_source_subtitle(&results, &["pt-BR".into()], "true")
        .unwrap();
    assert_eq!(selected.source_language, "pt-br");
}

// 05 §3.2: codec filter, invalid tags, first normalized language wins, exact output metadata.
#[tokio::test]
async fn extraction_selection_and_paths() {
    let temp = TempDir::new().unwrap();
    let runner = Arc::new(FakeRunner {
        streams: vec![
            track(0, "dvd_subtitle", "eng"),
            track(1, "subrip", "invalid"),
            track(2, "subrip", ""),
            track(3, "subrip", "und"),
            track(4, "SUBRIP", "eng"),
            track(5, "ass", "EN"),
            track(6, "ass", "PT-BR"),
            track(7, "ssa", "deu"),
            track(8, "webvtt", "fr"),
        ],
        ..Default::default()
    });
    let media = service(&temp, runner.clone());
    let mkv = temp.path().join("media/Movie (2023)/Movie.With.Dots.mkv");
    write(&mkv).await;
    let result = media.extract_subtitles(&mkv, "Movie.With.Dots").await;
    assert_eq!(
        result
            .iter()
            .map(|s| s.language.as_str())
            .collect::<Vec<_>>(),
        ["en", "pt-br", "de"]
    );
    assert_eq!(
        result.iter().map(|s| s.format.as_str()).collect::<Vec<_>>(),
        [".srt", ".ass", ".ssa"]
    );
    let expected = temp
        .path()
        .join("cache")
        .join(mkv.parent().unwrap().strip_prefix("/").unwrap())
        .join("Movie.With.Dots.en.srt");
    assert_eq!(Path::new(&result[0].path), expected);
    assert_eq!(result[0].file_name, "Movie.With.Dots.en");
    assert!(
        result
            .iter()
            .all(|s| s.is_embedded && s.caption.is_empty() && Path::new(&s.path).is_file())
    );
    assert_eq!(
        runner
            .extractions
            .lock()
            .unwrap()
            .iter()
            .map(|(_, index, _)| *index)
            .collect::<Vec<_>>(),
        [4, 6, 7]
    );
}

// 05 §3.2; Q33: cache hit, exact-mtime reuse, replacement re-probes and re-extracts.
#[tokio::test]
async fn cache_reuse_and_mkv_upgrade() {
    let temp = TempDir::new().unwrap();
    let runner = Arc::new(FakeRunner {
        streams: vec![track(1, "subrip", "eng")],
        ..Default::default()
    });
    let media = service(&temp, runner.clone());
    let mkv = temp.path().join("media/Movie.mkv");
    write(&mkv).await;
    modified(&mkv, 200);
    let first = media.extract_subtitles(&mkv, "Movie").await;
    assert_eq!(first.len(), 1);
    let output = &first[0].path;
    let source_time = std::fs::metadata(&mkv).unwrap().modified().unwrap();
    std::fs::File::open(output)
        .unwrap()
        .set_modified(source_time)
        .unwrap();
    assert_eq!(media.extract_subtitles(&mkv, "Movie").await, first);
    assert_eq!(runner.probes.load(Ordering::SeqCst), 1);
    assert_eq!(runner.extractions.lock().unwrap().len(), 1);
    modified(&mkv, 100);
    assert_eq!(media.extract_subtitles(&mkv, "Movie").await, first);
    assert_eq!(runner.probes.load(Ordering::SeqCst), 2);
    assert_eq!(runner.extractions.lock().unwrap().len(), 2);
    assert!(
        fs::metadata(output).await.unwrap().modified().unwrap()
            >= fs::metadata(mkv).await.unwrap().modified().unwrap()
    );
}

// 05 §3.2: an existing fresh file is reused even by a newly constructed service.
#[tokio::test]
async fn preexisting_cache_is_reused() {
    let temp = TempDir::new().unwrap();
    let runner = Arc::new(FakeRunner {
        streams: vec![track(1, "subrip", "en")],
        ..Default::default()
    });
    let media = service(&temp, runner.clone());
    let mkv = temp.path().join("Movie.mkv");
    write(&mkv).await;
    modified(&mkv, 100);
    let output = cache::output_directory(&media.cache_root, &mkv).join("Movie.en.srt");
    write(&output).await;
    fs::write(&output, "already cached").await.unwrap();
    assert_eq!(media.extract_subtitles(&mkv, "Movie").await.len(), 1);
    assert!(runner.extractions.lock().unwrap().is_empty());
    assert_eq!(fs::read_to_string(output).await.unwrap(), "already cached");
}

// 05 §3.2: sliding memo renews hits, expires after inactivity and prunes expired entries.
#[tokio::test]
async fn memo_slides_and_expires() {
    let temp = TempDir::new().unwrap();
    let runner = Arc::new(FakeRunner::default());
    let media = service(&temp, runner.clone());
    let mkv = temp.path().join("Movie.mkv");
    write(&mkv).await;
    media.extract_subtitles(&mkv, "Movie").await;
    media.memo.lock().await.get_mut(&mkv).unwrap().touched =
        Instant::now() - Duration::from_secs(599);
    media.extract_subtitles(&mkv, "Movie").await;
    assert_eq!(runner.probes.load(Ordering::SeqCst), 1);
    assert!(media.memo.lock().await[&mkv].touched.elapsed() < Duration::from_secs(1));
    media.memo.lock().await.get_mut(&mkv).unwrap().touched = Instant::now() - MEMO_LIFETIME;
    media.extract_subtitles(&mkv, "Movie").await;
    assert_eq!(runner.probes.load(Ordering::SeqCst), 2);
    assert_eq!(media.memo.lock().await.len(), 1);
}

// 05 §3.2: a failed stream is isolated, its partial file removed, duplicate still skipped.
#[tokio::test]
async fn extraction_failure_continues_and_cleans_partial_output() {
    let temp = TempDir::new().unwrap();
    let runner = Arc::new(FakeRunner {
        streams: vec![
            track(1, "subrip", "en"),
            track(2, "ass", "eng"),
            track(3, "ssa", "fr"),
        ],
        failed: HashSet::from([1]),
        ..Default::default()
    });
    let media = service(&temp, runner.clone());
    let mkv = temp.path().join("Movie.mkv");
    write(&mkv).await;
    let result = media.extract_subtitles(&mkv, "Movie").await;
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].language, "fr");
    assert_eq!(
        runner
            .extractions
            .lock()
            .unwrap()
            .iter()
            .map(|(_, i, _)| *i)
            .collect::<Vec<_>>(),
        [1, 3]
    );
    let failed = cache::output_directory(&media.cache_root, &mkv).join("Movie.en.srt");
    assert!(!failed.exists());
    media.extract_subtitles(&mkv, "Movie").await;
    assert_eq!(
        runner
            .extractions
            .lock()
            .unwrap()
            .iter()
            .map(|(_, i, _)| *i)
            .collect::<Vec<_>>(),
        [1, 3, 1]
    );
}

// 05 §3.2: failures aren't memoized; missing binaries yield no tracks and warn once.
#[tokio::test]
async fn probe_failure_and_missing_binary() {
    let temp = TempDir::new().unwrap();
    let mkv = temp.path().join("Movie.mkv");
    write(&mkv).await;
    for missing_binary in [false, true] {
        let runner = Arc::new(FakeRunner {
            probe_failure: true,
            missing_binary,
            ..Default::default()
        });
        let media = service(&temp, runner.clone());
        for _ in 0..2 {
            assert!(media.extract_subtitles(&mkv, "Movie").await.is_empty());
        }
        assert_eq!(runner.probes.load(Ordering::SeqCst), 2);
        assert!(media.memo.lock().await.is_empty());
        assert!(runner.extractions.lock().unwrap().is_empty());
        assert_eq!(media.warned_missing.load(Ordering::Relaxed), missing_binary);
    }
}

// 05 §3.2: simultaneous requests for one MKV must not overwrite each other's output.
#[tokio::test]
async fn concurrent_same_mkv_extracts_once() {
    let temp = TempDir::new().unwrap();
    let mkv = temp.path().join("Movie.mkv");
    write(&mkv).await;
    let runner = Arc::new(FakeRunner {
        streams: vec![track(1, "ass", "en")],
        delays: HashMap::from([(mkv.clone(), Duration::from_millis(20))]),
        ..Default::default()
    });
    let media = service(&temp, runner.clone());
    let (a, b) = tokio::join!(
        media.extract_subtitles(&mkv, "Movie"),
        media.extract_subtitles(&mkv, "Movie")
    );
    assert_eq!(a, b);
    assert_eq!(a.len(), 1);
    assert_eq!(runner.probes.load(Ordering::SeqCst), 1);
    assert_eq!(runner.extractions.lock().unwrap().len(), 1);
}

// 05 §3.2: relative paths resolve consistently; dot components can't escape the cache.
#[tokio::test]
async fn relative_and_invalid_paths() {
    let temp = TempDir::new_in(".").unwrap();
    let mkv = temp.path().join("Movie.mkv");
    write(&mkv).await;
    let runner = Arc::new(FakeRunner {
        streams: vec![track(1, "subrip", "en")],
        ..Default::default()
    });
    let media = service(&temp, runner.clone());
    let result = media.extract_subtitles(&mkv, "Movie").await;
    assert_eq!(result.len(), 1);
    let absolute = cache::absolute(&mkv).unwrap();
    assert_eq!(
        Path::new(&result[0].path),
        cache::output_directory(&media.cache_root, &absolute).join("Movie.en.srt")
    );
    for name in ["", ".", "..", "../outside", "nested/name", "nested\\name"] {
        assert!(media.extract_subtitles(&mkv, name).await.is_empty());
    }
    assert!(
        media
            .extract_subtitles(temp.path().join("absent.mkv"), "absent")
            .await
            .is_empty()
    );
    assert_eq!(runner.probes.load(Ordering::SeqCst), 1);
    assert_eq!(
        cache::absolute(Path::new("/a/../b/./movie.mkv")).unwrap(),
        Path::new("/b/movie.mkv")
    );
}

// 05 §3.2; Q33: orphan tracks removed, live multi-dot MKVs kept, empty dirs pruned.
#[tokio::test]
async fn prune_orphans() {
    let temp = TempDir::new().unwrap();
    let runner = Arc::new(FakeRunner {
        streams: vec![track(1, "subrip", "en"), track(2, "ass", "de")],
        ..Default::default()
    });
    let media = service(&temp, runner);
    let live = temp.path().join("media/live/Movie.With.Dots.MKV");
    let gone = temp.path().join("media/orphan/Gone.With.Dots.mkv");
    for mkv in [&live, &gone] {
        write(mkv).await;
    }
    let live_tracks = media.extract_subtitles(&live, "Movie.With.Dots").await;
    let gone_tracks = media.extract_subtitles(&gone, "Gone.With.Dots").await;
    fs::remove_file(&gone).await.unwrap();
    fs::remove_dir(gone.parent().unwrap()).await.unwrap();
    let unrelated = media.cache_root.join("unrelated.txt");
    write(&unrelated).await;
    fs::create_dir_all(media.cache_root.join("empty/deep"))
        .await
        .unwrap();
    assert_eq!(media.prune_cache().await.unwrap(), 2);
    assert!(live_tracks.iter().all(|s| Path::new(&s.path).is_file()));
    assert!(gone_tracks.iter().all(|s| !Path::new(&s.path).exists()));
    assert!(!Path::new(&gone_tracks[0].path).parent().unwrap().exists());
    assert!(!media.cache_root.join("empty").exists());
    assert!(unrelated.exists());
    assert!(media.cache_root.is_dir());
    assert_eq!(media.prune_cache().await.unwrap(), 0);
    assert_eq!(prune_cache(temp.path().join("absent")).await.unwrap(), 0);
}

// 05 §3.2; Q33: dangling and unreadable MKV links never abort orphan pruning.
#[cfg(unix)]
#[tokio::test]
async fn prune_skips_mkv_metadata_errors() {
    let temp = TempDir::new().unwrap();
    let media = service(
        &temp,
        Arc::new(FakeRunner {
            streams: vec![track(1, "subrip", "en")],
            ..Default::default()
        }),
    );
    let dir = temp.path().join("media");
    let live = dir.join("Live.mkv");
    let target = temp.path().join("downloads/Gone.mkv");
    let linked = dir.join("Gone.mkv");
    write(&live).await;
    write(&target).await;
    std::os::unix::fs::symlink(&target, &linked).unwrap();
    let live_tracks = media.extract_subtitles(&live, "Live").await;
    let gone_tracks = media.extract_subtitles(&linked, "Gone").await;
    assert_eq!(live_tracks.len(), 1);
    assert_eq!(gone_tracks.len(), 1);
    fs::remove_file(target).await.unwrap();

    // A symlink loop also exercises metadata errors other than NotFound,
    // without relying on permission bits that privileged test users bypass.
    let unreadable = dir.join("Unreadable.mkv");
    std::os::unix::fs::symlink(&unreadable, &unreadable).unwrap();
    let unreadable_track =
        cache::output_directory(&media.cache_root, &unreadable).join("Unreadable.en.srt");
    write(&unreadable_track).await;
    assert!(fs::metadata(&unreadable).await.is_err());

    assert_eq!(media.prune_cache().await.unwrap(), 2);
    assert!(Path::new(&live_tracks[0].path).is_file());
    assert!(!Path::new(&gone_tracks[0].path).exists());
    assert!(!unreadable_track.exists());
    assert!(fs::symlink_metadata(linked).await.is_ok());
    assert!(fs::symlink_metadata(unreadable).await.is_ok());
    assert_eq!(media.prune_cache().await.unwrap(), 0);
}

// 05 §3.3: single-media filtering, embedded priority even over captions, and fallback.
#[tokio::test]
async fn single_media_combined_view() {
    let temp = TempDir::new().unwrap();
    let media = service(
        &temp,
        Arc::new(FakeRunner {
            streams: vec![track(1, "ass", "eng")],
            ..Default::default()
        }),
    );
    let dir = temp.path().join("media");
    for name in [
        "Movie.mkv",
        "Movie.eng.srt",
        "Movie.en.forced.srt",
        "Movie.fr.ssa",
        "Movie.srt",
        "Movie2.en.srt",
        "sub/Movie.de.srt",
    ] {
        write(dir.join(name)).await;
    }
    let result = media.subtitles_for_media(&dir, "Movie").await.unwrap();
    assert!(result[0].is_embedded);
    assert_eq!(result[0].language, "en");
    assert_eq!(result.len(), 4);
    assert!(result.iter().skip(1).all(|s| s.language != "en"));
    assert!(result.iter().any(|s| s.file_name == "Movie"));
    fs::remove_file(dir.join("Movie.mkv")).await.unwrap();
    let fallback = media.subtitles_for_media(&dir, "Movie").await.unwrap();
    assert_eq!(fallback.len(), 5);
    assert!(fallback.iter().all(|s| !s.is_embedded));
    assert!(
        media
            .subtitles_for_media(dir.join("absent"), "Movie")
            .await
            .unwrap()
            .is_empty()
    );
}

// 05 §3.3: directory supersession is by base prefix + language; caption sidecars stay.
#[tokio::test]
async fn directory_superseded_rule() {
    let temp = TempDir::new().unwrap();
    let runner = Arc::new(FakeRunner {
        streams: vec![track(1, "subrip", "eng")],
        ..Default::default()
    });
    let media = service(&temp, runner);
    let dir = temp.path().join("media");
    for name in [
        "Show.S01E01.mkv",
        "Show.S01E01.eng.srt",
        "show.s01e01.EN.ass",
        "Show.S01E01.en.forced.srt",
        "Show.S01E01.en.cc.ssa",
        "Show.S01E01.fr.srt",
        "Show.S01E02.en.srt",
        "Show.S01E01.srt",
        "sub/Other.de.srt",
    ] {
        write(dir.join(name)).await;
    }
    let result = media.subtitles_in_directory(&dir).await.unwrap();
    assert_eq!(result.len(), 7);
    assert!(result[0].is_embedded);
    assert_eq!(result.iter().filter(|s| !s.caption.is_empty()).count(), 2);
    assert!(
        !result
            .iter()
            .any(|s| s.file_name == "Show.S01E01.eng" || s.file_name == "show.s01e01.EN")
    );
    assert!(result.iter().any(|s| s.file_name == "Show.S01E02.en"));
    assert!(result.iter().any(|s| s.file_name == "Show.S01E01"));
    assert!(
        media
            .subtitles_in_directory(dir.join("absent"))
            .await
            .unwrap()
            .is_empty()
    );
    fs::remove_file(dir.join("Show.S01E01.mkv")).await.unwrap();
    assert_eq!(
        media.subtitles_in_directory(&dir).await.unwrap(),
        media.scan_sidecars(&dir).await.unwrap()
    );
}

// 05 §3.3 / W2-api: handlers await the service's futures on the multi-thread runtime.
#[test]
fn directory_discovery_futures_are_send() {
    fn assert_send<T: Send>(_: T) {}
    let temp = TempDir::new().unwrap();
    let media = service(&temp, Arc::new(FakeRunner::default()));
    assert_send(media.subtitles_in_directory(temp.path()));
    assert_send(media.subtitles_for_media(temp.path(), "Movie"));
    assert_send(media.extract_subtitles(temp.path().join("Movie.mkv"), "Movie"));
    assert_send(media.prune_cache());
}

// 05 §3.3: four concurrent MKVs maximum; completion order cannot reorder the view.
#[tokio::test]
async fn parallel_directory_listing_preserves_traversal_order() {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().join("media");
    for index in 0..9 {
        write(dir.join(format!("sub{}/Movie{index}.mkv", index % 2))).await;
    }
    write(dir.join("Last.fr.srt")).await;
    let paths: Vec<_> = discovery::files(&dir)
        .await
        .unwrap()
        .into_iter()
        .filter(|p| discovery::extension(p) == "mkv")
        .collect();
    let delays = paths
        .iter()
        .enumerate()
        .map(|(i, path)| {
            (
                path.clone(),
                Duration::from_millis(if i == 0 { 80 } else { 5 }),
            )
        })
        .collect();
    let runner = Arc::new(FakeRunner {
        streams: vec![track(1, "subrip", "en")],
        delays,
        ..Default::default()
    });
    let media = service(&temp, runner.clone());
    let result = media.subtitles_in_directory(&dir).await.unwrap();
    assert_eq!(result.len(), 10);
    assert!(!result.last().unwrap().is_embedded);
    let expected: Vec<_> = paths
        .iter()
        .map(|path| format!("{}.en", path.file_stem().unwrap().to_string_lossy()))
        .collect();
    assert_eq!(
        result[..9]
            .iter()
            .map(|s| s.file_name.clone())
            .collect::<Vec<_>>(),
        expected
    );
    assert!((2..=4).contains(&runner.max_active.load(Ordering::SeqCst)));
    assert_ne!(runner.completed.lock().unwrap()[0], paths[0]);
}

fn subtitle(name: &str, language: &str, caption: &str) -> Subtitle {
    Subtitle {
        path: format!("/{name}.srt"),
        file_name: name.into(),
        language: language.into(),
        caption: caption.into(),
        format: ".srt".into(),
        is_embedded: false,
    }
}

// 05 §3.4; Q25 FIX: catalog-normalized codes on both sides and discovery-order choice.
#[test]
fn source_selection_normalizes_aliases_regions_and_case() {
    let temp = TempDir::new().unwrap();
    let media = service(&temp, Arc::new(FakeRunner::default()));
    let subtitles = vec![
        subtitle("empty", "", ""),
        subtitle("invalid", "xyz-invalid", ""),
        subtitle("regional", "PT-br", ""),
        subtitle("alias", "eng", ""),
        subtitle("duplicate", "EN", ""),
        subtitle("Chinese", "ZH-TW", ""),
        subtitle("German", "ger", ""),
    ];
    let selected = media
        .select_source_subtitle(&subtitles, &["en".into(), "pt-BR".into()], "false")
        .unwrap();
    assert_eq!(selected.source_language, "pt-br");
    assert_eq!(selected.subtitle.file_name, "regional");
    assert_eq!(
        selected.available_languages,
        ["", "xyz-invalid", "pt-br", "en", "zh-tw", "de"]
    );
    for (code, expected) in [
        ("ENG", "en"),
        ("pt_BR", "pt-br"),
        ("zh-tw", "zh-tw"),
        ("deu", "de"),
    ] {
        assert_eq!(
            media
                .select_source_subtitle(&subtitles, &[code.into()], "false")
                .unwrap()
                .source_language,
            expected
        );
    }
    assert!(
        media
            .select_source_subtitle(&subtitles, &["fr".into()], "true")
            .is_none()
    );
    assert!(
        media
            .select_source_subtitle(&subtitles, &[], "true")
            .is_none()
    );
    assert!(
        media
            .select_source_subtitle(&[], &["en".into()], "true")
            .is_none()
    );
    assert!(
        media
            .select_source_subtitle(&subtitles, &["".into(), "xyz-invalid".into()], "true")
            .is_none()
    );
}

// 05 §3.4: exact "true" preference, within-language fallback, first otherwise.
#[test]
fn source_caption_preference_and_fallback() {
    let temp = TempDir::new().unwrap();
    let media = service(&temp, Arc::new(FakeRunner::default()));
    let subtitles = vec![
        subtitle("caption", "en", "sdh"),
        subtitle("plain", "ENG", ""),
        subtitle("other", "fr", ""),
    ];
    for (setting, expected) in [
        ("true", "plain"),
        ("false", "caption"),
        ("TRUE", "caption"),
        ("", "caption"),
    ] {
        assert_eq!(
            media
                .select_source_subtitle(&subtitles, &["eng".into()], setting)
                .unwrap()
                .subtitle
                .file_name,
            expected
        );
    }
    assert_eq!(
        media
            .select_source_subtitle(&subtitles[..1], &["en".into()], "true")
            .unwrap()
            .subtitle
            .file_name,
        "caption"
    );
}

// 05 §3.1–2; Q33: avoid symlink directory cycles and never prune outside the cache.
#[cfg(unix)]
#[tokio::test]
async fn symlinks_do_not_create_cycles_or_prune_external_files() {
    let temp = TempDir::new().unwrap();
    let media = service(
        &temp,
        Arc::new(FakeRunner {
            streams: vec![track(1, "subrip", "en")],
            ..Default::default()
        }),
    );
    let dir = temp.path().join("media");
    write(dir.join("Movie.en.srt")).await;
    std::os::unix::fs::symlink(&dir, dir.join("loop")).unwrap();
    assert_eq!(media.scan_sidecars(&dir).await.unwrap().len(), 1);
    fs::create_dir_all(&media.cache_root).await.unwrap();
    std::os::unix::fs::symlink(&dir, media.cache_root.join("outside")).unwrap();
    assert_eq!(media.prune_cache().await.unwrap(), 0);
    assert!(dir.join("Movie.en.srt").exists());
    let real_mkv = temp.path().join("real/Movie.mkv");
    write(&real_mkv).await;
    let linked_mkv = dir.join("Movie.mkv");
    std::os::unix::fs::symlink(&real_mkv, &linked_mkv).unwrap();
    let tracks = media.extract_subtitles(&linked_mkv, "Movie").await;
    assert_eq!(tracks.len(), 1);
    assert_eq!(media.prune_cache().await.unwrap(), 0);
    assert!(Path::new(&tracks[0].path).is_file());
}

// 05 §3.2: absent ffmpeg returns an empty view, including when some tracks are cached.
#[tokio::test]
async fn missing_ffmpeg_returns_empty_and_warns_once() {
    let temp = TempDir::new().unwrap();
    let mkv = temp.path().join("Movie.mkv");
    write(&mkv).await;
    modified(&mkv, 100);
    let runner = Arc::new(FakeRunner {
        streams: vec![track(1, "subrip", "en"), track(2, "ass", "fr")],
        missing_extract: true,
        ..Default::default()
    });
    let media = service(&temp, runner);
    let output = cache::output_directory(&media.cache_root, &mkv).join("Movie.en.srt");
    write(output).await;
    for _ in 0..2 {
        assert!(media.extract_subtitles(&mkv, "Movie").await.is_empty());
    }
    assert!(media.warned_missing.load(Ordering::Relaxed));
}

// 05 §3.2; 09 decision 7: actual ffprobe/ffmpeg, generated MKV, and cache reuse.
// Run: cargo test -p lingarr-media real_ffmpeg_generated_mkv -- --ignored
#[tokio::test]
#[ignore = "requires ffmpeg and ffprobe on PATH"]
async fn real_ffmpeg_generated_mkv() {
    use tokio::process::Command;
    let temp = TempDir::new().unwrap();
    let mkv = temp.path().join("media/Movie with spaces.mkv");
    let srt = temp.path().join("input.srt");
    fs::create_dir_all(mkv.parent().unwrap()).await.unwrap();
    fs::write(&srt, "1\n00:00:00,000 --> 00:00:00,900\nEmbedded hello\n\n")
        .await
        .unwrap();
    let output = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=16x16:d=1",
        ])
        .arg("-i")
        .arg(&srt)
        .args([
            "-map",
            "0:v",
            "-map",
            "1:s",
            "-c:v",
            "ffv1",
            "-c:s",
            "srt",
            "-metadata:s:s:0",
            "language=eng",
            "-y",
        ])
        .arg(&mkv)
        .kill_on_drop(true)
        .output()
        .await
        .expect("ffmpeg on PATH");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let runner = Arc::new(ProcessFfmpegRunner::default());
    let streams = runner.probe(&mkv).await.expect("ffprobe on PATH");
    assert_eq!(streams.len(), 1);
    assert_eq!(streams[0], track(1, "subrip", "eng"));
    let media = MediaService::new(
        Arc::new(lingarr_languages::IcuLanguageCatalog),
        runner,
        temp.path().join("cache"),
    );
    let result = media.extract_subtitles(&mkv, "Movie with spaces").await;
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].language, "en");
    assert_eq!(result[0].format, ".srt");
    assert!(
        fs::read_to_string(&result[0].path)
            .await
            .unwrap()
            .contains("Embedded hello")
    );
    let before = fs::metadata(&result[0].path)
        .await
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(
        media.extract_subtitles(&mkv, "Movie with spaces").await,
        result
    );
    assert_eq!(
        fs::metadata(&result[0].path)
            .await
            .unwrap()
            .modified()
            .unwrap(),
        before
    );
}
