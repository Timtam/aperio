//! Keeping what you save of an item. [`Operations::keep_first`] and
//! [`keep_behind`] are the part every item shares, a task included.
//!
//! The rest is the save of an item that nothing hangs on but itself, such as a
//! contact ([`Operations::begin_item`]). Whoever makes it holds the item's turn
//! ([`Operations::turn_of`]) from before it begins until its answer is kept, so
//! no other change of the item comes in between.

use std::collections::HashSet;
use std::sync::Arc;

use cal_core::operation::{
    can_wait, is_own_name, Change, Item, MailConsent, Next, OperationKind, OperationState,
    Remaining, SavedBy, Subject,
};
use cal_core::{Error, ErrorClass, Landed, WriteError, WriteRefusal};
use rusqlite::Connection;

use super::journal::{self, Operation};
use super::new_items::{arrived_after_all, still_to_come, tried_anew};
use super::split::SplitPart;
use super::{
    clear_lane, family, go_on_without, key_of, landed, put_or_drop, replaced, scope_of, shown,
    split, subtasks_below, take_back, whole_of, Flight, Note, Operations, Run, Waits,
};
use crate::account_gate::now_ms;
use crate::db::DbResult;
use crate::meetings;

/// What a save does that no other change of its item waits before.
#[derive(Debug)]
pub(super) enum First<T> {
    Goes(Box<Flight>),
    Waits(Shown<T>),
}

/// The item as it is shown from here on, and the change that what you saved waits as.
/// `None` where the save changed nothing.
pub(crate) type Shown<T> = (Box<T>, Option<String>);

/// How a save is meant, beside what it changes.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Meant {
    pub by: SavedBy,
    /// Its guests are to be told of it.
    pub tells: bool,
}

/// How a save joins the changes of its item that have not arrived.
#[derive(Debug)]
pub(super) struct Joins<T: Item> {
    /// What the account is now ([`Operations::account_state`]).
    pub made_for: Option<String>,
    pub by_itself: bool,
    /// As [`Meant::tells`].
    pub tells: bool,
    /// A save outside the queue may take the last of them along.
    pub carried: bool,
    /// It stays a change of its own, though the last one was never sent.
    pub apart: bool,
    /// What the last one no longer has to say, as the save says it anew.
    pub again: Option<Change<T>>,
}

/// A save of an item, as [`Operations::begin_item`] is told of it.
struct ItemSave<'a, T: Item> {
    next: Next<T>,
    before: Option<&'a T>,
    how: Meant,
    /// The provider asked to be left alone, or what it was made over waits.
    gated: bool,
}

/// What a save of an item does next.
#[derive(Debug)]
pub(crate) enum ItemBegun<T> {
    /// It is sent now.
    Goes {
        sent: ItemSent,
        /// The edit as it goes out, and the provider's copy it is made from;
        /// `None` where it goes out as it came, and for a deletion.
        edit: Option<Box<(T, T)>>,
    },
    /// Nothing is sent now.
    Waits(Shown<T>),
}

/// A save whose request goes out by hand. What became of it is told to
/// [`Operations::item_saved`] or [`Operations::item_failed`].
#[derive(Debug)]
pub(crate) struct ItemSent {
    pub(super) account: String,
    pub(super) list: String,
    pub(super) item: String,
    /// `None` for one that cannot wait.
    pub(super) kept: Option<Box<Flight>>,
    /// The guests of an event are to be told.
    pub(super) tells: bool,
}

impl ItemSent {
    /// Whether it is kept in the journal, and can wait where it fails.
    pub(crate) fn is_kept(&self) -> bool {
        self.kept.is_some()
    }

    /// Whether the guests of an event are to be told.
    pub(crate) fn tells(&self) -> bool {
        self.tells
    }

    /// The name Aperio gave the new item that went out, which its row keeps for a while.
    pub(crate) fn own_name(&self) -> Option<String> {
        self.kept.as_ref().map(|_| self.item.clone())
    }
}

/// `row` with the changes `ops` laid over it.
pub(super) fn laid<T: Waits>(row: &T, ops: &[&Operation<Change<T>>]) -> T {
    ops.iter().fold(row.clone(), |row, op| T::laid(op, row))
}

/// You save the item after its deletion: where that is what waits of it, it does not go
/// out any more, and its meeting stays with it. Whether there was one.
pub(super) fn call_off<T: Waits>(
    tx: &Connection,
    account: &str,
    list: &str,
    item: &str,
) -> DbResult<bool> {
    let ops: Vec<Operation<Change<T>>> = journal::of_item(tx, account, list, item)?;
    let open: Vec<_> = ops.iter().filter(|op| op.state.is_open()).collect();
    let Some(last) = open.last().filter(|op| op.is_deletion()) else {
        return Ok(false);
    };
    meetings::stays(tx, (list, item))?;
    match last.unsure || last.state == OperationState::Sending {
        true => take_back(tx, &open, now_ms())?,
        false => journal::remove(tx, &last.id)?,
    }
    Ok(true)
}

