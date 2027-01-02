//! What you do with a task, on the desktop and on the phone: what is asked before, the
//! write itself with all that goes along, and what is said after
//! (DESIGN-core-frontends.md §3.19).
//!
//! The writes themselves are in [`crate::task_status`], [`crate::task_family`],
//! [`crate::task_edit`] and [`crate::task_write`]; here they are put into words.

use std::collections::BTreeMap;

use cal_core::failure_words::{
    failure_of_writes, or_later, partly_saved_reason, write_failed, write_failed_in,
    write_failure_reason, Failure, Frame, WritesStep,
};
use cal_core::message::{key, Message, Sentence};
use cal_core::moved_words::{
    moved_words, quoted_titles, stopped_words, ContainerNames, MovedRow, Stopped,
};
use cal_core::operation::SavedBy;
use cal_core::outcome::{Outcome, Stands};
use cal_core::question::{Choices, Halt, Said, Step, Sure};
use cal_core::task_change::{ChangedIn, TaskChange};
use cal_core::task_form::{task_form, TaskForm, TaskFormOn, TaskListTakes};
use cal_core::task_occurrences::next_task_occurrence;
use cal_core::task_questions::{
    ask_deletion, ask_lost, ask_turns, Comes, Loss, TurnsGo, WithoutLost,
};
use cal_core::{Error, Landed, Task, TaskStatus, WriteError};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::reads::ReadHost;
use crate::task_edit::{
    create_with_subtasks, save_task, SubtasksStopped, TaskEdit, TaskSaved, TaskToCreate,
};
use crate::task_family::{
    copy_task, move_family, task_family, FamilyMove, FamilyThere, TaskToCopy,
};
use crate::task_status::{
    change_status, create_subtask, delete_task, StatusChange, StatusChanged, StatusesWritten,
    SubtaskCreated, SubtaskToCreate, TaskDeleted, TaskToDelete,
};
use crate::task_write::{update_task, TaskSave, TaskWriteHost};
use crate::user_prefs::settings;
use crate::waiting_words::{SavedItem, WaitingFacts};
use crate::wire::TaskListRow;

/// A change of one task from outside its editor.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskToChange {
    /// The task as the surface showed it.
    pub task: Task,
    #[serde(flatten)]
    pub change: TaskChange,
    /// The day it is where it was changed.
    pub today: NaiveDate,
}

/// A task as its editor has it.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskToSave {
    pub form: TaskForm,
    /// The task as it was opened; none for a new one.
    pub task: Option<Task>,
    /// The titles of the subtasks to create below it.
    pub subtasks: Vec<String>,
    /// The day it is where it is saved.
    pub today: NaiveDate,
}

/// A task of a title alone.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskToAdd {
    pub list_id: String,
    pub title: String,
    /// The day it is planned for; none for the backlog.
    pub day: Option<NaiveDate>,
    pub today: NaiveDate,
}

/// What became of what you did with a task.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskDone {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// The task as it stands: moved, copied or created, the one that is there now. A
    /// deleted one only until its deletion has arrived, or where one turn of it went.
    pub task: Option<Task>,
    /// The titles of the new subtasks that are still to be created. An editor goes on
    /// with them as the one of `task`.
    pub to_create: Vec<String>,
}

/// What you do with tasks.
pub struct TaskActions<'a> {
    pub reads: ReadHost<'a>,
    pub writes: TaskWriteHost<'a>,
}

impl TaskDone {
    fn of(outcome: Outcome, task: Option<Task>) -> Self {
        Self {
            outcome,
            task,
            to_create: Vec::new(),
        }
    }

    fn failed(err: &Error) -> Self {
        Self::of(Outcome::failed(err), None)
    }
}

