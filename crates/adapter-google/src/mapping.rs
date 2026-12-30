//! Google Calendar JSON ⇄ cal_core conversion.
//!
//! Google's API is documented at
//! <https://developers.google.com/calendar/api/v3/reference>. The
//! response shapes we map here:
//!
//!   CalendarListEntry  → cal_core::Calendar
//!   Event              → cal_core::Event

use cal_core::{
    AttendeeStatus, Calendar, ColorSource, ContainerColor, Event, EventRecurrence, NewEvent,
    Reminder, ReminderKind,
};
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use cal_core::event_diff::EventField;
use cal_core::Zone;
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::error::{GoogleError, GoogleResult};

// ── Calendar list ───────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct CalendarListResponse {
    #[serde(default)]
    pub items: Vec<CalendarListEntry>,
    /// Present when there are more entries; we paginate by passing
    /// this back as the `pageToken` query parameter.
    #[serde(default, rename = "nextPageToken")]
    pub next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CalendarListEntry {
    pub id: String,
    pub summary: String,
    /// Hex colour Google associates with this calendar in the user's
    /// settings. Present on most rows.
    #[serde(default, rename = "backgroundColor")]
    pub background_color: Option<String>,
    /// `"owner"`, `"writer"`, `"reader"`, `"freeBusyReader"`. We
    /// treat anything < writer as read-only.
    #[serde(default, rename = "accessRole")]
    pub access_role: Option<String>,
    /// The account's primary calendar, whose id is the account's address.
    #[serde(default)]
    pub primary: bool,
}

/// Convert one CalendarListEntry to cal_core::Calendar.
pub fn map_calendar(entry: CalendarListEntry) -> Calendar {
    let color = entry.background_color.and_then(parse_hex_color);
    let read_only = matches!(
        entry.access_role.as_deref(),
        Some("reader") | Some("freeBusyReader")
    );
    Calendar {
        // Google always schedules server-side; emailing is per-request via
        // the `sendUpdates` query param.
        supports_scheduling: true,
        // Google's per-event colorId isn't mapped into Aperio's color model;
        // per-event colors stay host-local overrides.
        supports_event_color: false,
        always_notifies_attendees: false,
        invitations_reply_only: false,
        stores_occurrence_exceptions: true,
        // The editors name it: "Invitation by Google" (E5).
        notifier_name: Some("Google".into()),
        // `sendUpdates=none` stores the attendees and mails nobody, on a
        // create, a change and a delete (Google's documentation; not
        // measured): the invitations can go out as a file.
        invites_by_file: true,
        color_label: None,
        id: entry.id,
        name: entry.summary,
        color,
        read_only,
        default_sound: None,
        // Someone else's meeting from a file goes in through `events.import`,
        // which Google takes only where the calendar's owner is the organizer
        // or an attendee: the account in its primary calendar. Another
        // calendar's id is an address of its own, which no invitation names,
        // and there the import becomes the account's own appointment (Toni,
        // 2026-10-26; Google's documentation, not measured).
        invitation_import: if entry.primary {
            cal_core::InvitationImport::Kept
        } else {
            cal_core::InvitationImport::NotKept
        },
        // An ordinary create gets an iCalUID of Google's own; only an
        // invitation imported into the primary calendar keeps the file's, and
        // that import asks Google itself first (I6f).
        keeps_uid: false,
        // Every zone, each edge its own (3c-2), and a changed occurrence
        // its own (T9, step 4d).
        time_zones: cal_core::CalendarZones::Every,
        end_zone: true,
        occurrence_zone: true,
        clears_zone: true,
        // Another calendar organizes its events itself, and the account can be a guest there.
        organized_by_account: entry.primary,
    }
}

// ── Recurrence lines ────────────────────────────────────────────────────

/// One line of an event's `recurrence` array, split the way RFC 5545 splits a
/// content line: its name, its parameters, and its value after the first `:`
/// outside quotes — `EXDATE;TZID="Europe/Berlin":20260601T090000`. Names and
/// parameter names are upper-cased; a parameter's quotes are dropped.
struct RecurrenceLine<'a> {
    name: String,
    params: Vec<(String, String)>,
    value: &'a str,
}

impl RecurrenceLine<'_> {
    fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// `line` split into its parts, or `None` when it has no value at all.
fn recurrence_line(line: &str) -> Option<RecurrenceLine<'_>> {
    let mut quoted = false;
    let mut head_parts = Vec::new();
    let mut part_start = 0;
    let mut colon = None;
    for (at, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                head_parts.push(&line[part_start..at]);
                part_start = at + 1;
            }
            ':' if !quoted => {
                colon = Some(at);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    head_parts.push(&line[part_start..colon]);
    let mut head = head_parts.into_iter();
    let name = head.next()?.trim().to_ascii_uppercase();
    let params = head
        .filter_map(|param| {
            let (key, value) = param.split_once('=')?;
            Some((
                key.trim().to_ascii_uppercase(),
                value.trim().trim_matches('"').to_string(),
            ))
        })
        .collect();
    Some(RecurrenceLine {
        name,
        params,
        value: line[colon + 1..].trim(),
    })
}

/// The zone a series' wall clocks are read in: none for a series of days or
/// one on UTC, its zone, or the reason it has none Aperio can use — a name
/// tzdata does not know, which costs a wall clock that needs it.
type SeriesZone = Result<Option<Zone>, &'static str>;

/// The zone tzdata names `name`, in any ASCII case and by any of its links.
fn zone_named(name: &str) -> Option<Zone> {
    cal_core::zone_of(name)
}

/// The instant a wall-clock time names in `tz`, as RFC 5545 reads one
/// (section 3.3.5) and as the views place an occurrence (`wallToReal` in
/// `shared/recurrence.ts`): a time the clock shows twice is its first
/// reading; a time a clock change skips is read with the offset from before
/// the change. A timed deletion has to land on the occurrence's instant
/// exactly, or it cancels nothing.
///
/// That rule is cal-core's `WallPolicy::Rfc5545`; it names an instant for
/// every wall time but the first day of chrono's range.
pub(crate) fn wall_clock_in(tz: Zone, wall: NaiveDateTime) -> Option<DateTime<Utc>> {
    tz.to_utc(wall, cal_core::WallPolicy::Rfc5545)
}

/// A date as Aperio anchors every all-day boundary: the instant of its LOCAL
/// midnight — the app-internal all-day convention shared with the CalDAV
/// adapter, so the views' local-day bucketing and the write-side round-trip
/// line up in any timezone. A zone that skips midnight that day falls back to
/// UTC midnight.
pub(crate) fn local_midnight(day: NaiveDate) -> DateTime<Utc> {
    let midnight = day.and_time(NaiveTime::MIN);
    Local
        .from_local_datetime(&midnight)
        .earliest()
        .map(|l| l.with_timezone(&Utc))
        .unwrap_or_else(|| Utc.from_utc_datetime(&midnight))
}

/// The day an all-day slot names — an occurrence's, or a deletion's.
///
/// Aperio anchors an all-day date at local midnight, but a slot does not always
/// sit there. Since 48a an all-day series repeats on the device's calendar
/// days, so its slots ARE local midnight; a slot written by a build before
/// that, or by another client, can still lie an hour or two off it across a
/// clock change. A date whose midnight a clock change skips resolves to that
/// date's UTC midnight ([`local_midnight`]), which west of UTC reads as the
/// evening before. All of them stay within hours of the local midnight they
/// stand for (decision 95), so the day is the one whose midnight lies nearest:
/// twelve hours on, then the local date.
pub(crate) fn all_day_slot(slot: DateTime<Utc>) -> NaiveDate {
    (slot + Duration::hours(12))
        .with_timezone(&Local)
        .date_naive()
}

/// The deletions one EXDATE line names, and why some of it names none Aperio
/// can read.
///
/// Every spelling Google is seen to return, with one or several values:
/// - a date (`20261230`, with or without `VALUE=DATE`): on a series of days
///   its local midnight, as a date start is read. Google ignores a date on a
///   timed series, and so does Aperio;
/// - a UTC date-time (`20260601T070000Z`, with or without
///   `VALUE=DATE-TIME`): that instant. On a series of days, UTC midnight is
///   its date (its local midnight), the form Aperio wrote a date deletion in
///   before decision 205;
/// - a wall clock in a zone (`TZID=Europe/Berlin:20260601T090000`), or
///   without one, in the zone the series repeats in (`start.timeZone`, UTC
///   when it has none): the instant of that wall clock, as Google's own
///   export writes a deletion. On a series of days, its date.
///
/// A zone tzdata does not know costs only the values that need it — a wall
/// clock on a timed series; a UTC instant and a date do not.
fn exdates_of_line(
    line: &RecurrenceLine<'_>,
    all_day: bool,
    series_zone: SeriesZone,
) -> (Vec<DateTime<Utc>>, Option<&'static str>) {
    let zone = match line.param("TZID") {
        Some(name) => zone_named(name)
            .map(Some)
            .ok_or("a zone tzdata does not know"),
        None => series_zone,
    };
    let mut read = Vec::new();
    let mut problem = None;
    for raw in line.value.split(',').map(str::trim) {
        if raw.len() == 8 {
            match NaiveDate::parse_from_str(raw, "%Y%m%d") {
                Ok(day) if all_day => read.push(local_midnight(day)),
                Ok(_) => problem = Some("a date on a timed series, which Google ignores"),
                Err(_) => problem = Some("a value that is no date or date-time"),
            }
        } else if let Ok(utc) = NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M%SZ") {
            // On a series of days, UTC midnight is its date: how Aperio read
            // and wrote a date deletion before decision 205, and the local
            // midnight of a device on UTC. No device's local midnight of
            // another date falls on it. Read as an instant, it named the next
            // day from UTC+12 on.
            read.push(if all_day && utc.time() == NaiveTime::MIN {
                local_midnight(utc.date())
            } else {
                Utc.from_utc_datetime(&utc)
            });
        } else if let Ok(wall) = NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M%S") {
            match zone {
                _ if all_day => read.push(local_midnight(wall.date())),
                Ok(Some(tz)) => match wall_clock_in(tz, wall) {
                    Some(at) => read.push(at),
                    None => problem = Some("a wall clock outside the years a zone can read"),
                },
                Ok(None) => read.push(Utc.from_utc_datetime(&wall)),
                Err(why) => problem = Some(why),
            }
        } else {
            problem = Some("a value that is no date or date-time");
        }
    }
    (read, problem)
}

/// A recurring master's rule and its deletions, read from Google's
/// `recurrence` lines in any order and any spelling of their names. A line
/// Aperio does not keep (RDATE, EXRULE, an RRULE before the last one, an
/// EXDATE it cannot read) is named in the log, once per run: a save that
/// writes the lines anew leaves it out — every save that is not proven to
/// keep this series' start, end, all-day flag and repeat ([`event_to_body`]).
fn read_recurrence(
    series: &str,
    lines: &[String],
    all_day: bool,
    series_zone: SeriesZone,
) -> (Option<String>, Vec<DateTime<Utc>>) {
    let mut rrule: Option<(String, &str)> = None;
    let mut exdates = Vec::new();
    for raw in lines {
        let Some(line) = recurrence_line(raw) else {
            unread_line(series, raw, "no value");
            continue;
        };
        match line.name.as_str() {
            "RRULE" => {
                if let Some((_, dropped)) = rrule.replace((line.value.to_string(), raw.as_str())) {
                    unread_line(
                        series,
                        dropped,
                        "an earlier RRULE; Aperio keeps the last one",
                    );
                }
            }
            "EXDATE" => {
                let (read, problem) = exdates_of_line(&line, all_day, series_zone);
                exdates.extend(read);
                if let Some(problem) = problem {
                    unread_line(series, raw, problem);
                }
            }
            _ => unread_line(series, raw, "Aperio keeps only RRULE and EXDATE"),
        }
    }
    if rrule.is_none() && !exdates.is_empty() {
        unread_line(series, "EXDATE", "deletions on an event without a rule");
        exdates.clear();
    }
    (rrule.map(|(rule, _)| rule), exdates)
}

/// Warn once per run that `line` of `series` was not read, then only at
/// debug level: the list is read again every half hour, and a log that
/// repeats an expected answer is a log nobody reads.
fn unread_line(series: &str, line: &str, why: &str) {
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let first = SEEN
        .get_or_init(Default::default)
        .lock()
        .map(|mut seen| seen.insert(format!("{series}\n{line}")))
        .unwrap_or(true);
    if first {
        warn!(
            series = %series,
            line = %line,
            why,
            "google recurrence line not read; a save that writes this series' repeat anew leaves it out"
        );
    } else {
        debug!(series = %series, line = %line, why, "google recurrence line not read");
    }
}

/// A series' recurrence as Google's lines: its rule, and each deletion one
/// line, as Google's own export spells it (decision 205) — a date on a series
/// of days (`EXDATE;VALUE=DATE`, the only form Google's documentation allows
/// there), the wall clock in the series' zone (`EXDATE;TZID=`, the zone its
/// `start.timeZone` names), or a UTC instant on a series without one. A
/// deletion the zone's wall clock cannot name — the second pass of an hour
/// the clock shows twice — goes as its UTC instant.
fn recurrence_to_lines(rec: &EventRecurrence, all_day: bool, zone: Option<&str>) -> Vec<String> {
    let zone = cal_core::series_clock_zone(zone).and_then(|name| Some((name, zone_named(name)?)));
    let mut lines = Vec::with_capacity(1 + rec.exceptions.len());
    // Google expects the RFC 5545 prefix; the rest of Aperio stores
    // the bare rule body.
    lines.push(format!("RRULE:{}", rec.rrule));
    for &deleted in &rec.exceptions {
        lines.push(if all_day {
            format!(
                "EXDATE;VALUE=DATE:{}",
                all_day_slot(deleted).format("%Y%m%d")
            )
        } else {
            match zone {
                Some((name, tz)) if wall_clock_in(tz, tz.wall(deleted)) == Some(deleted) => {
                    format!(
                        "EXDATE;TZID={name}:{}",
                        tz.wall(deleted).format("%Y%m%dT%H%M%S")
                    )
                }
                _ => format!("EXDATE:{}", deleted.format("%Y%m%dT%H%M%SZ")),
            }
        });
    }
    lines
}

fn parse_hex_color(raw: String) -> Option<ContainerColor> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('#') || (trimmed.len() != 7 && trimmed.len() != 9) {
        return None;
    }
    let hex6 = &trimmed[..7];
    // Validate the hex digits — Google sometimes sends mixed case.
    if !hex6[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(ContainerColor {
        hex: hex6.to_ascii_lowercase(),
        source: ColorSource::Native,
    })
}

