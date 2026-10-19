use std::{
    io,
    path::{Path, PathBuf},
};

use lingarr_core::{Result, languages::LanguageCatalog};
use lingarr_types::media::Subtitle;
use tokio::fs;

pub(crate) const EXTENSIONS: &[&str] = &["srt", "ssa", "ass"];
const CAPTIONS: &[&str] = &["sdh", "cc", "forced", "hi"];

// Depth-first traversal in read_dir order, with no recursive async call or
// symlink-directory traversal (which could introduce cycles).
pub(crate) async fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    let first = match fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            tracing::info!(path = %dir.display(), "Media directory missing or not a directory; try reindexing or verify the media source");
            return Ok(Vec::new());
        }
        Err(error) => return Err(error.into()),
    };
    let mut stack = vec![first];
    let mut result = Vec::new();
    while let Some(entries) = stack.last_mut() {
        let Some(entry) = entries.next_entry().await? else {
            stack.pop();
            continue;
        };
        let kind = entry.file_type().await?;
        if kind.is_dir() {
            stack.push(fs::read_dir(entry.path()).await?);
        } else if kind.is_file()
            || (kind.is_symlink() && fs::metadata(entry.path()).await.is_ok_and(|m| m.is_file()))
        {
            result.push(entry.path());
        }
    }
    Ok(result)
}

pub(crate) fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

pub(crate) fn sidecars(paths: &[PathBuf], catalog: &dyn LanguageCatalog) -> Vec<Subtitle> {
    EXTENSIONS
        .iter()
        .flat_map(|ext| {
            paths
                .iter()
                .filter(move |path| extension(path) == *ext)
                .map(|path| parse(path, ext, catalog))
        })
        .collect()
}

fn parse(path: &Path, ext: &str, catalog: &dyn LanguageCatalog) -> Subtitle {
    let file_name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut parts: Vec<_> = file_name.split('.').rev().collect();
    let mut caption = parts
        .iter()
        .position(|part| {
            CAPTIONS
                .iter()
                .any(|token| part.eq_ignore_ascii_case(token))
        })
        .map(|index| parts.remove(index).to_ascii_lowercase())
        .unwrap_or_default();
    let language = parts
        .iter()
        .find_map(|part| catalog.normalize(part))
        .unwrap_or_else(|| {
            if caption == "hi" {
                caption.clear();
                "hi".into()
            } else {
                String::new()
            }
        });
    Subtitle {
        path: path.to_string_lossy().into_owned(),
        file_name,
        language,
        caption,
        format: format!(".{ext}"),
        is_embedded: false,
    }
}
