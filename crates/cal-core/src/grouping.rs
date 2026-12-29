//! What the question "which events mean this appointment?" is answered with: the group an
//! event is in, and what else its day shows (DESIGN-event-groups.md).
//!
//! A copy of an appointment lies on the same day in another calendar. So the day is offered
//! whole, the calendars that are switched off included: one is switched off because its rows
//! are noise on the day, and that is where the copy is that nobody finds.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::calendar_window::EventsInView;
use crate::expansion::ShownOccurrence;
use crate::message::{key, Message, Sentence, Slot};
use crate::{series_master_id, suggest_group_mate, Event, EventGroup, SuggestibleEvent};

/// The event somebody asks about, as its row shows it.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GroupingOf {
    pub calendar_id: String,
    /// The id of the series, for an occurrence.
    pub event_id: String,
    pub title: String,
    pub start: DateTime<Utc>,
}

/// The group of an event, and what could join it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Grouping {
    /// The id the event goes by now: a provider may give it a new one at any time.
    pub event_id: String,
    /// Whether it is grouped, and with how many others.
    pub said: Message,
    /// `None` where it is in no group.
    pub group_id: Option<String>,
    /// All of the group, the event itself included.
    pub members: Vec<GroupingRow>,
    /// What else the day shows, a series once.
    pub candidates: Vec<GroupingRow>,
    /// Which of the candidates looks like a copy of it: to be offered, never to be done.
    pub suggested: Option<usize>,
    /// What to know about the candidates.
    pub hint: Message,
}

/// One event of a [`Grouping`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GroupingRow {
    pub calendar_id: String,
    /// The id of the series, for an occurrence.
    pub event_id: String,
    pub said: Message,
    /// What the day shows of it, to be opened. `None` for a member the day does not show.
    pub event: Option<Event>,
    pub occurrence: Option<ShownOccurrence>,
}

/// What the calendars are called, by their ids, and which of them are switched off.
pub struct CalendarNames<'a> {
    pub names: HashMap<String, Message>,
    pub hidden: &'a [String],
}

impl CalendarNames<'_> {
    fn of(&self, id: &str) -> Slot {
        let name = self.names.get(id);
        name.map_or_else(|| Slot::from(id), |name| name.clone().into())
    }
}

/// The group of `of`, and what of its day could join it: `day` is what the calendars show
/// then. `now` is the id it goes by now, `group` the one that holds it.
pub fn grouping(
    of: &GroupingOf,
    now: &str,
    group: Option<EventGroup>,
    day: &EventsInView,
    calendars: &CalendarNames<'_>,
) -> Grouping {
    let title = of.title.as_str();
    let day = day.on_day_of(of.start, group.as_slice());
    let mut known = HashSet::from([(of.calendar_id.as_str(), now)]);
    let stored = group.iter().flat_map(|group| &group.members);
    known.extend(stored.map(|member| (member.calendar_id.as_str(), member.event_id.as_str())));

    // A row for every series, not for every occurrence: naming one of them says it of all.
    let others: Vec<_> = day
        .iter()
        .filter(|(event, _)| known.insert(place_of(event)))
        .collect();
    let itself = day.iter().find(|(event, occurrence)| {
        let start = occurrence.map_or(event.start, |one| one.start);
        place_of(event) == (of.calendar_id.as_str(), now) && start == of.start
    });
    let suggested = itself.and_then(|(event, _)| {
        let candidates: Vec<_> = others
            .iter()
            .map(|(event, one)| comparable(event, *one))
            .collect();
        let itself = SuggestibleEvent {
            title: of.title.clone(),
            start: of.start.to_rfc3339(),
            ..comparable(event, None)
        };
        suggest_group_mate(&itself, &candidates)
    });

    let members: Vec<_> = group
        .iter()
        .flat_map(|group| &group.members)
        .map(|member| {
            let place = (member.calendar_id.as_str(), member.event_id.as_str());
            let shown = day.iter().find(|(event, _)| place_of(event) == place);
            // The title kept with a member finds it again. It is what the event was called once.
            let title = shown.map_or(&member.title, |(event, _)| &event.title);
            let said = key("dialogs.eventGroup.member").with("title", title.as_str());
            GroupingRow {
                calendar_id: member.calendar_id.clone(),
                event_id: member.event_id.clone(),
                said: said
                    .with("calendar", calendars.of(&member.calendar_id))
                    .into(),
                event: shown.map(|(event, _)| (*event).clone()),
                occurrence: shown.and_then(|(_, one)| one.cloned()),
            }
        })
        .collect();
    let hint = match suggested.map(|at| others[at].0) {
        Some(event) => key("dialogs.eventGroup.suggestHint").with("title", event.title.as_str()),
        None if others.is_empty() => key("dialogs.eventGroup.noCandidates"),
        None => key("dialogs.eventGroup.pickHint"),
    };
    let candidates = others.into_iter().map(|(event, one)| GroupingRow {
        calendar_id: event.calendar_id.clone(),
        event_id: series_master_id(&event.id).to_owned(),
        said: said_of_candidate(event, *one, calendars).into(),
        event: Some((*event).clone()),
        occurrence: one.cloned(),
    });
    Grouping {
        event_id: now.to_owned(),
        said: match u32::try_from(members.len()).unwrap_or(u32::MAX) {
            0 => key("dialogs.eventGroup.notGrouped").with("title", title),
            members => key("dialogs.eventGroup.inGroup")
                .with("title", title)
                .with("count", members - 1),
        }
        .into(),
        candidates: candidates.collect(),
        group_id: group.map(|group| group.id),
        members,
        suggested,
        hint: hint.into(),
    }
}

/// The calendar and the id a group knows `event` by.
fn place_of(event: &Event) -> (&str, &str) {
    (event.calendar_id.as_str(), series_master_id(&event.id))
}

fn comparable(event: &Event, occurrence: Option<&ShownOccurrence>) -> SuggestibleEvent {
    SuggestibleEvent {
        calendar_id: event.calendar_id.clone(),
        series_id: series_master_id(&event.id).to_owned(),
        title: event.title.clone(),
        start: occurrence.map_or(event.start, |one| one.start).to_rfc3339(),
        all_day: event.all_day,
    }
}

fn said_of_candidate(
    event: &Event,
    occurrence: Option<&ShownOccurrence>,
    calendars: &CalendarNames<'_>,
) -> Sentence {
    // Said, not left out: nobody sees such an event anywhere else.
    let said = if calendars.hidden.contains(&event.calendar_id) {
        key("dialogs.eventGroup.candidateHidden")
    } else {
        key("dialogs.eventGroup.candidate")
    };
    let time = occurrence.map_or(event.start, |one| one.start);
    let time = if event.all_day {
        Slot::from(key("dialogs.eventGroup.allDay"))
    } else {
        Slot::Time { time }
    };
    said.with("title", event.title.as_str())
        .with("time", time)
        .with("calendar", calendars.of(&event.calendar_id))
}

#[cfg(test)]
#[path = "grouping_tests.rs"]
mod tests;
