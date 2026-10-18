//! ICU4X language validation, names and matching (05 §8; 09 decision 4, Q43).
//!
//! Construction is free. Immutable lookup tables are shared compiled data; the
//! picker is built once with `LazyLock`. ICU handles initialize once per thread
//! without copying those tables. The .NET culture dump is used only by tests.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use icu_experimental::displaynames::{
    DisplayNamesOptions, LanguageDisplay,
    multi::{
        LanguageDisplayNames, LocaleDisplayNamesFormatter, RegionDisplayNames, ScriptDisplayNames,
    },
};
use icu_locale::{Locale, LocaleCanonicalizer, LocaleFallbacker, locale};
use lingarr_core::languages::{LEGACY_ALIASES, LanguageCatalog, LanguageMatch, tier_rank};
use lingarr_types::{enums::MatchTier, translate::LanguageInfo};

mod picker;

struct Data {
    canonicalizer: LocaleCanonicalizer,
    languages: LanguageDisplayNames,
    scripts: ScriptDisplayNames,
    regions: RegionDisplayNames,
    names: LocaleDisplayNamesFormatter,
}

thread_local! {
// ICU payload handles use Rc without an additional provider feature. Each thread
// gets cheap handles into the same immutable compiled tables; no data is copied.
static DATA: Data = {
    let mut options = DisplayNamesOptions::default();
    options.language_display = LanguageDisplay::Standard;
    Data {
        canonicalizer: LocaleCanonicalizer::new_extended(),
        languages: LanguageDisplayNames::try_new(locale!("en").into(), options)
            .expect("bundled English language names"),
        scripts: ScriptDisplayNames::try_new(locale!("en").into(), options)
            .expect("bundled English script names"),
        regions: RegionDisplayNames::try_new(locale!("en").into(), options)
            .expect("bundled English region names"),
        names: LocaleDisplayNamesFormatter::try_new(locale!("en").into(), options)
            .expect("bundled English locale names"),
    }
};
}

static PICKER: LazyLock<Vec<LanguageInfo>> = LazyLock::new(|| {
    let catalog = IcuLanguageCatalog;
    let mut entries = BTreeMap::new();
    for code in picker::COVERAGE_LANGUAGES
        .split_whitespace()
        .chain(picker::ALLOW_LIST.split_whitespace())
        .chain(LEGACY_ALIASES.iter().map(|(code, _)| *code))
    {
        let parsed = catalog.parse(code).expect("picker code has English names");
        entries
            .entry(parsed.to_string().to_ascii_lowercase())
            .or_insert_with(|| LanguageInfo {
                code: parsed.to_string(),
                name: catalog.english_name(code),
                targets: Vec::new(),
            });
    }
    let mut entries: Vec<_> = entries.into_values().collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.code.cmp(&b.code)));
    entries
});

/// Cheap, stateless, thread-safe implementation of the 05 §8 language contract.
#[derive(Debug, Default, Clone, Copy)]
pub struct IcuLanguageCatalog;

fn input(code: &str) -> String {
    code.trim().replace('_', "-")
}

fn legacy(code: &str) -> Option<&'static str> {
    LEGACY_ALIASES
        .iter()
        .find_map(|(alias, expanded)| alias.eq_ignore_ascii_case(code).then_some(*expanded))
}

// CLDR gives some unknown, special and private-use subtags display names; those
// names do not make them valid subtitle languages (05 §8 “Valid code”).
fn has_special_subtags(locale: &Locale) -> bool {
    let language = locale.id.language.as_str();
    matches!(language, "und" | "mul" | "zxx" | "mis")
        || ("qaa"..="qtz").contains(&language)
        || locale.id.script.is_some_and(|script| {
            let script = script.as_str();
            matches!(
                script,
                "Zzzz" | "Zxxx" | "Zyyy" | "Zinh" | "Zmth" | "Zsye" | "Zsym"
            ) || ("Qaaa"..="Qabx").contains(&script)
        })
        || locale.id.region.is_some_and(|region| {
            let region = region.as_str();
            matches!(region, "ZZ" | "AA")
                || ("QM"..="QZ").contains(&region)
                // CLDR uses XK for Kosovo despite the private-use range.
                || (("XA"..="XZ").contains(&region) && region != "XK")
        })
}

impl IcuLanguageCatalog {
    /// Construct a catalog without allocating or loading any data.
    pub const fn new() -> Self {
        Self
    }

