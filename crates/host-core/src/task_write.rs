//! One write path for a new task, an edit and a deletion on both hosts (stages 2-1
//! and 7-1 of the pending changes, `DESIGN-write-operations.md` §9.5): the desktop's
//! commands and the phone's `Host` both call [`create_task`], [`update_task`] and
//! [`delete_task`], so neither can forget a step the other takes. The hosts
//! keep only what is theirs: how a command or a JSON call hands the task in
//! and the error out, and what their reminder scheduling does after a write
//! ([`WriteNotice`]).
//!
//! A save on an external list may wait where the provider cannot take it now
//! ([`crate::operations`]), if the surface it comes from can show that
//! (`may_wait`).

use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::operation::{is_own_name, Asked, Item, Next, PendingMark, SavedBy, Turns};
use cal_core::spawn::note_moves;
use cal_core::task_diff::{completes_a_turn, TaskField};
use cal_core::{
    recurrence_needs_extras, Error, ErrorClass, Landed, NewTask, OriginalDeletion, OriginalLeft,
    Task, TaskRecurrence, TaskStatus, TasksFeature, WriteRefusal,
};
use chrono::{DateTime, Utc};
use sync_core::{EventPayload, IdPayload, SyncEvent};

use crate::cache::{CacheStore, SyncScope};
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;
use crate::moves::original_left;
use crate::operations::{
    delete_original_here, key_of_new, Along, Begun, ItemBegun, Meant, Operations, Replaces,
    Stopped, Turn,
};
use crate::registry::{AdapterRegistry, LOCAL_ID};
use crate::write_notice::WriteNotice;

/// What a task write needs from its host.
pub struct TaskWriteHost<'a> {
    pub db: &'a DbHandle,
    pub local: &'a LocalAdapter,
    pub registry: &'a AdapterRegistry,
    pub cache: &'a CacheStore,
    pub event_log: &'a EventLogWriter,
    pub operations: &'a Operations,
    pub notice: &'a dyn WriteNotice,
}

impl TaskWriteHost<'_> {
    /// The account a list belongs to; an unknown list is the local one.
    pub(crate) fn account_of(&self, list_id: &str) -> String {
        self.registry
            .account_for_task_list(list_id)
            .unwrap_or_else(|| LOCAL_ID.to_string())
    }

    /// The adapter of an external account, or the error for a list no live
    /// adapter serves (an account removed while the editor was open), in
    /// words both shells hand on.
    fn external(&self, account: &str, list_id: &str) -> cal_core::Result<Arc<dyn TasksFeature>> {
        self.registry
            .task_adapter(account)
            .ok_or_else(|| crate::registry::task_list_not_routable(list_id))
    }

    /// A local change goes to the other devices through the sync log.
    fn log(&self, event: SyncEvent) {
        self.event_log.append(event);
    }

    fn log_updated(&self, task: &Task) {
        if let Ok(fields) = serde_json::to_value(task) {
            self.log(SyncEvent::TaskUpdated(EventPayload {
                id: task.id.clone(),
                fields,
            }));
        }
    }

    fn log_created(&self, task: &Task) {
        if let Ok(fields) = serde_json::to_value(task) {
            self.log(SyncEvent::TaskCreated(EventPayload {
                id: task.id.clone(),
                fields,
            }));
        }
    }

    /// An external list that was written, or may have been: the next read
    /// shows what the provider holds, and its reminders are read again.
    fn read_again(&self, account: &str, list_id: &str) {
        let _ = self.cache.invalidate(account, SyncScope::Tasks, list_id);
        self.notice.external_list_written(list_id);
    }

    /// Whether a save on `account`, made by `by`, waits, is sent now and may wait
    /// where that fails, or is sent as ever. The phone's own reminder store is at
    /// hand at any time, so nothing waits for it. What has to do with a task no provider
    /// has yet can do nothing but wait.
    fn begin(
        &self,
        account: &str,
        list: &str,
        id: &str,
        next: Next<Task>,
        before: Option<&Task>,
        (may_wait, by): (bool, SavedBy),
    ) -> Begun {
        let operations = self.operations;
        let has_to = is_own_name(id) || matches!(&next, Next::Edit(task) if is_of_a_new(task));
        if has_to || (may_wait && !operations.is_device_account(account)) {
            return operations.begin(account, list, id, next, before, by);
        }
        Begun::Goes(operations.outside(account, list, id, next, before, by))
    }

    /// [`Operations::not_there_yet`] for a task.
    fn not_there_yet(&self, account: &str, list: &str, id: &str) -> Option<Error> {
        self.operations.not_there_yet::<Task>(account, list, id)
    }

    /// The task `id` a task of `list` is saved as a subtask of, by the id it goes by now.
    /// Where it was a new one that is not to come any more, that is what the task was one
    /// of `before`.
    fn parent_now(
        &self,
        list: &str,
        id: Option<String>,
        before: Option<&String>,
    ) -> Option<String> {
        let account = self.account_of(list);
        let now = self.operations.parent_now(&account, list, id?);
        now.or_else(|| before.cloned())
    }

    /// The task `id` is not shown in `list` any more where one that waits takes its place.
    fn still_here(&self, account: &str, list: &str, id: &str) -> cal_core::Result<()> {
        match self.operations.is_moved_away::<Task>(account, list, id) {
            true => Err(moved_away()),
            false => Ok(()),
        }
    }

    /// [`Self::still_here`], once a move of it that is on its way right now is over.
    async fn moves_first(&self, account: &str, list: &str, id: &str) -> cal_core::Result<()> {
        let then = self.operations.done_to(account, id);
        if self.operations.is_being_moved::<Task>(account, list, id) {
            drop(self.operations.turn(account, id).await);
            let done = self.operations.done_to(account, id);
            if done.left_since(&then) {
                return Err(moved_away());
            }
            if done.lost_since(&then) {
                return Err(move_unknown());
            }
        }
        self.still_here(account, list, id)
    }

    /// A save of a task of `list_id` waits: the task shows it from here on, so
    /// its reminders are planned anew.
    fn waits(&self, list_id: &str) {
        self.notice.external_list_written(list_id);
        self.notice.changed();
    }
}

