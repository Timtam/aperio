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

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;

use cal_zone::Zone;

use crate::event_days::{minutes_on, DayOfEvent, EventDays};
use crate::expansion::{expand, Row, Shown};
use crate::group_suggestion::is_meeting_calendar;
use crate::meeting_events::{join_url_of, without_duplicates, MeetingRow};
use crate::{
    collapse_event_groups, find_meeting_link_pairs, series_master_id, Event, EventGroup,
    FoldableEvent, LinkableEvent, MeetingLinkPair, SuggestionDecline, OVERRIDE_ID_MARKER,
};

/// What the calendars show between two moments.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CalendarWindow {
    /// The events in view, each once: a series by its one row.
    pub events: Vec<Event>,
    /// What they show, in the order it starts. `row` is a position in `events`.
    pub shown: Vec<Shown>,
    /// The groups they belong to, each whole: a copy in a calendar that is not
    /// shown counts too.
    pub groups: Vec<EventGroup>,
    /// The days something stands on, in order.
    pub days: Vec<WindowDay>,
}

/// One day and its rows, in the order they start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct WindowDay {
    #[cfg_attr(feature = "ts-export", ts(type = "string"))]
    pub day: NaiveDate,
    pub rows: Vec<DayRow>,
}

/// One row of a day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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

/// The events in view, before anything is known of their groups.
pub struct EventsInView {
    events: Vec<Event>,
    shown: Vec<Shown>,
    /// The days each of `shown` covers.
    days: Vec<EventDays>,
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
        let mut shown = Vec::new();
        let mut days = Vec::new();
        for one in expand(&rows, device, from, to) {
            let (start, end) = span_of(&events, &one);
            let covered = EventDays::of(start, end, events[one.row].all_day, device);
            if covered.first <= last && covered.last >= first {
                shown.push(one);
                days.push(covered);
            }
        }
        let mut place = vec![None; events.len()];
        let mut kept = 0;
        for one in &mut shown {
            one.row = *place[one.row].get_or_insert_with(|| {
                kept += 1;
                kept - 1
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
            days,
            device,
            first,
            last,
        }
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

    /// The days, with the copies of an appointment folded into one row.
    pub fn with_groups(self, groups: Vec<EventGroup>) -> CalendarWindow {
        let links: Vec<Option<String>> = if self.has_meetings() {
            let link = |event: &Event| {
                join_url_of(event.location.as_deref(), event.description.as_deref())
            };
            self.events.iter().map(link).collect()
        } else {
            vec![None; self.events.len()]
        };
        let grouped: std::collections::HashSet<(&str, &str)> = groups
            .iter()
            .flat_map(|group| &group.members)
            .map(|member| (member.calendar_id.as_str(), member.event_id.as_str()))
            .collect();
        let is_grouped = |event: &Event| {
            grouped.contains(&(event.calendar_id.as_str(), series_master_id(&event.id)))
        };

        let mut on_day: BTreeMap<NaiveDate, Vec<usize>> = BTreeMap::new();
        for (at, covered) in self.days.iter().enumerate() {
            let (from, to) = (covered.first.max(self.first), covered.last.min(self.last));
            for day in from.iter_days().take_while(|day| *day <= to) {
                on_day.entry(day).or_default().push(at);
            }
        }
        let days = on_day
            .into_iter()
            .map(|(day, here)| {
                let meetings: Vec<MeetingRow<'_>> = here
                    .iter()
                    .map(|&at| {
                        let row = self.shown[at].row;
                        MeetingRow {
                            calendar_id: &self.events[row].calendar_id,
                            link: links[row].as_deref(),
                            grouped: is_grouped(&self.events[row]),
                        }
                    })
                    .collect();
                let here: Vec<usize> = without_duplicates(&meetings)
                    .into_iter()
                    .map(|at| here[at])
                    .collect();
                WindowDay {
                    day,
                    rows: self.folded(day, &here, &groups),
                }
            })
            .collect();
        CalendarWindow {
            days,
            events: self.events,
            shown: self.shown,
            groups,
        }
    }

    /// The rows of `day`, one for each appointment `here` shows.
    fn folded(&self, day: NaiveDate, here: &[usize], groups: &[EventGroup]) -> Vec<DayRow> {
        let copies: Vec<_> = here
            .iter()
            .map(|&at| {
                let event = &self.events[self.shown[at].row];
                FoldableEvent {
                    calendar_id: event.calendar_id.clone(),
                    series_id: series_master_id(&event.id).to_owned(),
                    start: Some(span_of(&self.events, &self.shown[at]).0.to_rfc3339()),
                    all_day: event.all_day,
                    actionable: None,
                }
            })
            .collect();
        collapse_event_groups(&copies, groups)
            .into_iter()
            .map(|row| {
                let at = here[row.event];
                let (start, end) = span_of(&self.events, &self.shown[at]);
                let (from_minute, to_minute) = minutes_on(day, start, end, self.device);
                DayRow {
                    shown: at,
                    group_id: row.group_id,
                    other_members: row.other_members,
                    calendar_ids: row.calendar_ids,
                    diverged: row.diverged,
                    day_of_event: self.days[at].at(day),
                    from_minute,
                    to_minute,
                }
            })
            .collect()
    }
}

/// When what is shown takes place.
fn span_of(events: &[Event], shown: &Shown) -> (DateTime<Utc>, DateTime<Utc>) {
    match &shown.occurrence {
        Some(occurrence) => (occurrence.start, occurrence.end),
        None => (events[shown.row].start, events[shown.row].end),
    }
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

#[cfg(test)]
#[path = "calendar_window_tests.rs"]
mod tests;
