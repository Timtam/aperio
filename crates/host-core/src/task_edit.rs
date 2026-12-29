//! What a task's editor saves is one step: the task itself, the subtasks it takes along into
//! another list, the statuses its own brings with it, and the subtasks staged in the form.
//! On the desktop and on the phone it is this one way.
//!
//! Each task is saved on its own. Once the task itself stands nothing undoes it: what did
//! not come after it is told beside it (`DESIGN-write-operations.md` §9.1).

use std::collections::HashMap;

use cal_core::operation::{Asked, SavedBy};
use cal_core::spawn::choose_days;
use cal_core::task_cascade::{auto_date_on_start, plan_status_cascade, StatusWrite};
use cal_core::{NewTask, Task, TaskStatus, WriteError};
use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::registry::LOCAL_ID;
use crate::task_family::{
    move_family, section_follows, FamilyMove, FamilyRow, FamilyTarget, FamilyThere,
};
use crate::task_status::{assign, subtask_of, Family, StatusesWritten};
use crate::task_write::{create_task, update_task, TaskSave, TaskWriteHost};

/// What an editor made of a task, as both shells hand it in.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskEdit {
    /// The task as it was opened.
    pub task: Task,
    /// What it becomes. In another list it goes there, and every subtask below it.
    pub edited: Task,
    /// Somebody chose its status. Otherwise it keeps the one it has by now, which a subtask
    /// may have changed under the open editor.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub status_chosen: bool,
    /// Its subtasks go without their times, as the person agreed to for a list that keeps
    /// whole days.
    #[serde(skip)]
    pub without_times: bool,
    /// Its days were not chosen for this turn and those after it: it was only put elsewhere.
    #[serde(skip)]
    pub days_only_moved: bool,
    /// The titles of the subtasks to create under it.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<Vec<String>>", optional))]
    pub subtasks: Vec<String>,
    /// The day it is where it was saved.
    pub today: NaiveDate,
}

impl TaskEdit {
    /// `task` as `edited`, saved for you outside an editor.
    pub(crate) fn of(task: Task, edited: Task, today: NaiveDate) -> Self {
        Self {
            task,
            edited,
            status_chosen: true,
            without_times: false,
            days_only_moved: true,
            subtasks: Vec::new(),
            today,
        }
    }
}

/// A new task of an editor, as both shells hand it in.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskToCreate {
    pub list_id: String,
    pub task: NewTask,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<Vec<String>>", optional))]
    pub subtasks: Vec<String>,
    pub today: NaiveDate,
}

/// How far the save of an editor came. An error instead of it is one before the task itself
/// stood as it was saved, or one that may have been.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskSaved {
    /// The task itself, then the subtasks that went to its new list or section with it.
    /// Where they stopped, no subtask was created, and on their way to another list none took
    /// a new status.
    pub there: FamilyThere,
    /// The task took its new status and not the rest of it. Then `there` is empty, and no
    /// subtask was created.
    pub own_failure: Option<Box<WriteError>>,
    /// How many tasks above and below it were to take a new status.
    pub others: usize,
    pub followed: StatusesWritten,
    /// Those created under it.
    pub subtasks: Vec<Task>,
    /// `None`: all of them were.
    pub subtasks_stopped: Option<SubtasksStopped>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SubtasksStopped {
    pub failure: Box<WriteError>,
    /// The titles of those not created, the failing one first.
    pub missing: Vec<String>,
}

