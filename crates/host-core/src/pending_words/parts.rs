//! What a pending change changes, a sentence for each part of the item: from what to what,
//! and for one you decide about also what the provider has now.

use cal_core::booked_meeting::{BookedMeeting, MeetingField};
use cal_core::contact_diff::ContactField;
use cal_core::contact_label::label_words;
use cal_core::event_change::EventPart;
use cal_core::event_days::EventDays;
use cal_core::expansion::Series;
use cal_core::message::{key, Sentence, Slot};
use cal_core::operation::{OperationKind, Subject};
use cal_core::reminder_words::{reminder_phrase, ItemKind};
use cal_core::task_diff::TaskField;
use cal_core::task_priority::PriorityScale;
use cal_core::{
    has_no_year, status_i18n_key, task_repeat_words, AttendeeStatus, Contact, ContactAddress,
    ContactValue, Event, Reminder, Task, TaskEffort, TaskPriority,
};
use chrono::{DateTime, NaiveDate, NaiveTime, Timelike, Utc};

use super::{said, PendingWords};
use crate::operations::{PendingChange, PendingEdit, PendingWhat};

/// More members than this are only counted.
const MEMBERS_NAMED: usize = 10;
/// So many different dates of a series are named one by one.
const DATES_NAMED: usize = 5;

/// How the list tells what changed of one kind of item.
pub(super) trait Told {
    type Field: Copy + PartialEq;

    /// The field that stands for `field` and for those shown as one with it.
    fn one_with(field: Self::Field) -> Self::Field {
        field
    }

    /// What `field` is called, beside its values or `alone`.
    fn label(field: Self::Field, words: &PendingWords, alone: bool) -> Sentence;

    /// It in words; `None` where there are none for it here.
    fn text(&self, field: Self::Field, words: &PendingWords) -> Option<Slot>;
}

pub(super) fn none() -> Slot {
    said("value.none").into()
}

/// The user's own words, in quotes: a comma or a full stop of theirs is none of the
/// sentence's.
pub(super) fn quoted(text: Option<&str>) -> Slot {
    match text.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => said("value.quoted").with("text", text).into(),
        None => none(),
    }
}

fn listed(all: Vec<Slot>) -> Slot {
    match all.is_empty() {
        true => none(),
        false => all.into(),
    }
}

pub(super) fn day_or_none(day: Option<NaiveDate>) -> Slot {
    day.map_or_else(none, |date| Slot::Date { date })
}

/// A birthday, of which the year may not be known.
fn day_of_a_year(day: Option<NaiveDate>) -> Slot {
    match day {
        Some(day) if has_no_year(day) => Slot::Day { day },
        day => day_or_none(day),
    }
}

/// A time as it is said, without its seconds: two that read the same are the same.
pub(super) fn clock(time: NaiveTime) -> Slot {
    NaiveTime::from_hms_opt(time.hour(), time.minute(), 0)
        .unwrap_or(time)
        .into()
}

/// A day and its time are one: a time alone says nothing.
fn day_and_time(day: Option<NaiveDate>, time: Option<NaiveTime>, end: Option<NaiveTime>) -> Slot {
    let (Some(day), Some(time)) = (day, time) else {
        return day_or_none(day);
    };
    let word = match end {
        Some(_) => "value.dayTimes",
        None => "value.dayTime",
    };
    let mut span = said(word)
        .with("day", Slot::Date { date: day })
        .with("time", clock(time));
    if let Some(end) = end {
        span = span.with("end", clock(end));
    }
    span.into()
}

fn reminders(all: &[Reminder], of: ItemKind, all_day: bool) -> Slot {
    let phrase = |it: &Reminder| Slot::from(reminder_phrase(&it.kind, of, all_day));
    listed(all.iter().map(phrase).collect())
}

/// How it repeats, in words.
fn repeat(series: Option<Series<'_>>, words: &PendingWords) -> Slot {
    match series.filter(|series| !series.rrule.trim().is_empty()) {
        Some(series) => series.in_words(words.device).into(),
        None => none(),
    }
}

