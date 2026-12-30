use super::*;
use crate::event_zone_form::EdgeMove;
use crate::message::spoken::say;

const START: ZoneEdge = ZoneEdge::Start;
const END: ZoneEdge = ZoneEdge::End;

fn zone(name: &str) -> EdgeClock {
    EdgeClock::Zone {
        tzid: Some(name.to_owned()),
    }
}

fn berlin() -> EdgeClock {
    zone("Europe/Berlin")
}

fn new_york() -> EdgeClock {
    zone("America/New_York")
}

fn device() -> Zone {
    Zone::named("Europe/Berlin").unwrap()
}

fn at(text: &str) -> DateTime<Utc> {
    text.parse().unwrap()
}

fn field(text: &str) -> TypedTime {
    let (date, time) = text.split_once(' ').unwrap();
    TypedTime {
        date: date.to_owned(),
        time: time.to_owned(),
        ..TypedTime::default()
    }
}

/// Typed by hand.
fn typed(start: &str, end: &str, clocks: [EdgeClock; 2]) -> TypedTimes {
    let [start_clock, end_clock] = clocks;
    TypedTimes {
        start: field(start),
        end: field(end),
        start_clock,
        end_clock,
    }
}

fn in_berlin(start: &str, end: &str) -> TypedTimes {
    typed(start, end, [berlin(), berlin()])
}

fn stored(start: &str, end: &str, clocks: [EdgeClock; 2]) -> TypedTimes {
    TypedTimes::showing([at(start), at(end)], clocks, device())
}

fn text(field: &TypedTime) -> String {
    format!("{} {}", field.date, field.time)
}

fn both(times: &TypedTimes) -> [String; 2] {
    [text(&times.start), text(&times.end)]
}

fn change(times: &TypedTimes, edge: ZoneEdge, part: TimePart, value: &str) -> TypedTimes {
    times.with(edge, part, value.to_owned(), false, device())
}

fn moment(times: &TypedTimes, edge: ZoneEdge) -> Option<DateTime<Utc>> {
    times.read(edge, device()).at()
}

fn onto(
    times: &TypedTimes,
    start: Option<EdgeClock>,
    end: Option<EdgeClock>,
    keep: KeepMode,
) -> TypedTimes {
    let to = |clock: Option<EdgeClock>| clock.map(|clock| EdgeMove { clock, keep });
    let moves = EdgeMoves {
        start: to(start),
        end: to(end),
    };
    times.moved(&moves, device())
}

fn all_onto(times: &TypedTimes, clock: EdgeClock) -> TypedTimes {
    onto(times, Some(clock.clone()), Some(clock), KeepMode::Instants)
}

#[test]
fn a_field_stands_for_the_moment_it_shows() {
    let times = stored(
        "2026-11-02T08:00:30Z",
        "2026-11-02T13:00:00Z",
        [berlin(), new_york()],
    );
    assert_eq!(both(&times), ["2026-11-02 09:00", "2026-11-02 08:00"]);
    assert_eq!(moment(&times, START), Some(at("2026-11-02T08:00:30Z")));

    // Paris was nine minutes and some seconds ahead until 1911.
    let paris = zone("Europe/Paris");
    let old = stored(
        "1900-01-01T00:00:00Z",
        "1900-01-01T00:00:00Z",
        [paris.clone(), paris],
    );
    assert_eq!(text(&old.start), "1900-01-01 00:09");
    assert_eq!(moment(&old, START), Some(at("1900-01-01T00:00:00Z")));

    for name in ["Etc/UTC", "Pacific Standard Time"] {
        let times = stored(
            "2026-07-01T00:00:00Z",
            "2026-07-01T01:00:00Z",
            [zone(name), zone(name)],
        );
        assert_eq!(text(&times.start), "2026-07-01 00:00");
    }
}