/// Whether a change of the kind `later` leaves nothing to say of one of the kind `of` that
/// did not arrive, though something else was saved between them: your answer counts no
/// more once you give another one, and nothing of an item does once you delete it. A task
/// may have a turn to come after that (the last change is looked at for it).
fn is_over_with(of: OperationKind, later: OperationKind) -> bool {
    match later {
        OperationKind::AnswerEvent => of == later,
        later => later.is_deletion() && of.subject() != Subject::Task,
    }
}

/// Whether `op` cuts a series that is split, and that is not done. Where the new part is
/// still to come, nobody knows what of the series was meant by what came later. Where that
/// stands, both would go on beside each other if a deletion of this one did not arrive.
fn is_halfway<T: Waits>(op: &Operation<Change<T>>) -> bool {
    matches!(op.split, Some(SplitPart::Waits | SplitPart::Cut))
}

/// Drop `op`, which did not arrive, where something you said later is all that counts by
/// now. Whether it was.
pub(super) fn drop_if_over<T: Waits>(tx: &Connection, op: &Operation<Change<T>>) -> DbResult<bool> {
    let ops: Vec<Operation<Change<T>>> = journal::of_item(tx, &op.account, &op.list, &op.item)?;
    let mut later = ops.iter().skip_while(|one| one.id != op.id).skip(1);
    let is_over = !is_halfway(op)
        && later.any(|later| {
            later.state.is_open() && !later.taken_back && is_over_with(op.kind, later.kind)
        });
    if is_over {
        go_on_without(tx, op)?;
        journal::remove(tx, &op.id)?;
    }
    Ok(is_over)
}

/// Keep the save `next` of an item of which the changes `open` have not arrived,
/// the oldest first. It is one with the last of them where nothing of that was
/// sent, and comes after it otherwise. The change it is part of from here on; `None`
/// where nothing of it is left to send.
pub(super) fn keep_behind<T: Waits>(
    tx: &Connection,
    row: &T,
    open: &[&Operation<Change<T>>],
    next: Next<T>,
    joins: Joins<T>,
    now: i64,
) -> DbResult<Option<String>> {
    let Some((last, earlier)) = open.split_last() else {
        return Ok(None);
    };
    let kind = match &next {
        Next::Edit(_) => None,
        Next::Own(own) => Some(own.kind()),
        Next::Delete => Some(Change::deletion(row.clone()).kind()),
    };
    // One that was sent may have arrived ([`drop_if_over`]).
    let is_over = |op: &&&Operation<Change<T>>| {
        let was_sent = op.state == OperationState::Sending || op.unsure;
        !was_sent && !is_halfway(op) && kind.is_some_and(|kind| is_over_with(op.kind, kind))
    };
    if let Some(over) = earlier.iter().find(is_over) {
        go_on_without(tx, over)?;
        journal::remove(tx, &over.id)?;
        let ops: Vec<Operation<Change<T>>> =
            journal::of_item(tx, &over.account, &over.list, &over.item)?;
        let open: Vec<_> = ops.iter().filter(|op| op.state.is_open()).collect();
        return keep_behind(tx, row, &open, next, joins, now);
    }
    let mut last = Operation::clone(last);
    let keeps = !matches!(next, Next::Delete);
    if keeps {
        // Whatever becomes of a deletion before it, you want the event, and so its meeting.
        meetings::stays(tx, (&last.list, &last.item))?;
    }
    // A series that is split just now is shown whole, and a deletion means all of it.
    let seen_of = |ops: &[&Operation<Change<T>>]| {
        let is_cut = |op: &&Operation<Change<T>>| is_halfway(op) && !op.queued;
        let cut = ops.iter().position(is_cut).filter(|_| !keeps);
        laid(row, &ops[..cut.unwrap_or(ops.len())])
    };
    let joins_it = |change: &Change<T>| change.takes_in(&next);
    // Nor does a cut take anything in: it may be dropped alone.
    let apart = joins.apart || last.split.is_some_and(|part| part != SplitPart::New);
    let apart = apart || !last.change.as_ref().is_none_or(joins_it);
    if last.state == OperationState::Sending || joins.carried || last.unsure || apart {
        if last.is_deletion() && !keeps && !joins.carried {
            // One deletion is enough. The save on its way that may take this
            // one with it would not take what you say now.
            last.taken_back = false;
            last.queued = true;
            last.by_itself &= joins.by_itself;
            last.tells = joins.tells;
            last.mail = None;
            journal::put(tx, &last)?;
            return Ok(Some(last.id));
        }
        // The new change comes after it: nobody knows whether it arrives, or it is
        // to stay a change of its own.
        let current = seen_of(open);
        let change = match next {
            Next::Edit(item) => Change::edit(current, *item),
            Next::Own(own) => Some(own.made_from(current)).filter(Change::changes_something),
            Next::Delete => Some(Change::deletion(current)),
        };
        // Deleted once more while another save may take the deletion along, the
        // new one counts alone: nobody is asked about the one before.
        if keeps || last.is_deletion() {
            take_back(tx, open, now)?;
        }
        let Some(change) = change else {
            return Ok(None);
        };
        let mut op = Operation::new(&last.account, &last.list, &last.item, change, now);
        op.made_for = joins.made_for;
        op.by_itself = joins.by_itself;
        op.tells = joins.tells;
        op.after = Some(last.id);
        journal::put(tx, &op)?;
        return Ok(Some(op.id));
    }
    let below = seen_of(earlier);
    let change = last.change.clone().map(|change| match &joins.again {
        Some(again) => change.without(again),
        None => change,
    });
    let change = change.and_then(|change| change.joined(&below, next));
    if keeps {
        take_back(tx, earlier, now)?;
    }
    match change {
        None => {
            journal::remove(tx, &last.id)?;
            Ok(None)
        }
        Some(change) => {
            // Guests who were to be told of one edit hear of both. A deletion and an edit
            // have nothing of one another.
            last.tells = joins.tells || (last.tells && keeps && !last.is_deletion());
            // Nothing of an edit is left in a deletion: that is of whoever deletes.
            last.by_itself = joins.by_itself && (last.by_itself || !(keeps || last.is_deletion()));
            last.set_change(change);
            // It is another change than the one you agreed to.
            last.mail = None;
            if !last.state.is_open() {
                last.made_for = joins.made_for;
            }
            let asked = last.since.filter(|_| last.asks_about_the_original());
            let announced = last.announced;
            last.start_over(now);
            if asked.is_some() {
                // That says nothing of what you were asked.
                last.ask(now);
                (last.since, last.announced) = (asked, announced);
            }
            journal::put(tx, &last)?;
            Ok(Some(last.id))
        }
    }
}

