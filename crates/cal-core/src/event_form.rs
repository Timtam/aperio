//! An event while it is written in an editor: what its form holds, what it shows, and what is
//! saved of it (DESIGN-core-frontends.md §3.42). The frontend keeps the form between two
//! questions and sets a plain field itself; whatever takes another field along is asked for
//! here.
//!
//! A change can have to ask before it goes through, as a time zone that would put a series on
//! other days of the week. Nothing of it is in the form until it is answered.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::attendee_notice::{
    attendee_notice, change_notice_words, AttendeeNotice, NoticeCalendar, NoticeEvent,
};
use crate::event_edit::{rule_of, RuleSet};
use crate::event_repeat::{EventRepeat, EventRepeatChange};
use crate::event_zone_form::{
    EdgePick, EditScope, EventZoneCalendar, EventZoneState, PickedZone, ZoneEdge,
};
use crate::expansion::device_zone;
use crate::invitation_way::{ask_own_way, InvitationWay, Inviting};
use crate::message::{key, Message};
use crate::question::{Ahead, Choices, Halt, Question, Said, Step, Sure};
use crate::reminder_rows::defaults_attached;
use crate::save_question::ImportedAs;
use crate::series_split::TailZoneAnswer;
use crate::task_repeat::RepeatTakes;
use crate::typed_times::{TimePart, TypedTimes};
use crate::{
    apply_signature, signature_in, CalendarZones, ColorLabelId, Event, ImportedEvent,
    PlacedReminder, ReminderCapabilities, Zone,
};

mod linked;
mod opened;
mod repeats;
mod saved;
mod shown;
mod words;
mod zones;

pub use linked::{event_form_linked, EventFormLinked};
pub use opened::{event_form_filled, EventFormFilled, NewEventIn};
pub use saved::{
    event_form_changed, event_form_checked, event_form_to_save, FormChanged, FormToSave,
};
pub use shown::*;

/// An event while it is edited. A field that does not count now keeps its value, so that a
/// choice can be taken back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventForm {
    pub title: String,
    pub calendar_id: String,
    pub location: String,
    pub description: String,
    pub all_day: bool,
    /// Whole days count by their dates alone.
    pub times: TypedTimes,
    /// As it was set, or stored. [`event_form_shown`] says what of it a save writes.
    pub repeat: EventRepeat,
    /// The start it was set at here: it names its days from there (197).
    pub set: Option<RuleSet>,
    pub color_label: Option<ColorLabelId>,
    /// Those that go to its calendar, and those Aperio keeps.
    pub reminders: Vec<PlacedReminder>,
    pub reminders_from: RemindersFrom,
    pub attendees: Vec<String>,
    /// Whether they are told, where that is a choice.
    pub notify: bool,
    /// Who invites them, where you chose that. It holds in every calendar the form goes to
    /// that can do it.
    pub way: Option<InvitationWay>,
    /// The signature its calendar gave it.
    pub signature: Option<String>,
    /// How much of its series is meant.
    pub scope: EditScope,
    pub zones: EventZoneState,
    /// What its series became in another zone.
    pub answered: Option<ZoneAnswered>,
    /// What the first of those answers changed, as it was before. Another scope has it back
    /// (H11).
    pub unanswered: Option<Box<Unanswered>>,
    /// What an event from a file goes into this calendar as. None until that is known.
    pub becomes: Option<ImportedAs>,
    /// What its guests were taken as last. A calendar that takes them as the same leaves them
    /// as you have them.
    pub taken_as: Option<ImportedAs>,
}

/// Whose the reminders of a form are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum RemindersFrom {
    /// Its own, as they came.
    #[default]
    Own,
    /// It has none, and these are what its calendar reminds you of.
    Calendar,
    /// You chose them.
    Chosen,
}

