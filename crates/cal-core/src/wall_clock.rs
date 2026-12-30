//! How a series ends on the clock it repeats on (DESIGN-series-time-zone.md, stage 8,
//! decision 100a): the zone its stored name names, or UTC (decisions 13b, 14a, 26a;
//! [`crate::series_clock_zone`]).
//!
//! - A stored `UNTIL` reads on that clock ([`crate::read_series_end`]): through a date, an
//!   instant, or a wall time (decisions 101b and 105a to 116a).
//! - "Through day D" is spelled so that no reader needs the 105a guard ([`until_through`]):
//!   `DT235959Z` where that reads through D on the series' clock, else D's last instant there.
//! - "Just before an occurrence" is spelled one second before it, or two where one would
//!   spell the end of a UTC day ([`crate::cut_before`], 106a).
//!
//! Pinned by `tests/fixtures/wallClock.json`, computed from tzdata's rules by hand and
//! checked against Node's ICU data.

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};

use cal_zone::{Reading, WallPolicy, Zone};

use crate::SeriesEnd;

/// The clock a series' fields stand on: the zone its stored name names, by
/// the core's one rule, or UTC.
pub(crate) fn clock_of(tzid: Option<&str>) -> (Zone, Option<&'static str>) {
    match crate::named_clock(tzid) {
        Some(name) => match Zone::named(name) {
            Some(zone) => (zone, Some(name)),
            None => (Zone::UTC, None),
        },
        None => (Zone::UTC, None),
    }
}

pub(crate) fn parse_time(text: &str) -> Option<NaiveTime> {
    let bytes = text.as_bytes();
    let shape = bytes.len() == 5
        && bytes[2] == b':'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 2 || b.is_ascii_digit());
    if !shape {
        return None;
    }
    NaiveTime::parse_from_str(text, "%H:%M").ok()
}

/// How `rrule`'s stored `UNTIL` reads for a series starting at `start`, on
/// the clock [`crate::expansion_clock`] gives it: its zone, UTC, or for a
/// series of days the zone `device_zone` names (UTC where it names none
/// tzdata knows). The rule is [`crate::read_series_end`]'s; this gives it
/// the clock.
pub fn series_end_on_clock(
    rrule: &str,
    start: DateTime<Utc>,
    all_day: bool,
    tzid: Option<&str>,
    device_zone: Option<&str>,
) -> Option<SeriesEnd> {
    let expansion = crate::expansion_clock(all_day, tzid);
    let (zone, _) = match expansion {
        crate::ExpansionClock::DeviceDays => clock_of(device_zone),
        crate::ExpansionClock::Zone => clock_of(tzid),
        crate::ExpansionClock::Utc => (Zone::UTC, None),
    };
    crate::read_series_end(
        rrule,
        zone.wall(start).time(),
        expansion,
        |at| zone.wall(at),
        |wall| last_at_or_before(zone, wall),
        |wall| zone.to_utc(wall, WallPolicy::Rfc5545),
    )
}

