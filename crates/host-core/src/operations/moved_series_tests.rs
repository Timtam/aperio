use cal_core::{override_id, EventRecurrence};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};

use super::*;
use crate::write_fixture::event;

/// The start of the occurrence of day `day` in August 2026.
fn at(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 8, day, 8, 0, 0).unwrap()
}

/// Every day of August from the third on at eight, without the ones of `skipped`.
fn daily(id: &str, calendar: &str, skipped: &[u32]) -> Event {
    Event {
        start: at(3),
        end: at(3) + Duration::hours(1),
        recurrence: Some(EventRecurrence {
            rrule: "FREQ=DAILY;COUNT=20".into(),
            exceptions: skipped.iter().map(|day| at(*day)).collect(),
        }),
        ..event(id, calendar)
    }
}

/// The occurrence of `day` of `series`, called `title`.
fn apart(series: &Event, day: u32, title: &str) -> Event {
    Event {
        id: override_id(&series.id, at(day)),
        title: title.into(),
        start: at(day),
        end: at(day) + Duration::hours(1),
        recurrence: None,
        ..series.clone()
    }
}

fn cancelled(row: Event) -> Event {
    let cancelled = true;
    Event { cancelled, ..row }
}

fn keeps() -> Keeps {
    Keeps {
        changed: true,
        in_steps: false,
        now: at(1),
    }
}

/// The series as it was when it was moved, with its changed occurrences, and the copy.
struct Moved {
    seen: Event,
    stood: Vec<Event>,
    copy: Copy,
}

impl Moved {
    /// A copy that says what the series said.
    fn of(seen: Event, stood: Vec<Event>) -> Moved {
        let series = Event {
            id: "aperio-new-1".into(),
            calendar_id: "cal-b".into(),
            ..seen.clone()
        };
        let copied = |row: &Event| Event {
            id: override_id(&series.id, slot_of(row).unwrap()),
            calendar_id: "cal-b".into(),
            ..row.clone()
        };
        let apart = stood.iter().map(copied).collect();
        let copy = Copy {
            begins: series.start,
            series,
            apart,
        };
        Moved { seen, stood, copy }
    }

    fn plain() -> Moved {
        Moved::of(daily("ev-1", "cal-a", &[]), Vec::new())
    }

    fn becomes(&mut self, now: &Event, rows: &[Event], keeps: &Keeps) -> u32 {
        let before = (&self.seen, self.stood.as_slice());
        taken_along(before, (now, rows), &mut self.copy, keeps)
    }

    /// The changed occurrences of the copy, by their day and what they are called.
    fn apart(&self) -> Vec<(u32, String)> {
        use chrono::Datelike;
        let of = |row: &Event| (slot_of(row).unwrap().day(), row.title.clone());
        self.copy.apart.iter().map(of).collect()
    }

    fn skipped(&self) -> Vec<DateTime<Utc>> {
        self.copy.series.recurrence.clone().unwrap().exceptions
    }
}

fn named(days: &[(u32, &str)]) -> Vec<(u32, String)> {
    let named = days.iter().map(|(day, title)| (*day, (*title).to_owned()));
    named.collect()
}

#[test]
fn nothing_became_of_it() {
    let series = daily("ev-1", "cal-a", &[5]);
    let rows = vec![apart(&series, 7, "Moved")];
    let mut it = Moved::of(series.clone(), rows.clone());

    assert_eq!(it.becomes(&series, &rows, &keeps()), 0);
    assert_eq!(it.apart(), named(&[(7, "Moved")]));
    assert_eq!(it.skipped(), [at(5)]);
}

#[test]
fn one_changed_since_goes_along_as_one_of_the_copy() {
    let mut it = Moved::plain();
    let now = it.seen.clone();
    let row = Event {
        etag: Some("e-9".into()),
        ..apart(&now, 7, "With Ada")
    };

    assert_eq!(it.becomes(&now, &[row], &keeps()), 0);
    let copy = &it.copy.apart[0];
    assert_eq!(copy.id, override_id("aperio-new-1", at(7)));
    assert_eq!((copy.calendar_id.as_str(), &copy.etag), ("cal-b", &None));
    assert_eq!(copy.title, "With Ada");
}

