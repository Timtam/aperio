//! Calendar files: opened, looked at against a calendar, and imported.

use std::sync::Arc;

use cal_core::Event;
use host_core::cache::unbounded_window;

use super::events::{an_event, in_june, serve, MovesThrough};
use super::pending::spoken;
use super::*;

const CHOIR: &str = "BEGIN:VEVENT\r\nUID:chor@example.org\r\nDTSTAMP:20260601T080000Z\r\n\
                     DTSTART:20260620T090000Z\r\nDTEND:20260620T100000Z\r\nSUMMARY:Chor\r\n\
                     END:VEVENT\r\n";
const REHEARSAL: &str = "BEGIN:VEVENT\r\nUID:probe@example.org\r\nDTSTAMP:20260601T080000Z\r\n\
                         DTSTART:20260621T090000Z\r\nDTEND:20260621T100000Z\r\n\
                         SUMMARY:Probe\r\nEND:VEVENT\r\n";
const SHOPPING: &str = "BEGIN:VTODO\r\nUID:einkauf@example.org\r\nDTSTAMP:20260601T080000Z\r\n\
                        SUMMARY:Einkaufen\r\nEND:VTODO\r\n";

/// Open a file of these `parts`, called `name`.
fn open(host: &Opened, dir: &tempfile::TempDir, name: &str, parts: &[&str]) -> Value {
    open_as(host, dir, name, "", parts)
}

fn open_as(
    host: &Opened,
    dir: &tempfile::TempDir,
    name: &str,
    method: &str,
    parts: &[&str],
) -> Value {
    let path = dir.path().join(name);
    let head = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//DE\r\n";
    let whole = format!("{head}{method}{}END:VCALENDAR\r\n", parts.concat());
    std::fs::write(&path, whole).unwrap();
    let file = json!({ "from": { "path": path.to_string_lossy() } });
    host.ask("open_calendar_file", json!({ "file": file }))
        .unwrap()
}

/// The events `opened` holds, each as it goes into a calendar that has none of them.
fn all_of(opened: &Value) -> Vec<Value> {
    let events = opened["events"].as_array().unwrap().iter();
    events
        .map(|row| json!({ "event": row["event"], "into": "new", "held": "no" }))
        .collect()
}

fn import(host: &Opened, calendar: &str, events: &[Value]) -> Value {
    let import = json!({ "calendar_id": calendar, "events": events, "language": "de" });
    let said = json!({ "answers": {}, "go": false });
    let args = json!({ "events": import, "said": said });
    host.ask("import_events", args).unwrap()
}

#[test]
fn a_file_is_opened_and_its_events_go_into_a_calendar() {
    let (dir, host) = open_host();
    let calendar = make_calendar(&host);
    let opened = open(&host, &dir, "Chor.ics", &[CHOIR, REHEARSAL, SHOPPING]);
    assert_eq!(
        spoken(&opened["said"]),
        "In „Chor.ics“ stehen 2 Termine. Nicht übernommen: die Aufgabe „Einkaufen“."
    );
    assert_eq!(opened["in_vain"], false);
    let label = spoken(&opened["events"][0]["label"]);
    assert!(label.starts_with("Chor, 20. Juni 2026, "), "{label}");

    let done = import(&host, &calendar, &all_of(&opened));
    assert_eq!(spoken(&done["said"]), "2 Termine in „Cal“ importiert.");
    assert_eq!(done["came"], json!(["whole", "whole"]));

    // They are there now.
    let events: Vec<_> = all_of(&opened)
        .iter()
        .map(|it| it["event"].clone())
        .collect();
    let args = json!({ "calendar_id": calendar, "events": events, "language": "de" });
    let look = host.ask("look_into_calendar", args).unwrap();
    assert_eq!(look["rows"][0]["held"], "yes");
    assert_eq!(look["rows"][1]["held"], "yes");
}

#[test]
fn one_event_is_named_by_the_editor_alone() {
    let (dir, host) = open_host();
    make_calendar(&host);
    let opened = open(&host, &dir, "Chor.ics", &[CHOIR]);
    assert_eq!(opened["said"], json!([]));
    assert_eq!(opened["events"].as_array().unwrap().len(), 1);
}

