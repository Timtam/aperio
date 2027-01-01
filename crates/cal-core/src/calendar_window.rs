//! What a calendar shows between two moments: which rows stand on which day,
//! with every rule about it already applied.
//!
//! A view brings the rows its calendars hold and the groups they belong to
//! ([`crate::event_group`]), and gets the days it draws:
//!
//! 1. A series is laid out into its occurrences ([`crate::expansion`]).
//! 2. Each stands on every day it covers ([`crate::event_days`]).
//! 3. A meeting of a videoconference account leaves a day on which its
//!    appointment stands too ([`crate::meeting_events`]).
//! 4. The copies of one appointment become one row
//!    ([`crate::event_group_fold`]).
//!
//! The last two are decided day by day. Across a week the occurrences of a
//! grouped series would look like copies that disagree about the time, and a
//! meeting would go missing on Tuesday because its room is used on Thursday.
//!
//! An event crosses once however often it is shown: a row of a day says which
//! one it is by its position.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, NaiveDate, NaiveTime, Timelike, Utc};
use serde::{Deserialize, Serialize};

use cal_zone::Zone;

use crate::event_days::{minutes_on, DayOfEvent, EventDays};
use crate::expansion::{expand, Row, Shown, ShownOccurrence};
use crate::group_suggestion::{find_copy, SuggestibleEvent};
use crate::meeting_events::{
    is_meeting_calendar, join_url_of, without_duplicate_meetings, MeetingRow,
};
use crate::message::{key, Message};
use crate::row_offers::{event_offers, EventOffers, ListedCalendar};
use crate::task_status::SubtaskProgress;
use crate::{
    collapse_event_groups, find_meeting_link_pairs, series_master_id, Event, EventGroup,
    FoldableEvent, LinkableEvent, MeetingLinkPair, SuggestionDecline, Task, OVERRIDE_ID_MARKER,
};

/// What the calendars show between two moments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CalendarWindow {
    /// The events in view, each once: a series by its one row.
    pub events: Vec<Event>,
    /// What they show, in the order it starts.
    pub shown: Vec<ShownEvent>,
    /// The groups they belong to, each whole: a copy in a calendar that is not
    /// shown counts too.
    pub groups: Vec<EventGroup>,
    /// The days something stands on, in order.
    pub days: Vec<WindowDay>,
    /// What each of `events` offers, in their order; empty until somebody asks
    /// ([`Self::with_offers`]).
    pub offers: Vec<EventOffers>,
    /// The tasks in view, each once; empty until somebody asks ([`Self::with_tasks`]).
    pub tasks: Vec<ShownTask>,
    /// Which of the calendars were never read for this time, to be said beside them: an
    /// empty day may be none there.
    pub unread: Option<Message>,
}

/// A task that is shown on some day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ShownTask {
    pub task: Task,
    /// How far the tasks below it are, where it has any.
    pub below: Option<SubtaskProgress>,
    /// The title of the task it is below.
    pub above: Option<String>,
}

/// A task on one day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskRow {
    /// Which of [`CalendarWindow::tasks`].
    pub task: usize,
    /// A turn of a task that repeats, and not the one it stands at: it can only be looked at.
    pub to_come: bool,
    /// The time it has on this day; without one it belongs to the whole day.
    #[cfg_attr(feature = "ts-export", ts(type = "string | null"))]
    pub time: Option<NaiveTime>,
    /// Until when it is planned.
    #[cfg_attr(feature = "ts-export", ts(type = "string | null"))]
    pub end_time: Option<NaiveTime>,
    /// It stands here because it is due and not because it is planned.
    pub is_due: bool,
}

/// An event as it is shown, or one occurrence of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ShownEvent {
    /// Which of [`CalendarWindow::events`].
    pub event: usize,
    /// `None` for the event as it stands.
    pub occurrence: Option<ShownOccurrence>,
    /// The days it covers, those out of view included.
    pub days: EventDays,
}

/// One day and its rows, in the order they start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct WindowDay {
    #[cfg_attr(feature = "ts-export", ts(type = "string"))]
    pub day: NaiveDate,
    pub rows: Vec<DayRow>,
    /// Two of what stands on it that look like one appointment
    /// ([`crate::group_suggestion`]), by their places in [`CalendarWindow::shown`]: to be
    /// offered, never to be done.
    pub look_alike: Option<(usize, usize)>,
    /// Its tasks: by priority, then by title.
    pub tasks: Vec<TaskRow>,
    /// Its rows and those of its tasks that have a time, one after the other as the clock
    /// goes. At the same time the row comes first.
    pub in_order: Vec<InOrder>,
}

