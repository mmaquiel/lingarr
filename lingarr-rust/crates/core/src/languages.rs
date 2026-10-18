//! Language-code contract (05 §8, incl. “Implementation with ICU4X”).
//!
//! The real catalog lives in `crates/languages` (ICU4X); [`FakeLanguageCatalog`] is a
//! small fixed table for other crates' tests.

use lingarr_types::enums::MatchTier;
use lingarr_types::translate::LanguageInfo;

/// The best candidate for a requested language and how closely it matches (05 §8
/// “Best match”).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageMatch {
    /// The candidate as given by the caller (not normalised).
    pub code: String,
    /// Match quality; lower is better.
    pub tier: MatchTier,
}

/// Sort key of a tier: `Exact` (0) < `AliasEquivalent` < `ScriptEquivalent` <
/// `NeutralEquivalent` (3) (05 §7.6, §8; 07 `tier` ordinal). `MatchTier` itself has no
/// `Ord` impl.
pub const fn tier_rank(tier: MatchTier) -> i32 {
    tier as i32
}

/// Language validation, normalisation, display names and matching (05 §8).
///
/// Pure and synchronous; shared as `Arc<dyn LanguageCatalog>`. Codes are matched
/// case-insensitively and `_` is accepted as `-`.
pub trait LanguageCatalog: Send + Sync {
    /// True if `code` is a valid language code, incl. ISO 639-2/B codes (`ger`, 09 Q43)
    /// and the legacy Chinese aliases (05 §8 “Valid code”).
    fn is_valid(&self, code: &str) -> bool;

    /// The normalised (canonical, lower-cased) code, e.g. `eng`→`en`, `pt-BR`→`pt-br`,
    /// `zh-TW`→`zh-tw`; `None` if invalid (05 §8 “Normalised code”). Compare languages from
    /// settings and from discovery through this (09 Q25).
    fn normalize(&self, code: &str) -> Option<String>;

    /// The English display name (“Portuguese (Brazil)”), falling back to the raw code
    /// (05 §8 “English name”; 06 §Prompt building).
    fn english_name(&self, code: &str) -> String;

    /// The best match for `requested` among `candidates`: `None` if `requested` is invalid
    /// or no valid candidate is related. Keeps the lowest tier, the first candidate on a
    /// tie, and stops at `Exact` (05 §8 “Best match”).
    fn best_match(&self, requested: &str, candidates: &[&str]) -> Option<LanguageMatch>;

    /// True for `zh-TW`, `zh-CN`, `zh-HK`, `zh-SG`, `zh-MO` (05 §8).
    fn is_legacy_alias(&self, code: &str) -> bool;

    /// The picker list for `GET /api/translate/languages`: de-duplicated, sorted by English
    /// name, `targets` always empty (05 §8 “Picker list”).
    fn supported_languages(&self) -> Vec<LanguageInfo>;
}

/// The legacy Chinese aliases and the locale each stands for (05 §8).
pub const LEGACY_ALIASES: &[(&str, &str)] = &[
    ("zh-TW", "zh-Hant-TW"),
    ("zh-CN", "zh-Hans-CN"),
    ("zh-HK", "zh-Hant-HK"),
    ("zh-SG", "zh-Hans-SG"),
    ("zh-MO", "zh-Hant-MO"),
];

struct FakeEntry {
    /// Code as written in the table.
    code: &'static str,
    /// Canonical locale used for matching (legacy aliases expanded).
    canonical: &'static str,
    /// Normalised code (05 §8).
    normalized: &'static str,
    name: &'static str,
    /// Parent chain of `canonical`, nearest first.
    parents: &'static [&'static str],
    /// Shown in the picker list.
    picker: bool,
}

const fn entry(
    code: &'static str,
    canonical: &'static str,
    normalized: &'static str,
    name: &'static str,
    parents: &'static [&'static str],
    picker: bool,
) -> FakeEntry {
    FakeEntry {
        code,
        canonical,
        normalized,
        name,
        parents,
        picker,
    }
}