#[test]
fn one_deleted_since_goes_along() {
    let mut it = Moved::plain();
    let now = daily("ev-1", "cal-a", &[6]);

    assert_eq!(it.becomes(&now, &[], &keeps()), 0);
    assert_eq!(it.skipped(), [at(6)]);
    // And once more: it is not named twice.
    assert_eq!(it.becomes(&now, &[], &keeps()), 0);
    assert_eq!(it.skipped(), [at(6)]);
}

#[test]
fn one_kept_as_a_cancelled_row_is_a_deleted_one() {
    let mut it = Moved::plain();
    let now = it.seen.clone();
    let rows = [cancelled(apart(&now, 6, "Standup"))];

    assert_eq!(it.becomes(&now, &rows, &keeps()), 0);
    assert_eq!(it.skipped(), [at(6)]);
    assert!(it.copy.apart.is_empty());
}

#[test]
fn a_changed_one_named_among_the_exceptions_is_not_deleted() {
    let mut it = Moved::plain();
    let now = daily("ev-1", "cal-a", &[6]);
    let rows = [apart(&now, 6, "Later")];

    assert_eq!(it.becomes(&now, &rows, &keeps()), 0);
    assert!(it.skipped().is_empty());
    assert_eq!(it.apart(), named(&[(6, "Later")]));
}

#[test]
fn a_changed_one_deleted_since_goes_with_it() {
    let series = daily("ev-1", "cal-a", &[]);
    let mut it = Moved::of(series.clone(), vec![apart(&series, 7, "Moved")]);

    assert_eq!(it.becomes(&daily("ev-1", "cal-a", &[7]), &[], &keeps()), 0);
    assert!(it.copy.apart.is_empty());
    assert_eq!(it.skipped(), [at(7)]);
}

#[test]
fn one_deleted_there_that_you_changed_here_is_lost() {
    let series = daily("ev-1", "cal-a", &[]);
    let mut it = Moved::of(series.clone(), vec![apart(&series, 7, "Moved")]);
    it.copy.apart[0].title = "Mine".into();

    assert_eq!(it.becomes(&daily("ev-1", "cal-a", &[7]), &[], &keeps()), 1);
    assert_eq!(it.apart(), named(&[(7, "Mine")]));
    assert!(it.skipped().is_empty());
}

#[test]
fn one_only_you_changed_is_lost_where_it_is_deleted_there() {
    let mut it = Moved::plain();
    it.copy.apart = vec![apart(&it.copy.series, 7, "Mine")];

    assert_eq!(it.becomes(&daily("ev-1", "cal-a", &[7]), &[], &keeps()), 1);
    assert_eq!(it.apart(), named(&[(7, "Mine")]));
}

#[test]
fn both_changed_other_things_of_one() {
    let series = daily("ev-1", "cal-a", &[]);
    let row = apart(&series, 7, "Moved");
    let mut it = Moved::of(series.clone(), vec![row.clone()]);
    it.copy.apart[0].title = "Mine".into();
    let there = Event {
        location: Some("Room 4".into()),
        ..row
    };

    assert_eq!(it.becomes(&series, &[there], &keeps()), 0);
    let copy = &it.copy.apart[0];
    assert_eq!(
        (copy.title.as_str(), copy.location.as_deref()),
        ("Mine", Some("Room 4"))
    );
}

#[test]
fn both_changed_the_same_of_one() {
    let series = daily("ev-1", "cal-a", &[]);
    let row = apart(&series, 7, "Moved");
    let mut it = Moved::of(series.clone(), vec![row.clone()]);
    it.copy.apart[0].title = "Mine".into();
    let there = |title: &str| Event {
        title: title.into(),
        ..row.clone()
    };

    assert_eq!(it.becomes(&series, &[there("Theirs")], &keeps()), 1);
    assert_eq!(it.apart(), named(&[(7, "Mine")]));
    // To the same: there is nothing to lose.
    assert_eq!(it.becomes(&series, &[there("Mine")], &keeps()), 0);
}

