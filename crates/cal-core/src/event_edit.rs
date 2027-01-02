//! What an editor saves of an event (DESIGN-core-frontends.md §3.31).
//!
//! An editor holds an event, a series, or one occurrence of a series, and what you typed
//! can be meant for that occurrence alone, for it and all that follow, or for the whole
//! series. Each of them writes something else. The fields and the zones they stand in are
//! read before ([`crate::event_zone_form`]); here is what they come to.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::event_zone_form::PickedZone;
use crate::expansion::{Row, Series};
use crate::message::{key, Sentence};
use crate::occurrence_moves::{occurrences_along, SeriesMove};
use crate::rrule_parts::{at_most_once_a_day, parse_parts, part, rule_until_text, with_until};
use crate::series_split::{
    answered_tail, plan_series_split, slots_on_new_clock, SeriesFromCut, SeriesSplitPlan,
    SplitKind, TailOnNewClock, TailRecurrence, TailZoneAnswer,
};
use crate::series_tail::{
    moved_rule, new_series_recurrence, tail_series, NewStart, RuleField, RuleToMove, TailToWrite,
};
use crate::series_times::{exceptions_at_new_time, times_from_occurrence, EventTimes, SeriesClock};
use crate::wall_clock::until_through;
use crate::{
    device_zone, override_id, split_override_id, ColorLabelId, Event, EventRecurrence,
    MovedOccurrence, NewEvent, Reminder, ShiftRefusal, Zone, OVERRIDE_ID_MARKER,
};

/// An event as an editor leaves it.
#[derive(Clone, Debug)]
pub struct EditedEvent {
    /// The calendar chosen for it.
    pub calendar_id: String,
    pub title: String,
    pub location: String,
    pub description: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    /// The zones its start and its end are saved in.
    pub tzid: Option<String>,
    pub end_tzid: Option<String>,
    /// The zone its start was typed in; `None` for that of this device.
    pub typed_in: Option<String>,
    pub repeat: EditedRepeat,
    pub color_label: Option<ColorLabelId>,
    /// The reminders that go to its calendar.
    pub reminders: Vec<Reminder>,
    pub attendees: Vec<String>,
    /// Whether its guests are to be told, where that is a choice.
    pub notify: bool,
    /// You send its invitations yourself, as a file.
    pub by_file: bool,
}

impl EditedEvent {
    /// It as a new event, before anything of a file is added. `gone` are the occurrences a
    /// file has deleted.
    pub fn as_new(&self, gone: Vec<DateTime<Utc>>) -> NewEvent {
        let rule = self.repeat.rrule.as_deref().map(str::trim);
        let recurrence = rule.filter(|rule| !rule.is_empty()).map(|rule| {
            EventRecurrence::new(
                settled_end(rule, self.start, self.all_day, self.tzid.as_deref()),
                self.repeat.exceptions.clone().unwrap_or(gone),
            )
        });
        NewEvent {
            title: self.title.trim().to_owned(),
            description: text(&self.description),
            location: text(&self.location),
            start: self.start,
            end: self.end,
            all_day: self.all_day,
            recurrence,
            tzid: self.tzid.clone(),
            end_tzid: self.end_tzid.clone(),
            color_label: self.color_label.clone(),
            color_hex: None,
            reminders: self.reminders.clone(),
            sound: None,
            attendees: self.attendees.clone(),
            send_invitations: false,
            organizer: None,
            organized_elsewhere: false,
            uid_to_keep: None,
            keeps_invitation: false,
            invites_by_file: self.by_file,
            changed_occurrences: Vec::new(),
            key: None,
            resumes: None,
        }
    }
}

/// What was typed, `None` for nothing.
fn text(typed: &str) -> Option<String> {
    let typed = typed.trim();
    (!typed.is_empty()).then(|| typed.to_owned())
}

