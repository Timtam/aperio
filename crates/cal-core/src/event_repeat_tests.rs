use serde_json::json;

use super::*;
use crate::message::spoken::say;

fn day(text: &str) -> NaiveDate {
    text.parse().expect("a day")
}

/// A calendar that keeps everything, for an event that starts on `first`.
fn from(first: &str) -> RepeatGiven {
    serde_json::from_value(json!({ "first": first })).expect("a repeat's facts")
}

fn of(rrule: &str) -> EventRepeat {
    EventRepeat::of(Some(rrule), None)
}

fn changed(rrule: &str, change: EventRepeatChange, given: &RepeatGiven) -> String {
    of(rrule).with(change, given).rrule.expect("a rule")
}

/// Exchange: no interval for a year, and no fifth weekday of a month.
fn exchange(first: &str) -> RepeatGiven {
    let given = json!({ "first": first, "takes": {
        "interval_frequencies": ["daily", "weekly", "monthly"],
        "fifth_weekday": false,
    }});
    serde_json::from_value(given).expect("a repeat's facts")
}

fn words(shown: &EventRepeatShown) -> Vec<String> {
    let said = shown.days.iter().map(|day| {
        let words = say("de", &day.words);
        let lost = if day.kept { "" } else { " (geht nicht)" };
        let chosen = if day.is_chosen { "*" } else { "" };
        format!("{chosen}{words}{lost}")
    });
    said.collect()
}

#[test]
fn a_rule_nobody_touched_stays_to_the_letter() {
    for rule in [
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE",
        "RRULE:FREQ=DAILY;INTERVAL=1",
        "FREQ=HOURLY",
        "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
        "no rule",
    ] {
        assert_eq!(of(rule).rrule.as_deref(), Some(rule));
    }
    for nothing in [None, Some(""), Some("  ")] {
        assert_eq!(EventRepeat::of(nothing, None), EventRepeat::default());
    }
}

#[test]
fn the_fields_hold_what_the_rule_says() {
    let read = of("FREQ=WEEKLY;INTERVAL=3;BYDAY=FR,MO;WKST=SU;COUNT=5");
    assert_eq!(read.frequency, Some(RecurrenceFrequency::Weekly));
    assert_eq!((read.interval, read.count), (3, 5));
    assert_eq!(read.weekdays, [Weekday::Monday, Weekday::Friday]);
    assert_eq!(read.week_start, Some(Weekday::Sunday));
    assert_eq!(read.ends, RepeatEnds::After);

    let falls = |rule| of(rule).day.falls;
    let on = |nth, weekday| FallsOn::Weekday { nth, weekday };
    assert_eq!(
        falls("FREQ=MONTHLY;BYMONTHDAY=15"),
        FallsOn::Day { day: 15 }
    );
    assert_eq!(
        falls("FREQ=MONTHLY;BYMONTHDAY=-1"),
        FallsOn::Day { day: -1 }
    );
    assert_eq!(falls("FREQ=MONTHLY;BYDAY=3WE"), on(3, Weekday::Wednesday));
    assert_eq!(falls("FREQ=MONTHLY;BYDAY=-1FR"), on(-1, Weekday::Friday));
    assert_eq!(falls("FREQ=MONTHLY"), FallsOn::Start);
    let march = of("FREQ=YEARLY;BYMONTH=3;BYDAY=1FR").day;
    assert_eq!(
        (march.month, march.falls),
        (Some(3), on(1, Weekday::Friday))
    );

    let ends = of("FREQ=DAILY;UNTIL=20260530T235959Z");
    assert_eq!(ends.ends, RepeatEnds::OnDate);
    assert_eq!(ends.until, Some(day("2026-05-30")));
    // Both are forbidden together, and some write them. The number is what is shown.
    assert_eq!(
        of("FREQ=DAILY;COUNT=2;UNTIL=20260530").ends,
        RepeatEnds::After
    );
}

