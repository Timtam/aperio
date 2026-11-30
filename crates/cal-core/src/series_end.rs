//! The day a cut series ends on, for a provider that ends a series on a date
//! (decision 235).
//!
//! "This and all following" shortens the old series with an `UNTIL` one
//! second before the occurrence it is cut at, an instant. A provider that
//! stores a series' end as a date counts that whole date, on the clock the
//! series repeats on: Exchange does (live test 8a, step 8; live round 10a, M1
//! with a series at 00:30 Berlin, M2 at 20:00 New York). Written as the
//! `UNTIL`'s UTC date, the end kept the cut's own day, so it stood in the old
//! series and in the new one (a delete from one occurrence on kept it in the
//! only one, M5). Only east of UTC, for a time of day up to and including
//! the zone's distance from UTC (in Berlin up to 01:00, in summer 02:00; M1),
//! was the UTC date the day before already; west of UTC, for a time of day
//! after 24:00 less the zone's distance from UTC (in New York after 19:00, in
//! summer after 20:00; M2), it was the day after the cut's day, and two days
//! stood twice — at 19:00 itself only the cut's day. The bounds sit a second
//! off those of a read-back end (`…T235959Z`), because a cut's `UNTIL` is one
//! second before the occurrence.
//!
//! Every occurrence of such a series stands at the same wall time on its
//! clock. So the end is the day of the `UNTIL` on that clock where that day's
//! occurrence starts at or before it, and the day before where it starts
//! after: no expansion of the rule, whatever its pattern. A weekly Monday
//! series cut on a Monday ends on the Sunday before, which keeps the same
//! occurrences (round 10a, M3: Exchange keeps such a date).
//!
//! The clock comes from the caller as two functions, so this crate names no
//! zone and no provider: the adapter knows its stored zones, custom ones
//! included.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::rrule_parts::{is_utc_date_time, parse_freq, parse_parts, part, Freq, Part};

/// The `UNTIL` of `rrule` as an instant, where it is a UTC date-time
/// (`YYYYMMDDTHHMMSSZ`), the form a cut of a timed series writes. A date (an
/// all-day series, whose cut already names the day before) or a floating
/// time is no instant, and gives `None`, as does a rule without an `UNTIL`.
pub fn utc_until(rrule: &str) -> Option<DateTime<Utc>> {
    let (_, parts) = parse_parts(rrule).ok()?;
    let value = part(&parts, "UNTIL")?;
    if !is_utc_date_time(value) {
        return None;
    }
    NaiveDateTime::parse_from_str(&value.to_ascii_uppercase(), "%Y%m%dT%H%M%SZ")
        .ok()
        .map(|naive| Utc.from_utc_datetime(&naive))
}

/// The last day whose occurrence starts at or before `until`, for a series
/// whose occurrences stand at `time` on its clock: the date the series ends
/// on so that it keeps exactly those occurrences.
///
/// `wall` reads an instant on the series' clock; `instant_of` places a wall
/// time on it, where the clock skips one as the series' occurrence is placed
/// there (pushed past the gap). `None` where either cannot say.
pub fn last_day_through(
    until: DateTime<Utc>,
    time: NaiveTime,
    wall: impl Fn(DateTime<Utc>) -> Option<NaiveDateTime>,
    instant_of: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
) -> Option<NaiveDate> {
    let day = wall(until)?.date();
    let occurrence = instant_of(day.and_time(time))?;
    if occurrence <= until {
        Some(day)
    } else {
        day.pred_opt()
    }
}

/// How a series' `UNTIL` reads (DESIGN-series-time-zone.md, decisions 101b
/// and 105a to 116a).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum EndReading {
    /// Through that date: every occurrence that starts on its day on the
    /// series' clock, or earlier. A date, a series of days' end of day, and
    /// `…T235959Z` on a zone's clock where no cut wrote it (101b, 105a).
    ThroughDay,
    /// An instant: any other UTC date-time, a cut's bound, every UTC end on
    /// UTC's clock, and any end of a rule that repeats by the hour or faster
    /// (109a).
    Instant,
    /// A wall time on the series' clock: a date-time without `Z` (115a), or
    /// the digits of a date-time on a series of days (decision 201).
    Wall,
}

