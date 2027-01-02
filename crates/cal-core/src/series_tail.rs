//! What a series repeats by from one of its occurrences on, once that was edited: "this
//! and all following", or a whole series read from its start.

use chrono::{DateTime, Duration, NaiveDate, Utc};

use crate::expansion::{nth_occurrence, occurrence_count, occurrences_between, Row, Series};
use crate::rrule_parts::{parse_parts, part, rule_until_text, with_until};
use crate::series_shift::begin_series_anew;
use crate::series_split::{deleted_slots, rule_from_cut, SeriesSplitPlan};
use crate::series_times::{carried_end, exceptions_at_new_time, SeriesClock};
use crate::tail_exceptions::{tail_exceptions, tail_places, TailExceptionsQuestion, TailSlot};
use crate::{same_slot, EventRecurrence, SeriesShift, ShiftRefusal, Zone};

/// An hourly rule a year ahead, a daily one into the next century: further on the end of a
/// rule is moved, not counted. Counting it on every change of a date took seconds.
const LONGEST_COUNT: usize = 5_000;

/// Forty years: past any series a calendar sensibly holds.
const LONGEST_REACH: Duration = Duration::days(15_000);

/// The start and the kind something is written with.
#[derive(Clone, Copy, Debug)]
pub struct NewStart {
    pub start: DateTime<Utc>,
    pub all_day: bool,
}

/// A rule of a series, and where its start goes.
#[derive(Clone, Copy, Debug)]
pub struct RuleToMove<'a> {
    pub rrule: &'a str,
    /// The clock the series repeats on.
    pub clock: SeriesClock<'a>,
    /// Its calendar stores the end of a series as a date.
    pub ends_by_date: bool,
    /// The occurrence the rule names first: the cut, or the start the rule was set at.
    pub from: DateTime<Utc>,
    /// The start the edit is read against: the occurrence an editor was filled from, or
    /// `from` itself.
    pub opened: DateTime<Utc>,
    pub to: NewStart,
    /// The zone a series starts in that gets a time of day here (E1, H10).
    pub timed_zone: Option<&'a str>,
}

/// The zone a series repeats in from there on: its own while it keeps its kind, none
/// all-day, and `timed` where it gets a time of day.
fn zone_from<'a>(own: SeriesClock<'a>, all_day: bool, timed: Option<&'a str>) -> Option<&'a str> {
    match (own.all_day, all_day) {
        (was, is) if was == is => own.tzid,
        (_, true) => None,
        (_, false) => timed,
    }
}

/// The rule from its new start on (189, 192 to 194), or why it cannot move there.
///
/// - Its days move only where this edit moved the date, counted from the occurrence it
///   names first: "every Monday" from a Monday that was put on Thursday is "every
///   Thursday". They are counted on the clock of the series, or in days of this device
///   where it becomes all-day or gets a time of day.
/// - A rule that names its days moves them, or is refused (193): the second Sunday, the
///   30th. One that names its times is refused for another time of day.
/// - Its end moves so that it ends on the occurrence in the place of its last one (194).
///
/// Where nothing moved the rule is as it was written.
pub fn moved_rule(asked: &RuleToMove<'_>) -> Result<String, ShiftRefusal> {
    let RuleToMove {
        clock, from, to, ..
    } = asked;
    let keeps_kind = to.all_day == clock.all_day;
    let day = |at: DateTime<Utc>| match keeps_kind {
        true => clock.day(at),
        false => clock.device.wall(at).date(),
    };
    let days = if day(to.start) == day(asked.opened) {
        0
    } else {
        (day(to.start) - day(*from)).num_days()
    };
    let new_time = (!clock.all_day && !to.all_day).then_some(to.start);
    let has_new_time = new_time.is_some()
        && clock.moved(asked.opened, 0, new_time) != clock.moved(asked.opened, 0, None);
    let by_days = clock.moved(*from, days, None);
    let by_time = clock.moved(*from, days, new_time);
    if keeps_kind && by_time == *from {
        return Ok(asked.rrule.to_owned());
    }

    let settled = carried_end(asked.rrule, *from, clock, asked.ends_by_date);
    let moved = if days != 0 || has_new_time {
        let until = clock.moved_until(&settled, *from, by_days);
        let days = i32::try_from(days).map_err(|_| ShiftRefusal::Unreadable)?;
        let first = clock.day(*from);
        match begin_series_anew(&settled, first, days, has_new_time, until.as_deref()) {
            SeriesShift::Shifted { rrule } => rrule,
            SeriesShift::Refused { reason } => return Err(reason),
        }
    } else {
        settled.clone()
    };

    let new_clock = SeriesClock {
        all_day: to.all_day,
        tzid: zone_from(*clock, to.all_day, asked.timed_zone),
        device: clock.device,
    };
    let last_day = value(&moved, "UNTIL").filter(|_| clock.all_day && !to.all_day);
    let candidates = match last_day.as_deref().and_then(date_of) {
        // A series that gets a time of day ends then, on the day it ended: at that day's
        // midnight it would leave out its last one, and one with a time of day needs an
        // end with one.
        Some(last) => {
            let days = (last - new_clock.day(to.start)).num_days();
            let end = new_clock.moved(to.start, days, None);
            vec![with_until(&moved, &rule_until_text(end))]
        }
        None => {
            let by_new_time = clock.moved_until(&settled, *from, by_time);
            let by_new_time = by_new_time.filter(|_| by_time != by_days);
            let timed = by_new_time.map(|until| with_until(&moved, &until));
            std::iter::once(moved).chain(timed).collect()
        }
    };
    let old = Series {
        start: *from,
        rrule: &settled,
        exceptions: &[],
        all_day: clock.all_day,
        tzid: clock.tzid,
    };
    let new = Series {
        start: to.start,
        rrule: &candidates[0],
        all_day: to.all_day,
        tzid: new_clock.tzid,
        ..old
    };
    Ok(keeping_length(&candidates, &old, &new, clock.device))
}