#[test]
fn a_change_keeps_the_rest() {
    let given = from("2026-11-02");
    let every = |rule, interval| changed(rule, EventRepeatChange::Interval(interval), &given);
    for (rule, after) in [
        (
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,TU;WKST=SU",
            "FREQ=WEEKLY;INTERVAL=3;BYDAY=TU,SU;WKST=SU",
        ),
        ("RRULE:FREQ=DAILY", "FREQ=DAILY;INTERVAL=3"),
        (
            "FREQ=MONTHLY;BYDAY=3WE;COUNT=10",
            "FREQ=MONTHLY;INTERVAL=3;BYDAY=3WE;COUNT=10",
        ),
        (
            "FREQ=YEARLY;BYMONTH=3;BYDAY=-1FR",
            "FREQ=YEARLY;INTERVAL=3;BYMONTH=3;BYDAY=-1FR",
        ),
        ("FREQ=YEARLY;BYMONTH=3", "FREQ=YEARLY;INTERVAL=3;BYMONTH=3"),
    ] {
        assert_eq!(every(rule, 3), after);
    }
    // An end nobody changed is not spelled anew, whoever wrote it.
    for until in ["20261102T075959Z", "20261031", "20261031T090000", "soon"] {
        assert_eq!(
            changed(
                &format!("FREQ=DAILY;UNTIL={until}"),
                EventRepeatChange::Interval(2),
                &from("2026-11-24")
            ),
            format!("FREQ=DAILY;INTERVAL=2;UNTIL={until}")
        );
    }
}

#[test]
fn a_rule_that_names_no_day_takes_the_one_of_its_start() {
    let given = from("2026-11-24");
    let to = |frequency| EventRepeatChange::Frequency(Some(frequency));
    let monthly = EventRepeat::default().with(to(RecurrenceFrequency::Monthly), &given);
    // It is written only once you choose it: a start that still moves takes it along.
    assert_eq!(monthly.rrule.as_deref(), Some("FREQ=MONTHLY"));
    let chosen = |repeat: &EventRepeat, given| {
        let days = repeat.shown(given).days;
        days.into_iter().find(|day| day.is_chosen).unwrap().day
    };
    let day = RepeatDay {
        month: None,
        falls: FallsOn::Day { day: 24 },
    };
    assert_eq!(chosen(&monthly, &given), day);
    let later = from("2026-11-27");
    assert_eq!(chosen(&monthly, &later).falls, FallsOn::Day { day: 27 });
    let monthly = monthly.with(EventRepeatChange::Day(day), &given);
    assert_eq!(monthly.rrule.as_deref(), Some("FREQ=MONTHLY;BYMONTHDAY=24"));
    // In a year it names its month as well: without one it would be on that day of each.
    let yearly = monthly.with(to(RecurrenceFrequency::Yearly), &given);
    assert_eq!(
        yearly.rrule.as_deref(),
        Some("FREQ=YEARLY;BYMONTH=11;BYMONTHDAY=24")
    );
    // It does not remember the day once another one counts.
    let weekly = yearly.with(to(RecurrenceFrequency::Weekly), &given);
    let monthly = weekly.with(to(RecurrenceFrequency::Monthly), &from("2026-12-03"));
    assert_eq!(monthly.rrule.as_deref(), Some("FREQ=MONTHLY"));
    let none = monthly.with(EventRepeatChange::Frequency(None), &given);
    assert_eq!(none.rrule, None);
}

#[test]
fn the_days_offered_are_those_of_the_start_and_its_own() {
    let shown = |rule, first| words(&of(rule).shown(&from(first)));
    assert_eq!(
        shown("FREQ=MONTHLY", "2026-11-24"),
        ["*am 24.", "am vierten Dienstag", "am letzten Dienstag"]
    );
    assert_eq!(
        shown("FREQ=MONTHLY;BYDAY=3WE", "2024-05-15"),
        ["am 15.", "*am dritten Mittwoch"]
    );
    assert_eq!(
        shown("FREQ=YEARLY;BYMONTH=11;BYDAY=-1TU", "2026-11-24"),
        [
            "am 24. November",
            "am vierten Dienstag im November",
            "*am letzten Dienstag im November"
        ]
    );
    // One it was given elsewhere is said as it is, not as that of its start.
    assert_eq!(
        shown("FREQ=MONTHLY;BYMONTHDAY=-1", "2026-11-10"),
        ["am 10.", "am zweiten Dienstag", "*am letzten Tag"]
    );
    assert_eq!(
        shown("FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=10", "2026-11-10"),
        [
            "am 10. November",
            "am zweiten Dienstag im November",
            "*am 10. März"
        ]
    );
    assert_eq!(shown("FREQ=WEEKLY", "2026-11-24"), [""; 0]);
    let picked = of("FREQ=MONTHLY").shown(&from("2026-11-24")).days[2].day;
    assert_eq!(
        changed(
            "FREQ=MONTHLY",
            EventRepeatChange::Day(picked),
            &from("2026-11-24")
        ),
        "FREQ=MONTHLY;BYDAY=-1TU"
    );
}