/// What a series' `UNTIL` means on the clock the series repeats on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SeriesEnd {
    pub reading: EndReading,
    /// The bound as a wall time on the clock, `YYYY-MM-DDTHH:MM:SS`: the views
    /// iterate a rule in wall time against it.
    pub wall: String,
    /// The last instant whose wall time on the clock is the bound or earlier:
    /// the bound itself for an instant, its later reading where the clock
    /// shows it twice, the second before a change that skips it. `None` only
    /// where the clock has no such instant.
    pub at: Option<String>,
    /// The last day the end reaches on the clock (108b): the bound's day, or
    /// the day before where that day's first occurrence starts after the
    /// bound, read where the occurrence stands (past a gap that skips its
    /// time, at the earlier reading in a fold). For a rule that repeats by
    /// the hour or faster, the bound's day.
    pub end_day: String,
    /// Whether the end reads as an instant only through the 105a guard: the
    /// series repeats on a zone's clock ([`crate::ExpansionClock::Zone`]),
    /// its `UNTIL` spells the end of a UTC day (`…T235959Z`), the rule
    /// repeats by the day or slower, and the second after the `UNTIL`, read
    /// on the clock, is one of the rule's times of day. Without the guard
    /// that text would read through its own date. `false` everywhere else.
    ///
    /// Such an end is settled on its own calendar's facts before it is
    /// counted, moved or carried (DESIGN-series-time-zone.md, 140a): where
    /// the calendar stores a series' end as a date (manifest
    /// `recurrence.ends_by_date`), through its own date; elsewhere as the
    /// 106a cut ([`crate::cut_before`]), which keeps 105a's reading.
    pub guarded: bool,
}

/// The `UNTIL` value a rule names. A rule with a `COUNT` as well is read too:
/// RFC 5545 forbids the pair, but providers write it, and both expanders
/// stop at whichever comes first.
fn until_value(parts: &[Part]) -> Option<&str> {
    part(parts, "UNTIL")
}

/// The numbers of a `BYHOUR`, `BYMINUTE` or `BYSECOND` part; the start's own
/// where the rule names none. `None` for a part that cannot be read.
fn rule_numbers(parts: &[Part], key: &str, own: u32, max: u32) -> Option<Vec<u32>> {
    match part(parts, key) {
        None => Some(vec![own]),
        Some(value) => value
            .split(',')
            .map(|n| n.trim().parse::<u32>().ok().filter(|n| *n <= max))
            .collect(),
    }
}

/// The times of day a rule's occurrences start at on its clock: its
/// `BYHOUR` × `BYMINUTE` × `BYSECOND`, each part it leaves out taken from the
/// start. `None` for a part that cannot be read.
pub(crate) fn rule_times(parts: &[Part], start: NaiveTime) -> Option<Vec<NaiveTime>> {
    let hours = rule_numbers(parts, "BYHOUR", start.hour(), 23)?;
    let minutes = rule_numbers(parts, "BYMINUTE", start.minute(), 59)?;
    let seconds = rule_numbers(parts, "BYSECOND", start.second(), 59)?;
    let mut times = Vec::new();
    for h in &hours {
        for m in &minutes {
            for s in &seconds {
                times.push(NaiveTime::from_hms_opt(*h, *m, *s)?);
            }
        }
    }
    Some(times)
}

/// Whether an `UNTIL` value spells the end of a UTC day, `…T235959Z`, in any
/// case: the bound the repeat field has always written.
fn spells_end_of_utc_day(value: &str) -> bool {
    is_utc_date_time(value) && &value[9..15] == "235959"
}

