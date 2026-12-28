//! The names and colours you give to calendars, task lists, address books and sections
//! (`host_core::containers`), and to external events.

use cal_core::ColorLabelId;
use std::sync::Arc;
use tauri::{AppHandle, State};

use super::writes::containers;
use super::{CommandError, CommandResult};
use crate::cache::CacheStore;
use crate::db::DbHandle;
use crate::overrides::{ContainerKind, OverridesError, OverridesRepo};
use crate::registry::AdapterRegistry;

#[tauri::command]
pub async fn clear_container_name_override(
    db: State<'_, DbHandle>,
    container_id: String,
    kind: ContainerKind,
) -> CommandResult<()> {
    let shared = db.shared();
    let repo = OverridesRepo::new(&shared);
    repo.clear(&container_id, kind)?;
    Ok(())
}

/// Give a calendar, a task list or an address book a colour, or take it away again
/// (DESIGN §6.5 / §8.2, `host_core::containers`).
#[tauri::command]
pub async fn set_container_color_label(
    app: AppHandle,
    container_id: String,
    kind: ContainerKind,
    color_label_id: Option<String>,
) -> CommandResult<()> {
    let colour = color_label_id.map(ColorLabelId);
    Ok(containers(&app).set_colour(&container_id, kind, colour)?)
}

/// [`set_container_color_label`] for a section of `list_id`.
#[tauri::command]
pub async fn set_section_color(
    app: AppHandle,
    section_id: String,
    list_id: String,
    color_label_id: Option<String>,
) -> CommandResult<()> {
    let colour = color_label_id.map(ColorLabelId);
    Ok(containers(&app).set_section_colour(&list_id, &section_id, colour)?)
}

/// Give an external event a colour on this device, or take it away again
/// (`host_core::calendar_facts::give_colour`, the phone's `set_event_color`).
/// Where the calendar stores colours itself the colour goes with the event,
/// through `update_event`, and nothing happens here.
#[tauri::command]
pub async fn set_event_color(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    db: State<'_, DbHandle>,
    event_id: String,
    calendar_id: String,
    color_label_id: Option<String>,
) -> CommandResult<()> {
    host_core::calendar_facts::give_colour(
        &registry,
        &cache,
        &db.shared(),
        &event_id,
        &calendar_id,
        color_label_id.as_deref(),
    )?;
    Ok(())
}

/// Unified rename entry point. Returns a small status object so the
/// frontend can show "renamed at source" vs. "saved locally only".
#[derive(Debug, serde::Serialize)]
pub struct RenameOutcome {
    /// Whether the new name reached the source server. False means
    /// the adapter declared `Unsupported` and we wrote a local
    /// override instead — the frontend can use this to nudge the
    /// user about read-only sources.
    pub synced_to_source: bool,
}

#[tauri::command]
pub async fn rename_container(
    app: AppHandle,
    container_id: String,
    kind: ContainerKind,
    name: String,
) -> CommandResult<RenameOutcome> {
    let renamed = containers(&app).rename(&container_id, kind, &name).await?;
    Ok(RenameOutcome {
        synced_to_source: renamed,
    })
}

impl From<OverridesError> for CommandError {
    fn from(err: OverridesError) -> Self {
        cal_core::Error::from(err).into()
    }
}