// ── Events ──────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct EventListResponse {
    #[serde(default)]
    pub items: Vec<EventEntry>,
    #[serde(default, rename = "nextPageToken")]
    pub next_page_token: Option<String>,
    /// Present only on the LAST page of a list response — the opaque
    /// cursor for the next incremental (`syncToken`) sync. Google omits
    /// it on intermediate pages (those carry `nextPageToken` instead).
    #[serde(default, rename = "nextSyncToken")]
    pub next_sync_token: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct EventEntry {
    pub id: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    /// `"confirmed"`, `"tentative"`, `"cancelled"`. We skip the
    /// cancelled rows below — they're EXDATE-style deletions that
    /// our recurrence expansion handles separately.
    #[serde(default)]
    pub status: Option<String>,
    // Default so a content-less cancelled-instance tombstone (Google strips
    // start/end on those) still deserializes; `map_event` falls back to
    // `originalStartTime` for it.
    #[serde(default)]
    pub start: EventDateTime,
    #[serde(default)]
    pub end: EventDateTime,
    /// RFC 5545 RRULE / EXDATE strings. Each line is one rule.
    #[serde(default)]
    pub recurrence: Option<Vec<String>>,
    #[serde(default)]
    pub created: Option<DateTime<Utc>>,
    #[serde(default)]
    pub updated: Option<DateTime<Utc>>,
    /// On a MODIFIED single instance of a recurring event Google sends a
    /// `recurringEventId` pointing back to the master, plus `originalStartTime`
    /// (the slot it replaces). The master keeps a clean RRULE that still
    /// generates that slot, so without reconciliation the instance would render
    /// TWICE (the master's occurrence at the old time + the moved instance at the
    /// new time). We mint the override's id as `{master}::rid::{original}` so the
    /// shared expander of the core drops the master's occurrence it stands in for —
    /// the same RECURRENCE-ID scheme the CalDAV adapter uses.
    #[serde(default, rename = "recurringEventId")]
    pub recurring_event_id: Option<String>,
    /// The slot a modified instance replaces (present with `recurringEventId`).
    /// "Uniquely identifies the instance within the series even if it was moved"
    /// (Google docs) — i.e. the RECURRENCE-ID instant, NOT the moved start.
    #[serde(default, rename = "originalStartTime")]
    pub original_start_time: Option<EventDateTime>,
    /// Google's per-row ETag for optimistic concurrency control. We
    /// stash it on Event.etag so update / delete can do `If-Match`.
    #[serde(default)]
    pub etag: Option<String>,
    /// Per-event reminder overrides. When `useDefault` is true the
    /// calendar-level defaults apply and `overrides` is meaningful
    /// only if the user explicitly set per-event values *too*. We
    /// surface only the explicit overrides — calendar-level defaults
    /// are out of Aperio's UI scope today.
    #[serde(default)]
    pub reminders: Option<EventReminders>,
    /// Invitees + their RSVP state. Empty on a non-meeting event.
    #[serde(default)]
    pub attendees: Vec<EventAttendeeRead>,
    /// The organizer: their email, and `self` when the calendar this copy
    /// appears on is theirs, the connected account's own (decision 70a).
    #[serde(default)]
    pub organizer: Option<EventOrganizer>,
    /// The iCalendar UID (RFC 5545), which a series' instances share. Google
    /// sends it by default; Aperio asks for no field list.
    #[serde(default, rename = "iCalUID")]
    pub ical_uid: Option<String>,
    /// Properties clients keep on the event. Aperio reads its own
    /// invitations-by-file marker from the private ones
    /// (`INVITES_BY_FILE_KEY`).
    #[serde(default, rename = "extendedProperties")]
    pub extended_properties: Option<ExtendedPropertiesRead>,
}

/// The key of Aperio's private marker of a meeting whose invitations the user
/// sends as a file (DESIGN-invitation-file.md). Its value is `"true"` or
/// `"false"`.
pub(crate) const INVITES_BY_FILE_KEY: &str = "aperioInvitesByFile";

/// `event.extendedProperties` as read: only the private ones matter here.
#[derive(Debug, Default, Deserialize)]
pub struct ExtendedPropertiesRead {
    #[serde(default)]
    pub private: std::collections::HashMap<String, String>,
}

/// `event.extendedProperties` as written: Aperio's own private key alone. A
/// PATCH merges it into what the event holds.
#[derive(Debug, Serialize)]
pub struct ExtendedPropertiesWrite {
    pub private: std::collections::BTreeMap<String, String>,
}

/// Aperio's marker, saying whether the user sends the invitations as a file.
fn invites_by_file_marker(by_file: bool) -> ExtendedPropertiesWrite {
    ExtendedPropertiesWrite {
        private: [(INVITES_BY_FILE_KEY.to_string(), by_file.to_string())].into(),
    }
}

/// One attendee row on a read Google event (`event.attendees[]`).
#[derive(Debug, Deserialize)]
pub struct EventAttendeeRead {
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default, rename = "displayName")]
    pub display_name: Option<String>,
    /// `needsAction` | `declined` | `tentative` | `accepted`.
    #[serde(default, rename = "responseStatus")]
    pub response_status: Option<String>,
    /// Google marks the organizer's own row (decision 67a). Read-only.
    #[serde(default)]
    pub organizer: bool,
}

#[derive(Debug, Deserialize)]
pub struct EventOrganizer {
    #[serde(default)]
    pub email: Option<String>,
    /// The organizer is the calendar this copy appears on. Read-only; Google
    /// leaves it out when false.
    #[serde(default, rename = "self")]
    pub is_self: bool,
}

#[derive(Debug, Deserialize)]
pub struct EventReminders {
    #[serde(default, rename = "useDefault")]
    pub use_default: bool,
    #[serde(default)]
    pub overrides: Vec<ReminderOverride>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ReminderOverride {
    /// `"popup"` (= our `Relative`) or `"email"` (= our `Email`).
    /// `"sms"` is also documented but Google's UI dropped SMS
    /// reminders years ago; we ignore the value defensively if it
    /// shows up.
    pub method: String,
    pub minutes: i64,
}

/// Either `{ "dateTime": "2026-05-25T10:00:00+02:00" }` (timed event)
/// or `{ "date": "2026-05-25" }` (all-day).
#[derive(Debug, Default, Deserialize)]
pub struct EventDateTime {
    #[serde(default, rename = "dateTime")]
    pub date_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub date: Option<NaiveDate>,
    /// IANA zone Google attaches to `dateTime` (e.g. `America/New_York`): the
    /// zone of that edge of the event (DESIGN-event-time-zone.md, T3), and the
    /// clock a recurring master expands on.
    #[serde(default, rename = "timeZone")]
    pub time_zone: Option<String>,
}

impl EventDateTime {
    /// Returns `(utc_datetime, is_all_day)`. All-day dates anchor at
    /// LOCAL midnight (expressed as a UTC instant, [`local_midnight`]).
    pub(crate) fn resolve(&self) -> GoogleResult<(DateTime<Utc>, bool)> {
        if let Some(dt) = self.date_time {
            return Ok((dt, false));
        }
        if let Some(d) = self.date {
            return Ok((local_midnight(d), true));
        }
        Err(GoogleError::Protocol(
            "event start/end has neither dateTime nor date".into(),
        ))
    }
}

// Separator between a recurring series' id and the RECURRENCE-ID instant an
// override replaces — e.g. `{master}::rid::2026-06-14T13:00:00Z`. One marker for
// every adapter, kept in the core; `shared/recurrence.ts` splits the series id
// back out and skips the master occurrence the override stands in for.
use cal_core::OVERRIDE_ID_MARKER as RECURRENCE_ID_MARKER;

/// The cal-core id for `entry`: a MODIFIED single instance of a recurring event
/// (carrying `recurringEventId` + `originalStartTime`) becomes
/// `{master}::rid::{originalStart}` so the shared expander drops the master
/// occurrence it stands in for; everything else keeps its native Google id.
fn event_id_for(
    id: String,
    recurring_event_id: Option<&str>,
    original_start: Option<&EventDateTime>,
) -> GoogleResult<String> {
    match (recurring_event_id, original_start) {
        (Some(master), Some(orig)) => {
            let (orig_utc, _) = orig.resolve()?;
            Ok(format!(
                "{master}{RECURRENCE_ID_MARKER}{}",
                orig_utc.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
            ))
        }
        _ => Ok(id),
    }
}

/// The rule an event's zones are read by. It stands in the front of every
/// events token (`zt-{rule}:`, see `GoogleAdapter::events_token_front`): a
/// sync token sends only what changed, so a row read by an older rule would
/// keep the zones it was read with, and a token with another rule reads the
/// calendar again (DESIGN-event-time-zone.md, P4). Raise it, with a line
/// below, whenever the reading of a zone changes.
///
/// - 1: a changed occurrence reads its own zones (step 4d, T9). Tokens
///   before it had no front.
pub(crate) const READING_RULE: u32 = 1;

/// Convert one EventEntry into a cal_core::Event. Returns `Ok(None)` only for a
/// cancelled WHOLE event (a tombstone the caller removes). A cancelled recurring
/// INSTANCE is surfaced as a `cancelled` RECURRENCE-ID override: the master's
/// RRULE still generates that slot, so we need the override present to SUPPRESS it
/// (via `expandAll`) — the show-cancelled filter then hides the override itself,
/// so a deleted occurrence vanishes instead of ghosting at its old time.
pub fn map_event(entry: EventEntry, calendar_id: &str) -> GoogleResult<Option<Event>> {
    let cancelled = entry.status.as_deref() == Some("cancelled");
    // Only a recurring-instance exception carries recurringEventId +
    // originalStartTime; a cancelled row without them is a whole-event tombstone.
    let is_instance = entry.recurring_event_id.is_some() && entry.original_start_time.is_some();
    if cancelled && !is_instance {
        return Ok(None);
    }
    // A cancelled instance is often a content-less tombstone (no start/end); fall
    // back to originalStartTime — the slot it vacates and the RECURRENCE-ID the
    // override suppresses. A confirmed event/instance carries its real start.
    let (start, start_all_day) = match entry.start.resolve() {
        Ok(v) => v,
        Err(_) if is_instance => entry
            .original_start_time
            .as_ref()
            .expect("is_instance implies original_start_time")
            .resolve()?,
        Err(e) => return Err(e),
    };
    let (end, end_all_day) = match entry.end.resolve() {
        Ok(v) => v,
        // No end on a tombstone → zero-duration at the start (it's hidden anyway).
        Err(_) if is_instance => (start, start_all_day),
        Err(e) => return Err(e),
    };
    // Either both or neither end of the range should be all-day. If
    // they disagree (Google quirk), trust the start.
    let all_day = start_all_day || end_all_day;

    // Recurrence comes as a list of lines (RRULE, EXDATE, RDATE). We keep the
    // rule verbatim and read each deletion as an instant — the convention the
    // local and CalDAV adapters use — in whatever spelling Google returns it.
    // A timed series' wall clocks are its `start.timeZone`'s, the zone Google
    // documents it expands in.
    let series_zone: SeriesZone = match entry.start.time_zone.as_deref() {
        _ if all_day => Ok(None),
        None | Some("") => Ok(None),
        Some(name) => zone_named(name)
            .map(Some)
            .ok_or("a series zone tzdata does not know"),
    };
    let (rrule, exceptions) = match entry.recurrence.as_deref() {
        Some(lines) => read_recurrence(&entry.id, lines, all_day, series_zone),
        None => (None, Vec::new()),
    };
    let recurrence = rrule.map(|r| EventRecurrence {
        rrule: r,
        exceptions,
    });
    // The zones of the event's two edges (DESIGN-event-time-zone.md, T3),
    // read by the core's one rule: blank and the UTC names are none, every
    // other name stays as Google wrote it, so a save writes back what was
    // read. A missing or blank end has the start's zone. An all-day event has
    // none (46a). A changed occurrence reads its own like any event (T9,
    // step 4d); a cancelled one Google sends without a `start` has none.
    let (start_zone, end_zone) = cal_core::read_edge_zones(
        entry.start.time_zone.as_deref(),
        entry.end.time_zone.as_deref(),
        all_day,
    );
    let (tzid, end_tzid) = (start_zone.map(str::to_string), end_zone.map(str::to_string));

    let created = entry.created.unwrap_or_else(Utc::now);
    let updated = entry.updated.unwrap_or(created);

    // Reminders: Google's `useDefault=true` means "fall back to the
    // calendar-level defaults". Aperio doesn't expose those today,
    // so we surface only explicit per-event overrides. Anything
    // with an unknown method gets dropped (Google occasionally
    // emits `sms` for legacy rows).
    let reminders = entry
        .reminders
        .map(|r| {
            r.overrides
                .into_iter()
                .filter_map(reminder_from_override)
                .collect()
        })
        .unwrap_or_default();

    // Attendees: the editable flat list ("Name <email>" / bare email) AND the
    // per-attendee RSVP state, without the organizer (decision 67a), whose row
    // Google flags. `organizer.self` says whether the account organizes the
    // event (decision 70a).
    let organized_by_me = entry.organizer.as_ref().map(|o| o.is_self);
    let people = cal_core::attendee::people_from_read(
        entry.organizer.and_then(|o| o.email),
        organized_by_me,
        entry.attendees.into_iter().filter_map(|a| {
            let status = a
                .response_status
                .as_deref()
                .map(google_status)
                .unwrap_or_default();
            Some(cal_core::attendee::ReadAttendee {
                email: a.email?,
                name: a.display_name,
                status,
                is_organizer: a.organizer,
            })
        }),
    );

    let id = event_id_for(
        entry.id,
        entry.recurring_event_id.as_deref(),
        entry.original_start_time.as_ref(),
    )?;

    // Diagnostics for the recurring-occurrence delete/suppress path. A recurring
    // master MUST carry its IANA zone (`tzid`) so the core expands it
    // DST-correctly; without it, occurrences on the far side of a DST boundary
    // drift an hour and a cancelled override (whose RECURRENCE-ID is the
    // DST-correct instant) can't match and suppress them → the deleted occurrence
    // ghosts. Also log that a cancelled instance arrived as a suppressing override
    // at all, with the exact instant it should cancel.
    if let Some(rec) = recurrence.as_ref() {
        debug!(
            id = %id,
            rrule = %rec.rrule,
            tzid = ?tzid,
            start = %start,
            "google recurring master mapped"
        );
    }
    if cancelled {
        debug!(id = %id, start = %start, "google cancelled-instance override mapped");
    }

    // Aperio's marker and someone to invite: a meeting whose invitations the
    // user sends as a file.
    let invites_by_file = entry
        .extended_properties
        .as_ref()
        .and_then(|p| p.private.get(INVITES_BY_FILE_KEY))
        .is_some_and(|value| value == "true")
        && !people.attendees.is_empty();
    Ok(Some(Event {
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
        occurrence_shift_minutes: None,
        deletions_not_restored: Vec::new(),
        deletions_left: Vec::new(),
        last_look_error: None,
        id,
        calendar_id: calendar_id.to_string(),
        title: entry.summary.unwrap_or_default(),
        description: entry.description,
        location: entry.location,
        start,
        end,
        all_day,
        recurrence,
        tzid,
        end_tzid,
        color_label: None,
        // Google's colorId isn't mapped; per-event colors are host-local overrides.
        color_hex: None,
        reminders,
        sound: None,
        attendees: people.attendees,
        created_at: created,
        updated_at: updated,
        etag: entry.etag,
        organizer: people.organizer,
        attendee_responses: people.attendee_responses,
        // `false` for a normal event; `true` for a cancelled recurring instance
        // surfaced as a suppressing override (a cancelled WHOLE event returned
        // `None` above).
        cancelled,
        scheduling_silenced: false,
        invites_by_file,
        ical_uid: entry.ical_uid.filter(|uid| !uid.trim().is_empty()),
    }))
}

/// Map Google's `responseStatus` string to the normalised RSVP enum.
fn google_status(s: &str) -> AttendeeStatus {
    match s {
        "accepted" => AttendeeStatus::Accepted,
        "declined" => AttendeeStatus::Declined,
        "tentative" => AttendeeStatus::Tentative,
        _ => AttendeeStatus::NeedsAction,
    }
}

fn reminder_from_override(o: ReminderOverride) -> Option<Reminder> {
    let kind = match o.method.as_str() {
        "popup" => ReminderKind::Relative {
            minutes_before: o.minutes,
        },
        "email" => ReminderKind::Email {
            minutes_before: o.minutes,
        },
        _ => return None,
    };
    Some(Reminder { kind, sound: None })
}

// ── Reverse mapping: cal_core → Google JSON ─────────────────────────────

/// JSON payload for `POST /events` and `PATCH /events/{id}`. Only
/// the fields Aperio cares about — Google ignores unknown shapes
/// silently on read and rejects them on write, so we keep it tight.
#[derive(Debug, Serialize)]
pub struct EventWriteBody {
    /// The id Aperio gives a new series it writes in steps (decision 268);
    /// `None` everywhere else, where Google chooses it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// Always on a create; `None` leaves Google's own start, end and repeat
    /// together on a PATCH that kept them ([`event_to_body`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<EventDateTimeWrite>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<EventDateTimeWrite>,
    /// `None` leaves the field out, so Google keeps its repeat; `Some(Some)`
    /// writes these lines; `Some(None)` is JSON `null`, Google's way to
    /// delete a field on a PATCH, which takes the repeat away. That one only
    /// on a series the host says the edit made single
    /// ([`Event::clear_recurrence`], decision 280).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<Option<Vec<String>>>,
    pub reminders: EventRemindersWrite,
    /// Attendees are written whenever there are any (Google stores them);
    /// whether Google EMAILS them is governed by the `sendUpdates` query
    /// param on the request, not the body. `None` leaves the array out, so
    /// Google keeps its own; `Some` of an empty list clears it, which only a
    /// host-confirmed removal of every invitee asks for (decision 74a).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attendees: Option<Vec<EventAttendeeWrite>>,
    /// Aperio's invitations-by-file marker. `None` leaves the event's own.
    #[serde(rename = "extendedProperties", skip_serializing_if = "Option::is_none")]
    pub extended_properties: Option<ExtendedPropertiesWrite>,
}

/// JSON payload for `POST /events/import`: a create's fields with the two an
/// import adds, the iCalendar UID it requires and the organizer, which Google
/// lets a client set only here.
#[derive(Debug, Serialize)]
pub struct EventImportBody {
    #[serde(flatten)]
    pub event: EventWriteBody,
    #[serde(rename = "iCalUID")]
    pub ical_uid: String,
    pub organizer: EventOrganizerWrite,
}

#[derive(Debug, Serialize)]
pub struct EventOrganizerWrite {
    pub email: String,
}

/// The import of a meeting someone else organizes (I6f): `new` as a create
/// writes it, under `uid`, with `organizer` and `attendees` (the invitees
/// [`cal_core::attendee::invitation_attendees`] names, the account among
/// them) in place of the create's own.
pub fn invitation_import_body(
    new: &NewEvent,
    uid: &str,
    organizer: &str,
    attendees: &[String],
) -> EventImportBody {
    let mut event = new_event_to_body(new);
    event.attendees = Some(attendees_to_write(attendees)).filter(|list| !list.is_empty());
    EventImportBody {
        event,
        ical_uid: uid.to_string(),
        organizer: EventOrganizerWrite {
            email: organizer.to_string(),
        },
    }
}

#[derive(Debug, Serialize)]
pub struct EventAttendeeWrite {
    pub email: String,
    #[serde(rename = "displayName", skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

/// Map Aperio's flat `"Name <email>"` / bare-email entries to Google's
/// attendee objects, dropping any entry without a usable address.
fn attendees_to_write(attendees: &[String]) -> Vec<EventAttendeeWrite> {
    attendees
        .iter()
        .filter_map(|entry| {
            let (name, email) = cal_core::attendee::parse(entry);
            (!email.is_empty()).then_some(EventAttendeeWrite {
                email,
                display_name: name,
            })
        })
        .collect()
}

#[derive(Debug, Serialize)]
pub struct EventDateTimeWrite {
    /// Either `dateTime` (timed) or `date` (all-day) is set, never
    /// both — same shape as the read side.
    #[serde(skip_serializing_if = "Option::is_none", rename = "dateTime")]
    pub date_time: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<NaiveDate>,
    /// Google insists on an IANA timezone next to `dateTime`.
    /// "Etc/UTC" is the safest default — the timestamp we send is
    /// already in UTC and Google won't second-guess it.
    #[serde(rename = "timeZone")]
    pub time_zone: String,
}

#[derive(Debug, Serialize)]
pub struct EventRemindersWrite {
    /// We set this to `false` whenever the user has provided
    /// per-event reminders so Google doesn't merge in the
    /// calendar-level defaults on top.
    #[serde(rename = "useDefault")]
    pub use_default: bool,
    pub overrides: Vec<ReminderOverride>,
}

/// Convert a `NewEvent` (caller's payload) into Google's wire body: each edge
/// in its own zone, the repeat on the start's (DESIGN-event-time-zone.md, T4).
pub fn new_event_to_body(new: &NewEvent) -> EventWriteBody {
    let repeats = new.recurrence.is_some();
    let start_zone = created_zone(new.tzid.as_deref(), new.all_day, repeats, "start");
    let end_zone = match created_zone(new.end_tzid.as_deref(), new.all_day, repeats, "end") {
        // A series' end in a zone tzdata does not know goes out on the start's
        // zone, as before each edge had its own: sent as it is, Google would
        // refuse the whole create, and the editor refuses only a start's zone.
        Some(name)
            if repeats && start_zone != Some(name) && cal_core::tzdata_spelling(name).is_none() =>
        {
            warn!(
                zone = name,
                "a series' end in a zone tzdata does not know goes out in its start's zone"
            );
            start_zone
        }
        zone => zone,
    };
    EventWriteBody {
        id: None,
        summary: Some(new.title.clone()),
        description: new.description.clone(),
        location: new.location.clone(),
        start: Some(range_to_write(new.start, new.all_day, start_zone)),
        end: Some(range_to_write(new.end, new.all_day, end_zone)),
        recurrence: new
            .recurrence
            .as_ref()
            .map(|r| Some(recurrence_to_lines(r, new.all_day, start_zone))),
        reminders: reminders_to_write(&new.reminders),
        attendees: Some(attendees_to_write(&new.attendees)).filter(|list| !list.is_empty()),
        // A meeting whose invitations the user sends as a file says so.
        extended_properties: (new.invites_by_file && written_attendees(new))
            .then(|| invites_by_file_marker(true)),
    }
}

/// The zone a new event hands Google for one edge (T4): none for an all-day
/// event (46a), otherwise its stored zone as tzdata spells the name, since
/// Google is handed the name and may not match it in any case ("europe/berlin"
/// goes out as "Europe/Berlin", a link stays a link). A name tzdata does not
/// know falls away from a single and the edge goes out in `Etc/UTC`, with a
/// log line (decision F3), where Google would refuse the whole create; a
/// series keeps it at its start as before, its zone refused in the editor
/// (E4), and its end goes out on the start's zone ([`new_event_to_body`]).
/// Only a create, with the changed occurrences it brings: an update writes the
/// names Google gave, as read.
fn created_zone<'a>(
    stored: Option<&'a str>,
    all_day: bool,
    repeats: bool,
    edge: &str,
) -> Option<&'a str> {
    let name = cal_core::written_zone(stored, all_day)?;
    match cal_core::tzdata_spelling(name) {
        Some(spelled) => Some(spelled),
        None if repeats => Some(name),
        None => {
            warn!(
                edge,
                zone = name,
                "a zone tzdata does not know is not handed to Google; the edge goes out in UTC"
            );
            None
        }
    }
}

