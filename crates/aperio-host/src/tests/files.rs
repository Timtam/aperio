//! Calendar files: opened, looked at against a calendar, and imported.

use std::sync::Arc;

use cal_core::Event;
use host_core::cache::unbounded_window;

use super::events::{an_event, in_june, serve, MovesThrough};
use super::pending::spoken;
use super::*;

fn choir() -> Value {
    appointment("chor@example.org", "Chor", "2026-06-20")
}

/// An event of a file, from eleven to twelve in Berlin.
fn appointment(uid: &str, title: &str, day: &str) -> Value {
    json!({
        "uid": uid, "title": title, "all_day": false,
        "start": format!("{day}T09:00:00Z"), "end": format!("{day}T10:00:00Z"),
    })
}

fn shopping() -> Value {
    json!([{ "kind": "task", "title": "Einkaufen" }])
}

/// Open a file called `name` that holds `parts` (`cal_core::FileImport`).
fn open(host: &Opened, dir: &tempfile::TempDir, name: &str, parts: Value) -> Value {
    let path = dir.path().join(name);
    std::fs::write(&path, parts.to_string()).unwrap();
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
    let rehearsal = appointment("probe@example.org", "Probe", "2026-06-21");
    let parts = json!({ "events": [choir(), rehearsal], "skipped": shopping() });
    let opened = open(&host, &dir, "Chor.ics", parts);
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
    let opened = open(&host, &dir, "Chor.ics", json!({ "events": [choir()] }));
    assert_eq!(opened["said"], json!([]));
    assert_eq!(opened["events"].as_array().unwrap().len(), 1);
}

#[test]
fn a_file_without_an_event_says_why() {
    let (dir, host) = open_host();
    make_calendar(&host);
    let opened = open(&host, &dir, "Liste.ics", json!({ "skipped": shopping() }));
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
    let reply = json!({
        "uid": "jf@example.org", "title": "Jour fixe", "status": "accepted",
        "name": "Lea", "address": "lea@example.org", "stamp": "2026-06-01T08:00:00Z",
    });
    let opened = open(&host, &dir, "Antwort.ics", json!({ "replies": [reply] }));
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
        "suite",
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
    let answer = json!({
        "uid": "meeting@example.org", "status": "accepted",
        "address": "ana@example.org", "stamp": "2026-06-01T08:00:00Z",
    });
    host.noticed();
    let opened = open(&host, &dir, "Antwort.ics", json!({ "replies": [answer] }));
    assert_eq!(host.noticed(), ["calendar", "changed"], "{opened}");
}
