//! The rule a series keeps when it ends before one of its occurrences: "this and
//! all following" leaves it with what comes before.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};

use crate::rrule_parts::{parse_parts, rule_until_text};
use crate::series_end::cut_before;
use crate::step_write::all_day_deletion_day;
use crate::wall_clock::series_end_on_clock;
use crate::{Series, Zone};

/// The rule of `series` as it keeps only what comes before the occurrence at `next`,
/// without a prefix. It counts no more, as a rule holds no `COUNT` beside an `UNTIL`.
///
/// An end the rule has already stays, as it is written, where it comes sooner: a
/// series is never made longer. It is read as the views and the reminders read it
/// (101b). A series of days ends on a date, as its start is one, and strict
/// providers drop a rule whose end is written otherwise.
pub fn rule_before(series: &Series<'_>, next: DateTime<Utc>, device: Zone) -> String {
    let trimmed = series.rrule.trim();
    let body = match trimmed.get(..6) {
        Some(prefix) if prefix.eq_ignore_ascii_case("RRULE:") => &trimmed[6..],
        _ => trimmed,
    };
    let is = |part: &str, name: &str| {
        let key = part.split_once('=').map_or(part, |(key, _)| key);
        key.trim().eq_ignore_ascii_case(name)
    };
    let mut kept: Vec<String> = body
        .split(';')
        .filter(|part| !part.trim().is_empty() && !is(part, "COUNT") && !is(part, "UNTIL"))
        .map(str::to_owned)
        .collect();
    let end = own_end(body, series, device).filter(|(at, _)| *at < next - Duration::seconds(1));
    let until = match end {
        Some((_, written)) if series.all_day => written.chars().take(8).collect(),
        Some((_, written)) => written,
        None if series.all_day => last_day(next, device).format("%Y%m%d").to_string(),
        None => rule_until_text(cut_before(next, body)),
    };
    kept.push(format!("UNTIL={until}"));
    kept.join(";")
}

/// The end `rule` has, and how it is written.
fn own_end(rule: &str, series: &Series<'_>, device: Zone) -> Option<(DateTime<Utc>, String)> {
    let (_, parts) = parse_parts(rule).ok()?;
    let written = crate::rrule_parts::part(&parts, "UNTIL")?.to_owned();
    let read = series_end_on_clock(
        rule,
        series.start,
        series.all_day,
        series.tzid,
        Some(device.name()),
    );
    let at = read.end.and_then(|end| end.at?.parse().ok());
    // One the clock cannot read is taken by its digits.
    let at = at.or_else(|| {
        let digits = written.trim_end_matches(['Z', 'z']);
        let wall = NaiveDateTime::parse_from_str(digits, "%Y%m%dT%H%M%S").ok();
        let day = || NaiveDate::parse_from_str(digits, "%Y%m%d").ok();
        let wall = wall.or_else(|| day()?.and_hms_opt(23, 59, 59));
        wall.map(|wall| wall.and_utc())
    })?;
    Some((at, written))
}

