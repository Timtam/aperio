use super::*;
use crate::series_clock_change::{series_clock_change, ClockChangeAnswer, ClockChangeQuestion};
use crate::series_fixture::{
    at, cancelled, changed, foreign, mondays, read_rows, repeating, texts, GivenRow,
};

const CUT: &str = "2026-08-24 08:00";
const NO_DAYS: [DateTime<Utc>; 0] = [];

fn zone(name: &str) -> Zone {
    Zone::named(name).unwrap()
}

fn plan_on(device: Zone, master: &GivenRow, cut: &str, rows: &[GivenRow]) -> SeriesSplitPlan {
    plan_series_split(&master.read(), at(cut), &read_rows(rows), device).unwrap()
}

fn plan(master: &GivenRow, cut: &str, rows: &[GivenRow]) -> SeriesSplitPlan {
    plan_on(Zone::UTC, master, cut, rows)
}

#[test]
fn the_series_ends_before_the_cut_and_the_rest_gets_what_is_left() {
    let split = plan(&mondays(), CUT, &[]);
    assert_eq!(
        split.head_rule(),
        Some("FREQ=WEEKLY;UNTIL=20260824T075959Z")
    );
    assert_eq!(split.occurrences_before, 3);
    assert_eq!(split.tail.rrule, "FREQ=WEEKLY;COUNT=7");
    let endless = plan(&mondays().by("FREQ=WEEKLY"), CUT, &[]);
    assert_eq!(endless.tail.rrule, "FREQ=WEEKLY");
}

/// A `COUNT` counts what is skipped, and an exception goes to the half it belongs to.
#[test]
fn what_was_deleted_stays_so_on_its_side() {
    let master = mondays().without(&["2026-08-10 08:00", "2026-09-07 08:00"]);
    let split = plan(&master, CUT, &[]);
    assert_eq!(split.occurrences_before, 3);
    assert_eq!(split.tail.rrule, "FREQ=WEEKLY;COUNT=7");
    assert_eq!(texts(&split.tail.exceptions), ["2026-09-07 08:00"]);
    assert_eq!(split.deleted, split.tail.exceptions);

    // The occurrence that is edited is the first one of the new series.
    let master = mondays().without(&[CUT, "2026-09-07 08:00"]);
    let split = plan(&master, CUT, &[]);
    assert_eq!(texts(&split.tail.exceptions), ["2026-09-07 08:00"]);
}

/// A series without a zone stays without one: with one only the rest would stand an hour
/// away after a clock change.
#[test]
fn the_rest_keeps_the_zone() {
    assert_eq!(plan(&mondays(), CUT, &[]).tail.tzid, None);
    let zoned = mondays().in_zone("Europe/Berlin");
    let tzid = plan(&zoned, CUT, &[]).tail.tzid;
    assert_eq!(tzid.as_deref(), Some("Europe/Berlin"));
}

#[test]
fn a_series_of_days_ends_on_the_day_before() {
    for (name, start, cut) in [
        ("Europe/Berlin", "2026-08-02 22:00", "2026-08-23 22:00"),
        ("America/New_York", "2026-08-03 04:00", "2026-08-24 04:00"),
    ] {
        let days = repeating("FREQ=WEEKLY", start).of_days();
        let split = plan_on(zone(name), &days, cut, &[]);
        let head = Some("FREQ=WEEKLY;UNTIL=20260823");
        assert_eq!(split.head_rule(), head, "{name}");
        assert_eq!(split.occurrences_before, 3, "{name}");
        let first = plan_on(zone(name), &days, start, &[]);
        assert_eq!(first.kind, SplitKind::Whole, "{name}");
        // Another program may name the day by its midnight in UTC (95).
        let near = plan_on(zone(name), &days, "2026-08-24 00:00", &[]);
        assert_eq!(near.occurrences_before, 3, "{name}");
        assert_eq!(near.head_rule(), head, "{name}");
    }
}

