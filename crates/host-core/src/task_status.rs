//! A task's status and its family's are one step: what is checked off, cancelled or
//! reopened takes the tasks below it along, and those above it follow what is below them
//! (`cal_core::task_cascade`). The same after a subtask came or went. Pressed in a view, in
//! an editor or on the home screen's widget, on the desktop and on the phone, it is this
//! one way.
//!
//! Every task is saved on its own, and all of them are tried: nothing undoes the ones that
//! landed, so what did not is told beside them (`DESIGN-write-operations.md` §9.1).

use std::collections::{HashMap, HashSet};

use cal_core::operation::{Asked, SavedBy};
use cal_core::task_assignment::{self_assign_on_status_change, SelfAssignOutcome};
use cal_core::task_cascade::{
    next_status, plan_ancestor_recompute, plan_status_cascade, CascadeOptions, CascadeTask,
    StatusWrite,
};
use cal_core::task_settings::{self, TaskListGlobals, TaskSettingsRead, TaskSettingsStored};
use cal_core::{Error, NewTask, Task, TaskEffort, TaskPriority, TaskStatus, TaskUser, WriteError};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::cache::{native_id, own_person, Lookup};
use crate::operations::Turn;
use crate::registry::LOCAL_ID;
use crate::task_family::tasks_beside;
use crate::task_write::{self, create_task, update_task, TaskSave, TaskWriteHost};
use crate::user_prefs::UserPrefsRepo;

/// A press on a task's status, as both shells hand it in.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct StatusChange {
    /// The task as the surface showed it.
    pub task: Task,
    /// `None`: what a press on its check box leads to (Settings → Tasks).
    #[serde(default)]
    pub status: Option<TaskStatus>,
    /// The day it is where it was pressed.
    pub today: NaiveDate,
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<SavedBy>", optional))]
    pub by: SavedBy,
}

/// A subtask to create under a task that stands, as both shells hand it in.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SubtaskToCreate {
    pub parent: Task,
    pub title: String,
    pub today: NaiveDate,
}

