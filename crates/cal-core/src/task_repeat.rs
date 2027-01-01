//! How a task repeats, as an editor holds it (DESIGN.md §9.12).

use std::borrow::Cow;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::task_diff::same_rule;
use crate::task_occurrences::next_task_occurrence;
use crate::{
    MonthDay, RecurrenceAnchor, RecurrenceEnd, RecurrenceFrequency, RecurrencePlacement,
    TaskRecurrence, Weekday,
};

/// The repeat of a task while it is edited. What does not count now keeps its value, so that
/// a choice can be taken back; only an interval goes that the list does not keep.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskRepeat {
    /// None where it does not repeat.
    pub frequency: Option<RecurrenceFrequency>,
    pub interval: u32,
    pub weekdays: Vec<Weekday>,
    pub day_of_month: Option<u8>,
    pub ends: RepeatEnds,
    pub count: u32,
    pub until: Option<NaiveDate>,
    pub anchor: RecurrenceAnchor,
    pub placement: RecurrencePlacement,
    pub fixed_dates: Vec<MonthDay>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum RepeatEnds {
    #[default]
    Never,
    After,
    OnDate,
}

/// What a list or a calendar keeps of a repeat: the part of its capabilities
/// (`plugin_core::RecurrenceCapabilities`) that is asked here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct RepeatTakes {
    pub frequencies: Vec<RecurrenceFrequency>,
    /// Those that may skip some.
    pub interval_frequencies: Vec<RecurrenceFrequency>,
    pub weekly_byday: bool,
    pub monthly_day_of_month: bool,
    /// On "the third Wednesday". No task does.
    pub relative_monthly: bool,
    pub relative_yearly: bool,
    /// On "the fifth Wednesday" as well.
    pub fifth_weekday: bool,
    pub count: bool,
    pub until: bool,
    /// One Aperio goes on with by itself ([`recurrence_needs_extras`]).
    pub on_demand: bool,
}

