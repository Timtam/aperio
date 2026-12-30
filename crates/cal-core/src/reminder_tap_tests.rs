use serde_json::json;

use super::*;

/// A Monday, 9:00 in UTC, as every date here.
fn at(day: u32) -> DateTime<Utc> {
    format!("2026-11-{day:02}T09:00:00Z").parse().unwrap()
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
