//! A change of one copy of an appointment, carried to the others (`DESIGN-event-groups.md`,
//! stage 2).
//!
//! A group says that several events are one appointment. Whoever changes one of them and
//! forgets another has calendars that contradict each other.
//!
//! What travels is what the appointment is: its title, when and where it is, and what it
//! says. What belongs to a copy stays its own: its reminders above all, for whose sake many
//! a private copy exists, its colour, its calendar and its guests.
//!
//! A zone is never copied. Each copy is asked how it takes it: a series whose start came
//! onto another clock with its rule and its times ([`crate::group_zone_carry`]), everything else
//! as its own editor would take it ([`crate::zones_onto_copy`]). One that does not take it
//! gets the rest, and is named with the reason (146a).
//!
//! What is asked and said about it is [`crate::group_carry_words`].

use cal_zone::WallPolicy;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::attendee_notice::{cancellation_notice, AttendeeNotice, NoticeCalendar};
use crate::day_drag::dropped_on_day;
use crate::event_edit::{repeating, rule_of, stands_where_it_was, Cut};
use crate::event_zone_form::{device_default_zone, EventZoneCalendar, EventZoneDevice};
use crate::expansion::{Row, Series};
use crate::group_copy_zones::{zones_onto_copy, CopyOccurrence, CopyZones};
use crate::group_zone_carry::{
    instant_text, zone_carry, CopyFacts, SeriesFacts, ZoneCarry, ZoneCarryQuestion,
};
use crate::occurrence_moves::{occurrences_along, SeriesMove};
use crate::occurrence_pairs::{
    first_occurrence_from, kind_changed_onto, nearest_days, paired_occurrence, Placed, TimesOnClock,
};
use crate::series_split::{
    answered_tail, plan_series_split, SplitKind, TailOnNewClock, TailZoneAnswer,
};
use crate::series_tail::{tail_series, NewStart, TailSeries, TailToWrite};
use crate::series_times::{moved_on, EventTimes};
use crate::written_anew::{on_its_own, Brought, Here, Target};
use crate::{
    named_clock, occurrence_of, one_clock, CalendarZones, ClockChangeRefusal, Event,
    EventRecurrence, ShiftRefusal, Zone,
};

/// The zones of an event with a time of day, as its calendar stores them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CarriedZone {
    pub tzid: Option<String>,
    pub end_tzid: Option<String>,
}

impl CarriedZone {
    fn of(event: &Event) -> Self {
        Self {
            tzid: event.tzid.clone(),
            end_tzid: event.end_tzid.clone(),
        }
    }
}

/// What travels, in the order it is named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CarryField {
    StartZone,
    /// A value of its own (E7).
    EndZone,
    Title,
    Start,
    End,
    AllDay,
    Location,
    Description,
}

/// Why a copy does not get a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneCarryRefusal {
    /// It has no rule there, and the changed event is a series: the zone
    /// does not apply to it (K4).
    NotASeries,
    /// It is a series there, and the changed event is not (K4).
    ASeries,
    /// It is all-day there.
    AllDay,
    /// The reader holds it as an occurrence of a series it does not read
    /// (`zones_read_only`, H4): its zones are only read.
    ZonesReadOnly,
    /// Its occurrence is carved out of its series, whose calendar keeps no
    /// changed occurrence inside it: the event put in its place stands on
    /// the series' zones there (K9, E6), or on a new event's where it turns
    /// timed (K12).
    CarvedOut,
    /// Its occurrence stays inside its series, whose calendar keeps it on the
    /// series' zone (E11).
    OccurrenceZone,
    /// Its calendar cannot store the changed event's new start zone (E4).
    ZoneNotStorable,
    /// Its calendar cannot store the changed event's new end zone (E4).
    EndZoneNotStorable,
    /// Its calendar keeps no end zone of its own, and the copy would stand
    /// on two clocks (T4).
    EndZone,
    /// Its calendar cannot take a zone away, and the copy would lose one
    /// (H3).
    KeepsZone,
    /// Its occurrences are not on the series' days.
    OffPattern,
    /// Its rule cannot move by its shift; `rule` says why.
    RuleCannotMove,
}

/// Which occurrences a change is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "ts-export",
    derive(ts_rs::TS),
    ts(export, rename = "CarryReach")
)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// All of them, or a single event.
    Whole,
    /// The one its series has at `slot`, which names a day where `by_day` says so.
    Occurrence { slot: DateTime<Utc>, by_day: bool },
    /// That one and all that follow.
    From { slot: DateTime<Utc> },
}

/// A series that came onto another clock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct NewClock {
    /// As it stood, from the first occurrence on that is meant.
    pub stood: Event,
    /// Where that put its start. How far you moved it then is a change like any other.
    pub start: DateTime<Utc>,
    /// How far that moved each of its occurrences, in minutes of their clock.
    pub moved_minutes: i64,
}

