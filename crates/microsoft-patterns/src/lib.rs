//! A repeat rule as Microsoft's calendars keep one, for the two adapters that
//! write to them: Exchange (EWS) and Microsoft 365 (Graph).
//!
//! Both store a series as one of six patterns, never as an RRULE: every n
//! days; every n weeks on some weekdays; every n months or years on a day of
//! the month, or on the nth of some weekdays in it. Most rules an RRULE can
//! spell have no such pattern: two days of the month, the last but one Friday,
//! the fifth Sunday. Written as the nearest pattern, such a series repeats on
//! other days than the user asked for and nobody is told. So [`Pattern::read`]
//! names the pattern a rule *is*, or says which part of it has none, and the
//! adapter refuses the write (`rule-not-storable`).
//!
//! One pattern is not quite the rule it is read from: a day of the month from
//! 29 to 31. In a month without it an RRULE leaves the month out, and Exchange
//! takes its last day. It is written all the same, as "monthly on the 31st"
//! always was (TODO.md).
//!
//! The range — COUNT, UNTIL — is each adapter's own: both providers keep an
//! end as a day on a clock the adapter chooses. So is what one of the two
//! cannot do: Exchange has no interval in a yearly pattern, and counts one
//! weekday or one of three named sets where Microsoft 365 takes any.

use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike, Weekday};

/// The repeat of a series, without its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pattern {
    Daily {
        interval: u32,
    },
    Weekly {
        interval: u32,
        /// In week order from Monday and each once: both providers keep a
        /// set, so two spellings of one rule read alike.
        days: Vec<Weekday>,
        /// The day a week starts on, which decides the weeks an interval
        /// above one skips.
        week_start: Weekday,
    },
    /// On a day of the month.
    MonthDay {
        interval: u32,
        day: u32,
    },
    /// On the nth weekday of the month.
    MonthNth {
        interval: u32,
        nth: Nth,
    },
    YearDay {
        interval: u32,
        month: u32,
        day: u32,
    },
    YearNth {
        interval: u32,
        month: u32,
        nth: Nth,
    },
}

/// The nth in a month of the days that are one of `days`: the second Sunday,
/// the last workday, the first day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nth {
    pub index: Index,
    /// In week order from Monday and each once.
    pub days: Vec<Weekday>,
}

/// Which one: there is no fifth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Index {
    First,
    Second,
    Third,
    Fourth,
    Last,
}

/// A rule no pattern stands for; the words name the part that has none, for
/// the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotStorable(pub String);

impl std::fmt::Display for NotStorable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotStorable {}

/// Monday to Sunday.
const WEEK: [Weekday; 7] = [
    Weekday::Mon,
    Weekday::Tue,
    Weekday::Wed,
    Weekday::Thu,
    Weekday::Fri,
    Weekday::Sat,
    Weekday::Sun,
];

impl Index {
    fn of(position: i32) -> Option<Self> {
        Some(match position {
            1 => Self::First,
            2 => Self::Second,
            3 => Self::Third,
            4 => Self::Fourth,
            -1 => Self::Last,
            _ => return None,
        })
    }

    /// The position an RRULE names it by.
    pub fn position(self) -> i32 {
        match self {
            Self::First => 1,
            Self::Second => 2,
            Self::Third => 3,
            Self::Fourth => 4,
            Self::Last => -1,
        }
    }
}

/// The parts of a rule that say when it repeats, one value each.
#[derive(Default)]
struct Parts<'r> {
    freq: Option<&'r str>,
    interval: Option<&'r str>,
    week_start: Option<&'r str>,
    by_day: Option<&'r str>,
    by_month_day: Option<&'r str>,
    by_month: Option<&'r str>,
    by_set_pos: Option<&'r str>,
}

fn refuse(part: impl Into<String>) -> NotStorable {
    NotStorable(part.into())
}

