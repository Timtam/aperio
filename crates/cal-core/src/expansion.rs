//! Which occurrences a series has: the one place that answers it.
//!
//! The calendar, the reminders, the widget and the forms ask here, so an
//! appointment stands, rings and is counted on the same days. A frontend
//! brings the zone of its device, whose days a series of days repeats on; the
//! core reads no clock.
//!
//! ## How a rule is walked
//!
//! In the wall time of the clock the series repeats on ([`expansion_clock`]):
//! its zone, UTC, or the device's days. The rule itself knows no zone, so a
//! weekly 09:00 stays at 09:00 over a change of the clock. Each wall time
//! becomes an instant only then. One the clock skips moves on by as much as the
//! clock does (02:30 becomes 03:30); one it shows twice is the first of the two
//! (RFC 5545, 3.3.5).
//!
//! The end is read by [`crate::read_series_end`]. It holds twice: as a wall
//! time, which ends the walk, and as an instant, since an occurrence the clock
//! pushed past a gap can stand after the end its wall time comes before.
//!
//! A rule that cannot be read has no occurrences to name. Whoever shows the
//! series shows the row itself then, where it can be seen and mended.
//!
//! `tests/fixtures/eventOccurrences.json` holds all of it as a table.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Month, NaiveDate, NaiveDateTime, Timelike, Utc};
use rrule::{Frequency, NWeekday, RRule, RRuleSet, RRuleSetIter, Tz};
use serde::{Deserialize, Serialize};

use cal_zone::{WallPolicy, Zone};

use crate::message::Message;
use crate::recurrence_summary::{repeat_words, RecurrenceSummaryQuestion};
use crate::rrule_parts::{parse_freq, parse_interval, parse_parts, parse_weekday_token, Freq};
use crate::series_clock::SAME_DAY_MS;
use crate::series_end::EndReading;
use crate::series_times::SeriesClock;
use crate::wall_clock::{clock_of, series_end_on_clock};
use crate::{
    expansion_clock, same_slot, split_override_id, Event, ExpansionClock, Weekday,
    OVERRIDE_ID_MARKER,
};

/// The most occurrences one look at a series gives: 27 years of a daily one. A
/// rule that repeats by the second would fill the memory otherwise.
pub const MOST_OCCURRENCES: usize = 10_000;

/// The most occurrences walked over to answer, for the same reason: a rule is
/// walked from its start, however long ago that is.
const MOST_STEPS: usize = 500_000;

/// Two hundred years: an end further away names no day anybody plans for.
const FAR_AWAY_DAYS: i64 = 73_000;

/// What a series repeats by.
#[derive(Debug, Clone, Copy)]
pub struct Series<'a> {
    pub start: DateTime<Utc>,
    pub rrule: &'a str,
    /// The occurrences it skips.
    pub exceptions: &'a [DateTime<Utc>],
    pub all_day: bool,
    pub tzid: Option<&'a str>,
}

impl<'a> Series<'a> {
    /// How `event` repeats, where it does.
    pub fn of(event: &'a Event) -> Option<Self> {
        let repeat = event.recurrence.as_ref()?;
        Some(Self {
            start: event.start,
            rrule: &repeat.rrule,
            exceptions: &repeat.exceptions,
            all_day: event.all_day,
            tzid: event.tzid.as_deref(),
        })
    }

    /// The clock it repeats on.
    pub(crate) fn clock(&self, device: Zone) -> SeriesClock<'a> {
        SeriesClock {
            all_day: self.all_day,
            tzid: self.tzid,
            device,
        }
    }

    /// It with every occurrence its rule gives, the skipped ones too.
    pub(crate) fn by_rule(&self) -> Self {
        Self {
            exceptions: &[],
            ..*self
        }
    }

    /// Whether its rule can be read here at all.
    pub(crate) fn is_read(&self, device: Zone) -> bool {
        Walk::of(self, device).is_some()
    }

    /// How far a slot of it may be spelled from the one it names: one of a series of days
    /// names a day (95).
    pub(crate) fn slot_margin(&self) -> Duration {
        Duration::milliseconds(if self.all_day { SAME_DAY_MS } else { 0 })
    }

    /// How it repeats, in words; empty where it does not.
    pub fn in_words(&self, device: Zone) -> Message {
        let last_day = last_occurrence_day(self, device);
        repeat_words(&RecurrenceSummaryQuestion {
            rrule: self.rrule.to_owned(),
            start: self.clock(device).day(self.start).to_string(),
            last_day: last_day.map(|day| day.to_string()),
        })
    }

    /// Whether it repeats on days: then an exception names a day, too.
    fn by_day(&self) -> bool {
        expansion_clock(self.all_day, self.tzid) == ExpansionClock::DeviceDays
    }
}

