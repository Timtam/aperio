//! Splitting a series at one of its occurrences: "this and all following".
//!
//! A new series takes over from there, and the old one ends just before. What decides
//! whether the two line up:
//!
//! - A `COUNT` counts every slot the rule gives, those an exception skips as well. Counted
//!   by what is shown, the new series would be one occurrence too long.
//! - The exceptions from the cut on go with the new series. Left behind they do nothing,
//!   and what was deleted comes back.
//! - The new series keeps the zone of the old one as it is written, or the two would
//!   stand an hour apart after a clock change.
//! - Where nothing is shown before the cut there is nothing to keep, and "this and all
//!   following" is the whole series (decision 118). Cut anyway, its rule would end before
//!   it starts, and a reminder for it went on ringing.
//!
//! What is shown are the occurrences of the rule and the rows the provider keeps apart
//! (125): Exchange lists the slot of an occurrence changed in Outlook among the
//! exceptions, next to the deleted ones, and Google keeps a deleted occurrence as a
//! cancelled row instead. A row counts by the slot it names, not by where it was moved.
//!
//! The writes, their order and what undoes them are the host's (`split_series`).

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::expansion::{occurrence_named, occurrences_between, Row, Series};
use crate::rrule_parts::parse_parts;
use crate::rule_before::rule_before;
use crate::series_clock_change::{moved_slots, SlotMoveQuestion};
use crate::{override_id, same_slot, split_override_id, Zone, OVERRIDE_ID_MARKER};

/// What a series repeats by from the cut on, and the zone it repeats in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TailRecurrence {
    pub rrule: String,
    pub exceptions: Vec<DateTime<Utc>>,
    pub tzid: Option<String>,
}

/// What becomes of the series itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum SplitKind {
    /// It keeps what comes before the cut, by this rule.
    Cut { head_rule: String },
    /// Nothing is shown before the cut: all of it is meant.
    Whole,
}

/// What cutting a series at one of its occurrences does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SeriesSplitPlan {
    #[serde(flatten)]
    pub kind: SplitKind,
    /// What repeats from the cut on: the new series after a cut, else the series itself.
    pub tail: TailRecurrence,
    /// How many occurrences the rule gives before the cut.
    pub occurrences_before: u32,
    /// The occurrences from the cut on that nothing is shown for: what is written from
    /// there must not show them either, wherever an edit moves them.
    pub deleted: Vec<DateTime<Utc>>,
    /// The exceptions from the cut on that a row of the series stands in for. Only a
    /// series rewritten in place keeps them; a new one owns no rows.
    pub standing: Vec<DateTime<Utc>>,
}

impl SeriesSplitPlan {
    /// The rule the series keeps, where it keeps anything.
    pub fn head_rule(&self) -> Option<&str> {
        match &self.kind {
            SplitKind::Cut { head_rule } => Some(head_rule),
            SplitKind::Whole => None,
        }
    }

    /// The plan of a new series (decision 224): an occurrence changed elsewhere comes back
    /// at its usual time, with what the new series says.
    pub fn as_new_series(self) -> Self {
        Self {
            standing: Vec::new(),
            ..self
        }
    }
}

/// The slot `row` stands in for in the series `id`.
pub(crate) fn slot_in(id: &str, row: &Row<'_>) -> Option<DateTime<Utc>> {
    let (series, slot) = split_override_id(row.id).ok()??;
    (series == id).then_some(slot)
}

/// The slots of a series nothing is shown for, in order, each once: a series that
/// continues it must not show them either (134).
///
/// - An exception no live row of the series stands in for: that occurrence was deleted.
/// - The slot of every cancelled row.
pub fn deleted_slots(master: &Row<'_>, rows: &[Row<'_>]) -> Vec<DateTime<Utc>> {
    let Some(series) = &master.series else {
        return Vec::new();
    };
    let own = || {
        rows.iter()
            .filter_map(|row| Some((slot_in(master.id, row)?, row.cancelled)))
    };
    let is_live = |at: DateTime<Utc>| {
        own().any(|(slot, cancelled)| !cancelled && same_slot(slot, at, series.all_day))
    };
    let skipped = series.exceptions.iter().copied();
    let cancelled = own().filter_map(|(slot, cancelled)| cancelled.then_some(slot));
    let mut found: Vec<DateTime<Utc>> = Vec::new();
    for at in skipped.filter(|at| !is_live(*at)).chain(cancelled) {
        if !found.iter().any(|one| same_slot(*one, at, series.all_day)) {
            found.push(at);
        }
    }
    found.sort();
    found
}

