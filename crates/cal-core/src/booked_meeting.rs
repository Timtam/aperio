//! A meeting Aperio booked at a videoconference service, as a change of it waits
//! ([`crate::operation`]): it goes with its event, and takes the title and the time that
//! has. The event may be gone by then, and with it all that named the meeting: so it says
//! itself what it is called and when it is.
//!
//! The meeting of a series is a series at the service, too: it says how it repeats
//! ([`MeetingRepeat`]) and which of its dates are different ([`OccurrenceApart`]).

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::change::{Change, Item};
use crate::operation::OperationKind;
use crate::rrule_parts::{
    parse_parts, parse_weekday_token, rule_until_text, WEEKDAYS_FROM_MONDAY, WEEKDAY_TOKENS,
};
use crate::series_shift::week_start_matters;

/// How the meeting of a series repeats, as a service is told it.
///
/// Its rule has one spelling ([`plain_rule`]), so that a calendar that writes the rule of
/// its series in other words does not make another repetition of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct MeetingRepeat {
    /// The RFC 5545 rule without `RRULE:`: `FREQ` and `INTERVAL` first, the days it names
    /// always spelled out, an end always an instant or a count.
    pub rrule: String,
    /// The tzdata zone whose clock it repeats on, `UTC` where the series has none.
    pub timezone: String,
}

/// One date of a series that is not as its rule says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OccurrenceApart {
    /// When the rule has it begin.
    pub slot: DateTime<Utc>,
    /// How it takes place; `None` where it does not.
    pub held: Option<OccurrenceHeld>,
}

/// How a changed date of a series takes place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OccurrenceHeld {
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct BookedMeeting {
    /// Its id at the service.
    pub id: String,
    /// What its event was called; empty where that is not known.
    pub title: String,
    /// When its event began, where that is known; the first date of a series.
    pub start: Option<DateTime<Utc>>,
    /// When its event ended. `None` where nobody wrote down what the service was told.
    pub end: Option<DateTime<Utc>>,
    /// How it repeats; `None` for a single one.
    #[serde(default)]
    pub repeat: Option<MeetingRepeat>,
    /// The dates of the series that are different, in the order of their slots.
    #[serde(default)]
    pub apart: Vec<OccurrenceApart>,
}

/// What of a meeting changes as one thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum MeetingField {
    Title,
    Start,
    End,
    Repeat,
    Occurrences,
}

#[cfg(feature = "zones")]
impl MeetingRepeat {
    /// How the meeting of `series` repeats; `None` where it does not. A series of whole
    /// days repeats on the days of `device_zone`.
    pub fn of(series: &crate::Event, device_zone: Option<&str>) -> Option<Self> {
        let rrule = &series.recurrence.as_ref()?.rrule;
        let own = series.series_zone();
        let (clock, name) =
            crate::wall_clock::clock_of(match crate::expansion_clock(series.all_day, own) {
                crate::ExpansionClock::DeviceDays => device_zone,
                crate::ExpansionClock::Zone => own,
                crate::ExpansionClock::Utc => None,
            });
        let first = clock.wall(series.start).date();
        let end = crate::series_end_on_clock(rrule, series.start, series.all_day, own, device_zone)
            .end
            .and_then(|end| DateTime::parse_from_rfc3339(&end.at?).ok())
            .map(|at| at.with_timezone(&Utc));
        Some(Self {
            rrule: plain_rule(rrule, first, end),
            timezone: name.unwrap_or("UTC").to_owned(),
        })
    }
}

