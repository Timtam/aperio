//! How a series repeats, as Webex is told it.
//!
//! Webex reads an RFC 5545 rule, but not every one: of a monthly or a yearly meeting it
//! takes one day only, and where a rule names several it keeps the first and says nothing.
//! A meeting on other days than its event is worse than none, so what Webex cannot do is
//! refused here, before anything is sent.

use cal_core::{ErrorClass, WriteRefusal};
use chrono::{DateTime, Datelike, Days, Months, NaiveDateTime, Utc};
use tracing::info;
use vc_core::{MeetingRepeat, VcError, VcResult};

/// How many years ahead of now Webex plans a series.
const YEARS_AHEAD: u32 = 5;

/// The rule Webex is told for `repeat`, whose first date is `start`. A series that ends
/// later than Webex plans one, or after more dates, has no end there.
pub fn told(repeat: &MeetingRepeat, start: DateTime<Utc>, now: DateTime<Utc>) -> VcResult<String> {
    let cannot = |what: &str| {
        VcError::Provider(cal_core::Error::refused(
            ErrorClass::Unsupported,
            WriteRefusal::MeetingRuleNotStorable,
            what,
        ))
    };
    let mut parts = Vec::new();
    for part in repeat.rrule.split(';') {
        let part = part.split_once('=').ok_or_else(|| cannot(part))?;
        parts.push(part);
    }
    let value = |key: &str| {
        parts
            .iter()
            .find(|(it, _)| *it == key)
            .map(|(_, value)| *value)
    };
    let every = value("FREQ").unwrap_or_default();
    let named = |key: &str| value(key).unwrap_or_default();
    let is_one_day = |key: &str| named(key).parse::<u8>().is_ok();
    // The second Tuesday, the last Friday.
    let is_one_weekday = || {
        let nth = named("BYDAY").trim_end_matches(|it: char| it.is_ascii_uppercase());
        nth.parse::<i8>().is_ok()
    };
    let is_one_date = || match (value("BYMONTHDAY"), value("BYDAY")) {
        (Some(_), None) => is_one_day("BYMONTHDAY"),
        (None, Some(_)) => is_one_weekday(),
        _ => false,
    };
    let (known, limit): (&[&str], u32) = match every {
        "DAILY" => (&[], YEARS_AHEAD * 365 + 1),
        "WEEKLY" => (&["BYDAY", "WKST"], YEARS_AHEAD * 52 + 1),
        "MONTHLY" => (&["BYMONTHDAY", "BYDAY"], YEARS_AHEAD * 12),
        "YEARLY" => (&["BYMONTH", "BYMONTHDAY", "BYDAY"], YEARS_AHEAD),
        _ => return Err(cannot(&repeat.rrule)),
    };
    let always = ["FREQ", "INTERVAL", "COUNT", "UNTIL"];
    if let Some((key, value)) = parts
        .iter()
        .find(|(key, _)| !known.contains(key) && !always.contains(key))
    {
        return Err(cannot(&format!("{key}={value}")));
    }
    let interval: u32 = named("INTERVAL").parse().unwrap_or_default();
    let is_readable = interval > 0
        && match every {
            "MONTHLY" => is_one_date(),
            "YEARLY" => is_one_date() && is_one_day("BYMONTH"),
            // "Every second Monday of the week" is no weekly rule.
            "WEEKLY" => named("BYDAY").split(',').all(|day| day.len() == 2),
            _ => true,
        };
    if !is_readable {
        return Err(cannot(&repeat.rrule));
    }

    let last = now.checked_add_months(Months::new(YEARS_AHEAD * 12));
    let is_too_late = |end: DateTime<Utc>| last.is_some_and(|last| end > last);
    let goes_on = match (value("COUNT"), value("UNTIL")) {
        (Some(count), _) => {
            let count: u32 = count.parse().map_err(|_| cannot(&repeat.rrule))?;
            let further = count.saturating_sub(1);
            let after = |turns: u32, days: u64| {
                let turns = u64::from(turns.saturating_mul(interval));
                start.checked_add_days(Days::new(turns * days))
            };
            // Months without such a day, the 31st, have no date, so the last one is later.
            let after_months = |months: u32| {
                let day = named("BYMONTHDAY").parse().unwrap_or(start.day().min(28));
                let first = start.date_naive().with_day(1)?;
                let months = interval.saturating_mul(months);
                let date = |turn: u32| {
                    let turned = Months::new(turn.saturating_mul(months));
                    first.checked_add_months(turned)?.with_day(day)
                };
                let last = (0..=limit).filter_map(date).nth(further as usize)?;
                Some(last.and_time(start.time()).and_utc())
            };
            let end = match every {
                "DAILY" => after(further, 1),
                // It may begin on the last of several days, and ends a turn later then.
                "WEEKLY" => match named("BYDAY").split(',').count() as u32 {
                    1 => after(further, 7),
                    days => after(count.div_ceil(days), 7),
                },
                "MONTHLY" => after_months(1),
                _ => after_months(12),
            };
            count > limit || end.is_none_or(is_too_late)
        }
        (None, Some(until)) => {
            let until = NaiveDateTime::parse_from_str(until, "%Y%m%dT%H%M%SZ")
                .map_err(|_| cannot(&repeat.rrule))?;
            is_too_late(until.and_utc())
        }
        (None, None) => false,
    };
    if goes_on {
        info!("the series ends later than Webex plans one, so its meeting has no end there");
    }
    let is_end = |key: &str| matches!(key, "COUNT" | "UNTIL");
    let said = parts
        .iter()
        .filter(|(key, _)| !(goes_on && is_end(key)))
        .map(|(key, value)| format!("{key}={value}"));
    Ok(said.collect::<Vec<_>>().join(";"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn asked(rrule: &str) -> VcResult<String> {
        asked_from(rrule, 2026)
    }

    /// Asked for on 8 September 2026, for a series that begins on that day of `year`.
    fn asked_from(rrule: &str, year: i32) -> VcResult<String> {
        let repeat = MeetingRepeat {
            rrule: rrule.into(),
            timezone: "Europe/Berlin".into(),
        };
        let day = |year| Utc.with_ymd_and_hms(year, 9, 8, 8, 0, 0).unwrap();
        told(&repeat, day(year), day(2026))
    }

    #[test]
    fn what_webex_can_do_goes_out_as_it_is() {
        for rrule in [
            "FREQ=DAILY;INTERVAL=3;COUNT=10",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;UNTIL=20270101T225959Z;WKST=SU",
            "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=31",
            "FREQ=MONTHLY;INTERVAL=1;BYDAY=-1FR",
            "FREQ=YEARLY;INTERVAL=1;BYDAY=2TU;BYMONTH=9;COUNT=5",
            "FREQ=YEARLY;INTERVAL=1;BYMONTH=9;BYMONTHDAY=8",
        ] {
            assert_eq!(asked(rrule).unwrap(), rrule);
        }
    }

    /// Webex would take the first of the days, and hold the meeting on that alone.
    #[test]
    fn what_webex_cannot_do_is_refused_before_it_is_sent() {
        for rrule in [
            "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=1,15",
            "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=-1",
            "FREQ=MONTHLY;INTERVAL=1;BYDAY=MO",
            "FREQ=MONTHLY;INTERVAL=1;BYDAY=1MO,3MO",
            "FREQ=MONTHLY;INTERVAL=1;BYDAY=2MO;BYMONTHDAY=13",
            "FREQ=MONTHLY;INTERVAL=1;BYDAY=MO,TU;BYSETPOS=-1",
            "FREQ=MONTHLY;INTERVAL=1;BYMONTH=9;BYMONTHDAY=8",
            "FREQ=YEARLY;INTERVAL=1;BYMONTH=3,9;BYMONTHDAY=8",
            "FREQ=YEARLY;INTERVAL=1;BYDAY=20MO",
            "FREQ=YEARLY;INTERVAL=1;BYWEEKNO=20",
            "FREQ=WEEKLY;INTERVAL=1;BYDAY=1MO",
            "FREQ=DAILY;INTERVAL=2;BYDAY=MO",
            "FREQ=DAILY;BYHOUR=9,15;INTERVAL=1",
            "FREQ=HOURLY;INTERVAL=1",
            "FREQ=DAILY;INTERVAL=0",
            "every day",
        ] {
            let err = asked(rrule).expect_err(rrule).into_core();
            assert_eq!(
                err.refusal(),
                Some(WriteRefusal::MeetingRuleNotStorable),
                "{rrule}"
            );
        }
    }

    #[test]
    fn an_end_webex_does_not_plan_to_is_left_out() {
        for (rrule, said) in [
            ("FREQ=DAILY;INTERVAL=1;COUNT=1826", "COUNT=1826"),
            ("FREQ=DAILY;INTERVAL=2;COUNT=1000", ""),
            ("FREQ=WEEKLY;INTERVAL=1;BYDAY=MO;COUNT=262", ""),
            ("FREQ=WEEKLY;INTERVAL=4;BYDAY=TU;COUNT=66", "COUNT=66"),
            ("FREQ=WEEKLY;INTERVAL=4;BYDAY=TU;COUNT=67", ""),
            // The 132nd is a Monday four weeks after the 131st.
            ("FREQ=WEEKLY;INTERVAL=4;BYDAY=MO,TU;COUNT=130", "COUNT=130"),
            ("FREQ=WEEKLY;INTERVAL=4;BYDAY=MO,TU;COUNT=131", ""),
            ("FREQ=WEEKLY;INTERVAL=4;BYDAY=MO,TU;COUNT=132", ""),
            ("FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=8;COUNT=60", "COUNT=60"),
            ("FREQ=MONTHLY;INTERVAL=1;BYDAY=2TU;COUNT=61", ""),
            // Seven months of a year have 31 days.
            ("FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=31;COUNT=35", "COUNT=35"),
            ("FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=31;COUNT=36", ""),
            ("FREQ=DAILY;INTERVAL=1;UNTIL=20310908T080000Z", "UNTIL=2031"),
            ("FREQ=DAILY;INTERVAL=1;UNTIL=20310908T080001Z", ""),
        ] {
            let told = asked(rrule).unwrap();
            let has_end = told.contains("COUNT") || told.contains("UNTIL");
            assert!(told.contains(said) && has_end != said.is_empty(), "{told}");
        }
    }

    /// The years until it begins count as well.
    #[test]
    fn a_series_that_begins_later_ends_later() {
        for (rrule, first, too_late) in [
            ("FREQ=DAILY;INTERVAL=1;COUNT=800", 2028, 2030),
            ("FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,TU;COUNT=208", 2028, 2030),
            ("FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=8;COUNT=13", 2029, 2030),
            (
                "FREQ=YEARLY;INTERVAL=1;BYMONTH=9;BYMONTHDAY=8;COUNT=3",
                2029,
                2030,
            ),
        ] {
            assert!(asked_from(rrule, first).unwrap().contains("COUNT"));
            assert!(!asked_from(rrule, too_late).unwrap().contains("COUNT"));
        }
    }
}
