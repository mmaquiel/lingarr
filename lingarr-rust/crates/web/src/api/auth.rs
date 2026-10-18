//! `/api/auth` (02 §Auth).

use super::{ApiResult, Client};
use lingarr_types::auth::{
    ApiKeyResponse, AuthenticatedResponse, LoginRequest, OnboardingRequest, SignupRequest,
    UpdateUserRequest, UserResponse,
};
use lingarr_types::error::MessageResponse;

/// What `GET /api/auth/authenticated` says about the session (01 G1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthCheck {
    Authenticated,
    RequiresOnboarding,
    Unauthenticated,
}

/// `GET /api/auth/authenticated`, without the interceptor: the guard redirects itself.
pub async fn authenticated() -> AuthCheck {
    match Client::without_interceptor()
        .get::<AuthenticatedResponse>("api/auth/authenticated")
        .await
    {
        Ok(r) if r.requires_onboarding => AuthCheck::RequiresOnboarding,
        Ok(r) if r.authenticated => AuthCheck::Authenticated,
        _ => AuthCheck::Unauthenticated,
    }
}

/// `POST /api/auth/login` (01 A2).
pub async fn login(username: &str, password: &str) -> ApiResult<()> {
    let body = LoginRequest {
        username: username.to_owned(),
        password: password.to_owned(),
    };
    Client::new()
        .post_text("api/auth/login", &body)
        .await
        .map(drop)
}

/// `POST /api/auth/signup`: creates a user and signs in (01 A1, A5).
pub async fn signup(username: &str, password: &str) -> ApiResult<()> {
    let body = SignupRequest {
        username: username.to_owned(),
        password: password.to_owned(),
    };
    Client::new()
        .post_text("api/auth/signup", &body)
        .await
        .map(drop)
}

/// `POST /api/auth/logout` (01 A3).
pub async fn logout() -> ApiResult<()> {
    Client::new()
        .post_empty::<serde_json::Value>("api/auth/logout")
        .await
        .map(drop)
}

/// `POST /api/auth/onboarding` (01 A1).
pub async fn complete_onboarding(enable_user_auth: bool) -> ApiResult<()> {
    let body = OnboardingRequest {
        enable_user_auth: enable_user_auth.to_string(),
    };
    Client::new()
        .post_text("api/auth/onboarding", &body)
        .await
        .map(drop)
}

/// `POST /api/auth/apikey/generate` (01 A1, A6).
pub async fn generate_api_key() -> ApiResult<String> {
    Client::new()
        .post_empty::<ApiKeyResponse>("api/auth/apikey/generate")
        .await
        .map(|r| r.api_key)
}

/// `GET /api/auth/users/any` (01 A4).
pub async fn any_users() -> ApiResult<bool> {
    Client::new().get("api/auth/users/any").await
}

/// `GET /api/auth/users` (01 A5).
pub async fn users() -> ApiResult<Vec<UserResponse>> {
    Client::new().get("api/auth/users").await
}

/// `PUT /api/auth/users/{id}` (01 A5). An empty password keeps the current one.
pub async fn update_user(id: i32, username: &str, password: &str) -> ApiResult<MessageResponse> {
    let body = UpdateUserRequest {
        username: Some(username.to_owned()),
        password: (!password.is_empty()).then(|| password.to_owned()),
    };
    Client::new()
        .put(&format!("api/auth/users/{id}"), &body)
        .await
}

/// `DELETE /api/auth/users/{id}` (01 A5).
pub async fn delete_user(id: i32) -> ApiResult<MessageResponse> {
    Client::new().delete(&format!("api/auth/users/{id}")).await
}
