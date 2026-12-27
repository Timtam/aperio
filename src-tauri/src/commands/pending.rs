//! The list of the pending changes (`DESIGN-write-operations.md` §9.4.7). The
//! rules and the texts of what is refused are the core's; these only hand them
//! on. That the list changed arrives as the `pending-changes` event. All of them
//! are `async`, which takes them off the thread the window lives on: the store may
//! be written just then.

use std::sync::Arc;

use host_core::operations::{Left, Operations, PendingChange, PendingChanges, PendingNews};
use tauri::State;

use super::CommandResult;

/// What waits, what needs you, and what is over of late.
#[tauri::command]
pub async fn pending_changes(
    operations: State<'_, Arc<Operations>>,
) -> CommandResult<PendingChanges> {
    Ok(operations.list()?)
}

/// Send a change now, whatever holds it. The change as it stands then; `None`
/// where it is not there any more.
#[tauri::command]
pub async fn retry_pending_change(
    operations: State<'_, Arc<Operations>>,
    id: String,
) -> CommandResult<Option<PendingChange>> {
    Ok(operations.retry(&id).await?)
}

/// Drop a change. `false` where it is on its way or not there any more.
#[tauri::command]
pub async fn discard_pending_change(
    operations: State<'_, Arc<Operations>>,
    id: String,
) -> CommandResult<bool> {
    Ok(operations.discard(&id)?)
}

/// Decide about a change that needs you: yours, or what the provider has.
#[tauri::command]
pub async fn decide_pending_change(
    operations: State<'_, Arc<Operations>>,
    id: String,
    keep_mine: bool,
) -> CommandResult<bool> {
    Ok(operations.decide(&id, keep_mine)?)
}

/// Stop sending the changes of an account, or go on.
#[tauri::command]
pub async fn pause_pending_changes(
    operations: State<'_, Arc<Operations>>,
    account_id: String,
    paused: bool,
) -> CommandResult<()> {
    Ok(operations.pause(&account_id, paused)?)
}

/// What is over, or needs you, since this was last asked: each change once.
#[tauri::command]
pub async fn pending_news(
    operations: State<'_, Arc<Operations>>,
) -> CommandResult<Vec<PendingNews>> {
    Ok(operations.news()?)
}

/// What is left of the changes: what the notification counts that says so while
/// Aperio is not in front.
#[tauri::command]
pub async fn pending_left(operations: State<'_, Arc<Operations>>) -> CommandResult<Left> {
    Ok(operations.left()?)
}
