//! The tasks on the days of a calendar, beside the appointments of
//! [`crate::calendar_window`].
//!
//! 1. A task that repeats stands on every day one of its turns falls on
//!    ([`crate::task_occurrences`]). The one on the day the task has can be worked with;
//!    the others only show what is to come.
//! 2. Which of them a day shows, and in which order, is said in [`crate::task_day`].
//!
//! A task crosses once however often it is shown, and one that no day shows not at all. So
//! what a row says of others, how far the tasks below it are and what the one above it is
//! called, comes with it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;

use cal_zone::Zone;

use crate::calendar_window::{CalendarWindow, ShownTask, TaskRow, WindowDay};
use crate::task_day::{tasks_on_days, DayInput, DayTask};
use crate::task_occurrences::{expand_task_occurrences, OccurrenceTask};
use crate::task_status::{subtask_progress, ProgressTask};
use crate::{PriorityScale, Task, TaskUser};

/// A task list's tasks, and who you are there.
pub struct ListedTasks {
    pub tasks: Vec<Task>,
    pub me: Option<TaskUser>,
}

/// Which days are asked for, and how you want them.
pub struct TaskDays<'a> {
    pub first: NaiveDate,
    pub last: NaiveDate,
    /// The device, on whose days a task was finished.
    pub device: Zone,
    /// The language titles are ordered in.
    pub language: &'a str,
    pub scale: PriorityScale,
    /// The lists whose finished tasks stay in sight.
    pub finished: &'a BTreeSet<String>,
}

pub struct TasksInView {
    tasks: Vec<ShownTask>,
    days: Vec<(NaiveDate, Vec<TaskRow>)>,
}

impl TasksInView {
    pub fn of(lists: Vec<ListedTasks>, asked: &TaskDays<'_>) -> Self {
        let (tasks, me) = together(lists);
        let repeats: Vec<_> = tasks.iter().map(repeat_of).collect();
        let turns = expand_task_occurrences(&repeats, asked.first, asked.last, None);
        let planned = turns
            .iter()
            .map(|turn| on_day(&tasks[turn.task], turn.day, asked.device))
            .collect();
        let on_days = tasks_on_days(&DayInput {
            tasks: planned,
            days: asked
                .first
                .iter_days()
                .take_while(|day| *day <= asked.last)
                .collect(),
            completed_visible: asked.finished.clone(),
            current_user_by_list: me,
            scale: asked.scale,
            language: asked.language.to_owned(),
        });

        // Where a task goes among those that are shown.
        let mut place = vec![None; tasks.len()];
        let mut kept = 0;
        let mut days = Vec::new();
        for (day, rows) in on_days {
            if rows.is_empty() {
                continue;
            }
            let rows = rows.into_iter().map(|row| {
                let turn = &turns[row.task];
                TaskRow {
                    task: *place[turn.task].get_or_insert_with(|| {
                        kept += 1;
                        kept - 1
                    }),
                    to_come: turn.projection,
                    time: row.time,
                    end_time: row.end_time,
                    is_due: row.deadline_chip,
                }
            });
            days.push((day, rows.collect()));
        }
        Self {
            tasks: shown(tasks, &place),
            days,
        }
    }
}

/// Those of `tasks` that have a place, in its order, and what is to be said of their
/// families.
fn shown(tasks: Vec<Task>, place: &[Option<usize>]) -> Vec<ShownTask> {
    let mut below = subtask_progress(&tasks.iter().map(progress_of).collect::<Vec<_>>());
    let titles: HashMap<_, _> = tasks
        .iter()
        .map(|task| (task.id.as_str(), task.title.as_str()))
        .collect();
    let above = |task: &Task| {
        let parent = task.parent_id.as_deref()?;
        Some((*titles.get(parent)?).to_owned())
    };
    let above: Vec<_> = tasks.iter().map(above).collect();
    let mut shown: Vec<_> = place
        .iter()
        .zip(tasks.into_iter().zip(above))
        .filter_map(|(place, (task, above))| {
            let below = below.remove(&task.id);
            Some(((*place)?, ShownTask { task, below, above }))
        })
        .collect();
    shown.sort_by_key(|(place, _)| *place);
    shown.into_iter().map(|(_, task)| task).collect()
}

impl CalendarWindow {
    /// With the tasks of the same days.
    pub fn with_tasks(mut self, tasks: TasksInView) -> Self {
        let mut days: BTreeMap<_, _> = self.days.into_iter().map(|day| (day.day, day)).collect();
        for (day, rows) in tasks.days {
            let held = days.remove(&day);
            let held = held.unwrap_or_else(|| WindowDay::without_events(day));
            days.insert(day, held.with_tasks(rows));
        }
        self.days = days.into_values().collect();
        self.tasks = tasks.tasks;
        self
    }
}

pub(crate) type PersonByList = HashMap<String, Option<TaskUser>>;

pub(crate) fn together(lists: Vec<ListedTasks>) -> (Vec<Task>, PersonByList) {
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

pub(crate) fn repeat_of(task: &Task) -> OccurrenceTask {
    OccurrenceTask {
        status: task.status,
        scheduled_date: task.scheduled_date,
        deadline_date: task.deadline_date,
        moved_from: task.moved_from,
        recurrence: task.recurrence.clone(),
    }
}

/// `task` as the days ask for it, planned on `day`.
pub(crate) fn on_day(task: &Task, day: Option<NaiveDate>, device: Zone) -> DayTask {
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
        completed_day: task.completed_at.map(|at| device.wall(at).date()),
    }
}

fn progress_of(task: &Task) -> ProgressTask {
    ProgressTask {
        id: task.id.clone(),
        status: task.status,
        parent_id: task.parent_id.clone(),
    }
}

#[cfg(test)]
#[path = "tasks_in_view_tests.rs"]
mod tests;
