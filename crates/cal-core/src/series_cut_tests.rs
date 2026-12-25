use chrono::TimeZone;

use super::*;

fn at(month: u32, day: u32, hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, month, day, hour, 0, 0).unwrap()
}

fn series(start: DateTime<Utc>, all_day: bool, tzid: Option<&str>, rrule: &str) -> Event {
    serde_json::from_value(serde_json::json!({
        "id": "s1",
        "calendar_id": "work",
        "title": "Chor",
        "description": null,
        "location": null,
        "start": start,
        "end": start,
        "all_day": all_day,
        "tzid": tzid,
        "recurrence": { "rrule": rrule, "exceptions": [] },
        "color_label": null,
        "reminders": [],
        "sound": null,
        "attendees": [],
        "created_at": start,
        "updated_at": start,
    }))
    .unwrap()
}

fn cut(row: &Event, rrule: &str) -> Event {
    let mut cut = row.clone();
    cut.recurrence.as_mut().unwrap().rrule = rrule.into();
    cut.truncate_tail_overrides = true;
    cut
}

/// The end of a series is read on its own clock, and an end that is a day has room for
/// the whole of it.
#[test]
fn a_timed_series_ends_at_an_instant() {
    let ends = |tzid, rrule: &str| LastSlot::of(&series(at(6, 1, 7), false, tzid, rrule));
    let last = ends(None, "FREQ=DAILY;UNTIL=20260610T065959Z").unwrap();
    assert!(!last.is_before(at(6, 9, 7)));
    assert!(last.is_before(at(6, 10, 7)));
    // 23:30 in Berlin on the last day.
    let day = ends(Some("Europe/Berlin"), "FREQ=DAILY;UNTIL=20260610").unwrap();
    assert!(!day.is_before(at(6, 10, 21)));
    assert!(day.is_before(at(6, 10, 22)));
    assert_eq!(ends(None, "FREQ=DAILY"), None);
    assert_eq!(ends(None, "FREQ=DAILY;COUNT=3"), None);
}

/// A slot of a series of whole days is the midnight of the device that wrote it.
#[test]
fn a_series_of_days_ends_on_a_day() {
    let berlin = series(at(5, 31, 22), true, None, "FREQ=DAILY;UNTIL=20260610");
    let last = LastSlot::of(&berlin).unwrap();
    assert_eq!(
        last,
        LastSlot::Day(NaiveDate::from_ymd_opt(2026, 6, 10).unwrap())
    );
    // 10 June in Berlin, at Greenwich and in New York.
    for slot in [at(6, 9, 22), at(6, 10, 0), at(6, 10, 4)] {
        assert!(!last.is_before(slot), "{slot}");
        assert!(last.is_before(slot + chrono::Duration::days(1)), "{slot}");
    }
}

/// Only what leaves the rule alone but for its end is a cut and nothing else.
#[test]
fn a_cut_only_ends_the_series() {
    let row = series(
        at(6, 1, 7),
        false,
        None,
        "RRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=9",
    );
    let until = "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260615T065959Z";
    assert!(only_ends(&cut(&row, until), &row));
    let tuesdays = "FREQ=WEEKLY;BYDAY=TU;UNTIL=20260615T065959Z";
    assert!(!only_ends(&cut(&row, tuesdays), &row));
    assert!(!only_ends(&cut(&row, "FREQ=WEEKLY;BYDAY=MO"), &row));
    let mut edit = cut(&row, until);
    edit.truncate_tail_overrides = false;
    assert!(!only_ends(&edit, &row));
}

/// Two copies take place alike as far as both go. What one of them skips is no other time,
/// and another rule is.
#[test]
fn a_series_runs_alike_up_to_its_end() {
    let of = |rrule| series(at(6, 1, 7), false, Some("Europe/Berlin"), rrule);
    let whole = of("FREQ=WEEKLY;BYDAY=MO");
    let ended = of("BYDAY=MO;FREQ=WEEKLY;UNTIL=20260615T065959Z");
    assert!(runs_alike(&whole, &ended));
    assert!(runs_alike(&ended, &whole));
    assert!(runs_alike(&whole, &whole));
    let mut skipped = ended.clone();
    skipped.recurrence.as_mut().unwrap().exceptions = vec![at(6, 8, 7)];
    assert!(runs_alike(&whole, &skipped));
    assert!(!runs_alike(&whole, &of("FREQ=WEEKLY;BYDAY=TU")));
    let later = Event {
        start: at(6, 1, 8),
        ..ended
    };
    assert!(!runs_alike(&whole, &later));
}