/// One occurrence: where it stands on the series' clock, and when that is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Occurrence {
    wall: NaiveDateTime,
    at: DateTime<Utc>,
}

/// A rule walked from its start to its end, without its exceptions.
struct Walk {
    /// `None` for a rule that ends before it starts.
    walls: Option<std::iter::Take<RRuleSetIter>>,
    zone: Zone,
    /// What the start has below a second, which the engine cannot count.
    below_a_second: Duration,
    /// The last instant an occurrence may start at.
    end: Option<DateTime<Utc>>,
}

impl Walk {
    /// `None` where the rule cannot be read.
    fn of(series: &Series<'_>, device: Zone) -> Option<Self> {
        let zone = series.clock(device).zone();
        let start = zone.wall(series.start);
        let below_a_second = Duration::nanoseconds(i64::from(start.nanosecond()));
        let start = start - below_a_second;
        let walk = |walls, end| Self {
            walls,
            zone,
            below_a_second,
            end,
        };

        let (rule, has_until) = read_rule(series.rrule)?;
        let mut end = None;
        let mut rule = rule;
        if has_until {
            let read = series_end_on_clock(
                series.rrule,
                series.start,
                series.all_day,
                series.tzid,
                Some(device.name()),
            )
            .end?;
            end = read.at.as_deref().and_then(|at| at.parse().ok());
            let bound = match (read.reading, end) {
                (EndReading::Instant, Some(at)) => zone.wall(at),
                _ => read.wall.parse().ok()?,
            };
            if bound < start || end.is_some_and(|at| at < series.start) {
                return Some(walk(None, end));
            }
            rule = rule.until(bound.and_utc().with_timezone(&Tz::UTC));
        }

        let first = start.and_utc().with_timezone(&Tz::UTC);
        let rule = rule.validate(first).ok()?;
        let walls = (&RRuleSet::new(first).rrule(rule).limit()).into_iter();
        Some(walk(Some(walls.take(MOST_STEPS)), end))
    }
}

impl Iterator for Walk {
    type Item = Occurrence;

    fn next(&mut self) -> Option<Occurrence> {
        loop {
            let wall = self.walls.as_mut()?.next()?.naive_utc() + self.below_a_second;
            let Some(at) = self.zone.to_utc(wall, WallPolicy::Rfc5545) else {
                continue;
            };
            // Pushed past a gap, one can stand after the end, and the next
            // before it again.
            if self.end.is_none_or(|end| at <= end) {
                return Some(Occurrence { wall, at });
            }
        }
    }
}

/// The rule of an `RRULE`, still without its end, and whether it names one.
/// `None` where a part of it cannot be read.
fn read_rule(rrule: &str) -> Option<(RRule<rrule::Unvalidated>, bool)> {
    let (_, parts) = parse_parts(rrule).ok()?;
    let freq = match parse_freq(crate::rrule_parts::part(&parts, "FREQ")?)? {
        Freq::Secondly => Frequency::Secondly,
        Freq::Minutely => Frequency::Minutely,
        Freq::Hourly => Frequency::Hourly,
        Freq::Daily => Frequency::Daily,
        Freq::Weekly => Frequency::Weekly,
        Freq::Monthly => Frequency::Monthly,
        Freq::Yearly => Frequency::Yearly,
    };
    let counts_days = matches!(freq, Frequency::Monthly | Frequency::Yearly);
    let mut rule = RRule::new(freq);
    let mut has_until = false;
    for part in &parts {
        let value = part.value.as_str();
        rule = match part.key.as_str() {
            "FREQ" => rule,
            "UNTIL" => {
                has_until = true;
                rule
            }
            "INTERVAL" => rule.interval(parse_interval(Some(value))?.try_into().ok()?),
            "COUNT" => rule.count(value.parse().ok()?),
            "WKST" => rule.week_start(chrono_day(parse_weekday_token(value)?.1)),
            // A week has each of its days once, so "the first Monday" is Monday there.
            "BYDAY" => rule.by_weekday(list(value, |day| {
                let (nth, day) = parse_weekday_token(day)?;
                let nth = nth.filter(|_| counts_days).map(i16::from);
                Some(NWeekday::new(nth, chrono_day(day)))
            })?),
            "BYMONTH" => rule.by_month(&list(value, |month| {
                Month::try_from(month.parse::<u8>().ok()?).ok()
            })?),
            "BYMONTHDAY" => rule.by_month_day(numbers(value)?),
            "BYYEARDAY" => rule.by_year_day(numbers(value)?),
            "BYWEEKNO" => rule.by_week_no(numbers(value)?),
            "BYSETPOS" => rule.by_set_pos(numbers(value)?),
            "BYHOUR" => rule.by_hour(numbers(value)?),
            "BYMINUTE" => rule.by_minute(numbers(value)?),
            "BYSECOND" => rule.by_second(numbers(value)?),
            _ => return None,
        };
    }
    Some((rule, has_until))
}

