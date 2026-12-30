//! How an event repeats, as an editor holds it (DESIGN-core-frontends.md §3.40).
//!
//! Its controls hold what people choose of a rule: how often, on which days of the week, on
//! which day of the month or of the year, and until when. The rule itself goes along, and
//! stays to the letter until one of them is changed.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::expansion::{nth_occurrence, Series};
use crate::message::{key, Message, Sentence};
use crate::recurrence_summary::repeat_day_words;
use crate::rrule_parts::{
    parse_freq, parse_interval, parse_parts, parse_weekday_token, part, rule_until_text, Freq,
    WEEKDAY_TOKENS,
};
use crate::task_repeat::{
    ends_offered, frequencies_offered, in_order, EndOffered, FieldShown, FrequencyOffered,
    RepeatEnds, RepeatTakes, MOST_BETWEEN, TURNS,
};
use crate::wall_clock::{series_end_on_clock, until_through};
use crate::{day_parts, RecurrenceFrequency, Weekday, Zone};

/// The repeat of an event while it is edited. What does not count now keeps its value, so
/// that a choice can be taken back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventRepeat {
    /// The rule it stands for. None where the event does not repeat.
    pub rrule: Option<String>,
    /// None where it does not repeat, and for a rule that recurs in no way there is a
    /// choice for.
    pub frequency: Option<RecurrenceFrequency>,
    pub interval: u32,
    /// The interval it had before a frequency its calendar keeps only without one.
    pub passed: Option<u32>,
    pub weekdays: Vec<Weekday>,
    pub day: RepeatDay,
    pub week_start: Option<Weekday>,
    pub ends: RepeatEnds,
    pub count: u32,
    pub until: Option<NaiveDate>,
    /// Its end as it was written. It keeps that for as long as it ends on that day.
    pub written_end: Option<WrittenEnd>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct WrittenEnd {
    pub text: String,
    /// The last day it reaches. None where it cannot be read.
    pub day: Option<NaiveDate>,
}

/// The day of its month, or of its year, a repeat falls on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RepeatDay {
    /// Counts in a year. None is that of its start.
    pub month: Option<u32>,
    pub falls: FallsOn,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum FallsOn {
    /// The day its start has.
    #[default]
    Start,
    /// -1 is the last one.
    Day { day: i8 },
    /// The first is 1, the last -1.
    Weekday { nth: i8, weekday: Weekday },
}

/// The clock the end of a stored series is read and written on. A rule of an event that is
/// not stored as a series ends through the day you type until it is saved (141a).
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(
    feature = "ts-export",
    derive(ts_rs::TS),
    ts(export, rename = "RepeatEndClock")
)]
pub struct EndClock {
    /// When the series starts.
    pub start: DateTime<Utc>,
    pub all_day: bool,
    /// The zone it is saved with.
    pub tzid: Option<String>,
    /// That of this device, where a series of days stands.
    pub device: Option<String>,
}

/// What a repeat is changed on.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RepeatGiven {
    /// The day the event starts on.
    pub first: NaiveDate,
    /// For one that is stored as a series.
    #[serde(default)]
    pub clock: Option<EndClock>,
    /// What its calendar keeps.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<RepeatTakes>", optional))]
    pub takes: RepeatTakes,
}

#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "change", content = "to", rename_all = "snake_case")]
pub enum EventRepeatChange {
    Frequency(Option<RecurrenceFrequency>),
    Interval(u32),
    Weekdays(Vec<Weekday>),
    Day(RepeatDay),
    Ends(RepeatEnds),
    Count(u32),
    Until(NaiveDate),
}

