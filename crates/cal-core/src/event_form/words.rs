//! What a form says of its zones and its times.

use std::collections::BTreeSet;

use chrono::NaiveDateTime;

use super::zones::{view_of, ClockChange, DaysKept, Switched};
use super::*;
use crate::event_zone_form::{
    EdgeClock, EdgeMoves, KeepMode, ReadOnlyReason, RepeatClock, ZoneChosen, ZoneFormKind,
    ZoneSaveRefusal, ZoneWait,
};
use crate::message::{Sentence, Slot};
use crate::recurrence_summary::repeat_days;
use crate::series_clock_change::{ClockChangeAnswer, ClockChangeRefusal};
use crate::wall_clock::{clock_of, parse_time};
use crate::zone_list::zone_city;
use crate::zone_picker::zone_entry;

pub(super) fn zone_text(name: &str) -> Sentence {
    event_text(&format!("zone.{name}"))
}

fn announce(name: &str) -> Sentence {
    zone_text(&format!("announce.{name}"))
}

fn of_series(name: &str) -> Sentence {
    key(format!("dialogs.seriesTimeZone.{name}"))
}

pub(super) fn title(edge: ZoneEdge) -> Sentence {
    match edge {
        ZoneEdge::Start => zone_text("startTitle"),
        ZoneEdge::End => zone_text("endTitle"),
    }
}

/// A zone as a sentence names it.
pub(super) fn zone_name(zone: Option<&str>) -> String {
    zone_city(clock_of(zone).0.name())
}

/// The zone of a clock that is not the one of this device.
pub(super) fn clock_name(clock: &EdgeClock) -> String {
    match clock {
        EdgeClock::Device => String::new(),
        EdgeClock::Zone { tzid } => zone_name(tzid.as_deref()),
    }
}

/// A clock, or `else_device` for the one of this device.
fn clock_slot(clock: &EdgeClock, else_device: Sentence) -> Slot {
    match clock {
        EdgeClock::Device => else_device.into(),
        EdgeClock::Zone { .. } => clock_name(clock).into(),
    }
}

/// Why a zone cannot be chosen yet (138a).
pub(super) fn waits(edge: ZoneEdge, wait: ZoneWait) -> Sentence {
    let why = match wait {
        ZoneWait::Start => announce("saveStartFirst"),
        ZoneWait::Times => announce("validTimesFirst"),
    };
    why.with("edge", title(edge))
}

/// Why a series cannot go on in `zone`.
pub(super) fn refusal(why: ClockChangeRefusal, zone: Option<&str>) -> Sentence {
    let said = key(format!("dialogs.moveScope.refusal.{}", why.word()));
    match why {
        ClockChangeRefusal::SkippedTime => said.with("clock", zone_name(zone)),
        _ => said,
    }
}

/// "Wednesday, June 24, 09:00"
fn moment(at: NaiveDateTime) -> Sentence {
    let day = Slot::Named { named: at.date() };
    key("dates.namedTime")
        .with("day", day)
        .with("time", at.time())
}

/// Both, the day of the end only where it is another one.
pub(super) fn range(start: NaiveDateTime, end: NaiveDateTime) -> Sentence {
    let until: Slot = match start.date() == end.date() {
        true => end.time().into(),
        false => moment(end).into(),
    };
    key("views.timeRange")
        .with("start", moment(start))
        .with("end", until)
}

/// Which days `rrule` is on, for a series that starts on `day`.
fn days(rrule: &str, day: NaiveDate) -> Message {
    let days = repeat_days(rrule, &day.format("%Y-%m-%d").to_string());
    days.unwrap_or_else(|| of_series("question.ownDays").into())
}

pub(super) fn not_storable(zone: &str, is_to_read: bool) -> Sentence {
    let said = match is_to_read {
        true => zone_text("notStorableReadOnly"),
        false => zone_text("notStorable"),
    };
    said.with("clock", zone_name(Some(zone)))
}

pub(super) fn end_zone_refused(is_to_read: bool) -> Sentence {
    match is_to_read {
        true => zone_text("endZoneRefusedReadOnly"),
        false => zone_text("endZoneRefused"),
    }
}

