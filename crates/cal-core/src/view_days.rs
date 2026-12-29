//! Which days a calendar view shows, which it shows next, and the days a frontend offers
//! by name. All of it counts in days of the calendar: no clock and no zone.

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::calendar_week::first_day_of_week;

/// A view of the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum DatedView {
    Day,
    Week,
    /// A month, day by day.
    Month,
    /// A month in whole weeks, with the days of its neighbours that fill the first and
    /// the last one.
    MonthGrid,
    Year,
    /// What comes from a day on.
    Agenda,
}

/// The days a view shows, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ViewDays {
    pub first: NaiveDate,
    pub last: NaiveDate,
}

/// How far an agenda looks ahead.
const AGENDA: Days = Days::new(30);
const ONE_WEEK: Days = Days::new(7);

/// The days `view` shows around `day`. `week_starts_on`: 0 = Sunday … 6 = Saturday.
pub fn view_days(view: DatedView, day: NaiveDate, week_starts_on: u32) -> ViewDays {
    let first_of = |month: u32| day.with_day(1).and_then(|day| day.with_month(month));
    let whole = |from: Option<NaiveDate>, months: u32| {
        let first = from.unwrap_or(day);
        let after = first.checked_add_months(Months::new(months));
        let last = after.and_then(|day| day.pred_opt()).unwrap_or(first);
        ViewDays { first, last }
    };
    let week = |day| first_day_of_week(day, week_starts_on);
    match view {
        DatedView::Day => ViewDays {
            first: day,
            last: day,
        },
        DatedView::Week => ViewDays {
            first: week(day),
            last: week(day) + Days::new(6),
        },
        DatedView::Month => whole(first_of(day.month()), 1),
        DatedView::MonthGrid => {
            let month = view_days(DatedView::Month, day, week_starts_on);
            ViewDays {
                first: week(month.first),
                last: week(month.last) + Days::new(6),
            }
        }
        DatedView::Year => whole(first_of(1), 12),
        DatedView::Agenda => ViewDays {
            first: day,
            last: day + AGENDA,
        },
    }
}

/// The day `view` stands on after a step to the next period, or to the one before
/// (`back`). A month that is too short ends on its last day.
pub fn other_period(view: DatedView, day: NaiveDate, back: bool) -> NaiveDate {
    let days = |count| match back {
        true => day.checked_sub_days(count),
        false => day.checked_add_days(count),
    };
    let months = |count| match back {
        true => day.checked_sub_months(Months::new(count)),
        false => day.checked_add_months(Months::new(count)),
    };
    let there = match view {
        DatedView::Day => days(Days::new(1)),
        DatedView::Week => days(ONE_WEEK),
        DatedView::Month | DatedView::MonthGrid | DatedView::Agenda => months(1),
        DatedView::Year => months(12),
    };
    there.unwrap_or(day)
}

/// A day people name instead of looking up its date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum NamedDay {
    Today,
    Tomorrow,
    Weekend,
    NextWeek,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayOffer {
    pub name: NamedDay,
    pub day: NaiveDate,
}

