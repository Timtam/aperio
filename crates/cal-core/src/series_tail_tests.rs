use super::*;
use crate::series_fixture::{
    at, cancelled, changed, mondays, read_rows, repeating, texts, GivenRow,
};
use crate::series_split::plan_series_split;

const NY: &str = "America/New_York";

fn berlin() -> Zone {
    Zone::named("Europe/Berlin").unwrap()
}

/// A rule of a series without a zone, of `clock`'s kind, that is moved.
struct Move<'a> {
    rrule: &'a str,
    clock: SeriesClock<'a>,
    from: &'a str,
    opened: &'a str,
    to: &'a str,
    all_day: bool,
    ends_by_date: bool,
}

impl<'a> Move<'a> {
    /// From `from` to `to`, where it was opened at `from` too.
    fn new(rrule: &'a str, from: &'a str, to: &'a str) -> Self {
        Self {
            rrule,
            clock: SeriesClock {
                all_day: false,
                tzid: None,
                device: berlin(),
            },
            from,
            opened: from,
            to,
            all_day: false,
            ends_by_date: false,
        }
    }

    fn in_zone(mut self, tzid: &'a str) -> Self {
        self.clock.tzid = Some(tzid);
        self
    }

    /// A series of days, which stays one.
    fn of_days(mut self) -> Self {
        self.clock.all_day = true;
        self.all_day = true;
        self
    }

    fn rule(self) -> Result<String, ShiftRefusal> {
        moved_rule(&RuleToMove {
            rrule: self.rrule,
            clock: self.clock,
            ends_by_date: self.ends_by_date,
            from: at(self.from),
            opened: at(self.opened),
            to: NewStart {
                start: at(self.to),
                all_day: self.all_day,
            },
            timed_zone: Some("Europe/Berlin"),
        })
    }
}

/// `rrule` once its start at 09:00 on `from` was put to `to`.
fn moved(rrule: &str, from: &str, to: &str) -> Result<String, ShiftRefusal> {
    Move::new(rrule, from, to).rule()
}

const MONDAY: &str = "2026-08-24 09:00";
const TUESDAY: &str = "2026-08-25 09:00";

#[test]
fn a_rule_moves_the_days_it_names() {
    for (rrule, left) in [
        ("FREQ=WEEKLY;BYDAY=MO", "FREQ=WEEKLY;BYDAY=TU"),
        (
            "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
            "FREQ=WEEKLY;BYDAY=TU,WE,TH,FR,SA",
        ),
        (
            "FREQ=MONTHLY;BYMONTHDAY=24;COUNT=4",
            "FREQ=MONTHLY;BYMONTHDAY=25;COUNT=4",
        ),
    ] {
        assert_eq!(moved(rrule, MONDAY, TUESDAY).as_deref(), Ok(left));
    }
    // One that names none follows its start, also into another month.
    let monthly = "FREQ=MONTHLY;COUNT=5";
    let into_september = moved(monthly, "2026-08-25 09:00", "2026-09-02 09:00");
    assert_eq!(into_september.as_deref(), Ok(monthly));
    // Where nothing moved it stays as it is written.
    let written = "RRULE:FREQ=WEEKLY;BYDAY=MO;";
    assert_eq!(moved(written, MONDAY, MONDAY).as_deref(), Ok(written));
}

#[test]
fn a_rule_that_would_mean_something_else_is_refused() {
    let second = moved(
        "FREQ=MONTHLY;BYDAY=2TU",
        "2026-09-08 09:00",
        "2026-09-09 09:00",
    );
    assert_eq!(second, Err(ShiftRefusal::OrdinalWeekday));
    let last = moved(
        "FREQ=MONTHLY;BYMONTHDAY=10",
        "2026-09-10 09:00",
        "2026-09-30 09:00",
    );
    assert_eq!(last, Err(ShiftRefusal::MonthEnd));
    let hours = "FREQ=DAILY;BYHOUR=9";
    let later = moved(hours, MONDAY, "2026-08-24 11:00");
    assert_eq!(later, Err(ShiftRefusal::TimeOfDay));
    // The time was changed before, not by this edit.
    let opened = Move {
        opened: "2026-08-24 10:00",
        ..Move::new(hours, MONDAY, "2026-08-24 10:00")
    };
    assert_eq!(opened.rule().as_deref(), Ok(hours));
}