/// From when to when, on this device's clock.
fn span(start: DateTime<Utc>, end: DateTime<Utc>, words: &PendingWords) -> Slot {
    let (start, end) = (words.device.wall(start), words.device.wall(end));
    if start.date() == end.date() {
        return day_and_time(Some(start.date()), Some(start.time()), Some(end.time()));
    }
    said("value.timeSpan")
        .with("day", Slot::Date { date: start.date() })
        .with("time", clock(start.time()))
        .with("endDay", Slot::Date { date: end.date() })
        .with("end", clock(end.time()))
        .into()
}

impl Told for Task {
    type Field = TaskField;

    fn one_with(field: TaskField) -> TaskField {
        match field {
            TaskField::ScheduledTime | TaskField::ScheduledEnd => TaskField::ScheduledDate,
            TaskField::DeadlineTime => TaskField::DeadlineDate,
            field => field,
        }
    }

    fn label(field: TaskField, words: &PendingWords, alone: bool) -> Sentence {
        use TaskField as F;
        said(match field {
            // With two levels of priority the values are whether it is important.
            F::Priority if words.scale == PriorityScale::Two && !alone => {
                return key("dialogs.task.fields.important");
            }
            F::Title => "part.title",
            F::Description => "part.description",
            F::Status => "part.status",
            F::Priority => "part.priority",
            F::Effort => "part.effort",
            F::ScheduledDate | F::ScheduledTime | F::ScheduledEnd => "part.planned",
            F::DeadlineDate | F::DeadlineTime => "part.deadline",
            F::DeadlineReminder => "part.deadline-reminder",
            F::Recurrence => "part.recurrence",
            F::Resurface => "part.resurface",
            F::Parent => "part.parent",
            F::Section => "part.section",
            F::Color => "part.color",
            F::Reminders => "part.reminders",
            F::Sound => "part.sound",
            F::Assignees => "part.assignees",
        })
    }

    fn text(&self, field: TaskField, words: &PendingWords) -> Option<Slot> {
        use TaskField as F;
        let named = |id: Option<&str>, name: &dyn Fn(&str) -> Option<String>| match id {
            Some(id) => name(id).map(Slot::from),
            None => Some(none()),
        };
        Some(match field {
            F::Title => quoted(Some(&self.title)),
            F::Description => quoted(self.description.as_deref()),
            F::Status => key(status_i18n_key(self.status)).into(),
            F::Priority if words.scale == PriorityScale::Two => {
                said(match self.priority.is_important() {
                    true => "value.yes",
                    false => "value.no",
                })
                .into()
            }
            F::Priority => key(match self.priority {
                TaskPriority::Low => "dialogs.task.priority.low",
                TaskPriority::Medium => "dialogs.task.priority.medium",
                TaskPriority::High => "dialogs.task.priority.high",
            })
            .into(),
            F::Effort => key(match self.effort {
                TaskEffort::Small => "dialogs.task.effort.small",
                TaskEffort::Medium => "dialogs.task.effort.medium",
                TaskEffort::Large => "dialogs.task.effort.large",
            })
            .into(),
            F::ScheduledDate | F::ScheduledTime | F::ScheduledEnd => day_and_time(
                self.scheduled_date,
                self.scheduled_time,
                self.scheduled_end_time,
            ),
            F::DeadlineDate | F::DeadlineTime => {
                day_and_time(self.deadline_date, self.deadline_time, None)
            }
            F::DeadlineReminder => {
                let days = self.deadline_reminder_days;
                match days.and_then(|days| u32::try_from(days).ok()) {
                    Some(days) => key("dialogs.task.fields.deadlineReminder.option")
                        .with("count", days)
                        .into(),
                    None => key("dialogs.task.fields.deadlineReminder.default").into(),
                }
            }
            F::Recurrence => match &self.recurrence {
                Some(repeat) => task_repeat_words(repeat)?.into(),
                None => none(),
            },
            F::Resurface => day_or_none(self.resurface_date),
            F::Parent => named(self.parent_id.as_deref(), &|_| None)?,
            F::Section => {
                let section = |id: &str| words.names.sections.get(id).cloned();
                named(self.section_id.as_deref(), &section)?
            }
            F::Color => {
                let label = self.color_label.as_ref().map(|label| label.0.as_str());
                named(label, &|id| words.names.colours.get(id).cloned())?
            }
            F::Reminders => reminders(&self.reminders, ItemKind::Task, false),
            F::Sound => return None,
            F::Assignees => {
                let names = self.assignees.iter().map(|user| user.name.as_str().into());
                listed(names.collect())
            }
        })
    }
}