/// A series in the zone chosen for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ZoneAnswered {
    pub start: DateTime<Utc>,
    pub rrule: String,
    pub exceptions: Vec<DateTime<Utc>>,
    /// How far its occurrences moved on their clock, by all answers.
    #[cfg_attr(feature = "ts-export", ts(type = "number"))]
    pub moved_minutes: i64,
    /// When the event that is open begins since then.
    pub opened: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Unanswered {
    pub times: TypedTimes,
    pub repeat: EventRepeat,
    pub set: Option<RuleSet>,
}

/// What a form was opened on, and what its calendars can do. It stays the same for as long as
/// the form is open.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventFormGiven {
    pub on: EventFormOn,
    /// All that are listed.
    pub calendars: Vec<FormCalendar>,
    /// The zone this device reports.
    pub device: Option<String>,
    /// The day it was opened.
    pub today: NaiveDate,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "opens", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum EventFormOn {
    New,
    /// An event read from a file.
    File {
        item: ImportedEvent,
    },
    Stored {
        /// An event, a series, or an occurrence of one, changed on its own or not.
        shown: Event,
        /// The place that occurrence has in its series.
        slot: Option<DateTime<Utc>>,
        /// The series of that occurrence.
        series: Option<Event>,
        /// How much of it is meant was asked before the form opened.
        is_scope_asked: bool,
        /// The reminders Aperio keeps for it could be read.
        knows_private: bool,
    },
}

/// A calendar as a form knows it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct FormCalendar {
    pub id: String,
    pub name: String,
    pub account_id: String,
    pub read_only: bool,
    /// One of this phone.
    pub is_on_device: bool,
    /// It can be chosen.
    pub is_offered: bool,
    pub supports_scheduling: bool,
    pub always_notifies_attendees: bool,
    pub invitations_reply_only: bool,
    pub notifier_name: Option<String>,
    pub invites_by_file: bool,
    #[cfg_attr(feature = "ts-export", ts(type = "\"all\" | \"none\" | Array<string>"))]
    pub time_zones: CalendarZones,
    pub end_zone: bool,
    pub occurrence_zone: bool,
    pub clears_zone: bool,
    pub stores_occurrence_exceptions: bool,
    pub recurrence: RepeatTakes,
    /// It stores the end of a series as a date.
    pub ends_by_date: bool,
    /// Who organizes what is made here, where that is known.
    pub organizer: Option<String>,
    pub reminder_capabilities: ReminderCapabilities,
    /// It stores the colour of an event itself.
    pub supports_event_color: bool,
    pub default_reminders: Vec<PlacedReminder>,
    pub signature: Option<String>,
    /// Who invited the guests of the last event you made there.
    pub invitation_way: Option<InvitationWay>,
}

impl FormCalendar {
    fn notice(&self) -> NoticeCalendar {
        NoticeCalendar {
            supports_scheduling: self.supports_scheduling,
            always_notifies_attendees: self.always_notifies_attendees,
            invitations_reply_only: self.invitations_reply_only,
            notifier_name: self.notifier_name.clone(),
            invites_by_file: self.invites_by_file,
            read_only: self.read_only,
        }
    }

    fn zones(&self) -> EventZoneCalendar {
        EventZoneCalendar {
            time_zones: self.time_zones.clone(),
            end_zone: self.end_zone,
            occurrence_zone: self.occurrence_zone,
            clears_zone: self.clears_zone,
        }
    }
}

impl EventFormGiven {
    fn calendar(&self, id: &str) -> Option<&FormCalendar> {
        self.calendars.iter().find(|calendar| calendar.id == id)
    }

    fn device(&self) -> Zone {
        device_zone(self.device.as_deref())
    }

    /// The row it was filled from.
    fn shown(&self) -> Option<&Event> {
        match &self.on {
            EventFormOn::Stored { shown, .. } => Some(shown),
            EventFormOn::New | EventFormOn::File { .. } => None,
        }
    }

