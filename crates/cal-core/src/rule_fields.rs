//! An RRULE as its fields, for a calendar that takes no text of one and hands none out.

use serde::{Deserialize, Serialize};

use crate::rrule_parts::{
    parse_freq, parse_interval, parse_parts, parse_weekday_token, part, Freq, Part,
    WEEKDAYS_FROM_MONDAY, WEEKDAY_TOKENS,
};
use crate::RecurrenceFrequency;

/// A rule but for the date it ends on, which every calendar counts in a way of its own.
///
/// Two rules are the same where their fields are: the lists are in order, and nothing stands
/// in them twice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleFields {
    pub frequency: RecurrenceFrequency,
    #[serde(default = "every")]
    pub interval: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub months: Vec<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weeks: Vec<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub year_days: Vec<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub month_days: Vec<i32>,
    /// As an RRULE names them: `MO`, and `2MO` for the second Monday.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weekdays: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
}

fn every() -> u32 {
    1
}

/// The parts an RRULE names its lists of numbers by, in the order it has them in.
const NUMBERS: [&str; 5] = ["BYMONTH", "BYWEEKNO", "BYYEARDAY", "BYMONTHDAY", "BYSETPOS"];

impl RuleFields {
    /// `None` for a rule that cannot be read, that repeats by the hour or faster, or that
    /// says something there is no field for.
    pub fn read(rrule: &str) -> Option<Self> {
        let (_, parts) = parse_parts(rrule).ok()?;
        let is_known = |part: &Part| {
            let others = ["FREQ", "INTERVAL", "BYDAY", "WKST", "COUNT", "UNTIL"];
            NUMBERS.contains(&part.key.as_str()) || others.contains(&part.key.as_str())
        };
        if !parts.iter().all(is_known) {
            return None;
        }
        let numbers = |key| match part(&parts, key) {
            None => Some(Vec::new()),
            Some(value) => value.split(',').map(|it| it.trim().parse().ok()).collect(),
        };
        let days = |key| match part(&parts, key) {
            None => Some(Vec::new()),
            Some(value) => value
                .split(',')
                .map(|it| Some(it.trim().to_owned()))
                .collect(),
        };
        let count = match part(&parts, "COUNT") {
            None => None,
            Some(value) => Some(value.parse().ok().filter(|count| *count > 0)?),
        };
        let fields = Self {
            frequency: match parse_freq(part(&parts, "FREQ")?)? {
                Freq::Daily => RecurrenceFrequency::Daily,
                Freq::Weekly => RecurrenceFrequency::Weekly,
                Freq::Monthly => RecurrenceFrequency::Monthly,
                Freq::Yearly => RecurrenceFrequency::Yearly,
                Freq::Secondly | Freq::Minutely | Freq::Hourly => return None,
            },
            interval: parse_interval(part(&parts, "INTERVAL"))?,
            months: numbers(NUMBERS[0])?,
            weeks: numbers(NUMBERS[1])?,
            year_days: numbers(NUMBERS[2])?,
            month_days: numbers(NUMBERS[3])?,
            weekdays: days("BYDAY")?,
            positions: numbers(NUMBERS[4])?,
            week_start: part(&parts, "WKST").map(str::to_owned),
            count,
        };
        fields.in_order()
    }

