//! One write path for a task edit and a task deletion on both hosts (stage 2-1
//! of the pending changes, `DESIGN-write-operations.md` §9.5): the desktop's
//! commands and the phone's `Host` both call [`update_task`] and
//! [`delete_task`], so neither can forget a step the other takes. The hosts
//! keep only what is theirs: how a command or a JSON call hands the task in
//! and the error out, and what their reminder scheduling does after a write
//! ([`TaskWriteNotice`]).
//!
//! A save on an external list may wait where the provider cannot take it now
//! ([`crate::operations`]), if the surface it comes from can show that
//! (`may_wait`).

use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::operation::{Next, Turns};
use cal_core::{recurrence_needs_extras, Error, Landed, Task, TasksFeature};
use sync_core::{EventPayload, IdPayload, SyncEvent};

use crate::accounts::AccountsRepo;
use crate::cache::{CacheStore, SyncScope};
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;
use crate::operations::{Begun, Operations, Stopped};
use crate::registry::{AdapterRegistry, LOCAL_ID};

/// What a host does after a task write besides the store, the sync log and
/// the cache. The desktop's reminder scheduler reads a written external list
/// again and scans at once; the phone's JavaScript schedules its own pass
/// after every write, so its notice does nothing.
pub trait TaskWriteNotice: Send + Sync {
    /// An external task list was written, or may have been: its reminders
    /// are read again at the next scan, not when their cache runs out.
    fn external_list_written(&self, list_id: &str);
    /// The write reached the local store or the provider and is over,
    /// succeeded or not: the next reminder scan runs now. A write the local
    /// store refused, or one to a list no adapter serves, returns without it,
    /// as the desktop always did.
    fn changed(&self);
}

/// The notice of a host whose own scheduling follows every write by itself.
pub struct NoNotice;

impl TaskWriteNotice for NoNotice {
    fn external_list_written(&self, _list_id: &str) {}
    fn changed(&self) {}
}

/// What a task write needs from its host.
pub struct TaskWriteHost<'a> {
    pub local: &'a LocalAdapter,
    pub registry: &'a AdapterRegistry,
    pub cache: &'a CacheStore,
    pub event_log: &'a EventLogWriter,
    pub db: &'a DbHandle,
    pub operations: &'a Operations,
    pub notice: &'a dyn TaskWriteNotice,
}

