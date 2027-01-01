//! What you create while its provider cannot take it, or nobody knows whether it did
//! (stage 7 of the pending changes, `DESIGN-write-operations.md` §9.5).
//!
//! Until its provider has it, Aperio names the item itself ([`own_name`]). It stands in
//! the journal alone and is shown from there ([`super::WaitingChanges::laid_over`]). What
//! you change of it before it goes out is part of it; what you change while it may be on
//! its way comes after it, like every other change.
//!
//! Once it stands, its container is read, and the row found there takes its place: what
//! was saved over it goes on with that one, and what hangs on it (a subtask) goes out
//! after it. Where the answer got lost, it is looked for among what is there of its name
//! and was not there before. The name alone never says that it is the same.

use cal_core::attendee::MailTo;
use cal_core::operation::{
    is_own_name, kept_error, own_name, unique_part, Change, Found, Item, Next, OperationState,
    SavedBy, Subject, OF_THE_LIST,
};
use cal_core::task_diff::{completes_a_turn, TaskField};
use cal_core::{
    Contact, ContactPhoto, Error, ErrorClass, Event, NewContact, NewEvent, NewTask, Task,
    WriteError, WriteLeftover, WriteRefusal, OVERRIDE_ID_MARKER,
};
use chrono::Utc;
use rusqlite::Connection;

use super::ahead::{self, Ahead};
use super::items::{First, Meant};
use super::journal::{self, Operation};
use super::links;
use super::replaced::{self, Replaced, Replaces};
use super::runner::{Ready, Sending};
use super::split::{self, Cut};
use super::{
    are_shown, clear_lane, family, given_back, go_on_without, hangs_on, key_of, landed, shown,
    Begun, ItemBegun, ItemSent, Operations, Waits,
};
use crate::account_gate::now_ms;
use crate::cache::{native_id, task_row};
use crate::db::{DbError, DbResult};

/// Why nothing can go out about an item that is still to be created at its provider.
pub(crate) fn still_to_come() -> Error {
    let (class, why) = (ErrorClass::Conflict, WriteRefusal::EarlierChangeWaits);
    Error::refused(class, why, "it is not created yet")
}

/// What goes along with a new item that is kept.
pub(crate) struct Along<'a, T> {
    /// Its picture.
    pub photo: Option<&'a ContactPhoto>,
    /// What it is to take the place of.
    pub replaces: Option<Replaces<'a, T>>,
    /// The occurrences of a new series that differ from it.
    pub occurrences: Vec<Event>,
    /// Of a new series that goes on where another one is to end: how that ends.
    pub cut: Option<Cut<'a>>,
    /// Whether it was kept before its turn came ([`Operations::keep_ahead`]).
    pub ahead: bool,
}

impl<T> Default for Along<'_, T> {
    fn default() -> Self {
        Self {
            photo: None,
            replaces: None,
            occurrences: Vec::new(),
            cut: None,
            ahead: false,
        }
    }
}

/// What becomes of the originals once a new item stands.
enum Originals<'a> {
    /// The caller sends the deletion of its own right after.
    GoNow,
    /// Its own is the caller's to keep or to delete.
    AreTheCallers,
    /// The caller deletes its own in a while, and so it does those of this family.
    GoLater(&'a Ahead),
}

/// The creation among `ops`, the changes of one item.
pub(super) fn creation<T: Waits>(ops: &[Operation<Change<T>>]) -> Option<&Operation<Change<T>>> {
    ops.iter().find(|op| op.kind.is_new())
}

/// The item Aperio named `id`, as it is to be created; `None` where that is over, or for
/// an id of a provider.
pub(super) fn not_yet_there<T: Waits>(
    c: &Connection,
    account: &str,
    list: &str,
    id: &str,
) -> DbResult<Option<T>> {
    if !is_own_name(id) {
        return Ok(None);
    }
    let ops = journal::of_item::<Change<T>>(c, account, list, id)?;
    let new = creation(&ops).filter(|op| op.state != OperationState::Landed);
    let change = new.and_then(|op| op.change.as_ref());
    Ok(change.map(|change| change.base.clone()))
}

/// What is still to be created of `items`, each the changes of one item, as it is shown
/// beside `rows`, the provider's: the oldest first, and none that stands whole among them.
pub(super) fn shown_beside<'a, T: Waits + 'a>(
    items: impl IntoIterator<Item = &'a Vec<Operation<Change<T>>>>,
    rows: &[T],
) -> Vec<T> {
    let to_come = |ops: &'a Vec<Operation<Change<T>>>| {
        let op = creation(ops).filter(|op| op.state.is_open())?;
        let stands = |id: &String| rows.iter().any(|row| stands_as(row.id(), id));
        let is_there = !op.unfinished && op.stands_as.as_ref().is_some_and(stands);
        (are_shown(ops) && !is_there).then_some((op, ops))
    };
    let mut new: Vec<_> = items.into_iter().filter_map(to_come).collect();
    new.sort_by_key(|(op, _)| (op.created_at_ms, &op.id));
    let new = new.into_iter().filter_map(|(op, ops)| {
        let item = op.change.as_ref()?.base.clone();
        Some(shown(item, ops))
    });
    new.collect()
}

/// What a provider answered `created` for, among the `rows` of its container. Some spell the
/// address it is kept at otherwise there than in their answer: what comes after that says it.
pub(super) fn created_among<T: Waits>(rows: Vec<T>, created: &str) -> Option<T> {
    let is_named = |row: &T| stands_as(row.id(), created);
    let after = created.split_once('|').map(|(_, id)| id);
    let is_after = |row: &T| after.is_some_and(|id| stands_as(row.id(), id));
    let at = rows.iter().position(is_named);
    let at = at.or_else(|| rows.iter().position(is_after));
    at.and_then(|at| rows.into_iter().nth(at))
}

/// Whether the row `row` is what a provider answered `created` for: some name an item by
/// the address it is kept at as well, once it is read (`{address}|{id}`).
pub(crate) fn stands_as(row: &str, created: &str) -> bool {
    let after = row.split_once('|').map(|(_, id)| id);
    native_id(row) == native_id(created) || after == Some(created)
}

impl<T: Waits> Operation<Change<T>> {
    /// Whether no request for the new item went out that may have arrived, so that it can
    /// be dropped, or changed, here alone.
    fn is_here_alone(&self) -> bool {
        match self.state {
            OperationState::Sending => false,
            // What stands there of its name is what you are asked about.
            OperationState::Question if self.looked => true,
            _ => !self.may_stand(),
        }
    }

    /// Whether it is a creation that got no answer, and nobody knows yet what it became.
    pub(super) fn is_lost(&self) -> bool {
        self.kind.is_new() && self.unsure && self.stands_as.is_none()
    }

    /// Whether its provider said that the new item stands, though not all of it.
    fn stood_in_part(&self) -> bool {
        let leftover = self.last_error.as_ref().and_then(|err| err.leftover);
        leftover == Some(WriteLeftover::PartlySaved)
    }

    /// What is kept of `err`, for which its container could not be read. That something
    /// new stood in part stays true.
    pub(super) fn unread_for(&self, err: &Error) -> WriteError {
        let unread = kept_error(err);
        let before = self.last_error.as_ref();
        match before.filter(|_| self.kind.is_new() && self.stood_in_part()) {
            Some(before) => WriteError {
                leftover: before.leftover,
                step: before.step.clone(),
                cause: Some(Box::new(unread.clone())),
                ..unread
            },
            None => unread,
        }
    }

