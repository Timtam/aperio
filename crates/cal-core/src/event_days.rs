//! The days of the device an event stands on, and from when to when it takes
//! up each of them.
//!
//! An event of days covers its days without the last, which is the day after
//! it. A timed one covers every day it runs into, so a meeting from 23:00 to
//! 01:00 stands on two; one that ends at midnight does not reach the next day.
//! Whatever its end says, an event stands on the day it starts.
//!
//! An event of days is held as the device's midnight, so its days are read off
//! the device's clock as those of a timed one are.

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc};
use serde::{Deserialize, Serialize};

use cal_zone::{WallPolicy, Zone};

/// The minutes of a day in a view, 24:00 included.
const MINUTES_PER_DAY: u16 = 24 * 60;

/// The first and the last day an event covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventDays {
    #[cfg_attr(feature = "ts-export", ts(type = "string"))]
    pub first: NaiveDate,
    #[cfg_attr(feature = "ts-export", ts(type = "string"))]
    pub last: NaiveDate,
}

/// Which of its days an event is on, for one that covers several.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayOfEvent {
    /// Counted from 1.
    pub day: i64,
    pub of: i64,
}

impl EventDays {
    /// The days an event covers on the clock of `device`.
    pub fn of(start: DateTime<Utc>, end: DateTime<Utc>, all_day: bool, device: Zone) -> Self {
        let first = device.wall(start).date();
        let until = device.wall(end).date();
        let reached = !all_day && midnight(until, device).is_some_and(|at| at < end);
        let last = if reached {
            Some(until)
        } else {
            until.pred_opt()
        };
        Self {
            first,
            last: last.unwrap_or(first).max(first),
        }
    }

    /// Which of the days `day` is; `None` for an event of one day.
    pub fn at(&self, day: NaiveDate) -> Option<DayOfEvent> {
        (self.first < self.last).then(|| DayOfEvent {
            day: (day - self.first).num_days() + 1,
            of: (self.last - self.first).num_days() + 1,
        })
    }
}

/// When `day` begins on the clock of `device`: at the first moment the clock
/// shows, where it skips midnight.
pub(crate) fn midnight(day: NaiveDate, device: Zone) -> Option<DateTime<Utc>> {
    device.to_utc(day.and_time(NaiveTime::MIN), WallPolicy::Rfc5545)
}