/// The days a frontend offers by name on `today`, in their order. The set is fixed: four
/// that one learns are worth more than a list to look after, and a date field takes every
/// other day.
///
/// The weekend is the coming Saturday: today on a Saturday, and six days on said on a
/// Sunday. Next week begins on the day your weeks do, and never today.
pub fn day_offers(today: NaiveDate, week_starts_on: u32) -> Vec<DayOffer> {
    const SATURDAY: u32 = 6;
    let to_saturday = SATURDAY - today.weekday().num_days_from_sunday();
    [
        (NamedDay::Today, today),
        (NamedDay::Tomorrow, today + Days::new(1)),
        (NamedDay::Weekend, today + Days::new(to_saturday.into())),
        (
            NamedDay::NextWeek,
            first_day_of_week(today, week_starts_on) + ONE_WEEK,
        ),
    ]
    .map(|(name, day)| DayOffer { name, day })
    .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUNDAY: u32 = 0;
    const MONDAY: u32 = 1;
    const SATURDAY: u32 = 6;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn shown(view: DatedView, on: &str, week_starts_on: u32) -> (String, String) {
        let days = view_days(view, day(on), week_starts_on);
        (days.first.to_string(), days.last.to_string())
    }

    fn days(first: &str, last: &str) -> (String, String) {
        (first.into(), last.into())
    }

    #[test]
    fn a_view_shows_whole_periods() {
        // A Wednesday.
        let on = "2026-08-19";
        assert_eq!(shown(DatedView::Day, on, MONDAY), days(on, on));
        assert_eq!(
            shown(DatedView::Week, on, MONDAY),
            days("2026-08-17", "2026-08-23")
        );
        assert_eq!(
            shown(DatedView::Week, on, SUNDAY),
            days("2026-08-16", "2026-08-22")
        );
        assert_eq!(
            shown(DatedView::Week, on, SATURDAY),
            days("2026-08-15", "2026-08-21")
        );
        assert_eq!(
            shown(DatedView::Year, on, MONDAY),
            days("2026-01-01", "2026-12-31")
        );
        assert_eq!(shown(DatedView::Agenda, on, MONDAY), days(on, "2026-09-18"));
    }

    /// The days that fill its first and last week are shown, so they are read as well.
    #[test]
    fn a_month_is_shown_in_whole_weeks() {
        let on = "2026-07-31";
        assert_eq!(
            shown(DatedView::MonthGrid, on, MONDAY),
            days("2026-06-29", "2026-08-02")
        );
        assert_eq!(
            shown(DatedView::MonthGrid, on, SUNDAY),
            days("2026-06-28", "2026-08-01")
        );
        assert_eq!(shown(DatedView::Month, on, MONDAY), days("2026-07-01", on));
        for month in 1..=12 {
            let on = NaiveDate::from_ymd_opt(2028, month, 29).unwrap();
            let shown = view_days(DatedView::MonthGrid, on, MONDAY);
            assert_eq!(((shown.last - shown.first).num_days() + 1) % 7, 0);
            assert!(shown.first <= on.with_day(1).unwrap() && on <= shown.last);
        }
    }

    #[test]
    fn a_step_goes_one_period_on_or_back() {
        for (view, back, there) in [
            (DatedView::Day, true, "2026-01-30"),
            (DatedView::Day, false, "2026-02-01"),
            (DatedView::Week, false, "2026-02-07"),
            // A month without a 31st.
            (DatedView::Month, false, "2026-02-28"),
            (DatedView::Agenda, false, "2026-02-28"),
            (DatedView::MonthGrid, true, "2025-12-31"),
            (DatedView::Year, false, "2027-01-31"),
        ] {
            let on = other_period(view, day("2026-01-31"), back);
            assert_eq!(on, day(there), "{view:?} {back}");
        }
        let leap = other_period(DatedView::Year, day("2028-02-29"), false);
        assert_eq!(leap, day("2029-02-28"));
    }

    fn offered(today: &str, week_starts_on: u32) -> [String; 4] {
        let offers = day_offers(day(today), week_starts_on);
        let names: Vec<_> = offers.iter().map(|offer| offer.name).collect();
        assert_eq!(
            names,
            [
                NamedDay::Today,
                NamedDay::Tomorrow,
                NamedDay::Weekend,
                NamedDay::NextWeek
            ]
        );
        [0, 1, 2, 3].map(|at| offers[at].day.to_string())
    }

    #[test]
    fn four_days_go_by_their_names() {
        let wednesday = ["2026-08-19", "2026-08-20", "2026-08-22", "2026-08-24"];
        assert_eq!(offered("2026-08-19", MONDAY), wednesday);
        // On a Saturday the weekend is today, on a Sunday it is the next one.
        assert_eq!(offered("2026-08-22", MONDAY)[2], "2026-08-22");
        assert_eq!(offered("2026-08-23", MONDAY)[2], "2026-08-29");
        assert_eq!(offered("2026-12-31", MONDAY)[1], "2027-01-01");
    }

    #[test]
    fn next_week_begins_when_your_weeks_do_and_never_today() {
        assert_eq!(offered("2026-08-19", SUNDAY)[3], "2026-08-23");
        assert_eq!(offered("2026-08-19", SATURDAY)[3], "2026-08-22");
        assert_eq!(offered("2026-08-24", MONDAY)[3], "2026-08-31");
        assert_eq!(offered("2026-08-23", MONDAY)[3], "2026-08-24");
    }
}
