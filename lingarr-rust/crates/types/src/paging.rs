//! Shared list queries and paged responses (02 §Media and §Translation requests).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagedResult<T> {
    #[serde(alias = "Items")]
    pub items: Vec<T>,
    #[serde(alias = "TotalCount")]
    pub total_count: i64,
    #[serde(alias = "PageNumber")]
    pub page_number: i32,
    #[serde(alias = "PageSize")]
    pub page_size: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct ListQuery {
    #[serde(alias = "SearchQuery", skip_serializing_if = "Option::is_none")]
    pub search_query: Option<String>,
    #[serde(alias = "OrderBy", skip_serializing_if = "Option::is_none")]
    pub order_by: Option<String>,
    #[serde(alias = "Ascending")]
    pub ascending: bool,
    #[serde(alias = "PageSize")]
    pub page_size: i32,
    #[serde(alias = "PageNumber")]
    pub page_number: i32,
}

impl Default for ListQuery {
    fn default() -> Self {
        Self {
            search_query: None,
            order_by: None,
            ascending: true,
            page_size: 20,
            page_number: 1,
        }
    }
}