/// How an edited event repeats.
#[derive(Clone, Debug, Default)]
pub struct EditedRepeat {
    /// What the repeat field says; `None` for an event that does not repeat.
    pub rrule: Option<String>,
    /// Where you set that, if you did.
    pub set: Option<RuleSet>,
    /// What is deleted of it, where the editor holds that: a change of zone moved it.
    pub exceptions: Option<Vec<DateTime<Utc>>>,
    /// The zone it repeats in from now on, where that is another one.
    pub clock: Option<PickedZone>,
    /// What it became there. `None` where every occurrence keeps its moment.
    pub answer: Option<ZoneAnswer>,
    /// When the open occurrence begins since then.
    pub occurrence_start: Option<DateTime<Utc>>,
}

/// The start a rule was set at, of what the editor holds: it names its days from there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RuleSet {
    pub at: DateTime<Utc>,
    pub all_day: bool,
}

/// What a series became in another zone.
#[derive(Clone, Debug)]
pub struct ZoneAnswer {
    pub series: TailZoneAnswer,
    pub exceptions: Vec<DateTime<Utc>>,
}

/// An edit, and what it was made on.
#[derive(Clone, Copy, Debug)]
pub struct Editing<'a> {
    pub edited: &'a EditedEvent,
    /// What the editor was filled from: an event, a series, or the occurrence at `slot`.
    pub shown: &'a Event,
    pub slot: Option<DateTime<Utc>>,
    /// Its calendar tells the guests of this save.
    pub invites: bool,
    /// The calendar it comes from stores the end of a series as a date.
    pub ends_by_date: bool,
    pub device: Zone,
}

/// A series that is cut at one of its occurrences.
#[derive(Clone, Copy, Debug)]
pub struct Cut<'a> {
    pub series: &'a Event,
    /// The occurrences its provider keeps apart, changed and deleted ones.
    pub rows: &'a [Event],
    pub at: DateTime<Utc>,
    pub plan: &'a SeriesSplitPlan,
}

impl Cut<'_> {
    /// The series from there on, before anything is changed.
    pub fn stored(&self, device: Zone) -> Event {
        let rest = SeriesFromCut::of(&self.series.into(), self.plan, self.at, device);
        repeating(self.series, rest)
    }
}

/// A series, or a single event, as it is written over what stands there.
#[derive(Clone, Debug, PartialEq)]
pub struct Rewritten {
    pub event: Event,
    /// The copy the edit was made from: what differs from it was changed here.
    pub opened: Event,
    /// It as it was stored, from the occurrence on that is meant.
    pub was: Event,
    /// Where its changed occurrences stand then, if it stays in its calendar.
    pub moved: Vec<MovedOccurrence>,
}

/// How the repeat of a series is read for what is written.
struct Rewriting<'a> {
    series: &'a Event,
    plan: SeriesSplitPlan,
    cut: DateTime<Utc>,
    /// The start the edit is read against.
    opened: DateTime<Utc>,
    /// The start the rule was set at.
    set: Option<DateTime<Utc>>,
    start: DateTime<Utc>,
    /// All of the series is written anew from its own start, which is `cut`.
    is_whole: bool,
    refused: &'static str,
}

