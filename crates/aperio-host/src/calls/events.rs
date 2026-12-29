//! Calendars, their events, and what belongs to an event: its answer, its
//! meeting, its group and its private reminders.

use cal_core::question::Step;
use cal_core::{
    device_zone, AttendeeStatus, CalendarWindow, ColorLabelId, DateRange, Event, EventGroup,
    EventLocalReminders, EventsInView, FileImport, Reminder, SuggestionDecline,
};
use chrono::{DateTime, Utc};
use host_core::cache::{series_rows, SeriesRows};
use host_core::event_groups::{EventGroupsRepo, NewMember, Removal};
use host_core::event_meetings::{
    AdoptMeetingRequest, AttachMeetingRequest, AttachedMeeting, EventMeetingInspection,
    MeetingEvent,
};
use host_core::event_reminders::EventRemindersRepo;
use host_core::event_removal::{EventRemoval, EventRemoved};
use host_core::event_save::{
    self, Answered, Detach, EventCreate, EventSave, SeriesSplit, SeriesSplitOutcome,
};
use host_core::file_import::{import_base64, import_file, import_formats, ImportFormat};
use host_core::free_busy::{availability, Availability};
use host_core::meeting_groups::groups_in_view;
use host_core::meetings::EventMeeting;
use host_core::series_read::{KeptSeries, WholeSeries};
use host_core::user_prefs::UserPrefsRepo;
use host_core::wire::CalendarRow;
use plugin_core::FALLBACK_LANG;
use serde::{Deserialize, Serialize};

use crate::call::host_calls;
use crate::{Host, HostError, HostResult};