/// Cut where nothing is shown before, it would end before it starts, and ring on (118).
#[test]
fn with_nothing_before_it_the_whole_series_is_meant() {
    let first = plan(&mondays(), "2026-08-03 08:00", &[]);
    assert_eq!(first.kind, SplitKind::Whole);
    assert_eq!(first.occurrences_before, 0);
    assert_eq!(first.tail.rrule, "FREQ=WEEKLY;COUNT=10");

    // It starts on a Monday and repeats on Wednesdays.
    let off_its_rule = mondays().by("FREQ=WEEKLY;BYDAY=WE;COUNT=10");
    let split = plan(&off_its_rule, "2026-08-05 08:00", &[]);
    assert_eq!(split.kind, SplitKind::Whole);

    let gone = mondays().without(&["2026-08-03 08:00", "2026-08-10 08:00"]);
    let split = plan(&gone, "2026-08-17 08:00", &[]);
    assert_eq!(split.kind, SplitKind::Whole);
    assert_eq!(split.occurrences_before, 2);
    assert_eq!(split.tail.rrule, "FREQ=WEEKLY;COUNT=8");
    assert_eq!(split.tail.exceptions, NO_DAYS);

    let one_left = mondays().without(&["2026-08-03 08:00"]);
    let split = plan(&one_left, "2026-08-17 08:00", &[]);
    assert!(split.head_rule().is_some());
}

/// What is shown before the cut is read with the rows a provider keeps apart (125).
#[test]
fn a_row_counts_by_the_place_it_has_in_the_series() {
    let second = "2026-08-10 08:00";
    let first = "2026-08-03 08:00";
    let is_whole =
        |master: &GivenRow, rows: &[GivenRow]| plan(master, second, rows).kind == SplitKind::Whole;
    // Exchange lists the place of a changed one among the exceptions.
    let skipped = mondays().without(&[first]);
    assert!(is_whole(&skipped, &[]));
    assert!(!is_whole(&skipped, &[changed(first)]));
    assert!(is_whole(&skipped, &[foreign(changed(first))]));
    // One of a later place that was moved before the cut goes with the rest.
    let early = GivenRow {
        start: at("2026-08-05 08:00"),
        end: at("2026-08-05 09:00"),
        ..changed("2026-08-17 08:00")
    };
    assert!(is_whole(&skipped, &[early]));
    // Google keeps a deleted one as a cancelled row.
    assert!(is_whole(&mondays(), &[cancelled(first)]));
}

#[test]
fn a_row_apart_is_no_deletion_and_a_cancelled_one_is() {
    let place = "2026-09-07 08:00";
    let listed = mondays().without(&[place]);
    let left_out =
        |master: &GivenRow, rows: &[GivenRow]| texts(&plan(master, CUT, rows).tail.exceptions);
    assert_eq!(left_out(&listed, &[]), [place]);
    assert!(left_out(&listed, &[changed(place)]).is_empty());
    assert_eq!(left_out(&mondays(), &[cancelled(place)]), [place]);
    // Named by both, once.
    assert_eq!(left_out(&listed, &[cancelled(place)]), [place]);
    assert!(left_out(&mondays(), &[foreign(cancelled(place))]).is_empty());
    // However far away it is.
    let endless = mondays().by("FREQ=WEEKLY");
    let far = "2028-08-28 08:00";
    assert_eq!(left_out(&endless, &[cancelled(far)]), [far]);
}

/// A series written in place keeps the exception of an occurrence that was changed: the
/// row goes on standing in for it (122). A new one owns no rows (224).
#[test]
fn a_series_written_in_place_keeps_what_its_rows_stand_in_for() {
    let start = "2026-08-03 08:00";
    let master = mondays().without(&[start, "2026-08-10 08:00"]);
    let split = plan(&master, start, &[changed(start)]);
    assert_eq!(split.kind, SplitKind::Whole);
    assert_eq!(texts(&split.standing), [start]);
    assert_eq!(texts(&split.deleted), ["2026-08-10 08:00"]);
    assert_eq!(split.tail.exceptions.len(), 2);
    let anew = split.clone().as_new_series();
    assert_eq!(anew.standing, NO_DAYS);
    assert_eq!(anew.deleted, split.deleted);
}

#[test]
fn a_place_is_deleted_once_however_its_day_is_spelled() {
    let days = repeating("FREQ=WEEKLY", "2026-08-02 22:00").of_days();
    let days = days.without(&["2026-09-06 22:00", "2026-08-30 22:00"]);
    let found = |rows: &[GivenRow]| texts(&deleted_slots(&days.read(), &read_rows(rows)));
    let both = ["2026-08-30 22:00", "2026-09-06 22:00"];
    assert_eq!(found(&[cancelled("2026-08-31 03:00")]), both, "in order");
    assert_eq!(found(&[changed("2026-08-31 03:00")]), both[1..]);
}

