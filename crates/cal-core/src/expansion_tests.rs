use super::*;
use crate::series_fixture::GivenRow;

use serde_json::Value;

const TABLE: &str = include_str!("../tests/fixtures/eventOccurrences.json");

fn at(text: &str) -> DateTime<Utc> {
    text.parse().expect("an instant")
}

fn zone(name: &str) -> Zone {
    Zone::named(name).unwrap_or_else(|| panic!("the bundled tzdata knows {name}"))
}

/// A series that skips nothing, on UTC.
fn series<'a>(start: &str, rrule: &'a str) -> Series<'a> {
    Series {
        start: at(start),
        rrule,
        exceptions: &[],
        all_day: false,
        tzid: None,
    }
}

fn starts(series: &Series<'_>, device: Zone, from: &str, to: &str) -> Vec<String> {
    occurrences_between(series, device, at(from), at(to))
        .expect("the rule is read")
        .into_iter()
        .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true))
        .collect()
}

/// A row of the table.
fn given(event: &Value) -> GivenRow {
    let text = |key: &str| event[key].as_str().map(str::to_owned);
    let is = |key: &str| event[key].as_bool() == Some(true);
    let series = event["recurrence"].as_object().map(|repeat| GivenSeries {
        start: at(event["start"].as_str().expect("a start")),
        rrule: repeat["rrule"].as_str().expect("a rule").to_owned(),
        exceptions: serde_json::from_value(repeat["exceptions"].clone()).expect("instants"),
        all_day: is("all_day"),
        tzid: text("tzid"),
    });
    GivenRow {
        id: text("id").expect("an id"),
        start: at(event["start"].as_str().expect("a start")),
        end: at(event["end"].as_str().expect("an end")),
        cancelled: is("cancelled"),
        series,
    }
}

#[test]
fn every_row_of_the_table_holds() {
    let table: Value = serde_json::from_str(TABLE).expect("the table parses");
    let machine = table["measuredWith"]["machineZone"]
        .as_str()
        .expect("a zone");
    let cases = table["cases"].as_array().expect("cases");
    assert!(cases.len() > 90, "the table lost rows");
    for case in cases {
        let input = &case["input"];
        let given: Vec<_> = input["events"]
            .as_array()
            .expect("events")
            .iter()
            .map(given)
            .collect();
        let rows: Vec<_> = given.iter().map(GivenRow::read).collect();
        let bound = |key: &str| at(input["range"][key].as_str().expect("a bound"));
        let shown: Vec<_> = expand(
            &rows,
            zone(case["deviceZone"].as_str().unwrap_or(machine)),
            bound("start"),
            bound("end"),
        )
        .into_iter()
        .map(|it| {
            let start = it.occurrence.map_or(rows[it.row].start, |it| it.start);
            (start, it.row as u64)
        })
        .collect();
        let expected: Vec<_> = case["expect"]
            .as_array()
            .expect("occurrences")
            .iter()
            .map(|it| {
                let start = at(it["start"].as_str().expect("a start"));
                (start, it["event"].as_u64().expect("a row"))
            })
            .collect();
        assert_eq!(shown, expected, "{}", case["name"]);
    }
}

#[test]
fn an_occurrence_is_as_long_as_its_series() {
    let row = |rrule| {
        let series = Some(series("2026-03-23T08:00:00Z", rrule));
        Row {
            id: "s",
            start: at("2026-03-23T08:00:00Z"),
            end: at("2026-03-23T09:30:00Z"),
            cancelled: false,
            series,
            dates_are_rows: false,
        }
    };
    let rows = [row("FREQ=WEEKLY;COUNT=2"), row("FREQ=SOMETIMES")];
    let (from, to) = (at("2026-03-30T00:00:00Z"), at("2026-04-30T00:00:00Z"));
    let shown = expand(&rows, Zone::UTC, from, to);
    let occurrence = ShownOccurrence {
        start: at("2026-03-30T08:00:00Z"),
        end: at("2026-03-30T09:30:00Z"),
    };
    assert_eq!(
        shown,
        [
            // Its rule cannot be read: the row itself, though it lies before.
            Shown {
                row: 1,
                occurrence: None
            },
            Shown {
                row: 0,
                occurrence: Some(occurrence)
            },
        ]
    );
}

