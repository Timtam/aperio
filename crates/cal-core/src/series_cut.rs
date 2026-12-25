//! Where a series ends, and what goes with its rest where it is cut
//! ([`Event::truncate_tail_overrides`]).
//!
//! A cut gives a series an earlier end. Its occurrences behind that end go by the rule
//! alone; those that were changed are rows of their own at most providers and have to go
//! as well. Every adapter, the host and what the surfaces show ask here which those are.

use chrono::{DateTime, Duration, NaiveDate, Utc};

use crate::event_anchor::all_day_slot_day;
use crate::event_diff::takes_place_alike;
use crate::rrule_parts::{at_most_once_a_day, parse_parts, rule_until_text, with_until};
use crate::wall_clock::{
    clock_of, cut_through, series_end_instant, series_end_on_clock, until_through,
};
use crate::{rrule_until_instant, Event};

/// The last slot a series that ends on a day or at a time has room for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastSlot {
    At(DateTime<Utc>),
    /// Of a series of whole days, whose slots are midnights of whichever device wrote
    /// them.
    Day(NaiveDate),
}

impl LastSlot {
    /// `None` for a series without an end, and for one that ends after a number of
    /// occurrences: only counting them would tell.
    pub fn of(series: &Event) -> Option<Self> {
        let rrule = &series.recurrence.as_ref()?.rrule;
        if series.all_day {
            return end_day(series).map(Self::Day);
        }
        series_end_instant(rrule, series.start, false, series.series_zone())
            .or_else(|| rrule_until_instant(rrule))
            .map(Self::At)
    }

    /// Whether the occurrence at `slot` lies behind it.
    pub fn is_before(self, slot: DateTime<Utc>) -> bool {
        match self {
            Self::At(last) => slot > last,
            Self::Day(last) => all_day_slot_day(slot) > last,
        }
    }

    /// Whether a series that ends here has nothing left to go where it is cut at
    /// `other`.
    fn is_within(self, other: Self) -> bool {
        match (self, other) {
            (Self::At(one), Self::At(other)) => one <= other,
            (Self::Day(one), Self::Day(other)) => one <= other,
            _ => false,
        }
    }
}

/// Whether `cut` does nothing to when the series `row` takes place but to end it: its
/// occurrences up to there stay where they are, changed or not.
pub fn only_ends(cut: &Event, row: &Event) -> bool {
    cut.truncate_tail_overrides && LastSlot::of(cut).is_some() && repeats_alike(cut, row)
}

/// Whether the series `row` ends where `cut` ends it, or before.
pub fn has_been_cut(row: &Event, cut: &Event) -> bool {
    let ends = match (LastSlot::of(row), LastSlot::of(cut)) {
        (Some(row), Some(cut)) => row.is_within(cut),
        _ => false,
    };
    cut.truncate_tail_overrides && ends && repeats_alike(cut, row)
}

/// The rule of `cut` for its series `row`, which takes place at another time by now: what
/// takes place there from the day on that you chose is gone, at whatever hour. `None` for
/// one with several times a day, which ends where you ended it.
pub(crate) fn end_for(cut: &Event, row: &Event) -> Option<String> {
    let rrule = &cut.recurrence.as_ref()?.rrule;
    if !at_most_once_a_day(rrule) {
        return None;
    }
    let last_day = match LastSlot::of(cut)? {
        LastSlot::Day(day) => day,
        // It ends one second before the first one that goes, or two
        // (`crate::cut_before`).
        LastSlot::At(last) => {
            let (zone, _) = clock_of(cut.series_zone());
            let first_gone = zone.wall(last + Duration::seconds(2));
            first_gone.date().pred_opt()?
        }
    };
    let end = match row.all_day {
        true => until_through(last_day, rrule, row.start, true, row.series_zone()),
        false => cut_through(last_day, rrule, row.start, row.series_zone())?,
    };
    Some(with_until(rrule, &rule_until_text(end)))
}

/// The day through which the end of `series` reads on its own clock.
fn end_day(series: &Event) -> Option<NaiveDate> {
    let rrule = &series.recurrence.as_ref()?.rrule;
    let (start, zone) = (series.start, series.series_zone());
    let end = series_end_on_clock(rrule, start, series.all_day, zone, None);
    NaiveDate::parse_from_str(&end.end?.end_day, "%Y-%m-%d").ok()
}

/// Whether two copies of a series have their occurrences at the same times, up to where
/// one of them ends. What is skipped is left out, as in [`takes_place_alike`].
pub fn runs_alike(one: &Event, other: &Event) -> bool {
    let to_the_same_end = |one: &Event| Event {
        recurrence: other.recurrence.clone(),
        ..one.clone()
    };
    match repeats_alike(one, other) {
        true => takes_place_alike(&to_the_same_end(one), other),
        false => takes_place_alike(one, other),
    }
}

/// Whether two series repeat by the same rule but for its end.
fn repeats_alike(a: &Event, b: &Event) -> bool {
    let but_for_its_end = |event: &Event| {
        let (_, parts) = parse_parts(&event.recurrence.as_ref()?.rrule).ok()?;
        let parts = parts.into_iter().map(|part| (part.key, part.value));
        let is_end = |key: &str| matches!(key, "UNTIL" | "COUNT");
        let mut parts: Vec<_> = parts.filter(|(key, _)| !is_end(key)).collect();
        parts.sort_unstable();
        Some(parts)
    };
    but_for_its_end(a).is_some_and(|parts| but_for_its_end(b) == Some(parts))
}

#[cfg(test)]
#[path = "series_cut_tests.rs"]
mod tests;
