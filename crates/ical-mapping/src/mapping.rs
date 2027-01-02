//! iCalendar ⇄ cal-core conversion.
//!
//! CalDAV servers return events as VCALENDAR bodies, one VEVENT per
//! file. The `icalendar` crate parses them into a typed tree; this
//! module pulls the bits we care about into `cal_core::Event` so the
//! rest of Aperio doesn't have to learn the iCal vocabulary.
//!
//! What we map today:
//!   - UID         → Event.id
//!   - SUMMARY     → Event.title
//!   - DESCRIPTION → Event.description
//!   - LOCATION    → Event.location
//!   - DTSTART     → Event.start (UTC)
//!   - DTEND       → Event.end   (UTC; without it, DTSTART plus `DURATION`,
//!                   else DTSTART itself, a day on for a date)
//!   - DTSTART VALUE=DATE → all_day = true, LOCAL midnight as a UTC instant
//!   - RRULE       → EventRecurrence.rrule (verbatim)
//!   - EXDATE      → EventRecurrence.exceptions
//!   - CREATED     → Event.created_at (fallback: DTSTAMP, then now)
//!   - LAST-MODIFIED → Event.updated_at (same fallback chain)
//!   - VALARM       → Event.reminders (RFC 5545 §3.6.6, bidirectional):
//!                    relative TRIGGER (-PT1H, -P1D, -P1W, …) → Relative,
//!                    TRIGGER;RELATED=END:-PT5M          → RelativeToEnd,
//!                    absolute TRIGGER;VALUE=DATE-TIME    → Absolute,
//!                    ACTION:EMAIL                       → Email,
//!                    ACTION:DISPLAY / AUDIO             → Relative or Absolute;
//!                    any other ACTION is not read (Apple's silent
//!                    `ACTION:NONE` above all), and a rewrite carries every
//!                    alarm the read did not show back as the server's text
//!
//! DTSTART's and DTEND's `TZID` → Event.tzid and Event.end_tzid, for every
//! event with times, a changed occurrence (a RECURRENCE-ID block) included
//! (DESIGN-event-time-zone.md, T3 and T9); a missing DTEND has the start's
//! zone.
//!
//! On WRITE, each zoned edge emits `DTSTART;TZID=<zone>` or `DTEND;TZID=<zone>`
//! together with a derived `VTIMEZONE` for each zone written (see
//! [`vtimezone`](crate::vtimezone)) so RFC 5545 §3.6.5 is satisfied; the
//! reader still takes `RRULE`/`DTSTART` verbatim and resolves the zone
//! itself, so it doesn't parse the `VTIMEZONE` body back unless the zone is
//! one only the body defines. ATTENDEE mapping on read still lives behind a
//! follow-up task.

use cal_core::{AttendeeStatus, Event, EventRecurrence, NewEvent, Reminder, ReminderKind};
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use icalendar::{Calendar as ICalendar, Component, DatePerhapsTime, EventLike, Property};
use std::ops::RangeInclusive;

use crate::error::{IcalError, IcalResult};
use crate::ical_raw::{component_lines, fold};
use crate::identity::OwnIdentity;
use crate::zone_definitions::{device_zone, WallRefusal, ZoneDefinitions};

/// The one VALARM property Aperio insists on authoring: it is the event's own
/// title, so it has to follow the title being written. Everything else on an
/// UNCHANGED alarm is the server's to keep — including the TRIGGER, whose exact
/// spelling matters: `reminder_to_alarm` renders a relative trigger through
/// chrono, which prints total seconds (`-PT3600S`), where Apple wrote `-PT1H`.
/// Same instant, different text, and re-spelling an alarm we did not touch is
/// exactly the kind of damage this preservation exists to avoid.
const ALARM_PROPS_WE_AUTHOR: [&str; 1] = ["DESCRIPTION"];

/// Apple's mark on an alarm — or on a whole event — that says "this is the
/// ACCOUNT's default alert, not one somebody chose here".
const APPLE_DEFAULT_ALARM: &str = "X-APPLE-DEFAULT-ALARM";

/// Parse the calendar-data of a CalDAV REPORT response into a
/// chronologically sorted list of events. One VCALENDAR body may
/// carry multiple VEVENTs (RFC 5545 allows it); we emit one
/// `cal_core::Event` per top-level VEVENT.
/// Each event's id is its bare UID; [`parse_calendar_data_as`] takes the
/// resource href when there is one.
pub fn parse_calendar_data(body: &str, calendar_id: &str) -> IcalResult<Vec<Event>> {
    parse_calendar_data_as(body, calendar_id, None, &OwnIdentity::default())
}

/// [`parse_calendar_data`] for the account `own`, with the server's resource
/// `href` when there is one. The href goes into each event id as
/// `{href}|{uid}` (the same shape `tasks`/`contacts` use). This gives the
/// cache a `native_id` (= href) that an RFC 6578 sync-collection deletion —
/// reported by href — can match directly, so the events delta does
/// per-resource removals instead of a full re-list; `None` keeps the bare UID.
/// Whether `own` organizes each event, and which of the event's rows are its
/// own, is read from the server's own text (see `map_event`). An empty `own`
/// knows no address: then an event with an ORGANIZER counts as someone else's.
pub fn parse_calendar_data_as(
    body: &str,
    calendar_id: &str,
    href: Option<&str>,
    own: &OwnIdentity,
) -> IcalResult<Vec<Event>> {
    parse_calendar_data_in(body, calendar_id, href, own, device_zone)
}

/// [`parse_calendar_data_as`] on the device zone `device`, for a reader that
/// asks the system once for many bodies and names the zone in its sync token
/// (CalDAV's events delta). A zone only the body defines is named by its
/// clock, `device` first (decision F5).
pub fn parse_calendar_data_on(
    body: &str,
    calendar_id: &str,
    href: Option<&str>,
    own: &OwnIdentity,
    device: Option<&str>,
) -> IcalResult<Vec<Event>> {
    parse_calendar_data_in(body, calendar_id, href, own, || device)
}

/// The zones `body` defines, and the device's zone where one of them needs
/// it: a zone neither tzdata nor the Windows table knows resolves by the
/// body's own `VTIMEZONE` and is named by its clock, the device's zone first
/// (decision F5). `device` is asked only then.
fn zones_of<'d>(
    body: &str,
    device: impl FnOnce() -> Option<&'d str>,
) -> (ZoneDefinitions, Option<&'d str>) {
    let zones = ZoneDefinitions::from_body(body);
    let device = if zones.ids().any(|id| named_zone(id).is_none()) {
        device()
    } else {
        None
    };
    (zones, device)
}

fn parse_calendar_data_in<'d>(
    body: &str,
    calendar_id: &str,
    href: Option<&str>,
    own: &OwnIdentity,
    device: impl FnOnce() -> Option<&'d str>,
) -> IcalResult<Vec<Event>> {
    let parsed: ICalendar = body
        .parse()
        .map_err(|err: String| IcalError::Protocol(format!("ical: {err}")))?;
    let (zones, device) = zones_of(body, device);
    let mut out = Vec::new();
    for comp in parsed.components {
        if let icalendar::CalendarComponent::Event(ev) = comp {
            match map_event(&ev, calendar_id, href, own, &zones, device) {
                Ok(event) => out.push(event),
                Err(err) => {
                    tracing::warn!(?err, "skipping unmapped VEVENT");
                }
            }
        }
    }
    // A changed occurrence follows its series' way of inviting: one without
    // guests of its own in a series invited by file is invited by file too
    // (review round 2, finding 3).
    let by_file: Vec<String> = out
        .iter()
        .filter(|e| e.invites_by_file && !e.id.contains(cal_core::OVERRIDE_ID_MARKER))
        .map(|e| e.id.clone())
        .collect();
    for event in &mut out {
        if event.invites_by_file || event.organizer.is_some() {
            continue;
        }
        if let Ok(Some((series, _))) = cal_core::split_override_id(&event.id) {
            if by_file.iter().any(|id| id == series) {
                event.invites_by_file = true;
            }
        }
    }
    Ok(out)
}

/// A whole calendar file, as an import reads it (DESIGN-file-import.md).
#[derive(Debug, Clone, Default)]
pub struct CalendarFile {
    /// The calendar's `METHOD` (`REQUEST`, `PUBLISH`, `CANCEL`, `REPLY`, …),
    /// upper-cased, when it names one.
    pub method: Option<String>,
    /// Its events, read as [`parse_calendar_data`] reads them: a changed
    /// occurrence as an event of its own, with an override id.
    pub events: Vec<Event>,
    /// Each event's version and stamp, one per event and in the same order:
    /// what tells two answers to the same invitation apart.
    pub revisions: Vec<EventRevision>,
    /// The events that could not be read, by their `SUMMARY`.
    pub unreadable: Vec<Option<String>>,
    /// Every other top-level component but a `VTIMEZONE`, by its name
    /// (`VTODO`, `VJOURNAL`, …) and `SUMMARY`.
    pub others: Vec<(String, Option<String>)>,
}

/// The version of one event of a file and when it was written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EventRevision {
    /// `SEQUENCE`, 0 where the event gives none (RFC 5545 §3.8.7.4).
    pub sequence: u32,
    /// `DTSTAMP`, in UTC.
    pub stamp: Option<DateTime<Utc>>,
}

/// Read a whole calendar file: [`parse_calendar_data`]'s events, and what
/// the file holds besides them, each named. Zones the file defines itself
/// resolve by its `VTIMEZONE`s and are named by their clock, the device's
/// zone first (decision F5).
pub fn read_calendar_file(body: &str) -> IcalResult<CalendarFile> {
    read_calendar_file_in(body, device_zone)
}

/// [`read_calendar_file`] on the device zone `device`.
#[cfg(test)]
fn read_calendar_file_on(body: &str, device: Option<&str>) -> IcalResult<CalendarFile> {
    read_calendar_file_in(body, || device)
}

fn read_calendar_file_in<'d>(
    body: &str,
    device: impl FnOnce() -> Option<&'d str>,
) -> IcalResult<CalendarFile> {
    let parsed: ICalendar = body
        .parse()
        .map_err(|err: String| IcalError::Protocol(format!("ical: {err}")))?;
    let (zones, device) = zones_of(body, device);
    let mut file = CalendarFile::default();
    for comp in parsed.components {
        if let icalendar::CalendarComponent::Event(ev) = comp {
            match map_event(&ev, "", None, &OwnIdentity::default(), &zones, device) {
                Ok(event) => {
                    file.events.push(event);
                    file.revisions.push(EventRevision {
                        sequence: ev
                            .property_value("SEQUENCE")
                            .and_then(|value| value.trim().parse().ok())
                            .unwrap_or(0),
                        stamp: read_utc(&ev, "DTSTAMP"),
                    });
                }
                Err(err) => {
                    tracing::warn!(?err, "skipping an unreadable VEVENT of the file");
                    file.unreadable.push(
                        ev.get_summary()
                            .map(str::to_string)
                            .filter(|s| !s.is_empty()),
                    );
                }
            }
        }
    }
    // The rest from the text itself: what icalendar keeps of a component it
    // does not model is not worth relying on for a name.
    let mut depth = 0usize;
    let mut other: Option<(String, Option<String>)> = None;
    for (name, _params, value) in crate::ical_raw::all_lines(body) {
        match name.as_str() {
            "BEGIN" => {
                depth += 1;
                let kind = value.trim().to_ascii_uppercase();
                if depth == 2 && kind != "VEVENT" && kind != "VTIMEZONE" {
                    other = Some((kind, None));
                }
            }
            "END" => {
                if depth == 2 {
                    if let Some(part) = other.take() {
                        file.others.push(part);
                    }
                }
                depth = depth.saturating_sub(1);
            }
            "METHOD" if depth == 1 => {
                file.method = Some(value.trim().to_ascii_uppercase());
            }
            "SUMMARY" if depth == 2 => {
                if let Some((_, summary)) = other.as_mut() {
                    let text = unescape_text(&value);
                    *summary = (!text.trim().is_empty()).then_some(text);
                }
            }
            _ => {}
        }
    }
    Ok(file)
}

/// An iCalendar TEXT value as written, unescaped (RFC 5545 §3.3.11).
fn unescape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Split an event id into `(Some(href), uid)` for the composite
/// `{href}|{uid}` shape, or `(None, id)` for a bare UID (freshly created
/// events before refetch, plus rows persisted by older Aperio versions).
/// CalDAV task and contact ids have the same shape and are split here too.
pub fn decode_event_id(event_id: &str) -> (Option<&str>, &str) {
    match event_id.split_once('|') {
        Some((href, uid)) if !href.is_empty() => (Some(href), uid),
        _ => (None, event_id),
    }
}

// Separator in an override instance's id between the recurring series'
// `{href}|{uid}` and the RECURRENCE-ID instant it replaces — e.g.
// `…|uid::rid::2026-06-14T13:00:00Z`. Chosen so it can't appear in a CalDAV
// href/UID; the frontend (`shared/recurrence.ts`, kept in sync) splits a series
// id back out of it and skips the master occurrence the override stands in for.
// One marker for every adapter, kept in the core.
use cal_core::OVERRIDE_ID_MARKER as RECURRENCE_ID_MARKER;

fn map_event(
    ev: &icalendar::Event,
    calendar_id: &str,
    href: Option<&str>,
    own: &OwnIdentity,
    zones: &ZoneDefinitions,
    device: Option<&str>,
) -> IcalResult<Event> {
    let uid = ev
        .get_uid()
        .ok_or_else(|| IcalError::Protocol("VEVENT without UID".to_string()))?;
    let summary = ev.get_summary().unwrap_or("").to_string();
    let description = ev.get_description().map(|s| s.to_string());
    let location = ev.get_location().map(|s| s.to_string());

    let (start, end, all_day, start_tzid, end_tzid) = resolve_range(ev, zones)?;

    // RFC 5545 RECURRENCE-ID marks this VEVENT as a single *modified instance*
    // (an override) of a recurring series — not the master. iCloud packs the
    // master and its overrides into ONE resource (same href, same UID); without
    // telling them apart they collide on the `{href}|{uid}` id and the cache
    // upsert drops one — taking the master's RRULE, and thus the whole series,
    // with it. Parse it like DTSTART (TZID / all-day aware) so the instant lines
    // up with the master's expanded occurrence on the frontend.
    let recurrence_id = ev.get_recurrence_id().map(|d| datetime_to_utc(d, zones).0);

    // An override is a single instance, so it must NOT carry a series rule (a
    // server may still send RRULE on it; ignore it). Masters keep rule + EXDATE.
    let recurrence = if recurrence_id.is_some() {
        None
    } else {
        ev.property_value("RRULE")
            .map(|r| EventRecurrence::new(r.to_string(), collect_exdates(ev, zones)))
    };
    // Every event with times carries the zone of its DTSTART and that of its
    // DTEND (DESIGN-event-time-zone.md, T3), a changed occurrence (a
    // RECURRENCE-ID block) its own as well (T9, 4c); a series expands on the
    // first, in local wall-clock time (DST-correct). `None` for floating, `Z`
    // and all-day. A zone only the body defines is named by its clock from
    // the event's start, on both edges (F5).
    let (tzid, end_tzid) = (
        named_by_clock(start_tzid, zones, start, device),
        named_by_clock(end_tzid, zones, start, device),
    );

    // Created / updated fallback chain. icalendar exposes a few
    // typed accessors but they don't always give us UTC straight,
    // so we read the raw property and parse defensively.
    let created = read_utc(ev, "CREATED")
        .or_else(|| read_utc(ev, "DTSTAMP"))
        .unwrap_or_else(Utc::now);
    let updated = read_utc(ev, "LAST-MODIFIED")
        .or_else(|| read_utc(ev, "DTSTAMP"))
        .unwrap_or(created);

    let reminders = parse_valarms(ev);

    // RFC 7986 COLOR → transport hex. Accepts `#RRGGBB` (what Aperio writes)
    // and known CSS3 color names; anything else is ignored. The host maps
    // this back to a color label on read.
    let color_hex = ev.property_value("COLOR").and_then(parse_color);

    // Encode the server href into the id (`{href}|{uid}`) when we have
    // it, so removed hrefs from a sync-collection delta map onto the
    // cache's native_id; without it, fall back to the bare UID.
    let base_id = match href {
        Some(h) if !h.is_empty() => format!("{h}|{uid}"),
        _ => uid.to_string(),
    };
    // An override shares the master's `{href}|{uid}`; suffix the replaced
    // occurrence instant (`…::rid::2026-06-14T13:00:00Z`) so it gets its own
    // cache row instead of clobbering the master. The frontend strips the marker
    // to recover the series id + the occurrence it stands in for; `native_id()`
    // still splits at the first `|`, so a resource deletion maps to both rows.
    let id = match &recurrence_id {
        Some(rid) => format!(
            "{base_id}{RECURRENCE_ID_MARKER}{}",
            rid.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
        ),
        None => base_id,
    };

    // ORGANIZER + ATTENDEE;PARTSTAT (RFC 5545). ATTENDEE is multi-valued
    // (one property per invitee, stored under `multi_properties`). The
    // organizer is never an invitee (decision 67a); RFC 5545 has no per-row
    // flag for it, so its ATTENDEE is the one that names the same calendar
    // user as ORGANIZER. A server may name a calendar user by a principal path
    // or a urn rather than a `mailto:`, with the address in an EMAIL parameter
    // (iCloud does, live measurement M1); see `calendar_user_address`.
    // Whether the account organizes the event is read from the ORGANIZER
    // line itself, its value or its EMAIL, against every address of the
    // account (decision 70a): the same rule the write side uses
    // (`scheduling::plan_block`). An empty `own` answers nothing.
    let organizer_prop = ev.properties().get("ORGANIZER");
    let organizer_value = organizer_prop.map(|p| p.value().trim().to_string());
    let organizer = organizer_prop
        .map(calendar_user_address)
        .filter(|s| !s.is_empty());
    let organized_by_me = organizer_prop
        .filter(|_| !own.is_empty())
        .map(|p| own.names(p.value(), p.params().get("EMAIL").map(|e| e.value())));
    let rows = ev
        .multi_properties()
        .get("ATTENDEE")
        .into_iter()
        .flatten()
        .map(|p| cal_core::attendee::ReadAttendee {
            email: calendar_user_address(p),
            name: p.params().get("CN").map(|c| c.value().trim().to_string()),
            status: p
                .params()
                .get("PARTSTAT")
                .map(|c| caldav_partstat(c.value()))
                .unwrap_or_default(),
            // The organizer's own row, and on the account's own meeting any
            // row that names the account (iCloud's ROLE=CHAIR row): the host
            // of a meeting is never its guest (67a).
            is_organizer: organizer_value
                .as_deref()
                .is_some_and(|org| same_calendar_user(org, p.value()))
                || (organized_by_me == Some(true)
                    && own.names(p.value(), p.params().get("EMAIL").map(|e| e.value()))),
        });
    let people = cal_core::attendee::people_from_read(organizer, organized_by_me, rows);

    // RFC 6638 §7.1 `SCHEDULE-AGENT`: who sends this event's scheduling
    // messages. `SERVER` is the default and the normal case; `CLIENT` or
    // `NONE` mean the server stays silent, and then nobody is told about a
    // change, an answer or a cancellation. Read from the ORGANIZER line and
    // from the account's own ATTENDEE row, and silent if EITHER says so: the
    // surfaces promise a message only when nothing in the resource
    // contradicts it. Measured in live round 6 — an invitation imported from
    // a `.ics` file carries `CLIENT` on its organizer and `NONE` on the
    // account's row, and iCloud sent neither a reply nor a cancellation.
    let scheduling_silenced = organizer_prop.is_some_and(schedule_agent_is_silent)
        || ev
            .multi_properties()
            .get("ATTENDEE")
            .into_iter()
            .flatten()
            .any(|p| {
                !own.is_empty()
                    && own.names(p.value(), p.params().get("EMAIL").map(|e| e.value()))
                    && schedule_agent_is_silent(p)
            });

    // RFC 5545 `STATUS:CANCELLED` — the event was cancelled. Aperio keeps it
    // visible (subject to the show-cancelled setting) but never schedules
    // reminders for it. Any other STATUS (TENTATIVE/CONFIRMED) reads as active.
    let cancelled = ev
        .property_value("STATUS")
        .map(|s| s.trim().eq_ignore_ascii_case("CANCELLED"))
        .unwrap_or(false);

    Ok(Event {
        original_left_in: None,
        keep_attendees: false,
        keep_fields: Vec::new(),
        clear_attendees: false,
        clear_recurrence: false,
        clear_zone: false,
        clear_end_zone: false,
        zone_changed: false,
        end_zone_changed: false,
        pending: None,
        was: None,
        zones_read_only: false,
        organized_elsewhere: people.organized_elsewhere,
        send_invitations: false,
        truncate_tail_overrides: false,
        accepts_exception_loss: false,
        moved_occurrences: Vec::new(),
        deletions_not_restored: Vec::new(),
        deletions_left: Vec::new(),
        last_look_error: None,
        id,
        calendar_id: calendar_id.to_string(),
        title: summary,
        description,
        location,
        start,
        end,
        all_day,
        recurrence,
        tzid,
        end_tzid,
        color_label: None,
        color_hex,
        reminders,
        sound: None,
        attendees: people.attendees.clone(),
        created_at: created,
        updated_at: updated,
        etag: None,
        organizer: people.organizer,
        attendee_responses: people.attendee_responses,
        cancelled,
        scheduling_silenced,
        // Attendees and no organizer: a meeting whose invitations the user
        // sends as a file. iCloud schedules an own meeting whatever
        // SCHEDULE-AGENT says, and stays silent only without an ORGANIZER
        // (DESIGN-invitation-file.md, M1).
        invites_by_file: organizer_prop.is_none() && !people.attendees.is_empty(),
        ical_uid: Some(uid.to_string()),
    })
}

/// Whether a `SCHEDULE-AGENT` on this property tells the server to stay
/// silent: `CLIENT` (some client sends the scheduling messages) or `NONE`
/// (nobody does). An absent parameter, and the explicit `SERVER`, mean the
/// server sends — the RFC's default and what every invitation that arrived
/// through the server itself carries.
fn schedule_agent_is_silent(prop: &Property) -> bool {
    prop.params().get("SCHEDULE-AGENT").is_some_and(|agent| {
        let value = agent.value().trim();
        value.eq_ignore_ascii_case("CLIENT") || value.eq_ignore_ascii_case("NONE")
    })
}

/// Whether an iCalendar body has an ORGANIZER line at all: only then does a
/// read need the account's own addresses. A property starts a line; a folded
/// continuation starts with a space, so text inside a DESCRIPTION does not
/// count.
pub fn names_an_organizer(body: &str) -> bool {
    body.split('\n').any(|line| {
        line.get(..9)
            .is_some_and(|name| name.eq_ignore_ascii_case("ORGANIZER"))
            && line[9..].starts_with([';', ':'])
    })
}

/// The address a calendar-user property (ORGANIZER, ATTENDEE) names, the way
/// Aperio shows it: a `mailto:` value without its scheme; for any other value
/// (a principal path, a urn) the EMAIL parameter, the server's own statement
/// of the address (RFC 7986 §6.2); and the value itself when there is none.
fn calendar_user_address(prop: &Property) -> String {
    let value = prop.value().trim();
    if let Some(address) = strip_mailto_scheme(value) {
        return address.trim().to_string();
    }
    prop.params()
        .get("EMAIL")
        .map(|e| e.value().trim().to_string())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| value.to_string())
}

/// Whether two calendar-user values name the same user: two `mailto:`s by
/// address, anything else by its exact text apart from one trailing slash.
pub fn same_calendar_user(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    match (strip_mailto_scheme(a), strip_mailto_scheme(b)) {
        (Some(a), Some(b)) => cal_core::attendee::same_address(a, b),
        (None, None) => !a.is_empty() && a.trim_end_matches('/') == b.trim_end_matches('/'),
        _ => false,
    }
}

/// The address after a `mailto:` scheme in any case, or `None` for another
/// kind of value.
pub fn strip_mailto_scheme(value: &str) -> Option<&str> {
    value
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"))
        .then(|| &value[7..])
}

/// Map an RFC 5545 `PARTSTAT` to the normalised RSVP enum. DELEGATED and
/// any unknown value fall through to `NeedsAction`.
fn caldav_partstat(s: &str) -> AttendeeStatus {
    match s.trim().to_ascii_uppercase().as_str() {
        "ACCEPTED" => AttendeeStatus::Accepted,
        "DECLINED" => AttendeeStatus::Declined,
        "TENTATIVE" => AttendeeStatus::Tentative,
        _ => AttendeeStatus::NeedsAction,
    }
}

/// Walk every child component on a VEVENT, pick out the VALARMs, and
/// translate each into a `cal_core::Reminder`.
///
/// An alarm whose ACTION Aperio does not know is not read: RFC 5545 §3.8.6.1
/// says an application MUST ignore it. That is above all Apple's silent alarm,
/// which the iPhone writes into every appointment it makes — `ACTION:NONE` with
/// a trigger at 1976-04-01 00:55:45 UTC, its way of saying "no default alert
/// here". Read as a reminder it turned up in the editor as a fixed time in
/// 1976, and the next save wrote it back as an alarm that shows. Also skipped:
/// a missing TRIGGER, and one the duration parser cannot read. A rewrite puts
/// all of these back as the server wrote them (see [`PriorAlarms`]).
fn parse_valarms(ev: &icalendar::Event) -> Vec<Reminder> {
    ev.components()
        .iter()
        .filter(|child| child.component_kind() == "VALARM")
        .filter_map(shown_reminder)
        .collect()
}

/// The reminder one VALARM shows, or `None` when the read leaves it out
/// ([`parse_valarms`]).
fn shown_reminder(alarm: &impl Component) -> Option<Reminder> {
    let action = alarm
        .property_value("ACTION")
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_default();
    if !action_is_read(&action) {
        return None;
    }
    let trigger = alarm.properties().get("TRIGGER")?;
    // The trigger RFC 9074 §8 sets aside for "ignore me": Apple's silent
    // alarm rewritten as one that shows, or an alarm that fires on a place
    // rather than at a time. Neither is a reminder at that time.
    if crate::apple_alarm::is_ignored_trigger(trigger.value()) {
        return None;
    }
    let kind = resolve_trigger(trigger, &action)?;
    Some(Reminder { kind, sound: None })
}

/// The ACTIONs the read turns into reminders: the three RFC 5545 defines.
/// An alarm without an ACTION is malformed, and is read as the pop-up it
/// most likely means, as it always was.
fn action_is_read(action: &str) -> bool {
    matches!(action, "DISPLAY" | "AUDIO" | "EMAIL" | "")
}

/// The reminder one raw VALARM block shows, read by the rule the READ uses
/// (`parse_valarms`).
///
/// A write that replaces an attendee's alarms has to decide, per alarm on the
/// server, whether the user still wants it. It must decide it the way the
/// user saw it: `ACTION:AUDIO` reaches the editor as a plain reminder, and
/// `TRIGGER;RELATED=END` as one before the end, so a stricter rule (such as
/// `PriorAlarms::claim`'s) would leave such an alarm in place *and* render
/// a second one beside it — a reminder that multiplies on every save.
///
/// `None` for an alarm the read never showed either (no TRIGGER, a duration
/// Aperio does not model): those stay untouched.
pub fn raw_alarm_reminder(raw: &str) -> Option<Reminder> {
    let body = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Aperio//read//EN\r\n\
BEGIN:VEVENT\r\nUID:alarm-read\r\nDTSTAMP:20260101T000000Z\r\n{}\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n",
        raw.trim_end_matches(['\r', '\n'])
    );
    let parsed: ICalendar = body.parse().ok()?;
    parsed
        .components
        .iter()
        .find_map(|component| match component {
            icalendar::CalendarComponent::Event(ev) => parse_valarms(ev).into_iter().next(),
            _ => None,
        })
}

