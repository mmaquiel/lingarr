use super::*;
use lingarr_core::languages::FakeLanguageCatalog;

// 05 §8: invalid codes never normalize, get parents or participate in matching.
fn assert_invalid(code: &str) {
    let c = IcuLanguageCatalog;
    assert!(!c.is_valid(code), "{code}");
    assert_eq!(c.normalize(code), None, "{code}");
    assert_eq!(c.english_name(code), code);
    assert_eq!(c.parent_chain(code), None, "{code}");
    assert_eq!(c.best_match(code, &[code, "en", "de"]), None, "{code}");
    for base in ["en", "de"] {
        assert_eq!(c.best_match(base, &[code]), None, "{base} / {code}");
        assert_eq!(
            c.best_match(base, &[code, base]).unwrap().code,
            base,
            "{base} / {code}"
        );
    }
}

// 05 §8: ports Validate two-letter, regional, legacy and invalid cases.
#[test]
fn original_validate_cases() {
    let c = IcuLanguageCatalog;
    for code in ["en", "zh", "pt-BR", "en-US", "zh-TW", "zh-CN", "ZH-TW"] {
        assert!(c.is_valid(code), "{code}");
    }
    // The Rust trait takes &str: the original null case maps to the empty case.
    for code in ["invalid", ""] {
        assert!(!c.is_valid(code), "{code}");
    }
}

// 05 §8: ports GetCultureName, including the originally skipped Chinese cases.
#[test]
fn original_english_names() {
    let c = IcuLanguageCatalog;
    for (code, name) in [
        ("en", "English"),
        ("zh", "Chinese"),
        ("pt-BR", "Portuguese (Brazil)"),
        ("en-US", "English (United States)"),
        // parity: EnglishName zh-TW
        ("zh-TW", "Chinese (Taiwan)"),
        // parity: EnglishName zh-CN
        ("zh-CN", "Chinese (China)"),
    ] {
        assert_eq!(c.english_name(code), name, "{code}");
    }
    // parity: EnglishName invalid (trait specifies raw fallback, not exception).
    assert_eq!(c.english_name("invalid"), "invalid");
}

// 05 §8: ports every GetNormalizedCode case, with the trait's Option error API.
#[test]
fn original_normalization_cases() {
    let c = IcuLanguageCatalog;
    for (code, expected) in [
        ("en", "en"),
        ("EN", "en"),
        ("pt-BR", "pt-br"),
        ("PT-BR", "pt-br"),
        ("zh-TW", "zh-tw"),
        ("ZH-TW", "zh-tw"),
        ("zh-CN", "zh-cn"),
    ] {
        assert_eq!(c.normalize(code).as_deref(), Some(expected), "{code}");
    }
    // parity: Normalized invalid (trait specifies None, not exception).
    assert_eq!(c.normalize("invalid"), None);
}

// 05 §8: ports every original GetBestMatch case and all four tiers.
#[test]
fn original_best_match_cases() {
    let c = IcuLanguageCatalog;
    for (req, candidates, expected, tier) in [
        (
            "zh-TW",
            vec!["zh", "zh-CN", "zh-TW"],
            "zh-TW",
            MatchTier::Exact,
        ),
        (
            "zh-TW",
            vec!["zh", "zh-Hant-TW"],
            "zh-Hant-TW",
            MatchTier::AliasEquivalent,
        ),
        (
            "zh-TW",
            vec!["zh-Hans", "zh-Hant"],
            "zh-Hant",
            MatchTier::ScriptEquivalent,
        ),
        (
            "zh-TW",
            vec!["zh", "zh-CN"],
            "zh",
            MatchTier::NeutralEquivalent,
        ),
        (
            "pt-BR",
            vec!["pt-PT", "pt"],
            "pt",
            MatchTier::NeutralEquivalent,
        ),
        ("ZH-tw", vec!["zh-TW"], "zh-TW", MatchTier::Exact),
    ] {
        assert_eq!(
            c.best_match(req, &candidates),
            Some(LanguageMatch {
                code: expected.into(),
                tier
            }),
            "{req}"
        );
    }
    for (req, candidates) in [
        ("zh-TW", vec!["zh-CN"]),
        ("pt-BR", vec!["pt-PT"]),
        ("pt-PT", vec!["pt-BR"]),
        ("", vec!["en"]),
        ("notacode", vec!["en"]),
    ] {
        assert_eq!(c.best_match(req, &candidates), None, "{req}");
    }
}

