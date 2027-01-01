use thiserror::Error;

/// Unified error type across RC Vision core domain crates.
#[derive(Debug, Error)]
pub enum RcError {
    #[error("authentication failed for {target}: {reason}")]
    AuthFailed { target: String, reason: String },

    #[error("authentication required for {target}")]
    AuthRequired { target: String },

    #[error("network error: {0}")]
    Network(String),

    #[error("protocol parse error: {0}")]
    Protocol(String),

    #[error("unsupported capability: {0}")]
    Unsupported(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("storage error: {0}")]
    Storage(String),

    #[error("credential store error: {0}")]
    CredentialStore(String),

    #[error("media pipeline error: {0}")]
    Media(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub type RcResult<T> = Result<T, RcError>;
