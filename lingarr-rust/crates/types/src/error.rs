//! JSON messages and authorization failures (02 §Authorization model).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    #[serde(alias = "Message")]
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingRequiredBody {
    #[serde(alias = "Message")]
    pub message: String,
    #[serde(alias = "OnboardingRequired")]
    pub onboarding_required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthRequiredBody {
    #[serde(alias = "Message")]
    pub message: String,
    #[serde(alias = "Authenticated")]
    pub authenticated: bool,
}

/// Successful endpoints returning `{message}` use the same shape.
pub type MessageResponse = ErrorBody;