impl Operations {
    /// Whether nothing holds what is saved of `subject` in `account` just now.
    pub(crate) fn sends_at_once(&self, subject: Subject, account: &str) -> bool {
        let now = now_ms();
        let lane = self.db.with_read_conn(|c| journal::lane(c, account));
        self.told_to_wait(account, subject, now).is_none()
            && lane.is_ok_and(|lane| !lane.keeps_saves(now))
    }

    /// Keep the save `next` of an item, `row` at its provider, that has no change
    /// waiting. `None` where there is nothing to keep, as it changes nothing.
    pub(super) fn keep_first<T: Waits>(
        &self,
        tx: &Connection,
        (account, list): (&str, &str),
        row: T,
        next: Next<T>,
        Meant { by, tells }: Meant,
        gated: bool,
    ) -> DbResult<Option<First<T>>> {
        let now = now_ms();
        let held = gated || journal::lane(tx, account)?.keeps_saves(now);
        let change = match next {
            Next::Edit(target) => Change::edit(row.clone(), *target),
            Next::Own(own) => Some(*own).filter(Change::changes_something),
            Next::Delete => Some(Change::deletion(row.clone())),
        };
        let change = match change {
            Some(change) => change,
            // Saved without a change. Sent it would only meet the provider that is
            // held.
            None if held => return Ok(Some(First::Waits((Box::new(row), None)))),
            None => return Ok(None),
        };
        let item = T::key(tx, (account, list), row.id())?;
        let mut op = Operation::new(account, list, &item, change, now);
        op.made_for = self.account_state(tx, account)?;
        op.by_itself = by == SavedBy::Aperio;
        op.tells = tells;
        if held {
            journal::put(tx, &op)?;
            let ops = journal::of_item(tx, account, list, &item)?;
            let shown = Box::new(shown(row, &ops));
            return Ok(Some(First::Waits((shown, Some(op.id)))));
        }
        let mut flight = self.flight(&op.id);
        flight.by = by;
        op.queued = false;
        op.send_by(&self.holder);
        journal::put(tx, &op)?;
        Ok(Some(First::Goes(Box::new(flight))))
    }

    /// Decide what the save `next` of the item `id` does, and keep it. `before` is
    /// the item as the surface showed it, for an edit. Where the journal cannot be used,
    /// or has a change of the item only you can decide about, the save goes out as ever.
    ///
    /// A conflict where what you change has another value by now, in a change that
    /// waits or at the provider under one. What Aperio deletes by itself while something
    /// stands below it waits for the run, which says what becomes of it once it read what is
    /// below it now. Where that cannot wait, it is refused.
    pub(crate) fn begin_item<T: Waits>(
        &self,
        account: &str,
        list: &str,
        id: &str,
        next: Next<T>,
        before: Option<&T>,
        how: Meant,
    ) -> Result<ItemBegun<T>, Error> {
        let gated = self.told_to_wait(account, T::SUBJECT, now_ms()).is_some();
        let asks = matches!(next, Next::Delete) && how.by == SavedBy::Aperio;
        let tells = how.tells;
        let begun = self.db.with_immediate_tx(|tx| {
            let place = (account, list);
            let item = T::key(tx, place, id)?;
            if asks {
                self.not_sent_from_here::<T>(tx, place, &item)?;
            }
            let below = asks && T::has_below(tx, place, &item)?;
            let save = ItemSave {
                next,
                before,
                how,
                gated: gated || below,
            };
            Ok(match self.keep_item(tx, (account, list, id), save)? {
                Ok(None) if below => Err(subtasks_below()),
                kept => kept,
            })
        });
        let begun = begun.unwrap_or_else(|err| {
            tracing::warn!(account, %err, "a change could not be kept; it is sent at once");
            Ok(None)
        })?;
        if matches!(begun, Some(ItemBegun::Waits(_))) {
            self.list_changed();
            self.wake.notify_one();
        }
        Ok(begun.unwrap_or_else(|| ItemBegun::Goes {
            sent: self.item_outside::<T>(account, list, id, tells),
            edit: None,
        }))
    }