impl Editing<'_> {
    fn goes_elsewhere(&self) -> bool {
        self.edited.calendar_id != self.shown.calendar_id
    }

    fn times(&self) -> EventTimes {
        EventTimes {
            start: self.edited.start,
            end: self.edited.end,
        }
    }

    /// `base` with what the editor says of it, but not when it takes place.
    fn typed_over(&self, base: &Event) -> Event {
        let edited = self.edited;
        let keeps_colour = edited.color_label == base.color_label;
        Event {
            calendar_id: edited.calendar_id.clone(),
            title: edited.title.trim().to_owned(),
            location: text(&edited.location),
            description: text(&edited.description),
            reminders: edited.reminders.clone(),
            attendees: edited.attendees.clone(),
            color_label: edited.color_label.clone(),
            color_hex: base.color_hex.clone().filter(|_| keeps_colour),
            send_invitations: self.invites,
            invites_by_file: edited.by_file,
            ..base.clone()
        }
    }

    /// `event` when the editor says, by itself.
    fn at_its_times(&self, event: Event) -> Event {
        let edited = self.edited;
        Event {
            start: edited.start,
            end: edited.end,
            all_day: edited.all_day,
            tzid: edited.tzid.clone(),
            end_tzid: edited.end_tzid.clone(),
            recurrence: None,
            ..event
        }
    }

    /// The open occurrence alone.
    pub fn occurrence(&self) -> Event {
        self.at_its_times(self.typed_over(self.shown))
    }

    /// The open occurrence and all that follow, as a series of their own.
    ///
    /// Refused where their rule cannot move with their start (193).
    pub fn rest(&self, cut: &Cut<'_>) -> Result<Event, Sentence> {
        let answered = self.rest_in_its_new_zone(cut)?;
        let of = |series, plan: &SeriesSplitPlan, at, opened, is_whole| Rewriting {
            series,
            plan: plan.clone(),
            cut: at,
            opened,
            set: self.edited.repeat.set.map(|set| set.at),
            start: self.edited.start,
            is_whole,
            refused: "thisAndFutureShiftRefused",
        };
        let recurrence = self.rewritten(match &answered {
            Some((series, plan)) => of(series, plan, series.start, series.start, true),
            None => of(cut.series, cut.plan, cut.at, self.shown.start, false),
        })?;
        Ok(Event {
            recurrence,
            organizer: cut.series.organizer.clone(),
            organized_elsewhere: cut.series.organized_elsewhere,
            ..self.occurrence()
        })
    }

    /// The open occurrence and all that follow, where nothing is shown before it: that is
    /// the whole series (118).
    pub fn from_its_first(&self, cut: &Cut<'_>) -> Result<Rewritten, Sentence> {
        let was = cut.stored(self.device);
        let answered = self.rest_in_its_new_zone(cut)?;
        let series = answered.as_ref().map_or(&was, |(series, _)| series);
        let start = self.series_times(series).start;
        let of = |series, plan: &SeriesSplitPlan, at, is_whole| Rewriting {
            series,
            plan: self.owned(plan),
            cut: at,
            opened: at,
            set: self.rule_set_in(series),
            start,
            is_whole,
            refused: "thisAndFutureShiftRefused",
        };
        let recurrence = self.rewritten(match &answered {
            Some((series, plan)) => of(series, plan, series.start, true),
            None => Rewriting {
                series: cut.series,
                ..of(&was, cut.plan, cut.at, false)
            },
        })?;
        let rewritten = self.over(series, cut.series, &was, recurrence);
        let (on_clock, first) = match &answered {
            Some((series, _)) => (series, series.start),
            None => (cut.series, cut.at),
        };
        let is_whole = answered.is_some();
        Ok(self.with_its_occurrences(
            rewritten,
            (cut.series, cut.rows),
            (on_clock, first, is_whole),
        ))
    }

    /// The whole of `loaded`, a series or a single event. `rows` are the occurrences its
    /// provider keeps apart.
    ///
    /// It moves as "this and all following" from its own start does (198): with a new
    /// start, or as it becomes a series of days or gets a time of day, its rule moves with
    /// the date, and what was deleted of it stays deleted. Where nothing moved its repeat
    /// stays to the letter.
    pub fn whole(&self, loaded: &Event, rows: &[Event]) -> Result<Rewritten, Sentence> {
        let edited = self.edited;
        let series = self.in_its_new_zone(loaded);
        let start = self.series_times(&series).start;
        let set = self.rule_set_in(&series);
        let moves = start != series.start
            || edited.all_day != series.all_day
            || set.is_some_and(|at| at != start);
        let there = self.rows_in_its_new_zone(loaded, rows);
        let facts: Vec<_> = there.iter().map(Row::from).collect();
        // One that was changed on its own can stand for a slot before the first, which the
        // series has no longer. Nothing of the series is shown there.
        let first = Series::of(&series).map(|it| it.start - it.slot_margin());
        let is_of_it = |row: &Event| slot_of(row) >= first;
        let own = there.iter().filter(|row| is_of_it(row)).map(Row::from);
        let own: Vec<_> = own.collect();
        let plan = plan_series_split(&(&series).into(), series.start, &own, self.device);
        let plan = plan.filter(|plan| moves && plan.kind == SplitKind::Whole);
        let recurrence = match plan {
            Some(plan) => self.rewritten(Rewriting {
                series: &series,
                plan: self.owned(&plan),
                cut: series.start,
                opened: series.start,
                set,
                start,
                is_whole: true,
                refused: "seriesShiftRefused",
            })?,
            None => self.where_it_was(&series, &facts, start),
        };
        let rewritten = self.over(&series, loaded, loaded, recurrence);
        Ok(self.with_its_occurrences(rewritten, (loaded, rows), (&series, series.start, true)))
    }

    /// The repeat of a series whose days stay as they are: what was deleted of it is
    /// deleted at its new time of day as well. Another calendar gets it as a new series,
    /// with its real deletions (224, 259).
    fn where_it_was(
        &self,
        series: &Event,
        rows: &[Row<'_>],
        start: DateTime<Utc>,
    ) -> Option<EventRecurrence> {
        let edited = self.edited;
        let stored = series.recurrence.as_ref();
        let deleted = edited.repeat.exceptions.clone();
        let deleted = deleted.or_else(|| Some(stored?.exceptions.clone()));
        let written = Event {
            recurrence: Some(EventRecurrence::new(
                self.rule(series)?,
                deleted.unwrap_or_default(),
            )),
            tzid: edited.tzid.clone(),
            ..series.clone()
        };
        let repeats = match self.goes_elsewhere() && stored.is_some() {
            true => new_series_recurrence(&(&written).into(), rows, self.ends_by_date, self.device),
            false => written.recurrence,
        };
        let EventRecurrence {
            rrule, exceptions, ..
        } = repeats?;
        let clock = self.clock(edited.all_day || series.all_day, edited.tzid.as_deref());
        let exceptions = exceptions_at_new_time(&rrule, &exceptions, series.start, start, &clock);
        Some(EventRecurrence::new(rrule, exceptions))
    }

    /// The rule the whole event is saved with: its own as it is stored by now, unless the
    /// field says another one. One it did not have before ends through the day you typed,
    /// at the time and in the zone it is saved with (141a).
    fn rule(&self, stored: &Event) -> Option<String> {
        let typed = self.typed_rule()?;
        let edited = self.edited;
        Some(match rule_of(stored) {
            Some(own) if !self.is_another_rule(stored) => own.to_owned(),
            Some(_) => typed.to_owned(),
            None => settled_end(typed, edited.start, edited.all_day, edited.tzid.as_deref()),
        })
    }

    fn typed_rule(&self) -> Option<&str> {
        let rule = self.edited.repeat.rrule.as_deref()?.trim();
        (!rule.is_empty()).then_some(rule)
    }

    /// The rule the editor was filled with. A changed occurrence has none of its own.
    fn opened_rule<'a>(&'a self, series: &'a Event) -> Option<&'a str> {
        rule_of(self.shown).or_else(|| rule_of(series))
    }

    fn is_another_rule(&self, series: &Event) -> bool {
        self.typed_rule() != self.opened_rule(series)
    }

    /// `series` with what is written of it. `opened` is what the edit was made on.
    fn over(
        &self,
        series: &Event,
        opened: &Event,
        was: &Event,
        recurrence: Option<EventRecurrence>,
    ) -> Rewritten {
        let times = self.series_times(series);
        let mut event = Event {
            start: times.start,
            end: times.end,
            recurrence,
            ..self.at_its_times(self.typed_over(series))
        };
        let mut opened = opened.clone();
        if self.slot.is_some() && !is_override(self.shown) {
            keep_what_was_left_alone(&mut event, &mut opened, series, self.shown);
        }
        Rewritten {
            event,
            opened,
            was: was.clone(),
            moved: Vec::new(),
        }
    }

    /// `rewritten` with the places its changed occurrences get, unless it goes elsewhere.
    /// `was` is the series and its `rows`; what was edited is the same `on_clock`, from
    /// `first` on, which is its own start where `is_whole`.
    fn with_its_occurrences(
        &self,
        rewritten: Rewritten,
        (was, rows): (&Event, &[Event]),
        (on_clock, first, is_whole): (&Event, DateTime<Utc>, bool),
    ) -> Rewritten {
        if self.goes_elsewhere() {
            return rewritten;
        }
        let moved = SeriesMove {
            was,
            on_clock,
            minutes: self.moved_minutes(was),
            now: &rewritten.event,
            cut: first,
            whole: is_whole,
            ends_by_date: self.ends_by_date,
        };
        Rewritten {
            moved: occurrences_along(&moved, rows, self.device),
            ..rewritten
        }
    }

    /// When `series` begins and ends once the edit of the open occurrence is carried onto
    /// it, or the times of the editor where the series itself is open.
    fn series_times(&self, series: &Event) -> EventTimes {
        match self.slot {
            Some(_) => self.carried_onto(series, self.times(), self.edited.all_day),
            None => self.times(),
        }
    }

    fn carried_onto(&self, series: &Event, edited: EventTimes, all_day: bool) -> EventTimes {
        let typed_in = self.edited.typed_in.as_deref();
        times_from_occurrence(
            times_of(series),
            series.all_day,
            self.occurrence_times(),
            edited,
            &self.clock(all_day, zone_of(series)),
            typed_in.map_or(self.device, |zone| device_zone(Some(zone))),
        )
    }

    /// When the open occurrence was before the edit, where its new zone put it.
    fn occurrence_times(&self) -> EventTimes {
        let shown = times_of(self.shown);
        let moved = self.edited.repeat.occurrence_start;
        moved.map_or(shown, |start| shown.from(start))
    }

    /// The start the rule was set at, as that of `series`: it moved with the edit of the
    /// occurrence that was typed.
    fn rule_set_in(&self, series: &Event) -> Option<DateTime<Utc>> {
        let set = self.edited.repeat.set?;
        if self.slot.is_none() {
            return Some(set.at);
        }
        let times = self.times().from(set.at);
        Some(self.carried_onto(series, times, set.all_day).start)
    }

    /// When `series` begins once this is saved for all of it.
    pub(crate) fn start_of(&self, series: &Event) -> DateTime<Utc> {
        self.series_times(&self.in_its_new_zone(series)).start
    }

    /// The rule this writes for all of `series`, or for what follows `from_here`: the one of
    /// the field, moved to the new start.
    pub(crate) fn rule_shown(
        &self,
        series: &Event,
        from_here: bool,
    ) -> Result<Option<String>, ShiftRefusal> {
        let Some(rrule) = self.typed_rule() else {
            return Ok(None);
        };
        let series = &self.in_its_new_zone(series);
        let start = self.edited.start;
        let set = self.edited.repeat.set.map(|set| set.at);
        let moved = |from: DateTime<Utc>, opened, start| {
            let [from, opened] = [from, opened].map(|at| set.unwrap_or(at));
            self.moved_rule(rrule, series, [from, opened], start)
        };
        let whole = |set: Option<DateTime<Utc>>| {
            let from = set.unwrap_or(series.start);
            self.moved_rule(rrule, series, [from; 2], self.series_times(series).start)
        };
        match self.slot.filter(|_| from_here) {
            Some(slot) => moved(slot, self.shown.start, start),
            None => whole(self.rule_set_in(series)),
        }
        .map(Some)
    }

    /// `rrule`, which names the days of `series` from `from` on, for `start`. `opened` is the
    /// start it was read against.
    fn moved_rule(
        &self,
        rrule: &str,
        series: &Event,
        [from, opened]: [DateTime<Utc>; 2],
        start: DateTime<Utc>,
    ) -> Result<String, ShiftRefusal> {
        moved_rule(&RuleToMove {
            rrule,
            clock: self.clock(series.all_day, zone_of(series)),
            ends_by_date: self.ends_by_date,
            from,
            opened,
            to: NewStart {
                start,
                all_day: self.edited.all_day,
            },
            timed_zone: self.edited.tzid.as_deref(),
        })
    }

    fn clock<'a>(&self, all_day: bool, tzid: Option<&'a str>) -> SeriesClock<'a> {
        SeriesClock {
            all_day,
            tzid,
            device: self.device,
        }
    }

    /// `plan` for the series that is written: in another calendar it is a new one.
    fn owned(&self, plan: &SeriesSplitPlan) -> SeriesSplitPlan {
        match self.goes_elsewhere() {
            true => plan.clone().as_new_series(),
            false => plan.clone(),
        }
    }

    /// The repeat of what is written from a cut on: the rule the field shows, moved to the
    /// start that is written, and what was deleted.
    fn rewritten(&self, asked: Rewriting<'_>) -> Result<Option<EventRecurrence>, Sentence> {
        let edited = self.edited;
        let Rewriting { series, cut, .. } = asked;
        let to = NewStart {
            start: asked.start,
            all_day: edited.all_day,
        };
        let timed_zone = edited.tzid.as_deref();
        let is_set = asked.set.is_some() || self.is_another_rule(series);
        // It names the days the field showed, from the start it was set at.
        let from = [cut, asked.opened].map(|at| asked.set.unwrap_or(at));
        let moved = |rrule| self.moved_rule(rrule, series, from, asked.start);
        let written = || {
            let form = match self.typed_rule() {
                Some(rule) if is_set => Some(moved(rule)?),
                rule => rule.map(str::to_owned),
            };
            let field = RuleField {
                form,
                opened: self.opened_rule(series).map(str::to_owned),
                touched: is_set,
            };
            let asked = TailToWrite {
                master: series.into(),
                end_tzid: series.end_tzid.as_deref(),
                plan: &asked.plan,
                cut,
                to,
                opened: Some(asked.opened),
                rule: Some(&field),
                whole: asked.is_whole,
                timed_zone,
                ends_by_date: self.ends_by_date,
                elsewhere: self.goes_elsewhere(),
            };
            tail_series(&asked, self.device)
        };
        written().map(|series| series.recurrence).map_err(|why| {
            let refused = key(format!("dialogs.event.{}", asked.refused));
            let refused = refused.with("title", self.shown.title.as_str());
            refused.with("reason", why.reason())
        })
    }

    /// The series as it is in the zone chosen for it. What you typed is read against that:
    /// a start the new zone moved is not moved again.
    fn in_its_new_zone(&self, loaded: &Event) -> Event {
        let repeat = &self.edited.repeat;
        let (Some(clock), Some(stored)) = (&repeat.clock, &loaded.recurrence) else {
            return loaded.clone();
        };
        let (start, recurrence) = match &repeat.answer {
            None => (loaded.start, stored.clone()),
            Some(answer) => {
                let recurrence =
                    EventRecurrence::new(answer.series.rrule.clone(), answer.exceptions.clone());
                (answer.series.start, recurrence)
            }
        };
        Event {
            start,
            end: start + (loaded.end - loaded.start),
            recurrence: Some(recurrence),
            tzid: clock.tzid.clone(),
            end_tzid: clock.tzid.clone(),
            ..loaded.clone()
        }
    }

    fn moved_minutes(&self, stored: &Event) -> Option<i64> {
        let repeat = &self.edited.repeat;
        let answer = repeat.answer.as_ref().filter(|_| repeat.clock.is_some());
        let moved = answer.map(|answer| answer.series.moved_minutes);
        moved.filter(|_| stored.recurrence.is_some())
    }

    /// `rows` under the places their occurrences have in the new zone, so that none of them
    /// is taken for a deletion there.
    fn rows_in_its_new_zone(&self, loaded: &Event, rows: &[Event]) -> Vec<Event> {
        let repeat = &self.edited.repeat;
        let (Some(minutes), Some(clock), Some(stored)) = (
            self.moved_minutes(loaded),
            &repeat.clock,
            &loaded.recurrence,
        ) else {
            return rows.to_vec();
        };
        let stored = TailRecurrence {
            rrule: stored.rrule.clone(),
            exceptions: Vec::new(),
            tzid: loaded.tzid.clone(),
        };
        let slots = rows.iter().filter_map(slot_of);
        let moves = slots_on_new_clock(
            (&stored, loaded.start),
            clock.tzid.as_deref(),
            self.ends_by_date,
            minutes,
            slots,
        );
        let place = |row: &Event| {
            let (series, slot) = split_override_id(&row.id).ok()??;
            let (_, to) = moves.iter().find(|(from, _)| *from == slot)?;
            Some(override_id(series, *to))
        };
        let moved = rows.iter().map(|row| Event {
            id: place(row).unwrap_or_else(|| row.id.clone()),
            ..row.clone()
        });
        moved.collect()
    }

    /// The rest of a series in the zone chosen for it (K8): a series of its own that begins
    /// at the cut, and how that is written. `None` where it stays in its zone.
    fn rest_in_its_new_zone(
        &self,
        cut: &Cut<'_>,
    ) -> Result<Option<(Event, SeriesSplitPlan)>, Sentence> {
        let repeat = &self.edited.repeat;
        let Some(clock) = repeat.clock.as_ref() else {
            return Ok(None);
        };
        let rows: Vec<_> = cut.rows.iter().map(Row::from).collect();
        let asked = TailOnNewClock {
            master: cut.series.into(),
            rows: &rows,
            plan: cut.plan,
            cut: cut.at,
            tzid: clock.tzid.as_deref(),
            answer: repeat.answer.as_ref().map(|answer| &answer.series),
            counts_from_cut: false,
            ends_by_date: self.ends_by_date,
        };
        let Some(rest) = answered_tail(&asked, self.device) else {
            let failed = key("dialogs.event.thisAndFutureLoadFailed");
            return Err(failed.with("title", self.shown.title.as_str()));
        };
        let series = Event {
            end_tzid: clock.tzid.clone(),
            ..repeating(cut.series, rest.series)
        };
        Ok(Some((series, rest.plan)))
    }
}