/// Only what this edit did moves the days (192).
#[test]
fn an_occurrence_that_was_moved_before_leaves_the_days_alone() {
    let opened_on_wednesday = |rrule, to| {
        let asked = Move {
            opened: "2026-08-26 10:00",
            ..Move::new(rrule, MONDAY, to)
        };
        asked.rule().unwrap()
    };
    let mondays = "FREQ=WEEKLY;BYDAY=MO";
    assert_eq!(opened_on_wednesday(mondays, "2026-08-26 10:00"), mondays);
    let ends = "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260907T090000Z";
    assert_eq!(
        opened_on_wednesday(ends, "2026-08-26 10:00"),
        "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260907T100000Z"
    );
    assert_eq!(
        opened_on_wednesday(mondays, "2026-08-27 10:00"),
        "FREQ=WEEKLY;BYDAY=TH"
    );
}

#[test]
fn the_days_are_those_of_the_series_clock() {
    // Monday 20:00 in New York.
    let monday = "2026-08-25 00:00";
    let mondays = "FREQ=WEEKLY;BYDAY=MO";
    let to = |to| Move::new(mondays, monday, to).in_zone(NY).rule().unwrap();
    assert_eq!(to("2026-08-25 06:00"), "FREQ=WEEKLY;BYDAY=TU");
    assert_eq!(to("2026-08-25 03:00"), mondays);
    // All-day from now on: Monday's midnight in Berlin is Sunday in UTC.
    let all_day = Move {
        all_day: true,
        ..Move::new(mondays, "2026-08-24 07:00", "2026-08-23 22:00")
    };
    assert_eq!(all_day.rule().as_deref(), Ok(mondays));
}

/// It ends on the occurrence in the place of its last one (194).
#[test]
fn a_moved_series_stays_as_long_as_it_was() {
    let daily = |until: &str| format!("FREQ=DAILY;UNTIL={until}");
    let ends = daily("20260831T090000Z");
    assert_eq!(moved(&ends, MONDAY, TUESDAY), Ok(daily("20260901T090000Z")));
    let later = moved(&ends, MONDAY, "2026-08-24 11:00");
    assert_eq!(later, Ok(daily("20260831T110000Z")));
    // The end of a day, as the field writes it, stays the day the field shows.
    let day = daily("20261231T235959Z");
    let later = moved(&day, "2026-10-05 09:00", "2026-10-05 10:00");
    assert_eq!(later.as_ref(), Ok(&day));
    // Too long to count it.
    let far = moved(&daily("20991231T235959Z"), MONDAY, TUESDAY);
    assert_eq!(far, Ok(daily("21000101T235959Z")));

    let days = Move::new(
        "FREQ=DAILY;UNTIL=20260831",
        "2026-08-23 22:00",
        "2026-08-24 22:00",
    );
    assert_eq!(days.of_days().rule(), Ok(daily("20260901")));
    // Each occurrence from the 25th to the 2nd moves by other days than the first.
    let monthly = "FREQ=MONTHLY;UNTIL=20261025";
    let anew = Move::new(monthly, "2026-09-24 22:00", "2026-10-01 22:00").of_days();
    assert_eq!(anew.rule().as_deref(), Ok("FREQ=MONTHLY;UNTIL=20261102"));
}