// 05 §8: ports all original picker checks; ICU picker uses language-only coverage.
#[test]
fn original_picker_cases() {
    let list = IcuLanguageCatalog.supported_languages();
    for code in ["en", "zh", "pt-BR", "pt-PT", "en-US", "en-GB", "zh-TW"] {
        assert!(list.iter().any(|l| l.code == code), "{code}");
    }
    // parity: Picker zh-Hans
    // parity: Picker zh-Hant
    // parity: Picker sr-Cyrl
    for code in [
        "zh-Hans", "zh-Hant", "sr-Cyrl", "af-NA", "af-ZA", "en-CM", "en-KE", "fr-MC",
    ] {
        assert!(!list.iter().any(|l| l.code == code), "{code}");
    }
    assert!(list.iter().all(|l| l.targets.is_empty()));
}

// 05 §8: ports all original subtitle filename detection integration examples.
#[test]
fn original_filename_cases() {
    let c = IcuLanguageCatalog;
    for (filename, expected) in [
        ("Series - S02E01.zh.srt", "zh"),
        ("Series - S02E01.zh-TW.srt", "zh-tw"),
        ("Series - S02E01.zh-CN.srt", "zh-cn"),
        ("Series - S02E01.pt-BR.srt", "pt-br"),
        ("Series - S02E01.en.srt", "en"),
        ("Series - S02E01.nl.srt", "nl"),
    ] {
        let stem = std::path::Path::new(filename)
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap();
        let code = stem.rsplit('.').next().unwrap();
        assert!(c.is_valid(code));
        assert_eq!(c.normalize(code).as_deref(), Some(expected));
    }
}

// 05 §8; 09 Q43: CLDR aliases, underscores, canonicalization without expansion.
#[test]
fn canonicalization_and_validity() {
    let c = IcuLanguageCatalog::new();
    for (code, expected) in [
        ("eng", "en"),
        ("deu", "de"),
        ("ger", "de"),
        ("fre", "fr"),
        ("dut", "nl"),
        ("chi", "zh"),
        ("cze", "cs"),
        ("gre", "el"),
        ("fra", "fr"),
        ("zho", "zh"),
        ("iw", "he"),
        ("in", "id"),
        ("pt_BR", "pt-br"),
        (" ZH_tw ", "zh-tw"),
        ("zh-Hans", "zh-hans"),
    ] {
        assert_eq!(c.normalize(code).as_deref(), Some(expected), "{code}");
    }
    for code in [
        "und",
        "x-foo",
        "en-forced",
        "en-u-ca-gregory",
        "en-u-foobar",
        "en-t-es",
        "en-a-foo",
        "en-x-foo",
        "de-1996",
        " EN_u_CA_gregory ",
        "zz",
        "",
        " ",
        "en-XX",
        "en-Qaaa",
        "en--US",
        "notacode",
    ] {
        assert_invalid(code);
    }
    for (code, name) in [
        ("zh-Hant-TW", "Chinese (Traditional, Taiwan)"),
        ("es-419", "Spanish (Latin America)"),
        ("pt-BR", "Portuguese (Brazil)"),
    ] {
        assert_eq!(c.english_name(code), name);
    }
}

// 05 §8: unknown/special languages and the full private-use range are invalid.
#[test]
fn special_languages() {
    for code in ["und", "mul", "zxx", "mis", "MUL", "und-Latn-US", "mis-US"] {
        assert_invalid(code);
    }
    for middle in b'a'..=b't' {
        for last in b'a'..=b'z' {
            assert_invalid(&format!("q{}{}", char::from(middle), char::from(last)));
        }
    }
    assert_invalid("QAA_Latn_US");
    assert!(IcuLanguageCatalog.is_valid("qu"));
}