const FAKE_TABLE: &[FakeEntry] = &[
    entry("en", "en", "en", "English", &[], true),
    entry("eng", "en", "en", "English", &[], false),
    entry("nl", "nl", "nl", "Dutch", &[], true),
    entry("de", "de", "de", "German", &[], true),
    entry("ger", "de", "de", "German", &[], false),
    entry("deu", "de", "de", "German", &[], false),
    entry("fr", "fr", "fr", "French", &[], true),
    entry("es", "es", "es", "Spanish", &[], true),
    entry(
        "es-419",
        "es-419",
        "es-419",
        "Spanish (Latin America)",
        &["es"],
        true,
    ),
    entry("pt", "pt", "pt", "Portuguese", &[], true),
    entry(
        "pt-BR",
        "pt-BR",
        "pt-br",
        "Portuguese (Brazil)",
        &["pt"],
        true,
    ),
    entry("zh", "zh", "zh", "Chinese", &[], true),
    entry(
        "zh-Hant",
        "zh-Hant",
        "zh-hant",
        "Chinese (Traditional)",
        &["zh"],
        true,
    ),
    entry(
        "zh-TW",
        "zh-Hant-TW",
        "zh-tw",
        "Chinese (Taiwan)",
        &["zh-Hant", "zh"],
        true,
    ),
    entry(
        "zh-CN",
        "zh-Hans-CN",
        "zh-cn",
        "Chinese (China)",
        &["zh-Hans", "zh"],
        true,
    ),
    entry("it", "it", "it", "Italian", &[], true),
    entry("ja", "ja", "ja", "Japanese", &[], true),
    entry("hi", "hi", "hi", "Hindi", &[], true),
];

/// A [`LanguageCatalog`] over a fixed table (`en eng nl de ger deu fr es es-419 pt pt-BR
/// zh zh-Hant zh-TW zh-CN it ja hi`) that follows the 05 §8 rules, so other crates can
/// test matching and normalisation without ICU4X. Everything else is invalid.
#[derive(Debug, Clone, Copy, Default)]
pub struct FakeLanguageCatalog;

impl FakeLanguageCatalog {
    fn lookup(code: &str) -> Option<&'static FakeEntry> {
        let code = code.trim().replace('_', "-");
        FAKE_TABLE
            .iter()
            .find(|e| e.code.eq_ignore_ascii_case(&code))
    }

    /// The tier between two valid entries, or `None` if unrelated (05 §8 “Best match”).
    fn tier(requested: &str, a: &FakeEntry, candidate: &str, b: &FakeEntry) -> Option<MatchTier> {
        let norm = |s: &str| s.trim().replace('_', "-");
        if norm(requested).eq_ignore_ascii_case(&norm(candidate)) {
            return Some(MatchTier::Exact);
        }
        if a.canonical.eq_ignore_ascii_case(b.canonical) {
            return Some(MatchTier::AliasEquivalent);
        }
        let ancestor = if b
            .parents
            .iter()
            .any(|p| p.eq_ignore_ascii_case(a.canonical))
        {
            a.canonical
        } else if a
            .parents
            .iter()
            .any(|p| p.eq_ignore_ascii_case(b.canonical))
        {
            b.canonical
        } else {
            return None;
        };
        Some(if ancestor.contains('-') {
            MatchTier::ScriptEquivalent
        } else {
            MatchTier::NeutralEquivalent
        })
    }
}

impl LanguageCatalog for FakeLanguageCatalog {
    fn is_valid(&self, code: &str) -> bool {
        Self::lookup(code).is_some()
    }

    fn normalize(&self, code: &str) -> Option<String> {
        Self::lookup(code).map(|e| e.normalized.to_owned())
    }

    fn english_name(&self, code: &str) -> String {
        Self::lookup(code).map_or_else(|| code.to_owned(), |e| e.name.to_owned())
    }

    fn best_match(&self, requested: &str, candidates: &[&str]) -> Option<LanguageMatch> {
        let req = Self::lookup(requested)?;
        let mut best: Option<LanguageMatch> = None;
        for candidate in candidates {
            let Some(cand) = Self::lookup(candidate) else {
                continue;
            };
            let Some(tier) = Self::tier(requested, req, candidate, cand) else {
                continue;
            };
            if best
                .as_ref()
                .is_none_or(|b| tier_rank(tier) < tier_rank(b.tier))
            {
                best = Some(LanguageMatch {
                    code: (*candidate).to_owned(),
                    tier,
                });
                if tier == MatchTier::Exact {
                    break;
                }
            }
        }
        best
    }

