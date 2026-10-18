//! Authentication and onboarding contracts (02 §Auth).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    #[serde(alias = "Username")]
    pub username: String,
    #[serde(alias = "Password")]
    pub password: String,
}

pub type SignupRequest = LoginRequest;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingRequest {
    #[serde(alias = "EnableUserAuth")]
    pub enable_user_auth: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthenticatedResponse {
    #[serde(alias = "Authenticated")]
    pub authenticated: bool,
    #[serde(alias = "AuthType", skip_serializing_if = "Option::is_none")]
    pub auth_type: Option<String>,
    #[serde(alias = "RequiresOnboarding")]
    pub requires_onboarding: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyResponse {
    #[serde(alias = "ApiKey")]
    pub api_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserResponse {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "Username")]
    pub username: String,
    #[serde(alias = "CreatedAt")]
    pub created_at: DateTime<Utc>,
    #[serde(alias = "LastLoginAt", skip_serializing_if = "Option::is_none")]
    pub last_login_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateUserRequest {
    #[serde(alias = "Username", skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(alias = "Password", skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

pub type UsersResponse = Vec<UserResponse>;
pub type AnyUsersResponse = bool;
