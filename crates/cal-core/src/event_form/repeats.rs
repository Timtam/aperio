//! How an event repeats in its form. The rule of a stored series moves with its start, so what
//! the fields show is what a save writes: a series that was on Mondays and begins on a
//! Tuesday now is on Tuesdays.

use super::*;
use crate::event_edit::{EditedEvent, Editing};
use crate::event_repeat::{EndClock, RepeatGiven};
use crate::expansion::{last_occurrence_day, Series};
use crate::recurrence_summary::{repeat_words, RecurrenceSummaryQuestion};
use crate::series_shift::ShiftRefusal;
use crate::series_times::EventTimes;
use crate::wall_clock::clock_of;

/// The repeat as its fields show it.
pub(super) struct ShownRepeat {
    pub repeat: EventRepeat,
    /// Why it does not move with its start.
    pub refused: Option<ShiftRefusal>,
}

impl<'a> Form<'a> {
    /// The series a save writes the rule of, where one is stored.
    pub(super) fn repeating_row(&self) -> Option<&'a Event> {
        self.given.series().filter(|row| rule_of(row).is_some())
    }

    pub(super) fn shown_repeat(&self) -> ShownRepeat {
        let row = self.repeating_row();
        let row = row.filter(|_| !self.is_one_occurrence() && !self.is_as_received());
        let from_here = self.held.scope == EditScope::ThisAndFuture;
        let moved = row.and_then(|row| {
            let from_here = from_here && self.given.slot().is_some();
            self.edit(|editing| editing.rule_shown(row, from_here))
        });
        let unmoved = |refused| ShownRepeat {
            repeat: self.held.repeat.clone(),
            refused,
        };
        match moved {
            Some(Ok(Some(rrule))) => ShownRepeat {
                repeat: (self.held.repeat).moved_to(&rrule, self.end_clock().as_ref()),
                refused: None,
            },
            Some(Err(why)) => unmoved(Some(why)),
            Some(Ok(None)) | None => unmoved(None),
        }
    }

    /// `asked` with the edit a save would make now. A start nobody can read yet counts as it
    /// was before, and one the clock skips as one on the day it names.
    fn edit<T>(&self, asked: impl FnOnce(&Editing<'_>) -> T) -> Option<T> {
        let shown = self.given.shown()?;
        let edited: EditedEvent = self.edited(self.times_so_far(shown));
        Some(asked(&Editing {
            edited: &edited,
            shown,
            slot: self.given.slot(),
            invites: false,
            ends_by_date: self.given.from().is_some_and(|it| it.ends_by_date),
            device: self.given.device(),
        }))
    }

    fn times_so_far(&self, shown: &Event) -> EventTimes {
        let [start, end] = self
            .held
            .times
            .on_their_days(self.held.all_day, self.given.device());
        let start = start.unwrap_or_else(|| self.noted_start(shown));
        EventTimes {
            start,
            end: end.unwrap_or(start + (shown.end - shown.start)),
        }
    }

    /// The start its rule was set at, or the one it opened with.
    fn noted_start(&self, shown: &Event) -> DateTime<Utc> {
        let set = self.held.set.map(|set| set.at);
        set.or(self.opened_start()).unwrap_or(shown.start)
    }

    /// When what the rule is written for begins: the whole series, where an occurrence is open.
    fn written_start(&self) -> Option<DateTime<Utc>> {
        let whole = self.whole_series();
        self.edit(|editing| match whole {
            Some(series) => editing.start_of(series),
            None => editing.edited.start,
        })
    }

    /// The clock the end of a stored series is read on. One that is not stored as a series
    /// ends on the day you type, until it is saved.
    pub(super) fn end_clock(&self) -> Option<EndClock> {
        self.repeating_row()?;
        let view = self.zone_view()?;
        let all_day = self.held.all_day;
        Some(EndClock {
            start: self.written_start()?,
            all_day,
            tzid: if all_day {
                view.start.zone
            } else {
                view.rule_zone
            },
            device: self.given.device.clone(),
        })
    }

    pub(super) fn repeat_given(&self) -> RepeatGiven {
        let takes = self.calendar().map(|calendar| calendar.recurrence.clone());
        RepeatGiven {
            first: self.first_day(),
            clock: self.end_clock(),
            takes: takes.unwrap_or_default(),
        }
    }

    /// The day its rule starts on.
    pub(super) fn first_day(&self) -> NaiveDate {
        let typed = self.held.times.days_typed()[0];
        // A rule chosen while the start is half typed is noted where that was (`repeating`).
        let [start, _] = (self.held.times).on_their_days(self.held.all_day, self.given.device());
        let is_noted = start.is_none() && self.repeating_row().is_some();
        let typed = typed.filter(|_| self.whole_series().is_none() && !is_noted);
        let written = || Some(self.day_on_its_clock(self.written_start()?));
        typed.or_else(written).unwrap_or(self.given.today)
    }

    /// The day `at` is on the clock of the stored series. Where whole days became times, or
    /// the other way round, it is the day here.
    fn day_on_its_clock(&self, at: DateTime<Utc>) -> NaiveDate {
        let row = self.repeating_row();
        let is_timed = !self.held.all_day && row.is_some_and(|row| !row.all_day);
        let clock = match self.zone_view().filter(|_| is_timed) {
            Some(view) => clock_of(view.rule_zone.as_deref()).0,
            None => self.given.device(),
        };
        clock.wall(at).date()
    }

    /// The form with another repeat. It begins with the fields as they show it, and says its
    /// days from the present start on.
    pub(super) fn repeating(&self, change: EventRepeatChange) -> (EventForm, Message) {
        let mut next = self.held.clone();
        let ShownRepeat {
            repeat: shown,
            refused,
        } = self.shown_repeat();
        let changed = shown.clone().with(change, &self.repeat_given());
        // What is chosen already, also where its rule says more than its fields. One they show
        // as none, or that is to be chosen again, counts by what it says.
        let is_told = refused.is_none() && shown.frequency.is_some();
        let as_it_was = EventRepeat {
            rrule: match is_told {
                true => shown.rrule.clone(),
                false => changed.rrule.clone(),
            },
            ..changed.clone()
        };
        if as_it_was == shown {
            return (next, Message::default());
        }
        next.repeat = changed;
        if let Some(shown) = self.repeating_row().and(self.given.shown()) {
            let [start, _] =
                (self.held.times).on_their_days(self.held.all_day, self.given.device());
            next.set = start.map_or(
                Some(self.held.set.unwrap_or(RuleSet {
                    at: self.noted_start(shown),
                    all_day: shown.all_day,
                })),
                |at| {
                    Some(RuleSet {
                        at,
                        all_day: self.held.all_day,
                    })
                },
            );
        }
        let switched = self.switched(next);
        let words = self
            .of(&switched.form)
            .repeat_clock_words(switched.repeat_clock);
        (switched.form, words)
    }

    /// Its rule in words, where its fields cannot hold all of it. They would show another one.
    pub(super) fn repeat_beyond_fields(&self, shown: &ShownRepeat) -> Option<Message> {
        let rrule = shown.repeat.rrule.as_deref()?;
        if shown.repeat.is_whole() {
            return None;
        }
        let Some(row) = self.repeating_row() else {
            // Not stored yet, its days are those you type: at noon and on UTC a day of the
            // rule is a day of the calendar.
            let noon = self.first_day().and_hms_opt(12, 0, 0)?;
            return Some(self.rule_words(&Series {
                start: noon.and_utc(),
                rrule,
                exceptions: &[],
                all_day: false,
                tzid: None,
            }));
        };
        let clock = self.end_clock()?;
        let exceptions = row.recurrence.as_ref().map(|it| it.exceptions.as_slice());
        let series = Series {
            start: clock.start,
            rrule,
            exceptions: exceptions.unwrap_or_default(),
            all_day: row.all_day,
            tzid: clock.tzid.as_deref(),
        };
        Some(self.rule_words(&series))
    }

    /// The rule of `row` in words. Empty where it has none.
    pub(super) fn stored_words(&self, row: &Event) -> Message {
        let Some(stored) = &row.recurrence else {
            return Message::default();
        };
        self.rule_words(&Series {
            start: row.start,
            rrule: &stored.rrule,
            exceptions: &stored.exceptions,
            all_day: row.all_day,
            tzid: row.tzid.as_deref(),
        })
    }

    pub(super) fn rule_words(&self, series: &Series<'_>) -> Message {
        let device = self.given.device();
        let clock = match series.all_day {
            true => device,
            false => clock_of(series.tzid).0,
        };
        let day = |day: NaiveDate| day.format("%Y-%m-%d").to_string();
        repeat_words(&RecurrenceSummaryQuestion {
            rrule: series.rrule.to_owned(),
            start: day(clock.wall(series.start).date()),
            last_day: last_occurrence_day(series, device).map(day),
        })
    }
}
