//! What a completed turn of a repeating task leaves to create (DESIGN §9.12):
//! the next turn, where its provider cannot hold the rule, or a record of the
//! turn, where the provider only moves the task on
//! ([`cal_core::follows_completion`]).
//!
//! It is kept in the same transaction as the arrival of the check-off, so neither
//! a failure nor an end of Aperio in between loses it. It goes out at once, and
//! waits like any other change where that fails ([`Operations::create`]). The task
//! that was completed shows nothing of it.

use cal_core::operation::{can_wait, OperationKind, TaskChange};
use cal_core::{follows_completion, stands_already, Error, NewTask, Task, TasksFeature};
use chrono::{Local, Utc};
use rusqlite::Connection;

use super::journal::{self, Operation};
use super::{is_looked_up, leaves_a_next_turn, Flight, OnItsWay, Operations};
use crate::accounts::AccountsRepo;
use crate::cache::{native_id, task_rows, SyncScope};
use crate::db::DbResult;

/// A task to create at once.
#[derive(Debug)]
#[must_use = "it is lost if it is not created"]
pub(crate) struct NextTurn {
    account: String,
    list: String,
    created: Task,
    /// `None` where the journal cannot be used: it does not wait then.
    flight: Option<Flight>,
}

/// What the turn `completed` leaves to create; `None` where that is nothing.
fn follows(completed: Task) -> Option<TaskChange> {
    // The day it was completed on is the one where you are: a task completed just
    // after midnight comes back the day after that, whatever day it is in UTC.
    let at = completed.completed_at.unwrap_or_else(Utc::now);
    let day = at.with_timezone(&Local).date_naive();
    let created = follows_completion(&completed, day)?;
    let created = created.not_yet_created(&completed.list_id, at);
    Some(TaskChange::creation(completed, created))
}

impl Operations {
    /// Whether an account is the phone's own reminder store (iOS EventKit,
    /// Android): the OS spawns a recurring reminder's next turn and keeps its
    /// history itself, so Aperio would create a second one. An account that cannot
    /// be read counts as any other.
    pub(crate) fn is_device_account(&self, account: &str) -> bool {
        let device = crate::builtin_adapters::device_calendar_kind();
        let found = AccountsRepo::new(&self.db.shared()).get(account);
        matches!(found, Ok(Some(found)) if found.adapter_kind == device)
    }

    /// The change `op` arrived, or its turn is over all the same: keep what that
    /// leaves to create, as [`Self::turn_over`] does. Asked before the change after
    /// it starts from there. Where that opens the task again, a next turn waits
    /// whether it is to come at all, and there is nothing to record.
    pub(super) fn what_follows(
        &self,
        tx: &Connection,
        op: &Operation,
        held: bool,
        now: i64,
    ) -> DbResult<Option<NextTurn>> {
        let Some(change) = &op.change else {
            return Ok(None);
        };
        let Some(completed) = change.completed_turn() else {
            return Ok(None);
        };
        let next = journal::follower(tx, &op.id)?.and_then(|next| next.change);
        let reopened = next.is_some_and(|next| next.reopens());
        if reopened && !leaves_a_next_turn(change) {
            return Ok(None);
        }
        self.turn_over(tx, &op.account, completed, held || reopened, now)
    }

    /// The turn `completed` of a task of `account` is over at its provider: keep
    /// what that leaves to create. `None` where nothing is to be sent now: it waits,
    /// stands already, or there is nothing.
    pub(super) fn turn_over(
        &self,
        tx: &Connection,
        account: &str,
        completed: Task,
        held: bool,
        now: i64,
    ) -> DbResult<Option<NextTurn>> {
        let Some((change, created)) = self.still_missing(tx, account, completed)? else {
            return Ok(None);
        };
        let (list, item) = (created.list_id.clone(), native_id(&change.base.id));
        let item = item.to_owned();
        let mut op = Operation::new(account, &list, &item, change, now);
        op.made_for = self.account_state(tx, account)?;
        if held {
            journal::put(tx, &op)?;
            return Ok(None);
        }
        let flight = self.flight(&op.id);
        op.queued = false;
        op.send_by(&self.holder);
        journal::put(tx, &op)?;
        Ok(Some(NextTurn {
            account: account.to_owned(),
            list,
            created,
            flight: Some(flight),
        }))
    }

    /// [`Self::turn_over`] where the journal cannot be written: it goes out without
    /// it. Where the store cannot be read either, nobody knows whether it stands
    /// already, and one too many can only be taken back by hand.
    pub(super) fn turn_over_unkept(&self, account: &str, completed: Task) -> Option<NextTurn> {
        let missing = self
            .db
            .with_read_conn(|c| self.still_missing(c, account, completed));
        match missing {
            Ok(missing) => missing.map(|(_, created)| NextTurn {
                account: account.to_owned(),
                list: created.list_id.clone(),
                created,
                flight: None,
            }),
            Err(err) => {
                tracing::warn!(account, %err, "what follows a completed turn is not created");
                None
            }
        }
    }

