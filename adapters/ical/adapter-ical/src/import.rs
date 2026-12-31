//! An `.ics` file read for an import (DESIGN-file-import.md).
//!
//! The same reader as the feeds and CalDAV (`ical_mapping::mapping`), so a
//! file reads the way a server's copy of the same event does: zones (tzdata,
//! Windows ids, the file's own `VTIMEZONE`), all-day dates, rules and their
//! deletions, alarms, the organizer and the invitees. On top of it, what only
//! an import has to decide:
//!
//! - A changed occurrence of a series becomes an appointment of its own, and
//!   the series gets a gap where it was (Toni, 2026-10-25). It has no UID: the
//!   series' UID names the series, and a second resource under it would be
//!   read as the same appointment.
//! - A cancelled appointment (`STATUS:CANCELLED`, or a file whose `METHOD` is
//!   `CANCEL`) adds nothing and is named as left out; a cancelled occurrence
//!   is only the gap it leaves in its series — and, where the file holds no
//!   series for it (Outlook cancelling one occurrence), named as left out.
//! - An answer to an invitation (`METHOD:REPLY`) adds no appointment: each
//!   guest's answer in it is read as an [`InvitationReply`], for the host to
//!   enter at the meeting it answers (DESIGN-invitation-file.md, stage 6). A
//!   counter proposal and the other answers (`COUNTER`, `DECLINECOUNTER`,
//!   `REFRESH`) are named as left out, as is a reply that names no answer.
//! - Tasks, notes and busy times are left out, each named.

use std::collections::{HashMap, HashSet};

use cal_core::{
    AttendeeStatus, Event, FileImport, ImportedEvent, InvitationReply, SkippedKind, SkippedPart,
};
use chrono::{DateTime, Utc};
use ical_mapping::mapping::{self, EventRevision};

/// Read `content`, the bytes of a calendar file. The `Err` is a sentence for
/// a file that is no calendar at all.
pub fn import_ics(content: &[u8]) -> Result<FileImport, String> {
    let content = content.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(content);
    let text = String::from_utf8_lossy(content);
    if !text.to_ascii_uppercase().contains("BEGIN:VCALENDAR") {
        return Err("the file holds no calendar (no BEGIN:VCALENDAR)".to_string());
    }
    let file = mapping::read_calendar_file(&text)
        .map_err(|err| format!("the calendar in the file could not be read: {err}"))?;

    let mut skipped: Vec<SkippedPart> = Vec::new();
    let mut replies: Vec<InvitationReply> = Vec::new();
    let reply = file.method.as_deref() == Some("REPLY");
    let answers = matches!(
        file.method.as_deref(),
        Some("COUNTER" | "DECLINECOUNTER" | "REFRESH")
    );
    let cancels = file.method.as_deref() == Some("CANCEL");

    // The slots each series' changed occurrences stand in for, and the
    // series the file holds.
    let mut gaps: HashMap<String, Vec<DateTime<Utc>>> = HashMap::new();
    let mut series_held: HashSet<String> = HashSet::new();
    for event in &file.events {
        match cal_core::split_override_id(&event.id) {
            Ok(Some((series, slot))) => gaps.entry(series.to_string()).or_default().push(slot),
            Ok(None) => {
                series_held.insert(event.id.clone());
            }
            Err(_) => {}
        }
    }

    let mut events = Vec::new();
    // One per event, in the same order.
    let mut revisions = file.revisions.into_iter();
    for event in file.events {
        let revision = revisions.next().unwrap_or_default();
        let title = (!event.title.trim().is_empty()).then(|| event.title.clone());
        if reply {
            let read = replies_of(&event, title.clone(), revision);
            if read.is_empty() {
                skipped.push(SkippedPart {
                    kind: SkippedKind::Reply,
                    title,
                });
            }
            replies.extend(read);
            continue;
        }
        if answers {
            skipped.push(SkippedPart {
                kind: SkippedKind::Reply,
                title,
            });
            continue;
        }
        match cal_core::split_override_id(&event.id) {
            Ok(Some((series, _))) => {
                // A changed occurrence: its own appointment, unless it was
                // cancelled, which leaves only the gap — said where the file
                // holds no series to leave it in.
                if event.cancelled || cancels {
                    if !series_held.contains(series) {
                        skipped.push(SkippedPart {
                            kind: SkippedKind::Cancelled,
                            title,
                        });
                    }
                    continue;
                }
                events.push(imported(event, None));
            }
            _ => {
                if event.cancelled || cancels {
                    skipped.push(SkippedPart {
                        kind: SkippedKind::Cancelled,
                        title,
                    });
                    continue;
                }
                let uid = event.id.clone();
                let mut event = event;
                if let (Some(recurrence), Some(slots)) = (event.recurrence.as_mut(), gaps.get(&uid))
                {
                    for slot in slots {
                        if !recurrence.exceptions.contains(slot) {
                            recurrence.exceptions.push(*slot);
                        }
                    }
                    recurrence.exceptions.sort();
                }
                events.push(imported(event, Some(uid)));
            }
        }
    }

    for title in file.unreadable {
        skipped.push(SkippedPart {
            kind: SkippedKind::Unreadable,
            title,
        });
    }
    for (kind, title) in file.others {
        let kind = match kind.as_str() {
            "VTODO" => SkippedKind::Task,
            "VJOURNAL" => SkippedKind::Journal,
            "VFREEBUSY" => SkippedKind::FreeBusy,
            _ => SkippedKind::Unreadable,
        };
        skipped.push(SkippedPart { kind, title });
    }
    Ok(FileImport {
        events,
        skipped,
        replies,
    })
}