/// A task whose repeat no provider holds (on demand, from the backlog) needs a series
/// id: the spawner dedups on it across the devices that share the list (DESIGN §9.12).
/// Any other repeat of an external list is its provider's to go on with.
fn name_the_series(series_id: &mut Option<String>, repeat: Option<&TaskRecurrence>) {
    if series_id.is_none() && repeat.is_some_and(recurrence_needs_extras) {
        *series_id = Some(uuid::Uuid::new_v4().to_string());
    }
}

/// Whether `task` is a subtask of one that no provider has yet.
fn is_of_a_new(task: &Task) -> bool {
    task.parent_id.as_deref().is_some_and(is_own_name)
}

/// Why a subtask of such a one cannot go out.
fn parent_to_come() -> Error {
    let (class, why) = (ErrorClass::Conflict, WriteRefusal::EarlierChangeWaits);
    Error::refused(class, why, "its parent is not created yet")
}

/// Create a task in the list `list_id`.
///
/// On an external list its provider keeps it, and the list is read again rather than
/// the created row planted: that may carry another id than the reads give the task
/// (CalDAV's bare uid against `{href}|{uid}`), and would then stay beside it. The same
/// after a failure, as the task may stand without one of its steps (decision 273).
///
/// With `may_wait` it is kept and created later where the provider cannot take it now.
/// The task returned then has a name of Aperio's own and says that it waits (`pending`). A
/// subtask of such a one waits for that in any case. One that is turned away stays in the
/// list and says that, where nobody who asked could be told ([`SavedBy::is_told`]), and a
/// request that asked for it before gets no second one ([`Asked::request`]).
pub async fn create_task(
    host: &TaskWriteHost<'_>,
    list_id: &str,
    mut new: NewTask,
    may_wait: bool,
    Asked { by, request }: Asked,
) -> cal_core::Result<Task> {
    let account = host.account_of(list_id);
    let operations = host.operations;
    if request.is_some() {
        let task = operations.new_task(&account, list_id, new.clone(), request.as_deref());
        if operations.was_asked_for(&task.id) {
            return Ok(task);
        }
    }
    if account == LOCAL_ID {
        // The store names the series itself.
        let created = host.local.create_task_sync(list_id, new)?;
        operations.answered(request.as_deref(), (LOCAL_ID, list_id), &created.id);
        host.log_created(&created);
        host.notice.changed();
        return Ok(created);
    }
    name_the_series(&mut new.series_id, new.recurrence.as_ref());
    let ext = host.external(&account, list_id)?;
    new.parent_id = host.parent_now(list_id, new.parent_id.take(), None);
    let has_to = new.parent_id.as_deref().is_some_and(is_own_name);
    let mut sent = None;
    if has_to || (may_wait && !operations.is_device_account(&account)) {
        let task = operations.new_task(&account, list_id, new.clone(), request.as_deref());
        // It is looked for by this where the answer got lost.
        new.key = key_of_new(&task.id);
        let meant = Meant { by, tells: false };
        match operations.begin_new(&account, list_id, task, Along::default(), meant)? {
            ItemBegun::Waits((shown, _)) => {
                host.waits(list_id);
                return Ok(*shown);
            }
            // It would name a task that nobody but Aperio knows.
            ItemBegun::Goes { sent, .. } if has_to && !sent.is_kept() => {
                return Err(parent_to_come());
            }
            ItemBegun::Goes { sent: goes, .. } => sent = Some(goes),
        }
    }
    let mut created = ext.create_task(list_id, new).await;
    match (&mut created, &sent) {
        (Ok(created), Some(sent)) => {
            operations.new_saved(sent, created);
            created.was = sent.own_name();
        }
        (Err(err), Some(sent)) => {
            if let Some(shown) = operations.item_failed::<Task>(sent, err) {
                host.waits(list_id);
                return Ok(shown);
            }
        }
        (_, None) => {}
    }
    host.read_again(&account, list_id);
    host.notice.changed();
    created
}