/// The body of a new series that keeps its deletions in steps (decision
/// 202): the series as [`new_event_to_body`] writes it, without a deletion
/// line — each is cancelled once the series stands — and with the id Aperio
/// gives it, so a create whose answer was lost can be read back by it (268).
pub(crate) fn bare_series_body(new: &NewEvent, id: &str) -> EventWriteBody {
    let mut bare = new.clone();
    if let Some(recurrence) = bare.recurrence.as_mut() {
        recurrence.exceptions.clear();
    }
    EventWriteBody {
        id: Some(id.to_string()),
        ..new_event_to_body(&bare)
    }
}

/// The PATCH body that puts `row` in the place of one occurrence of the
/// series `series` just created: everything `row` says, and JSON `null`,
/// Google's way to delete a field, where it says nothing and the series does.
/// Left out, the occurrence would keep the series' own: its description, its
/// place, its invitees. The same for the unused way to spell an edge, which
/// the occurrence holds from the series where one is all-day and the other
/// timed.
pub(crate) fn changed_occurrence_body(
    row: &Event,
    series: &NewEvent,
) -> serde_json::Result<serde_json::Value> {
    use serde_json::Value;
    let zone = |stored: &Option<String>, edge| {
        created_zone(stored.as_deref(), row.all_day, false, edge).map(str::to_owned)
    };
    let whole = Event {
        // The whole row is written, not an edit of it.
        keep_fields: Vec::new(),
        keep_attendees: false,
        clear_attendees: attendees_to_write(&row.attendees).is_empty() && written_attendees(series),
        recurrence: None,
        // As a create names them: Google may refuse a name it does not know,
        // and the series would go again with it.
        tzid: zone(&row.tzid, "start"),
        end_tzid: zone(&row.end_tzid, "end"),
        ..row.clone()
    };
    let mut body = serde_json::to_value(event_to_body(&whole))?;
    let written = |text: &Option<String>| text.as_ref().is_some_and(|text| !text.is_empty());
    if !written(&row.description) && written(&series.description) {
        body["description"] = Value::Null;
    }
    if !written(&row.location) && written(&series.location) {
        body["location"] = Value::Null;
    }
    if row.all_day != series.all_day {
        let unused = if row.all_day { "dateTime" } else { "date" };
        for edge in ["start", "end"] {
            body[edge][unused] = Value::Null;
        }
    }
    Ok(body)
}

/// The id a new event goes to Google under (base32hex, 5 to 1024 characters):
/// its key ([`NewEvent::key`]), a UUID, as 32 lowercase hex digits, an alphabet
/// within Google's. Without a key one drawn here: every creation has an id of its
/// own, as a deleted event keeps its id (268).
pub(crate) fn id_of_new_event(key: Option<&str>) -> String {
    key.and_then(|key| uuid::Uuid::parse_str(key).ok())
        .unwrap_or_else(uuid::Uuid::new_v4)
        .simple()
        .to_string()
}

/// Whether a create invites anyone: by the invitees it writes, not the
/// entries it was given, as one without an address is dropped.
pub(crate) fn written_attendees(new: &NewEvent) -> bool {
    !attendees_to_write(&new.attendees).is_empty()
}

/// Convert an existing `Event` into a PATCH body: every mutable field, but
/// those the edit kept where Google's copy may hold more than this device's —
/// the invitees (decision 71a), and the start, end and repeat (205).
///
/// Each edge goes out in its own zone, as Google gave it, and the repeat on
/// the start's (DESIGN-event-time-zone.md, T4); none for an all-day event
/// (46a). A changed occurrence the same (T9, step 4d): its row carries the
/// zones Google gave the instance, and one changed for the first time its
/// series' zones, which the views hand it and the editors pass on (4b).
pub fn event_to_body(ev: &Event) -> EventWriteBody {
    let start_zone = cal_core::written_zone(ev.tzid.as_deref(), ev.all_day);
    let end_zone = cal_core::written_zone(ev.end_tzid.as_deref(), ev.all_day);
    // The start, end, all-day flag, repeat and zones go together, or not at
    // all: Google expands the lines from the start's wall clock in its zone, and
    // a deletion names an occurrence the start makes. Left out together
    // when the edit kept them all (decisions 106, 205) — a PATCH replaces the
    // whole array, Google's copy may hold lines Aperio does not read, and a
    // kept field may be another device's newer change, which this device's
    // start must not be paired with. Only a copy proven to be the one the
    // editor opened names kept fields.
    let keeps_slot = [
        EventField::Start,
        EventField::End,
        EventField::AllDay,
        EventField::Recurrence,
        EventField::Zone,
        EventField::EndZone,
    ]
    .iter()
    .all(|field| ev.keep_fields.contains(field));
    EventWriteBody {
        id: None,
        summary: Some(ev.title.clone()),
        description: ev.description.clone(),
        location: ev.location.clone(),
        start: (!keeps_slot).then(|| range_to_write(ev.start, ev.all_day, start_zone)),
        end: (!keeps_slot).then(|| range_to_write(ev.end, ev.all_day, end_zone)),
        recurrence: if keeps_slot {
            None
        } else {
            match ev.recurrence.as_ref() {
                Some(r) => Some(Some(recurrence_to_lines(r, ev.all_day, start_zone))),
                // The repeat removed (decision 280): Google's delete value.
                // A missing rule alone says nothing — a series whose lines
                // Aperio could not read has none either — and an occurrence
                // has no rule of its own to remove.
                None if clears_repeat(ev) => Some(None),
                None => None,
            }
        },
        reminders: reminders_to_write(&ev.reminders),
        // Left out of the PATCH when the edit did not change the invitees
        // (decision 71a): a PATCH replaces the whole array, and Google's copy
        // holds the organizer's row, which Aperio does not show. An empty
        // array only when the host says every invitee was removed (74a).
        attendees: if ev.keep_attendees {
            None
        } else if ev.clear_attendees {
            Some(Vec::new())
        } else {
            Some(attendees_to_write(&ev.attendees)).filter(|list| !list.is_empty())
        },
        extended_properties: marker_to_write(ev),
    }
}

