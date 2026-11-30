//! Headless smoke-test CLI for `twilit-music`.

use std::process::ExitCode;
use twilit_core::HealthStatus;

/// Formats a concise one-line status report for terminal output.
#[must_use]
fn format_status_line(health: &HealthStatus) -> String {
    format!(
        "{} core v{} status: {}",
        health.app, health.core_version, health.status
    )
}

fn main() -> ExitCode {
    let health = HealthStatus::healthy();
    println!("{}", format_status_line(&health));
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::format_status_line;
    use twilit_core::HealthStatus;

    #[test]
    fn formats_cli_status_line() {
        let line = format_status_line(&HealthStatus::healthy());
        assert!(line.contains("twilit-music"));
        assert!(line.contains("status: ok"));
    }
}