#[test]
fn one_both_changed_first_after_the_move() {
    let mut it = Moved::plain();
    let mine = apart(&it.copy.series, 7, "Mine");
    it.copy.apart = vec![mine];
    let now = it.seen.clone();

    let same = [apart(&now, 7, "Mine")];
    assert_eq!(it.becomes(&now, &same, &keeps()), 0);
    let other = [apart(&now, 7, "Theirs")];
    assert_eq!(it.becomes(&now, &other, &keeps()), 1);
    assert_eq!(it.apart(), named(&[(7, "Mine")]));
}

#[test]
fn one_deleted_here_stays_deleted() {
    let mut it = Moved::plain();
    it.copy.skip(at(7));
    let now = it.seen.clone();

    assert_eq!(it.becomes(&now, &[apart(&now, 7, "New")], &keeps()), 0);
    assert_eq!(it.skipped(), [at(7)]);
    assert!(it.copy.apart.is_empty());
}

#[test]
fn one_that_is_back_there_is_back_in_the_copy() {
    let mut it = Moved::of(daily("ev-1", "cal-a", &[7]), Vec::new());
    let now = daily("ev-1", "cal-a", &[]);

    assert_eq!(it.becomes(&now, &[apart(&now, 7, "Back")], &keeps()), 0);
    assert!(it.skipped().is_empty());
    assert_eq!(it.apart(), named(&[(7, "Back")]));
}

#[test]
fn one_that_is_back_there_without_a_row_is_back_in_the_copy() {
    let was = daily("ev-1", "cal-a", &[7, 9]);
    let mut it = Moved::of(was.clone(), vec![cancelled(apart(&was, 8, "Off"))]);
    // Its row stays behind, the copy skips it.
    it.copy.apart.clear();
    it.copy.skip(at(8));
    let now = daily("ev-1", "cal-a", &[9]);

    assert_eq!(it.becomes(&now, &[], &keeps()), 0);
    assert_eq!(it.skipped(), [at(9)]);
    assert!(it.copy.apart.is_empty());
}

#[test]
fn one_that_is_back_there_is_lost_at_another_time() {
    let mut it = Moved::of(daily("ev-1", "cal-a", &[7]), Vec::new());
    it.copy.series.start += chrono::Duration::hours(1);
    it.copy.series.end += chrono::Duration::hours(1);
    let now = daily("ev-1", "cal-a", &[]);

    assert_eq!(it.becomes(&now, &[], &keeps()), 1);
}

#[test]
fn one_you_let_go_of_with_the_move_stays_away() {
    let series = daily("ev-1", "cal-a", &[]);
    let row = apart(&series, 7, "Moved");
    let mut it = Moved::of(series.clone(), vec![row.clone()]);
    it.copy.apart.clear();
    let there = Event {
        title: "Moved again".into(),
        ..row
    };

    assert_eq!(it.becomes(&series, &[there], &keeps()), 0);
    assert!(it.copy.apart.is_empty());
}

#[test]
fn one_that_says_again_what_the_series_says() {
    let series = daily("ev-1", "cal-a", &[]);
    let rows = vec![apart(&series, 7, "Moved"), apart(&series, 8, "Too")];
    let mut it = Moved::of(series.clone(), rows);
    it.copy.apart[1].title = "Mine".into();

    assert_eq!(it.becomes(&series, &[], &keeps()), 0);
    assert_eq!(it.apart(), named(&[(8, "Mine")]));
    assert!(it.skipped().is_empty());
}