/// The alarms already on the server's copy of an event, so a write doesn't
/// destroy what it cannot rebuild.
///
/// A VALARM carries more than the reminder Aperio models. Apple writes the
/// ACCOUNT's default alert into the appointment itself, as a VALARM marked
/// `X-APPLE-DEFAULT-ALARM:TRUE` — that marker is how the Calendar app later
/// tells its own default from an alert somebody set deliberately — and every
/// alarm gets a `UID` besides. Rebuilding the VEVENT from core fields spelled
/// the reminder right and threw the rest away, so an appointment made on an
/// iPhone came back from any Aperio edit with Apple's own default looking
/// hand-made.
///
/// The rule is per alarm and turns on whether the reminder CHANGED. An alarm
/// whose reminder is untouched is written back with the previous copy's
/// properties laid over the ones we generate — same trigger, same identity,
/// same marker. One the user moved or removed keeps nothing: it is not the
/// account's default any more, and claiming otherwise would be a worse lie
/// than losing the mark.
///
/// An alarm the read never showed (`parse_valarms`) is nobody's to move or
/// remove here, so it goes back exactly as the server wrote it: Apple's silent
/// `ACTION:NONE` alarm, an ACTION Aperio does not know, a trigger it cannot
/// read (a duration in a shape the parser does not take). The silent alarm
/// matters most. The
/// iPhone adds the account's default alert to every appointment that lacks it,
/// so dropping it — or rewriting it as an alarm that shows, which is what a
/// save did before — gave an appointment made on the iPhone a second alert
/// after any edit in Aperio. The same rule already held for an invitation's
/// alarms (`adapter-caldav::replace_alarms`).
#[derive(Debug, Clone, Default)]
pub struct PriorAlarms {
    /// The alarms the read showed, each as the reminder it means.
    alarms: Vec<PriorAlarm>,
    /// The marker as it sat on the VEVENT itself (iCloud writes it in both
    /// places). Only re-emitted for an alarm set that came through untouched.
    event_marker: Option<Property>,
    /// The alarms the read did not show, as the server's own text in CRLF:
    /// carried into the rewritten VEVENT unchanged, after Aperio's own.
    hidden: Vec<String>,
}

#[derive(Debug, Clone)]
struct PriorAlarm {
    /// What this VALARM parses to, so matching runs on the reminder Aperio
    /// understands rather than on raw TRIGGER text. It has to: Apple writes
    /// `-PT1H` and we would write `-PT3600S` for the very same reminder, so
    /// comparing the text would match nothing at all.
    ///
    /// `None` for an alarm this crate cannot put back the way it found it —
    /// see [`faithful_reminder`]. Such an alarm is never claimed, so the mark
    /// falls away with it and the write is exactly what it was before any of
    /// this existed. Recording it at all is the point: the alarm still counts
    /// towards "did the set survive", which is how a VALARM Aperio silently
    /// drops stops being mistaken for one that came through untouched.
    reminder: Option<Reminder>,
    properties: Vec<Property>,
    multi_properties: Vec<Property>,
    /// Apple's mark, held apart from the rest because it may only come back
    /// for a set nobody touched — see [`PriorAlarms`].
    default_marker: Option<Property>,
    /// Set once this alarm has been claimed, so two identical reminders can't
    /// both inherit the same alarm's identity.
    claimed: bool,
}

impl PriorAlarms {
    /// Read the alarms off the MASTER VEVENT of a resource body.
    ///
    /// Overrides (the VEVENTs carrying RECURRENCE-ID) are skipped on purpose:
    /// an override's alarms belong to that one occurrence, and a write of that
    /// occurrence reads them with [`Self::read_occurrence`]. A body we cannot
    /// parse yields nothing, which costs only the preservation — never the
    /// write.
    pub fn read(body: &str) -> Self {
        Self::read_where(body, |ev| ev.property_value("RECURRENCE-ID").is_none())
    }

    /// Read the alarms off the override VEVENT that stands in for the
    /// occurrence at `slot`, for a write of that one occurrence.
    pub fn read_occurrence(body: &str, slot: DateTime<Utc>) -> Self {
        let zones = ZoneDefinitions::from_body(body);
        Self::read_where(body, |ev| {
            ev.get_recurrence_id().map(|d| datetime_to_utc(d, &zones).0) == Some(slot)
        })
    }

    fn read_where(body: &str, wanted: impl Fn(&icalendar::Event) -> bool) -> Self {
        let Ok(parsed) = body.parse::<ICalendar>() else {
            return Self::default();
        };
        let events: Vec<&icalendar::Event> = parsed
            .components
            .iter()
            .filter_map(|comp| match comp {
                icalendar::CalendarComponent::Event(ev) => Some(ev),
                _ => None,
            })
            .collect();
        // The same VEVENT as text, for the alarms carried as the server wrote
        // them. Only when the parse and the text agree on how many VEVENTs
        // there are: otherwise the n-th of one is not known to be the n-th of
        // the other, and those alarms are lost as before rather than placed
        // into the wrong occurrence.
        let blocks = crate::ical_raw::component_ranges(body, "VEVENT");
        for (index, ev) in events.iter().enumerate() {
            if !wanted(ev) {
                continue;
            }
            let hidden = if blocks.len() == events.len() {
                hidden_alarms(&body[blocks[index].clone()])
            } else {
                Vec::new()
            };
            return Self {
                alarms: prior_alarms_of(ev),
                event_marker: ev.properties().get(APPLE_DEFAULT_ALARM).cloned(),
                hidden,
            };
        }
        Self::default()
    }

    /// Claim the previous alarm this reminder came from, if it is still there
    /// unchanged, and return its index. Claiming is what makes two identical
    /// reminders take two different alarms rather than the same one twice.
    fn claim(&mut self, reminder: &Reminder) -> Option<usize> {
        let idx = self.alarms.iter().position(|a| {
            !a.claimed && a.reminder.as_ref().is_some_and(|r| r.kind == reminder.kind)
        })?;
        self.alarms[idx].claimed = true;
        Some(idx)
    }

    /// True once every alarm the server had has been claimed by a reminder we
    /// are writing — i.e. the alarm set came through this edit untouched. Only
    /// then may the VEVENT-level marker stay: it speaks for all of them.
    fn all_claimed(&self) -> bool {
        self.alarms.iter().all(|a| a.claimed)
    }
}

/// The VALARMs of one VEVENT's text that the read does not show, each as the
/// server's own text, in CRLF like everything the rewrite emits — except
/// Apple's silent alarm rewritten as one that shows, which goes back as the
/// iPhone wrote it, and only once ([`crate::apple_alarm::restored`]).
fn hidden_alarms(vevent: &str) -> Vec<String> {
    let silent = crate::apple_alarm::silent_alarm("\r\n");
    let mut out: Vec<String> = Vec::new();
    for range in crate::ical_raw::component_ranges(vevent, "VALARM") {
        let text = &vevent[range];
        if raw_alarm_reminder(text).is_some() {
            continue;
        }
        let text = if crate::ical_raw::line_ending(text) == "\n" {
            text.replace('\n', "\r\n")
        } else {
            text.to_string()
        };
        let text = crate::apple_alarm::restored(&text);
        if text == silent && out.contains(&silent) {
            continue;
        }
        out.push(text);
    }
    out
}

/// Split every VALARM on `ev` that the read shows into the reminder it means
/// and the properties Aperio does not write itself. The others are carried as
/// text ([`hidden_alarms`]) and take no part in "did the set survive": they
/// survive by construction.
fn prior_alarms_of(ev: &icalendar::Event) -> Vec<PriorAlarm> {
    let mut out = Vec::new();
    for child in ev.components() {
        if child.component_kind() != "VALARM" || shown_reminder(child).is_none() {
            continue;
        }
        let action = child
            .property_value("ACTION")
            .map(|s| s.to_ascii_uppercase())
            .unwrap_or_default();
        let properties: Vec<Property> = child
            .properties()
            .iter()
            .filter(|(key, _)| {
                !ALARM_PROPS_WE_AUTHOR.contains(&key.as_str())
                    && key.as_str() != APPLE_DEFAULT_ALARM
            })
            .map(|(_, prop)| prop.clone())
            .collect();
        let multi_properties: Vec<Property> = child
            .multi_properties()
            .values()
            .flatten()
            .cloned()
            .collect();
        out.push(PriorAlarm {
            reminder: faithful_reminder(child, &action, &properties, &multi_properties),
            default_marker: child.properties().get(APPLE_DEFAULT_ALARM).cloned(),
            properties,
            multi_properties,
            claimed: false,
        });
    }
    out
}

/// The reminder this VALARM stands for — but ONLY when Aperio could put the
/// alarm back the way it found it. `None` means "hands off": the alarm is left
/// unclaimed, so nothing is inherited from it and the whole set counts as
/// changed.
///
/// Preserving half of something is worse than not preserving it. Each check
/// below is a way the write would otherwise hand the server an alarm that says
/// something the server did not say:
///
/// An alarm the read does not show never gets here: a trigger Aperio cannot
/// read, an ACTION it does not know, Apple's silent alarm. Those go back as
/// the server's text ([`hidden_alarms`]), so the set the PUT carries is never
/// smaller than the server's for their sake. `RELATED=END` is read since
/// 2026-11-09 (a reminder before the end, `RelativeToEnd`), and written so
/// too, so its trigger text is inherited like any other.
///
/// * An ACTION we would not have written (AUDIO, where we build DISPLAY) is
///   not just a label: RFC 5545 §3.6.6 gives each action its own set of
///   allowed properties, and an AUDIO alarm carrying the DESCRIPTION we author
///   is a body a strict server answers with 403.
/// * A parameter whose value needs quoting does not survive this crate's
///   writer — it re-quotes only for `:` and `;`, so `X-ADDRESS="Hauptstr. 1,
///   Berlin"` comes back unquoted and reads as a LIST of values. Until now
///   these properties were dropped on every write, so nothing round-tripped
///   through that gap; sending them back mangled would be a new kind of
///   damage, not a repair.
fn faithful_reminder(
    alarm: &impl Component,
    action: &str,
    properties: &[Property],
    multi_properties: &[Property],
) -> Option<Reminder> {
    let trigger = alarm.properties().get("TRIGGER")?;
    let kind = resolve_trigger(trigger, action)?;
    if action != action_we_would_write(&kind) {
        return None;
    }
    let reproducible = |prop: &Property| {
        prop.params()
            .values()
            .all(|param| !param.value().contains([',', '"']))
    };
    if !properties.iter().chain(multi_properties).all(reproducible) {
        return None;
    }
    Some(Reminder { kind, sound: None })
}

/// The ACTION [`reminder_to_alarm`] emits for this kind. Kept beside it so the
/// two cannot drift apart.
fn action_we_would_write(kind: &ReminderKind) -> &'static str {
    match kind {
        ReminderKind::Email { .. } => "EMAIL",
        _ => "DISPLAY",
    }
}

/// Decide whether `TRIGGER` carries an absolute date-time or a
/// relative ISO 8601 duration, and combine that with the ACTION
/// to pick the right `ReminderKind`.
fn resolve_trigger(trigger: &icalendar::Property, action: &str) -> Option<ReminderKind> {
    let raw = trigger.value();
    // RFC 5545 §3.2.14: a relative trigger counts from the START unless it
    // says END. Another value is no trigger Aperio can place.
    let from_end = match trigger.params().get("RELATED").map(|p| p.value()) {
        None => false,
        Some(related) if related.eq_ignore_ascii_case("START") => false,
        Some(related) if related.eq_ignore_ascii_case("END") => true,
        Some(_) => return None,
    };
    let is_absolute = trigger
        .params()
        .get("VALUE")
        .map(|p| p.value().eq_ignore_ascii_case("DATE-TIME"))
        .unwrap_or(false)
        || looks_like_compact_utc(raw);

    if is_absolute {
        // VALUE=DATE-TIME triggers fire at an exact wall-clock time.
        // Aperio's Email reminder is always relative-to-event, so an
        // absolute trigger maps to Absolute regardless of action.
        let at = parse_compact_utc(raw)?;
        return Some(ReminderKind::Absolute { at });
    }

    let minutes_before = parse_iso_duration_to_minutes_before(raw)?;
    if from_end {
        // Aperio's e-mail reminder counts from the start; one from the end is
        // not read, and goes back as the server wrote it.
        if action == "EMAIL" {
            return None;
        }
        return Some(ReminderKind::RelativeToEnd { minutes_before });
    }
    if action == "EMAIL" {
        Some(ReminderKind::Email { minutes_before })
    } else {
        // DISPLAY / AUDIO / anything that doesn't say "EMAIL" maps
        // to a local pop-up reminder. The user can change the kind
        // in the Aperio editor later.
        Some(ReminderKind::Relative { minutes_before })
    }
}

fn looks_like_compact_utc(s: &str) -> bool {
    // Crude shape check: 16 chars ending with Z and containing T.
    // Good enough to disambiguate triggers that don't carry the
    // VALUE=DATE-TIME parameter (some servers omit it).
    s.len() == 16 && s.ends_with('Z') && s.contains('T')
}

fn parse_compact_utc(s: &str) -> Option<DateTime<Utc>> {
    chrono::NaiveDateTime::parse_from_str(s, "%Y%m%dT%H%M%SZ")
        .ok()
        .map(|dt| Utc.from_utc_datetime(&dt))
}

/// The UTC instant an override id (`…::rid::<rfc3339>`) replaces, or `None` for a
/// master / plain-event id. Reads the instant the mapper already resolved (via
/// the provider's RECURRENCE-ID, zone-corrected), so it's exact even for a
/// `TZID`-qualified or all-day RECURRENCE-ID.
pub fn override_recurrence_id(event_id: &str) -> Option<DateTime<Utc>> {
    cal_core::split_override_id(event_id)
        .ok()
        .flatten()
        .map(|(_, slot)| slot)
}

/// Parse an RFC 5545 ISO 8601 `DURATION` string into Aperio's
/// "minutes before the reference" convention. iCal's
/// `TRIGGER:-PT1H` ("fire 1 hour before") becomes
/// `minutes_before = 60`. A positive iCal duration (fire *after*
/// the reference) becomes a negative `minutes_before`.
///
/// We support the subset of RFC 5545 that real-world servers emit:
/// optional sign, `P`, optional `<n>W` or `<n>D`, optional `T<n>H<n>M<n>S`
/// (Apple writes "1 week before" as `-P1W`). Anything else returns `None` and
/// the caller drops the alarm.
fn parse_iso_duration_to_minutes_before(raw: &str) -> Option<i64> {
    let (sign, rest) = if let Some(r) = raw.strip_prefix('-') {
        (-1i64, r)
    } else if let Some(r) = raw.strip_prefix('+') {
        (1i64, r)
    } else {
        (1i64, raw)
    };
    let rest = rest.strip_prefix('P')?;
    let (days_part, time_part) = match rest.find('T') {
        Some(idx) => (&rest[..idx], &rest[idx + 1..]),
        None => (rest, ""),
    };
    let mut total_minutes: i64 = 0;
    if !days_part.is_empty() {
        let days: i64 = match days_part.strip_suffix('W') {
            Some(weeks) => weeks.parse::<i64>().ok()? * 7,
            None => days_part.strip_suffix('D')?.parse().ok()?,
        };
        total_minutes += days * 1440;
    }
    let mut buf = String::new();
    for c in time_part.chars() {
        if c.is_ascii_digit() {
            buf.push(c);
            continue;
        }
        if buf.is_empty() {
            return None;
        }
        let n: i64 = buf.parse().ok()?;
        buf.clear();
        match c {
            'H' => total_minutes += n * 60,
            'M' => total_minutes += n,
            // Round seconds to the nearest minute — Aperio's reminder
            // resolution is one minute and CalDAV servers very rarely
            // emit sub-minute triggers.
            'S' => total_minutes += (n + 30) / 60,
            _ => return None,
        }
    }
    if !buf.is_empty() {
        // Trailing digits with no unit suffix — malformed.
        return None;
    }
    // iCal sign convention: negative duration = before reference.
    // Aperio's minutes_before convention: positive = before.
    // Flip the sign to get from one to the other.
    Some(-sign * total_minutes)
}

/// Pull DTSTART and DTEND into UTC. Several shapes are possible:
///   - DATE-TIME with explicit UTC ("Z" suffix) — most common
///   - DATE-TIME with a TZID — converted to UTC via cal_core::Zone
///     (icalendar already does this when it can; we accept naive
///     and assume UTC as a last-resort fallback)
///   - DATE without time — all-day event; we anchor at local midnight
///
/// Without a DTEND, an event may say its length as `DURATION` instead (RFC
/// 5545 §3.6.1): the end is the start plus that ([`end_after`]), and a save
/// writes it back as a DTEND, the same span in the form Aperio writes. Before,
/// one with a time ended at its start (an all-day one lasted its day), and a
/// save wrote that: the length was gone at the server, for everyone.
///
/// Also the zone of each edge ([`datetime_to_utc`]): an all-day event has
/// none on either (46a), even where a server wrote a `TZID` on its DTEND; a
/// missing DTEND has the start's, so the next save does not write the end in
/// UTC.
#[allow(clippy::type_complexity)]
fn resolve_range(
    ev: &icalendar::Event,
    zones: &ZoneDefinitions,
) -> IcalResult<(
    DateTime<Utc>,
    DateTime<Utc>,
    bool,
    Option<String>,
    Option<String>,
)> {
    let start = ev
        .get_start()
        .ok_or_else(|| IcalError::Protocol("VEVENT without DTSTART".into()))?;
    let (start_utc, all_day, start_tzid) = datetime_to_utc(start.clone(), zones);
    let lasting = || {
        ev.property_value("DURATION")
            .and_then(event_duration)
            .and_then(|span| end_after(start.clone(), span, zones))
    };
    // Without DTEND or a `DURATION` this can read, RFC 5545 §3.6.1 has a
    // date-time event last no time and a date one its day. We honour both.
    let (end_utc, end_tzid) = match ev.get_end() {
        Some(end) => {
            let (end_utc, _, end_tzid) = datetime_to_utc(end, zones);
            (end_utc, end_tzid)
        }
        None => match lasting() {
            Some(end_utc) => (end_utc, start_tzid.clone()),
            None if all_day => {
                let next = end_after(start.clone(), (1, 0), zones);
                (next.unwrap_or(start_utc + chrono::Duration::days(1)), None)
            }
            None => (start_utc, start_tzid.clone()),
        },
    };
    let end_tzid = if all_day { None } else { end_tzid };
    Ok((start_utc, end_utc, all_day, start_tzid, end_tzid))
}

/// A VEVENT's `DURATION` (RFC 5545 §3.8.2.5, §3.3.6) as nominal days, a week
/// counted as seven, and exact seconds. `None` for a negative or malformed
/// value, which RFC 5545 does not allow on an event: the end then falls back
/// as without one. Every number is plain digits: a sign inside (`P-1D`) is
/// none the grammar has.
fn event_duration(raw: &str) -> Option<(i64, i64)> {
    let count = |digits: &str| {
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| digits.parse::<i64>().ok())
            .flatten()
    };
    let raw = raw.trim();
    let rest = raw.strip_prefix('+').unwrap_or(raw).strip_prefix('P')?;
    if let Some(weeks) = rest.strip_suffix('W') {
        return Some((count(weeks)?.checked_mul(7)?, 0));
    }
    let (date_part, time_part) = match rest.split_once('T') {
        Some((date, time)) if !time.is_empty() => (date, Some(time)),
        Some(_) => return None,
        None => (rest, None),
    };
    let days = match date_part {
        "" if time_part.is_some() => 0,
        "" => return None,
        date => count(date.strip_suffix('D')?)?,
    };
    let mut seconds: i64 = 0;
    let mut digits = String::new();
    for c in time_part.unwrap_or("").chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let n = count(&std::mem::take(&mut digits))?;
        let unit = match c {
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        seconds = seconds.checked_add(n.checked_mul(unit)?)?;
    }
    digits.is_empty().then_some((days, seconds))
}

/// Where an event that lasts `span` ([`event_duration`]) from `start` ends.
/// Days move the date on the start's own clock, and the rest is fixed time
/// after that (RFC 5545 §3.3.6): a day across a clock change ends at the same
/// time of day. A date start lasts whole days; a part of a day rounds up to a
/// whole one, and a span of none is no end. `None` past the year 9999, the
/// last the reader takes a `DTSTART` in: beyond it, a zone only the body
/// defines would leave chrono's range.
fn end_after(
    start: DatePerhapsTime,
    (days, seconds): (i64, i64),
    zones: &ZoneDefinitions,
) -> Option<DateTime<Utc>> {
    const LAST_YEAR: i32 = 9999;
    let nominal = chrono::TimeDelta::try_days(days)?;
    let exact = chrono::TimeDelta::try_seconds(seconds)?;
    match start {
        DatePerhapsTime::Date(d) => {
            let whole = days.checked_add(seconds.checked_add(86_399)? / 86_400)?;
            let end = d.checked_add_signed(chrono::TimeDelta::try_days(whole)?)?;
            (end > d && end.year() <= LAST_YEAR).then(|| naive_date_to_utc(end))
        }
        DatePerhapsTime::DateTime(dt) => {
            // The wall time the days reach, on the start's own clock.
            let (wall, tzid) = match dt {
                icalendar::CalendarDateTime::Utc(u) => (u.naive_utc(), None),
                icalendar::CalendarDateTime::Floating(naive) => (naive, None),
                icalendar::CalendarDateTime::WithTimezone { date_time, tzid } => {
                    (date_time, Some(tzid))
                }
            };
            let day_on = wall.checked_add_signed(nominal)?;
            if day_on.checked_add_signed(exact)?.year() > LAST_YEAR {
                return None;
            }
            let at = match tzid {
                Some(tzid) => resolve_with_tzid(day_on, &tzid, zones)
                    .unwrap_or_else(|| Utc.from_utc_datetime(&day_on)),
                None => Utc.from_utc_datetime(&day_on),
            };
            at.checked_add_signed(exact)
        }
    }
}

/// Resolve a DATE/DATE-TIME to a UTC instant, the all-day flag, and — only for
/// the zoned (`WithTimezone`) shape — the zone it names, so a recurring master
/// can be expanded in its own zone (DST-correct) rather than flattened to UTC,
/// and a save writes back the zone it read. A Windows id ("W. Europe Standard
/// Time") reads as its tzdata zone, under that name; a zone only the body
/// defines resolves by its `VTIMEZONE` and keeps its own name here, which
/// `map_event` then replaces by the zone that runs its clock
/// ([`named_by_clock`]). The core's [`cal_core::read_zone`] has the last word:
/// a blank name and the names tzdata gives UTC (a literal `TZID=UTC`) read as
/// no zone, as a `Z` value does.
fn datetime_to_utc(
    value: DatePerhapsTime,
    zones: &ZoneDefinitions,
) -> (DateTime<Utc>, bool, Option<String>) {
    match value {
        DatePerhapsTime::Date(d) => (naive_date_to_utc(d), true, None),
        DatePerhapsTime::DateTime(dt) => {
            // icalendar's CalendarDateTime is an enum with three
            // shapes (UTC / local-with-tz / floating). We normalise
            // each to UTC; floating times are read as UTC because
            // there's no better answer without per-event tz config.
            match dt {
                icalendar::CalendarDateTime::Utc(u) => (u, false, None),
                icalendar::CalendarDateTime::WithTimezone { date_time, tzid } => {
                    let resolved = resolve_with_tzid(date_time, &tzid, zones)
                        .unwrap_or_else(|| Utc.from_utc_datetime(&date_time));
                    let named = if cal_core::zone_of(&tzid).is_some() {
                        tzid
                    } else {
                        cal_core::windows_zone::tzdata_for_windows(&tzid)
                            .map(str::to_string)
                            .unwrap_or(tzid)
                    };
                    let named = cal_core::read_zone(Some(&named)).map(str::to_string);
                    (resolved, false, named)
                }
                icalendar::CalendarDateTime::Floating(naive) => {
                    (Utc.from_utc_datetime(&naive), false, None)
                }
            }
        }
    }
}

/// The day an all-day series' instant names: the date of the local midnight
/// nearest to it. Aperio stores an all-day occurrence, and its exception, as
/// local midnight; another writer's spelling of that day — midnight UTC, noon,
/// the midnight of a zone an hour or two away — sits within hours of it, and
/// is read as the same day (decision 95). Its plain local date would put
/// midnight UTC on the day before west of Greenwich.
pub fn all_day_date(instant: DateTime<Utc>) -> NaiveDate {
    (instant + chrono::Duration::hours(12))
        .with_timezone(&Local)
        .date_naive()
}

/// An all-day series' rule with a date-time `UNTIL` written as the date its
/// digits name: RFC 5545 has the bound take the start's value type, and the
/// repeat field writes "until 31 December" as `…1231T235959Z` (decision 200).
/// The date is the digits', the day the field shows, as every reader of an
/// all-day series takes it (decision 201). Anything else stays as written.
pub fn all_day_rule(rrule: &str) -> String {
    let trimmed = rrule.trim();
    let (prefix, body) = match trimmed.get(..6) {
        Some(p) if p.eq_ignore_ascii_case("RRULE:") => trimmed.split_at(6),
        _ => ("", trimmed),
    };
    let parts: Vec<String> = body
        .split(';')
        .map(|part| {
            let Some((key, value)) = part.split_once('=') else {
                return part.to_string();
            };
            let value = value.trim();
            let digits = value
                .get(..8)
                .filter(|d| d.bytes().all(|b| b.is_ascii_digit()));
            match digits {
                Some(date)
                    if key.trim().eq_ignore_ascii_case("UNTIL")
                        && value.len() > 8
                        && value.as_bytes()[8].eq_ignore_ascii_case(&b'T') =>
                {
                    format!("{}={date}", key.trim())
                }
                _ => part.to_string(),
            }
        })
        .collect();
    format!("{prefix}{}", parts.join(";"))
}

/// Anchor a DATE value (all-day boundary) at LOCAL midnight, expressed
/// as a UTC instant — the app-internal all-day convention. Anchoring at
/// UTC midnight instead would shift the rendered day for any user west
/// of UTC (June 10 00:00 UTC is June 9 in the evening in the Americas),
/// and would break the write-side round-trip (which reads the local day
/// back off the instant).
fn naive_date_to_utc(d: NaiveDate) -> DateTime<Utc> {
    midnight_in(&Local, d)
}

/// The midnight a day starts at in `zone`. DST edge: a zone can skip midnight
/// on a transition day; that day starts at its first valid local time then, as
/// the views read it.
fn midnight_in<Z: TimeZone>(zone: &Z, d: NaiveDate) -> DateTime<Utc> {
    let midnight = d.and_time(NaiveTime::MIN);
    cal_core::WallPolicy::Rfc5545
        .resolve(zone, midnight)
        .unwrap_or_else(|| Utc.from_utc_datetime(&midnight))
}

/// The zone a `TZID` names: a tzdata name in any case or a link to one
/// (`cal_core::zone_of`, never jiff's own lookup), else a Windows id through
/// the CLDR table. ONE rule for the readers and [`mint_recurrence_id`].
fn named_zone(tzid: &str) -> Option<cal_core::Zone> {
    cal_core::zone_of(tzid)
        .or_else(|| cal_core::zone_of(cal_core::windows_zone::tzdata_for_windows(tzid)?))
}

/// An edge's zone as an event keeps it: a zone only the body defines becomes
/// the tzdata zone that runs its clock for an event first starting at
/// `first_start`, `device` first where it runs that clock (decision F5, as
/// Exchange names a zone it defines in full, 232/279). A clock that reads
/// +00:00 throughout is no zone, as a `TZID=UTC` reads. A name tzdata or the
/// Windows table knows stays as read. So does a name the body does not
/// define, one whose definition lost an observance, and one whose clock no
/// zone runs: a save writes such an edge in UTC and says so in the log, as
/// before.
fn named_by_clock(
    name: Option<String>,
    zones: &ZoneDefinitions,
    first_start: DateTime<Utc>,
    device: Option<&str>,
) -> Option<String> {
    let name = name?;
    if named_zone(&name).is_some() {
        return Some(name);
    }
    match zones.zone_with_clock(&name, first_start, device) {
        Some(cal_core::ClockMatch::Zone(zone)) => Some(zone.to_string()),
        Some(cal_core::ClockMatch::Utc) => None,
        Some(cal_core::ClockMatch::NoZone) => {
            tracing::debug!(
                zone = %name,
                "no tzdata zone runs the clock a calendar body defines; the event keeps the name"
            );
            Some(name)
        }
        None => Some(name),
    }
}

/// The instant a wall-clock time names in the zone `tzid` ([`named_zone`]),
/// or else a zone the body defines, as the readers take it: a wall time the
/// zone shows twice is its first instant, a skipped one reads with the offset
/// from before the change (RFC 5545 §3.3.5). [`mint_recurrence_id`] does not
/// read through here: it refuses a slot it cannot name exactly, on a named
/// zone (`WallPolicy::Strict`) and on a defined one
/// ([`ZoneDefinitions::wall_alone`]) alike.
fn resolve_with_tzid(
    naive: NaiveDateTime,
    tzid: &str,
    zones: &ZoneDefinitions,
) -> Option<DateTime<Utc>> {
    match named_zone(tzid) {
        Some(tz) => tz.to_utc(naive, cal_core::WallPolicy::Rfc5545),
        None => zones.resolve(tzid, naive),
    }
}

