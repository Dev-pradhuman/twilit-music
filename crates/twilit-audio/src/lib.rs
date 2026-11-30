//! Real-time audio engine crate for `twilit-music`.
//!
//! M1 scaffold only; decoding, resampling, DSP, and `cpal` playback land in M3.

use twilit_core::{CoreError, HealthStatus};

/// Descriptor verifying the `twilit-audio` crate links cleanly against `twilit-core`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSubsystemInfo {
    /// Subsystem name.
    pub name: &'static str,
    /// Core health snapshot at initialization time.
    pub core: HealthStatus,
}

/// Returns baseline subsystem metadata without opening audio devices.
pub fn subsystem_info() -> Result<AudioSubsystemInfo, CoreError> {
    Ok(AudioSubsystemInfo {
        name: "twilit-audio",
        core: HealthStatus::healthy(),
    })
}

#[cfg(test)]
mod tests {
    use super::subsystem_info;

    #[test]
    fn audio_subsystem_links_to_core() {
        let info = subsystem_info().expect("audio subsystem info should succeed");
        assert_eq!(info.name, "twilit-audio");
        assert_eq!(info.core.status, "ok");
    }
}