#[test]
fn what_a_rule_cannot_say_is_not_guessed() {
    let read = |rrule| {
        let series = series("2026-05-19T09:00:00Z", rrule);
        let to = at("2027-05-19T09:00:00Z");
        occurrences_between(&series, Zone::UTC, series.start, to)
    };
    for rrule in [
        "",
        "COUNT=3",
        "FREQ=FORTNIGHTLY",
        "FREQ=DAILY;FREQ=WEEKLY",
        "FREQ=DAILY;INTERVAL=0",
        "FREQ=DAILY;INTERVAL=70000",
        "FREQ=DAILY;COUNT=many",
        "FREQ=DAILY;UNTIL=soon",
        "FREQ=DAILY;SKIP=FORWARD",
        "FREQ=WEEKLY;BYDAY=XX",
        "FREQ=YEARLY;BYMONTH=13",
        "FREQ=MONTHLY;BYMONTHDAY=32",
    ] {
        assert_eq!(read(rrule), None, "{rrule}");
    }
    assert_eq!(read("FREQ=DAILY;COUNT=3").map(|it| it.len()), Some(3));
}

#[test]
fn every_part_of_a_rule_is_read() {
    let first = |rrule, start| {
        let series = series(start, rrule);
        let to = series.start + Duration::days(800);
        let shown = occurrences_between(&series, Zone::UTC, series.start, to).expect(rrule);
        let text = |at: &DateTime<Utc>| at.format("%Y-%m-%dT%H:%M:%S").to_string();
        shown.iter().take(3).map(text).collect::<Vec<_>>()
    };
    assert_eq!(
        first("FREQ=YEARLY;BYWEEKNO=1;BYDAY=MO", "2026-01-01T09:00:00Z"),
        ["2027-01-04T09:00:00", "2028-01-03T09:00:00"]
    );
    assert_eq!(
        first("FREQ=YEARLY;BYYEARDAY=1,-1", "2026-01-01T09:00:00Z"),
        [
            "2026-01-01T09:00:00",
            "2026-12-31T09:00:00",
            "2027-01-01T09:00:00"
        ]
    );
    assert_eq!(
        first(
            "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            "2026-01-01T09:00:00Z"
        ),
        [
            "2026-01-30T09:00:00",
            "2026-02-27T09:00:00",
            "2026-03-31T09:00:00"
        ]
    );
    assert_eq!(
        first(
            "FREQ=DAILY;BYHOUR=8,20;BYMINUTE=15;BYSECOND=30",
            "2026-01-01T09:00:00Z"
        ),
        [
            "2026-01-01T20:15:30",
            "2026-01-02T08:15:30",
            "2026-01-02T20:15:30"
        ]
    );
}

/// By the hour, the clock pushes the hour it skips onto the next one.
#[test]
fn no_occurrence_stands_twice() {
    let hourly = Series {
        tzid: Some("Europe/Berlin"),
        ..series("2026-03-29T00:00:00Z", "FREQ=HOURLY;COUNT=5")
    };
    assert_eq!(
        starts(
            &hourly,
            Zone::UTC,
            "2026-03-28T00:00:00Z",
            "2026-03-30T00:00:00Z"
        ),
        [
            "2026-03-29T00:00:00Z",
            "2026-03-29T01:00:00Z",
            "2026-03-29T02:00:00Z",
            "2026-03-29T03:00:00Z"
        ]
    );
}

#[test]
fn a_rule_that_never_ends_is_left_at_some_point() {
    let every_second = series("2026-01-01T00:00:00Z", "FREQ=SECONDLY");
    let (from, to) = (at("2026-01-01T00:00:00Z"), at("2027-01-01T00:00:00Z"));
    let shown = occurrences_between(&every_second, Zone::UTC, from, to).expect("read");
    assert_eq!(shown.len(), MOST_OCCURRENCES);

    let never = series(
        "2026-01-01T00:00:00Z",
        "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30",
    );
    assert_eq!(
        occurrences_between(&never, Zone::UTC, from, to),
        Some(vec![])
    );
    assert_eq!(occurrence_count(&never, Zone::UTC, 10), Some(0));
}

#[test]
fn a_rule_is_counted_with_what_it_skips() {
    let skipped = [at("2026-05-20T09:00:00Z")];
    let daily = Series {
        exceptions: &skipped,
        ..series("2026-05-19T09:00:00Z", "FREQ=DAILY;UNTIL=20260522T090000Z")
    };
    assert_eq!(occurrence_count(&daily, Zone::UTC, 100), Some(4));
    assert_eq!(occurrence_count(&daily, Zone::UTC, 4), Some(4));
    assert_eq!(occurrence_count(&daily, Zone::UTC, 2), Some(3));
    let nth = |nth| nth_occurrence(&daily, Zone::UTC, nth);
    assert_eq!(nth(0), None);
    assert_eq!(nth(2), Some(skipped[0]));
    assert_eq!(nth(4), Some(at("2026-05-22T09:00:00Z")));
    assert_eq!(nth(5), None);
}