    /// A save of the item `id` that goes out as ever, as it cannot wait. `tells`: the guests
    /// of an event are to be told.
    pub(crate) fn item_outside<T: Waits>(
        &self,
        account: &str,
        list: &str,
        id: &str,
        tells: bool,
    ) -> ItemSent {
        ItemSent {
            account: account.to_owned(),
            list: list.to_owned(),
            item: key_of(T::SUBJECT, id),
            kept: None,
            tells,
        }
    }

    /// The last change that may still arrive, among those a view shows, of the item `id`,
    /// of its parts or of what it is a part of ([`whole_of`]). Where the item `keeps` its
    /// parts, what is to take the place of one comes before all of them: that part goes
    /// once it stands.
    fn last_open<T: Waits>(
        &self,
        account: &str,
        list: &str,
        id: &str,
        keeps: bool,
    ) -> DbResult<Option<Operation<Change<T>>>> {
        self.db.with_read_conn(|c| {
            let item = T::key(c, (account, list), id)?;
            let made_for = self.account_state(c, account)?;
            let mut ops: Vec<Operation<Change<T>>> = match whole_of(T::SUBJECT, &item) {
                Some(whole) => journal::of_item(c, account, list, whole)?,
                None => Vec::new(),
            };
            ops.extend(journal::of_item(c, account, list, &item)?);
            ops.extend(T::of_parts(c, account, list, &item)?);
            ops.retain(|op| op.state.is_open() && !op.cannot_be_joined(&made_for));
            if keeps {
                ops.extend(self.creations_for_parts::<T>(c, (account, list), &item)?);
            }
            Ok(ops.pop())
        })
    }

    /// Whether a change of the item `id` waits, or is on its way, or one that has to
    /// arrive with it ([`Self::last_open`]).
    pub(crate) fn has_waiting<T: Waits>(
        &self,
        account: &str,
        list: &str,
        id: &str,
        keeps: bool,
    ) -> bool {
        let last = self.last_open::<T>(account, list, id, keeps);
        last.unwrap_or_else(|err| {
            tracing::warn!(account, %err, "the changes that wait could not be read");
            None
        })
        .is_some()
    }

    /// What waits for the item `id` goes out now, before a save of it that cannot
    /// wait: that one was made over it. With `keeps`, the save of an item that stays, a
    /// deletion does not go out but is taken back. The same for its parts and for what it
    /// is a part of. An error where some of it still waits. Whoever asks does not hold the
    /// item's turn.
    pub(crate) async fn send_first<T: Waits>(
        self: &Arc<Self>,
        account: &str,
        list: &str,
        id: &str,
        keeps: bool,
    ) -> cal_core::Result<()> {
        let unread = |err| Error::Internal(format!("the changes that wait: {err}"));
        if keeps {
            let called_off = self.db.with_immediate_tx(|tx| {
                let item = T::key(tx, (account, list), id)?;
                let whole = match whole_of(T::SUBJECT, &item) {
                    Some(whole) => call_off::<T>(tx, account, list, whole)?,
                    None => false,
                };
                Ok(call_off::<T>(tx, account, list, &item)? || whole)
            });
            if called_off.map_err(unread)? {
                self.list_changed();
            }
        }
        self.send_all(|| {
            self.last_open::<T>(account, list, id, keeps)
                .map_err(unread)
        })
        .await
    }

    /// What is to take the place of parts of the item `id` is created now, before that moves
    /// somewhere else as it is shown: without those. An error where one still waits; it may
    /// be turned away, and is to be a part again then. Whoever asks does not hold the item's
    /// turn.
    pub(crate) async fn create_parts_first<T: Waits>(
        self: &Arc<Self>,
        account: &str,
        list: &str,
        id: &str,
    ) -> cal_core::Result<()> {
        let last = || {
            let last = self.db.with_read_conn(|c| {
                let item = T::key(c, (account, list), id)?;
                let news = self.creations_for_parts::<T>(c, (account, list), &item);
                news.map(|mut news| news.pop())
            });
            last.map_err(|err| Error::Internal(format!("the changes that wait: {err}")))
        };
        self.send_all(last).await?;
        self.no_part_waits::<T>((account, list), id)
    }

    /// An error where what is to take the place of a part of the item `id` still waits,
    /// though what waits was sent ([`Self::send_first`], [`Self::create_parts_first`]): made
    /// for an account that is another one by now, it goes out for nobody.
    pub(crate) fn no_part_waits<T: Waits>(
        &self,
        place: (&str, &str),
        id: &str,
    ) -> cal_core::Result<()> {
        match self.replaced_parts::<T>(place, id, true)?.is_empty() {
            true => Ok(()),
            false => Err(held_up(None, OperationState::Waiting)),
        }
    }

