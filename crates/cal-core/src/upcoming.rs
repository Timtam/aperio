//! What comes next: the appointments and tasks still to come, for a surface with room for
//! a few lines, which is drawn when Aperio is not running.
//!
//! That surface (a widget on the home screen) knows the time, and Aperio does not know
//! when it will be looked at. So an item says until when it is of interest and where it
//! stands among those of the same moment, and what is drawn follows from the clock alone:
//!
//! 1. What is over goes: an item whose [`UpcomingItem::until`] has come.
//! 2. What has begun, and what has no time of day, stands where it ends; everything else
//!    where it starts. By their start, the working hours of a day would stand in front of
//!    each meeting inside them, and a holiday of two weeks in front of everything.
//! 3. Two at the same moment: the one that has begun, then by [`UpcomingItem::rank`].
//!
//! [`Upcoming::items`] stand in that order for the moment they were made.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, SecondsFormat, SubsecRound, Utc};
use serde::Serialize;

use cal_zone::{WallPolicy, Zone};

use crate::calendar_window::CalendarWindow;
use crate::collation::{compare_titles, CollationLanguage};
use crate::task_day::{tasks_on_days, DayInput, DayTask};
use crate::task_occurrences::{expand_task_occurrences, OccurrenceTask};
use crate::{
    shown_color, Calendar, ColorLabel, ColorSources, Event, PriorityScale, Task, TaskStatus,
    TaskUser,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum UpcomingKind {
    Event,
    Task,
}

/// One line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct UpcomingItem {
    pub kind: UpcomingKind,
    /// Its id, with the day behind it for a later turn of a task that repeats.
    pub id: String,
    pub title: String,
    /// When it starts; the midnight that begins its day where it has no time.
    pub at: DateTime<Utc>,
    /// When it is over: the end of an event, the time of a task, the end of the day of a
    /// task without one.
    pub until: DateTime<Utc>,
    /// It has no time of day.
    pub untimed: bool,
    /// Its place among those of the same moment, counted from 0.
    pub rank: usize,
    /// Its calendar or its list.
    pub container_id: String,
    /// `#rrggbb`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub color: Option<String>,
    /// Open or in progress; an event has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub status: Option<TaskStatus>,
    /// It can be checked off: a task, but no later turn of one, which only shows what will
    /// come.
    pub completable: bool,
}

/// What comes next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Upcoming {
    /// When this was found out.
    pub generated_at: DateTime<Utc>,
    /// How far it reaches. From then on nothing listed means nothing known.
    pub horizon_end: DateTime<Utc>,
    pub items: Vec<UpcomingItem>,
}

/// When and for whom.
pub struct Outlook<'a> {
    pub now: DateTime<Utc>,
    pub until: DateTime<Utc>,
    /// The device, whose days and midnights count.
    pub device: Zone,
    pub language: CollationLanguage,
    /// How many items there is room for.
    pub limit: usize,
    /// The colours by name.
    pub labels: &'a [ColorLabel],
}

/// A task list's tasks, and who you are there.
pub struct ListedTasks {
    pub tasks: Vec<Task>,
    pub me: Option<TaskUser>,
}