impl<'r> Parts<'r> {
    /// The parts of `rule`, for a series starting at `first`. One that only
    /// says the start's own time again (`BYHOUR=9` from nine o'clock on) says
    /// nothing; any other time of day has no pattern. Neither has a part named
    /// twice, which no reader is to choose from (`cal_core::rrule_parts`).
    fn of(rule: &'r str, first: NaiveDateTime) -> Result<Self, NotStorable> {
        let rule = rule.trim();
        let rule = rule.strip_prefix("RRULE:").unwrap_or(rule);
        let mut parts = Self::default();
        let mut named: Vec<String> = Vec::new();
        for part in rule.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            let (key, value) = part.split_once('=').ok_or_else(|| refuse(part))?;
            let value = value.trim();
            let key = key.trim().to_ascii_uppercase();
            if named.contains(&key) {
                return Err(refuse(part));
            }
            let place = match key.as_str() {
                "FREQ" => Some(&mut parts.freq),
                "INTERVAL" => Some(&mut parts.interval),
                "WKST" => Some(&mut parts.week_start),
                "BYDAY" => Some(&mut parts.by_day),
                "BYMONTHDAY" => Some(&mut parts.by_month_day),
                "BYMONTH" => Some(&mut parts.by_month),
                "BYSETPOS" => Some(&mut parts.by_set_pos),
                // The range is the adapter's.
                "COUNT" | "UNTIL" => None,
                "BYHOUR" if value.parse() == Ok(first.hour()) => None,
                "BYMINUTE" if value.parse() == Ok(first.minute()) => None,
                "BYSECOND" if value.parse() == Ok(first.second()) => None,
                // BYYEARDAY, BYWEEKNO, another time of day.
                _ => return Err(refuse(part)),
            };
            if let Some(place) = place {
                *place = Some(value);
            }
            named.push(key);
        }
        Ok(parts)
    }

    /// Refuses a part the frequency has no place for.
    fn without(&self, freq: &str, parts: &[(&str, Option<&str>)]) -> Result<(), NotStorable> {
        match parts.iter().find_map(|(key, value)| Some((key, (*value)?))) {
            Some((key, value)) => Err(refuse(format!("{freq} {key}={value}"))),
            None => Ok(()),
        }
    }
}

fn weekday(code: &str) -> Option<Weekday> {
    let codes = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    let at = codes.iter().position(|c| c.eq_ignore_ascii_case(code))?;
    Some(WEEK[at])
}

/// A BYDAY entry: its ordinal, where it has one, and its weekday.
fn by_day_entry(entry: &str) -> Option<(Option<i32>, Weekday)> {
    let split = entry.len().checked_sub(2)?;
    let (ordinal, code) = (entry.get(..split)?, entry.get(split..)?);
    let day = weekday(code)?;
    if ordinal.is_empty() {
        return Some((None, day));
    }
    Some((Some(ordinal.parse().ok()?), day))
}

/// Every entry of a BYDAY list.
fn by_day_entries(list: &str) -> Result<Vec<(Option<i32>, Weekday)>, NotStorable> {
    list.split(',')
        .map(|entry| by_day_entry(entry.trim()))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| refuse(format!("BYDAY={list}")))
}

fn in_week_order(mut days: Vec<Weekday>) -> Vec<Weekday> {
    days.sort_by_key(|day| day.num_days_from_monday());
    days.dedup();
    days
}

/// One whole number within `from..=to`.
fn number(key: &str, value: &str, from: u32, to: u32) -> Result<u32, NotStorable> {
    value
        .parse::<u32>()
        .ok()
        .filter(|n| (from..=to).contains(n))
        .ok_or_else(|| refuse(format!("{key}={value}")))
}

/// The nth weekday of a month: one weekday with its ordinal (`3WE`), or a set
/// of them with the position beside it (`MO,TU,WE,TH,FR` and `BYSETPOS=-1`).
fn nth(by_day: &str, by_set_pos: Option<&str>) -> Result<Nth, NotStorable> {
    let part = || match by_set_pos {
        Some(position) => refuse(format!("BYDAY={by_day} BYSETPOS={position}")),
        None => refuse(format!("BYDAY={by_day}")),
    };
    let entries = by_day_entries(by_day)?;
    let position = match (entries.as_slice(), by_set_pos) {
        ([(Some(ordinal), _)], None) => *ordinal,
        (all, Some(position)) if all.iter().all(|(ordinal, _)| ordinal.is_none()) => {
            position.parse().map_err(|_| part())?
        }
        _ => return Err(part()),
    };
    Ok(Nth {
        index: Index::of(position).ok_or_else(part)?,
        days: in_week_order(entries.into_iter().map(|(_, day)| day).collect()),
    })
}

