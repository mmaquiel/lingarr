//! HTTP areas share state, JSON rejection handling and domain-error conversion.
pub mod auth;
pub mod directory;
pub mod events;
pub mod image;
pub mod logs;
pub mod mapping;
pub mod media;
pub mod requests;
pub mod schedule;
pub mod settings;
pub mod statistics;
pub mod subtitle;
pub mod templates;
pub mod translate;
pub mod version;
pub mod webhook;

use axum::{
    Json,
    extract::{FromRequest, Request},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use lingarr_core::error::LingarrError;
use lingarr_types::error::ErrorBody;
use serde::de::DeserializeOwned;

// Both IntoResponse and LingarrError are foreign: Rust requires this local wrapper.
#[derive(Debug)]
pub struct ApiError(pub LingarrError);
pub type Result<T> = std::result::Result<T, ApiError>;
impl From<LingarrError> for ApiError {
    fn from(error: LingarrError) -> Self {
        Self(error)
    }
}
impl From<sea_orm::DbErr> for ApiError {
    fn from(error: sea_orm::DbErr) -> Self {
        Self(LingarrError::database(error))
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.0.status_code()).expect("domain status");
        let message = if matches!(self.0, LingarrError::UnknownSetting(_)) {
            "Setting not found".into()
        } else {
            self.0.to_string()
        };
        (status, Json(ErrorBody { message })).into_response()
    }
}
pub fn invalid(message: impl Into<String>) -> ApiError {
    LingarrError::InvalidInput(message.into()).into()
}
pub fn message(message: &str) -> Json<ErrorBody> {
    Json(ErrorBody {
        message: message.into(),
    })
}

pub struct ApiJson<T>(pub T);
impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for ApiJson<T> {
    type Rejection = ApiError;
    async fn from_request(req: Request, state: &S) -> Result<Self> {
        Json::<T>::from_request(req, state)
            .await
            .map(|Json(value)| Self(value))
            .map_err(|error| invalid(error.body_text()))
    }
}

#[cfg(test)]
mod tests;

/// Query/path rejections use the same JSON error envelope as JSON bodies.
pub struct ApiQuery<T>(pub T);
impl<S: Send + Sync, T: DeserializeOwned> axum::extract::FromRequestParts<S> for ApiQuery<T> {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut axum::http::request::Parts, state: &S) -> Result<Self> {
        axum::extract::Query::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Query(value)| Self(value))
            .map_err(|error| invalid(error.body_text()))
    }
}
pub struct ApiPath<T>(pub T);
impl<S: Send + Sync, T: DeserializeOwned + Send> axum::extract::FromRequestParts<S> for ApiPath<T> {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut axum::http::request::Parts, state: &S) -> Result<Self> {
        axum::extract::Path::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Path(value)| Self(value))
            .map_err(|error| invalid(error.body_text()))
    }
}

#[cfg(test)]
mod runtime_tests;