    /// The parts of the item `id` whose place a new item was to take ([`replaced::parts_of`]).
    pub(crate) fn replaced_parts<T: Waits>(
        &self,
        (account, list): (&str, &str),
        id: &str,
        comes: bool,
    ) -> cal_core::Result<Vec<String>> {
        let found = self.db.with_read_conn(|c| {
            let item = T::key(c, (account, list), id)?;
            replaced::parts_of::<T>(c, (account, list), &item, comes)
        });
        found.map_err(|err| Error::Internal(format!("what new items replace: {err}")))
    }

    /// The changes that may still create what takes the place of a part of `item`.
    fn creations_for_parts<T: Waits>(
        &self,
        c: &Connection,
        place: (&str, &str),
        item: &str,
    ) -> DbResult<Vec<Operation<Change<T>>>> {
        let mut found = Vec::new();
        for new in replaced::creations_for_parts_of::<T>(c, place, item)? {
            // It may be created in another account.
            if !new.cannot_be_joined(&self.account_state(c, &new.account)?) {
                found.push(new);
            }
        }
        Ok(found)
    }

    /// Send each change that `last` names, until it names none. An error where one of them
    /// still waits, or was to create what takes the place of a part and was turned away:
    /// that is a part again, and whoever asks knows the item without it.
    async fn send_all<T: Waits>(
        self: &Arc<Self>,
        last: impl Fn() -> cal_core::Result<Option<Operation<Change<T>>>>,
    ) -> cal_core::Result<()> {
        let mut sent = HashSet::new();
        let op = loop {
            let Some(op) = last()? else {
                return Ok(());
            };
            if !sent.insert(op.id.clone()) {
                break op;
            }
            self.run(Run::Operation(op.id.clone())).await;
            let now: DbResult<_> = self.db.with_read_conn(|c| {
                let takes = !replaced::places_of(c, &op.id)?.is_empty();
                Ok(journal::get::<Change<T>>(c, &op.id)?.filter(|_| takes))
            });
            let now = now.map_err(|err| Error::Internal(format!("what became of it: {err}")))?;
            let stays =
                |op: &Operation<_>| op.state.is_open() || op.state == OperationState::Landed;
            if let Some(op) = now.filter(|op| !stays(op)) {
                return Err(held_up(op.last_error, op.state));
            }
        };
        let lane = self.db.with_read_conn(|c| journal::lane(c, &op.account));
        let why = op.last_error.or(lane.ok().and_then(|lane| lane.last_error));
        let is_held = op.state == OperationState::Waiting && !op.unsure;
        Err(held_up(why.filter(|_| is_held), op.state))
    }

    /// The change `op` of the item `id`, which is what you just saved, and mails somebody:
    /// they are to hear of it with the save itself, so it goes out at once, after what
    /// waited before it. `false` where it mails nobody (`tells`: its guests are to be
    /// told), or something holds the account: you are asked then before any mail goes out,
    /// as you are where what waited before it mails somebody. An error where it was turned
    /// away. Whoever asks does not hold the item's turn.
    pub(crate) async fn send_with_mail<T: Waits>(
        self: &Arc<Self>,
        (account, list, id): (&str, &str, &str),
        op: &str,
        tells: bool,
    ) -> cal_core::Result<bool> {
        let unread = |err| Error::Internal(format!("the changes that wait: {err}"));
        let mails = self.mails_now::<T>((account, list, id), op, tells);
        if !mails.map_err(unread)? {
            return Ok(false);
        }
        // The save itself says what became of it.
        let _asked = Note::take(&self.asked, vec![op.to_owned()]);
        let _agreed = Note::take(&self.agreed, vec![op.to_owned()]);
        self.run(Run::Operation(op.to_owned())).await;
        let now = self.db.with_immediate_tx(|tx| {
            let now = journal::get::<Change<T>>(tx, op)?;
            if now.as_ref().is_some_and(|now| now.state.is_news()) {
                journal::told(tx, op)?;
            }
            Ok(now)
        });
        self.list_changed();
        let refused = |op: &Operation<Change<T>>| op.state == OperationState::Refused;
        match now.map_err(unread)?.filter(refused) {
            Some(Operation {
                last_error: Some(err),
                ..
            }) => Err(err.into()),
            _ => Ok(true),
        }
    }

    /// Whether the save that is the latest part of the change `op` of the item `id` mails
    /// somebody (`tells`: its guests are to be told) and may go out now. One that mails
    /// nobody is no word for the mail of what waited before it.
    fn mails_now<T: Waits>(
        &self,
        (account, list, id): (&str, &str, &str),
        op: &str,
        tells: bool,
    ) -> DbResult<bool> {
        let now = now_ms();
        // The new part of a series goes out only where the old one can be cut next.
        let old = self.db.with_read_conn(|c| {
            let op: Option<Operation<Change<T>>> = journal::get(c, op)?;
            let old = op.map(|op| split::old_series(c, &op)).transpose()?;
            DbResult::Ok(old.flatten())
        })?;
        let old = old.as_ref().map(|old| old.account_id.as_str());
        let accounts: Vec<_> = std::iter::once(account).chain(old).collect();
        let is_held = |it: &&str| self.told_to_wait(it, T::SUBJECT, now).is_some();
        if accounts.iter().any(is_held) {
            return Ok(false);
        }
        self.db.with_read_conn(|c| {
            for account in &accounts {
                if journal::lane(c, account)?.keeps_saves(now) {
                    return Ok(false);
                }
            }
            let goes =
                |op: &Operation<Change<T>>| op.state == OperationState::Waiting && !op.taken_back;
            let op = journal::get(c, op)?.filter(goes);
            let row = T::row(c, account, list, id)?;
            let Some((op, row)) = op.zip(row) else {
                return Ok(false);
            };
            Ok(op.mailed(c, &row, tells)?.is_some())
        })
    }

