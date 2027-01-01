use serde_json::{json, Value};

use super::*;
use crate::message::spoken::say;
use crate::series_fixture::{at, texts};

const BERLIN: &str = "Europe/Berlin";
const NY: &str = "America/New_York";

fn zone(name: &str) -> Zone {
    Zone::named(name).unwrap()
}

/// Half an hour from `start` on.
fn event(start: &str, fields: Value) -> Event {
    let start = at(start);
    let mut event = json!({
        "id": "e1", "calendar_id": "c1", "title": "Standup",
        "start": start, "end": start + Duration::minutes(30), "all_day": false,
        "reminders": [], "attendees": [],
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
    });
    let all = event.as_object_mut().unwrap();
    all.extend(fields.as_object().unwrap().clone());
    serde_json::from_value(event).unwrap()
}

fn series(start: &str, rrule: &str, skips: &[&str], tzid: Option<&str>) -> Event {
    let skips: Vec<_> = skips.iter().copied().map(at).collect();
    let repeats = json!({ "rrule": rrule, "exceptions": skips });
    event(start, json!({ "recurrence": repeats, "tzid": tzid }))
}

fn place(day: &str, minute: Option<u32>) -> DropPlace {
    let day = day.parse().unwrap();
    DropPlace { day, minute }
}

/// From when to when `event` is, dropped there on a device in Berlin.
fn times(event: &Event, day: &str, minute: Option<u32>) -> Option<Vec<String>> {
    let times = place(day, minute).times_of(event, zone(BERLIN))?;
    Some(texts(&[times.start, times.end]))
}

#[test]
fn it_starts_where_it_was_let_go_and_stays_as_long() {
    let standup = event("2026-06-15 09:00", json!({}));
    for (day, minute, there) in [
        (
            "2026-06-15",
            14 * 60,
            ["2026-06-15 12:00", "2026-06-15 12:30"],
        ),
        (
            "2026-06-18",
            7 * 60 + 30,
            ["2026-06-18 05:30", "2026-06-18 06:00"],
        ),
        // 02:30 does not exist that night.
        (
            "2026-03-29",
            2 * 60 + 30,
            ["2026-03-29 01:30", "2026-03-29 02:00"],
        ),
    ] {
        let there = Some(there.map(String::from).to_vec());
        assert_eq!(times(&standup, day, Some(minute)), there);
    }
}

#[test]
fn where_it_is_already_nothing_moves() {
    let standup = event("2026-06-15 09:00", json!({}));
    assert_eq!(times(&standup, "2026-06-15", None), None);
    assert_eq!(times(&standup, "2026-06-15", Some(11 * 60)), None);
}

#[test]
fn an_all_day_event_has_no_time_to_place() {
    let fields = json!({ "all_day": true, "end": at("2026-06-15 22:00") });
    let day = event("2026-06-14 22:00", fields);
    let there = ["2026-06-17 22:00", "2026-06-18 22:00"].map(String::from);
    for minute in [None, Some(15 * 60)] {
        assert_eq!(times(&day, "2026-06-18", minute), Some(there.to_vec()));
        assert_eq!(times(&day, "2026-06-15", minute), None);
    }
}

/// `series` once its occurrence at `shown` was let go at `day`: its start, its rule, its
/// exceptions, and where that occurrence starts.
fn moved(
    series: &Event,
    shown: &str,
    (day, minute): (&str, Option<u32>),
) -> (String, String, Vec<String>, String) {
    let shown = crate::occurrence_of(series, at(shown), zone(BERLIN));
    let place = place(day, minute);
    let (there, landed) = place
        .moved_series(series, &shown, false, zone(BERLIN))
        .unwrap();
    assert_eq!(there.end - there.start, series.end - series.start);
    let repeats = there.recurrence.unwrap();
    let [start, landed] = [there.start, landed].map(|at| texts(&[at]).remove(0));
    (start, repeats.rrule, texts(&repeats.exceptions), landed)
}

fn expects(
    start: &str,
    rrule: &str,
    skips: &[&str],
    landed: &str,
) -> (String, String, Vec<String>, String) {
    let skips = skips.iter().map(|at| (*at).to_owned()).collect();
    (start.into(), rrule.into(), skips, landed.into())
}