impl Outlook<'_> {
    /// What comes next of `shown`, which holds what the calendars show from now until
    /// then ([`crate::EventsInView::still_to_come`]), and of the tasks of `lists`.
    pub fn of(
        &self,
        shown: &CalendarWindow,
        calendars: &[Calendar],
        lists: Vec<ListedTasks>,
    ) -> Upcoming {
        let mut items = self.events(shown, calendars);
        items.extend(self.tasks(lists));
        items.sort_by(|a, b| {
            let tie = (a.untimed, a.kind).cmp(&(b.untimed, b.kind));
            tie.then_with(|| compare_titles(&a.title, &b.title, self.language))
        });
        for (rank, item) in items.iter_mut().enumerate() {
            item.rank = rank;
        }
        items.sort_by_key(|item| {
            let has_begun = !item.untimed && item.at <= self.now;
            let stands_at = if has_begun || item.untimed {
                item.until
            } else {
                item.at
            };
            (stands_at, !has_begun, item.rank)
        });
        items.truncate(self.limit);
        Upcoming {
            generated_at: self.now,
            horizon_end: self.until,
            items,
        }
    }

    /// An event of several days is one item. It is taken on the first of its days in view:
    /// a copy that was folded away there can stand alone on a later one.
    fn events(&self, window: &CalendarWindow, calendars: &[Calendar]) -> Vec<UpcomingItem> {
        let today = self.device.wall(self.now).date();
        let mut items = Vec::new();
        for on_day in &window.days {
            for row in &on_day.rows {
                let shown = &window.shown[row.shown];
                let event = &window.events[shown.event];
                if on_day.day != shown.days.first.max(today) || event.cancelled {
                    continue;
                }
                // Named as a view names it, so that each of a series is known apart.
                let (id, at, until) = match &shown.occurrence {
                    None => (event.id.clone(), event.start, event.end),
                    Some(one) => {
                        let slot = one.start.to_rfc3339_opts(SecondsFormat::Millis, true);
                        (format!("{}@{slot}", event.id), one.start, one.end)
                    }
                };
                let calendar = calendars.iter().find(|it| it.id == event.calendar_id);
                items.push(UpcomingItem {
                    kind: UpcomingKind::Event,
                    id,
                    title: event.title.clone(),
                    at: at.trunc_subsecs(0),
                    until: until.trunc_subsecs(0),
                    untimed: event.all_day,
                    rank: 0,
                    container_id: event.calendar_id.clone(),
                    color: self.color_of(event, calendar),
                    status: None,
                    completable: false,
                });
            }
        }
        items
    }

    fn tasks(&self, lists: Vec<ListedTasks>) -> Vec<UpcomingItem> {
        let [today, last] = [self.now, self.until].map(|at| self.device.wall(at).date());
        let days = today.iter_days().take_while(|day| *day <= last).collect();
        let (tasks, me) = together(lists);
        let repeats: Vec<_> = tasks.iter().map(repeat_of).collect();
        let turns = expand_task_occurrences(&repeats, today, last, None);
        let planned = turns
            .iter()
            .map(|turn| on_day(&tasks[turn.task], turn.day))
            .collect();
        let on_days = tasks_on_days(&open_and_yours(planned, days, me));
        let mut items = Vec::new();
        for (day, rows) in on_days {
            for row in rows {
                let turn = &turns[row.task];
                let task = &tasks[turn.task];
                let timed = row.time.and_then(|time| self.at(day, time));
                // A task whose time has passed no longer comes; one without a time stands
                // its whole day.
                if timed.is_some_and(|at| at <= self.now) {
                    continue;
                }
                let midnight = |day: NaiveDate| self.at(day, NaiveTime::MIN);
                let Some(at) = timed.or_else(|| midnight(day)) else {
                    continue;
                };
                let until = timed.or_else(|| midnight(day.succ_opt()?));
                items.push(UpcomingItem {
                    kind: UpcomingKind::Task,
                    id: match turn.projection {
                        true => format!("{} occ {day}", task.id),
                        false => task.id.clone(),
                    },
                    title: task.title.clone(),
                    at,
                    until: until.unwrap_or(at + Duration::days(1)),
                    untimed: timed.is_none(),
                    rank: 0,
                    container_id: task.list_id.clone(),
                    color: self.own_color_of(task),
                    status: Some(task.status),
                    completable: !turn.projection,
                });
            }
        }
        items
    }

    fn at(&self, day: NaiveDate, time: NaiveTime) -> Option<DateTime<Utc>> {
        self.device.to_utc(day.and_time(time), WallPolicy::Rfc5545)
    }

    /// That of its own label. The colour of its section or list is no sign of the task.
    fn own_color_of(&self, task: &Task) -> Option<String> {
        let sources = ColorSources {
            label: task.color_label.clone(),
            ..ColorSources::default()
        };
        shown_color(&sources, self.labels).hex
    }

    fn color_of(&self, event: &Event, calendar: Option<&Calendar>) -> Option<String> {
        let native = |it: &Calendar| Some(it.color.as_ref()?.hex.clone());
        let sources = ColorSources {
            label: event.color_label.clone(),
            native: event.color_hex.clone(),
            section: None,
            container_label: calendar.and_then(|it| it.color_label.clone()),
            container_native: calendar.and_then(native),
        };
        shown_color(&sources, self.labels).hex
    }
}

/// How much is still ahead on the day of `now`: the appointments of `shown` that are not
/// over, and the tasks of `lists` that are not done.
pub fn left_today(
    now: DateTime<Utc>,
    device: Zone,
    shown: &CalendarWindow,
    lists: Vec<ListedTasks>,
) -> usize {
    let today = device.wall(now).date();
    let of_today = shown.days.iter().filter(|on_day| on_day.day == today);
    let events = of_today
        .flat_map(|on_day| &on_day.rows)
        .filter(|row| !shown.events[shown.shown[row.shown].event].cancelled);
    let (tasks, me) = together(lists);
    let planned = tasks
        .iter()
        .map(|task| on_day(task, task.scheduled_date))
        .collect();
    let on_days = tasks_on_days(&open_and_yours(planned, vec![today], me));
    events.count() + on_days.values().map(Vec::len).sum::<usize>()
}

type PersonByList = HashMap<String, Option<TaskUser>>;

fn together(lists: Vec<ListedTasks>) -> (Vec<Task>, PersonByList) {
    let mut me = HashMap::new();
    let mut tasks = Vec::new();
    for list in lists {
        if let Some(task) = list.tasks.first() {
            me.insert(task.list_id.clone(), list.me);
        }
        tasks.extend(list.tasks);
    }
    (tasks, me)
}

/// Nothing of what is done or cancelled, nor of what is somebody else's. The order within
/// a day is made later, with the appointments.
fn open_and_yours(tasks: Vec<DayTask>, days: Vec<NaiveDate>, me: PersonByList) -> DayInput {
    DayInput {
        tasks,
        days,
        completed_visible: HashSet::new(),
        current_user_by_list: me,
        scale: PriorityScale::default(),
        language: String::new(),
    }
}

fn repeat_of(task: &Task) -> OccurrenceTask {
    OccurrenceTask {
        status: task.status,
        scheduled_date: task.scheduled_date,
        deadline_date: task.deadline_date,
        moved_from: task.moved_from,
        recurrence: task.recurrence.clone(),
    }
}

/// `task` as the days ask for it, planned on `day`.
fn on_day(task: &Task, day: Option<NaiveDate>) -> DayTask {
    DayTask {
        id: task.id.clone(),
        list_id: task.list_id.clone(),
        title: task.title.clone(),
        status: task.status,
        priority: task.priority,
        scheduled_date: day,
        scheduled_time: task.scheduled_time,
        scheduled_end_time: task.scheduled_end_time,
        deadline_date: task.deadline_date,
        deadline_time: task.deadline_time,
        parent_id: task.parent_id.clone(),
        assignees: task.assignees.clone(),
        completed_day: None,
    }
}

#[cfg(test)]
#[path = "upcoming_tests.rs"]
mod tests;