    /// What its provider has of the name of the new item now.
    pub(super) fn of_its_name(&self, c: &Connection) -> DbResult<Vec<T>> {
        let Some(change) = &self.change else {
            return Ok(Vec::new());
        };
        let mut rows = T::rows_like(c, (&self.account, &self.list), &change.base)?;
        rows.retain(|row| change.is_called_as(row));
        Ok(rows)
    }

    /// What the new item cannot have become, as it goes out while its provider has `rows`
    /// of its name: any of those, or what another new one became.
    pub(super) fn note_known(&mut self, c: &Connection, rows: &[T]) -> DbResult<()> {
        self.known = keys_of(rows);
        for other in journal::of_list::<Change<T>>(c, &self.account, &self.list)? {
            self.known.extend(other.stands_as);
        }
        let named = journal::own_names(c, &self.account, &self.list)?;
        self.known.extend(named.into_keys());
        self.known.sort_unstable();
        self.known.dedup();
        Ok(())
    }

    /// Whether the new item may have become `row`, whose name is its own.
    fn may_have_become(&self, row: &T) -> bool {
        !self.known.iter().any(|known| stands_as(row.id(), known))
    }
}

/// The key the new item `name` goes out with first, which names that one creation.
pub(crate) fn key_of_new(name: &str) -> Option<String> {
    unique_part(name).map(str::to_owned)
}

/// The key the new item of `op` went out with last.
pub(super) fn key_sent<T: Waits>(op: &Operation<Change<T>>) -> cal_core::Result<String> {
    let first = || key_of_new(&op.item);
    let none = || Error::Unsupported("it went out without a key".into());
    op.key.clone().or_else(first).ok_or_else(none)
}

/// The new item `op` stands as `id`: no other new one of its list became that.
pub(super) fn others_know<T: Waits>(
    tx: &Connection,
    op: &Operation<Change<T>>,
    id: &str,
) -> DbResult<()> {
    for mut other in journal::of_list::<Change<T>>(tx, &op.account, &op.list)? {
        let is_sent = other.kind.is_new() && other.state == OperationState::Sending;
        let is_out = other.is_lost() || (is_sent && other.stands_as.is_none());
        if other.id != op.id && is_out {
            other.known.push(id.to_owned());
            journal::put(tx, &other)?;
        }
    }
    Ok(())
}

/// `op` is not to be created any more, and nothing you saved over it counts. What hangs
/// on it stands on its own. What it was still to take the place of has its meeting and its
/// group again.
pub(super) fn drop_new<T: Waits>(tx: &Connection, op: &Operation<Change<T>>) -> DbResult<()> {
    let place = (op.account.as_str(), op.list.as_str());
    if let Some((list, item)) = replaced::original_by_now::<T>(tx, &op.id)? {
        links::go_back(tx, (&op.list, &op.item), (&list, &item))?;
    }
    split::new_part_dropped(tx, &op.id)?;
    for one in journal::of_item::<Change<T>>(tx, place.0, place.1, &op.item)? {
        journal::remove(tx, &one.id)?;
    }
    journal::remove(tx, &op.id)?;
    T::hangs_on_now(tx, place, &op.item, None)
}

/// What is still to be created below the new item `op`: it never went out, as no provider
/// knows yet what it is a part of.
fn never_sent_below<T: Waits>(
    tx: &Connection,
    op: &Operation<Change<T>>,
) -> DbResult<Vec<Operation<Change<T>>>> {
    let is_below = |other: &Operation<Change<T>>| {
        let new = other.change.as_ref().filter(|_| other.kind.is_new());
        new.is_some_and(|new| new.base.waits_for() == Some(op.item.as_str()))
    };
    let mut below = journal::of_list::<Change<T>>(tx, &op.account, &op.list)?;
    below.retain(is_below);
    Ok(below)
}

/// What is still to be moved below the item that `op` moves, and never went out.
pub(super) fn moves_below<T: Waits>(
    tx: &Connection,
    op: &Operation<Change<T>>,
) -> DbResult<Vec<Operation<Change<T>>>> {
    let mut moved = Vec::new();
    if replaced::original_of(tx, &op.id)?.is_some() {
        for one in never_sent_below(tx, op)? {
            if replaced::original_of(tx, &one.id)?.is_some() {
                moved.push(one);
            }
        }
    }
    Ok(moved)
}

/// [`drop_new`] as you deleted it, after all that is still to be created below it. What it
/// was to take the place of goes as well (`tells`: its guests hear of that).
fn drop_all_of<T: Waits>(tx: &Connection, op: &Operation<Change<T>>, tells: bool) -> DbResult<()> {
    let below = never_sent_below(tx, op)?;
    below
        .iter()
        .try_for_each(|one| drop_all_of(tx, one, tells))?;
    // One that was turned away left the other in its place.
    if op.state.is_open() {
        replaced::goes_too::<T>(tx, &op.id, tells, now_ms())?;
        split::ends_there(tx, &op.id)?;
    }
    drop_new(tx, op)
}

/// Your deletion of the new item `op`, where you deleted it since.
pub(super) fn deleted_since<T: Waits>(
    tx: &Connection,
    op: &Operation<Change<T>>,
) -> DbResult<Option<Operation<Change<T>>>> {
    let ops = journal::of_item::<Change<T>>(tx, &op.account, &op.list, &op.item)?;
    let last = ops.into_iter().rfind(|op| op.state.is_open());
    Ok(last.filter(|last| last.kind.is_deletion() && !last.taken_back))
}

/// [`drop_all_of`] where you deleted the item since: it did not arrive, so there is
/// nothing to delete either. Whether it was dropped.
pub(super) fn drop_new_if_over<T: Waits>(
    tx: &Connection,
    op: &Operation<Change<T>>,
) -> DbResult<bool> {
    if !op.kind.is_new() {
        return Ok(false);
    }
    let deletion = deleted_since(tx, op)?;
    if let Some(deletion) = &deletion {
        drop_all_of(tx, op, deletion.tells)?;
    }
    Ok(deletion.is_some())
}

/// `item`, which the change `op` creates, with what you saved over it since and what waits
/// for it to stand.
fn with_the_rest<T: Waits>(tx: &Connection, op: &Operation<Change<T>>, item: &T) -> DbResult<T> {
    let later = journal::of_item::<Change<T>>(tx, &op.account, &op.list, &op.item)?;
    let later = later.into_iter().filter(|later| later.id != op.id);
    let later = later.filter_map(|later| later.change);
    Ok(later.fold(item.clone(), |item, change| change.over(&item)))
}

/// The new item `op` is turned away: what you saved over it since becomes part of it, so
/// that it is tried anew as you want it. What only counts for one that stands goes on
/// waiting for it, with all that comes after that.
pub(super) fn takes_in_the_rest<T: Waits>(
    tx: &Connection,
    op: &mut Operation<Change<T>>,
) -> DbResult<()> {
    let Some(new) = &op.change else {
        return Ok(());
    };
    let mut item = new.base.clone();
    let later = journal::of_item::<Change<T>>(tx, &op.account, &op.list, &op.item)?;
    let mut later = later.into_iter().filter(|later| later.id != op.id);
    let is_part = |later: &Operation<Change<T>>| {
        let change = later.change.as_ref();
        change.is_some_and(|change| !T::needs_it_to_stand(change))
    };
    let first_left = loop {
        match later.next() {
            Some(later) if is_part(&later) => {
                item = later
                    .change
                    .map_or(item.clone(), |change| change.over(&item));
                journal::remove(tx, &later.id)?;
            }
            left => break left,
        }
    };
    if let Some(mut left) = first_left {
        left.after = Some(op.id.clone());
        journal::put(tx, &left)?;
    }
    op.set_change(Change::new_item(item));
    Ok(())
}