/// The values of a part that lists some.
fn list<T>(value: &str, read: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
    value.split(',').map(|one| read(one.trim())).collect()
}

fn numbers<T: std::str::FromStr>(value: &str) -> Option<Vec<T>> {
    list(value, |number| number.parse().ok())
}

fn chrono_day(day: Weekday) -> chrono::Weekday {
    match day {
        Weekday::Monday => chrono::Weekday::Mon,
        Weekday::Tuesday => chrono::Weekday::Tue,
        Weekday::Wednesday => chrono::Weekday::Wed,
        Weekday::Thursday => chrono::Weekday::Thu,
        Weekday::Friday => chrono::Weekday::Fri,
        Weekday::Saturday => chrono::Weekday::Sat,
        Weekday::Sunday => chrono::Weekday::Sun,
    }
}

/// When the occurrences of `series` start that start between `from` and `to`,
/// both included, in order: at most [`MOST_OCCURRENCES`]. Those it skips are
/// not among them. `None` where its rule cannot be read.
pub fn occurrences_between(
    series: &Series<'_>,
    device: Zone,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Option<Vec<DateTime<Utc>>> {
    let walk = Walk::of(series, device)?;
    // An occurrence the clock pushed stands later than its wall time says, and
    // no zone is further from another than a day.
    let last = walk
        .zone
        .wall(to)
        .checked_add_signed(Duration::days(1))
        .unwrap_or(NaiveDateTime::MAX);
    let by_day = series.by_day();
    let is_skipped = |at| {
        series
            .exceptions
            .iter()
            .any(|it| same_slot(*it, at, by_day))
    };
    let mut starts: Vec<_> = walk
        .take_while(|occurrence| occurrence.wall <= last)
        .map(|occurrence| occurrence.at)
        .filter(|at| (from..=to).contains(at) && !is_skipped(*at))
        .take(MOST_OCCURRENCES)
        .collect();
    // By the hour, one pushed past a gap falls on the next.
    starts.sort_unstable();
    starts.dedup();
    Some(starts)
}

/// How many occurrences the rule of `series` has, those it skips included:
/// counted up to `limit`, and one more where there are more. `None` where the
/// rule cannot be read.
pub fn occurrence_count(series: &Series<'_>, device: Zone, limit: usize) -> Option<usize> {
    Some(
        Walk::of(series, device)?
            .take(limit.saturating_add(1))
            .count(),
    )
}

/// When the `nth` occurrence of the rule of `series` starts, counted from 1,
/// those it skips included. `None` where it has fewer, or cannot be read.
pub fn nth_occurrence(series: &Series<'_>, device: Zone, nth: usize) -> Option<DateTime<Utc>> {
    let before = nth.checked_sub(1)?;
    Walk::of(series, device)?.nth(before).map(|it| it.at)
}

/// The day the last occurrence of `series` falls on, on its own clock.
///
/// An end is a bound and no occurrence, and three providers write it in three
/// ways, so its digits can name a day the series does not take place on
/// (decision 85a). `None` where the rule names no `UNTIL`, where it counts
/// instead, where it repeats by the hour or faster, where nothing comes before the
/// end, and where that is so far away that it means none: some write the year 9999.
pub fn last_occurrence_day(series: &Series<'_>, device: Zone) -> Option<NaiveDate> {
    let (_, parts) = parse_parts(series.rrule).ok()?;
    let part = |key| crate::rrule_parts::part(&parts, key);
    let by_the_hour = matches!(
        parse_freq(part("FREQ")?)?,
        Freq::Secondly | Freq::Minutely | Freq::Hourly
    );
    if part("UNTIL").is_none() || part("COUNT").is_some() || by_the_hour {
        return None;
    }
    let walk = Walk::of(series, device)?;
    let is_far = |end: DateTime<Utc>| end - series.start > Duration::days(FAR_AWAY_DAYS);
    if walk.end.is_some_and(is_far) {
        return None;
    }
    walk.last().map(|it| it.wall.date())
}

/// The occurrence of `series` that `slot` names, where it takes place: not
/// skipped, not past the end, not off the rule.
pub fn occurrence_named(
    series: &Series<'_>,
    device: Zone,
    slot: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let by_day = series.by_day();
    let near = Duration::milliseconds(if by_day { SAME_DAY_MS } else { 0 });
    occurrences_between(series, device, slot - near, slot + near)?
        .into_iter()
        .filter(|at| same_slot(*at, slot, by_day))
        .min_by_key(|at| (*at - slot).abs())
}

/// What a row of the calendar is expanded by.
#[derive(Debug, Clone, Copy)]
pub struct Row<'a> {
    pub id: &'a str,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub cancelled: bool,
    pub series: Option<Series<'a>>,
}