#[test]
fn an_hour_shown_twice_is_the_one_it_was_or_the_first() {
    // The second 02:30.
    let times = stored(
        "2026-10-25T01:30:00Z",
        "2026-10-25T02:30:00Z",
        [berlin(), berlin()],
    );
    assert_eq!(text(&times.start), "2026-10-25 02:30");
    assert_eq!(moment(&times, START), Some(at("2026-10-25T01:30:00Z")));
    // A picker only confirmed changes nothing.
    assert_eq!(change(&times, START, TimePart::Time, "02:30"), times);
    let typed = in_berlin("2026-10-25 02:30", "2026-10-25 04:00");
    assert_eq!(moment(&typed, START), Some(at("2026-10-25T00:30:00Z")));
}

#[test]
fn a_time_the_clock_skips_stands_for_no_moment() {
    let times = in_berlin("2027-03-28 02:30", "2027-03-28 04:00");
    assert_eq!(moment(&times, START), None);
    let said = say("de", &times.gap(START, device()).unwrap());
    let expected = "02:30 gibt es am 28. März 2027 in Berlin nicht: Die Uhren werden \
                    vorgestellt. Wähle eine andere Uhrzeit.";
    assert_eq!(said, expected);
    assert_eq!(times.gap(END, device()), None);
    // On the clock of the device too.
    let here = TypedTimes {
        start_clock: EdgeClock::Device,
        ..times
    };
    assert_eq!(say("de", &here.gap(START, device()).unwrap()), expected);
}

#[test]
fn half_a_value_stands_for_nothing() {
    for half in [
        " 09:00",
        "2026-11-02 ",
        "2026-02-30 09:00",
        "2026-11-02 9:00",
    ] {
        let times = in_berlin(half, "2026-11-02 10:00");
        assert_eq!(times.read(START, device()), TimeRead::Unread, "{half}");
        assert_eq!(times.gap(START, device()), None);
    }
}

#[test]
fn the_end_goes_along_with_the_start() {
    // From winter to summer time, 11 hours; a day earlier they end at seven.
    let night = in_berlin("2027-03-27 20:00", "2027-03-28 08:00");
    let earlier = change(&night, START, TimePart::Date, "2027-03-26");
    assert_eq!(both(&earlier), ["2027-03-26 20:00", "2027-03-27 07:00"]);

    let next = in_berlin("2027-03-27 09:00", "2027-03-27 10:00");
    let next = change(&next, START, TimePart::Date, "2027-03-28");
    assert_eq!(text(&next.end), "2027-03-28 10:00");

    // Only New York goes back an hour that night.
    let two = stored(
        "2026-10-31T13:00:00Z",
        "2026-10-31T14:00:00Z",
        [berlin(), new_york()],
    );
    let two = change(&two, START, TimePart::Date, "2026-11-01");
    assert_eq!(text(&two.end), "2026-11-01 09:00");
    assert_eq!(moment(&two, END), Some(at("2026-11-01T14:00:00Z")));
}

#[test]
fn a_skipped_start_moves_the_end_as_if_it_were_there() {
    let times = in_berlin("2027-03-28 01:30", "2027-03-28 03:30");
    let skipped = change(&times, START, TimePart::Time, "02:15");
    assert_eq!(moment(&skipped, START), None);
    assert_eq!(text(&skipped.end), "2027-03-28 04:15");
    // 03:15 in summer is that very moment.
    let fixed = change(&skipped, START, TimePart::Time, "03:15");
    assert_eq!(text(&fixed.end), "2027-03-28 04:15");
}

#[test]
fn an_end_that_stands_for_nothing_stays() {
    let gap = in_berlin("2027-03-28 01:00", "2027-03-28 02:30");
    let moved = change(&gap, START, TimePart::Time, "01:15");
    assert_eq!(moved.end, gap.end);

    let times = in_berlin("2026-11-02 09:00", "2026-11-02 10:00");
    assert_eq!(change(&times, START, TimePart::Time, "").end, times.end);

    let last = in_berlin("9999-12-30 23:00", "9999-12-31 01:00");
    let past = change(&last, START, TimePart::Date, "9999-12-31");
    assert_eq!(past.end, last.end);
}

