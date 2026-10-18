use lingarr_core::languages::LanguageCatalog;
use std::path::{Path, PathBuf};

const CAPTIONS: &[&str] = &["sdh", "cc", "forced", "hi"];

/// Construct the translated subtitle path, mapping embedded cache paths back to
/// media paths on a case-insensitive directory boundary (05 §4).
pub fn create_file_path(
    original: impl AsRef<Path>,
    target_language: &str,
    tag: &str,
    cache_root: impl AsRef<Path>,
    catalog: &dyn LanguageCatalog,
) -> PathBuf {
    let original = original.as_ref();
    let stem = original.file_stem().unwrap_or_default().to_string_lossy();
    let mut parts: Vec<_> = stem.split('.').map(str::to_owned).collect();
    let caption = parts
        .iter()
        .rposition(|p| CAPTIONS.iter().any(|c| p.eq_ignore_ascii_case(c)))
        .map(|i| parts.remove(i).to_lowercase());
    if let Some(index) = parts.iter().rposition(|p| catalog.is_valid(p)) {
        parts.remove(index);
    }
    if !target_language.is_empty() {
        parts.push(
            catalog
                .normalize(target_language)
                .unwrap_or_else(|| target_language.to_lowercase())
                .to_lowercase(),
        );
    }
    if let Some(caption) = caption {
        parts.push(caption);
    }
    if !tag.is_empty() {
        parts.push(tag.to_lowercase());
    }
    let mut name = parts.join(".");
    if let Some(extension) = original.extension() {
        name.push('.');
        name.push_str(&extension.to_string_lossy());
    }
    let directory = original.parent().unwrap_or(Path::new(""));
    let directory_text = directory.to_string_lossy();
    let root = cache_root.as_ref().to_string_lossy();
    let root = root.trim_end_matches('/');
    let inside = !root.is_empty()
        && directory_text
            .get(..root.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(root))
        && (directory_text.len() == root.len()
            || directory_text.as_bytes().get(root.len()) == Some(&b'/'));
    if inside {
        Path::new("/")
            .join(directory_text[root.len()..].trim_start_matches('/'))
            .join(name)
    } else {
        directory.join(name)
    }
}
