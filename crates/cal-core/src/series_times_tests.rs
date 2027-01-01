use super::*;
use crate::series_fixture::{at, text, texts};

const NY: &str = "America/New_York";
const BERLIN: &str = "Europe/Berlin";

fn zone(name: &str) -> Zone {
    Zone::named(name).unwrap()
}

/// The clock of a timed series in `tzid`, on a device in Berlin.
fn timed(tzid: Option<&str>) -> SeriesClock<'_> {
    SeriesClock {
        all_day: false,
        tzid,
        device: zone(BERLIN),
    }
}

fn days(device: &str) -> SeriesClock<'static> {
    SeriesClock {
        all_day: true,
        tzid: None,
        device: zone(device),
    }
}

/// From `start` on, `minutes` long.
fn span(start: &str, minutes: i64) -> EventTimes {
    let start = at(start);
    EventTimes {
        start,
        end: start + Duration::minutes(minutes),
    }
}

#[test]
fn a_day_is_read_on_the_clock_of_the_series() {
    // Monday evening in New York, Tuesday in UTC and in Berlin.
    let evening = at("2026-08-25 00:30");
    let day = |clock: SeriesClock<'_>| clock.day(evening).to_string();
    assert_eq!(day(timed(Some(NY))), "2026-08-24");
    assert_eq!(day(timed(None)), "2026-08-25");
    assert_eq!(day(days(NY)), "2026-08-24");
    // A series of days is one of this device's whatever zone it carries (48a).
    let zoned = SeriesClock {
        tzid: Some(NY),
        ..days("Asia/Tokyo")
    };
    assert_eq!(day(zoned), "2026-08-25");
}

#[test]
fn it_keeps_its_time_of_day_across_a_clock_change() {
    let clock = timed(Some(BERLIN));
    let nine = at("2026-10-19 07:00");
    let moved = |days, time_of| text(clock.moved(nine, days, time_of));
    assert_eq!(moved(7, None), "2026-10-26 08:00");
    // To the time another instant has there.
    assert_eq!(moved(7, Some(at("2026-07-01 08:30"))), "2026-10-26 09:30");
    // 02:30 is no time in Berlin on 29 March: 03:30 there.
    assert_eq!(
        text(clock.moved(at("2026-03-28 01:30"), 1, None)),
        "2026-03-29 01:30"
    );
}

#[test]
fn a_date_follows_its_series_on_both_clocks() {
    let (berlin, whole_days) = (timed(Some(BERLIN)), days(BERLIN));
    let start = at("2026-10-19 07:00");
    let follows =
        |slot, to: &SeriesClock<'_>, next| text(berlin.following(start, at(slot), to, at(next)));
    // An hour later in winter than in summer, by UTC.
    let week_on = "2026-10-26 08:00";
    assert_eq!(
        follows(week_on, &berlin, "2026-10-20 08:00"),
        "2026-10-27 09:00"
    );
    assert_eq!(
        follows(week_on, &whole_days, "2026-10-18 22:00"),
        "2026-10-25 23:00"
    );
    // Another one of the same day stays another one.
    let later = "2026-10-19 09:00";
    assert_eq!(
        follows(later, &berlin, "2026-10-19 07:15"),
        "2026-10-19 09:15"
    );
    // The clock has no 02:30 on the 29th of March, which stands at 03:30 then.
    let skipped = at("2026-03-29 01:30");
    for (next, there) in [
        ("2026-03-27 02:30", "2026-03-29 01:30"),
        ("2026-03-28 01:30", "2026-03-30 00:30"),
    ] {
        let follows = berlin.following(at("2026-03-27 01:30"), skipped, &berlin, at(next));
        assert_eq!(text(follows), there);
    }
}

