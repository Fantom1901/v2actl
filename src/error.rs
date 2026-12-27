//! Error hierarchy for the v2actl CLI and SDK.

use thiserror::Error;

/// Unified error type used across the SDK and the CLI layer.
#[derive(Debug, Error)]
pub enum Error {
    /// Invalid command line arguments (exit code 2).
    #[error("invalid arguments: {0}")]
    Arg(String),

    /// No credentials are stored, so the client cannot authenticate.
    #[error("not logged in: run `v2actl login` first")]
    NotLoggedIn,

    /// The session is invalid and there are no stored credentials to refresh it.
    #[error("authentication failed: session is invalid and no credentials are stored")]
    Unauthorized,

    /// The API answered with a non-success envelope.
    #[error("API error [{code}]: {message}")]
    Api { code: String, message: String },

    /// Transport level failure.
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),

    /// Filesystem failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// (De)serialization failure.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// Configuration file problem.
    #[error("config error: {0}")]
    Config(String),

    /// Secret storage problem.
    #[error("secret storage error: {0}")]
    Secret(String),

    /// Any other error, mostly for user-facing messages.
    #[error("{0}")]
    Other(String),
}

impl Error {
    /// Process exit code associated with this error.
    ///
    /// `2` is reserved for malformed arguments, everything else maps to `1`.
    pub fn exit_code(&self) -> i32 {
        match self {
            Error::Arg(_) => 2,
            _ => 1,
        }
    }
}

/// Convenience result alias.
pub type Result<T> = std::result::Result<T, Error>;
