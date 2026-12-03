//! Typed storage, metadata, artwork, and scanner errors for `twilit-library`.

use thiserror::Error;
use twilit_core::{AppError, CoreError};

/// Structured error type returned by SQLite, migration, tag extraction, artwork, and watcher operations.
#[derive(Debug, Error)]
pub enum LibraryError {
    /// Underlying SQLite driver error.
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    /// Schema migration failure.
    #[error("migration v{version} failed: {message}")]
    Migration {
        /// Numeric migration version that failed.
        version: u32,
        /// Underlying failure explanation.
        message: String,
    },

    /// Requested track, album, artist, root, or playlist was not found.
    #[error("not found: {0}")]
    NotFound(String),

    /// Caller supplied an invalid argument (e.g., empty playlist name or invalid root path).
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// Cover artwork decode, resize, or thumbnail encode failure.
    #[error("artwork cache error: {0}")]
    Artwork(String),

    /// Filesystem watcher failure.
    #[error("library watcher error: {0}")]
    Watcher(String),

    /// Propagated core domain error.
    #[error(transparent)]
    Core(#[from] CoreError),

    /// Filesystem I/O failure during database, scan, or cache operations.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}

impl From<&LibraryError> for AppError {
    fn from(err: &LibraryError) -> Self {
        match err {
            LibraryError::Core(core_err) => AppError::from(core_err),
            LibraryError::NotFound(_) => AppError::new("NOT_FOUND", err.to_string(), true),
            LibraryError::InvalidInput(_) => AppError::new("INVALID_INPUT", err.to_string(), true),
            LibraryError::Migration { .. } => {
                AppError::new("MIGRATION_ERROR", err.to_string(), false)
            }
            LibraryError::Artwork(_) => AppError::new("ARTWORK_ERROR", err.to_string(), true),
            LibraryError::Watcher(_) => AppError::new("WATCHER_ERROR", err.to_string(), true),
            LibraryError::Sqlite(_) => AppError::new("DATABASE_ERROR", err.to_string(), true),
            LibraryError::Io(_) => AppError::new("IO_ERROR", err.to_string(), true),
        }
    }
}

impl From<LibraryError> for AppError {
    fn from(err: LibraryError) -> Self {
        Self::from(&err)
    }
}