#[test]
fn a_date_lasts_as_long_as_the_first() {
    let lasts = |clock: SeriesClock<'_>, (from, to), slot| {
        let first = EventTimes {
            start: at(from),
            end: at(to),
        };
        let EventTimes { start, end } = clock.times_at(first, at(slot));
        (text(start), text(end))
    };
    let of = |from: &str, to: &str| (from.to_owned(), to.to_owned());
    // Two days in Berlin, the first of them with 23 hours and with 25.
    let first = ("2026-03-21 23:00", "2026-03-23 23:00");
    for (from, to) in [
        ("2026-03-28 23:00", "2026-03-30 22:00"),
        ("2026-10-24 22:00", "2026-10-26 23:00"),
    ] {
        assert_eq!(lasts(days(BERLIN), first, from), of(from, to));
    }
    // And from one of those on.
    let first = ("2026-03-28 23:00", "2026-03-29 22:00");
    let april = ("2026-04-04 22:00", "2026-04-05 22:00");
    assert_eq!(lasts(days(BERLIN), first, april.0), of(april.0, april.1));
    // The night of the change, by the hour: as long as any other.
    let night = ("2026-10-23 21:00", "2026-10-24 05:00");
    let slot = ("2026-10-24 21:00", "2026-10-25 05:00");
    assert_eq!(
        lasts(timed(Some(BERLIN)), night, slot.0),
        of(slot.0, slot.1)
    );
}

/// `UNTIL` as it moves with a start from `from` to `to`.
fn until(clock: &SeriesClock<'_>, rrule: &str, from: &str, to: &str) -> Option<String> {
    clock.moved_until(rrule, at(from), at(to))
}

#[test]
fn an_end_moves_as_an_instant_on_the_clock() {
    let berlin = timed(Some(BERLIN));
    let ends = "FREQ=WEEKLY;UNTIL=20261102T080000Z";
    // A day later and in winter time already: an hour later in UTC too.
    let moved = until(&berlin, ends, "2026-10-19 07:00", "2026-10-20 07:00");
    assert_eq!(moved.as_deref(), Some("20261103T080000Z"));
    let hourly = "FREQ=HOURLY;UNTIL=20261110T235959Z";
    let moved = until(
        &timed(Some(NY)),
        hourly,
        "2026-11-03 00:00",
        "2026-11-03 02:00",
    );
    assert_eq!(moved.as_deref(), Some("20261111T015959Z"));
    for without in [
        "FREQ=DAILY",
        "FREQ=DAILY;COUNT=3",
        "FREQ=DAILY;UNTIL=20261101",
    ] {
        let moved = until(&berlin, without, "2026-10-19 07:00", "2026-10-20 07:00");
        assert_eq!(moved, None, "{without}");
    }
}

/// Daily at 20:00 in New York through 5 November, a date (101b).
#[test]
fn an_end_that_is_a_date_stays_one() {
    let ny = timed(Some(NY));
    let through = "FREQ=DAILY;UNTIL=20261105T235959Z";
    let at_eight = "2026-11-02 01:00";
    assert_eq!(until(&ny, through, at_eight, "2026-11-09 01:00"), None);
    // At 19:00 that spelling would read as a cut.
    let moved = until(&ny, through, at_eight, "2026-11-02 00:00");
    assert_eq!(moved.as_deref(), Some("20261106T045959Z"));
    // Written as an instant it goes with the time of day, on its day.
    let instant = "FREQ=DAILY;UNTIL=20261111T045959Z";
    let moved = until(&ny, instant, "2026-11-03 00:00", "2026-11-02 23:00");
    assert_eq!(moved.as_deref(), Some("20261111T035959Z"));
}

/// 18:00 in New York, cut before 7 November, moved to 19:00.
#[test]
fn a_cut_never_moves_onto_the_end_of_a_utc_day() {
    let cut = "FREQ=DAILY;UNTIL=20261107T225959Z";
    let moved = until(
        &timed(Some(NY)),
        cut,
        "2026-11-02 23:00",
        "2026-11-03 00:00",
    );
    assert_eq!(moved.as_deref(), Some("20261107T235958Z"));
    let utc = until(&timed(None), cut, "2026-11-02 23:00", "2026-11-03 00:00");
    assert_eq!(utc.as_deref(), Some("20261107T235959Z"));
}

/// Daily at 02:30 in Berlin, cut at 29 March, whose occurrence the clock pushed to 03:30.
#[test]
fn a_cut_in_the_spring_gap_lets_nothing_back_in() {
    let berlin = timed(Some(BERLIN));
    let cut = "FREQ=DAILY;UNTIL=20260329T012959Z";
    let moved = until(&berlin, cut, "2026-03-20 01:30", "2026-03-21 01:30");
    assert_eq!(moved.as_deref(), Some("20260330T002959Z"));
}