/// How `rrule`'s `UNTIL` reads for a series whose occurrences start at
/// `start` on `clock` (its wall time there), or `None` for a rule without an
/// `UNTIL` and for one that cannot be read.
///
/// - On a series of days ([`ExpansionClock::DeviceDays`](crate::series_clock::ExpansionClock::DeviceDays)) the digits as
///   written (decision 201): a date, or a date-time at 23:59:59, is through
///   that day; another date-time is that wall time.
/// - On UTC a UTC date-time is an instant; there it means the same as
///   through the day.
/// - On a zone's clock `…T235959Z` is through that date (101b), unless a cut
///   wrote it (105a): the second after it, read on the clock, is one of the
///   rule's times of day, as it always is one second before the occurrence a
///   cut ends before. A rule that repeats by the hour or faster keeps every
///   end an instant (109a).
/// - A date is through that day, a date-time without `Z` is that wall time on
///   the clock (115a), on every clock.
///
/// The clock comes as functions, as for [`last_day_through`]: `wall` reads
/// an instant on it, `last_at_or_before` gives the last instant whose wall
/// time is the given one or earlier, and `occurrence_at` places an
/// occurrence's wall time as the expanders do (past a gap that skips it, at
/// the earlier reading in a fold).
pub fn read_series_end(
    rrule: &str,
    start: NaiveTime,
    clock: crate::ExpansionClock,
    wall: impl Fn(DateTime<Utc>) -> NaiveDateTime,
    last_at_or_before: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
    occurrence_at: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
) -> Option<SeriesEnd> {
    use crate::ExpansionClock;

    let (_, parts) = parse_parts(rrule).ok()?;
    let value = until_value(&parts)?;
    let sub_daily = matches!(
        part(&parts, "FREQ").and_then(parse_freq),
        Some(Freq::Hourly | Freq::Minutely | Freq::Secondly)
    );
    let times = rule_times(&parts, start)?;
    let first_time = times.iter().min().copied()?;

    let upper = value.to_ascii_uppercase();
    let date = NaiveDate::parse_from_str(&upper, "%Y%m%d").ok();
    let floating = NaiveDateTime::parse_from_str(&upper, "%Y%m%dT%H%M%S").ok();
    let utc = if is_utc_date_time(value) {
        NaiveDateTime::parse_from_str(&upper, "%Y%m%dT%H%M%SZ")
            .ok()
            .map(|naive| Utc.from_utc_datetime(&naive))
    } else {
        None
    };
    let end_of = |day: NaiveDate| day.and_hms_opt(23, 59, 59);

    // The 105a guard looks at the second after the `UNTIL` only for this
    // text on a zone's clock, for a rule that repeats by the day or slower.
    let guard_applies =
        matches!(clock, ExpansionClock::Zone) && spells_end_of_utc_day(value) && !sub_daily;
    let (reading, bound, instant, guarded) = if let Some(day) = date {
        (EndReading::ThroughDay, end_of(day)?, None, false)
    } else if let Some(floating) = floating {
        (EndReading::Wall, floating, None, false)
    } else {
        let at = utc?;
        let digits = at.naive_utc();
        match clock {
            ExpansionClock::DeviceDays if spells_end_of_utc_day(value) => {
                (EndReading::ThroughDay, digits, None, false)
            }
            ExpansionClock::DeviceDays => (EndReading::Wall, digits, None, false),
            ExpansionClock::Zone if guard_applies => {
                if times.contains(&wall(at + Duration::seconds(1)).time()) {
                    (EndReading::Instant, wall(at), Some(at), true)
                } else {
                    (EndReading::ThroughDay, end_of(digits.date())?, None, false)
                }
            }
            _ => (EndReading::Instant, wall(at), Some(at), false),
        }
    };

    let at = instant.or_else(|| last_at_or_before(bound));
    let day = bound.date();
    // The bound's day counts where its first occurrence starts at or before
    // the bound, compared where that occurrence stands: a cut at an occurrence
    // the spring change pushes past its gap ends one second before it, a wall
    // time later than the nominal one, and the cut's day is not reached. A
    // rule that repeats by the hour or faster has occurrences all day, so its
    // bound's day is reached; how early its first one falls would need the
    // rule expanded, which this rule never does.
    let reached = sub_daily
        || match (at, occurrence_at(day.and_time(first_time))) {
            (Some(at), Some(first)) => first <= at,
            _ => day.and_time(first_time) <= bound,
        };
    let end_day = if reached { day } else { day.pred_opt()? };
    Some(SeriesEnd {
        reading,
        wall: bound.format("%Y-%m-%dT%H:%M:%S").to_string(),
        at: at.map(|at| at.format("%Y-%m-%dT%H:%M:%SZ").to_string()),
        end_day: end_day.format("%Y-%m-%d").to_string(),
        guarded,
    })
}