/// The occurrences of a series that were changed on their own and still take place, each
/// as which of the rows it is, by what a new series that cannot take them shows instead.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ChangedOccurrences {
    /// It stands there again, at its usual time.
    pub within: Vec<usize>,
    /// Nothing: the rule has none there. iCloud and Google keep the rows behind the end of
    /// a series that was ended earlier.
    pub outside: Vec<usize>,
}

/// The changed occurrences of `master`, which carries the rule the new series is written
/// with. A cancelled row is a deletion ([`deleted_slots`]) and none of them.
pub fn changed_occurrences(master: &Row<'_>, rows: &[Row<'_>], device: Zone) -> ChangedOccurrences {
    let mut found = ChangedOccurrences::default();
    let Some(series) = &master.series else {
        return found;
    };
    let is_own = |row: &Row<'_>| {
        let named = row.id.split_once(OVERRIDE_ID_MARKER);
        !row.cancelled && named.is_some_and(|(series, _)| series == master.id)
    };
    // Exchange has the slot of a changed one among the exceptions too.
    let rule = series.by_rule();
    for (at, row) in rows.iter().enumerate().filter(|(_, row)| is_own(row)) {
        // One whose slot cannot be read is taken for the usual case.
        let is_within = slot_in(master.id, row)
            .is_none_or(|slot| occurrence_named(&rule, device, slot).is_some());
        if is_within {
            found.within.push(at);
        } else {
            found.outside.push(at);
        }
    }
    found
}