/// The rule with the end that keeps the series as long as it was: on the occurrence in the
/// place of its last one (194).
///
/// `candidates` are the moved rule with its end moved in up to two ways: by whole days,
/// which keeps how it is written, and by the days and the new time. The first that keeps
/// as many occurrences is it. Neither does where the occurrences move by other steps than
/// the start, as those of a monthly rule that begins on another day of the month. Then it
/// ends on the occurrence itself.
///
/// All that where the series starts on its own rule, as only then its places line up, and
/// as far as that can be counted. Else it is the last candidate.
fn keeping_length(
    candidates: &[String],
    old: &Series<'_>,
    new: &Series<'_>,
    device: Zone,
) -> String {
    let last = || candidates[candidates.len() - 1].clone();
    let by_days = new.rrule;
    let has_end = |rrule: &str| value(rrule, "UNTIL").is_some();
    if value(old.rrule, "COUNT").is_some() || !has_end(old.rrule) || !has_end(by_days) {
        return last();
    }
    let before = match occurrence_count(old, device, LONGEST_COUNT) {
        Some(before) if (1..=LONGEST_COUNT).contains(&before) => before,
        _ => return last(),
    };
    let endless = without_until(by_days);
    let endless = Series {
        rrule: &endless,
        ..*new
    };
    let first = nth_occurrence(&endless, device, 1);
    if !first.is_some_and(|at| same_slot(at, new.start, new.all_day)) {
        return last();
    }
    let keeps_all = |rrule: &&String| {
        let ends_so = Series { rrule, ..*new };
        occurrence_count(&ends_so, device, before) == Some(before)
    };
    if let Some(keeping) = candidates.iter().find(keeps_all) {
        return keeping.clone();
    }
    match nth_occurrence(&endless, device, before) {
        None => last(),
        Some(end) if new.all_day => {
            let day = device.wall(end).date();
            with_until(by_days, &day.format("%Y%m%d").to_string())
        }
        Some(end) => with_until(by_days, &rule_until_text(end)),
    }
}

/// The part `key` of a rule, as it is written.
fn value(rrule: &str, key: &str) -> Option<String> {
    let (_, parts) = parse_parts(rrule).ok()?;
    part(&parts, key).map(str::to_owned)
}

/// The day an end names that is written as a date.
fn date_of(until: &str) -> Option<NaiveDate> {
    let is_date = until.len() == 8 && until.bytes().all(|it| it.is_ascii_digit());
    let day = is_date.then(|| NaiveDate::parse_from_str(until, "%Y%m%d"))?;
    day.ok()
}

/// `rrule` without its end: it repeats on for as long as it is read.
fn without_until(rrule: &str) -> String {
    let Ok((prefix, parts)) = parse_parts(rrule) else {
        return rrule.to_owned();
    };
    let kept = parts.iter().filter(|part| part.key != "UNTIL");
    let kept: Vec<_> = kept.map(|part| part.raw.as_str()).collect();
    format!("{prefix}{}", kept.join(";"))
}

/// The repeat field of an editor.
#[derive(Clone, Debug, Default)]
pub struct RuleField {
    /// What it says; `None` where it was cleared.
    pub form: Option<String>,
    /// What it was filled with.
    pub opened: Option<String>,
    /// Somebody set it, though it may say the same.
    pub touched: bool,
}

impl RuleField {
    fn has_changed(&self) -> bool {
        self.touched || self.form != self.opened
    }
}

