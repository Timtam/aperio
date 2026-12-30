//! The zones of an event's start and end, and what a form becomes as one of them is chosen or
//! as something else puts its times on another clock.

use super::words::{clock_name, waits, zone_text};
use super::*;
use crate::event_zone_form::{
    choose_event_zone, event_zone_view, switch_event_zones, EdgeMoves, EdgeView, EventZoneDevice,
    EventZoneEditor, EventZoneForm, EventZoneInstants, EventZoneNow, EventZoneOpened,
    EventZoneSituation, EventZoneView, KeepMode, RepeatClock, ZoneAsk,
};
use crate::rrule_parts::split_until;
use crate::series_clock_change::{
    moved_slots, series_clock_change, ClockChangeAnswer, ClockChangeQuestion, ClockChangeRefusal,
    SeriesClockChange, SlotMoveQuestion,
};
use crate::OVERRIDE_ID_MARKER;

/// On which days a series goes on in another zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DaysKept {
    /// On those its rule names. Its occurrences move.
    AsTheRuleSays,
    /// On those its occurrences are on. Its rule names others.
    AsTheyAre,
    /// It stays in its zone. Only a save offers that, whose question can be left as well.
    ZoneStays,
}

impl Choices for DaysKept {
    const QUESTION: &'static str = "days";
    const ALL: &'static [Self] = &[Self::AsTheRuleSays, Self::AsTheyAre, Self::ZoneStays];

    fn id(self) -> &'static str {
        match self {
            Self::AsTheRuleSays => "rule",
            Self::AsTheyAre => "now",
            Self::ZoneStays => "keep",
        }
    }
}

/// A series that is to go on in another zone.
pub(super) struct ClockChange {
    pub change: SeriesClockChange,
    /// The series as it is, but for an end that was typed here.
    asked: ClockChangeQuestion,
    pub start: DateTime<Utc>,
    /// That end: it is a day, which no zone moves (141a, D3).
    typed_end: Option<String>,
    /// An occurrence of it is open.
    pub is_of_occurrence: bool,
}

/// The series there.
pub(super) struct Changed {
    pub start: DateTime<Utc>,
    pub rrule: String,
    exceptions: Vec<DateTime<Utc>>,
    moved_minutes: i64,
}

impl ClockChange {
    pub fn rrule(&self) -> &str {
        &self.asked.rrule
    }

    pub fn to_zone(&self) -> Option<&str> {
        self.asked.to_tzid.as_deref()
    }

    pub fn as_rule(&self) -> Result<Changed, ClockChangeRefusal> {
        self.read(&self.change.as_rule)
    }

    pub fn as_now(&self) -> Result<Changed, ClockChangeRefusal> {
        self.read(&self.change.as_now)
    }

    fn read(&self, answer: &ClockChangeAnswer) -> Result<Changed, ClockChangeRefusal> {
        let ClockChangeAnswer::Changed {
            rrule,
            start,
            exceptions,
            moved_minutes,
        } = answer
        else {
            let ClockChangeAnswer::Refused { reason } = answer else {
                unreachable!()
            };
            return Err(*reason);
        };
        let end = self.typed_end.iter().map(|end| format!(";{end}"));
        Ok(Changed {
            start: instant(start).unwrap_or(self.start),
            rrule: rrule.clone() + &end.collect::<String>(),
            exceptions: exceptions.iter().filter_map(|at| instant(at)).collect(),
            moved_minutes: *moved_minutes,
        })
    }

    /// What it becomes where there is nothing to ask. None where you are to choose.
    fn unasked(&self) -> Result<Option<Changed>, ClockChangeRefusal> {
        let now = self.as_now();
        if !self.change.asks {
            return now.map(Some);
        }
        match (now, self.as_rule()) {
            (Err(why), Err(_)) => Err(why),
            _ => Ok(None),
        }
    }