/// The fields of a repeat an editor shows, but for the frequencies none where the event does
/// not repeat.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventRepeatShown {
    pub frequencies: Vec<FrequencyOffered>,
    pub interval: Option<RepeatInterval>,
    pub weekdays: Option<FieldShown>,
    /// The days of its month or its year it can fall on.
    pub days: Vec<DayOffered>,
    /// What its calendar does not keep of them.
    pub days_note: Option<Sentence>,
    pub ends: Vec<EndOffered>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RepeatInterval {
    pub most: u32,
    /// It can be changed.
    pub is_open: bool,
    /// Why not, or why to 1 only.
    pub note: Option<Sentence>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayOffered {
    pub day: RepeatDay,
    pub words: Message,
    pub is_chosen: bool,
    /// The calendar keeps it.
    pub kept: bool,
}

impl Default for EventRepeat {
    fn default() -> Self {
        Self {
            rrule: None,
            frequency: None,
            interval: 1,
            passed: None,
            weekdays: Vec::new(),
            day: RepeatDay::default(),
            week_start: None,
            ends: RepeatEnds::Never,
            count: TURNS,
            until: None,
            written_end: None,
        }
    }
}

impl EventRepeat {
    /// It as `rrule` says. `clock` is that of a series that is stored.
    #[must_use]
    pub fn of(rrule: Option<&str>, clock: Option<&EndClock>) -> Self {
        let rrule = rrule.map(str::trim).filter(|rule| !rule.is_empty());
        let read = rrule.and_then(|rule| Self::read(rule, clock));
        Self {
            rrule: rrule.map(str::to_owned),
            ..read.unwrap_or_default()
        }
    }

    fn read(rrule: &str, clock: Option<&EndClock>) -> Option<Self> {
        let (_, parts) = parse_parts(rrule).ok()?;
        let value = |key| part(&parts, key).map(str::trim);
        let frequency = match parse_freq(value("FREQ")?)? {
            Freq::Daily => RecurrenceFrequency::Daily,
            Freq::Weekly => RecurrenceFrequency::Weekly,
            Freq::Monthly => RecurrenceFrequency::Monthly,
            Freq::Yearly => RecurrenceFrequency::Yearly,
            Freq::Hourly | Freq::Minutely | Freq::Secondly => return None,
        };
        let is_weekly = frequency == RecurrenceFrequency::Weekly;
        let days = value("BYDAY").unwrap_or_default().split(',');
        let days: Vec<_> = days.filter_map(parse_weekday_token).collect();
        let plain = days.iter().filter(|(nth, _)| nth.is_none());
        let position = || value("BYSETPOS")?.parse().ok();
        let falls = match (days.first(), value("BYMONTHDAY")) {
            _ if is_weekly => None,
            (Some((nth, weekday)), _) => {
                let weekday = *weekday;
                let nth: Option<i8> = nth.or_else(position);
                nth.map(|nth| FallsOn::Weekday { nth, weekday })
            }
            (None, day) => day.and_then(|day| {
                Some(FallsOn::Day {
                    day: day.parse().ok()?,
                })
            }),
        };
        let until = value("UNTIL").filter(|_| value("COUNT").is_none());
        let written_end = until.map(|text| WrittenEnd {
            text: text.to_owned(),
            day: last_day(rrule, text, clock),
        });
        let count = value("COUNT").map(|count| count.parse().unwrap_or(1).max(1));
        let mut read = Self {
            frequency: Some(frequency),
            interval: parse_interval(value("INTERVAL")).unwrap_or(1),
            weekdays: plain.filter(|_| is_weekly).map(|(_, day)| *day).collect(),
            day: RepeatDay {
                month: value("BYMONTH").and_then(|month| month.parse().ok()),
                falls: falls.unwrap_or_default(),
            },
            week_start: value("WKST").and_then(|day| Some(parse_weekday_token(day)?.1)),
            ends: match (count, &written_end) {
                (Some(_), _) => RepeatEnds::After,
                (None, Some(_)) => RepeatEnds::OnDate,
                (None, None) => RepeatEnds::Never,
            },
            count: count.unwrap_or(TURNS),
            until: written_end.as_ref().and_then(|end| end.day),
            written_end,
            ..Self::default()
        };
        in_order(&mut read.weekdays);
        // One there are no words for is none that can be chosen.
        if read.day_words(read.day).is_none() {
            read.day = RepeatDay::default();
        }
        Some(read)
    }

    /// It with the rule a new start or another zone makes of its own. What does not count now
    /// stays.
    #[must_use]
    pub(crate) fn moved_to(&self, rrule: &str, clock: Option<&EndClock>) -> Self {
        let read = Self::of(Some(rrule), clock);
        if read.frequency.is_none() {
            return read;
        }
        let is_weekly = read.frequency == Some(RecurrenceFrequency::Weekly);
        Self {
            passed: self.passed,
            weekdays: match is_weekly {
                true => read.weekdays,
                false => self.weekdays.clone(),
            },
            count: match read.ends {
                RepeatEnds::After => read.count,
                _ => self.count,
            },
            until: match read.ends {
                RepeatEnds::OnDate => read.until,
                _ => self.until,
            },
            ..read
        }
    }

    /// The rule of its fields.
    fn rule(&self) -> Option<String> {
        let rule = self.rule_without_end()?;
        Some(match (self.ends, &self.written_end) {
            (RepeatEnds::After, _) => format!("{rule};COUNT={}", self.count.max(1)),
            (RepeatEnds::OnDate, Some(end)) => format!("{rule};UNTIL={}", end.text),
            (RepeatEnds::OnDate, None) | (RepeatEnds::Never, _) => rule,
        })
    }

    /// Writes an end on another day. One nobody changed stays to the letter.
    fn write_end(&mut self, clock: Option<&EndClock>) {
        let is_written = |end: &WrittenEnd| end.day == self.until;
        if self.ends != RepeatEnds::OnDate || self.written_end.as_ref().is_some_and(is_written) {
            return;
        }
        let (Some(rule), Some(day)) = (self.rule_without_end(), self.until) else {
            return;
        };
        let text = match clock {
            Some(clock) => {
                let tzid = clock.tzid.as_deref();
                rule_until_text(until_through(day, &rule, clock.start, clock.all_day, tzid))
            }
            None => day.format("%Y%m%dT235959Z").to_string(),
        };
        self.written_end = Some(WrittenEnd {
            text,
            day: Some(day),
        });
    }

    fn rule_without_end(&self) -> Option<String> {
        let frequency = self.frequency?;
        let word = match frequency {
            RecurrenceFrequency::Daily => "DAILY",
            RecurrenceFrequency::Weekly => "WEEKLY",
            RecurrenceFrequency::Monthly => "MONTHLY",
            RecurrenceFrequency::Yearly => "YEARLY",
        };
        let mut parts = vec![format!("FREQ={word}")];
        if self.interval > 1 {
            parts.push(format!("INTERVAL={}", self.interval));
        }
        if frequency == RecurrenceFrequency::Weekly && !self.weekdays.is_empty() {
            let days: Vec<_> = self.weekdays.iter().map(|day| token(*day)).collect();
            parts.push(format!("BYDAY={}", days.join(",")));
        }
        // Without it the weeks of one that skips some would be others.
        if let Some(day) = self.week_start {
            parts.push(format!("WKST={}", token(day)));
        }
        if let (RecurrenceFrequency::Yearly, Some(month)) = (frequency, self.day.month) {
            parts.push(format!("BYMONTH={month}"));
        }
        if falls_on_a_day(frequency) {
            match self.day.falls {
                FallsOn::Start => {}
                FallsOn::Day { day } => parts.push(format!("BYMONTHDAY={day}")),
                FallsOn::Weekday { nth, weekday } => {
                    parts.push(format!("BYDAY={nth}{}", token(weekday)));
                }
            }
        }
        Some(parts.join(";"))
    }

    /// Whether its fields hold all of its rule. Where they do not, a change saves another one.
    #[must_use]
    pub fn is_whole(&self) -> bool {
        let is_same = |rrule: &String| {
            let written = self.rule().as_deref().and_then(parts_of);
            written.is_some() && written == parts_of(rrule)
        };
        self.rrule.as_ref().is_none_or(is_same)
    }

    /// The day it falls on, of its start on `first` where it names none.
    fn day_from(&self, first: NaiveDate, frequency: RecurrenceFrequency) -> RepeatDay {
        let start = day_parts(first);
        let is_yearly = frequency == RecurrenceFrequency::Yearly;
        RepeatDay {
            month: is_yearly.then(|| self.day.month.unwrap_or(start.month)),
            falls: match self.day.falls {
                FallsOn::Start => FallsOn::Day {
                    day: start.day_of_month as i8,
                },
                other => other,
            },
        }
    }

    /// Which day that is, in words. None for one the rule could not say.
    fn day_words(&self, day: RepeatDay) -> Option<Message> {
        let rule = Self {
            day,
            interval: 1,
            ..self.clone()
        };
        repeat_day_words(&rule.rule_without_end()?)
    }

    /// It after a change. The day it falls on stays that of its start until you choose one.
    #[must_use]
    pub fn with(mut self, change: EventRepeatChange, given: &RepeatGiven) -> Self {
        // Another change in between says that frequency was meant.
        if !matches!(change, EventRepeatChange::Frequency(_)) {
            self.passed = None;
        }
        match change {
            EventRepeatChange::Frequency(to) => self.turn(to, &given.takes),
            EventRepeatChange::Interval(to) => self.interval = to.max(1),
            EventRepeatChange::Weekdays(mut days) => {
                in_order(&mut days);
                self.weekdays = days;
            }
            EventRepeatChange::Day(to) => self.day = to,
            EventRepeatChange::Ends(to) => self.end(to, given.first),
            EventRepeatChange::Count(to) => self.count = to.max(1),
            EventRepeatChange::Until(day) => self.until = Some(day),
        }
        self.day = match self.frequency {
            Some(frequency) if falls_on_a_day(frequency) => match self.day.falls {
                FallsOn::Start => self.day,
                // In a year it has to name the month as well.
                _ => self.day_from(given.first, frequency),
            },
            _ => RepeatDay::default(),
        };
        self.write_end(given.clock.as_ref());
        self.rrule = self.rule();
        self
    }

    /// To another frequency. The arrow keys pass one its calendar keeps only without an
    /// interval on the way to the next, which has it again.
    fn turn(&mut self, to: Option<RecurrenceFrequency>, takes: &RepeatTakes) {
        let interval = self.interval.max(self.passed.take().unwrap_or(1));
        let is_kept = to.is_some_and(|to| takes.frequencies.contains(&to));
        let goes_without = is_kept && !takes.keeps_interval(to);
        self.frequency = to;
        self.interval = if goes_without { 1 } else { interval };
        self.passed = (goes_without && interval > 1).then_some(interval);
    }

    /// To another end. One on a date begins with the day of the last turn it would have by
    /// their number: with no date it would have no end.
    fn end(&mut self, ends: RepeatEnds, first: NaiveDate) {
        self.ends = ends;
        let is_over = |day: NaiveDate| day < first;
        if ends == RepeatEnds::OnDate && self.until.is_none_or(is_over) {
            self.until = Some(self.last_of_its_turns(first).unwrap_or(first));
        }
    }

    fn last_of_its_turns(&self, first: NaiveDate) -> Option<NaiveDate> {
        let rrule = self.rule_without_end()?;
        // At noon and on UTC a day of the rule is a day of the calendar.
        let turns = Series {
            start: first.and_hms_opt(12, 0, 0)?.and_utc(),
            rrule: &rrule,
            exceptions: &[],
            all_day: false,
            tzid: None,
        };
        let last = nth_occurrence(&turns, Zone::UTC, TURNS as usize)?;
        Some(last.date_naive())
    }

    /// What of it is shown.
    #[must_use]
    pub fn shown(&self, given: &RepeatGiven) -> EventRepeatShown {
        let takes = &given.takes;
        let days = self.days(given);
        let is_relative = |frequency| match frequency {
            RecurrenceFrequency::Yearly => takes.relative_yearly,
            _ => takes.relative_monthly,
        };
        let is_lost = days.iter().any(|day| day.is_chosen && !day.kept);
        let days_note = match self.frequency.filter(|_| !days.is_empty()) {
            Some(frequency) if !is_relative(frequency) => Some("relativeUnsupportedHint"),
            Some(_) if is_lost => Some("unsupportedHint"),
            _ => None,
        };
        EventRepeatShown {
            frequencies: frequencies_offered(takes),
            interval: self.frequency.map(|to| self.interval_in(to, takes)),
            weekdays: (self.frequency == Some(RecurrenceFrequency::Weekly)).then_some(FieldShown {
                kept: takes.weekly_byday,
            }),
            days,
            days_note: days_note.map(word),
            ends: match self.frequency {
                Some(_) => ends_offered(takes),
                None => Vec::new(),
            },
        }
    }

    /// Whether another interval can be chosen. A rule that brought one along from another
    /// calendar can still go back to 1: it could not be saved, with nothing to say why.
    fn interval_in(&self, to: RecurrenceFrequency, takes: &RepeatTakes) -> RepeatInterval {
        let is_kept = takes.frequencies.contains(&to);
        let is_free = takes.keeps_interval(Some(to));
        let goes_back = !is_free && is_kept && self.interval != 1;
        let note = match (is_free, goes_back) {
            (true, _) => None,
            (false, true) => Some("intervalOnlyOneHint"),
            (false, false) => Some("unsupportedHint"),
        };
        RepeatInterval {
            most: MOST_BETWEEN,
            is_open: is_free || goes_back,
            note: note.map(word),
        }
    }

    /// The days there are of its start, and its own where that is another one.
    fn days(&self, given: &RepeatGiven) -> Vec<DayOffered> {
        let Some(frequency) = self.frequency.filter(|it| falls_on_a_day(*it)) else {
            return Vec::new();
        };
        let own = self.day_from(given.first, frequency);
        let start = day_parts(given.first);
        let weekday = start.weekday;
        let on = |nth| FallsOn::Weekday { nth, weekday };
        let mut falls = vec![
            FallsOn::Day {
                day: start.day_of_month as i8,
            },
            on(start.nth_weekday as i8),
        ];
        // In another week the last would mostly be the fourth.
        if start.in_last_week {
            falls.push(on(-1));
        }
        let month = own.month.and(Some(start.month));
        let days = falls.into_iter().map(|falls| RepeatDay { month, falls });
        let mut days: Vec<_> = days.collect();
        if !days.contains(&own) {
            days.push(own);
        }
        let offered = days.into_iter().filter_map(|day| {
            Some(DayOffered {
                day,
                words: self.day_words(day)?,
                is_chosen: day == own,
                kept: given.takes.keeps_day(day.falls, frequency),
            })
        });
        offered.collect()
    }
}

impl RepeatTakes {
    fn keeps_day(&self, falls: FallsOn, frequency: RecurrenceFrequency) -> bool {
        let is_relative = match frequency {
            RecurrenceFrequency::Yearly => self.relative_yearly,
            _ => self.relative_monthly,
        };
        match falls {
            FallsOn::Start | FallsOn::Day { .. } => self.monthly_day_of_month,
            FallsOn::Weekday { nth, .. } => is_relative && (nth != 5 || self.fifth_weekday),
        }
    }
}

/// Whether a series of this frequency falls on one day of the month or the year.
fn falls_on_a_day(frequency: RecurrenceFrequency) -> bool {
    use RecurrenceFrequency::{Monthly, Yearly};
    matches!(frequency, Monthly | Yearly)
}

fn word(hint: &str) -> Sentence {
    key(format!("dialogs.event.recurrence.{hint}"))
}

fn token(day: Weekday) -> &'static str {
    WEEKDAY_TOKENS[day as usize]
}