/// A task to delete, as both shells hand it in.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskToDelete {
    pub task: Task,
    pub today: NaiveDate,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct StatusChanged {
    /// What the task was to become.
    pub status: TaskStatus,
    /// How many tasks above and below it were to follow.
    pub others: usize,
    /// Nothing in it: the task was that already.
    pub written: StatusesWritten,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SubtaskCreated {
    pub task: Task,
    /// What the tasks above it became.
    pub above: StatusesWritten,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskDeleted {
    /// The task as it is shown until its provider can take the deletion.
    pub waits: Option<Task>,
    /// What the tasks above it became.
    pub above: StatusesWritten,
}

/// How far the statuses of a family came.
#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct StatusesWritten {
    /// The tasks that took theirs, or wait to. The pressed one is the first, where it had
    /// another before.
    pub saved: Vec<Task>,
    /// Why the pressed one did not.
    pub own_failure: Option<Box<WriteError>>,
    /// Why others did not.
    pub failures: Vec<WriteError>,
    /// An account was asked for it who you are there, and it is known since.
    pub person_found: bool,
}

/// Change the status of a task, and those of its family with it. An error is one before
/// any of it was written.
pub async fn change_status(
    host: &TaskWriteHost<'_>,
    change: StatusChange,
) -> cal_core::Result<StatusChanged> {
    let StatusChange {
        mut task,
        status,
        today,
        by,
    } = change;
    let mut family = Family::alone(host, (&task.list_id, &task.id), today, by).await?;
    let status = status.unwrap_or_else(|| {
        let mode = family.settings.checkoff_mode;
        next_status(mode, task.status, family.keeps_in_progress)
    });
    task.id = host
        .operations
        .named_now::<Task>(&family.account, &task.list_id, &task.id);
    let (id, list_id) = (task.id.clone(), task.list_id.clone());
    let is_local = family.account == LOCAL_ID;
    match family.tasks.iter_mut().find(|row| row.id == id) {
        // The turn that is pressed is the one that was shown. A press before a list is read
        // again would complete the next one too.
        Some(row) if row.recurrence.is_some() && !is_local => {
            row.scheduled_date = task.scheduled_date;
            row.deadline_date = task.deadline_date;
        }
        Some(_) => {}
        // One that was just created is not there before its list is read again.
        None => family.tasks.push(task),
    }
    let plan = plan_status_cascade(&family.rows(), &id, status, &family.options(&list_id));
    let others = plan.iter().filter(|write| write.task_id != id).count();
    let written = family.write(plan, Some(&id)).await;
    Ok(StatusChanged {
        status,
        others,
        written,
    })
}

/// Create a subtask, and have the tasks above it follow: one that was done is not any more.
/// The subtask waits where its provider cannot take it now, and so do they.
pub async fn create_subtask(
    host: &TaskWriteHost<'_>,
    subtask: SubtaskToCreate,
) -> cal_core::Result<SubtaskCreated> {
    let SubtaskToCreate {
        parent,
        title,
        today,
    } = subtask;
    let (list_id, parent_id) = (parent.list_id.clone(), parent.id.clone());
    let new = subtask_of(parent, title);
    // From before it is created: a save of its parent goes after it.
    let at = (&*list_id, &*parent_id);
    let held = Family::alone(host, at, today, SavedBy::You).await;
    let created = create_task(host, &list_id, new, Asked::default()).await?;
    let above = match Family::read(host, &list_id, today, SavedBy::You).await {
        Ok(mut family) => {
            // As in `change_status`.
            if family.task(&created.id).is_none() {
                family.tasks.push(created.clone());
            }
            let plan = family.plan_above(&created);
            family.write(plan, None).await
        }
        Err(err) => StatusesWritten::none_as(&err),
    };
    drop(held);
    Ok(SubtaskCreated {
        task: created,
        above,
    })
}

/// A subtask with nothing but its title, in the section its parent is in.
pub(crate) fn subtask_of(parent: Task, title: String) -> NewTask {
    NewTask {
        title,
        parent_id: Some(parent.id),
        section_id: parent.section_id,
        description: None,
        status: TaskStatus::Open,
        priority: TaskPriority::Medium,
        effort: TaskEffort::default(),
        scheduled_date: None,
        scheduled_time: None,
        scheduled_end_time: None,
        deadline_date: None,
        deadline_time: None,
        deadline_reminder_days: None,
        recurrence: None,
        resurface_date: None,
        moved_from: Default::default(),
        series_id: None,
        color_label: None,
        reminders: Vec::new(),
        sound: None,
        assignees: Vec::new(),
        keep_what_landed: false,
        key: None,
    }
}

/// Delete a task, and have those above it follow: without the last open one they may be done.
/// Then the deletion does not wait, or they would be done while it still stands (F10 of
/// `DESIGN-write-operations.md`). An error means the task was not deleted, or may not have
/// been.
pub async fn delete_task(
    host: &TaskWriteHost<'_>,
    deletion: TaskToDelete,
) -> cal_core::Result<TaskDeleted> {
    let TaskToDelete { task, today } = deletion;
    if task.parent_id.is_none() {
        let waits = task_write::delete_task(host, task.id, task.list_id, true).await?;
        let above = StatusesWritten::default();
        return Ok(TaskDeleted { waits, above });
    }
    let at = (&*task.list_id, &*task.id);
    let mut family = Family::alone(host, at, today, SavedBy::You).await?;
    let id = host
        .operations
        .named_now::<Task>(&family.account, &task.list_id, &task.id);
    family.tasks.retain(|row| row.id != id);
    let plan = family.plan_above(&task);
    let is_over =
        |write: &StatusWrite| matches!(write.status, TaskStatus::Completed | TaskStatus::Cancelled);
    let may_wait = !plan.iter().any(is_over);
    let waits = task_write::delete_task(host, id, task.list_id, may_wait).await?;
    let above = family.write(plan, None).await;
    Ok(TaskDeleted { waits, above })
}

impl StatusesWritten {
    /// The tasks above could not be looked at.
    fn none_as(err: &Error) -> Self {
        Self {
            failures: vec![err.to_write_error()],
            ..Self::default()
        }
    }
}

/// Wait until nobody else changes the statuses of the family the task `id` of the list
/// `list_id` is in, and the tasks of its account as they stand then. `None` for a family that
/// is on its way to another list: whoever writes there waits for single tasks of it, and what
/// comes meanwhile must not wait until all of them have moved.
pub(crate) async fn family_turn(
    host: &TaskWriteHost<'_>,
    (list_id, id): (&str, &str),
) -> cal_core::Result<(Option<Turn>, Vec<Task>)> {
    let account = host.account_of(list_id);
    let named = || host.operations.named_now::<Task>(&account, list_id, id);
    let mut top = top_of(&tasks_beside(host, list_id).await?, named());
    loop {
        let turn = host.operations.family_turn(&account, &top).await;
        let tasks = tasks_beside(host, list_id).await?;
        let now = top_of(&tasks, named());
        if native_id(&now) == native_id(&top) {
            let moves = |id: &str| {
                let operations = host.operations;
                operations.is_being_moved::<Task>(&account, list_id, id)
            };
            let is_leaving = moves(&top) || moves(&named());
            return Ok(((!is_leaving).then_some(turn), tasks));
        }
        // Meanwhile it was put below another task.
        top = now;
    }
}

/// The id of the task at the top of the family the task `id` is in.
fn top_of(tasks: &[Task], id: String) -> String {
    let find = |id: &str| tasks.iter().find(|task| task.id == id);
    let mut top = id;
    // A provider may deliver a circle of parents.
    for _ in 0..tasks.len() {
        let above = find(&top).and_then(|task| task.parent_id.clone());
        match above.filter(|above| find(above).is_some()) {
            Some(above) => top = above,
            None => break,
        }
    }
    top
}

/// The tasks of one account, and what the settings say of them.
pub(crate) struct Family<'a> {
    host: &'a TaskWriteHost<'a>,
    pub(crate) account: String,
    pub(crate) tasks: Vec<Task>,
    pub(crate) settings: TaskSettingsRead,
    /// Whether the account can hold "in progress".
    keeps_in_progress: bool,
    today: NaiveDate,
    by: SavedBy,
    /// Held until its statuses are written ([`Self::alone`]).
    turn: Option<Turn>,
}

