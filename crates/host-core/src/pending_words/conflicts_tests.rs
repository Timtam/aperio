use cal_core::message::spoken::say;
use cal_core::task_priority::PriorityScale;
use cal_core::Zone;
use chrono::{DateTime, Utc};
use serde_json::json;

use super::*;
use crate::pending_words::Names;
use crate::write_fixture::Store;

fn at(instant: &str) -> DateTime<Utc> {
    instant.parse().unwrap()
}

fn words() -> PendingWords {
    PendingWords {
        device: Zone::UTC,
        now: at("2026-12-24T12:00:00Z"),
        scale: PriorityScale::Three,
        names: Names::default(),
    }
}

/// What the two devices have for `field` of the row `id`.
fn conflict(
    kind: ConflictKind,
    id: &str,
    field: &str,
    here: Value,
    there: Value,
) -> ConflictRecord {
    ConflictRecord {
        id: 1,
        detected_at: at("2026-12-24T11:00:00Z"),
        row_kind: kind,
        row_id: id.into(),
        field: field.into(),
        local_value: Some(here.to_string()),
        remote_value: Some(there.to_string()),
        remote_device_id: "laptop".into(),
        remote_timestamp: at("2026-12-24T10:30:00Z"),
        remote_moved: None,
        resolved: false,
        resolution: None,
        resolved_at: None,
    }
}

fn of_task(field: &str, here: Value, there: Value) -> ConflictRecord {
    conflict(ConflictKind::Task, "t1", field, here, there)
}

fn of_event(field: &str, here: Value, there: Value) -> ConflictRecord {
    conflict(ConflictKind::Event, "e1", field, here, there)
}

/// A store with the task "Einkaufen" and the appointment "Chor".
fn store() -> Store {
    let store = Store::new();
    let local = &store.local;
    let row = |mut fields: Value, more: Value| {
        let fields_of = fields.as_object_mut().unwrap();
        fields_of.extend(more.as_object().unwrap().clone());
        fields
    };
    let written = json!({
        "created_at": "2026-12-01T08:00:00Z", "updated_at": "2026-12-01T08:00:00Z",
        "reminders": [],
    });
    let list = json!({ "id": "l1", "name": "Privat", "read_only": false });
    let list = serde_json::from_value(list).unwrap();
    local.upsert_task_list_from_sync(&list).unwrap();
    let section = json!({ "id": "s1", "list_id": "l1", "name": "Markt", "order": 0 });
    let section = serde_json::from_value(section).unwrap();
    local.upsert_section_from_sync(&section).unwrap();
    let label = json!({ "id": "c1", "name": "Rot", "hex": "#ff0000" });
    let label = serde_json::from_value(label).unwrap();
    local.upsert_color_label_from_sync(&label).unwrap();
    for (id, title) in [("t1", "Einkaufen"), ("t2", "Fest")] {
        let task = json!({
            "id": id, "list_id": "l1", "title": title, "status": "open",
            "priority": "medium", "subtasks": [],
        });
        let task = serde_json::from_value(row(task, written.clone())).unwrap();
        local.upsert_task_from_sync(&task).unwrap();
    }
    let calendar = json!({
        "id": "cal-1", "name": "Familie", "color": null, "read_only": false,
        "default_sound": null,
    });
    let calendar = serde_json::from_value(calendar).unwrap();
    local.upsert_calendar_from_sync(&calendar).unwrap();
    let event = json!({
        "id": "e1", "calendar_id": "cal-1", "title": "Chor", "all_day": false,
        "start": "2026-12-28T18:00:00Z", "end": "2026-12-28T20:00:00Z", "attendees": [],
    });
    let event = serde_json::from_value(row(event, written)).unwrap();
    local.upsert_event_from_sync(&event).unwrap();
    store
}

fn cards(store: &Store, records: &[ConflictRecord]) -> Vec<ConflictCard> {
    words().conflicts(records, &store.local).unwrap()
}