/// At the midnight of its last day it would leave out its last occurrence (194).
#[test]
fn a_series_that_gets_a_time_ends_at_that_time() {
    let timed = |rrule, from, to| {
        let mut asked = Move::new(rrule, from, to);
        asked.clock.all_day = true;
        asked.rule().unwrap()
    };
    // From the 26th on at 18:00 in Berlin, a day later.
    let ends = "FREQ=DAILY;UNTIL=20260831";
    assert_eq!(
        timed(ends, "2026-08-25 22:00", "2026-08-27 16:00"),
        "FREQ=DAILY;UNTIL=20260901T160000Z"
    );
    // Cut at its last occurrence.
    assert_eq!(
        timed(ends, "2026-08-30 22:00", "2026-08-31 16:00"),
        "FREQ=DAILY;UNTIL=20260831T160000Z"
    );
    // Too long to count, and in winter time by then.
    assert_eq!(
        timed(
            "FREQ=DAILY;UNTIL=20401231",
            "2026-10-04 22:00",
            "2026-10-05 16:00"
        ),
        "FREQ=DAILY;UNTIL=20401231T170000Z"
    );
    // A last day without an occurrence.
    assert_eq!(
        timed(
            "FREQ=WEEKLY;BYDAY=MO;UNTIL=20261230",
            "2026-10-04 22:00",
            "2026-10-05 07:00"
        ),
        "FREQ=WEEKLY;BYDAY=MO;UNTIL=20261230T080000Z"
    );
}

/// Daily at 19:00 in New York, where `…T235959Z` is just before an occurrence.
#[test]
fn an_end_only_the_guard_reads_is_settled_before_it_moves() {
    let old = "FREQ=DAILY;UNTIL=20261110T235959Z";
    let to = |ends_by_date, to| {
        let asked = Move {
            ends_by_date,
            ..Move::new(old, "2026-11-03 00:00", to).in_zone(NY)
        };
        asked.rule().unwrap()
    };
    let earlier = "2026-11-02 23:00";
    assert_eq!(to(true, earlier), "FREQ=DAILY;UNTIL=20261111T045959Z");
    assert_eq!(to(false, earlier), "FREQ=DAILY;UNTIL=20261110T225958Z");
    assert_eq!(to(true, "2026-11-03 00:00"), old, "nothing moved");
}

/// What `master` is written with from `cut` on, once that was put to `to`.
struct Edit<'a> {
    master: &'a GivenRow,
    rows: &'a [GivenRow],
    cut: &'a str,
    to: &'a str,
    all_day: bool,
    opened: Option<&'a str>,
    rule: Option<RuleField>,
    whole: bool,
    ends_by_date: bool,
    elsewhere: bool,
}

impl<'a> Edit<'a> {
    fn new(master: &'a GivenRow, cut: &'a str, to: &'a str) -> Self {
        Self {
            master,
            rows: &[],
            cut,
            to,
            all_day: master.series.as_ref().unwrap().all_day,
            opened: Some(cut),
            rule: None,
            whole: false,
            ends_by_date: false,
            elsewhere: false,
        }
    }

    /// The repeat field says `form`, and was filled with the rule of the series.
    fn setting(mut self, form: Option<&str>) -> Self {
        let rule = &self.master.series.as_ref().unwrap().rrule;
        self.rule = Some(RuleField {
            form: form.map(str::to_owned),
            opened: Some(rule.clone()),
            touched: false,
        });
        self
    }

    fn answer(&self) -> Result<TailSeries, ShiftRefusal> {
        let master = self.master.read();
        let plan = plan_series_split(&master, at(self.cut), &read_rows(self.rows), berlin());
        let asked = TailToWrite {
            master,
            end_tzid: master.series.unwrap().tzid.map(|_| "Asia/Tokyo"),
            plan: &plan.unwrap(),
            cut: at(self.cut),
            to: NewStart {
                start: at(self.to),
                all_day: self.all_day,
            },
            opened: self.opened.map(at),
            rule: self.rule.as_ref(),
            whole: self.whole,
            timed_zone: Some("Europe/Berlin"),
            ends_by_date: self.ends_by_date,
            elsewhere: self.elsewhere,
        };
        tail_series(&asked, berlin())
    }