/// Save a task that stands.
pub async fn save_task(host: &TaskWriteHost<'_>, edit: TaskEdit) -> cal_core::Result<TaskSaved> {
    let TaskEdit {
        mut task,
        mut edited,
        status_chosen,
        without_times,
        days_only_moved,
        subtasks,
        today,
    } = edit;
    let list_id = edited.list_id.clone();
    let at = (&*task.list_id, &*task.id);
    let mut family = Family::alone(host, at, today, SavedBy::You).await?;
    let id = host
        .operations
        .named_now::<Task>(&family.account, &task.list_id, &task.id);
    // One that was just created is not there before its list is read again.
    if family.task(&id).is_none() {
        family.tasks.push(Task {
            id: id.clone(),
            ..task.clone()
        });
    }
    // Its status is saved over the one it has by now, everything else over what was opened.
    if let Some(now) = family.task(&id) {
        task.status = now.status;
        task.completed_at = now.completed_at;
    }
    if !status_chosen {
        edited.status = task.status;
    }
    edited.completed_at = match edited.status {
        TaskStatus::Completed => task.completed_at.or_else(|| Some(Utc::now())),
        _ => None,
    };
    let mut plan = Vec::new();
    let mut person_found = false;
    let target = host.account_of(&list_id);
    // The days chosen in the editor are those its repeat goes by.
    if !days_only_moved {
        choose_days(&mut task, &edited);
    }
    if edited.status != task.status {
        family.is_for(&target);
        let options = family.options(&list_id);
        if let Some(day) = started_on(edited.status, edited.scheduled_date, &options.today) {
            edited.scheduled_date = Some(day);
        }
        if family.settings.auto_self_assign && target != LOCAL_ID {
            let me = family.me(&target, &mut person_found).await;
            assign(&mut edited, me.as_ref());
        }
        plan = plan_status_cascade(&family.rows(), &id, edited.status, &options);
        plan.retain(|write| write.task_id != id);
    }
    let others = plan.len();
    let nothing_yet = |there: FamilyThere| TaskSaved {
        there,
        own_failure: None,
        others,
        followed: StatusesWritten {
            person_found,
            ..StatusesWritten::default()
        },
        subtasks: Vec::new(),
        subtasks_stopped: None,
    };

    let moves = list_id != task.list_id;
    let is_other = !moves && edited.section_id != task.section_id;
    let other_section = is_other.then(|| FamilyTarget {
        list_id: edited.list_id.clone(),
        section_id: edited.section_id.clone(),
        without_times: false,
    });
    let there = if moves {
        let target = FamilyTarget {
            list_id,
            section_id: edited.section_id.clone(),
            without_times,
        };
        let edited = Some(edited);
        family.lets_others();
        move_family(
            host,
            FamilyMove {
                task,
                target,
                edited,
            },
        )
        .await
    } else {
        let save = TaskSave {
            task: edited,
            before: task,
            may_wait: true,
            by: SavedBy::You,
        };
        update_task(host, save).await.map(|task| just(id, task))
    };
    let there = match there {
        Ok(there) => there,
        // The family follows a status that stands. Saving again could not do it: the task
        // has it already.
        Err(err) if err.status_landed() && !plan.is_empty() => {
            let mut saved = nothing_yet(FamilyThere {
                rows: Vec::new(),
                stopped: None,
            });
            saved.own_failure = Some(Box::new(err.to_write_error()));
            saved.follow(&family, plan).await;
            return Ok(saved);
        }
        Err(err) => return Err(err),
    };
    let mut saved = nothing_yet(there);
    if saved.there.stopped.is_some() {
        return Ok(saved);
    }
    if moves {
        // Each as it stands there, under the id it has there.
        let went = saved.there.rows.iter().skip(1);
        let ids: HashMap<&str, &str> = went
            .clone()
            .map(|row| (row.from.as_str(), row.task.id.as_str()))
            .collect();
        plan.retain_mut(|write| match ids.get(write.task_id.as_str()) {
            Some(id) => {
                write.task_id = (*id).to_owned();
                true
            }
            None => false,
        });
        family.tasks = went.map(|row| row.task.clone()).collect();
        family.account = target;
    }
    saved.follow(&family, plan).await;
    if let Some(section) = &other_section {
        // After the statuses: a provider may keep what is done in no section, and one that
        // stops here has the status it was to take.
        section_follows(host, &mut saved.there, section).await;
        if saved.there.stopped.is_some() {
            return Ok(saved);
        }
    }
    saved.create(host, subtasks).await;
    Ok(saved)
}

/// Create a task with the subtasks staged under it. They wait where its provider cannot
/// take them now. Those above it follow.
pub async fn create_with_subtasks(
    host: &TaskWriteHost<'_>,
    new: TaskToCreate,
) -> cal_core::Result<TaskSaved> {
    let TaskToCreate {
        list_id,
        mut task,
        subtasks,
        today,
    } = new;
    let mut family = Family::read(host, &list_id, today, SavedBy::You).await?;
    let options = family.options(&list_id);
    if let Some(day) = started_on(task.status, task.scheduled_date, &options.today) {
        task.scheduled_date = Some(day);
    }
    let created = create_task(host, &list_id, task, Asked::default()).await?;
    let plan = if let Some(parent) = &created.parent_id {
        // What was read before may have changed by now.
        match Family::alone(host, (&list_id, parent), today, SavedBy::You).await {
            Ok(now) => family = now,
            Err(err) => tracing::warn!(%err, "the tasks above go by what stood before"),
        }
        family.tasks.retain(|row| row.id != created.id);
        family.tasks.push(created.clone());
        family.plan_above(&created)
    } else {
        Vec::new()
    };
    let mut saved = TaskSaved {
        others: plan.len(),
        there: just(created.id.clone(), created),
        own_failure: None,
        followed: StatusesWritten::default(),
        subtasks: Vec::new(),
        subtasks_stopped: None,
    };
    saved.follow(&family, plan).await;
    saved.create(host, subtasks).await;
    Ok(saved)
}

impl TaskSaved {
    async fn follow(&mut self, family: &Family<'_>, plan: Vec<StatusWrite>) {
        let person_found = self.followed.person_found;
        self.followed = family.write(plan, None).await;
        self.followed.person_found |= person_found;
    }

    /// The task keeps the status it was saved with, though they are open below it: it was
    /// chosen in the same form. One that is over is so with them.
    async fn create(&mut self, host: &TaskWriteHost<'_>, titles: Vec<String>) {
        let Some(parent) = self.there.rows.first().map(|row| &row.task) else {
            return;
        };
        for (at, title) in titles.iter().enumerate() {
            let mut new = subtask_of(parent.clone(), title.clone());
            if matches!(parent.status, TaskStatus::Completed | TaskStatus::Cancelled) {
                new.status = parent.status;
            }
            match create_task(host, &parent.list_id, new, Asked::default()).await {
                Ok(task) => self.subtasks.push(task),
                Err(err) => {
                    self.subtasks_stopped = Some(SubtasksStopped {
                        failure: Box::new(err.to_write_error()),
                        missing: titles[at..].to_vec(),
                    });
                    return;
                }
            }
        }
    }
}

/// The day a task is on that is begun without one.
fn started_on(
    status: TaskStatus,
    day: Option<NaiveDate>,
    today: &Option<String>,
) -> Option<NaiveDate> {
    let day = day.map(|day| day.to_string());
    let on = auto_date_on_start(status, day.as_deref(), today.as_deref())?;
    on.parse().ok()
}

/// A task that took nothing along.
fn just(from: String, task: Task) -> FamilyThere {
    FamilyThere {
        rows: vec![FamilyRow { from, task }],
        stopped: None,
    }
}

#[cfg(test)]
#[path = "task_edit_tests.rs"]
mod tests;
