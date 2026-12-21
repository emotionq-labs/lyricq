use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("audio decode error: {0}")]
    Decode(String),
    #[error("lyrics error: {0}")]
    Lyrics(String),
    #[error("format error: {0}")]
    Format(String),
    #[error("model error: {0}")]
    Model(String),
    #[error("model not installed: {0} (run `lyricq models download {0}` or add --download)")]
    ModelMissing(String),
    #[error("alignment error: {0}")]
    Align(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