/// The day before the one the slot `next` names, by the midnight of this device or of
/// UTC.
fn last_day(next: DateTime<Utc>, device: Zone) -> NaiveDate {
    all_day_deletion_day(next, &device) - Duration::days(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    /// What is left of a timed series before `next`.
    fn cut(rrule: &str, start: &str, tzid: Option<&str>, next: &str) -> String {
        rule_before(&series(rrule, start, tzid), at(next), Zone::UTC)
    }

    fn series<'a>(rrule: &'a str, start: &str, tzid: Option<&'a str>) -> Series<'a> {
        Series {
            start: at(start),
            rrule,
            exceptions: &[],
            all_day: false,
            tzid,
        }
    }

    /// What is left of a series of days on a device in `zone`.
    fn cut_days(rrule: &str, start: &str, zone: Zone, next: &str) -> String {
        let days = Series {
            all_day: true,
            ..series(rrule, start, None)
        };
        rule_before(&days, at(next), zone)
    }

    fn zone(name: &str) -> Zone {
        Zone::named(name).unwrap()
    }

    #[test]
    fn it_ends_one_second_before_the_occurrence() {
        let cut = |rule, next| cut(rule, "2026-05-01T09:00:00Z", None, next);
        assert_eq!(
            cut("FREQ=WEEKLY;INTERVAL=2;BYDAY=TH", "2026-08-06T12:00:00Z"),
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=TH;UNTIL=20260806T115959Z"
        );
        for rule in ["FREQ=DAILY;COUNT=10", "RRULE:FREQ=DAILY", "FREQ=DAILY;"] {
            assert_eq!(
                cut(rule, "2026-05-25T09:00:00Z"),
                "FREQ=DAILY;UNTIL=20260525T085959Z",
                "{rule}"
            );
        }
    }

    /// `…T235959Z` reads as "through that date" (101b); New York at 19:00 in winter is
    /// midnight UTC.
    #[test]
    fn it_never_spells_the_end_of_a_utc_day() {
        let cut = |rule| cut(rule, "2026-11-01T00:00:00Z", None, "2026-11-08T00:00:00Z");
        assert_eq!(cut("FREQ=DAILY"), "FREQ=DAILY;UNTIL=20261107T235958Z");
        // Two seconds before would lose the occurrence at 23:59:59.
        assert_eq!(cut("FREQ=SECONDLY"), "FREQ=SECONDLY;UNTIL=20261107T235959Z");
    }

    #[test]
    fn an_end_that_comes_sooner_stays_as_it_is_written() {
        let berlin = Some("Europe/Berlin");
        for until in ["20260503T235959Z", "20260503", "20260503T090000Z"] {
            let rule = format!("FREQ=DAILY;UNTIL={until}");
            let left = cut(
                &rule,
                "2026-05-01T07:00:00Z",
                berlin,
                "2026-05-10T07:00:00Z",
            );
            assert_eq!(left, rule);
        }
        // The whole day does not beat an occurrence on it.
        let day = "FREQ=DAILY;UNTIL=20260615";
        let left = cut(day, "2026-06-01T09:00:00Z", None, "2026-06-15T09:00:00Z");
        assert_eq!(left, "FREQ=DAILY;UNTIL=20260615T085959Z");
    }

    /// Daily at 20:00 in New York through November 5, whose occurrence is on
    /// November 6 in UTC. Read there, the old end won, and the occurrence stood in
    /// both parts.
    #[test]
    fn the_end_is_read_on_the_clock_of_the_series() {
        let rule = "FREQ=DAILY;UNTIL=20261105T235959Z";
        let new_york = Some("America/New_York");
        let left = cut(
            rule,
            "2026-11-02T01:00:00Z",
            new_york,
            "2026-11-06T01:00:00Z",
        );
        assert_eq!(left, "FREQ=DAILY;UNTIL=20261106T005959Z");
    }

    #[test]
    fn a_series_of_days_ends_on_a_date_of_this_device() {
        // Midnight of 15 June, there.
        for (name, start, next) in [
            (
                "Europe/Berlin",
                "2026-05-31T22:00:00Z",
                "2026-06-14T22:00:00Z",
            ),
            (
                "America/New_York",
                "2026-06-01T04:00:00Z",
                "2026-06-15T04:00:00Z",
            ),
        ] {
            let left = cut_days("FREQ=WEEKLY;BYDAY=MO", start, zone(name), next);
            assert_eq!(left, "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260614", "{name}");
        }
        // The same midnight in New Zealand, Greenwich and Hawaii: on a device that cannot
        // name its zone, and as other programs name the day.
        for (device, next) in [
            (Zone::UTC, "2026-06-14T11:00:00Z"),
            (Zone::UTC, "2026-06-15T00:00:00Z"),
            (Zone::UTC, "2026-06-15T10:00:00Z"),
            (zone("Europe/Berlin"), "2026-06-15T00:00:00Z"),
            (zone("America/New_York"), "2026-06-15T00:00:00Z"),
            (zone("Pacific/Auckland"), "2026-06-15T00:00:00Z"),
        ] {
            let left = cut_days("FREQ=DAILY", "2026-06-01T04:00:00Z", device, next);
            assert_eq!(
                left,
                "FREQ=DAILY;UNTIL=20260614",
                "{} {next}",
                device.name()
            );
        }
        let ends = "FREQ=DAILY;UNTIL=20261031T235959Z";
        let berlin = zone("Europe/Berlin");
        let left = cut_days(ends, "2026-09-30T22:00:00Z", berlin, "2026-11-04T23:00:00Z");
        assert_eq!(left, "FREQ=DAILY;UNTIL=20261031", "the day its end names");
    }
}