/// An edited task to save.
pub struct TaskSave {
    pub task: Task,
    /// The task as the surface showed it when the edit began. What differs from
    /// it is what the save changes itself; all else goes out as the store has it by
    /// then. Where its list is another, the save is a move from there.
    pub before: Task,
    /// Whether the surface can show a save that waits.
    pub may_wait: bool,
    /// Who makes it. One that nobody is told of ([`SavedBy::is_told`]) stays in the
    /// list as failed where it is turned away.
    pub by: SavedBy,
}

/// Save an edited task.
///
/// - A task that gains a repeat the provider cannot hold (on demand, from the
///   backlog) gets a series id first (DESIGN §9.12): the spawner dedups on it.
///   The local store writes it as given.
/// - Within the local store, an edit and a move are one `UPDATE`; a completed
///   recurring task spawns its next turn, and both go to the sync log.
/// - A move that involves an external list creates the copy first and then
///   deletes the original (`move_across`). One that is still there is named on the row
///   (`original_left_in`).
/// - An edit on an external list goes to the provider, then Aperio's own
///   recurrence step, then the cache (`update_external`). Where it may wait it
///   is kept and sent later where the provider cannot take it now; the task
///   returned then says so (`pending`). So does a move whose copy a provider cannot take
///   now. One of a task no provider has yet is created in the other list instead
///   (`create_elsewhere`).
pub async fn update_task(host: &TaskWriteHost<'_>, save: TaskSave) -> cal_core::Result<Task> {
    let (mut saved, original) = save_and_leave(host, save).await?;
    if let Some(original) = original {
        saved.original_left_in = original.delete(host).await;
    }
    Ok(saved)
}

/// [`update_task`], but for the original of a move, which the caller deletes or keeps.
pub(crate) async fn save_and_leave(
    host: &TaskWriteHost<'_>,
    save: TaskSave,
) -> cal_core::Result<(Task, Option<Original>)> {
    // The surface goes on with the row it showed.
    let was = save.task.was.clone();
    let (saved, original) = save_task(host, save).await?;
    let saved = Task {
        was: saved.was.or(was),
        ..saved
    };
    Ok((saved, original))
}