/// Why a save cannot write the zones.
pub(super) fn not_saved(why: &ZoneSaveRefusal, is_to_read: bool) -> Sentence {
    match why {
        ZoneSaveRefusal::NotStorable { zone, .. } => not_storable(zone, is_to_read),
        ZoneSaveRefusal::EndZone => end_zone_refused(is_to_read),
        ZoneSaveRefusal::KeepsZone { edge } => {
            zone_text("keepsZoneSave").with("edge", title(*edge))
        }
    }
}

/// Why a series cannot stay in `zone` either, in part of a sentence.
pub(super) fn why_not_kept(why: &ZoneSaveRefusal, zone: Option<&str>) -> Sentence {
    let because = |word: &str| zone_text(&format!("keepRuleZone.why.{word}"));
    match why {
        ZoneSaveRefusal::NotStorable {
            edge: ZoneEdge::End,
            zone: end,
        } if zone_name(Some(end)) != zone_name(zone) => {
            because("not_storable_end").with("zone", zone_name(Some(end)))
        }
        ZoneSaveRefusal::NotStorable { .. } => because("not_storable"),
        ZoneSaveRefusal::EndZone => because("end_zone"),
        ZoneSaveRefusal::KeepsZone { .. } => because("keeps_zone"),
    }
}

impl ClockChange {
    /// Which days of the week it goes on with there.
    pub(super) fn question(&self) -> Question {
        let zone = self.to_zone();
        let clock = zone_name(zone);
        let on_clock = |at: DateTime<Utc>| clock_of(zone).0.wall(at);
        let day = |text: &str| text.parse::<NaiveDate>().unwrap_or_default();
        let before = day(&self.change.start_day_before);
        let after = day(&self.change.start_day_after);
        let first = |days: Message| Slot::First { first: days };
        let days_now = days(self.rrule(), before);
        let start = on_clock(self.start);
        let (message, start_day) = match self.is_of_occurrence {
            true => (
                "question.messageOfSeries",
                Slot::NamedDate {
                    named_date: start.date(),
                },
            ),
            false => (
                "question.message",
                Slot::Named {
                    named: start.date(),
                },
            ),
        };
        let start = key("dates.namedTime")
            .with("day", start_day)
            .with("time", start.time());
        let mut text = Message::from(
            of_series(message)
                .with("clock", clock.as_str())
                .with("start", start)
                .with("days", days_now.clone()),
        );
        let mut choices = Vec::new();
        let mut reasons = Vec::<Slot>::new();
        let on_days =
            |changed: &super::zones::Changed| days(&changed.rrule, on_clock(changed.start).date());
        match self.as_rule() {
            Ok(changed) => {
                // Weeks that are skipped can take a start that is off its days by one.
                let skips = matches!(&self.change.as_rule, ClockChangeAnswer::Changed { rrule, .. }
                    if crate::rrule_parts::interval_of(rrule) > 1);
                let moved = match skips && changed.start == self.start {
                    true => 0,
                    false => (before - after).num_days(),
                };
                let label = match moved {
                    0 => of_series("question.asRule"),
                    _ => {
                        let way = if moved < 0 { "Earlier" } else { "Later" };
                        let count = u32::try_from(moved.unsigned_abs()).unwrap_or(u32::MAX);
                        of_series(&format!("question.asRule{way}")).with("count", count)
                    }
                };
                let label = label.with("days", first(on_days(&changed)));
                choices.push(DaysKept::AsTheRuleSays.choice(label));
            }
            Err(why) => {
                let reason = refusal(why, zone);
                let refused = of_series("question.refused.rule").with("days", first(days_now));
                text = text.then(refused.with("reason", reason.clone()));
                reasons.push(reason.into());
            }
        }
        match self.as_now() {
            Ok(changed) => {
                let label = of_series("question.asNow").with("days", first(on_days(&changed)));
                choices.push(DaysKept::AsTheyAre.choice(label));
            }
            Err(why) => {
                let reason = refusal(why, zone);
                text = text.then(of_series("question.refused.now").with("reason", reason.clone()));
                if reasons.first() != Some(&reason.clone().into()) {
                    reasons.push(reason.into());
                }
            }
        }
        if choices.is_empty() {
            let none = of_series("question.messageNone").with("clock", clock);
            let mut reasons = reasons.into_iter();
            let all = match (reasons.next(), reasons.next()) {
                (Some(one), None) => one,
                (Some(one), Some(two)) => of_series("question.twoReasons")
                    .with("one", one)
                    .with("two", two)
                    .into(),
                _ => Slot::from(""),
            };
            text = none.with("reasons", all).into();
        }
        let named = match choices.is_empty() {
            true => of_series("question.titleNone"),
            false => of_series("question.title"),
        };
        // Each of the answers moves something, so the first focus is on neither (138a).
        let question = Question {
            leaves_first: true,
            ..DaysKept::ask(named, text)
        };
        choices.into_iter().fold(question, Question::or)
    }
}