    /// The rule and the exceptions.
    fn written(&self) -> (String, Vec<String>) {
        let repeats = self.answer().unwrap().recurrence.unwrap();
        (repeats.rrule, texts(&repeats.exceptions))
    }
}

const SECOND: &str = "2026-08-10 08:00";

/// Mondays at 08:00 from 3 August, the fourth of them deleted.
fn by(rrule: &str) -> GivenRow {
    mondays().by(rrule).without(&["2026-08-24 08:00"])
}

/// Moved to a Tuesday, the deleted third one from the cut is the third Tuesday (152).
#[test]
fn what_was_deleted_moves_by_its_place() {
    for (rrule, left) in [
        ("FREQ=WEEKLY", "FREQ=WEEKLY"),
        ("FREQ=WEEKLY;BYDAY=MO", "FREQ=WEEKLY;BYDAY=TU"),
    ] {
        let master = by(rrule);
        let edit = Edit::new(&master, SECOND, "2026-08-11 08:00");
        assert_eq!(
            edit.written(),
            (left.into(), vec!["2026-08-25 08:00".into()])
        );
    }
    // Nobody could change the date: the rule keeps its Mondays, and so do they (189).
    let master = by("FREQ=WEEKLY;BYDAY=MO");
    let unread = Edit {
        opened: None,
        ..Edit::new(&master, SECOND, "2026-08-11 08:00")
    };
    let left = "FREQ=WEEKLY;BYDAY=MO".to_owned();
    assert_eq!(unread.written(), (left, vec!["2026-08-24 08:00".into()]));
    // However far away.
    let daily = repeating("FREQ=DAILY", "2026-01-01 08:00").without(&["2029-01-10 08:00"]);
    let edit = Edit::new(&daily, "2026-01-10 08:00", "2026-01-11 08:00");
    assert_eq!(edit.written().1, ["2029-01-11 08:00"]);
}

#[test]
fn a_new_rule_keeps_the_deletions_it_still_meets() {
    let master = by("FREQ=WEEKLY");
    let on_tuesday = |rule| {
        let edit = Edit::new(&master, SECOND, "2026-08-11 08:00").setting(Some(rule));
        let (written, deleted) = edit.written();
        assert_eq!(written, rule);
        deleted
    };
    assert!(on_tuesday("FREQ=WEEKLY;BYDAY=TU,FR").is_empty());
    // The same series, said another way (196), and one that only ends elsewhere (188).
    for same in ["FREQ=WEEKLY;BYDAY=TU", "FREQ=WEEKLY;UNTIL=20270101T000000Z"] {
        assert_eq!(on_tuesday(same), ["2026-08-25 08:00"], "{same}");
    }
    let both = mondays().without(&["2026-08-17 08:00", "2026-08-24 08:00"]);
    let fortnightly = Edit::new(&both, SECOND, SECOND).setting(Some("FREQ=WEEKLY;INTERVAL=2"));
    assert_eq!(fortnightly.written().1, ["2026-08-24 08:00"]);
}

/// Its count is the one of the whole series, as the field shows it (121).
#[test]
fn a_rule_that_was_set_counts_from_the_first_occurrence() {
    let master = mondays();
    let cut = "2026-08-24 08:00";
    let edit = Edit::new(&master, cut, cut).setting(Some("FREQ=WEEKLY;COUNT=12"));
    assert_eq!(edit.written().0, "FREQ=WEEKLY;COUNT=9");
    // Set to what it was: written so, whatever the date did.
    let by_day = by("FREQ=WEEKLY;BYDAY=MO");
    let mut edit = Edit::new(&by_day, SECOND, "2026-08-11 08:00");
    edit = edit.setting(Some("FREQ=WEEKLY;BYDAY=MO"));
    assert_eq!(edit.written().0, "FREQ=WEEKLY;BYDAY=TU", "nobody set it");
    edit.rule.as_mut().unwrap().touched = true;
    assert_eq!(edit.written().0, "FREQ=WEEKLY;BYDAY=MO");
    // The row of one occurrence may have come without a rule. That is no change.
    edit.rule = Some(RuleField::default());
    assert_eq!(edit.written().0, "FREQ=WEEKLY;BYDAY=TU");
}

