use lingarr_core::error::LingarrError;
use lingarr_subtitles::*;
use std::{fs, sync::Arc, thread};
use tempfile::tempdir;

fn document() -> SubtitleDocument {
    SubtitleDocument {
        items: vec![SubtitleItem {
            position: 42,
            start_ms: 1000,
            end_ms: 2000,
            lines: vec!["Hello".into()],
            plaintext_lines: vec!["Hello".into()],
            translated_lines: vec!["مرحبا".into()],
            ..Default::default()
        }],
        ..Default::default()
    }
}

// 05 §9: BOM is consumed for all supported formats; invalid UTF-8 follows parser
// error policy. Byte/string input needs no seekable stream (original API guard).
#[test]
fn utf8_bom_and_decode_errors() {
    let srt = b"\xef\xbb\xbf1\n00:00:01,000 --> 00:00:02,000\nHello\n";
    assert_eq!(
        parse_bytes(SubtitleFormat::Srt, srt).unwrap().items[0].lines,
        ["Hello"]
    );
    let ssa = b"\xef\xbb\xbf[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Hello\n";
    for format in [SubtitleFormat::Ssa, SubtitleFormat::Ass] {
        assert_eq!(parse_bytes(format, ssa).unwrap().items[0].lines, ["Hello"]);
        assert!(matches!(
            parse_bytes(format, b"\xff"),
            Err(LingarrError::InvalidInput(_))
        ));
    }
    assert!(
        parse_bytes(SubtitleFormat::Srt, b"\xff")
            .unwrap()
            .items
            .is_empty()
    );
}

// 05 §9, §4; original SubtitleFormatTests: .ass, .ssa, and .srt all supported.
// Media request selection belongs to the media crate; here verify real dispatch
// and same-extension output for its exact source filenames.
#[test]
fn format_dispatch_and_file_round_trips() {
    let temp = tempdir().unwrap();
    let d = document();
    for (extension, expected) in [
        ("srt", SubtitleFormat::Srt),
        ("ssa", SubtitleFormat::Ssa),
        ("ass", SubtitleFormat::Ass),
        ("SRT", SubtitleFormat::Srt),
        ("SsA", SubtitleFormat::Ssa),
        ("ASS", SubtitleFormat::Ass),
    ] {
        let path = temp.path().join(format!("test.movie.en.{extension}"));
        assert_eq!(SubtitleFormat::from_path(&path).unwrap(), expected);
        write_subtitles(&path, &d, false).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(!bytes.starts_with(b"\xef\xbb\xbf"));
        let read = read_subtitles(&path).unwrap();
        assert_eq!(read.items.len(), 1);
        assert_eq!(read.items[0].lines, ["مرحبا"]);
        assert_eq!((read.items[0].start_ms, read.items[0].end_ms), (1000, 2000));
    }
    for name in ["test.movie.en.vtt", "no-extension", "test.srt.bak"] {
        let path = temp.path().join(name);
        assert!(matches!(
            SubtitleFormat::from_path(&path),
            Err(LingarrError::InvalidInput(_))
        ));
        assert!(matches!(
            read_subtitles(&path),
            Err(LingarrError::InvalidInput(_))
        ));
        assert!(matches!(
            write_subtitles(&path, &d, false),
            Err(LingarrError::InvalidInput(_))
        ));
        assert!(!path.exists());
    }
}

// Q7, 05 §9.4–5: atomically replace longer files; no BOM, stale bytes or temps.
#[test]
fn overwrites_remove_stale_bytes() {
    let temp = tempdir().unwrap();
    for extension in ["srt", "ssa", "ass"] {
        let path = temp.path().join(format!("long.{extension}"));
        fs::write(&path, "stale data ".repeat(10_000)).unwrap();
        let d = document();
        write_subtitles(&path, &d, true).unwrap();
        let expected = if extension == "srt" {
            render_srt(&d)
        } else {
            render_ssa(&d, true)
        };
        assert_eq!(fs::read(&path).unwrap(), expected.as_bytes());
    }
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 3);
}

// Q7: concurrent writers publish only complete versions and clean temporary files.
#[test]
fn concurrent_atomic_replacements() {
    let temp = tempdir().unwrap();
    let path = Arc::new(temp.path().join("shared.srt"));
    let mut a = document();
    let mut b = document();
    a.items[0].translated_lines = vec!["A".repeat(10_000)];
    b.items[0].translated_lines = vec!["B".repeat(20_000)];
    write_subtitles(path.as_path(), &a, false).unwrap();
    let a_output = render_srt(&a);
    let b_output = render_srt(&b);
    let handles: Vec<_> = [a, b]
        .into_iter()
        .map(|d| {
            let path = Arc::clone(&path);
            thread::spawn(move || {
                for _ in 0..10 {
                    write_subtitles(path.as_path(), &d, false).unwrap();
                }
            })
        })
        .collect();
    for _ in 0..100 {
        let value = fs::read_to_string(path.as_path()).unwrap();
        assert!(value == a_output || value == b_output);
    }
    for handle in handles {
        handle.join().unwrap();
    }
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
}

// Q7, 05 §9.5: failed publication cleans up, empty SSA writes nothing; SRT clears.
#[test]
fn empty_documents_and_file_errors() {
    let temp = tempdir().unwrap();
    for extension in ["ssa", "ass"] {
        let path = temp.path().join(format!("empty.{extension}"));
        write_subtitles(&path, &SubtitleDocument::default(), false).unwrap();
        assert!(!path.exists());
        fs::write(&path, "existing").unwrap();
        write_subtitles(&path, &SubtitleDocument::default(), false).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "existing");
    }
    let path = temp.path().join("empty.srt");
    fs::write(&path, "existing").unwrap();
    write_subtitles(&path, &SubtitleDocument::default(), false).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), 0);
    assert!(matches!(
        read_subtitles(temp.path().join("missing.srt")),
        Err(LingarrError::Io(_))
    ));
    assert!(matches!(
        write_subtitles(temp.path().join("missing-dir/file.srt"), &document(), false),
        Err(LingarrError::Io(_))
    ));
    let directory_target = temp.path().join("directory.srt");
    fs::create_dir(&directory_target).unwrap();
    assert!(matches!(
        write_subtitles(&directory_target, &document(), false),
        Err(LingarrError::Io(_))
    ));
    assert!(directory_target.is_dir());
    assert!(
        !fs::read_dir(temp.path()).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".tmp"))
    );
}
