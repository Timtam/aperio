//! The calendar week a displayed week is numbered by (DESIGN §5.2).
//!
//! One rule for every surface and every language: ISO 8601 week numbers, the
//! German convention (DIN 1355). A displayed week begins on the user's own
//! week start, which need not be Monday, and carries the number of the ISO
//! week its fourth day falls in: the ISO week that holds most of its seven
//! days. With the week starting on Monday that is exactly each day's own ISO
//! week. With another start, every day of the displayed week reads the same
//! number, so one week never shows as the tail of one and the head of the
//! next, and one day never carries two numbers in the app.
//!
//! Like every rule in this crate it takes no clock, no zone and no language:
//! a date and the setting. Pinned by `tests/fixtures/calendarWeek.json`,
//! computed independently of this code; `shared/calendarWeek.ts` replays it.

use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::message::{key, Message, Sentence, Slot};

/// A displayed week and the number it carries.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CalendarWeek {
    /// The ISO week number, 1 to 53.
    pub week: u32,
    /// The ISO week-numbering year the number counts in. It differs from the
    /// calendar year around the turn of the year: 1 January 2027 lies in week
    /// 53 of 2026, 30 December 2024 in week 1 of 2025.
    pub week_year: i32,
    /// First day of the displayed week, on the user's week start.
    pub first_day: NaiveDate,
    /// Last day of the displayed week, inclusive.
    pub last_day: NaiveDate,
    /// The week as it is spoken: "Kalenderwoche 45", or "Kalenderwoche 53 des Jahres
    /// 2026". Never "KW 45", which a speech synthesizer spells out letter by letter, and
    /// never with a full stop after the number, which it would read as an ordinal.
    pub name: Message,
    /// The week as it is seen: "KW 45", or "KW 53 (2026)".
    pub label: Message,
    /// Its days, first to last: "2. bis 8. November 2026", "26. Oktober bis 1. November
    /// 2026". Never with a dash, which a synthesizer reads as "minus" or skips.
    pub range: Message,
    /// Both in one sentence: "Kalenderwoche 45, 2. bis 8. November 2026".
    pub sentence: Message,
}

/// The first day of the displayed week `day` falls in. `week_starts_on` is
/// the user's own setting, 0 = Sunday … 6 = Saturday; anything above wraps.
pub fn first_day_of_week(day: NaiveDate, week_starts_on: u32) -> NaiveDate {
    // How far back the week's first day lies. The +7 keeps the result positive
    // for every combination of weekday and setting.
    let back = (day.weekday().num_days_from_sunday() + 7 - week_starts_on % 7) % 7;
    day - Duration::days(i64::from(back))
}

/// The calendar week `day` is shown in, with its number.
pub fn calendar_week(day: NaiveDate, week_starts_on: u32) -> CalendarWeek {
    let first_day = first_day_of_week(day, week_starts_on);
    let last_day = first_day + Duration::days(6);
    let iso = (first_day + Duration::days(3)).iso_week();
    let spans_years = first_day.year() != last_day.year();
    let words = |plain, with_year| match spans_years {
        true => key(with_year).with("year", iso.year().unsigned_abs()),
        false => key(plain),
    };
    let words = |plain, with_year| Message::from(words(plain, with_year).with("week", iso.week()));
    let name = words("views.week.kwSpoken", "views.week.kwSpokenYear");
    let range = Message::from(range(first_day, last_day));
    CalendarWeek {
        week: iso.week(),
        week_year: iso.year(),
        first_day,
        last_day,
        label: words("views.week.kw", "views.week.kwYear"),
        sentence: key("views.week.kwSentence")
            .with("name", name.clone())
            .with("range", range.clone())
            .into(),
        name,
        range,
    }
}

/// The days from `first` to `last`, naming their month and year once where they share it.
fn range(first: NaiveDate, last: NaiveDate) -> Sentence {
    if first.year() != last.year() {
        return key("views.week.range")
            .with("from", Slot::Date { date: first })
            .with("to", Slot::Date { date: last });
    }
    if first.month() != last.month() {
        return key("views.week.range")
            .with("from", Slot::Day { day: first })
            .with("to", Slot::Date { date: last });
    }
    key("views.week.rangeSameMonth")
        .with("fromDay", first.day())
        .with("toDay", last.day())
        .with(
            "month",
            Message::from(key(format!("dates.months.{}", last.month()))),
        )
        .with("year", last.year().unsigned_abs())
}

/// The question the rule `calendar_weeks` answers: the weeks of many days at
/// once, so a month grid or a list asks once per window.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CalendarWeeksInput {
    pub days: Vec<NaiveDate>,
    /// The user's own setting: 0 = Sunday … 6 = Saturday.
    pub week_starts_on: u32,
}

/// One day's answer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct DayCalendarWeek {
    pub day: NaiveDate,
    pub week: CalendarWeek,
    /// Whether it is the first of the days asked about that lies in its week: a list that
    /// skips days still names every week it reaches.
    pub opens: bool,
}