/// You save the new item of which `ops` are the changes: where it was turned away, it is
/// tried anew. `Some`, its creation as it is to be written down once that save is kept.
pub(super) fn tried_anew<T: Waits>(
    ops: &mut [Operation<Change<T>>],
    made_for: &Option<String>,
    now: i64,
) -> Option<Operation<Change<T>>> {
    let mut new = ops.iter_mut().filter(|op| op.kind.is_new());
    let op = new.find(|op| op.state == OperationState::Refused)?;
    op.made_for.clone_from(made_for);
    op.start_over(now);
    Some(op.clone())
}

/// The new item `op` stands at its provider, as `row` where that is known: what it takes the
/// place of is deleted, but where only that has all of it. Whoever deletes the new one by then
/// misses nothing of it.
fn original_goes<T: Waits>(
    tx: &Connection,
    op: &Operation<Change<T>>,
    row: Option<&T>,
    answered: bool,
    now: i64,
) -> DbResult<()> {
    if let Some(row) = row {
        if deleted_since(tx, op)?.is_none() && T::is_less(tx, op, row, answered)? {
            replaced::is_left_to_caller(tx, &op.id)?;
        }
    }
    replaced::goes_on::<T>(tx, &op.id, now)
}

/// The new item `op` stands at its provider, as `row` where its container has it: what was
/// saved over it goes on with that. What is `left` to tell the provider of it goes out as a
/// change of its own.
fn stands<T: Waits>(
    tx: &Connection,
    mut op: Operation<Change<T>>,
    row: Option<&T>,
    left: Option<Change<T>>,
    now: i64,
) -> DbResult<()> {
    let Some(change) = op.change.clone() else {
        return Ok(());
    };
    let (account, list, name) = (op.account.clone(), op.list.clone(), op.item.clone());
    let place = (account.as_str(), list.as_str());
    // An original that stays for what its new one was answered to be without does so whatever
    // is read later, and you are told why.
    let is_told = replaced::is_settled(tx, &op.id)?;
    original_goes(tx, &op, row, false, now)?;
    if deleted_since(tx, &op)?.is_some() {
        let below = never_sent_below(tx, &op)?;
        below
            .iter()
            .try_for_each(|one| drop_all_of(tx, one, false))?;
        // Nobody misses the picture of what you deleted.
        journal::keep_photo(tx, &op.id, None)?;
    }
    let named = op.stands_as.take();
    let id = row.map(|row| row.id().to_owned()).or(named);
    if let Some(id) = &id {
        others_know(tx, &op, id)?;
    }
    if let Some(row) = row.filter(|_| !is_told) {
        T::stands_as_told(tx, &op, row, false)?;
    }
    op.known.clear();
    op.unsure = false;
    op.unfinished = false;
    op.was_seen = false;
    op.key = None;
    op.outdated = false;
    if let Some(id) = &id {
        op.item = T::key(tx, place, id)?;
        journal::name_became(tx, &name, place, &op.item, now)?;
        for mut later in journal::of_item::<Change<T>>(tx, place.0, place.1, &name)? {
            if later.id == op.id {
                continue;
            }
            later.item.clone_from(&op.item);
            if let Some(row) = row {
                later.starts_after(&change, row);
            }
            journal::put(tx, &later)?;
        }
        T::hangs_on_now(tx, place, &name, Some(id.as_str()))?;
    }
    match left {
        Some(left) => {
            op.set_change(left);
            op.start_over(now);
            op.queued = true;
            journal::put(tx, &op)
        }
        None => landed(tx, op, row, now),
    }
}

/// Whether `row`, which something else changed just now, is what the new item `op` became,
/// whose answer got lost. `gone`: it was deleted there, or moved.
fn stands_after_all<T: Waits>(
    tx: &Connection,
    op: &Operation<Change<T>>,
    row: &T,
    gone: bool,
    now: i64,
) -> DbResult<bool> {
    // One that is on its way again is told by its answer.
    let is_lost = op.is_lost() && op.state != OperationState::Sending;
    let Some(change) = op.change.as_ref().filter(|_| is_lost) else {
        return Ok(false);
    };
    let rows = op.of_its_name(tx)?;
    let may_be = rows.iter().filter(|row| op.may_have_become(row));
    let is_it = matches!(change.found(may_be), Found::Is(found) if found.id() == row.id());
    if is_it {
        let left = change.left_of_new(row, false).filter(|_| !gone);
        if gone {
            let place = (op.account.as_str(), op.list.as_str());
            T::hangs_on_now(tx, place, &op.item, None)?;
            // Nobody misses the picture of what you deleted.
            journal::keep_photo(tx, &op.id, None)?;
        }
        stands(tx, op.clone(), Some(row), left, now)?;
    }
    Ok(is_it)
}

/// A change of the item `id` arrived, and its row is still as it was before. Where it is
/// one whose creation got no answer, that arrived too, though it may have been turned away
/// since: looked for later it would be gone, or be called something else, and come back.
/// `gone`: it is not there any more now. Whether one was found.
pub(super) fn arrived_after_all<T: Waits>(
    tx: &Connection,
    (account, list, id): (&str, &str, &str),
    gone: bool,
    now: i64,
) -> DbResult<bool> {
    let mut lost = journal::of_list::<Change<T>>(tx, account, list)?;
    lost.retain(|op| op.kind.is_new() && op.unsure);
    if lost.is_empty() {
        return Ok(false);
    }
    let Some(row) = T::row(tx, account, list, id)? else {
        return Ok(false);
    };
    let mut arrived = false;
    for op in lost {
        // The one before it may have become the row.
        if let Some(op) = journal::get::<Change<T>>(tx, &op.id)? {
            arrived |= stands_after_all(tx, &op, &row, gone, now)?;
        }
    }
    Ok(arrived)
}

/// The new item `op` stood, as its provider said, and is not where it was created any
/// more: it is over, and what you saved over it since cannot arrive.
fn went_again<T: Waits>(tx: &Connection, mut op: Operation<Change<T>>, now: i64) -> DbResult<()> {
    let place = (op.account.as_str(), op.list.as_str());
    T::hangs_on_now(tx, place, &op.item, None)?;
    op.known.clear();
    op.unsure = false;
    split::ends_there(tx, &op.id)?;
    landed(tx, op, None, now)
}

/// The name of a new item: the same one however often the same `request` asks for it.
pub(crate) fn name_for(request: Option<&str>) -> String {
    let asked = request.and_then(|id| uuid::Uuid::parse_str(id).ok());
    own_name(&asked.unwrap_or_else(uuid::Uuid::new_v4).to_string())
}

impl Operations {
    /// `new` as a task of `list` that no provider has yet, under a name of Aperio's own,
    /// the way the account will give it back. The `request` it answers names it.
    pub(crate) fn new_task(
        &self,
        account: &str,
        list: &str,
        new: NewTask,
        request: Option<&str>,
    ) -> Task {
        let task = Task {
            id: name_for(request),
            ..new.not_yet_created(list, Utc::now())
        };
        given_back(task, self.keeps_one_date(account))
    }

    /// `new` as a contact of the book `list`, as [`Self::new_task`].
    pub(crate) fn new_contact(&self, list: &str, new: NewContact) -> Contact {
        Contact {
            id: name_for(None),
            ..new.not_yet_created(list, Utc::now())
        }
    }

