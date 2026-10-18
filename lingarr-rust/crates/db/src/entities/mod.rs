//! Hand-written persistence entities (07 §Tables and §Job tables).
// ActiveModel insert/save/update owns the timestamps. Bulk query-builder updates must
// explicitly set updated_at because SeaORM does not run per-row hooks for them.
// Bulk inserts without timestamps receive CURRENT_TIMESTAMP database defaults.
macro_rules! timestamp_behavior {
    ($model:ty) => {
        #[sea_orm::entity::prelude::async_trait::async_trait]
        impl sea_orm::ActiveModelBehavior for $model {
            async fn before_save<C>(mut self, _db: &C, insert: bool) -> Result<Self, sea_orm::DbErr>
            where
                C: sea_orm::ConnectionTrait,
            {
                let now = chrono::Utc::now();
                if insert {
                    self.created_at = sea_orm::Set(now);
                }
                self.updated_at = sea_orm::Set(now);
                Ok(self)
            }
        }
    };
    ($model:ty, created_only) => {
        #[sea_orm::entity::prelude::async_trait::async_trait]
        impl sea_orm::ActiveModelBehavior for $model {
            async fn before_save<C>(mut self, _db: &C, insert: bool) -> Result<Self, sea_orm::DbErr>
            where
                C: sea_orm::ConnectionTrait,
            {
                if insert {
                    self.created_at = sea_orm::Set(chrono::Utc::now());
                }
                Ok(self)
            }
        }
    };
}
pub(crate) use timestamp_behavior;
pub mod daily_statistics;
pub mod enums;
pub mod episodes;
pub mod images;
pub mod job_locks;
pub mod jobs;
pub mod movies;
pub mod path_mappings;
pub mod recurring_jobs;
pub mod seasons;
pub mod settings;
pub mod shows;
pub mod statistics;
pub mod translation_request_events;
pub mod translation_request_lines;
pub mod translation_requests;
pub mod users;
