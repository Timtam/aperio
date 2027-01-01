//! The reminders of a form: which kinds a row may be, how it reads, and what a change makes
//! of it (DESIGN-core-frontends.md §3.37).
//!
//! "At the start" is stored as no minutes before it and "after the start" as fewer than
//! none, as every provider writes them; the same from the end. The rows of an appointment
//! without a time are a day and a time of day, as the planner rings what such an appointment
//! brought: whole days at the time a day starts in Aperio, anything else counted from the
//! midnight the day begins with.

use chrono::{DateTime, Duration, NaiveDateTime, NaiveTime, Timelike, Utc};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::container::OWN;
use crate::expansion::device_zone;
use crate::message::{key, Message, Sentence};
use crate::question::{Agree, Ahead, Question};
use crate::reminder_words::{reminder_phrase, ItemKind};
use crate::task_form::minutes;
use crate::written_anew::reminders_lost;
use crate::{
    apart, PlacedReminder, Reminder, ReminderCapabilities, ReminderKind, SoundConfig, WallPolicy,
    Zone,
};

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;
/// How far from the start or the end a new one is.
const AT_FIRST: i64 = 15;
/// The time of day one gets that is to have its own, as the iPhone sets it.
const OWN_TIME: i64 = 9 * HOUR;

/// Whose reminders they are.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "of", rename_all = "snake_case")]
pub enum RemindersOf {
    Task {
        /// What its list keeps. None where that is not known.
        #[serde(default)]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        keeps: Option<ReminderCapabilities>,
    },
    Event {
        all_day: bool,
        /// None where it is not listed yet.
        calendar: Option<RemindingCalendar>,
        /// Its calendar can only be read. What it brought is read then, and what you add is
        /// Aperio's own.
        is_to_read: bool,
    },
    /// What a calendar reminds you of by itself.
    Calendar { calendar: RemindingCalendar },
}

/// The part of a calendar that is asked here.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RemindingCalendar {
    pub account_id: String,
    pub read_only: bool,
    /// One of the device's own.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub is_on_device: bool,
    /// Set where it shows the birthdays of an address book.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(type = "unknown", optional))]
    pub birthdays: Option<IgnoredAny>,
    #[serde(default)]
    #[cfg_attr(
        feature = "ts-export",
        ts(as = "Option<ReminderCapabilities>", optional)
    )]
    pub reminder_capabilities: ReminderCapabilities,
}

/// The kinds a row offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ReminderRowKind {
    BeforeStart,
    AtStart,
    AfterStart,
    OnTheDay,
    DaysBefore,
    DaysAfter,
    BeforeEnd,
    AtEnd,
    AfterEnd,
    Moment,
    AppStart,
    /// Sent by the calendar's provider. It can be left or made another, and never chosen.
    Email,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ReminderUnit {
    Minutes,
    Hours,
    Days,
}

