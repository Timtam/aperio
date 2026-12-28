//! The copies of a family of tasks that moves, kept before the first of them goes out.
//!
//! Each is created by whoever moves the family, one after another, as ever. Were Aperio to
//! end on the way, each of them is found as one whose answer nobody waits for any more
//! ([`journal::free_lost`]), and the rest of the family follows like one that waited from the
//! beginning: an original goes once its copy stands and all below it does, and nothing is
//! created twice.

use std::collections::{HashMap, HashSet};

use cal_core::operation::{Change, TaskChange};
use cal_core::{Error, Task};
use rusqlite::Connection;

use super::journal::{self, Operation};
use super::list::drop_one;
use super::new_items::{moves_below, still_to_come};
use super::replaced::{self, Replaces};
use super::{now_ms, Flight, Operations, Subject, Waits};
use crate::db::DbResult;

/// A task of a family that is to be created in another list.
pub(crate) struct CopyAhead {
    /// Names the copy, also once it goes out.
    pub request: String,
    pub copy: Task,
    /// It with the turn completed that is to be completed once it stands.
    pub done: Option<Task>,
    /// The account of the original, and its list.
    pub account: String,
    pub list: String,
    /// As its store has it.
    pub original: Task,
}

/// The copies of a family that are kept ahead of their turn. None where they cannot be kept:
/// each goes out as a single one does then.
#[derive(Default)]
pub(crate) struct Ahead {
    /// The request that names a copy, by the id of its original.
    requests: HashMap<String, String>,
    /// The account of each original, and what it is kept as.
    originals: HashSet<(String, String)>,
    flights: Vec<Flight>,
}

impl Ahead {
    /// Whether the copy of the task `id` is one of them.
    pub(crate) fn brings(&self, id: &str) -> bool {
        self.requests.contains_key(id)
    }

    /// Whether whoever moves the family deletes the original kept as `item` by itself.
    pub(super) fn has(&self, account: &str, item: &str) -> bool {
        let it = (account.to_owned(), item.to_owned());
        self.originals.contains(&it)
    }
}

impl Operations {
    /// Keep that `copies` are to be created in the account `account`, a parent before what is
    /// below it. An error where one of the originals is being moved already: the rest of that
    /// move may still follow, and what it brings would stand there twice.
    pub(crate) fn keep_ahead(&self, account: &str, copies: &[CopyAhead]) -> Result<Ahead, Error> {
        let now = now_ms();
        let kept = self.db.with_immediate_tx(|tx| -> DbResult<_> {
            for it in copies {
                let place = (it.account.as_str(), it.list.as_str());
                let original = Task::key(tx, place, &it.original.id)?;
                if replaced::is_being_moved(tx, place, &original)? {
                    return Ok(Err(still_to_come()));
                }
            }
            let made_for = self.account_state(tx, account)?;
            let mut ahead = Ahead::default();
            for it in copies {
                let list = it.copy.list_id.as_str();
                let item = Task::key(tx, (account, list), &it.copy.id)?;
                let change = Change::new_item(it.copy.clone());
                let mut op = Operation::new(account, list, &item, change, now);
                op.made_for.clone_from(&made_for);
                op.queued = false;
                op.send_by(&self.holder);
                let of_its_name = op.of_its_name(tx)?;
                op.note_known(tx, &of_its_name)?;
                journal::put(tx, &op)?;
                let replaces = Replaces {
                    account: &it.account,
                    list: &it.list,
                    item: &it.original,
                    apart: &[],
                    yours: &[],
                    unread: false,
                };
                replaced::keep(tx, &op.id, &replaces, self.account_state(tx, &it.account)?)?;
                let original = Task::key(tx, (&it.account, &it.list), &it.original.id)?;
                ahead.originals.insert((it.account.clone(), original));
                let request = it.request.clone();
                ahead.requests.insert(it.original.id.clone(), request);
                ahead.flights.push(self.flight(&op.id));
                let done = it.done.clone();
                let done = done.and_then(|done| TaskChange::edit(it.copy.clone(), done));
                if let Some(done) = done {
                    let mut turn = Operation::new(account, list, &item, done, now);
                    turn.made_for.clone_from(&made_for);
                    turn.after = Some(op.id);
                    turn.queued = false;
                    turn.send_by(&self.holder);
                    journal::put(tx, &turn)?;
                    ahead.flights.push(self.flight(&turn.id));
                }
            }
            Ok(Ok(ahead))
        });
        kept.unwrap_or_else(|err| {
            tracing::warn!(account, %err, "a family that moves could not be kept ahead of it");
            Ok(Ahead::default())
        })
    }