impl<'a> From<&'a Event> for Row<'a> {
    fn from(event: &'a Event) -> Self {
        Self {
            id: &event.id,
            start: event.start,
            end: event.end,
            cancelled: event.cancelled,
            series: Series::of(event),
        }
    }
}

/// A row, or one occurrence of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Shown {
    /// Which of the rows, counted from 0.
    pub row: usize,
    /// `None` for the row as it stands: one that does not repeat, or whose rule
    /// cannot be read.
    pub occurrence: Option<ShownOccurrence>,
}

/// When an occurrence takes place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ShownOccurrence {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

/// What `rows` show between `from` and `to`, in the order it starts.
///
/// - A row that does not repeat stands as it is, wherever it lies.
/// - An occurrence that began before `from` and goes on past it is among them: the night
///   shift of yesterday, the second day of a yearly trip.
/// - A changed occurrence is a row of its own whose id names the series and the
///   slot it stands in for. The series does not show that slot again.
/// - A cancelled one of those is a deletion: the slot stays empty.
pub fn expand(
    rows: &[Row<'_>],
    device: Zone,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<Shown> {
    let mut apart: HashMap<&str, Vec<DateTime<Utc>>> = HashMap::new();
    for row in rows {
        // One whose slot cannot be read takes none out: better shown twice than
        // not at all.
        if let Ok(Some((series, slot))) = split_override_id(row.id) {
            apart.entry(series).or_default().push(slot);
        }
    }

    let mut shown: Vec<(DateTime<Utc>, Shown)> = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        if row.cancelled && row.id.contains(OVERRIDE_ID_MARKER) {
            continue;
        }
        let itself = Shown {
            row: at,
            occurrence: None,
        };
        let Some(series) = &row.series else {
            shown.push((row.start, itself));
            continue;
        };
        let length = (row.end - row.start).max(Duration::zero());
        let begins = from.checked_sub_signed(length).unwrap_or(from);
        let Some(starts) = occurrences_between(series, device, begins, to) else {
            shown.push((row.start, itself));
            continue;
        };
        let by_day = series.by_day();
        let taken = apart.get(row.id).map_or(&[][..], Vec::as_slice);
        let own = starts
            .into_iter()
            .filter(|start| *start >= from || *start + length > from)
            .filter(|start| !taken.iter().any(|slot| same_slot(*slot, *start, by_day)));
        shown.extend(own.map(|start| {
            let occurrence = ShownOccurrence {
                start,
                end: start + length,
            };
            let occurrence = Some(occurrence);
            (
                start,
                Shown {
                    row: at,
                    occurrence,
                },
            )
        }));
    }
    shown.sort_by_key(|(start, _)| *start);
    shown.into_iter().map(|(_, it)| it).collect()
}

/// A series as a frontend hands it over.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GivenSeries {
    pub start: DateTime<Utc>,
    pub rrule: String,
    pub exceptions: Vec<DateTime<Utc>>,
    pub all_day: bool,
    pub tzid: Option<String>,
}

impl GivenSeries {
    pub fn read(&self) -> Series<'_> {
        Series {
            start: self.start,
            rrule: &self.rrule,
            exceptions: &self.exceptions,
            all_day: self.all_day,
            tzid: self.tzid.as_deref(),
        }
    }
}

/// A row as a frontend hands it over.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GivenRow {
    pub id: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub cancelled: bool,
    /// `None` for a row that does not repeat.
    pub series: Option<GivenSeries>,
}

impl GivenRow {
    pub fn read(&self) -> Row<'_> {
        Row {
            id: &self.id,
            start: self.start,
            end: self.end,
            cancelled: self.cancelled,
            series: self.series.as_ref().map(GivenSeries::read),
        }
    }
}

/// The zone a device names; UTC for one it cannot name, or tzdata does not know.
pub fn device_zone(name: Option<&str>) -> Zone {
    clock_of(name).0
}

#[cfg(test)]
#[path = "expansion_tests.rs"]
mod tests;