/// The calendar week of each of `days`, in their order.
pub fn calendar_weeks(days: &[NaiveDate], week_starts_on: u32) -> Vec<DayCalendarWeek> {
    let mut before = None;
    days.iter()
        .map(|&day| {
            let week = calendar_week(day, week_starts_on);
            let opens = before.replace(week.first_day) != Some(week.first_day);
            DayCalendarWeek { day, week, opens }
        })
        .collect()
}

#[cfg(test)]
mod contract {
    //! The shared fixture, computed with Python's `date.isocalendar()`.

    use super::*;
    use crate::message::spoken::say;
    use serde_json::Value;

    const CONTRACT: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/calendarWeek.json"
    ));

    fn doc() -> Value {
        serde_json::from_str(CONTRACT).expect("the fixture parses")
    }

    fn date(value: &Value) -> NaiveDate {
        NaiveDate::parse_from_str(value.as_str().expect("a date string"), "%Y-%m-%d")
            .expect("a date")
    }

    #[test]
    fn every_case_of_the_fixture() {
        let doc = doc();
        let cases = doc["cases"].as_array().expect("cases");
        assert!(!cases.is_empty());
        for case in cases {
            let week = calendar_week(
                date(&case["day"]),
                case["weekStartsOn"].as_u64().expect("weekStartsOn") as u32,
            );
            let expected: CalendarWeek =
                serde_json::from_value(case["expect"].clone()).expect("expect deserializes");
            assert_eq!(week, expected, "{}", case["name"]);
        }
    }

    #[test]
    fn the_batch_of_the_fixture_through_the_wire() {
        let doc = doc();
        let batch = &doc["batch"];
        let input = serde_json::json!({
            "days": batch["days"],
            "weekStartsOn": batch["weekStartsOn"],
        });
        let answer: Value = serde_json::from_str(
            &crate::rule_call::ask("calendar_weeks", &input.to_string())
                .expect("the question parses"),
        )
        .expect("the answer parses");
        assert_eq!(answer, batch["expect"]);
    }

    #[test]
    fn a_week_is_written_and_spoken() {
        let said = |language, day: &str, start| {
            let week = calendar_week(day.parse().unwrap(), start);
            [week.label, week.sentence].map(|words| say(language, &words))
        };
        for (language, day, start, label, sentence) in [
            (
                "de",
                "2026-11-04",
                1,
                "KW 45",
                "Kalenderwoche 45, 2. bis 8. November 2026",
            ),
            (
                "de",
                "2026-11-01",
                0,
                "KW 45",
                "Kalenderwoche 45, 1. bis 7. November 2026",
            ),
            (
                "de",
                "2026-10-28",
                1,
                "KW 44",
                "Kalenderwoche 44, 26. Oktober bis 1. November 2026",
            ),
            (
                "de",
                "2027-01-01",
                1,
                "KW 53 (2026)",
                "Kalenderwoche 53 des Jahres 2026, 28. Dezember 2026 bis 3. Januar 2027",
            ),
            (
                "en",
                "2026-11-04",
                1,
                "Week 45",
                "Week 45, November 2 to 8, 2026",
            ),
            (
                "en",
                "2026-10-28",
                1,
                "Week 44",
                "Week 44, October 26 to November 1, 2026",
            ),
            (
                "en",
                "2027-01-01",
                1,
                "Week 53 (2026)",
                "Week 53 of 2026, December 28, 2026 to January 3, 2027",
            ),
        ] {
            assert_eq!(said(language, day, start), [label, sentence]);
        }
    }

    #[test]
    fn a_week_is_opened_by_the_first_day_of_it_in_the_list() {
        let opened = |days: &[&str], start| -> Vec<String> {
            let days: Vec<_> = days.iter().map(|day| day.parse().unwrap()).collect();
            calendar_weeks(&days, start)
                .into_iter()
                .filter(|answer| answer.opens)
                .map(|answer| answer.day.format("%d.").to_string())
                .collect()
        };
        let around = ["2026-11-01", "2026-11-02", "2026-11-03", "2026-11-08"];
        assert_eq!(opened(&around, 1), ["01.", "02."]);
        assert_eq!(opened(&around, 0), ["01.", "08."]);
        let skipping = [
            "2026-11-03",
            "2026-11-05",
            "2026-11-12",
            "2026-11-13",
            "2026-11-30",
        ];
        assert_eq!(opened(&skipping, 1), ["03.", "12.", "30."]);
    }

    #[test]
    fn a_setting_above_six_wraps() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        assert_eq!(calendar_week(day, 7), calendar_week(day, 0));
    }

    #[test]
    fn a_broken_question_is_an_error() {
        assert!(crate::rule_call::ask("calendar_weeks", "not json").is_err());
    }
}
