//! An invitation the user sends as a file from their own mail program
//! (DESIGN-invitation-file.md).
//!
//! Every calendar provider writes its invitation mails in the language of the
//! organizer's account; Toni's iCloud invited everyone in German. An
//! iCalendar invitation (`METHOD:REQUEST`, RFC 5546) is language-neutral: the
//! recipient's mail program shows its own buttons to accept or decline, and
//! the covering text is the user's. iMIP (RFC 6047) carries it as an
//! attachment, which every common mail program understands.
//!
//! The file names the user as organizer, so the answers come back to them;
//! the copy the provider keeps names no organizer at all, which keeps iCloud
//! from mailing anyone itself (M1, 2026-11-28).

use cal_core::{Event, NewEvent};
use chrono::{DateTime, Datelike, TimeZone, Utc};

use crate::ical_raw::{fold, insert_after_head, line_ending, param_value};

/// What the file asks of its recipients.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvitationMethod {
    /// An invitation, or an update of one (`METHOD:REQUEST`).
    Request,
    /// A cancellation (`METHOD:CANCEL`, `STATUS:CANCELLED`): of the whole
    /// appointment, or, sent only to them, for attendees taken off it.
    Cancel,
}

/// Who sends the file, to whom, and which version of it this is.
#[derive(Debug, Clone)]
pub struct Invitation<'a> {
    pub method: InvitationMethod,
    /// The address the answers go to (E9: "Antworten an").
    pub organizer: &'a str,
    /// The organizer's name, where the user has one.
    pub organizer_name: Option<&'a str>,
    /// The attendees this file goes to, as `Name <address>` or an address.
    pub attendees: &'a [String],
    /// [`invitation_sequence`] at the moment it is made.
    pub sequence: u32,
    /// When it is made (`DTSTAMP`).
    pub stamp: DateTime<Utc>,
    /// The series' changed occurrences, as Aperio keeps them: rows whose id
    /// names the series and the slot they replace
    /// (`cal_core::split_override_id`). An invitation to the series carries
    /// each as a VEVENT of its own under the series' UID, with a
    /// RECURRENCE-ID, and a cancelled one as an EXDATE, so the guests see the
    /// series as the user does. Empty for a single appointment; not used by
    /// a cancellation, which cancels the whole.
    pub overrides: &'a [Event],
    /// Only these occurrences, without the series head: the file for the
    /// guests of single changed occurrences, or the cancellation of one
    /// occurrence (RFC 5546 §3.2.2 and §3.2.5; §4.4.2 and §4.4.3 show both).
    /// Each by the slot it stands in
    /// and the row it is written from — a changed occurrence's own row, or
    /// the series at that slot — with that row's own guests. `None` for the
    /// whole appointment, when `overrides` applies instead.
    pub only: Option<&'a [(DateTime<Utc>, Event)]>,
    /// Changed occurrences this file leaves out, by slot: the guests it goes
    /// to are not invited to them, so the series they get deletes them
    /// (EXDATE) instead of carrying their VEVENT. A guest taken off one
    /// occurrence keeps it out of their calendar this way, through every
    /// later update too (as RFC 6638 servers write each guest's copy; Toni,
    /// 2026-11-30: "Eigene Serienfassung"). Empty for everyone else.
    pub leave_out: &'a [DateTime<Utc>],
}

/// Why no file could be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvitationError {
    /// The appointment carries no iCalendar UID. Without it, a recipient's
    /// calendar could not tell a later update or cancellation from a new
    /// appointment, and an answer could not be matched to it.
    #[error("the appointment has no iCalendar UID")]
    NoUid,
    /// Nobody to send it to.
    #[error("the invitation names no attendee")]
    NoAttendees,
    /// No address for the answers.
    #[error("the invitation names no organizer address")]
    NoOrganizer,
}

/// The `SEQUENCE` of an invitation made at `now`: the minutes since
/// 2026-01-01 00:00 UTC.
///
/// A recipient's calendar takes an update only over a lower `SEQUENCE`. This
/// one grows with every later update, made on any device, without a counter
/// to store or to agree on between devices. It stays far below the 2³¹ some
/// calendars take as the largest integer (that is reached in about 4,000
/// years). Two devices whose clocks differ by a few minutes disagree only
/// about updates made within those minutes of each other.
pub fn invitation_sequence(now: DateTime<Utc>) -> u32 {
    let epoch = Utc
        .with_ymd_and_hms(2026, 1, 1, 0, 0, 0)
        .single()
        .expect("a fixed instant");
    let minutes = (now - epoch).num_minutes();
    u32::try_from(minutes.max(0)).unwrap_or(u32::MAX)
}