/// What a save made of one copy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CopyChange {
    pub reach: Reach,
    /// As it stood; of the rest of a series, the occurrence it was opened at.
    pub before: Event,
    /// As it was saved.
    pub after: Event,
    pub clock: Option<NewClock>,
}

impl CopyChange {
    /// `answer` says where the occurrences of a series go in its new zone, which `stood` like
    /// that from the first one on that is meant.
    ///
    /// `None` where it came onto another clock without one, though it `needs_one`: how its
    /// copies would take that was never asked, and without it they got the times of another
    /// clock (137a).
    pub fn new(
        reach: Reach,
        (before, after): (Event, Event),
        stood: &Event,
        answer: Option<&TailZoneAnswer>,
        needs_one: bool,
    ) -> Option<Self> {
        let is_timed_series = |it: &Event| !it.all_day && rule_of(it).is_some();
        let is_on_another = is_timed_series(stood)
            && is_timed_series(&after)
            && !one_clock(stood.tzid.as_deref(), after.tzid.as_deref());
        let clock = answer.filter(|_| is_on_another).map(|answer| NewClock {
            stood: stood.clone(),
            start: answer.start,
            moved_minutes: answer.moved_minutes,
        });
        if is_on_another && needs_one && clock.is_none() {
            return None;
        }
        Some(Self {
            reach,
            before,
            after,
            clock,
        })
    }

    pub(crate) fn repeats(&self) -> bool {
        rule_of(&self.after).is_some()
    }

    fn became_series(&self) -> bool {
        self.repeats() && rule_of(&self.before).is_none()
    }
}

/// A change as it goes to the copies.
#[derive(Clone, Debug)]
pub struct Carrying<'a> {
    pub(crate) change: &'a CopyChange,
    /// What of it differs.
    pub(crate) fields: Vec<CarryField>,
    /// When it took place before you moved it.
    was: EventTimes,
    /// The zones it has now; none where it is all-day, or its calendar keeps none.
    pub(crate) zones: Option<CarriedZone>,
    device: &'a EventZoneDevice,
    here: Here,
}

/// Another copy, as it is now.
#[derive(Clone, Copy, Debug)]
pub struct OtherCopy<'a> {
    pub event: &'a Event,
    /// The occurrences its provider keeps apart, changed and deleted ones.
    pub rows: &'a [Event],
    pub target: &'a Target,
    /// Its calendar stores the end of a series as a date.
    pub ends_by_date: bool,
    /// Its calendar keeps a changed occurrence in its series.
    pub keeps_changed: bool,
    /// The occurrence is to leave its series all the same: its provider does not hold it there
    /// where it is to go.
    pub leaves: bool,
}

/// What a copy gets.
#[derive(Clone, Debug, PartialEq)]
pub struct CopyGets {
    pub write: Write,
    pub zones: ZonesTaken,
}