/// The `UNTIL` that reads "through `day`" on the clock the series repeats on
/// and needs no guard: `DT235959Z` where that reads through `day` as the
/// rule and start stand (an all-day series, a series on UTC, and on a zone's
/// clock wherever the 105a guard does not turn it into a cut), else the last
/// instant of `day` on the series' zone. That is the later reading where the
/// clock shows 23:59:59 twice and the second before a change that skips the
/// day's end. Where that change also pushes `day`'s last occurrence past the
/// day's end (Nuuk, whose spring change skips 23:00-24:00, for a series at
/// 23:00 or later), the second before the change comes before that
/// occurrence, so the `UNTIL` is the instant the occurrence stands at
/// instead: the first instant that reads through `day`. A day the clock
/// skips whole falls back to `DT235959Z`.
///
/// That holds for a rule with one time a day, the only rules Aperio writes
/// for Exchange and Microsoft 365. A rule with several times a day
/// (`BYHOUR=10,23`) whose earlier time on `day` already reads through `day`
/// takes the marker or the last instant before the change and is not
/// carried on to the pushed occurrence: the day's 23:xx occurrence is lost.
/// A known limit, reachable only from a CalDAV or file rule with several
/// times a day in such a zone, ending on the day of its spring change.
///
/// So no `UNTIL` Aperio writes for a typed or carried day needs the guard to
/// be read right: the views, the repeat sentence and a calendar that stores
/// a date (`recurrence.ends_by_date`) all count it through `day`.
pub fn until_through(
    day: NaiveDate,
    rrule: &str,
    start: DateTime<Utc>,
    all_day: bool,
    tzid: Option<&str>,
) -> DateTime<Utc> {
    let last = day.and_hms_opt(23, 59, 59).expect("23:59:59 is a time");
    let marker = Utc.from_utc_datetime(&last);
    if !matches!(
        crate::expansion_clock(all_day, tzid),
        crate::ExpansionClock::Zone
    ) {
        return marker;
    }
    let marker_text = crate::rule_until_text(marker);
    let has_until = crate::rrule_parts::parse_parts(rrule)
        .ok()
        .is_some_and(|(_, parts)| crate::rrule_parts::part(&parts, "UNTIL").is_some());
    let probe = |text: &str| {
        if has_until {
            crate::with_until(rrule, text)
        } else {
            format!("{};UNTIL={text}", rrule.trim().trim_end_matches(';'))
        }
    };
    let day_text = day.format("%Y-%m-%d").to_string();
    let reads = |text: &str, reading: crate::EndReading| {
        series_end_on_clock(&probe(text), start, false, tzid, None)
            .is_some_and(|end| end.reading == reading && end.end_day == day_text)
    };
    if reads(&marker_text, crate::EndReading::ThroughDay) {
        return marker;
    }
    let (zone, _) = clock_of(tzid);
    let last_instant = last_at_or_before(zone, last).filter(|at| zone.wall(*at).date() == day);
    let reads_at =
        |at: DateTime<Utc>| reads(&crate::rule_until_text(at), crate::EndReading::Instant);
    if let Some(at) = last_instant.filter(|at| reads_at(*at)) {
        return at;
    }
    let pushed = last_start_on(day, rrule, start, zone)
        .filter(|at| last_instant.is_some_and(|last| *at > last) && reads_at(*at));
    pushed.or(last_instant).unwrap_or(marker)
}

/// The instant a rule gives its last occurrence of `day`. A change that skips the day's
/// end pushes one set after the change past the day's last instant.
fn last_start_on(
    day: NaiveDate,
    rrule: &str,
    start: DateTime<Utc>,
    zone: Zone,
) -> Option<DateTime<Utc>> {
    let (_, parts) = crate::rrule_parts::parse_parts(rrule).ok()?;
    let times = crate::series_end::rule_times(&parts, zone.wall(start).time())?;
    let times = times.into_iter();
    times
        .filter_map(|time| zone.to_utc(day.and_time(time), WallPolicy::Rfc5545))
        .max()
}

/// The `UNTIL` that cuts a timed series after `day`, on the clock it repeats on. A cut is
/// read as the instant it says ([`crate::written_end_day`]), so it never is the end of a
/// UTC day that [`until_through`] gives ([`crate::cut_before`]).
pub(crate) fn cut_through(
    day: NaiveDate,
    rrule: &str,
    start: DateTime<Utc>,
    tzid: Option<&str>,
) -> Option<DateTime<Utc>> {
    let (zone, _) = clock_of(tzid);
    let last = last_at_or_before(zone, day.and_hms_opt(23, 59, 59)?)?;
    let pushed = last_start_on(day, rrule, start, zone).filter(|at| *at > last);
    let after = pushed.unwrap_or(last) + chrono::Duration::seconds(1);
    Some(crate::cut_before(after, rrule))
}