/// 02:30 does not exist in Berlin on 29 March: that day's occurrence stands at
/// 03:30, after an end the clock reads between the two.
#[test]
fn an_occurrence_pushed_past_the_end_is_no_occurrence() {
    let daily = |rrule| Series {
        tzid: Some("Europe/Berlin"),
        ..series("2026-03-27T01:30:00Z", rrule)
    };
    let cut = daily("FREQ=DAILY;UNTIL=20260329T011500Z");
    assert_eq!(occurrence_count(&cut, Zone::UTC, 100), Some(2));
    assert_eq!(
        last_occurrence_day(&cut, Zone::UTC),
        NaiveDate::from_ymd_opt(2026, 3, 28)
    );
    let through = daily("FREQ=DAILY;UNTIL=20260329T013000Z");
    assert_eq!(occurrence_count(&through, Zone::UTC, 100), Some(3));
}

#[test]
fn the_last_day_is_one_the_series_takes_place_on() {
    let last = |rrule| last_occurrence_day(&series("2026-05-19T09:00:00Z", rrule), Zone::UTC);
    assert_eq!(
        last("FREQ=WEEKLY;UNTIL=20260530T235959Z"),
        NaiveDate::from_ymd_opt(2026, 5, 26)
    );
    for rrule in [
        "FREQ=WEEKLY",
        "FREQ=WEEKLY;COUNT=3;UNTIL=20260530T235959Z",
        "FREQ=HOURLY;UNTIL=20260530T235959Z",
        "FREQ=WEEKLY;UNTIL=20260101T000000Z",
    ] {
        assert_eq!(last(rrule), None, "{rrule}");
    }
}

/// A series of days steps on the device's days and is named by them.
#[test]
fn a_slot_names_the_occurrence_of_its_day() {
    let berlin = zone("Europe/Berlin");
    let midnight = at("2026-05-17T22:00:00Z");
    let days = Series {
        all_day: true,
        ..series("2026-05-17T22:00:00Z", "FREQ=WEEKLY;BYDAY=MO")
    };
    // Midnight in UTC, as another writer stores the day.
    let named = |slot| occurrence_named(&days, berlin, at(slot));
    assert_eq!(named("2026-05-18T00:00:00Z"), Some(midnight));
    assert_eq!(named("2026-05-19T00:00:00Z"), None);

    let skipped = [at("2026-05-18T00:00:00Z")];
    let without = Series {
        exceptions: &skipped,
        ..days
    };
    assert_eq!(occurrence_named(&without, berlin, midnight), None);

    let timed = series("2026-05-18T09:00:00Z", "FREQ=WEEKLY");
    let named = |slot| occurrence_named(&timed, berlin, at(slot));
    assert_eq!(
        named("2026-05-25T09:00:00Z"),
        Some(at("2026-05-25T09:00:00Z"))
    );
    assert_eq!(named("2026-05-25T09:00:01Z"), None);
}

/// A calendar of the device lays its series out itself: what it lists is what there is.
#[test]
fn a_series_whose_dates_are_rows_shows_those_alone() {
    let row = |id, day: u32| Row {
        id,
        start: at(&format!("2026-03-{day}T08:00:00Z")),
        end: at(&format!("2026-03-{day}T09:00:00Z")),
        cancelled: false,
        series: None,
        dates_are_rows: false,
    };
    let head = Row {
        series: Some(series("2026-03-16T08:00:00Z", "FREQ=WEEKLY")),
        dates_are_rows: true,
        ..row("s", 16)
    };
    let second = "s::rid::2026-03-23T08:00:00Z";
    let rows = [
        head,
        row("s::rid::2026-03-16T08:00:00Z", 16),
        row(second, 24),
    ];
    let (from, to) = (at("2026-03-01T00:00:00Z"), at("2026-04-30T00:00:00Z"));
    let shown = expand(&rows, Zone::UTC, from, to);
    let listed: Vec<_> = shown
        .iter()
        .map(|it| (it.row, it.occurrence.is_none()))
        .collect();
    assert_eq!(listed, [(1, true), (2, true)]);
}
