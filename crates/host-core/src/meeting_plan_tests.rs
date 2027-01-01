use super::*;
use crate::cache::SeriesReach;
use cal_core::{override_id, EventRecurrence};

fn at(text: &str) -> DateTime<Utc> {
    text.parse().unwrap()
}

/// Every Monday from 9 to 10 in Berlin, from the first of March 2027 on.
fn mondays(more: &str) -> Event {
    let mut series = crate::write_fixture::event("s", "c");
    series.start = at("2027-03-01T08:00:00Z");
    series.end = at("2027-03-01T09:00:00Z");
    series.tzid = Some("Europe/Berlin".to_owned());
    series.recurrence = Some(EventRecurrence::new(
        format!("FREQ=WEEKLY;BYDAY=MO{more}"),
        Vec::new(),
    ));
    series
}

/// The date `slot` of [`mondays`], from `start` on.
fn row(slot: &str, start: &str) -> Event {
    let mut row = mondays("");
    row.id = override_id("s", at(slot));
    row.recurrence = None;
    row.start = at(start);
    row.end = row.start + Duration::hours(1);
    row
}

fn known(rows: Vec<Event>) -> SeriesRows {
    SeriesRows {
        rows,
        reach: SeriesReach::Complete,
    }
}

fn plan(series: &Event, rows: Vec<Event>) -> BookedMeeting {
    wanted("m", series, &known(rows), &[], &[])
}

fn skipped(slot: &str) -> OccurrenceApart {
    OccurrenceApart {
        slot: at(slot),
        held: None,
    }
}

fn held(slot: &str, start: &str) -> OccurrenceApart {
    OccurrenceApart {
        slot: at(slot),
        held: Some(OccurrenceHeld {
            title: "Standup".to_owned(),
            start: at(start),
            end: at(start) + Duration::hours(1),
        }),
    }
}

fn rule(more: &str) -> Repeats {
    Repeats::By(MeetingRepeat {
        rrule: format!("FREQ=WEEKLY;INTERVAL=1;BYDAY=MO{more}"),
        timezone: "Europe/Berlin".to_owned(),
    })
}

const BEFORE: &str = "2027-02-20T00:00:00Z";
/// After three of the dates.
const LATER: &str = "2027-03-15T10:00:00Z";

/// What the service hears of `now` where it has `had`, `None` for nothing.
fn heard(had: &BookedMeeting, now: &BookedMeeting, when: &str) -> Option<MeetingChange> {
    told(had, now, false, at(when))
}

#[test]
fn a_series_goes_on_from_its_next_date() {
    let window = |more: &str, when: &str| {
        let window = window_of_new(&mondays(more), at(when));
        (window.start_time, window.end_time, window.repeat)
    };
    let first = (at("2027-03-01T08:00:00Z"), at("2027-03-01T09:00:00Z"));
    assert_eq!(
        window(";COUNT=10", BEFORE),
        (first.0, first.1, rule(";COUNT=10"))
    );
    // On the clock of Berlin, where summer has begun by then.
    let fifth = (at("2027-03-29T07:00:00Z"), at("2027-03-29T08:00:00Z"));
    assert_eq!(
        window(";COUNT=10", "2027-03-22T08:00:00Z"),
        (fifth.0, fifth.1, rule(";COUNT=6"))
    );
    let until = ";UNTIL=20270614T070000Z";
    assert_eq!(
        window(until, "2027-03-22T08:00:00Z"),
        (fifth.0, fifth.1, rule(until))
    );
    // One that is over is made like a single meeting.
    assert_eq!(window(";COUNT=2", LATER), (first.0, first.1, Repeats::Once));
}

#[test]
fn a_series_with_long_breaks_has_a_next_date_too() {
    let mut leap = mondays("");
    leap.start = at("2024-02-29T08:00:00Z");
    leap.end = at("2024-02-29T09:00:00Z");
    leap.recurrence.as_mut().unwrap().rrule = "FREQ=YEARLY;COUNT=9".to_owned();
    let window = window_of_new(&leap, at(BEFORE));
    assert_eq!(window.start_time, at("2028-02-29T08:00:00Z"));
    let Repeats::By(repeat) = window.repeat else {
        panic!("a series");
    };
    assert!(repeat.rrule.ends_with(";COUNT=8"), "{}", repeat.rrule);
}

