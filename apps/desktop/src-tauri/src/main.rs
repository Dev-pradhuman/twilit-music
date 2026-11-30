//! Tauri v2 desktop host for `twilit-music`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;
use twilit_core::HealthStatus;

/// Returns baseline core health metadata to the thin desktop UI over Tauri IPC.
#[tauri::command]
fn health_check() -> HealthStatus {
    HealthStatus::healthy()
}

fn run() -> Result<(), tauri::Error> {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![health_check])
        .build(tauri::generate_context!())?;
    app.run(|_, _| {});
    Ok(())
}

fn main() -> ExitCode {
    if let Err(err) = run() {
        eprintln!("failed to initialize twilit-desktop: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::health_check;

    #[test]
    fn health_check_command_reports_ok() {
        let status = health_check();
        assert_eq!(status.app, "twilit-music");
        assert_eq!(status.status, "ok");
    }
}