#[test]
fn a_single_event_has_nothing_to_split() {
    let single = mondays().once();
    let split = plan_series_split(&single.read(), at(CUT), &[], Zone::UTC);
    assert_eq!(split, None);
}

/// A rule nobody can read shows the series itself, which is before every later cut.
#[test]
fn a_series_nobody_can_read_keeps_its_first_occurrence() {
    let unread = mondays().by("RSCALE=GREGORIAN;FREQ=WEEKLY;BYDAY=MO");
    assert!(plan(&unread, CUT, &[]).head_rule().is_some());
    assert_eq!(
        plan(&unread, "2026-08-03 08:00", &[]).kind,
        SplitKind::Whole
    );
}

#[test]
fn a_changed_occurrence_is_told_by_what_the_rule_has_there() {
    let found = |master: &GivenRow, rows: &[GivenRow]| {
        let found = changed_occurrences(&master.read(), &read_rows(rows), Zone::UTC);
        (found.within, found.outside)
    };
    let last = "2026-10-05 08:00";
    // iCloud and Google keep one behind the end.
    let rows = [
        changed(last),
        changed("2026-10-12 08:00"),
        cancelled("2026-09-21 08:00"),
        foreign(changed(last)),
        mondays(),
        changed(last).named("ev-1::rid::20260914T080000Z"),
        changed(last).named("ev-1::rid::nobody knows"),
    ];
    assert_eq!(found(&mondays(), &rows), (vec![0, 5, 6], vec![1]));
    // Exchange has its place among the exceptions.
    let listed = mondays().without(&[last]);
    assert_eq!(found(&listed, &rows[..1]), (vec![0], vec![]));
    assert_eq!(found(&mondays().once(), &rows), (vec![], vec![]));
}

#[test]
fn a_count_goes_on_counting_from_the_first() {
    for (rrule, before, left) in [
        (
            "FREQ=WEEKLY;INTERVAL=2;COUNT=10",
            4,
            "FREQ=WEEKLY;INTERVAL=2;COUNT=6",
        ),
        ("RRULE:FREQ=DAILY;COUNT=3", 5, "FREQ=DAILY;COUNT=1"),
        (
            "RRULE:FREQ=DAILY;UNTIL=20261231",
            4,
            "FREQ=DAILY;UNTIL=20261231",
        ),
        ("FREQ=DAILY;COUNT=many", 4, "FREQ=DAILY;COUNT=many"),
    ] {
        assert_eq!(rule_from_cut(rrule, before), left);
    }
}

/// The 25th of October has 25 hours in Berlin.
#[test]
fn the_rest_of_a_series_of_days_ends_at_midnight() {
    let berlin = zone("Europe/Berlin");
    let mut days = repeating("FREQ=DAILY", "2026-10-02 22:00").of_days();
    days.end = at("2026-10-04 22:00");
    let cut = "2026-10-24 22:00";
    let split = plan_on(berlin, &days, cut, &[]);
    let rest = SeriesFromCut::of(&days.read(), &split, at(cut), berlin);
    assert_eq!(rest.start, at(cut));
    assert_eq!(rest.end, at("2026-10-26 23:00"));
}

#[test]
fn from_its_first_occurrence_a_series_is_itself() {
    let from = |master: &GivenRow, cut: &str| {
        SeriesFromCut::of(&master.read(), &plan(master, cut, &[]), at(cut), Zone::UTC)
    };
    let master = mondays().without(&["2026-08-10 08:00"]);
    let whole = from(&master, "2026-08-03 08:00");
    let series = master.series.clone().unwrap();
    assert_eq!((whole.start, whole.end), (master.start, master.end));
    assert_eq!(whole.repeats.rrule, series.rrule);
    assert_eq!(whole.repeats.exceptions, series.exceptions);

    let rest = from(&master, CUT);
    assert_eq!(rest.start, at(CUT));
    assert_eq!(rest.end, at("2026-08-24 09:00"));
    assert_eq!(rest.repeats.rrule, "FREQ=WEEKLY;COUNT=7");
}