/// The series, or the rest of one, that is written.
#[derive(Clone, Copy, Debug)]
pub struct TailToWrite<'a> {
    /// The series as it was.
    pub master: Row<'a>,
    /// The zone its end is in.
    pub end_tzid: Option<&'a str>,
    pub plan: &'a SeriesSplitPlan,
    pub cut: DateTime<Utc>,
    pub to: NewStart,
    /// The start the edit is read against. `None` leaves the rule where it is.
    pub opened: Option<DateTime<Utc>>,
    /// `None` where nobody could change the rule.
    pub rule: Option<&'a RuleField>,
    /// The whole series is rewritten from its own start, `cut` (198).
    pub whole: bool,
    /// The zone a series starts in that gets a time of day here (E1, H10).
    pub timed_zone: Option<&'a str>,
    /// Its calendar stores the end of a series as a date.
    pub ends_by_date: bool,
    /// It is written to another calendar.
    pub elsewhere: bool,
}

/// What the series is written with from there on. The zone is that of its start and of its
/// end (DESIGN-event-time-zone.md, T1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TailSeries {
    /// `None` for a single event.
    pub recurrence: Option<EventRecurrence>,
    pub tzid: Option<String>,
    pub end_tzid: Option<String>,
}

/// What the series is written with from its cut on.
///
/// - The rule is its own, moved with a new date or time ([`moved_rule`]), or the one that
///   was set, whose `COUNT` counts from the first occurrence of the series as the field
///   showed it (121). A cleared one makes it a single event.
/// - Its zones stay while it keeps its kind, that of its end too (E7). All-day it has none,
///   and with a new time of day it starts and ends in `timed_zone`.
/// - What was deleted stays deleted ([`tail_exceptions`]).
///
/// Refused where the rule cannot move with the start (193): nothing is written then.
pub fn tail_series(asked: &TailToWrite<'_>, device: Zone) -> Result<TailSeries, ShiftRefusal> {
    let TailToWrite {
        master, plan, to, ..
    } = asked;
    let clock = SeriesClock {
        all_day: master.series.is_some_and(|series| series.all_day),
        tzid: master.series.and_then(|series| series.tzid),
        device,
    };
    let keeps_kind = to.all_day == clock.all_day;
    let tzid = zone_from(clock, to.all_day, asked.timed_zone);
    let end_tzid = if keeps_kind { asked.end_tzid } else { tzid };
    let field = asked.rule.filter(|field| field.has_changed());
    let own = match field {
        None => Some(plan.tail.rrule.clone()),
        Some(field) => field
            .form
            .as_deref()
            .filter(|rule| !rule.is_empty())
            .map(|rule| rule_from_cut(rule, plan.occurrences_before)),
    };
    let Some(own) = own else {
        // One that changed its kind gets its zones from the editor.
        let kept = |zone: Option<&str>| zone.filter(|_| keeps_kind).map(str::to_owned);
        return Ok(TailSeries {
            recurrence: None,
            tzid: kept(tzid),
            end_tzid: kept(end_tzid),
        });
    };
    let rrule = if field.is_none() {
        let settled = carried_end(&own, asked.cut, &clock, asked.ends_by_date);
        match asked.opened {
            None => settled,
            Some(opened) => moved_rule(&RuleToMove {
                rrule: &settled,
                clock,
                ends_by_date: asked.ends_by_date,
                from: asked.cut,
                opened,
                to: *to,
                timed_zone: asked.timed_zone,
            })?,
        }
    } else if asked.elsewhere {
        // An end nobody typed anew is read as its own calendar means it, before another
        // one reads it (D4).
        let clock = SeriesClock {
            all_day: to.all_day,
            ..clock
        };
        carried_end(&own, to.start, &clock, asked.ends_by_date)
    } else {
        own
    };
    let exceptions = exceptions_of(asked, &rrule, tzid, device);
    Ok(TailSeries {
        recurrence: Some(EventRecurrence::new(rrule, exceptions)),
        tzid: tzid.map(str::to_owned),
        end_tzid: end_tzid.map(str::to_owned),
    })
}

/// The exceptions of the series that is written, by `rrule` in the zone `tzid`.
fn exceptions_of(
    asked: &TailToWrite<'_>,
    rrule: &str,
    tzid: Option<&str>,
    device: Zone,
) -> Vec<DateTime<Utc>> {
    let TailToWrite { plan, to, .. } = asked;
    let Some(old) = asked.master.series else {
        return Vec::new();
    };
    let new = Series {
        start: to.start,
        rrule,
        exceptions: &[],
        all_day: to.all_day,
        tzid,
    };
    let written = WrittenAnew {
        old,
        new,
        cut: asked.cut,
        whole: asked.whole,
    };
    let named = [&*plan.deleted, &*plan.standing].concat();
    if let Some(mut question) = written.question(&named, device) {
        question.deleted.clone_from(&plan.deleted);
        question.standing.clone_from(&plan.standing);
        return tail_exceptions(&question).exceptions;
    }
    let mut exceptions = written.by_time_alone(&named, device);
    exceptions.sort();
    exceptions.dedup();
    exceptions
}

