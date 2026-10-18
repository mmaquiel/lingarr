use lingarr_core::languages::FakeLanguageCatalog;
use lingarr_subtitles::create_file_path;
use std::path::Path;

// 05 §4: every original CreateFilePathTests case, same paths and results.
#[test]
fn original_create_file_path_cases() {
    for (original, tag, expected) in [
        (
            "/media/movies/Movie (2023)/Movie.en.srt",
            "",
            "/media/movies/Movie (2023)/Movie.nl.srt",
        ),
        (
            "/app/subtitle-cache/media/movies/Movie (2023)/Movie.en.srt",
            "",
            "/media/movies/Movie (2023)/Movie.nl.srt",
        ),
        (
            "/app/subtitle-cache/media/tv/Show/Show.S01E01.en.forced.srt",
            "lingarr",
            "/media/tv/Show/Show.S01E01.nl.forced.lingarr.srt",
        ),
        (
            "/app/subtitle-cache-old/media/movies/Movie (2023)/Movie.en.srt",
            "",
            "/app/subtitle-cache-old/media/movies/Movie (2023)/Movie.nl.srt",
        ),
    ] {
        assert_eq!(
            create_file_path(
                original,
                "nl",
                tag,
                "/app/subtitle-cache",
                &FakeLanguageCatalog
            ),
            Path::new(expected)
        );
    }
}

// 05 §4: caption tokens, reverse-search order, normalization and empty targets.
#[test]
fn captions_language_and_tags() {
    for (original, target, tag, expected) in [
        ("/m/Movie.eng.srt", "nl", "", "/m/Movie.nl.srt"),
        (
            "/m/Movie.en.sdh.srt",
            "nl",
            "lingarr",
            "/m/Movie.nl.sdh.lingarr.srt",
        ),
        (
            "/m/Movie.PT-BR.CC.ASS",
            "eng",
            "Lingarr",
            "/m/Movie.en.cc.lingarr.ASS",
        ),
        (
            "/m/Movie.en.FORCED.ssa",
            "PT_br",
            "TAG",
            "/m/Movie.pt-br.forced.tag.ssa",
        ),
        ("/m/Movie.en.HI.srt", "deu", "", "/m/Movie.de.hi.srt"),
        ("/m/Movie.hi.srt", "nl", "", "/m/Movie.nl.hi.srt"),
        ("/m/Movie.en.srt", "", "", "/m/Movie.srt"),
        (
            "/m/Movie.en.SDH.srt",
            "",
            "LINGARR",
            "/m/Movie.sdh.lingarr.srt",
        ),
        ("/m/Movie.en.srt", "XX-Custom", "", "/m/Movie.xx-custom.srt"),
        (
            "/m/Movie.en.fr.cc.sdh.srt",
            "nl",
            "",
            "/m/Movie.en.cc.nl.sdh.srt",
        ),
        ("Movie.en.srt", "nl", "", "Movie.nl.srt"),
        ("Movie.en", "nl", "", "Movie.nl.en"),
    ] {
        assert_eq!(
            create_file_path(
                original,
                target,
                tag,
                "/app/subtitle-cache",
                &FakeLanguageCatalog
            ),
            Path::new(expected),
            "{original}"
        );
    }
    for token in ["sdh", "cc", "forced", "hi"] {
        assert_eq!(
            create_file_path(
                format!("/m/Movie.en.{token}.ass"),
                "nl",
                "",
                "/cache",
                &FakeLanguageCatalog
            ),
            Path::new(&format!("/m/Movie.nl.{token}.ass"))
        );
    }
}

// 05 §4: case-insensitive cache boundary (including equality), trailing slash.
#[test]
fn cache_mapping_boundaries() {
    for (original, root, expected) in [
        (
            "/APP/SUBTITLE-CACHE/media/Show.en.srt",
            "/app/subtitle-cache",
            "/media/Show.nl.srt",
        ),
        (
            "/app/subtitle-cache/Show.en.srt",
            "/app/subtitle-cache/",
            "/Show.nl.srt",
        ),
        (
            "/app/subtitle-cache/media/Show.en.srt",
            "/app/subtitle-cache///",
            "/media/Show.nl.srt",
        ),
        (
            "/app/subtitle-cache-x/Show.en.srt",
            "/app/subtitle-cache",
            "/app/subtitle-cache-x/Show.nl.srt",
        ),
        (
            "/app/subtitle/Show.en.srt",
            "/app/subtitle-cache",
            "/app/subtitle/Show.nl.srt",
        ),
        ("/media/Show.en.srt", "", "/media/Show.nl.srt"),
    ] {
        assert_eq!(
            create_file_path(original, "nl", "", root, &FakeLanguageCatalog),
            Path::new(expected)
        );
    }
}