/// The content of a series whose editor was filled from one of its occurrences, as a view
/// had drawn it: what you left alone is what the series has there by now. Written as the
/// editor has it, a save could undo what somebody else changed since the view was read.
///
/// `opened` gets what you did change as the editor showed it, so that the write sees where
/// somebody else changed the same thing. Both go under the version the occurrence was shown
/// with.
fn keep_what_was_left_alone(event: &mut Event, opened: &mut Event, series: &Event, shown: &Event) {
    fn merge<T: Clone>(was_left: bool, field: (&mut T, &mut T), series: &T, shown: &T) {
        match was_left {
            true => field.0.clone_from(series),
            false => field.1.clone_from(shown),
        }
    }
    let same_text = |typed: &Option<String>, shown: &Option<String>| {
        let text = |it: &Option<String>| it.as_deref().unwrap_or_default().trim().to_owned();
        text(typed) == text(shown)
    };
    let guests = |event: &Event| -> Vec<String> {
        let guests = event.attendees.iter();
        guests.map(|it| it.trim().to_lowercase()).collect()
    };
    let title = event.title.trim() == shown.title.trim();
    let description = same_text(&event.description, &shown.description);
    let location = same_text(&event.location, &shown.location);
    let reminders = are_the_same(&event.reminders, &shown.reminders);
    let attendees = are_the_same(&guests(event), &guests(shown));
    merge(
        title,
        (&mut event.title, &mut opened.title),
        &series.title,
        &shown.title,
    );
    merge(
        description,
        (&mut event.description, &mut opened.description),
        &series.description,
        &shown.description,
    );
    merge(
        location,
        (&mut event.location, &mut opened.location),
        &series.location,
        &shown.location,
    );
    merge(
        reminders,
        (&mut event.reminders, &mut opened.reminders),
        &series.reminders,
        &shown.reminders,
    );
    merge(
        attendees,
        (&mut event.attendees, &mut opened.attendees),
        &series.attendees,
        &shown.attendees,
    );
    event.etag.clone_from(&shown.etag);
    opened.etag.clone_from(&shown.etag);
}

