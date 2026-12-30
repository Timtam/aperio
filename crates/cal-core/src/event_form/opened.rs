//! What a form is filled with: an event that is stored, one of a file, a new one, and what an
//! earlier event of the same name lends that.

use chrono::NaiveTime;

use super::*;
use crate::event_repeat::EndClock;
use crate::event_zone_form::{open_event_zones, EdgeClock};
use crate::home::{FilledGoes, NamedHome};
use crate::rrule_parts::{split_until, with_until};
use crate::Reminder;

/// A new event, as far as it is known where it is asked for.
#[derive(Clone, Debug, Default)]
pub struct NewEventIn<'a> {
    pub calendar_id: &'a str,
    pub title: &'a str,
    pub day: Option<NaiveDate>,
    pub time: Option<NaiveTime>,
    pub now: DateTime<Utc>,
}

/// A form an earlier event was filled into.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventFormFilled {
    pub form: EventForm,
    /// Why it does not go to the calendar of the earlier one.
    pub note: Option<Message>,
}

fn blank(calendar_id: &str) -> EventForm {
    EventForm {
        title: String::new(),
        calendar_id: calendar_id.to_owned(),
        location: String::new(),
        description: String::new(),
        all_day: false,
        times: TypedTimes {
            start: Default::default(),
            end: Default::default(),
            start_clock: EdgeClock::Device,
            end_clock: EdgeClock::Device,
        },
        repeat: EventRepeat::default(),
        set: None,
        color_label: None,
        reminders: Vec::new(),
        reminders_from: RemindersFrom::Own,
        attendees: Vec::new(),
        notify: true,
        way: None,
        signature: None,
        scope: EditScope::Series,
        zones: EventZoneState::default(),
        answered: None,
        unanswered: None,
        becomes: None,
        taken_as: None,
    }
}

/// `form` with its times on the clocks its zones give them.
fn placed(
    mut form: EventForm,
    given: &EventFormGiven,
    times: impl FnOnce([EdgeClock; 2]) -> TypedTimes,
) -> EventForm {
    let view = Form { held: &form, given }.zone_view();
    let clocks = view.map_or([EdgeClock::Device, EdgeClock::Device], |view| {
        [view.start.clock, view.end.clock]
    });
    let [start_clock, end_clock] = clocks.clone();
    form.times = TypedTimes {
        start_clock,
        end_clock,
        ..times(clocks)
    };
    form
}

fn attached(reminders: &[Reminder]) -> impl Iterator<Item = PlacedReminder> + '_ {
    reminders.iter().map(|reminder| PlacedReminder {
        reminder: reminder.clone(),
        attach: true,
    })
}

/// Those `reminders`, or where there are none those of its calendar.
fn remind_of(form: &mut EventForm, reminders: &[Reminder], given: &EventFormGiven) {
    form.reminders.extend(attached(reminders));
    if reminders.is_empty() {
        form.reminders_from = RemindersFrom::Calendar;
        given.remind_of_calendar(form);
    }
}

/// The repeat of something new: the end it reaches on `clock` is a day like one you typed
/// (141a).
fn of_its_own(rrule: &str, clock: &EndClock) -> EventRepeat {
    let read = EventRepeat::of(Some(rrule), Some(clock));
    let end = read.until.filter(|_| split_until(rrule).1.is_some());
    let text = end.map(|day| with_until(rrule, &format!("{}T235959Z", day.format("%Y%m%d"))));
    EventRepeat::of(Some(text.as_deref().unwrap_or(rrule)), None)
}

/// Whether the end `rrule` names is over on `today`.
fn is_over(rrule: &str, today: NaiveDate) -> bool {
    let (_, end) = split_until(rrule);
    let day = end.and_then(|end| end.get("UNTIL=".len()..)?.get(..8));
    let day = day.and_then(|day| NaiveDate::parse_from_str(day, "%Y%m%d").ok());
    day.is_some_and(|day| day < today)
}

pub(super) fn of_file(
    item: &ImportedEvent,
    calendar_id: &str,
    given: &EventFormGiven,
) -> EventForm {
    let clock = EndClock {
        start: item.start,
        all_day: item.all_day,
        tzid: item.tzid.clone(),
        device: given.device.clone(),
    };
    let rule = item.recurrence.as_ref().map(|it| it.rrule.trim());
    let rule = rule.filter(|rule| !rule.is_empty());
    let is_somebodys = item
        .organizer
        .as_deref()
        .is_some_and(|it| !it.trim().is_empty());
    // Whose somebody else's meeting is, only its calendar can say.
    let taken_as = (!is_somebodys).then_some(ImportedAs::New);
    let mut form = EventForm {
        title: item.title.clone(),
        location: item.location.clone().unwrap_or_default(),
        description: item.description.clone().unwrap_or_default(),
        all_day: item.all_day,
        repeat: rule.map_or_else(Default::default, |rule| of_its_own(rule, &clock)),
        attendees: item.attendees.clone(),
        zones: open_event_zones(Some(&item.into())),
        becomes: taken_as,
        taken_as,
        ..blank(calendar_id)
    };
    remind_of(&mut form, &item.reminders, given);
    showing(form, [item.start, item.end], given)
}

fn showing(form: EventForm, at: [DateTime<Utc>; 2], given: &EventFormGiven) -> EventForm {
    let device = given.device();
    match form.all_day {
        true => placed(form, given, |_| TypedTimes::of_days(at, device)),
        false => placed(form, given, |clocks| {
            TypedTimes::showing(at, clocks, device)
        }),
    }
}