#[test]
fn what_a_calendar_does_not_keep_is_said() {
    let hint = |note: Option<Sentence>| match note {
        Some(Sentence::Key { key, .. }) => key.rsplit('.').next().map(str::to_owned),
        _ => None,
    };
    // Friday, 29 May 2026 is the fifth and the last.
    let given = exchange("2026-05-29");
    let fifth = of("FREQ=MONTHLY;BYDAY=5FR").shown(&given);
    assert_eq!(
        words(&fifth),
        [
            "am 29.",
            "*am fünften Freitag (geht nicht)",
            "am letzten Freitag"
        ]
    );
    assert_eq!(hint(fifth.days_note).as_deref(), Some("unsupportedHint"));
    let last = of("FREQ=MONTHLY;BYDAY=-1FR").shown(&given);
    assert_eq!(hint(last.days_note), None);
    let fixed: RepeatGiven = serde_json::from_value(json!({
        "first": "2026-05-29",
        "takes": { "relative_monthly": false, "frequencies": ["weekly", "monthly"] },
    }))
    .unwrap();
    let shown = of("FREQ=MONTHLY;BYMONTHDAY=29").shown(&fixed);
    assert_eq!(
        hint(shown.days_note).as_deref(),
        Some("relativeUnsupportedHint")
    );
    let kept: Vec<_> = shown.frequencies.iter().map(|it| it.kept).collect();
    assert_eq!(kept, [false, true, true, false]);
}

#[test]
fn an_interval_comes_back_after_a_frequency_that_takes_none() {
    let given = exchange("2026-05-29");
    let to = |frequency| EventRepeatChange::Frequency(Some(frequency));
    let yearly = of("FREQ=WEEKLY;INTERVAL=2").with(to(RecurrenceFrequency::Yearly), &given);
    assert_eq!(yearly.rrule.as_deref(), Some("FREQ=YEARLY"));
    let daily = yearly.clone().with(to(RecurrenceFrequency::Daily), &given);
    assert_eq!(daily.rrule.as_deref(), Some("FREQ=DAILY;INTERVAL=2"));
    let once = yearly
        .with(EventRepeatChange::Ends(RepeatEnds::Never), &given)
        .with(to(RecurrenceFrequency::Daily), &given);
    assert_eq!(once.rrule.as_deref(), Some("FREQ=DAILY"));
}

#[test]
fn an_interval_its_calendar_does_not_keep_can_only_go_back() {
    let interval = |rule: &str, given: &RepeatGiven| {
        let shown = of(rule).shown(given).interval.expect("an interval");
        (shown.is_open, shown.note.is_some())
    };
    let given = exchange("2026-05-29");
    assert_eq!(interval("FREQ=WEEKLY;INTERVAL=2", &given), (true, false));
    assert_eq!(interval("FREQ=YEARLY;INTERVAL=2", &given), (true, true));
    assert_eq!(interval("FREQ=YEARLY", &given), (false, true));
    // A 1 would not help where it keeps no such series at all.
    let none = serde_json::from_value(json!({ "first": "2026-05-29", "takes": {
        "frequencies": [], "interval_frequencies": [],
    }}));
    let none = none.unwrap();
    assert_eq!(interval("FREQ=WEEKLY;INTERVAL=2", &none), (false, true));
}

#[test]
fn an_end_on_a_date_begins_with_the_tenth_turn() {
    let on_date = EventRepeatChange::Ends(RepeatEnds::OnDate);
    let until = |rule, first| of(rule).with(on_date.clone(), &from(first)).until;
    assert_eq!(
        until("FREQ=WEEKLY;BYDAY=MO", "2026-11-02"),
        Some(day("2027-01-04"))
    );
    assert_eq!(until("FREQ=DAILY", "2026-11-02"), Some(day("2026-11-11")));
    // Months without a 31st are none of its turns.
    assert_eq!(
        until("FREQ=MONTHLY;BYMONTHDAY=31", "2026-10-31"),
        Some(day("2028-01-31"))
    );
    let given = from("2026-11-02");
    assert_eq!(
        changed("FREQ=DAILY", on_date.clone(), &given),
        "FREQ=DAILY;UNTIL=20261111T235959Z"
    );
    // One that was chosen before is there again, but for one before its start.
    let never = of("FREQ=DAILY;UNTIL=20261220T100000Z")
        .with(EventRepeatChange::Ends(RepeatEnds::Never), &given);
    assert_eq!(never.rrule.as_deref(), Some("FREQ=DAILY"));
    let again = |first| never.clone().with(on_date.clone(), &from(first)).rrule;
    assert_eq!(
        again("2026-11-02").as_deref(),
        Some("FREQ=DAILY;UNTIL=20261220T100000Z")
    );
    assert_eq!(
        again("2027-01-01").as_deref(),
        Some("FREQ=DAILY;UNTIL=20270110T235959Z")
    );
}