host_calls! { EventCalls, host;
    /// Every calendar with its account and what can be done in it, those with
    /// the birthdays of your contacts included. Asked before any event is. An
    /// address book its provider has no name for is named in `lang`.
    Read list_calendars(lang: Option<String>) -> Vec<CalendarRow> =
        host.reads()
            .calendars(&host.plugin_manager, lang.as_deref().unwrap_or(FALLBACK_LANG))
            .await;
    /// Create a calendar on this device.
    Send create_calendar(name: String, color_label: Option<String>) -> CalendarRow =
        host.containers()
            .create_calendar(&name, color_label.map(ColorLabelId))
            .map(CalendarRow::local);
    /// Delete a calendar of this device, and its events with it.
    Send delete_calendar(id: String) -> () = host.containers().delete_calendar(&id);

    /// What the calendars show between two moments, day by day on the clock of
    /// `device`: series laid out, the copies of an appointment in one row, a
    /// meeting left out where its appointment stands. Every view is drawn from
    /// it. Without the cancelled events where they are not to be shown.
    Read calendar_window(
        calendar_ids: Vec<String>,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        device: Option<String>,
    ) -> CalendarWindow =
        host.calendar_window(&calendar_ids, DateRange::new(start, end), device.as_deref()).await;
    /// The events of one calendar in a range. A series comes once, with its
    /// rule; the view works out its days. Without the cancelled ones where they
    /// are not to be shown, unless they are asked for.
    Read get_events(
        calendar_id: String,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        with_cancelled: Option<bool>,
    ) -> Vec<Event> =
        host.events(&calendar_id, DateRange::new(start, end), with_cancelled).await;
    /// What is known of the changed occurrences of a series, whatever their
    /// dates and cancelled ones too, and how far that reaches (decisions 135
    /// and 139).
    Read get_series_rows(calendar_id: String, series_id: String) -> SeriesRows =
        series_rows(&host.registry, &host.cache, &calendar_id, &series_id);
    /// A series with every changed occurrence, for writing it anew: copied, or
    /// moved to the calendar `moves_to`. `live` asks the provider even where the
    /// cache is whole, for a move, whose original goes. An error where not every
    /// occurrence can be vouched for.
    Lookup get_whole_series(event: Event, live: bool, moves_to: Option<String>) -> WholeSeries =
        host.reads().whole_series(event, live, moves_to.as_deref()).await;
    /// One event by its id, or by one it had before a save.
    Read get_event_by_id(id: String, calendar_id: Option<String>) -> Option<Event> =
        host.reads().event(&id, calendar_id.as_deref());

    Send create_event(request: EventCreate) -> Event =
        event_save::create_event(&host.event_writes(), request).await;
    /// Save an event, into another calendar too: `previous_calendar_id` is the
    /// one it was opened from. `before` is the event as the editor opened it.
    /// `changed_occurrences` and `kept` come with a series that moves, from
    /// `get_whole_series`. The event says so where the save waits.
    Send update_event(
        event: Event,
        previous_calendar_id: Option<String>,
        before: Option<Event>,
        changed_occurrences: Option<Vec<Event>>,
        kept: Option<KeptSeries>,
    ) -> Event =
        event_save::update_event(&host.event_writes(), EventSave {
            event,
            previous_calendar_id,
            before,
            changed_occurrences: changed_occurrences.unwrap_or_default(),
            may_wait: true,
            kept,
        })
        .await;
    /// Delete an event as the user does it: what comes back is the next question,
    /// or what became of it. Nothing is written before the last answer; start it
    /// anew with one answer more each time.
    Send remove_event(removal: EventRemoval) -> Step<EventRemoved> =
        Ok::<_, HostError>(host.meetings().remove(&removal).await);
    /// One occurrence of a series becomes an event of its own.
    /// `original_left_in` says where its slot is still in the series.
    Send detach_occurrence(detach: Detach) -> Event =
        event_save::detach_occurrence(&host.event_writes(), detach).await;
    /// "This and all following": the series ends ahead of an occurrence, and a
    /// new one goes on from there.
    Send split_series(split: SeriesSplit) -> SeriesSplitOutcome =
        event_save::split_series(&host.event_writes(), split).await;
    /// Give an event of a provider a colour on this device, or take it away.
    Write set_event_color(
        event_id: String,
        calendar_id: String,
        color_label_id: Option<String>,
    ) -> () =
        host_core::calendar_facts::give_colour(
            &host.registry,
            &host.cache,
            &host.db.shared(),
            &event_id,
            &calendar_id,
            color_label_id.as_deref(),
        );

    /// Answer an invitation, or one occurrence of it; its organizer is told.
    /// `seen` is what was before you: the event, or the occurrence you opened.
    Send respond_to_event(
        calendar_id: String,
        event_id: String,
        status: AttendeeStatus,
        seen: Option<Event>,
    ) -> Answered =
        event_save::answer_event(
            &host.event_writes(),
            &event_id,
            &calendar_id,
            status,
            seen.as_ref(),
        )
        .await;
    /// Whether these guests are free, as the account of the calendar knows it. An error
    /// where it cannot be known, so that nobody reads that as "free" (decision 270).
    Slow check_availability(
        calendar_id: String,
        attendees: Vec<String>,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Availability =
        host.availability(&calendar_id, &attendees, DateRange::new(start, end)).await;

    /// Make a meeting for an event and write its link into it.
    Slow attach_meeting(request: AttachMeetingRequest) -> AttachedMeeting =
        host.meetings().attach(request).await;
    /// Delete an event's own meeting and take its link out. The event and its
    /// copies as saved; empty where it has no meeting of its own.
    Slow detach_meeting(request: MeetingEvent) -> Vec<Event> =
        host.meetings().detach(request).await;
    /// Everything known about the meeting of an event.
    Slow inspect_event_meeting(request: MeetingEvent) -> EventMeetingInspection =
        host.meetings().inspect(request).await;
    /// Make a meeting that was not created here the event's own, so that it can
    /// be deleted here.
    Write adopt_meeting(request: AdoptMeetingRequest) -> EventMeeting =
        host.meetings().adopt(request);

    /// Say that these events mean the same appointment. `event_group_conflict`
    /// where two of them are grouped with others already.
    Write group_events(members: Vec<GroupedEvent>) -> EventGroup =
        host.event_links()
            .group(&members.into_iter().map(NewMember::from).collect::<Vec<_>>());
    /// Take an event out of its group, and answer the group as it then stands;
    /// `null` where there is none left. `bookkeeping` where nobody asked for it,
    /// as for an event that is gone.
    Write ungroup_event(
        calendar_id: String,
        event_id: String,
        bookkeeping: Option<bool>,
    ) -> Option<EventGroup> =
        host.event_links().ungroup(&calendar_id, &event_id, removal(bookkeeping));
    /// Dissolve a group. Its events stay as they are.
    Write dissolve_event_group(group_id: String) -> () = host.event_links().dissolve(&group_id);
    /// Say that two events are NOT the same appointment: it is not offered again.
    Write decline_group_suggestion(first: EventRef, second: EventRef) -> () =
        host.event_links().decline_suggestion(first.pair(), second.pair());
    Read group_suggestion_declines() -> Vec<SuggestionDecline> =
        EventGroupsRepo::new(&host.db.shared()).declined_suggestions();
    /// The groups any of these events is in, each with all its members.
    Read event_groups_for_events(events: Vec<EventRef>) -> Vec<EventGroup> =
        EventGroupsRepo::new(&host.db.shared()).groups_for_events(
            &events.into_iter().map(|e| (e.calendar_id, e.event_id)).collect::<Vec<_>>(),
        );

    /// The reminders Aperio keeps to itself, one entry per event that has some.
    Read list_event_local_reminders() -> Vec<EventLocalReminders> =
        EventRemindersRepo::new(&host.db.shared()).list().map_err(HostError::internal);
    /// Set the reminders of an event that its provider is not told of. `title`
    /// and `starts_at` are the event's as it is now, to find it again by.
    Write set_event_local_reminders(
        calendar_id: String,
        event_id: String,
        reminders: Vec<Reminder>,
        title: String,
        starts_at: String,
    ) -> EventLocalReminders =
        host.event_links()
            .set_reminders(&calendar_id, &event_id, &reminders, &title, &starts_at)
            .inspect(|_| host.notice.reminders_changed())
            .map_err(HostError::internal);

    /// The files this build can import, named in `lang`.
    Short file_import_formats(lang: String) -> Vec<ImportFormat> =
        Ok::<_, HostError>(import_formats(&host.plugin_manager, &lang));
    /// What is in the file at `path`. Nothing is written.
    Short read_import_file(path: String) -> FileImport =
        import_file(&host.plugin_manager, std::path::Path::new(&path)).await;
    /// Read a file whose bytes came without a path, as one dropped on a window
    /// does. `content` is Base64.
    Short read_import_content(file_name: String, content: String) -> FileImport =
        import_base64(&host.plugin_manager, &file_name, &content).await;
}

/// One event by its calendar and its id.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventRef {
    pub calendar_id: String,
    pub event_id: String,
}