#[test]
fn a_rule_that_cannot_move_writes_nothing() {
    let second = repeating("FREQ=MONTHLY;BYDAY=2TU", "2026-08-11 08:00");
    let edit = Edit::new(&second, "2026-09-08 08:00", "2026-09-09 08:00");
    assert_eq!(edit.answer(), Err(ShiftRefusal::OrdinalWeekday));
}

/// Its row goes on standing in for a changed occurrence where the series is written in
/// place, and moves with it as the deleted one does.
#[test]
fn a_series_written_in_place_takes_the_exceptions_of_its_rows_along() {
    let start = "2026-08-03 08:00";
    let master = mondays().without(&[SECOND, "2026-08-17 08:00"]);
    let edit = Edit {
        rows: &[changed("2026-08-17 08:00")],
        ..Edit::new(&master, start, "2026-08-04 08:00")
    };
    assert_eq!(edit.written().1, ["2026-08-11 08:00", "2026-08-18 08:00"]);
}

#[test]
fn a_whole_series_moves_with_all_that_was_deleted() {
    // Every Monday from a Wednesday on (198).
    let off_its_rule =
        repeating("FREQ=WEEKLY;BYDAY=MO", "2026-08-05 08:00").without(&["2026-08-24 08:00"]);
    let edit = Edit {
        whole: true,
        ..Edit::new(&off_its_rule, "2026-08-05 08:00", "2026-08-06 08:00")
    };
    let left = "FREQ=WEEKLY;BYDAY=TU".to_owned();
    assert_eq!(edit.written(), (left, vec!["2026-08-25 08:00".into()]));
    // Nobody saves its first occurrence, which stays deleted.
    let start = "2026-08-03 08:00";
    let first = mondays().without(&[start]);
    let edit = Edit {
        whole: true,
        ..Edit::new(&first, start, "2026-08-03 09:00")
    };
    assert_eq!(edit.written().1, ["2026-08-03 09:00"]);
}

/// Wednesdays begun on a Monday, which is deleted: no occurrence of its rule, but what
/// other apps show.
fn begun_beside_its_rule(gone: &[&str]) -> GivenRow {
    repeating("FREQ=WEEKLY;BYDAY=WE", "2026-08-03 08:00").without(gone)
}

const BEGUN: &str = "2026-08-03 08:00";

/// The whole series from its start, put to `to`.
fn all_of<'a>(master: &'a GivenRow, to: &'a str) -> Edit<'a> {
    Edit {
        whole: true,
        ..Edit::new(master, BEGUN, to)
    }
}

