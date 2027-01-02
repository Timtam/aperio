use chrono::Duration;
use serde_json::json;

use super::*;
use crate::{override_id, EventRecurrence};

const BERLIN: &str = "Europe/Berlin";
const NEW_YORK: &str = "America/New_York";

fn at(text: &str) -> DateTime<Utc> {
    format!("{}:00Z", text.replace(' ', "T")).parse().unwrap()
}

fn text(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%d %H:%M").to_string()
}

fn berlin() -> Zone {
    Zone::named(BERLIN).unwrap()
}

/// Half an hour from `start` on, in Berlin.
fn series(start: &str, rrule: &str) -> Event {
    let start = at(start);
    let event = json!({
        "id": "s", "calendar_id": "c", "title": "Standup", "etag": "1",
        "start": start, "end": start + Duration::minutes(30), "all_day": false,
        "tzid": BERLIN, "end_tzid": BERLIN,
        "recurrence": { "rrule": rrule, "exceptions": [] },
        "reminders": [], "attendees": [],
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
    });
    serde_json::from_value(event).unwrap()
}

/// A series of days. `start` and its end are midnights of Berlin.
fn days(start: &str, end: &str, rrule: &str) -> Event {
    Event {
        end: at(end),
        all_day: true,
        tzid: None,
        end_tzid: None,
        ..series(start, rrule)
    }
}

/// The occurrence of `series` at `slot` with another title, `later` than it was.
fn changed(series: &Event, slot: &str, later: Duration) -> Event {
    let EventTimes { start, end } = times_of_date(series, at(slot), berlin());
    Event {
        id: override_id("s", at(slot)),
        title: "Review".into(),
        start: start + later,
        end: end + later,
        recurrence: None,
        ..series.clone()
    }
}

fn whole<'a>(was: &'a Event, now: &'a Event) -> SeriesMove<'a> {
    SeriesMove {
        was,
        on_clock: was,
        minutes: None,
        now,
        cut: was.start,
        whole: true,
        ends_by_date: false,
    }
}

fn said(moved: &[MovedOccurrence]) -> Vec<String> {
    let said = |it: &MovedOccurrence| format!("{} -> {}", text(it.from), text(it.to));
    moved.iter().map(said).collect()
}

/// Where those of `was` at `slots` go as it becomes `now`.
fn goes(was: &Event, now: &Event, slots: &[&str]) -> Vec<String> {
    let rows = slots
        .iter()
        .map(|slot| changed(was, slot, Duration::hours(3)));
    let rows: Vec<_> = rows.collect();
    said(&occurrences_along(&whole(was, now), &rows, berlin()))
}

const MONDAYS: &str = "FREQ=WEEKLY;BYDAY=MO";

#[test]
fn a_changed_occurrence_goes_with_the_day_of_its_series() {
    let was = series("2026-06-01 08:00", MONDAYS);
    let now = series("2026-06-02 08:00", "FREQ=WEEKLY;BYDAY=TU");
    assert_eq!(
        goes(&was, &now, &["2026-06-15 08:00"]),
        ["2026-06-15 08:00 -> 2026-06-16 08:00"]
    );
    // The 25th of each month becomes the 2nd of the next.
    let was = series("2026-06-25 08:00", "FREQ=MONTHLY");
    let now = series("2026-07-02 08:00", "FREQ=MONTHLY");
    assert_eq!(
        goes(&was, &now, &["2026-08-25 08:00"]),
        ["2026-08-25 08:00 -> 2026-09-02 08:00"]
    );
}

#[test]
fn it_goes_with_the_time_on_the_clock_of_its_series() {
    let was = series("2026-10-05 08:00", MONDAYS);
    let now = series("2026-10-05 09:00", MONDAYS);
    // On the 25th the clocks go back.
    assert_eq!(
        goes(&was, &now, &["2026-10-19 08:00", "2026-10-26 09:00"]),
        [
            "2026-10-19 08:00 -> 2026-10-19 09:00",
            "2026-10-26 09:00 -> 2026-10-26 10:00"
        ]
    );
}

#[test]
fn a_series_of_days_takes_its_own_along() {
    let was = days("2026-06-07 22:00", "2026-06-08 22:00", MONDAYS);
    let now = days(
        "2026-06-08 22:00",
        "2026-06-09 22:00",
        "FREQ=WEEKLY;BYDAY=TU",
    );
    assert_eq!(
        goes(&was, &now, &["2026-06-14 22:00"]),
        ["2026-06-14 22:00 -> 2026-06-15 22:00"]
    );
    // And as it gets a time of day, and the other way round.
    let timed = series("2026-06-08 08:00", MONDAYS);
    assert_eq!(
        goes(&was, &timed, &["2026-06-14 22:00"]),
        ["2026-06-14 22:00 -> 2026-06-15 08:00"]
    );
    assert_eq!(
        goes(&timed, &was, &["2026-06-15 08:00"]),
        ["2026-06-15 08:00 -> 2026-06-14 22:00"]
    );
    // Its midnight is the same instant, and no longer a day.
    let midnight = series("2026-06-07 22:00", MONDAYS);
    assert_eq!(
        goes(&was, &midnight, &["2026-06-14 22:00"]),
        ["2026-06-14 22:00 -> 2026-06-14 22:00"]
    );
}