impl Form<'_> {
    /// The date and the time at `edge`, where they stand for a moment.
    fn day_and_time(&self, edge: ZoneEdge) -> Option<NaiveDateTime> {
        let times = &self.held.times;
        times.read(edge, self.given.device()).at()?;
        let typed = times.edge(edge);
        let day = crate::parse_day_key(&typed.date).ok()?;
        Some(day.and_time(parse_time(&typed.time)?))
    }

    fn time_words(&self, edge: ZoneEdge) -> Option<Sentence> {
        self.day_and_time(edge).map(moment)
    }

    fn times_words(&self) -> Option<Sentence> {
        let start = self.day_and_time(ZoneEdge::Start)?;
        Some(range(start, self.day_and_time(ZoneEdge::End)?))
    }

    /// `with` the times, or `without` where they stand for no moment.
    fn or_typed(&self, with: Sentence, without: Sentence) -> Sentence {
        match self.times_words() {
            Some(times) => with.with("times", times),
            None => without,
        }
    }

    fn are_on_one_clock(&self) -> bool {
        self.held.times.start_clock == self.held.times.end_clock
    }

    /// The zone at `edge` as the list has it.
    pub(super) fn zone_entry(&self, edge: ZoneEdge) -> Option<Sentence> {
        let view = self.zone_view()?;
        let shown = view_of(&view, edge);
        let at = self.held.times.read(edge, self.given.device()).at();
        Some(zone_entry(
            shown.zone.as_deref(),
            view.kind,
            at.unwrap_or_else(|| self.some_time_today()),
        ))
    }

    /// A moment for what is asked of a zone while its field names none.
    pub(super) fn some_time_today(&self) -> DateTime<Utc> {
        let noon = self.given.today.and_hms_opt(12, 0, 0).unwrap_or_default();
        noon.and_utc()
    }

    pub(super) fn unchanged_words(&self, edge: ZoneEdge) -> Message {
        let said = announce("unchanged").with("edge", title(edge));
        let entry = self.zone_entry(edge);
        entry.map_or_else(Message::default, |entry| said.with("entry", entry).into())
    }

    /// What the zone picked at `edge` did. `next` is the form since, and `change` what became
    /// of a series.
    pub(super) fn picked_words(
        &self,
        edge: ZoneEdge,
        chosen: &ZoneChosen,
        next: &EventForm,
        change: Option<&ClockChange>,
    ) -> Message {
        let after = self.of(next);
        let Some(view) = after.zone_view() else {
            return Message::default();
        };
        let clock = &view_of(&view, edge).clock;
        let none = || of_series("noOwnZone");
        let picked = announce("picked").with("edge", title(edge));
        let mut said = Message::from(picked.with("clock", clock_slot(clock, none())));
        if let Some(follower) = chosen.follower {
            let edge = title(follower);
            said = said.then(match clock {
                EdgeClock::Device => announce("followedNoOwnZone").with("edge", edge),
                EdgeClock::Zone { .. } => announce("followed")
                    .with("edge", edge)
                    .with("clock", clock_name(clock)),
            });
        }
        let is_series = view.kind == ZoneFormKind::Series && self.whole_series().is_none();
        let device = self.given.device();
        let start = |form: &Form<'_>| form.held.times.read(ZoneEdge::Start, device).at();
        let has_moved = change.is_some() && start(self) != start(&after);
        let moved = after.moved_words(has_moved, is_series, &chosen.moves);
        said = said.then(moved.map(Message::from).unwrap_or_default());
        let answered = next.answered.as_ref().zip(change);
        if let Some((answered, change)) = answered.filter(|_| start(&after).is_some()) {
            let now = days(&answered.rrule, after.first_day());
            if now != days(change.rrule(), self.first_day()) {
                said = said.then(announce("repeats").with("days", now));
            }
        }
        said
    }

    /// Whether the times went on to another moment, or show the same one on another clock.
    fn moved_words(&self, has_moved: bool, is_series: bool, moves: &EdgeMoves) -> Option<Sentence> {
        let start = self.time_words(ZoneEdge::Start).filter(|_| has_moved);
        if let Some(start) = start {
            let said = match is_series {
                true => announce("startMoved"),
                false => announce("startMovedEvent"),
            };
            return Some(said.with("start", start));
        }
        let (edge, keep) = match (&moves.start, &moves.end) {
            (Some(start), Some(end)) => {
                let are_kept = [start, end].iter().all(|it| it.keep == KeepMode::Instants);
                let same = match is_series {
                    true => announce("sameInstantSeries"),
                    false => announce("sameInstantEvent"),
                };
                let with = if are_kept { same } else { announce("typed") };
                return Some(self.or_typed(with, announce("typedNoTimes")));
            }
            (Some(start), None) => (ZoneEdge::Start, start.keep),
            (None, Some(end)) => (ZoneEdge::End, end.keep),
            (None, None) => return None,
        };
        let Some(time) = self.time_words(edge) else {
            return Some(announce("typedEdgeNoTime"));
        };
        let said = announce(match (keep, edge) {
            (KeepMode::WallTimes, ZoneEdge::Start) => "typedStart",
            (KeepMode::WallTimes, ZoneEdge::End) => "typedEnd",
            (KeepMode::Instants, ZoneEdge::Start) => "sameInstantStart",
            (KeepMode::Instants, ZoneEdge::End) => "sameInstantEnd",
        });
        Some(said.with("time", time))
    }

    /// Which clock the times are on since it repeats, or no longer does (H2).
    pub(super) fn repeat_clock_words(&self, clock: Option<RepeatClock>) -> Message {
        let Some(clock) = clock else {
            return Message::default();
        };
        let turns = |name: &str| match clock {
            RepeatClock::Device => zone_text(&format!("repeatOff{name}")),
            RepeatClock::Utc => {
                zone_text(&format!("repeatOnStart{name}")).with("clock", zone_name(None))
            }
        };
        if self.are_on_one_clock() {
            return self.or_typed(turns(""), turns("Typed")).into();
        }
        let alone = match clock {
            RepeatClock::Device => "Start",
            RepeatClock::Utc => "Only",
        };
        let said = match self.time_words(ZoneEdge::Start) {
            Some(time) => turns(alone).with("time", time),
            None => turns(&format!("{alone}Typed")),
        };
        said.into()
    }

    /// What another part of the series brought along. `has_times_back`: those of before its
    /// zone was changed.
    pub(super) fn scope_words(&self, switched: &Switched, has_times_back: bool) -> Message {
        let after = self.of(&switched.form);
        let mut said = Message::default();
        let Some(view) = after.zone_view() else {
            return said;
        };
        let Switched {
            moves, unapplied, ..
        } = switched;
        let is_moved = |edge: ZoneEdge| match edge {
            ZoneEdge::Start => moves.start.is_some(),
            ZoneEdge::End => moves.end.is_some(),
        };
        let edges = [ZoneEdge::Start, ZoneEdge::End].into_iter();
        let named = edges.filter(|edge| is_moved(*edge) || unapplied.contains(edge));
        let named: Vec<_> = named
            .map(|edge| (edge, after.zone_slot(&view, edge)))
            .collect();
        let picked = |edge: Sentence, clock: &Slot| {
            announce("picked")
                .with("edge", edge)
                .with("clock", clock.clone())
        };
        let tells_times = !after.held.all_day
            && !has_times_back
            && (moves.start.is_some() || moves.end.is_some());
        match named.as_slice() {
            [(_, start), (_, end)] if start == end => {
                said = said.then(picked(zone_text("bothTitle"), start));
                if tells_times {
                    let on_clock = announce("timesOnClock");
                    said = said.then(after.or_typed(on_clock, announce("timesOnClockTyped")));
                }
            }
            each => {
                for (edge, clock) in each {
                    said = said.then(picked(title(*edge), clock));
                    if tells_times && is_moved(*edge) {
                        said = said.then(after.on_clock_words(*edge));
                    }
                }
            }
        }
        if has_times_back {
            said = said.then(after.times_back_words());
        }
        let was_single = self.zone_view().map(|view| view.kind) == Some(ZoneFormKind::Single);
        let state = &switched.form.zones;
        let picks = unapplied.iter().map(|edge| match edge {
            ZoneEdge::Start => &state.start,
            ZoneEdge::End => &state.end,
        });
        let picks = picks.map(|edge| edge.chosen.as_ref().and_then(|it| it.tzid.as_deref()));
        for zone in picks.collect::<BTreeSet<_>>() {
            said = said.then(match zone {
                None if was_single => {
                    announce("unappliedNoZone").with("choice", of_series("noOwnZone"))
                }
                _ => announce("unapplied").with("clock", zone_name(zone)),
            });
        }
        if !unapplied.is_empty() && view.read_only == Some(ReadOnlyReason::Occurrence) {
            said = said.then(announce("occurrenceWhy"));
        }
        if after.leaves_rule_behind() {
            said = said.then(event_text("recurrence.notHere"));
        }
        said
    }

    /// A rule that was changed for more than one occurrence does not count for this one.
    fn leaves_rule_behind(&self) -> bool {
        let stored = self.repeating_row().and_then(rule_of).map(str::trim);
        self.is_one_occurrence() && stored != self.held.repeat.rrule.as_deref()
    }

    /// What a sentence calls the zone at `edge`.
    fn zone_slot(&self, view: &crate::event_zone_form::EventZoneView, edge: ZoneEdge) -> Slot {
        let shown = view_of(view, edge);
        if let Some(name) = crate::zone_picker::unreadable_name(shown.zone.as_deref()) {
            return crate::zone_picker::unreadable(&name, view.kind).into();
        }
        clock_slot(&shown.clock, of_series("noOwnZone"))
    }

    fn on_clock_words(&self, edge: ZoneEdge) -> Sentence {
        match (self.time_words(edge), edge) {
            (None, _) => announce("edgeOnClockTyped"),
            (Some(time), ZoneEdge::Start) => announce("startOnClock").with("time", time),
            (Some(time), ZoneEdge::End) => announce("endOnClock").with("time", time),
        }
    }

    fn times_back_words(&self) -> Sentence {
        if self.held.all_day {
            return announce("daysBack").with("days", self.days_words());
        }
        if self.are_on_one_clock() {
            return self.or_typed(announce("timesBack"), announce("timesBackTyped"));
        }
        let [start, end] = [ZoneEdge::Start, ZoneEdge::End].map(|edge| self.time_words(edge));
        let (Some(start), Some(end)) = (start, end) else {
            return announce("timesBackTyped");
        };
        let clock = |edge| clock_slot(self.held.times.clock(edge), announce("deviceClock"));
        announce("timesBackTwoClocks")
            .with("start", start)
            .with("startClock", clock(ZoneEdge::Start))
            .with("end", end)
            .with("endClock", clock(ZoneEdge::End))
    }

    fn days_words(&self) -> Slot {
        let day = |day: Option<NaiveDate>| day.map(|named| Slot::Named { named });
        let [first, last] = self.held.times.days_typed();
        match (day(first), day(last)) {
            (Some(start), Some(end)) if start != end => key("views.timeRange")
                .with("start", start)
                .with("end", end)
                .into(),
            (Some(one), _) | (None, Some(one)) => one,
            (None, None) => Slot::from(""),
        }
    }
}