/// Mondays 23:30 from 2 November that lost their zone, ten times: one deleted, one changed
/// as Exchange keeps it, one deleted as Google does.
fn lost() -> (GivenRow, [GivenRow; 2]) {
    let master = repeating("FREQ=WEEKLY;BYDAY=MO;COUNT=10", "2026-11-02 23:30")
        .without(&["2026-11-30 23:30", "2026-12-07 23:30"]);
    let rows = [changed("2026-12-07 23:30"), cancelled("2026-12-14 23:30")];
    (master, rows)
}

/// What an editor gets for `master` from `cut` on, put into Berlin as its rule says.
fn as_rule_says(master: &GivenRow, cut: &str) -> TailZoneAnswer {
    let series = master.series.as_ref().unwrap();
    let text = |at: DateTime<Utc>| at.to_rfc3339_opts(SecondsFormat::Secs, true);
    let change = series_clock_change(&ClockChangeQuestion {
        rrule: series.rrule.clone(),
        start: text(at(cut)),
        exceptions: series.exceptions.iter().copied().map(text).collect(),
        from_tzid: series.tzid.clone(),
        to_tzid: Some("Europe/Berlin".into()),
        ends_by_date: false,
    });
    match change.unwrap().as_rule {
        ClockChangeAnswer::Changed {
            start,
            rrule,
            moved_minutes,
            ..
        } => TailZoneAnswer {
            start: start.parse().unwrap(),
            rrule,
            moved_minutes,
        },
        other => panic!("{other:?}"),
    }
}

fn in_berlin(
    master: &GivenRow,
    cut: &str,
    rows: &[GivenRow],
    answer: Option<&TailZoneAnswer>,
) -> AnsweredTail {
    let asked = TailOnNewClock {
        master: master.read(),
        rows: &read_rows(rows),
        plan: &plan(master, cut, rows),
        cut: at(cut),
        tzid: Some("Europe/Berlin"),
        answer,
        counts_from_cut: false,
        ends_by_date: false,
    };
    answered_tail(&asked, Zone::UTC).unwrap()
}

/// Every occurrence moves to Monday 00:30 in Berlin, a day less an hour back, and so do
/// the places of the deleted ones.
#[test]
fn the_rest_moves_onto_another_clock_with_what_was_deleted() {
    let (master, rows) = lost();
    let cut = "2026-11-16 23:30";
    let answer = as_rule_says(&master, cut);
    assert_eq!(answer.moved_minutes, -1380);
    let rest = in_berlin(&master, cut, &rows, Some(&answer));
    assert_eq!(rest.series.start, at("2026-11-15 23:30"));
    assert_eq!(rest.series.end, at("2026-11-16 00:30"));
    let rule = "FREQ=WEEKLY;BYDAY=MO;COUNT=8";
    assert_eq!(rest.series.repeats.rrule, rule);
    assert_eq!(rest.series.repeats.tzid.as_deref(), Some("Europe/Berlin"));
    assert_eq!(rest.plan.kind, SplitKind::Whole);
    assert_eq!(rest.plan.occurrences_before, 2);
    let moved = ["2026-11-29 23:30", "2026-12-13 23:30"];
    assert_eq!(texts(&rest.plan.deleted), moved);
    assert_eq!(rest.plan.standing, NO_DAYS, "a new series owns no rows");

    // A copy whose rest was asked about by itself counts from there already.
    let own = TailZoneAnswer {
        rrule: rule.into(),
        ..answer
    };
    let asked = TailOnNewClock {
        master: master.read(),
        rows: &[],
        plan: &plan(&master, cut, &[]),
        cut: at(cut),
        tzid: Some("Europe/Berlin"),
        answer: Some(&own),
        counts_from_cut: true,
        ends_by_date: false,
    };
    let rest = answered_tail(&asked, Zone::UTC).unwrap();
    assert_eq!(rest.series.repeats.rrule, rule);
}