/// In whichever order.
fn are_the_same<T: PartialEq>(these: &[T], those: &[T]) -> bool {
    these.len() == those.len()
        && these.iter().all(|it| those.contains(it))
        && those.iter().all(|it| these.contains(it))
}

/// `rrule`, which was typed for an event that did not repeat before: while an editor is open
/// such a rule ends on a day, `{day}T235959Z`, and it is saved as ending through that day at
/// the time and in the zone it starts in (141a, D3).
pub fn settled_end(rrule: &str, start: DateTime<Utc>, all_day: bool, tzid: Option<&str>) -> String {
    let day = || {
        let (_, parts) = parse_parts(rrule).ok()?;
        let day = part(&parts, "UNTIL")?.to_ascii_uppercase();
        let day = day.strip_suffix("T235959Z")?.to_owned();
        chrono::NaiveDate::parse_from_str(&day, "%Y%m%d").ok()
    };
    match day().filter(|_| !all_day && at_most_once_a_day(rrule)) {
        Some(day) => {
            let end = until_through(day, rrule, start, all_day, tzid);
            with_until(rrule, &rule_until_text(end))
        }
        None => rrule.to_owned(),
    }
}

/// Whether what is saved stands where it stood. An all-day event is the days it names,
/// whichever midnight they are written as (95).
pub fn stands_where_it_was(was: &Event, now: &Event) -> bool {
    let is_same = |was_at: DateTime<Utc>, at: DateTime<Utc>| {
        crate::same_slot(was_at, at, was.all_day && now.all_day)
    };
    is_same(was.start, now.start)
        && is_same(was.end, now.end)
        && was.all_day == now.all_day
        && was.tzid == now.tzid
        && was.end_tzid == now.end_tzid
}