    fn is_legacy_alias(&self, code: &str) -> bool {
        let code = code.trim().replace('_', "-");
        LEGACY_ALIASES
            .iter()
            .any(|(alias, _)| alias.eq_ignore_ascii_case(&code))
    }

    fn supported_languages(&self) -> Vec<LanguageInfo> {
        let mut list: Vec<LanguageInfo> = FAKE_TABLE
            .iter()
            .filter(|e| e.picker)
            .map(|e| LanguageInfo {
                code: e.code.to_owned(),
                name: e.name.to_owned(),
                targets: Vec::new(),
            })
            .collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 05 §8 “Valid code” / “Normalised code”, 09 Q43.
    #[test]
    fn valid_and_normalize() {
        let c: &dyn LanguageCatalog = &FakeLanguageCatalog;
        for code in [
            "en", "EN", "eng", "ger", "deu", "pt-BR", "pt_br", "zh-TW", "es-419",
        ] {
            assert!(c.is_valid(code), "{code}");
        }
        for code in ["", "und", "xx", "klingon", "en-XX"] {
            assert!(!c.is_valid(code), "{code}");
        }
        assert_eq!(c.normalize("eng").as_deref(), Some("en"));
        assert_eq!(c.normalize("ger").as_deref(), Some("de"));
        assert_eq!(c.normalize("pt-BR").as_deref(), Some("pt-br"));
        assert_eq!(c.normalize("zh-TW").as_deref(), Some("zh-tw"));
        assert_eq!(c.normalize("xx"), None);
    }

    // 05 §8 “English name”, legacy aliases.
    #[test]
    fn names_and_aliases() {
        let c = FakeLanguageCatalog;
        assert_eq!(c.english_name("pt-BR"), "Portuguese (Brazil)");
        assert_eq!(c.english_name("deu"), "German");
        assert_eq!(c.english_name("xx-YY"), "xx-YY");
        assert!(c.is_legacy_alias("zh-tw"));
        assert!(c.is_legacy_alias("zh-MO"));
        assert!(!c.is_legacy_alias("zh-Hant"));
    }

    // 05 §8 “Best match”: every tier.
    #[test]
    fn best_match_tiers() {
        let c = FakeLanguageCatalog;
        let m = |req: &str, cands: &[&str]| c.best_match(req, cands).map(|m| (m.code, m.tier));
        assert_eq!(m("EN", &["en"]), Some(("en".into(), MatchTier::Exact)));
        assert_eq!(
            m("eng", &["en"]),
            Some(("en".into(), MatchTier::AliasEquivalent))
        );
        assert_eq!(
            m("zh-TW", &["zh-Hant"]),
            Some(("zh-Hant".into(), MatchTier::ScriptEquivalent))
        );
        assert_eq!(
            m("pt-BR", &["pt"]),
            Some(("pt".into(), MatchTier::NeutralEquivalent))
        );
        assert_eq!(
            m("es", &["es-419"]),
            Some(("es-419".into(), MatchTier::NeutralEquivalent))
        );
        // keeps the lowest tier, stops at Exact
        assert_eq!(
            m("pt-BR", &["xx", "pt", "pt-BR", "pt"]),
            Some(("pt-BR".into(), MatchTier::Exact))
        );
        assert_eq!(m("de", &["fr", "nl"]), None);
        assert_eq!(m("xx", &["xx"]), None);
    }

    // 05 §8 “Picker list”.
    #[test]
    fn picker_list() {
        let list = FakeLanguageCatalog.supported_languages();
        assert!(list.windows(2).all(|w| w[0].name <= w[1].name));
        assert!(list.iter().all(|l| l.targets.is_empty()));
        assert!(list.iter().any(|l| l.code == "zh-TW"));
        assert!(!list.iter().any(|l| l.code == "eng" || l.code == "ger"));
    }
}