    fn file(&self) -> Option<&ImportedEvent> {
        match &self.on {
            EventFormOn::File { item } => Some(item),
            EventFormOn::New | EventFormOn::Stored { .. } => None,
        }
    }

    /// The occurrence that is open. That of a series that lost its rule is an event like any
    /// other.
    fn slot(&self) -> Option<DateTime<Utc>> {
        let EventFormOn::Stored { slot, series, .. } = &self.on else {
            return None;
        };
        let repeats = series.as_ref().is_none_or(|it| rule_of(it).is_some());
        slot.filter(|_| repeats)
    }

    /// The row that has the rule.
    fn series(&self) -> Option<&Event> {
        let EventFormOn::Stored { shown, series, .. } = &self.on else {
            return None;
        };
        match self.slot() {
            Some(_) => series.as_ref(),
            None => Some(shown),
        }
    }

    /// The calendar it is stored in.
    fn from(&self) -> Option<&FormCalendar> {
        self.calendar(&self.shown()?.calendar_id)
    }

    /// Nobody chose its reminders: they are those of the calendar it is in by now.
    fn remind_of_calendar(&self, form: &mut EventForm) {
        if form.reminders_from != RemindersFrom::Calendar {
            return;
        }
        let calendar = self.calendar(&form.calendar_id);
        let own = calendar.map(|calendar| calendar.default_reminders.as_slice());
        let own = defaults_attached(own.unwrap_or_default(), form.all_day);
        let kept = form.reminders.drain(..).filter(|row| !row.attach);
        form.reminders = own.into_iter().chain(kept.collect::<Vec<_>>()).collect();
    }
}

/// A change that takes other fields along.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "set", rename_all = "snake_case")]
pub enum EventFormChange {
    Calendar {
        to: String,
    },
    AllDay {
        to: bool,
    },
    Time {
        edge: ZoneEdge,
        part: TimePart,
        to: String,
    },
    Zone {
        edge: ZoneEdge,
        pick: EdgePick,
    },
    Repeat {
        change: EventRepeatChange,
    },
    Scope {
        to: EditScope,
    },
    Reminders {
        to: Vec<PlacedReminder>,
    },
    Guests {
        to: Vec<String>,
    },
    Way {
        to: InvitationWay,
    },
    /// What the calendar takes an event from a file as is known by now.
    Becomes {
        to: ImportedAs,
    },
}

/// A form after a change.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventFormTurn {
    pub form: EventForm,
    /// What nobody would notice otherwise.
    pub said: Message,
}

/// A form and what it was opened on.
#[derive(Clone, Copy)]
struct Form<'a> {
    held: &'a EventForm,
    given: &'a EventFormGiven,
}

/// `form` after `change`, once all that it asks is answered.
#[must_use]
pub fn event_form_with(
    form: &EventForm,
    change: EventFormChange,
    given: &EventFormGiven,
    said: &Said,
) -> Step<EventFormTurn> {
    Form { held: form, given }.with(change, said).into()
}

impl<'a> Form<'a> {
    fn of(&self, held: &'a EventForm) -> Self {
        Self { held, ..*self }
    }