    /// What it becomes by itself, or by an answer.
    pub fn decided(&self, answers: &crate::question::Answers) -> Option<Changed> {
        if let Ok(Some(changed)) = self.unasked() {
            return Some(changed);
        }
        match DaysKept::answered(answers)? {
            DaysKept::AsTheRuleSays => self.as_rule().ok(),
            DaysKept::AsTheyAre => self.as_now().ok(),
            DaysKept::ZoneStays => None,
        }
    }
}

fn instant(text: &str) -> Option<DateTime<Utc>> {
    let at = DateTime::parse_from_rfc3339(text).ok()?;
    Some(at.with_timezone(&Utc))
}

pub(super) fn view_of(view: &EventZoneView, edge: ZoneEdge) -> &EdgeView {
    match edge {
        ZoneEdge::Start => &view.start,
        ZoneEdge::End => &view.end,
    }
}

/// A form after a change that can put its times on other clocks.
pub(super) struct Switched {
    pub form: EventForm,
    pub moves: EdgeMoves,
    /// Which clock its start is on since it repeats, or no longer does.
    pub repeat_clock: Option<RepeatClock>,
    /// What its series became in another zone does not count any more.
    pub drops_answer: bool,
    /// Zones that were chosen and do not count here.
    pub unapplied: Vec<ZoneEdge>,
}