async fn save_task(
    host: &TaskWriteHost<'_>,
    save: TaskSave,
) -> cal_core::Result<(Task, Option<Original>)> {
    let TaskSave {
        mut task,
        mut before,
        may_wait,
        by,
    } = save;
    // What the host said about the row, not a part of the task.
    for task in [&mut task, &mut before] {
        task.pending = None;
        task.was = None;
    }
    name_the_series(&mut task.series_id, task.recurrence.as_ref());
    let target = host.account_of(&task.list_id);
    let previous = Some(before.list_id.clone()).filter(|previous| *previous != task.list_id);
    let list = previous.clone().unwrap_or_else(|| task.list_id.clone());
    let source = host.account_of(&list);
    // They may have been new when the surface read them, and stand since.
    task.id = host.operations.named_now::<Task>(&source, &list, &task.id);
    before.id.clone_from(&task.id);
    note_moves(&mut task, &before);
    host.moves_first(&source, &list, &task.id).await?;
    before.parent_id = host.parent_now(&list, before.parent_id.take(), None);
    let was = before.parent_id.as_ref().filter(|_| previous.is_none());
    task.parent_id = host.parent_now(&task.list_id, task.parent_id.take(), was);
    if let Some(previous) = previous {
        if is_own_name(&task.id) {
            // Nobody sends it meanwhile. It may have arrived until then.
            let turn = host.operations.turn(&source, &task.id).await;
            let now = host
                .operations
                .named_now::<Task>(&source, &previous, &task.id);
            if is_own_name(&now) {
                let (from, moved) = ((&*source, &*previous), (task, before));
                let moved = create_elsewhere(host, moved, from, &target, by).await?;
                return Ok((moved, None));
            }
            drop(turn);
            (task.id, before.id) = (now.clone(), now);
        }
        if source != LOCAL_ID || target != LOCAL_ID {
            let places = (&*source, &*target);
            let how = (may_wait, by);
            let moved = move_across(host, task, &before, previous, places, how).await?;
            return completed_there(host, moved, how).await;
        }
    }
    let saved = if target == LOCAL_ID {
        // Where it is just being moved to a provider, the save would go with the
        // original.
        let _turn = host.operations.turn(LOCAL_ID, &task.id).await;
        host.still_here(LOCAL_ID, &list, &task.id)?;
        update_local(host, task)?
    } else {
        update_external(host, task, &before, &target, (may_wait, by)).await?
    };
    Ok((saved, None))
}

/// Its copy may still be on its way there.
fn moved_away() -> Error {
    Error::NotFound("the task was moved to another list".into())
}

/// It may stand in both lists.
fn move_unknown() -> Error {
    Error::Conflict("what became of the move before this one is unknown".into())
}

/// Delete the task `id` of `list`. With `may_wait` a deletion on an external list is kept and
/// sent later where the provider cannot take it now: `Some`, the task as it is shown until
/// then (F1).
pub async fn delete_task(
    host: &TaskWriteHost<'_>,
    id: String,
    list: String,
    may_wait: bool,
) -> cal_core::Result<Option<Task>> {
    let account = host.account_of(&list);
    let id = host.operations.named_now::<Task>(&account, &list, &id);
    host.moves_first(&account, &list, &id).await?;
    let then = host.operations.done_to(&account, &id);
    if account == LOCAL_ID {
        let _turn = host.operations.turn(LOCAL_ID, &id).await;
        host.still_here(LOCAL_ID, &list, &id)?;
        host.local.delete_task_sync(&id)?;
        host.log(SyncEvent::TaskDeleted(IdPayload { id }));
        host.notice.changed();
        return Ok(None);
    }
    let ext = host.external(&account, &list)?;
    let how = (may_wait, SavedBy::You);
    let sent = match host.begin(&account, &list, &id, Next::Delete, None, how) {
        Begun::Waits(shown) => {
            host.waits(&list);
            return Ok(Some(*shown));
        }
        Begun::Over => {
            host.waits(&list);
            return Ok(None);
        }
        Begun::Named(id) => return Box::pin(delete_task(host, id, list, may_wait)).await,
        Begun::Goes(sent) => sent,
    };
    match host.not_there_yet(&account, &list, &id) {
        // Gone already is what you wanted.
        Some(Error::NotFound(_)) => return Ok(None),
        Some(err) => return Err(err),
        None => {}
    }
    let _turn = host.operations.turn(&account, &id).await;
    if let Some(shown) = host.operations.kept_after_all(&sent) {
        host.waits(&list);
        return Ok(Some(shown));
    }
    let done = host.operations.done_to(&account, &id);
    let left = done.left_since(&then) || host.still_here(&account, &list, &id).is_err();
    let answer = match left {
        true => Err(moved_away()),
        false => ext.delete_task(&id).await,
    };
    match answer {
        // Aperio itself took it to another list. There it stands, and nobody asked
        // for its end.
        Err(Error::NotFound(_)) if left || done.moved_elsewhere() => {
            host.operations.failed(sent, &moved_away());
            host.read_again(&account, &list);
            host.notice.changed();
            Err(moved_away())
        }
        // What is gone already is what you wanted.
        Ok(()) | Err(Error::NotFound(_)) => {
            host.operations.saved(&account, &list, &id, None, sent);
            host.notice.external_list_written(&list);
            host.notice.changed();
            Ok(None)
        }
        Err(err) => {
            if let Some(shown) = host.operations.failed(sent, &err) {
                host.waits(&list);
                return Ok(Some(shown));
            }
            // A delete whose answer was lost may have landed (decision 277):
            // the next read asks the provider what it holds.
            host.read_again(&account, &list);
            host.notice.changed();
            Err(err)
        }
    }
}