/// The field of `record` in German: its name, and what either device has.
fn told(store: &Store, record: ConflictRecord) -> [String; 3] {
    let cards = cards(store, &[record]);
    let field = &cards[0].fields[0];
    let value = |message, side: &str| {
        let said = say("de", message);
        said.strip_prefix(side)
            .expect("it names the side")
            .to_owned()
    };
    [
        say("de", &field.name),
        value(&field.here, "Dieses Gerät: "),
        value(&field.there, "Anderes Gerät: "),
    ]
}

#[tokio::test]
async fn what_differs_of_one_item_stands_on_one_card() {
    let store = store();
    let numbered = |id, record| ConflictRecord { id, ..record };
    let cards = cards(
        &store,
        &[
            numbered(1, of_task("status", json!("open"), json!("completed"))),
            numbered(2, of_event("title", json!("Chor"), json!("Probe"))),
            numbered(3, of_task("title", json!("Einkaufen"), json!("Kaufen"))),
        ],
    );
    let on: Vec<_> = cards
        .iter()
        .map(|card| {
            let ids: Vec<_> = card.fields.iter().map(|field| field.id).collect();
            (
                card.key.as_str(),
                say("de", &card.kind),
                say("de", &card.name),
                ids,
            )
        })
        .collect();
    let card = |key, kind: &str, name: &str, ids| (key, kind.to_owned(), name.to_owned(), ids);
    assert_eq!(
        on,
        [
            card("task:t1", "Aufgabe", "Einkaufen", vec![1, 3]),
            card("event:e1", "Termin", "Chor", vec![2]),
        ]
    );
    assert_eq!(
        say("de", &cards[0].source),
        "Andere Version vom 24. Dezember 2026 um 10:30 (Gerät laptop)"
    );
}

#[tokio::test]
async fn a_task_is_told_in_the_words_of_its_editor() {
    let store = store();
    let told = |field, here, there| told(&store, of_task(field, here, there));
    let status = told("status", json!("open"), json!("completed"));
    assert_eq!(status, ["Status", "Offen", "Erledigt"]);
    let priority = told("priority", json!("low"), json!("high"));
    assert_eq!(priority, ["Priorität", "Niedrig", "Hoch"]);
    let title = told("title", json!("Einkaufen"), json!("Kaufen"));
    assert_eq!(title, ["Titel", "„Einkaufen“", "„Kaufen“"]);
    let day = told("scheduled_date", json!("2026-12-28"), json!(null));
    assert_eq!(day, ["Geplantes Datum", "28. Dezember 2026", "nichts"]);
    let time = told("scheduled_time", json!("09:30:00"), json!("10:00:00"));
    assert_eq!(time, ["Geplante Uhrzeit", "09:30", "10:00"]);
    let done = told(
        "completed_at",
        json!("2026-12-24T09:00:00Z"),
        json!("2026-12-24T09:05:00Z"),
    );
    assert_eq!(
        done,
        [
            "Erledigt am",
            "24. Dezember 2026 um 09:00",
            "24. Dezember 2026 um 09:05"
        ]
    );
    // Shown to the minute, two of the same one are told by what tells them apart.
    let [one, other] = ["2026-12-24T09:00:05Z", "2026-12-24T09:00:40Z"];
    let done = told("completed_at", json!(one), json!(other));
    assert_eq!(done, ["Erledigt am", one, other]);
    let end = json!({ "type": "never" });
    let repeat = |every: &str| json!({ "frequency": every, "interval": 1, "end": end });
    let repeats = told("recurrence", repeat("daily"), repeat("weekly"));
    assert_eq!(repeats, ["Wiederholung", "täglich", "wöchentlich"]);
}

#[tokio::test]
async fn what_a_field_names_by_its_id_is_told_by_name() {
    let store = store();
    let told = |field, here, there| told(&store, of_task(field, here, there));
    let section = told("section_id", json!("s1"), json!(null));
    assert_eq!(section, ["Abschnitt", "„Markt“", "nichts"]);
    let parent = told("parent_id", json!(null), json!("t2"));
    assert_eq!(parent, ["Übergeordnete Aufgabe", "nichts", "„Fest“"]);
    let color = told("color_label", json!("c1"), json!(null));
    assert_eq!(color, ["Farb-Label", "„Rot“", "nichts"]);
    // One of the two is not here: both as they are, so that they can be told apart.
    let list = told("list_id", json!("l1"), json!("l9"));
    assert_eq!(list, ["Liste", "l1", "l9"]);
}

