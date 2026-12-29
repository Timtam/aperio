//! Settings → Protokolle, as far as only the desktop can do it: writing the log to
//! a file you choose, and saying where it lies. The rest is the host's.

use std::sync::Arc;

use tauri::State;

use super::{CommandError, CommandResult};
use crate::logging::{self, LogState};

/// Write the (optionally redacted) log bundle to a user-chosen path. The path
/// comes from the OS save dialog on the frontend, so writing it is the user's
/// explicit intent.
#[tauri::command]
pub fn export_logs(
    log_state: State<'_, Arc<LogState>>,
    dest_path: String,
    redact: Option<bool>,
) -> CommandResult<()> {
    let content = logging::collect(&log_state.logs_dir, redact.unwrap_or(true), None);
    std::fs::write(&dest_path, content).map_err(|err| CommandError::new("io", err.to_string()))
}

/// The on-disk logs directory, for display + "copy path".
#[tauri::command]
pub fn logs_dir_path(log_state: State<'_, Arc<LogState>>) -> String {
    log_state.logs_dir.display().to_string()
}