#[test]
fn the_end_of_a_series_of_days_moves_by_its_digits() {
    let ends = "FREQ=DAILY;UNTIL=20261025T235959Z";
    let berlin = days(BERLIN);
    let moved = until(&berlin, ends, "2026-10-19 22:00", "2026-10-20 22:00");
    assert_eq!(moved.as_deref(), Some("20261026T235959Z"));
}

/// Daily at 19:00 in New York; the second after `…T235959Z` is an occurrence.
#[test]
fn an_end_only_the_guard_reads_is_settled_on_its_calendar() {
    let old = "FREQ=DAILY;UNTIL=20261110T235959Z";
    let nineteen = at("2026-11-03 00:00");
    let ny = timed(Some(NY));
    let settled = |rrule, by_date| carried_end(rrule, nineteen, &ny, by_date);
    assert_eq!(settled(old, true), "FREQ=DAILY;UNTIL=20261111T045959Z");
    assert_eq!(settled(old, false), "FREQ=DAILY;UNTIL=20261110T235958Z");
    let prefixed = settled("RRULE:FREQ=DAILY;UNTIL=20261110T235959Z", true);
    assert_eq!(prefixed, "RRULE:FREQ=DAILY;UNTIL=20261111T045959Z");
    for by_date in [true, false] {
        for clear in [
            "FREQ=DAILY",
            "FREQ=HOURLY;UNTIL=20261110T235959Z",
            "FREQ=DAILY;UNTIL=20261111T045959Z",
        ] {
            assert_eq!(settled(clear, by_date), clear);
        }
        for clock in [timed(None), days(NY)] {
            assert_eq!(carried_end(old, nineteen, &clock, by_date), old);
        }
        let earlier = at("2026-11-02 23:00");
        assert_eq!(carried_end(old, earlier, &ny, by_date), old);
    }
}

/// Mondays at 09:00 in New York from June on, an hour long.
fn june() -> EventTimes {
    span("2026-06-15 13:00", 60)
}

/// The series after its occurrence at `opened` was put to `edited` on fields that stand
/// in `fields`.
fn after(opened: EventTimes, edited: EventTimes, fields: &str) -> EventTimes {
    times_from_occurrence(
        june(),
        false,
        opened,
        edited,
        &timed(Some(NY)),
        zone(fields),
    )
}

#[test]
fn an_edited_occurrence_changes_the_series_by_as_much() {
    let july = span("2026-07-06 13:00", 60);
    for fields in [NY, BERLIN] {
        assert_eq!(after(july, july, fields), june());
        // Another time, on its own day.
        let later = after(july, span("2026-07-06 14:30", 90), fields);
        assert_eq!(later, span("2026-06-15 14:30", 90), "{fields}");
        // Another day.
        let next = after(july, span("2026-07-07 13:00", 60), fields);
        assert_eq!(next, span("2026-06-16 13:00", 60), "{fields}");
        // Only longer, in winter: 14:00 UTC is 09:00 there.
        let december = after(
            span("2026-12-07 14:00", 60),
            span("2026-12-07 14:00", 90),
            fields,
        );
        assert_eq!(december, span("2026-06-15 13:00", 90), "{fields}");
    }
}

/// Two weeks on in March: New York changes its clock on the 8th, Berlin does not yet.
#[test]
fn whether_the_time_is_new_is_read_where_the_fields_stand() {
    let march = span("2026-03-03 15:00", 60);
    let same_in_berlin = span("2026-03-17 15:00", 60);
    let same_in_new_york = span("2026-03-17 14:00", 60);
    // 09:00 for the series: the fields said another time, 11:00 there.
    assert_eq!(
        after(march, same_in_berlin, NY).start,
        at("2026-06-29 15:00")
    );
    assert_eq!(
        after(march, same_in_berlin, BERLIN).start,
        at("2026-06-29 13:00")
    );
    assert_eq!(
        after(march, same_in_new_york, NY).start,
        at("2026-06-29 13:00")
    );
}