    /// The item `id` stands somewhere else now, as it was shown here: nothing of what
    /// waited for it is left to send. What was turned away was not shown, and stays in the
    /// list.
    pub(crate) fn item_left<T: Waits>(&self, account: &str, list: &str, id: &str) {
        let item = key_of(T::SUBJECT, id);
        let ended = self.db.with_immediate_tx(|tx| {
            self.end::<T>(tx, account, list, &item, OperationState::is_open)
        });
        match ended {
            Ok(true) => self.list_changed(),
            Ok(false) => {}
            Err(err) => {
                tracing::warn!(account, %err, "the changes of a moved item could not be ended");
            }
        }
    }

    /// End every change of `item` and its parts made for the account as it is now. Whether
    /// there was one.
    fn end_all<T: Waits>(
        &self,
        tx: &Connection,
        account: &str,
        list: &str,
        item: &str,
    ) -> DbResult<bool> {
        self.end::<T>(tx, account, list, item, |state| {
            state != OperationState::Landed
        })
    }

    /// [`Self::end_all`], but only those whose state `ends`.
    fn end<T: Waits>(
        &self,
        tx: &Connection,
        account: &str,
        list: &str,
        item: &str,
        ends: impl Fn(OperationState) -> bool,
    ) -> DbResult<bool> {
        let made_for = self.account_state(tx, account)?;
        let mut ops = journal::of_item::<Change<T>>(tx, account, list, item)?;
        ops.extend(T::of_parts(tx, account, list, item)?);
        ops.retain(|op| op.made_for == made_for && ends(op.state));
        for op in &ops {
            journal::remove(tx, &op.id)?;
        }
        Ok(!ops.is_empty())
    }

    /// Keep the save `item`, made from `before`, of an item of the container `place`
    /// (account and list), which waits in any case. `false` where it cannot.
    pub(super) fn keep_edit<T: Waits>(
        &self,
        tx: &Connection,
        (account, list): (&str, &str),
        item: &T,
        before: &T,
    ) -> DbResult<Result<bool, Error>> {
        let save = ItemSave {
            next: Next::Edit(Box::new(item.clone())),
            before: Some(before),
            how: Meant::default(),
            gated: true,
        };
        let kept = self.keep_item(tx, (account, list, item.id()), save)?;
        Ok(kept.map(|kept| kept.is_some()))
    }