    /// `new` as an event of `calendar`, as [`Self::new_task`].
    pub(crate) fn new_event(&self, calendar: &str, new: NewEvent, request: Option<&str>) -> Event {
        Event {
            id: name_for(request),
            ..new.not_yet_created(calendar, Utc::now())
        }
    }

    /// Whether the new item `name` was asked for before, wherever that was: Aperio may
    /// have ended before whoever asked could hear what became of it.
    pub(crate) fn was_asked_for(&self, name: &str) -> bool {
        let known = |c: &Connection| -> DbResult<bool> {
            Ok(journal::is_kept(c, name)? || journal::place_of(c, name)?.is_some())
        };
        self.db.with_read_conn(known).unwrap_or_else(|err| {
            tracing::warn!(%err, "whether this was asked for before is unknown");
            false
        })
    }

    /// Keep that `request` got `item` of `place` (account and container), created without
    /// the journal, so that [`Self::was_asked_for`] knows it.
    pub(crate) fn answered(&self, request: Option<&str>, place: (&str, &str), item: &str) {
        if request.is_none() {
            return;
        }
        let name = name_for(request);
        let now = now_ms();
        let kept = self
            .db
            .with_immediate_tx(|tx| journal::name_became(tx, &name, place, item, now));
        if let Err(err) = kept {
            tracing::warn!(%err, "what a request got is not kept; asked again, it gets another");
        }
    }

    /// Keep that what `request` asked for goes out now, so that [`Self::is_heeded`] knows it.
    pub(crate) fn heed(&self, request: &str) {
        let kept = self
            .db
            .with_immediate_tx(|tx| journal::heed(tx, request, now_ms()));
        if let Err(err) = kept {
            tracing::warn!(%err, "a request is not kept; asked again, it counts once more");
        }
    }

    /// Whether what `request` asked for, a change of something that stands, went out before.
    /// Whatever became of it then: what waits or was turned away is in the list.
    pub(crate) fn is_heeded(&self, request: &str) -> bool {
        let heeded = |c: &Connection| journal::is_heeded(c, request);
        self.db.with_read_conn(heeded).unwrap_or_else(|err| {
            tracing::warn!(%err, "whether a request was carried out is unknown");
            false
        })
    }

    /// [`parent_in`] as the store stands now.
    pub(crate) fn parent_now(&self, account: &str, list: &str, parent: String) -> Option<String> {
        let now = |c: &Connection| parent_in(c, (account, list), &parent);
        self.db.with_read_conn(now).unwrap_or_else(|err| {
            tracing::warn!(account, %err, "what became of a new parent is unknown");
            Some(parent)
        })
    }

    /// Keep that `item` is to be created, and what goes `along`. It is sent now, unless its
    /// account is held, what it hangs on is not there yet, or what it takes the place of has
    /// to be read first. Where the journal cannot be used it goes out as ever, but for the
    /// last of these: that is an error.
    pub(crate) fn begin_new<T: Waits>(
        &self,
        account: &str,
        list: &str,
        item: T,
        along: Along<'_, T>,
        meant: Meant,
    ) -> cal_core::Result<ItemBegun<T>> {
        let Along {
            photo,
            replaces,
            occurrences,
            cut,
            ahead,
        } = along;
        let told = self.told_to_wait(account, T::SUBJECT, now_ms());
        let is_unread = cut.as_ref().is_some_and(|cut| !cut.now)
            || replaces.as_ref().is_some_and(|it| it.unread);
        let gated = told.is_some() || item.waits_for().is_some() || is_unread;
        let id = item.id().to_owned();
        let mut is_ours = true;
        let begun = self.db.with_immediate_tx(|tx| {
            let left = match ahead {
                true => ahead::has_its_turn::<T>(tx, (account, list), &id, &self.holder)?,
                false => Some(ahead::Left::default()),
            };
            let Some(left) = left else {
                is_ours = false;
                return Ok(None);
            };
            let item = item.hangs_now(tx, (account, list), None)?;
            let next = Next::Own(Box::new(Change::new_item(item.clone())));
            let first = self.keep_first(tx, (account, list), item, next, meant, gated)?;
            let op = match &first {
                Some(First::Goes(flight)) => Some(&flight.id),
                Some(First::Waits((_, op))) => op.as_ref(),
                None => None,
            };
            left.goes_to(tx, op.map(String::as_str))?;
            if let Some(op) = op.filter(|_| photo.is_some()) {
                journal::keep_photo(tx, op, photo)?;
            }
            if let Some(op) = op.filter(|_| !occurrences.is_empty()) {
                if let Some(mut op) = journal::get::<Change<T>>(tx, op)? {
                    op.occurrences.clone_from(&occurrences);
                    journal::put(tx, &op)?;
                }
            }
            if let Some((op, it)) = op.zip(replaces.as_ref()) {
                let made_for = self.account_state(tx, it.account)?;
                replaced::keep(tx, op, it, made_for)?;
            }
            if let Some((op, cut)) = op.zip(cut.as_ref()) {
                let queued = matches!(first, Some(First::Waits(_)));
                split::keep(self, tx, (op, queued), cut)?;
            }
            if let Some(First::Goes(flight)) = &first {
                if let Some(mut op) = journal::get::<Change<T>>(tx, &flight.id)? {
                    let of_its_name = op.of_its_name(tx)?;
                    op.note_known(tx, &of_its_name)?;
                    journal::put(tx, &op)?;
                }
            }
            Ok(first)
        });
        let kept = match begun {
            Ok(Some(First::Waits(shown))) => {
                self.list_changed();
                // It is not shown there any more.
                if let Some(it) = replaces {
                    self.changed(T::SUBJECT, it.account, it.list);
                }
                if let Some(it) = cut {
                    self.changed(T::SUBJECT, it.account, it.calendar);
                }
                self.wake.notify_one();
                return Ok(ItemBegun::Waits(shown));
            }
            Ok(Some(First::Goes(flight))) => Some(flight),
            Ok(None) => None,
            Err(err) => {
                tracing::warn!(account, %err, "a new item could not be kept");
                None
            }
        };
        if !is_ours {
            // Another running Aperio took it for lost, and goes on with it.
            return Err(still_to_come());
        }
        if is_unread {
            return Err(Error::unreached(
                "what it takes the place of cannot be read",
            ));
        }
        let sent = ItemSent {
            kept,
            ..self.item_outside::<T>(account, list, &id, false)
        };
        Ok(ItemBegun::Goes { sent, edit: None })
    }

    /// The new item `sent` stands at its provider as `row`. What comes back is the deletion
    /// of what it takes the place of, or the cut of the series it goes on for, where the caller
    /// is to send that now.
    pub(crate) fn new_saved<T: Waits>(&self, sent: &ItemSent, row: &T) -> Option<ItemSent> {
        self.stands_there(sent, row, &Originals::GoNow).pop()
    }

    /// [`Self::new_saved`] for a copy whose original is the caller's to keep or to delete.
    pub(crate) fn copy_saved<T: Waits>(&self, sent: &ItemSent, row: &T) {
        self.stands_there(sent, row, &Originals::AreTheCallers);
    }

    /// [`Self::new_saved`] for the copy of a task, one of the family `ahead` maybe, whose
    /// original the caller deletes in a while. What comes back is held until then: the
    /// deletions of the originals that may go now. Once it is dropped, the queue sends them.
    pub(crate) fn copy_stands(&self, sent: &ItemSent, row: &Task, ahead: &Ahead) -> Vec<ItemSent> {
        self.stands_there(sent, row, &Originals::GoLater(ahead))
    }