#[test]
fn a_file_without_an_event_says_why() {
    let (dir, host) = open_host();
    make_calendar(&host);
    let opened = open(&host, &dir, "Liste.ics", &[SHOPPING]);
    assert_eq!(opened["in_vain"], true);
    assert_eq!(
        spoken(&opened["said"]),
        "In „Liste.ics“ steht kein Termin, der sich importieren lässt. Nicht übernommen: die \
         Aufgabe „Einkaufen“."
    );

    let read = |file: Value| {
        let opened = host.ask("open_calendar_file", json!({ "file": file }));
        let opened = opened.unwrap();
        assert_eq!(
            (&opened["in_vain"], &opened["events"]),
            (&json!(true), &json!([]))
        );
        spoken(&opened["said"])
    };
    let gone = dir.path().join("Weg.ics");
    let gone = read(json!({ "from": { "path": gone.to_string_lossy() } }));
    assert!(
        gone.starts_with("„Weg.ics“ ließ sich nicht importieren: "),
        "{gone}"
    );
    let other = read(json!({ "name": "Bild.png", "from": { "content": "" } }));
    assert!(other.contains("Dateien dieser Art"), "{other}");
    let broken = read(json!({ "name": "Kaputt.ics", "from": { "content": "%" } }));
    assert!(broken.contains("beschädigt"), "{broken}");
}

/// The answer of a guest and an event in one file: both are named.
#[test]
fn the_answers_in_a_file_are_entered_and_said() {
    let (dir, host) = open_host();
    let calendar = make_calendar(&host);
    let reply = "BEGIN:VEVENT\r\nUID:jf@example.org\r\nDTSTAMP:20260601T080000Z\r\n\
                 DTSTART:20260620T090000Z\r\nSUMMARY:Jour fixe\r\n\
                 ORGANIZER:mailto:me@example.org\r\n\
                 ATTENDEE;CN=Lea;PARTSTAT=ACCEPTED:mailto:lea@example.org\r\nEND:VEVENT\r\n";
    let opened = open_as(&host, &dir, "Antwort.ics", "METHOD:REPLY\r\n", &[reply]);
    let said = spoken(&opened["said"]);
    assert!(
        said.starts_with("Zur Antwort von Lea („Jour fixe“) steht kein Termin"),
        "{said}"
    );
    assert_eq!(opened["in_vain"], false);
    assert_eq!(in_june(&host, &calendar), json!([]));
}

/// The calendar a guest's answer was written to is read again, and its
/// reminders with it.
#[test]
fn a_guests_answer_has_the_calendar_it_was_written_to_read_again() {
    let (dir, host) = open_host();
    serve(
        &host,
        "acc-x",
        "google",
        &["cal-x"],
        Arc::new(MovesThrough::default()),
    );
    let mut meeting = an_event("ev-1", "cal-x", "2026-06-15T08:00:00Z");
    meeting["ical_uid"] = json!("meeting@example.org");
    meeting["invites_by_file"] = json!(true);
    meeting["attendees"] = json!(["Ana <ana@example.org>"]);
    let meeting: Event = serde_json::from_value(meeting).unwrap();
    host.cache
        .replace_calendar_events("acc-x", "cal-x", unbounded_window(), &[meeting])
        .unwrap();
    let answer = "BEGIN:VEVENT\r\nUID:meeting@example.org\r\nDTSTAMP:20260601T080000Z\r\n\
                  DTSTART:20260615T080000Z\r\nORGANIZER:mailto:me@example.org\r\n\
                  ATTENDEE;PARTSTAT=ACCEPTED:mailto:ana@example.org\r\nEND:VEVENT\r\n";
    host.noticed();
    let opened = open_as(&host, &dir, "Antwort.ics", "METHOD:REPLY\r\n", &[answer]);
    assert_eq!(host.noticed(), ["calendar", "changed"], "{opened}");
}
