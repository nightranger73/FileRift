use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Path does not exist: {0}")]
    NotFound(String),

    #[error("Path is not a directory: {0}")]
    NotADirectory(String),

    #[error("Target already exists: {0}")]
    AlreadyExists(String),

    #[error("Invalid file or directory name: {0}")]
    InvalidName(String),

    #[error("Archive error: {0}")]
    Archive(String),
}

pub type CoreResult<T> = Result<T, CoreError>;