/// The invitation file for `event`: the appointment as Aperio writes it
/// (series, deleted occurrences, the zones of its start and end), with the
/// method, the organizer, the attendees this file goes to, its `SEQUENCE` and
/// `DTSTAMP`.
///
/// Nothing that is the user's own goes along: no reminders (the recipients
/// set their own), no colour, no sound.
pub fn invitation_file(
    event: &Event,
    invitation: &Invitation<'_>,
) -> Result<String, InvitationError> {
    let uid = event
        .ical_uid
        .as_deref()
        .map(str::trim)
        .filter(|uid| !uid.is_empty())
        .ok_or(InvitationError::NoUid)?;
    let organizer = invitation.organizer.trim();
    if organizer.is_empty() {
        return Err(InvitationError::NoOrganizer);
    }
    let attendees: Vec<&String> = invitation
        .attendees
        .iter()
        .filter(|entry| !entry.trim().is_empty())
        .collect();
    if attendees.is_empty() {
        return Err(InvitationError::NoAttendees);
    }

    // The changed occurrences: a moved or edited one goes along as its own
    // VEVENT, and its slot leaves the master's deletions (Exchange lists it
    // there to keep its own expansion from showing it twice, which would
    // delete the occurrence the VEVENT changes); a cancelled one is a
    // deletion.
    let mut changed: Vec<(DateTime<Utc>, &Event)> = Vec::new();
    let mut cancelled: Vec<DateTime<Utc>> = Vec::new();
    if let Some(only) = invitation.only {
        changed = only.iter().map(|(slot, row)| (*slot, row)).collect();
    } else if invitation.method == InvitationMethod::Request && event.recurrence.is_some() {
        for occurrence in invitation.overrides {
            let Ok(Some((_, slot))) = cal_core::split_override_id(&occurrence.id) else {
                continue;
            };
            if occurrence.cancelled || invitation.leave_out.contains(&slot) {
                cancelled.push(slot);
            } else {
                changed.push((slot, occurrence));
            }
        }
    }
    let recurrence = event.recurrence.clone().map(|mut rule| {
        rule.exceptions
            .retain(|day| !changed.iter().any(|(slot, _)| slot == day));
        for slot in &cancelled {
            if !rule.exceptions.contains(slot) {
                rule.exceptions.push(*slot);
            }
        }
        rule.exceptions.sort();
        rule
    });

    let shared = NewEvent {
        organized_elsewhere: false,
        organizer: None,
        title: event.title.clone(),
        description: event.description.clone(),
        location: event.location.clone(),
        start: event.start,
        end: event.end,
        all_day: event.all_day,
        recurrence,
        tzid: event.tzid.clone(),
        end_tzid: event.end_tzid.clone(),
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
    let ical = crate::mapping::new_event_to_ical(uid, &shared);
    let ending = line_ending(&ical);

    // The writer stamps the moment it ran; this file says when it was made,
    // and which version it is.
    let ical = without_lines(&ical, &["DTSTAMP", "SEQUENCE"], ending);
    let method = match invitation.method {
        InvitationMethod::Request => "REQUEST",
        InvitationMethod::Cancel => "CANCEL",
    };
    let mut head = String::new();
    // The version lines every VEVENT of the file shares; the people follow.
    head.push_str(&fold(
        &format!("DTSTAMP:{}", invitation.stamp.format("%Y%m%dT%H%M%SZ")),
        ending,
    ));
    head.push_str(&fold(&format!("SEQUENCE:{}", invitation.sequence), ending));
    if invitation.method == InvitationMethod::Cancel {
        head.push_str(&fold("STATUS:CANCELLED", ending));
    }
    let organizer_line = match invitation
        .organizer_name
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        Some(name) => format!("ORGANIZER;CN={}:mailto:{organizer}", param_value(name)),
        None => format!("ORGANIZER:mailto:{organizer}"),
    };
    let version = head.clone();
    let organizer_line = fold(&organizer_line, ending);
    head.push_str(&organizer_line);
    for entry in &attendees {
        head.push_str(&crate::people::attendee_line(entry, ending));
    }

    // METHOD belongs to the calendar, before its components; the rest to the
    // event, before its own lines.
    let ical = insert_after_head(&ical, &fold(&format!("METHOD:{method}"), ending));
    let ical = match ical.find("BEGIN:VEVENT") {
        Some(at) => format!("{}{}", &ical[..at], insert_after_head(&ical[at..], &head)),
        None => ical,
    };
    if changed.is_empty() {
        return Ok(ical);
    }

    // Each changed occurrence as the VEVENT that stands in for it: the same
    // UID, the same version, organizer and attendees, and a RECURRENCE-ID in
    // the form of the master's DTSTART (RFC 5545 §3.8.4.4). A slot that form
    // cannot name (a local time the clock skips or repeats) is named in UTC,
    // still the same instant.
    let master = match (ical.find("BEGIN:VEVENT"), ical.find("END:VEVENT")) {
        (Some(from), Some(to)) if from < to => ical[from..to].to_string(),
        _ => return Ok(ical),
    };
    // The file's own definitions, for a series start in a zone only they
    // define (L3).
    let zones = crate::zone_definitions::ZoneDefinitions::from_body(&ical);
    let mut blocks = String::new();
    // The VTIMEZONEs the occurrences' blocks name, for the file to define:
    // the file defines each zone once for all its blocks, so each serves the
    // years of all of them, whichever block brings it first (4c).
    let mut definitions = String::new();
    let own = event.start.year();
    let (first_year, last_year) = changed
        .iter()
        .map(|(_, occurrence)| occurrence.start.year())
        .fold((own, own), |(first, last), year| {
            (first.min(year), last.max(year))
        });
    // The series' own definitions serve those years too: a zone it names is
    // kept for an occurrence that names it as well (`with_missing_vtimezones`
    // below), as an Exchange exception names its series' zones (4e).
    // And the series' own years (L4), else a file whose blocks all start in
    // one year would build its definition for that year alone.
    let own_years = crate::mapping::series_years(event.start, event.recurrence.as_ref());
    let ical = crate::mapping::with_definitions_spanning(
        &ical,
        first_year.min(*own_years.start())..=last_year.max(*own_years.end()),
    );
    for (slot, occurrence) in changed {
        let single = NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: occurrence.title.clone(),
            description: occurrence.description.clone(),
            location: occurrence.location.clone(),
            start: occurrence.start,
            end: occurrence.end,
            all_day: occurrence.all_day,
            recurrence: None,
            // Its own zones, as the CalDAV writer's `override_to_vevent`
            // keeps them (T4, T9); their definitions join the file below.
            tzid: occurrence.tzid.clone(),
            end_tzid: occurrence.end_tzid.clone(),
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
        let written = crate::mapping::new_event_to_ical(uid, &single);
        let written = without_lines(&written, &["DTSTAMP", "SEQUENCE"], ending);
        let end_line = format!("END:VEVENT{ending}");
        let (Some(from), Some(to)) = (written.find("BEGIN:VEVENT"), written.rfind(&end_line))
        else {
            continue;
        };
        let block = &written[from..to + end_line.len()];
        definitions.push_str(&crate::mapping::definitions_spanning(
            &written,
            first_year..=last_year,
        ));
        let recurrence_id = crate::mapping::mint_recurrence_id(&master, slot, ending, &zones)
            .unwrap_or_else(|_| {
                fold(
                    &format!("RECURRENCE-ID:{}", crate::mapping::format_utc_compact(slot)),
                    ending,
                )
            });
        // Its own guests: one added to this occurrence only must be in it,
        // one taken off it must not (review round 6) — also when it has none
        // left, as a changed occurrence's row names only its own guests
        // (review round 7).
        let mut people = organizer_line.clone();
        for entry in occurrence
            .attendees
            .iter()
            .filter(|entry| cal_core::attendee::parse(entry).1.contains('@'))
        {
            people.push_str(&crate::people::attendee_line(entry, ending));
        }
        blocks.push_str(&insert_after_head(
            block,
            &format!("{recurrence_id}{version}{people}"),
        ));
    }
    // Only the occurrences named: the series head leaves. Its form named
    // their RECURRENCE-IDs above; their guests' calendars hold no series of
    // it, and the head would add every other occurrence.
    let body = if invitation.only.is_some() {
        let end_line = format!("END:VEVENT{ending}");
        match (ical.find("BEGIN:VEVENT"), ical.find(&end_line)) {
            (Some(from), Some(to)) if from < to => {
                format!("{}{}", &ical[..from], &ical[to + end_line.len()..])
            }
            _ => ical,
        }
    } else {
        ical
    };
    let end_calendar = "END:VCALENDAR";
    let body = match body.rfind(end_calendar) {
        Some(at) => format!("{}{blocks}{}", &body[..at], &body[at..]),
        None => body,
    };
    // Every TZID an occurrence names is defined in the file (RFC 5545
    // §3.6.5), once; a zone the series named already keeps its definition.
    Ok(crate::ical_raw::with_missing_vtimezones(body, &definitions))
}