fn read_utc(ev: &icalendar::Event, prop: &str) -> Option<DateTime<Utc>> {
    let raw = ev.property_value(prop)?;
    // Common format: YYYYMMDDTHHMMSSZ (UTC). Falls back to
    // YYYYMMDD-only when servers emit pure dates.
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M%SZ") {
        return Some(Utc.from_utc_datetime(&dt));
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(raw, "%Y%m%d") {
        return Some(naive_date_to_utc(d));
    }
    // RFC 3339 — some servers like to be helpful.
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
        return Some(dt.with_timezone(&Utc));
    }
    None
}

fn collect_exdates(ev: &icalendar::Event, zones: &ZoneDefinitions) -> Vec<DateTime<Utc>> {
    // EXDATE is RFC 5545 a "multi-property": it can appear several
    // times on one VEVENT and each occurrence may carry comma-
    // separated values. icalendar stores those under
    // `multi_properties()` rather than the regular `properties()`
    // map, so `property_value("EXDATE")` would return None even
    // when EXDATE lines exist.
    let Some(props) = ev.multi_properties().get("EXDATE") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for prop in props {
        // A zoned series' EXDATE carries a TZID param (`EXDATE;TZID=…:<naive>`),
        // exactly like its DTSTART. Resolve the naive values in that zone — else
        // they parse to nothing and the deleted occurrence reappears, because its
        // instant has to match the now zone-correct expansion.
        let tzid = prop.params().get("TZID").map(|p| p.value());
        for token in prop.value().split(',') {
            let trimmed = token.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(dt) = NaiveDateTime::parse_from_str(trimmed, "%Y%m%dT%H%M%SZ") {
                out.push(Utc.from_utc_datetime(&dt));
            } else if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, "%Y%m%dT%H%M%S") {
                // Naive date-time: resolve in the EXDATE's TZID when present,
                // else read as UTC (the floating-DTSTART convention).
                out.push(
                    tzid.and_then(|tz| resolve_with_tzid(naive, tz, zones))
                        .unwrap_or_else(|| Utc.from_utc_datetime(&naive)),
                );
            } else if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%Y%m%d") {
                out.push(naive_date_to_utc(d));
            }
        }
    }
    out
}

/// Render an event into a single VCALENDAR/VEVENT body suitable for
/// PUT to a CalDAV resource URL. The UID is supplied separately so
/// the caller can pick it from either an existing event (update) or
/// a fresh UUID (create).
///
/// Only the same fields the *reader* understands are emitted —
/// emitting more would round-trip data the rest of Aperio can't see
/// anyway and the next read would silently drop them.
///
/// Writes no ORGANIZER or ATTENDEE: the lines that make an event a meeting
/// are the write path's to add (see the CalDAV adapter's `scheduling`).
pub fn new_event_to_ical(uid: &str, event: &NewEvent) -> String {
    let mut ical_ev = icalendar::Event::new();
    // A brand-new appointment has no previous copy, so there is nothing to
    // preserve — and Apple's default-alert marker is Apple's to apply, never
    // ours to forge. (Apple's SILENT alarm, which keeps an iPhone from adding
    // that default, is the CalDAV adapter's to add, on iCloud only:
    // `apple_alarm::with_silent_alarm`.)
    let written = apply_common(&mut ical_ev, uid, event, &mut PriorAlarms::default());
    let mut cal = ICalendar::new();
    cal.push(ical_ev.done());
    with_vtimezone(
        cal.to_string(),
        series_years(event.start, event.recurrence.as_ref()),
        written,
    )
}

/// The years an event's zone definitions serve: its start's year for a single
/// event; for a series, from its start's year to the year its rule ends in
/// (`UNTIL`), and at least to the year after its start, so the definition is
/// built across the years ([`crate::vtimezone::vtimezone_spanning`]) and runs
/// on as far as the zone's changes stay the same (step L4). Built for the
/// start's year alone, it wrote that year's rule for good: a series in
/// Vancouver from 2018 read an hour off from the end of 2026, when Vancouver
/// stopped changing its clock. A series bounded by `COUNT` has no year of its
/// own to end in here; the definition runs on all the same.
///
/// An `UNTIL` after [`crate::vtimezone::RULES_CHECKED_UNTIL`] counts as that
/// year. A zone without a yearly rule (Jerusalem) is listed change by change,
/// up to ten years past the last year: a far `UNTIL` made every save carry
/// thousands of changes (megabytes for one in 9000), and one past the
/// bundled years fell back to the start's year alone (rounds 1 and 2 of L4).
/// The price: such a zone's listing ends in 2110, and a reader without
/// tzdata keeps its last offset after that.
pub fn series_years(
    start: DateTime<Utc>,
    recurrence: Option<&EventRecurrence>,
) -> RangeInclusive<i32> {
    let first = start.year();
    let Some(recurrence) = recurrence else {
        return first..=first;
    };
    let until = cal_core::rrule_until_instant(&recurrence.rrule).map_or(first, |u| u.year());
    let last = until.min(crate::vtimezone::RULES_CHECKED_UNTIL);
    first..=last.max(first.saturating_add(1))
}

/// A meeting someone else organizes, as the request its organizer would have
/// sent (`METHOD:REQUEST`, RFC 5546): the way Exchange takes an imported
/// invitation in as theirs (DESIGN-file-import.md, I6; live rounds ICS-3 and
/// ICS-4). The appointment as [`new_event_to_ical`] writes it — its series,
/// zone and alarms included —, with `organizer` (an address) and one
/// not-yet-answered ATTENDEE row per entry of `attendees` (`Name <address>` or
/// a bare address).
pub fn invitation_request(
    uid: &str,
    event: &NewEvent,
    organizer: &str,
    attendees: &[String],
) -> String {
    let ical = new_event_to_ical(uid, event);
    let ending = crate::ical_raw::line_ending(&ical);
    let mut people = fold(&format!("ORGANIZER:mailto:{}", organizer.trim()), ending);
    for entry in attendees {
        people.push_str(&crate::people::attendee_line(entry, ending));
    }
    // METHOD belongs to the calendar, before its components; the people to the
    // event, before its alarms.
    let ical = crate::ical_raw::insert_after_head(&ical, &fold("METHOD:REQUEST", ending));
    match ical.find("BEGIN:VEVENT") {
        Some(at) => format!(
            "{}{}",
            &ical[..at],
            crate::ical_raw::insert_after_head(&ical[at..], &people)
        ),
        None => ical,
    }
}

/// Inject the `VTIMEZONE`s that `apply_common` implies. A zoned edge is
/// written `DTSTART;TZID=<zone>` or `DTEND;TZID=<zone>`, and RFC 5545 §3.6.5
/// requires each referenced `TZID` to be DEFINED by a `VTIMEZONE` in the same
/// `VCALENDAR`. Without it iCloud can't resolve the zone to compute a
/// `COUNT`-bounded rule's Nth occurrence and silently drops the whole
/// recurrence (a "repeat 2×" event lands only on day one). The `icalendar`
/// crate has no timezone component, so we splice the generated blocks in front
/// of the first `VEVENT` (timezones must precede the components referencing
/// them): one for each zone written, once, by the name it is written under.
/// No `TZID` emitted → nothing to inject, so the string is returned unchanged
/// for all-day and bare-UTC events.
///
/// `written` is what `apply_common` answered: the zone each edge was written
/// in, `None` for one written as a UTC instant. Taking its answer, rather than
/// asking again, defines every `TZID` written and nothing else. `years` are
/// [`series_years`]: its first is the event's start year, as `apply_common`
/// took it, and a series' definition serves every year after it
/// ([`crate::vtimezone::vtimezone_spanning`], step L4). Where the later
/// years cannot be built (they leave the bundled data), the definition for
/// the start's year alone, so `vtimezone_for` and `zoned_datetime` still
/// refuse the same zones (`writable_zone`) and every `TZID` written is
/// defined.
fn with_vtimezone(
    mut ical: String,
    years: RangeInclusive<i32>,
    written: [Option<&str>; 2],
) -> String {
    let mut zones: Vec<&str> = Vec::with_capacity(2);
    for zone in written.into_iter().flatten() {
        if !zones.contains(&zone) {
            zones.push(zone);
        }
    }
    let (first, last) = (*years.start(), *years.end());
    let definitions: String = zones
        .into_iter()
        .filter_map(|tzid| {
            crate::vtimezone::vtimezone_spanning(tzid, first, last)
                .or_else(|| crate::vtimezone::vtimezone_for(tzid, first))
        })
        .collect();
    if definitions.is_empty() {
        return ical;
    }
    if let Some(pos) = ical.find("BEGIN:VEVENT") {
        ical.insert_str(pos, &definitions);
    }
    ical
}

/// How one edge of an event with times is written: as a wall time in `zone`,
/// with that zone's name, or as a UTC instant, with none
/// (DESIGN-event-time-zone.md, T4). `zone` is the edge's own (`Event::tzid`
/// for the start, `Event::end_tzid` for the end); `ref_year` is the event's
/// start year for both edges. A zone that cannot be written is said in the log
/// (decision F3) unless it is a name for UTC, which the instant says anyway.
/// Also the instant every reader takes the written value as: `instant` itself,
/// except where [`zoned_datetime`] keeps a repeated hour.
fn written_edge<'a>(
    instant: DateTime<Utc>,
    zone: Option<&'a str>,
    ref_year: i32,
    edge: &'static str,
    keeps_a_repeated_hour: bool,
) -> (DatePerhapsTime, Option<&'a str>, DateTime<Utc>) {
    let Some(tzid) = cal_core::written_zone(zone, false) else {
        return (instant.into(), None, instant);
    };
    match zoned_datetime(instant, tzid, ref_year, keeps_a_repeated_hour) {
        Ok((value, reads_as)) => (value, Some(tzid), reads_as),
        Err(why) => {
            if cal_core::read_zone(Some(tzid)).is_some() {
                tracing::warn!(
                    edge,
                    zone = tzid,
                    ?why,
                    "an edge's zone cannot be written; it goes out as a UTC instant"
                );
            }
            (instant.into(), None, instant)
        }
    }
}

/// Why [`zoned_datetime`] wrote no zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unwritten {
    /// [`crate::vtimezone::writable_zone`] refuses the zone: the literal name
    /// `UTC` (any case), one the core does not know, a year beyond the
    /// bundled data.
    Zone,
    /// The instant is the second pass of an hour the clock shows twice.
    RepeatedHour,
}

/// Render an existing event back to iCal for the update PUT.
///
/// Rebuilds the VEVENT from core fields, so it knows nothing about the copy it
/// replaces. Callers that hold that copy should use
/// [`event_to_ical_preserving`] instead: it keeps the parts of an unchanged
/// alarm that Aperio does not model — Apple's default-alert marker above all.
pub fn event_to_ical(event: &Event) -> String {
    event_to_ical_preserving(event, PriorAlarms::default())
}

/// [`event_to_ical`], with the alarms of the server's current copy in hand.
///
/// See [`PriorAlarms`] for what survives and why. `prior` is consumed because
/// each of its alarms may be claimed only once.
///
/// Like every renderer here it writes no ORGANIZER or ATTENDEE: a meeting's
/// lines are carried from the server's copy by the write path (see
/// the CalDAV adapter's `scheduling`).
pub fn event_to_ical_preserving(event: &Event, mut prior: PriorAlarms) -> String {
    let new = NewEvent {
        organized_elsewhere: false,
        organizer: None,
        title: event.title.clone(),
        description: event.description.clone(),
        location: event.location.clone(),
        start: event.start,
        end: event.end,
        all_day: event.all_day,
        recurrence: event.recurrence.clone(),
        tzid: event.tzid.clone(),
        end_tzid: event.end_tzid.clone(),
        color_label: event.color_label.clone(),
        color_hex: event.color_hex.clone(),
        reminders: event.reminders.clone(),
        sound: event.sound.clone(),
        attendees: event.attendees.clone(),
        send_invitations: event.send_invitations,
        // Only the rendering reads this; the UID comes from the id below.
        uid_to_keep: None,
        key: None,
        resumes: None,
        keeps_invitation: false,
        invites_by_file: false,
        changed_occurrences: Vec::new(),
    };
    // The iCalendar `UID` must be the bare provider UID — NOT our composite
    // `{href}|{uid}` row id. Writing the composite changes the event's UID
    // on the server: for an event whose resource name differs from its UID
    // (e.g. anything created on an iPhone), iCloud then treats the PUT as a
    // *different* event and spawns a duplicate. `decode_event_id` yields the
    // bare uid for both composite and legacy bare ids.
    let (_, uid) = decode_event_id(&event.id);
    let mut ical_ev = icalendar::Event::new();
    let written = apply_common(&mut ical_ev, uid, &new, &mut prior);
    let mut cal = ICalendar::new();
    cal.push(ical_ev.done());
    with_vtimezone(
        with_hidden_alarms(cal.to_string(), &prior.hidden),
        series_years(new.start, new.recurrence.as_ref()),
        written,
    )
}

/// `vcal` (one VEVENT, as this crate writes it) with `hidden` — the alarms the
/// read did not show — after its own alarms, as the server wrote them.
fn with_hidden_alarms(mut vcal: String, hidden: &[String]) -> String {
    if hidden.is_empty() {
        return vcal;
    }
    // The LAST `END:VEVENT` line is the one VEVENT's end: a text value cannot
    // hold a line break (this crate escapes it), so no earlier line reads so.
    if let Some(at) = vcal.rfind("\r\nEND:VEVENT\r\n") {
        vcal.insert_str(at + 2, &hidden.concat());
    }
    vcal
}

/// Render `event`, one changed occurrence, as the VEVENT that stands in for it
/// in its series' resource.
///
/// `series_id` is the series' own id (`{href}|{uid}`): an override shares its
/// master's UID. `recurrence_id` is the RECURRENCE-ID property exactly as the
/// server's copy spells it, folded lines and line endings included. It has to
/// match the master's DTSTART in kind and zone, and copying it is the one way
/// to be sure it still does. The rest is rebuilt from core fields, as for a
/// master, and keeps the alarms `prior` recognises.
///
/// Returns the VEVENT block alone, without the VCALENDAR around it, and the
/// definitions of the zones its edges name (DESIGN-event-time-zone.md, T9):
/// the block keeps the occurrence's own zones, each edge its own, as a single
/// does. The caller adds each definition the resource lacks
/// ([`crate::ical_raw::with_missing_vtimezones`]). `years` are the years
/// the resource's blocks start in: a resource defines each zone once for all
/// its blocks, so each definition serves every one of them
/// ([`definitions_spanning`]); the occurrence's own year is added.
pub fn override_to_vevent(
    event: &Event,
    series_id: &str,
    recurrence_id: &str,
    prior: PriorAlarms,
    years: RangeInclusive<i32>,
) -> RenderedOverride {
    let mut occurrence = event.clone();
    occurrence.id = series_id.to_string();
    // One occurrence carries no rule of its own.
    occurrence.recurrence = None;
    let vcal = event_to_ical_preserving(&occurrence, prior);
    let own = event.start.year();
    let vtimezones =
        definitions_spanning(&vcal, (*years.start()).min(own)..=(*years.end()).max(own));
    let begin = "BEGIN:VEVENT\r\n";
    let end = "END:VEVENT\r\n";
    // The LAST `END:VEVENT`: a text value can end in those very characters, and
    // only `END:VCALENDAR` follows the one VEVENT's own end line. Its `BEGIN`
    // comes before any text value, so the first one is the right one.
    let (Some(from), Some(to)) = (vcal.find(begin), vcal.rfind(end)) else {
        // `icalendar` always writes both lines; this is unreachable short of a
        // change in that crate, and the caller's PUT would then fail loudly.
        return RenderedOverride {
            vevent: vcal,
            vtimezones,
        };
    };
    let mut block = String::with_capacity(to + end.len() - from + recurrence_id.len() + 2);
    block.push_str(begin);
    block.push_str(recurrence_id);
    if !recurrence_id.ends_with('\n') {
        block.push_str("\r\n");
    }
    block.push_str(&vcal[from + begin.len()..to + end.len()]);
    RenderedOverride {
        vevent: block,
        vtimezones,
    }
}

/// One changed occurrence as [`override_to_vevent`] renders it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedOverride {
    /// The VEVENT block, from its `BEGIN` line to its `END` line.
    pub vevent: String,
    /// A VTIMEZONE block for each zone the block's edges name, by the name
    /// they name it; empty for an all-day occurrence or one in UTC.
    pub vtimezones: String,
}

/// The VTIMEZONE blocks `vcal` holds, each built again to serve every event
/// of `years` ([`crate::vtimezone::vtimezone_spanning`]), for a resource or
/// file that defines each zone once for all its blocks; one whose TZID
/// cannot be read again, or that cannot be built for those years, stays as
/// written.
pub(crate) fn definitions_spanning(vcal: &str, years: RangeInclusive<i32>) -> String {
    crate::ical_raw::component_ranges(vcal, "VTIMEZONE")
        .into_iter()
        .map(|range| {
            let written = &vcal[range];
            crate::ical_raw::vtimezone_tzid(written)
                .and_then(|tzid| {
                    crate::vtimezone::vtimezone_spanning(&tzid, *years.start(), *years.end())
                })
                .unwrap_or_else(|| written.to_string())
        })
        .collect()
}

/// `vcal` with each VTIMEZONE block it holds built again to serve every event
/// of `years`, in place ([`definitions_spanning`]): for a file whose series
/// names a zone its changed occurrences name too, which keeps the series'
/// definition for all of them, and for a series saved into a resource whose
/// blocks start in other years (step L4). `years` should take in the
/// series' own ([`series_years`]): a single year builds the definition for
/// that year alone.
pub fn with_definitions_spanning(vcal: &str, years: RangeInclusive<i32>) -> String {
    let mut out = String::with_capacity(vcal.len());
    let mut at = 0;
    for range in crate::ical_raw::component_ranges(vcal, "VTIMEZONE") {
        out.push_str(&vcal[at..range.start]);
        out.push_str(&definitions_spanning(&vcal[range.clone()], years.clone()));
        at = range.end;
    }
    out.push_str(&vcal[at..]);
    out
}

/// Also says which zone each edge was written in, start first (`None` for a
/// date or a UTC instant), for [`with_vtimezone`] to define.
fn apply_common<'e>(
    ical_ev: &mut icalendar::Event,
    uid: &str,
    event: &'e NewEvent,
    prior: &mut PriorAlarms,
) -> [Option<&'e str>; 2] {
    let mut written = [None, None];
    ical_ev.uid(uid);
    ical_ev.summary(&event.title);
    if let Some(desc) = &event.description {
        ical_ev.description(desc);
    }
    if let Some(loc) = &event.location {
        ical_ev.location(loc);
    }
    if event.all_day {
        // DATE values are CALENDAR days. The internal instants are local
        // midnights expressed in UTC, so the day must be read off the
        // LOCAL clock — `date_naive()` on the UTC instant would emit the
        // UTC day, which for a user east of UTC is the day BEFORE
        // (June 10 00:00 +02:00 is June 9 22:00 UTC → "June 9").
        ical_ev.starts(event.start.with_timezone(&Local).date_naive());
        // For all-day events DTEND is exclusive — RFC 5545 §3.6.1.
        // Aperio stores end as the local start-of-next-day already, so
        // the local day of `event.end` is exactly the right exclusive
        // boundary.
        ical_ev.ends(event.end.with_timezone(&Local).date_naive());
    } else {
        // Each edge keeps its own zone on write-back (DESIGN-event-time-zone.md,
        // T4): DTSTART on `tzid`, DTEND on `end_tzid`, as
        // `;TZID=<zone>:<local wall-clock>`. Else the next read flattens it to
        // a bare UTC instant and drops the zone — for a series the rule then
        // re-expands in UTC and the DST drift returns; for any event the zone
        // the provider showed is gone. UNTIL + EXDATE stay UTC `Z` (RFC 5545
        // requires UTC there), which the read side already parses. An edge
        // `zoned_datetime` refuses is written as a bare UTC instant, the other
        // edge keeping its own. A zone it cannot write (the literal `UTC`, a
        // zone the core does not know, a year beyond the bundled data) has no
        // `VTIMEZONE`, and a `TZID` nothing defines breaks RFC 5545 §3.6.5;
        // an instant in the second pass of a repeated hour would read back as
        // the first pass, an hour early (§3.3.5). A series' start keeps its
        // zone even there: its rule repeats on that wall clock, and in UTC the
        // series would drift with every clock change (see `zoned_datetime`).
        // The start's year for both edges, as `with_vtimezone` takes it.
        let ref_year = event.start.year();
        let repeats = event.recurrence.is_some();
        let (start, start_zone, start_reads_as) = written_edge(
            event.start,
            event.tzid.as_deref(),
            ref_year,
            "start",
            repeats,
        );
        // A series' start kept in a repeated hour reads back early by the
        // repeated stretch (an hour in Berlin), so its end moves with it:
        // every reader takes an occurrence's length as DTEND minus DTSTART
        // (RFC 5545 §3.8.5.3), and every occurrence keeps it. The first
        // occurrence moves as a whole; before 3b its start moved alone, and
        // every occurrence grew by that stretch (review rounds 2 and 3). Any
        // other start reads back as itself, and the end stays.
        let end_at = event.end - (event.start - start_reads_as);
        let (end, end_zone, _) =
            written_edge(end_at, event.end_tzid.as_deref(), ref_year, "end", false);
        ical_ev.starts(start);
        ical_ev.ends(end);
        written = [start_zone, end_zone];
    }
    if let Some(rec) = &event.recurrence {
        if event.all_day {
            // A series of days is excluded by days, and bounded by one (RFC
            // 5545 §3.8.5.1, §3.3.10): a UTC instant excludes nothing on a date
            // start, so other clients showed every deleted day again (200).
            ical_ev.add_property("RRULE", all_day_rule(&rec.rrule));
            for exdate in &rec.exceptions {
                ical_ev.append_multi_property(
                    DatePerhapsTime::Date(all_day_date(*exdate)).to_property("EXDATE"),
                );
            }
        } else {
            ical_ev.add_property("RRULE", &rec.rrule);
            for exdate in &rec.exceptions {
                ical_ev.add_multi_property("EXDATE", &format_utc_compact(*exdate));
            }
        }
    }
    // VALARM children — one per Reminder so iCloud's iOS / Alexa
    // bridge sees the reminders we set, and we keep their default
    // ones when we round-trip an event we read back.
    // Built first and pushed second: whether Apple's mark may come back is a
    // fact about the WHOLE set, and that is not known until every reminder has
    // been matched against the server's copy.
    let mut built = Vec::with_capacity(event.reminders.len());
    for reminder in &event.reminders {
        let Some(mut alarm) = reminder_to_alarm(reminder, &event.title) else {
            continue;
        };
        // An alarm the user left alone keeps what the server's copy said about
        // it — its own UID, its X-properties, and the exact TRIGGER text. Only
        // DESCRIPTION is ours, because it is the title we are writing.
        let claimed = prior.claim(reminder);
        if let Some(idx) = claimed {
            let kept = &prior.alarms[idx];
            for prop in &kept.properties {
                alarm.append_property(prop.clone());
            }
            for prop in &kept.multi_properties {
                alarm.append_multi_property(prop.clone());
            }
        }
        built.push((alarm, claimed));
    }
    // Apple's mark says "this is the ACCOUNT's default alert". It survives only
    // an edit that left the alarms alone: every alarm the server had claimed,
    // and none added beside them. The moment the set changes it is the user's
    // choice, not the account's default — and handing a changed set back still
    // marked invites the account to "repair" it into what its default says,
    // which would resurrect a reminder the user had just deleted.
    let set_untouched =
        !built.is_empty() && built.iter().all(|(_, c)| c.is_some()) && prior.all_claimed();
    for (mut alarm, claimed) in built {
        if set_untouched {
            if let Some(marker) = claimed.and_then(|i| prior.alarms[i].default_marker.clone()) {
                alarm.append_property(marker);
            }
        }
        ical_ev.alarm(alarm);
    }
    // The mark sits on the VEVENT as well, where it speaks for all of them.
    if set_untouched {
        if let Some(marker) = prior.event_marker.clone() {
            ical_ev.append_property(marker);
        }
    }
    // No ORGANIZER or ATTENDEE here. On an RFC 6638 server they are the
    // invitation itself, so the write path carries them from the server's
    // copy instead of rebuilding them (see `adapter_caldav::scheduling`).
    // RFC 7986 COLOR. `color_hex` is only ever `Some` when the provider is
    // meant to store the color natively: the host resolves the event's color
    // label to a hex for color-capable calendars and leaves it `None` for
    // non-capable ones, and the adapter clears it for iCloud (which would
    // email attendees on a COLOR-bearing PUT). So emitting unconditionally
    // here is safe.
    if let Some(hex) = &event.color_hex {
        ical_ev.add_property("COLOR", hex);
    }
    // DTSTAMP is mandatory per RFC 5545 — icalendar adds it
    // automatically on serialise.
    written
}

/// Translate a `cal_core::Reminder` into a VALARM component. Returns
/// `None` for kinds that have no iCal equivalent (currently only
/// `AppStart` — that's an Aperio-local concept the server has no
/// place for, and forging a fake VALARM would mislead the bridge
/// devices).
pub fn reminder_to_alarm(reminder: &Reminder, fallback_summary: &str) -> Option<icalendar::Alarm> {
    use icalendar::{Alarm, Trigger};

    let summary = if fallback_summary.is_empty() {
        "Aperio reminder".to_string()
    } else {
        fallback_summary.to_string()
    };

    match &reminder.kind {
        ReminderKind::Relative { minutes_before } => {
            // chrono::Duration is what icalendar's Trigger consumes.
            // Convert our minutes_before (positive = before) to the
            // signed iCal duration (negative = before).
            let dur = chrono::Duration::minutes(-*minutes_before);
            Some(Alarm::display(&summary, Trigger::from(dur)).done())
        }
        ReminderKind::RelativeToEnd { minutes_before } => {
            // `TRIGGER;RELATED=END:-PT5M` — five minutes before the end.
            let dur = chrono::Duration::minutes(-*minutes_before);
            Some(
                Alarm::display(
                    &summary,
                    Trigger::Duration(dur, Some(icalendar::Related::End)),
                )
                .done(),
            )
        }
        ReminderKind::Absolute { at } => Some(Alarm::display(&summary, Trigger::from(*at)).done()),
        ReminderKind::Email { minutes_before } => {
            // icalendar 0.16 doesn't expose a typed `Alarm::email`
            // constructor yet (the source carries a TODO). We build
            // a DISPLAY alarm and override ACTION to EMAIL by hand
            // so the wire format still says ACTION:EMAIL.
            let dur = chrono::Duration::minutes(-*minutes_before);
            let mut alarm = Alarm::display(&summary, Trigger::from(dur));
            alarm.add_property("ACTION", "EMAIL");
            Some(alarm.done())
        }
        ReminderKind::AppStart => None,
    }
}

/// The form a master's `DTSTART` or `DTEND` takes. A `RECURRENCE-ID` MUST use
/// the value type of the first (RFC 5545 §3.8.4.4), because that is how every
/// client matches the exception to an occurrence of the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotForm {
    /// `;VALUE=DATE:` — an all-day series. Its days are the reader's calendar
    /// days (48a), and a DATE names one of them on every device.
    Date,
    /// `;TZID=<name>:` — the name as the master spells it, which is the only
    /// one guaranteed to resolve against a VTIMEZONE in this same resource.
    Zoned(String),
    /// A bare value ending in `Z`.
    Utc,
    /// A bare value with no zone at all: read as UTC by `datetime_to_utc`, and
    /// expanded in UTC by the views, so it round-trips exactly.
    Floating,
}

/// Why a slot cannot be named in the master's own form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotRefusal {
    /// The master has no `DTSTART` at all.
    NoStart,
    /// Its zone is one neither this build nor the resource defines in full,
    /// so the value would name an instant nobody can compute back; or one
    /// only the resource defines, whose occurrence Aperio places elsewhere
    /// than a reader expanding the series on that definition
    /// ([`ZoneDefinitions::expands_alike`]), so the value would name no
    /// occurrence there.
    UnknownZone(String),
    /// The local time the slot falls on happens twice (the autumn overlap) or
    /// not at all (the spring gap), so the value would not read back as this
    /// slot — and the exception would drift to another occurrence, or to none.
    AmbiguousLocalTime,
}

/// The wall time the line `name` of the master names, where it names one.
fn wall_of(master_block: &str, name: &str) -> Option<NaiveDateTime> {
    let line = component_lines(master_block)
        .into_iter()
        .find(|l| l.name == name)?;
    NaiveDateTime::parse_from_str(line.value.trim_end(), "%Y%m%dT%H%M%S").ok()
}