#[test]
fn the_minutes_shown_are_what_counts() {
    let times = stored(
        "2026-11-02T08:00:30Z",
        "2026-11-02T09:00:30Z",
        [berlin(), berlin()],
    );
    let later = change(&times, START, TimePart::Time, "09:30");
    assert_eq!(moment(&later, END), Some(at("2026-11-02T09:30:00Z")));
    let longer = change(&times, END, TimePart::Time, "11:30");
    let longer = change(&longer, START, TimePart::Time, "09:30");
    assert_eq!(text(&longer.end), "2026-11-02 12:00");
}

#[test]
fn the_end_never_comes_before_the_start() {
    let times = stored(
        "2026-11-02T08:00:30Z",
        "2026-11-02T09:00:00Z",
        [berlin(), berlin()],
    );
    let before = change(&times, END, TimePart::Date, "2026-11-01");
    assert_eq!(before.end, before.start);
    // Its own minute is 30 seconds before it.
    let same = change(&times, END, TimePart::Time, "09:00");
    assert_eq!(same.end, times.start);

    let two = stored(
        "2026-11-02T08:00:00Z",
        "2026-11-02T13:00:00Z",
        [berlin(), new_york()],
    );
    let two = change(&two, END, TimePart::Time, "02:00");
    assert_eq!(text(&two.end), "2026-11-02 03:00");

    let longer = change(&times, END, TimePart::Time, "11:00");
    assert_eq!(longer.start, times.start);
    assert_eq!(moment(&longer, END), Some(at("2026-11-02T10:00:00Z")));
}

#[test]
fn an_end_before_a_skipped_start_does_not_land_where_it_is_skipped() {
    let times = in_berlin("2027-03-28 02:15", "2027-03-28 05:00");
    let times = change(&times, END, TimePart::Time, "03:00");
    assert_eq!(text(&times.end), "2027-03-28 03:15");
    assert_eq!(moment(&times, END), Some(at("2027-03-28T01:15:00Z")));

    let two = typed(
        "2027-03-28 02:15",
        "2027-03-27 22:00",
        [berlin(), new_york()],
    );
    let two = change(&two, END, TimePart::Time, "21:00");
    assert_eq!(text(&two.end), "2027-03-27 21:15");
}

#[test]
fn another_clock_shows_the_same_moments_and_back() {
    let times = stored(
        "2026-10-25T01:30:00Z",
        "2026-10-25T03:00:00Z",
        [berlin(), berlin()],
    );
    let there = all_onto(&times, new_york());
    assert_eq!(both(&there), ["2026-10-24 21:30", "2026-10-24 23:00"]);
    assert_eq!(all_onto(&there, berlin()), times);

    // One edge alone, though the other stands for no moment.
    let gap = in_berlin("2027-03-28 02:30", "2027-03-28 04:00");
    let end = onto(&gap, None, Some(new_york()), KeepMode::Instants);
    assert_eq!(end.start, gap.start);
    assert_eq!(both(&end), ["2027-03-28 02:30", "2027-03-27 22:00"]);
}

#[test]
fn two_that_are_not_both_a_moment_go_as_they_were_typed() {
    let gap = in_berlin("2027-03-28 02:30", "2027-03-28 04:00");
    let there = all_onto(&gap, new_york());
    assert_eq!(both(&there), both(&gap));
    assert!(there.start.is_carried && there.end.is_carried);
    // There it is a time, and on the way back what it was.
    assert!(moment(&there, START).is_some());
    let back = all_onto(&there, berlin());
    assert_eq!(both(&back), both(&gap));
    assert_eq!(moment(&back, START), None);

    // Once something is typed there, they are times of that clock.
    let typed = change(&there, END, TimePart::Time, "05:00");
    assert!(!typed.start.is_carried);
    let back = all_onto(&typed, berlin());
    assert_eq!(both(&back), ["2027-03-28 08:30", "2027-03-28 11:00"]);

    let half = in_berlin("2026-11-02 ", "2026-11-02 10:00");
    let there = all_onto(&half, zone("Pacific/Auckland"));
    let there = change(&there, START, TimePart::Time, "09:00");
    assert_eq!(text(&there.end), "2026-11-02 10:00");
    let back = all_onto(&there, berlin());
    assert_eq!(both(&back), ["2026-11-01 21:00", "2026-11-01 22:00"]);
}