    /// The caller is through with the task `id` of the container, which it moved: it deleted
    /// it, or leaves it where it is, and with it what is above it, whose deletion it `held`.
    pub(crate) fn original_is_through(
        &self,
        (account, list): (&str, &str),
        id: &str,
        held: &[ItemSent],
    ) {
        let over = self.db.with_immediate_tx(|tx| {
            for flight in held.iter().filter_map(|sent| sent.kept.as_ref()) {
                let op = journal::get::<Change<Task>>(tx, &flight.id)?;
                if let Some(op) = op.filter(|op| op.is_ahead(&self.holder)) {
                    go_on_without(tx, &op)?;
                    journal::remove(tx, &op.id)?;
                }
            }
            let item = Task::key(tx, (account, list), id)?;
            self.not_sent_from_here::<Task>(tx, (account, list), &item)?;
            replaced::is_through(tx, (account, list), &item)
        });
        if let Err(err) = over {
            tracing::warn!(account, %err, "a moved task that stays may still be deleted");
        }
    }

    /// The deletion of the item kept as `item` of the container, which the caller held ahead
    /// of its turn ([`Self::copy_stands`]), is over: it has its turn now, or is not to come.
    pub(super) fn not_sent_from_here<T: Waits>(
        &self,
        tx: &Connection,
        (account, list): (&str, &str),
        item: &str,
    ) -> DbResult<()> {
        for op in journal::of_item::<Change<T>>(tx, account, list, item)? {
            if op.is_deletion() && op.by_itself && op.is_ahead(&self.holder) {
                go_on_without(tx, &op)?;
                journal::remove(tx, &op.id)?;
            }
        }
        Ok(())
    }

    fn stands_there<T: Waits>(
        &self,
        sent: &ItemSent,
        row: &T,
        originals: &Originals<'_>,
    ) -> Vec<ItemSent> {
        let now = now_ms();
        let account = sent.account.as_str();
        let done = self.db.with_immediate_tx(|tx| {
            clear_lane(tx, account, Some(family(T::SUBJECT)))?;
            let op = match &sent.kept {
                Some(flight) => journal::get::<Change<T>>(tx, &flight.id)?,
                None => None,
            };
            let Some(op) = op.filter(|op| op.state.is_open()) else {
                return Ok((false, Vec::new()));
            };
            let ops = journal::of_item::<Change<T>>(tx, &op.account, &op.list, &op.item)?;
            let is_alone = ops.len() == 1 && op.is_sent_by(&self.holder);
            let goes_later = match originals {
                Originals::GoLater(ahead) if is_alone => Some(*ahead),
                _ => None,
            };
            if !matches!(originals, Originals::GoNow) && goes_later.is_none() {
                replaced::is_left_to_caller(tx, &op.id)?;
            }
            if is_alone {
                others_know(tx, &op, row.id())?;
                // Whoever opened it while it was on its way knows it by that name.
                let place = (op.account.as_str(), op.list.as_str());
                let item = key_of(T::SUBJECT, row.id());
                journal::name_became(tx, &op.item, place, &item, now)?;
                if let Some(ahead) = goes_later {
                    // What is kept ahead below it is to stand below that.
                    T::hangs_on_now(tx, place, &op.item, Some(row.id()))?;
                    let its = |it: &Replaced<T>| ahead.has(&it.account, &it.item);
                    let gone = replaced::goes_later::<T>(tx, &op.id, &self.holder, its, now)?;
                    journal::remove(tx, &op.id)?;
                    let gone = gone.into_iter();
                    let gone = gone.map(|op| self.sends_next(op, SavedBy::Aperio));
                    return Ok((false, gone.collect()));
                }
                let original = replaced::goes_at_once::<T>(tx, &op.id, &self.holder, now)?;
                let original = original.map(|op| self.sends_next(op, SavedBy::Aperio));
                let cut = split::goes_at_once(tx, &op.id, &self.holder, now)?;
                let cut = cut.map(|op| self.sends_next(op, SavedBy::You));
                journal::remove(tx, &op.id)?;
                return Ok((false, original.or(cut).into_iter().collect()));
            }
            // What came after it, and whoever took it for lost meanwhile, goes on once
            // the list was read.
            arrived(tx, op, row, now).map(|()| (true, Vec::new()))
        });
        let (is_news, next) = done.unwrap_or_else(|err| {
            tracing::warn!(account, %err, "a created item is looked for once more");
            (false, Vec::new())
        });
        if is_news {
            self.list_changed();
        }
        self.wake.notify_one();
        next
    }

    /// The change `op`, which the caller sends as the next step.
    fn sends_next<C>(&self, op: Operation<C>, by: SavedBy) -> ItemSent {
        let mut flight = self.flight(&op.id);
        flight.by = by;
        ItemSent {
            account: op.account,
            list: op.list,
            item: op.item,
            kept: Some(Box::new(flight)),
            tells: op.tells,
        }
    }

    /// The new item `op`, now that its container was read: it goes out, or it is seen what
    /// became of it. `is_none` says that its provider was asked for its key and has none.
    pub(super) fn prepared_new<T: Waits>(
        &self,
        tx: &Connection,
        mut op: Operation<Change<T>>,
        is_none: bool,
        now: i64,
    ) -> DbResult<Ready<T>> {
        let Some(mut change) = op.change.clone() else {
            return Ok(Ready::Left);
        };
        if let Some(id) = &op.stands_as {
            let row = T::created(tx, &op.account, &op.list, id)?;
            let is_deleted = deleted_since(tx, &op)?.is_some();
            let is_gone = op.unfinished && row.is_none() && !is_deleted;
            // What it takes the place of would go, and nothing stands for it.
            let is_needed = replaced::original_of(tx, &op.id)?.is_some();
            if is_gone && (!op.was_seen || is_needed) {
                // It never was there to be seen: the try that made it took it back, and only
                // its key still tells of it. Or somebody deleted what stood of it.
                op.forget_where_it_stands();
                op.unsure = false;
                // Its provider may know what is gone by the old one.
                op.key = Some(uuid::Uuid::new_v4().simple().to_string());
                if is_needed || op.split.is_some() {
                    // Made anew, it says what became of its original meanwhile. That is read
                    // first ([`Waits::catches_up`]).
                    journal::put(tx, &op)?;
                    return Ok(Ready::Settled);
                }
            } else if !op.unfinished || row.is_none() || is_deleted {
                let row = row.as_ref();
                let left = row.and_then(|row| change.left_of_new(row, true));
                stands(tx, op, row, left, now)?;
                return Ok(Ready::Settled);
            } else {
                // It stands, and is gone on with, under the id it is read by.
                op.stands_as = row.map(|row| row.id().to_owned());
                op.was_seen = true;
            }
        }
        let mut of_its_name = op.of_its_name(tx)?;
        if op.is_lost() {
            // Where its provider was asked for its key, it is none of those.
            let is_none = is_none || T::ONLY_BY_KEY;
            let may_be = |row: &&T| !is_none && op.may_have_become(row);
            match change.found(of_its_name.iter().filter(may_be)) {
                Found::Is(row) => {
                    let left = change.left_of_new(row, false);
                    stands(tx, op, Some(row), left, now)?;
                    return Ok(Ready::Settled);
                }
                Found::Maybe | Found::No if drop_new_if_over(tx, &op)? => {
                    return Ok(Ready::Settled);
                }
                Found::Maybe => {
                    op.ask(now);
                    op.looked = true;
                    journal::put(tx, &op)?;
                    return Ok(Ready::Settled);
                }
                Found::No if op.was_seen || op.stood_in_part() => {
                    went_again(tx, op, now)?;
                    return Ok(Ready::Settled);
                }
                Found::No => {}
            }
        }
        T::starts(self, tx, &op)?;
        let kept_by = |item: T| item.kept_by(self, tx, &op.account);
        let wanted = with_the_rest(tx, &op, &change.base)?;
        if let Some(copy) = replaced::caught_up(tx, &op.id, (&change.base, &wanted), kept_by)? {
            // What is looked for later on, should the answer get lost, is what goes out now.
            change = Change::new_item(copy);
            op.set_change(change.clone());
            // It may go by another title now. What has that one already is not taken for it
            // later on.
            of_its_name = op.of_its_name(tx)?;
        }
        let mail = op.mailed(tx, &change.base, op.tells)?;
        if mail.is_some() && !self.has_word(&op) {
            op.ask_for_mail(now);
            journal::put(tx, &op)?;
            return Ok(Ready::Settled);
        }
        if mail.is_some() {
            split::cut_may_mail(tx, &op.id)?;
        }
        op.note_known(tx, &of_its_name)?;
        let in_steps = T::is_made_in_steps(&op);
        if !op.unfinished && !op.unsure && (in_steps || op.key.is_some()) {
            // Nothing stands of it. What an earlier try made was taken back, and a provider
            // may know what is gone by its key. Where an answer got lost, the key stays: by it
            // the provider can tell that it has it already.
            op.key = Some(uuid::Uuid::new_v4().simple().to_string());
        }
        // Not found by its key it may stand all the same, unless it is turned down now.
        let was_lost = op.unsure && in_steps;
        op.send_by(&self.holder);
        op.unsure |= was_lost;
        op.changed_at_ms = now;
        journal::put(tx, &op)?;
        Ok(Ready::Send(Box::new(Sending {
            kind: op.kind,
            item: change.base,
            over: None,
            tells: op.tells && mail == Some(MailTo::Guests),
            photo: T::photo(tx, &op)?,
            resumes: op.stands_as,
            key: op.key,
            occurrences: op.occurrences,
        })))
    }