/// The form of the line `name` of the master VEVENT in `master_block`.
pub fn time_form(master_block: &str, name: &str) -> Option<SlotForm> {
    let line = component_lines(master_block)
        .into_iter()
        .find(|l| l.name == name)?;
    if line
        .param("VALUE")
        .is_some_and(|v| v.eq_ignore_ascii_case("DATE"))
    {
        return Some(SlotForm::Date);
    }
    if let Some(tzid) = line.param("TZID") {
        return Some(SlotForm::Zoned(tzid.to_string()));
    }
    Some(if line.value.trim_end().ends_with('Z') {
        SlotForm::Utc
    } else {
        SlotForm::Floating
    })
}

/// The `RECURRENCE-ID` property line naming `slot`, in the form the master's
/// own `DTSTART` uses, folded with `ending`.
///
/// The master's line is the only honest source. The edit being written carries
/// `recurrence: null` by then, so its zone is gone; a server may spell a zone
/// in a way Aperio would not re-emit; and a `TZID` must resolve against a
/// VTIMEZONE already in THIS resource, which copying the name guarantees and
/// inventing one does not; it is quoted where it holds a colon, a semicolon
/// or a comma, as an Outlook display name does. A name neither tzdata nor
/// the Windows table knows is read through that VTIMEZONE: `zones` holds the
/// resource's definitions (step L3; before, such a slot was refused as
/// `unknown-zone` until the master had been saved once on a named zone).
/// Only where Aperio's expansion and the definition's meet at `slot`
/// ([`ZoneDefinitions::expands_alike`], with the device's zone as the
/// readers pass it): Aperio placed the slot on the clock its reader names
/// for the definition, and a reader without tzdata expands the master on the
/// definition itself. Only `TZID` and `VALUE` are carried
/// over: any other parameter the master's `DTSTART` happens to have belongs
/// to a DTSTART, and copying it onto a RECURRENCE-ID would invent a
/// property. `RANGE` is never written — "this and all following" is the
/// split path, not an exception.
///
/// The minted value is read back the way the reader reads it and must answer
/// `slot` again; where it cannot, this refuses rather than writing an
/// exception that names a different occurrence on the next read.
pub fn mint_recurrence_id(
    master_block: &str,
    slot: DateTime<Utc>,
    ending: &str,
    zones: &ZoneDefinitions,
) -> Result<String, SlotRefusal> {
    let line = ("RECURRENCE-ID", "DTSTART");
    occurrence_line(line, master_block, slot, ending, zones)
}

/// The line `name` of one occurrence, a `RECURRENCE-ID`, `DTSTART` or `DTEND`, for the
/// instant `slot`, in the form the line `like` of its master uses. What holds for
/// [`mint_recurrence_id`] holds for each of them.
pub fn occurrence_line(
    (name, like): (&str, &str),
    master_block: &str,
    slot: DateTime<Utc>,
    ending: &str,
    zones: &ZoneDefinitions,
) -> Result<String, SlotRefusal> {
    let line = match time_form(master_block, like).ok_or(SlotRefusal::NoStart)? {
        SlotForm::Date => {
            // The same day `exdate_line` writes: an all-day instant is local
            // midnight, so the UTC date is the day before west of the clock.
            let day = slot.with_timezone(&Local).date_naive();
            if naive_date_to_utc(day) != slot {
                return Err(SlotRefusal::AmbiguousLocalTime);
            }
            format!("{name};VALUE=DATE:{}", day.format("%Y%m%d"))
        }
        SlotForm::Zoned(tzid) => {
            // As the reader resolves it: a name in any case, a Windows id
            // (TODO: „RECURRENCE-ID mit Windows-TZID wird abgelehnt“), else
            // the resource's own definition. The TZID is written as the
            // series spells it.
            let naive = match named_zone(&tzid) {
                Some(tz) => {
                    let naive = tz.wall(slot);
                    if tz.to_utc(naive, cal_core::WallPolicy::Strict) != Some(slot) {
                        return Err(SlotRefusal::AmbiguousLocalTime);
                    }
                    naive
                }
                None => {
                    let wall = zones.wall_alone(&tzid, slot).map_err(|why| match why {
                        WallRefusal::Undefined => SlotRefusal::UnknownZone(tzid.clone()),
                        WallRefusal::NotAlone => SlotRefusal::AmbiguousLocalTime,
                    })?;
                    // The device as the readers that placed `slot` name it.
                    let alike = wall_of(master_block, like).is_some_and(|first| {
                        zones.expands_alike(&tzid, first, slot, device_zone())
                    });
                    if !alike {
                        return Err(SlotRefusal::UnknownZone(tzid));
                    }
                    wall
                }
            };
            format!(
                "{name};TZID={}:{}",
                crate::ical_raw::param_value(&tzid),
                naive.format("%Y%m%dT%H%M%S")
            )
        }
        SlotForm::Utc => format!("{name}:{}", format_utc_compact(slot)),
        SlotForm::Floating => format!("{name}:{}", slot.naive_utc().format("%Y%m%dT%H%M%S")),
    };
    Ok(fold(&line, ending))
}

pub fn format_utc_compact(dt: DateTime<Utc>) -> String {
    dt.format("%Y%m%dT%H%M%SZ").to_string()
}

/// A `DTSTART`/`DTEND` value carrying its IANA zone (`;TZID=<zone>:<local
/// wall-clock>`), so a zoned edge round-trips with its zone intact.
///
/// Refused for a zone [`crate::vtimezone::writable_zone`] refuses — the same
/// zones `vtimezone_for` writes no definition for —, and for an instant in
/// the second pass of an hour the clock shows twice (in autumn, 02:30 winter
/// time in Berlin): every reader takes such a wall time as its first pass
/// (RFC 5545 §3.3.5), an hour early, so the edge would move. The caller then
/// writes a plain UTC instant rather than a TZID nothing defines or a time
/// that reads back as another.
///
/// `keeps_a_repeated_hour` writes the wall time anyway: a series' start,
/// whose rule repeats on that clock. Every reader, Aperio's expansion
/// included, reads that one start as the first pass, as Aperio wrote it
/// before; in UTC the whole series would repeat on UTC.
///
/// Also the instant every reader takes the value as: `instant`, or the first
/// pass of a kept repeated hour.
fn zoned_datetime(
    instant: DateTime<Utc>,
    tzid: &str,
    ref_year: i32,
    keeps_a_repeated_hour: bool,
) -> Result<(DatePerhapsTime, DateTime<Utc>), Unwritten> {
    let tz = crate::vtimezone::writable_zone(tzid, ref_year).ok_or(Unwritten::Zone)?;
    let wall = tz.wall(instant);
    let reads_as = tz.to_utc(wall, cal_core::WallPolicy::Rfc5545);
    if !keeps_a_repeated_hour && reads_as != Some(instant) {
        return Err(Unwritten::RepeatedHour);
    }
    let value = DatePerhapsTime::DateTime(icalendar::CalendarDateTime::WithTimezone {
        date_time: wall,
        tzid: tzid.to_string(),
    });
    Ok((value, reads_as.unwrap_or(instant)))
}

/// Parse an RFC 7986 `COLOR` property value into a normalised `#rrggbb`
/// transport hex. Accepts `#RGB` / `#RRGGBB` hex (case-insensitive, `#RGB`
/// expanded) — what Aperio itself writes — and a known CSS3 color keyword
/// (the format RFC 7986 actually prescribes). Anything else returns `None`,
/// so an unrecognised value is dropped rather than guessed at.
fn parse_color(raw: &str) -> Option<String> {
    let s = raw.trim();
    if let Some(body) = s.strip_prefix('#') {
        return normalise_hex(body);
    }
    css3_name_to_hex(&s.to_ascii_lowercase()).map(|h| h.to_string())
}

/// Validate + normalise the body of a hex color (no leading `#`) to lowercase
/// `#rrggbb`. `RGB` shorthand expands to `RRGGBB`.
fn normalise_hex(body: &str) -> Option<String> {
    let body = body.trim();
    let expanded = match body.len() {
        3 => body.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => body.to_string(),
        _ => return None,
    };
    if !expanded.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", expanded.to_ascii_lowercase()))
}

/// Map a CSS3 color keyword (already lowercased) to its `#rrggbb` hex. Covers
/// the common keywords; unknown names return `None`. RFC 7986 says `COLOR`
/// carries a CSS3 name, but Aperio always writes hex, so this only matters for
/// a color a *foreign* client wrote.
fn css3_name_to_hex(name: &str) -> Option<&'static str> {
    Some(match name {
        "black" => "#000000",
        "silver" => "#c0c0c0",
        "gray" | "grey" => "#808080",
        "white" => "#ffffff",
        "maroon" => "#800000",
        "red" => "#ff0000",
        "purple" => "#800080",
        "fuchsia" | "magenta" => "#ff00ff",
        "green" => "#008000",
        "lime" => "#00ff00",
        "olive" => "#808000",
        "yellow" => "#ffff00",
        "navy" => "#000080",
        "blue" => "#0000ff",
        "teal" => "#008080",
        "aqua" | "cyan" => "#00ffff",
        "orange" => "#ffa500",
        "tomato" => "#ff6347",
        "coral" => "#ff7f50",
        "gold" => "#ffd700",
        "salmon" => "#fa8072",
        "crimson" => "#dc143c",
        "pink" => "#ffc0cb",
        "hotpink" => "#ff69b4",
        "indigo" => "#4b0082",
        "violet" => "#ee82ee",
        "skyblue" => "#87ceeb",
        "cornflowerblue" => "#6495ed",
        "royalblue" => "#4169e1",
        "steelblue" => "#4682b4",
        "turquoise" => "#40e0d0",
        "seagreen" => "#2e8b57",
        "forestgreen" => "#228b22",
        "limegreen" => "#32cd32",
        "olivedrab" => "#6b8e23",
        "chocolate" => "#d2691e",
        "brown" => "#a52a2a",
        "tan" => "#d2b48c",
        "khaki" => "#f0e68c",
        "lavender" => "#e6e6fa",
        "plum" => "#dda0dd",
        "orchid" => "#da70d6",
        "slategray" | "slategrey" => "#708090",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    /// One splitter for every CalDAV id: event, task and contact ids all use
    /// the composite `{href}|{uid}` shape, and a bare UID stays whole.
    #[test]
    fn decode_event_id_splits_the_composite_form() {
        assert_eq!(decode_event_id("todo-1@aperio"), (None, "todo-1@aperio"));
        // Splits at the first pipe; the href can be any of the URL shapes a
        // server might hand back.
        assert_eq!(
            decode_event_id("/calendars/alice/tasks/EE.ics|todo-1@aperio"),
            (Some("/calendars/alice/tasks/EE.ics"), "todo-1@aperio"),
        );
        assert_eq!(
            decode_event_id("/addressbooks/alice/main/abc.vcf|abc@aperio"),
            (Some("/addressbooks/alice/main/abc.vcf"), "abc@aperio"),
        );
        // An empty href is no href.
        assert_eq!(decode_event_id("|abc@aperio"), (None, "|abc@aperio"));
    }

    /// A changed occurrence without guests of its own follows a series
    /// invited by file (review round 2, finding 3).
    #[test]
    fn an_occurrence_follows_its_series_invited_by_file() {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VEVENT\r\nUID:s-1\r\nSUMMARY:Weekly\r\nDTSTART:20261207T090000Z\r\nDTEND:20261207T100000Z\r\n\
RRULE:FREQ=WEEKLY;COUNT=4\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:ana@example.org\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:s-1\r\nRECURRENCE-ID:20261214T090000Z\r\nSUMMARY:Weekly, later\r\n\
DTSTART:20261214T110000Z\r\nDTEND:20261214T120000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|e| e.invites_by_file), "{events:?}");
        // A plain series leaves its occurrences alone.
        let plain = body.replace(
            "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:ana@example.org\r\n",
            "",
        );
        let events = parse_calendar_data(&plain, "cal-1").unwrap();
        assert!(events.iter().all(|e| !e.invites_by_file), "{events:?}");
    }

    /// Attendees and no ORGANIZER: a meeting whose invitations the user
    /// sends as a file (DESIGN-invitation-file.md, M1). An organizer, or no
    /// attendees, is anything but.
    #[test]
    fn attendees_without_an_organizer_read_as_invited_by_file() {
        let block = |people: &str| {
            format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\nBEGIN:VEVENT\r\n\
                 UID:f-1\r\nSUMMARY:Planning\r\nDTSTART:20261214T090000Z\r\n\
                 DTEND:20261214T100000Z\r\n{people}END:VEVENT\r\nEND:VCALENDAR\r\n"
            )
        };
        let rows = "ATTENDEE;CN=Ana;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:ana@example.org\r\n";
        let by_file = parse_calendar_data(&block(rows), "cal-1").unwrap();
        assert!(by_file[0].invites_by_file);
        assert!(by_file[0].organizer.is_none());
        assert_eq!(by_file[0].attendees.len(), 1);

        let meeting = parse_calendar_data(
            &block(&format!("ORGANIZER:mailto:boss@example.com\r\n{rows}")),
            "cal-1",
        )
        .unwrap();
        assert!(!meeting[0].invites_by_file);
        let plain = parse_calendar_data(&block(""), "cal-1").unwrap();
        assert!(!plain[0].invites_by_file);
    }

    #[test]
    fn maps_organizer_and_attendee_partstats() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:mtg-1@aperio\r