/// An edit in the local store, a move between two local lists included: one
/// `UPDATE`. Completing a recurring task spawns its next turn, which the sync
/// log carries after the completion, so the other devices see "done, then the
/// next one" in that order — on a move as on an edit.
fn update_local(host: &TaskWriteHost<'_>, task: Task) -> cal_core::Result<Task> {
    let (updated, spawned) = host.local.update_task_with_spawn(task)?;
    host.log_updated(&updated);
    if let Some(next) = spawned {
        host.log_created(&next);
    }
    host.notice.changed();
    Ok(updated)
}

/// `task`, which no provider has yet and that waits in `from` (account and list), is to
/// be created in its own list of the account `target` instead. Refused where it may be on
/// its way already: it would stand in both. The caller holds its turn.
async fn create_elsewhere(
    host: &TaskWriteHost<'_>,
    (task, before): (Task, Task),
    (source, previous): (&str, &str),
    target: &str,
    by: SavedBy,
) -> cal_core::Result<Task> {
    let operations = host.operations;
    let not_alone = || {
        let gone = || Error::NotFound("the task to move is gone".into());
        let why = host.not_there_yet(source, previous, &task.id);
        why.unwrap_or_else(gone)
    };
    let list = task.list_id.clone();
    if target != LOCAL_ID && !operations.is_device_account(target) {
        host.external(target, &list)?;
        let moved = operations.moved_here((source, previous), target, (&task, &before), by);
        let moved = moved.map_err(|err| Error::internal(err.to_string()))?;
        let moved = moved.ok_or_else(not_alone)?;
        host.waits(previous);
        host.waits(&list);
        return Ok(moved);
    }
    // Nothing waits for these: it stands there at once.
    let alone = operations.here_alone((source, previous), &task, &before);
    let (open, whole) = alone.ok_or_else(not_alone)?;
    let new = crate::moves::moved_task(&open);
    let created = Box::pin(create_task(host, &list, new, false, by.into())).await?;
    let to = (target, list.as_str(), created.id.as_str());
    operations.went_elsewhere::<Task>((source, previous, &task.id), to);
    host.waits(previous);
    if open.status == whole.status {
        return Ok(created);
    }
    // Completed once it stands, it goes on to its next turn.
    let done = TaskSave {
        task: Task {
            status: whole.status,
            completed_at: whole.completed_at,
            ..created.clone()
        },
        before: created,
        may_wait: false,
        by,
    };
    Box::pin(update_task(host, done)).await
}

/// What became of a move ([`move_across`]).
struct Moved {
    task: Task,
    /// What is still to be deleted.
    original: Option<Original>,
    /// The status and the time of the turn completed with the move, where that is still to be
    /// completed there: created completed, it would never come to its next one.
    done: Option<(TaskStatus, Option<DateTime<Utc>>)>,
}

/// `moved`, with the turn completed that was completed with the move.
async fn completed_there(
    host: &TaskWriteHost<'_>,
    moved: Moved,
    (may_wait, by): (bool, SavedBy),
) -> cal_core::Result<(Task, Option<Original>)> {
    let Moved {
        task,
        original,
        done,
    } = moved;
    let Some((status, completed_at)) = done else {
        return Ok((task, original));
    };
    let save = TaskSave {
        task: Task {
            status,
            completed_at,
            ..task.clone()
        },
        before: task,
        may_wait,
        by,
    };
    // The original stays where that fails: it stands in both rather than in none.
    let done = Box::pin(update_task(host, save)).await;
    let done = done.map_err(|err| err.after_others_landed("move"))?;
    Ok((done, original))
}