#[test]
fn one_the_new_rule_does_not_have_stays_by_itself() {
    let was = series("2026-06-01 08:00", MONDAYS);
    let now = series("2026-06-01 08:00", "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO");
    assert!(goes(&was, &now, &["2026-06-08 08:00", "2026-06-15 08:00"]).is_empty());
    let now = series("2026-06-01 09:00", "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO");
    assert_eq!(
        goes(&was, &now, &["2026-06-08 08:00", "2026-06-15 08:00"]),
        ["2026-06-15 08:00 -> 2026-06-15 09:00"]
    );
}

#[test]
fn first_to_another_zone_and_then_to_another_day() {
    let was = series("2026-06-01 08:00", MONDAYS);
    let there = |start: &str, rrule: &str| Event {
        tzid: Some(NEW_YORK.into()),
        ..series(start, rrule)
    };
    // Ten in Berlin becomes ten in New York, and that a Tuesday.
    let on_clock = there("2026-06-01 14:00", MONDAYS);
    let now = there("2026-06-02 14:00", "FREQ=WEEKLY;BYDAY=TU");
    let moved = SeriesMove {
        on_clock: &on_clock,
        minutes: Some(0),
        cut: on_clock.start,
        ..whole(&was, &now)
    };
    let rows = [changed(&was, "2026-06-15 08:00", Duration::hours(1))];
    let moved = occurrences_along(&moved, &rows, berlin());
    assert_eq!(said(&moved), ["2026-06-15 08:00 -> 2026-06-16 14:00"]);
}

#[test]
fn a_rule_nobody_can_read_takes_them_along_by_the_time_of_day() {
    let was = series("2026-06-01 08:00", "FREQ=WEEKLY;BYSETPOS=1;FOO=BAR");
    let now = Event {
        start: at("2026-06-01 09:30"),
        ..was.clone()
    };
    let along = goes(&was, &now, &["2026-06-15 08:00"]);
    assert_eq!(along, ["2026-06-15 08:00 -> 2026-06-15 09:30"]);
}

#[test]
fn one_without_a_time_of_its_own_takes_place_when_its_series_does() {
    let was = series("2026-10-05 08:00", MONDAYS);
    let now = Event {
        end: at("2026-10-06 10:00"),
        ..series("2026-10-06 09:00", "FREQ=WEEKLY;BYDAY=TU")
    };
    let (from, to) = (at("2026-10-26 09:00"), at("2026-10-27 10:00"));
    let when = |row: &Event| {
        let times = times_along(row, (&was, from), (&now, to), berlin());
        times.map(|it| (text(it.start), text(it.end)))
    };
    let renamed = changed(&was, "2026-10-26 09:00", Duration::zero());
    let along = ("2026-10-27 10:00".into(), "2026-10-27 11:00".into());
    assert_eq!(when(&renamed), Some(along));
    let later = changed(&was, "2026-10-26 09:00", Duration::minutes(5));
    assert_eq!(when(&later), None);
    let longer = Event {
        end: renamed.end + Duration::minutes(5),
        ..renamed.clone()
    };
    assert_eq!(when(&longer), None);
}

/// A series that only gets longer leaves every slot where it is.
#[test]
fn one_that_stays_is_named_where_its_end_moves() {
    let was = series("2026-06-01 08:00", MONDAYS);
    let now = Event {
        end: at("2026-06-01 09:00"),
        ..was.clone()
    };
    let rows = [
        changed(&was, "2026-06-08 08:00", Duration::zero()),
        changed(&was, "2026-06-15 08:00", Duration::hours(1)),
    ];
    let moved = occurrences_along(&whole(&was, &now), &rows, berlin());
    assert_eq!(said(&moved), ["2026-06-08 08:00 -> 2026-06-08 08:00"]);
    assert!(occurrences_along(&whole(&was, &was), &rows, berlin()).is_empty());
}

#[test]
fn a_single_event_has_none() {
    let was = series("2026-06-01 08:00", MONDAYS);
    let now = Event {
        recurrence: None::<EventRecurrence>,
        ..was.clone()
    };
    assert!(goes(&was, &now, &["2026-06-08 08:00"]).is_empty());
}
