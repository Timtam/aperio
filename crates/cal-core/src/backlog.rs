//! What waits beside the calendar: the tasks that are due, by the week they are due in,
//! and those that have no day yet.

use std::collections::HashSet;

use chrono::{DateTime, Days, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::calendar_week::{calendar_week, CalendarWeek};
use crate::message::{key, Message};
use crate::{is_task_deferred, priority_rank, PriorityScale, TaskPriority, TaskStatus};

/// What the backlog reads of a task, by the field names of [`crate::Task`]: a whole one
/// will do.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct BacklogTask {
    pub id: String,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    pub parent_id: Option<String>,
    pub scheduled_date: Option<NaiveDate>,
    pub deadline_date: Option<NaiveDate>,
    pub resurface_date: Option<NaiveDate>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum BacklogWeek {
    ThisWeek,
    NextWeek,
    /// Due later, or not at all.
    Rest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct BacklogSection {
    pub week: BacklogWeek,
    /// As it is seen: "This week (3) · Week 45".
    pub heading: Message,
    /// As it is heard: "This week, Week 45, 3 tasks".
    pub spoken: Message,
    /// Which of the tasks handed over, in the order of the section.
    pub tasks: Vec<usize>,
}

/// The backlog's three sections on the day `today`, the empty ones too. They name their
/// calendar week where the reader `names_weeks`.
///
/// Whatever is due stands there with or without a planned day, the earliest first, and an
/// overdue one with this week: it is the most urgent of all. Of what is not due, only what
/// has no day and does not wait for one either, by its priority. A subtask without a date
/// of its own goes with its parent.
pub fn backlog(
    tasks: &[BacklogTask],
    today: NaiveDate,
    week_starts_on: u32,
    scale: PriorityScale,
    names_weeks: bool,
) -> Vec<BacklogSection> {
    let ids: HashSet<&str> = tasks.iter().map(|task| task.id.as_str()).collect();
    let goes_with_parent = |task: &BacklogTask| {
        let parent = task.parent_id.as_deref();
        parent.is_some_and(|parent| ids.contains(parent))
    };
    let rank = |task: &BacklogTask| priority_rank(task.priority, scale);
    let ended = [TaskStatus::Completed, TaskStatus::Cancelled];
    let open = tasks
        .iter()
        .enumerate()
        .filter(|(_, task)| !ended.contains(&task.status));

    let due = open
        .clone()
        .filter_map(|(at, task)| Some((task.deadline_date?, at, task)));
    let mut due: Vec<_> = due.collect();
    due.sort_by_key(|(day, _, task)| (*day, rank(task), task.created_at));
    let undated = open.filter(|(_, task)| {
        task.deadline_date.is_none()
            && task.scheduled_date.is_none()
            && !is_task_deferred(task.resurface_date, today)
            && !goes_with_parent(task)
    });
    let mut undated: Vec<_> = undated.collect();
    undated.sort_by_key(|(_, task)| rank(task));

    let this_week = calendar_week(today, week_starts_on);
    let next_week = calendar_week(this_week.last_day + Days::new(1), week_starts_on);
    let after = |week: &CalendarWeek| due.partition_point(|(day, ..)| *day <= week.last_day);
    let (next, later) = (after(&this_week), after(&next_week));
    let places = |due: &[(NaiveDate, usize, &BacklogTask)]| -> Vec<usize> {
        due.iter().map(|(_, at, _)| *at).collect()
    };
    let mut rest = places(&due[later..]);
    rest.extend(undated.iter().map(|(at, _)| at));

    let section = |week, name, calendar_week: Option<&CalendarWeek>, tasks: Vec<usize>| {
        let named = |sentence| {
            let count = u32::try_from(tasks.len()).unwrap_or(u32::MAX);
            let sentence = key(sentence).with("name", key(name));
            sentence.with("count", count)
        };
        let (heading, spoken) = match calendar_week.filter(|_| names_weeks) {
            Some(CalendarWeek { label, name, .. }) => (
                named("views.backlog.headingWithWeek").with("week", label.clone()),
                named("views.backlog.sectionSpokenWeek").with("week", name.clone()),
            ),
            None => (
                named("views.backlog.sectionHeading"),
                named("views.backlog.sectionSpoken"),
            ),
        };
        BacklogSection {
            week,
            heading: heading.into(),
            spoken: spoken.into(),
            tasks,
        }
    };
    vec![
        section(
            BacklogWeek::ThisWeek,
            "views.backlog.thisWeekName",
            Some(&this_week),
            places(&due[..next]),
        ),
        section(
            BacklogWeek::NextWeek,
            "views.backlog.nextWeekName",
            Some(&next_week),
            places(&due[next..later]),
        ),
        section(BacklogWeek::Rest, "views.backlog.restName", None, rest),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;

    fn day(day: &str) -> NaiveDate {
        day.parse().unwrap()
    }

    /// An open task of the middle priority without any day.
    fn task(id: &str) -> BacklogTask {
        BacklogTask {
            id: id.into(),
            status: TaskStatus::Open,
            priority: TaskPriority::Medium,
            parent_id: None,
            scheduled_date: None,
            deadline_date: None,
            resurface_date: None,
            created_at: DateTime::UNIX_EPOCH,
        }
    }

    fn due(id: &str, on: &str) -> BacklogTask {
        BacklogTask {
            deadline_date: Some(day(on)),
            ..task(id)
        }
    }

    fn named(tasks: &[BacklogTask], places: &[usize]) -> Vec<String> {
        places.iter().map(|at| tasks[*at].id.clone()).collect()
    }

    /// What this week, next week and the rest hold on `today`.
    fn held(tasks: &[BacklogTask], today: &str, week_starts_on: u32) -> [Vec<String>; 3] {
        let sections = backlog(
            tasks,
            day(today),
            week_starts_on,
            PriorityScale::Three,
            true,
        );
        let held = sections.iter().map(|section| named(tasks, &section.tasks));
        held.collect::<Vec<_>>().try_into().unwrap()
    }

    /// Weeks as the calendar has them, not seven days from now.
    #[test]
    fn what_is_due_stands_in_its_calendar_week() {
        let days = ["04", "16", "17", "23", "24"];
        let tasks = days.map(|of| due(of, &format!("2026-08-{of}")));
        // Wednesday the 12th, and the Sunday that ends its week.
        for today in ["2026-08-12", "2026-08-16"] {
            let [this, next, rest] = held(&tasks, today, 1);
            assert_eq!(this, ["04", "16"], "the overdue one with this week");
            assert_eq!(next, ["17", "23"]);
            assert_eq!(rest, ["24"]);
        }
        // Where a week begins on Sunday, the 16th is in the next one.
        let [this, next, rest] = held(&tasks, "2026-08-12", 0);
        assert_eq!((this.len(), next.len(), rest.len()), (1, 2, 2));
        // Across the year.
        let tasks = [due("a", "2027-01-03"), due("b", "2027-01-04")];
        let [this, next, _] = held(&tasks, "2026-12-31", 1);
        assert_eq!([this, next], [["a"], ["b"]]);
    }

    #[test]
    fn the_earliest_is_first_and_the_undated_go_by_priority() {
        let high = |task: BacklogTask| BacklogTask {
            priority: TaskPriority::High,
            ..task
        };
        let low = |task: BacklogTask| BacklogTask {
            priority: TaskPriority::Low,
            ..task
        };
        let newer = |task: BacklogTask| BacklogTask {
            created_at: DateTime::UNIX_EPOCH + chrono::TimeDelta::days(1),
            ..task
        };
        let tasks = [
            low(task("someday")),
            newer(due("tuesday, newer", "2026-09-01")),
            due("tuesday", "2026-09-01"),
            high(due("tuesday, high", "2026-09-01")),
            low(due("monday", "2026-08-31")),
            task("soon"),
            high(task("first")),
        ];
        let [_, _, rest] = held(&tasks, "2026-08-12", 1);
        let due = ["monday", "tuesday, high", "tuesday", "tuesday, newer"];
        assert_eq!(rest[..4], due);
        assert_eq!(rest[4..], ["first", "soon", "someday"]);

        // Two levels tell no low from a medium: they keep their order.
        let (today, scale) = (day("2026-08-12"), PriorityScale::Two);
        let sections = backlog(&tasks, today, 1, scale, true);
        let rest = named(&tasks, &sections[2].tasks);
        assert_eq!(rest[4..], ["first", "someday", "soon"]);
    }

    /// Two accounts may give the same id to a task each.
    #[test]
    fn two_tasks_of_one_id_are_two() {
        let tasks = [task("42"), due("42", "2026-08-13")];
        let sections = backlog(&tasks, day("2026-08-12"), 1, PriorityScale::Three, true);
        assert_eq!([&sections[0].tasks, &sections[2].tasks], [&[1], &[0]]);
    }

    #[test]
    fn only_what_waits_for_a_day_is_there() {
        let planned = Some(day("2026-08-20"));
        let of = |parent: &str, task: BacklogTask| BacklogTask {
            parent_id: Some(parent.into()),
            ..task
        };
        let ended = |status, task: BacklogTask| BacklogTask { status, ..task };
        let tasks = [
            task("open"),
            BacklogTask {
                scheduled_date: planned,
                ..task("planned")
            },
            BacklogTask {
                scheduled_date: planned,
                ..due("planned, and due", "2026-08-14")
            },
            BacklogTask {
                resurface_date: planned,
                ..task("comes back later")
            },
            BacklogTask {
                resurface_date: Some(day("2026-08-12")),
                ..task("came back today")
            },
            of("open", task("goes with its parent")),
            of("open", due("due before its parent", "2026-08-13")),
            of("elsewhere", task("its parent is not here")),
            ended(TaskStatus::Completed, task("done")),
            ended(TaskStatus::Cancelled, task("cancelled")),
            ended(TaskStatus::Completed, due("done in time", "2026-08-13")),
            ended(TaskStatus::Cancelled, due("off", "2026-08-13")),
            ended(TaskStatus::InProgress, task("begun")),
        ];
        let [this, next, rest] = held(&tasks, "2026-08-12", 1);
        assert_eq!(this, ["due before its parent", "planned, and due"]);
        assert!(next.is_empty());
        let without_a_day = ["open", "came back today", "its parent is not here", "begun"];
        assert_eq!(rest, without_a_day);
    }

    /// The week for the eye and the ear, and the count with its noun when heard, not a
    /// number in brackets. The rest spans no one week and names none.
    #[test]
    fn a_section_names_its_week_and_how_many_there_are() {
        let tasks = ["2026-11-04", "2026-11-05", "2026-11-09"].map(|on| due(on, on));
        let named = |language: &str, names_weeks| {
            let (today, scale) = (day("2026-11-04"), PriorityScale::Three);
            let sections = backlog(&tasks, today, 1, scale, names_weeks);
            let words = sections.iter().flat_map(|it| [&it.heading, &it.spoken]);
            words.map(|words| say(language, words)).collect::<Vec<_>>()
        };
        assert_eq!(
            named("de", true),
            [
                "Diese Woche (2) · KW 45",
                "Diese Woche, Kalenderwoche 45, 2 Aufgaben",
                "Nächste Woche (1) · KW 46",
                "Nächste Woche, Kalenderwoche 46, 1 Aufgabe",
                "Weiteres (0)",
                "Weiteres, 0 Aufgaben",
            ]
        );
        assert_eq!(
            named("en", true)[2..4],
            ["Next week (1) · Week 46", "Next week, Week 46, 1 task"]
        );
        assert_eq!(
            named("de", false)[..2],
            ["Diese Woche (2)", "Diese Woche, 2 Aufgaben"]
        );
    }
}