/// The date a calendar that stores a series' end as a date (manifest
/// `recurrence.ends_by_date`) writes for a series that repeats once a day at
/// `time` on its clock: every occurrence stands at that wall time, so the
/// end needs no expansion of the rule. Not for a rule with several times a
/// day.
///
/// It equals [`read_series_end`]'s `end_day` with one exception: an `UNTIL`
/// that spells the end of a UTC day (`…T235959Z`) and was not flagged as a
/// cut counts as its own date, even where the 105a guard reads it as an
/// instant (its `guarded`). Such a calendar stores a date, and the text is
/// the one the repeat field has always written for one. Only a flagged cut
/// (`cut`, "this and all following") is counted as the instant it is.
///
/// - A date gives that date.
/// - A date-time without `Z` (115a) gives its date where that day's
///   occurrence starts at or before it in wall time, else the day before.
///   A gap is not modelled.
/// - `…T235959Z`, unflagged, gives its digits' date.
/// - Any other UTC date-time gives [`last_day_through`]: the day of the
///   `UNTIL` on the clock where that day's occurrence starts at or before
///   it, else the day before.
///
/// `None` for a rule without an `UNTIL`, one that cannot be read, and where
/// the clock cannot say.
pub fn written_end_day(
    rrule: &str,
    time: NaiveTime,
    cut: bool,
    wall: impl Fn(DateTime<Utc>) -> Option<NaiveDateTime>,
    instant_of: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
) -> Option<NaiveDate> {
    let (_, parts) = parse_parts(rrule).ok()?;
    let value = part(&parts, "UNTIL")?;
    let upper = value.to_ascii_uppercase();
    if let Ok(date) = NaiveDate::parse_from_str(&upper, "%Y%m%d") {
        return Some(date);
    }
    if let Ok(floating) = NaiveDateTime::parse_from_str(&upper, "%Y%m%dT%H%M%S") {
        let day = floating.date();
        return if day.and_time(time) <= floating {
            Some(day)
        } else {
            day.pred_opt()
        };
    }
    if !is_utc_date_time(value) {
        return None;
    }
    let at = Utc.from_utc_datetime(&NaiveDateTime::parse_from_str(&upper, "%Y%m%dT%H%M%SZ").ok()?);
    if spells_end_of_utc_day(value) && !cut {
        return Some(at.date_naive());
    }
    last_day_through(at, time, wall, instant_of)
}