    fn parse(&self, code: &str) -> Option<Locale> {
        let mut locale: Locale = input(code).parse().ok()?;
        if !locale.id.variants.is_empty()
            || !locale.extensions.is_empty()
            || has_special_subtags(&locale)
        {
            return None;
        }
        DATA.with(|data| {
            data.canonicalizer.canonicalize(&mut locale);
            if has_special_subtags(&locale) {
                return None;
            }
            data.languages.of(locale.id.language)?;
            if let Some(script) = locale.id.script {
                data.scripts.of(script)?;
            }
            if let Some(region) = locale.id.region {
                data.regions.of(region)?;
            }
            Some(locale)
        })
    }

    fn matching_locale(&self, code: &str) -> Option<Locale> {
        let parsed = self.parse(code)?;
        // Expansion is deliberately restricted to the five legacy aliases.
        Some(legacy(&parsed.to_string()).map_or(parsed, |expanded| {
            expanded.parse().expect("constant legacy locale")
        }))
    }

    fn parents(locale: &Locale) -> Vec<String> {
        let fallbacker = LocaleFallbacker::new().for_config(Default::default());
        let mut iter = fallbacker.fallback_for(locale.id.clone().into());
        let mut parents = Vec::new();
        // ICU may remove an implied script from the initial value. That value is
        // an internal representation of the input, not an additional parent.
        iter.step();
        while !iter.get().is_unknown() {
            let parent = iter.get().to_string();
            // Retain the script ancestor required by the domain contract even
            // when ICU data fallback elides the default script (zh-Hans).
            if parent == locale.id.language.as_str()
                && let Some(script) = locale.id.script
            {
                let scripted = format!("{}-{script}", locale.id.language);
                if scripted != locale.id.to_string() && !parents.contains(&scripted) {
                    parents.push(scripted);
                }
            }
            if parent != locale.id.to_string() && !parents.contains(&parent) {
                parents.push(parent);
            }
            iter.step();
        }
        // CLDR data inheritance roots some scripts (zh-Hant) at und. Domain
        // matching still has the neutral language ancestor, as specified in §8.
        let root = locale.id.language.to_string();
        let same_language = parents
            .last()
            .is_none_or(|parent| parent.split('-').next() == Some(root.as_str()));
        if same_language && root != locale.id.to_string() && !parents.contains(&root) {
            parents.push(root);
        }
        parents
    }

    /// Canonical matching parents, nearest first, excluding the invariant root.
    /// Legacy Chinese codes are expanded for this matching-only operation (05 §8).
    pub fn parent_chain(&self, code: &str) -> Option<Vec<String>> {
        self.matching_locale(code)
            .map(|locale| Self::parents(&locale))
    }

    fn tier(requested: &str, a: &Locale, candidate: &str, b: &Locale) -> Option<MatchTier> {
        if input(requested).eq_ignore_ascii_case(&input(candidate)) {
            return Some(MatchTier::Exact);
        }
        if a == b {
            return Some(MatchTier::AliasEquivalent);
        }
        let a_code = a.to_string();
        let b_code = b.to_string();
        let ancestor = if Self::parents(b).contains(&a_code) {
            a_code
        } else if Self::parents(a).contains(&b_code) {
            b_code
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

impl LanguageCatalog for IcuLanguageCatalog {
    fn is_valid(&self, code: &str) -> bool {
        self.parse(code).is_some()
    }

    fn normalize(&self, code: &str) -> Option<String> {
        self.parse(code)
            .map(|locale| locale.to_string().to_ascii_lowercase())
    }

    fn english_name(&self, code: &str) -> String {
        self.parse(code).map_or_else(
            || code.to_owned(),
            |locale| DATA.with(|data| data.names.of(&locale).into_owned()),
        )
    }

    fn best_match(&self, requested: &str, candidates: &[&str]) -> Option<LanguageMatch> {
        let a = self.matching_locale(requested)?;
        let mut best: Option<LanguageMatch> = None;
        for candidate in candidates {
            let Some(b) = self.matching_locale(candidate) else {
                continue;
            };
            let Some(tier) = Self::tier(requested, &a, candidate, &b) else {
                continue;
            };
            if best
                .as_ref()
                .is_none_or(|best| tier_rank(tier) < tier_rank(best.tier))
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
        legacy(&input(code)).is_some()
    }

    fn supported_languages(&self) -> Vec<LanguageInfo> {
        PICKER.clone()
    }
}

#[cfg(test)]
mod parity;
#[cfg(test)]
mod tests;