    /// The request that names the copy of the task `id`, whose turn has come. Nobody takes
    /// those after it for lost meanwhile.
    pub(crate) fn turn_of_copy<'a>(&self, ahead: &'a Ahead, id: &str) -> Option<&'a str> {
        let request = ahead.requests.get(id)?;
        let now = now_ms();
        let held = self.db.with_immediate_tx(|tx| {
            ahead
                .flights
                .iter()
                .try_for_each(|flight| journal::is_held(tx, &flight.id, &self.holder, now))
        });
        if let Err(err) = held {
            tracing::warn!(%err, "the rest of a family may be taken for lost");
        }
        Some(request)
    }

    /// Whoever moved the family is through with it, or stopped: what never had its turn is
    /// not to be created. Whether another running Aperio took some of it over: that follows
    /// from there, and the originals above it go then.
    pub(crate) fn no_more_ahead(&self, ahead: &Ahead) -> bool {
        let over = self.db.with_immediate_tx(|tx| -> DbResult<bool> {
            let mut is_taken_over = false;
            for flight in &ahead.flights {
                let op: Option<Operation<TaskChange>> = journal::get(tx, &flight.id)?;
                match op {
                    Some(op) if op.is_ahead(&self.holder) => journal::remove(tx, &op.id)?,
                    Some(_) => is_taken_over = true,
                    None => {}
                }
            }
            Ok(is_taken_over)
        });
        over.unwrap_or_else(|err| {
            tracing::warn!(%err, "the rest of a family that stopped may still follow");
            false
        })
    }

    /// You delete the task `id` of the container, whose copy Aperio was still to create when
    /// it ended: that is not to come any more, nor is what was to move below it. What stands
    /// above it there waits for none of them any longer.
    pub(crate) fn no_copy_comes(&self, account: &str, list: &str, id: &str) {
        let now = now_ms();
        let dropped = self.db.with_immediate_tx(|tx| -> DbResult<_> {
            let item = Task::key(tx, (account, list), id)?;
            let mut places = Vec::new();
            for op in replaced::copies_to_come(tx, (account, list), &item)? {
                let flying = self.flying.lock().expect("flying changes poison");
                let is_ours = op.is_sent_by(&self.holder) && flying.contains_key(&op.id);
                drop(flying);
                if is_ours {
                    continue;
                }
                let mut over = vec![op];
                let mut at = 0;
                while let Some(one) = over.get(at) {
                    let below = moves_below(tx, one)?;
                    over.extend(below);
                    at += 1;
                }
                let mut left = Vec::new();
                for one in &over {
                    left.extend(replaced::let_go(tx, &one.id)?);
                }
                places.extend(drop_one(tx, &over[0], now)?);
                replaced::wait_no_longer::<Task>(tx, &left, now)?;
            }
            Ok(places)
        });
        match dropped {
            Ok(places) => {
                self.changed_there(Subject::Task, places);
                self.wake.notify_one();
            }
            Err(err) => tracing::warn!(account, %err, "a deleted task may still be moved"),
        }
    }
}

impl<C> Operation<C> {
    /// Whether this running Aperio, the `holder`, still waits for the answer to it, or for
    /// its turn, and nobody saw it wait.
    pub(super) fn is_ahead(&self, holder: &str) -> bool {
        !self.queued && self.is_sent_by(holder)
    }
}

/// What the change kept ahead for a new item leaves to the one that creates it now.
#[derive(Default)]
pub(super) struct Left {
    /// The originals that go only with it ([`replaced::let_go`]).
    originals: Vec<i64>,
    /// Its place among the changes: what never had its turn comes after it.
    seq: Option<i64>,
}

impl Left {
    /// The change `op` creates the item now; without one nobody does.
    pub(super) fn goes_to(&self, tx: &Connection, op: Option<&str>) -> DbResult<()> {
        replaced::are_left_to(tx, &self.originals, op)?;
        match (op, self.seq) {
            (Some(op), Some(seq)) => journal::stands_at(tx, op, seq),
            _ => Ok(()),
        }
    }
}

/// The new item `name` of the container has its turn: what was kept ahead for it is over.
/// `None` where another running Aperio took it over.
pub(super) fn has_its_turn<T: Waits>(
    tx: &Connection,
    (account, list): (&str, &str),
    name: &str,
    holder: &str,
) -> DbResult<Option<Left>> {
    let item = T::key(tx, (account, list), name)?;
    let mut ops = journal::of_item::<Change<T>>(tx, account, list, &item)?;
    ops.retain(|op| op.is_ahead(holder));
    let Some(op) = ops.iter().find(|op| op.kind.is_new()) else {
        return Ok(None);
    };
    let left = Left {
        originals: replaced::let_go(tx, &op.id)?,
        seq: journal::seq_of(tx, &op.id)?,
    };
    // Whoever moves it completes its turn by itself.
    for op in &ops {
        journal::remove(tx, &op.id)?;
    }
    Ok(Some(left))
}