#[test]
fn a_series_moves_as_far_as_its_occurrence() {
    let mondays = series(
        "2026-06-15 07:00",
        "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260831T235959Z",
        &["2026-06-29 07:00"],
        None,
    );
    let to_tuesday = moved(&mondays, "2026-07-06 07:00", ("2026-07-07", None));
    let rule = "FREQ=WEEKLY;BYDAY=TU;UNTIL=20260901T235959Z";
    let there = expects(
        "2026-06-16 07:00",
        rule,
        &["2026-06-30 07:00"],
        "2026-07-07 07:00",
    );
    assert_eq!(to_tuesday, there);
    // An hour and a half later: the days stay, and the end moves along.
    let later = moved(
        &mondays,
        "2026-07-06 07:00",
        ("2026-07-06", Some(10 * 60 + 30)),
    );
    let rule = "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260901T012959Z";
    let there = expects(
        "2026-06-15 08:30",
        rule,
        &["2026-06-29 08:30"],
        "2026-07-06 08:30",
    );
    assert_eq!(later, there);
}

/// Of a changed one that is a whole day now, only the days travel.
#[test]
fn an_occurrence_that_is_a_day_gives_its_series_no_time() {
    let mondays = series("2026-06-15 07:00", "FREQ=WEEKLY;BYDAY=MO", &[], None);
    let day = event(
        "2026-07-05 22:00",
        json!({ "all_day": true, "end": at("2026-07-06 22:00") }),
    );
    let there = place("2026-07-07", Some(10 * 60));
    let there = there.moved_series(&mondays, &day, false, zone(BERLIN));
    assert_eq!(there.unwrap().0.start, at("2026-06-16 07:00"));
}

#[test]
fn its_rule_is_read_on_its_own_clock() {
    // Monday 23:00 there. Two hours later it is Tuesday, and here the same day.
    let far = Some("Pacific/Kiritimati");
    let far = series(
        "2026-06-15 09:00",
        "FREQ=WEEKLY;BYDAY=MO",
        &["2026-06-22 09:00"],
        far,
    );
    let there = moved(&far, "2026-06-15 09:00", ("2026-06-15", Some(13 * 60)));
    let rule = "FREQ=WEEKLY;BYDAY=TU";
    let expected = expects(
        "2026-06-15 11:00",
        rule,
        &["2026-06-22 11:00"],
        "2026-06-15 11:00",
    );
    assert_eq!(there, expected);
    // Dragged in summer time, a series that began in winter keeps its 09:00.
    let mondays = series("2026-01-05 14:00", "FREQ=WEEKLY;BYDAY=MO", &[], Some(NY));
    let there = moved(&mondays, "2026-03-16 13:00", ("2026-03-17", Some(14 * 60)));
    let expected = expects("2026-01-06 14:00", rule, &[], "2026-03-17 13:00");
    assert_eq!(there, expected);
    // From a Friday in winter to a Monday in summer.
    let fridays = series("2026-03-06 14:00", "FREQ=WEEKLY;BYDAY=FR", &[], Some(NY));
    let there = moved(&fridays, "2026-03-13 13:00", ("2026-03-16", None));
    let expected = expects(
        "2026-03-09 13:00",
        "FREQ=WEEKLY;BYDAY=MO",
        &[],
        "2026-03-16 13:00",
    );
    assert_eq!(there, expected);
}

#[test]
fn its_end_moves_with_it() {
    let to_the_minute = "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260831T070000Z";
    let mondays = series("2026-06-15 07:00", to_the_minute, &[], None);
    let (_, rule, ..) = moved(&mondays, "2026-07-06 07:00", ("2026-07-06", Some(600)));
    assert_eq!(rule, "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260831T080000Z");
    // Cut just before the first Monday of winter time, a week earlier in summer time.
    let cut = "FREQ=WEEKLY;BYDAY=MO;UNTIL=20261026T075959Z";
    let mondays = series("2026-09-07 07:00", cut, &[], Some(BERLIN));
    let (_, rule, ..) = moved(&mondays, "2026-09-07 07:00", ("2026-08-31", None));
    assert_eq!(rule, "FREQ=WEEKLY;BYDAY=MO;UNTIL=20261019T065959Z");
}

/// Daily at 02:30 in Berlin, cut at 29 March, which the clock pushed to 03:30 (101b).
#[test]
fn a_series_cut_in_the_spring_gap_keeps_its_nine() {
    let cut = "FREQ=DAILY;UNTIL=20260329T012959Z";
    let nights = series("2026-03-20 01:30", cut, &[], Some(BERLIN));
    let count = |series: &Event| {
        let series = crate::expansion::Series::of(series).unwrap();
        crate::expansion::occurrence_count(&series, zone(BERLIN), 40)
    };
    assert_eq!(count(&nights), Some(9));
    for day in ["2026-03-21", "2026-03-19", "2026-03-27"] {
        let place = place(day, None);
        let moved = place.moved_series(&nights, &nights, false, zone(BERLIN));
        assert_eq!(count(&moved.unwrap().0), Some(9), "{day}");
    }
}

