use thiserror::Error;

#[derive(Error, Debug)]
pub enum AppError {
    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Download error: {0}")]
    Download(String),

    /// The download was stopped on purpose (pause / cancel / delete).
    /// Must never be reported to the user as a failure.
    #[error("Download cancelled")]
    Cancelled,

    #[error("yt-dlp error: {0}")]
    YtDlp(String),

    #[error("FFmpeg error: {0}")]
    FFmpeg(String),

    #[error("RSS error: {0}")]
    Rss(String),

    #[error("Settings error: {0}")]
    Settings(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Invalid argument: {0}")]
    InvalidArgument(String),

    #[error("{0}")]
    Other(String),
}

impl serde::Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl From<String> for AppError {
    fn from(msg: String) -> Self {
        AppError::Other(msg)
    }
}

pub type AppResult<T> = Result<T, AppError>;