impl<'a> Family<'a> {
    /// As it stands once nobody else changes the statuses of the family the task `id` of the
    /// list `list_id` is in, and nobody else does before it is dropped. Of two presses in one
    /// family the second would go by what stood before the first, and its tasks would end as a
    /// mix of both.
    pub(crate) async fn alone(
        host: &'a TaskWriteHost<'a>,
        (list_id, id): (&str, &str),
        today: NaiveDate,
        by: SavedBy,
    ) -> cal_core::Result<Self> {
        let (turn, tasks) = family_turn(host, (list_id, id)).await?;
        Ok(Self {
            turn,
            ..Self::of(host, list_id, tasks, (today, by))
        })
    }

    /// Whoever waits for its turn need not wait any longer.
    pub(crate) fn lets_others(&mut self) {
        drop(self.turn.take());
    }

    pub(crate) async fn read(
        host: &'a TaskWriteHost<'a>,
        list_id: &str,
        today: NaiveDate,
        by: SavedBy,
    ) -> cal_core::Result<Self> {
        let tasks = tasks_beside(host, list_id).await?;
        Ok(Self::of(host, list_id, tasks, (today, by)))
    }

    fn of(
        host: &'a TaskWriteHost<'a>,
        list_id: &str,
        tasks: Vec<Task>,
        (today, by): (NaiveDate, SavedBy),
    ) -> Self {
        let account = host.account_of(list_id);
        Self {
            tasks,
            settings: settings(host),
            keeps_in_progress: host
                .operations
                .task_capabilities(&account)
                .supports_in_progress,
            host,
            account,
            today,
            by,
            turn: None,
        }
    }