#[test]
fn a_single_meeting_that_began_is_left_alone() {
    let mut single = mondays("");
    single.recurrence = None;
    let had = by_its_rule("m", &single);
    let mut later = single.clone();
    later.title = "Other".to_owned();
    later.start += Duration::hours(1);
    let now = by_its_rule("m", &later);

    let change = heard(&had, &now, BEFORE).unwrap();
    assert_eq!(change.title.as_deref(), Some("Other"));
    let window = change.window.unwrap();
    assert_eq!(window.start_time, at("2027-03-01T09:00:00Z"));
    assert_eq!(window.end_time, at("2027-03-01T09:00:00Z"));
    assert_eq!(window.repeat, Repeats::Once);
    assert_eq!(heard(&had, &now, LATER), None);
    assert!(!is_to_come(&now, at(LATER)));
}

#[test]
fn a_meeting_becomes_a_series_and_a_series_a_single_one() {
    let series = by_its_rule("m", &mondays(""));
    let mut event = mondays("");
    event.recurrence = None;
    let single = by_its_rule("m", &event);

    let window = |had, now| heard(had, now, BEFORE).unwrap().window.unwrap();
    assert_eq!(window(&single, &series).repeat, rule(""));
    assert_eq!(window(&series, &single).repeat, Repeats::NoLonger);
}

#[test]
fn a_series_nobody_wrote_down_is_told_whole() {
    let now = plan(
        &mondays(""),
        vec![row("2027-03-22T08:00:00Z", "2027-03-23T08:00:00Z")],
    );
    let had = BookedMeeting {
        end: None,
        ..now.clone()
    };
    let change = heard(&had, &now, LATER).unwrap();
    assert_eq!(change.title.as_deref(), Some("Standup"));
    assert_eq!(
        change.window.unwrap().start_time,
        at("2027-03-22T08:00:00Z")
    );
    assert_eq!(change.occurrences, now.apart);
}

#[test]
fn what_the_service_has_is_not_told_again() {
    let rows = || vec![row("2027-03-22T08:00:00Z", "2027-03-23T08:00:00Z")];
    let mut series = mondays(";COUNT=10");
    let had = plan(&series, rows());
    assert_eq!(heard(&had, &had, LATER), None);
    // The rule in other words is the same rule.
    let rrule = "COUNT=10;INTERVAL=1;FREQ=WEEKLY".to_owned();
    series.recurrence.as_mut().unwrap().rrule = rrule;
    assert_eq!(plan(&series, rows()), had);
}

#[test]
fn a_new_title_names_the_dates_that_stay_different_again() {
    let mut series = mondays("");
    let rows = || {
        vec![
            row("2027-03-08T08:00:00Z", "2027-03-09T08:00:00Z"),
            row("2027-03-22T08:00:00Z", "2027-03-23T08:00:00Z"),
        ]
    };
    series.recurrence.as_mut().unwrap().exceptions = vec![at("2027-03-29T07:00:00Z")];
    let had = plan(&series, rows());
    series.title = "Other".to_owned();
    let now = plan(&series, rows());
    let change = heard(&had, &now, LATER).unwrap();
    assert_eq!(change.title.as_deref(), Some("Other"));
    assert_eq!(change.window, None);
    // The one on the ninth of March is over, and the skipped one is gone there already.
    let moved = held("2027-03-22T08:00:00Z", "2027-03-23T08:00:00Z");
    assert_eq!(change.occurrences, [moved]);
}

#[test]
fn only_a_date_to_come_is_skipped() {
    let had = plan(&mondays(""), Vec::new());
    let mut series = mondays("");
    let dates = ["2027-03-08T08:00:00Z", "2027-03-29T07:00:00Z"];
    series.recurrence.as_mut().unwrap().exceptions = dates.map(at).to_vec();
    let now = plan(&series, Vec::new());
    assert_eq!(now.apart, dates.map(skipped));

    let change = heard(&had, &now, LATER).unwrap();
    assert_eq!((change.title, change.window), (None, None));
    assert_eq!(change.occurrences, [skipped(dates[1])]);
    assert_eq!(heard(&had, &now, "2027-04-01T00:00:00Z"), None);
}

