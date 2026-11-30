//! Local library indexing, SQLite WAL + FTS5 persistence, and artwork cache crate.
//!
//! M1 scaffold only; schema migrations, `lofty` scanning, and FTS5 queries land in M2/M4.

use twilit_core::{CoreError, HealthStatus};

/// Descriptor verifying the `twilit-library` crate links cleanly against `twilit-core`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySubsystemInfo {
    /// Subsystem name.
    pub name: &'static str,
    /// Core health snapshot at initialization time.
    pub core: HealthStatus,
}

/// Returns baseline library subsystem metadata without opening databases or directories.
pub fn subsystem_info() -> Result<LibrarySubsystemInfo, CoreError> {
    Ok(LibrarySubsystemInfo {
        name: "twilit-library",
        core: HealthStatus::healthy(),
    })
}

#[cfg(test)]
mod tests {
    use super::subsystem_info;

    #[test]
    fn library_subsystem_links_to_core() {
        let info = subsystem_info().expect("library subsystem info should succeed");
        assert_eq!(info.name, "twilit-library");
        assert_eq!(info.core.status, "ok");
    }
}