/// The reminders of a form, as they are shown.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RemindersShown {
    /// Stands there instead of all of them: Aperio never reminds you here.
    pub never: Option<Message>,
    /// What the calendar brought and keeps as it is.
    pub brought: Vec<Message>,
    pub rows: Vec<ReminderRow>,
    /// What the choice of a place means, or that Aperio keeps some itself, where that needs
    /// saying.
    pub hint: Option<Message>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReminderRow {
    /// Where it is among the reminders of the form.
    pub at: usize,
    pub kind: ReminderRowKind,
    pub kinds: Vec<OfferedReminderKind>,
    /// How far it is from the start or the end.
    pub distance: Option<ReminderDistance>,
    /// How many days it is from the day itself.
    pub days: Option<u32>,
    /// Whether it rings as the day starts or at a time of its own, where that is asked.
    pub time: Option<ReminderTime>,
    /// On the clock of the device.
    #[cfg_attr(feature = "ts-export", ts(type = "string | null"))]
    pub moment: Option<NaiveDateTime>,
    pub hint: Option<Message>,
    /// It rings here, with a sound that can be its own.
    pub has_sound: bool,
    /// Where it can be kept, where that makes a difference.
    pub place: Option<ReminderPlace>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OfferedReminderKind {
    pub kind: ReminderRowKind,
    pub label: Message,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReminderDistance {
    pub count: u32,
    pub unit: ReminderUnit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReminderTime {
    #[serde(with = "minutes")]
    #[cfg_attr(feature = "ts-export", ts(type = "string | null"))]
    pub own: Option<NaiveTime>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReminderPlace {
    /// It goes with the event, so that others are reminded too.
    pub is_attached: bool,
    /// What that is called here.
    pub attached: Message,
}

/// What is done to the reminders of a form.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum RemindersChange {
    Add,
    Remove {
        at: usize,
    },
    Set {
        at: usize,
        change: ReminderRowChange,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "set", rename_all = "snake_case")]
pub enum ReminderRowChange {
    Kind {
        to: ReminderRowKind,
    },
    Distance {
        to: ReminderDistance,
    },
    Days {
        to: u32,
    },
    /// Whether it has a time of its own.
    HasTime {
        to: bool,
    },
    Time {
        #[serde(with = "minutes")]
        #[cfg_attr(feature = "ts-export", ts(type = "string | null"))]
        to: Option<NaiveTime>,
    },
    Moment {
        #[cfg_attr(feature = "ts-export", ts(type = "string"))]
        to: NaiveDateTime,
    },
    Attached {
        to: bool,
    },
    Sound {
        to: Option<SoundConfig>,
    },
}

/// When and where a change is made.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReminderNow {
    pub now: DateTime<Utc>,
    pub device: Option<String>,
}

impl ReminderUnit {
    fn minutes(self) -> i64 {
        match self {
            Self::Minutes => 1,
            Self::Hours => HOUR,
            Self::Days => DAY,
        }
    }
}

/// What the rows of a form may be.
struct Rows<'a> {
    of: &'a RemindersOf,
    calendar: Option<&'a RemindingCalendar>,
    all_day: bool,
    is_to_read: bool,
}

impl<'a> Rows<'a> {
    fn new(of: &'a RemindersOf) -> Self {
        let (calendar, all_day, is_to_read) = match of {
            RemindersOf::Task { .. } => (None, false, false),
            RemindersOf::Event {
                all_day,
                calendar,
                is_to_read,
            } => (calendar.as_ref(), *all_day, *is_to_read),
            // Birthdays have no time.
            RemindersOf::Calendar { calendar } => (
                Some(calendar),
                calendar.birthdays.is_some(),
                calendar.read_only,
            ),
        };
        Self {
            of,
            calendar,
            all_day,
            is_to_read,
        }
    }

    fn item(&self) -> ItemKind {
        match self.of {
            RemindersOf::Task { .. } => ItemKind::Task,
            _ => ItemKind::Event,
        }
    }

    /// Whether it makes a difference where a reminder is kept. Others see what goes with an
    /// event, but not in a calendar of Aperio's own. What a calendar does either goes into
    /// each new event or is added to all of them, in any calendar.
    fn has_place(&self) -> bool {
        let is_shared = match self.of {
            RemindersOf::Calendar { .. } => true,
            _ => self
                .calendar
                .is_some_and(|calendar| calendar.account_id != OWN),
        };
        is_shared && !self.is_to_read
    }

    /// Whether `row` would ring as one of `kind`. What stays in Aperio always does, whatever
    /// the calendar or the list keeps, but for what only a store of its own can.
    fn arrives(&self, row: &PlacedReminder, kind: &ReminderKind) -> bool {
        if self.item() == ItemKind::Task {
            return !matches!(kind, ReminderKind::RelativeToEnd { .. });
        }
        let keeps = self.calendar.map(|calendar| calendar.reminder_capabilities);
        if matches!(kind, ReminderKind::AppStart) {
            // Not by itself: it is one of an entry.
            let is_default = matches!(self.of, RemindersOf::Calendar { .. });
            return !is_default && keeps.is_some_and(|keeps| keeps.app_start);
        }
        keeps.unwrap_or_default().keeps(kind)
            || self.is_to_read
            || (self.has_place() && !row.attach)
    }

    fn is_brought(&self, row: &PlacedReminder) -> bool {
        self.is_to_read && row.attach && matches!(self.of, RemindersOf::Event { .. })
    }

    /// The kind `row` reads as.
    fn kind(&self, row: &PlacedReminder) -> ReminderRowKind {
        use ReminderRowKind as Is;
        match row.reminder.kind {
            ReminderKind::Relative { minutes_before } if self.all_day => {
                match OnDay::of(minutes_before).day {
                    0 => Is::OnTheDay,
                    ..0 => Is::DaysBefore,
                    _ => Is::DaysAfter,
                }
            }
            ReminderKind::Relative { minutes_before } => match minutes_before {
                0 => Is::AtStart,
                ..0 => Is::AfterStart,
                _ => Is::BeforeStart,
            },
            ReminderKind::RelativeToEnd { minutes_before } => match minutes_before {
                0 => Is::AtEnd,
                ..0 => Is::AfterEnd,
                _ => Is::BeforeEnd,
            },
            ReminderKind::Absolute { .. } => Is::Moment,
            ReminderKind::AppStart => Is::AppStart,
            ReminderKind::Email { .. } => Is::Email,
        }
    }

    /// Those `row` may be, and the one it is in any case.
    fn kinds(&self, row: &PlacedReminder) -> Vec<ReminderRowKind> {
        use ReminderRowKind as Is;
        let own = self.kind(row);
        let relative = |minutes_before| ReminderKind::Relative { minutes_before };
        let from_end = |minutes_before| ReminderKind::RelativeToEnd { minutes_before };
        let moment = ReminderKind::Absolute {
            at: DateTime::UNIX_EPOCH,
        };
        let (timed, all_day) = (Some(false), Some(true));
        let all = [
            (Is::OnTheDay, all_day, relative(0)),
            (Is::DaysBefore, all_day, relative(DAY)),
            (Is::DaysAfter, all_day, relative(-DAY)),
            (Is::BeforeStart, timed, relative(AT_FIRST)),
            (Is::AtStart, timed, relative(0)),
            (Is::AfterStart, timed, relative(-AT_FIRST)),
            (Is::BeforeEnd, timed, from_end(AT_FIRST)),
            (Is::AtEnd, timed, from_end(0)),
            (Is::Moment, None, moment),
            (Is::AppStart, None, ReminderKind::AppStart),
        ];
        let offered = |days: Option<bool>, kind: &ReminderKind| {
            days.is_none_or(|all_day| all_day == self.all_day) && self.arrives(row, kind)
        };
        let all = all.iter();
        let mut kinds: Vec<_> = all
            .filter(|(kind, days, as_kind)| *kind == own || offered(*days, as_kind))
            .map(|(kind, ..)| *kind)
            .collect();
        // Only a calendar brings one of the others.
        if !kinds.contains(&own) {
            let after = [Is::BeforeEnd, Is::AtEnd];
            let at = kinds.iter().rposition(|kind| after.contains(kind));
            let at = at.filter(|_| own == Is::AfterEnd).map(|at| at + 1);
            kinds.insert(at.unwrap_or(kinds.len()), own);
        }
        kinds
    }

    fn label(&self, kind: ReminderRowKind, row: &PlacedReminder) -> Message {
        use ReminderRowKind as Is;
        let is_task = self.item() == ItemKind::Task;
        let word = match kind {
            Is::BeforeStart if is_task => "relativeTask",
            Is::BeforeStart => "relativeEvent",
            Is::AtStart if is_task => "atDue",
            Is::AtStart => "atStart",
            Is::AfterStart if is_task => "afterDue",
            Is::AfterStart => "afterStart",
            Is::OnTheDay => "onTheDay",
            Is::DaysBefore => "daysBefore",
            Is::DaysAfter => "daysAfter",
            Is::BeforeEnd => "beforeEnd",
            Is::AtEnd => "atEnd",
            Is::AfterEnd => "afterEnd",
            Is::Moment => "absolute",
            Is::AppStart => "appStart",
            // It has no fields of its own, so that it says when as well.
            Is::Email => return self.phrase(row),
        };
        key(format!("reminders.kind.{word}")).into()
    }

    /// How far before the start or the end `row` is, where it is so many minutes and not a day.
    fn distance(&self, row: &PlacedReminder) -> Option<i64> {
        let from = match row.reminder.kind {
            ReminderKind::Relative { minutes_before } if !self.all_day => minutes_before,
            ReminderKind::RelativeToEnd { minutes_before } => minutes_before,
            _ => return None,
        };
        (from != 0).then_some(from)
    }

    fn phrase(&self, row: &PlacedReminder) -> Message {
        reminder_phrase(&row.reminder.kind, self.item(), self.all_day)
    }

    fn row(&self, at: usize, row: &PlacedReminder, device: &Zone) -> ReminderRow {
        use ReminderRowKind as Is;
        let kind = self.kind(row);
        let on_day = match row.reminder.kind {
            ReminderKind::Relative { minutes_before } if self.all_day => {
                Some(OnDay::of(minutes_before))
            }
            _ => None,
        };
        // A time on the day itself comes after its midnight.
        let has_time = |on: &OnDay| {
            on.day != 0
                || on.time.is_some()
                || self.arrives(row, &ReminderKind::Relative { minutes_before: -1 })
        };
        let kinds = self.kinds(row).into_iter().map(|kind| OfferedReminderKind {
            kind,
            label: self.label(kind, row),
        });
        let hint = (kind == Is::AppStart).then_some(match self.of {
            RemindersOf::Calendar { .. } => "reminders.appStartNotForDefaults",
            _ => "reminders.appStartHint",
        });
        let attached = match self.of {
            RemindersOf::Calendar { .. } => "reminders.placement.attach",
            _ => "reminders.placement.attachEvent",
        };
        ReminderRow {
            at,
            kind,
            kinds: kinds.collect(),
            distance: self.distance(row).map(distance),
            days: on_day.filter(|on| on.day != 0).map(|on| on.days()),
            time: on_day.filter(has_time).map(|on| ReminderTime {
                own: on.time.map(time_of_day),
            }),
            moment: match row.reminder.kind {
                ReminderKind::Absolute { at } => Some(device.wall(at)),
                _ => None,
            },
            hint: hint.map(|hint| key(hint).into()),
            has_sound: !matches!(kind, Is::AppStart | Is::Email),
            // Aperio sends no mail: only the provider's calendar keeps such a one.
            place: (self.has_place() && kind != Is::Email).then(|| ReminderPlace {
                is_attached: row.attach,
                attached: key(attached).into(),
            }),
        }
    }

    /// What `row` becomes when it is made a `kind`.
    fn made(&self, row: &PlacedReminder, kind: ReminderRowKind, at: &ReminderNow) -> ReminderKind {
        use ReminderRowKind as Is;
        let relative = |minutes_before| ReminderKind::Relative { minutes_before };
        let from_end = |minutes_before| ReminderKind::RelativeToEnd { minutes_before };
        match kind {
            // It would lose how far it is.
            kind if kind == self.kind(row) => row.reminder.kind.clone(),
            Is::BeforeStart => relative(AT_FIRST),
            Is::AtStart | Is::OnTheDay => relative(0),
            Is::AfterStart => relative(-AT_FIRST),
            Is::DaysBefore => relative(DAY),
            Is::DaysAfter => relative(-DAY),
            Is::BeforeEnd => from_end(AT_FIRST),
            Is::AtEnd => from_end(0),
            Is::AfterEnd => from_end(-AT_FIRST),
            Is::Moment => ReminderKind::Absolute {
                at: tomorrow(at.now, &device_zone(at.device.as_deref())),
            },
            Is::AppStart => ReminderKind::AppStart,
            Is::Email => row.reminder.kind.clone(),
        }
    }
}

/// A reminder of an appointment without a time.
#[derive(Clone, Copy)]
struct OnDay {
    /// 0 is the day itself, fewer are before it.
    day: i64,
    /// In minutes from its midnight. None as the day starts in Aperio.
    time: Option<i64>,
}

impl OnDay {
    fn of(minutes_before: i64) -> Self {
        let from_midnight = -minutes_before;
        let time = from_midnight.rem_euclid(DAY);
        Self {
            day: from_midnight.div_euclid(DAY),
            time: (time != 0).then_some(time),
        }
    }

    fn days(self) -> u32 {
        whole(self.day.abs())
    }

    /// As many days from the day itself on the same side of it.
    fn with_days(self, days: u32) -> Self {
        let days = i64::from(days.max(1));
        Self {
            day: if self.day < 0 { -days } else { days },
            ..self
        }
    }

    /// Midnight counts as the whole day.
    fn minutes_before(self) -> i64 {
        -(self.day * DAY + self.time.unwrap_or(0))
    }
}

fn whole(count: i64) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn time_of_day(minutes: i64) -> NaiveTime {
    NaiveTime::MIN + Duration::minutes(minutes)
}

/// In the largest unit that leaves no rest.
fn distance(minutes: i64) -> ReminderDistance {
    let minutes = minutes.abs();
    let units = [ReminderUnit::Days, ReminderUnit::Hours];
    let unit = units.into_iter().find(|unit| minutes % unit.minutes() == 0);
    let unit = unit.unwrap_or(ReminderUnit::Minutes);
    ReminderDistance {
        count: whole(minutes / unit.minutes()),
        unit,
    }
}

/// As far as `to`, on the side of the start or the end it is on.
fn as_far(minutes: i64, to: ReminderDistance) -> i64 {
    let far = i64::from(to.count.max(1)) * to.unit.minutes();
    if minutes < 0 {
        -far
    } else {
        far
    }
}

/// Tomorrow at this hour, on the hour: far enough away that nobody keeps it by accident.
fn tomorrow(now: DateTime<Utc>, device: &Zone) -> DateTime<Utc> {
    let here = device.wall(now);
    let hour = NaiveTime::from_hms_opt(here.hour(), 0, 0).unwrap_or_default();
    let there = (here.date() + Duration::days(1)).and_time(hour);
    let at = device.to_utc(there, WallPolicy::Rfc5545);
    at.unwrap_or(now + Duration::days(1))
}

pub fn reminders_shown(
    reminders: &[PlacedReminder],
    of: &RemindersOf,
    device: Option<&str>,
) -> RemindersShown {
    let form = Rows::new(of);
    if form.calendar.is_some_and(|calendar| calendar.is_on_device) {
        return RemindersShown {
            never: Some(key("reminders.deviceCalendarNoReminders").into()),
            brought: Vec::new(),
            rows: Vec::new(),
            hint: None,
        };
    }
    let device = device_zone(device);
    let brought = reminders.iter().filter(|row| form.is_brought(row));
    let own = reminders.iter().enumerate();
    let own = own.filter(|(_, row)| !form.is_brought(row));
    RemindersShown {
        never: None,
        brought: brought.map(|row| form.phrase(row)).collect(),
        rows: own.map(|(at, row)| form.row(at, row, &device)).collect(),
        hint: hint(reminders, &form).map(|hint| key(hint).into()),
    }
}

/// What is said of all the reminders: what the places of a calendar's are, and that Aperio
/// keeps some of a task's itself.
fn hint(reminders: &[PlacedReminder], form: &Rows) -> Option<&'static str> {
    match *form.of {
        RemindersOf::Calendar { .. } => form
            .has_place()
            .then_some("dialogs.settings.calendars.hintPlacement"),
        RemindersOf::Task { keeps } => {
            let reminders: Vec<_> = reminders.iter().map(|row| row.reminder.clone()).collect();
            let (_, in_aperio) = apart(&reminders, &[], keeps?);
            (!in_aperio.is_empty()).then_some("reminders.keptInAperio")
        }
        RemindersOf::Event { .. } => None,
    }
}

