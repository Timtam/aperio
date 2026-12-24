//! Full-text search command.

use adapter_local::{SearchFilters, SearchResults};
use tauri::AppHandle;

use super::reads::read_host;
use super::CommandResult;

/// Events and tasks of every account that match a query
/// (`host_core::reads::ReadHost::search`, the phone's `search_json`).
#[tauri::command]
pub async fn search(
    app: AppHandle,
    query: String,
    filters: Option<SearchFilters>,
) -> CommandResult<SearchResults> {
    Ok(read_host(&app).search(&query, &filters.unwrap_or_default())?)
}