/// Whether anything of the series is shown before its occurrence at `cut`. A rule that
/// cannot be read shows the series itself.
fn shows_before(
    master: &Row<'_>,
    series: &Series<'_>,
    rows: &[Row<'_>],
    cut: DateTime<Utc>,
    device: Zone,
) -> bool {
    let is_before = |at: DateTime<Utc>| is_after(cut, at, series.all_day);
    let mut apart = Vec::new();
    for row in rows {
        let Some(slot) = slot_in(master.id, row) else {
            continue;
        };
        if is_before(slot) && !row.cancelled {
            return true;
        }
        apart.push(slot);
    }
    let stands_in = |at| {
        apart
            .iter()
            .any(|slot| same_slot(*slot, at, series.all_day))
    };
    occurrences_between(series, device, series.start, cut)
        .is_none_or(|shown| shown.iter().any(|at| is_before(*at) && !stands_in(*at)))
}

/// What cutting `master` at its occurrence at `cut` does. `rows` are those its provider
/// keeps beside it; rows of other series are left aside. `None` for a row that does not
/// repeat: editing the whole of it instead would move every occurrence.
pub fn plan_series_split(
    master: &Row<'_>,
    cut: DateTime<Utc>,
    rows: &[Row<'_>],
    device: Zone,
) -> Option<SeriesSplitPlan> {
    let series = master.series.as_ref().filter(|it| !it.rrule.is_empty())?;
    let is_before = |at: &DateTime<Utc>| is_after(cut, *at, series.all_day);
    let before = occurrences_between(&series.by_rule(), device, series.start, cut);
    let occurrences_before =
        before.map_or(1, |slots| slots.iter().filter(|at| is_before(at)).count());
    let occurrences_before = u32::try_from(occurrences_before).unwrap_or(u32::MAX);

    let deleted = deleted_slots(master, rows);
    let tail = |exceptions| TailRecurrence {
        rrule: rule_from_cut(series.rrule, occurrences_before),
        exceptions,
        tzid: series.tzid.map(str::to_owned),
    };
    if !shows_before(master, series, rows, cut, device) {
        // Written in place, so an exception on the cut's own slot stays: the row its
        // provider keeps there goes on standing in for it (122).
        let is_from = |at: &DateTime<Utc>| *at >= cut - series.slot_margin();
        let kept: Vec<_> = series.exceptions.iter().copied().filter(is_from).collect();
        let deleted: Vec<_> = deleted.into_iter().filter(is_from).collect();
        let is_deleted = |at: DateTime<Utc>| {
            let mut slots = deleted.iter();
            slots.any(|one| same_slot(*one, at, series.all_day))
        };
        let standing = kept.iter().copied().filter(|at| !is_deleted(*at));
        return Some(SeriesSplitPlan {
            kind: SplitKind::Whole,
            standing: standing.collect(),
            tail: tail(kept),
            occurrences_before,
            deleted,
        });
    }
    // The new series starts on the occurrence that is edited: an exception there would
    // hide its first one. It owns no rows, so whatever nothing is shown for is an
    // exception of it, and a changed occurrence is not.
    let deleted: Vec<_> = deleted
        .into_iter()
        .filter(|at| is_after(*at, cut, series.all_day))
        .collect();
    Some(SeriesSplitPlan {
        kind: SplitKind::Cut {
            head_rule: rule_before(series, cut, device),
        },
        tail: tail(deleted.clone()),
        occurrences_before,
        deleted,
        standing: Vec::new(),
    })
}

/// Whether the slot `at` comes after the one at `cut`.
fn is_after(at: DateTime<Utc>, cut: DateTime<Utc>, all_day: bool) -> bool {
    at > cut && !same_slot(at, cut, all_day)
}

/// `rrule` read from a cut on, without a prefix: its `COUNT` less the occurrences before
/// it, at least one.
///
/// A `COUNT` counts from the first occurrence of the series, which is what an editor shows
/// for any of them. So a rule that was set there for "this and all following" is read the
/// same way (121): "ends after 10 times" on the fifth leaves six from here.
pub fn rule_from_cut(rrule: &str, before: u32) -> String {
    let trimmed = rrule.trim();
    let Ok((prefix, parts)) = parse_parts(trimmed) else {
        return trimmed.to_owned();
    };
    if !parts.iter().any(|part| part.key == "COUNT") {
        return trimmed[prefix.len()..].to_owned();
    }
    let count = |value: &str| {
        let count: u32 = value.trim().parse().ok()?;
        Some(count.saturating_sub(before).max(1))
    };
    let parts = parts.iter().map(|part| match count(&part.value) {
        Some(left) if part.key == "COUNT" => format!("COUNT={left}"),
        _ => part.raw.to_string(),
    });
    parts.collect::<Vec<_>>().join(";")
}

/// The series as it stands from a cut on, before anything is changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SeriesFromCut {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    #[serde(flatten)]
    pub repeats: TailRecurrence,
}

impl SeriesFromCut {
    /// `master` from `cut` on, as `plan` leaves it.
    ///
    /// Cut at its first occurrence that is the series exactly. One that starts off its own
    /// pattern, or whose earlier occurrences were all deleted, starts where it is first
    /// seen: that is what an edit of the whole of it is read against.
    pub fn of(master: &Row<'_>, plan: &SeriesSplitPlan, cut: DateTime<Utc>) -> Self {
        Self {
            start: cut,
            end: cut + (master.end - master.start),
            repeats: plan.tail.clone(),
        }
    }

    /// The same as a row of `master`.
    fn row<'a>(&'a self, master: &Row<'a>) -> Row<'a> {
        let all_day = master.series.is_some_and(|series| series.all_day);
        Row {
            start: self.start,
            end: self.end,
            series: Some(Series {
                start: self.start,
                rrule: &self.repeats.rrule,
                exceptions: &self.repeats.exceptions,
                all_day,
                tzid: self.repeats.tzid.as_deref(),
            }),
            ..*master
        }
    }
}

/// What the zone answers of one editing session came to: the start and the rule of the
/// last one, and how far the occurrences moved in all, in minutes of their clock.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TailZoneAnswer {
    pub start: DateTime<Utc>,
    pub rrule: String,
    pub moved_minutes: i64,
}

/// The rest of a series after its zone was changed: a series of its own on the new clock,
/// and the plan it is written by.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AnsweredTail {
    pub series: SeriesFromCut,
    pub plan: SeriesSplitPlan,
}

/// What [`answered_tail`] is asked with.
#[derive(Clone, Copy, Debug)]
pub struct TailOnNewClock<'a> {
    pub master: Row<'a>,
    /// The rows its provider keeps beside it.
    pub rows: &'a [Row<'a>],
    pub plan: &'a SeriesSplitPlan,
    pub cut: DateTime<Utc>,
    /// The zone it repeats in now; `None` for UTC.
    pub tzid: Option<&'a str>,
    /// `None` where nothing moved: every occurrence keeps its instant on the new clock.
    pub answer: Option<&'a TailZoneAnswer>,
    /// The `COUNT` of the answer counts from the cut already, as it does for a copy whose
    /// rest was asked about by itself.
    pub counts_from_cut: bool,
    /// Its calendar stores the end of a series as a date.
    pub ends_by_date: bool,
}

