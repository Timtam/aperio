//! An event written anew: moved to another calendar, copied, or duplicated beside itself
//! (Toni, 2026-12-22).
//!
//! A new event does not carry everything the old one has. So what is written is made ready
//! first, with what it loses, and you are asked before anything is written. Where the
//! account moves an event itself ([`moves_itself`]) nothing is lost.
//!
//! An editor writes an event anew as well, with what you changed: into another calendar, or
//! the rest of a series that is cut ([`Brought`]).

use std::ops::Add;

use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;

use crate::attendee::without_organizer;
use crate::attendee_notice::{
    attendee_notice, by_service, cancellation_notice, invitation_move_question, AttendeeNotice,
    NoticeCalendar, NoticeEvent,
};
use crate::event_days::midnight;
use crate::event_edit::{slot_of, Cut};
use crate::event_zone_form::{zones_into_calendar, EventZoneCalendar, SavedZones, ZoneSaveRefusal};
use crate::expansion::Row;
use crate::message::{key, Message, Sentence};
use crate::question::{Agree, Ahead, Question};
use crate::series_split::{changed_occurrences, ChangedOccurrences};
use crate::series_tail::new_series_recurrence;
use crate::zone_list::zone_city;
use crate::{
    override_id, split_override_id, Event, EventRecurrence, Reminder, ReminderCapabilities,
    ReminderKind, Zone,
};

/// What an event is written anew for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(
    feature = "ts-export",
    derive(ts_rs::TS),
    ts(export, rename = "AnewWay")
)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// The old one goes.
    Move,
    Copy,
    /// A copy in its own calendar.
    Duplicate,
}

/// The calendar an event is written into.
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub name: String,
    pub zones: EventZoneCalendar,
    /// It takes the changed occurrences of a series with it.
    pub takes_changed: bool,
    /// The deleted and changed occurrences of a new series are written one by one, after it.
    pub in_steps: bool,
    pub takes_no_series: bool,
    pub reminders: ReminderCapabilities,
    /// Who tells the guests of an event there.
    pub notice: NoticeCalendar,
}

/// Whether the account moves an event between its calendars in one step that keeps
/// everything: one whose guests know it by its UID, as they were invited by a file.
pub fn moves_itself(way: Way, event: &Event, is_same_account: bool, moves_events: bool) -> bool {
    way == Way::Move && event.invites_by_file && is_same_account && moves_events
}

/// `occurrence` as the event it is outside its series, on the zones it stood on.
pub fn on_its_own(occurrence: &Event) -> Event {
    let zone = |zone: &Option<String>| zone.clone().filter(|_| !occurrence.all_day);
    Event {
        recurrence: None,
        tzid: zone(&occurrence.tzid),
        end_tzid: zone(&occurrence.end_tzid),
        ..occurrence.clone()
    }
}

/// `event` on the zones it has in `calendar`, or why that cannot take them (K2, K7).
pub fn on_its_zones(event: Event, calendar: &EventZoneCalendar) -> Result<Event, ZoneSaveRefusal> {
    match zones_into_calendar(&(&event).into(), Some(calendar)) {
        Some(SavedZones {
            refusal: Some(refusal),
            ..
        }) => Err(refusal),
        Some(SavedZones { tzid, end_tzid, .. }) => Ok(Event {
            tzid,
            end_tzid,
            ..event
        }),
        None => Ok(event),
    }
}

/// Why the zones of an event keep it out of the calendar it is to be written into. Nobody
/// edited them, so it is never refused for one that was taken away.
pub fn zones_refused(refusal: &ZoneSaveRefusal, way: Way) -> Sentence {
    let duplicates = way == Way::Duplicate;
    match refusal {
        ZoneSaveRefusal::NotStorable { zone, .. } => key(match duplicates {
            true => "dialogs.zoneIntoCalendar.duplicate.notStorable",
            false => "dialogs.zoneIntoCalendar.copy.notStorable",
        })
        .with("clock", zone_city(zone)),
        ZoneSaveRefusal::EndZone | ZoneSaveRefusal::KeepsZone { .. } => key(match duplicates {
            true => "dialogs.zoneIntoCalendar.duplicate.endZone",
            false => "dialogs.zoneIntoCalendar.copy.endZone",
        }),
    }
}