impl TaskActions<'_> {
    /// Change the status of a task, and its family's with it.
    pub async fn press(&self, change: StatusChange) -> TaskDone {
        let shown = change.task.clone();
        if let Some(why) = self.only_to_read(&shown).await {
            return why;
        }
        match change_status(&self.writes, change).await {
            Ok(changed) => pressed(shown, changed, &self.waiting()),
            Err(err) => TaskDone::of(not_changed(&shown.title, &Failure::from(&err)), None),
        }
    }

    /// Create a subtask, and have the tasks above it follow.
    pub async fn add_subtask(&self, subtask: SubtaskToCreate) -> TaskDone {
        if let Some(why) = self.only_to_read(&subtask.parent).await {
            return why;
        }
        match create_subtask(&self.writes, subtask).await {
            Ok(created) => subtask_added(created, &self.waiting()),
            Err(err) => TaskDone::failed(&err),
        }
    }

    /// Plan a task, send it back to the backlog, or give it another priority.
    pub async fn change(&self, asked: TaskToChange) -> TaskDone {
        let TaskToChange {
            task,
            change,
            today,
        } = asked;
        if let Some(why) = self.only_to_read(&task).await {
            return why;
        }
        let writes = &self.writes;
        let at = self.changed_in(&task.list_id);
        let changed = change.made(&task, at);
        if changed == task {
            return TaskDone::of(Outcome::whole(change.words(&task, at, true)), Some(task));
        }
        let said = change.words(&task, at, false);
        // Its family follows a status that is another one.
        if changed.status != task.status {
            let edit = TaskEdit::of(task, changed, today);
            return match Box::pin(save_task(writes, edit)).await {
                Ok(saved) => self.edited(saved, said, &[]).await,
                Err(err) => TaskDone::failed(&err),
            };
        }
        let save = TaskSave {
            task: changed,
            before: task,
            may_wait: true,
            by: SavedBy::You,
        };
        match update_task(writes, save).await {
            Ok(saved) => {
                let waits = self.waiting().of_saved(&[SavedItem::from(&saved)], false);
                TaskDone::of(Outcome::whole(said.then(waits)), Some(saved))
            }
            Err(err) => TaskDone::failed(&err),
        }
    }

    /// What a change of a task goes by in the list `list_id`.
    pub(crate) fn changed_in(&self, list_id: &str) -> ChangedIn {
        let writes = &self.writes;
        let can = writes
            .operations
            .task_capabilities(&writes.account_of(list_id));
        ChangedIn {
            scale: settings(&writes.db.shared()).priority_scale,
            keeps_times: can.task_time_of_day,
        }
    }

    /// Delete a task, once you said so.
    pub async fn remove(&self, deletion: TaskToDelete, said: &Said) -> Step<TaskDone> {
        match self.asked_and_removed(deletion, said).await {
            Ok(done) => Step::Done(done),
            Err(halt) => halt.into(),
        }
    }

    async fn asked_and_removed(
        &self,
        deletion: TaskToDelete,
        said: &Said,
    ) -> Result<TaskDone, Halt> {
        let TaskToDelete { task, .. } = &deletion;
        let title = task.title.clone();
        let refused = |why: &str| Halt::Refused(key(why).with("title", &*title).into());
        // First, as nothing else deletes it either.
        let list = self.list(&task.list_id).await;
        if list.is_some_and(|list| list.inner.read_only) {
            return Err(refused("views.readOnlyTaskList.deleteRefused"));
        }
        let writes = &self.writes;
        let account = writes.account_of(&task.list_id);
        // The device repeats its reminders itself, and keeps those that are done.
        let is_repeated =
            task.recurrence.is_some() && writes.operations.is_device_account(&account);
        let turn = task.scheduled_date.filter(|_| is_repeated);
        let goes = match turn {
            Some(_) => {
                Some(TurnsGo::answered(&said.answers).ok_or_else(|| Halt::Ask(ask_turns(&title)))?)
            }
            None => {
                Sure::answered(&said.answers).ok_or_else(|| Halt::Ask(ask_deletion(&title)))?;
                None
            }
        };
        said.goes()?;
        let next = turn.and_then(|day| next_task_occurrence(day, task.recurrence.as_ref()));
        if let (Some(TurnsGo::This), Some(next)) = (goes, next) {
            let save = TaskSave {
                task: Task {
                    scheduled_date: Some(next),
                    ..task.clone()
                },
                before: task.clone(),
                may_wait: true,
                by: SavedBy::You,
            };
            return Ok(match update_task(writes, save).await {
                Ok(saved) => {
                    let said = key("dialogs.taskDeleteScope.skipped").with("title", &*title);
                    TaskDone::of(Outcome::whole(said), Some(saved))
                }
                Err(err) => TaskDone::failed(&err),
            });
        }
        let gone = match goes {
            Some(_) => "dialogs.taskDeleteScope.deleted",
            None => "actions.deleted",
        };
        let gone = key(gone).with("title", &*title);
        Ok(match delete_task(writes, deletion).await {
            Ok(deleted) => removed(gone, deleted, &self.waiting()),
            Err(err) => TaskDone::failed(&err),
        })
    }

    /// Move a task with its subtasks to another list, or another section of its own.
    pub async fn move_to(&self, mut family: FamilyMove, said: &Said) -> Step<TaskDone> {
        let FamilyMove { task, target, .. } = &family;
        if let Some(why) = self.only_to_read(task).await {
            return Step::Done(why);
        }
        let title = task.title.clone();
        if target.list_id != task.list_id {
            let without = self.without(Comes::Moved, &target.list_id, task, said);
            match without.await {
                Ok(without) => family.target.held_by = without,
                Err(halt) => return halt.into(),
            }
        }
        if let Err(halt) = said.goes() {
            return halt.into();
        }
        Step::Done(match Box::pin(move_family(&self.writes, family)).await {
            Ok(there) => {
                let more = self.beyond_moved(&there, false).await;
                let done = key("dialogs.moveCopy.moved").with("title", title);
                came(there, more, done, &self.waiting())
            }
            Err(err) => TaskDone::failed(&err),
        })
    }

    /// Copy a task: with its subtasks into a list, or on its own beside itself.
    pub async fn copy(&self, mut copy: TaskToCopy, said: &Said) -> Step<TaskDone> {
        let is_beside = copy.target.is_none();
        if is_beside {
            if let Some(why) = self.only_to_read(&copy.task).await {
                return Step::Done(why);
            }
        }
        let title = copy.task.title.clone();
        if let Some(target) = &mut copy.target {
            let without = self.without(Comes::Copied, &target.list_id, &copy.task, said);
            match without.await {
                Ok(without) => target.held_by = without,
                Err(halt) => return halt.into(),
            }
        } else if copy.task.unread_repeat.is_some() {
            // Its list has all the rest of it already.
            let own = |takes: &TaskListTakes| Loss::of_standing(&copy.task, takes);
            let asked = self.loses(Comes::Copied, &copy.task.list_id, own, None, said);
            if let Err(halt) = asked.await {
                return halt.into();
            }
        }
        if let Err(halt) = said.goes() {
            return halt.into();
        }
        Step::Done(match copy_task(&self.writes, copy).await {
            Ok(there) => {
                let stopped = there.stopped.as_ref();
                let more = stopped.map(|stopped| write_failed(&Failure::from(&*stopped.failure)));
                let word = match is_beside {
                    true => "actions.duplicated",
                    false => "dialogs.moveCopy.copied",
                };
                let done = key(word).with("title", title);
                came(there, more.unwrap_or_default(), done, &self.waiting())
            }
            Err(err) if is_beside => TaskDone::of(not_duplicated(&title, &err), None),
            Err(err) => TaskDone::failed(&err),
        })
    }

    /// Save a task as its editor has it, with everything that goes along.
    pub async fn save(&self, save: TaskToSave, said: &Said) -> Step<TaskDone> {
        let TaskToSave {
            form,
            task,
            subtasks,
            today,
        } = save;
        let takes = self.takes(&form.list_id);
        if let Some(why) = form.refused(&takes, &subtasks) {
            return Step::Done(TaskDone::of(Outcome::refused(why), None));
        }
        let Some(task) = task else {
            let new = TaskToCreate {
                list_id: form.list_id.clone(),
                task: form.as_new(&takes),
                subtasks,
                today,
            };
            return self.create(new, said).await;
        };
        let edit = TaskEdit {
            status_chosen: form.status_chosen,
            edited: form.over(&task, &takes),
            task,
            held_by: None,
            days_only_moved: false,
            subtasks,
            today,
        };
        self.edit(edit, said).await
    }

    /// Create a task of a title alone.
    pub async fn add(&self, new: TaskToAdd, said: &Said) -> Step<TaskDone> {
        let TaskToAdd {
            list_id,
            title,
            day,
            today,
        } = new;
        let form = task_form(TaskFormOn::New {
            list_id,
            parent_id: None,
            title,
            day,
        });
        let save = TaskToSave {
            form,
            task: None,
            subtasks: Vec::new(),
            today,
        };
        self.save(save, said).await
    }

    /// What `list_id` keeps of a task.
    fn takes(&self, list_id: &str) -> TaskListTakes {
        let writes = &self.writes;
        let account = writes.account_of(list_id);
        TaskListTakes::from(&writes.operations.task_capabilities(&account))
    }

    async fn edit(&self, mut edit: TaskEdit, said: &Said) -> Step<TaskDone> {
        let TaskEdit { task, edited, .. } = &edit;
        if let Some(why) = self.only_to_read(task).await {
            return Step::Done(why);
        }
        let goes = edited.list_id != task.list_id;
        let along = goes.then_some(task);
        // What its list has of it already it keeps.
        let is_new = goes || edited.recurrence != task.recurrence;
        // And one that was over already repeats no more.
        let is_new = is_new && !(task.status.is_over() && edited.status.is_over());
        let own = |takes: &TaskListTakes| match is_new {
            true => Loss::of(edited, takes),
            false => Loss::of(edited, takes).of_times(),
        };
        let without = self.loses(Comes::Saved, &edited.list_id, own, along, said);
        match without.await {
            Ok(without) => edit.held_by = without,
            Err(halt) => return halt.into(),
        }
        if let Err(halt) = said.goes() {
            return halt.into();
        }
        if let Some(takes) = &edit.held_by {
            edit.edited = takes.held(edit.edited);
        }
        let done = key("actions.saved").with("title", edit.edited.title.as_str());
        let subtasks = edit.subtasks.clone();
        Step::Done(match Box::pin(save_task(&self.writes, edit)).await {
            Ok(saved) => self.edited(saved, done.into(), &subtasks).await,
            Err(err) => not_edited(&err, &subtasks),
        })
    }

    async fn create(&self, mut new: TaskToCreate, said: &Said) -> Step<TaskDone> {
        let own = |takes: &TaskListTakes| Loss::of_new(&new.task, takes);
        let without = self.loses(Comes::Saved, &new.list_id, own, None, said);
        match without.await {
            Ok(None) => {}
            Ok(Some(takes)) => new.task = takes.held_new(new.task),
            Err(halt) => return halt.into(),
        }
        if let Err(halt) = said.goes() {
            return halt.into();
        }
        let done = key("actions.added").with("title", new.task.title.as_str());
        let subtasks = new.subtasks.clone();
        Step::Done(match create_with_subtasks(&self.writes, new).await {
            Ok(saved) => self.edited(saved, done.into(), &subtasks).await,
            Err(err) => not_edited(&err, &subtasks),
        })
    }

    pub(crate) fn waiting(&self) -> WaitingFacts {
        WaitingFacts::read(self.writes.operations, &self.writes.db.shared())
    }

    async fn lists(&self) -> Vec<TaskListRow> {
        let lists = self.reads.task_lists(self.writes.registry.plugins()).await;
        lists.unwrap_or_else(|err| {
            tracing::warn!(%err, "the task lists could not be read to name them");
            Vec::new()
        })
    }

    async fn list(&self, id: &str) -> Option<TaskListRow> {
        self.lists()
            .await
            .into_iter()
            .find(|row| row.inner.id == id)
    }

    /// That nothing is done to `task`, where its list takes no change.
    pub(crate) async fn only_to_read(&self, task: &Task) -> Option<TaskDone> {
        let list = self.list(&task.list_id).await?;
        list.inner.read_only.then(|| {
            let why = key("views.readOnlyTaskList.changeRefused").with("title", &*task.title);
            let nothing = Outcome {
                said: why.into(),
                stands: Stands::Nothing,
            };
            TaskDone::of(nothing, None)
        })
    }

    /// What `list_id` keeps of a task, where `task` goes there without the rest of it and of
    /// its subtasks: you are asked about that. `None` where nothing is lost.
    async fn without(
        &self,
        comes: Comes,
        list_id: &str,
        task: &Task,
        said: &Said,
    ) -> Result<Option<TaskListTakes>, Halt> {
        let own = |takes: &TaskListTakes| Loss::of_standing(task, takes);
        self.loses(comes, list_id, own, Some(task), said).await
    }

    /// [`Self::without`] of a task that loses `own`, and of the subtasks of `along`.
    async fn loses(
        &self,
        comes: Comes,
        list_id: &str,
        own: impl FnOnce(&TaskListTakes) -> Loss,
        along: Option<&Task>,
        said: &Said,
    ) -> Result<Option<TaskListTakes>, Halt> {
        let takes = self.takes(list_id);
        if WithoutLost::answered(&said.answers).is_some() {
            return Ok(Some(takes));
        }
        let below = match along {
            Some(task) => task_family(&self.writes, &task.list_id, &task.id)
                .await
                .map_err(|err| Halt::Refused(write_failed(&Failure::from(&err))))?,
            None => Vec::new(),
        };
        let below: Vec<Loss> = below
            .iter()
            .map(|task| Loss::of_standing(task, &takes))
            .collect();
        let own = own(&takes);
        // Its name is read only where there is something to ask.
        if ask_lost(comes, "", &own, &below).is_none() {
            return Ok(None);
        }
        let Some(list) = self.list(list_id).await else {
            return Ok(None);
        };
        match ask_lost(comes, &list.inner.name, &own, &below) {
            Some(question) => Err(Halt::Ask(question)),
            None => Ok(None),
        }
    }

    /// What a move says beyond "moved"; nothing where all of the family went.
    async fn beyond_moved(&self, there: &FamilyThere, status_left: bool) -> Message {
        let rows: Vec<MovedRow> = there.rows.iter().map(|row| (&row.task).into()).collect();
        let names = |rows: &[MovedRow]| {
            let is_named = there.stopped.is_some();
            is_named || rows.iter().any(|row| row.original_left_in.is_some())
        };
        let names = match names(&rows) {
            true => self.names().await,
            false => ContainerNames::new(),
        };
        let Some(stopped) = &there.stopped else {
            return moved_words(&rows, &names);
        };
        // A task that kept its id only went to another section, and took its status first.
        let first = there.rows.first();
        let in_place = first.is_some_and(|row| row.from == row.task.id);
        let stopped = Stopped {
            failure: &stopped.failure,
            missing: &stopped.missing,
            deeper: stopped.deeper,
            status_left: status_left && !in_place,
            in_place,
        };
        stopped_words(&rows, &stopped, &names)
    }

    async fn names(&self) -> ContainerNames {
        let named = |row: TaskListRow| (row.inner.id, row.inner.name);
        self.lists().await.into_iter().map(named).collect()
    }

    /// What became of the save of an editor. `done` is said where all of it came through,
    /// `new` are the titles of the subtasks entered there.
    async fn edited(&self, saved: TaskSaved, done: Message, new: &[String]) -> TaskDone {
        let moved = self.beyond_moved(&saved.there, saved.others > 0).await;
        edited(saved, moved, done, new, &self.waiting())
    }
}

