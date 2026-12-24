//! Calendar and event commands.

use adapter_local::LocalAdapter;
use cal_core::{AttendeeStatus, CalendarFeature, DateRange, Event, FreeBusy, NewEvent};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::sync::Arc;
use sync_core::{EventPayload, IdPayload, SyncEvent};
use tauri::{AppHandle, State};

use crate::cache::{own_address, CacheStore, Lookup, SeriesRows, SyncScope};

use host_core::builtin_adapters::{local_reminder_capabilities, takes_changed_occurrences};
use host_core::calendar_facts;
use host_core::event_save::{self, EventSave};
use plugin_core::{PluginManager, RecurrenceCapabilities};

use super::reads::read_host;
use super::writes::{event_links, event_writes};
use super::{CommandError, CommandResult};
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;
use host_core::series_read::WholeSeries;
// The row shape is declared once, in host-core, so the desktop and the mobile
// bridge cannot answer with different fields — see `host_core::wire`.
use host_core::wire::CalendarRow;

use crate::registry::{AdapterRegistry, LOCAL_ID};
use crate::reminders::SchedulerHandle;

/// Frontend-supplied payload for creating a local calendar.
#[derive(Debug, Deserialize)]
pub struct CreateCalendarRequest {
    pub name: String,
    /// Bind the new calendar's color to this color-label id (or `None`
    /// for no color). The rendered hex resolves from the label live.
    #[serde(default)]
    pub color_label: Option<String>,
}

/// Every calendar with its account and what it keeps
/// (`host_core::reads::ReadHost::calendars`, the phone's `list_calendars_json`).
#[tauri::command]
pub async fn list_calendars(
    app: AppHandle,
    plugin_manager: State<'_, Arc<PluginManager>>,
) -> CommandResult<Vec<CalendarRow>> {
    Ok(read_host(&app).calendars(&plugin_manager).await?)
}

#[tauri::command]
pub async fn create_calendar(
    adapter: State<'_, LocalAdapter>,
    event_log: State<'_, Arc<EventLogWriter>>,
    request: CreateCalendarRequest,
) -> CommandResult<CalendarRow> {
    let color_label = request.color_label.map(cal_core::ColorLabelId);
    let cal = adapter.create_calendar(&request.name, None, color_label, None)?;
    // Local creates always belong to the implicit local account.
    // Mint a CalendarCreated event so other devices in the sync
    // mesh learn about the new container.
    if let Ok(fields) = serde_json::to_value(&cal) {
        event_log.append(SyncEvent::CalendarCreated(EventPayload {
            id: cal.id.clone(),
            fields,
        }));
    }
    // Local calendars live in the host's own SQLite store, which has no
    // recurrence restrictions — full RFC-5545 — and keeps any reminder.
    Ok(CalendarRow::new(
        cal,
        LOCAL_ID.to_string(),
        RecurrenceCapabilities::default(),
        local_reminder_capabilities(),
        false,
    ))
}

