//! Typed core errors and serializable IPC error boundaries.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;

/// Structured domain error type for `twilit-music` workspace crates.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Invalid identifier, argument, or query supplied by caller.
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// Invalid state transition or configuration detected.
    #[error("invalid core state: {0}")]
    InvalidState(String),

    /// Requested domain entity does not exist.
    #[error("not found: {0}")]
    NotFound(String),

    /// Persistence or storage subsystem failure.
    #[error("storage error: {0}")]
    Storage(String),

    /// Operating-system I/O failure.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    /// Failure raised by a `MusicProvider` implementation.
    #[error("provider '{provider}' failed: {message}")]
    Provider {
        /// Provider identifier where the failure originated.
        provider: String,
        /// Human-readable error detail.
        message: String,
    },

    /// Failed to resolve platform application directories.
    #[error("failed to resolve application directories: {0}")]
    PathResolution(String),
}

/// Serializable error DTO exposed across Tauri IPC boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppError {
    /// Stable machine-readable error code.
    pub code: String,
    /// Human-readable error message safe for UI display.
    pub message: String,
    /// Whether the user or caller can retry or continue safely.
    pub recoverable: bool,
}

impl AppError {
    /// Constructs a new serializable application error.
    #[must_use]
    pub fn new(code: impl Into<String>, message: impl Into<String>, recoverable: bool) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            recoverable,
        }
    }

    /// Convenience constructor for non-recoverable internal errors.
    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("INTERNAL_ERROR", message, false)
    }
}

impl From<&CoreError> for AppError {
    fn from(err: &CoreError) -> Self {
        let (code, recoverable) = match err {
            CoreError::InvalidInput(_) => ("INVALID_INPUT", true),
            CoreError::InvalidState(_) => ("INVALID_STATE", false),
            CoreError::NotFound(_) => ("NOT_FOUND", true),
            CoreError::Storage(_) => ("STORAGE_ERROR", true),
            CoreError::Io(_) => ("IO_ERROR", true),
            CoreError::Provider { .. } => ("PROVIDER_ERROR", true),
            CoreError::PathResolution(_) => ("PATH_RESOLUTION_ERROR", false),
        };
        Self::new(code, err.to_string(), recoverable)
    }
}

impl From<CoreError> for AppError {
    fn from(err: CoreError) -> Self {
        Self::from(&err)
    }
}