#[test]
fn a_calendar_that_keeps_no_changed_ones_loses_them() {
    let mut it = Moved::plain();
    let now = daily("ev-1", "cal-a", &[6]);
    let none = Keeps {
        changed: false,
        ..keeps()
    };

    assert_eq!(it.becomes(&now, &[apart(&now, 7, "New")], &none), 1);
    assert!(it.copy.apart.is_empty());
    // A deleted one it keeps.
    assert_eq!(it.skipped(), [at(6)]);
}

#[test]
fn what_is_over_goes_along_only_where_it_all_goes_at_once() {
    let mut it = Moved::plain();
    let now = it.seen.clone();
    let rows = [apart(&now, 7, "Over"), apart(&now, 9, "To come")];
    let steps = Keeps {
        in_steps: true,
        now: at(8),
        ..keeps()
    };

    assert_eq!(it.becomes(&now, &rows, &steps), 1);
    assert_eq!(it.apart(), named(&[(9, "To come")]));

    let mut it = Moved::plain();
    let at_once = Keeps {
        now: at(8),
        ..keeps()
    };
    assert_eq!(it.becomes(&now, &rows, &at_once), 0);
    assert_eq!(it.apart(), named(&[(7, "Over"), (9, "To come")]));
}

#[test]
fn a_copy_at_another_time_takes_nothing_along() {
    let mut it = Moved::plain();
    it.copy.series.start += Duration::hours(2);
    it.copy.series.end += Duration::hours(2);
    let now = daily("ev-1", "cal-a", &[6]);

    assert_eq!(it.becomes(&now, &[apart(&now, 7, "New")], &keeps()), 2);
    assert!(it.copy.apart.is_empty() && it.skipped().is_empty());
}

/// Its days are those of the original then, but not the same occurrences.
/// One that is back there and says something else by now is one lost, not two.
#[test]
fn one_that_is_back_and_changed_is_lost_once() {
    let mut it = Moved::of(daily("ev-1", "cal-a", &[6]), Vec::new());
    it.copy.series.start += Duration::hours(2);
    it.copy.series.end += Duration::hours(2);
    let now = daily("ev-1", "cal-a", &[]);
    let rows = [apart(&now, 6, "Moved")];
    assert_eq!(it.becomes(&now, &rows, &keeps()), 1);
}

#[test]
fn a_copy_a_day_later_takes_nothing_along() {
    let mut it = Moved::plain();
    it.copy.series.start += Duration::days(1);
    it.copy.series.end += Duration::days(1);
    let now = daily("ev-1", "cal-a", &[6]);

    assert_eq!(it.becomes(&now, &[apart(&now, 7, "New")], &keeps()), 2);
    assert!(it.copy.apart.is_empty() && it.skipped().is_empty());
}

#[test]
fn one_the_copy_does_not_have_is_lost_where_it_was_changed() {
    let mut it = Moved::plain();
    it.copy.series.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;COUNT=2".into();
    let now = daily("ev-1", "cal-a", &[8]);

    assert_eq!(it.becomes(&now, &[apart(&now, 7, "New")], &keeps()), 1);
    // The deleted one is none of the copy anyway.
    assert!(it.skipped().is_empty());
}

#[test]
fn a_calendar_without_zones_of_their_own_sees_no_change_in_them() {
    let series = daily("ev-1", "cal-a", &[]);
    let row = Event {
        tzid: Some("America/New_York".into()),
        ..apart(&series, 7, "Moved")
    };
    let mut it = Moved::of(series.clone(), vec![row.clone()]);
    it.copy.apart[0].tzid = series.tzid.clone();
    let zone = it.copy.apart[0].tzid.clone();
    let there = Event {
        location: Some("Room 4".into()),
        start: row.start + Duration::hours(1),
        end: row.end + Duration::hours(1),
        ..row.clone()
    };

    assert_eq!(it.becomes(&series, &[there], &keeps()), 0);
    let copy = &it.copy.apart[0];
    assert_eq!(copy.start, at(7) + Duration::hours(1));
    assert_eq!(copy.location.as_deref(), Some("Room 4"));
    assert_eq!(copy.tzid, zone);

    // Nor is one of those yours, only as its zone is another.
    let mut it = Moved::of(series.clone(), vec![row]);
    it.copy.apart[0].tzid = series.tzid.clone();
    assert_eq!(it.becomes(&daily("ev-1", "cal-a", &[7]), &[], &keeps()), 0);
    assert!(it.copy.apart.is_empty());
}