/// The `UNTIL` that ends a series just before its occurrence at `next`
/// (106a): one second before it, or two where one second before would
/// spell the end of a UTC day (`…T235959Z`), a text the 105a guard would
/// have to tell from an end typed for that day. A rule that repeats by the
/// second keeps one second, as its occurrences may stand one second apart;
/// a rule that cannot be read counts as one that does not.
pub fn cut_before(next: DateTime<Utc>, rrule: &str) -> DateTime<Utc> {
    let bound = next - Duration::seconds(1);
    let secondly = parse_parts(rrule).ok().is_some_and(|(_, parts)| {
        matches!(
            part(&parts, "FREQ").and_then(parse_freq),
            Some(Freq::Secondly)
        )
    });
    if bound.time() == NaiveTime::from_hms_opt(23, 59, 59).expect("a time") && !secondly {
        bound - Duration::seconds(1)
    } else {
        bound
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().expect("an instant")
    }

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("a date")
    }

    fn hm(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).expect("a time")
    }

    /// A clock at a fixed offset from UTC, in hours.
    fn fixed(
        hours: i32,
    ) -> (
        impl Fn(DateTime<Utc>) -> Option<NaiveDateTime>,
        impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
    ) {
        let offset = FixedOffset::east_opt(hours * 3600).expect("an offset");
        (
            move |when: DateTime<Utc>| Some(when.with_timezone(&offset).naive_local()),
            move |local: NaiveDateTime| {
                offset
                    .from_local_datetime(&local)
                    .single()
                    .map(|t| t.with_timezone(&Utc))
            },
        )
    }

    fn end(until: &str, time: NaiveTime, hours: i32) -> Option<NaiveDate> {
        let (wall, instant_of) = fixed(hours);
        last_day_through(at(until), time, wall, instant_of)
    }

    #[test]
    fn a_cut_ends_on_the_day_before_the_cut_on_the_series_clock() {
        // Daily 08:00 Berlin, cut on Thu 5.11. (round 10a, M5).
        assert_eq!(
            end("2026-11-05T06:59:59Z", hm(8, 0), 1),
            Some(day(2026, 11, 4))
        );
        // The 8a shape: 10:00 Berlin, cut on Wed 4.11.
        assert_eq!(
            end("2026-11-04T08:59:59Z", hm(10, 0), 1),
            Some(day(2026, 11, 3))
        );
        // 23:30 Berlin, cut on Wed 4.11.: the UNTIL is the 4.11. on the clock
        // as in UTC, and that day's occurrence starts after it, so the day
        // before; the UTC date kept the 4.11.
        assert_eq!(
            end("2026-11-04T22:29:59Z", hm(23, 30), 1),
            Some(day(2026, 11, 3))
        );
    }

    #[test]
    fn east_of_utc_up_to_its_distance_from_utc_the_utc_date_was_already_the_day_before() {
        // Daily 00:30 Berlin, cut on Wed 4.11. (round 10a, M1): 3.11. either way.
        assert_eq!(
            end("2026-11-03T23:29:59Z", hm(0, 30), 1),
            Some(day(2026, 11, 3))
        );
    }

    #[test]
    fn up_to_the_zones_distance_from_utc_the_day_before_is_kept() {
        // Daily 01:00 Berlin: the occurrence is 00:00Z, the UNTIL the day
        // before in UTC too.
        assert_eq!(
            end("2026-11-03T23:59:59Z", hm(1, 0), 1),
            Some(day(2026, 11, 3))
        );
        // Daily 19:00 New York: the UNTIL is 23:59:59Z of the cut's day, the
        // very text of an end typed for that day; still the day before.
        assert_eq!(
            end("2026-11-04T23:59:59Z", hm(19, 0), -5),
            Some(day(2026, 11, 3))
        );
    }

    #[test]
    fn west_of_utc_after_24_less_its_distance_the_utc_date_was_the_day_after() {
        // Daily 20:00 New York (UTC-5), cut on Wed 4.11. (round 10a, M2): the
        // UTC date 5.11. kept the 4.11. and the 5.11. both.
        assert_eq!(
            end("2026-11-05T00:59:59Z", hm(20, 0), -5),
            Some(day(2026, 11, 3))
        );
    }

    #[test]
    fn a_weekly_cut_on_a_monday_ends_on_the_sunday_before() {
        // Mondays 08:00 Berlin, cut on Mon 16.11.: the same occurrences as an
        // end on 9.11. (round 10a, M3: Exchange keeps the Sunday).
        assert_eq!(
            end("2026-11-16T06:59:59Z", hm(8, 0), 1),
            Some(day(2026, 11, 15))
        );
    }

    #[test]
    fn an_until_on_an_occurrence_keeps_its_day() {
        // UNTIL is inclusive: an occurrence exactly at it stays.
        assert_eq!(
            end("2026-11-05T07:00:00Z", hm(8, 0), 1),
            Some(day(2026, 11, 5))
        );
        // On the series' clock, not on UTC's: 20:00 New York on 4.11. is the
        // 5.11. in UTC, and the day kept is the 4.11.
        assert_eq!(
            end("2026-11-05T01:00:00Z", hm(20, 0), -5),
            Some(day(2026, 11, 4))
        );
    }

    #[test]
    fn a_skipped_wall_time_is_read_where_the_occurrence_stands() {
        // Daily 02:30 Berlin; on 29.3.2026 the clock skips 02:00-03:00 and the
        // occurrence stands at 03:30 CEST (01:30Z). Cut there: one second
        // before it, the day before.
        let wall = |when: DateTime<Utc>| {
            let hours = if when >= at("2026-03-29T01:00:00Z") {
                2
            } else {
                1
            };
            Some((when + Duration::hours(hours)).naive_utc())
        };
        let instant_of = |local: NaiveDateTime| {
            let gap_from = day(2026, 3, 29).and_time(hm(2, 0));
            let gap_to = day(2026, 3, 29).and_time(hm(3, 0));
            if local >= gap_from && local < gap_to {
                // Pushed past the gap, as the series' occurrence is.
                return Some(Utc.from_utc_datetime(&(local - Duration::hours(1))));
            }
            let hours = if local >= gap_to { 2 } else { 1 };
            Some(Utc.from_utc_datetime(&(local - Duration::hours(hours))))
        };
        assert_eq!(
            last_day_through(at("2026-03-29T01:29:59Z"), hm(2, 30), wall, instant_of),
            Some(day(2026, 3, 28))
        );
    }

    #[test]
    fn a_clock_that_cannot_say_gives_no_day() {
        let none_wall = |_: DateTime<Utc>| None;
        let (_, instant_of) = fixed(1);
        assert_eq!(
            last_day_through(at("2026-11-05T06:59:59Z"), hm(8, 0), none_wall, instant_of),
            None
        );
        let (wall, _) = fixed(1);
        let none_instant = |_: NaiveDateTime| None;
        assert_eq!(
            last_day_through(at("2026-11-05T06:59:59Z"), hm(8, 0), wall, none_instant),
            None
        );
    }

    #[test]
    fn only_a_utc_date_time_until_is_an_instant() {
        assert_eq!(
            utc_until("FREQ=DAILY;UNTIL=20261105T065959Z"),
            Some(at("2026-11-05T06:59:59Z"))
        );
        assert_eq!(
            utc_until("RRULE:FREQ=WEEKLY;BYDAY=MO;until=20261116t065959z"),
            Some(at("2026-11-16T06:59:59Z"))
        );
        // An all-day cut's date, a floating time, no end at all.
        assert_eq!(utc_until("FREQ=DAILY;UNTIL=20261104"), None);
        assert_eq!(utc_until("FREQ=DAILY;UNTIL=20261105T065959"), None);
        assert_eq!(utc_until("FREQ=DAILY;COUNT=6"), None);
        assert_eq!(utc_until("FREQ=DAILY"), None);
    }

    fn written(rule: &str, time: NaiveTime, cut: bool, hours: i32) -> Option<NaiveDate> {
        let (wall, instant_of) = fixed(hours);
        written_end_day(rule, time, cut, wall, instant_of)
    }

    #[test]
    fn written_end_day_reads_each_spelling() {
        // Daily 19:00 New York in winter: an unflagged end of a UTC day is
        // its own date; flagged, the cut it is.
        let rule = "FREQ=DAILY;UNTIL=20261110T235959Z";
        assert_eq!(written(rule, hm(19, 0), false, -5), Some(day(2026, 11, 10)));
        assert_eq!(written(rule, hm(19, 0), true, -5), Some(day(2026, 11, 9)));
        // The end of the 10th on New York's clock, either way.
        for cut in [false, true] {
            assert_eq!(
                written("FREQ=DAILY;UNTIL=20261111T045959Z", hm(19, 0), cut, -5),
                Some(day(2026, 11, 10))
            );
            // The 106a cut before the 7th's occurrence ends on the 6th.
            assert_eq!(
                written("FREQ=DAILY;UNTIL=20261107T235958Z", hm(19, 0), cut, -5),
                Some(day(2026, 11, 6))
            );
        }
        // Daily 20:00 New York in summer: the end of the 27th on its clock.
        assert_eq!(
            written("FREQ=DAILY;UNTIL=20261028T035959Z", hm(20, 0), false, -4),
            Some(day(2026, 10, 27))
        );
        // Daily 01:00 Berlin: the end of a UTC day is 00:59:59 on the next
        // day, before that day's occurrence; the 10th either way.
        for cut in [false, true] {
            assert_eq!(
                written("FREQ=DAILY;UNTIL=20261110T235959Z", hm(1, 0), cut, 1),
                Some(day(2026, 11, 10))
            );
        }
        // Daily 00:30 Berlin: an UTC instant on the 9th is the 10th's
        // occurrence; a date is that date.
        assert_eq!(
            written("FREQ=DAILY;UNTIL=20261109T233000Z", hm(0, 30), false, 1),
            Some(day(2026, 11, 10))
        );
        assert_eq!(
            written("FREQ=DAILY;UNTIL=20261110", hm(0, 30), false, 1),
            Some(day(2026, 11, 10))
        );
        // A floating time (115a), compared in wall time.
        assert_eq!(
            written("FREQ=DAILY;UNTIL=20261110T190000", hm(19, 0), false, -5),
            Some(day(2026, 11, 10))
        );
        assert_eq!(
            written("FREQ=DAILY;UNTIL=20261110T185959", hm(19, 0), false, -5),
            Some(day(2026, 11, 9))
        );
    }

    #[test]
    fn written_end_day_gives_no_day_where_it_cannot_say() {
        let none_wall = |_: DateTime<Utc>| None;
        let (_, instant_of) = fixed(-5);
        assert_eq!(
            written_end_day(
                "FREQ=DAILY;UNTIL=20261111T045959Z",
                hm(19, 0),
                false,
                none_wall,
                instant_of
            ),
            None
        );
        assert_eq!(written("FREQ=DAILY", hm(19, 0), false, -5), None);
        assert_eq!(written("FREQ=DAILY;COUNT=5", hm(19, 0), false, -5), None);
    }

    #[test]
    fn cut_before_never_spells_the_end_of_a_utc_day() {
        assert_eq!(
            cut_before(at("2026-11-08T00:00:00Z"), "FREQ=DAILY"),
            at("2026-11-07T23:59:58Z")
        );
        assert_eq!(
            cut_before(at("2026-11-05T07:00:00Z"), "FREQ=DAILY"),
            at("2026-11-05T06:59:59Z")
        );
        // By the second, one second before is the only bound that keeps the
        // occurrence before it.
        assert_eq!(
            cut_before(at("2026-11-08T00:00:00Z"), "FREQ=SECONDLY"),
            at("2026-11-07T23:59:59Z")
        );
        assert_eq!(
            cut_before(at("2026-11-08T00:00:00Z"), "garbage"),
            at("2026-11-07T23:59:58Z")
        );
    }
}