#[test]
fn written_in_place_it_keeps_its_changed_occurrence_on_the_new_clock() {
    let (master, rows) = lost();
    let start = "2026-11-02 23:30";
    let answer = as_rule_says(&master, start);
    let rest = in_berlin(&master, start, &rows, Some(&answer));
    assert_eq!(rest.series.start, at("2026-11-01 23:30"));
    assert_eq!(rest.series.repeats.rrule, "FREQ=WEEKLY;BYDAY=MO;COUNT=10");
    assert_eq!(texts(&rest.plan.standing), ["2026-12-06 23:30"]);
    let moved = ["2026-11-29 23:30", "2026-12-13 23:30"];
    assert_eq!(texts(&rest.plan.deleted), moved);

    // Another zone at the same instants: nothing moves.
    let kept = in_berlin(&master, start, &rows, None);
    assert_eq!(kept.series.start, master.start);
    assert_eq!(texts(&kept.plan.standing), ["2026-12-07 23:30"]);
    let places = ["2026-11-30 23:30", "2026-12-14 23:30"];
    assert_eq!(texts(&kept.plan.deleted), places);
}

/// Mondays and Tuesdays: the rest that begins on a Tuesday starts, a day back, on the
/// place of the deleted Monday, which stays with what comes before.
#[test]
fn what_was_deleted_before_the_cut_never_hides_the_new_start() {
    let monday = "2026-11-02 23:30";
    let cut = "2026-11-03 23:30";
    let pair = repeating("FREQ=WEEKLY;BYDAY=MO,TU;COUNT=10", "2026-10-26 23:30");
    let by_exception = (pair.clone().without(&[monday]), vec![]);
    let by_row = (pair, vec![cancelled(monday)]);
    for (master, rows) in [by_exception, by_row] {
        let answer = as_rule_says(&master, cut);
        let rest = in_berlin(&master, cut, &rows, Some(&answer));
        assert_eq!(rest.series.start, at(monday));
        assert_eq!(rest.series.repeats.exceptions, NO_DAYS);
        assert_eq!(rest.plan.deleted, NO_DAYS);
    }
}

/// Weekdays at 18:00 in New York are weekdays at midnight in Berlin. The days of the rule
/// do not follow its start, so that stays, and each occurrence goes 18 hours back.
#[test]
fn a_row_that_moves_before_the_kept_start_is_none_of_the_rest() {
    let tuesday = "2026-11-10 23:00";
    let thursday = "2026-11-12 23:00";
    let weekdays = |start: &str| {
        repeating("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", start).in_zone("America/New_York")
    };
    let cut = weekdays("2026-11-02 23:00");
    for master in [cut.clone().without(&[tuesday]), cut] {
        let answer = as_rule_says(&master, tuesday);
        assert_eq!(answer.moved_minutes, -1080);
        let rest = in_berlin(&master, tuesday, &[changed(tuesday)], Some(&answer));
        assert_eq!(rest.series.start, at(tuesday));
        assert_eq!(rest.plan.deleted, NO_DAYS);
        assert_eq!(rest.plan.standing, NO_DAYS);
    }
    let master = weekdays(tuesday).without(&[tuesday, thursday]);
    let answer = as_rule_says(&master, tuesday);
    let rows = [changed(tuesday), changed(thursday)];
    let rest = in_berlin(&master, tuesday, &rows, Some(&answer));
    assert_eq!(rest.plan.deleted, NO_DAYS);
    assert_eq!(texts(&rest.plan.standing), ["2026-11-11 23:00"]);
    assert_eq!(rest.series.repeats.exceptions, rest.plan.standing);
}

/// Its row is named by the date, at midnight in UTC, five hours before the cut (95).
#[test]
fn a_row_of_a_day_belongs_to_the_rest_however_it_is_spelled() {
    let new_york = zone("America/New_York");
    let start = "2026-11-02 05:00";
    let days = repeating("FREQ=WEEKLY;BYDAY=MO;COUNT=10", start).of_days();
    let days = days.without(&[start]);
    let rows = [changed("2026-11-02 00:00")];
    let asked = TailOnNewClock {
        master: days.read(),
        rows: &read_rows(&rows),
        plan: &plan_on(new_york, &days, start, &rows),
        cut: at(start),
        tzid: Some("Europe/Berlin"),
        answer: None,
        counts_from_cut: false,
        ends_by_date: false,
    };
    let rest = answered_tail(&asked, new_york).unwrap();
    assert_eq!(texts(&rest.plan.standing), [start]);
    assert_eq!(rest.plan.deleted, NO_DAYS);
}