    /// The id by which the task or the contact `id` goes now, where Aperio named it
    /// itself: a surface may have been open since before it stood.
    pub(crate) fn named_now<T: Waits>(&self, account: &str, list: &str, id: &str) -> String {
        if !is_own_name(id) {
            return id.to_owned();
        }
        let named = |c: &Connection| stands_by_now::<T>(c, (account, list), id);
        let named = self.db.with_read_conn(named).unwrap_or_else(|err| {
            tracing::warn!(account, %err, "what became of a new item is unknown");
            None
        });
        named.unwrap_or_else(|| id.to_owned())
    }

    /// Whether the new item `id` of `list` is still to be created. One of which nobody
    /// knows is.
    pub(crate) fn is_to_come<T: Waits>(&self, account: &str, list: &str, id: &str) -> bool {
        let row = |c: &Connection| T::row(c, account, list, id);
        self.db
            .with_read_conn(row)
            .map_or(true, |row| row.is_some())
    }

    /// Why nothing about the item `id` of `list` can go out: Aperio named it itself, and
    /// its provider knows nothing of that. `None` for one that stands.
    pub(crate) fn not_there_yet<T: Waits>(
        &self,
        account: &str,
        list: &str,
        id: &str,
    ) -> Option<Error> {
        if !is_own_name(id) {
            return None;
        }
        Some(match self.is_to_come::<T>(account, list, id) {
            true => still_to_come(),
            false => Error::NotFound("what was new is not to come any more".into()),
        })
    }

    /// You delete the new item `id` of `list`: whether that was here alone, and is over.
    /// What it was to take the place of goes with it (`tells`: its guests hear of that).
    pub(crate) fn drop_here<T: Waits>(
        &self,
        account: &str,
        list: &str,
        id: &str,
        tells: bool,
    ) -> bool {
        if !is_own_name(id) {
            return false;
        }
        let dropped = self.db.with_immediate_tx(|tx| {
            let ops = journal::of_item::<Change<T>>(tx, account, list, id)?;
            let places = match creation(&ops) {
                Some(op) => replaced::places_of(tx, &op.id)?,
                None => Vec::new(),
            };
            Ok(deleted_here(tx, &ops, tells)?.then_some(places))
        });
        let dropped = dropped.unwrap_or_else(|err: DbError| {
            tracing::warn!(account, %err, "a new item could not be dropped");
            None
        });
        let is_over = dropped.is_some();
        if let Some(places) = dropped {
            self.list_changed();
            self.changed_there(T::SUBJECT, places);
        }
        is_over
    }

    /// The picture of the new contact `id` of the book `list`, as it waits with it.
    pub(crate) fn new_photo(
        &self,
        account: &str,
        list: &str,
        id: &str,
    ) -> DbResult<Option<ContactPhoto>> {
        self.db.with_read_conn(|c| {
            let ops = journal::of_item::<Change<Contact>>(c, account, list, id)?;
            match creation(&ops) {
                Some(op) => journal::photo_of(c, &op.id),
                None => Ok(None),
            }
        })
    }

    /// `photo` is the picture of the new contact `id` of the book `list` from here on
    /// (`None`: it has none any more). Whether it could be kept: not once a request for
    /// the contact went out that may have arrived. One that was turned away is tried anew.
    pub(crate) fn keep_new_photo(
        &self,
        account: &str,
        list: &str,
        id: &str,
        photo: Option<&ContactPhoto>,
    ) -> DbResult<bool> {
        let place = (account, list, id);
        let kept = self
            .db
            .with_immediate_tx(|tx| self.put_new_photo(tx, place, photo))?;
        if kept {
            self.changed(Subject::Contact, account, list);
            self.wake.notify_one();
        }
        Ok(kept)
    }

    /// [`Self::keep_new_photo`], in one step with whatever else is done.
    fn put_new_photo(
        &self,
        tx: &Connection,
        (account, list, id): (&str, &str, &str),
        photo: Option<&ContactPhoto>,
    ) -> DbResult<bool> {
        let mut ops = journal::of_item::<Change<Contact>>(tx, account, list, id)?;
        tried_anew(&mut ops, &self.account_state(tx, account)?, now_ms());
        let new = creation(&ops).filter(|op| op.is_here_alone());
        let Some((mut op, change)) = new.and_then(|op| Some((op.clone(), op.change.clone()?)))
        else {
            return Ok(false);
        };
        journal::keep_photo(tx, &op.id, photo)?;
        op.set_change(Change::new_item(Contact {
            has_photo: photo.is_some(),
            ..change.base
        }));
        journal::put(tx, &op)?;
        Ok(true)
    }

