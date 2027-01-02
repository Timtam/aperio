//! Where the occurrences of a series that were changed on their own go when the series
//! moves.
//!
//! A provider that keeps them under the slot they stand in for (CalDAV's `RECURRENCE-ID`)
//! keeps that slot too when the series is written anew. Left there, the occurrence is shown
//! at its new place by the rule and once more as it was changed.
//!
//! - Such a slot goes where a deletion of it would go ([`crate::tail_exceptions`]).
//! - An occurrence that was given other words, but never a time of its own, takes place when
//!   its series says ([`times_along`]). One with a time of its own keeps that.

use chrono::{DateTime, Utc};

use crate::event_anchor::times_of_date;
use crate::expansion::Series;
use crate::series_split::{slots_on_new_clock, TailRecurrence};
use crate::series_tail::WrittenAnew;
use crate::series_times::EventTimes;
use crate::{same_slot, split_override_id, Event, MovedOccurrence, Zone};

/// A series that moved.
#[derive(Clone, Copy, Debug)]
pub struct SeriesMove<'a> {
    pub was: &'a Event,
    /// It on the clock it was put on before anything else, or as it was.
    pub on_clock: &'a Event,
    /// By how many minutes of that clock each occurrence moved there, where they did (95a).
    pub minutes: Option<i64>,
    pub now: &'a Event,
    /// The first occurrence of `on_clock` that is meant.
    pub cut: DateTime<Utc>,
    /// All of it is meant, from its own start.
    pub whole: bool,
    /// Its calendar stores the end of a series as a date.
    pub ends_by_date: bool,
}

/// Where the occurrences that `rows` keep apart stand in the series that moved: those that
/// stand elsewhere or are named by the day now and were not, and those that stay and take
/// place at another time with it. One the series has no longer stays what it is, by itself.
pub fn occurrences_along(
    moved: &SeriesMove<'_>,
    rows: &[Event],
    device: Zone,
) -> Vec<MovedOccurrence> {
    let SeriesMove { was, now, .. } = *moved;
    let (Some(old), Some(new), Some(repeat)) =
        (Series::of(moved.on_clock), Series::of(now), &was.recurrence)
    else {
        return Vec::new();
    };
    let slot_of = |row: &Event| Some(split_override_id(&row.id).ok()??.1);
    let apart = rows.iter().filter_map(|row| Some((row, slot_of(row)?)));
    let apart: Vec<_> = apart.collect();
    let on_clock = |minutes| {
        let repeats = TailRecurrence {
            rrule: repeat.rrule.clone(),
            exceptions: Vec::new(),
            tzid: was.tzid.clone(),
        };
        slots_on_new_clock(
            (&repeats, was.start),
            old.tzid,
            moved.ends_by_date,
            minutes,
            apart.iter().map(|(_, slot)| *slot),
        )
    };
    let on_clock = moved.minutes.map(on_clock).unwrap_or_default();
    let there = |(_, from): &(&Event, DateTime<Utc>)| {
        let mut moves = on_clock.iter();
        moves.find(|it| it.0 == *from).map_or(*from, |it| it.1)
    };
    let there: Vec<_> = apart.iter().map(there).collect();
    let written = WrittenAnew {
        old: old.by_rule(),
        new: new.by_rule(),
        cut: moved.cut,
        whole: moved.whole,
    };
    let places = written.places(&there, device);
    let goes = |((row, from), at): ((&Event, DateTime<Utc>), DateTime<Utc>)| {
        let (_, to) = *places.iter().find(|it| it.0 == at)?;
        let stays = same_slot(from, to, was.all_day) && was.all_day == now.all_day;
        let changes = !stays || times_along(row, (was, from), (now, to), device).is_some();
        changes.then_some(MovedOccurrence { from, to })
    };
    apart.into_iter().zip(there).filter_map(goes).collect()
}

/// When `row` takes place, the occurrence of `was` at `from`, now that the series is `now`
/// and has it at `to`. `None` where that is another time than the series had, its own, or
/// where nothing changes.
pub fn times_along(
    row: &Event,
    (was, from): (&Event, DateTime<Utc>),
    (now, to): (&Event, DateTime<Utc>),
    device: Zone,
) -> Option<EventTimes> {
    let own = EventTimes {
        start: row.start,
        end: row.end,
    };
    if row.all_day != was.all_day || own != times_of_date(was, from, device) {
        return None;
    }
    let times = times_of_date(now, to, device);
    (times != own || now.all_day != row.all_day).then_some(times)
}

#[cfg(test)]
#[path = "occurrence_moves_tests.rs"]
mod tests;