// 05 §8: reject unknown/private-use regions even if CLDR names them.
#[test]
fn special_regions() {
    for region in ["ZZ", "AA"]
        .into_iter()
        .map(str::to_owned)
        .chain((b'M'..=b'Z').map(|last| format!("Q{}", char::from(last))))
        .chain((b'A'..=b'Z').map(|last| format!("X{}", char::from(last))))
        .filter(|region| region != "XK")
    {
        assert_invalid(&format!("en-{region}"));
        assert_invalid(&format!("en-Latn-{region}"));
    }
    assert_invalid("EN_latn_zz");
    assert!(IcuLanguageCatalog.is_valid("en-QA"));
}

// 05 §8: CLDR's Kosovo region XK remains valid within the private-use range.
#[test]
fn kosovo_region() {
    let c = IcuLanguageCatalog;
    for (code, name) in [
        ("sq-XK", "Albanian (Kosovo)"),
        ("sr-Cyrl-XK", "Serbian (Cyrillic, Kosovo)"),
        ("sr-Latn-XK", "Serbian (Latin, Kosovo)"),
    ] {
        assert!(c.is_valid(code), "{code}");
        assert_eq!(c.normalize(code), Some(code.to_ascii_lowercase()));
        assert_eq!(c.english_name(code), name);
        assert!(c.parent_chain(code).is_some(), "{code}");
        let alternate = code.to_ascii_lowercase().replace('-', "_");
        assert_eq!(c.normalize(&alternate), c.normalize(code));
        assert_eq!(
            c.best_match(&alternate, &[code]),
            Some(LanguageMatch {
                code: code.into(),
                tier: MatchTier::Exact,
            }),
            "{code}"
        );
    }
}

// 05 §8: reject every special script and the full private-use script range.
#[test]
fn special_scripts() {
    for script in ["Zzzz", "Zxxx", "Zyyy", "Zinh", "Zmth", "Zsye", "Zsym"]
        .into_iter()
        .map(str::to_owned)
        .chain((b'a'..=b'z').map(|last| format!("Qaa{}", char::from(last))))
        .chain((b'a'..=b'x').map(|last| format!("Qab{}", char::from(last))))
    {
        assert_invalid(&format!("en-{script}"));
        assert_invalid(&format!("en-{script}-US"));
    }
    // CLDR canonicalizes the deprecated inherited-script alias to Zinh.
    assert_invalid("en-Qaai");
    assert_invalid("EN_zzzz_US");
    assert!(IcuLanguageCatalog.is_valid("en-Latn-US"));
}

// 05 §8: fallback chains preserve CLDR parentLocales and script/neutral ancestry.
#[test]
fn parent_chains() {
    let c = IcuLanguageCatalog;
    for (code, parents) in [
        ("es-AR", vec!["es-419", "es"]),
        ("es-419", vec!["es"]),
        ("zh-Hant-TW", vec!["zh-Hant", "zh"]),
        ("zh-TW", vec!["zh-Hant", "zh"]),
        ("zh-CN", vec!["zh-Hans", "zh"]),
        ("zh-Hans", vec!["zh"]),
        // CLDR can explicitly cross language boundaries; keep that chain.
        ("hi-Latn-IN", vec!["hi-Latn", "en-IN", "en-001", "en"]),
        ("nb", vec!["no"]),
        ("en", vec![]),
        ("pt-BR", vec!["pt"]),
    ] {
        assert_eq!(c.parent_chain(code).unwrap(), parents, "{code}");
    }
    assert_eq!(
        c.best_match("es-AR", &["es", "es-419"]).unwrap().tier,
        MatchTier::ScriptEquivalent
    );
    assert_eq!(
        c.best_match("es-419", &["es-AR"]).unwrap().tier,
        MatchTier::ScriptEquivalent
    );
}