/// What the new event does not have of the old one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loss {
    /// That it was called off: it stands there as if it took place.
    pub cancelled: bool,
    /// How many occurrences that were changed on their own stand there at their usual time,
    /// as the series says.
    pub changed: u32,
    /// How many of them the new series has no place for.
    pub outside: u32,
    /// Its guests are told that it is off, and nobody is invited to the new one.
    pub guests: bool,
}

/// An event as it is written anew.
#[derive(Clone, Debug, PartialEq)]
pub struct Anew {
    pub event: Event,
    /// The changed occurrences that go with the series.
    pub changed: Vec<Event>,
    pub loss: Loss,
    /// Its occurrences are written one by one, after the series.
    pub in_steps: bool,
}

/// Where the device is, and when.
#[derive(Clone, Copy, Debug)]
pub struct Here {
    pub zone: Zone,
    pub now: DateTime<Utc>,
}

/// A series, with the changed and deleted occurrences its provider keeps apart.
#[derive(Clone, Copy, Debug)]
pub struct Series<'a> {
    pub series: &'a Event,
    pub rows: &'a [Event],
    /// Its calendar stores the end of a series as a date.
    pub ends_by_date: bool,
}

impl Anew {
    /// `event` as it is stored: the account moves it itself.
    pub fn as_it_is(event: Event) -> Self {
        Self {
            event,
            changed: Vec::new(),
            loss: Loss::default(),
            in_steps: false,
        }
    }

    /// An event that does not repeat.
    pub fn single(event: Event, way: Way, source: Option<&NoticeCalendar>) -> Self {
        let loss = Loss {
            cancelled: event.cancelled,
            guests: tells_guests(way, source, &event, &[]),
            ..Loss::default()
        };
        Self {
            loss,
            ..Self::as_it_is(event)
        }
    }

    /// A series: with its real deletions as exceptions (224, 259), its end as its own
    /// calendar means it (140a), and the changed occurrences `target` takes.
    pub fn series(
        whole: Series<'_>,
        way: Way,
        source: Option<&NoticeCalendar>,
        target: &Target,
        here: Here,
    ) -> Result<Self, ZoneSaveRefusal> {
        let Series {
            series,
            rows,
            ends_by_date,
        } = whole;
        let facts: Vec<_> = rows.iter().map(Row::from).collect();
        let written = Event {
            recurrence: new_series_recurrence(&series.into(), &facts, ends_by_date, here.zone),
            ..series.clone()
        };
        let Along {
            rows: changed,
            within,
            outside,
        } = go_along(series, rows, target, here);
        let repeats = written.recurrence.as_ref();
        let has_gaps = repeats.is_some_and(|it| !it.exceptions.is_empty());
        Ok(Self {
            in_steps: target.in_steps && (has_gaps || !changed.is_empty()),
            event: on_its_zones(written, &target.zones)?,
            changed,
            loss: Loss {
                cancelled: series.cancelled,
                changed: within,
                outside,
                guests: tells_guests(way, source, series, rows),
            },
        })
    }
}

/// The occurrences that were changed on their own and go with a series an editor writes
/// anew, and what the series loses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brought {
    pub changed: Vec<Event>,
    pub loss: Loss,
}

impl Brought {
    /// Of a series that is saved into another calendar. `rows` are the occurrences its
    /// provider keeps apart, none for a single event.
    ///
    /// `rule` is the one it is saved with, `None` where it does not repeat any more: no
    /// series misses a changed occurrence then. One behind an end you set is cut off with
    /// it, as in its own calendar. `stays`: the occurrences keep their places. A changed one
    /// stands in for an occurrence, so where all of them move none goes along.
    pub fn elsewhere(
        (series, rows): (&Event, &[Event]),
        rule: Option<&str>,
        stays: bool,
        source: Option<&NoticeCalendar>,
        target: &Target,
        here: Here,
    ) -> Self {
        let stored = series.recurrence.as_ref();
        let written = with_rule(series, rule);
        let is_outside = |row: &Event| {
            let row = [Row::from(row)];
            let found = changed_occurrences(&(&written).into(), &row, here.zone);
            !found.outside.is_empty()
        };
        let is_another = rule != stored.map(|it| it.rrule.as_str());
        let (ended, standing): (Vec<Event>, Vec<Event>) = rows
            .iter()
            .cloned()
            .partition(|row| is_another && is_outside(row));
        let along = match stays {
            true => go_along(&written, &standing, target, here),
            false => Along::none(&written, &standing, here.zone),
        };
        Self {
            changed: along.rows,
            loss: Loss {
                cancelled: series.cancelled,
                changed: along.within,
                outside: along.outside + u32::try_from(ended.len()).unwrap_or(u32::MAX),
                guests: tells_guests(Way::Move, source, series, rows),
            },
        }
    }