/// From when to when an event takes up `day`, in minutes of the device's
/// clock: 00:00 where it began before, 24:00 where it goes on after. The hours
/// are those the clock shows, on the days it is changed too.
pub fn minutes_on(
    day: NaiveDate,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    device: Zone,
) -> (u16, u16) {
    let minute = |at: NaiveDateTime| {
        if at.date() != day {
            return if at.date() < day { 0 } else { MINUTES_PER_DAY };
        }
        // To the nearest: an event that ends at 23:59:59 fills its day.
        let minutes = (at.num_seconds_from_midnight() + 30) / 60;
        u16::try_from(minutes).unwrap_or(MINUTES_PER_DAY)
    };
    let from = minute(device.wall(start));
    // An hour the clock shows twice can end before it begins.
    (from, minute(device.wall(end)).max(from))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().expect("an instant")
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().expect("a day")
    }

    fn zone(name: &str) -> Zone {
        Zone::named(name).expect("tzdata knows it")
    }

    fn days(start: &str, end: &str, all_day: bool, device: &str) -> (String, String) {
        let days = EventDays::of(at(start), at(end), all_day, zone(device));
        (days.first.to_string(), days.last.to_string())
    }

    fn two(first: &str, last: &str) -> (String, String) {
        (first.to_owned(), last.to_owned())
    }

    #[test]
    fn an_event_of_days_ends_the_day_before_its_end() {
        // Two weeks from 20 May, in Berlin's summer.
        let vacation = days(
            "2026-05-19T22:00:00Z",
            "2026-06-02T22:00:00Z",
            true,
            "Europe/Berlin",
        );
        assert_eq!(vacation, two("2026-05-20", "2026-06-02"));
        let one = days(
            "2026-05-19T22:00:00Z",
            "2026-05-20T22:00:00Z",
            true,
            "Europe/Berlin",
        );
        assert_eq!(one, two("2026-05-20", "2026-05-20"));
        // No end of its own.
        let bare = days(
            "2026-05-19T22:00:00Z",
            "2026-05-19T22:00:00Z",
            true,
            "Europe/Berlin",
        );
        assert_eq!(bare, two("2026-05-20", "2026-05-20"));
    }

    #[test]
    fn an_event_of_days_keeps_its_days_over_a_change_of_the_clock() {
        // 28 to 30 March 2026; the clocks go forward on the 29th.
        let days = EventDays::of(
            at("2026-03-27T23:00:00Z"),
            at("2026-03-30T22:00:00Z"),
            true,
            zone("Europe/Berlin"),
        );
        assert_eq!(
            (days.first, days.last),
            (day("2026-03-28"), day("2026-03-30"))
        );
        assert_eq!(
            days.at(day("2026-03-30")),
            Some(DayOfEvent { day: 3, of: 3 })
        );
    }

    #[test]
    fn a_timed_event_covers_every_day_it_runs_into() {
        let zone = "Europe/Berlin";
        let late = days("2026-06-10T21:00:00Z", "2026-06-10T23:00:00Z", false, zone);
        assert_eq!(late, two("2026-06-10", "2026-06-11"));
        let until_midnight = days("2026-06-10T21:00:00Z", "2026-06-10T22:00:00Z", false, zone);
        assert_eq!(until_midnight, two("2026-06-10", "2026-06-10"));
        let backwards = days("2026-06-10T21:00:00Z", "2026-06-08T21:00:00Z", false, zone);
        assert_eq!(backwards, two("2026-06-10", "2026-06-10"));
    }

    /// Cuba's clocks skip midnight: 8 March 2026 begins at 01:00.
    #[test]
    fn a_day_without_a_midnight_begins_at_its_first_moment() {
        let zone = "America/Havana";
        let until_its_start = days("2026-03-08T02:00:00Z", "2026-03-08T05:00:00Z", false, zone);
        assert_eq!(until_its_start, two("2026-03-07", "2026-03-07"));
        let into_it = days("2026-03-08T02:00:00Z", "2026-03-08T05:30:00Z", false, zone);
        assert_eq!(into_it, two("2026-03-07", "2026-03-08"));
    }

    #[test]
    fn an_event_of_one_day_says_nothing_of_its_days() {
        let one = EventDays {
            first: day("2026-06-10"),
            last: day("2026-06-10"),
        };
        assert_eq!(one.at(day("2026-06-10")), None);
    }

    #[test]
    fn a_day_holds_its_own_part_of_an_event() {
        let berlin = zone("Europe/Berlin");
        let (start, end) = (at("2026-06-10T21:00:00Z"), at("2026-06-11T23:30:00Z"));
        let on = |text| minutes_on(day(text), start, end, berlin);
        assert_eq!(on("2026-06-10"), (23 * 60, 24 * 60));
        assert_eq!(on("2026-06-11"), (0, 24 * 60));
        assert_eq!(on("2026-06-12"), (0, 90));
    }

    /// 09:00 stands at 09:00 on the day the clocks change, 8 hours after its
    /// midnight.
    #[test]
    fn the_hours_are_those_the_clock_shows() {
        let berlin = zone("Europe/Berlin");
        let spring = minutes_on(
            day("2026-03-29"),
            at("2026-03-29T07:00:00Z"),
            at("2026-03-29T08:00:00Z"),
            berlin,
        );
        assert_eq!(spring, (9 * 60, 10 * 60));
        // 02:45 to 02:15, the hour that comes twice in October.
        let autumn = minutes_on(
            day("2026-10-25"),
            at("2026-10-25T00:45:00Z"),
            at("2026-10-25T01:15:00Z"),
            berlin,
        );
        assert_eq!(autumn, (165, 165));
    }
}
