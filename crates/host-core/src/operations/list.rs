//! The list of the pending changes (`DESIGN-write-operations.md` §9.4.7): what
//! it shows of each, and what you can do with it. What ended or needs you while
//! no list was open is told once ([`Operations::news`]).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use cal_core::account_gate::GateEntry;
use cal_core::operation::{Hold, OperationKind, OperationState, TaskChange};
use cal_core::task_diff::{changed_task_fields, TaskField};
use cal_core::{Task, WriteError};
use rusqlite::Connection;
use serde::Serialize;

use super::journal::{self, Lane, Operation};
use super::{go_on_without, Note, Operations, Run};
use crate::account_gate::now_ms;
use crate::cache::{task_row, SyncScope};
use crate::db::{DbError, DbResult};

/// The pending changes of this device.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingChanges {
    /// The accounts with a change that may still arrive, and those you stopped.
    pub accounts: Vec<PendingAccount>,
    /// The changes, the oldest first: those that wait, those that need you, and
    /// the last ones that are over.
    pub changes: Vec<PendingChange>,
}

/// An account in the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingAccount {
    pub account_id: String,
    /// You stopped it: nothing is sent until you let it go on.
    pub paused: bool,
    /// Why nothing reaches it just now.
    pub hold: Option<Hold>,
    /// When Aperio tries again by itself, in milliseconds since the Unix epoch;
    /// `None` where nothing holds it, or you stopped it.
    #[cfg_attr(feature = "ts-export", ts(type = "number | null"))]
    pub next_at_ms: Option<i64>,
}

/// A change in the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingChange {
    pub id: String,
    pub account_id: String,
    /// The account's name once it is gone.
    pub account_name: Option<String>,
    pub list_id: String,
    /// The task as the views know it; `None` where the provider has none any
    /// more.
    pub task_id: Option<String>,
    pub kind: OperationKind,
    pub state: OperationState,
    pub title: String,
    /// What it changes; `None` where another version of Aperio wrote it in a
    /// form this one does not know. Such a change can only be discarded.
    pub what: Option<PendingEdit>,
    /// What the provider said last.
    pub reason: Option<WriteError>,
    /// A request went out whose answer never came: it may have arrived.
    pub unsure: bool,
    /// A deletion whose task you saved again after its request went out: it is not
    /// sent once more.
    pub taken_back: bool,
    /// It is a question because the account has other settings than when it was
    /// made: the task there may be another one.
    pub account_changed: bool,
    /// It waits for an earlier change of the same task.
    pub behind_another: bool,
    /// Why it does not go now: what holds its account, or what its own last try met
    /// that would meet it again.
    pub hold: Option<Hold>,
    /// When Aperio tries again by itself, as [`PendingAccount::next_at_ms`].
    #[cfg_attr(feature = "ts-export", ts(type = "number | null"))]
    pub next_at_ms: Option<i64>,
    #[cfg_attr(feature = "ts-export", ts(type = "number"))]
    pub created_at_ms: i64,
    #[cfg_attr(feature = "ts-export", ts(type = "number"))]
    pub changed_at_ms: i64,
}

impl PendingChange {
    /// Whether it is sent as soon as nothing holds it.
    fn goes_next(&self) -> bool {
        self.state == OperationState::Waiting && !self.behind_another
    }
}

/// What a change does to its task.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingEdit {
    pub before: Task,
    /// `None` for a deletion.
    pub after: Option<Task>,
    /// What you changed; empty for a deletion.
    pub fields: Vec<TaskField>,
    /// The provider's copy as it is now, for a change you decide about; `None`
    /// for any other, and where the task is gone.
    pub theirs: Option<Task>,
    /// What somebody else changed there since.
    pub their_fields: Vec<TaskField>,
    /// Whether you can decide for yours.
    pub can_keep_mine: bool,
}

/// A change that is over, or needs you, to be told once.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingNews {
    pub id: String,
    pub account_id: String,
    /// The account's name once it is gone.
    pub account_name: Option<String>,
    pub kind: OperationKind,
    pub state: OperationState,
    pub title: String,
    /// Why it is not saved, or not all of it.
    pub reason: Option<WriteError>,
}

