//! A task goes to another list with its whole family (E13 of
//! `DESIGN-write-operations.md`): its subtasks, theirs, and so on. Moved or copied,
//! dragged or saved in the editor, on the desktop and on the phone, it is this one way.
//! To another section of its list it takes those along that are in that list (S11).

use std::collections::{HashMap, HashSet};

use cal_core::operation::{is_leaving, is_own_name, Asked, SavedBy};
use cal_core::{Error, LeftOut, NewTask, Task, TaskPart, TaskStatus, TasksFeature, WriteError};
use serde::{Deserialize, Serialize};

use crate::db::DbError;
use crate::operations::{name_for, Ahead};
use crate::registry::LOCAL_ID;
use crate::task_status::family_turn;
use crate::task_write::{
    create_task, keep_ahead, save_and_leave, Original, TaskSave, TaskWriteHost,
};

/// Where a family goes.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct FamilyTarget {
    pub list_id: String,
    /// Where inside the list all of it lands, or `None` for no section. The section a task
    /// has now means something only in the list it leaves.
    #[serde(default)]
    pub section_id: Option<String>,
    /// Written without times, as the person agreed to for a list that keeps whole days.
    #[serde(skip)]
    pub without_times: bool,
}

impl FamilyTarget {
    /// `task` as it stands there.
    fn holds(&self, task: &Task) -> Task {
        let mut there = task.clone();
        if there.list_id != self.list_id {
            // The people of the list it leaves are not the target's.
            there.assignees.clear();
        }
        there.list_id.clone_from(&self.list_id);
        there.section_id.clone_from(&self.section_id);
        if self.without_times {
            there.scheduled_time = None;
            there.scheduled_end_time = None;
            there.deadline_time = None;
        }
        there
    }
}

/// A task to move with its family, as both shells hand it in.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct FamilyMove {
    /// The task as the surface showed it, in the list it leaves.
    pub task: Task,
    pub target: FamilyTarget,
    /// What an editor made of it, already in the target; `None`: it goes as it is.
    #[serde(default)]
    pub edited: Option<Task>,
}

/// A task to copy, as both shells hand it in.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct TaskToCopy {
    pub task: Task,
    /// Where its copy goes, with a copy of every subtask below it; `None`: beside it, on
    /// its own.
    #[serde(default)]
    pub target: Option<FamilyTarget>,
}

/// How far a family came. An error instead of it is one before any of it stood in the
/// target.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FamilyThere {
    /// The tasks that stand there, or wait to be created there. The first is the task
    /// itself.
    pub rows: Vec<FamilyRow>,
    /// `None`: all of them do.
    pub stopped: Option<FamilyStopped>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FamilyRow {
    /// The id of the task it was moved or copied from: a provider gives a new one.
    pub from: String,
    pub task: Task,
}

/// A family that stopped at one of its subtasks.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FamilyStopped {
    pub failure: Box<WriteError>,
    /// The titles of those that did not go, the failing one first.
    pub missing: Vec<String>,
    /// One of them belongs below another subtask, not below the task itself.
    pub deeper: bool,
}

/// Every subtask of `task_id`, however deep, each after its parent, wherever in the account
/// of `list_id` it is. Not one on its way out, nor what is below it: taken along it would
/// stay.
pub async fn task_family(
    host: &TaskWriteHost<'_>,
    list_id: &str,
    task_id: &str,
) -> cal_core::Result<Vec<Task>> {
    let account = host.account_of(list_id);
    let all = tasks_beside(host, list_id).await?;
    let root = host
        .operations
        .named_now::<Task>(&account, list_id, task_id);
    Ok(below(&root, all))
}

/// Every task of the account of `list_id` as it is shown, those of the list itself first.
pub(crate) async fn tasks_beside(
    host: &TaskWriteHost<'_>,
    list_id: &str,
) -> cal_core::Result<Vec<Task>> {
    let account = host.account_of(list_id);
    let unread = |err: DbError| Error::internal(err.to_string());
    let lists: Vec<String> = if account == LOCAL_ID {
        let lists = host.local.list_task_lists_sync()?;
        lists.into_iter().map(|list| list.id).collect()
    } else {
        let lists = host.cache.read_task_lists(&account).map_err(unread)?;
        lists.into_iter().map(|list| list.id).collect()
    };
    let others = lists.iter().map(String::as_str).filter(|id| *id != list_id);
    // The list itself in any case: one just made is not among them before they are read
    // again.
    let mut tasks = Vec::new();
    for list in std::iter::once(list_id).chain(others) {
        tasks.extend(tasks_of(host, &account, list).await?);
    }
    // A task that somebody moved stands in two lists until both are read again.
    let mut seen = HashSet::new();
    tasks.retain(|task| seen.insert(task.id.clone()));
    Ok(tasks)
}