    fn calendar(&self) -> Option<&'a FormCalendar> {
        self.given.calendar(&self.held.calendar_id)
    }

    fn with(&self, change: EventFormChange, said: &Said) -> Result<EventFormTurn, Halt> {
        let mut next = self.held.clone();
        let (next, words) = match change {
            EventFormChange::Calendar { to } => (self.in_calendar(to), Message::default()),
            EventFormChange::AllDay { to } => {
                next.all_day = to;
                self.given.remind_of_calendar(&mut next);
                (self.switched(next).form, Message::default())
            }
            EventFormChange::Time { edge, part, to } => {
                let device = self.given.device();
                next.times = next.times.with(edge, part, to, next.all_day, device);
                (next, Message::default())
            }
            EventFormChange::Zone { edge, pick } => self.in_zone(edge, &pick, said)?,
            EventFormChange::Repeat { change } => self.repeating(change),
            // The one chosen already.
            EventFormChange::Scope { to } if to == next.scope => (next, Message::default()),
            EventFormChange::Scope { to } => self.in_scope(to),
            EventFormChange::Reminders { to } => {
                next.reminders = to;
                next.reminders_from = RemindersFrom::Chosen;
                (next, Message::default())
            }
            EventFormChange::Guests { to } => {
                next.attendees = to;
                (next, Message::default())
            }
            EventFormChange::Way { to } => {
                self.before_your_own(to, said)?;
                next.way = Some(to);
                (next, Message::default())
            }
            EventFormChange::Becomes { to } => (self.becoming(to), Message::default()),
        };
        let after = self.of(&next);
        let words = words
            .then(self.new_gaps(&after))
            .then(self.new_notice(&after));
        Ok(EventFormTurn {
            said: words,
            form: next,
        })
    }

    /// In another calendar: with its zones, and with what it gives an event by itself.
    fn in_calendar(&self, to: String) -> EventForm {
        let mut next = self.held.clone();
        if next.calendar_id == to {
            return next;
        }
        next.calendar_id = to;
        // What a file's event is there. Who invites the guests stays as you chose it.
        next.becomes = None;
        self.given.remind_of_calendar(&mut next);
        if matches!(self.given.on, EventFormOn::New) {
            let own = self.given.calendar(&next.calendar_id);
            next.sign(own.and_then(|calendar| calendar.signature.as_deref()));
        }
        self.switched(next).form
    }

    /// An event of a file, as its calendar takes it (I6): somebody else's meeting that is
    /// kept as theirs is what the file says.
    fn becoming(&self, to: ImportedAs) -> EventForm {
        let mut next = self.held.clone();
        let Some(item) = self.given.file() else {
            return next;
        };
        let is_same = next.taken_as == Some(to);
        next.becomes = Some(to);
        next.taken_as = Some(to);
        match to {
            ImportedAs::New | ImportedAs::SetAside if is_same => {}
            ImportedAs::New => next.attendees.clone_from(&item.attendees),
            ImportedAs::SetAside => next.attendees.clear(),
            ImportedAs::Invitation => {
                let file = opened::of_file(item, &next.calendar_id, self.given);
                next = EventForm {
                    reminders: next.reminders,
                    reminders_from: next.reminders_from,
                    color_label: next.color_label,
                    way: next.way,
                    becomes: next.becomes,
                    taken_as: next.taken_as,
                    ..file
                };
            }
        }
        self.switched(next).form
    }

    /// The event as the rules about its guests read it. Nobody is to be told of one that is
    /// only shown.
    fn notice_event(&self) -> Option<NoticeEvent> {
        match &self.given.on {
            EventFormOn::New => None,
            EventFormOn::File { .. } => self.is_content_locked().then(|| NoticeEvent {
                organized_elsewhere: true,
                ..NoticeEvent::default()
            }),
            EventFormOn::Stored { shown, .. } => {
                let event = NoticeEvent::from(shown);
                Some(NoticeEvent {
                    organized_elsewhere: event.organized_elsewhere || self.is_content_locked(),
                    ..event
                })
            }
        }
    }

    /// `asked` with who invites its guests.
    fn inviting<T>(&self, asked: impl FnOnce(&Inviting<'_>) -> T) -> T {
        let calendar = self.calendar().map(FormCalendar::notice);
        let original = self.notice_event();
        let is_stored = self.given.shown().is_some();
        asked(&Inviting {
            calendar: calendar.as_ref(),
            original: original.as_ref(),
            stays: is_stored && !self.goes_elsewhere(),
            is_occurrence: self.is_one_occurrence() && !self.goes_elsewhere(),
            picked: self.held.way,
            last: self.calendar().and_then(|calendar| calendar.invitation_way),
        })
    }

    /// Whether it leaves the calendar it is stored in.
    fn goes_elsewhere(&self) -> bool {
        let shown = self.given.shown();
        shown.is_some_and(|event| event.calendar_id != self.held.calendar_id)
    }

    /// "Only this one": the occurrence is written, not its series.
    fn is_one_occurrence(&self) -> bool {
        self.given.slot().is_some() && self.held.scope == EditScope::Occurrence
    }

    /// Who tells its guests of the save.
    fn notice(&self) -> AttendeeNotice {
        let guests = &self.held.attendees;
        attendee_notice(
            self.calendar().map(FormCalendar::notice).as_ref(),
            guests,
            self.notice_event().as_ref(),
            self.inviting(|it| it.is_by_file(guests)),
        )
    }

    fn notice_words(&self) -> Option<Message> {
        let calendar = self.calendar().map(FormCalendar::notice);
        change_notice_words(calendar.as_ref(), self.notice())
    }

    /// Who hears of it, where a change made that somebody else.
    fn new_notice(&self, after: &Form<'_>) -> Message {
        let before = self.notice_words();
        let now = after.notice_words();
        now.filter(|now| Some(now) != before.as_ref())
            .unwrap_or_default()
    }

    /// The times no clock shows, where they are typed only now.
    fn new_gaps(&self, after: &Form<'_>) -> Message {
        let mut said = Message::default();
        for edge in [ZoneEdge::Start, ZoneEdge::End] {
            let gap = after.gap(edge);
            if gap != self.gap(edge) {
                said = said.then(gap.unwrap_or_default());
            }
        }
        said
    }

    /// The time its clock skips.
    fn gap(&self, edge: ZoneEdge) -> Option<Message> {
        let gap = || self.held.times.gap(edge, self.given.device());
        (!self.held.all_day).then(gap)?
    }

    /// Its provider sends the guests a cancellation once you invite them yourself.
    fn before_your_own(&self, to: InvitationWay, said: &Said) -> Result<(), Halt> {
        let is_new = self.inviting(|inviting| inviting.way()) != Some(to);
        if to != InvitationWay::File || !is_new || Sure::answered(&said.answers).is_some() {
            return Ok(());
        }
        let from = self.given.from().map(FormCalendar::notice);
        match ask_own_way(from.as_ref(), self.notice_event().as_ref()) {
            Some(question) => Err(Halt::Ask(last(question))),
            None => Ok(()),
        }
    }
}