/// Where in a month a rule repeats.
enum InMonth {
    Day(u32),
    Nth(Nth),
}

fn in_month(parts: &Parts<'_>, first_day: NaiveDate) -> Result<InMonth, NotStorable> {
    match (parts.by_month_day, parts.by_day, parts.by_set_pos) {
        (None, Some(by_day), position) => nth(by_day, position).map(InMonth::Nth),
        // The last day of the month: the last of all days.
        (Some("-1"), None, None) => Ok(InMonth::Nth(Nth {
            index: Index::Last,
            days: WEEK.to_vec(),
        })),
        (Some(day), None, None) => number("BYMONTHDAY", day, 1, 31).map(InMonth::Day),
        (None, None, None) => Ok(InMonth::Day(first_day.day())),
        (day, by_day, position) => {
            let named = [
                ("BYMONTHDAY", day),
                ("BYDAY", by_day),
                ("BYSETPOS", position),
            ];
            let named = named
                .iter()
                .filter_map(|(key, value)| Some(format!("{key}={}", (*value)?)))
                .collect::<Vec<_>>();
            Err(refuse(named.join(" ")))
        }
    }
}

impl Pattern {
    /// The pattern `rule` is, for a series whose `first` occurrence starts
    /// then on the clock the provider repeats it on (an all-day one at
    /// midnight). Its day gives the weekday, the day of the month and the
    /// month a rule leaves out.
    pub fn read(rule: &str, first: NaiveDateTime) -> Result<Self, NotStorable> {
        let parts = Parts::of(rule, first)?;
        let first_day = first.date();
        let freq = parts.freq.ok_or_else(|| refuse("no FREQ"))?;
        let interval = match parts.interval {
            Some(value) => number("INTERVAL", value, 1, u32::MAX)?,
            None => 1,
        };
        let by_day = ("BYDAY", parts.by_day);
        let by_month_day = ("BYMONTHDAY", parts.by_month_day);
        let by_month = ("BYMONTH", parts.by_month);
        let by_set_pos = ("BYSETPOS", parts.by_set_pos);
        match freq.to_ascii_uppercase().as_str() {
            // Every day, but only on these weekdays: every week on them.
            "DAILY" if interval == 1 && parts.by_day.is_some() => {
                parts.without("DAILY", &[by_month_day, by_month, by_set_pos])?;
                Self::weekly(1, &parts, first_day)
            }
            "DAILY" => {
                parts.without("DAILY", &[by_day, by_month_day, by_month, by_set_pos])?;
                Ok(Self::Daily { interval })
            }
            "WEEKLY" => {
                parts.without("WEEKLY", &[by_month_day, by_month, by_set_pos])?;
                Self::weekly(interval, &parts, first_day)
            }
            "MONTHLY" => {
                parts.without("MONTHLY", &[by_month])?;
                Ok(match in_month(&parts, first_day)? {
                    InMonth::Day(day) => Self::MonthDay { interval, day },
                    InMonth::Nth(nth) => Self::MonthNth { interval, nth },
                })
            }
            "YEARLY" => {
                let month = match parts.by_month {
                    Some(month) => number("BYMONTH", month, 1, 12)?,
                    None => {
                        // Without a month a day of the month is one in every
                        // month, and the nth weekday the nth of the year.
                        parts.without("YEARLY", &[by_month_day, by_day, by_set_pos])?;
                        first_day.month()
                    }
                };
                Ok(match in_month(&parts, first_day)? {
                    InMonth::Day(day) => Self::YearDay {
                        interval,
                        month,
                        day,
                    },
                    InMonth::Nth(nth) => Self::YearNth {
                        interval,
                        month,
                        nth,
                    },
                })
            }
            _ => Err(refuse(format!("FREQ={freq}"))),
        }
    }

