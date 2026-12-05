use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

/// Application-wide error. Messages must never contain secrets or resume text.
#[derive(Debug, Error)]
pub enum Error {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("database error: {0}")]
    Database(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("source unavailable: {0}")]
    SourceUnavailable(String),
    #[error("rate limited by {source_name}; retry after {retry_after_secs:?}s")]
    RateLimited { source_name: String, retry_after_secs: Option<u64> },
    #[error("ai error: {0}")]
    Ai(String),
    #[error("no model installed")]
    NoModel,
    #[error("grounding violation: {0}")]
    Grounding(String),
    #[error("approval required: {0}")]
    ApprovalRequired(String),
    #[error("cancelled")]
    Cancelled,
    #[error("io error: {0}")]
    Io(String),
    #[error("{0}")]
    Other(String),
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e.to_string())
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Invalid(e.to_string())
    }
}
