//! Wire enum names (02/03) and media/status/match ordinals (07 §Tables).

use serde::{Deserialize, Deserializer, Serialize, de};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(i32)]
pub enum TranslationStatus {
    #[default]
    Pending = 0,
    InProgress = 1,
    Completed = 2,
    Failed = 3,
    Cancelled = 4,
    Interrupted = 5,
}

/// Serializes as a name; accepts names or legacy mapping ordinals on input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[repr(i32)]
pub enum MediaType {
    Movie = 0,
    Show = 1,
    Season = 2,
    Episode = 3,
}

impl<'de> Deserialize<'de> for MediaType {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MediaTypeVisitor;

        impl de::Visitor<'_> for MediaTypeVisitor {
            type Value = MediaType;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a media type name or an integer ordinal from 0 to 3")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<MediaType, E> {
                match value {
                    "Movie" => Ok(MediaType::Movie),
                    "Show" => Ok(MediaType::Show),
                    "Season" => Ok(MediaType::Season),
                    "Episode" => Ok(MediaType::Episode),
                    _ => Err(E::unknown_variant(
                        value,
                        &["Movie", "Show", "Season", "Episode"],
                    )),
                }
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<MediaType, E> {
                match value {
                    0 => Ok(MediaType::Movie),
                    1 => Ok(MediaType::Show),
                    2 => Ok(MediaType::Season),
                    3 => Ok(MediaType::Episode),
                    _ => Err(E::invalid_value(de::Unexpected::Unsigned(value), &self)),
                }
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<MediaType, E> {
                match u64::try_from(value) {
                    Ok(value) => self.visit_u64(value),
                    Err(_) => Err(E::invalid_value(de::Unexpected::Signed(value), &self)),
                }
            }
        }

        deserializer.deserialize_any(MediaTypeVisitor)
    }
}

/// Ordered best to worst (`Exact < … < NeutralEquivalent`), so candidates can be sorted by tier (05 §7.6).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[repr(i32)]
pub enum MatchTier {
    #[default]
    Exact = 0,
    AliasEquivalent = 1,
    ScriptEquivalent = 2,
    NeutralEquivalent = 3,
}

/// API states; database job-state ordinals are a separate persistence concern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JobState {
    Enqueued,
    Planned,
    Scheduled,
    Processing,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LogLevel {
    Trace,
    Debug,
    Information,
    Warning,
    Error,
    Critical,
    None,
}