/// "This and all following" after a change of zone (K8, DESIGN-event-time-zone.md 3.7):
/// the rest as it is stored, moved as a whole series is.
///
/// - Only its own deletions and rows go along, and they stand at the new slots of their
///   occurrences (95a). One that moved before the start of the rest is none of it any
///   more. What its provider does with that row is the adapter's.
/// - The plan is of the whole rest from its own start.
///
/// `None` where that cannot be planned, as for a rule nobody can read: written on the old
/// clock instead it would stand where nobody put it.
pub fn answered_tail(asked: &TailOnNewClock<'_>, device: Zone) -> Option<AnsweredTail> {
    let TailOnNewClock {
        master, plan, cut, ..
    } = asked;
    let repeats = master.series.as_ref()?;
    let margin = repeats.slot_margin();
    let stored = SeriesFromCut::of(master, plan, *cut);
    let is_of_rest = |slot: DateTime<Utc>| match plan.kind {
        SplitKind::Cut { .. } => is_after(slot, *cut, repeats.all_day),
        SplitKind::Whole => slot >= *cut - margin,
    };
    let own: Vec<_> = asked
        .rows
        .iter()
        .filter_map(|row| Some((slot_in(master.id, row)?, *row)))
        .filter(|(slot, _)| is_of_rest(*slot))
        .collect();

    let slots = own.iter().map(|(slot, _)| slot);
    let moves = match asked.answer {
        None => Vec::new(),
        Some(answer) => {
            let slots = slots.chain(&stored.repeats.exceptions);
            slots_on_new_clock(
                (&stored.repeats, stored.start),
                asked.tzid,
                asked.ends_by_date,
                answer.moved_minutes,
                slots.copied(),
            )
        }
    };
    let moved = |slot: DateTime<Utc>| {
        let to = moves.iter().find(|(from, _)| *from == slot);
        to.map_or(slot, |(_, to)| *to)
    };
    let start = asked.answer.map_or(stored.start, |answer| answer.start);
    let is_in = |slot: &DateTime<Utc>| *slot >= start - margin;

    let rrule = match asked.answer {
        None => stored.repeats.rrule.clone(),
        Some(answer) if asked.counts_from_cut => answer.rrule.clone(),
        Some(answer) => rule_from_cut(&answer.rrule, plan.occurrences_before),
    };
    let exceptions = stored.repeats.exceptions.iter().map(|slot| moved(*slot));
    let series = SeriesFromCut {
        start,
        end: start + (stored.end - stored.start),
        repeats: TailRecurrence {
            rrule,
            exceptions: exceptions.filter(is_in).collect(),
            tzid: asked.tzid.map(str::to_owned),
        },
    };
    let rows: Vec<_> = own
        .iter()
        .map(|(slot, row)| (moved(*slot), *row))
        .filter(|(slot, _)| is_in(slot))
        .map(|(slot, row)| (override_id(master.id, slot), row))
        .collect();
    let rows: Vec<_> = rows.iter().map(|(id, row)| Row { id, ..*row }).collect();
    let rest = plan_series_split(&series.row(master), start, &rows, device)?;
    if rest.kind != SplitKind::Whole {
        return None;
    }
    let rest = SeriesSplitPlan {
        occurrences_before: plan.occurrences_before,
        ..rest
    };
    let plan = match plan.kind {
        SplitKind::Cut { .. } => rest.as_new_series(),
        SplitKind::Whole => rest,
    };
    Some(AnsweredTail { series, plan })
}

/// Where `slots` of a series, by what it repeats and when it starts, stand on the clock of
/// `tzid`: those that move.
pub(crate) fn slots_on_new_clock(
    (repeats, start): (&TailRecurrence, DateTime<Utc>),
    tzid: Option<&str>,
    ends_by_date: bool,
    moved_minutes: i64,
    slots: impl Iterator<Item = DateTime<Utc>>,
) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let text = |at: DateTime<Utc>| at.to_rfc3339_opts(SecondsFormat::AutoSi, true);
    let moves = moved_slots(&SlotMoveQuestion {
        rrule: repeats.rrule.clone(),
        start: text(start),
        from_tzid: repeats.tzid.clone(),
        to_tzid: tzid.map(str::to_owned),
        ends_by_date,
        moved_minutes,
        slots: slots.map(text).collect(),
    });
    let read = |text: &str| text.parse::<DateTime<Utc>>().ok();
    let moves = moves.unwrap_or_default().into_iter();
    moves
        .filter_map(|it| Some((read(&it.from)?, read(&it.to)?)))
        .collect()
}

#[cfg(test)]
#[path = "series_split_tests.rs"]
mod tests;