#[tokio::test]
async fn an_edge_of_an_event_is_a_day_where_it_lasts_whole_days() {
    let store = store();
    let end = |here: &str, there: &str| told(&store, of_event("end", json!(here), json!(there)));
    assert_eq!(
        end("2026-12-28T20:00:00Z", "2026-12-28T21:00:00Z"),
        [
            "Ende",
            "28. Dezember 2026 um 20:00",
            "28. Dezember 2026 um 21:00"
        ]
    );
    let mut event = store.local.get_event_by_id("e1").unwrap().unwrap();
    event.all_day = true;
    event.start = at("2026-12-28T00:00:00Z");
    store.local.upsert_event_from_sync(&event).unwrap();
    assert_eq!(
        end("2026-12-29T00:00:00Z", "2026-12-30T00:00:00Z"),
        ["Ende", "28. Dezember 2026", "29. Dezember 2026"]
    );
}

#[tokio::test]
async fn a_zone_is_told_by_its_city() {
    let store = store();
    let told = |field, here, there| told(&store, of_event(field, here, there));
    let start = told("tzid", json!("Europe/Berlin"), json!("America/New_York"));
    assert_eq!(start, ["Zeitzone Beginn", "Berlin", "New York"]);
    let end = told("end_tzid", json!("Asia/Calcutta"), json!(null));
    assert_eq!(end, ["Zeitzone Ende", "Kolkata", "UTC"]);
}

/// Without words for the difference, both stand there as they are stored.
#[tokio::test]
async fn two_values_never_read_the_same() {
    let store = store();
    let repeat = |zone: &str| json!({ "rrule": "FREQ=DAILY", "exceptions": [], "tzid": zone });
    let (here, there) = (repeat("Europe/Berlin"), repeat("Asia/Tokyo"));
    let [name, on_here, on_there] =
        told(&store, of_event("recurrence", here.clone(), there.clone()));
    assert_eq!(name, "Wiederholung");
    assert_eq!([on_here, on_there], [here.to_string(), there.to_string()]);

    let unread = ConflictRecord {
        local_value: Some("no json".into()),
        remote_value: None,
        ..of_task("sound", json!(null), json!(null))
    };
    assert_eq!(told(&store, unread), ["Klang", "no json", "nichts"]);
    let unknown = told(&store, of_task("mood", json!(3), json!([1, 2])));
    assert_eq!(unknown, ["mood", "3", "[1,2]"]);
}

#[tokio::test]
async fn an_item_that_is_gone_goes_by_its_kind() {
    let store = store();
    let gone = conflict(
        ConflictKind::Task,
        "0123456789",
        "status",
        json!("open"),
        json!("completed"),
    );
    let cards = cards(&store, std::slice::from_ref(&gone));
    assert_eq!(say("de", &cards[0].name), "Aufgabe 01234567…");
    assert_eq!(told(&store, gone), ["Status", "open", "completed"]);
}

#[tokio::test]
async fn a_list_and_a_calendar_have_words_too() {
    let store = store();
    let list = |field, here, there| {
        told(
            &store,
            conflict(ConflictKind::TaskList, "l1", field, here, there),
        )
    };
    let name = list("name", json!("Privat"), json!("Daheim"));
    assert_eq!(name, ["Name", "„Privat“", "„Daheim“"]);
    let parent = list("parent_id", json!("l1"), json!(null));
    assert_eq!(parent, ["Übergeordnete Liste", "„Privat“", "nichts"]);
    let calendar = conflict(
        ConflictKind::Calendar,
        "cal-1",
        "color_label",
        json!(null),
        json!("c1"),
    );
    let on_card = cards(&store, std::slice::from_ref(&calendar));
    assert_eq!(say("de", &on_card[0].name), "Familie");
    assert_eq!(told(&store, calendar), ["Farb-Label", "nichts", "„Rot“"]);
}