// 05 §8: aliases are symmetric; ties keep original caller spelling and order.
#[test]
fn matching_edges() {
    let c = IcuLanguageCatalog;
    for (alias, expanded) in LEGACY_ALIASES {
        assert!(c.is_legacy_alias(alias));
        assert!(c.is_legacy_alias(&alias.to_lowercase().replace('-', "_")));
        assert!(!c.is_legacy_alias(expanded));
        assert_eq!(
            c.best_match(alias, &[expanded]).unwrap().tier,
            MatchTier::AliasEquivalent
        );
        assert_eq!(
            c.best_match(expanded, &[alias]).unwrap().tier,
            MatchTier::AliasEquivalent
        );
    }
    assert!(!c.is_legacy_alias("en"));
    assert_eq!(
        c.best_match("pt_BR", &["PT-br"]).unwrap().tier,
        MatchTier::Exact
    );
    assert_eq!(
        c.best_match("en", &["xx", "eng", "ENG"]).unwrap().code,
        "eng"
    );
    assert_eq!(c.best_match("en", &["eng", "EN", "en"]).unwrap().code, "EN");
    assert_eq!(c.best_match("de", &["fr", "nl"]), None);
    assert_eq!(c.best_match("en", &[]), None);
    assert_eq!(
        c.best_match("zh-Hant", &["zh-TW"]).unwrap().tier,
        MatchTier::ScriptEquivalent
    );
}

// 05 §8: picker contains every allowed code once, sorted, valid, with no targets.
#[test]
fn complete_picker() {
    let c = IcuLanguageCatalog;
    let list = c.supported_languages();
    let mut seen = std::collections::BTreeSet::new();
    assert!(list.windows(2).all(|w| w[0].name <= w[1].name));
    for item in &list {
        assert!(seen.insert(item.code.to_ascii_lowercase()));
        assert!(c.is_valid(&item.code));
        assert_eq!(item.name, c.english_name(&item.code));
        assert!(item.targets.is_empty());
    }
    for code in picker::ALLOW_LIST
        .split_whitespace()
        .chain(picker::COVERAGE_LANGUAGES.split_whitespace())
    {
        assert_eq!(
            list.iter()
                .filter(|l| l.code.eq_ignore_ascii_case(code))
                .count(),
            1,
            "{code}"
        );
    }
    let mut modified = list;
    modified.clear();
    assert!(!c.supported_languages().is_empty());
}

// 05 §8: agree with the entire fake table for validation, normalization and tiers.
#[test]
fn fake_agreement() {
    let real = IcuLanguageCatalog;
    let fake = FakeLanguageCatalog;
    let codes = [
        "en", "eng", "nl", "de", "ger", "deu", "fr", "es", "es-419", "pt", "pt-BR", "zh",
        "zh-Hant", "zh-TW", "zh-CN", "it", "ja", "hi",
    ];
    for a in codes {
        assert_eq!(real.is_valid(a), fake.is_valid(a), "{a}");
        assert_eq!(real.normalize(a), fake.normalize(a), "{a}");
        for b in codes {
            assert_eq!(
                real.best_match(a, &[b]),
                fake.best_match(a, &[b]),
                "{a} / {b}"
            );
        }
        assert_eq!(
            real.best_match(a, &codes),
            fake.best_match(a, &codes),
            "{a}"
        );
    }
    for invalid in ["", "und", "xx", "klingon", "en-XX"] {
        assert_eq!(real.is_valid(invalid), fake.is_valid(invalid));
    }
}

// 05 §8: Send + Sync catalog and shared picker work across threads.
#[test]
fn shared_catalog() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<IcuLanguageCatalog>();
    let c: std::sync::Arc<dyn LanguageCatalog> = std::sync::Arc::new(IcuLanguageCatalog::new());
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let c = c.clone();
            std::thread::spawn(move || (c.normalize("ger"), c.supported_languages()))
        })
        .collect();
    for t in threads {
        let (code, list) = t.join().unwrap();
        assert_eq!(code.as_deref(), Some("de"));
        assert_eq!(list, c.supported_languages());
    }
}
