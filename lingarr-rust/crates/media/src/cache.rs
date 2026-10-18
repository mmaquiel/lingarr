use std::{
    collections::HashSet,
    io,
    path::{Component, Path, PathBuf},
};

use lingarr_core::Result;
use tokio::fs;

use crate::discovery::{EXTENSIONS, extension};

pub(crate) fn absolute(path: &Path) -> io::Result<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in std::path::absolute(path)?.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Ok(normalized)
}

pub(crate) fn output_directory(root: &Path, mkv: &Path) -> PathBuf {
    root.join(
        mkv.parent()
            .unwrap_or(Path::new("/"))
            .strip_prefix("/")
            .expect("absolute media path"),
    )
}

/// Prune orphaned extracted subtitle files and empty directories (05 §3.2; 09 Q33).
///
/// `root` is the same dedicated subtitle cache root passed to `MediaService`.
/// Cache paths mirror absolute media directories; `B.lang.ext` belongs to
/// `B.mkv` (case-insensitive extension), including multi-dot base names. Only
/// supported subtitle files with this suffix are considered. Other files and
/// symlinks are left alone; an inaccessible source directory is an error, never
/// evidence that its MKVs were deleted. Source entries with unreadable metadata
/// are skipped, including dangling MKV symlinks. A missing cache root returns zero.
/// The return value counts deleted files, excluding directories; root is kept.
pub async fn prune_cache(root: impl AsRef<Path>) -> Result<usize> {
    let root = root.as_ref();
    let entries = match fs::read_dir(root).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error.into()),
    };
    let mut stack = vec![(root.to_path_buf(), entries)];
    let mut removed = 0;
    let mut live_by_dir = std::collections::HashMap::new();
    while let Some((directory, entries)) = stack.last_mut() {
        let Some(entry) = entries.next_entry().await? else {
            let (directory, _) = stack.pop().expect("current directory");
            if directory != root {
                match fs::remove_dir(directory).await {
                    Ok(()) => {}
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound
                        ) => {}
                    Err(error) => return Err(error.into()),
                }
            }
            continue;
        };
        let kind = entry.file_type().await?;
        if kind.is_dir() {
            stack.push((entry.path(), fs::read_dir(entry.path()).await?));
            continue;
        }
        if !kind.is_file() || !EXTENSIONS.contains(&extension(&entry.path()).as_str()) {
            continue;
        }
        let path = entry.path();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let Some((base, _language)) = stem.rsplit_once('.') else {
            continue;
        };
        let source_dir =
            Path::new("/").join(directory.strip_prefix(root).expect("inside cache root"));
        if !live_by_dir.contains_key(&source_dir) {
            let mut live = HashSet::new();
            match fs::read_dir(&source_dir).await {
                Ok(mut source_entries) => {
                    while let Some(source) = source_entries.next_entry().await? {
                        if extension(&source.path()) != "mkv" {
                            continue;
                        }
                        let metadata = match fs::metadata(source.path()).await {
                            Ok(metadata) => metadata,
                            Err(error) => {
                                tracing::debug!(path = %source.path().display(), %error, "Skipping unreadable source MKV entry during cache prune");
                                continue;
                            }
                        };
                        if metadata.is_file() {
                            live.insert(
                                source
                                    .path()
                                    .file_stem()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                            );
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            live_by_dir.insert(source_dir.clone(), live);
        }
        if !live_by_dir[&source_dir].contains(base) {
            match fs::remove_file(path).await {
                Ok(()) => removed += 1,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(removed)
}