#[tauri::command]
pub async fn delete_calendar(
    app: AppHandle,
    adapter: State<'_, LocalAdapter>,
    event_log: State<'_, Arc<EventLogWriter>>,
    scheduler: State<'_, SchedulerHandle>,
    id: String,
) -> CommandResult<()> {
    adapter.delete_calendar(&id)?;
    // The worker sleeps until the next reminder it planned; one of this
    // calendar's would still ring. Wake it to plan again.
    scheduler.invalidate();
    event_log.append(SyncEvent::CalendarDeleted(IdPayload { id: id.clone() }));
    // The calendar's events went with it.
    event_links(&app).forget_calendar(&id);
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct EventRangeRequest {
    pub calendar_id: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

/// The events of one calendar in a range
/// (`host_core::reads::ReadHost::events`, the phone's `get_events_json`).
#[tauri::command]
pub async fn get_events(app: AppHandle, request: EventRangeRequest) -> CommandResult<Vec<Event>> {
    let range = DateRange::new(request.start, request.end);
    Ok(read_host(&app).events(&request.calendar_id, range).await?)
}

#[derive(Debug, Deserialize)]
pub struct SeriesRowsRequest {
    pub calendar_id: String,
    pub series_id: String,
}

/// The cached rows of one series besides its master, whatever their dates and
/// cancelled ones included, and how far the calendar's cache reaches
/// (decisions 135 and 139). What splitting a series needs to know which of its
/// occurrences were changed or deleted.
///
/// Unlike `get_events` it never warms, heals or hides cancelled rows: it only
/// looks at what the cache holds. The phone answers the same question through
/// `get_events_json` with a `series_id`; both go through
/// `host_core::cache::series_rows`.
#[tauri::command]
pub async fn get_series_rows(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    request: SeriesRowsRequest,
) -> CommandResult<SeriesRows> {
    Ok(crate::cache::series_rows(
        &registry,
        &cache,
        &request.calendar_id,
        &request.series_id,
    )?)
}

/// A series to be written anew — moved to another calendar, copied or
/// duplicated — with every changed occurrence
/// (`host_core::reads::ReadHost::whole_series`, the phone's
/// `whole_series_json`).
#[tauri::command]
pub async fn get_whole_series(
    app: AppHandle,
    event: Event,
    live: bool,
) -> CommandResult<WholeSeries> {
    Ok(read_host(&app).whole_series(event, live).await?)
}

#[derive(Debug, Deserialize)]
pub struct CreateEventRequest {
    pub calendar_id: String,
    #[serde(flatten)]
    pub event: NewEvent,
    /// True when the caller made no reminder choice at all (an untouched
    /// editor, a quick-add) — then a calendar set to "attach" writes its
    /// default reminders into the new appointment. Absent from older callers,
    /// which keeps their events exactly as they were.
    #[serde(default)]
    pub use_calendar_defaults: bool,
}

#[tauri::command]
pub async fn create_event(
    adapter: State<'_, LocalAdapter>,
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    scheduler: State<'_, SchedulerHandle>,
    event_log: State<'_, Arc<EventLogWriter>>,
    db: State<'_, DbHandle>,
    plugin_manager: State<'_, Arc<PluginManager>>,
    request: CreateEventRequest,
) -> CommandResult<Event> {
    let account = registry
        .account_for_calendar(&request.calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    let is_local = account == LOCAL_ID;
    let mut new_event = request.event;
    host_core::event_write::guard_changed_occurrences(
        new_event.recurrence.as_ref(),
        &new_event.changed_occurrences,
        || takes_changed_occurrences(&plugin_manager, &db.shared(), &account),
    )?;
    // The organizer is never an invitee, and only an event the account
    // organizes may notify (decisions 67a, 72a).
    host_core::event_write::guard_create(&mut new_event);
    calendar_facts::guard_invitations(
        &mut new_event,
        &adapter,
        &registry,
        &cache,
        &request.calendar_id,
    )?;
    calendar_facts::send_colour(
        &adapter,
        &registry,
        &cache,
        &request.calendar_id,
        new_event.color_label.as_ref(),
        &mut new_event.color_hex,
    )?;
    // A calendar whose default reminders are set to "attach" writes them into
    // a brand-new appointment the editor left without any — the caller says
    // whether the reminders were a choice or merely unset.
    host_core::reminders::apply_default_reminder_policy(
        &db.shared(),
        &request.calendar_id,
        &mut new_event,
        request.use_calendar_defaults,
    );
    let event = if is_local {
        adapter
            .create_event(&request.calendar_id, new_event)
            .await?
    } else {
        let Some(ext) = registry.calendar_adapter(&account) else {
            return Err(CommandError::from(
                host_core::registry::calendar_not_routable(&request.calendar_id),
            ));
        };
        let created = ext.create_event(&request.calendar_id, new_event).await;
        if created.is_err() {
            // A create that failed may still have written: a new series taken
            // back again, or one that may stand (decisions 203, 210). The next
            // read must show what the provider holds, and a refresh that read
            // it halfway must not land.
            let _ = cache.invalidate_after_create(&account, &request.calendar_id);
            scheduler.external_calendar_written(&request.calendar_id);
            scheduler.invalidate();
        }
        created?
    };
    // Only LOCAL events flow through the event log — external
    // adapters (Google, iCloud, EWS, Graph) handle their own
    // multi-device sync via the respective provider APIs, see
    // DESIGN.md §19.12. Pushing those through the event log too
    // would race against the provider's authoritative source.
    if is_local {
        if let Ok(fields) = serde_json::to_value(&event) {
            event_log.append(SyncEvent::EventCreated(EventPayload {
                id: event.id.clone(),
                fields,
            }));
        }
    } else {
        // A new row changes none the cache holds: what a refresh proved about
        // them stands (decision 106), or the truncate that follows a split's
        // create would write back every field it carries.
        let _ = cache.invalidate_after_create(&account, &request.calendar_id);
        // Its reminders ring from the next scan, not when the reminder cache
        // runs out.
        scheduler.external_calendar_written(&request.calendar_id);
    }
    scheduler.invalidate();
    Ok(event)
}

/// Save an edited event, a move to another calendar included: the one write
/// path both hosts share (`host_core::event_save::update_event`, the phone's
/// `update_event_json`).
#[tauri::command]
pub async fn update_event(
    app: AppHandle,
    event: Event,
    previous_calendar_id: Option<String>,
    // The event as the editor opened it; absent where the surface has just read
    // it.
    before: Option<Event>,
    // The changed occurrences of a series this save moves into a calendar
    // that takes them with it; absent for every other save.
    changed_occurrences: Option<Vec<Event>>,
    // Whether the surface can show a save that waits for its provider.
    may_wait: Option<bool>,
) -> CommandResult<Event> {
    let save = EventSave {
        event,
        previous_calendar_id,
        before,
        changed_occurrences: changed_occurrences.unwrap_or_default(),
        may_wait: may_wait.unwrap_or(false),
    };
    Ok(event_save::update_event(&event_writes(&app), save).await?)
}

/// Delete an event (`host_core::event_save::delete_event`, the phone's
/// `delete_event`). `send_cancellations` is the organizer's choice to tell the
/// guests, off where the caller omits it. The event as it is shown where the
/// deletion waits for its provider, which only one that `may_wait` does; `None`
/// once it is gone.
#[tauri::command]
pub async fn delete_event(
    app: AppHandle,
    id: String,
    calendar_id: Option<String>,
    send_cancellations: Option<bool>,
    may_wait: Option<bool>,
) -> CommandResult<Option<Event>> {
    let (host, tell) = (event_writes(&app), send_cancellations.unwrap_or(false));
    let (calendar, may_wait) = (calendar_id.as_deref(), may_wait.unwrap_or(false));
    Ok(event_save::delete_event(&host, &id, calendar, tell, may_wait).await?)
}

/// Frontend payload for a free/busy query: which calendar's account to ask
/// through, the attendee emails to look up, and the window.
#[derive(Debug, Deserialize)]
pub struct FreeBusyRequest {
    pub calendar_id: String,
    pub emails: Vec<String>,
    pub range_start: DateTime<Utc>,
    pub range_end: DateTime<Utc>,
}

/// Query attendee availability through the account that owns `calendar_id`.
/// Best-effort: local/iCal calendars and any failure other than a busy
/// provider degrade to an empty result, so the dialog never blocks on it. A
/// busy provider is an error (`host_core::free_busy`, decision 270): the
/// editor says the check could not be made, never "all free".
#[tauri::command]
pub async fn query_free_busy(
    registry: State<'_, Arc<AdapterRegistry>>,
    request: FreeBusyRequest,
) -> CommandResult<Vec<FreeBusy>> {
    let account = registry
        .account_for_calendar(&request.calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return Ok(Vec::new());
    }
    let ext = registry.calendar_adapter(&account);
    let range = DateRange::new(request.range_start, request.range_end);
    let refs: Vec<&str> = request.emails.iter().map(|s| s.as_str()).collect();
    // The rule once, in the core (decision 270): a busy provider is said.
    Ok(host_core::free_busy::query_free_busy(ext.as_deref(), &refs, range).await?)
}

/// The connected account's email for `calendar_id`, used by the RSVP
/// affordance to decide whether the user is an *attendee* (not the
/// organizer) of a meeting. Local/iCal calendars and any provider that
/// can't report an identity return `None`, which hides the RSVP buttons.
/// The calendar the user opened asks, held or not (G14); what it answers
/// is noted, and a lookup that fails answers what was noted
/// (`host_core::cache::own_address`).
#[tauri::command]
pub async fn calendar_current_user_email(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    calendar_id: String,
) -> CommandResult<Option<String>> {
    Ok(own_address_for(&registry, &cache, &calendar_id, Lookup::Asks).await)
}

/// The address of `calendar_id`'s account offered among the reply
/// addresses of an invitation sent as a file: a held account answers the
/// address noted last, and is asked only where none is known (Toni
/// 2026-12-21, stage 1b-1b-5a).
#[tauri::command]
pub async fn own_address_suggestion(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    calendar_id: String,
) -> CommandResult<Option<String>> {
    Ok(own_address_for(&registry, &cache, &calendar_id, Lookup::WaitsUnlessUnknown).await)
}

/// Your own address at `calendar_id`'s account; `None` for a local or
/// unroutable calendar and for a lookup that fails with nothing noted.
async fn own_address_for(
    registry: &AdapterRegistry,
    cache: &CacheStore,
    calendar_id: &str,
    lookup: Lookup,
) -> Option<String> {
    let account = registry
        .account_for_calendar(calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return None;
    }
    let ext = registry.calendar_adapter(&account)?;
    own_address(cache, ext.as_ref(), &account, lookup)
        .await
        .unwrap_or(None)
}

/// RSVP to an invitation: set the connected user's participation status
/// on `event_id`. When `send_response` is true the provider also emails
/// the reply to the organizer. Invalidates the calendar's event cache so
/// the next read reflects the new status. Local/iCal calendars and
/// unroutable accounts return a not-found error (the UI only offers RSVP
/// on scheduling-capable, non-organizer meetings). An id of the form
/// `{series}::rid::{slot}` answers that one occurrence alone, or is refused
/// (`host_core::rsvp::respond`).
#[tauri::command]
pub async fn respond_to_event(
    registry: State<'_, Arc<AdapterRegistry>>,
    cache: State<'_, Arc<CacheStore>>,
    scheduler: State<'_, SchedulerHandle>,
    calendar_id: String,
    event_id: String,
    status: AttendeeStatus,
    send_response: bool,
) -> CommandResult<()> {
    let account = registry
        .account_for_calendar(&calendar_id)
        .unwrap_or_else(|| LOCAL_ID.to_string());
    if account == LOCAL_ID {
        return Err(CommandError {
            code: "unsupported",
            message: "RSVP is only available on external calendar accounts".into(),
        });
    }
    let Some(ext) = registry.calendar_adapter(&account) else {
        return Err(CommandError::from(
            host_core::registry::calendar_not_routable(&calendar_id),
        ));
    };
    // One occurrence where the id names one, never widened to the series.
    let event = cal_core::ItemRef::new(&calendar_id, event_id);
    let responded = host_core::rsvp::respond(&*ext, &event, status, send_response).await;
    // A decline takes an Exchange meeting out of the calendar, and with it
    // its reminder. Failed or not (decision 277: an answer that was lost may
    // have landed), the next read and the next scan ask the provider.
    let _ = cache.invalidate(&account, SyncScope::Events, &calendar_id);
    scheduler.external_calendar_written(&calendar_id);
    scheduler.invalidate();
    responded?;
    Ok(())
}

/// One event by its id, or by one it had before a save
/// (`host_core::reads::ReadHost::event`, the phone's `get_event_by_id_json`).
#[tauri::command]
pub async fn get_event_by_id(
    app: AppHandle,
    id: String,
    calendar_id: Option<String>,
) -> CommandResult<Option<Event>> {
    Ok(read_host(&app).event(&id, calendar_id.as_deref())?)
}

/// What waits of an event or series arrives now, before the first of several writes that
/// build on one another (`host_core::event_save::settle_event`, the phone's
/// `settle_event`).
#[tauri::command]
pub async fn settle_event(
    app: AppHandle,
    id: String,
    calendar_id: String,
    opened: Option<Event>,
) -> CommandResult<()> {
    let host = event_writes(&app);
    Ok(event_save::settle_event(&host, &id, &calendar_id, opened).await?)
}

/// "Delete only this occurrence" (`host_core::event_save::skip_occurrence`, the
/// phone's `add_event_exdate_json`). Only the organizer's cancel-this-occurrence
/// choice passes `send_cancellations`.
#[tauri::command]
pub async fn add_event_exdate(
    app: AppHandle,
    id: String,
    occurrence: DateTime<Utc>,
    calendar_id: String,
    send_cancellations: Option<bool>,
    may_wait: Option<bool>,
) -> CommandResult<Option<Event>> {
    let (host, tell) = (event_writes(&app), send_cancellations.unwrap_or(false));
    let waits = may_wait.unwrap_or(false);
    let skipped = event_save::skip_occurrence(&host, &id, occurrence, &calendar_id, tell, waits);
    Ok(skipped.await?)
}

// ────────────────────────────────────────────────────────────────────────────
// Smoke test: round-trip a calendar + event through the command layer
// using an in-memory adapter. Mirrors what the frontend will do at startup.
// ────────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::CommandError;
    use adapter_local::LocalAdapter;
    use chrono::Duration;

    fn fresh_adapter() -> LocalAdapter {
        // Use the shared test schema so it tracks later migrations (e.g.
        // the container color-label columns from 0022) without each test
        // helper having to re-list every CREATE/ALTER.
        LocalAdapter::new(adapter_local::test_support::open_test_db())
    }

    #[tokio::test]
    async fn create_calendar_then_event() {
        let a = fresh_adapter();
        let cal = a.create_calendar("Work", None, None, None).unwrap();
        let now = Utc::now();
        let ev = a
            .create_event(
                &cal.id,
                NewEvent {
                    organized_elsewhere: false,
                    organizer: None,
                    title: "Standup".into(),
                    description: None,
                    location: None,
                    start: now,
                    end: now + Duration::minutes(15),
                    all_day: false,
                    recurrence: None,
                    tzid: None,
                    end_tzid: None,
                    color_label: None,
                    color_hex: None,
                    reminders: vec![],
                    sound: None,
                    attendees: vec![],
                    send_invitations: false,
                    uid_to_keep: None,
                    keeps_invitation: false,
                    invites_by_file: false,
                    changed_occurrences: Vec::new(),
                },
            )
            .await
            .unwrap();

        // The CommandError mapping must preserve the original error code.
        let err: CommandError = cal_core::Error::NotFound("x".into()).into();
        assert_eq!(err.code, "not_found");

        let cals = a.list_calendars().await.unwrap();
        assert_eq!(cals[0].id, cal.id);
        let evs = a
            .get_events(
                &cal.id,
                DateRange::new(now - Duration::minutes(1), now + Duration::hours(1)),
            )
            .await
            .unwrap();
        assert_eq!(evs[0].id, ev.id);
    }
}