impl Told for Contact {
    type Field = ContactField;

    /// As its editor calls it.
    fn label(field: ContactField, _: &PendingWords, _: bool) -> Sentence {
        use ContactField as F;
        key(match field {
            F::Name => return said("part.name"),
            F::Organization => "dialogs.contact.organizationLabel",
            F::JobTitle => "dialogs.contact.jobTitleLabel",
            F::Department => "dialogs.contact.departmentLabel",
            F::Emails => "dialogs.contact.emailsLabel",
            F::PhoneNumbers => "dialogs.contact.phoneNumbersLabel",
            F::Urls => "dialogs.contact.urlsLabel",
            F::Birthday => "dialogs.contact.birthdayLabel",
            F::Anniversary => "dialogs.contact.anniversaryLabel",
            F::Notes => "dialogs.contact.notesLabel",
            F::Addresses => "dialogs.contact.addressesLabel",
            F::Members => "dialogs.contact.membersLabel",
        })
    }

    fn text(&self, field: ContactField, _: &PendingWords) -> Option<Slot> {
        use ContactField as F;
        Some(match field {
            F::Name => quoted(Some(&self.display_name)),
            F::Organization => quoted(self.organization.as_deref()),
            F::JobTitle => quoted(self.job_title.as_deref()),
            F::Department => quoted(self.department.as_deref()),
            F::Emails => channels(&self.emails),
            F::PhoneNumbers => channels(&self.phone_numbers),
            F::Urls => channels(&self.urls),
            F::Birthday => day_of_a_year(self.birthday),
            F::Anniversary => day_of_a_year(self.anniversary),
            F::Notes => quoted(self.notes.as_deref()),
            F::Addresses => {
                let line = |address| quoted(Some(&address_line(address)));
                listed(self.addresses.iter().map(line).collect())
            }
            F::Members => {
                let members = self.members.as_deref().unwrap_or_default();
                if members.len() > MEMBERS_NAMED {
                    let count = u32::try_from(members.len()).unwrap_or(u32::MAX);
                    return Some(
                        key("dialogs.contact.memberCount")
                            .with("count", count)
                            .into(),
                    );
                }
                let names = members.iter().map(|member| {
                    let name = member.name.as_deref().map(str::trim);
                    let name = name.filter(|name| !name.is_empty());
                    Slot::from(name.unwrap_or(&member.email))
                });
                listed(names.collect())
            }
        })
    }
}

fn channels(values: &[ContactValue]) -> Slot {
    let values = values
        .iter()
        .map(|it| (it.value.trim(), it.label.as_deref()));
    let said_of = |(value, label): (&str, Option<&str>)| match label_words(label) {
        Some(label) => said("value.labelled")
            .with("value", value)
            .with("label", label)
            .into(),
        None => Slot::from(value),
    };
    let values = values.filter(|(value, _)| !value.is_empty());
    listed(values.map(said_of).collect())
}

/// An address in one line.
fn address_line(address: &ContactAddress) -> String {
    let all = |parts: &[&Option<String>], between: &str| {
        let parts = parts.iter().filter_map(|part| part.as_deref());
        let lines = parts.flat_map(str::lines).map(str::trim);
        let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
        lines.join(between)
    };
    let place = Some(all(&[&address.postal_code, &address.city], " "));
    all(
        &[&address.street, &place, &address.region, &address.country],
        ", ",
    )
}

impl Told for Event {
    type Field = EventPart;

    /// As its editor calls it.
    fn label(field: EventPart, _: &PendingWords, _: bool) -> Sentence {
        match field {
            EventPart::Title => key("dialogs.event.fields.title"),
            EventPart::Time => said("part.time"),
            EventPart::Repeat => said("part.recurrence"),
            EventPart::Location => key("dialogs.event.fields.location"),
            EventPart::Description => key("dialogs.event.fields.description"),
            EventPart::Reminders => said("part.reminders"),
            EventPart::Attendees => key("dialogs.event.fields.attendees"),
            EventPart::Color => key("dialogs.event.fields.colorLabel"),
            EventPart::Answer => key("dialogs.event.rsvp.yourResponseLabel"),
        }
    }