impl Operations {
    /// What the list shows now.
    pub fn list(&self) -> DbResult<PendingChanges> {
        let now = now_ms();
        let (mut accounts, mut changes) = self.db.with_read_conn(|c| -> DbResult<_> {
            let tx = c.unchecked_transaction()?;
            let ops = journal::every(&tx)?.into_iter();
            let changes: DbResult<Vec<_>> = ops.map(|op| self.listed(&tx, op, now)).collect();
            Ok((accounts(&tx, now)?, changes?))
        })?;
        for account in &mut accounts {
            self.ask_gate(account, now);
        }
        // It may be something else than the surfaces were told last, and over
        // before the next look finds that: that one tells them in any case.
        let mut told = self.told.lock().expect("told accounts poison");
        if told.as_ref() != Some(&accounts) {
            *told = None;
        }
        drop(told);
        for account in &accounts {
            for change in &mut changes {
                if change.account_id != account.account_id || !change.goes_next() {
                    continue;
                }
                change.hold = account.hold.or(change.hold);
                change.next_at_ms = match account.paused {
                    true => None,
                    false => change.next_at_ms.max(account.next_at_ms),
                };
            }
        }
        Ok(PendingChanges { accounts, changes })
    }

    /// The accounts of the list; `None` where they cannot be read.
    pub(super) fn holds(&self) -> Option<Vec<PendingAccount>> {
        let now = now_ms();
        let mut accounts = match self.db.with_read_conn(|c| accounts(c, now)) {
            Ok(accounts) => accounts,
            Err(err) => {
                tracing::warn!(%err, "what holds the changes that wait is unknown");
                return None;
            }
        };
        for account in &mut accounts {
            self.ask_gate(account, now);
        }
        Some(accounts)
    }

    /// Add to `account` how long its provider asked to be left alone. It takes a
    /// reader itself, so it is asked outside of any other's.
    fn ask_gate(&self, account: &mut PendingAccount, now: i64) {
        let gate = self.cache.held(&account.account_id, SyncScope::Tasks);
        if let Some(until) = gate.and_then(|(_, entry)| ends(entry.left(now), now)) {
            account.hold = Some(Hold::Busy);
            account.next_at_ms = account.next_at_ms.max(Some(until));
        }
        if account.paused {
            account.next_at_ms = None;
        }
    }

    /// How many changes go out by themselves as long as Aperio runs: neither
    /// those that need you, or wait behind one that does, nor those of an account
    /// that does: one you stopped, one to sign in to again, one whose plugin is
    /// switched off.
    pub fn under_way(&self) -> DbResult<usize> {
        let read = |c: &Connection| Ok::<_, DbError>((journal::lanes(c)?, journal::every(c)?));
        let (lanes, ops) = self.db.with_read_conn(read)?;
        let mut goes: HashMap<&str, bool> = HashMap::new();
        for op in &ops {
            // Asked outside of the reader: it takes one itself.
            goes.entry(&op.account).or_insert_with(|| {
                let lane = lanes.get(&op.account);
                let held = |lane: &Lane| lane.paused || lane.wants_sign_in();
                !lane.is_some_and(held) && self.adapter(&op.account).is_some()
            });
        }
        let before = |op: &Operation| ops.iter().find(|one| Some(&one.id) == op.after.as_ref());
        let needs_you = |op: &Operation| op.state == OperationState::Question || op.wants_sign_in();
        let under_way = |op: &&Operation| {
            let open = matches!(op.state, OperationState::Waiting | OperationState::Sending);
            let mut waits_for = std::iter::successors(Some(*op), |op| before(op));
            open && goes[op.account.as_str()] && !waits_for.any(needs_you)
        };
        Ok(ops.iter().filter(under_way).count())
    }

    /// Send a change now, whatever holds it (E10), and those of the same task
    /// that have to arrive before it. One that was turned away is tried anew. The
    /// change as it stands then, which counts as told; `None` where it is not
    /// there any more.
    pub async fn retry(self: &Arc<Self>, id: &str) -> DbResult<Option<PendingChange>> {
        // Whoever sends it: a run that goes on already may.
        let _asked = Note::take(&self.asked, vec![id.to_owned()]);
        self.wait_anew(id).await?;
        self.run(Run::Operation(id.to_owned())).await;
        // It may wait for another try now, which the runner knows nothing of.
        self.look_again();
        self.db.with_immediate_tx(|tx| -> DbResult<()> {
            match journal::untold(tx)?.iter().any(|op| op.id == id) {
                true => journal::told(tx, id),
                false => Ok(()),
            }
        })?;
        let changes = self.list()?.changes;
        Ok(changes.into_iter().find(|change| change.id == id))
    }