/// The tasks of one list as they are shown. Nothing is asked for them.
async fn tasks_of(
    host: &TaskWriteHost<'_>,
    account: &str,
    list: &str,
) -> cal_core::Result<Vec<Task>> {
    if account == LOCAL_ID {
        return host.local.get_tasks(list).await;
    }
    let tasks = host.cache.shown_tasks(account, list);
    tasks.map_err(|err| Error::internal(err.to_string()))
}

/// `task` as it is by now, in the list it was in. `None` where it is gone, or could not be
/// read.
pub(crate) async fn task_by_now(host: &TaskWriteHost<'_>, task: &Task) -> Option<Task> {
    let account = host.account_of(&task.list_id);
    let operations = host.operations;
    let id = operations.named_now::<Task>(&account, &task.list_id, &task.id);
    let tasks = tasks_of(host, &account, &task.list_id).await;
    let tasks = tasks.unwrap_or_else(|err| {
        tracing::warn!(%err, "a task cannot be read again");
        Vec::new()
    });
    let is_it = |task: &Task| task.id == id || task.was.as_ref() == Some(&id);
    tasks.into_iter().find(is_it)
}

fn below(root: &str, all: Vec<Task>) -> Vec<Task> {
    let mut children: HashMap<String, Vec<Task>> = HashMap::new();
    for task in all {
        let goes = task.id != root && !is_leaving(task.pending);
        if let (true, Some(parent)) = (goes, task.parent_id.clone()) {
            children.entry(parent).or_default().push(task);
        }
    }
    // Each is taken out of there once: a provider may deliver a circle of parents.
    let mut family = children.remove(root).unwrap_or_default();
    let mut next = 0;
    while let Some(task) = family.get(next) {
        let its = children.remove(&task.id).unwrap_or_default();
        family.extend(its);
        next += 1;
    }
    family
}

/// Move a task with every subtask below it. Each is saved on its own: the same store
/// updates the row, any other writes it anew there. The originals go once all of it stands
/// there, a subtask before its parent: a provider may delete with a task what is below it.
/// Where the family stops on its way, each that has a missing one below it stays, so nothing
/// is without its parent. One whose original is still there says so
/// ([`Task::original_left_in`]).
///
/// Statuses of the family that are on their way are written first: a task that is gone from
/// its list by then would keep the old one. Nobody else waits for the move: a subtask that is
/// deleted meanwhile must not come there, and a second move has to see that one is under way.
pub async fn move_family(
    host: &TaskWriteHost<'_>,
    family: FamilyMove,
) -> cal_core::Result<FamilyThere> {
    // Where the tasks cannot be read, the move says so itself.
    drop(family_turn(host, (&family.task.list_id, &family.task.id)).await);
    let FamilyMove {
        task,
        target,
        edited,
    } = family;
    let there = edited.unwrap_or_else(|| target.holds(&task));
    if target.list_id != task.list_id {
        return bring(host, Goes::Itself, &target, (task, there)).await;
    }
    let (task, _) = Goes::Itself
        .to(host, task, there, &Ahead::default())
        .await?;
    // It may have gone out under the name its provider gave it since: it did not move.
    let from = task.id.clone();
    let mut there = FamilyThere {
        rows: vec![FamilyRow { from, task }],
        stopped: None,
    };
    section_follows(host, &mut there, &target).await;
    Ok(there)
}

/// The task that `there` names first went to `target`, another section of its list: every
/// subtask below it that is in that list goes there as well, each under the parent it has.
pub(crate) async fn section_follows(
    host: &TaskWriteHost<'_>,
    there: &mut FamilyThere,
    target: &FamilyTarget,
) {
    let Some(FamilyRow { task, .. }) = there.rows.first() else {
        return;
    };
    let mut family = match task_family(host, &task.list_id, &task.id).await {
        Ok(family) => family,
        Err(err) => {
            there.stopped = Some(stopped_at(&[], 0, err));
            return;
        }
    };
    family.retain(|below| below.list_id == target.list_id && target.holds(below) != *below);
    // A provider may keep those that are done in no section: they hold up no other.
    let is_over = |status| matches!(status, TaskStatus::Completed | TaskStatus::Cancelled);
    family.sort_by_key(|below| is_over(below.status));
    for (at, subtask) in family.iter().enumerate() {
        let from = subtask.id.clone();
        let ahead = Ahead::default();
        let goes = Goes::Itself.to(host, subtask.clone(), target.holds(subtask), &ahead);
        match goes.await {
            Ok((task, _)) => there.rows.push(FamilyRow { from, task }),
            Err(err) => {
                there.stopped = Some(stopped_at(&family, at, err));
                break;
            }
        }
    }
}