    /// Of the rest of a series that is cut, which is a series of its own then (Toni,
    /// 2026-12-25).
    ///
    /// The occurrence it is cut at counts where it was changed on its own: the rest begins
    /// with what the save makes of the series there. `rule` is what the rest is saved with
    /// where you set another one, `Some(None)` where it repeats no more.
    pub fn rest(
        cut: &Cut<'_>,
        rule: Option<Option<&str>>,
        stays: bool,
        target: &Target,
        here: Here,
    ) -> Self {
        let own = cut.plan.tail.rrule.as_str();
        let rule = match rule {
            Some(Some(set)) if stays => Some(set),
            Some(None) => None,
            _ => Some(own),
        };
        // An all-day place may be written hours off its day (95).
        let near = Duration::hours(if cut.series.all_day { 12 } else { 0 });
        let from_cut = |row: &Event| slot_of(row).map(|slot| slot - cut.at);
        let is_cut_at = |row: &&Event| from_cut(row).is_some_and(|it| it.abs() <= near);
        let at_cut = cut.rows.iter().filter(is_cut_at);
        let at_cut = count(at_cut.filter(|row| !row.cancelled));
        let Some(rule) = rule else {
            return Self {
                changed: Vec::new(),
                loss: Loss {
                    changed: at_cut,
                    ..Loss::default()
                },
            };
        };
        let rest = with_rule(&cut.stored(here.zone), Some(rule));
        let after = cut
            .rows
            .iter()
            .filter(|row| from_cut(row).is_none_or(|it| it > near));
        let after: Vec<Event> = after.cloned().collect();
        let along = match stays {
            true => go_along(&rest, &after, target, here),
            false => Along::none(&rest, &after, here.zone),
        };
        // One the rule makes no occurrence for would stand beside the rest.
        let facts: Vec<_> = along.rows.iter().map(Row::from).collect();
        let beside = changed_occurrences(&(&rest).into(), &facts, here.zone).outside;
        let rows = along.rows.iter().enumerate();
        let fitting = rows.filter(|(at, _)| !beside.contains(at));
        Self {
            changed: fitting.map(|(_, row)| row.clone()).collect(),
            loss: Loss {
                changed: along.within + at_cut,
                outside: along.outside + count(beside.iter()),
                ..Loss::default()
            },
        }
    }
}

fn count<T>(of: impl Iterator<Item = T>) -> u32 {
    u32::try_from(of.count()).unwrap_or(u32::MAX)
}

/// `series` as it repeats by `rule`, with nothing deleted.
fn with_rule(series: &Event, rule: Option<&str>) -> Event {
    let rule = rule.filter(|_| series.recurrence.is_some());
    Event {
        recurrence: rule.map(|rule| EventRecurrence::new(rule.to_owned(), Vec::new())),
        ..series.clone()
    }
}

/// Whether guests hear that `event` is off as it moves away. Those of a meeting that was
/// called off already know, and somebody may be invited to a changed occurrence alone.
fn tells_guests(way: Way, source: Option<&NoticeCalendar>, event: &Event, rows: &[Event]) -> bool {
    let is_told = |event: &Event| {
        let notice = cancellation_notice(source, &NoticeEvent::from(event));
        notice == AttendeeNotice::Always
    };
    let mut meetings = std::iter::once(event).chain(rows.iter().filter(|row| !row.cancelled));
    way == Way::Move && !event.cancelled && meetings.any(is_told)
}