/// Aperio's marker on a PATCH: on a meeting, or one whose last invitee goes,
/// it follows the user's choice of who invites (E1). Left alone on anything
/// else, and on an occurrence, which its series' marker covers.
fn marker_to_write(ev: &Event) -> Option<ExtendedPropertiesWrite> {
    let on_occurrence = !matches!(cal_core::split_override_id(&ev.id), Ok(None));
    let invitees = !ev.clear_attendees && !attendees_to_write(&ev.attendees).is_empty();
    if on_occurrence || !(invitees || ev.clear_attendees) {
        return None;
    }
    Some(invites_by_file_marker(ev.invites_by_file && invitees))
}

/// Whether a PATCH of `ev` takes its repeat away: the host's signal, on a
/// series' own id and never on an occurrence's (decision 280).
pub(crate) fn clears_repeat(ev: &Event) -> bool {
    ev.clear_recurrence
        && ev.recurrence.is_none()
        && matches!(cal_core::split_override_id(&ev.id), Ok(None))
}

fn range_to_write(when: DateTime<Utc>, all_day: bool, tzid: Option<&str>) -> EventDateTimeWrite {
    if all_day {
        EventDateTimeWrite {
            date_time: None,
            // The boundary instant is a LOCAL midnight expressed in UTC;
            // `date_naive()` on it would emit the UTC day — one early for
            // users east of UTC. Read the day off the local clock. The
            // internal end is already exclusive, matching Google's
            // exclusive `end.date`.
            date: Some(when.with_timezone(&Local).date_naive()),
            time_zone: "Etc/UTC".into(),
        }
    } else {
        EventDateTimeWrite {
            date_time: Some(when),
            date: None,
            // The edge's zone, or `Etc/UTC` where it has none (T4). The
            // instant goes out exact either way, so no wall time is read
            // twice in a repeated hour; the zone names the clock Google shows
            // the edge on and a series expands on.
            time_zone: tzid.unwrap_or("Etc/UTC").to_string(),
        }
    }
}

fn reminders_to_write(reminders: &[Reminder]) -> EventRemindersWrite {
    let overrides: Vec<ReminderOverride> =
        reminders.iter().filter_map(reminder_to_override).collect();
    if reminders.is_empty() {
        // No per-event reminders — let Google use whatever the
        // calendar defaults are. Setting `useDefault: false` with
        // an empty overrides array would silently strip them.
        EventRemindersWrite {
            use_default: true,
            overrides,
        }
    } else if overrides.is_empty() {
        // Reminders were given, and Google keeps none of them (a time after
        // the start, a fixed time). They are left out, and the calendar's own
        // defaults must not ring instead: that would be a reminder nobody set,
        // which Aperio does not even show (TODO B7 222).
        EventRemindersWrite {
            use_default: false,
            overrides,
        }
    } else {
        EventRemindersWrite {
            use_default: false,
            overrides,
        }
    }
}

