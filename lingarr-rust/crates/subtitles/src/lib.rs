//! Pure subtitle parsing, rendering, timing and output naming (05 §4, §9–10).
//!
//! Times are integer milliseconds. SSA headers belong to the document rather than
//! being duplicated on each cue, so inserting translator information preserves them.
//! File writers use a temporary file beside the destination and atomically rename it.

mod file;
mod formatting;
mod markup;
mod model;
mod naming;
mod srt;
mod ssa;
mod timing;

pub use file::{SubtitleFormat, parse_bytes, read_subtitles, write_subtitles};
pub use formatting::to_subtitle_lines;
pub use markup::remove_markup;
pub use model::{SsaDialogue, SsaFormat, SsaWrapStyle, SubtitleDocument, SubtitleItem};
pub use naming::create_file_path;
pub use srt::{parse_srt, render_srt};
pub use ssa::{parse_ssa, render_ssa};
pub use timing::{add_translator_info, fix_overlapping_subtitles};