impl TaskWriteHost<'_> {
    /// The account a list belongs to; an unknown list is the local one.
    fn account_of(&self, list_id: &str) -> String {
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

    /// Whether an account is the phone's own reminder store (iOS EventKit,
    /// Android): the OS spawns a recurring reminder's next turn and keeps its
    /// history itself, so Aperio's own recurrence step would write a second
    /// one. An account list that cannot be read counts as not: the step then
    /// runs, as it does for every other account.
    fn is_device_account(&self, account: &str) -> bool {
        matches!(
            AccountsRepo::new(&self.db.shared()).get(account),
            Ok(Some(a)) if a.adapter_kind == crate::builtin_adapters::device_calendar_kind()
        )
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

    /// Whether a save on `account` waits, is sent now and may wait where that
    /// fails, or is sent as ever. The phone's own reminder store is at hand at
    /// any time, so nothing waits for it.
    fn begin(
        &self,
        account: &str,
        list: &str,
        id: &str,
        next: Next,
        before: Option<&Task>,
        may_wait: bool,
    ) -> Begun {
        if may_wait && !self.is_device_account(account) {
            return self.operations.begin(account, list, id, next, before);
        }
        Begun::Goes(self.operations.outside(account, list, id, next, before))
    }

    /// A save of a task of `list_id` waits: the task shows it from here on, so
    /// its reminders are planned anew.
    fn waits(&self, list_id: &str) {
        self.notice.external_list_written(list_id);
        self.notice.changed();
    }
}

/// An edited task to save.
pub struct TaskSave {
    pub task: Task,
    /// The task as the surface showed it when the edit began. What differs from
    /// it is what the save changes itself; all else goes out as the store has it by
    /// then. `None` where the surface does not say: the task counts as shown the
    /// way the store has it when it is saved.
    pub before: Option<Task>,
    /// The list the editor loaded it from: where it differs from the task's list,
    /// the save is a move to that list (the list picker doubles as "move to
    /// another list").
    pub previous_list_id: Option<String>,
    /// Whether the surface can show a save that waits.
    pub may_wait: bool,
}

/// Save an edited task.
///
/// - A task that gains a repeat the provider cannot hold (on demand, from the
///   backlog) gets a series id first (DESIGN §9.12): the spawner dedups on it.
///   The local store writes it as given.
/// - Within the local store, an edit and a move are one `UPDATE`; a completed
///   recurring task spawns its next turn, and both go to the sync log.
/// - A move that involves an external list creates the copy first and then
///   deletes the original (`move_across`).
/// - An edit on an external list goes to the provider, then Aperio's own
///   recurrence step, then the cache (`update_external`). Where it may wait it
///   is kept and sent later where the provider cannot take it now; the task
///   returned then says so (`pending`). A move never waits.
pub async fn update_task(host: &TaskWriteHost<'_>, save: TaskSave) -> cal_core::Result<Task> {
    let TaskSave {
        mut task,
        before,
        previous_list_id,
        may_wait,
    } = save;
    let before = before.as_ref();
    // What the host said about the row, not a part of the task.
    task.pending = None;
    if task.series_id.is_none()
        && task
            .recurrence
            .as_ref()
            .is_some_and(recurrence_needs_extras)
    {
        task.series_id = Some(uuid::Uuid::new_v4().to_string());
    }
    let target = host.account_of(&task.list_id);
    if let Some(previous) = previous_list_id.filter(|previous| *previous != task.list_id) {
        let source = host.account_of(&previous);
        if source != LOCAL_ID || target != LOCAL_ID {
            return move_across(host, task, before, previous, &source, &target).await;
        }
    }
    if target == LOCAL_ID {
        // Where it is just being moved to a provider, the save would go with the
        // original.
        let _turn = host.operations.turn(LOCAL_ID, &task.id).await;
        update_local(host, task)
    } else {
        update_external(host, task, before, &target, may_wait).await
    }
}

/// Delete the task `id` of the list `list_id`. Without a list it is looked for
/// in the local store. With `may_wait` a deletion on an external list is kept
/// and sent later where the provider cannot take it now: `Some`, the task as it
/// is shown until then (F1).
pub async fn delete_task(
    host: &TaskWriteHost<'_>,
    id: String,
    list_id: Option<String>,
    may_wait: bool,
) -> cal_core::Result<Option<Task>> {
    let list = list_id.unwrap_or_default();
    let account = host.account_of(&list);
    let then = host.operations.done_to(&account, &id);
    if account == LOCAL_ID {
        let _turn = host.operations.turn(LOCAL_ID, &id).await;
        host.local.delete_task_sync(&id)?;
        host.log(SyncEvent::TaskDeleted(IdPayload { id }));
        host.notice.changed();
        return Ok(None);
    }
    let ext = host.external(&account, &list)?;
    let sent = match host.begin(&account, &list, &id, Next::Delete, None, may_wait) {
        Begun::Waits(shown) => {
            host.waits(&list);
            return Ok(Some(*shown));
        }
        Begun::Goes(sent) => sent,
    };
    let _turn = host.operations.turn(&account, &id).await;
    let done = host.operations.done_to(&account, &id);
    let moved = || Error::NotFound("the task was moved to another list".into());
    let answer = match done.left_since(&then) {
        true => Err(moved()),
        false => ext.delete_task(&id).await,
    };
    match answer {
        // Aperio itself took it to another list. There it stands, and nobody asked
        // for its end.
        Err(Error::NotFound(_)) if done.moved_elsewhere() => {
            host.operations.failed(sent, &moved());
            host.read_again(&account, &list);
            host.notice.changed();
            Err(moved())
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

/// A move with at least one external side, across providers too. The copy is
/// created on the target FIRST, so a move that fails halfway leaves two rather
/// than none; the people the editor picked and the target section ride along,
/// and a copy that stands without some of its parts still finishes the move
/// (`left_out`, see [`crate::moves::moved_task`]). The original's delete is
/// best effort: the move stands either way, and an error would invite moving
/// again. A busy provider that kept the original is said on the returned row
/// (`original_left_in`, decision 277), never in the sync log.
///
/// What waits for the original goes with it: the copy is made from the task as it
/// is shown, once no other change of the original is on its way. Where the
/// original is gone by then, nothing is copied, nor where a move before this one
/// may have copied it.
async fn move_across(
    host: &TaskWriteHost<'_>,
    mut task: Task,
    before: Option<&Task>,
    previous: String,
    source: &str,
    target: &str,
) -> cal_core::Result<Task> {
    let mut taken = None;
    let then = host.operations.done_to(source, &task.id);
    let known = source == LOCAL_ID && host.local.get_task_by_id(&task.id)?.is_some();
    let moving =
        (source != LOCAL_ID).then(|| host.operations.moving(source, &previous, &task, before));
    let _turn = host.operations.turn(source, &task.id).await;
    if source == LOCAL_ID {
        let done = host.operations.done_to(source, &task.id);
        let had = known || done.moved_elsewhere();
        if had && host.local.get_task_by_id(&task.id)?.is_none() {
            return Err(Error::NotFound("the task to move is gone".into()));
        }
        if done.lost_since(&then) {
            let lost = "what became of the move before this one is unknown";
            return Err(Error::Conflict(lost.into()));
        }
    }
    if let Some(mut sent) = moving {
        task = match host.operations.brought_up(task, &mut sent) {
            Ok(task) => task,
            Err(Stopped::Done(shown)) => return Ok(*shown),
            Err(Stopped::Fails(err)) => return Err(err),
        };
        taken = Some(sent);
    }
    let payload = crate::moves::moved_task(&task);
    let mut created = if target == LOCAL_ID {
        host.local.create_task_sync(&task.list_id, payload)?
    } else {
        let ext = host.external(target, &task.list_id)?;
        let created = ext.create_task(&task.list_id, payload).await;
        if let Err(err) = &created {
            if let Some(taken) = taken.take() {
                host.operations.failed(taken, err);
            } else if err.landed() != Landed::Never {
                host.operations.did(source, &task.id, Turns::lost);
            }
            // The copy may stand without one of its steps (decision 273).
            host.read_again(target, &task.list_id);
            host.notice.changed();
        }
        created?
    };

    // The subtasks a local task leaves behind: they stay where they are until
    // each of them is moved too.
    let mut left_behind = Vec::new();
    let deleted = if source == LOCAL_ID {
        host.local
            .delete_moved_task_sync(&task.id)
            .map(|left| left_behind = left)
    } else if let Some(ext) = host.registry.task_adapter(source) {
        match ext.delete_task(&task.id).await {
            // Somebody else deleted it meanwhile.
            Err(Error::NotFound(_)) => Ok(()),
            deleted => deleted,
        }
    } else {
        // The source account went away while the editor was open: nothing
        // is left to clean up.
        Ok(())
    };
    if let Err(err) = &deleted {
        // No task or list ids: the log a user sends names none (user help,
        // "Protokoll").
        tracing::warn!(%err, "a moved task's original could not be deleted; it may still stand");
    }

    // Each local side logs its own change; an external provider syncs itself.
    if target == LOCAL_ID {
        host.log_created(&created);
    }
    if source == LOCAL_ID && deleted.is_ok() {
        host.operations.did(source, &task.id, Turns::moved_away);
        left_behind.iter().for_each(|left| host.log_updated(left));
        host.log(SyncEvent::TaskDeleted(IdPayload {
            id: task.id.clone(),
        }));
    }

    // The target got a created row: read it again rather than plant one, as a
    // created row's id may not be the id a later read gives it (CalDAV's
    // bare uid against `{href}|{uid}`), and a planted row would stay as a
    // duplicate. The source drops the moved row only where the delete went
    // through; where it failed, the original may still stand, and the list
    // is read again instead.
    if target != LOCAL_ID {
        host.read_again(target, &task.list_id);
    }
    if let Some(taken) = taken {
        match &deleted {
            Ok(()) => {
                host.operations
                    .saved(source, &previous, &task.id, None, taken);
                host.notice.external_list_written(&previous);
            }
            Err(err) => {
                host.operations.original_stands(taken, err);
                host.read_again(source, &previous);
            }
        }
    }
    host.notice.changed();
    if crate::moves::original_kept(&deleted) {
        created.original_left_in = Some(previous);
    }
    Ok(created)
}

/// An edit on an external list. The completion intent is kept before the
/// write, for Aperio's recurrence step (DESIGN §9.12): the next turn of a rule
/// the provider cannot hold, or a record of a turn the provider only advances.
/// That step reads the cache as it was before the save, so it runs before the
/// cache takes the result — after a failed save too, where the completion may
/// have gone out with the fields (decision 277). Never for the phone's own
/// reminder store, which recurs by itself.
///
/// While it is on its way no other change of the same task is sent, by another
/// save or by what waits. A check-off whose turn is over by then is not sent at
/// all: a provider without version tags would complete the next turn too.
async fn update_external(
    host: &TaskWriteHost<'_>,
    task: Task,
    before: Option<&Task>,
    account: &str,
    may_wait: bool,
) -> cal_core::Result<Task> {
    let ext = host.external(account, &task.list_id)?;
    let next = Next::Edit(Box::new(task.clone()));
    let begun = host.begin(account, &task.list_id, &task.id, next, before, may_wait);
    let mut sent = match begun {
        Begun::Waits(shown) => {
            host.waits(&task.list_id);
            return Ok(*shown);
        }
        Begun::Goes(sent) => sent,
    };
    let _turn = host.operations.turn(account, &task.id).await;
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
    let completed = task.clone();
    let recurs_here = !host.is_device_account(account);
    // Read before the request: a refresh beside it may store what it did already.
    let was_done = recurs_here && host.operations.is_done(account, &completed);
    match ext.update_task(task).await {
        Ok(updated) => {
            if recurs_here {
                crate::tasks::record_external_recurrence_completion(
                    ext.as_ref(),
                    host.cache,
                    account,
                    &completed,
                    was_done,
                )
                .await;
            }
            // The cache shows the edit at once (a check-off used to stay
            // open until the next refresh) and is marked stale, so a refresh
            // brings what else the provider changed.
            host.operations.saved(
                account,
                &completed.list_id,
                &completed.id,
                Some(&updated),
                sent,
            );
            host.notice.external_list_written(&completed.list_id);
            host.notice.changed();
            Ok(updated)
        }
        Err(err) => {
            if let Some(shown) = host.operations.failed(sent, &err) {
                host.waits(&completed.list_id);
                return Ok(shown);
            }
            if recurs_here {
                crate::tasks::after_failed_external_update(
                    ext.as_ref(),
                    host.cache,
                    account,
                    &completed,
                    was_done,
                    &err,
                )
                .await;
            }
            // A save that failed may have landed in part (decision 273).
            host.read_again(account, &completed.list_id);
            host.notice.changed();
            Err(err)
        }
    }
}

#[cfg(test)]
#[path = "task_write_tests.rs"]
mod tests;