/// The changed occurrences of a series that go with it, and how many do not.
#[derive(Default)]
struct Along {
    rows: Vec<Event>,
    /// Left behind, and the series has an occurrence in their place.
    within: u32,
    /// Left behind, and it has none.
    outside: u32,
}

impl Along {
    /// All of them stay behind.
    fn none(series: &Event, rows: &[Event], device: Zone) -> Self {
        let facts: Vec<_> = rows.iter().map(Row::from).collect();
        let ChangedOccurrences { within, outside } =
            changed_occurrences(&series.into(), &facts, device);
        Self {
            rows: Vec::new(),
            within: count(within.iter()),
            outside: count(outside.iter()),
        }
    }
}

/// The changed occurrences `rows` that `series` brings into `target`: each under the
/// occurrence it stands in for, on the zones it stood on. One behind the end of the series
/// goes along too, as the calendars that keep such rows show them.
///
/// One whose zones the target cannot store stays behind, where it stores those of an
/// occurrence at all. Elsewhere every occurrence stands on the zones of its series, at the
/// same moment.
///
/// A target that writes them one by one changes the occurrences the rule makes. It gets none
/// the rule does not make, and none that is over: a series of many years would not fit the
/// time such a write has (263).
fn go_along(series: &Event, rows: &[Event], target: &Target, here: Here) -> Along {
    let facts: Vec<_> = rows.iter().map(Row::from).collect();
    let ChangedOccurrences { within, outside } =
        changed_occurrences(&series.into(), &facts, here.zone);
    let today = midnight(here.zone.wall(here.now).date(), here.zone).unwrap_or(here.now);
    let on_zones = |row: &Event| match on_its_zones(on_its_own(row), &target.zones) {
        Ok(row) => Some(row),
        Err(_) if target.zones.occurrence_zone => None,
        Err(_) => Some(Event {
            tzid: series.tzid.clone(),
            end_tzid: series.end_tzid.clone(),
            ..on_its_own(row)
        }),
    };
    let brought = |row: &Event, is_within: bool| {
        let (_, slot) = split_override_id(&row.id).ok()??;
        let slot = match series.all_day {
            true => day_named(slot, here.zone),
            false => slot,
        };
        let is_over = slot < today && row.end <= today;
        let goes = target.takes_changed && !(target.in_steps && (is_over || !is_within));
        Some(Event {
            id: override_id(&series.id, slot),
            ..on_zones(row).filter(|_| goes)?
        })
    };
    let mut along = Along::default();
    let inside = within.iter().map(|at| (*at, true));
    for (at, is_within) in inside.chain(outside.iter().map(|at| (*at, false))) {
        match (brought(&rows[at], is_within), is_within) {
            (Some(row), _) => along.rows.push(row),
            (None, true) => along.within += 1,
            (None, false) => along.outside += 1,
        }
    }
    along
}

/// When the day begins on `device` that `slot` names, which may be spelled as the midnight
/// of another zone (95).
fn day_named(slot: DateTime<Utc>, device: Zone) -> DateTime<Utc> {
    let noonish = slot + Duration::hours(12);
    midnight(device.wall(noonish).date(), device).unwrap_or(slot)
}

/// The reminders a calendar leaves out of what is written into it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemindersLost {
    /// All of them: it keeps none.
    pub all: u32,
    /// Before or at the start.
    pub before_start: u32,
    pub after_start: u32,
    pub from_end: u32,
    pub fixed_time: u32,
    pub app_start: u32,
    pub email: u32,
    /// Besides the first it keeps of an event.
    pub beyond_first: u32,
}