/// The reminders after `change`. One that names none of them changes nothing.
pub fn reminders_with(
    mut reminders: Vec<PlacedReminder>,
    of: &RemindersOf,
    change: RemindersChange,
    at: &ReminderNow,
) -> Vec<PlacedReminder> {
    let form = Rows::new(of);
    match change {
        RemindersChange::Add => reminders.push(PlacedReminder {
            reminder: Reminder {
                kind: ReminderKind::Relative {
                    minutes_before: if form.all_day { 0 } else { AT_FIRST },
                },
                sound: None,
            },
            // What you add to an event goes with it, and what a calendar does stays here.
            attach: matches!(of, RemindersOf::Event { .. }) && !form.is_to_read,
        }),
        RemindersChange::Remove { at } if at < reminders.len() => {
            reminders.remove(at);
        }
        RemindersChange::Remove { .. } => {}
        RemindersChange::Set { at: row, change } => {
            if let Some(row) = reminders.get_mut(row) {
                set(row, &form, change, at);
            }
        }
    }
    reminders
}

fn set(row: &mut PlacedReminder, form: &Rows, change: ReminderRowChange, at: &ReminderNow) {
    use ReminderRowChange as Set;
    if let Set::Kind { to } = change {
        row.reminder.kind = form.made(row, to, at);
        return;
    }
    let (all_day, from) = (form.all_day, form.distance(row));
    match (&mut row.reminder.kind, change) {
        (_, Set::Attached { to }) => row.attach = to,
        (_, Set::Sound { to }) => row.reminder.sound = to,
        (ReminderKind::Absolute { at: moment }, Set::Moment { to }) => {
            let device = device_zone(at.device.as_deref());
            if let Some(to) = device.to_utc(to, WallPolicy::Rfc5545) {
                *moment = to;
            }
        }
        (ReminderKind::Relative { minutes_before }, Set::Days { to }) if all_day => {
            let on = OnDay::of(*minutes_before);
            if on.day != 0 {
                *minutes_before = on.with_days(to).minutes_before();
            }
        }
        (ReminderKind::Relative { minutes_before }, Set::HasTime { to }) if all_day => {
            let on = OnDay::of(*minutes_before);
            let time = to.then(|| on.time.unwrap_or(OWN_TIME));
            *minutes_before = OnDay { time, ..on }.minutes_before();
        }
        (ReminderKind::Relative { minutes_before }, Set::Time { to: Some(to) }) if all_day => {
            let on = OnDay::of(*minutes_before);
            let time = Some(i64::from(to.num_seconds_from_midnight() / 60));
            *minutes_before = OnDay { time, ..on }.minutes_before();
        }
        (
            ReminderKind::Relative { minutes_before }
            | ReminderKind::RelativeToEnd { minutes_before },
            Set::Distance { to },
        ) => {
            if let Some(from) = from {
                *minutes_before = as_far(from, to);
            }
        }
        _ => {}
    }
}

