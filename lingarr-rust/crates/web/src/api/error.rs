//! API errors and the G2 interceptor decision (02 intro, §Authorization model; 01 G2).

use serde_json::Value;
use std::fmt;

/// A failed API call. [`ApiError::message`] is the text pages show (02 intro: "Frontend
/// reads error text from `data.message`").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// Non-2xx response.
    Http { status: u16, message: String },
    /// The request didn't complete (network error, aborted).
    Network(String),
    /// A 2xx response whose body isn't the expected JSON.
    Decode(String),
}

impl ApiError {
    /// Builds the error for a non-2xx response from its status and body text.
    pub fn from_response(status: u16, body: &str) -> Self {
        Self::Http {
            status,
            message: error_message(body).unwrap_or_else(|| default_message(status)),
        }
    }

    /// Text to show the user.
    pub fn message(&self) -> &str {
        match self {
            Self::Http { message, .. } | Self::Network(message) | Self::Decode(message) => message,
        }
    }

    /// False when the response body had no error text, i.e. [`Self::message`] is only the
    /// generic "Request failed with status N"; pages with a default of their own (01 A2)
    /// show that instead.
    pub fn has_server_message(&self) -> bool {
        match self {
            Self::Http { status, message } => *message != default_message(*status),
            Self::Network(_) | Self::Decode(_) => true,
        }
    }

    /// HTTP status, if the server answered.
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Http { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// True for a 404 (e.g. a translation request that doesn't exist, 01 T4).
    pub fn is_not_found(&self) -> bool {
        self.status() == Some(404)
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ApiError {}

/// The error text in a response body: `{message}` (02), `{error}` (02 §Translate bulk and
/// content), a JSON string, or a short plain-text body.
pub(crate) fn error_message(body: &str) -> Option<String> {
    let body = body.trim();
    if body.is_empty() {
        return None;
    }
    match serde_json::from_str::<Value>(body) {
        Ok(Value::Object(map)) => ["message", "Message", "error", "title"]
            .iter()
            .find_map(|k| map.get(*k).and_then(Value::as_str))
            .filter(|m| !m.is_empty())
            .map(str::to_owned),
        Ok(Value::String(s)) if !s.is_empty() => Some(s),
        Ok(_) => None,
        Err(_) if !body.starts_with('<') && body.len() <= 500 => Some(body.to_owned()),
        Err(_) => None,
    }
}

fn default_message(status: u16) -> String {
    format!("Request failed with status {status}")
}

/// What the G2 interceptor does with a response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intercept {
    /// Let the caller handle the response.
    Pass,
    /// Hard-navigate to `/auth/onboarding`.
    Onboarding,
    /// Hard-navigate to `/auth/login`.
    Login,
}

impl Intercept {
    /// The app path to hard-navigate to.
    pub fn target(self) -> Option<&'static str> {
        match self {
            Self::Pass => None,
            Self::Onboarding => Some("/auth/onboarding"),
            Self::Login => Some("/auth/login"),
        }
    }
}

/// 01 G2: `403 {onboardingRequired:true}` → onboarding; `401` → login unless the current
/// app path is already the login or onboarding page.
pub fn intercept(status: u16, body: &str, current_app_path: &str) -> Intercept {
    match status {
        403 if onboarding_required(body) => Intercept::Onboarding,
        401 if !is_auth_page(current_app_path) => Intercept::Login,
        _ => Intercept::Pass,
    }
}

fn onboarding_required(body: &str) -> bool {
    serde_json::from_str::<Value>(body).is_ok_and(|v| {
        v.get("onboardingRequired")
            .or_else(|| v.get("OnboardingRequired"))
            .and_then(Value::as_bool)
            == Some(true)
    })
}

fn is_auth_page(app_path: &str) -> bool {
    let path = app_path.trim_end_matches('/');
    path == "/auth/login" || path == "/auth/onboarding"
}

#[cfg(test)]
mod tests {
    use super::*;

    // 02 intro: error text comes from `message`.
    #[test]
    fn message_from_body() {
        let e = ApiError::from_response(401, r#"{"message":"Invalid username or password"}"#);
        assert_eq!(e.message(), "Invalid username or password");
        assert_eq!(e.status(), Some(401));
        assert_eq!(
            ApiError::from_response(400, r#"{"Message":"Setting not found"}"#).message(),
            "Setting not found"
        );
        // 02 §Translate: bulk/content failures are `{error}`.
        assert_eq!(
            ApiError::from_response(500, r#"{"error":"boom"}"#).message(),
            "boom"
        );
        assert_eq!(
            ApiError::from_response(400, r#""Setting not found""#).message(),
            "Setting not found"
        );
        assert_eq!(
            ApiError::from_response(404, "Directory not found: /x").message(),
            "Directory not found: /x"
        );
        assert!(ApiError::from_response(404, "").is_not_found());
    }

    // 02 intro: fall back to a generic message when the body has none.
    #[test]
    fn default_messages() {
        for body in ["", "{}", r#"{"message":""}"#, "[1]", "<html>oops</html>"] {
            assert_eq!(
                ApiError::from_response(502, body).message(),
                "Request failed with status 502",
                "{body}"
            );
            assert!(!ApiError::from_response(502, body).has_server_message());
        }
        assert!(ApiError::from_response(401, r#"{"message":"No"}"#).has_server_message());
        assert!(ApiError::Network("Network error: x".into()).has_server_message());
    }

    // 01 G2 / 02 §Authorization model step 2: onboarding 403.
    #[test]
    fn onboarding_redirect() {
        let body = r#"{"message":"Onboarding required","onboardingRequired":true}"#;
        assert_eq!(intercept(403, body, "/"), Intercept::Onboarding);
        assert_eq!(intercept(403, body, "/auth/login"), Intercept::Onboarding);
        assert_eq!(Intercept::Onboarding.target(), Some("/auth/onboarding"));
        // an ordinary 403 (e.g. directory permission) passes
        assert_eq!(
            intercept(403, r#"{"message":"denied"}"#, "/"),
            Intercept::Pass
        );
        assert_eq!(
            intercept(403, r#"{"onboardingRequired":false}"#, "/"),
            Intercept::Pass
        );
    }

    // 01 G2 / 02 §Authorization model step 5: 401 → login unless on login/onboarding.
    #[test]
    fn login_redirect() {
        let body = r#"{"message":"Authentication required","authenticated":false}"#;
        assert_eq!(intercept(401, body, "/movies"), Intercept::Login);
        assert_eq!(intercept(401, "", "/settings/logs"), Intercept::Login);
        assert_eq!(intercept(401, body, "/auth/login"), Intercept::Pass);
        assert_eq!(intercept(401, body, "/auth/login/"), Intercept::Pass);
        assert_eq!(intercept(401, body, "/auth/onboarding"), Intercept::Pass);
        assert_eq!(Intercept::Login.target(), Some("/auth/login"));
        assert_eq!(intercept(500, body, "/"), Intercept::Pass);
        assert_eq!(intercept(200, "", "/"), Intercept::Pass);
    }
}
