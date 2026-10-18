/// A cue, with both the source and the independently populated translation (05 §9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubtitleItem {
    pub position: i32,
    pub start_ms: i64,
    pub end_ms: i64,
    pub lines: Vec<String>,
    pub plaintext_lines: Vec<String>,
    pub translated_lines: Vec<String>,
    pub exclude_from_translation: bool,
    pub ssa_dialogue: Option<SsaDialogue>,
}

/// Cues and the shared, optional SSA header (05 §9.3, §9.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubtitleDocument {
    pub items: Vec<SubtitleItem>,
    pub ssa_format: Option<SsaFormat>,
}

/// SSA wrap mode. Unknown values must remain unsplit (05 §9.3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SsaWrapStyle {
    Smart,
    EndOfLine,
    #[default]
    None,
    SmartWideLowerLine,
    Unknown(i32),
}

impl From<i32> for SsaWrapStyle {
    fn from(value: i32) -> Self {
        match value {
            0 => Self::Smart,
            1 => Self::EndOfLine,
            2 => Self::None,
            3 => Self::SmartWideLowerLine,
            n => Self::Unknown(n),
        }
    }
}

/// Original section lines, including headers and blank lines (05 §9.3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SsaFormat {
    pub script_info: Vec<String>,
    pub styles: Vec<String>,
    pub events_format: Vec<String>,
    pub wrap_style: SsaWrapStyle,
}

/// Fields preceding SSA dialogue text; `marked` also holds ASS Layer (05 §9.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SsaDialogue {
    pub marked: String,
    pub style: String,
    pub name: String,
    pub margin_l: String,
    pub margin_r: String,
    pub margin_v: String,
    pub effect: String,
}

impl Default for SsaDialogue {
    fn default() -> Self {
        Self {
            marked: "Marked=0".into(),
            style: "Default".into(),
            name: "NTP".into(),
            margin_l: "0000".into(),
            margin_r: "0000".into(),
            margin_v: "0000".into(),
            effect: "!Effect".into(),
        }
    }
}