    /// What `completed` leaves to create, and the task that is to be; `None` where
    /// the store shows that it stands already. The task itself is no next turn: the
    /// store may still show it open.
    fn still_missing(
        &self,
        c: &Connection,
        account: &str,
        completed: Task,
    ) -> DbResult<Option<(TaskChange, Task)>> {
        let Some(change) = follows(completed) else {
            return Ok(None);
        };
        let Some(created) = change.target.clone() else {
            return Ok(None);
        };
        let rows = task_rows(c, account, &created.list_id)?;
        let item = native_id(&change.base.id);
        let is_next = change.kind() == OperationKind::NextTurn;
        let others = rows
            .iter()
            .filter(|row| !is_next || native_id(&row.id) != item);
        Ok((!stands_already(&created, others)).then_some((change, created)))
    }

    /// You drop `op`, of which nobody knows whether it arrived. Where it completes a
    /// turn that leaves a next one, that is kept, out of the list: once the tasks were
    /// read, it is created where the turn is over, and nothing more where the task
    /// still stands open.
    pub(super) fn may_leave_a_turn(
        &self,
        tx: &Connection,
        op: &Operation,
        now: i64,
    ) -> DbResult<()> {
        let change = op.change.as_ref().filter(|_| op.unsure);
        let Some(change) = change.filter(|change| leaves_a_next_turn(change)) else {
            return Ok(());
        };
        let next = journal::follower(tx, &op.id)?.and_then(|next| next.change);
        if next.is_some_and(|next| next.reopens()) {
            return Ok(());
        }
        let Some(completed) = change.completed_turn() else {
            return Ok(());
        };
        if let Some((change, _)) = self.still_missing(tx, &op.account, completed)? {
            let mut next = Operation::new(&op.account, &op.list, &op.item, change, now);
            next.made_for.clone_from(&op.made_for);
            next.queued = false;
            journal::put(tx, &next)?;
        }
        Ok(())
    }

    /// The save `sent` failed with `err`, but its status arrived with what stands of
    /// it: the turn it completes is over all the same. Asked before
    /// [`Self::failed`], which ends the save. One that waits now says it once its
    /// list was read, and one that stays in the list as it gets there.
    pub(crate) fn completed_all_the_same(&self, sent: &OnItsWay, err: &Error) -> Option<NextTurn> {
        let stays = match sent {
            OnItsWay::Kept(flight) => {
                !flight.by.is_told() || can_wait(OperationKind::EditTask, err)
            }
            OnItsWay::Outside(_) => false,
        };
        if stays || !err.status_landed() {
            return None;
        }
        let (account, made_for, completed) = match sent {
            OnItsWay::Outside(carried) => (
                carried.account.clone(),
                carried.made_for.clone(),
                carried.completed_turn()?,
            ),
            OnItsWay::Kept(flight) => {
                let kept = self.db.with_read_conn(|c| -> DbResult<Option<Operation>> {
                    let kept = journal::get(c, &flight.id)?;
                    let Some(op) = kept.filter(|op| op.is_sent_by(&self.holder)) else {
                        return Ok(None);
                    };
                    // One that is looked up says it then.
                    Ok((!is_looked_up(c, &op, err)?).then_some(op))
                });
                let op: Operation = kept.ok()??;
                (op.account, op.made_for, op.change?.completed_turn()?)
            }
        };
        if self.is_device_account(&account) {
            return None;
        }
        let held = self.cache.held(&account, SyncScope::Tasks).is_some();
        let now = crate::account_gate::now_ms();
        let next = self.db.with_immediate_tx(|tx| {
            if self.account_state(tx, &account)? != made_for {
                return Ok(None);
            }
            self.turn_over(tx, &account, completed.clone(), held, now)
        });
        let next = next.unwrap_or_else(|err| {
            tracing::warn!(account, %err, "what follows a completed turn could not be kept");
            self.turn_over_unkept(&account, completed)
        });
        if held {
            self.list_changed();
            self.wake.notify_one();
        }
        next
    }

    /// Create what a completed turn left to create, while no other change of that
    /// task is sent. Where that fails it waits, or the list says that it was turned
    /// away.
    pub(crate) async fn create(&self, ext: &dyn TasksFeature, next: NextTurn) {
        let NextTurn {
            account,
            list,
            created,
            flight,
        } = next;
        let answer = ext.create_task(&list, NewTask::copy_of(&created)).await;
        let Some(flight) = flight else {
            if let Err(err) = &answer {
                tracing::warn!(account, %err, "what follows a completed turn was not created");
            }
            return;
        };
        let failed = answer.is_err();
        self.keep_answer(&flight.id, &list, &account, answer.map(|_| None));
        if failed {
            self.changed(&account, &list);
            self.wake.notify_one();
        }
    }
}
