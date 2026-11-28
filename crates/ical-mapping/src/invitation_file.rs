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
use chrono::{DateTime, TimeZone, Utc};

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
/// (series, deleted occurrences, zone), with the method, the organizer, the
/// attendees this file goes to, its `SEQUENCE` and `DTSTAMP`.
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

    let shared = NewEvent {
        organized_elsewhere: false,
        organizer: None,
        title: event.title.clone(),
        description: event.description.clone(),
        location: event.location.clone(),
        start: event.start,
        end: event.end,
        all_day: event.all_day,
        recurrence: event.recurrence.clone(),
        color_label: None,
        color_hex: None,
        reminders: Vec::new(),
        sound: None,
        attendees: Vec::new(),
        send_invitations: false,
        uid_to_keep: None,
        keeps_invitation: false,
        invites_by_file: false,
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
    head.push_str(&fold(&organizer_line, ending));
    for entry in attendees {
        head.push_str(&crate::people::attendee_line(entry, ending));
    }

    // METHOD belongs to the calendar, before its components; the rest to the
    // event, before its own lines.
    let ical = insert_after_head(&ical, &fold(&format!("METHOD:{method}"), ending));
    Ok(match ical.find("BEGIN:VEVENT") {
        Some(at) => format!("{}{}", &ical[..at], insert_after_head(&ical[at..], &head)),
        None => ical,
    })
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
                "exceptions": ["2026-12-18T09:00:00Z"],
                "tzid": "Europe/Berlin"
            }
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