#[test]
fn the_controls_say_whether_they_show_all_of_a_rule() {
    let given = from("2026-11-02");
    let whole = |rule| of(rule).is_whole();
    for rule in [
        "FREQ=WEEKLY;WKST=MO;BYDAY=WE,TU",
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,TU;WKST=SU",
        "RRULE:FREQ=DAILY;INTERVAL=1",
        "freq=weekly;byday=mo",
        "FREQ=DAILY;UNTIL=20261031",
        "FREQ=MONTHLY;BYMONTHDAY=-1",
        "FREQ=YEARLY;BYMONTH=3",
    ] {
        assert!(whole(rule), "{rule}");
    }
    assert!(EventRepeat::default().is_whole());
    for rule in [
        "FREQ=HOURLY",
        "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
        "FREQ=WEEKLY;BYDAY=MO;BYWEEKNO=3",
        "FREQ=MONTHLY;BYDAY=MO",
        "FREQ=MONTHLY;BYMONTHDAY=1,15",
        "FREQ=YEARLY;BYDAY=20MO",
        "FREQ=DAILY;COUNT=2;UNTIL=20261031",
        "no rule",
    ] {
        assert!(!whole(rule), "{rule}");
    }
    let typed = of("FREQ=DAILY").with(EventRepeatChange::Until(day("2026-12-01")), &given);
    assert!(typed.is_whole());
}

/// Daily in New York at 19:00 in winter, midnight on UTC: through 10 November is until
/// 04:59:59 of the 11th.
mod on_the_clock_of_a_series {
    use super::*;

    fn new_york(start: &str) -> EndClock {
        serde_json::from_value(json!({
            "start": start, "all_day": false,
            "tzid": "America/New_York", "device": "Europe/Berlin",
        }))
        .expect("a clock")
    }

    fn given(clock: &EndClock) -> RepeatGiven {
        RepeatGiven {
            clock: Some(clock.clone()),
            ..from("2026-11-02")
        }
    }

    fn typed(rule: &str, on: &str, clock: &EndClock) -> Option<String> {
        let repeat = EventRepeat::of(Some(rule), Some(clock));
        let repeat = repeat.with(EventRepeatChange::Ends(RepeatEnds::OnDate), &given(clock));
        let repeat = repeat.with(EventRepeatChange::Until(day(on)), &given(clock));
        repeat.rrule
    }

    #[test]
    fn its_end_is_the_last_day_there() {
        let clock = new_york("2026-11-03T00:00:00Z");
        let read = |rule| EventRepeat::of(Some(rule), Some(&clock));
        let repeat = read("FREQ=DAILY;UNTIL=20261111T045959Z");
        assert_eq!(repeat.until, Some(day("2026-11-10")));
        let twice = repeat.with(EventRepeatChange::Interval(2), &given(&clock));
        assert_eq!(
            twice.rrule.as_deref(),
            Some("FREQ=DAILY;INTERVAL=2;UNTIL=20261111T045959Z")
        );
        // One that is read as a cut stays one until its day is typed.
        let cut = read("FREQ=DAILY;UNTIL=20261110T235959Z");
        assert_eq!(cut.until, Some(day("2026-11-09")));
        let typed = cut.with(EventRepeatChange::Until(day("2026-11-10")), &given(&clock));
        assert_eq!(
            typed.rrule.as_deref(),
            Some("FREQ=DAILY;UNTIL=20261111T045959Z")
        );
    }

    #[test]
    fn a_day_you_type_is_written_through_that_day() {
        let at_seven = new_york("2026-11-03T00:00:00Z");
        assert_eq!(
            typed("FREQ=DAILY", "2026-11-10", &at_seven).as_deref(),
            Some("FREQ=DAILY;UNTIL=20261111T045959Z")
        );
        let at_six = new_york("2026-11-02T23:00:00Z");
        assert_eq!(
            typed("FREQ=DAILY", "2026-11-10", &at_six).as_deref(),
            Some("FREQ=DAILY;UNTIL=20261110T235959Z")
        );
        let days = EndClock {
            all_day: true,
            tzid: None,
            ..at_seven
        };
        assert_eq!(
            typed("FREQ=DAILY;UNTIL=20261110T235959Z", "2026-11-12", &days).as_deref(),
            Some("FREQ=DAILY;UNTIL=20261112T235959Z")
        );
    }
}
