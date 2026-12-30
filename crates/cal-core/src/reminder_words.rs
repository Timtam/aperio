//! Reminders in words: which one it is, for a row that is read and not edited, and what
//! stands under the title when one rings.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::message::{key, Message, Sentence, Slot};
use crate::ReminderKind;

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;

/// What a reminder is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum ItemKind {
    Event,
    Task,
}

impl ItemKind {
    /// The kind as its serde name says it, for the store.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::Task => "task",
        }
    }
}

/// "15 minutes before the start". On an all-day appointment the day and the time of day
/// it rings, as the planner reads one that came with it.
pub fn reminder_phrase(kind: &ReminderKind, of: ItemKind, all_day: bool) -> Message {
    let is_task = of == ItemKind::Task;
    let start = |minutes: i64| match minutes {
        1.. => counted(if is_task { "beforeDue" } else { "beforeStart" }, minutes),
        0 => key(if is_task {
            "reminders.kind.atDue"
        } else {
            "reminders.kind.atStart"
        }),
        _ => counted(if is_task { "afterDue" } else { "afterStart" }, minutes),
    };
    let sentence = match *kind {
        ReminderKind::Relative { minutes_before } if all_day => on_all_day(minutes_before),
        ReminderKind::Relative { minutes_before } => start(minutes_before),
        ReminderKind::Email { minutes_before } => {
            let when = reminder_phrase(&ReminderKind::Relative { minutes_before }, of, all_day);
            key("reminders.phrase.email").with("when", when)
        }
        ReminderKind::RelativeToEnd { minutes_before } => match minutes_before {
            1.. => counted("beforeEnd", minutes_before),
            0 => key("reminders.kind.atEnd"),
            _ => counted("afterEnd", minutes_before),
        },
        ReminderKind::Absolute { at } => key("reminders.phrase.absolute").with("when", at),
        ReminderKind::AppStart => key("reminders.kind.appStart"),
    };
    sentence.into()
}

/// "2 hours before the end", in the largest unit that leaves no rest.
fn counted(phrase: &str, minutes: i64) -> Sentence {
    let minutes = minutes.abs();
    let (unit, amount) = if minutes % DAY == 0 {
        ("days", minutes / DAY)
    } else if minutes % HOUR == 0 {
        ("hours", minutes / HOUR)
    } else {
        ("minutes", minutes)
    };
    let amount = key(format!("reminders.phrase.{unit}")).with("count", count(amount));
    key(format!("reminders.phrase.{phrase}")).with("amount", amount)
}

/// "1 day before, at 18:00". Whole days ring at the time the day starts in Aperio,
/// anything else counts from the midnight its day begins with.
fn on_all_day(minutes_before: i64) -> Sentence {
    let day = match (-minutes_before).div_euclid(DAY) {
        0 => key("reminders.kind.onTheDay"),
        days => key(format!(
            "reminders.phrase.{}",
            if days < 0 { "daysBefore" } else { "daysAfter" }
        ))
        .with("count", count(days.abs())),
    };
    let time = match (-minutes_before).rem_euclid(DAY) {
        0 => key("reminders.phrase.atDayStart"),
        clock => key("reminders.phrase.atClock")
            .with("time", format!("{:02}:{:02}", clock / HOUR, clock % HOUR)),
    };
    key("reminders.phrase.allDay")
        .with("day", day)
        .with("time", time)
}

fn count(amount: i64) -> Slot {
    Slot::Count(u32::try_from(amount).unwrap_or(u32::MAX))
}

/// Under the title of an appointment without a time: that it goes on all day, and from
/// which day to which where it has more than one.
pub fn all_day_words(first: NaiveDate, last: NaiveDate) -> Message {
    if first == last {
        return key("dialogs.reminders.allDay").into();
    }
    key("dialogs.reminders.allDayRange")
        .with("from", Slot::Day { day: first })
        .with("to", Slot::Day { day: last })
        .into()
}