    /// Let the change `id` wait again where it was turned away.
    async fn wait_anew(&self, id: &str) -> DbResult<()> {
        let refused = |op: &Operation| op.state == OperationState::Refused && op.change.is_some();
        let find = |c: &Connection| Ok::<_, DbError>(journal::get(c, id)?.filter(refused));
        let Some(op) = self.db.with_read_conn(find)? else {
            return Ok(());
        };
        // A later change of the task that is on its way can no longer go after it.
        // Once that arrived, this one may be over.
        let mut turn = self.turn(&op.account, &op.item).await;
        let ops = |c: &Connection| journal::of_item(c, &op.account, &op.list, &op.item);
        let sent = |op: &Operation| op.state == OperationState::Sending;
        if self.db.with_read_conn(ops)?.iter().any(sent) {
            // A save by hand is on its way before its turn has come. It waits for
            // that behind this one, so this one steps back.
            drop(turn);
            turn = self.turn(&op.account, &op.item).await;
        }
        let anew = self.db.with_immediate_tx(|tx| match find(tx)? {
            Some(op) => start_again(tx, op, now_ms()).map(Some),
            None => Ok(None),
        })?;
        drop(turn);
        if let Some(op) = anew {
            self.changed(&op.account, &op.list);
        }
        Ok(())
    }

    /// Stop sending the changes of an account, or go on.
    pub fn pause(&self, account: &str, paused: bool) -> DbResult<()> {
        self.db.with_immediate_tx(|tx| {
            let mut lane = journal::lane(tx, account)?;
            lane.paused = paused;
            journal::put_lane(tx, account, &lane)
        })?;
        self.list_changed();
        self.look_again();
        Ok(())
    }

    /// Drop a change. `false` where it is not there any more, is on its way, or
    /// arrived meanwhile.
    pub fn discard(&self, id: &str) -> DbResult<bool> {
        self.drop_change(id, OperationState::can_discard)
    }

    /// Decide about a change somebody else's stands against: yours is sent over
    /// what the provider has now, or discarded. `false` where it is no question
    /// any more, or yours cannot be kept.
    pub fn decide(&self, id: &str, keep_mine: bool) -> DbResult<bool> {
        if !keep_mine {
            return self.drop_change(id, |state| state == OperationState::Question);
        }
        let now = now_ms();
        let kept = self.db.with_immediate_tx(|tx| -> DbResult<_> {
            let Some(mut op) = journal::get(tx, id)? else {
                return Ok(None);
            };
            if op.state != OperationState::Question {
                return Ok(None);
            }
            let row = task_row(tx, &op.account, &op.list, &op.item)?;
            let mine = op.change.as_ref().zip(row);
            let Some(mine) = mine.and_then(|(change, row)| change.insisted(row)) else {
                return Ok(None);
            };
            op.set_change(mine);
            op.made_for = self.account_state(tx, &op.account)?;
            op.start_over(now);
            journal::put(tx, &op)?;
            Ok(Some(op))
        })?;
        if let Some(op) = &kept {
            self.changed(&op.account, &op.list);
            self.look_again();
        }
        Ok(kept.is_some())
    }

    /// What is over, or needs you, since this was last asked: each change is told
    /// once. One you asked to be sent now is told there ([`Self::retry`]).
    pub fn news(&self) -> DbResult<Vec<PendingNews>> {
        let untold = |c: &Connection| -> DbResult<Vec<Operation>> {
            let mut ops = journal::untold(c)?;
            let asked = self.asked.lock().expect("asked changes poison");
            ops.retain(|op| !asked.contains_key(&op.id));
            Ok(ops)
        };
        if self.db.with_read_conn(untold)?.is_empty() {
            return Ok(Vec::new());
        }
        self.db.with_immediate_tx(|tx| {
            let mut news = Vec::new();
            for op in untold(tx)? {
                journal::told(tx, &op.id)?;
                news.push(PendingNews {
                    id: op.id,
                    account_id: op.account,
                    account_name: op.account_name,
                    kind: op.kind,
                    state: op.state,
                    title: op.title,
                    reason: op.last_error,
                });
            }
            Ok(news)
        })
    }

    /// Drop the change `id` where it stands as `may` says. The one after it goes
    /// on without it.
    fn drop_change(&self, id: &str, may: impl Fn(OperationState) -> bool) -> DbResult<bool> {
        let dropped = self.db.with_immediate_tx(|tx| -> DbResult<_> {
            // A save outside the queue may take it along, and be on its way.
            let may = |op: &Operation| may(op.state) && !self.is_carried(id);
            let Some(op) = journal::get(tx, id)?.filter(may) else {
                return Ok(None);
            };
            go_on_without(tx, &op)?;
            journal::remove(tx, id)?;
            Ok(Some(op))
        })?;
        let Some(op) = dropped else {
            return Ok(false);
        };
        if op.unsure {
            // It may have arrived: the next read asks the provider.
            let stale = self
                .cache
                .invalidate(&op.account, SyncScope::Tasks, &op.list);
            if let Err(err) = stale {
                tracing::warn!(%err, "a list that may have changed is not read again");
            }
        }
        self.changed(&op.account, &op.list);
        self.look_again();
        Ok(true)
    }

