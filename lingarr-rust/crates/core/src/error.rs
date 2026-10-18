//! The domain error shared by every crate (02 status codes, 05, 06 §Error classes).

use thiserror::Error;

/// A boxed error kept as the `source` of a wrapped failure.
pub type BoxError = Box<dyn std::error::Error + Send + Sync + 'static>;

/// Every failure a domain operation can report (02, 05, 06 §Error classes).
///
/// The server maps it to a response with [`LingarrError::status_code`]; routes with a
/// documented fixed failure status (e.g. 500 `{error}` for `/translate/content`) override it.
#[derive(Debug, Error)]
pub enum LingarrError {
    /// A row or resource doesn't exist (02: 404 `{message}`).
    #[error("{0}")]
    NotFound(String),

    /// The request is malformed or breaks a validation rule (02: 400 `{message}`).
    #[error("{0}")]
    InvalidInput(String),

    /// A setting write or read names a key that isn't seeded (02 §Settings: 400).
    #[error("Setting not found: {0}")]
    UnknownSetting(String),

    /// No valid session cookie or API key (02 §Authorization model step 5: 401).
    #[error("Authentication required")]
    Unauthorized,

    /// Onboarding isn't completed yet (02 §Authorization model step 2: 403).
    #[error("Onboarding required")]
    OnboardingRequired,

    /// The caller may not perform this action (02: 403).
    #[error("{0}")]
    Forbidden(String),

    /// The operation conflicts with the current state (e.g. a duplicate username).
    #[error("{0}")]
    Conflict(String),

    /// A provider or integration isn't configured; the message is shown verbatim
    /// (06 §Error classes `InvalidOperationException`, e.g. "OpenAI API key or model is not
    /// configured.").
    #[error("{0}")]
    ConfigurationMissing(String),

    /// A translation failed (06 §Error classes `TranslationException`); surfaced as
    /// `translation_requests.error_message`.
    #[error("{message}")]
    Translation {
        /// User-visible failure text, including HTTP status and body for provider errors.
        message: String,
        /// The underlying error, if any.
        #[source]
        source: Option<BoxError>,
    },

    /// Radarr/Sonarr (or another upstream) answered with a non-2xx status (05 §2).
    #[error("HTTP {status}: {body}")]
    Http {
        /// Upstream HTTP status code.
        status: u16,
        /// Upstream response body.
        body: String,
    },

    /// A database operation failed (07).
    #[error("database error: {0}")]
    Database(#[source] BoxError),

    /// A filesystem operation failed (05 §3, §9).
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// The operation was cancelled through its cancellation token (04 §Execution model,
    /// 05 §7.4).
    #[error("Translation was cancelled")]
    Cancelled,

    /// Anything else that is a bug or an unexpected state.
    #[error("{0}")]
    Internal(String),
}

impl LingarrError {
    /// A [`LingarrError::Translation`] without a source (06 §Error classes).
    pub fn translation(message: impl Into<String>) -> Self {
        Self::Translation {
            message: message.into(),
            source: None,
        }
    }

    /// A [`LingarrError::Translation`] wrapping its cause (06 §Error classes).
    pub fn translation_with(message: impl Into<String>, source: impl Into<BoxError>) -> Self {
        Self::Translation {
            message: message.into(),
            source: Some(source.into()),
        }
    }

    /// A [`LingarrError::Database`] from any error type (07).
    pub fn database(source: impl Into<BoxError>) -> Self {
        Self::Database(source.into())
    }

    /// True for [`LingarrError::Cancelled`] (05 §7.6: cancellation is never retried or
    /// passed to the next service).
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }

    /// The default HTTP status for this error (02).
    pub fn status_code(&self) -> u16 {
        match self {
            Self::NotFound(_) => 404,
            Self::InvalidInput(_) | Self::UnknownSetting(_) | Self::ConfigurationMissing(_) => 400,
            Self::Unauthorized => 401,
            Self::OnboardingRequired | Self::Forbidden(_) => 403,
            Self::Conflict(_) => 409,
            Self::Http { .. } => 502,
            Self::Translation { .. }
            | Self::Database(_)
            | Self::Io(_)
            | Self::Cancelled
            | Self::Internal(_) => 500,
        }
    }
}

/// Result alias used across the domain crates.
pub type Result<T> = std::result::Result<T, LingarrError>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    // 02: status mapping the server relies on.
    #[test]
    fn status_codes() {
        assert_eq!(LingarrError::NotFound("x".into()).status_code(), 404);
        assert_eq!(LingarrError::InvalidInput("x".into()).status_code(), 400);
        assert_eq!(LingarrError::UnknownSetting("x".into()).status_code(), 400);
        assert_eq!(LingarrError::Unauthorized.status_code(), 401);
        assert_eq!(LingarrError::OnboardingRequired.status_code(), 403);
        assert_eq!(LingarrError::Forbidden("x".into()).status_code(), 403);
        assert_eq!(LingarrError::Conflict("x".into()).status_code(), 409);
        assert_eq!(
            LingarrError::ConfigurationMissing("x".into()).status_code(),
            400
        );
        assert_eq!(
            LingarrError::Http {
                status: 404,
                body: String::new()
            }
            .status_code(),
            502
        );
        assert_eq!(LingarrError::translation("x").status_code(), 500);
        assert_eq!(LingarrError::Cancelled.status_code(), 500);
        assert_eq!(LingarrError::Internal("x".into()).status_code(), 500);
    }

    // 06 §Error classes: the message is user-visible; the source is kept.
    #[test]
    fn translation_keeps_source() {
        let io = std::io::Error::other("boom");
        let err = LingarrError::translation_with("Retry limit reached after 429", io);
        assert_eq!(err.to_string(), "Retry limit reached after 429");
        assert_eq!(err.source().unwrap().to_string(), "boom");
        assert!(LingarrError::Cancelled.is_cancelled());
        assert_eq!(
            LingarrError::Cancelled.to_string(),
            "Translation was cancelled"
        );
    }
}