/// One that ends before the cut has nothing left to cut.
#[test]
fn a_series_that_ends_no_later_is_cut() {
    let ends = |until: &str| {
        let rrule = format!("FREQ=DAILY;UNTIL={until}");
        series(at(6, 1, 7), false, None, &rrule)
    };
    let row = series(at(6, 1, 7), false, None, "FREQ=DAILY");
    let cut = cut(&row, "FREQ=DAILY;UNTIL=20260610T065959Z");
    assert!(!has_been_cut(&row, &cut));
    assert!(has_been_cut(&ends("20260610T065959Z"), &cut));
    assert!(has_been_cut(&ends("20260605T065959Z"), &cut));
    assert!(!has_been_cut(&ends("20260611T065959Z"), &cut));
}

/// Somebody moved the series: it ends the day before the one you chose, read on the clock
/// of each.
#[test]
fn a_cut_of_a_moved_series_ends_on_a_day() {
    let zone = Some("Europe/Berlin");
    // The occurrence of 15 June at 00:30 in Berlin is the first that goes.
    let row = series(at(5, 31, 22), false, zone, "FREQ=WEEKLY");
    let cut = cut(&row, "FREQ=WEEKLY;UNTIL=20260614T215959Z");
    // At 23:00 in Berlin on Mondays, and at 22:00 at Greenwich.
    for moved in [at(6, 1, 21), at(6, 1, 22)] {
        let row = Event {
            start: moved,
            tzid: zone.filter(|_| moved == at(6, 1, 21)).map(str::to_string),
            ..row.clone()
        };
        let mut fitted = row.clone();
        fitted.recurrence.as_mut().unwrap().rrule = end_for(&cut, &row).unwrap();
        let last = LastSlot::of(&fitted).unwrap();
        let week = chrono::Duration::weeks(1);
        assert!(!last.is_before(moved + week), "{fitted:?}");
        assert!(last.is_before(moved + week * 2), "{fitted:?}");
    }
}

/// A provider that keeps the end as a date is given the day before the one you chose, at
/// whatever hour the series takes place there by now.
#[test]
fn a_cut_of_a_moved_series_is_written_as_its_last_day() {
    use cal_zone::WallPolicy;
    let day = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
    // The zone, the hour it took place at, and the one it was moved to.
    let moves = [
        ("America/New_York", (20, 0), (21, 0)),
        ("America/New_York", (9, 0), (18, 59)),
        ("Australia/Sydney", (9, 0), (10, 0)),
        ("Australia/Sydney", (15, 0), (9, 0)),
        ("Europe/Berlin", (9, 0), (0, 30)),
        ("Europe/Berlin", (0, 30), (23, 30)),
        ("Europe/London", (9, 0), (23, 30)),
        // The cut lies two seconds before the first one that goes.
        ("Europe/London", (0, 0), (9, 0)),
    ];
    for (tzid, was, is) in moves {
        let (zone, _) = clock_of(Some(tzid));
        let instant = |wall| zone.to_utc(wall, WallPolicy::Rfc5545);
        let on = |date: NaiveDate, (hour, minute): (u32, u32)| {
            instant(date.and_hms_opt(hour, minute, 0).unwrap()).unwrap()
        };
        let row = series(on(day(1), was), false, Some(tzid), "FREQ=DAILY");
        // The occurrence of 15 December is the first that goes.
        let end = crate::cut_before(on(day(15), was), "FREQ=DAILY");
        let cut = cut(
            &row,
            &with_until("FREQ=DAILY;UNTIL=20261231", &rule_until_text(end)),
        );
        let row = Event {
            start: on(day(1), is),
            ..row
        };
        let end = end_for(&cut, &row).unwrap();
        let time = zone.wall(row.start).time();
        let wall = |at| Some(zone.wall(at));
        let written = crate::written_end_day(&end, time, true, wall, instant);
        assert_eq!(written, Some(day(14)), "{tzid} {is:?}: {end}");
    }
}

/// An end that is a day already is that day, and one of a series with several times a day
/// is a moment.
#[test]
fn a_cut_of_a_moved_series_keeps_a_day() {
    let row = series(at(5, 31, 22), true, None, "FREQ=DAILY");
    let of_days = cut(&row, "FREQ=DAILY;UNTIL=20260610");
    let row = series(at(6, 1, 7), false, None, "FREQ=DAILY");
    let end = end_for(&of_days, &row).unwrap();
    // As a moment, which a cut is read as: never as the end of a UTC day.
    assert_eq!(end, "FREQ=DAILY;UNTIL=20260610T235958Z");
    let twice = cut(&row, "FREQ=DAILY;BYHOUR=7,19;UNTIL=20260610T185959Z");
    assert_eq!(end_for(&twice, &row), None);
}