#[test]
fn what_was_typed_can_come_to_mean_another_clock() {
    let times = in_berlin("2026-03-08 01:30", "2026-03-08 02:30");
    let times = change(&times, START, TimePart::Time, "01:45");
    assert!(times.end.at.is_some());
    let there = onto(
        &times,
        Some(new_york()),
        Some(new_york()),
        KeepMode::WallTimes,
    );
    assert_eq!(both(&there), ["2026-03-08 01:45", "2026-03-08 02:45"]);
    // New York skips it that night.
    assert_eq!(moment(&there, END), None);
}

#[test]
fn an_all_day_event_has_a_first_and_a_last_day() {
    let days = |start, end| TypedTimes::of_days([at(start), at(end)], device());
    let two = days("2026-11-01T23:00:00Z", "2026-11-03T23:00:00Z");
    let day = |d| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
    assert_eq!(two.days(), Some([day(2), day(3)]));
    let moments = [
        Some(at("2026-11-01T23:00:00Z")),
        Some(at("2026-11-03T23:00:00Z")),
    ];
    assert_eq!(two.moments(true, device()), moments);
    // Some providers once ended it where it began.
    let one = days("2026-11-01T23:00:00Z", "2026-11-01T23:00:00Z");
    assert_eq!(one.days(), Some([day(2), day(2)]));

    let set = |edge, value: &str| two.with(edge, TimePart::Date, value.into(), true, device());
    assert_eq!(set(START, "2026-11-10").days(), Some([day(10), day(11)]));
    assert_eq!(set(END, "2026-11-05").days(), Some([day(2), day(5)]));
    assert_eq!(set(END, "2026-10-05").days(), Some([day(2), day(2)]));
    let half = set(START, "2026-11-");
    assert_eq!(half.end.date, "2026-11-03");
    assert_eq!(half.moments(true, device())[0], None);
}

#[test]
fn something_new_begins_soon_or_at_nine() {
    let day = |d| NaiveDate::from_ymd_opt(2026, 11, d);
    let new = |day, time: Option<&str>, now: &str| {
        let time = time.map(|time| parse_time(time).unwrap());
        let clocks = [berlin(), berlin()];
        both(&TypedTimes::for_new(day, time, at(now), clocks, device()))
    };
    for (now, then) in [
        (
            "2026-11-02T13:00:00Z",
            ["2026-11-02 14:30", "2026-11-02 15:30"],
        ),
        (
            "2026-11-02T13:23:45Z",
            ["2026-11-02 14:30", "2026-11-02 15:30"],
        ),
        (
            "2026-11-02T13:30:00Z",
            ["2026-11-02 15:00", "2026-11-02 16:00"],
        ),
        (
            "2026-11-02T22:40:00Z",
            ["2026-11-03 00:00", "2026-11-03 01:00"],
        ),
    ] {
        assert_eq!(new(day(2), None, now), then, "{now}");
    }
    let now = "2026-11-02T13:23:45Z";
    assert_eq!(
        new(day(4), None, now),
        ["2026-11-04 09:00", "2026-11-04 10:00"]
    );
    assert_eq!(
        new(None, None, now),
        ["2026-11-02 15:00", "2026-11-02 16:00"]
    );
    assert_eq!(
        new(day(2), Some("23:30"), now),
        ["2026-11-02 23:30", "2026-11-03 00:30"]
    );
    // Quick add asks for the start alone.
    let first = TypedTimes::first_start(day(4), at(now), device());
    assert_eq!([first.date, first.time], ["2026-11-04", "09:00"]);
}
