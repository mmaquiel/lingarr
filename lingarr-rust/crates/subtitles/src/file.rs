use crate::{SubtitleDocument, parse_srt, parse_ssa, render_srt, render_ssa};
use lingarr_core::error::{LingarrError, Result};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// Supported file formats. SSA and ASS share a parser/writer (05 §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtitleFormat {
    Srt,
    Ssa,
    Ass,
}

impl SubtitleFormat {
    /// Dispatch by extension, case-insensitively (05 §9).
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        match path
            .as_ref()
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("srt") => Ok(Self::Srt),
            Some("ssa") => Ok(Self::Ssa),
            Some("ass") => Ok(Self::Ass),
            _ => Err(LingarrError::InvalidInput(format!(
                "Unsupported subtitle format: {}",
                path.as_ref().display()
            ))),
        }
    }
}

/// Decode UTF-8 with optional BOM. SRT parse errors yield an empty document;
/// SSA errors are reported to the caller (05 §9.1, §9.3).
pub fn parse_bytes(format: SubtitleFormat, bytes: &[u8]) -> Result<SubtitleDocument> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(_) if format == SubtitleFormat::Srt => return Ok(SubtitleDocument::default()),
        Err(e) => {
            return Err(LingarrError::InvalidInput(format!(
                "Invalid subtitle UTF-8: {e}"
            )));
        }
    };
    match format {
        SubtitleFormat::Srt => Ok(parse_srt(text)),
        SubtitleFormat::Ssa | SubtitleFormat::Ass => parse_ssa(text),
    }
}

/// Read a subtitle file (05 §9). Filesystem errors retain their I/O cause.
pub fn read_subtitles(path: impl AsRef<Path>) -> Result<SubtitleDocument> {
    let format = SubtitleFormat::from_path(&path)?;
    parse_bytes(format, &fs::read(path)?)
}

static TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct Temporary(Option<PathBuf>);

impl Drop for Temporary {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

/// Replace the target atomically with UTF-8 without BOM (05 §9.4–5, Q7).
/// An empty SSA document leaves the destination untouched (05 §9.5).
pub fn write_subtitles(
    path: impl AsRef<Path>,
    document: &SubtitleDocument,
    strip_formatting: bool,
) -> Result<()> {
    let path = path.as_ref();
    let format = SubtitleFormat::from_path(path)?;
    if format != SubtitleFormat::Srt && document.items.is_empty() {
        return Ok(());
    }
    let output = match format {
        SubtitleFormat::Srt => render_srt(document),
        SubtitleFormat::Ssa | SubtitleFormat::Ass => render_ssa(document, strip_formatting),
    };
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // Exclusive creation prevents collisions across writers and avoids following
    // pre-existing symlinks. RAII removes the temporary on every error path.
    let (mut temp, mut file) = loop {
        let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(
            ".lingarr-subtitles-{}-{id}.tmp",
            std::process::id()
        ));
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => break (Temporary(Some(temp)), file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    };
    file.write_all(output.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp.0.as_ref().unwrap(), path)?;
    // The temporary pathname no longer belongs to us after successful rename.
    temp.0 = None;
    Ok(())
}