SUMMARY:Planning\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
ORGANIZER;CN=The Boss:mailto:boss@example.com\r
ATTENDEE;CN=The Boss;PARTSTAT=ACCEPTED:mailto:boss@example.com\r
ATTENDEE;CN=Me;PARTSTAT=NEEDS-ACTION:mailto:me@example.com\r
ATTENDEE;PARTSTAT=DECLINED:mailto:skeptic@example.com\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        let ev = &events[0];
        assert_eq!(ev.organizer.as_deref(), Some("boss@example.com"));
        // Flat editable list: "Name <email>" when CN present, else bare; never
        // the organizer, whose ATTENDEE is the one with ORGANIZER's address
        // (decision 67a).
        assert_eq!(ev.attendees, ["Me <me@example.com>", "skeptic@example.com"]);
        assert_eq!(ev.attendee_responses.len(), 2);
        assert_eq!(ev.attendee_responses[0].status, AttendeeStatus::NeedsAction);
        assert_eq!(ev.attendee_responses[1].status, AttendeeStatus::Declined);
        assert_eq!(ev.attendee_responses[0].name.as_deref(), Some("Me"));
        // Not yet known to be the account's: that takes its own address.
        assert!(ev.organized_elsewhere);
    }

    /// The organizer's ATTENDEE matches ORGANIZER whatever its case and
    /// `mailto:` spelling.
    #[test]
    fn the_organizers_attendee_goes_whatever_its_spelling() {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:mtg-2@aperio\r\n\
DTSTART:20260520T080000Z\r\nDTEND:20260520T090000Z\r\n\
ORGANIZER:MAILTO:Boss@Example.com\r\n\
ATTENDEE;PARTSTAT=ACCEPTED:mailto:boss@example.com\r\n\
ATTENDEE;PARTSTAT=ACCEPTED:mailto:bob@example.com\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        assert_eq!(events[0].attendees, ["bob@example.com"]);
    }

    /// Whether the account organizes an event takes its own addresses (RFC
    /// 6638 calendar-user-address-set): it organizes the event whose ORGANIZER
    /// is any of them, not only the first.
    #[test]
    fn the_account_organizes_what_its_address_organizes() {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:mtg-3@aperio\r\n\
DTSTART:20260520T080000Z\r\nDTEND:20260520T090000Z\r\n\
ORGANIZER:mailto:me@example.com\r\nATTENDEE:mailto:bob@example.com\r\n\
END:VEVENT\r\nBEGIN:VEVENT\r\nUID:own@aperio\r\n\
DTSTART:20260520T080000Z\r\nDTEND:20260520T090000Z\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";
        let own = |list: &[&str]| {
            OwnIdentity::from_hrefs(
                &list.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
                &url::Url::parse("https://dav.example.com/principals/me/").unwrap(),
            )
        };
        let read =
            |identity: &OwnIdentity| parse_calendar_data_as(body, "cal-1", None, identity).unwrap();
        let events = read(&own(&["mailto:ME@example.com"]));
        assert!(
            !events[0].organized_elsewhere,
            "its ORGANIZER is the account"
        );
        assert!(
            !events[1].organized_elsewhere,
            "no organizer: the account's own"
        );
        let events = read(&own(&["mailto:me@alias.example", "mailto:me@example.com"]));
        assert!(
            !events[0].organized_elsewhere,
            "its ORGANIZER is the account's second address"
        );
        let events = read(&own(&["mailto:someone@example.com"]));
        assert!(events[0].organized_elsewhere);
        let events = read(&OwnIdentity::default());
        assert!(
            events[0].organized_elsewhere,
            "none reported: not confirmed"
        );
        assert!(!events[1].organized_elsewhere);
    }

    #[test]
    fn a_principal_spelled_organizer_is_the_accounts() {
        let events =
            parse_calendar_data_as(ICLOUD_MEETING, "cal-1", None, &icloud_identity()).unwrap();
        assert_eq!(events[0].organizer.as_deref(), Some("toni@example.org"));
        assert_eq!(events[0].attendees, ["Bob Guest <bob@example.net>"]);
        assert_eq!(events[0].attendee_responses.len(), 1);
        assert!(!events[0].organized_elsewhere);
        // Another account sees the same copy as someone else's meeting.
        let other = OwnIdentity::from_hrefs(
            &["/zZ9/principal/".into(), "mailto:bob@example.net".into()],
            &url::Url::parse("https://p42-caldav.icloud.com/9999/principal/").unwrap(),
        );
        let events = parse_calendar_data_as(ICLOUD_MEETING, "cal-1", None, &other).unwrap();
        assert!(events[0].organized_elsewhere);
    }

    /// The read decides by the ORGANIZER line itself, as the write does: its
    /// principal path names the account even when its EMAIL is an alias the
    /// server did not list. And on the account's own meeting a row naming
    /// another of its addresses is not a guest either.
    #[test]
    fn the_read_knows_the_account_by_the_organizer_line_itself() {
        let body = ICLOUD_MEETING
            .replace(
                "ORGANIZER;CN=Toni Barth;EMAIL=toni@example.org:/aB1/principal/",
                "ORGANIZER;CN=Toni Barth;EMAIL=alias@me.example:/aB1/principal/",
            )
            .replace(
                "SEQUENCE:0\r\n",
                "ATTENDEE;CN=Toni;PARTSTAT=ACCEPTED:urn:uuid:1974\r\nSEQUENCE:0\r\n",
            );
        let events = parse_calendar_data_as(&body, "cal-1", None, &icloud_identity()).unwrap();
        assert!(
            !events[0].organized_elsewhere,
            "the principal path is the account's"
        );
        assert_eq!(events[0].attendees, ["Bob Guest <bob@example.net>"]);
        // Without the account's addresses nothing is known about it.
        let events = parse_calendar_data(&body, "cal-1").unwrap();
        assert!(events[0].organized_elsewhere);
    }

    fn instant(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    /// Outlook and Teams name a zone by its Windows id. The reader takes it as
    /// its tzdata zone, for every instant and as the series' zone; before, it
    /// read the wall-clock times as UTC, an hour or two off. No VTIMEZONE here:
    /// a server may keep the event without it, and the table alone answers.
    #[test]
    fn a_windows_zone_id_reads_as_its_tzdata_zone() {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:teams-1\r\nSUMMARY:Jour fixe\r\n\
DTSTART;TZID=W. Europe Standard Time:20261116T100000\r\n\
DTEND;TZID=W. Europe Standard Time:20261116T103000\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\n\
EXDATE;TZID=W. Europe Standard Time:20261123T100000\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = parse_calendar_data(body, "cal").unwrap();
        assert_eq!(events[0].start, instant("2026-11-16T09:00:00Z"));
        assert_eq!(events[0].end, instant("2026-11-16T09:30:00Z"));
        let recurrence = events[0].recurrence.as_ref().unwrap();
        assert_eq!(events[0].tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(events[0].end_tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(recurrence.exceptions, [instant("2026-11-23T09:00:00Z")]);
    }

    /// Outlook's "Customized Time Zone": Berlin's clock under a name of its
    /// own, which only the body defines.
    const CUSTOM_ZONE: &str = "BEGIN:VTIMEZONE\r\nTZID:Customized Time Zone\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n";

    /// A calendar of `CUSTOM_ZONE` and `events`.
    fn in_custom_zone(events: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{CUSTOM_ZONE}{events}END:VCALENDAR\r\n")
    }

    /// Read `body` on the device zone `device`.
    fn read_on(body: &str, device: Option<&str>) -> Vec<Event> {
        parse_calendar_data_on(body, "cal", None, &OwnIdentity::default(), device).unwrap()
    }

    /// A zone only the body defines resolves by its VTIMEZONE and is named by
    /// the zone that runs its clock, the device's zone first (decision F5): a
    /// device in Berlin reads Berlin, one in Paris Paris, one without a zone
    /// the core's first, Budapest. Singles and series alike, on both edges;
    /// the instants stay as the definition gives them.
    #[test]
    fn a_zone_only_the_body_defines_is_named_by_its_clock() {
        let body = in_custom_zone(
            "BEGIN:VEVENT\r\nUID:custom-1\r\nSUMMARY:Sommerfest\r\n\
DTSTART;TZID=Customized Time Zone:20260701T180000\r\n\
DTEND;TZID=Customized Time Zone:20260701T220000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:custom-2\r\nSUMMARY:Jour fixe\r\n\
DTSTART;TZID=Customized Time Zone:20260706T090000\r\n\
DTEND;TZID=Customized Time Zone:20260706T093000\r\n\
RRULE:FREQ=WEEKLY\r\n\
END:VEVENT\r\n",
        );
        for (device, zone) in [
            (Some("Europe/Berlin"), "Europe/Berlin"),
            (Some("Europe/Paris"), "Europe/Paris"),
            (None, "Europe/Budapest"),
        ] {
            let events = read_on(&body, device);
            assert_eq!(events.len(), 2);
            for event in &events {
                assert_eq!(event.tzid.as_deref(), Some(zone), "{}", event.title);
                assert_eq!(event.end_tzid.as_deref(), Some(zone), "{}", event.title);
            }
            assert_eq!(events[0].start, instant("2026-07-01T16:00:00Z"));
            assert_eq!(events[0].end, instant("2026-07-01T20:00:00Z"));
            assert_eq!(events[1].start, instant("2026-07-06T07:00:00Z"));
            assert!(events[1].recurrence.is_some());
        }
    }

    /// Each edge is named on its own, both from the event's start: an end in
    /// the defined zone beside a start in Berlin, a missing end with the
    /// start's, a changed occurrence's as any event's (T9, 4c). An all-day
    /// event carries none (46a), and the occurrence's slot is the
    /// definition's instant.
    #[test]
    fn each_edge_of_a_defined_zone_is_named_and_all_day_has_none() {
        let body = in_custom_zone(
            "BEGIN:VEVENT\r\nUID:mixed\r\nSUMMARY:Gemischt\r\n\
DTSTART;TZID=Europe/Berlin:20260701T180000\r\n\
DTEND;TZID=Customized Time Zone:20260701T220000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:open\r\nSUMMARY:Ohne Ende\r\n\
DTSTART;TZID=Customized Time Zone:20260702T180000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:day\r\nSUMMARY:Ganztag\r\n\
DTSTART;VALUE=DATE:20260703\r\n\
DTEND;TZID=Customized Time Zone:20260704T000000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series\r\nSUMMARY:Serie\r\n\
DTSTART;TZID=Customized Time Zone:20260706T090000\r\n\
DTEND;TZID=Customized Time Zone:20260706T093000\r\n\
RRULE:FREQ=WEEKLY\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series\r\nSUMMARY:Verschoben\r\n\
RECURRENCE-ID;TZID=Customized Time Zone:20260713T090000\r\n\
DTSTART;TZID=Customized Time Zone:20260713T100000\r\n\
DTEND;TZID=Customized Time Zone:20260713T103000\r\n\
END:VEVENT\r\n",
        );
        let events = read_on(&body, Some("Europe/Berlin"));
        let by_title = |title: &str| events.iter().find(|e| e.title == title).unwrap();
        let zones = |e: &Event| (e.tzid.clone(), e.end_tzid.clone());
        let berlin = Some("Europe/Berlin".to_string());
        assert_eq!(
            zones(by_title("Gemischt")),
            (berlin.clone(), berlin.clone())
        );
        assert_eq!(
            zones(by_title("Ohne Ende")),
            (berlin.clone(), berlin.clone())
        );
        assert_eq!(zones(by_title("Ganztag")), (None, None));
        let moved = by_title("Verschoben");
        assert_eq!(zones(moved), (berlin.clone(), berlin.clone()));
        assert!(
            moved.id.ends_with("::rid::2026-07-13T07:00:00Z"),
            "{}",
            moved.id
        );
        assert_eq!(moved.start, instant("2026-07-13T08:00:00Z"));
    }

    /// A clock no zone runs keeps its name, as before F5: a save writes that
    /// edge in UTC and says so in the log. A clock that reads +00:00
    /// throughout is no zone, as a `TZID=UTC` reads, even where the device's
    /// zone runs it.
    #[test]
    fn a_defined_clock_no_zone_runs_keeps_its_name_and_utc_is_no_zone() {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VTIMEZONE\r\nTZID:Krumm\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T000000\r\nTZOFFSETFROM:+0317\r\nTZOFFSETTO:+0317\r\nEND:STANDARD\r\n\
END:VTIMEZONE\r\n\
BEGIN:VTIMEZONE\r\nTZID:Null\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T000000\r\nTZOFFSETFROM:+0000\r\nTZOFFSETTO:+0000\r\nEND:STANDARD\r\n\
END:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:odd\r\nSUMMARY:Krumm\r\n\
DTSTART;TZID=Krumm:20260701T180000\r\n\
DTEND;TZID=Krumm:20260701T190000\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:null\r\nSUMMARY:Null\r\n\
DTSTART;TZID=Null:20260701T180000\r\n\
DTEND;TZID=Null:20260701T190000\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = read_on(body, Some("Africa/Abidjan"));
        assert_eq!(events[0].tzid.as_deref(), Some("Krumm"));
        assert_eq!(events[0].end_tzid.as_deref(), Some("Krumm"));
        assert_eq!(events[0].start, instant("2026-07-01T14:43:00Z"));
        assert_eq!(
            (events[1].tzid.as_deref(), events[1].end_tzid.as_deref()),
            (None, None)
        );
        assert_eq!(events[1].start, instant("2026-07-01T18:00:00Z"));
    }

    /// A series read in a defined zone saves on the zone that was named, with
    /// Aperio's own VTIMEZONE for it, and reads back the same: the server
    /// then holds a zone every reader knows instead of UTC (F5).
    #[test]
    fn a_series_in_a_defined_zone_saves_on_the_zone_named_for_it() {
        let body = in_custom_zone(
            "BEGIN:VEVENT\r\nUID:custom-2\r\nSUMMARY:Jour fixe\r\n\
DTSTART;TZID=Customized Time Zone:20260706T090000\r\n\
DTEND;TZID=Customized Time Zone:20260706T093000\r\n\
RRULE:FREQ=WEEKLY\r\n\
END:VEVENT\r\n",
        );
        let ev = read_on(&body, Some("Europe/Berlin")).remove(0);
        let ical = event_to_ical(&ev);
        assert!(
            ical.contains("DTSTART;TZID=Europe/Berlin:20260706T090000"),
            "{ical}"
        );
        assert!(
            ical.contains("DTEND;TZID=Europe/Berlin:20260706T093000"),
            "{ical}"
        );
        assert_eq!(ical.matches("BEGIN:VTIMEZONE").count(), 1, "{ical}");
        assert!(!ical.contains("Customized"), "{ical}");
        let again = read_on(&ical, Some("Europe/Paris")).remove(0);
        assert_eq!((again.start, again.end), (ev.start, ev.end));
        assert_eq!(
            (again.tzid.as_deref(), again.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );
    }

    /// A file names a defined zone the same way (F4 then keeps that name).
    #[test]
    fn a_file_names_a_defined_zone_by_its_clock() {
        let body = in_custom_zone(
            "BEGIN:VEVENT\r\nUID:custom-1\r\nSUMMARY:Sommerfest\r\n\
DTSTART;TZID=Customized Time Zone:20260701T180000\r\n\
DTEND;TZID=Customized Time Zone:20260701T220000\r\n\
END:VEVENT\r\n",
        );
        let file = read_calendar_file_on(&body, Some("Europe/Paris")).unwrap();
        assert_eq!(file.events[0].tzid.as_deref(), Some("Europe/Paris"));
        assert_eq!(file.events[0].end_tzid.as_deref(), Some("Europe/Paris"));
        assert_eq!(file.events[0].start, instant("2026-07-01T16:00:00Z"));
    }

    /// RFC 6638 §7.1: `SCHEDULE-AGENT` says who sends the scheduling
    /// messages. Measured in live round 6 — an invitation imported from a
    /// `.ics` file carries `CLIENT` on its organizer and `NONE` on the
    /// account's own row, and iCloud then sent neither the reply to an answer
    /// nor the cancellation on a delete. The surfaces promise a message only
    /// when nothing in the resource says the server stays out.
    #[test]
    fn a_schedule_agent_says_the_server_stays_out() {
        // Nothing said: the RFC's default, and every invitation that arrived
        // through the server itself.
        let events =
            parse_calendar_data_as(ICLOUD_INVITATION, "cal-1", None, &icloud_identity()).unwrap();
        assert!(!events[0].scheduling_silenced, "a plain invitation");

        // On the ORGANIZER line, as the imported copy carries it.
        let imported = ICLOUD_INVITATION.replace(
            "EMAIL=boss@example.net:mailto:boss@example.net",
            "EMAIL=boss@example.net;SCHEDULE-AGENT=CLIENT:mailto:boss@example.net",
        );
        let events = parse_calendar_data_as(&imported, "cal-1", None, &icloud_identity()).unwrap();
        assert!(
            events[0].scheduling_silenced,
            "SCHEDULE-AGENT=CLIENT on the organizer",
        );

        // On the ACCOUNT's own attendee row, which is what silences its reply.
        // The anchor sits on the FOLDED half of that row, so this also shows
        // the parameter being read after the line is joined again.
        let own_row = ICLOUD_INVITATION.replace(
            "ROLE=REQ-PARTICIPANT:/aB1/principal/",
            "ROLE=REQ-PARTICIPANT;SCHEDULE-AGENT=NONE:/aB1/principal/",
        );
        assert_ne!(
            own_row, ICLOUD_INVITATION,
            "the account's row was rewritten"
        );
        let events = parse_calendar_data_as(&own_row, "cal-1", None, &icloud_identity()).unwrap();
        assert!(
            events[0].scheduling_silenced,
            "SCHEDULE-AGENT=NONE on the account's row",
        );
        // Another account's row says nothing about this account's messages.
        let stranger = OwnIdentity::from_hrefs(
            &["mailto:someone@example.com".into()],
            &url::Url::parse("https://p42-caldav.icloud.com/9999/principal/").unwrap(),
        );
        let events = parse_calendar_data_as(&own_row, "cal-1", None, &stranger).unwrap();
        assert!(!events[0].scheduling_silenced, "another attendee's row");

        // The explicit default reads as the default, in any case.
        let server = ICLOUD_INVITATION.replace(
            "EMAIL=boss@example.net:mailto:boss@example.net",
            "EMAIL=boss@example.net;SCHEDULE-AGENT=server:mailto:boss@example.net",
        );
        let events = parse_calendar_data_as(&server, "cal-1", None, &icloud_identity()).unwrap();
        assert!(!events[0].scheduling_silenced, "SCHEDULE-AGENT=SERVER");
    }

    #[test]
    fn only_a_line_that_starts_with_organizer_names_one() {
        assert!(names_an_organizer(ICLOUD_MEETING));
        assert!(names_an_organizer("BEGIN:VEVENT\norganizer:mailto:a@x\n"));
        assert!(!names_an_organizer(
            "BEGIN:VEVENT\r\nDESCRIPTION:ask the\r\n ORGANIZER:first\r\nSUMMARY:x\r\n"
        ));
        assert!(!names_an_organizer("BEGIN:VEVENT\r\nORGANIZERS:x\r\n"));
    }

    #[test]
    fn calendar_users_compare_by_their_own_rules() {
        assert!(same_calendar_user("mailto:A@x", "MAILTO:a@x"));
        assert!(same_calendar_user("/aB1/principal/", "/aB1/principal"));
        assert!(!same_calendar_user("/aB1/principal/", "/ab1/principal/"));
        assert!(!same_calendar_user("mailto:a@x", "/a@x/"));
        assert!(!same_calendar_user("", ""));
    }

    #[test]
    fn maps_status_cancelled_to_cancelled_flag() {
        let cancelled = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:mtg-x@aperio\r
SUMMARY:Cancelled Planning\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
STATUS:CANCELLED\r
END:VEVENT\r
END:VCALENDAR\r
";
        let ev = &parse_calendar_data(cancelled, "cal-1").unwrap()[0];
        assert!(ev.cancelled);

        // A CONFIRMED (or absent) STATUS reads as active.
        let confirmed = cancelled.replace("STATUS:CANCELLED", "STATUS:CONFIRMED");
        let ev = &parse_calendar_data(&confirmed, "cal-1").unwrap()[0];
        assert!(!ev.cancelled);
    }

    #[test]
    fn maps_a_minimal_utc_event() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:event-1@aperio\r
SUMMARY:Standup\r
DTSTART:20260520T080000Z\r
DTEND:20260520T083000Z\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        assert_eq!(events.len(), 1);
        let ev = &events[0];
        assert_eq!(ev.id, "event-1@aperio");
        assert_eq!(ev.calendar_id, "cal-1");
        assert_eq!(ev.title, "Standup");
        assert_eq!(
            ev.start,
            Utc.with_ymd_and_hms(2026, 5, 20, 8, 0, 0).unwrap()
        );
        assert_eq!(ev.end, Utc.with_ymd_and_hms(2026, 5, 20, 8, 30, 0).unwrap());
        assert!(!ev.all_day);
    }

    /// Someone else's meeting as its organizer's request (I6): `METHOD:REQUEST`
    /// on the calendar, their ORGANIZER and the invitees on the event, and the
    /// appointment as any create writes it — a series in its zone with its
    /// gap, its alarm and the file's UID — which reads back as it went in.
    #[test]
    fn an_invitation_request_carries_the_meeting_as_its_organizer_sent_it() {
        let start = Utc.with_ymd_and_hms(2026, 11, 2, 9, 0, 0).unwrap();
        let gap = Utc.with_ymd_and_hms(2026, 11, 9, 9, 0, 0).unwrap();
        let event = NewEvent {
            title: "Jour fixe".into(),
            description: None,
            location: Some("Raum 3.14".into()),
            start,
            end: start + chrono::Duration::minutes(30),
            all_day: false,
            recurrence: Some(EventRecurrence::new(
                "FREQ=WEEKLY;BYDAY=MO".into(),
                vec![gap],
            )),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            color_label: None,
            color_hex: None,
            reminders: vec![Reminder {
                kind: ReminderKind::Relative { minutes_before: 15 },
                sound: None,
            }],
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            organizer: None,
            organized_elsewhere: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let text = invitation_request(
            "jf-1@example.net",
            &event,
            " boss@example.net ",
            &["Toni <toni@example.org>".into(), "gast@example.net".into()],
        );
        let unfolded = text.replace("\r\n ", "");
        let method = unfolded.find("\r\nMETHOD:REQUEST\r\n").expect("METHOD");
        let vevent = unfolded.find("BEGIN:VEVENT").unwrap();
        assert!(method < vevent && method < unfolded.find("BEGIN:VTIMEZONE").unwrap());
        assert!(
            unfolded.contains("\r\nORGANIZER:mailto:boss@example.net\r\n"),
            "{text}"
        );
        assert!(unfolded.contains(
            "\r\nATTENDEE;CN=Toni;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:toni@example.org\r\n"
        ));

        let file = read_calendar_file(&text).unwrap();
        assert_eq!(file.method.as_deref(), Some("REQUEST"));
        let [read] = file.events.as_slice() else {
            panic!("{text}")
        };
        assert_eq!(read.ical_uid.as_deref(), Some("jf-1@example.net"));
        assert_eq!(read.organizer.as_deref(), Some("boss@example.net"));
        assert_eq!(
            read.attendees,
            ["Toni <toni@example.org>", "gast@example.net"]
        );
        assert_eq!(read.start, start);
        let recurrence = read.recurrence.as_ref().unwrap();
        assert_eq!(read.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(recurrence.exceptions, [gap]);
        assert_eq!(read.reminders.len(), 1);
    }

    #[test]
    fn the_series_uid_is_read_for_the_master_and_its_override() {
        // An import finds what a calendar already holds by the UID (I4), and a
        // changed occurrence belongs to its series: both rows carry the one UID.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:series-1@example.test\r
SUMMARY:Daily standup\r
DTSTART:20260519T090000Z\r
DTEND:20260519T093000Z\r
RRULE:FREQ=DAILY;COUNT=5\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:series-1@example.test\r
RECURRENCE-ID:20260520T090000Z\r
SUMMARY:Daily standup (moved)\r
DTSTART:20260520T140000Z\r
DTEND:20260520T143000Z\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data_as(
            body,
            "https://example.test/calendars/home/",
            Some("/calendars/home/other-name.ics"),
            &Default::default(),
        )
        .unwrap();
        assert_eq!(events.len(), 2);
        for event in &events {
            assert_eq!(
                event.ical_uid.as_deref(),
                Some("series-1@example.test"),
                "{}: the UID, not the resource name",
                event.id
            );
        }
    }

    #[test]
    fn master_and_recurrence_id_override_get_distinct_ids() {
        // A recurring series whose 2nd occurrence was edited: iCloud sends the
        // master (RRULE) and the override (RECURRENCE-ID) as TWO VEVENTs sharing
        // one UID in ONE resource. Before the fix they got the same `{href}|{uid}`
        // id and the cache upsert dropped one — losing the master's RRULE, so the
        // whole series vanished. They must now map to distinct rows.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:series-1@aperio\r
SUMMARY:Daily standup\r
DTSTART:20260519T090000Z\r
DTEND:20260519T093000Z\r
RRULE:FREQ=DAILY;COUNT=5\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:series-1@aperio\r
RECURRENCE-ID:20260520T090000Z\r
SUMMARY:Daily standup (moved)\r
DTSTART:20260520T140000Z\r
DTEND:20260520T143000Z\r
END:VEVENT\r
END:VCALENDAR\r
";
        let href = "/calendars/home/series-1.ics";
        let events = parse_calendar_data_as(
            body,
            "https://example.test/calendars/home/",
            Some(href),
            &Default::default(),
        )
        .unwrap();
        assert_eq!(events.len(), 2, "both the master and the override map");

        let master = events
            .iter()
            .find(|e| e.recurrence.is_some())
            .expect("the master keeps its RRULE");
        let override_ev = events
            .iter()
            .find(|e| e.recurrence.is_none())
            .expect("the override drops the series rule");

        assert_eq!(master.id, format!("{href}|series-1@aperio"));
        assert_eq!(
            override_ev.id,
            format!("{href}|series-1@aperio::rid::2026-05-20T09:00:00Z"),
            "the override id carries the replaced occurrence instant"
        );
        assert_ne!(master.id, override_ev.id, "no id collision → no clobber");
        // host-core's `native_id()` splits at the first `|`, so the suffix still
        // resolves to the resource href for delta deletions.
        assert_eq!(override_ev.id.split('|').next(), Some(href));
        // The override renders at its moved time; the master series is intact.
        assert_eq!(
            override_ev.start,
            Utc.with_ymd_and_hms(2026, 5, 20, 14, 0, 0).unwrap()
        );
        assert!(master.recurrence.as_ref().unwrap().rrule.contains("DAILY"));
    }

    #[test]
    fn zoned_recurring_master_carries_its_dtstart_timezone() {
        // The reporter's "oagdu" shape: a monthly 2nd-Sunday 19:00 Eastern series.
        // The DTSTART tzid must ride onto the event (`Event::tzid`) so the
        // core expands it in local wall-clock time instead of flattening to
        // UTC and drifting an hour (and a day) once the series crosses the
        // EST->EDT boundary.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:oagdu@aperio\r
SUMMARY:OAGDU meeting\r
DTSTART;TZID=America/New_York:20251214T190000\r
DTEND;TZID=America/New_York:20251214T200000\r
RRULE:FREQ=MONTHLY;BYDAY=2SU\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        let ev = &events[0];
        // 19:00 EST (UTC-5) -> 00:00 UTC the next day.
        assert_eq!(
            ev.start,
            Utc.with_ymd_and_hms(2025, 12, 15, 0, 0, 0).unwrap()
        );
        let rec = ev.recurrence.as_ref().expect("recurring master");
        assert_eq!(ev.tzid.as_deref(), Some("America/New_York"));
        assert_eq!(ev.end_tzid.as_deref(), Some("America/New_York"));
        assert!(rec.rrule.contains("BYDAY=2SU"));
    }

    #[test]
    fn utc_and_floating_recurring_masters_carry_no_timezone() {
        // UTC (`Z`) and floating DTSTART have no DST ambiguity; leaving tzid None
        // keeps them on the unchanged UTC expansion path (no behaviour change).
        for dtstart in ["20260101T120000Z", "20260101T120000"] {
            let body = format!(
                "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:u@aperio\r
SUMMARY:Daily\r
DTSTART:{dtstart}\r
RRULE:FREQ=DAILY\r
END:VEVENT\r
END:VCALENDAR\r
"
            );
            let events = parse_calendar_data(&body, "cal-1").unwrap();
            assert_eq!(events[0].tzid, None);
        }
    }

    #[test]
    fn write_back_preserves_a_zoned_recurring_masters_timezone() {
        // Editing a zoned recurring master in Aperio must NOT flatten its DTSTART
        // to a bare UTC instant — that drops the zone and re-introduces the DST
        // drift on the next read. The TZID has to round-trip.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:oagdu@aperio\r
SUMMARY:OAGDU meeting\r
DTSTART;TZID=America/New_York:20251214T190000\r
DTEND;TZID=America/New_York:20251214T200000\r
RRULE:FREQ=MONTHLY;BYDAY=2SU\r
END:VEVENT\r
END:VCALENDAR\r
";
        let ev = parse_calendar_data(body, "cal-1").unwrap().remove(0);
        let ical = event_to_ical(&ev);
        assert!(
            ical.contains("DTSTART;TZID=America/New_York"),
            "expected a zoned DTSTART in the PUT body, got:\n{ical}"
        );
        // Re-reading keeps both the exact instant and the zone (no drift on edit).
        let reread = parse_calendar_data(&ical, "cal-1").unwrap().remove(0);
        assert_eq!(reread.start, ev.start);
        assert_eq!(reread.tzid.as_deref(), Some("America/New_York"));
    }

    #[test]
    fn zoned_recurring_master_carries_a_vtimezone_before_the_vevent() {
        // The reason iCloud dropped a COUNT-bounded recurrence: a
        // DTSTART;TZID=… with no matching VTIMEZONE is invalid per RFC 5545
        // §3.6.5, and iCloud can't resolve the zone to bound the rule. The PUT
        // body must now DEFINE the referenced zone, and the VTIMEZONE must
        // precede the VEVENT that references it.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:meal@aperio\r
SUMMARY:Essensplan\r
DTSTART;TZID=Europe/Berlin:20260520T173000\r
DTEND;TZID=Europe/Berlin:20260520T180000\r
RRULE:FREQ=DAILY;COUNT=2\r
END:VEVENT\r
END:VCALENDAR\r
";
        let ev = parse_calendar_data(body, "cal-1").unwrap().remove(0);
        let ical = event_to_ical(&ev);

        let vtz = ical
            .find("BEGIN:VTIMEZONE")
            .expect("a zoned recurring master must define its VTIMEZONE");
        let vevent = ical.find("BEGIN:VEVENT").expect("still has the VEVENT");
        assert!(vtz < vevent, "VTIMEZONE must precede the VEVENT:\n{ical}");
        assert!(
            ical.contains("TZID:Europe/Berlin\r\n"),
            "VTIMEZONE names the referenced zone:\n{ical}"
        );
        // The COUNT rule and the zoned DTSTART both survive the round-trip.
        assert!(ical.contains("RRULE:FREQ=DAILY;COUNT=2"), "{ical}");
        assert!(
            ical.contains("DTSTART;TZID=Europe/Berlin:20260520T173000"),
            "{ical}"
        );
    }

    #[test]
    fn bare_utc_singles_and_all_day_events_get_no_vtimezone() {
        // A bare-UTC single event references no TZID, so it needs no VTIMEZONE
        // (a zoned one does: `a_zoned_single_keeps_its_zone_both_ways`).
        let single = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:lunch@aperio\r
SUMMARY:Lunch\r
DTSTART:20260520T080000Z\r
DTEND:20260520T083000Z\r
END:VEVENT\r
END:VCALENDAR\r
";
        let ev = parse_calendar_data(single, "cal-1").unwrap().remove(0);
        assert!(
            !event_to_ical(&ev).contains("VTIMEZONE"),
            "a non-recurring UTC event must not carry a VTIMEZONE"
        );

        // An all-day recurring event writes DATE values (no time, no TZID).
        let all_day = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:standup@aperio\r
SUMMARY:Standup\r
DTSTART;VALUE=DATE:20260520\r
RRULE:FREQ=WEEKLY;COUNT=4\r
END:VEVENT\r
END:VCALENDAR\r
";
        let ev = parse_calendar_data(all_day, "cal-1").unwrap().remove(0);
        assert!(
            !event_to_ical(&ev).contains("VTIMEZONE"),
            "an all-day recurring event must not carry a VTIMEZONE"
        );
    }

    /// Decision 46a: an all-day series that stores a zone, for example one
    /// kept after switching a timed series to all-day, still writes DATE
    /// values with no TZID and no VTIMEZONE (`apply_common`'s all-day branch
    /// writes no zone, so `with_vtimezone` defines none).
    #[test]
    fn an_all_day_series_with_a_stored_zone_gets_no_vtimezone() {
        let all_day = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:standup@aperio\r
SUMMARY:Standup\r
DTSTART;VALUE=DATE:20260520\r
RRULE:FREQ=WEEKLY;COUNT=4\r
END:VEVENT\r
END:VCALENDAR\r
";
        let mut ev = parse_calendar_data(all_day, "cal-1").unwrap().remove(0);
        assert!(ev.all_day);
        ev.tzid = Some("Europe/Berlin".into());
        let ical = event_to_ical(&ev);
        assert!(!ical.contains("VTIMEZONE"), "no VTIMEZONE:\n{ical}");
        assert!(!ical.contains("TZID="), "no TZID:\n{ical}");
        assert!(ical.contains("DTSTART;VALUE=DATE:"), "DATE start:\n{ical}");
    }

    /// RFC 5545 section 3.3.5: a wall time the clock skips is read with the
    /// offset from before the change, one it shows twice as its first
    /// instant. Read as UTC, as before, the spring event ended before it
    /// began and the autumn one had no length.
    #[test]
    fn a_wall_time_in_a_clock_change_reads_as_rfc_5545_says() {
        let event = |start: &str, end: &str| {
            format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\nBEGIN:VEVENT\r\n\
                 UID:gap@aperio\r\nSUMMARY:Change\r\n\
                 DTSTART;TZID=Europe/Berlin:{start}\r\nDTEND;TZID=Europe/Berlin:{end}\r\n\
                 RRULE:FREQ=DAILY;COUNT=2\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            )
        };
        let utc = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let spring = parse_calendar_data(&event("20260329T023000", "20260329T033000"), "c")
            .unwrap()
            .remove(0);
        assert_eq!(spring.start, utc("2026-03-29T01:30:00Z"));
        assert_eq!(spring.end, utc("2026-03-29T01:30:00Z"));
        let autumn = parse_calendar_data(&event("20261025T023000", "20261025T033000"), "c")
            .unwrap()
            .remove(0);
        assert_eq!(autumn.start, utc("2026-10-25T00:30:00Z"));
        assert_eq!(autumn.end, utc("2026-10-25T02:30:00Z"));
        // Written back by Aperio and read again, both stay where they are.
        for ev in [spring, autumn] {
            let again = parse_calendar_data(&event_to_ical(&ev), "c")
                .unwrap()
                .remove(0);
            assert_eq!(
                (again.start, again.end),
                (ev.start, ev.end),
                "{}",
                event_to_ical(&ev)
            );
        }
    }

    #[test]
    fn a_series_beyond_the_bundled_years_writes_bare_utc() {
        // Near the end of the years the bundled tzdata covers, no VTIMEZONE
        // can be written, so no TZID is either: the bare-UTC path.
        let body = "BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//test//EN
BEGIN:VEVENT
UID:far@aperio
SUMMARY:Far
DTSTART;TZID=Europe/Berlin:99950520T170000
DTEND;TZID=Europe/Berlin:99950520T173000
RRULE:FREQ=DAILY;COUNT=2
END:VEVENT
END:VCALENDAR
";
        let ev = parse_calendar_data(body, "cal-1").unwrap().remove(0);
        assert_eq!(ev.tzid.as_deref(), Some("Europe/Berlin"));
        let ical = event_to_ical(&ev);
        assert!(
            !ical.contains("VTIMEZONE"),
            "no VTIMEZONE:
{ical}"
        );
        assert!(
            !ical.contains("TZID="),
            "no TZID:
{ical}"
        );
        assert!(ical.contains("DTSTART:99950520T150000Z"), "{ical}");
    }

    #[test]
    fn literal_tzid_utc_recurring_writes_bare_utc_not_an_undefined_tzid() {
        // A server can round-trip a recurring master with a literal TZID=UTC. It
        // reads as no zone, and we must NOT write DTSTART;TZID=UTC (vtimezone_for
        // emits no VTIMEZONE for UTC, so that would be an undefined TZID
        // reference — RFC 5545 §3.6.5). Instead it takes the bare-UTC path:
        // DTSTART:...Z, no TZID, no VTIMEZONE.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:utc@aperio\r
SUMMARY:UTC sync\r
DTSTART;TZID=UTC:20260520T170000\r
DTEND;TZID=UTC:20260520T173000\r
RRULE:FREQ=DAILY;COUNT=2\r
END:VEVENT\r
END:VCALENDAR\r
";
        let ev = parse_calendar_data(body, "cal-1").unwrap().remove(0);
        // A UTC name read back is no zone, as a `Z` value is
        // (`cal_core::read_zone`; DESIGN-event-time-zone.md, T2).
        assert_eq!(ev.tzid, None);
        assert_eq!(ev.end_tzid, None);

        // A row that still carries the name (stored before the read rule)
        // writes the same bare UTC.
        for spelled in [None, Some("UTC"), Some("utc")] {
            let mut ev = ev.clone();
            ev.tzid = spelled.map(str::to_string);
            ev.end_tzid = spelled.map(str::to_string);
            let ical = event_to_ical(&ev);
            assert!(!ical.contains("VTIMEZONE"), "no VTIMEZONE for UTC:\n{ical}");
            assert!(
                !ical.to_ascii_uppercase().contains("TZID=UTC"),
                "no dangling TZID=UTC ref:\n{ical}"
            );
            assert!(
                ical.contains("DTSTART:20260520T170000Z"),
                "writes a bare-UTC DTSTART:\n{ical}"
            );
            assert!(
                ical.contains("DTEND:20260520T173000Z"),
                "writes a bare-UTC DTEND:\n{ical}"
            );
            // The recurrence itself still round-trips.
            assert!(ical.contains("RRULE:FREQ=DAILY;COUNT=2"), "{ical}");
        }
    }

    /// One VEVENT with times, without a rule: `dtstart` and, where given,
    /// `dtend` as whole lines.
    fn single(dtstart: &str, dtend: Option<&str>) -> String {
        let end = dtend.map(|line| format!("{line}\r\n")).unwrap_or_default();
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\nBEGIN:VEVENT\r\n\
             UID:single@aperio\r\nSUMMARY:Single\r\n{dtstart}\r\n{end}\
             END:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    /// Every event with times carries the zone of its start and of its end,
    /// not only a series (DESIGN-event-time-zone.md, T3, T4): a single in
    /// Berlin is written back in Berlin, with the one VTIMEZONE it needs, and
    /// reads back the same. Before, it was read without a zone and written in
    /// UTC, and the zone iCloud showed was gone after a save in Aperio (18a).
    #[test]
    fn a_zoned_single_keeps_its_zone_both_ways() {
        let body = single(
            "DTSTART;TZID=Europe/Berlin:20261204T100000",
            Some("DTEND;TZID=Europe/Berlin:20261204T110000"),
        );
        let ev = parse_calendar_data(&body, "cal-1").unwrap().remove(0);
        assert!(ev.recurrence.is_none());
        assert_eq!(ev.start, instant("2026-12-04T09:00:00Z"));
        assert_eq!(ev.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(ev.end_tzid.as_deref(), Some("Europe/Berlin"));

        let ical = event_to_ical(&ev);
        assert!(
            ical.contains("DTSTART;TZID=Europe/Berlin:20261204T100000"),
            "{ical}"
        );
        assert!(
            ical.contains("DTEND;TZID=Europe/Berlin:20261204T110000"),
            "{ical}"
        );
        assert_eq!(ical.matches("BEGIN:VTIMEZONE").count(), 1, "{ical}");
        assert!(
            ical.find("BEGIN:VTIMEZONE").unwrap() < ical.find("BEGIN:VEVENT").unwrap(),
            "{ical}"
        );
        let again = parse_calendar_data(&ical, "cal-1").unwrap().remove(0);
        assert_eq!((again.start, again.end), (ev.start, ev.end));
        assert_eq!(
            (again.tzid.as_deref(), again.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );
    }

    /// A flight: it leaves Berlin and lands in New York. Each edge is written
    /// on its own zone, each zone defined once, and both read back, for a
    /// single and for a series alike (E7, T4).
    #[test]
    fn a_start_and_an_end_in_two_zones_are_each_written_in_their_own() {
        let body = single(
            "DTSTART;TZID=Europe/Berlin:20261204T100000",
            Some("DTEND;TZID=America/New_York:20261204T130000"),
        );
        let series = body.replace("END:VEVENT", "RRULE:FREQ=WEEKLY;COUNT=3\r\nEND:VEVENT");
        for body in [body, series] {
            let ev = parse_calendar_data(&body, "cal-1").unwrap().remove(0);
            assert_eq!(ev.end, instant("2026-12-04T18:00:00Z"));
            assert_eq!(ev.tzid.as_deref(), Some("Europe/Berlin"));
            assert_eq!(ev.end_tzid.as_deref(), Some("America/New_York"));

            let ical = event_to_ical(&ev);
            assert!(
                ical.contains("DTSTART;TZID=Europe/Berlin:20261204T100000"),
                "{ical}"
            );
            assert!(
                ical.contains("DTEND;TZID=America/New_York:20261204T130000"),
                "{ical}"
            );
            assert_eq!(ical.matches("BEGIN:VTIMEZONE").count(), 2, "{ical}");
            assert!(ical.contains("TZID:Europe/Berlin\r\n"), "{ical}");
            assert!(ical.contains("TZID:America/New_York\r\n"), "{ical}");
            let again = parse_calendar_data(&ical, "cal-1").unwrap().remove(0);
            assert_eq!((again.start, again.end), (ev.start, ev.end));
            assert_eq!(again.tzid.as_deref(), Some("Europe/Berlin"));
            assert_eq!(again.end_tzid.as_deref(), Some("America/New_York"));
        }
    }

    /// An end in UTC has no zone, though its start has one; a missing DTEND
    /// has the start's (RFC 5545 §3.6.1: the event ends where it starts),
    /// so the next save does not write that end in UTC. Neither edge is
    /// written with a zone it did not have.
    #[test]
    fn an_end_in_utc_has_no_zone_and_a_missing_end_has_the_starts() {
        let body = single(
            "DTSTART;TZID=Europe/Berlin:20261204T100000",
            Some("DTEND:20261204T100000Z"),
        );
        let ev = parse_calendar_data(&body, "cal-1").unwrap().remove(0);
        assert_eq!(ev.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(ev.end_tzid, None);
        let ical = event_to_ical(&ev);
        assert!(
            ical.contains("DTSTART;TZID=Europe/Berlin:20261204T100000"),
            "{ical}"
        );
        assert!(ical.contains("DTEND:20261204T100000Z"), "{ical}");
        assert_eq!(ical.matches("BEGIN:VTIMEZONE").count(), 1, "{ical}");

        let body = single("DTSTART;TZID=Europe/Berlin:20261204T100000", None);
        let ev = parse_calendar_data(&body, "cal-1").unwrap().remove(0);
        assert_eq!(ev.end, ev.start);
        assert_eq!(ev.end_tzid.as_deref(), Some("Europe/Berlin"));
    }

    /// An all-day event has no zone on either edge (46a), even where a
    /// server wrote its end as a time in a zone.
    #[test]
    fn an_all_day_event_reads_no_zone_even_from_a_zoned_end() {
        let body = single(
            "DTSTART;VALUE=DATE:20261204",
            Some("DTEND;TZID=Europe/Berlin:20261205T000000"),
        );
        let ev = parse_calendar_data(&body, "cal-1").unwrap().remove(0);
        assert!(ev.all_day);
        assert_eq!((ev.tzid, ev.end_tzid), (None, None));
    }

    /// A changed occurrence (a RECURRENCE-ID block) reads the zones of its
    /// own DTSTART and DTEND, as its series does (T9, 4c), and is written
    /// back in them, each edge its own. The definitions come beside the
    /// block, one for each zone it names, for the resource to add where it
    /// lacks them; the block itself carries none.
    #[test]
    fn a_changed_occurrence_reads_and_writes_its_own_zones() {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VEVENT\r\nUID:weekly@aperio\r\nSUMMARY:Weekly\r\n\
DTSTART;TZID=Europe/Berlin:20261204T100000\r\nDTEND;TZID=Europe/Berlin:20261204T110000\r\n\
RRULE:FREQ=WEEKLY;COUNT=4\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:weekly@aperio\r\nSUMMARY:Weekly later\r\n\
RECURRENCE-ID;TZID=Europe/Berlin:20261211T100000\r\n\
DTSTART;TZID=Europe/Berlin:20261211T140000\r\nDTEND;TZID=America/New_York:20261211T090000\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        let master = events.iter().find(|e| e.recurrence.is_some()).unwrap();
        let changed = events.iter().find(|e| e.recurrence.is_none()).unwrap();
        assert_eq!(master.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(master.end_tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(changed.start, instant("2026-12-11T13:00:00Z"));
        assert_eq!(changed.end, instant("2026-12-11T14:00:00Z"));
        assert_eq!(
            (changed.tzid.as_deref(), changed.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("America/New_York"))
        );

        let rendered = override_to_vevent(
            changed,
            "weekly@aperio",
            "RECURRENCE-ID;TZID=Europe/Berlin:20261211T100000",
            PriorAlarms::default(),
            2026..=2026,
        );
        let block = &rendered.vevent;
        assert!(
            block.contains("DTSTART;TZID=Europe/Berlin:20261211T140000"),
            "{block}"
        );
        assert!(
            block.contains("DTEND;TZID=America/New_York:20261211T090000"),
            "{block}"
        );
        assert!(!block.contains("VTIMEZONE"), "{block}");
        let zones = &rendered.vtimezones;
        assert_eq!(zones.matches("BEGIN:VTIMEZONE").count(), 2, "{zones}");
        assert!(zones.contains("TZID:Europe/Berlin\r\n"), "{zones}");
        assert!(zones.contains("TZID:America/New_York\r\n"), "{zones}");
        // A resource whose first block began earlier gets definitions that
        // serve it from then on: it defines each zone once.
        let earlier = override_to_vevent(
            changed,
            "weekly@aperio",
            "RECURRENCE-ID;TZID=Europe/Berlin:20261211T100000",
            PriorAlarms::default(),
            2024..=2026,
        );
        let new_york = crate::vtimezone::vtimezone_for("America/New_York", 2024).unwrap();
        assert!(
            earlier.vtimezones.contains(&new_york),
            "{}",
            earlier.vtimezones
        );

        // One in UTC, and an all-day one, name no zone and bring no
        // definition.
        let mut utc = changed.clone();
        (utc.tzid, utc.end_tzid) = (None, None);
        let rendered = override_to_vevent(
            &utc,
            "weekly@aperio",
            "RECURRENCE-ID;TZID=Europe/Berlin:20261211T100000",
            PriorAlarms::default(),
            2026..=2026,
        );
        assert!(
            rendered.vevent.contains("DTSTART:20261211T130000Z"),
            "{}",
            rendered.vevent
        );
        assert_eq!(rendered.vtimezones, "");
        let mut day = changed.clone();
        day.all_day = true;
        let rendered = override_to_vevent(
            &day,
            "weekly@aperio",
            "RECURRENCE-ID;TZID=Europe/Berlin:20261211T100000",
            PriorAlarms::default(),
            2026..=2026,
        );
        assert!(
            rendered.vevent.contains("DTSTART;VALUE=DATE:"),
            "{}",
            rendered.vevent
        );
        assert_eq!(rendered.vtimezones, "");
    }

    /// A zone that cannot be written (one tzdata does not know) leaves its
    /// own edge in UTC, and the other edge keeps its zone and its
    /// definition. Before, one unwritable zone wrote both edges in UTC.
    #[test]
    fn an_edge_whose_zone_cannot_be_written_falls_back_alone() {
        let body = single(
            "DTSTART;TZID=Europe/Berlin:20261204T100000",
            Some("DTEND;TZID=Europe/Berlin:20261204T110000"),
        );
        let read = parse_calendar_data(&body, "cal-1").unwrap().remove(0);

        let mut ev = read.clone();
        ev.end_tzid = Some("Mars/Olympus_Mons".into());
        let ical = event_to_ical(&ev);
        assert!(
            ical.contains("DTSTART;TZID=Europe/Berlin:20261204T100000"),
            "{ical}"
        );
        assert!(ical.contains("DTEND:20261204T100000Z"), "{ical}");
        assert_eq!(ical.matches("BEGIN:VTIMEZONE").count(), 1, "{ical}");
        assert!(!ical.contains("Mars"), "{ical}");

        let mut ev = read;
        ev.tzid = Some("Mars/Olympus_Mons".into());
        let ical = event_to_ical(&ev);
        assert!(ical.contains("DTSTART:20261204T090000Z"), "{ical}");
        assert!(
            ical.contains("DTEND;TZID=Europe/Berlin:20261204T110000"),
            "{ical}"
        );
        assert_eq!(ical.matches("BEGIN:VTIMEZONE").count(), 1, "{ical}");
        assert!(!ical.contains("Mars"), "{ical}");
    }

    /// A single whose start and end lie on the two sides of a clock change:
    /// each edge is written on its own offset, and both read back where they
    /// were.
    #[test]
    fn a_zoned_single_across_a_clock_change_stays_where_it_is() {
        let body = single(
            "DTSTART;TZID=Europe/Berlin:20261025T013000",
            Some("DTEND;TZID=Europe/Berlin:20261025T043000"),
        );
        let ev = parse_calendar_data(&body, "cal-1").unwrap().remove(0);
        // 01:30 summer time, 04:30 winter time.
        assert_eq!(ev.start, instant("2026-10-24T23:30:00Z"));
        assert_eq!(ev.end, instant("2026-10-25T03:30:00Z"));
        let ical = event_to_ical(&ev);
        assert!(
            ical.contains("DTSTART;TZID=Europe/Berlin:20261025T013000"),
            "{ical}"
        );
        assert!(
            ical.contains("DTEND;TZID=Europe/Berlin:20261025T043000"),
            "{ical}"
        );
        let again = parse_calendar_data(&ical, "cal-1").unwrap().remove(0);
        assert_eq!((again.start, again.end), (ev.start, ev.end));
    }

    /// The hour Berlin shows twice in autumn: 02:30 summer time is 00:30
    /// UTC, 02:30 winter time 01:30 UTC, and every reader takes the wall time
    /// as the first (RFC 5545 §3.3.5). An edge in the second pass goes out as
    /// its UTC instant, the other edge keeping its zone; written as 02:30 it
    /// would read back an hour early (review round 1 of 3b). A series' start
    /// keeps its zone, which its rule repeats on.
    #[test]
    fn an_edge_in_the_second_pass_of_a_repeated_hour_goes_out_in_utc() {
        let body = single(
            "DTSTART;TZID=Europe/Berlin:20261025T021500",
            Some("DTEND;TZID=Europe/Berlin:20261025T023000"),
        );
        let mut ev = parse_calendar_data(&body, "cal-1").unwrap().remove(0);
        assert_eq!(ev.start, instant("2026-10-25T00:15:00Z"));
        // An end kept an hour and a quarter after the start: 02:30 again.
        ev.end = instant("2026-10-25T01:30:00Z");
        let ical = event_to_ical(&ev);
        assert!(
            ical.contains("DTSTART;TZID=Europe/Berlin:20261025T021500"),
            "{ical}"
        );
        assert!(ical.contains("DTEND:20261025T013000Z"), "{ical}");
        assert_eq!(ical.matches("BEGIN:VTIMEZONE").count(), 1, "{ical}");
        let again = parse_calendar_data(&ical, "cal-1").unwrap().remove(0);
        assert_eq!((again.start, again.end), (ev.start, ev.end));

        // Both edges in the second pass: no TZID, so no definition either.
        ev.start = instant("2026-10-25T01:15:00Z");
        let ical = event_to_ical(&ev);
        assert!(ical.contains("DTSTART:20261025T011500Z"), "{ical}");
        assert!(ical.contains("DTEND:20261025T013000Z"), "{ical}");
        assert!(!ical.contains("VTIMEZONE"), "{ical}");

        // A series' start keeps its zone, and its end moves with it.
        let series = body.replace("END:VEVENT", "RRULE:FREQ=DAILY;COUNT=3\r\nEND:VEVENT");
        let mut ev = parse_calendar_data(&series, "cal-1").unwrap().remove(0);
        ev.start = instant("2026-10-25T01:15:00Z");
        ev.end = instant("2026-10-25T01:30:00Z");
        let ical = event_to_ical(&ev);
        assert!(
            ical.contains("DTSTART;TZID=Europe/Berlin:20261025T021500"),
            "{ical}"
        );
        assert!(
            ical.contains("DTEND;TZID=Europe/Berlin:20261025T023000"),
            "{ical}"
        );
        assert_eq!(ical.matches("BEGIN:VTIMEZONE").count(), 1, "{ical}");
        let again = parse_calendar_data(&ical, "cal-1").unwrap().remove(0);
        assert_eq!(again.start, instant("2026-10-25T00:15:00Z"));
        assert_eq!(again.end - again.start, ev.end - ev.start);
        // An end past the repeated hour moves too, into its second pass,
        // which goes out in UTC: the length still holds.
        ev.end = instant("2026-10-25T02:15:00Z");
        let ical = event_to_ical(&ev);
        assert!(ical.contains("DTEND:20261025T011500Z"), "{ical}");
        let again = parse_calendar_data(&ical, "cal-1").unwrap().remove(0);
        assert_eq!(again.end - again.start, ev.end - ev.start);
    }

    #[test]
    fn zoned_exdate_is_resolved_in_its_timezone() {
        // EXDATE;TZID on a zoned series must resolve to the same UTC instant the
        // zone-correct expansion produces, so a deleted occurrence stays deleted
        // instead of reappearing. Before the fix the naive value parsed to
        // nothing and was dropped.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:oagdu@aperio\r
SUMMARY:OAGDU meeting\r
DTSTART;TZID=America/New_York:20251214T190000\r
RRULE:FREQ=MONTHLY;BYDAY=2SU\r
EXDATE;TZID=America/New_York:20260712T190000\r
END:VEVENT\r
END:VCALENDAR\r
";
        let ev = parse_calendar_data(body, "cal-1").unwrap().remove(0);
        let rec = ev.recurrence.as_ref().unwrap();
        // 2026-07-12 19:00 EDT = 23:00 UTC — the same instant the July occurrence
        // expands to.
        assert_eq!(
            rec.exceptions,
            vec![Utc.with_ymd_and_hms(2026, 7, 12, 23, 0, 0).unwrap()]
        );
    }

    #[test]
    fn event_to_ical_writes_bare_uid_not_the_composite_row_id() {
        // A synced iCloud event whose resource href differs from its UID
        // (the normal case for anything created on an iPhone): the row id is
        // the composite `{href}|{uid}`. The update PUT body's UID must be the
        // BARE uid — writing the composite changes the event's UID on the
        // server, and iCloud then treats the PUT as a different event and
        // spawns a duplicate.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:REAL-UID-9876\r
SUMMARY:Lunch\r
DTSTART:20260520T080000Z\r
DTEND:20260520T083000Z\r
END:VEVENT\r
END:VCALENDAR\r
";
        let href = "/calendars/home/ABCDEF12-3456.ics";
        let events = parse_calendar_data_as(
            body,
            "https://example.test/calendars/home/",
            Some(href),
            &Default::default(),
        )
        .unwrap();
        let ev = &events[0];
        // Precondition: the row id is the composite, not the bare uid.
        assert_eq!(ev.id, format!("{href}|REAL-UID-9876"));

        let ical = event_to_ical(ev);
        assert!(
            ical.contains("UID:REAL-UID-9876"),
            "expected the bare UID in the PUT body, got:\n{ical}"
        );
        assert!(
            !ical.contains(&format!("UID:{href}")),
            "the composite row id leaked into the iCalendar UID:\n{ical}"
        );
    }

    #[test]
    fn maps_an_all_day_event() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:birthday@aperio\r
SUMMARY:Birthday\r
DTSTART;VALUE=DATE:20260520\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        let ev = &events[0];
        assert!(ev.all_day);
        // DATE values anchor at LOCAL midnight (the app-internal all-day
        // convention) — compare against the same Local construction so the
        // assertion holds in any timezone the test runs in.
        assert_eq!(ev.start, local_midnight_utc(2026, 5, 20));
        // Missing DTEND on an all-day event: end of day.
        assert_eq!(
            ev.end,
            local_midnight_utc(2026, 5, 20) + chrono::Duration::days(1)
        );
        // The instant renders on the right LOCAL calendar day.
        assert_eq!(
            ev.start.with_timezone(&Local).date_naive(),
            NaiveDate::from_ymd_opt(2026, 5, 20).unwrap(),
        );
    }

    #[test]
    fn maps_rrule_and_exdate() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:weekly@aperio\r
SUMMARY:Weekly\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
RRULE:FREQ=WEEKLY;BYDAY=WE\r
EXDATE:20260603T080000Z\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        let ev = &events[0];
        let rec = ev.recurrence.as_ref().unwrap();
        assert!(rec.rrule.contains("FREQ=WEEKLY"));
        assert_eq!(rec.exceptions.len(), 1);
        assert_eq!(
            rec.exceptions[0],
            Utc.with_ymd_and_hms(2026, 6, 3, 8, 0, 0).unwrap()
        );
    }

    #[test]
    fn write_then_read_roundtrips_an_event() {
        let event = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Sprint planning".into(),
            description: Some("agenda in the doc".into()),
            location: Some("room 3.12".into()),
            start: Utc.with_ymd_and_hms(2026, 5, 20, 8, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 20, 9, 0, 0).unwrap(),
            all_day: false,
            recurrence: Some(EventRecurrence::new(
                "FREQ=WEEKLY;BYDAY=WE".into(),
                vec![Utc.with_ymd_and_hms(2026, 6, 3, 8, 0, 0).unwrap()],
            )),
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let uid = "abcdef-12345@aperio";
        let body = new_event_to_ical(uid, &event);
        // The reader must see exactly the fields we wrote.
        let parsed = parse_calendar_data(&body, "cal-1").unwrap();
        assert_eq!(parsed.len(), 1);
        let read = &parsed[0];
        assert_eq!(read.id, uid);
        assert_eq!(read.title, "Sprint planning");
        assert_eq!(read.description.as_deref(), Some("agenda in the doc"));
        assert_eq!(read.location.as_deref(), Some("room 3.12"));
        assert_eq!(read.start, event.start);
        assert_eq!(read.end, event.end);
        let rec = read.recurrence.as_ref().unwrap();
        assert!(rec.rrule.contains("WEEKLY"));
        assert_eq!(rec.exceptions.len(), 1);
    }

    /// All-day instants the way the frontend produces them: LOCAL
    /// midnight of the calendar day, expressed in UTC. Tests built on
    /// this stay correct in whatever timezone they run in.
    fn local_midnight_utc(y: i32, m: u32, d: u32) -> DateTime<Utc> {
        let date = NaiveDate::from_ymd_opt(y, m, d).unwrap();
        naive_date_to_utc(date)
    }

    /// RFC 5545 §3.6.1 lets an event give its length as `DURATION` instead of
    /// a DTEND. It reads as the start plus that and goes back as a DTEND;
    /// before, the event ended at its start, and a save wrote that to the
    /// server.
    #[test]
    fn a_duration_instead_of_dtend_is_the_events_length() {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VEVENT\r\nUID:d-1\r\nSUMMARY:Call\r\nDTSTART:20260520T080000Z\r\n\
DURATION:PT1H30M\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        let start = Utc.with_ymd_and_hms(2026, 5, 20, 8, 0, 0).unwrap();
        assert_eq!(events[0].start, start);
        assert_eq!(events[0].end, start + chrono::Duration::minutes(90));
        let written = event_to_ical(&events[0]);
        assert!(
            written.contains("DTEND:20260520T093000Z"),
            "got:\n{written}"
        );
        assert!(!written.contains("DURATION"), "got:\n{written}");
    }

    /// Days of a `DURATION` move the date on the start's own clock, and hours
    /// are fixed time (RFC 5545 §3.3.6): across Berlin's spring change, `P1D`
    /// ends at the same time of day, 23 hours on, and `PT24H` an hour later.
    /// The end keeps the start's zone, as without a DTEND.
    #[test]
    fn a_durations_days_follow_the_start_zones_clock() {
        let read = |duration: &str| {
            let body = format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VEVENT\r\nUID:d-2\r\nSUMMARY:Trip\r\nDTSTART;TZID=Europe/Berlin:20260328T100000\r\n\
DURATION:{duration}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            );
            parse_calendar_data(&body, "cal-1").unwrap().remove(0)
        };
        let utc = |d: u32, h: u32| Utc.with_ymd_and_hms(2026, 3, d, h, 0, 0).unwrap();
        let day = read("P1D");
        assert_eq!(day.start, utc(28, 9));
        assert_eq!(day.end, utc(29, 8));
        assert_eq!(day.end_tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(read("PT24H").end, utc(29, 9));
        assert_eq!(read("P1DT2H").end, utc(29, 10));
        assert_eq!(
            read("P1W").end,
            Utc.with_ymd_and_hms(2026, 4, 4, 8, 0, 0).unwrap()
        );
        let written = event_to_ical(&day);
        assert!(
            written.contains("DTEND;TZID=Europe/Berlin:20260329T100000"),
            "got:\n{written}"
        );
    }

    /// A date start lasts the whole days of its `DURATION` (`P3D`: three),
    /// not the one day a missing DTEND gives it; a part of a day rounds up to
    /// a whole one.
    #[test]
    fn an_all_day_duration_spans_its_days() {
        let read = |duration: &str| {
            let body = format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VEVENT\r\nUID:d-3\r\nSUMMARY:Fair\r\nDTSTART;VALUE=DATE:20260520\r\n\
DURATION:{duration}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            );
            parse_calendar_data(&body, "cal-1").unwrap().remove(0)
        };
        let fair = read("P3D");
        assert!(fair.all_day);
        assert_eq!(fair.start, local_midnight_utc(2026, 5, 20));
        assert_eq!(fair.end, local_midnight_utc(2026, 5, 23));
        assert_eq!(fair.end_tzid, None);
        let written = event_to_ical(&fair);
        assert!(
            written.contains("DTEND;VALUE=DATE:20260523"),
            "got:\n{written}"
        );
        assert_eq!(read("P1W").end, local_midnight_utc(2026, 5, 27));
        assert_eq!(read("PT36H").end, local_midnight_utc(2026, 5, 22));
        // No span is no end: the day a missing DTEND gives.
        assert_eq!(read("PT0S").end, local_midnight_utc(2026, 5, 21));
        // So is one that would end past the year 9999.
        assert_eq!(read("P3000000D").end, local_midnight_utc(2026, 5, 21));
    }

    /// A `DURATION` RFC 5545 does not allow on an event, negative or
    /// malformed, reads as none: a time start ends at itself, as before. So
    /// does one that would end past the year 9999, the last a `DTSTART` is
    /// read in.
    #[test]
    fn an_unreadable_duration_reads_as_none() {
        for duration in [
            "-PT1H",
            "PT",
            "P1H",
            "P1DT",
            "PT1",
            "P-1D",
            "P-2W",
            "P+1D",
            "P3000000D",
            "P95005418D",
        ] {
            let body = format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VEVENT\r\nUID:d-4\r\nSUMMARY:Odd\r\nDTSTART:20260520T080000Z\r\n\
DURATION:{duration}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            );
            let ev = parse_calendar_data(&body, "cal-1").unwrap().remove(0);
            assert_eq!(ev.end, ev.start, "{duration}");
        }
        // A zone only the body defines reads its wall time back through the
        // definition: there, the far end of chrono's calendar would not come
        // back (review round 1 of L1).
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VTIMEZONE\r\nTZID:Custom\r\nBEGIN:STANDARD\r\nDTSTART:19700101T000000\r\n\
TZOFFSETFROM:-0500\r\nTZOFFSETTO:-0500\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:d-5\r\nSUMMARY:Far\r\nDTSTART;TZID=Custom:20261231T230000\r\n\
DURATION:P95005418D\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let ev = parse_calendar_data(body, "cal-1").unwrap().remove(0);
        assert_eq!(ev.end, ev.start);
    }

    #[test]
    fn event_duration_reads_the_forms_rfc_5545_allows() {
        assert_eq!(event_duration("PT1H30M"), Some((0, 5400)));
        assert_eq!(event_duration("+P2D"), Some((2, 0)));
        assert_eq!(event_duration("P1DT12H"), Some((1, 43_200)));
        assert_eq!(event_duration("P2W"), Some((14, 0)));
        assert_eq!(event_duration("PT15M20S"), Some((0, 920)));
        assert_eq!(event_duration("P0D"), Some((0, 0)));
        for bad in [
            "-PT1H", "P", "PT", "P1DT", "P1H", "PT1", "PTH", "P1W2D", "PT1X", "1D", "P-1D", "P-2W",
            "P+1D", "PT+1H",
        ] {
            assert_eq!(event_duration(bad), None, "{bad}");
        }
    }

    #[test]
    fn write_all_day_uses_value_date() {
        let event = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Birthday".into(),
            description: None,
            location: None,
            // The frontend sends local midnights; end is EXCLUSIVE
            // (single-day event covering May 20 → end May 21).
            start: local_midnight_utc(2026, 5, 20),
            end: local_midnight_utc(2026, 5, 21),
            all_day: true,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let body = new_event_to_ical("bday-uid", &event);
        assert!(
            body.contains("DTSTART;VALUE=DATE:20260520"),
            "expected VALUE=DATE DTSTART, got: {body}",
        );
        assert!(
            body.contains("DTEND;VALUE=DATE:20260521"),
            "expected exclusive VALUE=DATE DTEND, got: {body}",
        );
    }

    /// The reported iCloud bug: a two-day all-day event (June 10–11,
    /// created at local midnights with an exclusive end of June 12) must
    /// hit the wire as DTSTART June 10 / DTEND June 12 — NOT shifted to
    /// the UTC day (June 9 for a UTC+2 user), and NOT one day short.
    #[test]
    fn write_two_day_all_day_keeps_local_days_and_exclusive_end() {
        let event = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Conference".into(),
            description: None,
            location: None,
            start: local_midnight_utc(2026, 6, 10),
            end: local_midnight_utc(2026, 6, 12),
            all_day: true,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let body = new_event_to_ical("conf-uid", &event);
        assert!(body.contains("DTSTART;VALUE=DATE:20260610"), "{body}");
        assert!(body.contains("DTEND;VALUE=DATE:20260612"), "{body}");
    }

    /// An all-day series, as the editor sends it: its deletions at local
    /// midnight, its end from the repeat field (`…T235959Z`).
    fn all_day_series(rrule: &str, exceptions: Vec<DateTime<Utc>>) -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Holiday".into(),
            description: None,
            location: None,
            start: local_midnight_utc(2026, 12, 28),
            end: local_midnight_utc(2026, 12, 29),
            all_day: true,
            recurrence: Some(EventRecurrence::new(rrule.into(), exceptions)),
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    #[test]
    fn an_all_day_series_is_excluded_and_bounded_by_dates() {
        // A UTC instant excludes nothing on a date start: iPhone and the other
        // clients showed the deleted day again (decision 200). The end is the
        // day the repeat field showed (201).
        let body = new_event_to_ical(
            "holiday-uid",
            &all_day_series(
                "FREQ=DAILY;UNTIL=20261231T235959Z",
                vec![local_midnight_utc(2026, 12, 30)],
            ),
        );
        assert!(
            body.contains("RRULE:FREQ=DAILY;UNTIL=20261231\r\n"),
            "{body}"
        );
        assert!(body.contains("EXDATE;VALUE=DATE:20261230"), "{body}");
        assert!(!body.contains("EXDATE:2026"), "{body}");
    }

    #[test]
    fn another_spelling_of_an_all_day_deletion_names_the_same_date() {
        // Hours off local midnight either way — another writer's day (95).
        let body = new_event_to_ical(
            "holiday-uid",
            &all_day_series(
                "FREQ=DAILY",
                vec![
                    local_midnight_utc(2026, 12, 29) + chrono::Duration::hours(3),
                    local_midnight_utc(2026, 12, 31) - chrono::Duration::hours(3),
                ],
            ),
        );
        assert!(body.contains("EXDATE;VALUE=DATE:20261229"), "{body}");
        assert!(body.contains("EXDATE;VALUE=DATE:20261231"), "{body}");
    }

    #[test]
    fn a_timed_series_keeps_its_instants() {
        let mut event = all_day_series(
            "FREQ=DAILY;UNTIL=20261231T235959Z",
            vec![Utc.with_ymd_and_hms(2026, 12, 30, 9, 0, 0).unwrap()],
        );
        event.all_day = false;
        event.start = Utc.with_ymd_and_hms(2026, 12, 28, 9, 0, 0).unwrap();
        event.end = Utc.with_ymd_and_hms(2026, 12, 28, 10, 0, 0).unwrap();
        let body = new_event_to_ical("standup-uid", &event);
        assert!(
            body.contains("RRULE:FREQ=DAILY;UNTIL=20261231T235959Z"),
            "{body}"
        );
        assert!(body.contains("EXDATE:20261230T090000Z"), "{body}");
    }

    #[test]
    fn an_all_day_series_keeps_its_dates_through_a_read_and_a_write() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:holiday@aperio\r
SUMMARY:Holiday\r
DTSTART;VALUE=DATE:20261228\r
DTEND;VALUE=DATE:20261229\r
RRULE:FREQ=DAILY;UNTIL=20261231\r
EXDATE;VALUE=DATE:20261230\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        let rewritten = event_to_ical(&events[0]);
        assert!(
            rewritten.contains("RRULE:FREQ=DAILY;UNTIL=20261231\r\n"),
            "{rewritten}"
        );
        assert!(
            rewritten.contains("EXDATE;VALUE=DATE:20261230"),
            "{rewritten}"
        );
    }

    #[test]
    fn an_all_day_rule_writes_its_date_time_end_as_a_date() {
        assert_eq!(
            all_day_rule("FREQ=DAILY;UNTIL=20261231T235959Z"),
            "FREQ=DAILY;UNTIL=20261231"
        );
        assert_eq!(
            all_day_rule("RRULE:freq=weekly;until=20261231t120000;BYDAY=MO"),
            "RRULE:freq=weekly;until=20261231;BYDAY=MO"
        );
        for unchanged in [
            "FREQ=DAILY;UNTIL=20261231",
            "FREQ=DAILY;COUNT=3",
            "FREQ=DAILY",
        ] {
            assert_eq!(all_day_rule(unchanged), unchanged);
        }
    }

    /// Server → Aperio → server round-trip: DATE boundaries read from a
    /// server body must serialise back to the SAME dates, regardless of
    /// the machine's timezone.
    #[test]
    fn all_day_date_boundaries_round_trip() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:conf@aperio\r
SUMMARY:Conference\r
DTSTART;VALUE=DATE:20260610\r
DTEND;VALUE=DATE:20260612\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        let ev = &events[0];
        assert!(ev.all_day);
        let rewritten = event_to_ical(ev);
        assert!(
            rewritten.contains("DTSTART;VALUE=DATE:20260610"),
            "{rewritten}"
        );
        assert!(
            rewritten.contains("DTEND;VALUE=DATE:20260612"),
            "{rewritten}"
        );
    }

    /// The renderer writes no meeting lines at all, whatever the event asks
    /// for: they are the write path's to carry or add (`adapter_caldav::scheduling`).
    #[test]
    fn the_renderer_writes_no_meeting_lines() {
        let event = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Review".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 20, 8, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 20, 9, 0, 0).unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: vec!["Alice <alice@example.com>".into(), "bob@example.com".into()],
            send_invitations: true,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let body = new_event_to_ical("uid-1", &event);
        assert!(!body.contains("ORGANIZER"), "{body}");
        assert!(!body.contains("ATTENDEE"), "{body}");
    }

    #[test]
    fn reads_icloud_style_display_alarm_one_hour_before() {
        // Shape iCloud uses for its default reminder: VALARM with
        // ACTION:DISPLAY + TRIGGER:-PT1H inside the VEVENT.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:meeting@aperio\r
SUMMARY:Meeting\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Meeting\r
TRIGGER:-PT1H\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        assert_eq!(events.len(), 1);
        let reminders = &events[0].reminders;
        assert_eq!(reminders.len(), 1);
        match &reminders[0].kind {
            ReminderKind::Relative { minutes_before } => {
                assert_eq!(*minutes_before, 60);
            }
            other => panic!("expected Relative, got {other:?}"),
        }
    }

    #[test]
    fn reads_day_before_and_absolute_alarms() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:multi-alarm@aperio\r
SUMMARY:Conference\r
DTSTART:20260520T080000Z\r
DTEND:20260520T180000Z\r
BEGIN:VALARM\r
ACTION:AUDIO\r
TRIGGER:-P1D\r
END:VALARM\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Pack laptop\r
TRIGGER;VALUE=DATE-TIME:20260519T200000Z\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        let reminders = &events[0].reminders;
        assert_eq!(reminders.len(), 2);
        assert!(matches!(
            reminders[0].kind,
            ReminderKind::Relative {
                minutes_before: 1440
            }
        ));
        match &reminders[1].kind {
            ReminderKind::Absolute { at } => {
                assert_eq!(*at, Utc.with_ymd_and_hms(2026, 5, 19, 20, 0, 0).unwrap());
            }
            other => panic!("expected Absolute, got {other:?}"),
        }
    }

    #[test]
    fn maps_email_action_to_email_reminder() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:email-alarm@aperio\r
SUMMARY:Renewal\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
BEGIN:VALARM\r
ACTION:EMAIL\r
ATTENDEE:mailto:user@example.com\r
DESCRIPTION:Renewal due\r
SUMMARY:Renewal\r
TRIGGER:-PT15M\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        match &events[0].reminders[0].kind {
            ReminderKind::Email { minutes_before } => {
                assert_eq!(*minutes_before, 15);
            }
            other => panic!("expected Email, got {other:?}"),
        }
    }

    #[test]
    fn skips_unknown_actions() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:procedure@aperio\r
SUMMARY:Legacy\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
BEGIN:VALARM\r
ACTION:PROCEDURE\r
TRIGGER:-PT5M\r
END:VALARM\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
TRIGGER:-PT10M\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
";
        // RFC 5545 §3.8.6.1: an application MUST ignore an alarm whose
        // action it does not recognise, and PROCEDURE is RFC 2445's, gone
        // from RFC 5545. It used to read as a pop-up and came back from the
        // next save as one; now it is left out and a save carries it back
        // as written (`hidden_alarms`), so nothing is lost.
        let events = parse_calendar_data(body, "cal-1").unwrap();
        assert_eq!(
            events[0].reminders,
            [Reminder {
                kind: ReminderKind::Relative { minutes_before: 10 },
                sound: None,
            }]
        );
    }

    #[test]
    fn round_trips_reminders_through_write_then_read() {
        let event = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Sync".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 20, 8, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 20, 9, 0, 0).unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: vec![
                Reminder {
                    kind: ReminderKind::Relative { minutes_before: 60 },
                    sound: None,
                },
                Reminder {
                    kind: ReminderKind::Absolute {
                        at: Utc.with_ymd_and_hms(2026, 5, 20, 7, 30, 0).unwrap(),
                    },
                    sound: None,
                },
            ],
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let body = new_event_to_ical("round-trip-uid", &event);
        let parsed = parse_calendar_data(&body, "cal-1").unwrap();
        let reminders = &parsed[0].reminders;
        assert_eq!(reminders.len(), 2);
        assert!(matches!(
            reminders[0].kind,
            ReminderKind::Relative { minutes_before: 60 }
        ));
        assert!(matches!(reminders[1].kind, ReminderKind::Absolute { .. }));
    }

    #[test]
    fn parses_duration_edge_cases() {
        assert_eq!(parse_iso_duration_to_minutes_before("-PT1H"), Some(60));
        assert_eq!(parse_iso_duration_to_minutes_before("-PT15M"), Some(15));
        assert_eq!(parse_iso_duration_to_minutes_before("-P1D"), Some(1440));
        assert_eq!(
            parse_iso_duration_to_minutes_before("-P1DT12H"),
            Some(1440 + 720)
        );
        assert_eq!(parse_iso_duration_to_minutes_before("-PT1H30M"), Some(90));
        // No sign = positive iCal duration = fires *after* reference,
        // so minutes_before is negative.
        assert_eq!(parse_iso_duration_to_minutes_before("PT15M"), Some(-15));
        // Garbage input returns None.
        assert_eq!(parse_iso_duration_to_minutes_before("foo"), None);
        assert_eq!(parse_iso_duration_to_minutes_before("-PT"), Some(0));
        assert_eq!(parse_iso_duration_to_minutes_before("-PT5X"), None);
    }

    /// Real iCloud VEVENT bodies — paraphrased from a live capture —
    /// include several X-WR-* / X-APPLE-* properties on the VEVENT
    /// itself AND on the VALARM. Some carriers also folded the
    /// DESCRIPTION line. The parser has to walk past all of that and
    /// still pick out the relative TRIGGER on the inner VALARM.
    #[test]
    fn reads_real_world_icloud_vevent_with_extra_properties() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//Apple Inc.//iCloud Calendar//EN\r
