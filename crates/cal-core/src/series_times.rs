//! How the times of a series move with it, on the clock it repeats on.

use cal_zone::WallPolicy;
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};

use crate::rrule_parts::{is_utc_date_time, parse_parts, part, rule_until_text, with_until};
use crate::series_end::{cut_before, utc_until, EndReading};
use crate::series_shift::days_follow_start;
use crate::wall_clock::{clock_of, series_end_on_clock, until_through};
use crate::{expansion_clock, ExpansionClock, Zone};

/// The clock a series repeats on: its zone, the days of `device` for one of days, or UTC.
#[derive(Clone, Copy, Debug)]
pub struct SeriesClock<'a> {
    pub all_day: bool,
    pub tzid: Option<&'a str>,
    pub device: Zone,
}

/// When something takes place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventTimes {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

impl EventTimes {
    pub fn length(&self) -> Duration {
        self.end - self.start
    }

    /// As long as it is, from `start` on.
    pub fn from(self, start: DateTime<Utc>) -> Self {
        Self {
            start,
            end: start + self.length(),
        }
    }
}

/// The day `at` falls on in `zone`, `days` later, at `time` there. A time the clock skips
/// is the one after the gap, one it shows twice the earlier. `at` where no day is that far
/// away.
pub(crate) fn moved_on(zone: Zone, at: DateTime<Utc>, days: i64, time: NaiveTime) -> DateTime<Utc> {
    Duration::try_days(days)
        .and_then(|days| zone.wall(at).date().and_time(time).checked_add_signed(days))
        .and_then(|wall| zone.to_utc(wall, WallPolicy::Rfc5545))
        .unwrap_or(at)
}