/// The answers one event of a reply file gives: each guest row with an
/// answer, for the meeting the event's UID names — or, for a changed
/// occurrence (`RECURRENCE-ID`), for that occurrence of it. A row without an
/// answer ("needs action") says nothing, and an event without a UID cannot
/// be matched to any meeting. Each answer carries the version it answers and
/// when it was written, `revision`: what orders two answers of one guest.
fn replies_of(
    event: &Event,
    title: Option<String>,
    revision: EventRevision,
) -> Vec<InvitationReply> {
    let (uid, occurrence) = match cal_core::split_override_id(&event.id) {
        Ok(Some((series, slot))) => (series.to_string(), Some(slot)),
        Ok(None) => (event.id.clone(), None),
        Err(_) => return Vec::new(),
    };
    if uid.trim().is_empty() {
        return Vec::new();
    }
    event
        .attendee_responses
        .iter()
        .filter(|row| row.status != AttendeeStatus::NeedsAction)
        .map(|row| InvitationReply {
            uid: uid.clone(),
            occurrence,
            address: row.email.clone(),
            name: row.name.clone(),
            status: row.status,
            title: title.clone(),
            sequence: revision.sequence,
            stamp: revision.stamp,
        })
        .collect()
}

/// The appointment the editor is filled with.
fn imported(event: Event, uid: Option<String>) -> ImportedEvent {
    ImportedEvent {
        uid,
        title: event.title,
        description: event.description.filter(|d| !d.trim().is_empty()),
        location: event.location.filter(|l| !l.trim().is_empty()),
        start: event.start,
        end: event.end,
        all_day: event.all_day,
        recurrence: event.recurrence,
        tzid: event.tzid,
        end_tzid: event.end_tzid,
        reminders: event.reminders,
        attendees: event.attendees,
        organizer: event.organizer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cal_core::{ReminderKind, SkippedKind};

    fn fixture(name: &str) -> FileImport {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        import_ics(&std::fs::read(&path).unwrap()).unwrap()
    }

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    /// An Outlook invitation: its Windows zone, folded lines, the organizer,
    /// the invitees with their names, the alarm.
    #[test]
    fn an_outlook_invitation_reads_whole() {
        let import = fixture("outlook-invitation.ics");
        assert!(import.skipped.is_empty(), "{:?}", import.skipped);
        let [event] = import.events.as_slice() else {
            panic!("one appointment, got {:?}", import.events)
        };
        assert_eq!(event.title, "Projektbesprechung");
        assert_eq!(event.start, at("2026-11-18T13:00:00Z"));
        assert_eq!(event.end, at("2026-11-18T14:00:00Z"));
        assert!(!event.all_day);
        // A single's zones, start and end, under their tzdata name
        // (DESIGN-event-time-zone.md, T3): the editor keeps them (F4).
        assert_eq!(event.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(event.end_tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(event.location.as_deref(), Some("Raum 3.14"));
        assert!(
            event
                .description
                .as_deref()
                .unwrap()
                .starts_with("Hallo zusammen,\n\nwir besprechen den Stand des Projekts."),
            "{:?}",
            event.description
        );
        assert_eq!(
            event.uid.as_deref(),
            Some(
                "040000008200E00074C5B7101A82E00800000000A0C4B1F2D8C5DC01000000000000000\
                 010000000F3A1B7C6D5E4F3A2B1C0D9E8F7A6B5C4"
            )
        );
        assert_eq!(
            event.organizer.as_deref(),
            Some("erika.mustermann@example.org")
        );
        assert_eq!(
            event.attendees,
            [
                "Max Mustermann <max.mustermann@example.org>",
                "Lea Beispiel <lea.beispiel@example.org>",
            ]
        );
        assert_eq!(event.reminders.len(), 1);
        assert!(
            matches!(
                event.reminders[0].kind,
                ReminderKind::Relative { minutes_before: 15 }
            ),
            "{:?}",
            event.reminders
        );
    }

    /// A Teams series: deleted Monday, a Monday moved to Tuesday and a
    /// cancelled one. The moved one is an appointment of its own without the
    /// series' UID, and the series has a gap at all three.
    #[test]
    fn a_series_keeps_its_gaps_and_its_moved_occurrence_stands_alone() {
        let import = fixture("teams-series.ics");
        assert!(import.skipped.is_empty(), "{:?}", import.skipped);
        assert_eq!(import.events.len(), 2, "{:?}", import.events);
        let series = &import.events[0];
        assert_eq!(series.uid.as_deref(), Some("teams-series-0001@example.org"));
        assert_eq!(series.start, at("2026-11-02T09:00:00Z"));
        let recurrence = series.recurrence.as_ref().unwrap();
        assert_eq!(series.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(series.end_tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(
            recurrence.exceptions,
            [
                at("2026-11-09T09:00:00Z"),
                at("2026-11-16T09:00:00Z"),
                at("2026-11-23T09:00:00Z"),
            ]
        );
        let moved = &import.events[1];
        assert_eq!(moved.title, "Jour fixe (verschoben)");
        assert_eq!(moved.uid, None);
        assert!(moved.recurrence.is_none());
        assert_eq!(moved.start, at("2026-11-17T13:30:00Z"));
        // A changed occurrence keeps the zones of its own block (T9, F4),
        // also where it is imported as an appointment of its own.
        assert_eq!(
            (moved.tzid.as_deref(), moved.end_tzid.as_deref()),
            (Some("Europe/Berlin"), Some("Europe/Berlin"))
        );
    }

    /// A Google invitation: UTC times, the organizer's own row is no invitee,
    /// an empty location is none.
    #[test]
    fn a_google_invitation_names_its_invitees_without_the_organizer() {
        let import = fixture("google-invitation.ics");
        let [event] = import.events.as_slice() else {
            panic!("one appointment, got {:?}", import.events)
        };
        assert_eq!(event.title, "Abstimmung Budget");
        assert_eq!(event.start, at("2026-11-20T09:00:00Z"));
        assert_eq!(event.organizer.as_deref(), Some("organizer@example.com"));
        assert_eq!(event.attendees, ["guest@example.com"]);
        assert_eq!(event.location, None);
        assert_eq!(
            event.description.as_deref(),
            Some("Bitte vorher die Unterlagen lesen.")
        );
    }

    /// An Apple export: an all-day stay, a zoned weekly series, and a task and
    /// a note that are left out by name.
    #[test]
    fn an_export_reads_its_appointments_and_names_what_it_leaves_out() {
        let import = fixture("apple-export.ics");
        assert_eq!(import.events.len(), 2, "{:?}", import.events);
        let stay = &import.events[0];
        assert_eq!(stay.title, "Weihnachten bei den Eltern");
        assert!(stay.all_day);
        assert_eq!((stay.end - stay.start).num_days(), 3);
        let choir = &import.events[1];
        assert_eq!(choir.start, at("2026-07-01T16:30:00Z"));
        assert_eq!(
            choir.location.as_deref(),
            Some("Gemeindehaus, Kirchstraße 1")
        );
        assert_eq!(choir.tzid.as_deref(), Some("Europe/Berlin"));
        assert_eq!(
            import.skipped,
            [
                SkippedPart {
                    kind: SkippedKind::Task,
                    title: Some("Geschenke besorgen".to_string())
                },
                SkippedPart {
                    kind: SkippedKind::Journal,
                    title: Some("Notiz zum Fest".to_string())
                },
            ]
        );
    }

    /// A cancellation and an answer add no appointment; both are named.
    #[test]
    fn a_cancellation_and_an_answer_add_nothing() {
        let cancel = fixture("cancellation.ics");
        assert!(cancel.events.is_empty());
        assert_eq!(
            cancel.skipped,
            [SkippedPart {
                kind: SkippedKind::Cancelled,
                title: Some("Abgesagt: Projektbesprechung".to_string())
            }]
        );
        // One occurrence cancelled, its series not in the file: named too.
        let occurrence = fixture("occurrence-cancellation.ics");
        assert!(occurrence.events.is_empty());
        assert_eq!(
            occurrence.skipped,
            [SkippedPart {
                kind: SkippedKind::Cancelled,
                title: Some("Abgesagt: Jour fixe".to_string())
            }]
        );
        let reply = fixture("reply.ics");
        assert!(reply.events.is_empty());
        assert!(reply.skipped.is_empty(), "{:?}", reply.skipped);
        assert_eq!(reply.replies.len(), 1, "{:?}", reply.replies);
    }

    /// A Google reply: the guest's answer to the whole meeting, the
    /// organizer's own row is no answer.
    #[test]
    fn a_reply_reads_the_guests_answer() {
        let import = fixture("reply.ics");
        assert_eq!(
            import.replies,
            [InvitationReply {
                uid: "7kukuqrfedlm2f9t0vl0ijbk9g@google.com".to_string(),
                occurrence: None,
                address: "guest@example.com".to_string(),
                name: None,
                status: AttendeeStatus::Accepted,
                title: Some("Angenommen: Abstimmung Budget".to_string()),
                // No SEQUENCE in the file: the first version.
                sequence: 0,
                stamp: Some(at("2026-10-26T08:15:00Z")),
            }]
        );
    }

    /// An Outlook reply to one occurrence of a series: the slot its
    /// `RECURRENCE-ID` names, in the zone it names, and the guest's name.
    #[test]
    fn a_reply_to_one_occurrence_names_its_slot() {
        let import = fixture("occurrence-reply.ics");
        assert!(import.events.is_empty(), "{:?}", import.events);
        assert!(import.skipped.is_empty(), "{:?}", import.skipped);
        let [answer] = import.replies.as_slice() else {
            panic!("one answer, got {:?}", import.replies)
        };
        assert_eq!(answer.uid, "jour-fixe-0001@example.org");
        assert_eq!(answer.occurrence, Some(at("2026-11-24T09:00:00Z")));
        assert_eq!(
            (answer.sequence, answer.stamp),
            (0, Some(at("2026-11-20T10:15:00Z")))
        );
        assert_eq!(answer.address, "lea.beispiel@example.org");
        assert_eq!(answer.name.as_deref(), Some("Lea Beispiel"));
        assert_eq!(answer.status, AttendeeStatus::Tentative);
    }

    /// A reply that names no answer, and a counter proposal, are left out by
    /// name: nothing in them can be entered.
    #[test]
    fn a_reply_without_an_answer_and_a_counter_are_left_out() {
        let empty = import_ics(
            b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REPLY\r\n\
            BEGIN:VEVENT\r\nUID:leer@example.org\r\nSUMMARY:Probe\r\n\
            DTSTART:20261116T090000Z\r\nDTEND:20261116T100000Z\r\n\
            ORGANIZER:mailto:organizer@example.org\r\n\
            ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:guest@example.org\r\n\
            END:VEVENT\r\nEND:VCALENDAR\r\n",
        )
        .unwrap();
        assert!(empty.replies.is_empty(), "{:?}", empty.replies);
        assert_eq!(
            empty.skipped,
            [SkippedPart {
                kind: SkippedKind::Reply,
                title: Some("Probe".to_string())
            }]
        );
        let counter = import_ics(
            b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:COUNTER\r\n\
            BEGIN:VEVENT\r\nUID:gegen@example.org\r\nSUMMARY:Probe\r\n\
            DTSTART:20261117T090000Z\r\nDTEND:20261117T100000Z\r\n\
            ORGANIZER:mailto:organizer@example.org\r\n\
            ATTENDEE;PARTSTAT=ACCEPTED:mailto:guest@example.org\r\n\
            END:VEVENT\r\nEND:VCALENDAR\r\n",
        )
        .unwrap();
        assert!(counter.replies.is_empty(), "{:?}", counter.replies);
        assert!(counter.events.is_empty(), "{:?}", counter.events);
        assert_eq!(counter.skipped[0].kind, SkippedKind::Reply);
    }

    /// A zone only the file defines, Outlook's "Customized Time Zone", comes
    /// in under the name of a zone that runs its clock (F5): Berlin's here,
    /// whatever the device's zone (F4 then keeps that name).
    #[test]
    fn a_zone_only_the_file_defines_comes_in_under_a_zone_on_its_clock() {
        let import = import_ics(
            b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
            BEGIN:VTIMEZONE\r\nTZID:Customized Time Zone\r\n\
            BEGIN:STANDARD\r\nDTSTART:16010101T030000\r\n\
            TZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\n\
            RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\r\nEND:STANDARD\r\n\
            BEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\n\
            TZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\n\
            RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\r\nEND:DAYLIGHT\r\n\
            END:VTIMEZONE\r\n\
            BEGIN:VEVENT\r\nUID:fest@example.org\r\nSUMMARY:Sommerfest\r\n\
            DTSTART;TZID=Customized Time Zone:20260701T180000\r\n\
            DTEND;TZID=Customized Time Zone:20260701T220000\r\n\
            END:VEVENT\r\nEND:VCALENDAR\r\n",
        )
        .unwrap();
        let [event] = import.events.as_slice() else {
            panic!("{:?}", import.events);
        };
        assert_eq!(
            event.start,
            "2026-07-01T16:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        let zone = event.tzid.as_deref().expect("named");
        assert_ne!(zone, "Customized Time Zone");
        assert_eq!(event.end_tzid.as_deref(), Some(zone));
        let clock = |name| cal_core::TzClock(cal_core::zone_of(name).unwrap());
        assert_eq!(
            cal_core::first_clock_difference(
                &clock(zone),
                &clock("Europe/Berlin"),
                cal_core::clock_window(event.start)
            ),
            None,
            "{zone}"
        );
    }

    #[test]
    fn a_file_without_a_calendar_says_so() {
        let err = import_ics(b"BEGIN:VCARD\r\nFN:Max\r\nEND:VCARD\r\n").unwrap_err();
        assert!(err.contains("no calendar"), "{err}");
        // A byte-order mark in front is no reason to refuse.
        let with_bom = b"\xEF\xBB\xBFBEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
            BEGIN:VEVENT\r\nUID:bom\r\nSUMMARY:Probe\r\n\
            DTSTART:20261116T090000Z\r\nDTEND:20261116T100000Z\r\n\
            END:VEVENT\r\nEND:VCALENDAR\r\n";
        assert_eq!(import_ics(with_bom).unwrap().events.len(), 1);
    }
}
