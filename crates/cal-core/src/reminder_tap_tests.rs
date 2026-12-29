use serde_json::json;

use super::*;
use crate::override_id;

/// A Monday, 9:00 in UTC, as every date here.
fn at(day: u32) -> DateTime<Utc> {
    format!("2026-11-{day:02}T09:00:00Z").parse().unwrap()
}

fn utc() -> Zone {
    crate::device_zone(None)
}

/// "Standup" on Mondays from the second on, not on the 23rd; `change` changes it.
fn standup(change: impl FnOnce(&mut Value)) -> Event {
    let mut event = json!({
        "id": "series-1",
        "calendar_id": "work",
        "title": "Standup",
        "start": at(2),
        "end": at(2) + chrono::Duration::minutes(15),
        "all_day": false,
        "recurrence": { "rrule": "FREQ=WEEKLY;UNTIL=20261201T000000Z", "exceptions": [at(23)] },
        "reminders": [],
        "attendees": [],
        "etag": null,
        "created_at": at(1),
        "updated_at": at(1),
    });
    change(&mut event);
    serde_json::from_value(event).unwrap()
}

fn calendar(change: impl FnOnce(&mut Value)) -> Calendar {
    let mut calendar = json!({ "id": "work", "name": "Work", "read_only": false });
    change(&mut calendar);
    serde_json::from_value(calendar).unwrap()
}

/// Occurrence, shown occurrence and scope of an opening.
type How = (
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
    Option<EditScope>,
);

fn how(event: Event, start: DateTime<Utc>, calendar: &Calendar) -> Option<How> {
    let id = event.id.clone();
    let opening = event_opening(event, start, Some(calendar), utc())?;
    assert_eq!(opening.event.id, id);
    Some((opening.occurrence, opening.shown_occurrence, opening.scope))
}

#[test]
fn an_own_series_opens_that_occurrence_and_leaves_the_scope_open() {
    let own = calendar(|_| ());
    let that = Some((Some(at(16)), None, None));
    assert_eq!(how(standup(|_| ()), at(16), &own), that);
}

/// Opened and saved, it would come back.
#[test]
fn a_date_the_series_does_not_have_any_more_opens_nothing() {
    let own = calendar(|_| ());
    let december: DateTime<Utc> = "2026-12-07T09:00:00Z".parse().unwrap();
    for gone in [at(23), at(17), december] {
        assert_eq!(how(standup(|_| ()), gone, &own), None, "{gone}");
    }
}

#[test]
fn a_changed_occurrence_and_a_single_event_open_by_themselves() {
    let own = calendar(|_| ());
    let changed = standup(|it| {
        it["id"] = json!(override_id("series-1", at(16)));
        it["recurrence"] = Value::Null;
    });
    // It was moved: the reminder names where it stands now, its id what it stands in for.
    let itself = Some((Some(at(16)), None, Some(EditScope::Occurrence)));
    assert_eq!(how(changed, at(18), &own), itself);
    let single = standup(|it| it["recurrence"] = Value::Null);
    assert_eq!(how(single, at(2), &own), Some((None, None, None)));
}

#[test]
fn what_is_only_read_opens_as_the_series_and_shows_the_date() {
    let shown = Some((None, Some(at(16)), Some(EditScope::Series)));
    let foreign = || standup(|it| it["organized_elsewhere"] = json!(true));
    let replies_only = calendar(|it| it["invitations_reply_only"] = json!(true));
    assert_eq!(how(foreign(), at(16), &replies_only), shown);
    let feed = calendar(|it| it["read_only"] = json!(true));
    assert_eq!(how(standup(|_| ()), at(16), &feed), shown);
    // Where a foreign meeting can be changed, it opens as an own one.
    let own = calendar(|_| ());
    let that = Some((Some(at(16)), None, None));
    assert_eq!(how(foreign(), at(16), &own), that);
}

#[test]
fn a_notification_carries_the_tap_and_gives_it_back() {
    let taps = [
        Tap::Event {
            event_id: "https://dav.example/a.ics|uid::rid::2026-11-16T09:00:00Z".into(),
            calendar_id: "work".into(),
            start: at(16),
        },
        Tap::Task {
            task_id: "t-1".into(),
            list_id: "inbox".into(),
        },
        Tap::DayStart,
        Tap::PendingChanges,
    ];
    for tap in taps {
        let carried = serde_json::to_value(&tap).unwrap();
        let texts = carried.as_object().unwrap();
        assert!(texts.values().all(Value::is_string), "{carried}");
        assert_eq!(Tap::read(Carried(carried)), Some(tap));
    }
    let others = [
        Value::Null,
        json!("x"),
        json!({ "itemId": "ev-1", "itemKind": "event" }),
        json!({ "kind": "event", "event_id": "ev-1", "calendar_id": "work", "start": "soon" }),
    ];
    for other in others {
        assert_eq!(Tap::read(Carried(other.clone())), None, "{other}");
    }
}

/// As Swift and Kotlin write it: everything but letters and digits in percent.
#[test]
fn the_address_of_a_live_activity_is_a_tap() {
    let address = "aperio://event?event_id=a%26b%3D1%2B2&calendar_id=caf%C3%A9%201\
                   &start=2026%2D11%2D16T10%3A00%3A00%2B01%3A00";
    let tap = Tap::Event {
        event_id: "a&b=1+2".into(),
        calendar_id: "café 1".into(),
        start: at(16),
    };
    assert_eq!(Tap::of_address(address), Some(tap));
    for other in [
        "file:///tmp/invite.ics",
        "aperio://other?event_id=1&calendar_id=2&start=2026-11-16T09:00:00Z",
        "https://event?event_id=1&calendar_id=2&start=2026-11-16T09:00:00Z",
        "aperio://event?event_id=1",
        "no address",
    ] {
        assert_eq!(Tap::of_address(other), None, "{other}");
    }
}