/// The change goes through with the answer to `question`.
fn last(question: Question) -> Question {
    Question {
        then: Some(Ahead::default()),
        ..question
    }
}

fn refused(why: impl Into<Message>) -> Halt {
    Halt::Refused(why.into())
}

fn event_text(name: &str) -> crate::message::Sentence {
    key(format!("dialogs.event.{name}"))
}

impl EventForm {
    /// A calendar's signature belongs to it as its default reminders do: it stands in a new
    /// event by itself, and another calendar puts its own there. Text that was typed, and a
    /// signature that was taken out, are yours.
    fn sign(&mut self, own: Option<&str>) {
        let own = own.map(str::trim).filter(|text| !text.is_empty());
        let stands = signature_in(&self.description);
        if own.is_some() && stands.as_deref() == own {
            self.signature = stands;
        } else if stands == self.signature {
            self.signature = own.map(str::to_owned);
            self.description = apply_signature(&self.description, own.unwrap_or_default());
        }
    }
}

impl ZoneAnswered {
    fn series(&self) -> TailZoneAnswer {
        TailZoneAnswer {
            start: self.start,
            rrule: self.rrule.clone(),
            moved_minutes: self.moved_minutes,
        }
    }
}

/// The zone a state has its rule on, once an answer moved it.
fn rule_clock(state: &EventZoneState) -> Option<&PickedZone> {
    state.rule_clock.as_ref()
}

#[cfg(test)]
#[path = "event_form_tests.rs"]
mod tests;
