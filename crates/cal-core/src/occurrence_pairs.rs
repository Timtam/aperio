//! The occurrence of one series that stands for an occurrence of another.
//!
//! The copies of an appointment are series of their own, and may repeat otherwise: which
//! occurrence of a copy is meant when one of another is changed is found here.

use cal_zone::WallPolicy;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Serialize};

use crate::day_drag::dropped_on_day;
use crate::expansion::{occurrences_between, Row, Series};
use crate::group_zone_carry::PAIRING;
use crate::series_split::{deleted_slots, slot_in};
use crate::series_times::EventTimes;
use crate::{same_slot, Zone};

/// An instant, and whether it is a day of a series of days.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Placed {
    pub at: DateTime<Utc>,
    pub all_day: bool,
}

impl Placed {
    /// The day of `device` it names: a day of a series of days by its nearest midnight, as
    /// others store it hours away (95).
    pub fn day(&self, device: Zone) -> NaiveDate {
        let day = device.wall(self.at).date();
        let next = day.succ_opt().unwrap_or(day);
        let far = |day| (self.at - midnight(day, device)).abs();
        if self.all_day && far(next) < far(day) {
            next
        } else {
            day
        }
    }

    /// Whether both stand for one appointment: less than half a day apart where both have
    /// a time of day, else on one day of `device`. An all-day copy of a meeting at 15:00 is
    /// that day's, not the next one's, whose midnight is nearer.
    pub fn pairs_with(&self, other: &Self, device: Zone) -> bool {
        if self.all_day || other.all_day {
            self.day(device) == other.day(device)
        } else {
            (self.at - other.at).abs() < PAIRING
        }
    }
}

/// When `day` begins on `device`.
fn midnight(day: NaiveDate, device: Zone) -> DateTime<Utc> {
    let wall = day.and_time(NaiveTime::MIN);
    let begins = device.to_utc(wall, WallPolicy::Rfc5545);
    begins.unwrap_or_else(|| wall.and_utc())
}

/// When the first occurrence of `master` starts that is not over at `from`.
///
/// Not over, rather than starting then: copies often start a little apart, 09:00 at work
/// and 08:45 for the walk over. By the start alone the copy already under way would have
/// been cut a whole period late.
///
/// What there is, is what is shown (141), and an occurrence counts at its slot, not where
/// it was moved. `None` where nothing is left of it.
pub fn first_occurrence_from(
    master: &Row<'_>,
    from: DateTime<Utc>,
    rows: &[Row<'_>],
    device: Zone,
) -> Option<DateTime<Utc>> {
    let Some(series) = &master.series else {
        return (master.end > from).then_some(master.start);
    };
    let length = (master.end - master.start).max(Duration::zero());
    let shown = Series {
        exceptions: &deleted_slots(master, rows),
        ..*series
    };
    // Every week is found at once, and a rule for every third year has to be found too:
    // nothing is not a harmless answer.
    [400, 1_200, 4_000, 15_000].into_iter().find_map(|days| {
        let until = from + Duration::days(days);
        let starts = occurrences_between(&shown, device, from - length, until)
            // A rule nobody can read shows the series itself.
            .unwrap_or_else(|| vec![master.start]);
        starts.into_iter().find(|start| *start + length > from)
    })
}

/// The occurrence of a copy that is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PairedOccurrence {
    /// Where the rule puts it.
    pub slot: DateTime<Utc>,
    /// Which of the rows its provider keeps for it, where it was changed before.
    pub row: Option<usize>,
}

/// The occurrence of `master` that stands for the changed one at `slot`, where the rule of
/// the other series puts it (K9 to K11): the first on its day where that is a series of
/// days, else the nearest.
///
/// It is chosen from the rule as it runs. One that is deleted pairs with nothing, rather
/// than hand its place to a neighbour in a series that repeats within a day. `None` where
/// none is that near.
pub fn paired_occurrence(
    master: &Row<'_>,
    slot: Placed,
    rows: &[Row<'_>],
    device: Zone,
) -> Option<PairedOccurrence> {
    let series = master.series.as_ref()?;
    let all_day = series.all_day;
    // A day and a half to either side holds every occurrence of its day.
    let reach = PAIRING * 3;
    let near = occurrences_between(&series.by_rule(), device, slot.at - reach, slot.at + reach)
        .unwrap_or_else(|| vec![series.start])
        .into_iter()
        .filter(|at| slot.pairs_with(&Placed { at: *at, all_day }, device))
        .min_by_key(|at| match slot.all_day {
            true => Duration::zero(),
            false => (*at - slot.at).abs(),
        })?;
    let is_here = |at: DateTime<Utc>| same_slot(at, near, all_day);
    if deleted_slots(master, rows).into_iter().any(is_here) {
        return None;
    }
    let row = rows
        .iter()
        .position(|row| !row.cancelled && slot_in(master.id, row).is_some_and(is_here));
    Some(PairedOccurrence { slot: near, row })
}

/// When something takes place, and on which clock.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TimesOnClock {
    #[serde(flatten)]
    pub times: EventTimes,
    pub all_day: bool,
    /// The zone it keeps its time of day in; `None` for this device's.
    pub tzid: Option<String>,
}

impl TimesOnClock {
    fn placed(&self) -> Placed {
        Placed {
            at: self.times.start,
            all_day: self.all_day,
        }
    }

    /// It on `day` of `device`, in its own kind (3.8b): as many days as it had, or as long
    /// as it was at its own time of day.
    pub fn on_day(&self, day: NaiveDate, device: Zone) -> EventTimes {
        if !self.all_day {
            let tzid = self.tzid.as_deref();
            return dropped_on_day(self.times, false, tzid, day, device);
        }
        let days = nearest_days(self.times.length()).max(1);
        EventTimes {
            start: midnight(day, device),
            end: midnight(day + Duration::days(days), device),
        }
    }
}

/// Where a copy goes when "this and all following" made the changed event all-day, or gave
/// it a time of day (3.8c): as many days from its new day as `cut`, the place the copy is
/// cut at, was from it before.
///
/// Two times of day are apart by whole days as they pair: a copy at 00:15 of a meeting at
/// 23:45 the evening before is on that meeting's day. Otherwise by the days they name.
pub fn kind_changed_onto(
    cut: Placed,
    before: Placed,
    after: &TimesOnClock,
    device: Zone,
) -> EventTimes {
    let days = if cut.all_day || before.all_day {
        cut.day(device) - before.day(device)
    } else {
        Duration::days(nearest_days(cut.at - before.at))
    };
    after.on_day(after.placed().day(device) + days, device)
}

/// `span` in whole days: a day may be an hour longer or shorter.
fn nearest_days(span: Duration) -> i64 {
    let half = Duration::hours(12);
    (span + half)
        .num_milliseconds()
        .div_euclid(Duration::days(1).num_milliseconds())
}

#[cfg(test)]
#[path = "occurrence_pairs_tests.rs"]
mod tests;
