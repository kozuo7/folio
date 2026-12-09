use serde::Serialize;

pub type Result<T> = std::result::Result<T, FolioError>;

#[derive(Debug, thiserror::Error)]
pub enum FolioError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    InvalidCalendar(String),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

impl FolioError {
    /// Stable machine-readable code, used by the CLI's JSON errors and the GUI.
    pub fn code(&self) -> &'static str {
        match self {
            FolioError::Validation(_) => "validation",
            FolioError::NotFound(_) => "not_found",
            FolioError::Conflict(_) => "conflict",
            FolioError::InvalidCalendar(_) => "invalid_calendar",
            FolioError::Db(_) => "database",
            FolioError::Io(_) => "io",
            FolioError::Other(_) => "error",
        }
    }

    /// Process exit code for the CLI.
    pub fn exit_code(&self) -> i32 {
        match self {
            FolioError::Validation(_) | FolioError::InvalidCalendar(_) => 2,
            FolioError::NotFound(_) => 3,
            FolioError::Conflict(_) => 4,
            _ => 1,
        }
    }
}

#[derive(Serialize)]
pub struct ErrorBody {
    pub code: &'static str,
    pub message: String,
}

impl From<&FolioError> for ErrorBody {
    fn from(e: &FolioError) -> Self {
        ErrorBody { code: e.code(), message: e.to_string() }
    }
}

pub fn validation<T>(msg: impl Into<String>) -> Result<T> {
    Err(FolioError::Validation(msg.into()))
}