impl RemindersLost {
    /// Each with the word its sentence goes by.
    pub(crate) fn each(&self) -> [(&'static str, u32); 8] {
        [
            ("all", self.all),
            ("beforeStart", self.before_start),
            ("afterStart", self.after_start),
            ("fromEnd", self.from_end),
            ("fixedTime", self.fixed_time),
            ("appStart", self.app_start),
            ("email", self.email),
            ("beyondFirst", self.beyond_first),
        ]
    }

    /// What is lost besides `before`, which was asked about then.
    #[must_use]
    pub fn beyond(self, before: Self) -> Self {
        Self {
            all: self.all.saturating_sub(before.all),
            before_start: self.before_start.saturating_sub(before.before_start),
            after_start: self.after_start.saturating_sub(before.after_start),
            from_end: self.from_end.saturating_sub(before.from_end),
            fixed_time: self.fixed_time.saturating_sub(before.fixed_time),
            app_start: self.app_start.saturating_sub(before.app_start),
            email: self.email.saturating_sub(before.email),
            beyond_first: self.beyond_first.saturating_sub(before.beyond_first),
        }
    }

    pub fn count(&self) -> u32 {
        self.each().iter().map(|(_, count)| count).sum()
    }

    /// Whether Aperio could remind of all of them itself. It sends no mail, and as it starts
    /// it reminds only of what lies in its own calendars.
    pub(crate) fn can_stay_here(&self) -> bool {
        self.app_start + self.email == 0
    }
}

impl Add for RemindersLost {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            all: self.all + other.all,
            before_start: self.before_start + other.before_start,
            after_start: self.after_start + other.after_start,
            from_end: self.from_end + other.from_end,
            fixed_time: self.fixed_time + other.fixed_time,
            app_start: self.app_start + other.app_start,
            email: self.email + other.email,
            beyond_first: self.beyond_first + other.beyond_first,
        }
    }
}

/// What of the reminders of several events does not arrive in a calendar that keeps `kept`.
pub fn reminders_lost<'a>(
    events: impl IntoIterator<Item = &'a [Reminder]>,
    kept: ReminderCapabilities,
) -> RemindersLost {
    let mut lost = RemindersLost::default();
    for reminders in events {
        if kept.keeps_none() {
            lost.all += u32::try_from(reminders.len()).unwrap_or(u32::MAX);
            continue;
        }
        let mut arrive = 0_u32;
        for reminder in reminders {
            if kept.keeps(&reminder.kind) {
                arrive += 1;
                continue;
            }
            *match reminder.kind {
                ReminderKind::Relative { minutes_before } if minutes_before >= 0 => {
                    &mut lost.before_start
                }
                ReminderKind::Relative { .. } => &mut lost.after_start,
                ReminderKind::RelativeToEnd { .. } => &mut lost.from_end,
                ReminderKind::Absolute { .. } => &mut lost.fixed_time,
                ReminderKind::AppStart => &mut lost.app_start,
                ReminderKind::Email { .. } => &mut lost.email,
            } += 1;
        }
        if kept.only_one {
            lost.beyond_first += arrive.saturating_sub(1);
        }
    }
    lost
}

/// The question before `anew` is written into `target`, where that loses something or tells
/// somebody that a meeting is off; `None` where there is nothing to ask.
///
/// All of it in one question: the reasons first, then what the move of somebody else's
/// meeting does.
pub fn ask_anew(
    anew: &Anew,
    way: Way,
    source: Option<&NoticeCalendar>,
    target: &Target,
) -> Option<Question> {
    let part = match way {
        Way::Move => Part::Moved(&target.name),
        Way::Copy | Way::Duplicate => Part::Copy,
    };
    let repeats = anew.event.recurrence.is_some();
    let mut reasons = reasons(&anew.loss, repeats, part, source);
    let invitation = (way == Way::Move)
        .then(|| invitation_move_question(source, &NoticeEvent::from(&anew.event)))
        .flatten();
    // Both say already that nobody is invited there.
    let says_it = anew.loss.guests || invitation.is_some();
    let guests = guests_stay(&anew.event, &anew.changed, part, target).filter(|_| !says_it);
    let guests_stay = guests.is_some();
    reasons.extend(guests);
    if way != Way::Duplicate {
        let events = std::iter::once(&anew.event).chain(&anew.changed);
        let reminders = events.map(|event| event.reminders.as_slice());
        let lost = reminders_lost(reminders, target.reminders);
        reasons.extend(reminder_reasons(lost, &target.name));
    }
    let ask = |title, text, yes| {
        let then = Ahead {
            in_steps: anew.in_steps,
        };
        Question::to_agree("anew", title, text, yes, then)
    };
    if let Some(invitation) = invitation {
        let yes = Agree {
            label: key("dialogs.moveCopy.invitationMoveYes"),
            destructive: true,
        };
        let title = key("dialogs.moveCopy.invitationMoveTitle");
        return Some(ask(title, Message(reasons).then(invitation), yes));
    }
    if reasons.is_empty() {
        return None;
    }
    let (title, closing, yes) = match way {
        Way::Move => ("titleMove", "askMove", "yesMove"),
        Way::Copy => ("titleCopy", "askCopy", "yesCopy"),
        Way::Duplicate => ("titleDuplicate", "askDuplicate", "yesDuplicate"),
    };
    let loss = &anew.loss;
    // The original goes, and its changed occurrences and its guests with it.
    let takes_away = way == Way::Move && (guests_stay || loss.changed + loss.outside > 0);
    let yes = Agree {
        label: anyway(yes),
        destructive: loss.guests || takes_away,
    };
    let text = Message(reasons).then(anyway(closing));
    Some(ask(anyway(title), text, yes))
}

