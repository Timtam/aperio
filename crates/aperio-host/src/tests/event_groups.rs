//! Which events mean the same appointment, asked and said over the host.

use cal_core::Event;
use host_core::cache::unbounded_window;

use super::events::{an_account, an_event, create};
use super::*;

/// What a dialog about `event` asks by.
fn of(event: &Value) -> Value {
    json!({
        "calendar_id": event["calendar_id"],
        "event_id": event["id"],
        "title": event["title"],
        "start": event["start"],
    })
}

fn grouping(host: &Opened, event: &Value) -> Value {
    let asked = json!({
        "event": of(event),
        "language": "de",
        "device": "Europe/Berlin",
    });
    host.ask("grouping", asked).unwrap()
}

fn group_with(host: &Opened, event: &Value, other: &Value) -> Value {
    let asked = json!({ "event": of(event), "other": of(other) });
    host.ask("group_with", asked).unwrap()
}

fn ids(rows: &Value) -> Vec<&str> {
    let rows = rows.as_array().unwrap().iter();
    rows.map(|row| row["event_id"].as_str().unwrap()).collect()
}

/// The event "Standup" in a calendar of its own.
fn standup(host: &Opened) -> Value {
    let calendar = make_calendar(host);
    create(host, new_event(&calendar, "Standup"))
}

#[test]
fn two_events_are_grouped_and_taken_apart() {
    let (_dir, host) = open_host();
    let (first, copy) = (standup(&host), standup(&host));
    let read = grouping(&host, &first);
    assert_eq!(ids(&read["candidates"]), [id_of(&copy)]);
    assert_eq!(read["suggested"], 0);

    let done = group_with(&host, &first, &copy);
    assert_eq!(done["step"], "done");
    assert_eq!(done["said"][0]["key"], "dialogs.eventGroup.groupedAlike");
    let read = grouping(&host, &first);
    assert_eq!(ids(&read["members"]).len(), 2);
    assert_eq!(ids(&read["candidates"]), [""; 0]);

    let left = host.ask("leave_group", json!({ "event": of(&first) }));
    let key = &left.unwrap()["said"][0]["key"];
    assert_eq!(key, "dialogs.eventGroup.ungrouped");
    let read = grouping(&host, &first);
    assert_eq!(read["group_id"], Value::Null);
    assert_eq!(ids(&read["candidates"]), [id_of(&copy)]);
}

/// Only the user can say what the two groups should become.
#[test]
fn events_of_two_groups_stay_in_them() {
    let (_dir, host) = open_host();
    let events: Vec<_> = (0..4).map(|_| standup(&host)).collect();
    group_with(&host, &events[0], &events[1]);
    group_with(&host, &events[2], &events[3]);
    let refused = group_with(&host, &events[0], &events[2]);
    assert_eq!(refused["step"], "refused");
    assert_eq!(refused["why"][0]["key"], "dialogs.eventGroup.conflict");
    assert_eq!(ids(&grouping(&host, &events[0])["members"]).len(), 2);
}

/// Exchange gives an event a new id with every change, also one made elsewhere.
#[test]
fn an_event_is_found_in_its_group_under_its_new_id() {
    let (_dir, host) = open_host();
    an_account(&host, "acc-x", "mailbox");
    host.registry.note_calendar_route("cal-x", "acc-x");
    let known_as = |id: &str, title: &str| {
        let mut row = an_event(id, "cal-x", "2026-06-20T09:00:00Z");
        row["title"] = json!(title);
        let event: Event = serde_json::from_value(row.clone()).unwrap();
        host.cache
            .replace_calendar_events("acc-x", "cal-x", unbounded_window(), &[event])
            .unwrap();
        row
    };
    let opened = known_as("M:A|ck1", "Standup");
    group_with(&host, &opened, &standup(&host));

    known_as("M:A|ck2", "Planning");
    let third = standup(&host);
    // Nothing read the day since: the group still has it under the old id, and it must not
    // get in twice.
    group_with(&host, &opened, &third);
    let read = grouping(&host, &opened);
    assert_eq!(read["event_id"], "M:A|ck2");
    assert_eq!(ids(&read["members"]).len(), 3);

    host.ask("leave_group", json!({ "event": of(&opened) }))
        .unwrap();
    let read = grouping(&host, &opened);
    assert_eq!(read["group_id"], Value::Null);
}

/// The day offers two that look alike, until somebody says they are two appointments.
#[test]
fn a_declined_pair_is_not_offered_again() {
    let (_dir, host) = open_host();
    let (first, copy) = (standup(&host), standup(&host));
    let offered = || {
        let asked = json!({
            "calendar_ids": [first["calendar_id"], copy["calendar_id"]],
            "list_ids": [],
            "start": "2026-06-20T00:00:00Z",
            "end": "2026-06-21T00:00:00Z",
            "device": "Europe/Berlin",
            "language": "de",
        });
        let window = host.ask("calendar_window", asked).unwrap();
        window["days"][0]["look_alike"].clone()
    };
    assert_eq!(offered(), json!([0, 1]));
    let pair = json!({ "first": of(&first), "second": of(&copy) });
    let said = host.ask("decline_group_suggestion", pair).unwrap();
    assert_eq!(said["said"][0]["key"], "dialogs.eventGroup.declined");
    assert_eq!(offered(), Value::Null);
}