#[test]
fn a_cancelled_date_is_skipped_too() {
    let mut cancelled = row("2027-03-22T08:00:00Z", "2027-03-22T08:00:00Z");
    cancelled.cancelled = true;
    let now = plan(&mondays(""), vec![cancelled]);
    assert_eq!(now.apart, [skipped("2027-03-22T08:00:00Z")]);
}

#[test]
fn a_date_that_comes_back_tells_the_series_anew() {
    let now = plan(&mondays(""), Vec::new());
    let mut had = now.clone();
    had.apart = vec![skipped("2027-03-22T08:00:00Z")];
    let change = heard(&had, &now, LATER).unwrap();
    assert_eq!(
        change.window.unwrap().start_time,
        at("2027-03-22T08:00:00Z")
    );
    assert!(change.occurrences.is_empty());
    // Where it is over by then, it makes no difference.
    assert_eq!(heard(&had, &now, "2027-03-23T00:00:00Z"), None);
}

/// It may come back at another time, and it may have been moved into the past before.
#[test]
fn a_date_that_comes_back_elsewhere_tells_the_series_anew() {
    let slot = "2027-03-22T08:00:00Z";
    let moved = |start| plan(&mondays(""), vec![row(slot, start)]);
    let mut left_out = moved(slot);
    left_out.apart = vec![skipped(slot)];
    let past = moved("2027-03-10T08:00:00Z");
    let ahead = moved("2027-03-25T08:00:00Z");
    for had in [&left_out, &past] {
        let change = heard(had, &ahead, LATER).unwrap();
        assert_eq!(change.window.unwrap().start_time, at(slot));
        assert_eq!(change.occurrences, ahead.apart);
        assert!(heard(had, &moved(slot), LATER).unwrap().window.is_some());
    }
    assert_eq!(heard(&left_out, &past, LATER), None);
    let sooner = moved("2027-03-11T08:00:00Z");
    assert_eq!(heard(&past, &sooner, LATER), None);
}

#[test]
fn a_moved_date_is_told_until_it_is_over() {
    let slot = "2027-03-22T08:00:00Z";
    let usual = plan(&mondays(""), Vec::new());
    let moved = plan(&mondays(""), vec![row(slot, "2027-03-25T08:00:00Z")]);
    let there = held(slot, "2027-03-25T08:00:00Z");

    let occurrences = |had, now, when| heard(had, now, when).map(|change| change.occurrences);
    assert_eq!(
        occurrences(&usual, &moved, LATER),
        Some(vec![there.clone()])
    );
    // The slot is over, the date where it is now is not.
    let between = "2027-03-24T00:00:00Z";
    assert_eq!(occurrences(&usual, &moved, between), Some(vec![there]));
    assert_eq!(occurrences(&usual, &moved, "2027-03-26T00:00:00Z"), None);
    // Back where the rule has it: told as long as that is to come, else it is left out.
    assert_eq!(
        occurrences(&moved, &usual, LATER),
        Some(vec![held(slot, slot)])
    );
    assert_eq!(
        occurrences(&moved, &usual, between),
        Some(vec![skipped(slot)])
    );
    assert_eq!(occurrences(&moved, &usual, "2027-03-26T00:00:00Z"), None);
}

#[test]
fn a_date_moved_into_the_past_is_left_out() {
    let slot = "2027-03-22T08:00:00Z";
    let usual = plan(&mondays(""), Vec::new());
    let moved = plan(&mondays(""), vec![row(slot, "2027-03-10T08:00:00Z")]);
    let change = heard(&usual, &moved, LATER).unwrap();
    assert_eq!(change.occurrences, [skipped(slot)]);
}

#[test]
fn a_new_time_drops_the_different_dates_and_they_are_told_again() {
    let rows = || {
        vec![
            row("2027-03-22T08:00:00Z", "2027-03-25T08:00:00Z"),
            row("2027-04-05T07:00:00Z", "2027-04-06T07:00:00Z"),
        ]
    };
    let mut series = mondays("");
    series.recurrence.as_mut().unwrap().exceptions = vec![at("2027-04-12T07:00:00Z")];
    let had = plan(&series, rows());
    series.end += Duration::minutes(30);
    let now = plan(&series, rows());
    let change = heard(&had, &now, LATER).unwrap();
    let window = change.window.unwrap();
    assert_eq!(window.start_time, at("2027-03-22T08:00:00Z"));
    assert_eq!(window.end_time, at("2027-03-22T09:30:00Z"));
    assert_eq!(change.title, None);
    assert_eq!(change.occurrences, now.apart);
    assert_eq!(now.apart.len(), 3);
}

