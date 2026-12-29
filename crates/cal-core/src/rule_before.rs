//! The rule a series keeps when it ends before one of its occurrences: "this and
//! all following" leaves it with what comes before.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use serde::Deserialize;

use crate::rrule_parts::{parse_parts, rule_until_text};
use crate::series_end::cut_before;
use crate::wall_clock::series_end_on_clock;
use crate::zone_clock::zone_of;

/// What a series' rule is read with.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RuleFacts {
    pub start: DateTime<Utc>,
    pub all_day: bool,
    pub tzid: Option<String>,
    /// The zone of this device, whose days a series of days repeats on.
    pub device_zone: Option<String>,
}

/// `rrule` as it keeps only what comes before the occurrence at `next`, without a
/// prefix. It counts no more, as a rule holds no `COUNT` beside an `UNTIL`.
///
/// An end the rule has already stays, as it is written, where it comes sooner: a
/// series is never made longer. It is read as the views and the reminders read it
/// (101b). A series of days ends on a date, as its start is one, and strict
/// providers drop a rule whose end is written otherwise.
pub fn rule_before(rrule: &str, next: DateTime<Utc>, series: &RuleFacts) -> String {
    let trimmed = rrule.trim();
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
    let end = own_end(body, series).filter(|(at, _)| *at < next - Duration::seconds(1));
    let until = match end {
        Some((_, written)) if series.all_day => written.chars().take(8).collect(),
        Some((_, written)) => written,
        None if series.all_day => last_day(next, series).format("%Y%m%d").to_string(),
        None => rule_until_text(cut_before(next, body)),
    };
    kept.push(format!("UNTIL={until}"));
    kept.join(";")
}

/// The end `rule` has, and how it is written.
fn own_end(rule: &str, series: &RuleFacts) -> Option<(DateTime<Utc>, String)> {
    let (_, parts) = parse_parts(rule).ok()?;
    let written = crate::rrule_parts::part(&parts, "UNTIL")?.to_owned();
    let read = series_end_on_clock(
        rule,
        series.start,
        series.all_day,
        series.tzid.as_deref(),
        series.device_zone.as_deref(),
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

/// The day before the one that starts at `next`, on this device's calendar. In UTC
/// that would be the day itself west of Greenwich, and the occurrence would stand in
/// both parts of the series.
fn last_day(next: DateTime<Utc>, series: &RuleFacts) -> NaiveDate {
    match series.device_zone.as_deref().and_then(zone_of) {
        Some(zone) => {
            let before = next - Duration::seconds(1);
            before.with_timezone(&zone).date_naive()
        }
        // The day begins at a midnight nobody can name. Eleven hours before it is the day
        // before in UTC too, from Hawaii (-10) to New Zealand in summer (+13).
        None => (next - Duration::hours(11)).date_naive(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    fn timed(start: &str, tzid: Option<&str>) -> RuleFacts {
        RuleFacts {
            start: at(start),
            all_day: false,
            tzid: tzid.map(str::to_owned),
            device_zone: None,
        }
    }

    fn days(start: &str, device_zone: &str) -> RuleFacts {
        RuleFacts {
            all_day: true,
            device_zone: Some(device_zone.to_owned()),
            ..timed(start, None)
        }
    }

    #[test]
    fn it_ends_one_second_before_the_occurrence() {
        let series = timed("2026-05-01T09:00:00Z", None);
        let cut = |rule, next| rule_before(rule, at(next), &series);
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
        let series = timed("2026-11-01T00:00:00Z", None);
        let cut = |rule| rule_before(rule, at("2026-11-08T00:00:00Z"), &series);
        assert_eq!(cut("FREQ=DAILY"), "FREQ=DAILY;UNTIL=20261107T235958Z");
        // Two seconds before would lose the occurrence at 23:59:59.
        assert_eq!(cut("FREQ=SECONDLY"), "FREQ=SECONDLY;UNTIL=20261107T235959Z");
    }

    #[test]
    fn an_end_that_comes_sooner_stays_as_it_is_written() {
        let berlin = timed("2026-05-01T07:00:00Z", Some("Europe/Berlin"));
        for until in ["20260503T235959Z", "20260503", "20260503T090000Z"] {
            let rule = format!("FREQ=DAILY;UNTIL={until}");
            let cut = rule_before(&rule, at("2026-05-10T07:00:00Z"), &berlin);
            assert_eq!(cut, rule);
        }
        // The whole day does not beat an occurrence on it.
        let utc = timed("2026-06-01T09:00:00Z", None);
        let cut = rule_before(
            "FREQ=DAILY;UNTIL=20260615",
            at("2026-06-15T09:00:00Z"),
            &utc,
        );
        assert_eq!(cut, "FREQ=DAILY;UNTIL=20260615T085959Z");
    }

    /// Daily at 20:00 in New York through November 5, whose occurrence is on
    /// November 6 in UTC. Read there, the old end won, and the occurrence stood in
    /// both parts.
    #[test]
    fn the_end_is_read_on_the_clock_of_the_series() {
        let series = timed("2026-11-02T01:00:00Z", Some("America/New_York"));
        let rule = "FREQ=DAILY;UNTIL=20261105T235959Z";
        assert_eq!(
            rule_before(rule, at("2026-11-06T01:00:00Z"), &series),
            "FREQ=DAILY;UNTIL=20261106T005959Z"
        );
    }

    #[test]
    fn a_series_of_days_ends_on_a_date_of_this_device() {
        // Midnight of 15 June, there.
        for (zone, start, next) in [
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
            let cut = rule_before("FREQ=WEEKLY;BYDAY=MO", at(next), &days(start, zone));
            assert_eq!(cut, "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260614", "{zone}");
        }
        // The same midnight in New Zealand, Greenwich and Hawaii, on a device that cannot
        // name its zone.
        for next in [
            "2026-06-14T11:00:00Z",
            "2026-06-15T00:00:00Z",
            "2026-06-15T10:00:00Z",
        ] {
            let nowhere = RuleFacts {
                device_zone: None,
                ..days("2026-06-01T04:00:00Z", "")
            };
            let cut = rule_before("FREQ=DAILY", at(next), &nowhere);
            assert_eq!(cut, "FREQ=DAILY;UNTIL=20260614", "{next}");
        }
        let october = days("2026-09-30T22:00:00Z", "Europe/Berlin");
        let ends = "FREQ=DAILY;UNTIL=20261031T235959Z";
        let cut = rule_before(ends, at("2026-11-04T23:00:00Z"), &october);
        assert_eq!(cut, "FREQ=DAILY;UNTIL=20261031", "the day its end names");
    }
}