impl EventRef {
    fn pair(&self) -> (&str, &str) {
        (&self.calendar_id, &self.event_id)
    }
}

/// An event that joins a group, and what it looks like as it does: to find it
/// again once its provider gave it another id.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GroupedEvent {
    pub calendar_id: String,
    pub event_id: String,
    pub title: String,
    pub starts_at: String,
}

impl From<GroupedEvent> for NewMember {
    fn from(member: GroupedEvent) -> Self {
        Self {
            calendar_id: member.calendar_id,
            event_id: member.event_id,
            title: member.title,
            starts_at: member.starts_at,
        }
    }
}

fn removal(bookkeeping: Option<bool>) -> Removal {
    if bookkeeping.unwrap_or(false) {
        Removal::Bookkeeping
    } else {
        Removal::ByUser
    }
}

/// Whether cancelled events are shown. They are, as in Outlook, until somebody
/// switched it off; the setting travels between the devices.
const PREF_SHOW_CANCELLED: &str = "view.showCancelledEvents";

impl Host {
    async fn calendar_window(
        &self,
        calendar_ids: &[String],
        range: DateRange,
        device: Option<&str>,
    ) -> HostResult<CalendarWindow> {
        let view = self.events_in_view(calendar_ids, range, device).await?;
        Ok(self.with_groups(view))
    }

    /// One calendar that cannot be read does not keep the others from being
    /// shown. An error where none of them can.
    pub(super) async fn events_in_view(
        &self,
        calendar_ids: &[String],
        range: DateRange,
        device: Option<&str>,
    ) -> HostResult<EventsInView> {
        let mut events = Vec::new();
        let mut failed = None;
        let mut read = false;
        for id in calendar_ids {
            match self.events(id, range, None).await {
                Ok(found) => {
                    events.extend(found);
                    read = true;
                }
                Err(err) => {
                    tracing::warn!(calendar_id = %id, %err, "a calendar is left out of the view");
                    failed = Some(err);
                }
            }
        }
        if let Some(err) = failed.filter(|_| !read) {
            return Err(err);
        }
        let device = device_zone(device);
        Ok(EventsInView::of(events, device, range.start, range.end))
    }

    pub(super) fn with_groups(&self, view: EventsInView) -> CalendarWindow {
        let groups = groups_in_view(&self.db, &self.writer, &view);
        view.with_groups(groups)
    }

    async fn events(
        &self,
        calendar_id: &str,
        range: DateRange,
        with_cancelled: Option<bool>,
    ) -> HostResult<Vec<Event>> {
        let mut events = self.reads().events(calendar_id, range).await?;
        if with_cancelled.unwrap_or(false) {
            return Ok(events);
        }
        let shared = self.db.shared();
        let shown = UserPrefsRepo::new(&shared).get(PREF_SHOW_CANCELLED);
        if matches!(shown, Ok(Some(value)) if value == "false") {
            // A cancelled `{series}::rid::{slot}` row stays: it is a deleted
            // OCCURRENCE, which Google keeps that way. The view hides its slot
            // by it, and a split plans with it (decision 125).
            events.retain(|e| !e.cancelled || e.id.contains(cal_core::OVERRIDE_ID_MARKER));
        }
        Ok(events)
    }

    async fn availability(
        &self,
        calendar_id: &str,
        attendees: &[String],
        range: DateRange,
    ) -> HostResult<Availability> {
        let account = self.route(calendar_id)?;
        Ok(availability(account.as_deref(), attendees, range).await?)
    }
}