    /// The new task `task`, saved over `before`, as it is to be in the list it goes to
    /// from the container `at` (account and list): first as it is created, then as you want
    /// it, where that is a turn you completed. `None` where a request for it went out that
    /// may have arrived, or it is not to come.
    pub(crate) fn here_alone(
        &self,
        (account, list): (&str, &str),
        task: &Task,
        before: &Task,
    ) -> Option<(Task, Task)> {
        let kept = |c: &Connection| -> DbResult<Option<(Task, Task)>> {
            let ops = journal::of_item::<Change<Task>>(c, account, list, &task.id)?;
            let new = creation(&ops).filter(|op| op.is_here_alone());
            let new = new.and_then(|op| op.change.as_ref());
            let later = ops.iter().filter(|op| !op.kind.is_new());
            let later = later.filter_map(|op| op.change.as_ref());
            Ok(new.map(|new| {
                let current = later.fold(new.base.clone(), |task, later| later.over(&task));
                (new.base.clone(), current)
            }))
        };
        let (new, current) = self.db.with_read_conn(kept).unwrap_or_else(|err| {
            tracing::warn!(account, %err, "whether a new task may be on its way is unknown");
            None
        })?;
        let edit = Change::edit(before.clone(), task.clone());
        let current = edit.map_or(current.clone(), |edit| edit.over(&current));
        let whole = in_its_list(&current, task);
        let open = match completes_a_turn(&whole, &new) {
            true => Task::with(&whole, &new, &[TaskField::Status]),
            false => whole.clone(),
        };
        Some((open, whole))
    }

    /// The new task `task`, saved over `before`, is to be created in its own list, of
    /// `account`, and not in the container `from` (account and list) any more. All that
    /// waits of it goes there in one step, so that it stands once and nothing you save
    /// meanwhile is lost. The task as it is shown from here on; `None` as in
    /// [`Self::here_alone`].
    pub(crate) fn moved_here(
        &self,
        from: (&str, &str),
        account: &str,
        (task, before): (&Task, &Task),
        by: SavedBy,
    ) -> DbResult<Option<Task>> {
        let now = now_ms();
        let one_date = self.keeps_one_date(account);
        let place = (account, task.list_id.as_str());
        let moved = self.db.with_immediate_tx(|tx| {
            let task = &task.clone().hangs_now(tx, place, None)?;
            let there = |of: &Task| given_back(in_its_list(of, task), one_date);
            let ops = journal::of_item::<Change<Task>>(tx, from.0, from.1, &task.id)?;
            let is_here = creation(&ops).is_some_and(Operation::is_here_alone);
            if !is_here || ops.iter().any(|op| op.change.is_none()) {
                return Ok(None);
            }
            Task::hangs_on_now(tx, from, &task.id, None)?;
            let ops = journal::of_item::<Change<Task>>(tx, from.0, from.1, &task.id)?;
            self.taken_along(tx, ops, place, there, now)?;
            let next = Next::Edit(Box::new(there(task)));
            let at = (place.0, place.1, task.id.as_str());
            let kept = self.keep(tx, at, &next, Some(&there(before)), by, true)?;
            Ok(Some(match kept {
                Some(Begun::Waits(shown)) => *shown,
                _ => there(task),
            }))
        })?;
        if moved.is_some() {
            self.changed(Subject::Task, from.0, from.1);
            self.wake.notify_one();
        }
        Ok(moved)
    }

    /// `ops`, all changes of a new item of which nothing may have arrived, wait for the
    /// container `place` (account and list) from here on, as `there` makes its copies fit
    /// that.
    fn taken_along<T: Waits>(
        &self,
        tx: &Connection,
        ops: Vec<Operation<Change<T>>>,
        place: (&str, &str),
        there: impl Fn(&T) -> T,
        now: i64,
    ) -> DbResult<()> {
        let made_for = self.account_state(tx, place.0)?;
        let mut before_it = None;
        for mut op in ops {
            let change = op.change.take().and_then(|change| match op.kind.is_new() {
                true => Some(Change::new_item(there(&change.base))),
                // The other account may keep a day as another field.
                false => Change::edit(there(&change.base), there(&change.over(&change.base))),
            });
            let Some(change) = change else {
                journal::remove(tx, &op.id)?;
                continue;
            };
            op.set_change(change);
            journal::goes_to(tx, &op.id, place)?;
            (op.account, op.list) = (place.0.to_owned(), place.1.to_owned());
            op.made_for.clone_from(&made_for);
            // What the other container said does not count here.
            op.known.clear();
            op.unsure = false;
            op.last_error = None;
            op.start_over(now);
            op.after = before_it.replace(op.id.clone());
            journal::put(tx, &op)?;
        }
        Ok(())
    }

    /// The new contact `contact`, saved over `before`, is to be created in its own book, of
    /// `account`, and not in the container `from` (account and book) any more, as
    /// [`Self::moved_here`]. `photo` is what the same save makes of its picture.
    pub(crate) fn new_contact_moved(
        &self,
        from: (&str, &str),
        account: &str,
        (contact, before): (&Contact, &Contact),
        photo: Option<Option<&ContactPhoto>>,
    ) -> DbResult<Result<Option<Contact>, Error>> {
        let now = now_ms();
        let there = |of: &Contact| Contact {
            list_id: contact.list_id.clone(),
            ..of.clone()
        };
        let place = (account, contact.list_id.as_str());
        let moved = self.db.with_immediate_tx(|tx| {
            let of_it = || journal::of_item::<Change<Contact>>(tx, from.0, from.1, &contact.id);
            if !creation(&of_it()?).is_some_and(Operation::is_here_alone) {
                return Ok(Ok(None));
            }
            // First it is saved where it is, over what you saved of it before.
            match self.keep_edit(tx, from, contact, before)? {
                Ok(true) => {}
                Ok(false) => return Ok(Ok(None)),
                Err(err) => return Ok(Err(err)),
            }
            self.taken_along(tx, of_it()?, place, there, now)?;
            if let Some(photo) = photo {
                self.put_new_photo(tx, (place.0, place.1, &contact.id), photo)?;
            }
            let ops = journal::of_item::<Change<Contact>>(tx, place.0, place.1, &contact.id)?;
            let row = Contact::row(tx, place.0, place.1, &contact.id)?;
            Ok(Ok(row.map(|row| shown(row, &ops))))
        })?;
        if matches!(moved, Ok(Some(_))) {
            self.changed(Subject::Contact, from.0, from.1);
            self.wake.notify_one();
        }
        Ok(moved)
    }

    /// The new contact `contact`, saved over `before`, as it is to be in a book of this
    /// device, with its picture. `None` where a request for it went out that may have
    /// arrived, or it is not to come.
    pub(crate) fn contact_here_alone(
        &self,
        (account, list): (&str, &str),
        contact: &Contact,
        before: &Contact,
    ) -> DbResult<Option<NewContact>> {
        self.db.with_read_conn(|c| {
            let ops = journal::of_item::<Change<Contact>>(c, account, list, &contact.id)?;
            let Some(op) = creation(&ops).filter(|op| op.is_here_alone()) else {
                return Ok(None);
            };
            let photo = journal::photo_of(c, &op.id)?;
            let saved = saved_over(&ops, before.clone(), contact.clone());
            Ok(saved.map(|saved| NewContact::copy_of(&saved, photo)))
        })
    }

    /// The new event `event`, saved over `before`, as it is to be in another calendar, and
    /// whether its guests are told of it. `None` where a request for it went out that may
    /// have arrived, where it is not to come, where something waits for one of its
    /// occurrences, and where it asks you about what it is to take the place of.
    pub(crate) fn event_here_alone(
        &self,
        (account, calendar): (&str, &str),
        event: &Event,
        before: Option<&Event>,
    ) -> DbResult<Option<(Event, bool)>> {
        self.db.with_read_conn(|c| {
            let ops = journal::of_item::<Change<Event>>(c, account, calendar, &event.id)?;
            let is_alone = |op: &&Operation<_>| op.is_here_alone() && !op.asks_about_the_original();
            let Some(op) = creation(&ops).filter(is_alone) else {
                return Ok(None);
            };
            let of_one = journal::of_occurrences::<Change<Event>>(c, account, calendar, &event.id)?;
            if !of_one.is_empty() {
                return Ok(None);
            }
            let saved = match before {
                Some(before) => saved_over(&ops, before.clone(), event.clone()),
                None => Some(event.clone()),
            };
            let there = |saved: Event| Event {
                calendar_id: event.calendar_id.clone(),
                ..saved
            };
            Ok(saved.map(|saved| (there(saved), op.tells)))
        })
    }