impl CopyGets {
    /// Who tells the guests of the copy, and of the changed occurrences that go along, what
    /// it gets. `told_by`: its calendar.
    pub fn notice(&self, told_by: &NoticeCalendar) -> AttendeeNotice {
        let (event, changed): (&Event, &[Event]) = match &self.write {
            Write::Nothing | Write::Stays(_) => return AttendeeNotice::None,
            Write::Over { event, .. } | Write::OfItsOwn { event, .. } => (event, &[]),
            Write::Rest { event, changed, .. } => (event, changed),
        };
        let all = std::iter::once(event).chain(changed);
        let notices: Vec<_> = all
            .map(|event| cancellation_notice(Some(told_by), &event.into()))
            .collect();
        // What reaches most of them, as all of it is written at once.
        [
            AttendeeNotice::Always,
            AttendeeNotice::Offer,
            AttendeeNotice::Silent,
            AttendeeNotice::ByFile,
        ]
        .into_iter()
        .find(|notice| notices.contains(notice))
        .unwrap_or(AttendeeNotice::None)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Write {
    /// It is all that already, or gets none of it.
    Nothing,
    Stays(Stays),
    /// The copy, or its occurrence, becomes `event`.
    Over {
        before: Box<Event>,
        event: Box<Event>,
    },
    /// Its occurrence at `slot`, known as `before`, becomes `event`, which is none of its
    /// series any more.
    OfItsOwn {
        slot: DateTime<Utc>,
        before: Box<Event>,
        event: Box<Event>,
    },
    /// It ends ahead of `cut`, and `event` goes on from there.
    Rest {
        cut: DateTime<Utc>,
        head_rule: String,
        event: Box<Event>,
        /// Its occurrences that were changed on their own and go along, and how many do not.
        changed: Vec<Event>,
        lost: u32,
    },
}

/// Why a copy stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stays {
    /// None of its occurrences stands for the changed one (K11).
    NoOccurrence,
    /// Its rule does not move with the new date or time (193).
    RuleCannotMove(ShiftRefusal),
    /// Nobody can read its rule.
    Unreadable,
}

/// How a copy takes the zones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZonesTaken {
    /// None travel to it, or it has them already.
    AsItIs,
    /// Its occurrences stand that many days later for it.
    Taken { days: i64 },
    /// It does not get them; `times_stay` where it keeps its times for that.
    Refused { why: ZoneRefused, times_stay: bool },
    /// It got a time of day, and stands on the zones a new event gets there (K12).
    OnDefault {
        zones: CarriedZone,
        why: ZoneRefused,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneRefused {
    pub reason: ZoneCarryRefusal,
    /// Of [`ZoneCarryRefusal::RuleCannotMove`].
    pub rule: Option<ClockChangeRefusal>,
}

/// A series on the clock the changed one came onto.
struct Moved {
    series: Event,
    rule: String,
    minutes: i64,
    days: i64,
}

fn times_of(event: &Event) -> EventTimes {
    EventTimes {
        start: event.start,
        end: event.end,
    }
}

fn placed(event: &Event) -> Placed {
    Placed {
        at: event.start,
        all_day: event.all_day,
    }
}

fn with_zones(event: Event, zones: Option<CarriedZone>) -> Event {
    match zones {
        Some(CarriedZone { tzid, end_tzid }) => Event {
            tzid,
            end_tzid,
            ..event
        },
        None => event,
    }
}

/// What `verdict` comes to, and the zones that are written for it.
fn taken(verdict: CopyZones) -> (ZonesTaken, Option<CarriedZone>) {
    let why = |reason| ZoneRefused { reason, rule: None };
    match verdict {
        CopyZones::Unchanged => (ZonesTaken::AsItIs, None),
        CopyZones::Changed { tzid, end_tzid } => (
            ZonesTaken::Taken { days: 0 },
            Some(CarriedZone { tzid, end_tzid }),
        ),
        CopyZones::Refused { reason } => {
            let refused = ZonesTaken::Refused {
                why: why(reason),
                times_stay: false,
            };
            (refused, None)
        }
        CopyZones::OnDefault {
            tzid,
            end_tzid,
            reason,
        } => {
            let zones = CarriedZone { tzid, end_tzid };
            let on_default = ZonesTaken::OnDefault {
                zones: zones.clone(),
                why: why(reason),
            };
            (on_default, Some(zones))
        }
    }
}

/// `before` as it is written over with `event`.
fn over(before: &Event, event: Event, zones: ZonesTaken) -> CopyGets {
    let write = match event == *before {
        true => Write::Nothing,
        false => Write::Over {
            before: Box::new(before.clone()),
            event: Box::new(event),
        },
    };
    CopyGets { write, zones }
}

/// The zones of a change before and after it, as they are compared.
///
/// A single event without one stands on this device's clock (E10). The zone it gets as it
/// becomes a series is the one it stood on already, or none where its calendar cannot store
/// that one or its zones are only read (22a, H4): no change of yours. Another one picked
/// there is.
fn zones_around(
    change: &CopyChange,
    (from, into): (&EventZoneCalendar, &EventZoneCalendar),
    device: &EventZoneDevice,
) -> (Option<CarriedZone>, Option<CarriedZone>) {
    let CopyChange { before, after, .. } = change;
    if let Some(clock) = &change.clock {
        let was = CarriedZone::of(&clock.stood);
        return (Some(was), Some(CarriedZone::of(after)));
    }
    let of = |event: &Event, calendar: &EventZoneCalendar| {
        let has_them = !event.all_day && calendar.time_zones != CalendarZones::NoZone;
        has_them.then(|| CarriedZone::of(event))
    };
    let (Some(was), Some(now)) = (of(before, from), of(after, into)) else {
        return (of(before, from), of(after, into));
    };
    if !change.became_series() || named_clock(device.zone.as_deref()).is_none() {
        return (Some(was), Some(now));
    }
    let is_read = before.zones_read_only && before.calendar_id == after.calendar_id;
    let given = match is_read {
        true => None,
        false => device_default_zone(Some(into), device).zone,
    };
    let edge = |was: Option<String>, now: Option<String>| {
        if named_clock(was.as_deref()).is_some() {
            (was, now)
        } else if one_clock(now.as_deref(), given.as_deref()) {
            (was.clone(), was)
        } else {
            (device.zone.clone(), now)
        }
    };
    let (tzid_was, tzid) = edge(was.tzid, now.tzid);
    let (end_was, end_tzid) = edge(was.end_tzid, now.end_tzid);
    let was = CarriedZone {
        tzid: tzid_was,
        end_tzid: end_was,
    };
    (Some(was), Some(CarriedZone { tzid, end_tzid }))
}

impl<'a> Carrying<'a> {
    /// `calendars`: the one the changed copy was in and the one it is in.
    pub fn new(
        change: &'a CopyChange,
        calendars: (&EventZoneCalendar, &EventZoneCalendar),
        device: &'a EventZoneDevice,
        here: Here,
    ) -> Self {
        let CopyChange {
            before,
            after,
            clock,
            ..
        } = change;
        let was = times_of(before);
        let was = clock.as_ref().map_or(was, |clock| was.from(clock.start));
        let (stood, zones) = zones_around(change, calendars, device);
        let edges = |of: &Option<CarriedZone>| {
            let of = of.clone();
            of.map(|it| [it.tzid, it.end_tzid])
        };
        // One side without zones is all-day, or in a calendar that keeps none.
        let another_zone = |edge: usize| match (edges(&stood), edges(&zones)) {
            (Some(was), Some(now)) => !one_clock(was[edge].as_deref(), now[edge].as_deref()),
            _ => false,
        };
        // A text nobody wrote is none: some providers store it empty.
        let differs = |one: &Option<String>, other: &Option<String>| {
            one.as_deref().unwrap_or_default() != other.as_deref().unwrap_or_default()
        };
        let changed = [
            (CarryField::StartZone, another_zone(0)),
            (CarryField::EndZone, another_zone(1)),
            (CarryField::Title, before.title != after.title),
            (CarryField::Start, was.start != after.start),
            (CarryField::End, was.end != after.end),
            (CarryField::AllDay, before.all_day != after.all_day),
            (
                CarryField::Location,
                differs(&before.location, &after.location),
            ),
            (
                CarryField::Description,
                differs(&before.description, &after.description),
            ),
        ];
        let fields = changed.into_iter().filter(|(_, is_changed)| *is_changed);
        Self {
            change,
            fields: fields.map(|(field, _)| field).collect(),
            was,
            zones,
            device,
            here,
        }
    }

    /// Nothing of it travels.
    pub fn is_nothing(&self) -> bool {
        self.fields.is_empty()
    }

    pub(crate) fn has(&self, field: CarryField) -> bool {
        self.fields.contains(&field)
    }

    pub(crate) fn has_other_times(&self) -> bool {
        use CarryField::{AllDay, End, Start};
        [Start, End, AllDay].into_iter().any(|it| self.has(it))
    }

    /// It was all-day, and is not any more.
    pub(crate) fn turns_timed(&self) -> bool {
        self.has(CarryField::AllDay) && !self.change.after.all_day
    }

    /// What `copy` gets of it.
    pub fn onto(&self, copy: &OtherCopy<'_>) -> CopyGets {
        let gets = match self.change.reach {
            Reach::Whole => self.whole(copy),
            Reach::Occurrence { slot, by_day } => {
                let slot = Placed {
                    at: slot,
                    all_day: by_day,
                };
                self.occurrence(copy, slot)
            }
            Reach::From { slot } => self.rest(copy, slot),
        };
        gets.unwrap_or_else(|why| CopyGets {
            write: Write::Stays(why),
            zones: ZonesTaken::AsItIs,
        })
    }

    /// The whole copy.
    fn whole(&self, copy: &OtherCopy<'_>) -> Result<CopyGets, Stays> {
        let own = copy.event;
        let texts = self.with_texts(own.clone());
        if self.change.clock.is_some() {
            return Ok(match self.on_its_clock(own, copy) {
                Ok(moved) => {
                    let event = self.with_texts(moved.series);
                    let event =
                        self.with_its_occurrences(copy, own.start, event, Some(moved.minutes));
                    over(own, event, ZonesTaken::Taken { days: moved.days })
                }
                Err(zones) => over(own, texts, zones),
            });
        }
        let mut verdict = self.verdict(own, None, copy);
        // No clock moved that a series could go with: a single's zone was changed.
        let is_series = rule_of(own).is_some();
        let came_with_it = self.has(CarryField::StartZone) && self.change.became_series();
        if verdict == CopyZones::Unchanged && came_with_it && is_series && !self.turns_timed() {
            let reason = ZoneCarryRefusal::ASeries;
            verdict = CopyZones::Refused { reason };
        }
        let (zones, to) = taken(verdict);
        if let Some(zones) = self.stays_all_day(&zones) {
            return Ok(over(own, texts, zones));
        }
        let mut event = self.at_its_times(texts);
        if is_series && (event.start != own.start || event.all_day != own.all_day) {
            // Its rule moves along, as that of the changed one did (198).
            let rows: Vec<Row<'_>> = copy.rows.iter().map(Row::from).collect();
            let plan = plan_series_split(&own.into(), own.start, &rows, self.here.zone);
            if let Some(plan) = plan.filter(|plan| plan.kind == SplitKind::Whole) {
                let cut = Cut {
                    series: own,
                    rows: copy.rows,
                    at: own.start,
                    plan: &plan,
                };
                event = self.going_on(&cut, event, to.as_ref(), copy)?;
            }
        }
        let event = with_zones(event, to);
        let event = self.with_its_occurrences(copy, own.start, event, None);
        Ok(over(own, event, zones))
    }

    /// `event`, which the series of `copy` becomes from its occurrence at `cut` on, and where
    /// its changed occurrences stand then. On another clock each moved by `minutes` of it,
    /// which can be none.
    fn with_its_occurrences(
        &self,
        copy: &OtherCopy<'_>,
        cut: DateTime<Utc>,
        event: Event,
        minutes: Option<i64>,
    ) -> Event {
        let was = copy.event;
        let is_moved = minutes.is_some();
        let moved = SeriesMove {
            was,
            on_clock: if is_moved { &event } else { was },
            minutes,
            now: &event,
            cut: if is_moved { event.start } else { cut },
            whole: is_moved || cut == was.start,
            ends_by_date: copy.ends_by_date,
        };
        let moved_occurrences = occurrences_along(&moved, copy.rows, self.here.zone);
        Event {
            moved_occurrences,
            ..event
        }
    }

    /// The occurrence of the copy that stands for the one at `slot`: in its series where
    /// its calendar keeps it there, else as an event of its own (K9).
    fn occurrence(&self, copy: &OtherCopy<'_>, slot: Placed) -> Result<CopyGets, Stays> {
        let (own, device) = (copy.event, self.here.zone);
        if rule_of(own).is_none() {
            // It is its own only occurrence (K10). An earlier change may have brought it to
            // where the changed one stood before this one.
            let was = Placed {
                at: self.was.start,
                all_day: self.change.before.all_day,
            };
            let is_it = [slot, was]
                .iter()
                .any(|it| placed(own).pairs_with(it, device));
            if !is_it {
                return Err(Stays::NoOccurrence);
            }
            let (event, zones) = self.one(own, None, copy);
            return Ok(over(own, event, zones));
        }
        let rows: Vec<Row<'_>> = copy.rows.iter().map(Row::from).collect();
        let paired = paired_occurrence(&own.into(), slot, &rows, device);
        let paired = paired.ok_or(Stays::NoOccurrence)?;
        let apart = paired.row.and_then(|at| copy.rows.get(at));
        // One without a version is only here: a change of it waits, or was turned away.
        let is_there = |row: &Event| row.etag.is_some() || row.pending.is_none();
        let in_place = !copy.leaves && (copy.keeps_changed || apart.is_some_and(is_there));
        let stands = match apart {
            Some(row) => Event {
                recurrence: None,
                ..row.clone()
            },
            None => occurrence_of(own, paired.slot, device),
        };
        let (event, zones) = self.one(&stands, Some(CopyOccurrence { in_place }), copy);
        let gets = over(&stands, event, zones);
        Ok(match gets.write {
            Write::Over { event, .. } if !in_place => CopyGets {
                write: Write::OfItsOwn {
                    slot: paired.slot,
                    before: Box::new(stands),
                    event: Box::new(on_its_own(&event)),
                },
                ..gets
            },
            _ => gets,
        })
    }

    /// `row`, one event or one occurrence, with all it gets.
    fn one(
        &self,
        row: &Event,
        occurrence: Option<CopyOccurrence>,
        copy: &OtherCopy<'_>,
    ) -> (Event, ZonesTaken) {
        let event = self.at_its_times(self.with_texts(row.clone()));
        let (zones, to) = taken(self.verdict(row, occurrence, copy));
        // The zones of a day do not count, nor do those of a time that is a day now.
        let to = to.or_else(|| {
            (event.all_day != row.all_day).then_some(CarriedZone {
                tzid: None,
                end_tzid: None,
            })
        });
        (with_zones(event, to), zones)
    }

    /// The copy from its first occurrence on that is not over at `slot`. It is cut there also
    /// where nothing reaches it: it goes on with the others then, not with what was before.
    fn rest(&self, copy: &OtherCopy<'_>, slot: DateTime<Utc>) -> Result<CopyGets, Stays> {
        let (own, device) = (copy.event, self.here.zone);
        let rows: Vec<Row<'_>> = copy.rows.iter().map(Row::from).collect();
        let at = first_occurrence_from(&own.into(), slot, &rows, device);
        let at = at.ok_or(Stays::NoOccurrence)?;
        let in_place = |event: Event, zones| CopyGets {
            write: Write::Over {
                before: Box::new(own.clone()),
                event: Box::new(event),
            },
            zones,
        };
        if rule_of(own).is_none() {
            let event = self.moved(self.with_texts(own.clone()), at);
            let (zones, to) = match &self.change.clock {
                // It is no series, so its zone is not for it (K13).
                Some(_) => (self.on_its_clock(own, copy).err(), None),
                None => {
                    let (zones, to) = taken(self.verdict(own, None, copy));
                    (Some(zones), to)
                }
            };
            let zones = match zones.unwrap_or(ZonesTaken::AsItIs) {
                ZonesTaken::Refused { why, .. } => ZonesTaken::Refused {
                    why,
                    times_stay: false,
                },
                zones => zones,
            };
            return Ok(in_place(with_zones(event, to), zones));
        }
        let plan = plan_series_split(&own.into(), at, &rows, device).ok_or(Stays::Unreadable)?;
        let cut = Cut {
            series: own,
            rows: copy.rows,
            at,
            plan: &plan,
        };
        let stored = cut.stored(device);
        let (event, zones, minutes) = self.rest_of(&cut, &stored, &rows, copy)?;
        let SplitKind::Cut { head_rule } = &plan.kind else {
            let event = self.with_its_occurrences(copy, at, event, minutes);
            return Ok(in_place(event, zones));
        };
        let stands = stands_where_it_was(&stored, &event);
        let Brought { changed, loss } = Brought::rest(&cut, None, stands, copy.target, self.here);
        let write = Write::Rest {
            cut: at,
            head_rule: head_rule.clone(),
            event: Box::new(event),
            changed,
            lost: loss.changed + loss.outside,
        };
        Ok(CopyGets { write, zones })
    }

    /// What goes on from `cut`: the series is `stored` as it is from there. And by how many
    /// minutes its occurrences moved, where it is on another clock.
    fn rest_of(
        &self,
        cut: &Cut<'_>,
        stored: &Event,
        rows: &[Row<'_>],
        copy: &OtherCopy<'_>,
    ) -> Result<(Event, ZonesTaken, Option<i64>), Stays> {
        let own = Event {
            start: stored.start,
            end: stored.end,
            ..cut.series.clone()
        };
        let texts = |zones| {
            let event = self.going_on(cut, self.with_texts(own.clone()), None, copy)?;
            Ok((event, zones, None))
        };
        if self.change.clock.is_none() {
            let (zones, to) = taken(self.verdict(stored, None, copy));
            if let Some(zones) = self.stays_all_day(&zones) {
                return texts(zones);
            }
            let event = self.moved(self.with_texts(own.clone()), cut.at);
            let event = self.going_on(cut, event, to.as_ref(), copy)?;
            return Ok((event, zones, None));
        }
        let moved = match self.on_its_clock(stored, copy) {
            Ok(moved) => moved,
            Err(zones) => return texts(zones),
        };
        // On the clock it got, from its own cut on: its rule counts from there already.
        let answer = TailZoneAnswer {
            start: moved.series.start,
            rrule: moved.rule,
            moved_minutes: moved.minutes,
        };
        let asked = TailOnNewClock {
            master: cut.series.into(),
            rows,
            plan: cut.plan,
            cut: cut.at,
            tzid: moved.series.tzid.as_deref(),
            answer: Some(&answer),
            counts_from_cut: true,
            ends_by_date: copy.ends_by_date,
        };
        let rest = answered_tail(&asked, self.here.zone).ok_or(Stays::Unreadable)?;
        let series = repeating(cut.series, rest.series);
        let asked = TailToWrite {
            master: (&series).into(),
            end_tzid: series.end_tzid.as_deref(),
            plan: &rest.plan,
            cut: series.start,
            to: NewStart {
                start: series.start,
                all_day: series.all_day,
            },
            opened: Some(series.start),
            rule: None,
            whole: true,
            timed_zone: None,
            ends_by_date: copy.ends_by_date,
            elsewhere: false,
        };
        let tail = tail_series(&asked, self.here.zone).map_err(Stays::RuleCannotMove)?;
        let event = Event {
            recurrence: tail.recurrence,
            ..self.with_texts(moved.series)
        };
        let zones = ZonesTaken::Taken { days: moved.days };
        Ok((event, zones, Some(moved.minutes)))
    }

    /// `event` as the series that goes on from `cut`, on the zones `to` where it gets some.
    fn going_on(
        &self,
        cut: &Cut<'_>,
        event: Event,
        to: Option<&CarriedZone>,
        copy: &OtherCopy<'_>,
    ) -> Result<Event, Stays> {
        let own = cut.series;
        let timed_zone = match to {
            _ if !own.all_day || event.all_day => None,
            Some(zones) => zones.tzid.clone(),
            None => device_default_zone(Some(&copy.target.zones), self.device).zone,
        };
        let asked = TailToWrite {
            master: own.into(),
            end_tzid: own.end_tzid.as_deref(),
            plan: cut.plan,
            cut: cut.at,
            to: NewStart {
                start: event.start,
                all_day: event.all_day,
            },
            opened: Some(cut.at),
            rule: None,
            whole: self.change.reach == Reach::Whole,
            timed_zone: timed_zone.as_deref(),
            ends_by_date: copy.ends_by_date,
            elsewhere: false,
        };
        let TailSeries {
            recurrence,
            tzid,
            end_tzid,
        } = tail_series(&asked, self.here.zone).map_err(Stays::RuleCannotMove)?;
        let event = Event {
            recurrence,
            tzid,
            end_tzid,
            ..event
        };
        Ok(with_zones(event, to.cloned()))
    }

    /// A copy that would get a time of day on zones it does not take stays all-day, and gets
    /// the texts alone: its occurrences would move (K12).
    fn stays_all_day(&self, zones: &ZonesTaken) -> Option<ZonesTaken> {
        match zones {
            ZonesTaken::Refused { why, .. } if self.turns_timed() => Some(ZonesTaken::Refused {
                why: *why,
                times_stay: true,
            }),
            _ => None,
        }
    }

    /// How `row` of the calendar of `copy` takes the zones.
    fn verdict(
        &self,
        row: &Event,
        occurrence: Option<CopyOccurrence>,
        copy: &OtherCopy<'_>,
    ) -> CopyZones {
        zones_onto_copy(
            self.zones.as_ref(),
            &self.fields,
            occurrence.is_none()
                && self.change.repeats()
                && !matches!(self.change.reach, Reach::Occurrence { .. }),
            &row.into(),
            Some(&copy.target.zones),
            occurrence.as_ref(),
            self.device,
        )
    }

    /// `series` on the clock the changed one came onto, or why it keeps its own.
    fn on_its_clock(&self, series: &Event, copy: &OtherCopy<'_>) -> Result<Moved, ZonesTaken> {
        let refused = |reason, rule| ZonesTaken::Refused {
            why: ZoneRefused { reason, rule },
            times_stay: true,
        };
        let CopyChange { after, clock, .. } = self.change;
        let Some(NewClock {
            stood,
            start,
            moved_minutes,
        }) = clock
        else {
            return Err(ZonesTaken::AsItIs);
        };
        let length = |event: &Event| (event.end - event.start).num_milliseconds();
        let zones = &copy.target.zones;
        let verdict = zone_carry(&ZoneCarryQuestion {
            anchor_before: SeriesFacts::of(stood),
            anchor_after: SeriesFacts::of(after),
            applied_start: instant_text(*start),
            moved_minutes: *moved_minutes,
            new_length_ms: (length(stood) != length(after)).then(|| length(after)),
            copy: CopyFacts::of(series),
            time_zones: zones.time_zones.clone(),
            ends_by_date: copy.ends_by_date,
            end_zone: zones.end_zone,
            clears_zone: zones.clears_zone,
            today: self.here.now,
        });
        let (rrule, start, end, exceptions, zones, minutes, days) = match verdict {
            ZoneCarry::Unchanged => return Err(ZonesTaken::AsItIs),
            ZoneCarry::Refused { reason, rule } => return Err(refused(reason, rule)),
            ZoneCarry::Changed {
                rrule,
                start,
                end,
                exceptions,
                tzid,
                end_tzid,
                shift_minutes,
                zone_days,
            } => {
                let zones = CarriedZone { tzid, end_tzid };
                (
                    rrule,
                    start,
                    end,
                    exceptions,
                    zones,
                    shift_minutes,
                    zone_days,
                )
            }
        };
        let exceptions: Result<Vec<DateTime<Utc>>, _> =
            exceptions.iter().map(|at| at.parse()).collect();
        let (Ok(start), Ok(end), Ok(exceptions)) = (start.parse(), end.parse(), exceptions) else {
            let rule = Some(ClockChangeRefusal::Unreadable);
            return Err(refused(ZoneCarryRefusal::RuleCannotMove, rule));
        };
        let series = Event {
            start,
            end,
            recurrence: Some(EventRecurrence::new(rrule.clone(), exceptions)),
            ..with_zones(series.clone(), Some(zones))
        };
        Ok(Moved {
            series,
            rule: rrule,
            minutes,
            days,
        })
    }

    fn with_texts(&self, mut event: Event) -> Event {
        let after = &self.change.after;
        for field in &self.fields {
            match field {
                CarryField::Title => event.title.clone_from(&after.title),
                CarryField::Location => event.location.clone_from(&after.location),
                CarryField::Description => event.description.clone_from(&after.description),
                _ => {}
            }
        }
        event
    }

    /// `event`, which stands for the changed one, when that is now: the copies of an
    /// appointment take place at one time. One of the other kind, all-day against a time of
    /// day, goes to its day.
    ///
    /// Of a series that began on another day only the move counts, unless it stands where
    /// the changed one is now.
    fn at_its_times(&self, event: Event) -> Event {
        if !self.has_other_times() {
            return event;
        }
        let CopyChange { before, after, .. } = self.change;
        let device = self.here.zone;
        let is_alone = matches!(self.change.reach, Reach::Occurrence { .. });
        let kind_changed = self.has(CarryField::AllDay);
        if is_alone && !kind_changed && event.all_day != after.all_day {
            let own = TimesOnClock {
                times: times_of(&event),
                all_day: event.all_day,
                tzid: event.tzid.clone(),
            };
            let EventTimes { start, end } = own.on_day(placed(after).day(device), device);
            return Event {
                start,
                end,
                ..event
            };
        }
        let was = Placed {
            at: self.was.start,
            all_day: before.all_day,
        };
        let is_far = rule_of(&event).is_some() && !placed(&event).pairs_with(&was, device);
        if !is_alone && (is_far || event.all_day != before.all_day) {
            let at = event.start;
            return self.moved(event, at);
        }
        // One edge alone could end an occurrence before it starts.
        let both = is_alone || kind_changed;
        let edge = |field, of: DateTime<Utc>, own: DateTime<Utc>| match both || self.has(field) {
            true => of,
            false => own,
        };
        let start = edge(CarryField::Start, after.start, event.start);
        let end = edge(CarryField::End, after.end, event.end);
        let (start, end) = match end < start {
            true => (after.start, after.end),
            false => (start, end),
        };
        Event {
            start,
            end,
            all_day: after.all_day,
            ..event
        }
    }

    /// `event` from `at` on, moved as far as the changed one was, and as long as that is now
    /// where it is of the same kind and you changed that.
    ///
    /// Of two copies that repeat otherwise each has a date of its own there: the move travels,
    /// not the time. An all-day one moves by days. How far is read on the clock each is on:
    /// a time of day stays one where only one of them moves past a clock change. One that
    /// went there ahead of the changed one moves no further.
    fn moved(&self, event: Event, at: DateTime<Utc>) -> Event {
        let CopyChange { before, after, .. } = self.change;
        let device = self.here.zone;
        let own = times_of(&event).from(at);
        let was = Placed {
            at: self.was.start,
            all_day: before.all_day,
        };
        let now = placed(after);
        let cut = Placed {
            at,
            all_day: event.all_day,
        };
        let is_there = !cut.pairs_with(&was, device) && cut.pairs_with(&now, device);
        let was = if is_there { now } else { was };
        let is_longer = self.has(CarryField::End) && event.all_day == after.all_day;
        let length = match is_longer {
            true => times_of(after).length(),
            false => own.length(),
        };
        let times = if self.has(CarryField::AllDay) {
            let now = TimesOnClock {
                times: times_of(after),
                all_day: after.all_day,
                tzid: self.zones.as_ref().and_then(|zones| zones.tzid.clone()),
            };
            kind_changed_onto(cut, was, &now, device)
        } else if event.all_day {
            let days = placed(after).day(device) - was.day(device);
            let day = device.wall(own.start).date() + days;
            let there = dropped_on_day(own, true, None, day, device);
            EventTimes {
                start: there.start,
                end: match is_longer {
                    true => {
                        let time = device.wall(there.start).time();
                        moved_on(device, there.start, nearest_days(length), time)
                    }
                    false => there.end,
                },
            }
        } else {
            let start = match is_there && !after.all_day {
                true => after.start,
                false => {
                    let (from, own) = (clock_of(after, device), clock_of(&event, device));
                    let by = from.wall(after.start) - from.wall(was.at);
                    let there = own.to_utc(own.wall(at) + by, WallPolicy::Rfc5545);
                    there.unwrap_or(at + (after.start - was.at))
                }
            };
            EventTimes {
                start,
                end: start + length,
            }
        };
        Event {
            start: times.start,
            end: times.end,
            all_day: match self.has(CarryField::AllDay) {
                true => after.all_day,
                false => event.all_day,
            },
            ..event
        }
    }
}

/// The clock the time of day of `event` stands on: the one it repeats on, the zone of a
/// single one, else that of this device.
fn clock_of(event: &Event, device: Zone) -> Zone {
    match Series::of(event) {
        Some(series) => series.clock(device).zone(),
        None => {
            let zone = event.tzid.as_deref().filter(|_| !event.all_day);
            zone.and_then(Zone::named).unwrap_or(device)
        }
    }
}

#[cfg(test)]
#[path = "group_carry_tests.rs"]
mod tests;