impl<'a> Form<'a> {
    /// The row a save writes over: the occurrence, or the one that has the rule.
    pub(super) fn stored_row(&self) -> Option<&'a Event> {
        let shown = self.given.shown();
        match self.is_one_occurrence() {
            true => shown,
            false => self.given.series().or(shown),
        }
    }

    fn opened_zones(&self) -> Option<EventZoneOpened> {
        match self.given.file() {
            Some(item) => Some(item.into()),
            None => self.stored_row().map(Into::into),
        }
    }

    fn situation(&self) -> EventZoneSituation {
        EventZoneSituation {
            editor: EventZoneEditor {
                is_edit: self.given.shown().is_some(),
                is_occurrence: self.given.slot().is_some(),
                scope: self.held.scope,
                imported: self.given.file().is_some(),
                read_only: self.is_content_locked(),
            },
            opened: self.opened_zones(),
            calendar: self.calendar().map(FormCalendar::zones),
            now: EventZoneNow {
                rrule: self.held.repeat.rrule.clone(),
                all_day: self.held.all_day,
                calendar_moved: self.goes_elsewhere(),
            },
        }
    }

    pub(super) fn zone_form(&self) -> EventZoneForm {
        let device = self.given.device();
        let times = &self.held.times;
        let at = |edge| times.read(edge, device).at().map(|at| at.to_rfc3339());
        let EventZoneSituation {
            editor,
            opened,
            calendar,
            now,
        } = self.situation();
        EventZoneForm {
            editor,
            opened,
            calendar,
            now,
            device: EventZoneDevice {
                zone: self.given.device.clone(),
            },
            instants: EventZoneInstants {
                start_at: at(ZoneEdge::Start),
                end_at: at(ZoneEdge::End),
                start_carried: times.start.is_carried,
                end_carried: times.end.is_carried,
                baseline_start: self.opened_start().map(|at| at.to_rfc3339()),
            },
            state: self.held.zones.clone(),
        }
    }

    /// When the stored event begins, or where an answer put it since.
    pub(super) fn opened_start(&self) -> Option<DateTime<Utc>> {
        let shown = self.given.shown()?;
        let answered = self.held.answered.as_ref();
        Some(answered.map_or(shown.start, |answered| answered.opened))
    }

    pub(super) fn zone_view(&self) -> Option<EventZoneView> {
        event_zone_view(&self.zone_form())
    }

    /// `next` on the clocks its times are on by now.
    pub(super) fn switched(&self, next: EventForm) -> Switched {
        let to = self.of(&next).situation();
        let Some(switched) = switch_event_zones(&self.zone_form(), &to) else {
            return Switched {
                form: next,
                moves: EdgeMoves::default(),
                repeat_clock: None,
                drops_answer: false,
                unapplied: Vec::new(),
            };
        };
        let mut form = next;
        form.times = form.times.moved(&switched.moves, self.given.device());
        form.zones = switched.state;
        Switched {
            form,
            moves: switched.moves,
            repeat_clock: switched.repeat_clock,
            drops_answer: switched.drops_answer,
            unapplied: switched.unapplied,
        }
    }

    /// Another part of the series is meant. What its rest or all of it became in another zone
    /// does not count for one occurrence alone: that has its times back (H11).
    pub(super) fn in_scope(&self, to: EditScope) -> (EventForm, Message) {
        let mut next = self.held.clone();
        next.scope = to;
        let mut switched = self.switched(next);
        let kept = self.held.unanswered.as_deref();
        let kept = kept.filter(|_| switched.drops_answer);
        if let Some(kept) = kept {
            let keep = match self.held.all_day {
                true => KeepMode::WallTimes,
                false => KeepMode::Instants,
            };
            let device = self.given.device();
            switched = self.switched(EventForm {
                scope: to,
                times: kept.times.on_clocks_of(&self.held.times, keep, device),
                repeat: kept.repeat.clone(),
                set: kept.set,
                answered: None,
                unanswered: None,
                ..self.held.clone()
            });
        }
        let words = self.scope_words(&switched, kept.is_some());
        (switched.form, words)
    }

    /// The zone `pick` at `edge`.
    pub(super) fn in_zone(
        &self,
        edge: ZoneEdge,
        pick: &EdgePick,
        said: &Said,
    ) -> Result<(EventForm, Message), Halt> {
        let view = self.zone_view();
        let wait = view.as_ref().and_then(|view| view_of(view, edge).wait);
        if let Some(wait) = wait {
            return Err(refused(waits(edge, wait)));
        }
        let Some(chosen) = choose_event_zone(&self.zone_form(), edge, pick) else {
            return Err(refused(
                zone_text("keepsZoneSave").with("edge", words::title(edge)),
            ));
        };
        if chosen.unchanged {
            return Ok((self.held.clone(), self.unchanged_words(edge)));
        }
        let mut next = self.held.clone();
        next.times = next.times.moved(&chosen.moves, self.given.device());
        next.zones = chosen.state.clone();
        let change = chosen.ask.as_ref().and_then(|ask| self.clock_change(ask));
        let Some(change) = change else {
            let words = self.picked_words(edge, &chosen, &next, None);
            return Ok((next, words));
        };
        if let Err(why) = change.unasked() {
            let reason = words::refusal(why, change.to_zone());
            let why = zone_text("announce.refused").with("edge", words::title(edge));
            return Err(refused(why.with("reason", reason)));
        }
        let Some(changed) = change.decided(&said.answers) else {
            let keep = key("dialogs.seriesTimeZone.question.keep");
            let question = change.question().or_leave(keep);
            let question = question.left_with(self.unchanged_words(edge));
            return Err(Halt::Ask(last(question)));
        };
        let next = self.answered(next, &change, changed);
        let words = self.picked_words(edge, &chosen, &next, Some(&change));
        Ok((next, words))
    }

    /// The series in the zone `ask` puts it in, as the form has it now. None where its start
    /// stands for no moment yet.
    pub(super) fn clock_change(&self, ask: &ZoneAsk) -> Option<ClockChange> {
        let shown = self.shown_repeat();
        let rrule = shown.repeat.rrule.as_deref()?;
        let (without_end, end) = split_until(rrule);
        let end = end.filter(|_| ask.typed_end);
        let whole = self.whole_series();
        let start = match whole {
            Some(series) => self.series_start(series),
            None => self
                .held
                .times
                .read(ZoneEdge::Start, self.given.device())
                .at()?,
        };
        let asked = ClockChangeQuestion {
            rrule: end.map_or(rrule.to_owned(), |_| without_end),
            start: start.to_rfc3339(),
            exceptions: self.exceptions().iter().map(DateTime::to_rfc3339).collect(),
            from_tzid: ask.from_tzid.clone(),
            to_tzid: ask.to_tzid.clone(),
            ends_by_date: self.given.from().is_some_and(|it| it.ends_by_date),
        };
        Some(ClockChange {
            change: series_clock_change(&asked)?,
            asked,
            start,
            typed_end: end.map(str::to_owned),
            is_of_occurrence: whole.is_some(),
        })
    }

    /// The whole series, where one of its occurrences is open.
    pub(super) fn whole_series(&self) -> Option<&'a Event> {
        let is_whole = self.given.slot().is_some() && self.held.scope == EditScope::Series;
        self.given.series().filter(|_| is_whole)
    }

    /// When all of `series` begins, or where an answer put that.
    pub(super) fn series_start(&self, series: &Event) -> DateTime<Utc> {
        let answered = self.held.answered.as_ref();
        answered.map_or(series.start, |answered| answered.start)
    }

    /// What is deleted of the series.
    fn exceptions(&self) -> &[DateTime<Utc>] {
        if let Some(answered) = &self.held.answered {
            return &answered.exceptions;
        }
        let stored = match self.given.file() {
            Some(item) => item.recurrence.as_ref(),
            None => self.stored_row().and_then(|row| row.recurrence.as_ref()),
        };
        stored.map_or(&[], |stored| &stored.exceptions)
    }

    /// `next`, which is on its new clocks already, as `changed` has the series there. An end
    /// goes along with its start.
    pub(super) fn answered(
        &self,
        mut next: EventForm,
        change: &ClockChange,
        changed: Changed,
    ) -> EventForm {
        let device = self.given.device();
        let before = next.times.read(ZoneEdge::Start, device).at();
        let start = self.placed(change, &changed, before);
        if let Some(before) = before {
            next.times = next.times.shifted(start - before, device);
        }
        if self.given.slot().is_some() && next.unanswered.is_none() {
            next.unanswered = Some(Box::new(Unanswered {
                times: self.held.times.clone(),
                repeat: self.held.repeat.clone(),
                set: self.held.set,
            }));
        }
        let moved = next.answered.as_ref().map_or(0, |it| it.moved_minutes);
        next.answered = Some(ZoneAnswered {
            start: changed.start,
            rrule: changed.rrule.clone(),
            exceptions: changed.exceptions,
            moved_minutes: moved + changed.moved_minutes,
            opened: start,
        });
        next.set = Some(RuleSet {
            at: start,
            all_day: next.all_day,
        });
        let clock = self.of(&next).end_clock();
        next.repeat = next.repeat.moved_to(&changed.rrule, clock.as_ref());
        next
    }

    /// When the open event begins once its series is in its new zone.
    fn placed(
        &self,
        change: &ClockChange,
        changed: &Changed,
        before: Option<DateTime<Utc>>,
    ) -> DateTime<Utc> {
        let Some(at) = before.filter(|_| change.is_of_occurrence) else {
            return changed.start;
        };
        // Its first one is its start. One that was changed on its own keeps its time.
        let shown = self.given.shown();
        if at == change.start {
            return changed.start;
        }
        if shown.is_some_and(|shown| shown.id.contains(OVERRIDE_ID_MARKER)) {
            return at;
        }
        let asked = &change.asked;
        let moved = moved_slots(&SlotMoveQuestion {
            rrule: asked.rrule.clone(),
            start: asked.start.clone(),
            from_tzid: asked.from_tzid.clone(),
            to_tzid: asked.to_tzid.clone(),
            ends_by_date: asked.ends_by_date,
            moved_minutes: changed.moved_minutes,
            slots: vec![at.to_rfc3339()],
        });
        let moved = moved.and_then(|moved| instant(&moved.first()?.to));
        moved.unwrap_or(at)
    }

    /// The zone its start or its end is in, where that is not what this device shows.
    pub(super) fn other_clock(&self, edge: ZoneEdge) -> Option<String> {
        let clock = self.held.times.clock(edge);
        self.is_other_clock(clock).then(|| clock_name(clock))
    }

    pub(super) fn is_other_clock(&self, clock: &crate::event_zone_form::EdgeClock) -> bool {
        let device = self.given.device();
        crate::typed_times::zone_of(clock, device).name() != device.name()
    }
}