/// The rule an event repeats by.
pub(crate) fn rule_of(event: &Event) -> Option<&str> {
    let rule = event.recurrence.as_ref()?.rrule.as_str();
    (!rule.is_empty()).then_some(rule)
}

/// The place in its series a row stands for.
pub(crate) fn slot_of(row: &Event) -> Option<DateTime<Utc>> {
    let (_, slot) = split_override_id(&row.id).ok()??;
    Some(slot)
}

pub(crate) fn is_override(event: &Event) -> bool {
    event.id.contains(OVERRIDE_ID_MARKER)
}

fn times_of(event: &Event) -> EventTimes {
    EventTimes {
        start: event.start,
        end: event.end,
    }
}

/// The zone a series repeats in.
fn zone_of(series: &Event) -> Option<&str> {
    series
        .tzid
        .as_deref()
        .filter(|_| series.recurrence.is_some())
}

pub(crate) fn repeating(series: &Event, from: SeriesFromCut) -> Event {
    let TailRecurrence {
        rrule,
        exceptions,
        tzid,
    } = from.repeats;
    Event {
        start: from.start,
        end: from.end,
        recurrence: Some(EventRecurrence::new(rrule, exceptions)),
        tzid,
        ..series.clone()
    }
}

#[cfg(test)]
#[path = "event_edit_tests.rs"]
mod tests;