CALSCALE:GREGORIAN\r
X-WR-CALNAME:Home\r
BEGIN:VEVENT\r
UID:91FA80F1-1234-5678-9ABC-DEF012345678\r
DTSTAMP:20260520T060000Z\r
CREATED:20260519T120000Z\r
LAST-MODIFIED:20260519T120000Z\r
SUMMARY:Zahnarzt\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
SEQUENCE:0\r
X-APPLE-DEFAULT-ALARM:TRUE\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Event reminder\r
TRIGGER:-PT15M\r
UID:91FA80F1-AAAA-BBBB-CCCC-DDDDDDDDDDDD\r
X-WR-ALARMUID:91FA80F1-AAAA-BBBB-CCCC-DDDDDDDDDDDD\r
X-APPLE-DEFAULT-ALARM:TRUE\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        assert_eq!(events.len(), 1, "expected one VEVENT");
        let reminders = &events[0].reminders;
        assert_eq!(reminders.len(), 1, "iCloud VALARM was dropped during parse",);
        match &reminders[0].kind {
            ReminderKind::Relative { minutes_before } => {
                assert_eq!(*minutes_before, 15);
            }
            other => panic!("expected Relative reminder, got {other:?}"),
        }
    }

    /// A body shaped like what iCloud actually stores for an appointment
    /// created on an iPhone: the account's default alert, written into the
    /// event as a marked VALARM with an identity of its own.
    fn icloud_body_with_default_alarm() -> &'static str {
        "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//Apple Inc.//iCloud Calendar//EN\r
