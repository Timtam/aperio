//! Event-group commands (`DESIGN-event-groups.md`).
//!
//! A group is Aperio's statement that several events mean the same
//! appointment. It touches no provider: grouping two events changes neither of
//! them, and ungrouping leaves both exactly as they were. So there is no
//! account routing and no LOCAL_ID guard here — like colour labels, every
//! mutation is by definition a local one and always emits a sync event
//! (`host_core::event_links`).
//!
//! Ids are the SERIES MASTER's, matching meetings and colour overrides: a
//! recurring appointment is grouped as a series, not one row per occurrence.

use host_core::event_groups::{EventGroupsRepo, NewMember, Removal};
use serde::Deserialize;
use tauri::{AppHandle, State};

use super::writes::event_links;
use super::{CommandError, CommandResult};
use crate::db::DbHandle;

/// One event, as the frontend names it.
#[derive(Debug, Deserialize)]
pub struct EventRef {
    pub calendar_id: String,
    /// Series master id.
    pub event_id: String,
}

/// A member on the way in: the reference plus the signature it had when the
/// user grouped it, so it can be found again after the provider re-mints its
/// id.
#[derive(Debug, Deserialize)]
pub struct NewMemberRequest {
    pub calendar_id: String,
    pub event_id: String,
    pub title: String,
    pub starts_at: String,
}

fn map_group_err(err: host_core::event_groups::EventGroupsError) -> CommandError {
    use host_core::event_groups::EventGroupsError as E;
    // The two refusals are answers, not failures: the user has to be told
    // which one it was, so each keeps its own code rather than collapsing into
    // a generic "invalid input" the frontend cannot phrase.
    let (code, message) = match err {
        E::TooFewMembers => ("event_group_too_few", err.to_string()),
        E::ConflictingGroups => ("event_group_conflict", err.to_string()),
        E::Sqlite(err) => ("internal", err.to_string()),
        E::Vanished => ("internal", err.to_string()),
    };
    CommandError {
        code,
        message: message.to_string(),
    }
}

/// Declare that these events mean the same appointment
/// (`EventLinks::group`).
///
/// Joins an existing group when exactly one of the named events is already in
/// one — the natural "and this one too".
#[tauri::command]
pub async fn group_events(
    app: AppHandle,
    members: Vec<NewMemberRequest>,
) -> CommandResult<cal_core::EventGroup> {
    let members: Vec<NewMember> = members
        .into_iter()
        .map(|m| NewMember {
            calendar_id: m.calendar_id,
            event_id: m.event_id,
            title: m.title,
            starts_at: m.starts_at,
        })
        .collect();
    event_links(&app).group(&members).map_err(map_group_err)
}

/// Take one event out of its group, dissolving the group if that leaves fewer
/// than two members. `bookkeeping` says this is NOT the user taking something
/// out (`EventLinks::ungroup`).
#[tauri::command]
pub async fn ungroup_event(
    app: AppHandle,
    calendar_id: String,
    event_id: String,
    bookkeeping: Option<bool>,
) -> CommandResult<Option<cal_core::EventGroup>> {
    let removal = match bookkeeping {
        Some(true) => Removal::Bookkeeping,
        _ => Removal::ByUser,
    };
    event_links(&app)
        .ungroup(&calendar_id, &event_id, removal)
        .map_err(map_group_err)
}

/// Dissolve a whole group. The events themselves are untouched.
#[tauri::command]
pub async fn dissolve_event_group(app: AppHandle, group_id: String) -> CommandResult<()> {
    event_links(&app).dissolve(&group_id).map_err(map_group_err)
}

/// Every group any of these events belongs to — whole, including members
/// outside the rendered range.
#[tauri::command]
pub async fn event_groups_for_events(
    db: State<'_, DbHandle>,
    events: Vec<EventRef>,
) -> CommandResult<Vec<cal_core::EventGroup>> {
    let shared = db.shared();
    let refs: Vec<(String, String)> = events
        .into_iter()
        .map(|e| (e.calendar_id, e.event_id))
        .collect();
    EventGroupsRepo::new(&shared)
        .groups_for_events(&refs)
        .map_err(map_group_err)
}

/// Record that two events are NOT the same appointment, so Aperio stops
/// offering to group them.
#[tauri::command]
pub async fn decline_group_suggestion(
    app: AppHandle,
    first: EventRef,
    second: EventRef,
) -> CommandResult<()> {
    event_links(&app)
        .decline_suggestion(
            (&first.calendar_id, &first.event_id),
            (&second.calendar_id, &second.event_id),
        )
        .map_err(map_group_err)
}

/// Every pair the user has said is not one appointment.
#[tauri::command]
pub async fn group_suggestion_declines(
    db: State<'_, DbHandle>,
) -> CommandResult<Vec<cal_core::SuggestionDecline>> {
    let shared = db.shared();
    EventGroupsRepo::new(&shared)
        .declined_suggestions()
        .map_err(map_group_err)
}