#[test]
fn a_series_that_is_over_is_told_nothing() {
    let had = plan(&mondays(";COUNT=2"), Vec::new());
    let mut series = mondays(";COUNT=2");
    series.title = "Other".to_owned();
    let now = plan(&series, Vec::new());
    assert_eq!(heard(&had, &now, LATER), None);
    assert!(is_to_come(&now, at(BEFORE)));
    assert!(!is_to_come(&now, at(LATER)));
    // Unless one of its dates was moved to a day that is not.
    let moved = row("2027-03-08T08:00:00Z", "2027-03-30T08:00:00Z");
    assert!(is_to_come(&plan(&series, vec![moved]), at(LATER)));
}

#[test]
fn what_a_calendar_does_not_show_stays_as_it_was_told() {
    let had = vec![
        skipped("2027-03-22T08:00:00Z"),
        held("2027-04-05T07:00:00Z", "2027-04-06T07:00:00Z"),
        // Not a date of this series any more.
        skipped("2027-03-23T08:00:00Z"),
    ];
    let known = |reach| {
        let rows = SeriesRows {
            rows: Vec::new(),
            reach,
        };
        wanted("m", &mondays(""), &rows, &[], &had).apart
    };
    assert!(known(SeriesReach::Complete).is_empty());
    assert_eq!(known(SeriesReach::Unknown), had[..2]);
    let march = SeriesReach::Window {
        start: at("2027-03-01T00:00:00Z"),
        end: at("2027-04-01T00:00:00Z"),
    };
    assert_eq!(known(march), had[1..2]);
    // Moved on once more, the date would not be seen here either.
    let april = SeriesReach::Window {
        start: at("2027-04-06T00:00:00Z"),
        end: at("2027-05-01T00:00:00Z"),
    };
    assert_eq!(known(april), had[..2]);
}

/// A phone names every date there is. One moved beyond what was read is not among them either,
/// and the guests must not hear that it is off.
#[test]
fn a_date_moved_out_of_sight_is_not_deleted() {
    let mut series = mondays("");
    series.recurrence.as_mut().unwrap().dates_are_rows = true;
    let gone = |slot| Event {
        cancelled: true,
        ..row(slot, slot)
    };
    let rows = SeriesRows {
        rows: vec![gone("2027-03-15T08:00:00Z"), gone("2027-03-22T08:00:00Z")],
        reach: SeriesReach::Window {
            start: at("2027-03-01T00:00:00Z"),
            end: at("2027-04-01T00:00:00Z"),
        },
    };
    let moved = held("2027-03-22T08:00:00Z", "2027-06-01T08:00:00Z");
    let had = std::slice::from_ref(&moved);
    let gone = skipped("2027-03-15T08:00:00Z");
    let apart = wanted("m", &series, &rows, &[], had).apart;
    assert_eq!(apart, [gone.clone(), moved.clone()]);
    // Unless it got a meeting of its own since.
    let apart = wanted("m", &series, &rows, &[moved.slot], had).apart;
    assert_eq!(apart, [gone, skipped("2027-03-22T08:00:00Z")]);
}

#[test]
fn a_row_like_the_rest_of_its_series_is_not_different() {
    let slot = "2027-03-22T08:00:00Z";
    assert!(plan(&mondays(""), vec![row(slot, slot)]).apart.is_empty());
    let mut renamed = row(slot, slot);
    renamed.title = "Other".to_owned();
    assert_eq!(plan(&mondays(""), vec![renamed]).apart.len(), 1);
}

#[test]
fn the_dates_of_whole_days_are_known_by_their_day() {
    let mut series = mondays("");
    series.all_day = true;
    series.tzid = None;
    let clock = by_its_rule("m", &series).repeat.unwrap();
    let dates = slots(series.start, &clock, series.start, at(LATER));
    // Written down at the midnight of another zone.
    let slot = dates[1] - Duration::hours(1);
    series.recurrence.as_mut().unwrap().exceptions = vec![slot];
    let now = plan(&series, Vec::new());
    let found: Vec<_> = now.apart.iter().map(|apart| apart.slot).collect();
    assert_eq!(found, dates[1..2]);
}