pub(crate) fn anyway(word: &str) -> Sentence {
    key(format!("dialogs.event.saveAnyway.{word}"))
}

/// What is written anew, as the reasons speak of it.
#[derive(Clone, Copy, Debug)]
pub enum Part<'a> {
    /// It lies in the calendar of this name then.
    Moved(&'a str),
    /// A copy, which can lie in the same calendar.
    Copy,
    /// The rest of a series that is cut.
    Rest,
}

/// That the guests of `event`, or of one of its `changed` occurrences, do not go along: the
/// server of `target` would invite them at once, and nobody asked for that. `None` where they
/// do, or where there are none.
pub fn guests_stay(
    event: &Event,
    changed: &[Event],
    part: Part<'_>,
    target: &Target,
) -> Option<Sentence> {
    let invites = |event: &Event| {
        let guests = without_organizer(&event.attendees, event.organizer.as_deref());
        let by_file = event.invites_by_file && target.notice.invites_by_file;
        let notice = attendee_notice(Some(&target.notice), &guests, None, by_file);
        notice == AttendeeNotice::Always
    };
    if !std::iter::once(event).chain(changed).any(invites) {
        return None;
    }
    let of = |word: &str| {
        by_service(
            &format!("dialogs.event.saveAnyway.{word}"),
            Some(&target.notice),
        )
    };
    Some(match part {
        Part::Moved(calendar) => of("guestsStayMove").with("calendar", calendar),
        Part::Copy | Part::Rest => of("guestsStayCopy"),
    })
}

/// Why something is lost, a sentence each. `repeats`: a series is written.
pub fn reasons(
    loss: &Loss,
    repeats: bool,
    part: Part<'_>,
    source: Option<&NoticeCalendar>,
) -> Vec<Sentence> {
    let Loss {
        cancelled,
        changed,
        outside,
        guests,
    } = *loss;
    let of = |word: &str| match part {
        Part::Moved(calendar) => anyway(&format!("{word}Move")).with("calendar", calendar),
        Part::Copy => anyway(&format!("{word}Copy")),
        Part::Rest => anyway(&format!("{word}Split")),
    };
    let mut reasons = Vec::new();
    if cancelled {
        reasons.push(of(match repeats {
            true => "cancelledSeries",
            false => "cancelled",
        }));
    }
    if changed > 0 {
        reasons.push(of("changed").with("count", changed));
    }
    if outside > 0 {
        reasons.push(of("outside").with("count", outside));
    }
    if let (true, Part::Moved(calendar)) = (guests, part) {
        let service = source.and_then(|source| source.notifier_name.as_deref());
        let service = service.map(str::trim).filter(|name| !name.is_empty());
        let told = match service {
            Some(service) => anyway("guestsNamed").with("service", service),
            None => anyway("guests"),
        };
        reasons.push(told.with("calendar", calendar));
    }
    reasons
}

pub(crate) fn reminder_reasons(lost: RemindersLost, calendar: &str) -> Vec<Sentence> {
    let some = lost.each().into_iter().filter(|(_, count)| *count > 0);
    let words =
        some.map(|(word, count)| anyway(word).with("calendar", calendar).with("count", count));
    words.collect()
}

#[cfg(test)]
#[path = "written_anew_tests.rs"]
mod tests;
