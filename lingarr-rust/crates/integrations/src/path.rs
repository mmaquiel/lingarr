use lingarr_core::error::{LingarrError, Result};
use lingarr_db::entities::path_mappings;
use lingarr_types::enums::MediaType;
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder};

/// Normalize separators, leading whitespace and a drive designator (05 §1).
pub fn normalize(path: &str) -> String {
    let path = path.replace('\\', "/").trim_start().to_owned();
    let mut chars = path.char_indices();
    chars.next();
    if let Some((index, ':')) = chars.next() {
        path[index + 1..].to_owned()
    } else {
        path
    }
}

/// A snapshot of mappings in insertion (primary-key) order (05 §1).
#[derive(Clone, Debug)]
pub struct PathMapper(Vec<path_mappings::Model>);

impl PathMapper {
    pub async fn load(db: &impl ConnectionTrait, kind: MediaType) -> Result<Self> {
        Ok(Self(
            path_mappings::Entity::find()
                .filter(
                    path_mappings::Column::MediaType
                        .eq(lingarr_db::entities::enums::MediaType::from(kind)),
                )
                .order_by_asc(path_mappings::Column::Id)
                .all(db)
                .await
                .map_err(LingarrError::database)?,
        ))
    }

    /// Apply every substring replacement cumulatively, after normalizing (05 §1).
    pub fn convert_and_map(&self, path: &str) -> String {
        if path.is_empty() {
            return String::new();
        }
        self.0.iter().fold(normalize(path), |path, row| {
            path.replace(&row.source_path, &row.destination_path)
        })
    }
}