#[test]
fn nobody_is_invited_to_somebody_elses_meeting() {
    let series = Event {
        organized_elsewhere: true,
        attendees: vec!["ada@example.com".into()],
        ..daily("ev-1", "cal-a", &[])
    };
    let row = apart(&series, 7, "Moved");
    let mut it = Moved::of(series.clone(), vec![row.clone()]);
    it.copy.series.attendees.clear();
    it.copy.apart[0].attendees.clear();

    // Who answered what is no change of it.
    let answered = Event {
        attendees: vec!["ada@example.com".into(), "bob@example.com".into()],
        ..row.clone()
    };
    assert_eq!(it.becomes(&series, &[answered], &keeps()), 0);
    let rows = [row, apart(&series, 9, "New")];
    assert_eq!(it.becomes(&series, &rows, &keeps()), 0);
    assert_eq!(it.apart(), named(&[(7, "Moved"), (9, "New")]));
    assert!(it.copy.apart.iter().all(|row| row.attendees.is_empty()));
}

/// The calendar it goes to has no colours of single events.
#[test]
fn a_colour_that_is_not_kept_is_no_change_of_yours() {
    let series = daily("ev-1", "cal-a", &[]);
    let row = Event {
        color_hex: Some("#ff0000".into()),
        ..apart(&series, 7, "Moved")
    };
    let moved = || {
        let mut it = Moved::of(series.clone(), vec![row.clone()]);
        it.copy.apart[0].color_hex = None;
        it
    };
    let mut it = moved();
    assert_eq!(it.becomes(&series, &[], &keeps()), 0);
    assert!(it.copy.apart.is_empty(), "it is set back there");

    let mut it = moved();
    let blue = Event {
        color_hex: Some("#0000ff".into()),
        title: "Blue".into(),
        ..row.clone()
    };
    assert_eq!(it.becomes(&series, &[blue], &keeps()), 0);
    assert_eq!(it.apart(), named(&[(7, "Blue")]));
    assert_eq!(it.copy.apart[0].color_hex, None);

    let mut it = moved();
    assert_eq!(it.becomes(&daily("ev-1", "cal-a", &[7]), &[], &keeps()), 0);
    assert!(it.copy.apart.is_empty() && it.skipped() == [at(7)]);
}

#[test]
fn whole_days_are_compared_as_days() {
    let day = |day| {
        let day = NaiveDate::from_ymd_opt(2026, 8, day).unwrap();
        day_of_this_device(Utc.from_utc_datetime(&day.and_hms_opt(12, 0, 0).unwrap()))
    };
    let series = |skipped: Vec<DateTime<Utc>>| Event {
        start: day(3),
        end: day(4),
        all_day: true,
        tzid: None,
        recurrence: Some(EventRecurrence {
            rrule: "FREQ=DAILY;COUNT=20".into(),
            exceptions: skipped,
        }),
        ..event("ev-1", "cal-a")
    };
    let mut it = Moved::of(series(Vec::new()), Vec::new());
    // Its provider names a day by another midnight than this device.
    let there = |at: DateTime<Utc>| at + Duration::hours(3);
    let now = series(vec![there(day(6))]);
    let row = Event {
        id: override_id("ev-1", there(day(7))),
        title: "New".into(),
        start: day(7),
        end: day(8),
        recurrence: None,
        ..now.clone()
    };

    assert_eq!(it.becomes(&now, &[row], &keeps()), 0);
    assert_eq!(it.skipped(), [day(6)]);
    assert_eq!(it.copy.apart[0].id, override_id("aperio-new-1", day(7)));
}