    fn weekly(interval: u32, parts: &Parts<'_>, first_day: NaiveDate) -> Result<Self, NotStorable> {
        let days = match parts.by_day {
            None => vec![first_day.weekday()],
            Some(list) => {
                let entries = by_day_entries(list)?;
                if entries.iter().any(|(ordinal, _)| ordinal.is_some()) {
                    return Err(refuse(format!("WEEKLY BYDAY={list}")));
                }
                in_week_order(entries.into_iter().map(|(_, day)| day).collect())
            }
        };
        let week_start = match parts.week_start {
            Some(code) => weekday(code).ok_or_else(|| refuse(format!("WKST={code}")))?,
            None => Weekday::Mon,
        };
        Ok(Self::Weekly {
            interval,
            days,
            week_start,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Weekday::{Fri, Mon, Sat, Sun, Tue, Wed};

    /// Thursday, 5 November 2026, 09:30.
    fn first() -> NaiveDateTime {
        let day = NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
        day.and_hms_opt(9, 30, 0).unwrap()
    }

    fn read(rule: &str) -> Result<Pattern, String> {
        Pattern::read(rule, first()).map_err(|refused| refused.0)
    }

    fn nth(index: Index, days: &[Weekday]) -> Nth {
        Nth {
            index,
            days: days.to_vec(),
        }
    }

    #[test]
    fn a_rule_reads_as_the_pattern_it_is() {
        let weekly = |interval, days: &[Weekday], week_start| Pattern::Weekly {
            interval,
            days: days.to_vec(),
            week_start,
        };
        let month_day = |interval, day| Pattern::MonthDay { interval, day };
        let month = |nth| Pattern::MonthNth { interval: 1, nth };
        for (rule, pattern) in [
            ("FREQ=DAILY", Pattern::Daily { interval: 1 }),
            (
                "RRULE:FREQ=DAILY;INTERVAL=3;COUNT=4",
                Pattern::Daily { interval: 3 },
            ),
            // The start's own time said again.
            (
                "FREQ=DAILY;BYHOUR=9;BYMINUTE=30;BYSECOND=00",
                Pattern::Daily { interval: 1 },
            ),
            // The start's own weekday, day and month where the rule names none.
            (
                "FREQ=WEEKLY;UNTIL=20270101T000000Z",
                weekly(1, &[Weekday::Thu], Mon),
            ),
            ("FREQ=MONTHLY", month_day(1, 5)),
            (
                "FREQ=YEARLY",
                Pattern::YearDay {
                    interval: 1,
                    month: 11,
                    day: 5,
                },
            ),
            // Any order, twice or not: one set.
            (
                "FREQ=WEEKLY;BYDAY=WE,MO,WE;INTERVAL=2;WKST=SU",
                weekly(2, &[Mon, Wed], Sun),
            ),
            // Every day, but only on workdays.
            ("FREQ=DAILY;BYDAY=TU,MO", weekly(1, &[Mon, Tue], Mon)),
            ("FREQ=MONTHLY;BYMONTHDAY=31;INTERVAL=2", month_day(2, 31)),
            ("FREQ=MONTHLY;BYMONTHDAY=-1", month(nth(Index::Last, &WEEK))),
            ("FREQ=MONTHLY;BYDAY=2SU", month(nth(Index::Second, &[Sun]))),
            (
                "FREQ=MONTHLY;BYDAY=SU;BYSETPOS=2",
                month(nth(Index::Second, &[Sun])),
            ),
            ("FREQ=MONTHLY;BYDAY=-1FR", month(nth(Index::Last, &[Fri]))),
            (
                "FREQ=MONTHLY;BYDAY=FR,MO,TU,WE,TH;BYSETPOS=-1",
                month(nth(Index::Last, &WEEK[..5])),
            ),
            (
                "FREQ=MONTHLY;BYDAY=SA,SU;BYSETPOS=1",
                month(nth(Index::First, &[Sat, Sun])),
            ),
            // Any set: whether it takes one is the adapter's to say.
            (
                "FREQ=MONTHLY;BYDAY=WE,MO;BYSETPOS=1",
                month(nth(Index::First, &[Mon, Wed])),
            ),
            (
                "FREQ=YEARLY;INTERVAL=2;BYMONTH=3;BYDAY=4TU",
                Pattern::YearNth {
                    interval: 2,
                    month: 3,
                    nth: nth(Index::Fourth, &[Tue]),
                },
            ),
            (
                "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29",
                Pattern::YearDay {
                    interval: 1,
                    month: 2,
                    day: 29,
                },
            ),
        ] {
            assert_eq!(read(rule), Ok(pattern), "{rule}");
        }
    }

    /// Every rule here used to be written as another one, or as an error that
    /// named no reason.
    #[test]
    fn a_rule_without_a_pattern_says_which_part_has_none() {
        for (rule, part) in [
            ("FREQ=MONTHLY;BYDAY=5SU", "BYDAY=5SU"),
            ("FREQ=MONTHLY;BYDAY=-2FR", "BYDAY=-2FR"),
            ("FREQ=MONTHLY;BYDAY=MO", "BYDAY=MO"),
            ("FREQ=MONTHLY;BYDAY=1MO,3MO", "BYDAY=1MO,3MO"),
            ("FREQ=MONTHLY;BYDAY=1MO;BYSETPOS=1", "BYDAY=1MO BYSETPOS=1"),
            (
                "FREQ=MONTHLY;BYDAY=MO,WE;BYSETPOS=5",
                "BYDAY=MO,WE BYSETPOS=5",
            ),
            (
                "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=1,2",
                "BYDAY=MO,TU,WE,TH,FR BYSETPOS=1,2",
            ),
            ("FREQ=MONTHLY;BYMONTHDAY=1,15", "BYMONTHDAY=1,15"),
            ("FREQ=MONTHLY;BYMONTHDAY=-2", "BYMONTHDAY=-2"),
            (
                "FREQ=MONTHLY;BYMONTHDAY=13;BYDAY=FR",
                "BYMONTHDAY=13 BYDAY=FR",
            ),
            (
                "FREQ=MONTHLY;BYMONTH=1,7;BYMONTHDAY=1",
                "MONTHLY BYMONTH=1,7",
            ),
            ("FREQ=YEARLY;BYMONTH=1,7;BYMONTHDAY=1", "BYMONTH=1,7"),
            ("FREQ=YEARLY;BYMONTHDAY=1", "YEARLY BYMONTHDAY=1"),
            ("FREQ=YEARLY;BYDAY=2SU", "YEARLY BYDAY=2SU"),
            ("FREQ=YEARLY;BYYEARDAY=100", "BYYEARDAY=100"),
            ("FREQ=WEEKLY;BYDAY=1MO", "WEEKLY BYDAY=1MO"),
            ("FREQ=WEEKLY;BYMONTH=6", "WEEKLY BYMONTH=6"),
            ("FREQ=DAILY;INTERVAL=2;BYDAY=MO", "DAILY BYDAY=MO"),
            ("FREQ=DAILY;BYHOUR=9,17", "BYHOUR=9,17"),
            ("FREQ=DAILY;BYHOUR=10", "BYHOUR=10"),
            ("FREQ=DAILY;BYHOUR=9;BYMINUTE=0", "BYMINUTE=0"),
            ("FREQ=DAILY;BYSECOND=30", "BYSECOND=30"),
            ("FREQ=MONTHLY;BYDAY=1MO;BYDAY=3MO", "BYDAY=3MO"),
            ("FREQ=DAILY;COUNT=3;COUNT=30", "COUNT=30"),
            ("FREQ=HOURLY", "FREQ=HOURLY"),
            ("FREQ=DAILY;INTERVAL=0", "INTERVAL=0"),
            ("BYDAY=MO", "no FREQ"),
            ("FREQ=WEEKLY;BYDAY=XX", "BYDAY=XX"),
            ("FREQ=WEEKLY;BYDAY=Ü", "BYDAY=Ü"),
        ] {
            assert_eq!(read(rule), Err(part.to_owned()), "{rule}");
        }
    }
}