    /// Its tasks go to `account`: what that one can hold counts.
    pub(crate) fn is_for(&mut self, account: &str) {
        let can = self.host.operations.task_capabilities(account);
        self.keeps_in_progress = can.supports_in_progress;
    }

    pub(crate) fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id == id)
    }

    pub(crate) fn rows(&self) -> Vec<CascadeTask> {
        let row = |task: &Task| CascadeTask {
            id: task.id.clone(),
            status: task.status,
            parent_id: task.parent_id.clone(),
            scheduled_date: task.scheduled_date.map(|day| day.to_string()),
            pending: task.pending,
        };
        self.tasks.iter().map(row).collect()
    }

    /// As set for the list `list_id`.
    pub(crate) fn options(&self, list_id: &str) -> CascadeOptions {
        let settings = &self.settings;
        let globals = TaskListGlobals {
            cascade_enabled: settings.cascade_enabled,
            auto_date: settings.auto_date,
            carry_over_default: settings.carry_over_default,
        };
        let its = settings
            .list_overrides
            .iter()
            .find(|entry| entry.list_id == list_id);
        let set = task_settings::effective(&globals, its.map(|entry| &entry.settings));
        // One that is back at open with the next read is not started.
        let dates = set.auto_date && self.keeps_in_progress;
        CascadeOptions {
            cascade_enabled: set.cascade,
            today: dates.then(|| self.today.to_string()),
        }
    }

    /// What the tasks above `task` become, given what is below them now.
    pub(crate) fn plan_above(&self, task: &Task) -> Vec<StatusWrite> {
        let parent = task.parent_id.as_deref().and_then(|parent| {
            let operations = self.host.operations;
            operations.parent_now(&self.account, &task.list_id, parent.to_owned())
        });
        let Some(parent) = parent else {
            return Vec::new();
        };
        let list_id = self
            .task(&parent)
            .map_or(&*task.list_id, |parent| &*parent.list_id);
        plan_ancestor_recompute(&self.rows(), &parent, &self.options(list_id))
    }

    /// Save what was planned, one after the other. `pressed`: the task itself, where it is
    /// one of them.
    pub(crate) async fn write(
        &self,
        plan: Vec<StatusWrite>,
        pressed: Option<&str>,
    ) -> StatusesWritten {
        let mut written = StatusesWritten::default();
        let mut waiting = Waiting::of(self, pressed);
        let mut me = None;
        let now = Utc::now();
        for write in plan {
            let Some(before) = self.task(&write.task_id) else {
                continue;
            };
            let mut task = with_status(before, &write, now);
            if self.settings.auto_self_assign && self.account != LOCAL_ID {
                if me.is_none() {
                    me = Some(self.me(&self.account, &mut written.person_found).await);
                }
                assign(&mut task, me.as_ref().and_then(Option::as_ref));
            }
            let save = TaskSave {
                task,
                before: before.clone(),
                may_wait: waiting.may(&write.task_id),
                by: self.by,
            };
            match update_task(self.host, save).await {
                Ok(saved) => written.saved.push(saved),
                Err(err) => {
                    waiting.failed(&write.task_id, &err);
                    let failure = err.to_write_error();
                    if pressed == Some(&*write.task_id) {
                        written.own_failure = Some(Box::new(failure));
                    } else {
                        written.failures.push(failure);
                    }
                }
            }
        }
        written
    }

    /// Who you are at `account`: as noted, and asked where nothing is, though the account
    /// waits (G14). `found` where that gave an answer.
    pub(crate) async fn me(&self, account: &str, found: &mut bool) -> Option<TaskUser> {
        let ext = self.host.registry.task_adapter(account)?;
        let cache = self.host.cache;
        if let Ok(Some(noted)) = cache.noted_person(account) {
            return noted;
        }
        let asked = own_person(cache, ext.as_ref(), account, Lookup::for_task_user(true));
        match asked.await {
            Ok(me) => {
                *found = me.is_some();
                me
            }
            Err(err) => {
                tracing::warn!(%account, %err, "nobody is assigned: who you are is unknown");
                None
            }
        }
    }
}