/// The old part of a series that was split has the meeting until it is over. The rule and
/// whatever is different behind it stay as they were told.
/// Some day of the year has 23 or 25 hours in most places, and ends at midnight as any other.
#[test]
fn a_long_day_like_the_rest_of_its_series_is_not_different() {
    let clock = device_clock();
    let midnight = |day: u64| {
        let first = chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let day = first + chrono::Days::new(day);
        let wall = day.and_time(chrono::NaiveTime::MIN);
        clock.to_utc(wall, cal_core::WallPolicy::Rfc5545).unwrap()
    };
    let mut series = mondays("");
    series.all_day = true;
    series.tzid = None;
    (series.start, series.end) = (midnight(0), midnight(1));
    series.recurrence = Some(EventRecurrence::new("FREQ=DAILY".into(), Vec::new()));
    let dates = (0..365).map(|day| Event {
        id: override_id("s", midnight(day)),
        recurrence: None,
        start: midnight(day),
        end: midnight(day + 1),
        ..series.clone()
    });
    assert!(plan(&series, dates.collect()).apart.is_empty());
}

#[test]
fn a_meeting_stays_the_one_of_both_parts() {
    let gone = [
        skipped("2027-03-08T08:00:00Z"),
        skipped("2027-04-05T07:00:00Z"),
    ];
    let away = held("2027-04-12T07:00:00Z", "2027-04-13T07:00:00Z");
    let had = BookedMeeting {
        apart: vec![gone[0].clone(), gone[1].clone(), away.clone()],
        ..plan(&mondays(""), Vec::new())
    };
    let part = |apart: &[OccurrenceApart]| BookedMeeting {
        apart: apart.to_vec(),
        ..plan(&mondays(";UNTIL=20270321T225959Z"), Vec::new())
    };
    assert_eq!(until_it_passes(part(&gone[..1]), &had), had);
    // One that takes place again is told, and so is the one behind that does not.
    let again = until_it_passes(part(&[]), &had);
    assert_eq!(again.apart, [gone[1].clone(), away.clone()]);

    // Two hours later, what is different belongs to the dates of that hour.
    let mut later = mondays(";UNTIL=20270321T225959Z");
    later.start += Duration::hours(2);
    later.end += Duration::hours(2);
    let moved = until_it_passes(plan(&later, Vec::new()), &had);
    assert_eq!(
        (moved.start, &moved.repeat),
        (Some(later.start), &had.repeat)
    );
    let there = [
        skipped("2027-04-05T09:00:00Z"),
        held("2027-04-12T09:00:00Z", "2027-04-13T07:00:00Z"),
    ];
    assert_eq!(moved.apart, there);

    // Of the old part a single date may be left.
    let one = BookedMeeting {
        repeat: None,
        ..part(&[])
    };
    assert_eq!(until_it_passes(one, &had), had);
}

/// A meeting that was made as a single one stays that.
#[test]
fn a_single_meeting_of_both_parts_does_not_repeat() {
    let had = BookedMeeting {
        repeat: None,
        ..plan(&mondays(""), Vec::new())
    };
    let part = plan(
        &mondays(";UNTIL=20270321T225959Z"),
        vec![row("2027-03-08T08:00:00Z", "2027-03-09T08:00:00Z")],
    );
    assert_eq!(until_it_passes(part, &had), had);
}

/// A date is found by the rule alone: before the series begins and after it ends there is none.
#[test]
fn a_series_has_the_dates_of_its_rule() {
    let series = mondays(";UNTIL=20270405T215959Z");
    let has = |slot| has_date(&series, at(slot));
    assert!(has("2027-03-01T08:00:00Z"));
    // By the clock of its zone, which went forward meanwhile.
    assert!(has("2027-04-05T07:00:00Z"));
    assert!(!has("2027-04-05T08:00:00Z"));
    assert!(!has("2027-02-22T08:00:00Z"));
    assert!(!has("2027-03-02T08:00:00Z"));
    assert!(!has("2027-04-12T07:00:00Z"));
    let once = Event {
        recurrence: None,
        ..series.clone()
    };
    assert!(!has_date(&once, once.start));
}
