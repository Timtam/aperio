use serde_json::{json, Value};

use super::*;
use crate::message::spoken::say;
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

/// Its occurrence on the ninth, an hour later.
fn changed() -> Event {
    standup(|event| {
        event["id"] = json!(override_id("series-1", at(9)));
        event["title"] = json!("Standup, spaet");
        event["start"] = json!(at(9) + chrono::Duration::hours(1));
        event["end"] = json!(at(9) + chrono::Duration::hours(2));
        event["recurrence"] = Value::Null;
    })
}

fn calendar(read_only: bool) -> Calendar {
    let calendar = json!({ "id": "work", "name": "Work", "read_only": read_only });
    serde_json::from_value(calendar).unwrap()
}

fn row<'a>(event: &'a Event, at: Option<DateTime<Utc>>, calendar: &'a Calendar) -> RowToOpen<'a> {
    RowToOpen {
        event,
        at,
        calendar: Some(calendar),
        device: utc(),
    }
}

type Stored = (Event, Option<DateTime<Utc>>, Option<Event>);

fn stored(on: EventFormOn) -> Stored {
    match on {
        EventFormOn::Stored {
            shown,
            slot,
            series,
            ..
        } => (shown, slot, series),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_event_and_a_series_open_as_they_are() {
    let own = calendar(false);
    let single = standup(|event| event["recurrence"] = Value::Null);
    assert_eq!(row(&single, None, &own).opens(), RowOpens::AsItIs);
    // Its reminder names when it is.
    assert_eq!(row(&single, Some(at(2)), &own).opens(), RowOpens::AsItIs);
    assert_eq!(row(&standup(|_| ()), None, &own).opens(), RowOpens::AsItIs);
}

#[test]
fn a_date_the_series_does_not_have_any_more_opens_nothing() {
    let own = calendar(false);
    for gone in [at(23), at(17), at(30) + chrono::Duration::days(7)] {
        let series = standup(|_| ());
        assert_eq!(
            row(&series, Some(gone), &own).opens(),
            RowOpens::Gone,
            "{gone}"
        );
    }
}

#[test]
fn an_occurrence_opens_at_its_time_with_its_series_beside_it() {
    let own = calendar(false);
    let series = standup(|_| ());
    let row = row(&series, Some(at(16)), &own);
    assert_eq!(row.opens(), RowOpens::Scoped { slot: at(16) });
    for scope in [EditScope::Occurrence, EditScope::ThisAndFuture] {
        assert_eq!(row.series_to_read(scope), None, "it is the row");
        let (shown, slot, beside) = stored(row.opened(scope, at(16), None, true));
        assert_eq!((shown.start, slot), (at(16), Some(at(16))));
        assert_eq!(shown.end, at(16) + chrono::Duration::minutes(15));
        assert_eq!(shown.id, series.id);
        assert_eq!(beside.as_ref(), Some(&series));
    }
}

/// The 29th of March 2026 has 23 hours in Berlin.
#[test]
fn a_day_opens_as_long_as_the_clock_has_it() {
    let own = calendar(false);
    let series = standup(|event| {
        event["all_day"] = json!(true);
        event["start"] = json!("2026-03-21T23:00:00Z");
        event["end"] = json!("2026-03-23T23:00:00Z");
        event["recurrence"] = json!({ "rrule": "FREQ=WEEKLY", "exceptions": [] });
    });
    let slot = "2026-03-28T23:00:00Z".parse().unwrap();
    let row = RowToOpen {
        device: Zone::named("Europe/Berlin").unwrap(),
        ..row(&series, Some(slot), &own)
    };
    let (shown, _, _) = stored(row.opened(EditScope::Occurrence, slot, None, true));
    assert_eq!(shown.start, slot);
    assert_eq!(shown.end.to_rfc3339(), "2026-03-30T22:00:00+00:00");
}

#[test]
fn a_whole_series_opens_with_its_own_first_times() {
    let own = calendar(false);
    let series = standup(|_| ());
    let on = row(&series, Some(at(16)), &own).opened(EditScope::Series, at(16), None, true);
    let (shown, slot, beside) = stored(on);
    assert_eq!((shown.start, slot, beside), (at(2), None, None));
}

#[test]
fn a_changed_occurrence_opens_by_itself_or_as_its_series_there() {
    let own = calendar(false);
    let (event, series) = (changed(), standup(|_| ()));
    let row = row(&event, None, &own);
    assert_eq!(row.opens(), RowOpens::Scoped { slot: at(9) });
    assert_eq!(row.series_to_read(EditScope::Occurrence), None);
    let on = row.opened(EditScope::Occurrence, at(9), None, true);
    assert_eq!(stored(on), (event.clone(), Some(at(9)), None));
    // What it was changed to is its own: saved for all that follow, it would spread.
    let to_read = row.series_to_read(EditScope::ThisAndFuture);
    assert_eq!(to_read, Some("series-1"));
    let on = row.opened(EditScope::ThisAndFuture, at(9), Some(&series), true);
    let (shown, slot, _) = stored(on);
    assert_eq!((shown.title.as_str(), shown.start), ("Standup", at(9)));
    assert_eq!(slot, Some(at(9)));
}

#[test]
fn a_day_named_hours_off_opens_where_the_series_has_it() {
    let own = calendar(false);
    let series = standup(|event| {
        event["all_day"] = json!(true);
        event["start"] = json!("2026-11-02T00:00:00Z");
        event["end"] = json!("2026-11-02T00:00:00Z");
    });
    let named = at(9) - chrono::Duration::hours(11);
    let event = standup(|event| {
        event["id"] = json!(override_id("series-1", named));
        event["all_day"] = json!(true);
        event["recurrence"] = Value::Null;
    });
    let row = row(&event, None, &own);
    let on = row.opened(EditScope::ThisAndFuture, named, Some(&series), true);
    let (shown, slot, _) = stored(on);
    assert_eq!(shown.start, at(9) - chrono::Duration::hours(9));
    assert_eq!(slot, Some(named), "the place it is written to stays");
}

#[test]
fn what_is_only_read_opens_without_a_question_and_shows_that_date() {
    let read_only = calendar(true);
    let (series, event) = (standup(|_| ()), changed());
    let occurrence = row(&series, Some(at(16)), &read_only);
    assert_eq!(occurrence.opens(), RowOpens::Read { slot: at(16) });
    assert_eq!(occurrence.read_scope(), EditScope::Series);
    let on = occurrence.opened(EditScope::Series, at(16), None, true);
    let (shown, _, beside) = stored(on);
    assert_eq!(shown.start, at(16));
    assert_eq!(beside.as_ref(), Some(&series));
    let changed = row(&event, None, &read_only);
    assert_eq!(changed.opens(), RowOpens::Read { slot: at(9) });
    assert_eq!(changed.read_scope(), EditScope::Occurrence);
}

#[test]
fn somebody_elses_meeting_is_only_read_too() {
    let theirs = calendar(false);
    let theirs = Calendar {
        invitations_reply_only: true,
        ..theirs
    };
    let series = standup(|event| event["organized_elsewhere"] = json!(true));
    let row = row(&series, Some(at(16)), &theirs);
    assert_eq!(row.opens(), RowOpens::Read { slot: at(16) });
}

#[test]
fn the_question_names_the_event() {
    let question = ask_scope("Standup");
    assert_eq!(
        say("de", &question.text),
        "„Standup\" ist Teil einer Serie. Nur diesen Termin, diesen und alle folgenden, oder die \
         ganze Serie bearbeiten?"
    );
    let ids: Vec<_> = question.choices.iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["occurrence", "this_and_future", "series"]);
    assert!(question.choices.iter().all(|one| !one.destructive));
    assert!(question.then.is_none(), "the editor comes at once");
}