/// The fields of a repeat an editor shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RepeatShown {
    pub frequencies: Vec<FrequencyOffered>,
    /// None where fixed dates count instead.
    pub interval: Option<IntervalShown>,
    pub weekdays: Option<FieldShown>,
    pub day_of_month: Option<FieldShown>,
    pub ends: Vec<EndOffered>,
    /// From its completion, to the backlog and on fixed dates.
    pub on_demand: FieldShown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FrequencyOffered {
    pub frequency: RecurrenceFrequency,
    /// The list keeps it.
    pub kept: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EndOffered {
    pub ends: RepeatEnds,
    /// The list keeps it.
    pub kept: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FieldShown {
    /// The list keeps it.
    pub kept: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct IntervalShown {
    /// As it is saved.
    pub value: u32,
    /// 0 is at once, which only one that goes to the backlog can be.
    pub least: u32,
    pub most: u32,
    /// The list keeps it.
    pub kept: bool,
}

const FREQUENCIES: [RecurrenceFrequency; 4] = [
    RecurrenceFrequency::Daily,
    RecurrenceFrequency::Weekly,
    RecurrenceFrequency::Monthly,
    RecurrenceFrequency::Yearly,
];

pub(crate) const MOST_BETWEEN: u32 = 365;
/// So many turns an end is offered after.
pub(crate) const TURNS: u32 = 10;

impl Default for TaskRepeat {
    fn default() -> Self {
        Self {
            frequency: None,
            interval: 1,
            weekdays: Vec::new(),
            day_of_month: None,
            ends: RepeatEnds::Never,
            count: TURNS,
            until: None,
            anchor: RecurrenceAnchor::default(),
            placement: RecurrencePlacement::default(),
            fixed_dates: Vec::new(),
        }
    }
}

impl Default for RepeatTakes {
    fn default() -> Self {
        Self {
            frequencies: FREQUENCIES.to_vec(),
            interval_frequencies: FREQUENCIES.to_vec(),
            weekly_byday: true,
            monthly_day_of_month: true,
            relative_monthly: true,
            relative_yearly: true,
            fifth_weekday: true,
            count: true,
            until: true,
            on_demand: true,
        }
    }
}

impl RepeatTakes {
    /// Of a list that stores no repeat itself. One `on_demand` it may keep all the same.
    pub(crate) fn none(on_demand: bool) -> Self {
        Self {
            frequencies: Vec::new(),
            interval_frequencies: Vec::new(),
            weekly_byday: false,
            monthly_day_of_month: false,
            relative_monthly: false,
            relative_yearly: false,
            fifth_weekday: false,
            count: false,
            until: false,
            on_demand,
        }
    }

    /// What a list keeps of `rule`, which it stores itself, for a task that is due on `day`:
    /// none of it, a plainer one, or all.
    pub(crate) fn kept_of(
        &self,
        rule: &TaskRecurrence,
        day: Option<NaiveDate>,
    ) -> Option<TaskRecurrence> {
        if !self.frequencies.contains(&rule.frequency) {
            return None;
        }
        let keeps_interval = self.keeps_interval(Some(rule.frequency));
        let keeps_end = |end: &RecurrenceEnd| match end {
            RecurrenceEnd::After { .. } => self.count,
            RecurrenceEnd::OnDate { .. } => self.until,
            RecurrenceEnd::Never => true,
        };
        let kept = TaskRecurrence {
            interval: match keeps_interval {
                true => rule.interval.max(1),
                false => 1,
            },
            day_of_week: rule.day_of_week.clone().filter(|_| self.weekly_byday),
            day_of_month: rule.day_of_month.filter(|_| self.monthly_day_of_month),
            end: rule.end.clone().filter(keeps_end),
            ..rule.clone()
        };
        let is_all = same_rule(&beyond_its_day(&kept, day), &beyond_its_day(rule, day));
        Some(match is_all {
            true => rule.clone(),
            false => kept,
        })
    }

    pub(crate) fn keeps_interval(&self, frequency: Option<RecurrenceFrequency>) -> bool {
        frequency.is_none_or(|it| self.interval_frequencies.contains(&it))
    }
}

impl From<Option<&TaskRecurrence>> for TaskRepeat {
    fn from(rule: Option<&TaskRecurrence>) -> Self {
        let plain = Self::default();
        let Some(rule) = rule else {
            return plain;
        };
        let (ends, count, until) = match rule.end {
            Some(RecurrenceEnd::After { occurrences }) => {
                (RepeatEnds::After, occurrences.max(1), None)
            }
            Some(RecurrenceEnd::OnDate { date }) => (RepeatEnds::OnDate, plain.count, Some(date)),
            Some(RecurrenceEnd::Never) | None => (RepeatEnds::Never, plain.count, None),
        };
        Self {
            frequency: Some(rule.frequency),
            interval: rule.interval.max(least_between(rule.placement)),
            weekdays: rule.day_of_week.clone().unwrap_or_default(),
            day_of_month: rule.day_of_month.filter(|day| (1..=31).contains(day)),
            ends,
            count,
            until,
            anchor: rule.anchor,
            placement: rule.placement,
            fixed_dates: well_formed(rule.fixed_dates.as_deref().unwrap_or_default()),
        }
    }
}

impl TaskRepeat {
    /// It as a rule of the task; none where it does not repeat.
    #[must_use]
    pub fn rule(&self) -> Option<TaskRecurrence> {
        let frequency = self.frequency?;
        let end = match (self.ends, self.until) {
            (RepeatEnds::After, _) => RecurrenceEnd::After {
                occurrences: self.count.max(1),
            },
            (RepeatEnds::OnDate, Some(date)) => RecurrenceEnd::OnDate { date },
            (RepeatEnds::OnDate, None) | (RepeatEnds::Never, _) => RecurrenceEnd::Never,
        };
        let is = |of| frequency == of;
        let weekdays = Some(self.weekdays.clone());
        let fixed_dates = Some(well_formed(&self.fixed_dates));
        Some(TaskRecurrence {
            frequency,
            interval: self.interval.max(least_between(self.placement)),
            day_of_week: weekdays
                .filter(|days| is(RecurrenceFrequency::Weekly) && !days.is_empty()),
            day_of_month: self
                .day_of_month
                .filter(|_| is(RecurrenceFrequency::Monthly)),
            end: Some(end),
            anchor: self.anchor,
            placement: self.placement,
            fixed_dates: fixed_dates.filter(|dates| !dates.is_empty()),
        })
    }

    /// Whether Aperio goes on with it by itself, as no list stores it
    /// ([`recurrence_needs_extras`]).
    pub(crate) fn is_on_demand(&self) -> bool {
        self.anchor != RecurrenceAnchor::FromDate
            || self.placement != RecurrencePlacement::Schedule
            || !self.fixed_dates.is_empty()
    }

    /// What of `takes` counts for it: one on demand is kept whole, whatever the list stores
    /// of its own.
    fn taken<'a>(&self, takes: &'a RepeatTakes) -> Cow<'a, RepeatTakes> {
        match self.is_on_demand() && takes.on_demand {
            true => Cow::Owned(RepeatTakes::default()),
            false => Cow::Borrowed(takes),
        }
    }

    /// To another frequency. An interval the list does not keep there goes.
    pub(crate) fn turn(&mut self, to: Option<RecurrenceFrequency>, takes: &RepeatTakes) {
        self.frequency = to;
        if !self.taken(takes).keeps_interval(to) {
            self.interval = 1;
        }
    }

    /// To another end. One on a date begins with the day of the last turn it would have by
    /// their number, counted from the turn on `first`: with no date it would have no end.
    pub(crate) fn end(&mut self, ends: RepeatEnds, first: NaiveDate) {
        self.ends = RepeatEnds::Never;
        if ends == RepeatEnds::OnDate && self.until.is_none() {
            let rule = self.rule();
            let next = |day: &NaiveDate| next_task_occurrence(*day, rule.as_ref());
            let turns = std::iter::successors(Some(first), next);
            self.until = turns.take(TURNS as usize).last();
        }
        self.ends = ends;
    }

    /// Whether it ends on a date nobody named.
    pub(crate) fn lacks_its_end(&self) -> bool {
        self.frequency.is_some() && self.ends == RepeatEnds::OnDate && self.until.is_none()
    }

    /// On these days of the week, in their order whichever was chosen first.
    pub(crate) fn fall_on(&mut self, mut days: Vec<Weekday>) {
        in_order(&mut days);
        self.weekdays = days;
    }

    /// What of it is shown for a list that keeps `takes`; none where it does not repeat, but
    /// for the frequencies.
    #[must_use]
    pub fn shown(&self, takes: &RepeatTakes) -> RepeatShown {
        let takes = &*self.taken(takes);
        let goes_by_interval = self.frequency.is_some() && self.fixed_dates.is_empty();
        let is_planned = self.placement == RecurrencePlacement::Schedule;
        let falls = |on| goes_by_interval && is_planned && self.frequency == Some(on);
        let keeps_interval = takes.keeps_interval(self.frequency);
        let least = least_between(self.placement);
        RepeatShown {
            frequencies: frequencies_offered(takes),
            interval: goes_by_interval.then(|| IntervalShown {
                value: match keeps_interval {
                    true => self.interval.max(least),
                    false => 1,
                },
                least,
                most: self.interval.max(MOST_BETWEEN),
                kept: keeps_interval,
            }),
            weekdays: falls(RecurrenceFrequency::Weekly).then_some(FieldShown {
                kept: takes.weekly_byday,
            }),
            day_of_month: falls(RecurrenceFrequency::Monthly).then_some(FieldShown {
                kept: takes.monthly_day_of_month,
            }),
            ends: ends_offered(takes),
            on_demand: FieldShown {
                kept: takes.on_demand,
            },
        }
    }
}

pub(crate) fn frequencies_offered(takes: &RepeatTakes) -> Vec<FrequencyOffered> {
    let offered = FREQUENCIES.map(|frequency| FrequencyOffered {
        frequency,
        kept: takes.frequencies.contains(&frequency),
    });
    offered.to_vec()
}

pub(crate) fn ends_offered(takes: &RepeatTakes) -> Vec<EndOffered> {
    let offered = |ends, kept| EndOffered { ends, kept };
    vec![
        offered(RepeatEnds::Never, true),
        offered(RepeatEnds::After, takes.count),
        offered(RepeatEnds::OnDate, takes.until),
    ]
}

/// Days of the week in their order, whichever was chosen first.
pub(crate) fn in_order(days: &mut Vec<Weekday>) {
    days.sort_by_key(|day| *day as u8);
    days.dedup();
}

/// `rule` without what the day its task is due on says as well.
fn beyond_its_day(rule: &TaskRecurrence, day: Option<NaiveDate>) -> TaskRecurrence {
    let Some(day) = day else {
        return rule.clone();
    };
    let weekday = day.weekday().num_days_from_monday();
    let falls_on = |days: &Vec<Weekday>| matches!(days[..], [on] if on as u32 == weekday);
    TaskRecurrence {
        day_of_week: rule.day_of_week.clone().filter(|days| !falls_on(days)),
        day_of_month: rule.day_of_month.filter(|of| u32::from(*of) != day.day()),
        ..rule.clone()
    }
}

fn least_between(placement: RecurrencePlacement) -> u32 {
    match placement {
        RecurrencePlacement::Backlog => 0,
        RecurrencePlacement::Schedule => 1,
    }
}

fn well_formed(dates: &[MonthDay]) -> Vec<MonthDay> {
    let is_one = |it: &&MonthDay| (1..=12).contains(&it.month) && (1..=31).contains(&it.day);
    dates.iter().filter(is_one).copied().collect()
}

/// The whole number `text` is, where it lies between `least` and `most`. A number that is
/// too big is the biggest; one half typed is none yet.
#[must_use]
pub fn number_typed(text: &str, least: u32, most: u32) -> Option<u32> {
    let text = text.trim();
    let is_number = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let number = is_number.then(|| text.parse().unwrap_or(u32::MAX))?;
    (number >= least).then_some(number.min(most))
}

#[cfg(test)]
#[path = "task_repeat_tests.rs"]
mod tests;
