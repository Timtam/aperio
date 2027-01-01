use super::*;
use crate::series_fixture::{
    at, cancelled, changed, foreign, mondays, read_rows, repeating, text, GivenRow,
};

const CUT: &str = "2026-08-24 08:00";

fn berlin() -> Zone {
    Zone::named("Europe/Berlin").unwrap()
}

fn placed(place: &str) -> Placed {
    Placed {
        at: at(place),
        all_day: false,
    }
}

fn a_day(place: &str) -> Placed {
    Placed {
        all_day: true,
        ..placed(place)
    }
}

fn first(master: &GivenRow, rows: &[GivenRow]) -> Option<String> {
    first_occurrence_from(&master.read(), at(CUT), &read_rows(rows), berlin()).map(text)
}

#[test]
fn the_first_one_left_is_the_one_not_over_yet() {
    assert_eq!(first(&mondays(), &[]).as_deref(), Some(CUT));
    // 07:45 to 09:00, for the walk over.
    let mut earlier = repeating("FREQ=WEEKLY", "2026-08-03 07:45");
    earlier.end = at("2026-08-03 09:00");
    assert_eq!(first(&earlier, &[]).as_deref(), Some("2026-08-24 07:45"));
    let fortnightly = mondays().by("FREQ=WEEKLY;INTERVAL=2");
    assert_eq!(
        first(&fortnightly, &[]).as_deref(),
        Some("2026-08-31 08:00")
    );
    let rare = mondays().by("FREQ=YEARLY;INTERVAL=3;COUNT=5");
    assert_eq!(first(&rare, &[]).as_deref(), Some("2029-08-03 08:00"));
    assert_eq!(first(&mondays().by("FREQ=WEEKLY;COUNT=2"), &[]), None);
}

/// The first one had 23 hours, and this one ends at midnight all the same.
#[test]
fn a_day_is_over_at_midnight() {
    let mut days = repeating("FREQ=WEEKLY", "2026-03-28 23:00").of_days();
    days.end = at("2026-03-29 22:00");
    let left = |from| first_occurrence_from(&days.read(), at(from), &[], berlin()).map(text);
    assert_eq!(
        left("2026-04-05 21:30").as_deref(),
        Some("2026-04-04 22:00")
    );
    assert_eq!(
        left("2026-04-05 22:00").as_deref(),
        Some("2026-04-11 22:00")
    );
}

#[test]
fn a_single_event_is_its_only_occurrence() {
    let single = |start| repeating("", start).once();
    assert_eq!(first(&single(CUT), &[]).as_deref(), Some(CUT));
    assert_eq!(first(&single("2026-08-24 07:00"), &[]), None, "just over");
}

/// Exchange has the place of a changed one among the exceptions: read by these alone a
/// copy was cut a week late (141).
#[test]
fn what_is_left_is_what_is_shown() {
    let listed = mondays().without(&[CUT]);
    assert_eq!(first(&listed, &[changed(CUT)]).as_deref(), Some(CUT));
    let next = Some("2026-08-31 08:00");
    assert_eq!(first(&listed, &[]).as_deref(), next);
    assert_eq!(first(&mondays(), &[cancelled(CUT)]).as_deref(), next);
    let other = foreign(cancelled(CUT));
    assert_eq!(first(&mondays(), &[other]).as_deref(), Some(CUT));
}

fn pair(master: &GivenRow, slot: Placed, rows: &[GivenRow]) -> Option<(String, Option<usize>)> {
    let paired = paired_occurrence(&master.read(), slot, &read_rows(rows), berlin());
    paired.map(|paired| (text(paired.slot), paired.row))
}

#[test]
fn the_nearest_within_half_a_day_stands_for_it() {
    let slot = |start: &str| {
        let master = repeating("FREQ=WEEKLY", start);
        pair(&master, placed(CUT), &[]).map(|(slot, _)| slot)
    };
    assert_eq!(slot("2026-08-03 08:00").as_deref(), Some(CUT));
    assert_eq!(
        slot("2026-08-03 07:45").as_deref(),
        Some("2026-08-24 07:45")
    );
    assert_eq!(
        slot("2026-08-03 19:59").as_deref(),
        Some("2026-08-24 19:59")
    );
    assert_eq!(slot("2026-08-03 20:00"), None);

    let twice = "FREQ=DAILY;BYHOUR=2,14;BYMINUTE=0;BYSECOND=0";
    let twice = repeating(twice, "2026-08-03 02:00");
    let near = |place| pair(&twice, placed(place), &[]).map(|(slot, _)| slot);
    assert_eq!(
        near(CUT).as_deref(),
        Some("2026-08-24 02:00"),
        "the earlier"
    );
    assert_eq!(
        near("2026-08-24 09:00").as_deref(),
        Some("2026-08-24 14:00")
    );
}

