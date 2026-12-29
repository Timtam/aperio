//! Calendars, their events, and what belongs to an event: its answer, its
//! meeting, its group and its private reminders.

use cal_core::outcome::Outcome;
use cal_core::question::{Said, Step};
use cal_core::row_offers::ListedCalendar;
use cal_core::{
    device_zone, AttendeeStatus, CalendarWindow, DateRange, Event, EventLocalReminders,
    EventsInView, FileImport,
};
use chrono::{DateTime, Utc};
use host_core::event_actions::{add_event, colour_event, EventToAdd, EventToColour};
use host_core::event_anew::{EventBrought, EventToBring};
use host_core::event_carry::{ChangeCarried, ChangeToCarry};
use host_core::event_drop::EventToDrop;
use host_core::event_edit::{EventSaved, EventToSave};
use host_core::event_groups::EventGroupsRepo;
use host_core::event_meetings::{
    AdoptMeetingRequest, AttachMeetingRequest, AttachedMeeting, EventMeetingInspection,
    MeetingEvent,
};
use host_core::event_reminders::EventRemindersRepo;
use host_core::event_removal::{EventRemoval, EventRemoved};
use host_core::event_save::{self, Answered, EventCreate};
use host_core::file_import::{import_base64, import_file, import_formats, ImportFormat};
use host_core::free_busy::{availability, Availability};
use host_core::meeting_groups::groups_in_view;
use host_core::meetings::EventMeeting;
use host_core::user_prefs::settings;
use host_core::wire::CalendarRow;
use plugin_core::FALLBACK_LANG;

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

    /// What the calendars show between two moments, day by day on the clock of
    /// `device`: series laid out, the copies of an appointment in one row, a
    /// meeting left out where its appointment stands. Every view is drawn from
    /// it. Without the cancelled events where they are not to be shown. With the tasks of
    /// `list_ids` on the same days, their titles ordered in `language`.
    Read calendar_window(
        calendar_ids: Vec<String>,
        list_ids: Vec<String>,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        device: Option<String>,
        language: String,
    ) -> CalendarWindow = {
        let range = DateRange::new(start, end);
        let device = device.as_deref();
        let window = host.calendar_window(&calendar_ids, range, device).await?;
        match list_ids.is_empty() {
            true => Ok(window),
            false => {
                let tasks = host.tasks_in_view(&list_ids, range, device, &language).await;
                tasks.map(|tasks| window.with_tasks(tasks))
            }
        }
    };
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
    /// One event by its id, or by one it had before a save.
    Read get_event_by_id(id: String, calendar_id: Option<String>) -> Option<Event> =
        host.reads().event(&id, calendar_id.as_deref());

    Send create_event(request: EventCreate) -> Event =
        event_save::create_event(&host.event_writes(), request).await;
    /// Delete an event as the user does it: what comes back is the next question,
    /// or what became of it. Nothing is written before the last answer; start it
    /// anew with one answer more each time.
    Send remove_event(removal: EventRemoval) -> Step<EventRemoved> =
        Ok::<_, HostError>(host.meetings().remove(&removal).await);
    /// Create an event of a title, a day and a time, and say what became of it.
    Send add_event(event: EventToAdd) -> Outcome =
        Ok::<_, HostError>(add_event(&host.event_writes(), event).await);
    /// Move an event to another calendar, copy it there, or duplicate it beside itself: what
    /// comes back is the question before it, or what became of it.
    Send bring_event(event: EventToBring, said: Said) -> Step<EventBrought> =
        Ok::<_, HostError>(host.event_moves().bring(&event, &said).await);
    /// Save what an editor holds, a new event or a change of one: what comes back is the
    /// question before it, or what became of it.
    Send save_event(event: EventToSave, said: Said) -> Step<EventSaved> =
        Ok::<_, HostError>(host.event_moves().save(&event, &said).await);
    /// Let the other copies of an appointment follow a change of one of them: what comes
    /// back is the question before it, or what became of it, and what to go on with.
    Send carry_change(change: ChangeToCarry, said: Said) -> Step<ChangeCarried> =
        Ok::<_, HostError>(host.event_moves().carry(&change, &said).await);
    /// Let an event go on another day, or on a time of it: what comes back is the question
    /// before it, or what became of it.
    Send drop_event(event: EventToDrop, said: Said) -> Step<EventBrought> =
        Ok::<_, HostError>(host.event_moves().drop(&event, &said).await);
    /// Give an event another colour, wherever it is kept, or take it away.
    Send colour_event(colouring: EventToColour) -> Outcome =
        Ok::<_, HostError>(colour_event(&host.reads(), &host.event_writes(), colouring).await);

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

    /// The reminders Aperio keeps to itself, one entry per event that has some.
    Read list_event_local_reminders() -> Vec<EventLocalReminders> =
        EventRemindersRepo::new(&host.db.shared()).list().map_err(HostError::internal);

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

impl Host {
    async fn calendar_window(
        &self,
        calendar_ids: &[String],
        range: DateRange,
        device: Option<&str>,
    ) -> HostResult<CalendarWindow> {
        let view = self.events_in_view(calendar_ids, range, device).await?;
        let groups = groups_in_view(&self.db, &self.writer, &view);
        let declines = EventGroupsRepo::new(&self.db.shared()).declined_suggestions();
        if let Err(err) = &declines {
            tracing::warn!(%err, "nothing is offered to be grouped");
        }
        let window = view.with_groups(groups, declines.ok().as_deref());
        let reads = self.reads();
        let calendars = reads.calendars(&self.plugin_manager, FALLBACK_LANG).await;
        let calendars = calendars.unwrap_or_else(|err| {
            tracing::warn!(%err, "the rows offer what they would in any calendar");
            Vec::new()
        });
        Ok(
            window.with_offers(calendars.iter().map(|row| ListedCalendar {
                calendar: &row.inner,
                is_birthdays: row.birthdays.is_some(),
            })),
        )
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

    async fn events(
        &self,
        calendar_id: &str,
        range: DateRange,
        with_cancelled: Option<bool>,
    ) -> HostResult<Vec<Event>> {
        let mut events = self.reads().events(calendar_id, range).await?;
        let all = with_cancelled.unwrap_or(false);
        if !all && !settings(&self.db.shared()).show_cancelled_events {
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