/// `rrule` in the one spelling of a [`MeetingRepeat`], for a series whose first date is
/// `first` and whose `UNTIL` stands for `end`. A day the rule leaves to its first date is
/// named, "the first of the Mondays" is the first Monday, and "every day on Monday and
/// Friday" is every week on these. What does not read stays as it is.
pub fn plain_rule(rrule: &str, first: NaiveDate, end: Option<DateTime<Utc>>) -> String {
    let Ok((_, parts)) = parse_parts(rrule) else {
        return rrule.trim().to_owned();
    };
    let mut rule: BTreeMap<String, String> = parts
        .iter()
        .map(|part| (part.key.clone(), part.value.to_ascii_uppercase()))
        .collect();
    if let Some(end) = end.filter(|_| rule.contains_key("UNTIL")) {
        rule.insert("UNTIL".to_owned(), rule_until_text(end));
    }
    if !week_start_matters(rrule, first) {
        rule.remove("WKST");
    }
    if let Some(days) = rule.get_mut("BYDAY") {
        let mut named: Vec<_> = days.split(',').map(str::trim).collect();
        named.sort_by_key(|day| {
            parse_weekday_token(day)
                .map(|(nth, day)| (nth, WEEKDAYS_FROM_MONDAY.iter().position(|it| *it == day)))
        });
        *days = named.join(",").replace('+', "");
    }
    let mut every = rule.remove("FREQ").unwrap_or_default();
    let interval = rule.remove("INTERVAL").map_or_else(
        || "1".to_owned(),
        |it| it.trim_start_matches('0').to_owned(),
    );
    if every == "DAILY" && interval == "1" && rule.contains_key("BYDAY") {
        every = "WEEKLY".to_owned();
    }
    let nth = rule.get("BYDAY").zip(rule.get("BYSETPOS"));
    let nth = nth
        .filter(|_| every == "MONTHLY" || (every == "YEARLY" && rule.contains_key("BYMONTH")))
        .filter(|(day, nth)| day.len() == 2 && nth.parse::<i8>().is_ok())
        .map(|(day, nth)| format!("{nth}{day}"));
    if let Some(day) = nth {
        rule.insert("BYDAY".to_owned(), day);
        rule.remove("BYSETPOS");
    }
    let names = |key: &str| rule.contains_key(key);
    let is_open = !["BYDAY", "BYMONTHDAY", "BYYEARDAY", "BYWEEKNO", "BYSETPOS"]
        .iter()
        .any(|key| names(key));
    let day_of_month = ("BYMONTHDAY", first.day().to_string());
    let month = ("BYMONTH", first.month().to_string());
    let left_out = match every.as_str() {
        _ if !is_open => vec![],
        "WEEKLY" => {
            let day = first.weekday().num_days_from_monday() as usize;
            vec![("BYDAY", WEEKDAY_TOKENS[day].to_owned())]
        }
        "MONTHLY" => vec![day_of_month],
        "YEARLY" if names("BYMONTH") => vec![day_of_month],
        "YEARLY" => vec![month, day_of_month],
        _ => vec![],
    };
    for (key, value) in left_out {
        rule.insert(key.to_owned(), value);
    }
    let rest = rule.iter().map(|(key, value)| format!(";{key}={value}"));
    format!(
        "FREQ={every};INTERVAL={interval}{}",
        rest.collect::<String>()
    )
}

impl Item for BookedMeeting {
    type Field = MeetingField;