    fn text(&self, field: EventPart, words: &PendingWords) -> Option<Slot> {
        Some(match field {
            EventPart::Title => quoted(Some(&self.title)),
            EventPart::Time => event_time(self, words),
            EventPart::Repeat => repeat(Series::of(self), words),
            EventPart::Location => quoted(self.location.as_deref()),
            EventPart::Description => quoted(self.description.as_deref()),
            EventPart::Reminders => reminders(&self.reminders, ItemKind::Event, self.all_day),
            EventPart::Attendees => {
                listed(self.attendees.iter().map(|it| it.as_str().into()).collect())
            }
            EventPart::Color => return None,
            // A change that answers holds your answer alone.
            EventPart::Answer => key(match self.attendee_responses.first()?.status {
                AttendeeStatus::NeedsAction => "dialogs.event.rsvp.status.needs-action",
                AttendeeStatus::Accepted => "dialogs.event.rsvp.status.accepted",
                AttendeeStatus::Declined => "dialogs.event.rsvp.status.declined",
                AttendeeStatus::Tentative => "dialogs.event.rsvp.status.tentative",
            })
            .into(),
        })
    }
}

/// When an event takes place, on this device's clock; of a series, its first occurrence.
fn event_time(event: &Event, words: &PendingWords) -> Slot {
    if !event.all_day {
        return span(event.start, event.end, words);
    }
    let days = EventDays::of(event.start, event.end, true, words.device);
    match days.first == days.last {
        true => Slot::Date { date: days.first },
        false => said("value.days")
            .with("from", Slot::Date { date: days.first })
            .with("to", Slot::Date { date: days.last })
            .into(),
    }
}

/// What a meeting takes over from its event. What it had may not be known.
impl Told for BookedMeeting {
    type Field = MeetingField;

    fn one_with(field: MeetingField) -> MeetingField {
        match field {
            MeetingField::End => MeetingField::Start,
            field => field,
        }
    }

    fn label(field: MeetingField, words: &PendingWords, alone: bool) -> Sentence {
        let part = match field {
            MeetingField::Title => EventPart::Title,
            MeetingField::Start | MeetingField::End => EventPart::Time,
            MeetingField::Repeat => EventPart::Repeat,
            MeetingField::Occurrences => return said("part.occurrences"),
        };
        Event::label(part, words, alone)
    }

    fn text(&self, field: MeetingField, words: &PendingWords) -> Option<Slot> {
        if field == MeetingField::Title {
            return (!self.title.is_empty()).then(|| quoted(Some(&self.title)));
        }
        let (start, end) = (self.start?, self.end?);
        Some(match field {
            MeetingField::Repeat => {
                let series = self.repeat.as_ref().map(|repeat| Series {
                    start,
                    rrule: &repeat.rrule,
                    exceptions: &[],
                    all_day: false,
                    tzid: Some(&repeat.timezone),
                });
                repeat(series, words)
            }
            MeetingField::Occurrences => return dates_apart(self, words),
            _ => span(start, end, words),
        })
    }
}

/// The dates of a series that are different, on this device's clock: which are left out,
/// and what the others are. `None` where there are too many to name.
fn dates_apart(meeting: &BookedMeeting, words: &PendingWords) -> Option<Slot> {
    if meeting.apart.len() > DATES_NAMED {
        return None;
    }
    let apart = meeting.apart.iter().map(|date| {
        let day = words.day_of(date.slot);
        let Some(held) = &date.held else {
            return said("value.leftOut").with("day", day);
        };
        let span = span(held.start, held.end, words);
        let value = match held.title == meeting.title {
            true => span,
            false => said("beside")
                .with("first", quoted(Some(&held.title)))
                .with("next", span)
                .into(),
        };
        said("value.instead").with("day", day).with("value", value)
    });
    let all = apart.reduce(|all, next| said("value.then").with("first", all).with("next", next));
    Some(all.map_or_else(none, Slot::from))
}