BEGIN:VEVENT\r
UID:evt-1\r
DTSTAMP:20260520T060000Z\r
SUMMARY:Zahnarzt\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
X-APPLE-DEFAULT-ALARM:TRUE\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Event reminder\r
TRIGGER:-PT1H\r
UID:alarm-1\r
X-WR-ALARMUID:alarm-1\r
X-APPLE-DEFAULT-ALARM:TRUE\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
"
    }

    /// The event as Aperio holds it — read back from that same body, which is
    /// how it really reaches a write, with the reminders the user left behind.
    fn event_with_reminders(kinds: Vec<ReminderKind>) -> Event {
        let mut event = parse_calendar_data(icloud_body_with_default_alarm(), "cal-1")
            .unwrap()
            .remove(0);
        event.reminders = kinds
            .into_iter()
            .map(|kind| Reminder { kind, sound: None })
            .collect();
        event
    }

    #[test]
    fn keeps_apples_default_alarm_mark_when_the_reminder_is_untouched() {
        // The whole point. Apple recognises its own default alert by this
        // mark; rebuilding the VEVENT dropped it, so an appointment made on an
        // iPhone came back from a plain title edit with Apple's default
        // looking hand-made.
        let prior = PriorAlarms::read(icloud_body_with_default_alarm());
        let event = event_with_reminders(vec![ReminderKind::Relative { minutes_before: 60 }]);
        let out = event_to_ical_preserving(&event, prior);

        // Counted per LEVEL, not in total: two marks on the alarm and none on
        // the event would satisfy a bare count of two.
        let (event_part, alarm_part) = out.split_once("BEGIN:VALARM").unwrap();
        assert!(
            event_part.contains("X-APPLE-DEFAULT-ALARM:TRUE"),
            "the mark is missing from the event itself:\n{out}"
        );
        assert!(
            alarm_part.contains("X-APPLE-DEFAULT-ALARM:TRUE"),
            "the mark is missing from the alarm:\n{out}"
        );
        assert_eq!(out.matches("X-APPLE-DEFAULT-ALARM").count(), 2, "{out}");
        // Anchored to a whole line: `X-WR-ALARMUID:alarm-1` contains the same
        // text, so a bare substring test cannot see the loss it names.
        assert!(
            out.contains("\r\nUID:alarm-1\r\n"),
            "the alarm's own identity was lost:\n{out}"
        );
        assert!(
            out.contains("X-WR-ALARMUID:alarm-1"),
            "an unknown X-property was dropped:\n{out}"
        );
        // The server's own spelling survives: we would write -PT3600S for the
        // very same reminder, and re-spelling an alarm nobody touched is
        // exactly the damage this avoids.
        assert!(
            out.contains("TRIGGER:-PT1H"),
            "the untouched alarm was re-spelled:\n{out}"
        );
        // DESCRIPTION stays ours — it is the title being written.
        assert!(out.contains("DESCRIPTION:Zahnarzt"), "{out}");
    }

    #[test]
    fn drops_the_mark_once_the_user_moves_the_reminder() {
        // 60 → 30 is the user's choice, not the account's default any more.
        let prior = PriorAlarms::read(icloud_body_with_default_alarm());
        let event = event_with_reminders(vec![ReminderKind::Relative { minutes_before: 30 }]);
        let out = event_to_ical_preserving(&event, prior);

        assert!(
            !out.contains("X-APPLE-DEFAULT-ALARM"),
            "a reminder the user moved must not still claim to be the account default:\n{out}"
        );
        assert!(
            !out.contains("UID:alarm-1"),
            "a changed reminder must not inherit the old alarm's identity:\n{out}"
        );
        assert!(out.contains("TRIGGER:-PT1800S"), "{out}");
    }

    #[test]
    fn drops_the_mark_once_the_user_adds_a_reminder_beside_it() {
        // The kept alarm is still Apple's, but the SET is no longer the
        // account's default — and handing a changed set back still marked
        // invites the account to repair it into what its default says.
        let prior = PriorAlarms::read(icloud_body_with_default_alarm());
        let event = event_with_reminders(vec![
            ReminderKind::Relative { minutes_before: 60 },
            ReminderKind::Relative { minutes_before: 10 },
        ]);
        let out = event_to_ical_preserving(&event, prior);

        assert!(
            !out.contains("X-APPLE-DEFAULT-ALARM"),
            "an extended set must not stay marked as the account default:\n{out}"
        );
        // The untouched alarm still keeps its identity — that is not the mark.
        assert!(out.contains("UID:alarm-1"), "{out}");
    }

    #[test]
    fn removing_the_reminder_takes_the_mark_with_it() {
        let prior = PriorAlarms::read(icloud_body_with_default_alarm());
        let event = event_with_reminders(Vec::new());
        let out = event_to_ical_preserving(&event, prior);

        assert!(!out.contains("BEGIN:VALARM"), "{out}");
        assert!(!out.contains("X-APPLE-DEFAULT-ALARM"), "{out}");
    }

    #[test]
    fn two_identical_reminders_take_two_different_alarms() {
        // Both alarms fire an hour before and are indistinguishable after the
        // parse. Each may be claimed once, or one alarm's identity would be
        // written twice and the other's lost.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VEVENT\r
UID:evt-1\r
DTSTAMP:20260520T060000Z\r
SUMMARY:Zahnarzt\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:a\r
TRIGGER:-PT1H\r
UID:alarm-a\r
END:VALARM\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:b\r
TRIGGER:-PT60M\r
UID:alarm-b\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
";
        let prior = PriorAlarms::read(body);
        let event = event_with_reminders(vec![
            ReminderKind::Relative { minutes_before: 60 },
            ReminderKind::Relative { minutes_before: 60 },
        ]);
        let out = event_to_ical_preserving(&event, prior);

        assert!(out.contains("UID:alarm-a"), "{out}");
        assert!(out.contains("UID:alarm-b"), "{out}");
        assert_eq!(out.matches("UID:alarm-a").count(), 1, "{out}");
    }

    #[test]
    fn an_overrides_alarms_are_not_the_masters() {
        // One resource, master plus a modified occurrence. `event_to_ical`
        // only ever writes the master, so only the master's alarms may be
        // inherited — the override's belong to that one occurrence.
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VEVENT\r
UID:evt-1\r
DTSTAMP:20260520T060000Z\r
SUMMARY:Serie\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
RRULE:FREQ=WEEKLY\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:master\r
TRIGGER:-PT1H\r
UID:alarm-master\r
END:VALARM\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:evt-1\r
RECURRENCE-ID:20260527T080000Z\r
DTSTAMP:20260520T060000Z\r
SUMMARY:Serie\r
DTSTART:20260527T090000Z\r
DTEND:20260527T100000Z\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:override\r
TRIGGER:-PT1H\r
UID:alarm-override\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
";
        let prior = PriorAlarms::read(body);
        let event = event_with_reminders(vec![ReminderKind::Relative { minutes_before: 60 }]);
        let out = event_to_ical_preserving(&event, prior);

        assert!(out.contains("UID:alarm-master"), "{out}");
        assert!(!out.contains("alarm-override"), "{out}");
    }

    #[test]
    fn a_new_appointment_never_forges_the_mark() {
        // Apple's mark is Apple's to apply. A create has no previous copy, and
        // event_to_ical without one must behave exactly as it always did.
        let event = event_with_reminders(vec![ReminderKind::Relative { minutes_before: 60 }]);
        let out = event_to_ical(&event);
        assert!(!out.contains("X-APPLE-DEFAULT-ALARM"), "{out}");
        assert!(out.contains("TRIGGER:-PT3600S"), "{out}");
    }

    /// An event carrying one alarm Aperio can read and one it cannot.
    fn body_with_an_unreadable_alarm(unreadable: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VEVENT\r
UID:evt-1\r
DTSTAMP:20260520T060000Z\r
SUMMARY:Zahnarzt\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
X-APPLE-DEFAULT-ALARM:TRUE\r
{unreadable}BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Event reminder\r
TRIGGER:-PT1H\r
UID:alarm-hour\r
X-APPLE-DEFAULT-ALARM:TRUE\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
"
        )
    }

    #[test]
    fn an_alarm_aperio_cannot_read_goes_back_as_the_server_wrote_it() {
        // A trigger this crate's duration parser cannot read (a month, which
        // RFC 5545 durations do not have) never reaches the editor. The
        // rebuild used to drop the VALARM, so a title edit deleted an alert
        // nobody could see. Now it goes back verbatim, mark and identity
        // included, and the set the PUT carries is the server's: still the
        // account's default.
        let month = "BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Event reminder\r
TRIGGER:-P1M\r
UID:alarm-month\r
X-APPLE-DEFAULT-ALARM:TRUE\r
END:VALARM\r
";
        let prior = PriorAlarms::read(&body_with_an_unreadable_alarm(month));
        let event = event_with_reminders(vec![ReminderKind::Relative { minutes_before: 60 }]);
        let out = event_to_ical_preserving(&event, prior);

        assert!(
            out.contains(month),
            "the unreadable alarm was not carried:\n{out}"
        );
        let (event_part, _) = out.split_once("BEGIN:VALARM").unwrap();
        assert!(
            event_part.contains("X-APPLE-DEFAULT-ALARM:TRUE"),
            "nothing left the set, so it is still the account default:\n{out}"
        );
        assert_eq!(out.matches("X-APPLE-DEFAULT-ALARM").count(), 3, "{out}");
    }

    /// Apple's "1 week before" (`TRIGGER:-P1W`) reads as seven days before,
    /// and an untouched one goes back as the server wrote it.
    #[test]
    fn apples_week_reads_as_seven_days_and_goes_back_untouched() {
        let week = "BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Event reminder\r
TRIGGER:-P1W\r
UID:alarm-week\r
END:VALARM\r
";
        let body = body_with_an_unreadable_alarm(week);
        let read = parse_calendar_data(&body, "cal-1").unwrap().remove(0);
        let kinds: Vec<_> = read.reminders.iter().map(|r| r.kind.clone()).collect();
        assert!(
            kinds.contains(&ReminderKind::Relative {
                minutes_before: 7 * 24 * 60
            }),
            "{kinds:?}"
        );
        let out = event_to_ical_preserving(&read, PriorAlarms::read(&body));
        // Claimed like any untouched alarm: its trigger and identity stay.
        assert!(out.contains("TRIGGER:-P1W"), "{out}");
        assert!(out.contains("UID:alarm-week"), "{out}");
    }

    /// `TRIGGER;RELATED=END` is a reminder before the END: read as one, and
    /// written as one; an e-mail alarm from the end is not read.
    #[test]
    fn a_reminder_before_the_end_reads_and_writes_as_one() {
        let end = "BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Event reminder\r
TRIGGER;RELATED=END:-PT5M\r
END:VALARM\r
BEGIN:VALARM\r
ACTION:EMAIL\r
DESCRIPTION:Event reminder\r
SUMMARY:Event reminder\r
ATTENDEE:mailto:toni@example.org\r
TRIGGER;RELATED=END:-PT10M\r
END:VALARM\r
";
        let read = parse_calendar_data(&body_with_an_unreadable_alarm(end), "cal-1")
            .unwrap()
            .remove(0);
        let kinds: Vec<_> = read.reminders.iter().map(|r| r.kind.clone()).collect();
        assert_eq!(
            kinds,
            vec![
                ReminderKind::RelativeToEnd { minutes_before: 5 },
                ReminderKind::Relative { minutes_before: 60 },
            ]
        );

        let event = event_with_reminders(vec![ReminderKind::RelativeToEnd { minutes_before: 10 }]);
        let out = event_to_ical(&event);
        assert!(out.contains("TRIGGER;RELATED=END:-PT600S"), "{out}");
    }

    /// Apple's silent alarm, exactly as the iPhone writes it.
    const SILENT: &str = "BEGIN:VALARM\r
ACTION:NONE\r
TRIGGER;VALUE=DATE-TIME:19760401T005545Z\r
END:VALARM\r
";

    /// What iCloud stores for an appointment made on an iPhone (iOS 27.2,
    /// captured 2026-11-08, UIDs replaced): the alert chosen, then the silent
    /// alarm.
    fn iphone_body(start: &str, end: &str, trigger: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r
CALSCALE:GREGORIAN\r
PRODID:-//Apple Inc.//iPhone OS 27.2//EN\r
VERSION:2.0\r
BEGIN:VEVENT\r
CREATED:20261108T143002Z\r
{end}\r
DTSTAMP:20261108T143002Z\r
{start}\r
LAST-MODIFIED:20261108T143002Z\r
SEQUENCE:0\r
SUMMARY:Probe\r
UID:5E1D0C8A-0000-4000-8000-000000000001\r
TRANSP:OPAQUE\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Erinnerung\r
TRIGGER:{trigger}\r
UID:5E1D0C8A-0000-4000-8000-0000000000A1\r
X-WR-ALARMUID:5E1D0C8A-0000-4000-8000-0000000000A1\r
END:VALARM\r
{SILENT}END:VEVENT\r
END:VCALENDAR\r
"
        )
    }

    fn reminders_of(body: &str) -> Vec<ReminderKind> {
        parse_calendar_data(body, "cal-1").unwrap()[0]
            .reminders
            .iter()
            .map(|r| r.kind.clone())
            .collect()
    }

    #[test]
    fn apples_silent_alarm_is_no_reminder() {
        // "At time of event" on a timed appointment, "On day of event (9 AM)"
        // on an all-day one: one reminder each, never a second one in 1976.
        let timed = iphone_body("DTSTART:20261214T140000Z", "DTEND:20261214T150000Z", "PT0S");
        assert_eq!(
            reminders_of(&timed),
            [ReminderKind::Relative { minutes_before: 0 }]
        );
        let all_day = iphone_body(
            "DTSTART;VALUE=DATE:20261214",
            "DTEND;VALUE=DATE:20261215",
            "PT9H",
        );
        assert_eq!(
            reminders_of(&all_day),
            [ReminderKind::Relative {
                minutes_before: -540
            }]
        );
        // "None" on the iPhone is the silent alarm alone.
        let none = timed.replace(
            &timed[timed.find("BEGIN:VALARM").unwrap()..timed.find(SILENT).unwrap()],
            "",
        );
        assert!(none.contains(SILENT) && none.matches("BEGIN:VALARM").count() == 1);
        assert!(reminders_of(&none).is_empty());
        assert!(raw_alarm_reminder(SILENT).is_none());
    }

    #[test]
    fn the_ignored_trigger_is_no_reminder_whatever_the_action() {
        // A silent alarm Aperio's saves rewrote as one that shows, and RFC
        // 9074's alarm on leaving a place: neither rings at that instant.
        for alarm in [
            "BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Probe\r\nTRIGGER;VALUE=DATE-TIME:19760401T005545Z\r\nEND:VALARM\r\n",
            "BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER;VALUE=DATE-TIME:19760401T005545Z\r\nPROXIMITY:DEPART\r\nEND:VALARM\r\n",
        ] {
            assert!(raw_alarm_reminder(alarm).is_none(), "{alarm}");
        }
    }

    /// The iPhone appointment as Aperio holds it after the read, with the
    /// reminders the user left.
    fn iphone_edit(kinds: Vec<ReminderKind>) -> (String, Event) {
        let body = iphone_body("DTSTART:20261214T140000Z", "DTEND:20261214T150000Z", "PT0S");
        let mut event = parse_calendar_data(&body, "cal-1").unwrap().remove(0);
        event.title = "Probe umbenannt".into();
        event.reminders = kinds
            .into_iter()
            .map(|kind| Reminder { kind, sound: None })
            .collect();
        (body, event)
    }

    #[test]
    fn a_save_carries_apples_silent_alarm_back_unchanged() {
        // Before: a title edit wrote the silent alarm back as a DISPLAY alarm
        // at 1976 — the iPhone then showed an alert "at time of event" and
        // added its default beside it (live test E6, 2026-11-08).
        for kinds in [
            vec![ReminderKind::Relative { minutes_before: 0 }],
            vec![ReminderKind::Relative { minutes_before: 15 }],
            Vec::new(),
        ] {
            let (body, event) = iphone_edit(kinds.clone());
            let out = event_to_ical_preserving(&event, PriorAlarms::read(&body));
            assert_eq!(out.matches(SILENT).count(), 1, "{kinds:?}:\n{out}");
            assert_eq!(
                out.matches("19760401T005545Z").count(),
                1,
                "{kinds:?}:\n{out}"
            );
            // After Aperio's own alarms, inside the VEVENT.
            let silent_at = out.find(SILENT).unwrap();
            assert!(
                out[silent_at..].starts_with(&format!("{SILENT}END:VEVENT\r\n")),
                "{out}"
            );
            assert_eq!(
                reminders_of(&out),
                kinds,
                "the read shows exactly the user's reminders:\n{out}"
            );
        }
    }

    #[test]
    fn a_save_puts_a_rewritten_silent_alarm_back_as_the_iphone_wrote_it() {
        // An iPhone appointment that an earlier Aperio save damaged.
        let (body, event) = iphone_edit(vec![ReminderKind::Relative { minutes_before: 0 }]);
        let damaged = body.replace(
            SILENT,
            "BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Probe\r\nTRIGGER;VALUE=DATE-TIME:19760401T005545Z\r\nEND:VALARM\r\n",
        );
        let out = event_to_ical_preserving(&event, PriorAlarms::read(&damaged));
        assert_eq!(out.matches(SILENT).count(), 1, "{out}");
        assert_eq!(out.matches("19760401T005545Z").count(), 1, "{out}");

        // Damaged AND the real one beside it: one silent alarm, not two.
        let both = damaged.replace("END:VEVENT", &format!("{SILENT}END:VEVENT"));
        let out = event_to_ical_preserving(&event, PriorAlarms::read(&both));
        assert_eq!(out.matches("19760401T005545Z").count(), 1, "{out}");
    }

    #[test]
    fn an_occurrence_keeps_its_own_hidden_alarms_not_the_masters() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VEVENT\r
