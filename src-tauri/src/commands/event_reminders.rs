//! Reminders Aperio keeps for one event and tells no provider about
//! (migration `0043_event_local_reminders.sql`).
//!
//! A reminder normally rides ON the event, where the provider stores it and
//! every other client of the calendar rings too. These stay here: they fire in
//! Aperio, reach the user's other devices through Aperio's own sync, and reach
//! nobody else on a shared calendar.
//!
//! Like the event-group commands next door there is no account routing and no
//! LOCAL_ID guard: writing one changes no event, so every mutation is by
//! definition a local one and always emits a sync event
//! (`host_core::event_links`). Ids are the SERIES MASTER's, matching groups,
//! meetings and colour overrides.

use host_core::event_reminders::EventRemindersRepo;
use tauri::{AppHandle, State};

use super::writes::event_links;
use super::{CommandError, CommandResult};
use crate::db::DbHandle;
use crate::reminders::SchedulerHandle;

fn map_err(err: host_core::event_reminders::EventRemindersError) -> CommandError {
    CommandError {
        code: "internal",
        message: err.to_string(),
    }
}

/// Every private-reminder row. Small by nature — one per event the user gave a
/// private reminder — and the editor needs to know which events have one
/// before it can show them, so it reads the set rather than asking per event.
#[tauri::command]
pub async fn list_event_local_reminders(
    db: State<'_, DbHandle>,
) -> CommandResult<Vec<cal_core::EventLocalReminders>> {
    EventRemindersRepo::new(&db.shared())
        .list()
        .map_err(map_err)
}

/// Write one event's private reminders and tell the other devices
/// (`EventLinks::set_reminders`).
#[tauri::command]
pub async fn set_event_local_reminders(
    app: AppHandle,
    scheduler: State<'_, SchedulerHandle>,
    calendar_id: String,
    event_id: String,
    reminders: Vec<cal_core::Reminder>,
    title: String,
    starts_at: String,
) -> CommandResult<cal_core::EventLocalReminders> {
    let row = event_links(&app)
        .set_reminders(&calendar_id, &event_id, &reminders, &title, &starts_at)
        .map_err(map_err)?;
    // The scheduler answers external events from a cached snapshot, so without
    // this the reminder just set would not fire until the cache aged out.
    scheduler.invalidate_external_cache();
    scheduler.invalidate();
    Ok(row)
}