/// One of a day, by its place in [`WindowDay::rows`] or in [`WindowDay::tasks`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum InOrder {
    Row(usize),
    Task(usize),
}

impl WindowDay {
    fn of(day: NaiveDate, rows: Vec<DayRow>, look_alike: Option<(usize, usize)>) -> Self {
        Self {
            day,
            in_order: in_order(&rows, &[]),
            rows,
            look_alike,
            tasks: Vec::new(),
        }
    }

    #[cfg(feature = "collation")]
    pub(crate) fn without_events(day: NaiveDate) -> Self {
        Self::of(day, Vec::new(), None)
    }

    #[cfg(feature = "collation")]
    pub(crate) fn with_tasks(self, tasks: Vec<TaskRow>) -> Self {
        Self {
            in_order: in_order(&self.rows, &tasks),
            tasks,
            ..self
        }
    }
}

/// The rows keep the order they have, that of their instants: in the hour that comes twice
/// the clock goes back between them.
fn in_order(rows: &[DayRow], tasks: &[TaskRow]) -> Vec<InOrder> {
    let tasks = tasks.iter().enumerate();
    let timed = tasks.filter_map(|(at, task)| Some((task.time?.num_seconds_from_midnight(), at)));
    let mut timed: Vec<_> = timed.collect();
    // Stable: those of the same time keep the order they have.
    timed.sort_by_key(|(second, _)| *second);
    let mut timed = timed.into_iter().peekable();
    let mut all = Vec::with_capacity(rows.len() + timed.len());
    for (at, row) in rows.iter().enumerate() {
        let begins = u32::from(row.from_minute) * 60;
        while let Some((_, task)) = timed.next_if(|(second, _)| *second < begins) {
            all.push(InOrder::Task(task));
        }
        all.push(InOrder::Row(at));
    }
    all.extend(timed.map(|(_, task)| InOrder::Task(task)));
    all
}

/// One row of a day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayRow {
    /// Which of [`CalendarWindow::shown`].
    pub shown: usize,
    /// The group the row stands for, where it stands for one.
    pub group_id: Option<String>,
    /// How many other events that group holds.
    pub other_members: usize,
    /// The calendars the group spans, the row's own first.
    pub calendar_ids: Vec<String>,
    /// The copies in view disagree about when the appointment is, so each has
    /// its own row.
    pub diverged: bool,
    /// Which day of the event this is, for one that covers several.
    pub day_of_event: Option<DayOfEvent>,
    /// The part of the day it takes up, in minutes of the clock.
    pub from_minute: u16,
    pub to_minute: u16,
}

impl CalendarWindow {
    /// With what the row of each event offers. `listed` are the calendars that are.
    pub fn with_offers<'a>(self, listed: impl IntoIterator<Item = ListedCalendar<'a>>) -> Self {
        let listed = listed.into_iter();
        let calendars: HashMap<&str, ListedCalendar<'_>> =
            listed.map(|one| (one.calendar.id.as_str(), one)).collect();
        let grouped = Grouped::by(&self.groups);
        let offers = |event: &Event| {
            let calendar = calendars.get(event.calendar_id.as_str()).copied();
            event_offers(event, calendar, grouped.holds(event))
        };
        let offers = self.events.iter().map(offers).collect();
        Self { offers, ..self }
    }

    /// With the word that the calendars called `names` were never read for this time.
    pub fn with_unread(self, names: &[&str]) -> Self {
        let count = u32::try_from(names.len()).unwrap_or(u32::MAX);
        let unread = names.first().map(|name| {
            let unread = key("views.notLoaded").with("count", count);
            unread.with("name", *name).into()
        });
        Self { unread, ..self }
    }
}

/// The events that belong to a group, by calendar and id.
struct Grouped<'a>(HashSet<(&'a str, &'a str)>);

impl<'a> Grouped<'a> {
    fn by(groups: &'a [EventGroup]) -> Self {
        let members = groups.iter().flat_map(|group| &group.members);
        let named = members.map(|member| (member.calendar_id.as_str(), member.event_id.as_str()));
        Self(named.collect())
    }

    fn holds(&self, event: &Event) -> bool {
        self.0
            .contains(&(event.calendar_id.as_str(), series_master_id(&event.id)))
    }
}

/// The events in view, before anything is known of their groups.
pub struct EventsInView {
    events: Vec<Event>,
    shown: Vec<ShownEvent>,
    device: Zone,
    first: NaiveDate,
    last: NaiveDate,
}

