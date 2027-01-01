//! An event let go on a day, or on a time of it (DESIGN-event-time-zone.md, 3.2: E13, K1,
//! K6), alone or with its whole series.

use cal_zone::WallPolicy;
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Timelike, Utc};
use serde::Deserialize;

use crate::day_drag::dropped_on_day;
use crate::message::{key, Sentence, Slot};
use crate::question::{Ahead, Choices, Question};
use crate::series_shift::{shift_series, SeriesShift, ShiftRefusal};
use crate::series_times::{carried_end, EventTimes, SeriesClock};
use crate::{Event, Zone};

/// Where an event was let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct DropPlace {
    /// A day of this device.
    pub day: NaiveDate,
    /// The minute of it, where the day was shown by its hours: its start goes there. `None`
    /// for the day alone, where it keeps its time of day.
    #[serde(default)]
    pub minute: Option<u32>,
}

impl DropPlace {
    /// An all-day event has no time to place. Making a timed one of it is more than a drag
    /// can mean.
    fn minute_of(&self, event: &Event) -> Option<u32> {
        self.minute.filter(|_| !event.all_day)
    }

    /// When `event` takes place there, as long as it was; `None` where it is there already.
    pub fn times_of(&self, event: &Event, device: Zone) -> Option<EventTimes> {
        let shown = device.wall(event.start);
        let is_then = |minute| minute == shown.hour() * 60 + shown.minute();
        let minute = self.minute_of(event);
        if shown.date() == self.day && minute.is_none_or(is_then) {
            return None;
        }
        let times = EventTimes {
            start: event.start,
            end: event.end,
        };
        let Some(minute) = minute else {
            let tzid = event.tzid.as_deref();
            let there = dropped_on_day(times, event.all_day, tzid, self.day, device);
            return Some(there);
        };
        let wall = NaiveDateTime::from(self.day) + Duration::minutes(minute.into());
        let start = device.to_utc(wall, WallPolicy::Rfc5545)?;
        Some(times.from(start))
    }

    /// `series` with every occurrence moved as far as `shown` is, the one that was let go
    /// here, and where that one starts then.
    ///
    /// How far is read off that row on the clock of the series, where its rule is read. Read
    /// off this device's, the series would be an hour off wherever the two change their
    /// clocks on different days. On a day alone it moves by the days it was dragged (K6): in
    /// such a week the row can then show on another day here than it was let go on.
    pub fn moved_series(
        &self,
        series: &Event,
        shown: &Event,
        ends_by_date: bool,
        device: Zone,
    ) -> Result<(Event, DateTime<Utc>), ShiftRefusal> {
        let repeat = series.recurrence.as_ref();
        let repeat = repeat.ok_or(ShiftRefusal::Unreadable)?;
        let clock = SeriesClock {
            all_day: series.all_day,
            tzid: series.tzid.as_deref(),
            device,
        };
        // A day, or an occurrence that is one, names no time.
        let has_time = [series, shown]
            .iter()
            .all(|it| self.minute_of(it).is_some());
        let there = self.times_of(shown, device).filter(|_| has_time);
        let time = there.map(|there| there.start);
        let days = match time {
            Some(there) => clock.days_between(shown.start, there),
            None => (self.day - device.wall(shown.start).date()).num_days(),
        };
        let start = clock.moved(series.start, days, time);
        let has_new_time = start != clock.moved(series.start, days, None);
        let end = match series.all_day {
            true => clock.moved(series.end, days, None),
            false => start + (series.end - series.start),
        };

        // Its end is settled on its own calendar first, so that it moves as one (D4).
        let rrule = carried_end(&repeat.rrule, series.start, &clock, ends_by_date);
        let until = clock.moved_until(&rrule, series.start, start);
        let first = clock.day(series.start);
        let by = i32::try_from(days).map_err(|_| ShiftRefusal::Unreadable)?;
        let rrule = match shift_series(&rrule, first, by, has_new_time, until.as_deref()) {
            SeriesShift::Shifted { rrule } => rrule,
            SeriesShift::Refused { reason } => return Err(reason),
        };
        // Each exception moves like the occurrence it cancels, so the two still meet.
        let time = (has_new_time || series.all_day).then_some(start);
        let along = |at: DateTime<Utc>| clock.moved(at, days, time);
        let mut moved = Event {
            start,
            end,
            ..series.clone()
        };
        if let Some(repeat) = &mut moved.recurrence {
            repeat.rrule = rrule;
            repeat.exceptions = repeat.exceptions.iter().copied().map(along).collect();
        }
        Ok((moved, along(shown.start)))
    }

    /// That `event` went there and starts at `landed` now.
    ///
    /// On a day alone it keeps the time of day of its own clock, which can be another one on
    /// this device, in rare weeks also another day (K1): then it says when it starts here.
    pub fn moved_words(&self, event: &Event, landed: DateTime<Utc>, device: Zone) -> Sentence {
        let (before, now) = (device.wall(event.start), device.wall(landed));
        let minute = |at: NaiveDateTime| (at.hour(), at.minute());
        let is_as_shown = now.date() == self.day && minute(now) == minute(before);
        let word = if self.minute_of(event).is_some() {
            "eventMovedToTime"
        } else if event.all_day || is_as_shown {
            let said = key("views.eventMovedToDay").with("title", event.title.as_str());
            return said.with("date", Slot::Date { date: self.day });
        } else {
            "eventMovedToDayNowAt"
        };
        key(format!("views.{word}"))
            .with("title", event.title.as_str())
            .with("date", Slot::Date { date: now.date() })
            .with("time", now.time())
    }
}

/// How much of a series goes with the occurrence that was dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Along {
    Occurrence,
    Series,
}

impl Choices for Along {
    const QUESTION: &'static str = "along";
    const ALL: &'static [Self] = &[Self::Occurrence, Self::Series];

    fn id(self) -> &'static str {
        match self {
            Self::Occurrence => "occurrence",
            Self::Series => "series",
        }
    }
}

/// How much of the series `title` goes along: a drag cannot say it. Where the whole of it
/// cannot go there, it says why, and offers the occurrence alone. `is_last`: nothing else is
/// asked after it.
pub fn ask_along(title: &str, refused: Option<ShiftRefusal>, is_last: bool) -> Question {
    let of = |word: &str| key(format!("dialogs.moveScope.{word}"));
    let one = Along::Occurrence.choice(of("occurrence"));
    let question = match refused {
        Some(why) => {
            let text = of("refusedMessage").with("title", title);
            Along::ask(of("title"), text.with("reason", why.reason())).or(one)
        }
        None => Along::ask(of("title"), of("message").with("title", title))
            .or(one)
            .or(Along::Series.choice(of("series"))),
    };
    Question {
        then: is_last.then(Ahead::default),
        ..question
    }
}

/// That the series `title` stays where it is, where there is no occurrence to move instead.
pub fn stays_words(title: &str, why: ShiftRefusal) -> Sentence {
    key("dialogs.moveScope.refusedAnnouncement")
        .with("title", title)
        .with("reason", why.reason())
}

#[cfg(test)]
#[path = "event_drop_tests.rs"]
mod tests;