/// A series, `old`, and what it is written as from its occurrence at `cut` on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WrittenAnew<'a> {
    pub old: Series<'a>,
    pub new: Series<'a>,
    pub cut: DateTime<Utc>,
    /// All of it, from its own start (198).
    pub whole: bool,
}

impl WrittenAnew<'_> {
    /// Where the occurrences at `slots` stand in the new series. Those that name none of it
    /// are left out.
    pub(crate) fn places(
        &self,
        slots: &[DateTime<Utc>],
        device: Zone,
    ) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
        match self.question(slots, device) {
            Some(question) => tail_places(&question, slots),
            None => {
                let moved = self.by_time_alone(slots, device);
                slots.iter().copied().zip(moved).collect()
            }
        }
    }

    /// Of a rule nobody can read here no occurrence is known: each slot goes along by its
    /// time alone.
    fn by_time_alone(&self, slots: &[DateTime<Utc>], device: Zone) -> Vec<DateTime<Utc>> {
        let Self { new, cut, .. } = self;
        exceptions_at_new_time(new.rrule, slots, *cut, new.start, &new.clock(device))
    }

    /// Both series as far as `named`, occurrences of the old one. `None` where one of the
    /// rules cannot be read here.
    fn question(&self, named: &[DateTime<Utc>], device: Zone) -> Option<TailExceptionsQuestion> {
        let Self {
            old,
            new,
            cut,
            whole,
        } = self;
        if !old.is_read(device) || !new.is_read(device) {
            return None;
        }
        let (mut old_slots, mut slots) = (Vec::new(), Vec::new());
        if let Some(last) = named.iter().max() {
            let margin = old.slot_margin();
            old_slots = slots_between(&old.by_rule(), *cut - margin, *last + margin, device);
            // As many of the new one, and at least past the last day that is named, as the
            // date may have moved either way. A little more each time, until there are
            // enough or it ends.
            let from = new.start - new.slot_margin();
            let moved = (new.start - *cut).abs();
            let mut reach = (*last).max(new.start) + moved + Duration::days(2) - from;
            let mut found = None;
            loop {
                slots = slots_between(&new.by_rule(), from, from + reach, device);
                let is_enough = slots.len() >= old_slots.len() || reach >= LONGEST_REACH;
                if is_enough || found == Some(slots.len()) {
                    break;
                }
                found = Some(slots.len());
                reach = (reach * 4).min(LONGEST_REACH);
            }
        }
        Some(TailExceptionsQuestion {
            old_slots,
            old_all_day: old.all_day,
            old_tzid: old.tzid.map(str::to_owned),
            old_rule: old.rrule.to_owned(),
            tail: slots,
            tail_rule: new.rrule.to_owned(),
            tail_start: new.start,
            tail_all_day: new.all_day,
            tail_tzid: new.tzid.map(str::to_owned),
            deleted: named.to_vec(),
            standing: Vec::new(),
            old_start: whole.then(|| slot(*cut, &old.clock(device), device)),
        })
    }
}

/// The occurrences of `series` between `from` and `to`, and the days they fall on.
fn slots_between(
    series: &Series<'_>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    device: Zone,
) -> Vec<TailSlot> {
    let clock = series.clock(device);
    occurrences_between(series, device, from, to)
        .unwrap_or_default()
        .into_iter()
        .map(|at| slot(at, &clock, device))
        .collect()
}

/// `at` and the days it falls on, by `clock` and on the device's calendar.
fn slot(at: DateTime<Utc>, clock: &SeriesClock<'_>, device: Zone) -> TailSlot {
    TailSlot {
        at,
        day: clock.day(at),
        device_day: device.wall(at).date(),
    }
}

/// What a whole series is written with as a new one: moved to another calendar, or copied,
/// with its rule and its start as they are (224, 259). `None` where it does not repeat.
///
/// Its exceptions are what was deleted of it, past ones too. Nothing moves, so each stays
/// where it is. An occurrence changed elsewhere is no deletion and comes back at its usual
/// time. Its end is settled on the calendar it comes from (D1).
pub fn new_series_recurrence(
    master: &Row<'_>,
    rows: &[Row<'_>],
    ends_by_date: bool,
    device: Zone,
) -> Option<EventRecurrence> {
    let series = master.series.as_ref()?;
    Some(EventRecurrence::new(
        carried_end(
            series.rrule,
            series.start,
            &series.clock(device),
            ends_by_date,
        ),
        deleted_slots(master, rows),
    ))
}

#[cfg(test)]
#[path = "series_tail_tests.rs"]
mod tests;