/// Of `family`, the subtask `at` could not go on, and with it those after it.
fn stopped_at(family: &[Task], at: usize, err: cal_core::Error) -> FamilyStopped {
    let left = &family[at..];
    FamilyStopped {
        // The task itself stands there: a subtask's failure never reads as "nothing was
        // changed" (decision 277).
        failure: Box::new(err.after_others_landed("subtasks").to_write_error()),
        missing: left.iter().map(|task| task.title.clone()).collect(),
        deeper: left.iter().any(|task| parent_in(family, task).is_some()),
    }
}

/// Copy a task. The originals stay as they are. A copy waits where its provider cannot
/// take it now.
pub async fn copy_task(
    host: &TaskWriteHost<'_>,
    copy: TaskToCopy,
) -> cal_core::Result<FamilyThere> {
    let TaskToCopy { task, target } = copy;
    let on_its_own = |there: Task| Task {
        parent_id: None,
        ..there
    };
    if let Some(target) = target {
        // As in `move_family`: a copy would keep the old status for good.
        drop(family_turn(host, (&task.list_id, &task.id)).await);
        let there = on_its_own(target.holds(&task));
        return bring(host, Goes::AsACopy, &target, (task, there)).await;
    }
    let from = task.id.clone();
    let there = on_its_own(task.clone());
    let (task, _) = Goes::AsACopy
        .to(host, task, there, &Ahead::default())
        .await?;
    Ok(FamilyThere {
        rows: vec![FamilyRow { from, task }],
        stopped: None,
    })
}

#[derive(Clone, Copy)]
enum Goes {
    Itself,
    AsACopy,
}

impl Goes {
    /// Have `task` stand as `there` says, and what it was moved from, if that is still to
    /// go. Its copy may be one that is kept `ahead`.
    async fn to(
        self,
        host: &TaskWriteHost<'_>,
        task: Task,
        there: Task,
        ahead: &Ahead,
    ) -> cal_core::Result<(Task, Option<Original>)> {
        match self {
            Self::Itself => {
                let without = leaves_others(host, &task, &there);
                let save = TaskSave {
                    task: there,
                    before: task,
                    may_wait: true,
                    by: SavedBy::You,
                };
                let (mut task, original) = save_and_leave(host, save, ahead).await?;
                task.left_out.extend(without);
                Ok((task, original))
            }
            Self::AsACopy => {
                let copy = NewTask {
                    // A series of its own, which begins with it.
                    series_id: None,
                    resurface_date: None,
                    moved_from: Default::default(),
                    // Asked for by a move only (decision 277).
                    keep_what_landed: false,
                    ..NewTask::copy_of(&there)
                };
                let how = Asked::default();
                let copy = create_task(host, &there.list_id, copy, how).await?;
                Ok((copy, None))
            }
        }
    }
}

/// Of `task`, which goes to another list as `there` says, that somebody it is assigned to
/// stays behind. Not where that is only you: a task without anybody is yours as well. And you
/// alone are nobody chosen there: whoever starts a task may be given it.
fn leaves_others(host: &TaskWriteHost<'_>, task: &Task, there: &Task) -> Option<LeftOut> {
    let has_others = |task: &Task| {
        let account = host.account_of(&task.list_id);
        let me = host.cache.noted_person(&account).ok().flatten().flatten();
        let mut people = task.assignees.iter();
        people.any(|one| me.as_ref().is_none_or(|me| me.id != one.id))
    };
    let stays = there.list_id != task.list_id && has_others(task) && !has_others(there);
    stays.then(|| LeftOut::unexplained(TaskPart::Assignees))
}

/// Whether `subtask` was deleted since its family was read: it does not come back in the other
/// list.
fn is_gone(host: &TaskWriteHost<'_>, subtask: &Task) -> bool {
    let account = host.account_of(&subtask.list_id);
    let place = (account.as_str(), subtask.list_id.as_str());
    let now = || host.operations.original::<Task>(place, &subtask.id);
    !is_own_name(&subtask.id) && now().is_none()
}

/// The copies of `task`, which is to stand in `target` as `there` says, and of its `family`,
/// kept before the first of them goes out. Not those no provider has yet, nor what is below
/// one of these: they wait in the old list.
fn kept_ahead(
    host: &TaskWriteHost<'_>,
    target: &FamilyTarget,
    (task, there): (&Task, &Task),
    family: &[Task],
) -> cal_core::Result<Ahead> {
    let of = |list: &str| host.account_of(list);
    if family.is_empty() || !host.can_wait_to_move(&of(&task.list_id), &of(&target.list_id)) {
        return Ok(Ahead::default());
    }
    let mut names: HashMap<&str, String> = HashMap::new();
    let mut moves = Vec::new();
    for one in std::iter::once(task).chain(family) {
        let mut there = match one.id == task.id {
            true => there.clone(),
            false => {
                let parent = one.parent_id.as_deref().and_then(|id| names.get(id));
                let Some(parent) = parent.cloned() else {
                    continue;
                };
                Task {
                    parent_id: Some(parent),
                    ..target.holds(one)
                }
            }
        };
        if one.list_id == target.list_id {
            // It is there already, and only changes its parent.
            names.insert(&one.id, one.id.clone());
        } else if !is_own_name(&one.id) {
            let request = uuid::Uuid::new_v4().to_string();
            names.insert(&one.id, name_for(Some(&request)));
            there.id.clone_from(&one.id);
            moves.push((there, one, request));
        }
    }
    keep_ahead(host, &target.list_id, moves)
}

