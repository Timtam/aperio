//! One write path for a task edit on both hosts (stage 2-1 of the pending
//! changes, `DESIGN-write-operations.md` §9.5): the desktop's `update_task`
//! command and the phone's `Host::update_task_json` both call
//! [`update_task`], so neither can forget a step the other takes. The hosts
//! keep only what is theirs: how a command or a JSON call hands the task in
//! and the error out, and what their reminder scheduling does after a write
//! ([`TaskWriteNotice`]).

use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::{recurrence_needs_extras, Task, TasksFeature};
use sync_core::{EventPayload, IdPayload, SyncEvent};

use crate::accounts::AccountsRepo;
use crate::cache::{CacheStore, SyncScope};
use crate::db::DbHandle;
use crate::event_log::EventLogWriter;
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
    /// adapter serves (an account removed while the editor was open). The
    /// desktop hands its words on; the phone's `StoreError::NotFound` keeps
    /// only the kind until stage 2-3.
    fn external(&self, account: &str, list_id: &str) -> cal_core::Result<Arc<dyn TasksFeature>> {
        self.registry.task_adapter(account).ok_or_else(|| {
            cal_core::Error::NotFound(format!("task list '{list_id}' is not routable"))
        })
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
}

/// Save an edited task. `previous_list_id` is the list the editor loaded it
/// from: where it differs from the task's list, the save is a move to that
/// list (the list picker doubles as "move to another list").
///
/// - A task that gains a repeat the provider cannot hold (on demand, from the
///   backlog) gets a series id first (DESIGN §9.12): the spawner dedups on it.
///   The local store writes it as given.
/// - Within the local store, an edit and a move are one `UPDATE`; a completed
///   recurring task spawns its next turn, and both go to the sync log.
/// - A move that involves an external list creates the copy first and then
///   deletes the original ([`move_across`]).
/// - An edit on an external list goes to the provider, then Aperio's own
///   recurrence step, then the cache ([`update_external`]).
pub async fn update_task(
    host: &TaskWriteHost<'_>,
    mut task: Task,
    previous_list_id: Option<String>,
) -> cal_core::Result<Task> {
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
            return move_across(host, task, previous, &source, &target).await;
        }
    }
    if target == LOCAL_ID {
        update_local(host, task)
    } else {
        update_external(host, task, &target).await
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
async fn move_across(
    host: &TaskWriteHost<'_>,
    task: Task,
    previous: String,
    source: &str,
    target: &str,
) -> cal_core::Result<Task> {
    let payload = crate::moves::moved_task(&task);
    let mut created = if target == LOCAL_ID {
        host.local.create_task_sync(&task.list_id, payload)?
    } else {
        let ext = host.external(target, &task.list_id)?;
        let created = ext.create_task(&task.list_id, payload).await;
        if created.is_err() {
            // The copy may stand without one of its steps (decision 273).
            host.read_again(target, &task.list_id);
            host.notice.changed();
        }
        created?
    };

    let deleted = if source == LOCAL_ID {
        host.local.delete_task_sync(&task.id)
    } else if let Some(ext) = host.registry.task_adapter(source) {
        ext.delete_task(&task.id).await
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
    if source != LOCAL_ID {
        if deleted.is_ok() {
            let _ = host
                .cache
                .write_through_task_removal(source, &previous, &task.id);
            host.notice.external_list_written(&previous);
        } else {
            host.read_again(source, &previous);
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
async fn update_external(
    host: &TaskWriteHost<'_>,
    task: Task,
    account: &str,
) -> cal_core::Result<Task> {
    let ext = host.external(account, &task.list_id)?;
    let completed = task.clone();
    let recurs_here = !host.is_device_account(account);
    match ext.update_task(task).await {
        Ok(updated) => {
            if recurs_here {
                crate::tasks::record_external_recurrence_completion(
                    ext.as_ref(),
                    host.cache,
                    account,
                    &completed,
                )
                .await;
            }
            // The cache shows the edit at once (a check-off used to stay
            // open until the next refresh) and is marked stale, so a refresh
            // brings what else the provider changed.
            let _ = host
                .cache
                .write_through_task(account, &updated.list_id, &updated);
            host.notice.external_list_written(&updated.list_id);
            host.notice.changed();
            Ok(updated)
        }
        Err(err) => {
            if recurs_here {
                crate::tasks::after_failed_external_update(
                    ext.as_ref(),
                    host.cache,
                    account,
                    &completed,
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