    /// The new item `id` was created in another container instead, as the item `to` of that
    /// (its account, its list and the id): that takes the place of what this one was to.
    /// `told` says whether its guests were invited to it there.
    pub(crate) fn went_elsewhere<T: Waits>(
        &self,
        (account, list, id): (&str, &str, &str),
        to: (&str, &str, &str),
        told: bool,
    ) {
        let dropped = self.db.with_immediate_tx(|tx| {
            let ops = journal::of_item::<Change<T>>(tx, account, list, id)?;
            let Some(op) = creation(&ops) else {
                return Ok(Vec::new());
            };
            let places = replaced::places_of(tx, &op.id)?;
            let there = journal::of_item::<Change<T>>(tx, to.0, to.1, to.2)?;
            // One that was turned away there meanwhile takes the place of nothing yet.
            match creation(&there).filter(|new| new.state != OperationState::Landed) {
                Some(new) => replaced::goes_with(tx, &op.id, &new.id)?,
                None => replaced::goes_on_elsewhere::<T>(tx, &op.id, told, now_ms())?,
            }
            drop_new(tx, op)?;
            Ok(places)
        });
        let places = dropped.unwrap_or_else(|err: DbError| {
            tracing::warn!(account, %err, "a new item that was moved is still to be created");
            Vec::new()
        });
        self.changed(T::SUBJECT, account, list);
        self.changed_there(T::SUBJECT, places);
    }
}

/// The new item `op` arrived as `row`. Its container is read before it is over: only there
/// it stands with all its provider made of it.
pub(super) fn arrived<T: Waits>(
    tx: &Connection,
    mut op: Operation<Change<T>>,
    row: &T,
    now: i64,
) -> DbResult<()> {
    others_know(tx, &op, row.id())?;
    T::stands_as_told(tx, &op, row, true)?;
    original_goes(tx, &op, Some(row), true, now)?;
    op.stands_as = Some(row.id().to_owned());
    op.unfinished = false;
    op.was_seen = false;
    op.rest(OperationState::Waiting, now);
    op.queued = true;
    op.unsure = true;
    op.failures = 0;
    op.pause = None;
    op.last_error = None;
    journal::put(tx, &op)
}

/// The new item of which `ops` are the changes, with `saved`, which was opened as `before`,
/// laid over all of them.
fn saved_over<T: Waits>(ops: &[Operation<Change<T>>], before: T, saved: T) -> Option<T> {
    let mut current = None;
    for change in ops.iter().filter_map(|op| op.change.as_ref()) {
        current = Some(change.over(current.as_ref().unwrap_or(&change.base)));
    }
    let current = current?;
    Some(match Change::edit(before, saved) {
        Some(edit) => edit.over(&current),
        None => current,
    })
}

/// The keys of `rows`.
fn keys_of<T: Waits>(rows: &[T]) -> Vec<String> {
    let keys = rows.iter().map(|row| key_of(T::SUBJECT, row.id()));
    keys.collect()
}

/// You delete the item of which `ops` are the changes: whether that was here alone, and is
/// dropped with them ([`drop_all_of`]).
pub(super) fn deleted_here<T: Waits>(
    tx: &Connection,
    ops: &[Operation<Change<T>>],
    tells: bool,
) -> DbResult<bool> {
    let new = creation(ops).filter(|op| op.is_here_alone());
    if let Some(op) = new {
        drop_all_of(tx, op, tells)?;
    }
    Ok(new.is_some())
}

/// `task` as it is to be in the list `saved` goes to: the save alone says what means
/// something in that one only.
fn in_its_list(task: &Task, saved: &Task) -> Task {
    Task {
        list_id: saved.list_id.clone(),
        ..Task::with(task, saved, &OF_THE_LIST)
    }
}

/// The id of what the item of `place` (account and list) Aperio named `name` became;
/// `None` where that does not stand. An occurrence goes by the name of its series.
pub(super) fn stands_by_now<T: Waits>(
    c: &Connection,
    (account, list): (&str, &str),
    name: &str,
) -> DbResult<Option<String>> {
    if !is_own_name(name) {
        return Ok(None);
    }
    let (series, slot) = name.split_at(name.find(OVERRIDE_ID_MARKER).unwrap_or(name.len()));
    let Some(item) = journal::became(c, account, series)? else {
        return Ok(None);
    };
    let item = format!("{item}{slot}");
    let row = T::row(c, account, list, &item)?;
    Ok(Some(row.map_or(item, |row| row.id().to_owned())))
}

/// The task `parent` of `place` (account and list) a task is saved as a subtask of, by the
/// id it goes by now. `None` where it was a new one that is not to come any more.
///
/// Whoever keeps the task asks in the transaction that does: a parent that arrives just
/// before it lets go only of those that are kept by then ([`tasks_hang_on`]).
pub(super) fn parent_in(
    c: &Connection,
    place: (&str, &str),
    parent: &str,
) -> DbResult<Option<String>> {
    if !is_own_name(parent) {
        return Ok(Some(parent.to_owned()));
    }
    if let Some(now) = stands_by_now::<Task>(c, place, parent)? {
        return Ok(Some(now));
    }
    let to_come = Task::row(c, place.0, place.1, parent)?;
    Ok(to_come.map(|_| parent.to_owned()))
}

/// What makes the tasks of `place` (account and list) that hang on the new task `name`
/// hang on `id` instead, or on what they did before.
pub(super) fn tasks_hang_on(
    tx: &Connection,
    (account, list): (&str, &str),
    name: &str,
    id: Option<&str>,
) -> DbResult<()> {
    for op in journal::of_list::<Change<Task>>(tx, account, list)? {
        // The one before it may have been dropped by now.
        let Some(mut op) = journal::get::<Change<Task>>(tx, &op.id)? else {
            continue;
        };
        let Some(mut change) = op.change.clone() else {
            continue;
        };
        let was_there = hangs_on(&change.base) == Some(name);
        let is_there = change.target.as_ref().and_then(hangs_on) == Some(name);
        if is_there && !was_there && id.is_none() {
            // It stays where it is.
            if let Some(task) = &mut change.target {
                task.parent_id.clone_from(&change.base.parent_id);
            }
            match change.less(&[TaskField::Parent]) {
                Some(left) => {
                    op.set_change(left);
                    journal::put(tx, &op)?;
                }
                None => {
                    go_on_without(tx, &op)?;
                    journal::remove(tx, &op.id)?;
                }
            }
        } else if is_there || was_there {
            let parent = match id {
                Some(id) => Some(id.to_owned()),
                None => task_row(tx, account, list, &op.item)?.and_then(|row| row.parent_id),
            };
            for task in std::iter::once(&mut change.base).chain(&mut change.target) {
                if hangs_on(task) == Some(name) {
                    task.parent_id.clone_from(&parent);
                }
            }
            op.set_change(change);
            journal::put(tx, &op)?;
        }
    }
    Ok(())
}