/// What a calendar reminds you of by itself, as an event of it takes it.
///
/// One list is for events with a time and without. On whole days its minutes are read as
/// days, the nearest: "15 minutes before" is the day itself, not 23:45 the evening before.
fn default_for(kind: &ReminderKind, all_day: bool) -> ReminderKind {
    match *kind {
        ReminderKind::Relative { minutes_before } if all_day => ReminderKind::Relative {
            minutes_before: nearest_day(minutes_before) * DAY,
        },
        ReminderKind::RelativeToEnd { minutes_before } if all_day => ReminderKind::RelativeToEnd {
            minutes_before: days_before_end(minutes_before) * DAY,
        },
        _ => kind.clone(),
    }
}

/// Half a day counts away from the start.
pub fn nearest_day(minutes: i64) -> i64 {
    (minutes.abs() + DAY / 2) / DAY * minutes.signum()
}

/// At least one, so that it rings on the last day and never once it is over.
pub fn days_before_end(minutes: i64) -> i64 {
    if minutes < 0 {
        nearest_day(minutes)
    } else {
        ((minutes + DAY - 1) / DAY).max(1)
    }
}

/// Those of a calendar's own reminders that go into a new event of it.
pub fn defaults_attached(defaults: &[PlacedReminder], all_day: bool) -> Vec<PlacedReminder> {
    let attached = defaults.iter().filter(|row| row.attach);
    attached
        .map(|row| PlacedReminder {
            reminder: Reminder {
                kind: default_for(&row.reminder.kind, all_day),
                sound: row.reminder.sound.clone(),
            },
            attach: true,
        })
        .collect()
}

