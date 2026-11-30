//! Core domain types, errors, and provider/OS abstraction boundaries for `twilit-music`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Typed error baseline for core domain operations.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CoreError {
    /// Invalid core state or configuration was supplied.
    #[error("invalid core state: {0}")]
    InvalidState(String),
}

/// Minimal health-check DTO returned across headless CLI and Tauri IPC boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthStatus {
    /// Canonical application identifier.
    pub app: String,
    /// Workspace core semantic version.
    pub core_version: String,
    /// Health indicator (`"ok"` when operational).
    pub status: String,
}

impl HealthStatus {
    /// Builds the baseline healthy status snapshot for the workspace core.
    #[must_use]
    pub fn healthy() -> Self {
        Self {
            app: "twilit-music".to_owned(),
            core_version: env!("CARGO_PKG_VERSION").to_owned(),
            status: "ok".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CoreError, HealthStatus};

    #[test]
    fn healthy_status_reports_expected_metadata() {
        let health = HealthStatus::healthy();
        assert_eq!(health.app, "twilit-music");
        assert_eq!(health.status, "ok");
        assert!(!health.core_version.is_empty());
    }

    #[test]
    fn core_error_formats_human_readable_message() {
        let err = CoreError::InvalidState("empty root".to_owned());
        assert_eq!(err.to_string(), "invalid core state: empty root");
    }
}