/// An end written as the end of a day of UTC, where that is an instant of the last evening
/// (140a, D1, D4).
#[test]
fn an_end_moves_as_its_own_calendar_reads_it() {
    let rule = "FREQ=DAILY;UNTIL=20261110T235959Z";
    let evenings = series("2026-11-03 00:00", rule, &[], Some(NY));
    let earlier = place("2026-11-03", Some(0));
    for (by_date, until) in [(true, "20261111T035959Z"), (false, "20261110T225958Z")] {
        let moved = earlier.moved_series(&evenings, &evenings, by_date, zone(BERLIN));
        let rule = moved.unwrap().0.recurrence.unwrap().rrule;
        assert_eq!(rule, format!("FREQ=DAILY;UNTIL={until}"));
    }
}

/// Late on the day before the clocks here change, and two days on: a series on the clock of
/// UTC moves by two days, never by the count that would meet the day it was let go on.
#[test]
fn a_series_moves_by_the_days_it_was_dragged() {
    let nights = series("2026-03-28 22:30", "FREQ=DAILY;COUNT=20", &[], None);
    let (start, .., landed) = moved(&nights, "2026-03-28 22:30", ("2026-03-30", None));
    assert_eq!([start.as_str(), &landed], ["2026-03-30 22:30"; 2]);
    let said = place("2026-03-30", None).moved_words(&nights, at(&landed), zone(BERLIN));
    let expected = "„Standup“ auf 31. März 2026 verschoben, auf deinem Gerät jetzt um 00:30.";
    assert_eq!(say("de", &said.into()), expected);
}

#[test]
fn it_says_when_it_starts_where_that_is_not_plain() {
    let standup = event("2026-03-07 17:00", json!({ "tzid": NY }));
    let day = json!({ "all_day": true, "end": at("2026-03-07 23:00") });
    let day = event("2026-03-06 23:00", day);
    for (event, minute, said) in [
        (
            &standup,
            None,
            " verschoben, auf deinem Gerät jetzt um 17:00.",
        ),
        (&standup, Some(570), " um 09:30 verschoben."),
        (&day, Some(570), " verschoben."),
    ] {
        let place = place("2026-03-08", minute);
        let there = place.times_of(event, zone(BERLIN)).unwrap();
        let words = place.moved_words(event, there.start, zone(BERLIN));
        let expected = format!("„Standup“ auf 8. März 2026{said}");
        assert_eq!(say("de", &words.into()), expected);
    }
}

#[test]
fn only_what_can_go_there_is_offered() {
    let choices = |question: &Question| {
        let ids = question.choices.iter().map(|choice| choice.id.clone());
        ids.collect::<Vec<_>>()
    };
    let asks = ask_along("Standup", None, true);
    assert_eq!(choices(&asks), ["occurrence", "series"]);
    assert!(say("de", &asks.text).contains("die ganze Serie verschieben?"));

    let second = series("2026-06-08 07:00", "FREQ=MONTHLY;BYDAY=2MO", &[], None);
    let moved = place("2026-06-09", None).moved_series(&second, &second, false, zone(BERLIN));
    let why = moved.unwrap_err();
    assert_eq!(why, ShiftRefusal::OrdinalWeekday);
    let asks = ask_along("Standup", Some(why), false);
    assert_eq!(choices(&asks), ["occurrence"]);
    assert!(say("de", &asks.text).contains("gezählten Wochentag"));
    let stays = stays_words("Standup", why);
    assert!(say("de", &stays.into()).ends_with("Es wurde nichts verschoben."));
}

/// The texts take every slot they are given and no more.
#[test]
fn every_refusal_has_its_words() {
    use ShiftRefusal::*;
    for why in [
        Unreadable,
        OrdinalWeekday,
        SetPosition,
        YearDay,
        WeekNumber,
        TimeOfDay,
        NegativeMonthDay,
        MonthEnd,
        LimitedMonths,
        LeapDay,
        UnknownPart,
    ] {
        assert!(!say("en", &why.reason().into()).is_empty());
    }
}