/// It goes with the start, and takes no occurrence of the rule along that nobody deleted.
#[test]
fn a_deleted_start_beside_its_rule_stays_deleted() {
    for (gone, to, rule, left) in [
        (
            &[BEGUN][..],
            "2026-08-04 08:00",
            "TH",
            &["2026-08-04 08:00"][..],
        ),
        (&[BEGUN], "2026-08-03 09:00", "WE", &["2026-08-03 09:00"]),
        // The Wednesday two days later is a Monday now: it stays.
        (&[BEGUN], "2026-08-01 08:00", "MO", &["2026-08-01 08:00"]),
        (
            &[BEGUN, "2026-08-19 08:00"],
            "2026-08-04 08:00",
            "TH",
            &["2026-08-04 08:00", "2026-08-20 08:00"],
        ),
    ] {
        let series = begun_beside_its_rule(gone);
        let (rrule, exceptions) = all_of(&series, to).written();
        assert_eq!(rrule, format!("FREQ=WEEKLY;BYDAY={rule}"), "{to}");
        assert_eq!(exceptions, left, "{to}");
    }
    let series = begun_beside_its_rule(&[BEGUN]);
    let of_days = Edit {
        all_day: true,
        ..all_of(&series, "2026-08-02 22:00")
    };
    assert_eq!(of_days.written().1, ["2026-08-02 22:00"]);
    // As a provider lists it that keeps a row for what is deleted.
    let (series, rows) = (begun_beside_its_rule(&[]), [cancelled(BEGUN)]);
    let edit = Edit {
        rows: &rows,
        ..all_of(&series, "2026-08-04 08:00")
    };
    assert_eq!(edit.written().1, ["2026-08-04 08:00"]);
}

/// On its rule the start is an occurrence like any other: deleted where that day was.
#[test]
fn a_start_put_on_its_rule_is_deleted_on_its_day_only() {
    let series = begun_beside_its_rule(&[BEGUN]);
    let written = |to, rule| {
        let mut edit = all_of(&series, to).setting(Some(rule));
        // Set back to what it was after it had moved with the date.
        edit.rule.as_mut().unwrap().touched = true;
        edit.written().1
    };
    let none: [&str; 0] = [];
    assert_eq!(written("2026-08-05 08:00", "FREQ=WEEKLY;BYDAY=WE"), none);
    let both = "FREQ=WEEKLY;BYDAY=MO,WE";
    assert_eq!(written("2026-08-03 09:00", both), ["2026-08-03 09:00"]);
}

#[test]
fn a_start_that_leaves_its_rule_stays_deleted() {
    let series = repeating("FREQ=WEEKLY;BYDAY=MO", BEGUN).without(&[BEGUN]);
    let edit = all_of(&series, "2026-08-03 09:00").setting(Some("FREQ=WEEKLY;BYDAY=WE"));
    assert_eq!(edit.written().1, ["2026-08-03 09:00"]);
}

/// 18:00 is nearer to the next midnight: the exception would have deleted the next day.
#[test]
fn a_deleted_evening_is_its_own_day_once_the_series_is_all_day() {
    let daily = repeating("FREQ=DAILY", "2026-08-20 18:00").without(&["2026-08-27 18:00"]);
    let edit = Edit {
        all_day: true,
        ..Edit::new(&daily, "2026-08-24 18:00", "2026-08-23 22:00")
    };
    assert_eq!(edit.written().1, ["2026-08-26 22:00"]);
    // Daily at 19:00 in New York is 01:00 in Berlin: the deleted Monday is the Tuesday it
    // was seen on.
    let evenings = repeating("FREQ=DAILY", "2026-08-24 23:00");
    let evenings = evenings.without(&["2026-09-07 23:00"]).in_zone(NY);
    let edit = Edit {
        all_day: true,
        ..Edit::new(&evenings, "2026-08-31 23:00", "2026-08-31 22:00")
    };
    let tuesdays = edit.setting(Some("FREQ=WEEKLY;BYDAY=TU"));
    assert_eq!(tuesdays.written().1, ["2026-09-07 22:00"]);
}

/// The zone of its start, and of its end.
fn zones(edit: &Edit<'_>) -> [Option<String>; 2] {
    let series = edit.answer().unwrap();
    [series.tzid, series.end_tzid]
}

