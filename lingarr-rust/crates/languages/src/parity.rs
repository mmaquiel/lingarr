// Test-only report generation (05 §8); never used by the runtime catalog.
use super::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Culture {
    name: String,
    english_name: String,
    two_letter: String,
    three_letter: String,
    parent: String,
    is_neutral: bool,
}

#[derive(Deserialize)]
struct Dump {
    icu: String,
    cultures: Vec<Culture>,
}

fn old_parents(culture: &Culture, names: &BTreeMap<String, &Culture>) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = culture;
    while !current.parent.is_empty() {
        assert!(!result.contains(&current.parent), "cycle in .NET dump");
        result.push(current.parent.clone());
        let Some(parent) = names.get(&current.parent.to_ascii_lowercase()) else {
            result.push("<further ancestors absent from dump>".into());
            break;
        };
        current = parent;
    }
    result
}

fn cell(value: impl std::fmt::Debug) -> String {
    format!("`{value:?}`").replace('|', "\\|")
}

// 05 §8: compare every dumped culture and its ISO codes; regenerate explicitly.
#[test]
#[ignore = "writes migration/reports/w1-languages.parity.md"]
fn generate_parity_report() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dump: Dump = serde_json::from_str(
        &std::fs::read_to_string(root.join("migration/data/dotnet-cultures.json")).unwrap(),
    )
    .unwrap();
    let names: BTreeMap<_, _> = dump
        .cultures
        .iter()
        .map(|c| (c.name.to_ascii_lowercase(), c))
        .collect();
    let mut index = names.clone();
    for culture in &dump.cultures {
        for code in [&culture.two_letter, &culture.three_letter] {
            index.entry(code.to_ascii_lowercase()).or_insert(culture);
        }
    }
    assert_eq!(dump.cultures.len(), 1062);
    assert_eq!(index.len(), 1216);
    let catalog = IcuLanguageCatalog;
    let mut codes: BTreeSet<String> = index.keys().cloned().collect();
    codes.extend(
        LEGACY_ALIASES
            .iter()
            .map(|(alias, _)| alias.to_ascii_lowercase()),
    );
    // Extra Q43 inputs and the original invalid-name/normalization test.
    codes.extend(["ger", "fre", "dut", "chi", "cze", "gre", "invalid"].map(str::to_owned));
    let mut groups: BTreeMap<&str, Vec<(String, String, String)>> = BTreeMap::new();
    let mut per_code: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for code in &codes {
        let old = index
            .get(&legacy(code).unwrap_or(code).to_ascii_lowercase())
            .copied();
        let old_normalized = old.map(|c| {
            if legacy(code).is_some() {
                code.clone()
            } else {
                c.name.to_ascii_lowercase()
            }
        });
        let old_name = old.map(|c| c.english_name.as_str());
        let old_chain = old.map(|c| old_parents(c, &names));
        let new_chain = catalog.parent_chain(code);
        let new_normalized = catalog.normalize(code);
        let new_name = catalog.english_name(code);
        let mut add = |kind, before: String, after: String| {
            groups
                .entry(kind)
                .or_default()
                .push((code.clone(), before, after));
            per_code.entry(code.clone()).or_default().push(kind);
        };
        if old.is_some() != catalog.is_valid(code) {
            add(
                "Validity",
                cell(old.is_some()),
                cell(catalog.is_valid(code)),
            );
        }
        if old_normalized != new_normalized {
            add("Normalized", cell(old_normalized), cell(new_normalized));
        }
        if old_name != Some(new_name.as_str()) {
            add("EnglishName", cell(old_name), cell(&new_name));
        }
        if old_chain != new_chain {
            add("ParentChain", cell(old_chain), cell(new_chain));
        }
    }
    // Original invalid-code exceptions become Option/raw fallback in the trait.
    groups.entry("Normalized").or_default().push((
        "invalid".into(),
        "throws ArgumentException".into(),
        "`None`".into(),
    ));
    per_code
        .entry("invalid".into())
        .or_default()
        .push("Normalized");
    let new_picker: BTreeMap<_, _> = catalog
        .supported_languages()
        .into_iter()
        .map(|c| (c.code.to_ascii_lowercase(), c.code))
        .collect();
    let old_picker: BTreeMap<_, _> = dump
        .cultures
        .iter()
        .filter(|c| {
            c.is_neutral
                || picker::ALLOW_LIST
                    .split_whitespace()
                    .any(|a| a.eq_ignore_ascii_case(&c.name))
        })
        .map(|c| (c.name.to_ascii_lowercase(), c.name.clone()))
        .chain(
            LEGACY_ALIASES
                .iter()
                .map(|(c, _)| (c.to_ascii_lowercase(), (*c).to_owned())),
        )
        .collect();
    for code in old_picker
        .keys()
        .chain(new_picker.keys())
        .collect::<BTreeSet<_>>()
    {
        if old_picker.contains_key(code) != new_picker.contains_key(code) {
            per_code.entry(code.clone()).or_default().push("Picker");
            groups.entry("Picker").or_default().push((
                old_picker
                    .get(code)
                    .or_else(|| new_picker.get(code))
                    .unwrap()
                    .clone(),
                cell(old_picker.contains_key(code)),
                cell(new_picker.contains_key(code)),
            ));
        }
    }
    let common = [
        "en", "es", "es-419", "pt", "pt-BR", "fr", "de", "it", "nl", "ja", "zh-Hans", "zh-Hant",
        "zh-TW", "zh-CN", "ko", "ru", "ar", "pl", "tr", "sv", "da", "no", "nb", "fi", "he", "hi",
        "cs", "el", "hu", "ro",
    ];
    let mut out = String::from(
        "# W1 languages parity report\n\nRegenerate from the project root:\n\n```sh\ncargo test -p lingarr-languages generate_parity_report -- --ignored\n```\n\nGenerated by `crates/languages/src/parity.rs` (test-only). Runtime data is ICU4X compiled data; the .NET dump is never linked into the catalog.\n\n",
    );
    writeln!(out, "Input: `migration/data/dotnet-cultures.json`; .NET `Environment.Version` = `{}` (the dump's `icu` field is named misleadingly). ICU4X: `icu_locale` 2.3.1 / `icu_experimental` 0.6.0; CLDR 48.2.1 coverage snapshot.\n", dump.icu).unwrap();
    writeln!(out, "Compared all {} culture records and their twoLetter/threeLetter codes: **{} unique original codes**, plus five legacy Chinese aliases, six Q43 bibliographic aliases and `invalid` (**{} unique inputs**). Original lookup gives culture names precedence; otherwise the first alias in dump order wins. The dump is sorted and does not preserve original enumeration order; alias-only conflicts cannot recover that order. Chinese aliases resolve to expanded culture records for original names/parents and retain their raw normalized code.\n", dump.cultures.len(), index.len(), codes.len()).unwrap();
    out.push_str("Each group lists every differing input; inputs may appear in multiple groups. Codes below use canonical culture-name casing when available. `None` for a missing original code means it is rejected (GetCultureName/GetNormalizedCode throw). The invalid-code exception API is recorded explicitly. Parent chains exclude the invariant root and use legacy expansion for matching.\n\n");
    writeln!(out, "Picker: original **{}**, Rust **{}**. Rust uses 112 language-only modern/moderate coverage entries plus the 52-code allow-list (including all five legacy aliases). Script-only neutrals such as `zh-Hans`, `zh-Hant`, `sr-Cyrl` remain valid but leave the picker per the language-only rule.\n", old_picker.len(), new_picker.len()).unwrap();
    out.push_str("The dump omits parent records for `ks-Aran`, `pa-Aran`, and `ur-Aran`. Four chains (`ks-Aran-IN`, `pa-Aran-PK`, `ur-Aran-IN`, `ur-Aran-PK`) therefore carry an explicit unknown-suffix marker: their first parent is exact, but later original ancestors cannot be established from the supplied input. They are included in ParentChain for review, not claimed as confirmed differences beyond the known prefix.\n\nICU data fallback drops default scripts and terminates some scripts at `und`; the catalog preserves the explicit script ancestor and appends the neutral language as required by 05 §8 and FakeLanguageCatalog. CLDR parentLocales (for example es-AR → es-419 → es) are retained.\n\n## Counts\n\n| Kind | Differing inputs |\n| --- | ---: |\n");
    for kind in [
        "Validity",
        "Normalized",
        "EnglishName",
        "ParentChain",
        "Picker",
    ] {
        writeln!(out, "| {kind} | {} |", groups.get(kind).map_or(0, Vec::len)).unwrap();
    }
    out.push_str("\n## Common subtitle languages\n\nAll codes below remain valid. Names change for legacy Chinese aliases because names now describe the unexpanded tag; matching still expands them. Spanish regional parents use CLDR's Latin America intermediate parent. Norwegian no/nb are distinct valid codes; CLDR gives nb the parent no. The language-only coverage picker retains no and omits nb; nb remains valid for settings, subtitle discovery and matching.\n\n| Code | Difference kinds | Rust normalized | Rust English name | Rust matching parents |\n| --- | --- | --- | --- | --- |\n");
    for code in common {
        assert!(catalog.is_valid(code), "common subtitle language {code}");
        writeln!(
            out,
            "| `{code}` | {} | {} | {} | {} |",
            per_code
                .get(&code.to_ascii_lowercase())
                .map_or("none".to_owned(), |k| k.join(", ")),
            cell(catalog.normalize(code).unwrap()),
            cell(catalog.english_name(code)),
            cell(catalog.parent_chain(code).unwrap())
        )
        .unwrap();
    }
    out.push_str("\n## Detailed differences\n");
    for kind in [
        "Validity",
        "Normalized",
        "EnglishName",
        "ParentChain",
        "Picker",
    ] {
        writeln!(
            out,
            "\n### {kind}\n\n| Code | .NET | Rust |\n| --- | --- | --- |"
        )
        .unwrap();
        for (code, old, new) in groups.get(kind).into_iter().flatten() {
            let display = names
                .get(code)
                .map(|c| c.name.clone())
                .or_else(|| code.parse::<Locale>().ok().map(|l| l.to_string()))
                .unwrap_or_else(|| code.clone());
            writeln!(out, "| `{display}` | {old} | {new} |").unwrap();
        }
    }
    std::fs::write(root.join("migration/reports/w1-languages.parity.md"), out).unwrap();
}