/// Bring a task to `target`, where it stands as `there` says, and every subtask below it
/// after it, each under its own parent there.
async fn bring(
    host: &TaskWriteHost<'_>,
    goes: Goes,
    target: &FamilyTarget,
    (mut task, mut there): (Task, Task),
) -> cal_core::Result<FamilyThere> {
    let from = task.id.clone();
    if matches!(goes, Goes::Itself) {
        let account = host.account_of(&task.list_id);
        // It may have been new when the surface read it, and stand since.
        task.id = host
            .operations
            .named_now::<Task>(&account, &task.list_id, &task.id);
        there.id.clone_from(&task.id);
        // It may be on its way from another window.
        host.moves_first(&account, &task.list_id, &task.id).await?;
    }
    // Read ahead of it: what is below a task that leaves this device's lists is let go.
    let mut family = task_family(host, &task.list_id, &task.id).await?;
    if matches!(goes, Goes::Itself) && host.moves_of_these_first(&family).await {
        family = task_family(host, &task.list_id, &task.id).await?;
    }
    let ahead = match goes {
        Goes::Itself => kept_ahead(host, target, (&task, &there), &family)?,
        Goes::AsACopy => Ahead::default(),
    };
    let went = goes.to(host, task, there, &ahead).await;
    let (task, original) = went.inspect_err(|_| {
        host.operations.no_more_ahead(&ahead);
    })?;
    let mut rows = vec![FamilyRow { from, task }];
    let mut originals = vec![original];
    let mut stopped = None;
    let mut missing: &[Task] = &[];
    // What was deleted meanwhile, and what is below that.
    let mut gone = HashSet::new();
    for (at, subtask) in family.iter().enumerate() {
        let is_below = |id: &String| gone.contains(id.as_str());
        let went_with_it = subtask.parent_id.as_ref().is_some_and(is_below);
        if matches!(goes, Goes::Itself) && (went_with_it || is_gone(host, subtask)) {
            gone.insert(subtask.id.as_str());
            continue;
        }
        let mut there = target.holds(subtask);
        let parent = parent_there(&rows, subtask).unwrap_or(&rows[0]);
        there.parent_id = Some(parent.task.id.clone());
        let from = subtask.id.clone();
        match goes.to(host, subtask.clone(), there, &ahead).await {
            Ok((task, original)) => {
                rows.push(FamilyRow { from, task });
                originals.push(original);
            }
            Err(err) => {
                stopped = Some(stopped_at(&family, at, err));
                missing = &family[at..];
                break;
            }
        }
    }
    let is_taken_over = host.operations.no_more_ahead(&ahead);
    let above = above_all(&family, missing);
    // All of them are held until the last one is through.
    for (at, (row, original)) in rows.iter_mut().zip(&originals).enumerate().rev() {
        let Some(original) = original else { continue };
        // Every missing one is below the task itself, which `family` does not name.
        let stays = at == 0 || above.contains(row.from.as_str());
        // What was taken over still comes, and the originals above it go after that.
        let stays = stays && stopped.is_some() && !is_taken_over;
        row.task.original_left_in = match stays {
            true => Some(original.keep(host)),
            false => original.delete(host).await,
        };
    }
    Ok(FamilyThere { rows, stopped })
}

/// The subtask of `family` that `task` is below.
fn parent_in<'a>(family: &'a [Task], task: &Task) -> Option<&'a Task> {
    let parent = task.parent_id.as_deref()?;
    family.iter().find(|task| task.id == parent)
}

/// The ids of the subtasks of `family` that one of `tasks` is somewhere below.
fn above_all<'a>(family: &'a [Task], tasks: &[Task]) -> HashSet<&'a str> {
    let mut above = HashSet::new();
    for task in tasks {
        let mut parent = parent_in(family, task);
        while let Some(task) = parent.filter(|task| above.insert(task.id.as_str())) {
            parent = parent_in(family, task);
        }
    }
    above
}

/// The subtask among `rows` that `task` was below.
fn parent_there<'a>(rows: &'a [FamilyRow], task: &Task) -> Option<&'a FamilyRow> {
    let parent = task.parent_id.as_deref()?;
    rows.iter().skip(1).find(|row| row.from == parent)
}

#[cfg(test)]
#[path = "task_family_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "waiting_move_tests.rs"]
mod waiting_move_tests;
