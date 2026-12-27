//! Calendar and event commands.

use adapter_local::LocalAdapter;
use cal_core::{AttendeeStatus, DateRange, Event, FreeBusy};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::sync::Arc;
use sync_core::{EventPayload, IdPayload, SyncEvent};
use tauri::{AppHandle, Manager, State};

use crate::cache::{own_address, CacheStore, Lookup, SeriesRows};

use host_core::builtin_adapters::local_reminder_capabilities;
use host_core::event_save::{
    self, Answered, Detach, EventCreate, EventSave, SeriesSplit, SeriesSplitOutcome,
};
use plugin_core::{PluginManager, RecurrenceCapabilities};

use super::reads::read_host;
use super::videoconference::meetings;
use super::writes::{event_links, event_writes};
use super::CommandResult;
use crate::event_log::EventLogWriter;
use host_core::operations::Operations;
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
    // The calendar's events went with it, and their meetings may be told.
    event_links(&app).forget_calendar(&id);
    app.state::<Arc<Operations>>().look_again();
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
    // The calendar it is read to be moved to.
    moves_to: Option<String>,
) -> CommandResult<WholeSeries> {
    let host = read_host(&app);
    Ok(host.whole_series(event, live, moves_to.as_deref()).await?)
}

/// Create an event: the one write path both hosts share
/// (`host_core::event_save::create_event`, the phone's `create_event_json`).
#[tauri::command]
pub async fn create_event(app: AppHandle, request: EventCreate) -> CommandResult<Event> {
    Ok(event_save::create_event(&event_writes(&app), request).await?)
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
    // Whether the series it moves came as Aperio last read it (`WholeSeries`).
    as_kept: Option<bool>,
) -> CommandResult<Event> {
    let save = EventSave {
        event,
        previous_calendar_id,
        before,
        changed_occurrences: changed_occurrences.unwrap_or_default(),
        may_wait: may_wait.unwrap_or(false),
        as_kept: as_kept.unwrap_or(false),
    };
    Ok(event_save::update_event(&event_writes(&app), save).await?)
}

/// Delete an event (`host_core::event_meetings::EventMeetings::delete_event`, the phone's
/// `delete_event`). `send_cancellations` is the organizer's choice to tell the
/// guests, off where the caller omits it, and so is `with_meeting`: the event's
/// meeting goes with it. The event as it is shown where the deletion waits for its
/// provider, which only one that `may_wait` does; `None` once it is gone.
#[tauri::command]
pub async fn delete_event(
    app: AppHandle,
    id: String,
    calendar_id: Option<String>,
    send_cancellations: Option<bool>,
    with_meeting: Option<bool>,
    may_wait: Option<bool>,
) -> CommandResult<Option<Event>> {
    let [tell, with_meeting, may_wait] =
        [send_cancellations, with_meeting, may_wait].map(|asked| asked.unwrap_or(false));
    let (calendar, meetings) = (calendar_id.as_deref(), meetings(&app));
    let shown = meetings.delete_event(&id, calendar, tell, with_meeting, may_wait);
    Ok(shown.await?)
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

/// Answer the invitation `event_id`, or one occurrence of a series of them, with `status`;
/// its organizer is told. `seen` is what you had before you: that event, or the occurrence
/// you opened (`host_core::event_save::answer_event`, the phone's
/// `respond_to_event_json`).
#[tauri::command]
pub async fn respond_to_event(
    app: AppHandle,
    calendar_id: String,
    event_id: String,
    status: AttendeeStatus,
    seen: Option<Event>,
) -> CommandResult<Answered> {
    let host = event_writes(&app);
    let answer = event_save::answer_event(&host, &event_id, &calendar_id, status, seen.as_ref());
    Ok(answer.await?)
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

/// "Delete only this occurrence" (`host_core::event_meetings::EventMeetings::skip_occurrence`,
/// the phone's `add_event_exdate_json`). Only the organizer's cancel-this-occurrence
/// choice passes `send_cancellations`; `with_meeting` and what comes back as for
/// [`delete_event`].
#[tauri::command]
pub async fn add_event_exdate(
    app: AppHandle,
    id: String,
    occurrence: DateTime<Utc>,
    calendar_id: String,
    send_cancellations: Option<bool>,
    with_meeting: Option<bool>,
    may_wait: Option<bool>,
) -> CommandResult<Option<Event>> {
    let [tell, with_meeting, may_wait] =
        [send_cancellations, with_meeting, may_wait].map(|asked| asked.unwrap_or(false));
    let (calendar, meetings) = (calendar_id.as_str(), meetings(&app));
    let shown = meetings.skip_occurrence(&id, occurrence, calendar, tell, with_meeting, may_wait);
    Ok(shown.await?)
}

/// One occurrence of a series becomes an event of its own
/// (`host_core::event_save::detach_occurrence`, the phone's `detach_occurrence_json`).
#[tauri::command]
pub async fn detach_occurrence(app: AppHandle, detach: Detach) -> CommandResult<Event> {
    Ok(event_save::detach_occurrence(&event_writes(&app), detach).await?)
}

/// "This and all following": a series ends ahead of an occurrence, and a new one goes on
/// from there (`host_core::event_save::split_series`, the phone's `split_series_json`).
#[tauri::command]
pub async fn split_series(app: AppHandle, split: SeriesSplit) -> CommandResult<SeriesSplitOutcome> {
    Ok(event_save::split_series(&event_writes(&app), split).await?)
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
    use cal_core::{CalendarFeature, NewEvent};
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
                    key: None,
                    resumes: None,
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