impl SeriesClock<'_> {
    pub fn zone(&self) -> Zone {
        match self.kind() {
            ExpansionClock::DeviceDays => self.device,
            ExpansionClock::Zone => clock_of(self.tzid).0,
            ExpansionClock::Utc => Zone::UTC,
        }
    }

    fn kind(&self) -> ExpansionClock {
        expansion_clock(self.all_day, self.tzid)
    }

    /// The day `at` falls on.
    pub fn day(&self, at: DateTime<Utc>) -> NaiveDate {
        self.zone().wall(at).date()
    }

    /// How many days `to` is later than `from`.
    pub fn days_between(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> i64 {
        (self.day(to) - self.day(from)).num_days()
    }

    /// `at` moved by `days`, and to the time of day of `time_of` where that is given: so
    /// each instant of a series moves with it, and its exceptions still meet the
    /// occurrences they cancel. A time the clock skips is the one after the gap.
    pub fn moved(
        &self,
        at: DateTime<Utc>,
        days: i64,
        time_of: Option<DateTime<Utc>>,
    ) -> DateTime<Utc> {
        let zone = self.zone();
        let time = zone.wall(time_of.unwrap_or(at)).time();
        moved_on(zone, at, days, time)
    }

    /// Where the date at `slot` of a series that starts at `start` stands once that starts at
    /// `next`, on the clock `to`: as far from the start as before, on both clocks. One whose
    /// time the clock skipped that day counts as if it had not.
    pub fn following(
        &self,
        start: DateTime<Utc>,
        slot: DateTime<Utc>,
        to: &SeriesClock<'_>,
        next: DateTime<Utc>,
    ) -> DateTime<Utc> {
        let (was, now) = (self.zone(), to.zone());
        let (first, shown) = (was.wall(start), was.wall(slot));
        let meant = shown.date().and_time(first.time());
        let is_it = was.to_utc(meant, WallPolicy::Rfc5545) == Some(slot);
        let there = if is_it { meant } else { shown };
        now.wall(next)
            .checked_add_signed(there - first)
            .and_then(|wall| now.to_utc(wall, WallPolicy::Rfc5545))
            .unwrap_or(slot)
    }

    /// The times of the date at `slot` of a series whose first one has those of `first`. One of
    /// days ends by the clock: a day has 23 or 25 hours where that changes.
    pub fn times_at(&self, first: EventTimes, slot: DateTime<Utc>) -> EventTimes {
        if !self.all_day {
            return first.from(slot);
        }
        EventTimes {
            start: slot,
            end: self.following(first.start, first.end, self, slot),
        }
    }

    /// The `UNTIL` of `rrule`, moved as the start moved from `from` to `to`; `None` for a
    /// rule without an `UTC` one, or where moving it by whole days gives the same.
    ///
    /// The bound of a timed series is an instant. Moved by whole days of UTC it slides an
    /// hour against the occurrences across a clock change, and left in place while the
    /// time of day changes, the last occurrence drops past it or a cut one comes back. A
    /// series of days reads its bound by its digits (decision 201), so these move as its
    /// days do.
    ///
    /// An end that reads as a cut only through the 105a guard is settled first
    /// ([`carried_end`], D4).
    pub fn moved_until(
        &self,
        rrule: &str,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Option<String> {
        let (_, parts) = parse_parts(rrule).ok()?;
        let written = part(&parts, "UNTIL").filter(|value| is_utc_date_time(value))?;
        let until =
            NaiveDateTime::parse_from_str(&written.to_ascii_uppercase(), "%Y%m%dT%H%M%SZ").ok()?;
        let zone = self.zone();
        let shift = zone.wall(to) - zone.wall(from);
        if self.all_day {
            let moved = until.checked_add_signed(shift)?;
            return Some(rule_until_text(moved.and_utc()));
        }

        let end = series_end_on_clock(rrule, from, false, self.tzid, None);
        if let Some(end) = end
            .as_ref()
            .filter(|end| end.reading == EndReading::ThroughDay)
        {
            // It is a date, not an instant (101b), and keeps its spelling wherever that
            // reads as its day on the new time as well.
            let last: NaiveDate = end.wall.get(..10)?.parse().ok()?;
            let day = last + Duration::days(self.days_between(from, to));
            let text = rule_until_text(until_through(day, rrule, to, false, self.tzid));
            return (text != format!("{}T235959Z", day.format("%Y%m%d"))).then_some(text);
        }
        let mut wall = zone.wall(until.and_utc());
        // An end that does not reach its own day (a cut) moves as "before the first
        // occurrence of that day". A cut at an occurrence the spring change pushed past
        // its gap ends at 03:29:59 for one of 02:30, and on a day without the change that
        // let 02:30 back in.
        if end.is_some_and(|end| end.end_day < wall.date().to_string()) {
            let first = wall.date().and_time(zone.wall(from).time());
            wall = wall.min(first - Duration::seconds(1));
        }
        let moved = zone.to_utc(wall.checked_add_signed(shift)?, WallPolicy::Rfc5545)?;
        Some(rule_until_text(match self.kind() {
            // It never spells the end of a day of UTC there (106a, D5): that would need
            // the guard.
            ExpansionClock::Zone => cut_before(moved + Duration::seconds(1), rrule),
            _ => moved,
        }))
    }
}

/// A stored rule ready to be counted, moved or carried to another calendar, settled on the
/// calendar it is read from (DESIGN-series-time-zone.md, 140a; D1, D4).
///
/// Only an end that reads as an instant through the 105a guard alone
/// ([`crate::SeriesEnd::guarded`]) changes. Where its own calendar stores an end as a date
/// (`ends_by_date`), it ends through its date and is written so. Everywhere else it is the
/// cut it reads as, and is spelled as one every reader reads alike.
pub fn carried_end(
    rrule: &str,
    start: DateTime<Utc>,
    clock: &SeriesClock<'_>,
    ends_by_date: bool,
) -> String {
    let (all_day, tzid) = (clock.all_day, clock.tzid);
    let end = series_end_on_clock(rrule, start, all_day, tzid, None);
    let until = match (end, utc_until(rrule)) {
        (Some(end), Some(until)) if end.guarded => until,
        _ => return rrule.to_owned(),
    };
    let settled = if ends_by_date {
        until_through(until.date_naive(), rrule, start, all_day, tzid)
    } else {
        cut_before(until + Duration::seconds(1), rrule)
    };
    with_until(rrule, &rule_until_text(settled))
}

/// The times a whole series gets from an edit made on the fields of one of its
/// occurrences.
///
/// The edit is read as a change: the days the date moved move the start of the series by
/// as many, a new time of day becomes that of the series, and its length is the edited
/// one. Untouched fields leave the series where it was.
///
/// `fields` is the clock the fields stand on. A time typed there is a new one even where
/// the clock of the series reads it as before. A series that was `all_day` and gets a time
/// of day has it, too, as the fields say it: it had no clock of its own to read it on.
pub fn times_from_occurrence(
    series: EventTimes,
    all_day: bool,
    occurrence: EventTimes,
    edited: EventTimes,
    clock: &SeriesClock<'_>,
    fields: Zone,
) -> EventTimes {
    if edited == occurrence {
        return series;
    }
    let days_on = |zone: Zone, to: DateTime<Utc>, from: DateTime<Utc>| {
        (zone.wall(to).date() - zone.wall(from).date()).num_days()
    };
    if clock.all_day {
        // A run of days of this device.
        let device = clock.device;
        let midnight = |day: NaiveDate| {
            let wall = NaiveDateTime::from(day);
            device.to_utc(wall, WallPolicy::Rfc5545)
        };
        let moved = days_on(device, edited.start, occurrence.start);
        let first = device.wall(series.start).date() + Duration::days(moved);
        let last = first + Duration::days(days_on(device, edited.end, edited.start));
        return match (midnight(first), midnight(last)) {
            (Some(start), Some(end)) => EventTimes { start, end },
            _ => series,
        };
    }
    if all_day {
        let day = |at| clock.device.wall(at).date();
        let typed = fields.wall(edited.start);
        let first = day(series.start) + (typed.date() - day(occurrence.start));
        let start = fields.to_utc(first.and_time(typed.time()), WallPolicy::Rfc5545);
        return start.map_or(series, |start| edited.from(start));
    }
    let time = |at| {
        let time = fields.wall(at).time();
        time.format("%H:%M").to_string()
    };
    let has_new_time = time(edited.start) != time(occurrence.start);
    // An untouched time moves by the dates that were changed, counted where they stand:
    // on another clock one moved past a clock change near midnight would count a day too
    // many. A new time counts on the clock of the series, where it may be another day.
    let days = if has_new_time {
        clock.days_between(occurrence.start, edited.start)
    } else {
        days_on(fields, edited.start, occurrence.start)
    };
    let start = clock.moved(series.start, days, has_new_time.then_some(edited.start));
    edited.from(start)
}

/// The exceptions of a series whose start moved from `was` to `now`, at its new time of
/// day: at the old one they cancel nothing, and what was deleted comes back.
///
/// Each takes the new time on the day its occurrence moves to. A new time can be another
/// day on the clock of the series while the device shows the same date. Where the days of
/// the rule follow its start its occurrences move to that day, and so do the exceptions.
/// A rule that names its days keeps them. A series of days is left alone.
pub fn exceptions_at_new_time(
    rrule: &str,
    exceptions: &[DateTime<Utc>],
    was: DateTime<Utc>,
    now: DateTime<Utc>,
    clock: &SeriesClock<'_>,
) -> Vec<DateTime<Utc>> {
    if clock.all_day || clock.moved(was, 0, Some(now)) == clock.moved(was, 0, None) {
        return exceptions.to_vec();
    }
    let days = if days_follow_start(rrule) {
        let on_device = clock.device.wall(now).date() - clock.device.wall(was).date();
        clock.days_between(was, now) - on_device.num_days()
    } else {
        0
    };
    let moved = |at: &DateTime<Utc>| clock.moved(*at, days, Some(now));
    exceptions.iter().map(moved).collect()
}

#[cfg(test)]
#[path = "series_times_tests.rs"]
mod tests;