impl EventsInView {
    /// What `events` show between `from` and `to` on the days of `device`, both
    /// days included. An event that shows nothing there is left out.
    pub fn of(events: Vec<Event>, device: Zone, from: DateTime<Utc>, to: DateTime<Utc>) -> Self {
        let (first, last) = (device.wall(from).date(), device.wall(to).date());
        let rows: Vec<Row<'_>> = events.iter().map(Row::from).collect();
        // Where an event goes among those in view.
        let mut place = vec![None; events.len()];
        let mut kept = 0;
        let mut shown = Vec::new();
        for Shown { row, occurrence } in expand(&rows, device, from, to) {
            let event = &events[row];
            let (start, end) = span_of(event, occurrence.as_ref());
            let days = EventDays::of(start, end, event.all_day, device);
            if days.first > last || days.last < first {
                continue;
            }
            let event = *place[row].get_or_insert_with(|| {
                kept += 1;
                kept - 1
            });
            shown.push(ShownEvent {
                event,
                occurrence,
                days,
            });
        }
        let mut in_view: Vec<(usize, Event)> = place
            .into_iter()
            .zip(events)
            .filter_map(|(place, event)| Some((place?, event)))
            .collect();
        in_view.sort_by_key(|(place, _)| *place);
        Self {
            events: in_view.into_iter().map(|(_, event)| event).collect(),
            shown,
            device,
            first,
            last,
        }
    }

    /// Without what is over at `now` or does not take place. Before the copies of an
    /// appointment become one row: such a one would stand for one that still goes on.
    pub fn still_to_come(mut self, now: DateTime<Utc>) -> Self {
        let events = &self.events;
        self.shown.retain(|one| {
            let event = &events[one.event];
            !event.cancelled && span_of(event, one.occurrence.as_ref()).1 > now
        });
        self
    }

    /// The events in view, by the calendar and the id a group knows them by.
    pub fn members(&self) -> Vec<(String, String)> {
        let mut members: Vec<_> = self
            .events
            .iter()
            .map(|event| {
                (
                    event.calendar_id.clone(),
                    series_master_id(&event.id).into(),
                )
            })
            .collect();
        members.sort();
        members.dedup();
        members
    }

    /// The meetings in view that belong to an appointment in view and are not
    /// grouped with it yet ([`find_meeting_link_pairs`]).
    pub fn meetings_to_group(
        &self,
        groups: &[EventGroup],
        declines: &[SuggestionDecline],
    ) -> Vec<(&Event, &Event)> {
        if !self.has_meetings() {
            return Vec::new();
        }
        let events: Vec<_> = self.events.iter().map(linkable).collect();
        find_meeting_link_pairs(&events, groups, declines)
            .into_iter()
            .map(|MeetingLinkPair { meeting, event, .. }| {
                (&self.events[meeting], &self.events[event])
            })
            .collect()
    }

    fn has_meetings(&self) -> bool {
        self.events
            .iter()
            .any(|event| is_meeting_calendar(&event.calendar_id))
    }

    /// What stands on the day of `at`, in the order it starts: every copy of an
    /// appointment, but no meeting whose appointment stands there too, unless one of
    /// `groups` holds it.
    pub fn on_day_of(
        &self,
        at: DateTime<Utc>,
        groups: &[EventGroup],
    ) -> Vec<(&Event, Option<&ShownOccurrence>)> {
        let day = self.device.wall(at).date();
        let here = self.by_day(groups).remove(&day).unwrap_or_default();
        here.into_iter()
            .map(|at| {
                let one = &self.shown[at];
                (&self.events[one.event], one.occurrence.as_ref())
            })
            .collect()
    }

    /// The days, with the copies of an appointment folded into one row. `declines` are the
    /// pairs somebody said are two appointments. Where they are not known, nothing is
    /// offered: such a pair must not come again.
    pub fn with_groups(
        self,
        groups: Vec<EventGroup>,
        declines: Option<&[SuggestionDecline]>,
    ) -> CalendarWindow {
        let days = self
            .by_day(&groups)
            .into_iter()
            .map(|(day, here)| {
                let look_alike = declines.and_then(|them| self.copies(&here, &groups, them));
                WindowDay::of(day, self.folded(day, &here, &groups), look_alike)
            })
            .collect();
        CalendarWindow {
            days,
            events: self.events,
            shown: self.shown,
            groups,
            offers: Vec::new(),
            tasks: Vec::new(),
            unread: None,
        }
    }