/// The last instant a series' stored `UNTIL` lets an occurrence start at,
/// read on the clock the series repeats on ([`crate::read_series_end`]'s
/// `at`, decision 101b): where an adapter drops a cut series' overrides
/// after (116a). `None` without an `UNTIL`, or for one that cannot be read.
pub fn series_end_instant(
    rrule: &str,
    start: DateTime<Utc>,
    all_day: bool,
    tzid: Option<&str>,
) -> Option<DateTime<Utc>> {
    let at = series_end_on_clock(rrule, start, all_day, tzid, None)?.at?;
    DateTime::parse_from_rfc3339(&at)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

/// The last instant whose wall time on `zone` is `wall` or earlier: `wall`
/// itself, at its later reading where the clock shows it twice, or the
/// second before a change that skips it.
pub(crate) fn last_at_or_before(zone: Zone, wall: NaiveDateTime) -> Option<DateTime<Utc>> {
    let on = |offset: chrono::FixedOffset| {
        DateTime::<Utc>::from_naive_utc_and_offset(
            wall - chrono::Duration::seconds(i64::from(offset.local_minus_utc())),
            Utc,
        )
    };
    match zone.reading(wall) {
        Reading::Single(offset) => Some(on(offset)),
        Reading::Fold { later, .. } => Some(on(later)),
        Reading::Gap { before, after } => last_second_before_gap(zone, wall, before, after),
    }
}

/// The last instant before the change that skips `wall`: the second before
/// the first instant on the `after` offset. `wall` read on `after` lies
/// before the change and read on `before` at or after it, so the change is
/// found between the two, to the second.
fn last_second_before_gap(
    zone: Zone,
    wall: NaiveDateTime,
    before: chrono::FixedOffset,
    after: chrono::FixedOffset,
) -> Option<DateTime<Utc>> {
    let on = |offset: chrono::FixedOffset| {
        DateTime::<Utc>::from_naive_utc_and_offset(
            wall - chrono::Duration::seconds(i64::from(offset.local_minus_utc())),
            Utc,
        )
    };
    // `lo` still reads `before`, `hi` no longer does.
    let (mut lo, mut hi) = (on(after), on(before));
    if zone.offset_at(lo) != before || zone.offset_at(hi) == before {
        return None;
    }
    while hi - lo > chrono::Duration::seconds(1) {
        let mid = lo + (hi - lo) / 2;
        if zone.offset_at(mid) == before {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

#[cfg(test)]
mod contract {
    //! The table.

    use super::*;
    use serde_json::Value;

    fn fixture() -> Value {
        let text = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/wallClock.json"
        ));
        serde_json::from_str(text).expect("the fixture parses")
    }

    #[test]
    fn every_row_gives_its_answer() {
        let doc = fixture();
        let rows = doc["rows"].as_array().expect("rows");
        // Anti-silence: the rows the rule turns on, by name.
        for needed in [
            "end-berlin-0030-summer-marker-through-day",
            "end-new-york-1900-winter-cut-stays-an-instant",
            "end-all-day-marker-by-its-digits",
            "until-through-new-york-1900-winter-blind-spot",
            "until-through-berlin-0100-winter-east-blind-spot",
            "until-through-apia-skipped-day-falls-back",
            "until-through-nuuk-2300-spring-change-pushes-the-last-occurrence",
        ] {
            assert!(
                rows.iter().any(|r| r["name"] == needed),
                "the fixture lost {needed}"
            );
        }
        for row in rows {
            let question = &row["question"];
            let text = |key: &str| question[key].as_str();
            let rrule = text("rrule").expect("a rule");
            let start = text("start").expect("a start").parse().expect("an instant");
            let all_day = question["allDay"] == true;
            let answer = match text("date") {
                Some(day) => {
                    let day = day.parse().expect("a day");
                    serde_json::to_value(until_through(day, rrule, start, all_day, text("tzid")))
                }
                None => {
                    let device = text("deviceZone");
                    let end = series_end_on_clock(rrule, start, all_day, text("tzid"), device);
                    serde_json::to_value(end)
                }
            };
            let answer = answer.expect("JSON");
            assert_eq!(answer, row["expect"], "{}", row["name"]);
        }
    }

    /// Where an adapter drops a cut series' overrides after (116a): the end's
    /// own instant on the series' clock, not the UTC reading of its digits.
    #[test]
    fn the_end_instant_reads_on_the_series_clock() {
        let at = |s: &str| s.parse::<DateTime<Utc>>().expect("an instant");
        // Daily 20:00 New York through 5 November: its last evening is
        // 6 November 01:00 UTC, and the end reaches 04:59:59 UTC.
        assert_eq!(
            series_end_instant(
                "FREQ=DAILY;UNTIL=20261105T235959Z",
                at("2026-11-02T01:00:00Z"),
                false,
                Some("America/New_York"),
            ),
            Some(at("2026-11-06T04:59:59Z"))
        );
        // A cut stays the instant it is.
        assert_eq!(
            series_end_instant(
                "FREQ=DAILY;UNTIL=20261110T075959Z",
                at("2026-11-02T08:00:00Z"),
                false,
                Some("Europe/Berlin"),
            ),
            Some(at("2026-11-10T07:59:59Z"))
        );
        assert_eq!(
            series_end_instant("FREQ=DAILY", at("2026-11-02T08:00:00Z"), false, None),
            None
        );
    }

    /// A calendar that stores a series' end as a date writes the day the
    /// views read (`written_end_day`), on every one-time-a-day row of the
    /// table; a guarded row is the documented exception, where it
    /// writes the `UNTIL`'s own date (140a, D1).
    #[test]
    fn written_end_day_agrees_with_the_views_on_every_one_time_a_day_row() {
        use crate::rrule_parts::{parse_freq, parse_parts, part, Freq};

        let doc = fixture();
        let rows = doc["rows"].as_array().expect("rows");
        let mut agreed: Vec<String> = Vec::new();
        let mut own_date: Vec<String> = Vec::new();
        for row in rows {
            let question = &row["question"];
            let end = &row["expect"];
            if row["asks"] != "seriesEnd" || question["allDay"] != false || end.is_null() {
                continue;
            }
            let name = row["name"].as_str().expect("a name");
            // A day the clock skips whole (Samoa, 30 December 2011): the
            // views count back to the day before, which has the same
            // occurrences; a calendar that stores the date keeps the date.
            if name == "end-apia-skipped-day" {
                continue;
            }
            let rrule = question["rrule"].as_str().expect("a rule");
            let Ok((_, parts)) = parse_parts(rrule) else {
                continue;
            };
            let Some(until) = part(&parts, "UNTIL") else {
                continue;
            };
            let sub_daily = matches!(
                part(&parts, "FREQ").and_then(parse_freq),
                Some(Freq::Hourly | Freq::Minutely | Freq::Secondly)
            );
            let one_time = ["BYHOUR", "BYMINUTE", "BYSECOND"]
                .iter()
                .all(|key| part(&parts, key).is_none_or(|v| !v.contains(',')));
            if sub_daily || !one_time {
                continue;
            }
            let tzid = question["tzid"].as_str();
            let (zone, _) = clock_of(tzid);
            let start = question["start"]
                .as_str()
                .expect("a start")
                .parse::<DateTime<Utc>>()
                .expect("an instant");
            let written = crate::written_end_day(
                rrule,
                zone.wall(start).time(),
                false,
                |w| Some(zone.wall(w)),
                |l| zone.to_utc(l, WallPolicy::EarlierElseHourLater),
            )
            .map(|day| day.format("%Y-%m-%d").to_string());
            if end["guarded"] == true {
                let digits = NaiveDate::parse_from_str(&until[..8], "%Y%m%d")
                    .expect("the UNTIL's date")
                    .format("%Y-%m-%d")
                    .to_string();
                assert_eq!(written, Some(digits), "{name}: its own date");
                own_date.push(name.to_string());
            } else {
                assert_eq!(
                    written.as_deref(),
                    end["endDay"].as_str(),
                    "{name}: the views' day"
                );
                agreed.push(name.to_string());
            }
        }
        // Anti-silence: both kinds were seen, by name.
        assert!(
            agreed
                .iter()
                .any(|n| n == "end-new-york-2000-winter-marker-through-day"),
            "no row agreed with the views by name: {agreed:?}"
        );
        assert!(
            own_date
                .iter()
                .any(|n| n == "end-new-york-1900-winter-cut-stays-an-instant"),
            "no guarded row kept its own date by name: {own_date:?}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().expect("an instant")
    }

    fn end_of(rrule: &str, start: &str, all_day: bool, tzid: Option<&str>) -> SeriesEnd {
        series_end_on_clock(rrule, at(start), all_day, tzid, None).expect("an end")
    }

    const NEW_YORK: Option<&str> = Some("America/New_York");

    #[test]
    fn guarded_is_set_only_by_the_guard() {
        // 19:00 New York in winter: the second after the end of the UTC day
        // is the next occurrence, so the guard reads a cut.
        let start = "2026-11-03T00:00:00Z";
        let rule = "FREQ=DAILY;UNTIL=20261110T235959Z";
        let guarded = end_of(rule, start, false, NEW_YORK);
        assert!(guarded.guarded);
        assert_eq!(guarded.reading, crate::EndReading::Instant);
        // At 18:00 it is no rule time: through the day, unguarded.
        let through = end_of(rule, "2026-11-02T23:00:00Z", false, NEW_YORK);
        assert!(!through.guarded);
        assert_eq!(through.reading, crate::EndReading::ThroughDay);
        // Another instant, a rule by the hour, no zone, a series of days,
        // and a 106a cut: never the guard.
        for (rule, all_day, tzid) in [
            ("FREQ=DAILY;UNTIL=20261111T045959Z", false, NEW_YORK),
            ("FREQ=HOURLY;UNTIL=20261110T235959Z", false, NEW_YORK),
            (rule, false, None),
            (rule, true, None),
            ("FREQ=DAILY;UNTIL=20261107T235958Z", false, NEW_YORK),
        ] {
            assert!(
                !end_of(rule, start, all_day, tzid).guarded,
                "{rule} all_day={all_day} {tzid:?}"
            );
        }
    }

    /// Every day `until_through` spells is read through that day by the
    /// views without the guard, and written as that day by a calendar that
    /// stores a date: around both clock changes of six zones and UTC, at
    /// every half hour. Nuuk's spring change skips the end of a day, and
    /// pushes that day's occurrences at 23:00 and later past it.
    #[test]
    fn until_through_spells_a_day_no_reader_needs_the_guard_for() {
        let day = |y: i32, m: u32, d: u32| NaiveDate::from_ymd_opt(y, m, d).expect("a date");
        let run = |from: NaiveDate, count: i64| -> Vec<NaiveDate> {
            (0..count)
                .map(|i| from + chrono::Duration::days(i))
                .collect()
        };
        let mut zones: Vec<(Option<&str>, Vec<NaiveDate>)> = vec![
            (
                Some("America/New_York"),
                [run(day(2026, 3, 7), 3), run(day(2026, 10, 31), 3)].concat(),
            ),
            (
                Some("America/Los_Angeles"),
                [run(day(2026, 3, 7), 3), run(day(2026, 10, 31), 3)].concat(),
            ),
            (
                Some("Europe/Berlin"),
                [run(day(2026, 3, 28), 3), run(day(2026, 10, 24), 3)].concat(),
            ),
            (
                Some("Pacific/Auckland"),
                [run(day(2026, 4, 4), 3), run(day(2026, 9, 26), 3)].concat(),
            ),
            (
                Some("America/Nuuk"),
                [run(day(2026, 3, 27), 3), run(day(2026, 10, 23), 3)].concat(),
            ),
            (Some("Asia/Kolkata"), vec![day(2026, 3, 29)]),
            (None, vec![day(2026, 3, 29)]),
        ];
        for (_, days) in &mut zones {
            days.push(day(2026, 11, 10));
        }
        let mut checked = 0;
        for (tzid, days) in &zones {
            let (zone, _) = clock_of(*tzid);
            for d in days {
                for half_hours in 0..48 {
                    let time = NaiveTime::from_hms_opt(half_hours / 2, (half_hours % 2) * 30, 0)
                        .expect("a time");
                    let first = *d - chrono::Duration::days(7);
                    let wall = first.and_time(time);
                    let (Reading::Single(offset)
                    | Reading::Fold {
                        earlier: offset, ..
                    }) = zone.reading(wall)
                    else {
                        continue;
                    };
                    let past = chrono::Duration::seconds(offset.local_minus_utc().into());
                    let start = (wall - past).and_utc();
                    let text = crate::rule_until_text(until_through(
                        *d,
                        "FREQ=DAILY",
                        start,
                        false,
                        *tzid,
                    ));
                    let rule = format!("FREQ=DAILY;UNTIL={text}");
                    let read =
                        series_end_on_clock(&rule, start, false, *tzid, None).expect("an end");
                    let what = format!("{tzid:?} {d} {time}: {rule}");
                    assert_eq!(read.end_day, d.format("%Y-%m-%d").to_string(), "{what}");
                    assert!(!read.guarded, "{what}");
                    assert_eq!(
                        crate::written_end_day(
                            &rule,
                            zone.wall(start).time(),
                            false,
                            |w| Some(zone.wall(w)),
                            |l| zone.to_utc(l, WallPolicy::EarlierElseHourLater),
                        ),
                        Some(*d),
                        "{what}"
                    );
                    checked += 1;
                }
            }
        }
        // Anti-silence: 39 days at 48 times, less any start the clock skips.
        assert!(checked >= 1800, "only {checked} cases ran");
    }
}