/// 23:30 in UTC; a week later on the device, past its clock change, is the day after that.
#[test]
fn an_untouched_time_moves_by_the_dates_that_were_changed() {
    let series = span("2026-06-15 23:30", 60);
    let october = span("2026-10-19 23:30", 60);
    let edited = span("2026-10-27 00:30", 60);
    let utc = timed(None);
    let moved = times_from_occurrence(series, false, october, edited, &utc, zone(BERLIN));
    assert_eq!(moved, span("2026-06-22 23:30", 60));
}

#[test]
fn a_series_of_days_moves_by_the_days_of_this_device() {
    let day = 24 * 60;
    let berlin = days(BERLIN);
    let series = span("2026-10-19 22:00", day);
    let edited = span("2026-10-25 23:00", 2 * day);
    let opened = span("2026-10-23 22:00", day);
    let moved = times_from_occurrence(series, true, opened, edited, &berlin, zone(BERLIN));
    // Two days on, from the 24th to the 26th; it is the 25th that has 25 hours.
    assert_eq!(moved, span("2026-10-21 22:00", 2 * day));
}

/// From Monday 3 August on. The winter one of 30 November gets a time: the first one has
/// that time, too, an hour earlier in UTC, and on the day it had.
#[test]
fn a_series_of_days_gets_the_time_that_was_typed() {
    let day = 24 * 60;
    let series = span("2026-08-02 22:00", day);
    let opened = span("2026-11-29 23:00", day);
    let there = |edited, fields| {
        times_from_occurrence(series, true, opened, edited, &timed(None), zone(fields))
    };
    for (typed, first) in [
        ("2026-11-30 09:00", "2026-08-03 08:00"),
        ("2026-11-30 22:30", "2026-08-03 21:30"),
        // Onto the Tuesday.
        ("2026-12-01 09:00", "2026-08-04 08:00"),
    ] {
        assert_eq!(there(span(typed, 60), BERLIN), span(first, 60), "{typed}");
    }
    let in_new_york = there(span("2026-11-30 14:00", 60), NY);
    assert_eq!(in_new_york, span("2026-08-03 13:00", 60));
}

fn exceptions(rrule: &str, skipped: &str, was: &str, now: &str, tzid: &str) -> Vec<String> {
    let clock = timed(Some(tzid));
    let moved = exceptions_at_new_time(rrule, &[at(skipped)], at(was), at(now), &clock);
    texts(&moved)
}

#[test]
fn what_was_deleted_moves_to_the_new_time() {
    let mondays = "FREQ=WEEKLY;BYDAY=MO";
    let june = "2026-06-15 13:00";
    let moved = |skipped, now| exceptions(mondays, skipped, june, now, NY);
    assert_eq!(
        moved("2026-06-22 13:00", "2026-06-15 14:30"),
        ["2026-06-22 14:30"]
    );
    assert_eq!(
        moved("2026-12-14 14:00", "2026-06-15 14:30"),
        ["2026-12-14 15:30"]
    );
    // Only the date moved: the start of the series moves, and nothing else.
    assert_eq!(
        moved("2026-06-22 13:00", "2026-06-16 13:00"),
        ["2026-06-22 13:00"]
    );
    let all_day = SeriesClock {
        all_day: true,
        ..timed(None)
    };
    let kept = exceptions_at_new_time(
        mondays,
        &[at("2026-06-22 13:00")],
        at(june),
        at("2026-06-15 14:30"),
        &all_day,
    );
    assert_eq!(texts(&kept), ["2026-06-22 13:00"]);
}

/// 21:00 in New York becomes 01:00 there: the next day, and one date in Berlin.
#[test]
fn a_new_time_past_midnight_takes_the_days_of_the_rule_along() {
    let (was, now) = ("2026-06-15 01:00", "2026-06-15 05:00");
    let daily = exceptions("FREQ=DAILY", "2026-06-18 01:00", was, now, NY);
    assert_eq!(daily, ["2026-06-18 05:00"]);
    // One that names its days keeps them: the deleted Monday stays a Monday there.
    let named = "FREQ=WEEKLY;BYDAY=MO";
    let (was, now) = ("2026-06-16 01:00", "2026-06-16 05:00");
    let monday = exceptions(named, "2026-06-23 01:00", was, now, NY);
    assert_eq!(monday, ["2026-06-22 05:00"]);
}