    /// What stands on each day, by its place in `shown`: without a meeting whose
    /// appointment stands there too, unless one of `groups` holds it.
    fn by_day(&self, groups: &[EventGroup]) -> BTreeMap<NaiveDate, Vec<usize>> {
        let links: Vec<Option<String>> = if self.has_meetings() {
            let link = |event: &Event| {
                join_url_of(event.location.as_deref(), event.description.as_deref())
            };
            self.events.iter().map(link).collect()
        } else {
            vec![None; self.events.len()]
        };
        let grouped = Grouped::by(groups);

        let mut on_day: BTreeMap<NaiveDate, Vec<usize>> = BTreeMap::new();
        for (at, ShownEvent { days, .. }) in self.shown.iter().enumerate() {
            let (from, to) = (days.first.max(self.first), days.last.min(self.last));
            for day in from.iter_days().take_while(|day| *day <= to) {
                on_day.entry(day).or_default().push(at);
            }
        }
        on_day
            .into_iter()
            .map(|(day, here)| {
                let meetings: Vec<MeetingRow<'_>> = here
                    .iter()
                    .map(|&at| {
                        let which = self.shown[at].event;
                        let event = &self.events[which];
                        MeetingRow {
                            calendar_id: &event.calendar_id,
                            link: links[which].as_deref(),
                            grouped: grouped.holds(event),
                        }
                    })
                    .collect();
                let kept = without_duplicate_meetings(&meetings).into_iter();
                (day, kept.map(|at| here[at]).collect())
            })
            .collect()
    }

    /// Two of `here` that look like one appointment.
    fn copies(
        &self,
        here: &[usize],
        groups: &[EventGroup],
        declines: &[SuggestionDecline],
    ) -> Option<(usize, usize)> {
        let rows: Vec<_> = here
            .iter()
            .map(|&at| {
                let one = &self.shown[at];
                comparable(&self.events[one.event], one.occurrence.as_ref())
            })
            .collect();
        let (first, second) = find_copy(&rows, groups, declines)?;
        Some((here[first], here[second]))
    }

    /// The rows of `day`, one for each appointment `here` shows.
    fn folded(&self, day: NaiveDate, here: &[usize], groups: &[EventGroup]) -> Vec<DayRow> {
        let copies: Vec<_> = here
            .iter()
            .map(|&at| {
                let event = &self.events[self.shown[at].event];
                FoldableEvent {
                    calendar_id: event.calendar_id.clone(),
                    series_id: series_master_id(&event.id).to_owned(),
                    start: Some(self.span(at).0.to_rfc3339()),
                    all_day: event.all_day,
                    actionable: None,
                }
            })
            .collect();
        collapse_event_groups(&copies, groups)
            .into_iter()
            .map(|row| {
                let at = here[row.event];
                let (start, end) = self.span(at);
                let (from_minute, to_minute) = minutes_on(day, start, end, self.device);
                DayRow {
                    shown: at,
                    group_id: row.group_id,
                    other_members: row.other_members,
                    calendar_ids: row.calendar_ids,
                    diverged: row.diverged,
                    day_of_event: self.shown[at].days.at(day),
                    from_minute,
                    to_minute,
                }
            })
            .collect()
    }

    /// When what is shown at `at` takes place.
    fn span(&self, at: usize) -> (DateTime<Utc>, DateTime<Utc>) {
        let ShownEvent {
            event, occurrence, ..
        } = &self.shown[at];
        span_of(&self.events[*event], occurrence.as_ref())
    }
}

fn span_of(event: &Event, occurrence: Option<&ShownOccurrence>) -> (DateTime<Utc>, DateTime<Utc>) {
    occurrence.map_or((event.start, event.end), |one| (one.start, one.end))
}

fn linkable(event: &Event) -> LinkableEvent {
    LinkableEvent {
        calendar_id: event.calendar_id.clone(),
        series_id: series_master_id(&event.id).to_owned(),
        location: event.location.clone(),
        description: event.description.clone(),
        // A changed occurrence is one of a series, whatever its own row says.
        recurs: event.recurrence.is_some() || event.id.contains(OVERRIDE_ID_MARKER),
    }
}

/// What recognising a copy needs of an event, or of one occurrence of it.
pub(crate) fn comparable<'a>(
    event: &'a Event,
    occurrence: Option<&ShownOccurrence>,
) -> SuggestibleEvent<'a> {
    SuggestibleEvent {
        calendar_id: &event.calendar_id,
        series_id: series_master_id(&event.id),
        title: &event.title,
        start: occurrence.map_or(event.start, |one| one.start),
        all_day: event.all_day,
    }
}

#[cfg(test)]
#[path = "calendar_window_tests.rs"]
pub(crate) mod tests;
