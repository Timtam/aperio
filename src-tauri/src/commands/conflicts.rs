//! Conflict-resolution Tauri commands (DESIGN.md §19.3, Phase Sh).
//!
//! Three verbs:
//!
//!   - `list_sync_conflicts()` — pending conflicts for the
//!     Conflicts dialog. Read-only.
//!   - `get_sync_conflicts_count()` — fast badge counter for the
//!     status bar (no row payload).
//!   - `resolve_sync_conflict(id, choice)` — applies the user's
//!     decision. `KeepLocal` is a no-op data-wise; `TakeRemote`
//!     writes the remote value into the row + emits an updated
//!     event so other devices converge.
//!
//! After every resolution the command emits a
//! `sync-conflicts-changed` Tauri event so the frontend can
//! re-fetch the list without polling.

use std::sync::Arc;

use adapter_local::LocalAdapter;
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Runtime, State};

use super::{CommandError, CommandResult};
use crate::conflicts::{ConflictRecord, ConflictsError, ConflictsRepo, ResolutionChoice};
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;

/// Mapping of [`ConflictsError`] → frontend error envelope.
impl From<ConflictsError> for CommandError {
    fn from(err: ConflictsError) -> Self {
        cal_core::Error::from(err).into()
    }
}

/// Read every unresolved conflict for the dialog.
#[tauri::command]
pub async fn list_sync_conflicts(db: State<'_, DbHandle>) -> CommandResult<Vec<ConflictRecord>> {
    let shared = db.shared();
    let repo = ConflictsRepo::new(&shared);
    // Self-heal before listing so a pre-fix spurious conflict (recurrence
    // serialization drift, a metadata field) never reaches the dialog.
    repo.prune_stale()?;
    Ok(repo.list_unresolved()?)
}

/// Pending count for the status badge. Cheap (single COUNT(*)
/// query) so the indicator can poll on a short cadence without
/// pulling the full list.
#[tauri::command]
pub async fn get_sync_conflicts_count(db: State<'_, DbHandle>) -> CommandResult<usize> {
    let shared = db.shared();
    let repo = ConflictsRepo::new(&shared);
    // Self-heal so the badge doesn't count a phantom the newer build no longer
    // considers a conflict (mirrors list_sync_conflicts + the mobile FFI host).
    repo.prune_stale()?;
    Ok(repo.unresolved_count()?)
}

/// Request body for [`resolve_sync_conflict`]. The frontend dialog
/// picks one of the two choices on a button click; the
/// `Deserialize` boundary is what validates that a stray choice
/// string doesn't slip through.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionRequest {
    KeepLocal,
    TakeRemote,
}

impl From<ResolutionRequest> for ResolutionChoice {
    fn from(r: ResolutionRequest) -> Self {
        match r {
            ResolutionRequest::KeepLocal => ResolutionChoice::KeepLocal,
            ResolutionRequest::TakeRemote => ResolutionChoice::TakeRemote,
        }
    }
}

/// Apply the user's resolution and broadcast a refresh.
///
#[tauri::command]
pub async fn resolve_sync_conflict<R: Runtime>(
    app: AppHandle<R>,
    db: State<'_, DbHandle>,
    adapter: State<'_, LocalAdapter>,
    event_log: State<'_, Arc<EventLogWriter>>,
    id: i64,
    choice: ResolutionRequest,
) -> CommandResult<()> {
    let shared = db.shared();
    let repo = ConflictsRepo::new(&shared);
    repo.resolve(id, choice.into(), &adapter, &event_log)?;

    // Tell the frontend the list moved so the dialog can refresh
    // without polling. Payload is intentionally empty — listeners
    // re-query via `list_sync_conflicts`.
    let _ = app.emit("sync-conflicts-changed", ());
    Ok(())
}
