//! Integer ordinals specified in 07; API enums retain their string serialization.
use sea_orm::entity::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter, DeriveActiveEnum)]
#[sea_orm(rs_type = "i32", db_type = "Integer")]
pub enum MediaType {
    #[sea_orm(num_value = 0)]
    Movie,
    #[sea_orm(num_value = 1)]
    Show,
    #[sea_orm(num_value = 2)]
    Season,
    #[sea_orm(num_value = 3)]
    Episode,
}
impl From<MediaType> for lingarr_types::enums::MediaType {
    fn from(value: MediaType) -> Self {
        match value {
            MediaType::Movie => Self::Movie,
            MediaType::Show => Self::Show,
            MediaType::Season => Self::Season,
            MediaType::Episode => Self::Episode,
        }
    }
}
impl From<lingarr_types::enums::MediaType> for MediaType {
    fn from(value: lingarr_types::enums::MediaType) -> Self {
        match value {
            lingarr_types::enums::MediaType::Movie => Self::Movie,
            lingarr_types::enums::MediaType::Show => Self::Show,
            lingarr_types::enums::MediaType::Season => Self::Season,
            lingarr_types::enums::MediaType::Episode => Self::Episode,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter, DeriveActiveEnum)]
#[sea_orm(rs_type = "i32", db_type = "Integer")]
pub enum TranslationStatus {
    #[sea_orm(num_value = 0)]
    Pending,
    #[sea_orm(num_value = 1)]
    InProgress,
    #[sea_orm(num_value = 2)]
    Completed,
    #[sea_orm(num_value = 3)]
    Failed,
    #[sea_orm(num_value = 4)]
    Cancelled,
    #[sea_orm(num_value = 5)]
    Interrupted,
}
impl From<TranslationStatus> for lingarr_types::enums::TranslationStatus {
    fn from(value: TranslationStatus) -> Self {
        match value {
            TranslationStatus::Pending => Self::Pending,
            TranslationStatus::InProgress => Self::InProgress,
            TranslationStatus::Completed => Self::Completed,
            TranslationStatus::Failed => Self::Failed,
            TranslationStatus::Cancelled => Self::Cancelled,
            TranslationStatus::Interrupted => Self::Interrupted,
        }
    }
}
impl From<lingarr_types::enums::TranslationStatus> for TranslationStatus {
    fn from(value: lingarr_types::enums::TranslationStatus) -> Self {
        match value {
            lingarr_types::enums::TranslationStatus::Pending => Self::Pending,
            lingarr_types::enums::TranslationStatus::InProgress => Self::InProgress,
            lingarr_types::enums::TranslationStatus::Completed => Self::Completed,
            lingarr_types::enums::TranslationStatus::Failed => Self::Failed,
            lingarr_types::enums::TranslationStatus::Cancelled => Self::Cancelled,
            lingarr_types::enums::TranslationStatus::Interrupted => Self::Interrupted,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter, DeriveActiveEnum)]
#[sea_orm(rs_type = "i32", db_type = "Integer")]
pub enum MatchTier {
    #[sea_orm(num_value = 0)]
    Exact,
    #[sea_orm(num_value = 1)]
    AliasEquivalent,
    #[sea_orm(num_value = 2)]
    ScriptEquivalent,
    #[sea_orm(num_value = 3)]
    NeutralEquivalent,
}
impl From<MatchTier> for lingarr_types::enums::MatchTier {
    fn from(value: MatchTier) -> Self {
        match value {
            MatchTier::Exact => Self::Exact,
            MatchTier::AliasEquivalent => Self::AliasEquivalent,
            MatchTier::ScriptEquivalent => Self::ScriptEquivalent,
            MatchTier::NeutralEquivalent => Self::NeutralEquivalent,
        }
    }
}
impl From<lingarr_types::enums::MatchTier> for MatchTier {
    fn from(value: lingarr_types::enums::MatchTier) -> Self {
        match value {
            lingarr_types::enums::MatchTier::Exact => Self::Exact,
            lingarr_types::enums::MatchTier::AliasEquivalent => Self::AliasEquivalent,
            lingarr_types::enums::MatchTier::ScriptEquivalent => Self::ScriptEquivalent,
            lingarr_types::enums::MatchTier::NeutralEquivalent => Self::NeutralEquivalent,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter, DeriveActiveEnum)]
#[sea_orm(rs_type = "i32", db_type = "Integer")]
pub enum JobState {
    #[sea_orm(num_value = 0)]
    Enqueued,
    #[sea_orm(num_value = 1)]
    Processing,
    #[sea_orm(num_value = 2)]
    Succeeded,
    #[sea_orm(num_value = 3)]
    Failed,
    #[sea_orm(num_value = 4)]
    Cancelled,
}
impl From<JobState> for lingarr_types::enums::JobState {
    fn from(value: JobState) -> Self {
        match value {
            JobState::Enqueued => Self::Enqueued,
            JobState::Processing => Self::Processing,
            JobState::Succeeded => Self::Succeeded,
            JobState::Failed => Self::Failed,
            JobState::Cancelled => Self::Cancelled,
        }
    }
}
impl TryFrom<lingarr_types::enums::JobState> for JobState {
    type Error = sea_orm::DbErr;
    fn try_from(value: lingarr_types::enums::JobState) -> Result<Self, Self::Error> {
        match value {
            lingarr_types::enums::JobState::Enqueued => Ok(Self::Enqueued),
            lingarr_types::enums::JobState::Processing => Ok(Self::Processing),
            lingarr_types::enums::JobState::Succeeded => Ok(Self::Succeeded),
            lingarr_types::enums::JobState::Failed => Ok(Self::Failed),
            lingarr_types::enums::JobState::Cancelled => Ok(Self::Cancelled),
            _ => Err(sea_orm::DbErr::Type(
                "Planned/Scheduled are derived API states, not stored states".into(),
            )),
        }
    }
}
impl From<JobState> for lingarr_core::jobs::JobRecordState {
    fn from(value: JobState) -> Self {
        match value {
            JobState::Enqueued => Self::Enqueued,
            JobState::Processing => Self::Processing,
            JobState::Succeeded => Self::Succeeded,
            JobState::Failed => Self::Failed,
            JobState::Cancelled => Self::Cancelled,
        }
    }
}
impl From<lingarr_core::jobs::JobRecordState> for JobState {
    fn from(value: lingarr_core::jobs::JobRecordState) -> Self {
        match value {
            lingarr_core::jobs::JobRecordState::Enqueued => Self::Enqueued,
            lingarr_core::jobs::JobRecordState::Processing => Self::Processing,
            lingarr_core::jobs::JobRecordState::Succeeded => Self::Succeeded,
            lingarr_core::jobs::JobRecordState::Failed => Self::Failed,
            lingarr_core::jobs::JobRecordState::Cancelled => Self::Cancelled,
        }
    }
}