fn reminder_to_override(r: &Reminder) -> Option<ReminderOverride> {
    match r.kind {
        // Google keeps 0 to 40320 minutes BEFORE the start; a reminder after
        // it (negative) is out of range and would fail the whole write. It is
        // left out, as decided 2026-11-07 (TODO B7 222); the editors do not
        // offer it on a Google calendar, and what reaches one anyway (a copy,
        // an import, an attached default) is named in the log.
        ReminderKind::Relative { minutes_before } | ReminderKind::Email { minutes_before }
            if minutes_before < 0 =>
        {
            warn!(
                minutes_after_start = -minutes_before,
                "reminder after the start left out: Google keeps only reminders before it"
            );
            None
        }
        ReminderKind::Relative { minutes_before } => Some(ReminderOverride {
            method: "popup".into(),
            minutes: minutes_before,
        }),
        ReminderKind::Email { minutes_before } => Some(ReminderOverride {
            method: "email".into(),
            minutes: minutes_before,
        }),
        // Google counts every reminder from the start: one relative to the
        // end is left out, like one after the start; the editors do not offer
        // it on a Google calendar.
        ReminderKind::RelativeToEnd { minutes_before } => {
            warn!(
                minutes_before_end = minutes_before,
                "reminder relative to the end left out: Google counts only from the start"
            );
            None
        }
        // Google supports neither an absolute reminder time nor an
        // "on app start" notion — both get dropped on write. The
        // user keeps these locally (Aperio's own scheduler picks
        // them up) but they don't round-trip via Google.
        ReminderKind::Absolute { .. } | ReminderKind::AppStart => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── reminders after the start (TODO B7 222) ───────────────────────────
    fn after_start_rel(minutes_before: i64) -> Reminder {
        Reminder {
            kind: ReminderKind::Relative { minutes_before },
            sound: None,
        }
    }

    #[test]
    fn a_reminder_after_the_start_is_left_out_not_sent() {
        // Google keeps 0..40320 minutes BEFORE the start; a negative value
        // would fail the whole write. It is left out; the rest goes.
        let write = reminders_to_write(&[after_start_rel(-10), after_start_rel(15)]);
        assert!(!write.use_default);
        assert_eq!(write.overrides.len(), 1);
        assert_eq!(write.overrides[0].minutes, 15);
        // At the start (0) is in range and goes as it is.
        let at_start = reminders_to_write(&[after_start_rel(0)]);
        assert_eq!(
            at_start
                .overrides
                .iter()
                .map(|o| o.minutes)
                .collect::<Vec<_>>(),
            vec![0]
        );
        // Left alone it leaves no override, and does not hand the event to the
        // calendar's own defaults either: those would ring a reminder nobody
        // set. Only an event given no reminders at all takes them.
        let only = reminders_to_write(&[after_start_rel(-10)]);
        assert!(only.overrides.is_empty());
        assert!(!only.use_default);
        assert!(reminders_to_write(&[]).use_default);
    }

    #[test]
    fn calendar_with_writer_role_is_writable() {
        let entry = CalendarListEntry {
            id: "primary".into(),
            summary: "My Calendar".into(),
            background_color: Some("#1e88e5".into()),
            access_role: Some("owner".into()),
            primary: false,
        };
        let cal = map_calendar(entry);
        assert_eq!(cal.id, "primary");
        assert_eq!(cal.name, "My Calendar");
        assert!(!cal.read_only);
        assert_eq!(cal.color.as_ref().unwrap().hex, "#1e88e5");
        // Both ways to invite, the provider's named (DESIGN-invitation-file.md).
        assert!(cal.supports_scheduling && cal.invites_by_file);
        assert_eq!(cal.notifier_name.as_deref(), Some("Google"));
    }

    #[test]
    fn calendar_with_reader_role_is_read_only() {
        let entry = CalendarListEntry {
            id: "holidays@group.v.calendar.google.com".into(),
            summary: "Holidays in Germany".into(),
            background_color: Some("#3f51b5".into()),
            access_role: Some("reader".into()),
            primary: false,
        };
        let cal = map_calendar(entry);
        assert!(cal.read_only);
    }

    /// Only the primary calendar keeps someone else's meeting from a file:
    /// Google imports one only where the calendar's owner is invited, and
    /// another calendar's id is an address no invitation names.
    #[test]
    fn only_the_primary_calendar_keeps_invitations() {
        let entry: CalendarListEntry = serde_json::from_value(serde_json::json!({
            "id": "toni@gmail.com", "summary": "Toni", "accessRole": "owner", "primary": true
        }))
        .unwrap();
        let primary = map_calendar(entry);
        assert_eq!(primary.invitation_import, cal_core::InvitationImport::Kept);
        // An ordinary create gets Google's own iCalUID: no file's UID is kept.
        assert!(!primary.keeps_uid);
        // Every zone, at both edges, and an exception's own (T8, T9, 4d).
        assert_eq!(primary.time_zones, cal_core::CalendarZones::Every);
        assert!(primary.end_zone);
        assert!(primary.occurrence_zone);
        let entry: CalendarListEntry = serde_json::from_value(serde_json::json!({
            "id": "abc@group.calendar.google.com", "summary": "Verein", "accessRole": "owner"
        }))
        .unwrap();
        assert_eq!(
            map_calendar(entry).invitation_import,
            cal_core::InvitationImport::NotKept
        );
    }

    /// An import is a create's body with the UID and the organizer, and the
    /// invitees it is handed in place of the create's own.
    #[test]
    fn an_import_carries_the_uid_the_organizer_and_its_invitees() {
        let new = NewEvent {
            organized_elsewhere: true,
            organizer: Some("mailto:boss@example.net".into()),
            title: "Jour fixe".into(),
            description: None,
            location: Some("Raum 3.14".into()),
            start: Utc.with_ymd_and_hms(2026, 11, 2, 9, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 11, 2, 10, 0, 0).unwrap(),
            all_day: false,
            recurrence: Some(cal_core::EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
                exceptions: vec![],
            }),
            tzid: Some("Europe/Berlin".into()),
            end_tzid: Some("Europe/Berlin".into()),
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: vec!["boss@example.net".into()],
            send_invitations: false,
            uid_to_keep: Some("jf-1@example.net".into()),
            key: None,
            resumes: None,
            keeps_invitation: true,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let body = invitation_import_body(
            &new,
            "jf-1@example.net",
            "boss@example.net",
            &["Gast <gast@example.net>".into(), "toni@gmail.com".into()],
        );
        let json = serde_json::to_value(&body).unwrap();
        assert_eq!(json["iCalUID"], "jf-1@example.net");
        assert_eq!(
            json["organizer"],
            serde_json::json!({ "email": "boss@example.net" })
        );
        assert_eq!(
            json["attendees"],
            serde_json::json!([
                { "email": "gast@example.net", "displayName": "Gast" },
                { "email": "toni@gmail.com" }
            ])
        );
        assert_eq!(json["summary"], "Jour fixe");
        assert_eq!(json["location"], "Raum 3.14");
        assert_eq!(json["start"]["timeZone"], "Europe/Berlin");
        assert_eq!(json["recurrence"][0], "RRULE:FREQ=WEEKLY;BYDAY=MO");
    }

    #[test]
    fn map_event_timed_round_trip() {
        let raw = r#"{
            "id": "ev-1",
            "summary": "Standup",
            "description": "daily sync",
            "start": { "dateTime": "2026-05-25T10:00:00+02:00" },
            "end":   { "dateTime": "2026-05-25T10:30:00+02:00" },
            "status": "confirmed",
            "etag": "\"123\""
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.title, "Standup");
        assert!(!ev.all_day);
        assert_eq!(ev.etag.as_deref(), Some("\"123\""));
        assert!(ev.recurrence.is_none());
        // Google named no zone, so the single has none.
        assert_eq!((ev.tzid, ev.end_tzid), (None, None));
    }

    #[test]
    fn map_event_modified_instance_gets_recurrence_id() {
        // A moved single occurrence of a recurring series. Google's clean master
        // RRULE still generates the 10:00 slot, so without a RECURRENCE-ID the
        // frontend would render BOTH the master's 10:00 occurrence and this 14:00
        // instance. The id must carry `::rid::{originalStart}` so the expander
        // drops the master's occurrence.
        let raw = r#"{
            "id": "master-1_20260614T100000Z",
            "summary": "Standup (moved)",
            "start": { "dateTime": "2026-06-14T14:00:00Z" },
            "end":   { "dateTime": "2026-06-14T14:30:00Z" },
            "status": "confirmed",
            "recurringEventId": "master-1",
            "originalStartTime": { "dateTime": "2026-06-14T10:00:00Z" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.id, "master-1::rid::2026-06-14T10:00:00Z");
        // The event itself sits at its MOVED time and is a plain single.
        assert_eq!(
            ev.start,
            Utc.with_ymd_and_hms(2026, 6, 14, 14, 0, 0).unwrap()
        );
        assert!(ev.recurrence.is_none());
    }

    /// Google's `iCalUID` is the appointment's iCalendar UID, which a series'
    /// instances share (I4); an empty one is none.
    #[test]
    fn map_event_reads_the_ical_uid() {
        let raw = r#"{
            "id": "master-1_20260614T100000Z",
            "iCalUID": "imported-1@example.test",
            "summary": "Standup (moved)",
            "start": { "dateTime": "2026-06-14T14:00:00Z" },
            "end":   { "dateTime": "2026-06-14T14:30:00Z" },
            "status": "confirmed",
            "recurringEventId": "master-1",
            "originalStartTime": { "dateTime": "2026-06-14T10:00:00Z" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.ical_uid.as_deref(), Some("imported-1@example.test"));

        let raw = r#"{
            "id": "ev-1",
            "iCalUID": " ",
            "summary": "Lunch",
            "start": { "dateTime": "2026-06-14T12:00:00Z" },
            "end":   { "dateTime": "2026-06-14T13:00:00Z" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        assert_eq!(map_event(entry, "primary").unwrap().unwrap().ical_uid, None);
    }

    #[test]
    fn modified_instance_original_start_normalises_to_utc() {
        // originalStartTime with an offset must resolve to the same UTC instant
        // the master's (UTC) expansion produces, or the frontend match misses.
        let raw = r#"{
            "id": "m2_20260614T100000Z",
            "summary": "Moved",
            "start": { "dateTime": "2026-06-14T16:00:00+02:00" },
            "end":   { "dateTime": "2026-06-14T16:30:00+02:00" },
            "status": "confirmed",
            "recurringEventId": "m2",
            "originalStartTime": { "dateTime": "2026-06-14T12:00:00+02:00" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.id, "m2::rid::2026-06-14T10:00:00Z");
    }

    #[test]
    fn event_id_for_leaves_plain_events_untouched() {
        // No recurringEventId → the native Google id is kept verbatim.
        assert_eq!(event_id_for("ev-9".into(), None, None).unwrap(), "ev-9");
        // A master (recurringEventId but... only instances carry originalStartTime)
        // is defensively left alone when originalStartTime is absent.
        assert_eq!(
            event_id_for("ev-9".into(), Some("master"), None).unwrap(),
            "ev-9"
        );
    }

    #[test]
    fn map_event_reads_attendees_and_organizer() {
        let raw = r#"{
            "id": "ev-mtg",
            "summary": "Planning",
            "start": { "dateTime": "2026-05-25T10:00:00Z" },
            "end":   { "dateTime": "2026-05-25T11:00:00Z" },
            "organizer": { "email": "boss@example.com", "self": false },
            "attendees": [
              { "email": "boss@example.com", "displayName": "The Boss", "responseStatus": "accepted", "organizer": true },
              { "email": "me@example.com", "displayName": "Me", "responseStatus": "needsAction" },
              { "email": "skeptic@example.com", "responseStatus": "declined" }
            ]
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.organizer.as_deref(), Some("boss@example.com"));
        // Flat editable list: "Name <email>" when named, bare otherwise; never
        // the organizer (decision 67a).
        assert_eq!(ev.attendees, ["Me <me@example.com>", "skeptic@example.com"]);
        // Per-attendee RSVP state, in the same order.
        assert_eq!(ev.attendee_responses.len(), 2);
        assert_eq!(ev.attendee_responses[0].status, AttendeeStatus::NeedsAction);
        assert_eq!(ev.attendee_responses[1].status, AttendeeStatus::Declined);
        assert_eq!(ev.attendee_responses[0].name.as_deref(), Some("Me"));
        // The boss organizes it, not the account (decision 70a).
        assert!(ev.organized_elsewhere);
    }

    /// A meeting whose invitations the user sends as a file: Aperio's private
    /// marker says `"true"`, and someone is invited (DESIGN-invitation-file.md).
    #[test]
    fn the_invitations_by_file_marker_reads_as_such() {
        let raw = |marker: &str, attendees: &str| {
            format!(
                r#"{{
            "id": "ev-file",
            "summary": "Planning",
            "start": {{ "dateTime": "2026-12-14T09:00:00Z" }},
            "end":   {{ "dateTime": "2026-12-14T10:00:00Z" }},
            "organizer": {{ "email": "me@example.com", "self": true }},
            "attendees": [{attendees}],
            "extendedProperties": {{ "private": {{ {marker} }} }}
        }}"#
            )
        };
        let read = |marker: &str, attendees: &str| {
            let entry: EventEntry = serde_json::from_str(&raw(marker, attendees)).unwrap();
            map_event(entry, "primary").unwrap().unwrap()
        };
        let ana = r#"{ "email": "ana@example.org", "responseStatus": "needsAction" }"#;
        let on = r#""aperioInvitesByFile": "true""#;
        let event = read(on, ana);
        assert!(event.invites_by_file);
        assert_eq!(event.attendees, ["ana@example.org"]);
        for (marker, attendees) in [
            (r#""aperioInvitesByFile": "false""#, ana),
            (r#""other": "true""#, ana),
            ("", ana),
            (on, ""),
        ] {
            assert!(
                !read(marker, attendees).invites_by_file,
                "{marker} / {attendees}"
            );
        }
    }

    /// The marker goes out with a meeting whose invitations the user sends
    /// as a file; a PATCH of a meeting says the choice either way, of a
    /// meeting losing its last invitee says `"false"`, and of anything else,
    /// or of an occurrence, leaves it alone.
    #[test]
    fn the_invitations_by_file_marker_is_written_with_the_choice() {
        let marker = |body: &EventWriteBody| {
            let json = serde_json::to_value(body).unwrap();
            json.get("extendedProperties").map(|p| {
                p["private"][INVITES_BY_FILE_KEY]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
        };
        let entry: EventEntry = serde_json::from_str(
            r#"{ "id": "ev-1", "summary": "Planning",
                 "start": { "dateTime": "2026-12-14T09:00:00Z" },
                 "end":   { "dateTime": "2026-12-14T10:00:00Z" },
                 "attendees": [{ "email": "ana@example.org" }] }"#,
        )
        .unwrap();
        let meeting = map_event(entry, "primary").unwrap().unwrap();
        let by_file = Event {
            invites_by_file: true,
            ..meeting.clone()
        };
        assert_eq!(marker(&event_to_body(&by_file)).as_deref(), Some("true"));
        assert_eq!(marker(&event_to_body(&meeting)).as_deref(), Some("false"));
        let nobody = Event {
            attendees: Vec::new(),
            clear_attendees: true,
            ..by_file.clone()
        };
        assert_eq!(marker(&event_to_body(&nobody)).as_deref(), Some("false"));
        let alone = Event {
            attendees: Vec::new(),
            ..by_file.clone()
        };
        assert_eq!(marker(&event_to_body(&alone)), None);
        let occurrence = Event {
            id: "ev-1::rid::2026-12-14T09:00:00Z".into(),
            ..by_file.clone()
        };
        assert_eq!(marker(&event_to_body(&occurrence)), None);

        let mut new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Planning".into(),
            description: None,
            location: None,
            start: meeting.start,
            end: meeting.end,
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: vec!["ana@example.org".into()],
            send_invitations: true,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: true,
            changed_occurrences: Vec::new(),
        };
        assert_eq!(marker(&new_event_to_body(&new)).as_deref(), Some("true"));
        new.invites_by_file = false;
        assert_eq!(marker(&new_event_to_body(&new)), None);
        new.invites_by_file = true;
        new.attendees.clear();
        assert_eq!(marker(&new_event_to_body(&new)), None);
    }

    /// Google flags the organizer's row, and the flag wins over the address:
    /// the same account can be spelled gmail.com and googlemail.com.
    #[test]
    fn the_flagged_organizer_row_goes_whatever_its_spelling() {
        let raw = r#"{
            "id": "ev-own",
            "start": { "dateTime": "2026-05-25T10:00:00Z" },
            "end":   { "dateTime": "2026-05-25T11:00:00Z" },
            "organizer": { "email": "toni@gmail.com", "self": true },
            "attendees": [
              { "email": "toni@googlemail.com", "responseStatus": "accepted", "organizer": true },
              { "email": "bob@example.com", "responseStatus": "accepted" }
            ]
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.attendees, ["bob@example.com"]);
        assert!(!ev.organized_elsewhere, "the account organizes it");
    }

    /// An edit that left the invitees alone leaves them out of the PATCH,
    /// which would replace Google's whole array (decision 71a).
    #[test]
    fn an_unchanged_attendee_list_stays_out_of_the_patch() {
        let raw = r#"{
            "id": "ev-own",
            "start": { "dateTime": "2026-05-25T10:00:00Z" },
            "end":   { "dateTime": "2026-05-25T11:00:00Z" },
            "attendees": [ { "email": "bob@example.com", "responseStatus": "accepted" } ]
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let mut ev = map_event(entry, "primary").unwrap().unwrap();
        let body = serde_json::to_string(&event_to_body(&ev)).unwrap();
        assert!(body.contains("bob@example.com"), "{body}");
        ev.keep_attendees = true;
        let body = serde_json::to_string(&event_to_body(&ev)).unwrap();
        assert!(!body.contains("attendees"), "{body}");
    }

    /// Removing every invitee sends an empty array, which clears Google's,
    /// but only when the host says so (decision 74a): an empty list alone
    /// leaves the array out.
    #[test]
    fn removing_the_last_invitee_sends_an_empty_array() {
        let raw = r#"{
            "id": "ev-own",
            "start": { "dateTime": "2026-05-25T10:00:00Z" },
            "end":   { "dateTime": "2026-05-25T11:00:00Z" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let mut ev = map_event(entry, "primary").unwrap().unwrap();
        let body = serde_json::to_value(event_to_body(&ev)).unwrap();
        assert!(body.get("attendees").is_none(), "{body}");
        ev.clear_attendees = true;
        let body = serde_json::to_value(event_to_body(&ev)).unwrap();
        assert_eq!(body["attendees"], serde_json::json!([]));
    }

    /// A series made single sends `null`, Google's delete value, but only
    /// with the host's signal (decision 280): a missing rule alone leaves the
    /// field out, as one Aperio could not read is missing too, and an
    /// occurrence never removes a repeat.
    #[test]
    fn a_repeat_is_removed_only_with_the_hosts_signal() {
        let raw = r#"{
            "id": "series-1",
            "start": { "dateTime": "2026-05-25T10:00:00Z" },
            "end":   { "dateTime": "2026-05-25T11:00:00Z" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let mut ev = map_event(entry, "primary").unwrap().unwrap();
        let body = serde_json::to_value(event_to_body(&ev)).unwrap();
        assert!(body.get("recurrence").is_none(), "{body}");

        ev.clear_recurrence = true;
        let body = serde_json::to_value(event_to_body(&ev)).unwrap();
        assert_eq!(
            body.get("recurrence"),
            Some(&serde_json::Value::Null),
            "{body}"
        );

        let occurrence = Event {
            id: "series-1::rid::2026-05-25T10:00:00Z".into(),
            ..ev.clone()
        };
        let body = serde_json::to_value(event_to_body(&occurrence)).unwrap();
        assert!(body.get("recurrence").is_none(), "{body}");

        // A rule still there is written as lines, the signal or not.
        let repeating = Event {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: vec![],
            }),
            ..ev.clone()
        };
        let body = serde_json::to_value(event_to_body(&repeating)).unwrap();
        assert_eq!(body["recurrence"][0], "RRULE:FREQ=WEEKLY", "{body}");
    }

    #[test]
    fn map_event_all_day() {
        let raw = r#"{
            "id": "ev-vacation",
            "summary": "Urlaub",
            "start": { "date": "2026-07-04" },
            "end":   { "date": "2026-07-19" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert!(ev.all_day);
        // All-day boundaries anchor at LOCAL midnight of the wire date —
        // assert via the same Local construction so the test holds in any
        // timezone it runs in, and check the instant lands on the right
        // LOCAL calendar day.
        assert_eq!(
            ev.start,
            Local
                .from_local_datetime(
                    &NaiveDate::from_ymd_opt(2026, 7, 4)
                        .unwrap()
                        .and_hms_opt(0, 0, 0)
                        .unwrap()
                )
                .earliest()
                .unwrap()
                .with_timezone(&Utc),
        );
        assert_eq!(
            ev.start.with_timezone(&Local).date_naive(),
            NaiveDate::from_ymd_opt(2026, 7, 4).unwrap(),
        );
    }

    /// Wire round-trip for the all-day boundaries: the dates Google sent
    /// must serialise back unchanged (write derives the LOCAL day of the
    /// local-midnight instants the read anchored). Guards the off-by-one
    /// the CalDAV adapter had for users east of UTC.
    #[test]
    fn all_day_dates_round_trip_through_write() {
        let raw = r#"{
            "id": "ev-conf",
            "summary": "Conference",
            "start": { "date": "2026-06-10" },
            "end":   { "date": "2026-06-12" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        let write = event_to_body(&ev);
        assert_eq!(
            write.start.as_ref().unwrap().date,
            Some(NaiveDate::from_ymd_opt(2026, 6, 10).unwrap()),
        );
        assert_eq!(
            write.end.as_ref().unwrap().date,
            Some(NaiveDate::from_ymd_opt(2026, 6, 12).unwrap()),
        );
        assert!(write.start.as_ref().unwrap().date_time.is_none());
    }

    #[test]
    fn map_event_with_rrule_and_exdate() {
        let raw = r#"{
            "id": "ev-weekly",
            "summary": "Yoga",
            "start": { "dateTime": "2026-05-25T18:00:00Z" },
            "end":   { "dateTime": "2026-05-25T19:00:00Z" },
            "recurrence": [
                "RRULE:FREQ=WEEKLY;BYDAY=MO",
                "EXDATE;VALUE=DATE-TIME:20260601T180000Z"
            ]
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        let rec = ev.recurrence.unwrap();
        assert_eq!(rec.rrule, "FREQ=WEEKLY;BYDAY=MO");
        assert_eq!(rec.exceptions.len(), 1);
        assert_eq!(
            rec.exceptions[0],
            Utc.with_ymd_and_hms(2026, 6, 1, 18, 0, 0).unwrap()
        );
    }

    #[test]
    fn map_event_carries_recurrence_timezone() {
        // Google attaches the IANA zone to a timed recurring master; it must ride
        // onto EventRecurrence so the core expands it DST-correctly instead
        // of drifting an hour across DST.
        let raw = r#"{
            "id": "ev-zoned",
            "summary": "OAGDU",
            "start": { "dateTime": "2025-12-15T00:00:00Z", "timeZone": "America/New_York" },
            "end":   { "dateTime": "2025-12-15T01:00:00Z", "timeZone": "America/New_York" },
            "recurrence": ["RRULE:FREQ=MONTHLY;BYDAY=2SU"]
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.tzid.as_deref(), Some("America/New_York"));
        assert_eq!(ev.end_tzid.as_deref(), Some("America/New_York"));
    }

    #[test]
    fn map_event_etc_utc_timezone_stays_unzoned() {
        // Google's "Etc/UTC" default needn't trigger the zoned path (no DST).
        let raw = r#"{
            "id": "ev-utc",
            "start": { "dateTime": "2026-01-01T12:00:00Z", "timeZone": "Etc/UTC" },
            "end":   { "dateTime": "2026-01-01T12:30:00Z", "timeZone": "Etc/UTC" },
            "recurrence": ["RRULE:FREQ=DAILY"]
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.tzid, None);
        assert_eq!(ev.end_tzid, None);
    }

    #[test]
    fn event_to_body_sends_recurrence_timezone() {
        // A zoned recurring master writes its IANA zone so Google expands it
        // DST-correctly on its side (parity with the read path).
        let ev = Event {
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
            organized_elsewhere: false,
            id: "ev-z".into(),
            calendar_id: "primary".into(),
            title: "OAGDU".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2025, 12, 15, 0, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2025, 12, 15, 1, 0, 0).unwrap(),
            all_day: false,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=MONTHLY;BYDAY=2SU".into(),
                exceptions: vec![],
            }),
            tzid: Some("America/New_York".into()),
            end_tzid: Some("America/New_York".into()),
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: vec![],
            created_at: Utc.with_ymd_and_hms(2025, 12, 15, 0, 0, 0).unwrap(),
            updated_at: Utc.with_ymd_and_hms(2025, 12, 15, 0, 0, 0).unwrap(),
            etag: None,
            organizer: None,
            attendee_responses: vec![],
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        let json = serde_json::to_value(event_to_body(&ev)).unwrap();
        assert_eq!(json["start"]["timeZone"], "America/New_York");
        assert_eq!(json["end"]["timeZone"], "America/New_York");
    }

    /// Decision 46a: an all-day series hands Google no zone, whatever it
    /// stores; its days go out as dates.
    #[test]
    fn event_to_body_sends_no_zone_for_an_all_day_series() {
        let midnight = Local.with_ymd_and_hms(2026, 10, 19, 0, 0, 0).unwrap();
        let ev = Event {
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
            organized_elsewhere: false,
            id: "ev-all-day".into(),
            calendar_id: "primary".into(),
            title: "All-day".into(),
            description: None,
            location: None,
            start: midnight.with_timezone(&Utc),
            end: (midnight + chrono::Duration::days(1)).with_timezone(&Utc),
            all_day: true,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
                exceptions: vec![],
            }),
            tzid: Some("America/New_York".into()),
            end_tzid: Some("America/New_York".into()),
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: vec![],
            created_at: Utc.with_ymd_and_hms(2026, 9, 15, 0, 0, 0).unwrap(),
            updated_at: Utc.with_ymd_and_hms(2026, 9, 15, 0, 0, 0).unwrap(),
            etag: None,
            organizer: None,
            attendee_responses: vec![],
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        let json = serde_json::to_value(event_to_body(&ev)).unwrap();
        for side in ["start", "end"] {
            assert_eq!(json[side]["timeZone"], "Etc/UTC", "{side}: {json}");
            assert!(json[side]["dateTime"].is_null(), "{side}: {json}");
        }
        assert_eq!(json["start"]["date"], "2026-10-19");
    }

    #[test]
    fn cancelled_event_is_filtered() {
        let raw = r#"{
            "id": "ev-deleted",
            "status": "cancelled",
            "start": { "dateTime": "2026-05-25T10:00:00+02:00" },
            "end":   { "dateTime": "2026-05-25T10:30:00+02:00" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        assert!(map_event(entry, "primary").unwrap().is_none());
    }

    #[test]
    fn cancelled_instance_becomes_suppressing_override() {
        // A deleted single occurrence arrives as a content-less tombstone (no
        // start/end) carrying recurringEventId + originalStartTime. It must surface
        // as a `cancelled` RECURRENCE-ID override so the expander drops the master's
        // slot (the show-cancelled filter then hides the override) — otherwise the
        // master keeps generating the deleted occurrence.
        let raw = r#"{
            "id": "master-1_20260614T100000Z",
            "status": "cancelled",
            "recurringEventId": "master-1",
            "originalStartTime": { "dateTime": "2026-06-14T10:00:00Z" }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary")
            .unwrap()
            .expect("surfaced as a suppressing override, not dropped");
        assert_eq!(ev.id, "master-1::rid::2026-06-14T10:00:00Z");
        assert!(ev.cancelled);
        assert!(ev.recurrence.is_none());
        // Falls back to originalStartTime for its (hidden) position.
        assert_eq!(
            ev.start,
            Utc.with_ymd_and_hms(2026, 6, 14, 10, 0, 0).unwrap()
        );
    }

    #[test]
    fn invalid_hex_color_falls_back_to_none() {
        let entry = CalendarListEntry {
            id: "x".into(),
            summary: "X".into(),
            background_color: Some("not-a-color".into()),
            access_role: Some("owner".into()),
            primary: false,
        };
        let cal = map_calendar(entry);
        assert!(cal.color.is_none());
    }

    #[test]
    fn only_the_primary_calendar_is_organized_by_the_account() {
        let is_own = |entry: &str| {
            let entry = serde_json::from_str(entry).unwrap();
            map_calendar(entry).organized_by_account
        };
        assert!(is_own(
            r#"{"id":"me@example.com","summary":"Me","primary":true}"#
        ));
        assert!(!is_own(
            r#"{"id":"x@group.example.com","summary":"Family"}"#
        ));
    }

    #[test]
    fn map_event_reads_per_event_reminder_overrides() {
        let raw = r#"{
            "id": "ev-r",
            "summary": "Standup",
            "start": { "dateTime": "2026-05-25T10:00:00Z" },
            "end":   { "dateTime": "2026-05-25T10:30:00Z" },
            "reminders": {
                "useDefault": false,
                "overrides": [
                    {"method": "popup", "minutes": 10},
                    {"method": "email", "minutes": 60},
                    {"method": "sms",   "minutes": 30}
                ]
            }
        }"#;
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        let ev = map_event(entry, "primary").unwrap().unwrap();
        assert_eq!(ev.reminders.len(), 2);
        match &ev.reminders[0].kind {
            ReminderKind::Relative { minutes_before } => {
                assert_eq!(*minutes_before, 10)
            }
            other => panic!("expected Relative, got {other:?}"),
        }
        match &ev.reminders[1].kind {
            ReminderKind::Email { minutes_before } => {
                assert_eq!(*minutes_before, 60)
            }
            other => panic!("expected Email, got {other:?}"),
        }
    }

    #[test]
    fn new_event_to_body_round_trip_timed() {
        let new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Standup".into(),
            description: Some("daily".into()),
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 25, 10, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 25, 10, 30, 0).unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: vec![Reminder {
                kind: ReminderKind::Relative { minutes_before: 5 },
                sound: None,
            }],
            sound: None,
            attendees: vec![],
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let body = new_event_to_body(&new);
        let json = serde_json::to_value(&body).unwrap();
        assert_eq!(json["summary"], "Standup");
        assert_eq!(json["start"]["dateTime"], "2026-05-25T10:00:00Z");
        assert_eq!(json["start"]["timeZone"], "Etc/UTC");
        assert!(json["start"].get("date").is_none());
        assert_eq!(json["reminders"]["useDefault"], false);
        assert_eq!(json["reminders"]["overrides"][0]["method"], "popup");
        assert_eq!(json["reminders"]["overrides"][0]["minutes"], 5);
    }

    /// A weekly series with two deletions, timed in Berlin or of days.
    fn series_new(all_day: bool) -> NewEvent {
        let start = if all_day {
            local_midnight(NaiveDate::from_ymd_opt(2026, 11, 2).unwrap())
        } else {
            Utc.with_ymd_and_hms(2026, 11, 2, 9, 0, 0).unwrap()
        };
        let week = chrono::Duration::days(7);
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Teamrunde".into(),
            description: None,
            location: None,
            start,
            end: if all_day {
                start + chrono::Duration::days(1)
            } else {
                start + chrono::Duration::hours(1)
            },
            all_day,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO;COUNT=6".into(),
                exceptions: vec![start + week, start + week * 3],
            }),
            tzid: (!all_day).then(|| "Europe/Berlin".to_string()),
            end_tzid: (!all_day).then(|| "Europe/Berlin".to_string()),
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: vec!["Lea <lea@example.com>".into()],
            send_invitations: true,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    #[test]
    fn a_bare_series_body_writes_its_rule_and_no_deletion() {
        for all_day in [false, true] {
            let new = series_new(all_day);
            let bare =
                serde_json::to_value(bare_series_body(&new, "0123456789abcdef0123456789abcdef"))
                    .unwrap();
            let full = serde_json::to_value(new_event_to_body(&new)).unwrap();
            assert_eq!(
                bare["recurrence"],
                serde_json::json!(["RRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=6"]),
                "{all_day}"
            );
            assert!(!bare.to_string().contains("EXDATE"), "{all_day}");
            assert_eq!(bare["id"], "0123456789abcdef0123456789abcdef");
            // Everything else as any create writes it.
            for field in ["summary", "start", "end", "attendees", "reminders"] {
                assert_eq!(bare[field], full[field], "{field} {all_day}");
            }
            // The plain create has no id of Aperio's, and writes its deletions.
            assert!(full.get("id").is_none());
            assert!(full["recurrence"].to_string().contains("EXDATE"));
        }
    }

    /// What a changed occurrence lacks and its series has is deleted from it
    /// (JSON `null`): left out, it would keep the series'.
    #[test]
    fn a_changed_occurrence_is_written_whole() {
        let text = |value: &str| Some(value.to_string());
        let body = |series: &NewEvent, over: serde_json::Value| {
            let mut row = serde_json::json!({
                "id": "old::rid::2026-11-09T09:00:00Z",
                "calendar_id": "old",
                "title": "Rueckblick",
                "start": "2026-11-10T09:00:00Z",
                "end": "2026-11-10T10:00:00Z",
                "all_day": series.all_day,
                "tzid": "Europe/Berlin",
                "end_tzid": "Europe/Berlin",
                "reminders": [],
                "attendees": [],
                "created_at": "2026-10-01T00:00:00Z",
                "updated_at": "2026-10-01T00:00:00Z",
                "keep_fields": ["title", "start"],
                "keep_attendees": true,
            });
            let row_fields = row.as_object_mut().unwrap();
            row_fields.extend(over.as_object().unwrap().clone());
            let row: Event = serde_json::from_value(row).unwrap();
            changed_occurrence_body(&row, series).unwrap()
        };
        let series = NewEvent {
            description: text("Agenda"),
            location: text("Raum 1"),
            ..series_new(false)
        };
        let bare = body(&series, serde_json::json!({ "location": "" }));
        assert_eq!(bare["summary"], "Rueckblick");
        for gone in ["description", "location"] {
            assert_eq!(bare.get(gone), Some(&serde_json::Value::Null), "{bare}");
        }
        assert_eq!(bare["attendees"], serde_json::json!([]));
        // Its start and end go out though the row names them as kept.
        assert_eq!(bare["start"]["timeZone"], "Europe/Berlin");
        assert!(bare["start"].get("date").is_none(), "{bare}");
        assert!(bare.get("recurrence").is_none(), "{bare}");

        // What it says itself is written.
        let own = body(
            &series,
            serde_json::json!({
                "description": "Zahlen",
                "location": "Raum 2",
                "attendees": ["Lea <lea@example.com>"],
            }),
        );
        assert_eq!(own["description"], "Zahlen");
        assert_eq!(own["location"], "Raum 2");
        assert_eq!(own["attendees"][0]["email"], "lea@example.com");

        // Its zones are named as a create names them.
        let odd = serde_json::json!({ "tzid": "europe/berlin", "end_tzid": "Kundenzone" });
        let odd = body(&series, odd);
        assert_eq!(odd["start"]["timeZone"], "Europe/Berlin");
        assert_eq!(odd["end"]["timeZone"], "Etc/UTC");

        // Nothing is deleted that the series has not.
        let plain = NewEvent {
            attendees: Vec::new(),
            ..series_new(false)
        };
        let plain = body(&plain, serde_json::json!({}));
        for unsaid in ["description", "location", "attendees"] {
            assert!(plain.get(unsaid).is_none(), "{plain}");
        }

        // An all-day one of a timed series, and the other way round.
        let day = body(&series, serde_json::json!({ "all_day": true }));
        let timed = body(&series_new(true), serde_json::json!({ "all_day": false }));
        for (body, set, unset) in [(day, "date", "dateTime"), (timed, "dateTime", "date")] {
            for edge in ["start", "end"] {
                assert!(body[edge][set].is_string(), "{body}");
                let unset = body[edge].get(unset);
                assert_eq!(unset, Some(&serde_json::Value::Null), "{body}");
            }
        }
    }

    #[test]
    fn a_new_events_id_is_its_key_in_googles_base32hex() {
        let key = "018F3C2A-5D6E-7F80-91A2-B3C4D5E6F708";
        assert_eq!(
            id_of_new_event(Some(key)),
            "018f3c2a5d6e7f8091a2b3c4d5e6f708"
        );
        // Without one, or with one that is no UUID, each is drawn.
        let ids: std::collections::HashSet<String> = [None, Some("Teamrunde")]
            .into_iter()
            .cycle()
            .take(1000)
            .map(id_of_new_event)
            .collect();
        assert_eq!(ids.len(), 1000);
        for id in &ids {
            assert_eq!(id.len(), 32, "{id}");
            assert!(
                id.chars().all(|c| matches!(c, '0'..='9' | 'a'..='v')),
                "{id}"
            );
        }
    }

    #[test]
    fn an_invitee_without_an_address_invites_nobody() {
        let mut new = series_new(false);
        assert!(written_attendees(&new));
        new.attendees = vec!["   ".into()];
        assert!(!written_attendees(&new));
        new.attendees.clear();
        assert!(!written_attendees(&new));
    }

    #[test]
    fn new_event_to_body_all_day_sends_date_not_datetime() {
        // All-day instants the way the frontend produces them: LOCAL
        // midnights (end exclusive), expressed in UTC — so the asserted
        // wire dates hold in any timezone the test runs in.
        let local_midnight = |y: i32, m: u32, d: u32| {
            Local
                .from_local_datetime(
                    &NaiveDate::from_ymd_opt(y, m, d)
                        .unwrap()
                        .and_hms_opt(0, 0, 0)
                        .unwrap(),
                )
                .earliest()
                .unwrap()
                .with_timezone(&Utc)
        };
        let new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Urlaub".into(),
            description: None,
            location: None,
            start: local_midnight(2026, 7, 4),
            end: local_midnight(2026, 7, 19),
            all_day: true,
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
        };
        let body = new_event_to_body(&new);
        let json = serde_json::to_value(&body).unwrap();
        assert_eq!(json["start"]["date"], "2026-07-04");
        assert!(json["start"].get("dateTime").is_none());
        // Empty reminders → useDefault=true so Google's calendar
        // defaults stay in effect.
        assert_eq!(json["reminders"]["useDefault"], true);
    }

    #[test]
    fn event_to_body_serialises_recurrence_with_exdates() {
        let ev = Event {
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
            organized_elsewhere: false,
            id: "ev-1".into(),
            calendar_id: "primary".into(),
            title: "Yoga".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 25, 18, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 25, 19, 0, 0).unwrap(),
            all_day: false,
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
                exceptions: vec![Utc.with_ymd_and_hms(2026, 6, 1, 18, 0, 0).unwrap()],
            }),
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: vec![],
            sound: None,
            attendees: vec![],
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            occurrence_shift_minutes: None,
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            etag: None,
            organizer: None,
            attendee_responses: vec![],
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        };
        let body = event_to_body(&ev);
        let json = serde_json::to_value(&body).unwrap();
        let rec = &json["recurrence"];
        assert_eq!(rec[0], "RRULE:FREQ=WEEKLY;BYDAY=MO");
        // A series without a zone writes its deletion as the UTC instant.
        assert_eq!(rec[1], "EXDATE:20260601T180000Z");
    }

    #[test]
    fn absolute_and_app_start_reminders_drop_on_write() {
        let new = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "x".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 25, 10, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 25, 10, 30, 0).unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: vec![
                Reminder {
                    kind: ReminderKind::AppStart,
                    sound: None,
                },
                Reminder {
                    kind: ReminderKind::Absolute { at: Utc::now() },
                    sound: None,
                },
                Reminder {
                    kind: ReminderKind::Relative { minutes_before: 15 },
                    sound: None,
                },
            ],
            sound: None,
            attendees: vec![],
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        };
        let body = new_event_to_body(&new);
        let json = serde_json::to_value(&body).unwrap();
        let overrides = json["reminders"]["overrides"].as_array().unwrap();
        // Only the Relative one made it through.
        assert_eq!(overrides.len(), 1);
        assert_eq!(overrides[0]["method"], "popup");
    }

    // ── Deletions in every spelling (decision 205) ──────────────────────

    /// A recurring master as Google lists it: timed in `zone`, or all-day
    /// when `zone` is `None`, with these recurrence lines.
    fn master_with(lines: &[&str], zone: Option<&str>) -> Event {
        let (start, end) = match zone {
            Some(tz) => (
                serde_json::json!({ "dateTime": "2026-05-25T07:00:00Z", "timeZone": tz }),
                serde_json::json!({ "dateTime": "2026-05-25T08:00:00Z", "timeZone": tz }),
            ),
            None => (
                serde_json::json!({ "date": "2026-05-25" }),
                serde_json::json!({ "date": "2026-05-26" }),
            ),
        };
        let raw = serde_json::json!({
            "id": "series-1",
            "summary": "Series",
            "start": start,
            "end": end,
            "recurrence": lines,
        });
        let entry: EventEntry = serde_json::from_value(raw).unwrap();
        map_event(entry, "primary").unwrap().unwrap()
    }

    fn deletions(ev: &Event) -> Vec<DateTime<Utc>> {
        ev.recurrence.as_ref().unwrap().exceptions.clone()
    }

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    /// Google's own export spells a deletion as the wall clock in the
    /// series' zone. Read before as nothing, so the next save erased it.
    #[test]
    fn a_deletion_in_the_series_zone_is_read() {
        let ev = master_with(
            &[
                "RRULE:FREQ=WEEKLY",
                "EXDATE;TZID=Europe/Berlin:20260601T090000",
            ],
            Some("Europe/Berlin"),
        );
        assert_eq!(deletions(&ev), [utc(2026, 6, 1, 7, 0)]);
    }

    #[test]
    fn several_deletions_on_one_line_are_each_read() {
        let ev = master_with(
            &[
                "RRULE:FREQ=DAILY",
                "EXDATE;TZID=America/Montreal:20240831T130000,20240901T130000",
            ],
            Some("America/Montreal"),
        );
        assert_eq!(
            deletions(&ev),
            [utc(2024, 8, 31, 17, 0), utc(2024, 9, 1, 17, 0)]
        );
    }

    /// A date names a day of a series of days, at the local midnight a date
    /// start is read at. Read at UTC midnight, as before, it lay hours off
    /// that midnight: the same-day reading (decision 95, within 12 hours)
    /// still found the day from UTC-11 to UTC+11, but at UTC+12 (Auckland in
    /// June) it lay half a day from both neighbours and deleted neither, and
    /// beyond (Auckland in summer, Tonga) it deleted the next day. On a UTC
    /// machine both readings coincide, so the anchor itself only shows off UTC.
    #[test]
    fn a_date_deletion_names_its_day_on_a_series_of_days() {
        let day = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        for line in [
            "EXDATE;VALUE=DATE:20260601",
            "exdate;value=date:20260601",
            // Google quoted the zone and kept it on a date (2011).
            r#"EXDATE;TZID="America/Vancouver";VALUE=DATE:20260601"#,
            // A wall clock on a series of days names its date.
            "EXDATE;TZID=Europe/Helsinki:20260601T000000",
        ] {
            let ev = master_with(&["RRULE:FREQ=DAILY", line], None);
            assert_eq!(deletions(&ev), [local_midnight(day)], "{line}");
            assert_eq!(all_day_slot(deletions(&ev)[0]), day, "{line}");
        }
    }

    /// A zone tzdata does not know costs only a wall clock on a timed series:
    /// a UTC instant and a date need no zone, and main read them.
    #[test]
    fn an_unknown_zone_costs_only_the_wall_clock() {
        let ev = master_with(
            &[
                "RRULE:FREQ=WEEKLY",
                "EXDATE;TZID=W. Europe Standard Time:20260601T070000Z",
                "EXDATE;TZID=Mars/Olympus:20260608T090000",
            ],
            Some("Europe/Berlin"),
        );
        assert_eq!(deletions(&ev), [utc(2026, 6, 1, 7, 0)]);
        let day = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        for line in [
            r#"EXDATE;TZID="Customized Time Zone";VALUE=DATE:20260601"#,
            "EXDATE;TZID=Mars/Olympus:20260601T000000",
        ] {
            let ev = master_with(&["RRULE:FREQ=DAILY", line], None);
            assert_eq!(deletions(&ev), [local_midnight(day)], "{line}");
        }
    }

    /// Aperio wrote a date deletion of a series of days as UTC midnight
    /// before decision 205; it is that date, also where UTC midnight lies
    /// half a day or more from the local one. Another instant stays one.
    #[test]
    fn utc_midnight_on_a_series_of_days_is_its_date() {
        let day = NaiveDate::from_ymd_opt(2026, 10, 10).unwrap();
        for line in [
            "EXDATE:20261010T000000Z",
            "EXDATE;VALUE=DATE-TIME:20261010T000000Z",
        ] {
            let ev = master_with(&["RRULE:FREQ=DAILY", line], None);
            assert_eq!(deletions(&ev), [local_midnight(day)], "{line}");
        }
        let ev = master_with(&["RRULE:FREQ=DAILY", "EXDATE:20261010T110000Z"], None);
        assert_eq!(deletions(&ev), [utc(2026, 10, 10, 11, 0)]);
    }

    /// A series zone tzdata does not know cannot place a wall clock either:
    /// it is left out, as under an unknown `TZID`, not read as UTC.
    #[test]
    fn an_unknown_series_zone_costs_its_wall_clocks() {
        let ev = master_with(
            &[
                "RRULE:FREQ=WEEKLY",
                "EXDATE:20260601T090000",
                "EXDATE:20260608T070000Z",
            ],
            Some("Mars/Olympus"),
        );
        assert_eq!(deletions(&ev), [utc(2026, 6, 8, 7, 0)]);
    }

    #[test]
    fn a_utc_deletion_reads_as_before() {
        for line in [
            "EXDATE:20260601T070000Z",
            "EXDATE;VALUE=DATE-TIME:20260601T070000Z",
        ] {
            let ev = master_with(&["RRULE:FREQ=WEEKLY", line], Some("Europe/Berlin"));
            assert_eq!(deletions(&ev), [utc(2026, 6, 1, 7, 0)], "{line}");
        }
    }

    #[test]
    fn the_lines_are_read_in_any_order() {
        let ev = master_with(
            &[
                "EXDATE;TZID=Europe/Berlin:20260601T090000",
                "RRULE:FREQ=WEEKLY",
            ],
            Some("Europe/Berlin"),
        );
        assert_eq!(ev.recurrence.as_ref().unwrap().rrule, "FREQ=WEEKLY");
        assert_eq!(deletions(&ev), [utc(2026, 6, 1, 7, 0)]);
    }

    /// The occurrence the views place for a wall clock a clock change
    /// repeats or skips, as RFC 5545 reads it: the first reading, and the
    /// offset from before the gap.
    #[test]
    fn a_deletion_at_a_clock_change_lands_where_the_occurrence_does() {
        let ev = master_with(
            &[
                "RRULE:FREQ=DAILY",
                "EXDATE;TZID=Europe/Berlin:20261025T023000",
                "EXDATE;TZID=Europe/Berlin:20260329T023000",
            ],
            Some("Europe/Berlin"),
        );
        assert_eq!(
            deletions(&ev),
            [utc(2026, 10, 25, 0, 30), utc(2026, 3, 29, 1, 30)]
        );
    }

    #[test]
    fn a_deletion_without_a_zone_is_a_wall_clock_in_the_series_zone() {
        let ev = master_with(
            &["RRULE:FREQ=WEEKLY", "EXDATE:20190617T090000"],
            Some("America/Chicago"),
        );
        assert_eq!(deletions(&ev), [utc(2019, 6, 17, 14, 0)]);
    }

    /// Google returns a rule with parameters too; read as no rule, the series
    /// was a single event.
    #[test]
    fn a_rule_with_parameters_is_read() {
        let ev = master_with(
            &["RRULE;X-EVOLUTION-ENDDATE=20200120:FREQ=WEEKLY;BYDAY=MO"],
            Some("Europe/Berlin"),
        );
        assert_eq!(ev.recurrence.unwrap().rrule, "FREQ=WEEKLY;BYDAY=MO");
    }

    /// What names no deletion Aperio can read stays out, and the series with
    /// it: an unknown zone, a date on a timed series (Google ignores it),
    /// lines Aperio does not keep.
    #[test]
    fn what_names_no_readable_deletion_is_left_out() {
        let ev = master_with(
            &[
                "RRULE:FREQ=WEEKLY",
                "EXDATE;TZID=Mars/Olympus:20260601T090000",
                "EXDATE;VALUE=DATE:20260608",
                "RDATE:20260610T070000Z",
                "EXDATE:not-a-date",
            ],
            Some("Europe/Berlin"),
        );
        assert_eq!(ev.recurrence.as_ref().unwrap().rrule, "FREQ=WEEKLY");
        assert!(deletions(&ev).is_empty(), "{:?}", deletions(&ev));
        // Of several rules, the last one is kept.
        let ev = master_with(
            &["RRULE:FREQ=DAILY", "RRULE:FREQ=WEEKLY;BYDAY=MO"],
            Some("Europe/Berlin"),
        );
        assert_eq!(ev.recurrence.unwrap().rrule, "FREQ=WEEKLY;BYDAY=MO");
        // Deletions without a rule make no series.
        let ev = master_with(&["EXDATE:20260601T070000Z"], Some("Europe/Berlin"));
        assert!(ev.recurrence.is_none());
    }

    /// The written lines, as Google's export spells them, for a series that
    /// repeats in `zone` (timed) or on days (`None`).
    fn written(exceptions: Vec<DateTime<Utc>>, zone: Option<&str>) -> Vec<String> {
        let rec = EventRecurrence {
            rrule: "FREQ=DAILY".into(),
            exceptions,
        };
        recurrence_to_lines(&rec, zone.is_none(), zone)
    }

    #[test]
    fn deletions_are_written_as_google_spells_them() {
        assert_eq!(
            written(vec![utc(2026, 6, 1, 7, 0)], Some("Europe/Berlin")),
            [
                "RRULE:FREQ=DAILY",
                "EXDATE;TZID=Europe/Berlin:20260601T090000"
            ]
        );
        // A zone spelled another way is written as the start names it.
        assert_eq!(
            written(vec![utc(2026, 6, 1, 7, 0)], Some("europe/berlin"))[1],
            "EXDATE;TZID=europe/berlin:20260601T090000"
        );
        // A wall clock the clock change skips was read with the offset from
        // before it; it goes back as the reading after it, the same instant.
        assert_eq!(
            written(vec![utc(2026, 3, 29, 1, 30)], Some("Europe/Berlin"))[1],
            "EXDATE;TZID=Europe/Berlin:20260329T033000"
        );
        // The second pass of the hour Berlin shows twice has no wall clock of
        // its own; it goes as its instant.
        assert_eq!(
            written(
                vec![utc(2026, 10, 25, 0, 30), utc(2026, 10, 25, 1, 30)],
                Some("Europe/Berlin")
            )[1..],
            [
                "EXDATE;TZID=Europe/Berlin:20261025T023000",
                "EXDATE:20261025T013000Z"
            ]
        );
        // A series on UTC, or in a zone tzdata does not know.
        for zone in ["Etc/UTC", "Mars/Olympus"] {
            assert_eq!(
                written(vec![utc(2026, 6, 1, 7, 0)], Some(zone))[1],
                "EXDATE:20260601T070000Z",
                "{zone}"
            );
        }
        // A series of days: the day, the only form Google's documentation
        // allows there; before, a date-time it forbids.
        let day = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        assert_eq!(
            written(vec![local_midnight(day)], None)[1],
            "EXDATE;VALUE=DATE:20261230"
        );
    }

    /// What is written is read back as the same deletions.
    #[test]
    fn written_deletions_read_back_as_themselves() {
        let timed = vec![utc(2026, 6, 1, 7, 0), utc(2026, 10, 25, 1, 30)];
        let lines = written(timed.clone(), Some("Europe/Berlin"));
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        assert_eq!(deletions(&master_with(&refs, Some("Europe/Berlin"))), timed);
        let days = vec![local_midnight(NaiveDate::from_ymd_opt(2026, 6, 1).unwrap())];
        let lines = written(days.clone(), None);
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        assert_eq!(deletions(&master_with(&refs, None)), days);
    }

    /// An edit that kept the start, the end, the kind of day and the repeat
    /// leaves them to Google, together: a PATCH replaces the whole array,
    /// Google's copy may hold lines Aperio does not read, and a kept start may
    /// be stale, which must not be paired with Google's lines. One that
    /// changed any of them writes all of them.
    #[test]
    fn a_kept_repeat_stays_out_of_the_patch() {
        let mut ev = master_with(
            &[
                "RRULE:FREQ=WEEKLY",
                "EXDATE;TZID=Europe/Berlin:20260601T090000",
            ],
            Some("Europe/Berlin"),
        );
        ev.title = "Renamed".into();
        ev.keep_fields = vec![
            EventField::Description,
            EventField::Start,
            EventField::End,
            EventField::AllDay,
            EventField::Recurrence,
            EventField::Zone,
            EventField::EndZone,
        ];
        let json = serde_json::to_value(event_to_body(&ev)).unwrap();
        for left_alone in ["recurrence", "start", "end"] {
            assert!(json.get(left_alone).is_none(), "{left_alone}: {json}");
        }
        assert_eq!(json["summary"], "Renamed");
        for moved in [
            EventField::Start,
            EventField::End,
            EventField::AllDay,
            EventField::Recurrence,
            EventField::Zone,
            EventField::EndZone,
        ] {
            let mut edit = ev.clone();
            edit.keep_fields.retain(|field| *field != moved);
            let json = serde_json::to_value(event_to_body(&edit)).unwrap();
            assert_eq!(json["start"]["timeZone"], "Europe/Berlin", "{moved:?}");
            assert!(json["end"]["dateTime"].is_string(), "{moved:?}");
            assert_eq!(
                json["recurrence"],
                serde_json::json!([
                    "RRULE:FREQ=WEEKLY",
                    "EXDATE;TZID=Europe/Berlin:20260601T090000"
                ]),
                "{moved:?}"
            );
        }
    }

    // ── Every event's zones (DESIGN-event-time-zone.md, step 3c) ───────────

    fn read_entry(raw: &str) -> Event {
        let entry: EventEntry = serde_json::from_str(raw).unwrap();
        map_event(entry, "primary").unwrap().unwrap()
    }

    /// A single at 08:00 to 09:00 UTC whose start and end carry `start` and
    /// `end` as their `timeZone` (left out where `None`).
    fn single_in(start: Option<&str>, end: Option<&str>) -> Event {
        let zone = |name: Option<&str>| match name {
            Some(name) => format!(r#", "timeZone": "{name}""#),
            None => String::new(),
        };
        read_entry(&format!(
            r#"{{
                "id": "single-1",
                "summary": "Flight",
                "start": {{ "dateTime": "2026-05-25T08:00:00Z"{} }},
                "end":   {{ "dateTime": "2026-05-25T09:00:00Z"{} }}
            }}"#,
            zone(start),
            zone(end)
        ))
    }

    fn zones(ev: &Event) -> (Option<&str>, Option<&str>) {
        (ev.tzid.as_deref(), ev.end_tzid.as_deref())
    }

    /// A single event reads the zone of each of its edges (T3): before step
    /// 3c it read none, and its first save wrote `Etc/UTC` over Google's.
    #[test]
    fn a_single_reads_the_zone_of_each_edge() {
        let ev = single_in(Some("Europe/Berlin"), Some("Europe/Berlin"));
        assert_eq!(zones(&ev), (Some("Europe/Berlin"), Some("Europe/Berlin")));
        let flight = single_in(Some("Europe/Berlin"), Some("America/New_York"));
        assert_eq!(
            zones(&flight),
            (Some("Europe/Berlin"), Some("America/New_York"))
        );
    }

    /// A missing or blank end zone is the start's; an end Google gives in
    /// UTC has none of its own.
    #[test]
    fn a_missing_end_zone_is_the_starts() {
        let absent = single_in(Some("Europe/Berlin"), None);
        assert_eq!(
            zones(&absent),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );
        let blank = single_in(Some("Europe/Berlin"), Some(""));
        assert_eq!(
            zones(&blank),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );
        let utc_end = single_in(Some("Europe/Berlin"), Some("Etc/UTC"));
        assert_eq!(zones(&utc_end), (Some("Europe/Berlin"), None));
    }

    /// Every UTC name reads as no zone, on a single and on a series (T2), and
    /// a name tzdata does not know is kept as Google wrote it.
    #[test]
    fn utc_names_read_as_no_zone_on_any_event() {
        for name in ["Etc/UTC", "UTC", "GMT", "Etc/GMT", "Zulu", "utc"] {
            let single = single_in(Some(name), Some(name));
            assert_eq!(zones(&single), (None, None), "{name}");
            let series = read_entry(&format!(
                r#"{{
                    "id": "series-1",
                    "start": {{ "dateTime": "2026-05-25T08:00:00Z", "timeZone": "{name}" }},
                    "end":   {{ "dateTime": "2026-05-25T09:00:00Z", "timeZone": "{name}" }},
                    "recurrence": ["RRULE:FREQ=WEEKLY"]
                }}"#
            ));
            assert!(series.recurrence.is_some(), "{name}");
            assert_eq!(zones(&series), (None, None), "{name}");
        }
        let unknown = single_in(Some("Mars/Olympus_Mons"), Some("Mars/Olympus_Mons"));
        assert_eq!(
            zones(&unknown),
            (Some("Mars/Olympus_Mons"), Some("Mars/Olympus_Mons"))
        );
    }

    /// An all-day event has no zone (46a), even where its dates carry one,
    /// and so has one whose start is a date and whose end a time.
    #[test]
    fn an_all_day_event_reads_no_zone() {
        let dated = read_entry(
            r#"{
                "id": "all-day-1",
                "start": { "date": "2026-07-04", "timeZone": "Europe/Berlin" },
                "end":   { "date": "2026-07-05", "timeZone": "Europe/Berlin" }
            }"#,
        );
        assert!(dated.all_day);
        assert_eq!(zones(&dated), (None, None));
        let mixed = read_entry(
            r#"{
                "id": "all-day-2",
                "start": { "date": "2026-07-04" },
                "end":   { "dateTime": "2026-07-05T08:00:00Z", "timeZone": "Europe/Berlin" }
            }"#,
        );
        assert!(mixed.all_day);
        assert_eq!(zones(&mixed), (None, None));
    }

    /// A changed occurrence reads its own zones, each edge its own, as any
    /// event does (T9, step 4d), not its slot's; one changed to all day has
    /// none, nor has a cancelled one Google sends without a `start`. A row
    /// with `recurringEventId` but no `originalStartTime` is no occurrence and
    /// reads like a single.
    #[test]
    fn a_changed_occurrence_reads_its_own_zones() {
        let changed = read_entry(
            r#"{
                "id": "master-1_20260614T100000Z",
                "start": { "dateTime": "2026-06-14T14:00:00Z", "timeZone": "Asia/Tokyo" },
                "end":   { "dateTime": "2026-06-14T14:30:00Z", "timeZone": "America/New_York" },
                "recurringEventId": "master-1",
                "originalStartTime": { "dateTime": "2026-06-14T10:00:00Z", "timeZone": "Europe/Berlin" }
            }"#,
        );
        assert_eq!(changed.id, "master-1::rid::2026-06-14T10:00:00Z");
        assert_eq!(
            zones(&changed),
            (Some("Asia/Tokyo"), Some("America/New_York"))
        );
        let all_day = read_entry(
            r#"{
                "id": "master-1_20260628T100000Z",
                "start": { "date": "2026-06-28", "timeZone": "Europe/Berlin" },
                "end":   { "date": "2026-06-29", "timeZone": "Europe/Berlin" },
                "recurringEventId": "master-1",
                "originalStartTime": { "dateTime": "2026-06-28T10:00:00Z", "timeZone": "Europe/Berlin" }
            }"#,
        );
        assert!(all_day.all_day);
        assert_eq!(zones(&all_day), (None, None));
        let cancelled = read_entry(
            r#"{
                "id": "master-1_20260621T100000Z",
                "status": "cancelled",
                "recurringEventId": "master-1",
                "originalStartTime": { "dateTime": "2026-06-21T10:00:00Z", "timeZone": "Europe/Berlin" }
            }"#,
        );
        assert!(cancelled.cancelled);
        assert_eq!(zones(&cancelled), (None, None));
        let no_slot = read_entry(
            r#"{
                "id": "loose-1",
                "start": { "dateTime": "2026-06-14T14:00:00Z", "timeZone": "Europe/Berlin" },
                "end":   { "dateTime": "2026-06-14T14:30:00Z", "timeZone": "Europe/Berlin" },
                "recurringEventId": "master-1"
            }"#,
        );
        assert_eq!(no_slot.id, "loose-1");
        assert_eq!(
            zones(&no_slot),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );
    }

    fn zoned_single(start: &str, end: &str) -> Event {
        Event {
            tzid: Some(start.into()),
            end_tzid: Some(end.into()),
            ..single_in(None, None)
        }
    }

    /// A single writes each edge in its own zone (T4), the instants exact;
    /// one without zones writes `Etc/UTC` on both, as before.
    #[test]
    fn a_single_writes_each_edge_in_its_own_zone() {
        let json = serde_json::to_value(event_to_body(&zoned_single(
            "Europe/Berlin",
            "America/New_York",
        )))
        .unwrap();
        assert_eq!(json["start"]["timeZone"], "Europe/Berlin", "{json}");
        assert_eq!(json["end"]["timeZone"], "America/New_York", "{json}");
        assert_eq!(json["start"]["dateTime"], "2026-05-25T08:00:00Z", "{json}");
        assert_eq!(json["end"]["dateTime"], "2026-05-25T09:00:00Z", "{json}");
        let bare = serde_json::to_value(event_to_body(&single_in(None, None))).unwrap();
        assert_eq!(bare["start"]["timeZone"], "Etc/UTC", "{bare}");
        assert_eq!(bare["end"]["timeZone"], "Etc/UTC", "{bare}");
    }

    fn new_single(start: Option<&str>, end: Option<&str>) -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Flight".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 25, 8, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 25, 9, 0, 0).unwrap(),
            all_day: false,
            recurrence: None,
            tzid: start.map(str::to_string),
            end_tzid: end.map(str::to_string),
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
        }
    }

    #[test]
    fn a_new_single_writes_each_edge_in_its_own_zone() {
        let json = serde_json::to_value(new_event_to_body(&new_single(
            Some("Europe/Berlin"),
            Some("America/New_York"),
        )))
        .unwrap();
        assert_eq!(json["start"]["timeZone"], "Europe/Berlin", "{json}");
        assert_eq!(json["end"]["timeZone"], "America/New_York", "{json}");
        let bare = serde_json::to_value(new_event_to_body(&new_single(None, None))).unwrap();
        assert_eq!(bare["start"]["timeZone"], "Etc/UTC", "{bare}");
        assert_eq!(bare["end"]["timeZone"], "Etc/UTC", "{bare}");
    }

    /// A series' repeat runs on its start's zone: the deletion lines name it,
    /// and an end in another zone goes out in that one.
    #[test]
    fn the_repeat_lines_stay_on_the_starts_zone() {
        let series = Event {
            start: Utc.with_ymd_and_hms(2026, 5, 25, 7, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 25, 9, 0, 0).unwrap(),
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: vec![Utc.with_ymd_and_hms(2026, 6, 1, 7, 0, 0).unwrap()],
            }),
            ..zoned_single("Europe/Berlin", "Europe/London")
        };
        let json = serde_json::to_value(event_to_body(&series)).unwrap();
        assert_eq!(json["start"]["timeZone"], "Europe/Berlin", "{json}");
        assert_eq!(json["end"]["timeZone"], "Europe/London", "{json}");
        assert_eq!(
            json["recurrence"],
            serde_json::json!([
                "RRULE:FREQ=WEEKLY",
                "EXDATE;TZID=Europe/Berlin:20260601T090000"
            ]),
            "{json}"
        );

        // A create the same.
        let new = NewEvent {
            start: series.start,
            end: series.end,
            recurrence: series.recurrence.clone(),
            ..new_single(Some("Europe/Berlin"), Some("Europe/London"))
        };
        let json = serde_json::to_value(new_event_to_body(&new)).unwrap();
        assert_eq!(json["start"]["timeZone"], "Europe/Berlin", "{json}");
        assert_eq!(json["end"]["timeZone"], "Europe/London", "{json}");
        assert_eq!(
            json["recurrence"][1], "EXDATE;TZID=Europe/Berlin:20260601T090000",
            "{json}"
        );
    }

    /// A changed occurrence is written in its row's zones, each edge its own,
    /// the instants exact (T9, step 4d); one whose row has none writes
    /// `Etc/UTC` on both, as before.
    #[test]
    fn an_occurrence_is_written_in_its_own_zones() {
        let occurrence = Event {
            id: "master-1::rid::2026-06-01T18:00:00Z".into(),
            ..zoned_single("Asia/Tokyo", "America/New_York")
        };
        let json = serde_json::to_value(event_to_body(&occurrence)).unwrap();
        assert_eq!(json["start"]["timeZone"], "Asia/Tokyo", "{json}");
        assert_eq!(json["end"]["timeZone"], "America/New_York", "{json}");
        assert_eq!(json["start"]["dateTime"], "2026-05-25T08:00:00Z", "{json}");
        assert_eq!(json["end"]["dateTime"], "2026-05-25T09:00:00Z", "{json}");
        assert!(json.get("recurrence").is_none(), "{json}");
        let bare = Event {
            id: occurrence.id.clone(),
            ..single_in(None, None)
        };
        let json = serde_json::to_value(event_to_body(&bare)).unwrap();
        assert_eq!(json["start"]["timeZone"], "Etc/UTC", "{json}");
        assert_eq!(json["end"]["timeZone"], "Etc/UTC", "{json}");
    }

    /// A single whose edit kept the slot and its zones leaves start and end
    /// out of the PATCH; a change of either zone writes both edges in theirs.
    #[test]
    fn a_singles_kept_slot_stays_out_and_a_zone_change_writes_both_edges() {
        let mut ev = zoned_single("Europe/Berlin", "America/New_York");
        ev.keep_fields = vec![
            EventField::Start,
            EventField::End,
            EventField::AllDay,
            EventField::Recurrence,
            EventField::Zone,
            EventField::EndZone,
        ];
        let json = serde_json::to_value(event_to_body(&ev)).unwrap();
        assert!(
            json.get("start").is_none() && json.get("end").is_none(),
            "{json}"
        );
        for changed in [EventField::Zone, EventField::EndZone] {
            let mut edit = ev.clone();
            edit.keep_fields.retain(|field| *field != changed);
            let json = serde_json::to_value(event_to_body(&edit)).unwrap();
            assert_eq!(json["start"]["timeZone"], "Europe/Berlin", "{changed:?}");
            assert_eq!(json["end"]["timeZone"], "America/New_York", "{changed:?}");
        }
    }

    /// A series made single keeps its zones (decision F2): the PATCH takes
    /// the repeat away and writes start and end in them.
    #[test]
    fn a_series_made_single_keeps_its_zones() {
        let ev = Event {
            clear_recurrence: true,
            ..zoned_single("Europe/Berlin", "Europe/Berlin")
        };
        let json = serde_json::to_value(event_to_body(&ev)).unwrap();
        // `null` itself, Google's delete value: a missing key keeps the repeat.
        assert_eq!(
            json.get("recurrence"),
            Some(&serde_json::Value::Null),
            "{json}"
        );
        assert_eq!(json["start"]["timeZone"], "Europe/Berlin", "{json}");
        assert_eq!(json["end"]["timeZone"], "Europe/Berlin", "{json}");
    }

    /// A create hands Google a name as tzdata spells it; a single's zone
    /// tzdata does not know falls away and the edge goes out in `Etc/UTC`
    /// (decision F3), where a series keeps it as before. An update writes the
    /// names Google gave.
    #[test]
    fn a_create_drops_a_zone_google_cannot_store() {
        let json = serde_json::to_value(new_event_to_body(&new_single(
            Some("Customized Time Zone"),
            Some("Europe/Berlin"),
        )))
        .unwrap();
        assert_eq!(json["start"]["timeZone"], "Etc/UTC", "{json}");
        assert_eq!(json["end"]["timeZone"], "Europe/Berlin", "{json}");
        let lower = serde_json::to_value(new_event_to_body(&new_single(
            Some("europe/berlin"),
            Some("us/eastern"),
        )))
        .unwrap();
        assert_eq!(lower["start"]["timeZone"], "Europe/Berlin", "{lower}");
        assert_eq!(lower["end"]["timeZone"], "US/Eastern", "{lower}");
        let series = NewEvent {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: vec![],
            }),
            ..new_single(Some("Customized Time Zone"), Some("Customized Time Zone"))
        };
        let json = serde_json::to_value(new_event_to_body(&series)).unwrap();
        assert_eq!(json["start"]["timeZone"], "Customized Time Zone", "{json}");
        assert_eq!(json["end"]["timeZone"], "Customized Time Zone", "{json}");
        // A series' end in a zone tzdata does not know goes out on its start's
        // zone, as before each edge had its own: sent as it is, Google would
        // refuse the whole create (review round 1).
        let end_unknown = NewEvent {
            recurrence: series.recurrence.clone(),
            ..new_single(Some("Europe/Berlin"), Some("Customized Time Zone"))
        };
        let json = serde_json::to_value(new_event_to_body(&end_unknown)).unwrap();
        assert_eq!(json["start"]["timeZone"], "Europe/Berlin", "{json}");
        assert_eq!(json["end"]["timeZone"], "Europe/Berlin", "{json}");
        let as_read = serde_json::to_value(event_to_body(&zoned_single(
            "europe/berlin",
            "europe/berlin",
        )))
        .unwrap();
        assert_eq!(as_read["start"]["timeZone"], "europe/berlin", "{as_read}");
    }
}