#[test]
fn it_keeps_its_zones_while_it_keeps_its_kind() {
    let own = [Some(NY.to_owned()), Some("Asia/Tokyo".to_owned())];
    let none = [None, None];
    let flight = mondays().in_zone(NY);
    assert_eq!(zones(&Edit::new(&flight, SECOND, SECOND)), own);
    let single = Edit::new(&flight, SECOND, SECOND).setting(None);
    assert_eq!(single.answer().unwrap().recurrence, None);
    assert_eq!(zones(&single), own);
    let mut all_day = Edit::new(&flight, SECOND, "2026-08-09 22:00");
    all_day.all_day = true;
    assert_eq!(zones(&all_day), none);
    assert_eq!(zones(&all_day.setting(Some(""))), none);

    let days = repeating("FREQ=WEEKLY", "2026-08-02 22:00").of_days();
    let days = days.without(&["2026-08-23 22:00"]);
    let mut timed = Edit::new(&days, "2026-08-09 22:00", "2026-08-10 07:00");
    timed.all_day = false;
    let here = Some("Europe/Berlin".to_owned());
    assert_eq!(zones(&timed), [here.clone(), here]);
    assert_eq!(timed.written().1, ["2026-08-24 07:00"], "at the new time");
}

#[test]
fn an_end_is_settled_on_the_calendar_it_comes_from() {
    let old = "FREQ=DAILY;UNTIL=20261110T235959Z";
    let ny = repeating(old, "2026-11-03 00:00").in_zone(NY);
    let cut = "2026-11-07 00:00";
    let rest = |ends_by_date| Edit {
        ends_by_date,
        ..Edit::new(&ny, cut, cut)
    };
    let date = "UNTIL=20261111T045959Z";
    let just_before = "UNTIL=20261110T235958Z";
    assert_eq!(rest(true).written().0, format!("FREQ=DAILY;{date}"));
    assert_eq!(rest(false).written().0, format!("FREQ=DAILY;{just_before}"));

    // Its rule was set with the end left alone: another calendar gets it settled (D4).
    let set = "FREQ=DAILY;INTERVAL=2;UNTIL=20261110T235959Z";
    let written = |ends_by_date, elsewhere| {
        let edit = Edit {
            elsewhere,
            ..rest(ends_by_date)
        };
        edit.setting(Some(set)).written().0
    };
    assert_eq!(written(true, true), format!("FREQ=DAILY;INTERVAL=2;{date}"));
    assert_eq!(
        written(false, true),
        format!("FREQ=DAILY;INTERVAL=2;{just_before}")
    );
    assert_eq!(written(true, false), set);

    let whole = |ends_by_date| {
        let written = new_series_recurrence(&ny.read(), &[], ends_by_date, berlin());
        written.unwrap().rrule
    };
    assert_eq!(whole(true), format!("FREQ=DAILY;{date}"));
    assert_eq!(whole(false), format!("FREQ=DAILY;{just_before}"));
}

#[test]
fn a_whole_series_goes_elsewhere_with_what_was_deleted() {
    let left_out = |master: &GivenRow, rows: &[GivenRow]| {
        let written = new_series_recurrence(&master.read(), &read_rows(rows), false, berlin());
        written.map(|repeats| (repeats.rrule, texts(&repeats.exceptions)))
    };
    let deleted = "2026-08-10 08:00";
    let place = "2026-08-17 08:00";
    let listed = mondays().by("RRULE:FREQ=WEEKLY").without(&[deleted, place]);
    let rows = [changed(place), cancelled("2026-08-24 08:00")];
    let both = vec![deleted.to_owned(), "2026-08-24 08:00".into()];
    assert_eq!(
        left_out(&listed, &rows),
        Some(("RRULE:FREQ=WEEKLY".into(), both))
    );
    // One the rule has nothing at, and one of a rule nobody can read, stay as they are.
    for rrule in ["FREQ=WEEKLY;BYDAY=WE", "RSCALE=GREGORIAN;FREQ=WEEKLY"] {
        let kept = left_out(&mondays().by(rrule).without(&[deleted]), &[]);
        assert_eq!(kept, Some((rrule.into(), vec![deleted.into()])));
    }
    assert_eq!(left_out(&mondays().once(), &[]), None);
}
