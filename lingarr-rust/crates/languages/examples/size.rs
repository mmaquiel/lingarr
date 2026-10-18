//! Release size probe: invoke every public catalog operation with runtime input.
use lingarr_core::languages::LanguageCatalog;
use lingarr_languages::IcuLanguageCatalog;

fn main() {
    let code = std::env::args().nth(1).unwrap_or_else(|| "zh-TW".into());
    let c = IcuLanguageCatalog::new();
    println!("valid: {}", c.is_valid(&code));
    println!("normalized: {:?}", c.normalize(&code));
    println!("name: {}", c.english_name(&code));
    println!("parents: {:?}", c.parent_chain(&code));
    println!(
        "match: {:?}",
        c.best_match(&code, &["zh", "zh-Hant", "zh-Hant-TW", "en"])
    );
    println!("legacy: {}", c.is_legacy_alias(&code));
    println!("picker: {:?}", c.supported_languages());
}
