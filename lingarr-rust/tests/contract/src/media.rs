//! Media tree matching the mock data (05 §3).
//!
//! Layout under [`MediaTree::root`]:
//!
//! ```text
//! movies/<movie folder>/<sidecars>                 one folder per movie with a file
//! tv/<series folder>/Season NN/<sidecars>          one folder per season with an episode file
//! ```
//!
//! Only subtitle sidecars are written (`.srt`/`.ass`, several languages, captions such as
//! `.en.sdh.srt`); there are no video files, so no embedded tracks are extracted. Upstream paths
//! (`/media/movies/…`, `/media/tv/…`) map onto `root/movies` and `root/tv`.

use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::mocks::data::{self, EPISODES, MOVIES, RADARR_ROOT, SONARR_ROOT};

/// A media tree in a temporary directory, removed on drop.
#[derive(Debug)]
pub struct MediaTree {
    _dir: TempDir,
    root: PathBuf,
}

impl MediaTree {
    /// Builds the tree in a new temporary directory.
    pub fn build() -> std::io::Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("lingarr-contract-media-")
            .tempdir()?;
        // Canonical form, so paths reported by the server match (e.g. /private/var on macOS).
        let root = dir.path().canonicalize()?;
        let tree = Self { _dir: dir, root };
        tree.write()?;
        Ok(tree)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Local directory that the upstream movie root maps to.
    pub fn movies_dir(&self) -> PathBuf {
        self.root.join("movies")
    }

    /// Local directory that the upstream series root maps to.
    pub fn tv_dir(&self) -> PathBuf {
        self.root.join("tv")
    }

    /// Path mappings `(upstream, local, mediaType)` that make the mock paths point into this
    /// tree (05 §1).
    pub fn path_mappings(&self) -> [(String, String, &'static str); 2] {
        [
            (
                RADARR_ROOT.to_owned(),
                self.movies_dir().to_string_lossy().into_owned(),
                "Movie",
            ),
            (
                SONARR_ROOT.to_owned(),
                self.tv_dir().to_string_lossy().into_owned(),
                "Show",
            ),
        ]
    }

    fn write(&self) -> std::io::Result<()> {
        for movie in MOVIES.iter().filter(|m| m.file.is_some()) {
            let dir = self.movies_dir().join(movie.folder);
            std::fs::create_dir_all(&dir)?;
            for sidecar in movie.sidecars {
                std::fs::write(dir.join(sidecar.file_name), sidecar.content)?;
            }
        }
        for episode in EPISODES.iter().filter(|e| e.file.is_some()) {
            let Some(series) = data::series(episode.series_id) else {
                continue;
            };
            let dir = self
                .tv_dir()
                .join(series.folder)
                .join(data::season_folder(episode.season));
            std::fs::create_dir_all(&dir)?;
            for sidecar in episode.sidecars {
                std::fs::write(dir.join(sidecar.file_name), sidecar.content)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 05 §3.1: the tree holds the sidecars of every movie/episode that has a file.
    #[test]
    fn builds_sidecars_for_media_with_files() {
        let tree = MediaTree::build().unwrap();
        assert!(
            tree.movies_dir()
                .join("Inception (2010)/Inception.2010.en.sdh.srt")
                .is_file()
        );
        assert!(
            tree.movies_dir()
                .join("Arrival (2016)/Arrival.2016.eng.srt")
                .is_file()
        );
        assert!(!tree.movies_dir().join("Unreleased Movie (2030)").exists());
        assert!(
            tree.tv_dir()
                .join("Breaking Bad/Season 01/Breaking.Bad.S01E02.de.ass")
                .is_file()
        );
        assert!(
            tree.tv_dir()
                .join("Dark/Season 01/Dark.S01E01.en.cc.srt")
                .is_file()
        );
        assert!(!tree.tv_dir().join("Breaking Bad/Season 02").exists());
    }

    /// 05 §1: mappings point the upstream roots at the local tree.
    #[test]
    fn mappings_cover_both_roots() {
        let tree = MediaTree::build().unwrap();
        let [movies, shows] = tree.path_mappings();
        assert_eq!(movies.0, "/media/movies");
        assert!(movies.1.ends_with("/movies"));
        assert_eq!(shows.2, "Show");
        assert!(Path::new(&shows.1).is_dir());
        let root = tree.root().to_path_buf();
        drop(tree);
        assert!(!root.exists());
    }
}