    /// [`Self::begin_item`]; `None` for a save that cannot wait.
    fn keep_item<T: Waits>(
        &self,
        tx: &Connection,
        (account, list, id): (&str, &str, &str),
        save: ItemSave<'_, T>,
    ) -> DbResult<Result<Option<ItemBegun<T>>, Error>> {
        let ItemSave {
            next,
            before,
            how,
            mut gated,
        } = save;
        // Without the provider's copy there is nothing to compare with later.
        let Some(row) = T::row(tx, account, list, id)? else {
            return Ok(Ok(None));
        };
        let item = &T::key(tx, (account, list), row.id())?;
        let mut ops: Vec<Operation<Change<T>>> = journal::of_item(tx, account, list, item)?;
        let whole = whole_of(T::SUBJECT, item);
        let of_whole: Vec<Operation<Change<T>>> = match whole {
            Some(whole) => journal::of_item(tx, account, list, whole)?,
            None => Vec::new(),
        };
        let made_for = self.account_state(tx, account)?;
        let anew = tried_anew(&mut ops, &made_for, now_ms());
        let mut all = ops.iter().chain(&of_whole);
        if all.any(|op| op.cannot_be_joined(&made_for)) {
            return Ok(Ok(None));
        }
        let open: Vec<_> = ops.iter().filter(|op| op.state.is_open()).collect();
        let current = laid(&row, &open);
        let place = (account, list);
        let mut says_something = true;
        let next = match next {
            Next::Edit(edit) => {
                // Of a new one nobody else says anything.
                let is_seen = is_own_name(id)
                    || (edit.version().is_some() && edit.version() == row.version());
                let seen = before.or(is_seen.then_some(&current));
                let Some(seen) = seen else {
                    return Ok(Ok(None));
                };
                let change = Change::edit(seen.clone(), T::clone(&edit));
                let fields = change.as_ref().map_or(&[][..], |change| &change.fields);
                if !T::can_wait(tx, place, &row, Some((&edit, fields)))? {
                    return Ok(Ok(None));
                }
                match change.map(|change| change.remaining(Some(&current))) {
                    Some(Remaining::Send(over)) => Next::Edit(over),
                    // Only the provider knows whether it still has that.
                    Some(Remaining::Ask(_) | Remaining::Gone) if open.is_empty() => {
                        return Ok(Ok(None));
                    }
                    Some(Remaining::Ask(_) | Remaining::Gone) => {
                        let changed = "what you change was changed since you opened it";
                        return Ok(Err(Error::Conflict(changed.into())));
                    }
                    Some(Remaining::Nothing) | None => {
                        says_something = false;
                        Next::Edit(Box::new(current))
                    }
                }
            }
            Next::Own(own) if T::can_wait(tx, place, &row, None)? => {
                Next::Own(Box::new(own.made_from(current)))
            }
            Next::Delete if T::can_wait(tx, place, &row, None)? => Next::Delete,
            Next::Own(_) | Next::Delete => return Ok(Ok(None)),
        };
        if let Some(whole) = whole {
            // Kept, an occurrence keeps its series.
            if !matches!(next, Next::Delete) {
                call_off::<T>(tx, account, list, whole)?;
            }
            // It goes after what waits of that.
            let ops: Vec<Operation<Change<T>>> = journal::of_item(tx, account, list, whole)?;
            gated |= ops.iter().any(|op| op.state.is_open());
        }
        if open.is_empty() {
            let edit = match &next {
                Next::Edit(edit) => Some(Box::new((T::clone(edit), row.clone()))),
                Next::Own(own) => Some(Box::new((own.over(&row), row.clone()))),
                Next::Delete => None,
            };
            let first = self.keep_first(tx, place, row.clone(), next, how, gated)?;
            if first.is_none() {
                // Saved without a change it would only send what waits of its parts first,
                // which nobody asked for.
                let parts = T::of_parts(tx, account, list, item)?;
                let waits = parts.iter().any(|part| part.state.is_open());
                return Ok(Ok(waits.then(|| ItemBegun::Waits((Box::new(row), None)))));
            }
            return Ok(Ok(first.map(|first| match first {
                First::Waits(shown) => ItemBegun::Waits(shown),
                First::Goes(flight) => ItemBegun::Goes {
                    sent: ItemSent {
                        account: account.to_owned(),
                        list: list.to_owned(),
                        item: item.to_owned(),
                        kept: Some(flight),
                        tells: how.tells,
                    },
                    edit,
                },
            })));
        }
        let joins = Joins {
            made_for,
            by_itself: how.by == SavedBy::Aperio,
            tells: how.tells,
            carried: false,
            apart: false,
            again: None,
        };
        if let Some(op) = &anew {
            if split::is_kept_by(tx, &op.id)?.is_some() {
                return Ok(Err(still_to_come()));
            }
            journal::put(tx, op)?;
            split::tried_again(tx, &op.id, now_ms())?;
        }
        let change = keep_behind(tx, &row, &open, next, joins, now_ms())?;
        let ops = journal::of_item(tx, account, list, item)?;
        // What is still to be created is what you just made of it.
        let row = T::row(tx, account, list, id)?.unwrap_or(row);
        let shown = Box::new(shown(row, &ops));
        // Saved as it is shown, it is no word for what waits already.
        let change = change.filter(|_| says_something);
        Ok(Ok(Some(ItemBegun::Waits((shown, change)))))
    }

    /// The save `sent` arrived: the store takes `row`, the provider's answer
    /// (`None`: the item is gone), and the change ends.
    pub(crate) fn item_saved<T: Waits>(&self, sent: &ItemSent, row: Option<&T>) {
        let now = now_ms();
        let (scope, account, list) = (scope_of(T::SUBJECT), &sent.account, &sent.list);
        let done = self.cache.changing(scope, account, list, |tx| {
            // Whoever took it for lost meanwhile need not look any more.
            let kept = match &sent.kept {
                Some(flight) => journal::get::<Change<T>>(tx, &flight.id)?,
                None => None,
            };
            let kept = kept.filter(|op| op.state.is_open());
            // Another server by now, where the same ids name something else.
            let another = match &kept {
                Some(op) => op.made_for != self.account_state(tx, account)?,
                None => false,
            };
            let mut created = false;
            if !another {
                let place = (account.as_str(), list.as_str(), sent.item.as_str());
                created = arrived_after_all::<T>(tx, place, row.is_none(), now)?;
                if let (None, Some(row)) = (&sent.kept, row) {
                    T::is_saved(tx, place, row, sent.tells)?;
                }
                put_or_drop(tx, account, list, &sent.item, row)?;
                created |= self.keep_undone(tx, (account, list), (row, kept.as_ref()), now)?;
                clear_lane(tx, account, Some(family(T::SUBJECT)))?;
            }
            let is_listed = |tx: &Connection| -> DbResult<bool> {
                let ops = journal::of_item::<Change<T>>(tx, account, list, &sent.item)?;
                Ok(ops.iter().any(|op| op.queued))
            };
            let waited = is_listed(tx)?;
            if let Some(op) = kept {
                landed(tx, op, row, now)?;
            } else if row.is_none() && !another {
                // Nothing is left to change.
                T::is_gone(tx, (account, list, &sent.item), now)?;
                self.end_all::<T>(tx, account, list, &sent.item)?;
            }
            Ok(created || waited || is_listed(tx)?)
        });
        match done {
            Ok(true) => self.list_changed(),
            Ok(false) => {}
            Err(err) => {
                tracing::warn!(account, %err, "a save could not be kept; its container is read again");
                let _ = self.cache.invalidate(account, scope, list);
            }
        }
        self.wake.notify_one();
    }