    /// `op` as the list shows it. What its account adds to `next_at_ms` comes later.
    fn listed(&self, c: &Connection, op: Operation, now: i64) -> DbResult<PendingChange> {
        let row = task_row(c, &op.account, &op.list, &op.item)?;
        let account_changed = op.state == OperationState::Question
            && op.change.is_some()
            && op.made_for != self.account_state(c, &op.account)?;
        let task_id = row.as_ref().map(|row| row.id.clone());
        let theirs = row.filter(|_| op.state == OperationState::Question);
        let what = |change: TaskChange| {
            let mine = theirs.clone().and_then(|row| change.insisted(row));
            let their_fields = theirs.as_ref();
            let their_fields = their_fields.map(|row| changed_task_fields(row, &change.base));
            PendingEdit {
                can_keep_mine: mine.is_some(),
                theirs,
                their_fields: their_fields.unwrap_or_default(),
                before: change.base,
                after: change.target,
                fields: change.fields,
            }
        };
        let (hold, wants_sign_in) = (op.hold(), op.wants_sign_in());
        let mut change = PendingChange {
            id: op.id,
            account_id: op.account,
            account_name: op.account_name,
            list_id: op.list,
            task_id,
            kind: op.kind,
            state: op.state,
            title: op.title,
            what: op.change.map(what),
            reason: op.last_error,
            unsure: op.unsure,
            taken_back: op.taken_back,
            account_changed,
            behind_another: op.after.is_some(),
            hold: None,
            next_at_ms: None,
            created_at_ms: op.created_at_ms,
            changed_at_ms: op.changed_at_ms,
        };
        if change.goes_next() {
            change.next_at_ms = over_at(op.pause, now);
            change.hold = hold.filter(|_| change.next_at_ms.is_some() || wants_sign_in);
        }
        Ok(change)
    }
}

/// The change `op`, which was turned away, waits again, in its place among those
/// of the same task: after the one made before it, and before the one made
/// after.
fn start_again(tx: &Connection, mut op: Operation, now: i64) -> DbResult<Operation> {
    let ops = journal::of_item(tx, &op.account, &op.list, &op.item)?;
    let at = ops.iter().position(|other| other.id == op.id);
    let (before, after) = ops.split_at(at.unwrap_or(ops.len()));
    let open = |other: &&Operation| other.state.is_open();
    op.after = before.iter().rev().find(open).map(|op| op.id.clone());
    if let Some(mut next) = after.iter().find(open).cloned() {
        next.after = Some(op.id.clone());
        journal::put(tx, &next)?;
    }
    op.start_over(now);
    journal::put(tx, &op)?;
    Ok(op)
}

/// When `left` from `now` is over; `None` where nothing is left.
fn ends(left: Option<Duration>, now: i64) -> Option<i64> {
    let ms = i64::try_from(left?.as_millis()).unwrap_or(i64::MAX);
    Some(now.saturating_add(ms))
}

/// When Aperio's own pause `pause` is over; `None` where it is.
fn over_at(pause: Option<GateEntry>, now: i64) -> Option<i64> {
    ends(pause.and_then(|pause| pause.at(now).left(now)), now)
}

/// The accounts of the list, without what their gates add.
fn accounts(c: &Connection, now: i64) -> DbResult<Vec<PendingAccount>> {
    let open = journal::open_accounts(c)?;
    let mut lanes = journal::lanes(c)?;
    lanes.retain(|account, lane| lane.paused || open.contains(account));
    for account in open {
        lanes.entry(account).or_default();
    }
    let accounts = lanes.iter().map(|(id, lane)| account(id, lane, now));
    Ok(accounts.collect())
}

/// An account as the list shows it. What its gate adds comes later.
fn account(account_id: &str, lane: &Lane, now: i64) -> PendingAccount {
    let next_at_ms = over_at(lane.pause, now);
    PendingAccount {
        account_id: account_id.to_owned(),
        paused: lane.paused,
        hold: lane
            .hold()
            .filter(|_| next_at_ms.is_some() || lane.wants_sign_in()),
        next_at_ms,
    }
}
