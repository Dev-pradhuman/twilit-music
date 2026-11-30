//! Pluggable music providers crate for `twilit-music`.
//!
//! M1 scaffold only; `LocalProvider` lands in M4 and opt-in online providers in M6.

use twilit_core::{CoreError, HealthStatus};

/// Descriptor verifying the `twilit-providers` crate links cleanly against `twilit-core`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvidersSubsystemInfo {
    /// Subsystem name.
    pub name: &'static str,
    /// Core health snapshot at initialization time.
    pub core: HealthStatus,
}

/// Returns baseline providers subsystem metadata without opening network sockets.
pub fn subsystem_info() -> Result<ProvidersSubsystemInfo, CoreError> {
    Ok(ProvidersSubsystemInfo {
        name: "twilit-providers",
        core: HealthStatus::healthy(),
    })
}

#[cfg(test)]
mod tests {
    use super::subsystem_info;

    #[test]
    fn providers_subsystem_links_to_core() {
        let info = subsystem_info().expect("providers subsystem info should succeed");
        assert_eq!(info.name, "twilit-providers");
        assert_eq!(info.core.status, "ok");
    }
}