    /// What its provider left undone of a save it answered with `row`, that of the change
    /// `saved` where one was kept, waits from here on, as if you had just asked for it
    /// ([`Waits::left_undone`]). Whether there was something.
    pub(super) fn keep_undone<T: Waits>(
        &self,
        tx: &Connection,
        (account, list): (&str, &str),
        (row, saved): (Option<&T>, Option<&Operation<Change<T>>>),
        now: i64,
    ) -> DbResult<bool> {
        let mut kept = false;
        let left = row.map(|row| row.left_undone(saved));
        for undone in left.unwrap_or_default() {
            let key = T::key(tx, (account, list), undone.item.id())?;
            let waiting = journal::of_item::<Change<T>>(tx, account, list, &key)?;
            let is_other = |op: &Operation<_>| saved.is_none_or(|saved| saved.id != op.id);
            if waiting.iter().any(|op| op.state.is_open() && is_other(op)) {
                continue;
            }
            let deletion = Change::deletion(undone.item);
            let mut op = Operation::new(account, list, &key, deletion, now);
            op.made_for = self.account_state(tx, account)?;
            op.tells = undone.tells;
            op.mail = undone.is_agreed.then_some(MailConsent::Given);
            journal::put(tx, &op)?;
            kept = true;
        }
        Ok(kept)
    }

    /// [`Self::keep_undone`] for a save no change was kept for, whose container is read
    /// again.
    pub(crate) fn finish_later<T: Waits>(&self, account: &str, list: &str, row: &T) {
        let kept = self.db.with_immediate_tx(|tx| {
            self.keep_undone(tx, (account, list), (Some(row), None), now_ms())
        });
        match kept {
            Ok(true) => {
                self.list_changed();
                self.wake.notify_one();
            }
            Ok(false) => {}
            Err(err) => {
                tracing::warn!(account, %err, "what a save left undone could not be kept");
            }
        }
    }

    /// The save `sent` failed with `err`. `Some`, the item as it is shown from here
    /// on, where it waits now, or stays in the list as turned away because nobody is
    /// told of it ([`SavedBy::is_told`]); `None` where it failed as ever.
    pub(crate) fn item_failed<T: Waits>(&self, sent: &ItemSent, err: &Error) -> Option<T> {
        let (account, list) = (&sent.account, &sent.list);
        if err.landed() != Landed::Never {
            self.unsettle(account, list);
            // What arrived of it is not in the store, and a read under way may miss it.
            let _ = self.cache.invalidate(account, scope_of(T::SUBJECT), list);
        }
        let flight = sent.kept.as_ref()?;
        let now = now_ms();
        let waits = self.db.with_immediate_tx(|tx| {
            let op = journal::get::<Change<T>>(tx, &flight.id)?;
            let Some(op) = op.filter(|op| op.state.is_open()) else {
                return Ok(None);
            };
            // Another running Aperio may have taken it for lost: it still waits.
            if op.is_sent_by(&self.holder) {
                if flight.by.is_told() && !can_wait(op.kind, err) {
                    split::new_part_dropped(tx, &op.id)?;
                    go_on_without(tx, &op)?;
                    journal::remove(tx, &op.id)?;
                    return Ok(None);
                }
                self.settle(tx, op, err, now)?;
                // The move says itself that its original was turned away.
                let now: Option<Operation<Change<T>>> = journal::get(tx, &flight.id)?;
                let refused = |op: &Operation<_>| op.state == OperationState::Refused;
                if now.is_some_and(|op| op.is_of_a_move() && refused(&op)) {
                    journal::told(tx, &flight.id)?;
                }
            }
            let Some(row) = T::row(tx, account, list, &sent.item)? else {
                return Ok(None);
            };
            let ops = journal::of_item(tx, account, list, &sent.item)?;
            Ok(Some(shown(row, &ops)))
        });
        let waits = waits.unwrap_or_else(|kept| {
            tracing::warn!(account, err = %kept, "a failed save could not be kept; it says so");
            None
        });
        self.list_changed();
        self.wake.notify_one();
        waits
    }
}

impl<C> Operation<C> {
    /// Whether no other change can be one with it, or come after it: this build
    /// cannot read it, or it was made for another account than the one that is
    /// `made_for` now.
    pub(super) fn cannot_be_joined(&self, made_for: &Option<String>) -> bool {
        self.change.is_none() || (self.state.is_open() && self.made_for != *made_for)
    }
}

/// What a save says that is not sent, as the change before it stopped in `state`, for `why`.
/// The save itself changed nothing, whatever became of the one before.
fn held_up(why: Option<WriteError>, state: OperationState) -> Error {
    let why = why.map(Error::from);
    let why = why.filter(|err| err.landed() == Landed::Never);
    let (class, waits) = (ErrorClass::Conflict, WriteRefusal::EarlierChangeWaits);
    why.unwrap_or_else(|| Error::refused(class, waits, state.word()))
}

#[cfg(test)]
#[path = "items_tests.rs"]
mod tests;