/// A move with at least one external side, across providers too. The copy is
/// created on the target FIRST, so a move that fails halfway leaves two rather
/// than none; the people the editor picked and the target section ride along,
/// and a copy that stands without some of its parts still finishes the move
/// (`left_out`, see [`crate::moves::moved_task`]). The original is the caller's
/// to delete ([`Original::delete`]).
///
/// What waits for the original goes with it: the copy is made from the task as it
/// is shown, once no other change of the original is on its way. Where the
/// original is gone by then, nothing is copied, nor where a move before this one
/// may have copied it.
///
/// With `may_wait` a copy the target cannot take now is kept and created later, and the
/// original is not shown until then: Aperio deletes that once the copy stands, so nothing is
/// left to the caller. What waits for the original goes out before it. Nothing waits for a
/// reminder list of the phone, on either side.
///
/// Where a turn is completed with the move, the copy is created open ([`completed_there`]). So
/// it is where one was completed before and the check-off still waits: that is left to the copy
/// (`replaced::without_moved_turns`).
async fn move_across(
    host: &TaskWriteHost<'_>,
    mut task: Task,
    before: &Task,
    previous: String,
    (source, target): (&str, &str),
    (may_wait, by): (bool, SavedBy),
) -> cal_core::Result<Moved> {
    let operations = host.operations;
    let at_once = |account: &str| account == LOCAL_ID || operations.is_device_account(account);
    let waits = may_wait && !at_once(target) && !operations.is_device_account(source);
    let parent = task.parent_id.as_deref().filter(|_| !waits);
    let parent = parent.and_then(|id| host.not_there_yet(target, &task.list_id, id));
    if let Some(err) = parent {
        return Err(err);
    }
    let waiting = |task, done| Moved {
        task,
        original: None,
        done,
    };
    let mut taken = None;
    let then = operations.done_to(source, &task.id);
    let known = source == LOCAL_ID && host.local.get_task_by_id(&task.id)?.is_some();
    let moving = (source != LOCAL_ID).then(|| operations.moving(source, &previous, &task, before));
    let turn = operations.turn(source, &task.id).await;
    if source == LOCAL_ID {
        let done = operations.done_to(source, &task.id);
        let had = known || done.moved_elsewhere();
        if had && host.local.get_task_by_id(&task.id)?.is_none() {
            return Err(Error::NotFound("the task to move is gone".into()));
        }
        if done.lost_since(&then) {
            return Err(move_unknown());
        }
    }
    if let Err(err) = host.still_here(source, &previous, &task.id) {
        if let Some(sent) = moving {
            operations.failed(sent, &err);
        }
        return Err(err);
    }
    if let Some(mut sent) = moving {
        task = match operations.brought_up(task, &mut sent) {
            Ok(task) => task,
            Err(Stopped::Done(shown)) => return Ok(waiting(*shown, None)),
            Err(Stopped::Fails(err)) => return Err(err),
        };
        taken = Some(sent);
    }
    let seen = operations.original((source, &previous), &task.id);
    let seen = seen.unwrap_or_else(|| before.clone());
    let done = completes_a_turn(&task, &seen).then_some((task.status, task.completed_at));
    if done.is_some() {
        task = Task::with(&task, &seen, &[TaskField::Status]);
    }
    let mut payload = crate::moves::moved_task(&task);
    let created = if target == LOCAL_ID {
        let created = host.local.create_task_sync(&task.list_id, payload)?;
        // Each local side logs its own change; an external provider syncs itself.
        host.log_created(&created);
        created
    } else {
        let ext = host.external(target, &task.list_id)?;
        let mut sent = None;
        if waits {
            let copy = operations.new_task(target, &task.list_id, payload.clone(), None);
            payload.key = key_of_new(&copy.id);
            let along = Along {
                replaces: Some(Replaces {
                    account: source,
                    list: &previous,
                    item: &seen,
                    apart: &[],
                    yours: &[],
                    unread: false,
                }),
                ..Along::default()
            };
            let meant = Meant { by, tells: false };
            sent = match operations.begin_new(target, &task.list_id, copy, along, meant)? {
                ItemBegun::Waits((shown, _)) => {
                    host.waits(&task.list_id);
                    return Ok(waiting(*shown, done));
                }
                // It would name a task that nobody but Aperio knows.
                ItemBegun::Goes { sent, .. } if is_of_a_new(&task) && !sent.is_kept() => {
                    return Err(parent_to_come());
                }
                ItemBegun::Goes { sent, .. } => Some(sent),
            };
        }
        let mut created = ext.create_task(&task.list_id, payload).await;
        match (&mut created, &sent) {
            (Ok(created), Some(sent)) => {
                operations.copy_saved(sent, created);
                created.was = sent.own_name();
            }
            (Err(err), Some(sent)) => {
                if let Some(shown) = operations.item_failed::<Task>(sent, err) {
                    host.waits(&task.list_id);
                    host.waits(&previous);
                    return Ok(waiting(shown, done));
                }
            }
            (_, None) => {}
        }
        if let Err(err) = &created {
            if let Some(taken) = taken.take() {
                operations.failed(taken, err);
            } else if err.landed() != Landed::Never {
                operations.did(source, &task.id, Turns::lost);
            }
        }
        // It got a created row: read it again rather than plant one, as a created
        // row's id may not be the id a later read gives it (CalDAV's bare uid against
        // `{href}|{uid}`), and a planted row would stay as a duplicate. After an error
        // too: the copy may stand without one of its steps (decision 273).
        host.read_again(target, &task.list_id);
        if created.is_err() {
            host.notice.changed();
        }
        created?
    };
    if source != LOCAL_ID {
        operations.item_left::<Task>(source, &previous, &task.id);
    }
    let original = Original {
        account: source.to_owned(),
        list: previous,
        id: task.id,
        seen,
        _turn: turn,
    };
    Ok(Moved {
        task: created,
        original: Some(original),
        done,
    })
}