/// `ical` without the lines whose property is one of `names` (each line as
/// this crate writes it: unfolded, one property per line).
fn without_lines(ical: &str, names: &[&str], ending: &str) -> String {
    ical.split(ending)
        .filter(|line| {
            let name = line.split([':', ';']).next().unwrap_or("");
            !names.iter().any(|n| name.eq_ignore_ascii_case(n))
        })
        .collect::<Vec<_>>()
        .join(ending)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(json: serde_json::Value) -> Event {
        let mut base = serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1", "calendar_id": "cal",
            "title": "Planning", "description": "Agenda attached",
            "location": "Room 1",
            "start": "2026-12-04T09:00:00Z", "end": "2026-12-04T10:00:00Z",
            "all_day": false, "recurrence": null, "color_label": "red",
            "color_hex": "#ff0000",
            "reminders": [{"kind": {"type": "relative", "minutes_before": 15}, "sound": null}],
            "sound": null, "attendees": ["Ana <ana@example.org>", "bo@example.net"],
            "created_at": "2026-11-01T00:00:00Z", "updated_at": "2026-11-01T00:00:00Z",
            "etag": null, "ical_uid": "uid-1"
        });
        for (key, value) in json.as_object().expect("an object") {
            base[key] = value.clone();
        }
        serde_json::from_value(base).expect("an event")
    }

    fn invitation(method: InvitationMethod, attendees: &[String]) -> Invitation<'_> {
        Invitation {
            method,
            organizer: "toni@example.com",
            organizer_name: Some("Toni"),
            attendees,
            sequence: 4242,
            stamp: "2026-11-28T18:00:00Z".parse().expect("an instant"),
            overrides: &[],
            only: None,
            leave_out: &[],
        }
    }

    fn unfolded(ical: &str) -> String {
        ical.replace("\r\n ", "").replace("\n ", "")
    }

    /// An invitation carries what a recipient's calendar needs to show it,
    /// answer it and match later versions to it, and nothing of the user's
    /// own.
    #[test]
    fn an_invitation_names_its_people_and_its_version() {
        let ev = event(serde_json::json!({}));
        let attendees = ev.attendees.clone();
        let file = invitation_file(&ev, &invitation(InvitationMethod::Request, &attendees))
            .expect("a file");
        let text = unfolded(&file);
        assert!(text.contains("METHOD:REQUEST"), "{text}");
        assert!(text.contains("UID:uid-1"), "{text}");
        assert!(text.contains("SEQUENCE:4242"), "{text}");
        assert!(text.contains("DTSTAMP:20261128T180000Z"), "{text}");
        assert!(
            text.contains("ORGANIZER;CN=Toni:mailto:toni@example.com"),
            "{text}"
        );
        assert!(text.contains("ATTENDEE;CN=Ana;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:ana@example.org"), "{text}");
        assert!(text.contains("ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:bo@example.net"), "{text}");
        assert!(text.contains("SUMMARY:Planning"), "{text}");
        assert!(text.contains("LOCATION:Room 1"), "{text}");
        assert_eq!(text.matches("DTSTAMP").count(), 1, "{text}");
        assert_eq!(text.matches("SEQUENCE").count(), 1, "{text}");
        // The user's own: no reminder, no colour.
        assert!(!text.contains("BEGIN:VALARM"), "{text}");
        assert!(!text.contains("COLOR"), "{text}");
        assert!(!text.contains("STATUS:CANCELLED"), "{text}");
        // METHOD before the event, the people in it.
        let method = text.find("METHOD:REQUEST").unwrap();
        let vevent = text.find("BEGIN:VEVENT").unwrap();
        let organizer = text.find("ORGANIZER").unwrap();
        assert!(method < vevent && vevent < organizer, "{text}");
    }

    /// The file reads back as one appointment with its organizer and
    /// attendees, the way the import reads it.
    #[test]
    fn an_invitation_reads_back_as_the_appointment() {
        let ev = event(serde_json::json!({}));
        let attendees = ev.attendees.clone();
        let file = invitation_file(&ev, &invitation(InvitationMethod::Request, &attendees))
            .expect("a file");
        let read = crate::mapping::read_calendar_file(&file).expect("a calendar");
        assert_eq!(read.method.as_deref(), Some("REQUEST"));
        assert_eq!(read.events.len(), 1);
        let back = &read.events[0];
        assert_eq!(back.title, "Planning");
        assert_eq!(back.start, ev.start);
        assert_eq!(back.end, ev.end);
        assert_eq!(back.ical_uid.as_deref(), Some("uid-1"));
        assert_eq!(back.attendees.len(), 2, "{:?}", back.attendees);
        assert!(back.reminders.is_empty());
    }

    /// A cancellation says so, and goes only to the attendees it names.
    #[test]
    fn a_cancellation_is_marked_and_goes_to_whom_it_names() {
        let ev = event(serde_json::json!({}));
        let removed = vec!["bo@example.net".to_string()];
        let file =
            invitation_file(&ev, &invitation(InvitationMethod::Cancel, &removed)).expect("a file");
        let text = unfolded(&file);
        assert!(text.contains("METHOD:CANCEL"), "{text}");
        assert!(text.contains("STATUS:CANCELLED"), "{text}");
        assert!(text.contains("mailto:bo@example.net"), "{text}");
        assert!(!text.contains("ana@example.org"), "{text}");
    }

    /// A series keeps its rule, its deleted occurrences and its zone.
    #[test]
    fn a_series_keeps_its_rule_deletions_and_zone() {
        let ev = event(serde_json::json!({
            "recurrence": {
                "rrule": "FREQ=WEEKLY;BYDAY=FR;COUNT=6",
                "exceptions": ["2026-12-18T09:00:00Z"]
            },
            "tzid": "Europe/Berlin",
            "end_tzid": "Europe/Berlin"
        }));
        let attendees = ev.attendees.clone();
        let file = invitation_file(&ev, &invitation(InvitationMethod::Request, &attendees))
            .expect("a file");
        let text = unfolded(&file);
        assert!(
            text.contains("RRULE:FREQ=WEEKLY;BYDAY=FR;COUNT=6"),
            "{text}"
        );
        assert!(text.contains("EXDATE"), "{text}");
        assert!(text.contains("BEGIN:VTIMEZONE"), "{text}");
        assert!(
            text.contains("DTSTART;TZID=Europe/Berlin:20261204T100000"),
            "{text}"
        );
    }

    /// A single event goes out in the zones of its start and end, each
    /// defined once (DESIGN-event-time-zone.md, T4), and reads back with
    /// them: the recipient's calendar knows the clock it was made on.
    #[test]
    fn a_single_goes_out_in_its_zones() {
        let ev = event(serde_json::json!({
            "tzid": "Europe/Berlin", "end_tzid": "Europe/Berlin"
        }));
        let attendees = ev.attendees.clone();
        let file = invitation_file(&ev, &invitation(InvitationMethod::Request, &attendees))
            .expect("a file");
        let text = unfolded(&file);
        assert!(
            text.contains("DTSTART;TZID=Europe/Berlin:20261204T100000"),
            "{text}"
        );
        assert!(
            text.contains("DTEND;TZID=Europe/Berlin:20261204T110000"),
            "{text}"
        );
        assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 1, "{text}");
        let method = text.find("METHOD:REQUEST").unwrap();
        let zone = text.find("BEGIN:VTIMEZONE").unwrap();
        let vevent = text.find("BEGIN:VEVENT").unwrap();
        assert!(method < zone && zone < vevent, "{text}");

        // A flight: two zones, two definitions.
        let flight = event(serde_json::json!({
            "end": "2026-12-04T18:00:00Z",
            "tzid": "Europe/Berlin", "end_tzid": "America/New_York"
        }));
        let file = invitation_file(&flight, &invitation(InvitationMethod::Request, &attendees))
            .expect("a file");
        let text = unfolded(&file);
        assert!(
            text.contains("DTEND;TZID=America/New_York:20261204T130000"),
            "{text}"
        );
        assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 2, "{text}");
        let read = crate::mapping::read_calendar_file(&file).expect("a calendar");
        let back = &read.events[0];
        assert_eq!((back.start, back.end), (flight.start, flight.end));
        assert_eq!(back.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(back.end_tzid.as_deref(), Some("America/New_York"));
    }

    /// A changed occurrence goes out in its own zones, each edge its own (T4,
    /// T9, 4c), and the file defines every zone it names once, before the
    /// first VEVENT, one the series names too as well as one only the
    /// occurrence names.
    #[test]
    fn a_changed_occurrence_goes_out_in_its_own_zones() {
        let ev = event(serde_json::json!({
            "recurrence": { "rrule": "FREQ=WEEKLY;BYDAY=FR;COUNT=6", "exceptions": [] },
            "tzid": "Europe/Berlin",
            "end_tzid": "America/New_York"
        }));
        let moved = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2026-12-11T09:00:00Z",
            "start": "2026-12-11T13:00:00Z", "end": "2026-12-11T14:00:00Z",
            "tzid": "Asia/Tokyo",
            "end_tzid": "America/New_York"
        }));
        let overrides = [moved];
        let attendees = ev.attendees.clone();
        let mut with = invitation(InvitationMethod::Request, &attendees);
        with.overrides = &overrides;
        let text = unfolded(&invitation_file(&ev, &with).expect("a file"));
        let at = text.find("RECURRENCE-ID").expect("a changed occurrence");
        let (series, occurrence) = text.split_at(at);
        assert!(
            series.contains("DTSTART;TZID=Europe/Berlin:20261204T100000"),
            "{text}"
        );
        assert!(
            occurrence.contains("DTSTART;TZID=Asia/Tokyo:20261211T220000"),
            "{text}"
        );
        assert!(
            occurrence.contains("DTEND;TZID=America/New_York:20261211T090000"),
            "{text}"
        );
        for zone in ["Europe/Berlin", "America/New_York", "Asia/Tokyo"] {
            assert_eq!(
                text.matches(&format!("TZID:{zone}\r\n")).count(),
                1,
                "{zone}: {text}"
            );
        }
        let first_event = text.find("BEGIN:VEVENT").unwrap();
        assert!(text.rfind("END:VTIMEZONE").unwrap() < first_event, "{text}");
    }

    /// Every zone the file names is defined once, in a definition that
    /// serves the series from its first year: a later occurrence listed first
    /// leaves no earlier one before its zone's first onset, and two
    /// occurrences in one zone bring one definition (review round 1 of 4c).
    #[test]
    fn each_zone_is_defined_once_for_the_whole_series() {
        let ev = event(serde_json::json!({
            "recurrence": { "rrule": "FREQ=YEARLY;COUNT=3", "exceptions": [] },
            "tzid": "Europe/Berlin",
            "end_tzid": "Europe/Berlin"
        }));
        let later = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2028-12-04T09:00:00Z",
            "start": "2028-12-04T13:00:00Z", "end": "2028-12-04T14:00:00Z",
            "tzid": "Asia/Tokyo",
            "end_tzid": "America/New_York"
        }));
        let first = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2026-12-04T09:00:00Z",
            "start": "2026-12-04T13:00:00Z", "end": "2026-12-04T14:00:00Z",
            "tzid": "Asia/Tokyo",
            "end_tzid": "America/New_York"
        }));
        let overrides = [later, first];
        let attendees = ev.attendees.clone();
        let mut with = invitation(InvitationMethod::Request, &attendees);
        with.overrides = &overrides;
        let text = invitation_file(&ev, &with).expect("a file");
        assert_eq!(text.matches("RECURRENCE-ID").count(), 2, "{text}");
        for zone in ["Europe/Berlin", "America/New_York", "Asia/Tokyo"] {
            assert_eq!(
                text.matches(&format!("TZID:{zone}\r\n")).count(),
                1,
                "{zone}: {text}"
            );
        }
        let new_york = crate::vtimezone::vtimezone_for("America/New_York", 2026).unwrap();
        assert!(text.contains(&new_york), "{text}");
        let first_event = text.find("BEGIN:VEVENT").unwrap();
        assert!(text.rfind("END:VTIMEZONE").unwrap() < first_event, "{text}");
    }

    /// A series without changed occurrences goes out with a definition for
    /// its later years too (L4): Vancouver stayed on -07 from the end of
    /// 2026, and a definition for 2018 alone would carry that year's rule on
    /// for good.
    #[test]
    fn a_series_alone_is_defined_for_its_later_years() {
        let ev = event(serde_json::json!({
            "start": "2018-01-08T17:00:00Z", "end": "2018-01-08T18:00:00Z",
            "recurrence": { "rrule": "FREQ=WEEKLY", "exceptions": [] },
            "tzid": "America/Vancouver",
            "end_tzid": "America/Vancouver"
        }));
        let attendees = ev.attendees.clone();
        let text = invitation_file(&ev, &invitation(InvitationMethod::Request, &attendees))
            .expect("a file");
        let spanning =
            crate::vtimezone::vtimezone_spanning("America/Vancouver", 2018, 2019).unwrap();
        assert!(text.contains(&spanning), "{text}");
        assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 1, "{text}");
    }

    /// So does one whose changed occurrences all fall in its first year: the
    /// file's blocks then span that year alone, and the series' own years
    /// keep the definition from shrinking back to it (review of L4).
    #[test]
    fn a_series_changed_only_in_its_first_year_is_defined_for_its_later_years() {
        let ev = event(serde_json::json!({
            "start": "2018-01-08T17:00:00Z", "end": "2018-01-08T18:00:00Z",
            "recurrence": { "rrule": "FREQ=WEEKLY", "exceptions": [] },
            "tzid": "America/Vancouver",
            "end_tzid": "America/Vancouver"
        }));
        let changed = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2018-01-15T17:00:00Z",
            "start": "2018-01-15T18:00:00Z", "end": "2018-01-15T19:00:00Z",
            "tzid": "America/Vancouver",
            "end_tzid": "America/Vancouver"
        }));
        let overrides = [changed];
        let attendees = ev.attendees.clone();
        let mut with = invitation(InvitationMethod::Request, &attendees);
        with.overrides = &overrides;
        let text = invitation_file(&ev, &with).expect("a file");
        let spanning =
            crate::vtimezone::vtimezone_spanning("America/Vancouver", 2018, 2019).unwrap();
        assert!(text.contains(&spanning), "{text}");
        assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 1, "{text}");
    }

    /// A zone whose rules changed over the years of the file is defined by
    /// each of its changes across them, whichever occurrence comes first:
    /// Vancouver changed its clock twice a year until 2026 and then stayed
    /// on -07 (review of 4c).
    #[test]
    fn a_zone_whose_rules_changed_is_defined_for_every_year_of_the_file() {
        let ev = event(serde_json::json!({
            "start": "2020-11-20T09:00:00Z", "end": "2020-11-20T10:00:00Z",
            "recurrence": { "rrule": "FREQ=YEARLY;COUNT=8", "exceptions": [] },
            "tzid": "Europe/Berlin",
            "end_tzid": "Europe/Berlin"
        }));
        let early = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2020-11-20T09:00:00Z",
            "start": "2020-11-20T18:00:00Z", "end": "2020-11-20T19:00:00Z",
            "tzid": "America/Vancouver",
            "end_tzid": "America/Vancouver"
        }));
        let late = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2027-11-20T09:00:00Z",
            "start": "2027-11-20T17:00:00Z", "end": "2027-11-20T18:00:00Z",
            "tzid": "America/Vancouver",
            "end_tzid": "America/Vancouver"
        }));
        let overrides = [early, late];
        let attendees = ev.attendees.clone();
        let mut with = invitation(InvitationMethod::Request, &attendees);
        with.overrides = &overrides;
        let text = invitation_file(&ev, &with).expect("a file");
        assert_eq!(
            text.matches("TZID:America/Vancouver\r\n").count(),
            1,
            "{text}"
        );
        let every_change =
            crate::vtimezone::vtimezone_spanning("America/Vancouver", 2020, 2027).unwrap();
        assert!(text.contains(&every_change), "{text}");
    }

    /// A zone the series names is defined for every year of the file too, as
    /// one only an occurrence names is: the file keeps the series' definition
    /// for an occurrence in the same zone, as an Exchange exception is, which
    /// reads its series' zones (4e). Vancouver changed its clock twice a year
    /// until 2026 and then stayed on -07. Built for 2018 alone, the series'
    /// definition takes that year's rule for every year after (the rule held
    /// for the six years it samples) and would put the 2027 occurrence an hour
    /// off.
    #[test]
    fn a_zone_the_series_names_is_defined_for_every_year_of_the_file() {
        let ev = event(serde_json::json!({
            "id": "M:ITEM|CK",
            "start": "2018-11-20T17:00:00Z", "end": "2018-11-20T18:00:00Z",
            "recurrence": { "rrule": "FREQ=YEARLY;COUNT=12", "exceptions": [] },
            "tzid": "America/Vancouver",
            "end_tzid": "America/Vancouver"
        }));
        let later = event(serde_json::json!({
            "id": "M:ITEM|CK::rid::2027-11-20T16:00:00Z",
            "start": "2027-11-20T18:00:00Z", "end": "2027-11-20T19:00:00Z",
            "tzid": "America/Vancouver",
            "end_tzid": "America/Vancouver"
        }));
        let overrides = [later];
        let attendees = ev.attendees.clone();
        let mut with = invitation(InvitationMethod::Request, &attendees);
        with.overrides = &overrides;
        let text = invitation_file(&ev, &with).expect("a file");
        assert_eq!(
            text.matches("TZID:America/Vancouver\r\n").count(),
            1,
            "{text}"
        );
        let every_change =
            crate::vtimezone::vtimezone_spanning("America/Vancouver", 2018, 2027).unwrap();
        assert_ne!(
            every_change,
            crate::vtimezone::vtimezone_for("America/Vancouver", 2018).unwrap(),
            "the series' own year alone would define another clock"
        );
        assert!(text.contains(&every_change), "{text}");
        let text = unfolded(&text);
        let at = text.find("RECURRENCE-ID").expect("a changed occurrence");
        assert!(
            text[at..].contains("DTSTART;TZID=America/Vancouver:20271120T110000"),
            "{text}"
        );
    }

    /// A series' changed occurrences go along: a moved one as its own VEVENT
    /// with a RECURRENCE-ID in the master's form, its slot no deletion, and a
    /// cancelled one as a deletion (review round 1, finding 9).
    #[test]
    fn a_series_carries_its_changed_occurrences() {
        let ev = event(serde_json::json!({
            "recurrence": {
                "rrule": "FREQ=WEEKLY;BYDAY=FR;COUNT=6",
                // Exchange lists a moved occurrence's slot among them.
                "exceptions": ["2026-12-11T09:00:00Z"]
            },
            "tzid": "Europe/Berlin",
            "end_tzid": "Europe/Berlin"
        }));
        let moved = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2026-12-11T09:00:00Z",
            "title": "Planning, later",
            "start": "2026-12-11T13:00:00Z", "end": "2026-12-11T14:00:00Z"
        }));
        let dropped = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2026-12-18T09:00:00Z",
            "start": "2026-12-18T09:00:00Z", "end": "2026-12-18T10:00:00Z",
            "cancelled": true
        }));
        let overrides = [moved, dropped];
        let attendees = ev.attendees.clone();
        let mut with = invitation(InvitationMethod::Request, &attendees);
        with.overrides = &overrides;
        let file = invitation_file(&ev, &with).expect("a file");
        let text = unfolded(&file);
        assert_eq!(text.matches("BEGIN:VEVENT").count(), 2, "{text}");
        assert!(
            text.contains("RECURRENCE-ID;TZID=Europe/Berlin:20261211T100000"),
            "{text}"
        );
        // A comma in a text value is escaped (RFC 5545 §3.3.11).
        assert!(text.contains("SUMMARY:Planning\\, later"), "{text}");
        assert!(text.contains("DTSTART:20261211T130000Z"), "{text}");
        // The moved slot is no deletion; the cancelled one is.
        let exdates: Vec<&str> = text.lines().filter(|l| l.starts_with("EXDATE")).collect();
        assert!(
            exdates.iter().any(|l| l.contains("20261218T090000Z")),
            "{exdates:?}"
        );
        assert!(
            !exdates.iter().any(|l| l.contains("20261211")),
            "{exdates:?}"
        );
        // Both VEVENTs name the same version and people.
        assert_eq!(text.matches("SEQUENCE:4242").count(), 2, "{text}");
        assert_eq!(text.matches("UID:uid-1").count(), 2, "{text}");
        assert_eq!(text.matches("ORGANIZER;CN=Toni").count(), 2, "{text}");
        assert_eq!(text.matches("mailto:bo@example.net").count(), 2, "{text}");
        // And it reads back as the series with its changed occurrence.
        let read = crate::mapping::read_calendar_file(&file).expect("a calendar");
        assert_eq!(read.events.len(), 2, "{:?}", read.events);

        // A cancellation cancels the whole and carries none of them.
        let mut cancel = invitation(InvitationMethod::Cancel, &attendees);
        cancel.overrides = &overrides;
        let file = invitation_file(&ev, &cancel).expect("a file");
        assert_eq!(unfolded(&file).matches("BEGIN:VEVENT").count(), 1);
    }

    /// A changed occurrence left out is a deletion, not a block: the series
    /// a guest taken off it gets keeps it out of their calendar (Toni,
    /// 2026-11-30: "Eigene Serienfassung").
    #[test]
    fn a_left_out_occurrence_is_a_deletion() {
        let ev = event(serde_json::json!({
            "recurrence": {
                "rrule": "FREQ=WEEKLY;BYDAY=FR;COUNT=6",
                "exceptions": ["2026-12-11T09:00:00Z"]
            },
            "tzid": "Europe/Berlin",
            "end_tzid": "Europe/Berlin"
        }));
        let slot: DateTime<Utc> = "2026-12-11T09:00:00Z".parse().expect("an instant");
        let moved = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2026-12-11T09:00:00Z",
            "start": "2026-12-11T13:00:00Z", "end": "2026-12-11T14:00:00Z"
        }));
        let overrides = [moved];
        let attendees = ev.attendees.clone();
        let leave_out = [slot];
        let mut with = invitation(InvitationMethod::Request, &attendees);
        with.overrides = &overrides;
        with.leave_out = &leave_out;
        let text = unfolded(&invitation_file(&ev, &with).expect("a file"));
        assert_eq!(text.matches("BEGIN:VEVENT").count(), 1, "{text}");
        assert!(!text.contains("RECURRENCE-ID"), "{text}");
        let exdates: Vec<&str> = text.lines().filter(|l| l.starts_with("EXDATE")).collect();
        assert!(
            exdates.iter().any(|l| l.contains("20261211")),
            "{exdates:?}"
        );
    }

    /// A changed occurrence with guests of its own names them, not the
    /// series': one added to it only is in it, one taken off it is not
    /// (review round 6).
    #[test]
    fn a_changed_occurrence_names_its_own_guests() {
        let ev = event(serde_json::json!({
            "recurrence": { "rrule": "FREQ=WEEKLY;COUNT=4", "exceptions": [] }
        }));
        let moved = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2026-12-11T09:00:00Z",
            "start": "2026-12-11T13:00:00Z", "end": "2026-12-11T14:00:00Z",
            "attendees": ["Ana <ana@example.org>", "carl@example.net"]
        }));
        let overrides = [moved];
        let attendees = ev.attendees.clone();
        let mut with = invitation(InvitationMethod::Request, &attendees);
        with.overrides = &overrides;
        let text = unfolded(&invitation_file(&ev, &with).expect("a file"));
        let at = text.find("RECURRENCE-ID").expect("a changed occurrence");
        let (series, occurrence) = text.split_at(at);
        assert!(series.contains("mailto:bo@example.net"), "{text}");
        assert!(!series.contains("carl@example.net"), "{text}");
        assert!(occurrence.contains("mailto:carl@example.net"), "{text}");
        assert!(occurrence.contains("mailto:ana@example.org"), "{text}");
        assert!(!occurrence.contains("bo@example.net"), "{text}");
        assert!(occurrence.contains("ORGANIZER;CN=Toni"), "{text}");
        assert!(occurrence.contains("SEQUENCE:4242"), "{text}");

        // One that lost every guest names none (review round 7).
        let alone = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2026-12-11T09:00:00Z",
            "start": "2026-12-11T13:00:00Z", "end": "2026-12-11T14:00:00Z",
            "attendees": []
        }));
        let overrides = [alone];
        let mut with = invitation(InvitationMethod::Request, &attendees);
        with.overrides = &overrides;
        let text = unfolded(&invitation_file(&ev, &with).expect("a file"));
        let at = text.find("RECURRENCE-ID").expect("a changed occurrence");
        assert!(!text[at..].contains("ATTENDEE"), "{text}");
        assert!(text[at..].contains("ORGANIZER;CN=Toni"), "{text}");
    }

    /// Only the occurrences named: for a guest of one changed occurrence, its
    /// own block with its RECURRENCE-ID and no series head — the head would
    /// put every other occurrence into their calendar (review round 7).
    #[test]
    fn a_file_for_single_occurrences_carries_no_series() {
        let ev = event(serde_json::json!({
            "recurrence": {
                "rrule": "FREQ=WEEKLY;BYDAY=FR;COUNT=6",
                "exceptions": []
            },
            "tzid": "Europe/Berlin",
            "end_tzid": "Europe/Berlin"
        }));
        let slot: DateTime<Utc> = "2026-12-11T09:00:00Z".parse().expect("an instant");
        let moved = event(serde_json::json!({
            "id": "https://dav/cal/abc.ics|uid-1::rid::2026-12-11T09:00:00Z",
            "title": "Planning, later",
            "start": "2026-12-11T13:00:00Z", "end": "2026-12-11T14:00:00Z",
            "attendees": ["Ana <ana@example.org>", "carl@example.net"]
        }));
        let only = [(slot, moved)];
        let carl = vec!["carl@example.net".to_string()];
        let mut with = invitation(InvitationMethod::Request, &carl);
        with.only = Some(&only);
        let file = invitation_file(&ev, &with).expect("a file");
        let text = unfolded(&file);
        assert_eq!(text.matches("BEGIN:VEVENT").count(), 1, "{text}");
        // No rule in the event (the zone's own rules stay).
        let vevent = &text[text.find("BEGIN:VEVENT").expect("an event")..];
        assert!(!vevent.contains("RRULE"), "{text}");
        assert!(text.contains("METHOD:REQUEST"), "{text}");
        assert!(
            text.contains("RECURRENCE-ID;TZID=Europe/Berlin:20261211T100000"),
            "{text}"
        );
        assert!(text.contains("DTSTART:20261211T130000Z"), "{text}");
        assert!(text.contains("UID:uid-1"), "{text}");
        assert!(text.contains("SEQUENCE:4242"), "{text}");
        // That occurrence's guests, all of them.
        assert!(text.contains("mailto:carl@example.net"), "{text}");
        assert!(text.contains("mailto:ana@example.org"), "{text}");
        assert!(!text.contains("bo@example.net"), "{text}");
        // The zone its times are named in stays.
        assert!(text.contains("BEGIN:VTIMEZONE"), "{text}");
    }

    /// The cancellation of one occurrence: METHOD:CANCEL, its RECURRENCE-ID,
    /// STATUS:CANCELLED, its guests; nothing of the series.
    #[test]
    fn the_cancellation_of_one_occurrence_names_only_it() {
        let ev = event(serde_json::json!({
            "recurrence": { "rrule": "FREQ=WEEKLY;COUNT=4", "exceptions": [] }
        }));
        let slot: DateTime<Utc> = "2026-12-11T09:00:00Z".parse().expect("an instant");
        // The series at that slot, as an occurrence expanded from it.
        let at_slot = event(serde_json::json!({
            "start": "2026-12-11T09:00:00Z", "end": "2026-12-11T10:00:00Z"
        }));
        let only = [(slot, at_slot)];
        let attendees = ev.attendees.clone();
        let mut cancel = invitation(InvitationMethod::Cancel, &attendees);
        cancel.only = Some(&only);
        let text = unfolded(&invitation_file(&ev, &cancel).expect("a file"));
        assert_eq!(text.matches("BEGIN:VEVENT").count(), 1, "{text}");
        assert!(text.contains("METHOD:CANCEL"), "{text}");
        assert!(text.contains("STATUS:CANCELLED"), "{text}");
        assert!(text.contains("RECURRENCE-ID:20261211T090000Z"), "{text}");
        assert!(!text.contains("RRULE"), "{text}");
        assert!(text.contains("mailto:bo@example.net"), "{text}");
        assert!(text.contains("mailto:ana@example.org"), "{text}");
    }

    /// Without a UID, an organizer or an attendee there is no file.
    #[test]
    fn no_file_without_what_a_recipient_needs() {
        let attendees = vec!["ana@example.org".to_string()];
        let no_uid = event(serde_json::json!({ "ical_uid": null }));
        assert_eq!(
            invitation_file(&no_uid, &invitation(InvitationMethod::Request, &attendees)),
            Err(InvitationError::NoUid)
        );
        let ev = event(serde_json::json!({}));
        let nobody: Vec<String> = vec!["  ".to_string()];
        assert_eq!(
            invitation_file(&ev, &invitation(InvitationMethod::Request, &nobody)),
            Err(InvitationError::NoAttendees)
        );
        let mut no_organizer = invitation(InvitationMethod::Request, &attendees);
        no_organizer.organizer = " ";
        assert_eq!(
            invitation_file(&ev, &no_organizer),
            Err(InvitationError::NoOrganizer)
        );
    }

    /// The version grows by the minute, from 2026 on, and never below zero.
    #[test]
    fn the_sequence_counts_minutes_since_2026() {
        let at = |s: &str| s.parse::<DateTime<Utc>>().expect("an instant");
        assert_eq!(invitation_sequence(at("2026-01-01T00:00:00Z")), 0);
        assert_eq!(invitation_sequence(at("2026-01-02T00:00:00Z")), 1440);
        assert_eq!(invitation_sequence(at("2025-12-31T23:00:00Z")), 0);
        assert!(
            invitation_sequence(at("2026-11-28T18:01:00Z"))
                > invitation_sequence(at("2026-11-28T18:00:00Z"))
        );
    }
}