    /// It with its lists in order and its weekdays spelled one way; `None` where it names a
    /// weekday there is none of.
    pub fn in_order(mut self) -> Option<Self> {
        for list in [
            &mut self.months,
            &mut self.weeks,
            &mut self.year_days,
            &mut self.month_days,
            &mut self.positions,
        ] {
            list.sort_unstable();
            list.dedup();
        }
        let day = |token: &str| {
            let (nth, day) = parse_weekday_token(token)?;
            let at = WEEKDAYS_FROM_MONDAY.iter().position(|it| *it == day)?;
            Some((nth.unwrap_or_default(), at))
        };
        let mut days: Vec<_> = self
            .weekdays
            .iter()
            .map(|it| day(it))
            .collect::<Option<_>>()?;
        days.sort_unstable();
        days.dedup();
        let token = |(nth, at): (i8, usize)| match nth {
            0 => WEEKDAY_TOKENS[at].to_owned(),
            nth => format!("{nth}{}", WEEKDAY_TOKENS[at]),
        };
        self.weekdays = days.into_iter().map(token).collect();
        if let Some(start) = self.week_start.take() {
            self.week_start = Some(WEEKDAY_TOKENS[day(&start)?.1].to_owned());
        }
        Some(self)
    }

    /// The RRULE they are, without the date it ends on.
    pub fn rrule(&self) -> String {
        let mut rule = match self.frequency {
            RecurrenceFrequency::Daily => "FREQ=DAILY",
            RecurrenceFrequency::Weekly => "FREQ=WEEKLY",
            RecurrenceFrequency::Monthly => "FREQ=MONTHLY",
            RecurrenceFrequency::Yearly => "FREQ=YEARLY",
        }
        .to_owned();
        let mut add = |key: &str, value: String| {
            if !value.is_empty() {
                rule.push_str(&format!(";{key}={value}"));
            }
        };
        let numbers = |list: &[i32]| {
            let texts: Vec<_> = list.iter().map(i32::to_string).collect();
            texts.join(",")
        };
        if self.interval > 1 {
            add("INTERVAL", self.interval.to_string());
        }
        add("BYMONTH", numbers(&self.months));
        add("BYWEEKNO", numbers(&self.weeks));
        add("BYYEARDAY", numbers(&self.year_days));
        add("BYMONTHDAY", numbers(&self.month_days));
        add("BYDAY", self.weekdays.join(","));
        add("BYSETPOS", numbers(&self.positions));
        add("WKST", self.week_start.clone().unwrap_or_default());
        add(
            "COUNT",
            self.count.map_or_else(String::new, |it| it.to_string()),
        );
        rule
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_is_its_fields() {
        for rule in [
            "FREQ=DAILY",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;WKST=SU;COUNT=5",
            "FREQ=MONTHLY;BYDAY=-1FR,2MO",
            "FREQ=MONTHLY;BYMONTHDAY=-1,15",
            "FREQ=MONTHLY;BYDAY=MO,TU;BYSETPOS=-1",
            "FREQ=YEARLY;BYMONTH=3;BYDAY=2MO",
            "FREQ=YEARLY;BYWEEKNO=7;BYYEARDAY=100",
        ] {
            let fields = RuleFields::read(rule).expect(rule);
            assert_eq!(fields.rrule(), rule);
        }
    }

    #[test]
    fn the_same_rule_written_another_way_is_the_same() {
        let written = RuleFields::read("RRULE:interval=1;byday=we, mo,MO;freq=weekly;");
        assert_eq!(written, RuleFields::read("FREQ=WEEKLY;BYDAY=MO,WE"));
        assert!(written.is_some());
    }

    /// Its day is counted by whoever asks.
    #[test]
    fn the_date_it_ends_on_is_not_one_of_them() {
        let ends = RuleFields::read("FREQ=DAILY;UNTIL=20270301T225959Z");
        assert_eq!(ends, RuleFields::read("FREQ=DAILY"));
    }

    #[test]
    fn what_there_is_no_field_for_is_no_rule_of_them() {
        for rule in [
            "",
            "BYDAY=MO",
            "FREQ=HOURLY",
            "FREQ=DAILY;BYHOUR=9,17",
            "FREQ=DAILY;X-OWN=1",
            "FREQ=DAILY;COUNT=0",
            "FREQ=WEEKLY;BYDAY=XX",
            "FREQ=MONTHLY;BYMONTHDAY=last",
        ] {
            assert_eq!(RuleFields::read(rule), None, "{rule}");
        }
    }
}
