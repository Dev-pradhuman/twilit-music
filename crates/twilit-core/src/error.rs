//! Typed core errors and serializable IPC error boundaries.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;

const QUERY_SENSITIVE_KEYS: &[&str] = &[
    "t",
    "s",
    "p",
    "password",
    "passwd",
    "pass",
    "token",
    "access_token",
    "auth",
    "secret",
    "api_key",
    "apikey",
    "client_secret",
    "sig",
    "signature",
];

fn is_query_boundary(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, ')' | ']' | '}' | '"' | '\'' | '>' | '<' | ',' | ';')
}

/// Strips sensitive URL query parameter values (`t=`, `s=`, `p=`, `password=`, `token=`, `api_key=`, etc.)
/// before storing errors in `AppError` or emitting `tracing` diagnostics.
#[must_use]
pub fn redact_sensitive_url(raw: &str) -> String {
    if !raw.contains('=') {
        return raw.to_owned();
    }

    let mut out = String::with_capacity(raw.len());
    let mut i = 0_usize;
    let len = raw.len();

    while i < len {
        let Some(rest) = raw.get(i..) else {
            break;
        };
        let Some(ch) = rest.chars().next() else {
            break;
        };

        if ch == '?' || ch == '&' {
            out.push(ch);
            i += ch.len_utf8();

            let query_start = i;
            let mut query_end = query_start;
            while query_end < len {
                let Some(qrest) = raw.get(query_end..) else {
                    break;
                };
                let Some(qch) = qrest.chars().next() else {
                    break;
                };
                if is_query_boundary(qch) {
                    break;
                }
                query_end += qch.len_utf8();
            }

            if let Some(query_slice) = raw.get(query_start..query_end) {
                let mut first = true;
                for segment in query_slice.split('&') {
                    if !first {
                        out.push('&');
                    }
                    first = false;
                    if let Some((key, _val)) = segment.split_once('=') {
                        let lower_key = key.to_ascii_lowercase();
                        if QUERY_SENSITIVE_KEYS.contains(&lower_key.as_str()) {
                            out.push_str(key);
                            out.push_str("=[REDACTED]");
                        } else {
                            out.push_str(segment);
                        }
                    } else {
                        out.push_str(segment);
                    }
                }
            }
            i = query_end;
            continue;
        }

        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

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
    /// Constructs a new serializable application error with sensitive URL query parameters redacted.
    #[must_use]
    pub fn new(code: impl Into<String>, message: impl Into<String>, recoverable: bool) -> Self {
        let raw_msg: String = message.into();
        Self {
            code: code.into(),
            message: redact_sensitive_url(&raw_msg),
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