impl PendingWords {
    /// Of a deletion or an answer you decide about: what somebody else changed there. Where
    /// the account changed, all that is different there comes first: it says whether that is
    /// your item at all. Of a task to be created: its days. Of what you moved, before all
    /// that from which list or calendar to which.
    pub(super) fn parts(&self, change: &PendingChange) -> Vec<Sentence> {
        let Some(what) = &change.what else {
            return Vec::new();
        };
        let mut parts: Vec<_> = self.way_of(change).into_iter().collect();
        parts.extend(match what {
            PendingWhat::Task(edit) if change.kind.creates() => self.days_of(edit),
            PendingWhat::Task(edit) => self.parts_of(change, edit),
            PendingWhat::Contact(edit) => self.parts_of(change, edit),
            PendingWhat::Event(edit) => self.parts_of(change, edit),
            PendingWhat::Meeting(edit) => self.parts_of(change, edit),
        });
        parts
    }

    /// From which container to which `change` moves its item, where both have a name here.
    /// An occurrence can become an event of its own in the same calendar.
    fn way_of(&self, change: &PendingChange) -> Option<Sentence> {
        let from = &change.origin.as_ref()?.list_id;
        let to = &change.list_id;
        let subject = change.kind.subject();
        let word = match subject {
            Subject::Task => "changed.moved",
            Subject::Contact => "changed.movedBook",
            Subject::Event | Subject::Meeting => "changed.movedCalendar",
        };
        if from == to {
            return None;
        }
        let name = |id| self.names.container(subject, id);
        Some(said(word).with("from", name(from)?).with("to", name(to)?))
    }

    /// The days a task to be created has.
    fn days_of(&self, edit: &PendingEdit<Task, TaskField>) -> Vec<Sentence> {
        let Some(task) = &edit.after else {
            return Vec::new();
        };
        let days = [
            (TaskField::ScheduledDate, task.scheduled_date),
            (TaskField::DeadlineDate, task.deadline_date),
            (TaskField::Resurface, task.resurface_date),
        ];
        let days = days.into_iter().filter(|(_, day)| day.is_some());
        days.filter_map(|(field, _)| {
            let label = Task::label(field, self, false);
            let value = task.text(field, self)?;
            Some(
                said("changed.created")
                    .with("label", label)
                    .with("value", value),
            )
        })
        .collect()
    }

    fn parts_of<T: Told>(
        &self,
        change: &PendingChange,
        edit: &PendingEdit<T, T::Field>,
    ) -> Vec<Sentence> {
        let shown = |fields: &[T::Field]| {
            let mut shown = Vec::new();
            for field in fields.iter().map(|field| T::one_with(*field)) {
                if !shown.contains(&field) {
                    shown.push(field);
                }
            }
            shown
        };
        let (yours, theirs) = (shown(&edit.fields), shown(&edit.their_fields));
        let all = edit.after.is_none()
            || change.account_changed
            || change.kind == OperationKind::AnswerEvent;
        let theirs_alone = theirs.iter().filter(|field| all && !yours.contains(field));
        theirs_alone
            .chain(&yours)
            .map(|field| {
                let (here, there) = (yours.contains(field), theirs.contains(field));
                self.part(*field, edit, here, there)
            })
            .collect()
    }

    /// `here`: you changed it, or it becomes as `after` has it once you insist; `there`:
    /// somebody else changed it.
    fn part<T: Told>(
        &self,
        field: T::Field,
        edit: &PendingEdit<T, T::Field>,
        here: bool,
        there: bool,
    ) -> Sentence {
        let changed = |word: &str, alone: bool| {
            said(&format!("changed.{word}")).with("label", T::label(field, self, alone))
        };
        let from = edit.before.text(field, self);
        let now = match edit.theirs.as_ref().filter(|_| there) {
            Some(theirs) => theirs.text(field, self),
            None => from.clone(),
        };
        let Some(after) = edit.after.as_ref().filter(|_| here) else {
            return match (from, now) {
                (Some(from), Some(now)) if from != now => changed("thereFrom", false)
                    .with("from", from)
                    .with("now", now),
                _ => changed("there", true),
            };
        };
        match (from, after.text(field, self), now) {
            (Some(from), Some(to), Some(now)) if there && from == to && now != to => {
                changed("undone", false).with("to", to).with("now", now)
            }
            // Two values may read the same here and still not be.
            (Some(from), Some(to), Some(now)) if from != to && !(there && now == from) => {
                let known = |word| changed(word, false).with("from", from).with("to", to);
                match there {
                    true => known("both").with("now", now),
                    false => known("hereFrom"),
                }
            }
            _ if there => changed("hereAndThere", true),
            _ => changed("here", true),
        }
    }
}