/// What a task was moved from that stands in another list by now. Nothing else is sent
/// for it until it is deleted, or left where it is.
///
/// The move stands whatever becomes of it, and never fails for it: an error would invite
/// moving again, and a second copy. Nor does a move that waits for its turn make one.
#[must_use]
pub(crate) struct Original {
    account: String,
    list: String,
    id: String,
    /// How it was when it was copied.
    seen: Task,
    _turn: Turn,
}

impl Original {
    /// Delete it, now or as soon as its provider can. `Some` where it is still there.
    ///
    /// The request names no version, as an original kept for a change made meanwhile would
    /// stand beside the task. Sent only later, it does: you may have changed the original by
    /// then because you want it.
    pub(crate) async fn delete(self, host: &TaskWriteHost<'_>) -> Option<OriginalLeft> {
        let it = Replaces {
            account: &self.account,
            list: &self.list,
            item: &self.seen,
            apart: &[],
            yours: &[],
            unread: false,
        };
        let left = if host.operations.goes_with_one_below(&it) {
            Some(self.left(OriginalDeletion::Waits))
        } else {
            match self.account.as_str() {
                LOCAL_ID => self.delete_here(host),
                _ => self.delete_there(host).await,
            }
        };
        let became = match &left {
            Some(_) => Turns::lost,
            None => Turns::moved_away,
        };
        host.operations.did(&self.account, &self.id, became);
        host.notice.changed();
        left
    }

    /// Leave it where it is, for a subtask below it that did not go along.
    pub(crate) fn keep(self, host: &TaskWriteHost<'_>) -> OriginalLeft {
        host.operations.did(&self.account, &self.id, Turns::lost);
        host.notice.changed();
        self.left(OriginalDeletion::Kept)
    }

    fn delete_here(&self, host: &TaskWriteHost<'_>) -> Option<OriginalLeft> {
        match delete_original_here(host.local, host.event_log, &self.id) {
            Ok(()) | Err(Error::NotFound(_)) => None,
            Err(err) => Some(self.still_there(&err)),
        }
    }

    async fn delete_there(&self, host: &TaskWriteHost<'_>) -> Option<OriginalLeft> {
        let Self {
            account, list, id, ..
        } = self;
        let operations = host.operations;
        let Some(ext) = host.registry.task_adapter(account) else {
            // Its account went while the editor was open: nothing is left to clean up.
            host.read_again(account, list);
            return None;
        };
        let begun = if operations.is_device_account(account) {
            // Nothing waits for that.
            Ok(ItemBegun::Goes {
                sent: operations.item_outside::<Task>(account, list, id, false),
                edit: None,
            })
        } else {
            let how = Meant {
                by: SavedBy::Aperio,
                tells: false,
            };
            operations.begin_item::<Task>(account, list, id, Next::Delete, None, how)
        };
        let sent = match begun {
            Ok(ItemBegun::Goes { sent, .. }) => sent,
            Ok(ItemBegun::Waits(_)) => {
                host.notice.external_list_written(list);
                return Some(self.left(OriginalDeletion::Waits));
            }
            Err(err) => return Some(self.still_there(&err)),
        };
        let err = match ext.delete_task(id).await {
            // Somebody else may have deleted it meanwhile.
            Ok(()) | Err(Error::NotFound(_)) => {
                operations.item_saved::<Task>(&sent, None);
                host.notice.external_list_written(list);
                return None;
            }
            Err(err) => err,
        };
        if let Some(shown) = operations.item_failed::<Task>(&sent, &err) {
            host.notice.external_list_written(list);
            return Some(self.left(match shown.pending {
                Some(PendingMark::NotSaved) => OriginalDeletion::Refused,
                _ => OriginalDeletion::Waits,
            }));
        }
        // It may be gone all the same: the next read asks the provider what it holds.
        host.read_again(account, list);
        Some(self.still_there(&err))
    }