    const FIELDS: &'static [MeetingField] = &[
        MeetingField::Title,
        MeetingField::Start,
        MeetingField::End,
        MeetingField::Repeat,
        MeetingField::Occurrences,
    ];
    const TITLE: MeetingField = MeetingField::Title;

    fn token(field: MeetingField) -> &'static str {
        match field {
            MeetingField::Title => "title",
            MeetingField::Start => "start",
            MeetingField::End => "end",
            MeetingField::Repeat => "repeat",
            MeetingField::Occurrences => "occurrences",
        }
    }

    fn same(field: MeetingField, a: &Self, b: &Self) -> bool {
        match field {
            MeetingField::Title => a.title == b.title,
            MeetingField::Start => a.start == b.start,
            MeetingField::End => a.end == b.end,
            MeetingField::Repeat => a.repeat == b.repeat,
            MeetingField::Occurrences => a.apart == b.apart,
        }
    }

    fn with(row: &Self, from: &Self, fields: &[MeetingField]) -> Self {
        let mut with = row.clone();
        for field in fields {
            match field {
                MeetingField::Title => with.title.clone_from(&from.title),
                MeetingField::Start => with.start = from.start,
                MeetingField::End => with.end = from.end,
                MeetingField::Repeat => with.repeat.clone_from(&from.repeat),
                MeetingField::Occurrences => with.apart.clone_from(&from.apart),
            }
        }
        with
    }

    fn id(&self) -> &str {
        &self.id
    }

    /// The service names none.
    fn version(&self) -> Option<&str> {
        None
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn kind(change: &Change<Self>) -> OperationKind {
        match change.target {
            Some(_) => OperationKind::EditMeeting,
            None => OperationKind::DeleteMeeting,
        }
    }

    /// It goes with its event, and what somebody else made of it at the service goes too.
    fn against_deletion(_now: &Self, _seen: &Self) -> Vec<MeetingField> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(rrule: &str) -> String {
        // A Tuesday.
        plain_rule(rrule, NaiveDate::from_ymd_opt(2026, 9, 8).unwrap(), None)
    }

    #[test]
    fn a_day_the_rule_leaves_to_its_first_date_is_named() {
        assert_eq!(plain("FREQ=DAILY"), "FREQ=DAILY;INTERVAL=1");
        assert_eq!(
            plain("RRULE:FREQ=WEEKLY"),
            "FREQ=WEEKLY;INTERVAL=1;BYDAY=TU"
        );
        assert_eq!(
            plain("freq=monthly;count=4;interval=02"),
            "FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=8;COUNT=4"
        );
        assert_eq!(
            plain("FREQ=YEARLY"),
            "FREQ=YEARLY;INTERVAL=1;BYMONTH=9;BYMONTHDAY=8"
        );
        assert_eq!(
            plain("FREQ=YEARLY;BYMONTH=3"),
            "FREQ=YEARLY;INTERVAL=1;BYMONTH=3;BYMONTHDAY=8"
        );
    }

    #[test]
    fn one_repetition_has_one_spelling() {
        let days = "FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE,FR";
        assert_eq!(plain("FREQ=WEEKLY;WKST=SU;BYDAY=FR,MO,WE"), days);
        assert_eq!(plain("FREQ=DAILY;BYDAY=WE,MO,FR"), days);
        let first = "FREQ=MONTHLY;INTERVAL=1;BYDAY=1MO";
        assert_eq!(plain("FREQ=MONTHLY;BYDAY=+1MO"), first);
        assert_eq!(plain("FREQ=MONTHLY;BYSETPOS=1;BYDAY=MO"), first);
        // "The last of these days" and "every other day, if it is a Monday" are what they
        // are, and a week that begins on Sunday counts here.
        for kept in [
            "FREQ=MONTHLY;INTERVAL=1;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            "FREQ=DAILY;INTERVAL=2;BYDAY=MO",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,SU;WKST=SU",
        ] {
            assert_eq!(plain(kept), kept);
        }
    }

    #[cfg(feature = "zones")]
    #[test]
    fn an_end_is_the_instant_it_has_on_the_clock_of_the_series() {
        let series = |all_day: bool, tzid: Option<&str>, rrule: &str| -> crate::Event {
            serde_json::from_value(serde_json::json!({
                "id": "e1",
                "calendar_id": "work",
                "title": "Standup",
                "description": null,
                "location": null,
                "start": "2026-09-07T22:30:00Z",
                "end": "2026-09-07T23:30:00Z",
                "tzid": tzid,
                "all_day": all_day,
                "recurrence": { "rrule": rrule, "exceptions": [] },
                "color_label": null,
                "reminders": [],
                "sound": null,
                "attendees": [],
                "created_at": "2026-09-01T00:00:00Z",
                "updated_at": "2026-09-01T00:00:00Z",
                "etag": "v1",
            }))
            .unwrap()
        };
        let of = |event: &crate::Event| {
            let repeat = MeetingRepeat::of(event, Some("Europe/Berlin")).unwrap();
            (repeat.rrule, repeat.timezone)
        };
        let named = |rrule: &str, zone: &str| (rrule.to_owned(), zone.to_owned());
        // 00:30 on Tuesday in Berlin, 22:30 on Monday in UTC.
        assert_eq!(
            of(&series(
                false,
                Some("Europe/Berlin"),
                "FREQ=WEEKLY;UNTIL=20261001"
            )),
            named(
                "FREQ=WEEKLY;INTERVAL=1;BYDAY=TU;UNTIL=20261001T215959Z",
                "Europe/Berlin"
            )
        );
        assert_eq!(
            of(&series(false, None, "FREQ=WEEKLY")),
            named("FREQ=WEEKLY;INTERVAL=1;BYDAY=MO", "UTC")
        );
        assert_eq!(
            of(&series(true, None, "FREQ=WEEKLY")),
            named("FREQ=WEEKLY;INTERVAL=1;BYDAY=TU", "Europe/Berlin")
        );
        let single = crate::Event {
            recurrence: None,
            ..series(false, None, "FREQ=WEEKLY")
        };
        assert_eq!(MeetingRepeat::of(&single, None), None);
    }
}