UID:evt-1\r
DTSTAMP:20260520T060000Z\r
SUMMARY:Serie\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
RRULE:FREQ=WEEKLY\r
BEGIN:VALARM\r
ACTION:X-MASTER\r
TRIGGER:-PT1H\r
END:VALARM\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:evt-1\r
RECURRENCE-ID:20260527T080000Z\r
DTSTAMP:20260520T060000Z\r
SUMMARY:Serie\r
DTSTART:20260527T090000Z\r
DTEND:20260527T100000Z\r
BEGIN:VALARM\r
ACTION:NONE\r
TRIGGER;VALUE=DATE-TIME:19760401T005545Z\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
";
        let slot = Utc.with_ymd_and_hms(2026, 5, 27, 8, 0, 0).unwrap();
        let occurrence = PriorAlarms::read_occurrence(body, slot);
        let event = event_with_reminders(Vec::new());
        let out = event_to_ical_preserving(&event, occurrence);
        assert!(out.contains(SILENT), "{out}");
        assert!(!out.contains("X-MASTER"), "{out}");

        let master = event_to_ical_preserving(&event, PriorAlarms::read(body));
        assert!(master.contains("ACTION:X-MASTER"), "{master}");
        assert!(!master.contains("ACTION:NONE"), "{master}");
    }

    #[test]
    fn a_bare_lf_copy_hands_its_hidden_alarm_back_in_crlf() {
        let (body, event) = iphone_edit(Vec::new());
        let lf = body.replace("\r\n", "\n");
        let out = event_to_ical_preserving(&event, PriorAlarms::read(&lf));
        assert_eq!(out.matches(SILENT).count(), 1, "{out:?}");
    }

    #[test]
    fn an_untouched_alarm_relative_to_the_end_keeps_its_text_and_identity() {
        // RELATED=END is read as a reminder before the END (since 2026-11-09),
        // so an untouched one is claimed like any other: its trigger text and
        // identity go back as the server wrote them, and the set is still the
        // account's default.
        let end = "BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Event reminder\r
TRIGGER;RELATED=END:-PT15M\r
UID:alarm-end\r
END:VALARM\r
";
        let prior = PriorAlarms::read(&body_with_an_unreadable_alarm(end));
        let event = event_with_reminders(vec![
            ReminderKind::RelativeToEnd { minutes_before: 15 },
            ReminderKind::Relative { minutes_before: 60 },
        ]);
        let out = event_to_ical_preserving(&event, prior);

        assert!(out.contains("UID:alarm-end"), "{out}");
        assert!(out.contains("TRIGGER;RELATED=END:-PT15M"), "{out}");
        let (event_part, _) = out.split_once("BEGIN:VALARM").unwrap();
        assert!(event_part.contains("X-APPLE-DEFAULT-ALARM:TRUE"), "{out}");

        // Moved to before the START, it is another reminder: the server's
        // alarm goes, identity and all.
        let prior = PriorAlarms::read(&body_with_an_unreadable_alarm(end));
        let event = event_with_reminders(vec![
            ReminderKind::Relative { minutes_before: 15 },
            ReminderKind::Relative { minutes_before: 60 },
        ]);
        let out = event_to_ical_preserving(&event, prior);
        assert!(!out.contains("UID:alarm-end"), "{out}");
        assert!(!out.contains("RELATED=END"), "{out}");
    }

    #[test]
    fn an_audio_alarm_is_not_dressed_up_as_a_display_one() {
        // RFC 5545 §3.6.6 gives each ACTION its own allowed properties, and an
        // AUDIO alarm may not carry a DESCRIPTION. Inheriting the ACTION while
        // still authoring the DESCRIPTION built exactly that body — which a
        // validating server answers with 403.
        let prior = PriorAlarms::read(
            "BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VEVENT\r
UID:evt-1\r
DTSTAMP:20260520T060000Z\r
SUMMARY:Zahnarzt\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
BEGIN:VALARM\r
ACTION:AUDIO\r
TRIGGER:-PT1H\r
UID:alarm-audio\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
",
        );
        let event = event_with_reminders(vec![ReminderKind::Relative { minutes_before: 60 }]);
        let out = event_to_ical_preserving(&event, prior);

        assert!(
            !out.contains("ACTION:AUDIO"),
            "we build a DISPLAY alarm; wearing the old ACTION makes it invalid:\n{out}"
        );
        assert!(out.contains("ACTION:DISPLAY"), "{out}");
    }

    #[test]
    fn a_property_this_crate_cannot_re_quote_is_not_carried_over() {
        // The writer only re-quotes a parameter value containing `:` or `;`,
        // so a comma inside one comes back UNQUOTED — and RFC 5545 §3.2 then
        // reads it as a list of values. Every real street address has a comma
        // in it. These properties used to be dropped on every write; handing
        // them back mangled would be new damage, not a repair.
        let prior = PriorAlarms::read(
            "BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VEVENT\r
UID:evt-1\r
DTSTAMP:20260520T060000Z\r
SUMMARY:Zahnarzt\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
BEGIN:VALARM\r
ACTION:DISPLAY\r
DESCRIPTION:Event reminder\r
TRIGGER:-PT1H\r
UID:alarm-1\r
X-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-ADDRESS=\"Hauptstr. 1, Berlin\":geo:52.5,13.4\r
END:VALARM\r
END:VEVENT\r
END:VCALENDAR\r
",
        );
        let event = event_with_reminders(vec![ReminderKind::Relative { minutes_before: 60 }]);
        let out = event_to_ical_preserving(&event, prior);

        assert!(
            !out.contains("X-ADDRESS"),
            "a parameter we cannot re-quote must not be written back:\n{out}"
        );
        assert!(
            !out.contains("UID:alarm-1"),
            "the alarm is not reproducible, so nothing of it is inherited:\n{out}"
        );
    }

    #[test]
    fn an_unreadable_previous_copy_costs_only_the_preservation() {
        let prior = PriorAlarms::read("not an icalendar body at all");
        let event = event_with_reminders(vec![ReminderKind::Relative { minutes_before: 60 }]);
        let out = event_to_ical_preserving(&event, prior);
        assert!(
            out.contains("BEGIN:VALARM"),
            "the write itself must stand:\n{out}"
        );
        assert!(!out.contains("X-APPLE-DEFAULT-ALARM"), "{out}");
    }

    /// The far end of the chain in `shared/contracts/calendarDefaultReminders.json`.
    ///
    /// host-core pins the near end — the stored pref becoming a new
    /// appointment's own reminder (`wire_contract` in host-core's reminders.rs,
    /// same fixture). This pins what a CalDAV server then receives, which is
    /// the only thing an iPhone or a voice assistant can act on.
    ///
    /// Together the two replace the part of the manual device test that a
    /// machine can check: set a calendar's default to "attached", create an
    /// appointment, and see the alarm arrive at the provider. What is left for
    /// a real device is only what Apple and Amazon do with it afterwards.
    mod calendar_default_reminders_contract {
        use super::*;

        /// `include_str!`, so moving the fixture breaks the BUILD rather than
        /// quietly skipping the contract.
        const CONTRACT: &str =
            include_str!("../../../shared/contracts/calendarDefaultReminders.json");

        /// The reminders a contract sample describes, built from its
        /// language-neutral `entries` rather than from a Rust literal — the
        /// point is that the shape comes from the shared file.
        fn attached_reminders_of(sample_name: &str) -> Vec<Reminder> {
            let contract: serde_json::Value =
                serde_json::from_str(CONTRACT).expect("the contract fixture is valid JSON");
            let sample = contract["samples"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["name"] == sample_name)
                .unwrap_or_else(|| panic!("no contract sample called '{sample_name}'"))
                .clone();
            sample["entries"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|e| e["attach"].as_bool().unwrap())
                .map(|e| Reminder {
                    kind: match e["kind"].as_str().unwrap() {
                        "relative" => ReminderKind::Relative {
                            minutes_before: e["minutes_before"].as_i64().unwrap(),
                        },
                        "absolute" => ReminderKind::Absolute {
                            at: e["at"].as_str().unwrap().parse().unwrap(),
                        },
                        other => panic!("contract sample uses an unhandled kind '{other}'"),
                    },
                    sound: None,
                })
                .collect()
        }

        fn new_appointment(reminders: Vec<Reminder>) -> NewEvent {
            NewEvent {
                organized_elsewhere: false,
                organizer: None,
                title: "Zahnarzt".into(),
                description: None,
                location: None,
                start: Utc.with_ymd_and_hms(2026, 9, 6, 8, 0, 0).unwrap(),
                end: Utc.with_ymd_and_hms(2026, 9, 6, 9, 0, 0).unwrap(),
                all_day: false,
                recurrence: None,
                tzid: None,
                end_tzid: None,
                color_label: None,
                color_hex: None,
                reminders,
                sound: None,
                attendees: Vec::new(),
                send_invitations: false,
                uid_to_keep: None,
                key: None,
                resumes: None,
                keeps_invitation: false,
                invites_by_file: false,
                changed_occurrences: Vec::new(),
            }
        }

        #[test]
        fn a_calendar_default_reaches_the_wire_as_a_valarm() {
            let reminders = attached_reminders_of("mixed-list-both-placements");
            assert_eq!(reminders.len(), 1, "one attached entry in that sample");
            let out = new_event_to_ical("evt-1", &new_appointment(reminders));

            assert_eq!(
                out.matches("BEGIN:VALARM").count(),
                1,
                "the attached default has to arrive as exactly one alarm:\n{out}"
            );
            assert!(out.contains("ACTION:DISPLAY"), "{out}");
            // An hour before, in the spelling this crate produces.
            assert!(
                out.contains("TRIGGER:-PT3600S"),
                "the alarm does not fire an hour before:\n{out}"
            );
        }

        #[test]
        fn an_appointment_with_no_reminders_carries_no_alarm() {
            // The other half of the promise: a calendar whose defaults all
            // stay in Aperio must not put anything on the wire, or every
            // client of that calendar would ring for a setting the user
            // deliberately kept local. (On iCloud the CalDAV adapter adds
            // Apple's silent alarm, which rings nowhere: it only stops an
            // iPhone adding its own default, `apple_alarm::with_silent_alarm`.)
            let out = new_event_to_ical("evt-1", &new_appointment(Vec::new()));
            assert!(!out.contains("BEGIN:VALARM"), "{out}");
        }

        #[test]
        fn an_absolute_default_reaches_the_wire_at_its_exact_instant() {
            let reminders = attached_reminders_of("absolute");
            let out = new_event_to_ical("evt-1", &new_appointment(reminders));
            assert!(
                out.contains("TRIGGER;VALUE=DATE-TIME:20260906T130000Z"),
                "the fixed moment did not survive:\n{out}"
            );
        }
    }

    #[test]
    fn ignores_non_vevent_components() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VTODO\r
UID:task@aperio\r
SUMMARY:Task\r
END:VTODO\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        assert!(events.is_empty());
    }

    fn color_new_event(color_hex: Option<&str>) -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Painted".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 20, 8, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 20, 9, 0, 0).unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: color_hex.map(str::to_string),
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    #[test]
    fn writes_color_property_only_when_color_hex_set() {
        let with = new_event_to_ical("uid-c", &color_new_event(Some("#4285f4")));
        assert!(
            with.contains("COLOR:#4285f4"),
            "expected COLOR line, got:\n{with}"
        );
        // Absent color_hex → no COLOR property at all.
        let without = new_event_to_ical("uid-c", &color_new_event(None));
        assert!(
            !without.contains("COLOR:"),
            "unexpected COLOR line:\n{without}"
        );
    }

    #[test]
    fn reads_color_hex_property_into_color_hex() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:colored@aperio\r
SUMMARY:Colored\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
COLOR:#FF0000\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        // Hex is normalised to lowercase #rrggbb; color_label stays None
        // (the host maps the hex back to a label).
        assert_eq!(events[0].color_hex.as_deref(), Some("#ff0000"));
        assert!(events[0].color_label.is_none());
    }

    #[test]
    fn reads_css3_color_name_into_hex() {
        let body = "BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//test//EN\r
BEGIN:VEVENT\r
UID:named@aperio\r
SUMMARY:Named\r
DTSTART:20260520T080000Z\r
DTEND:20260520T090000Z\r
COLOR:tomato\r
END:VEVENT\r
END:VCALENDAR\r
";
        let events = parse_calendar_data(body, "cal-1").unwrap();
        assert_eq!(events[0].color_hex.as_deref(), Some("#ff6347"));
    }

    #[test]
    fn parse_color_accepts_hex_and_names_and_rejects_garbage() {
        assert_eq!(parse_color("#abc").as_deref(), Some("#aabbcc"));
        assert_eq!(parse_color("#AABBCC").as_deref(), Some("#aabbcc"));
        assert_eq!(parse_color(" #4285f4 ").as_deref(), Some("#4285f4"));
        assert_eq!(parse_color("cornflowerblue").as_deref(), Some("#6495ed"));
        assert_eq!(parse_color("GREY").as_deref(), Some("#808080"));
        assert_eq!(parse_color("not-a-color"), None);
        assert_eq!(parse_color("#12"), None);
        assert_eq!(parse_color("#nothex"), None);
    }

    #[test]
    fn color_round_trips_through_write_then_read() {
        let body = new_event_to_ical("rt-uid", &color_new_event(Some("#34a853")));
        let parsed = parse_calendar_data(&body, "cal-1").unwrap();
        assert_eq!(parsed[0].color_hex.as_deref(), Some("#34a853"));
    }

    /// A text value may end in the very characters of the end line. Cut there,
    /// the block would lose its start, its UID and its end, and the PUT the
    /// whole series goes out in would carry a broken VEVENT.
    #[test]
    fn an_override_block_ends_at_its_own_end_line() {
        let mut event = event_with_reminders(Vec::new());
        event.description = Some("pasted from a file\nEND:VEVENT".into());
        event.location = Some("END:VEVENT".into());
        let block = override_to_vevent(
            &event,
            "/cal/e.ics|series-1",
            "RECURRENCE-ID:20260615T070000Z\r\n",
            PriorAlarms::default(),
            2026..=2026,
        )
        .vevent;
        assert!(
            block.starts_with("BEGIN:VEVENT\r\nRECURRENCE-ID:"),
            "{block}"
        );
        assert!(block.ends_with("\r\nEND:VEVENT\r\n"), "{block}");
        assert!(block.contains("\r\nDTSTART"), "{block}");
        assert!(block.contains("\r\nUID:series-1\r\n"), "{block}");
        assert_eq!(
            block
                .split("\r\n")
                .filter(|line| *line == "END:VEVENT")
                .count(),
            1,
            "{block}"
        );
        assert!(!block.contains("END:VCALENDAR"), "{block}");
    }

    /// A zone name in another case, as some servers store it, is read and
    /// written as Berlin (any case, through the core), not as UTC; the
    /// `TZID` and its `VTIMEZONE` keep the stored spelling (TODO: „Zonennamen
    /// in CalDAV und Microsoft 365 über den Kern auflösen“).
    #[test]
    fn a_zone_name_in_another_case_is_still_its_zone() {
        let at = chrono::NaiveDate::from_ymd_opt(2026, 6, 1)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let read = resolve_with_tzid(at, "europe/berlin", &ZoneDefinitions::default());
        assert_eq!(
            read,
            Some(Utc.with_ymd_and_hms(2026, 6, 1, 7, 0, 0).unwrap())
        );
        let vtz = crate::vtimezone::vtimezone_for("europe/berlin", 2026).expect("a definition");
        assert!(vtz.contains("TZID:europe/berlin"), "{vtz}");
    }

    /// An hour-long event at `start` on both edges in `tzid`.
    fn event_in(tzid: &str, start: DateTime<Utc>) -> Event {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n\
BEGIN:VEVENT\r\nUID:z-1\r\nSUMMARY:Zone\r\nDTSTART:20260101T000000Z\r\n\
DTEND:20260101T010000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut event = parse_calendar_data(body, "cal-1").unwrap().remove(0);
        event.start = start;
        event.end = start + chrono::Duration::hours(1);
        event.tzid = Some(tzid.into());
        event.end_tzid = Some(tzid.into());
        event
    }

    /// A series' zone definition serves the years after its start (L4), read
    /// as a strict reader reads it, through the definition alone. Vancouver
    /// changed its clock twice a year until 2026 and then stayed on -07: a
    /// series from 2018 reads January 2027 at -07. Built for 2018 alone, the
    /// definition took that year's rule for good, and January 2027 read
    /// -08. Karachi kept +05 in 1999 and 2000 but went to +06 in the summers
    /// of 2002, 2008 and 2009: a series from 2000 reads July 2008 at +06,
    /// where one fixed offset read it at +05. A single event keeps the
    /// definition of its own year.
    #[test]
    fn a_series_zone_definition_serves_its_later_years() {
        let read = |tzid: &str, start: DateTime<Utc>, wall: &str| {
            let mut event = event_in(tzid, start);
            event.recurrence = Some(EventRecurrence::new("FREQ=WEEKLY".into(), Vec::new()));
            let written = event_to_ical(&event);
            let at = NaiveDateTime::parse_from_str(wall, "%Y-%m-%d %H:%M").unwrap();
            ZoneDefinitions::from_body(&written).resolve(tzid, at)
        };
        let vancouver = Utc.with_ymd_and_hms(2018, 1, 8, 17, 0, 0).unwrap();
        assert_eq!(
            read("America/Vancouver", vancouver, "2027-01-11 09:00"),
            Some(Utc.with_ymd_and_hms(2027, 1, 11, 16, 0, 0).unwrap())
        );
        assert_eq!(
            read("America/Vancouver", vancouver, "2019-01-14 09:00"),
            Some(Utc.with_ymd_and_hms(2019, 1, 14, 17, 0, 0).unwrap())
        );
        let karachi = Utc.with_ymd_and_hms(2000, 1, 3, 4, 0, 0).unwrap();
        assert_eq!(
            read("Asia/Karachi", karachi, "2008-07-07 09:00"),
            Some(Utc.with_ymd_and_hms(2008, 7, 7, 3, 0, 0).unwrap())
        );
        assert_eq!(
            read("Asia/Karachi", karachi, "2008-12-01 09:00"),
            Some(Utc.with_ymd_and_hms(2008, 12, 1, 4, 0, 0).unwrap())
        );
        let single = event_to_ical(&event_in("America/Vancouver", vancouver));
        assert!(
            single.contains(&crate::vtimezone::vtimezone_for("America/Vancouver", 2018).unwrap()),
            "{single}"
        );
    }

    #[test]
    fn series_years_run_from_the_start_to_the_rules_end() {
        let start = Utc.with_ymd_and_hms(2026, 3, 2, 9, 0, 0).unwrap();
        let rule = |rrule: &str| EventRecurrence::new(rrule.into(), Vec::new());
        assert_eq!(series_years(start, None), 2026..=2026);
        assert_eq!(series_years(start, Some(&rule("FREQ=WEEKLY"))), 2026..=2027);
        assert_eq!(
            series_years(start, Some(&rule("FREQ=WEEKLY;COUNT=3"))),
            2026..=2027
        );
        assert_eq!(
            series_years(start, Some(&rule("FREQ=WEEKLY;UNTIL=20301231T225959Z"))),
            2026..=2030
        );
        assert_eq!(
            series_years(start, Some(&rule("FREQ=WEEKLY;UNTIL=20260401T000000Z"))),
            2026..=2027
        );
        // Past the years the zone data predicts, only its last rule.
        assert_eq!(
            series_years(start, Some(&rule("FREQ=WEEKLY;UNTIL=99991231T235959Z"))),
            2026..=2100
        );
        let late = Utc.with_ymd_and_hms(2150, 3, 2, 9, 0, 0).unwrap();
        assert_eq!(
            series_years(late, Some(&rule("FREQ=WEEKLY;UNTIL=22001231T235959Z"))),
            2150..=2151
        );
    }

    /// A series that "never ends" by an `UNTIL` in 9999 still gets a
    /// definition across its years, not its start's alone (review of L4):
    /// January 2027 reads -07 in Vancouver. A zone without a yearly rule
    /// (Jerusalem) lists its changes no further than ten years past 2100;
    /// with an `UNTIL` in 9000 it listed them to 9010, megabytes per save.
    /// Where the span reaches past the bundled years (a series starting in
    /// 9987), the start's year alone still defines the zone the start names
    /// (RFC 5545 §3.6.5).
    #[test]
    fn a_far_end_keeps_the_definition_bounded() {
        let until = |tzid: &str, start: DateTime<Utc>, year: i32| {
            let mut event = event_in(tzid, start);
            event.recurrence = Some(EventRecurrence::new(
                format!("FREQ=WEEKLY;UNTIL={year}1231T235959Z"),
                Vec::new(),
            ));
            event_to_ical(&event)
        };
        let written = |tzid: &str, start: DateTime<Utc>| until(tzid, start, 9999);
        let vancouver = written(
            "America/Vancouver",
            Utc.with_ymd_and_hms(2018, 1, 8, 17, 0, 0).unwrap(),
        );
        let at = NaiveDateTime::parse_from_str("2027-01-11 09:00", "%Y-%m-%d %H:%M").unwrap();
        assert_eq!(
            ZoneDefinitions::from_body(&vancouver).resolve("America/Vancouver", at),
            Some(Utc.with_ymd_and_hms(2027, 1, 11, 16, 0, 0).unwrap())
        );
        let jerusalem = until(
            "Asia/Jerusalem",
            Utc.with_ymd_and_hms(2026, 1, 5, 8, 0, 0).unwrap(),
            9000,
        );
        assert!(jerusalem.contains("DTSTART:21100"), "lists to 2110");
        assert!(!jerusalem.contains("DTSTART:2111"), "and no further");
        let late = written(
            "America/Vancouver",
            Utc.with_ymd_and_hms(9987, 1, 8, 17, 0, 0).unwrap(),
        );
        assert!(
            late.contains("DTSTART;TZID=America/Vancouver:9987"),
            "{late}"
        );
        assert!(late.contains("TZID:America/Vancouver\r\n"), "{late}");
    }

    /// A series whose start names a zone only its resource defines (Outlook's
    /// "Customized Time Zone") gets a RECURRENCE-ID in that zone, read
    /// through the definition (L3); before, its first changed occurrence was
    /// refused until the master had been saved on a named zone. A slot in
    /// the hour the autumn change repeats is refused, both passes, as for a
    /// tzdata zone; without the definition the zone is unknown.
    #[test]
    fn a_zone_only_the_resource_defines_names_its_occurrences() {
        let body = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VTIMEZONE\r\nTZID:Customized Time Zone\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n\
END:VCALENDAR\r\n";
        let zones = ZoneDefinitions::from_body(body);
        let master = "BEGIN:VEVENT\r\nUID:c-1\r\n\
DTSTART;TZID=Customized Time Zone:20260706T090000\r\n\
RRULE:FREQ=DAILY\r\nEND:VEVENT\r\n";
        let mint = |slot, zones| mint_recurrence_id(master, slot, "\r\n", zones);
        assert_eq!(
            mint(Utc.with_ymd_and_hms(2026, 7, 20, 7, 0, 0).unwrap(), &zones),
            Ok("RECURRENCE-ID;TZID=Customized Time Zone:20260720T090000\r\n".to_string())
        );
        assert_eq!(
            mint(Utc.with_ymd_and_hms(2026, 11, 16, 8, 0, 0).unwrap(), &zones),
            Ok("RECURRENCE-ID;TZID=Customized Time Zone:20261116T090000\r\n".to_string())
        );
        // 02:30 on 25 October 2026 shows twice: 00:30 and 01:30 UTC.
        for hour in [0, 1] {
            assert_eq!(
                mint(
                    Utc.with_ymd_and_hms(2026, 10, 25, hour, 30, 0).unwrap(),
                    &zones
                ),
                Err(SlotRefusal::AmbiguousLocalTime)
            );
        }
        assert_eq!(
            mint(
                Utc.with_ymd_and_hms(2026, 7, 20, 7, 0, 0).unwrap(),
                &ZoneDefinitions::default()
            ),
            Err(SlotRefusal::UnknownZone("Customized Time Zone".into()))
        );
    }

    /// A definition no tzdata zone runs is repeated on UTC (F5). Off UTC,
    /// Aperio's days are not the definition's: Monday 19:00 at -06:00 is
    /// Tuesday in UTC, and Aperio's "Mondays" fall on the definition's
    /// Sundays. No slot of such a series gets a RECURRENCE-ID; each would
    /// name no occurrence of the master on the server (rounds 1 and 2 of L3).
    /// A series on UTC that starts in winter agrees with it in winter, and
    /// its summer slots, an hour off there, are refused; one that starts in
    /// summer is repeated an hour off its own, so all its slots are.
    #[test]
    fn a_defined_zone_names_only_the_occurrences_aperio_shares_with_it() {
        let definition = |name: &str, winter: &str, summer: &str| {
            format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:{name}\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:{summer}\r\nTZOFFSETTO:{winter}\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:{winter}\r\nTZOFFSETTO:{summer}\r\n\
RRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=4\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n\
END:VCALENDAR\r\n"
            )
        };
        // Mexico's rules before 2023, and London's offsets on those dates.
        let mexico = ZoneDefinitions::from_body(&definition("Alt Mexiko", "-0600", "-0500"));
        let london = ZoneDefinitions::from_body(&definition("Alt London", "+0000", "+0100"));
        for (zones, name, first) in [
            (
                &mexico,
                "Alt Mexiko",
                Utc.with_ymd_and_hms(2026, 1, 6, 1, 0, 0).unwrap(),
            ),
            (
                &london,
                "Alt London",
                Utc.with_ymd_and_hms(2026, 1, 5, 19, 0, 0).unwrap(),
            ),
        ] {
            for device in [None, Some("Europe/Berlin"), Some("America/Mexico_City")] {
                assert_eq!(
                    zones.zone_with_clock(name, first, device),
                    Some(cal_core::ClockMatch::NoZone),
                    "{name}"
                );
            }
        }
        let master = |name: &str| {
            format!(
                "BEGIN:VEVENT\r\nUID:m-1\r\nDTSTART;TZID={name}:20260105T190000\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nEND:VEVENT\r\n"
            )
        };
        // Aperio's Mondays at 01:00 UTC; on the definition, Sunday 19:00.
        let at = |month, day, hour| Utc.with_ymd_and_hms(2026, month, day, hour, 0, 0).unwrap();
        assert_eq!(
            mint_recurrence_id(&master("Alt Mexiko"), at(1, 19, 1), "\r\n", &mexico),
            Err(SlotRefusal::UnknownZone("Alt Mexiko".into()))
        );
        // On UTC in winter: Monday 19:00 on both.
        assert_eq!(
            mint_recurrence_id(&master("Alt London"), at(2, 2, 19), "\r\n", &london),
            Ok("RECURRENCE-ID;TZID=Alt London:20260202T190000\r\n".to_string())
        );
        // In summer the definition shows Aperio's 19:00 UTC as 20:00.
        assert_eq!(
            mint_recurrence_id(&master("Alt London"), at(5, 4, 19), "\r\n", &london),
            Err(SlotRefusal::UnknownZone("Alt London".into()))
        );
        // A series from summer starts at 18:00 UTC, and Aperio repeats it
        // there; in winter both clocks show that as 18:00, but the
        // definition's occurrences stay at 19:00 (round 3 of L3).
        let from_summer = "BEGIN:VEVENT\r\nUID:m-2\r\nDTSTART;TZID=Alt London:20260504T190000\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO\r\nEND:VEVENT\r\n";
        assert_eq!(
            mint_recurrence_id(from_summer, at(11, 2, 18), "\r\n", &london),
            Err(SlotRefusal::UnknownZone("Alt London".into()))
        );
    }

    /// A zone named the way Outlook names one, with a colon and a comma, is
    /// quoted on the minted line (RFC 5545 §3.2), so the line reads back as
    /// that zone and this slot (round 1 of L3).
    #[test]
    fn a_zone_name_with_a_colon_is_quoted_on_the_recurrence_id() {
        let zone = "(UTC+01:00) Amsterdam, Berlin";
        let vtimezone = format!(
            "BEGIN:VTIMEZONE\r\nTZID:{zone}\r\n\
BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n"
        );
        let master = format!(
            "BEGIN:VEVENT\r\nUID:q-1\r\nSUMMARY:Jour fixe\r\n\
DTSTART;TZID=\"{zone}\":20260706T090000\r\n\
DTEND;TZID=\"{zone}\":20260706T100000\r\n\
RRULE:FREQ=DAILY\r\nEND:VEVENT\r\n"
        );
        let zones =
            ZoneDefinitions::from_body(&format!("BEGIN:VCALENDAR\r\n{vtimezone}END:VCALENDAR\r\n"));
        let slot = Utc.with_ymd_and_hms(2026, 7, 20, 7, 0, 0).unwrap();
        let line = mint_recurrence_id(&master, slot, "\r\n", &zones).expect("a recurrence id");
        assert_eq!(
            line,
            format!("RECURRENCE-ID;TZID=\"{zone}\":20260720T090000\r\n")
        );
        let body = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n{vtimezone}{master}\
BEGIN:VEVENT\r\nUID:q-1\r\nSUMMARY:Nur heute\r\n{line}\
DTSTART;TZID=\"{zone}\":20260720T110000\r\n\
DTEND;TZID=\"{zone}\":20260720T120000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let events = parse_calendar_data(&body, "cal-1").unwrap();
        let changed = events
            .iter()
            .find(|e| e.title == "Nur heute")
            .expect("the changed occurrence");
        assert!(
            changed.id.ends_with("2026-07-20T07:00:00Z"),
            "{}",
            changed.id
        );
    }

    /// A date without an end lasts its day, 25 hours where the device's clock
    /// goes back in it and 23 where it goes forward: the days Berlin, New York
    /// and Auckland change theirs.
    #[test]
    fn a_date_without_an_end_lasts_to_the_next_midnight() {
        let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        for day in [
            date(2026, 3, 8),
            date(2026, 3, 29),
            date(2026, 4, 5),
            date(2026, 9, 27),
            date(2026, 10, 25),
            date(2026, 11, 1),
        ] {
            let mut event = icalendar::Event::new();
            event.starts(day);
            let (start, end, all_day, ..) =
                resolve_range(&event, &ZoneDefinitions::default()).unwrap();
            assert!(all_day);
            assert_eq!(start, naive_date_to_utc(day));
            assert_eq!(end, naive_date_to_utc(day.succ_opt().unwrap()));
        }
    }

    /// Santiago's clock skips midnight on 6 September 2026: the day starts at
    /// 01:00 there, not at midnight UTC, which is still the day before.
    #[test]
    fn a_day_without_a_midnight_starts_at_its_first_time() {
        let santiago = cal_core::zone_of("America/Santiago").unwrap();
        let day = |d| midnight_in(&santiago, NaiveDate::from_ymd_opt(2026, 9, d).unwrap());
        assert_eq!(day(5), Utc.with_ymd_and_hms(2026, 9, 5, 4, 0, 0).unwrap());
        assert_eq!(day(6), Utc.with_ymd_and_hms(2026, 9, 6, 4, 0, 0).unwrap());
        assert_eq!(day(7), Utc.with_ymd_and_hms(2026, 9, 7, 3, 0, 0).unwrap());
    }

    /// A series whose start names a Windows zone gets a RECURRENCE-ID in that
    /// zone, as the reader resolves it, instead of a refusal (TODO: „iCal:
    /// RECURRENCE-ID mit Windows-TZID wird abgelehnt“).
    #[test]
    fn a_windows_zone_names_its_occurrences() {
        let master = "BEGIN:VEVENT\r\nUID:w-1\r\n\
DTSTART;TZID=W. Europe Standard Time:20260601T090000\r\n\
RRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\n";
        let slot = Utc.with_ymd_and_hms(2026, 6, 8, 7, 0, 0).unwrap();
        let line = mint_recurrence_id(master, slot, "\r\n", &ZoneDefinitions::default())
            .expect("a recurrence id");
        assert_eq!(
            line,
            "RECURRENCE-ID;TZID=W. Europe Standard Time:20260608T090000\r\n"
        );
    }
}
