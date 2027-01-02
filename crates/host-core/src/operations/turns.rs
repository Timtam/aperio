//! What a completed turn of a repeating task leaves to create (DESIGN §9.12):
//! the next turn, where its provider cannot hold the rule, or a record of the
//! turn, where the provider only moves the task on
//! ([`cal_core::follows_completion`]).
//!
//! It is kept in the same transaction as the arrival of the check-off, so neither
//! a failure nor an end of Aperio in between loses it. It goes out at once, and
//! waits like any other change where that fails ([`Operations::create`]). The task
//! that was completed shows nothing of it.

use cal_core::operation::{can_wait, OperationKind, OperationState, Subject, TaskChange};
use cal_core::{
    follows_completion, stands_already, Error, NewTask, Task, TaskStatus, TasksFeature,
};
use chrono::{Local, Utc};
use rusqlite::Connection;

use super::journal::{self, Operation};
use super::{go_on_without, leaves_a_next_turn, replaced, Flight, OnItsWay, Operations, Waits};
use crate::accounts::AccountsRepo;
use crate::cache::{native_id, task_rows};
use crate::db::{DbHandle, DbResult};
use crate::registry::LOCAL_ID;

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

/// You drop `op`. Where it is a check-off of which nobody knows whether it arrived,
/// and that leaves a next turn, it stays, out of the list: once the tasks were read,
/// the next turn is created where this one is over. It is never sent, and what you
/// saved since goes after it. Whether it stays.
pub(super) fn stays_for_its_turn(tx: &Connection, op: &Operation, now: i64) -> DbResult<bool> {
    let turn = op.change.as_ref().is_some_and(leaves_a_next_turn);
    let stays = turn && op.unsure && op.state.is_open();
    if stays {
        let mut op = op.clone();
        op.taken_back = true;
        op.queued = false;
        op.pause = None;
        op.last_error = None;
        op.rest(OperationState::Waiting, now);
        journal::put(tx, &op)?;
    }
    Ok(stays)
}

/// [`Operations::is_device_account`], for who has no journal at hand.
pub(crate) fn is_device_account(db: &DbHandle, account: &str) -> bool {
    let device = crate::builtin_adapters::device_calendar_kind();
    let found = AccountsRepo::new(&db.shared()).get(account);
    matches!(found, Ok(Some(found)) if found.adapter_kind == device)
}

impl Operations {
    /// Whether an account is the phone's own reminder store (iOS EventKit,
    /// Android): the OS spawns a recurring reminder's next turn and keeps its
    /// history itself, so Aperio would create a second one. An account that cannot
    /// be read counts as any other.
    pub(crate) fn is_device_account(&self, account: &str) -> bool {
        is_device_account(&self.db, account)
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
        let next = journal::follower::<TaskChange>(tx, &op.id)?.and_then(|next| next.change);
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

    /// The new task of `op` is about to be created. What is to complete a turn of it is dropped
    /// where that turn is over by now at the task it takes the place of: the new one starts
    /// with what came after it there.
    pub(super) fn drop_turns_over_there(&self, tx: &Connection, op: &Operation) -> DbResult<()> {
        let Some((account, there)) = replaced::original_as_it_is::<Task>(tx, &op.id)? else {
            return Ok(());
        };
        if there.status == TaskStatus::Completed && account != LOCAL_ID {
            let item = native_id(&there.id);
            let next = journal::to_create(tx, &account, &there.list_id, item)?;
            let is_to_come = next.iter().any(|op| op.state.is_open());
            if !is_to_come && self.still_missing(tx, &account, there.clone())?.is_some() {
                // Nobody made its next turn: the new one comes to that.
                return Ok(());
            }
        }
        let later = journal::of_item::<TaskChange>(tx, &op.account, &op.list, &op.item)?;
        for mut later in later.into_iter().filter(|later| later.id != op.id) {
            match later.after_its_turn(&there) {
                None => {}
                Some((_, Some(left))) => {
                    later.set_change(left);
                    journal::put(tx, &later)?;
                }
                Some((_, None)) => {
                    go_on_without(tx, &later)?;
                    journal::remove(tx, &later.id)?;
                }
            }
        }
        Ok(())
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
        let stands = stands_already(&change.base, &created, others);
        Ok((!stands).then_some((change, created)))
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
                    let kept = journal::get::<TaskChange>(c, &flight.id)?;
                    let Some(op) = kept.filter(|op| op.is_sent_by(&self.holder)) else {
                        return Ok(None);
                    };
                    // One that is looked up says it then.
                    Ok((!Task::is_looked_up(c, &op, err)?).then_some(op))
                });
                let op: Operation = kept.ok()??;
                (op.account, op.made_for, op.change?.completed_turn()?)
            }
        };
        if self.is_device_account(&account) {
            return None;
        }
        let now = crate::account_gate::now_ms();
        let held = self.told_to_wait(&account, Subject::Task, now).is_some();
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
        self.keep_answer(
            &flight.id,
            (&account, &list),
            None,
            answer.map(|_| None::<Task>),
        );
        if failed {
            self.changed(Subject::Task, &account, &list);
            self.wake.notify_one();
        }
    }
}