#[test]
fn nothing_stands_for_it_where_the_copy_has_none() {
    let is_none = |master: GivenRow, rows: &[GivenRow]| pair(&master, placed(CUT), rows).is_none();
    assert!(is_none(mondays().by("FREQ=WEEKLY;INTERVAL=2"), &[]));
    assert!(is_none(
        mondays().by("FREQ=WEEKLY;UNTIL=20260818T000000Z"),
        &[]
    ));
    assert!(is_none(mondays().once(), &[]));
    // Deleted: the one of that evening is another appointment (K11).
    let twice = mondays().by("FREQ=DAILY;BYHOUR=8,19;BYMINUTE=0;BYSECOND=0");
    for master in [mondays(), twice] {
        assert!(is_none(master.clone(), &[cancelled(CUT)]));
        assert!(is_none(master.without(&[CUT]), &[]));
    }
}

#[test]
fn it_names_the_row_kept_for_it() {
    let listed = mondays().without(&[CUT]);
    let rows = [
        foreign(changed(CUT)),
        changed("2026-08-31 08:00"),
        changed(CUT),
    ];
    let paired = pair(&listed, placed(CUT), &rows);
    assert_eq!(paired, Some((CUT.into(), Some(2))));
}

/// 15:00 on Monday is that Monday's, though Tuesday's midnight is nearer.
#[test]
fn a_day_and_a_time_pair_by_the_day_on_this_device() {
    let days = repeating("FREQ=DAILY", "2026-08-02 22:00").of_days();
    for time in ["2026-08-24 13:00", "2026-08-23 23:00"] {
        let paired = pair(&days, placed(time), &[]);
        assert_eq!(paired, Some(("2026-08-23 22:00".into(), None)), "{time}");
    }
    let evenings = repeating("FREQ=WEEKLY", "2026-08-03 20:00");
    let monday = pair(&evenings, a_day("2026-08-23 22:00"), &[]);
    assert_eq!(monday, Some(("2026-08-24 20:00".into(), None)));
    assert_eq!(pair(&evenings, a_day("2026-08-24 22:00"), &[]), None);
    // A day may be spelled hours away from its midnight (95).
    let monday = pair(&evenings, a_day("2026-08-24 00:00"), &[]);
    assert_eq!(monday, Some(("2026-08-24 20:00".into(), None)));
    let west = Zone::named("America/New_York").unwrap();
    assert_eq!(
        a_day("2026-08-24 00:00").day(west).to_string(),
        "2026-08-24"
    );
}

fn span([start, end]: [&str; 2]) -> EventTimes {
    EventTimes {
        start: at(start),
        end: at(end),
    }
}

fn timed(times: [&str; 2], tzid: Option<&str>) -> TimesOnClock {
    TimesOnClock {
        times: span(times),
        all_day: false,
        tzid: tzid.map(str::to_owned),
    }
}

fn of_days(times: [&str; 2]) -> TimesOnClock {
    TimesOnClock {
        all_day: true,
        ..timed(times, None)
    }
}

#[test]
fn on_another_day_it_keeps_its_kind() {
    let day = "2026-10-26".parse().unwrap();
    let nine = timed(["2026-10-19 07:00", "2026-10-19 08:00"], None);
    let moved = nine.on_day(day, berlin());
    assert_eq!(moved, span(["2026-10-26 08:00", "2026-10-26 09:00"]));
    // Three days, one of them an hour longer.
    let days = of_days(["2026-10-23 22:00", "2026-10-26 23:00"]);
    let moved = days.on_day(day, berlin());
    assert_eq!(moved, span(["2026-10-25 23:00", "2026-10-28 23:00"]));
    let none = of_days(["2026-10-23 22:00", "2026-10-23 22:00"]);
    let moved = none.on_day(day, berlin());
    assert_eq!(moved, span(["2026-10-25 23:00", "2026-10-26 23:00"]));
}

#[test]
fn a_copy_changes_its_kind_as_far_from_the_event_as_it_was() {
    let goes = |cut, before, after: &TimesOnClock| kind_changed_onto(cut, before, after, berlin());
    // 00:15 for a meeting at 23:45 the evening before: one appointment, one day.
    let after = of_days(["2026-08-23 22:00", "2026-08-24 22:00"]);
    let evening = placed("2026-08-24 21:45");
    let moved = goes(placed("2026-08-24 22:15"), evening, &after);
    assert_eq!(moved, after.times);
    // A week later, a week later.
    let moved = goes(placed("2026-08-31 21:45"), evening, &after);
    assert_eq!(moved, span(["2026-08-30 22:00", "2026-08-31 22:00"]));
    // From days to a time: by the days they name.
    let after = timed(["2026-08-25 07:00", "2026-08-25 08:00"], None);
    let moved = goes(a_day("2026-08-24 22:00"), a_day("2026-08-23 22:00"), &after);
    assert_eq!(moved, span(["2026-08-26 07:00", "2026-08-26 08:00"]));
}