/// Under the title of a reminder that rings only when Aperio starts, maybe days after
/// `at`: with the day.
pub fn late_words(at: DateTime<Utc>, all_day: bool) -> Message {
    if all_day {
        let days = Slot::Days { days: vec![at] };
        return key("dialogs.reminders.allDayOn").with("day", days).into();
    }
    key("dialogs.reminders.at").with("when", at).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;

    fn german(kind: ReminderKind, of: ItemKind, all_day: bool) -> String {
        let phrase = reminder_phrase(&kind, of, all_day);
        // English has every one of them as well.
        say("en", &phrase);
        say("de", &phrase)
    }

    fn relative(minutes_before: i64) -> ReminderKind {
        ReminderKind::Relative { minutes_before }
    }

    #[test]
    fn an_appointments_counts_from_its_start_in_the_largest_whole_unit() {
        for (minutes, said) in [
            (15, "15 Minuten vor Beginn"),
            (1, "1 Minute vor Beginn"),
            (90, "90 Minuten vor Beginn"),
            (120, "2 Stunden vor Beginn"),
            (1440, "1 Tag vor Beginn"),
            (0, "Zu Beginn"),
            (-30, "30 Minuten nach Beginn"),
        ] {
            assert_eq!(german(relative(minutes), ItemKind::Event, false), said);
            let mail = ReminderKind::Email {
                minutes_before: minutes,
            };
            let by_mail = format!("Per E-Mail: {said}");
            assert_eq!(german(mail, ItemKind::Event, false), by_mail);
        }
        let hour = reminder_phrase(&relative(60), ItemKind::Event, false);
        assert_eq!(say("en", &hour), "1 hour before the start");
    }

    #[test]
    fn a_tasks_counts_from_when_it_is_due() {
        for (minutes, said) in [
            (15, "15 Minuten vor Fälligkeit"),
            (0, "Bei Fälligkeit"),
            (-15, "15 Minuten nach Fälligkeit"),
        ] {
            assert_eq!(german(relative(minutes), ItemKind::Task, false), said);
        }
    }

    #[test]
    fn one_from_the_end_says_so() {
        for (minutes_before, said) in [
            (10, "10 Minuten vor dem Ende"),
            (0, "Zum Ende"),
            (-60, "1 Stunde nach dem Ende"),
        ] {
            let kind = ReminderKind::RelativeToEnd { minutes_before };
            // Also on an all-day appointment, whose end is a midnight.
            for all_day in [false, true] {
                assert_eq!(german(kind.clone(), ItemKind::Event, all_day), said);
            }
        }
    }

    #[test]
    fn an_all_day_appointments_is_a_day_and_a_time() {
        for (minutes, said) in [
            (0, "Am Tag selbst, zur Tagesstart-Uhrzeit"),
            (1440, "1 Tag vorher, zur Tagesstart-Uhrzeit"),
            (-2880, "2 Tage danach, zur Tagesstart-Uhrzeit"),
            // Six hours before midnight.
            (360, "1 Tag vorher, um 18:00"),
            (-540, "Am Tag selbst, um 09:00"),
            (-1450, "1 Tag danach, um 00:10"),
        ] {
            assert_eq!(german(relative(minutes), ItemKind::Event, true), said);
        }
    }

    #[test]
    fn a_fixed_time_and_the_next_start_of_the_app_are_named() {
        let at = "2026-12-01T08:30:00Z".parse().unwrap();
        let fixed = german(ReminderKind::Absolute { at }, ItemKind::Event, false);
        assert_eq!(fixed, "Am 1. Dezember 2026 um 08:30");
        let start = german(ReminderKind::AppStart, ItemKind::Task, false);
        assert_eq!(start, "Beim nächsten App-Start nach Fälligkeit");
    }

    #[test]
    fn what_rings_says_when_it_is() {
        let june = |day| NaiveDate::from_ymd_opt(2026, 6, day).unwrap();
        let one = all_day_words(june(24), june(24));
        assert_eq!([say("de", &one), say("en", &one)], ["Ganztägig", "All day"]);
        let three = all_day_words(june(24), june(26));
        assert_eq!(say("de", &three), "Ganztägig · 24. Juni bis 26. Juni");
        assert_eq!(say("en", &three), "All day · June 24 to June 26");
        let late = |all_day| late_words("2026-12-01T08:30:00Z".parse().unwrap(), all_day);
        assert_eq!(say("de", &late(false)), "1. Dezember 2026 um 08:30");
        assert_eq!(say("en", &late(false)), "December 1, 2026 at 08:30");
        assert_eq!(say("de", &late(true)), "1. Dezember 2026, ganztägig");
        assert_eq!(say("en", &late(true)), "December 1, 2026, all day");
    }
}