/// The question before a calendar's own reminders are set `to` some of which it does not
/// keep in its events. What it does not keep `now` was asked about before.
pub fn ask_defaults(
    calendar: &str,
    keeps: ReminderCapabilities,
    now: &[PlacedReminder],
    to: &[PlacedReminder],
) -> Option<Question> {
    let lost = |rows: &[PlacedReminder]| {
        let attached = rows.iter().filter(|row| row.attach);
        let attached: Vec<_> = attached.map(|row| row.reminder.clone()).collect();
        reminders_lost([attached.as_slice()], keeps)
    };
    let (before, after) = (lost(now), lost(to));
    let word = |word: &str| key(format!("dialogs.settings.calendars.defaultsAsk.{word}"));
    let told = |name: &str| word(name).with("calendar", calendar);
    let mut reasons: Vec<Sentence> = Vec::new();
    for ((name, after), (_, before)) in after.each().into_iter().zip(before.each()) {
        if after > before {
            reasons.push(told(name).with("count", after));
        }
    }
    if reasons.is_empty() {
        return None;
    }
    let yes = Agree {
        label: word("yes"),
        destructive: false,
    };
    let text = Message(reasons).then(word("ask"));
    let then = Ahead::default();
    Some(Question::to_agree(
        "defaults",
        word("title"),
        text,
        yes,
        then,
    ))
}

#[cfg(test)]
#[path = "reminder_rows_tests.rs"]
mod tests;