/// `task` with what was planned for it.
fn with_status(task: &Task, write: &StatusWrite, now: DateTime<Utc>) -> Task {
    let mut task = task.clone();
    task.status = write.status;
    task.completed_at = match write.status {
        TaskStatus::Completed => task.completed_at.or(Some(now)),
        _ => None,
    };
    let day = write.scheduled_date.as_deref();
    if let Some(day) = day.and_then(|day| day.parse().ok()) {
        task.scheduled_date = Some(day);
    }
    task
}

/// Who holds the task with its new status.
pub(crate) fn assign(task: &mut Task, me: Option<&TaskUser>) {
    let holders: Vec<String> = task.assignees.iter().map(|user| user.id.clone()).collect();
    let id = me.map(|me| me.id.as_str());
    match self_assign_on_status_change(task.status, &holders, id, true) {
        SelfAssignOutcome::Unchanged => {}
        SelfAssignOutcome::AssignMe => task.assignees = me.cloned().into_iter().collect(),
        SelfAssignOutcome::Keep { positions } => {
            let mut at = 0..;
            task.assignees
                .retain(|_| at.next().is_some_and(|at| positions.contains(&at)));
        }
    }
}

/// Which of a family's writes may wait, asked as they go out one after the other. Once the
/// pressed task did not change, none: a parent would be done while its subtask still
/// stands. Once another did not, not what is above it, whose status came from it.
struct Waiting {
    pressed: Option<String>,
    parents: HashMap<String, Option<String>>,
    pressed_failed: bool,
    above: HashSet<String>,
}

impl Waiting {
    fn of(family: &Family<'_>, pressed: Option<&str>) -> Self {
        let parent = |task: &Task| (task.id.clone(), task.parent_id.clone());
        Self {
            pressed: pressed.map(str::to_owned),
            parents: family.tasks.iter().map(parent).collect(),
            pressed_failed: false,
            above: HashSet::new(),
        }
    }

    fn may(&self, id: &str) -> bool {
        !self.pressed_failed && !self.above.contains(id)
    }

    fn failed(&mut self, id: &str, err: &Error) {
        // Its status stands: only a later step of its save was turned away.
        if err.status_landed() {
            return;
        }
        self.pressed_failed |= self.pressed.as_deref() == Some(id);
        let mut next = self.parents.get(id).cloned().flatten();
        while let Some(parent) = next {
            next = self.parents.get(&parent).cloned().flatten();
            // A provider may deliver a circle of parents.
            if !self.above.insert(parent) {
                break;
            }
        }
    }
}

/// What Settings → Tasks says. What cannot be read is as if never set.
fn settings(host: &TaskWriteHost<'_>) -> TaskSettingsRead {
    let db = host.db.shared();
    let prefs = UserPrefsRepo::new(&db);
    let stored = |key: &str| prefs.get(key).ok().flatten();
    task_settings::read(&TaskSettingsStored {
        cascade: stored("tasks.cascadeStatusCoupling"),
        auto_date: stored("tasks.autoDateOnStart"),
        auto_self_assign: stored("tasks.autoSelfAssign"),
        checkoff_mode: stored("tasks.checkoffMode"),
        list_overrides: stored("tasks.listOverrides"),
        ..TaskSettingsStored::default()
    })
}

#[cfg(test)]
#[path = "task_status_tests.rs"]
pub(crate) mod tests;