fn is_nothing(said: &Message) -> bool {
    said.0.is_empty()
}

pub(crate) fn items<'a>(tasks: impl IntoIterator<Item = &'a Task>) -> Vec<SavedItem> {
    tasks.into_iter().map(SavedItem::from).collect()
}

pub(crate) fn count(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

fn stands_with(all_of_it: bool) -> Stands {
    match all_of_it {
        true => Stands::Whole,
        false => Stands::Partly,
    }
}

/// That the task called `title` has its new status.
fn status_words(status: TaskStatus, title: &str) -> Sentence {
    key(match status {
        TaskStatus::Completed => "actions.completed",
        TaskStatus::Open => "actions.reopened",
        TaskStatus::InProgress => "actions.begun",
        TaskStatus::Cancelled => "actions.cancelled",
    })
    .with("title", title)
}

fn not_changed(title: &str, failure: &Failure) -> Outcome {
    let said = key("views.tasks.statusChangeFailed")
        .with("title", title)
        .with("message", write_failed(failure));
    Outcome {
        said: said.into(),
        stands: Stands::Nothing,
    }
}

fn not_duplicated(title: &str, err: &Error) -> Outcome {
    let slots = BTreeMap::from([("title".to_owned(), title.into())]);
    let frame = Frame {
        key: "actions.duplicateFailed".into(),
        reason: "reason".into(),
        slots,
    };
    Outcome {
        said: write_failed_in(frame, &Failure::from(err)),
        ..Outcome::failed(err)
    }
}

/// Behind the sentence of a task that stands: that not every one above or below it took the
/// new status. One that stands in part with its status took it.
fn family_behind(failures: &[WriteError]) -> Message {
    let missed = |failure: &&WriteError| !Error::from((*failure).clone()).status_landed();
    match failures.iter().find(missed) {
        Some(first) => key("dialogs.task.subtasks.familyNotAll")
            .with("reason", write_failure_reason(&Failure::from(first)))
            .into(),
        None => Message::default(),
    }
}

/// What a press on the status of the task `shown` says.
fn pressed(shown: Task, changed: StatusChanged, waiting: &WaitingFacts) -> TaskDone {
    let StatusChanged {
        status,
        others,
        written,
    } = changed;
    let StatusesWritten {
        saved,
        own_failure: own,
        failures,
    } = written;
    let title = shown.title.as_str();
    let done = Message::from(status_words(status, title));
    let (said, stands) = match &own {
        Some(own) if Error::from((**own).clone()).status_landed() => {
            let said = write_failed(&Failure::from(&**own));
            (said.then(family_behind(&failures)), Stands::Partly)
        }
        Some(own) => {
            let all: Vec<Failure> = std::iter::once(&**own)
                .chain(&failures)
                .map(Failure::from)
                .collect();
            let failure = failure_of_writes(WritesStep::Cascade, &all, !saved.is_empty());
            let Outcome { said, stands } = not_changed(title, &failure);
            (said, stands)
        }
        None if !failures.is_empty() => (
            done.then(not_all_followed(others, &failures)),
            Stands::Partly,
        ),
        None => (done.then(followed(others)), Stands::Whole),
    };
    let waits = waiting.of_saved(&items(&saved), others > 0);
    let task = match stands {
        Stands::Nothing => None,
        _ => {
            let is_it = |task: &Task| task.id == shown.id || task.was.as_ref() == Some(&shown.id);
            let own = saved.into_iter().find(is_it);
            Some(own.unwrap_or(Task { status, ..shown }))
        }
    };
    let said = said.then(waits);
    TaskDone::of(Outcome { said, stands }, task)
}

/// Behind what was done with a task: that `others` went along.
pub(crate) fn followed(others: usize) -> Message {
    match others {
        0 => Message::default(),
        _ => key("views.tasks.cascadeSuffix")
            .with("count", count(others))
            .into(),
    }
}

/// The same where some of the `others` did not, and why.
pub(crate) fn not_all_followed(others: usize, failures: &[WriteError]) -> Message {
    let counts = key("views.tasks.cascadePartial")
        .with("count", count(failures.len()))
        .with("applied", count(others.saturating_sub(failures.len())))
        .with("total", count(others));
    let failures: Vec<Failure> = failures.iter().map(Failure::from).collect();
    let why = write_failed(&failure_of_writes(WritesStep::Cascade, &failures, true));
    Message::from(counts).then(why)
}

fn subtask_added(created: SubtaskCreated, waiting: &WaitingFacts) -> TaskDone {
    let SubtaskCreated { task, above } = created;
    let saved = items(std::iter::once(&task).chain(&above.saved));
    let said = Message::from(key("actions.added").with("title", task.title.as_str()))
        .then(family_behind(&above.failures))
        .then(waiting.of_saved(&saved, saved.len() > 1));
    let stands = stands_with(above.failures.is_empty());
    TaskDone::of(Outcome { said, stands }, Some(task))
}

/// What a deletion says: `gone`, or that it waits, and what became of the tasks above.
fn removed(gone: Sentence, deleted: TaskDeleted, waiting: &WaitingFacts) -> TaskDone {
    let TaskDeleted { waits, above } = deleted;
    let said = match &waits {
        Some(shown) => waiting.of_deletion(&SavedItem::from(shown)),
        None => gone.into(),
    };
    let said = said
        .then(family_behind(&above.failures))
        .then(waiting.of_saved(&items(&above.saved), true));
    let stands = stands_with(above.failures.is_empty());
    TaskDone::of(Outcome { said, stands }, waits)
}

/// What a family that came to stand somewhere says: `more`, which has to be read, else
/// `done`.
fn came(there: FamilyThere, more: Message, done: Sentence, waiting: &WaitingFacts) -> TaskDone {
    let saved = items(there.rows.iter().map(|row| &row.task));
    let stands = stands_with(is_nothing(&more));
    let said = match stands {
        Stands::Whole => done.into(),
        _ => more,
    };
    let said = said.then(waiting.of_saved(&saved, saved.len() > 1));
    let first = there.rows.into_iter().next();
    TaskDone::of(Outcome { said, stands }, first.map(|row| row.task))
}

/// That none of the `titles` was created.
fn none_created(titles: &[String]) -> Message {
    match titles.len() {
        0 => Message::default(),
        many => key("dialogs.task.subtasks.draftsNotCreated")
            .with("count", count(many))
            .with("titles", quoted_titles(titles.iter().map(String::as_str)))
            .into(),
    }
}

/// What an editor says that saved nothing, or that much of it that saving again would write
/// it twice.
fn not_edited(err: &Error, new: &[String]) -> TaskDone {
    let Outcome { said, stands } = Outcome::failed(err);
    let said = match stands {
        Stands::Partly => said.then(none_created(new)),
        _ => said,
    };
    TaskDone::of(Outcome { said, stands }, None)
}

/// What an editor says once its save is through. `moved` is what the move of the family to
/// another place says.
fn edited(
    saved: TaskSaved,
    moved: Message,
    done: Message,
    new: &[String],
    waiting: &WaitingFacts,
) -> TaskDone {
    let TaskSaved {
        there,
        own_failure: own,
        others: _,
        followed,
        subtasks,
        subtasks_stopped,
    } = saved;
    let has_stopped = there.stopped.is_some();
    let rows: Vec<Task> = there.rows.into_iter().map(|row| row.task).collect();
    let all = items(rows.iter().chain(&followed.saved).chain(&subtasks));
    let family = family_behind(&followed.failures);
    let task = rows.into_iter().next();
    let is_plain = own.is_none() && !has_stopped && subtasks_stopped.is_none();
    let is_whole = is_plain && is_nothing(&moved) && is_nothing(&family);
    // Said of the task and of others it is how many of them wait, not that "it" does.
    let waits = waiting.of_saved(&all, !is_whole || all.len() > 1);
    let mut to_create = Vec::new();
    let said = if own.is_some() || has_stopped {
        let first = match &own {
            Some(own) => write_failed(&Failure::from(&**own)),
            None => moved,
        };
        first.then(family).then(waits).then(none_created(new))
    } else if let (Some(stopped), Some(task)) = (subtasks_stopped, &task) {
        let (why, left) = subtasks_missing(&task.title, stopped);
        to_create = left;
        moved.then(why).then(family).then(waits)
    } else {
        let first = match is_nothing(&moved) {
            true => done,
            false => moved,
        };
        first.then(family).then(waits)
    };
    TaskDone {
        to_create,
        ..TaskDone::of(
            Outcome {
                said,
                stands: stands_with(is_whole),
            },
            task,
        )
    }
}

/// Why the new subtasks of the task `title` stopped, and which of them are still to be
/// created: not one that stands in part, or may stand.
fn subtasks_missing(title: &str, stopped: SubtasksStopped) -> (Message, Vec<String>) {
    let SubtasksStopped { failure, missing } = stopped;
    let is_partly = failure.leftover.is_some();
    let may_stand = !is_partly && failure.landed() != Landed::Never;
    let failure = Failure::from(&*failure);
    let word = |word: &str| key(format!("dialogs.task.subtasks.{word}")).with("title", title);
    let titles = |of: &[String]| quoted_titles(of.iter().map(String::as_str));
    let gone = usize::from(is_partly || may_stand).min(missing.len());
    let (first, left) = (&missing[..missing.len().min(1)], &missing[gone..]);
    let reason = || write_failure_reason(&failure);
    let said = if left.is_empty() {
        match may_stand {
            true => word("draftMayStand")
                .with("draft", titles(first))
                .with("reason", reason())
                .into(),
            false => write_failed(&failure),
        }
    } else {
        let with_rest = |said: Sentence| {
            said.with("count", count(left.len()))
                .with("titles", titles(left))
        };
        if may_stand {
            with_rest(word("draftMayStandThenRest"))
                .with("draft", titles(first))
                .with("reason", reason())
                .into()
        } else if is_partly {
            // A busy provider has a sentence of its own, any other cause is named.
            match partly_saved_reason(&failure) {
                Some(why) => with_rest(word("draftPartlyWhyThenRest"))
                    .with("draft", titles(first))
                    .with("reason", why),
                None => with_rest(word("draftPartlyThenRest")).with("draft", titles(first)),
            }
            .into()
        } else {
            let said = with_rest(word("draftsFailed")).with("reason", reason());
            or_later(said.into(), &failure)
        }
    };
    (said, left.to_vec())
}

#[cfg(test)]
#[path = "task_actions_tests.rs"]
mod tests;