/// The last day an end reaches: on `clock`, or as its digits say.
fn last_day(rrule: &str, until: &str, clock: Option<&EndClock>) -> Option<NaiveDate> {
    let on_clock = clock.and_then(|it| {
        let device = it.device.as_deref().filter(|_| it.all_day);
        let end = series_end_on_clock(rrule, it.start, it.all_day, it.tzid.as_deref(), device);
        end?.end_day.parse().ok()
    });
    on_clock.or_else(|| NaiveDate::parse_from_str(until.get(..8)?, "%Y%m%d").ok())
}

/// The parts of a rule, but for those it can do without (RFC 5545 §3.3.10): some providers
/// spell them out.
fn parts_of(rrule: &str) -> Option<Vec<String>> {
    let (_, parts) = parse_parts(rrule).ok()?;
    let part = |part: &crate::rrule_parts::Part| {
        let value = part.value.to_uppercase();
        let mut values: Vec<_> = value.split(',').map(str::trim).collect();
        values.sort_unstable();
        format!("{}={}", part.key, values.join(","))
    };
    let mut parts: Vec<_> = parts.iter().map(part).collect();
    parts.retain(|part| part != "INTERVAL=1" && part != "WKST=MO");
    parts.sort_unstable();
    Some(parts)
}

#[cfg(test)]
#[path = "event_repeat_tests.rs"]
mod tests;