impl EventForm {
    /// The form of what `given` was opened on, but for something new. `scope` is how much of
    /// its series is meant, and `private` the reminders Aperio keeps for it.
    #[must_use]
    pub fn opened(
        given: &EventFormGiven,
        calendar_id: &str,
        scope: EditScope,
        private: &[Reminder],
    ) -> Self {
        if let Some(item) = given.file() {
            return of_file(item, calendar_id, given);
        }
        let Some(shown) = given.shown() else {
            return blank(calendar_id);
        };
        // A changed occurrence has no rule of its own.
        let rule = rule_of(shown).or_else(|| rule_of(given.series()?));
        let row = match scope {
            EditScope::Occurrence => shown,
            EditScope::Series | EditScope::ThisAndFuture => given.series().unwrap_or(shown),
        };
        let mut form = Self {
            title: shown.title.clone(),
            location: shown.location.clone().unwrap_or_default(),
            description: shown.description.clone().unwrap_or_default(),
            all_day: shown.all_day,
            repeat: EventRepeat::of(rule, None),
            color_label: shown.color_label.clone(),
            attendees: shown.attendees.clone(),
            scope,
            zones: open_event_zones(Some(&row.into())),
            ..blank(&shown.calendar_id)
        };
        remind_of(&mut form, &shown.reminders, given);
        let private = private.iter().map(|reminder| PlacedReminder {
            reminder: reminder.clone(),
            attach: false,
        });
        form.reminders.extend(private);
        let form = showing(form, [shown.start, shown.end], given);
        let clock = Form { held: &form, given }.end_clock();
        Self {
            repeat: EventRepeat::of(rule, clock.as_ref()),
            ..form
        }
    }

    /// The form of a new event.
    #[must_use]
    pub fn of_new(new: &NewEventIn<'_>, given: &EventFormGiven) -> Self {
        let mut form = Self {
            title: new.title.to_owned(),
            ..blank(new.calendar_id)
        };
        remind_of(&mut form, &[], given);
        let own = given.calendar(new.calendar_id);
        form.sign(own.and_then(|calendar| calendar.signature.as_deref()));
        placed(form, given, |clocks| {
            TypedTimes::for_new(new.day, new.time, new.now, clocks, given.device())
        })
    }
}

/// What an earlier event of the same name lends `form`: everything but its day, which makes
/// this a new one. It goes to the calendar of the earlier one as well, unless it `stays`,
/// because you chose where it is.
///
/// What was deleted of an earlier series stays with that, and a series that is over by now
/// lends no repeat: nothing would come of it.
#[must_use]
pub fn event_form_filled(
    form: &EventForm,
    earlier: &Event,
    stays: bool,
    given: &EventFormGiven,
) -> EventFormFilled {
    let homes: Vec<_> = given.calendars.iter().map(NamedHome::from).collect();
    let goes = FilledGoes::of(&earlier.calendar_id, &homes, stays);
    let mut next = form.clone();
    let is_unsigned = form.signature.is_some() && signature_in(&form.description).is_none();
    if goes == FilledGoes::There && next.calendar_id != earlier.calendar_id {
        next.calendar_id.clone_from(&earlier.calendar_id);
        next.signature = None;
    }
    next.title.clone_from(&earlier.title);
    next.location = earlier.location.clone().unwrap_or_default();
    next.description = earlier.description.clone().unwrap_or_default();
    // The signature that stood there went with the text it stood in.
    if signature_in(&next.description) != next.signature {
        next.signature = None;
    }
    next.all_day = earlier.all_day;
    let clock = EndClock {
        start: earlier.start,
        all_day: earlier.all_day,
        tzid: earlier.tzid.clone(),
        device: given.device.clone(),
    };
    let rule = rule_of(earlier).filter(|rule| !is_over(rule, given.today));
    next.repeat = rule.map_or_else(Default::default, |rule| of_its_own(rule, &clock));
    next.color_label.clone_from(&earlier.color_label);
    next.reminders.clear();
    next.reminders_from = RemindersFrom::Chosen;
    remind_of(&mut next, &earlier.reminders, given);
    next.attendees.clone_from(&earlier.attendees);
    // To write to all of them again is for you to decide.
    next.notify &= next.attendees.is_empty();
    let mut next = Form { held: form, given }.switched(next).form;
    let device = given.device();
    if next.all_day {
        let days = TypedTimes::of_days([earlier.start, earlier.end], device).days();
        let more = days.map(|[first, last]| last - first);
        next.times.lasting_days(more.unwrap_or_default());
    } else {
        let long = (earlier.end - earlier.start).max(chrono::Duration::zero());
        next.times.lasting(long, device);
    }
    if is_unsigned {
        // It was taken out, and stays out.
        next.signature.clone_from(&form.signature);
    } else {
        let own = given.calendar(&next.calendar_id);
        next.sign(own.and_then(|calendar| calendar.signature.as_deref()));
    }
    EventFormFilled {
        note: goes.note(
            "dialogs.event.prefillCalendar",
            "calendar",
            &next.calendar_id,
            &homes,
        ),
        form: next,
    }
}

impl From<&FormCalendar> for NamedHome {
    fn from(calendar: &FormCalendar) -> Self {
        Self {
            id: calendar.id.clone(),
            name: calendar.name.clone(),
            read_only: calendar.read_only,
        }
    }
}