    fn left(&self, deletion: OriginalDeletion) -> OriginalLeft {
        OriginalLeft {
            container: self.list.clone(),
            deletion,
        }
    }

    fn still_there(&self, err: &Error) -> OriginalLeft {
        // No task or list ids: the log a user sends names none (user help, "Protokoll").
        tracing::warn!(%err, "a moved task's original could not be deleted; it may still stand");
        original_left(&self.list, err)
    }
}

/// An edit on an external list. Where it completes a turn of a repeating task,
/// what that leaves to create (DESIGN §9.12) is kept as the save arrives and
/// created right after it: the next turn of a rule the provider cannot hold, or a
/// record of a turn the provider only advances ([`crate::operations`]). After a
/// failed save too, where the completion went out with the fields (decision 277);
/// one that waits leaves it to create once it arrived (F11). Never for the phone's
/// own reminder store, which recurs by itself.
///
/// While it is on its way no other change of the same task is sent, by another
/// save or by what waits. A check-off whose turn is over by then is not sent at
/// all: a provider without version tags would complete the next turn too.
async fn update_external(
    host: &TaskWriteHost<'_>,
    mut task: Task,
    before: &Task,
    account: &str,
    how: (bool, SavedBy),
) -> cal_core::Result<Task> {
    let ext = host.external(account, &task.list_id)?;
    let next = Next::Edit(Box::new(task.clone()));
    let list = &task.list_id;
    let begun = host.begin(account, list, &task.id, next, Some(before), how);
    let mut sent = match begun {
        Begun::Waits(shown) => {
            host.waits(&task.list_id);
            return Ok(*shown);
        }
        Begun::Goes(sent) => sent,
        // Only a deletion ends one.
        Begun::Over => return Ok(task),
        Begun::Named(id) => {
            let before = Task {
                id: id.clone(),
                ..before.clone()
            };
            let task = Task { id, ..task };
            return Box::pin(update_external(host, task, &before, account, how)).await;
        }
    };
    // Its new parent may stand since.
    let was = before.parent_id.as_ref();
    task.parent_id = host.parent_now(list, task.parent_id.take(), was);
    let mut named = std::iter::once(&task.id).chain(&task.parent_id);
    if let Some(err) = named.find_map(|id| host.not_there_yet(account, list, id)) {
        return Err(err);
    }
    let _turn = host.operations.turn(account, &task.id).await;
    if let Err(err) = host.still_here(account, list, &task.id) {
        host.operations.failed(sent, &err);
        return Err(err);
    }
    let task = match host.operations.brought_up(task, &mut sent) {
        Ok(task) => task,
        Err(Stopped::Done(shown)) => {
            if shown.pending.is_some() {
                host.waits(&shown.list_id);
            }
            return Ok(*shown);
        }
        Err(Stopped::Fails(err)) => return Err(err),
    };
    let (list, id) = (task.list_id.clone(), task.id.clone());
    match ext.update_task(task).await {
        Ok(updated) => {
            // The cache shows the edit at once (a check-off used to stay
            // open until the next refresh) and is marked stale, so a refresh
            // brings what else the provider changed.
            let operations = host.operations;
            if let Some(next) = operations.saved(account, &list, &id, Some(&updated), sent) {
                operations.create(&*ext, next).await;
            }
            host.notice.external_list_written(&list);
            host.notice.changed();
            Ok(updated)
        }
        Err(err) => {
            let next = host.operations.completed_all_the_same(&sent, &err);
            if let Some(shown) = host.operations.failed(sent, &err) {
                host.waits(&list);
                return Ok(shown);
            }
            if let Some(next) = next {
                host.operations.create(&*ext, next).await;
            }
            // A save that failed may have landed in part (decision 273).
            host.read_again(account, &list);
            host.notice.changed();
            Err(err)
        }
    }
}

#[cfg(test)]
#[path = "task_write_tests.rs"]
mod tests;
