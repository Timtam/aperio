//! What a new item that waits is to take the place of, such as an occurrence that is to
//! stand on its own (migration 0064), or a task that was moved.
//!
//! Until the new one stands, the other is only not shown ([`in_list`]). Its deletion is
//! written in the transaction that says the new one stands ([`goes_on`]): Aperio may end at
//! any moment, and neither may be lost, nor stand twice for good. What is kept here goes
//! with the change that creates the new one. Where you take that back, the other is as it
//! was.
//!
//! A task takes all below it along when it is deleted. So one that was moved goes only once
//! the last of those stands in the other list: until then it is left to the change that
//! creates that one (migration 0072), and stays for good where you take that back.

use cal_core::attendee::MailTo;
use cal_core::event_change::EventChange;
use cal_core::operation::{
    changed, Change, MailConsent, Next, OperationKind, OperationState, Subject, TaskChange,
};
use cal_core::{series_master_id, Event};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::collections::HashSet;

use super::items::{keep_behind, Joins};
use super::journal::{self, AnyOperation, Operation};
use super::list::SeriesSince;
use super::new_items::deleted_since;
use super::{split, whole_of, Waits};
use crate::cache::prefix_end;
use crate::db::DbResult;
use crate::registry::LOCAL_ID;

/// The item a new one takes the place of, as its provider has it.
pub(crate) struct Replaces<'a, T> {
    pub account: &'a str,
    pub list: &'a str,
    pub item: &'a T,
    /// Of a series: the occurrences that stand apart of it there.
    pub apart: &'a [T],
    /// Of a series: what of it you saw otherwise ([`crate::series_read::seen_otherwise`]). Of
    /// anything else that is known here ([`as_you_see`]).
    pub yours: &'a [T],
    /// Whether this is only what is kept here of it, as its provider could not be asked. It
    /// is read before the new one goes out.
    pub unread: bool,
}

/// What a new item takes the place of, as it is kept.
pub(super) struct Replaced<T> {
    id: i64,
    /// Whether what its change creates takes its place, and not that of something below it.
    own: bool,
    pub account: String,
    pub list: String,
    /// What its changes are kept under.
    pub item: String,
    /// What its account was ([`Operation::made_for`]).
    made_for: Option<String>,
    /// How it was when the new one was made of it; `None` where this build cannot read that.
    pub seen: Option<T>,
}

impl Replaced<Event> {
    /// The series the change `op` is made to.
    pub(super) fn of_series(op: &Operation<EventChange>) -> Self {
        Self {
            id: 0,
            own: false,
            account: op.account.clone(),
            list: op.list.clone(),
            item: op.item.clone(),
            made_for: op.made_for.clone(),
            seen: None,
        }
    }
}

impl<T> Replaced<T> {
    /// Whether its account is still the one it was kept for.
    pub(super) fn is_made_for(&self, account: Option<&str>) -> bool {
        self.made_for.as_deref() == account
    }
}

const COLUMNS: &str = "r.id, r.own, r.account_id, r.list_id, r.item_id, r.made_for, r.item_json";

fn read<T: Waits>(r: &Row<'_>) -> rusqlite::Result<Replaced<T>> {
    let seen: String = r.get(6)?;
    Ok(Replaced {
        id: r.get(0)?,
        own: r.get(1)?,
        account: r.get(2)?,
        list: r.get(3)?,
        item: r.get(4)?,
        made_for: r.get(5)?,
        seen: serde_json::from_str(&seen)
            .inspect_err(|err| tracing::warn!(%err, "what a new item replaces is unreadable"))
            .ok(),
    })
}

/// The new item of the change `op` is to take the place of `it`, whose account is
/// `made_for` now.
pub(super) fn keep<T: Waits>(
    tx: &Connection,
    op: &str,
    it: &Replaces<'_, T>,
    made_for: Option<String>,
) -> DbResult<()> {
    let key = T::key(tx, (it.account, it.list), it.item.id())?;
    let seen = journal::json(it.item)?;
    let apart = journal::json(&it.apart)?;
    // What waits of a series, or of one of its dates, was told already.
    let yours = match it.yours.is_empty() {
        true => journal::json(&as_you_see(tx, it, &key)?)?,
        false => journal::json(&it.yours)?,
    };
    let unread = it.unread.then_some(SeriesSince::Unread);
    let since = unread.as_ref().map(journal::json).transpose()?;
    is_left_to_caller(tx, op)?;
    tx.execute(
        "INSERT INTO replaced_items
            (operation_id, own, subject, account_id, list_id, item_id, made_for, item_json,
             apart_json, yours_json)
         VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            op,
            T::SUBJECT.word(),
            it.account,
            it.list,
            key,
            made_for,
            seen,
            apart,
            yours
        ],
    )?;
    tx.execute(
        "UPDATE write_operations SET origin_list = ?2, origin_item = ?3, since_json = ?4
          WHERE id = ?1",
        params![op, it.list, key, since],
    )?;
    Ok(())
}

/// `it`, kept as `key`, as you see it where something you changed of it is still to arrive. A
/// copy that is made now has that, but for a turn that is still to be completed: it is created
/// open.
fn as_you_see<T: Waits>(c: &Connection, it: &Replaces<'_, T>, key: &str) -> DbResult<Vec<T>> {
    let ops = journal::of_item::<Change<T>>(c, it.account, it.list, key)?;
    let is_edit = |op: &&Operation<Change<T>>| op.state.is_open() && !op.is_deletion();
    let mut edits = ops.iter().filter(is_edit).peekable();
    if edits.peek().is_none() {
        return Ok(Vec::new());
    }
    let seen = edits.fold(it.item.clone(), |row, op| {
        let by_itself = op.change.as_ref().map_or(&[][..], T::goes_on_by_itself);
        T::with(&T::laid(op, row.clone()), &row, by_itself)
    });
    Ok(vec![seen])
}

/// What the new item of `op` takes the place of, with what stands apart of that and what you
/// saw otherwise.
pub(super) fn own_of<T: Waits>(
    c: &Connection,
    op: &str,
) -> DbResult<Option<(Replaced<T>, Vec<T>, Vec<T>)>> {
    let Some(it) = of_change::<T>(c, op)?.into_iter().find(|it| it.own) else {
        return Ok(None);
    };
    let sql = "SELECT apart_json, yours_json FROM replaced_items WHERE id = ?1";
    let kept = |r: &Row<'_>| Ok((r.get(0)?, r.get(1)?));
    let (apart, yours): (Option<String>, Option<String>) = c.query_row(sql, [it.id], kept)?;
    Ok(Some((it, rows_of(apart), rows_of(yours))))
}

/// The events kept as `json`; none where it holds nothing this build can read.
pub(super) fn rows_of<T: Waits>(json: Option<String>) -> Vec<T> {
    json.and_then(|rows| serde_json::from_str(&rows).ok())
        .unwrap_or_default()
}

/// `it` was found as `seen`, with `apart`, and its copy says so.
pub(super) fn is_seen_with<T: Waits>(
    tx: &Connection,
    it: &Replaced<T>,
    seen: &T,
    apart: &[T],
) -> DbResult<()> {
    is_seen(tx, it.id, seen)?;
    let sql = "UPDATE replaced_items SET apart_json = ?2 WHERE id = ?1";
    tx.execute(sql, params![it.id, journal::json(&apart)?])?;
    Ok(())
}

/// The changes that wait until the container is read, as what they create takes the place
/// of something in it.
pub(super) fn wait_to_read<T: Waits>(
    c: &Connection,
    (account, list): (&str, &str),
) -> DbResult<Vec<Operation<Change<T>>>> {
    let sql = format!(
        "SELECT o.id FROM replaced_items r JOIN write_operations o ON o.id = r.operation_id
          WHERE r.own = 1 AND r.account_id = ?1 AND r.list_id = ?2 AND o.since_json = ?3
            AND {}",
        journal::of::<Change<T>>()
    );
    let mut stmt = c.prepare_cached(&sql)?;
    let unread = journal::json(&SeriesSince::Unread)?;
    let ids = stmt.query_map(params![account, list, unread], |r| r.get(0))?;
    let ids: Vec<String> = ids.collect::<Result<_, _>>()?;
    let ops = ids.iter().map(|id| journal::get(c, id));
    Ok(ops
        .collect::<DbResult<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect())
}

/// An event something new takes the place of, as it is kept with that.
pub(super) struct KeptEvent {
    pub account: String,
    pub calendar: String,
    pub item: String,
    pub seen: Option<Event>,
    pub apart: Vec<Event>,
    pub yours: Vec<Event>,
}

/// Spell each of them as `anew` does.
pub(super) fn respell(
    c: &Connection,
    anew: impl Fn(&mut KeptEvent) -> DbResult<()>,
) -> DbResult<()> {
    let mut stmt = c.prepare(
        "SELECT id, account_id, list_id, item_id, item_json, apart_json, yours_json
           FROM replaced_items WHERE subject = 'event'",
    )?;
    let rows = stmt.query_map([], |r| {
        let seen: String = r.get(4)?;
        let kept = KeptEvent {
            account: r.get(1)?,
            calendar: r.get(2)?,
            item: r.get(3)?,
            seen: serde_json::from_str(&seen).ok(),
            apart: rows_of(r.get(5)?),
            yours: rows_of(r.get(6)?),
        };
        Ok((r.get::<_, i64>(0)?, kept))
    })?;
    for (id, mut kept) in rows.collect::<Result<Vec<_>, _>>()? {
        anew(&mut kept)?;
        // One this build cannot read stays as it is.
        let seen = kept.seen.as_ref().map(journal::json).transpose()?;
        c.execute(
            "UPDATE replaced_items
                SET item_id = ?2, item_json = coalesce(?3, item_json), apart_json = ?4,
                    yours_json = ?5
              WHERE id = ?1",
            params![
                id,
                kept.item,
                seen,
                journal::json(&kept.apart)?,
                journal::json(&kept.yours)?
            ],
        )?;
    }
    Ok(())
}

/// What was left to the change `op` is left to none for now: another one takes its place
/// within the same transaction ([`are_left_to`]).
pub(super) fn let_go(tx: &Connection, op: &str) -> DbResult<Vec<i64>> {
    let mut stmt = tx.prepare_cached(
        "UPDATE replaced_items SET operation_id = NULL
          WHERE operation_id = ?1 AND own = 0 RETURNING id",
    )?;
    let ids = stmt.query_map([op], |r| r.get(0))?;
    Ok(ids.collect::<Result<_, _>>()?)
}

/// What is kept as `ids` is left to the change `op`; without one it stays where it is.
pub(super) fn are_left_to(tx: &Connection, ids: &[i64], op: Option<&str>) -> DbResult<()> {
    for id in ids {
        match op {
            Some(op) => {
                let mut stmt =
                    tx.prepare_cached("UPDATE replaced_items SET operation_id = ?2 WHERE id = ?1")?;
                stmt.execute(params![id, op])?;
            }
            None => is_over(tx, *id)?,
        }
    }
    Ok(())
}

/// The changes that are still to create what takes the place of the task kept as `item`.
pub(super) fn copies_to_come(
    c: &Connection,
    (account, list): (&str, &str),
    item: &str,
) -> DbResult<Vec<Operation<TaskChange>>> {
    let sql = format!(
        "SELECT o.id FROM replaced_items r JOIN write_operations o ON o.id = r.operation_id
          WHERE r.own = 1 AND r.account_id = ?1 AND r.list_id = ?2 AND r.item_id = ?3
            AND o.state IN {} AND {}",
        journal::words(OperationState::is_open),
        journal::of::<TaskChange>()
    );
    let mut stmt = c.prepare_cached(&sql)?;
    let ids = stmt.query_map([account, list, item], |r| r.get(0))?;
    let ids: Vec<String> = ids.collect::<Result<_, _>>()?;
    let ops = ids.iter().map(|id| journal::get(c, id));
    let ops: Vec<Option<_>> = ops.collect::<DbResult<_>>()?;
    Ok(ops.into_iter().flatten().collect())
}

/// Nothing takes the place of the item kept as `item` of the container any more: whoever
/// moved it says what becomes of it.
pub(super) fn is_through(
    tx: &Connection,
    (account, list): (&str, &str),
    item: &str,
) -> DbResult<()> {
    let mut stmt = tx.prepare_cached(
        "DELETE FROM replaced_items WHERE account_id = ?1 AND list_id = ?2 AND item_id = ?3",
    )?;
    stmt.execute([account, list, item])?;
    Ok(())
}

/// Whoever created the new item of the change `op` deletes what it takes the place of.
pub(super) fn is_left_to_caller(tx: &Connection, op: &str) -> DbResult<()> {
    let mut stmt =
        tx.prepare_cached("DELETE FROM replaced_items WHERE operation_id = ?1 AND own = 1")?;
    stmt.execute([op])?;
    Ok(())
}

/// The containers of what is not shown because of the change `op`: what its new item takes
/// the place of, and what was left to it.
pub(super) fn places_of(c: &Connection, op: &str) -> DbResult<Vec<(String, String)>> {
    let mut stmt = c.prepare_cached(
        "SELECT DISTINCT account_id, list_id FROM replaced_items WHERE operation_id = ?1",
    )?;
    let rows = stmt.query_map([op], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// What the new item of `op` was to take the place of: its container, and the item.
pub(super) fn original_of(c: &Connection, op: &str) -> DbResult<Option<(String, String)>> {
    let found = c.query_row(
        "SELECT list_id, item_id FROM replaced_items WHERE operation_id = ?1 AND own = 1",
        [op],
        |r| Ok((r.get(0)?, r.get(1)?)),
    );
    Ok(found.optional()?)
}

/// Whether the new item of `op` was to take the place of another one, and it is settled by
/// now what becomes of that.
pub(super) fn is_settled(c: &Connection, op: &str) -> DbResult<bool> {
    let sql = "SELECT origin_item IS NOT NULL FROM write_operations WHERE id = ?1";
    let had_one = c.query_row(sql, [op], |r| r.get(0)).optional()?;
    Ok(had_one.unwrap_or(false) && original_of(c, op)?.is_none())
}

/// [`original_of`], by the id its store has for it now. What is not there, or is an
/// occurrence of a series, goes by the one it is kept as.
pub(super) fn original_by_now<T: Waits>(
    c: &Connection,
    op: &str,
) -> DbResult<Option<(String, String)>> {
    let Some(it) = of_change::<T>(c, op)?.into_iter().find(|it| it.own) else {
        return Ok(None);
    };
    let place = (it.account.as_str(), it.list.as_str());
    let now = match &it.seen {
        Some(seen) => T::original_now(c, place, seen.id())?,
        None => None,
    };
    let id = now.map_or(it.item, |now| now.id().to_owned());
    Ok(Some((it.list, id)))
}

/// The change `op` creates the new item no more; `other` does.
pub(super) fn goes_with(tx: &Connection, op: &str, other: &str) -> DbResult<()> {
    // It may have been made to take that place itself.
    tx.execute(
        "DELETE FROM replaced_items WHERE operation_id = ?1 AND own = 1
           AND EXISTS (SELECT 1 FROM replaced_items WHERE operation_id = ?2 AND own = 1)",
        [op, other],
    )?;
    tx.execute(
        "UPDATE replaced_items SET operation_id = ?2 WHERE operation_id = ?1",
        [op, other],
    )?;
    tx.execute(
        "UPDATE write_operations SET (origin_list, origin_item) =
            (SELECT origin_list, origin_item FROM write_operations WHERE id = ?1)
          WHERE id = ?2",
        [op, other],
    )?;
    Ok(())
}

/// The items of the container that are not shown, as a new one that waits takes their
/// place. One that was turned away takes none.
pub(super) fn in_list<T: Waits>(
    c: &Connection,
    account: &str,
    list: &str,
) -> DbResult<Vec<Replaced<T>>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM replaced_items r JOIN write_operations o ON o.id = r.operation_id
          WHERE r.account_id = ?1 AND r.list_id = ?2 AND o.queued = 1 AND o.state IN {} AND {}",
        journal::words(OperationState::is_open),
        journal::of::<Change<T>>()
    );
    let mut stmt = c.prepare_cached(&sql)?;
    let rows = stmt.query_map([account, list], read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Whether the item kept as `item` of the container is not shown, as a new one takes its
/// place.
pub(crate) fn gives_way(
    c: &Connection,
    (account, list): (&str, &str),
    item: &str,
) -> DbResult<bool> {
    let mut stmt = c.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM moved_away
                         WHERE account_id = ?1 AND list_id = ?2 AND item_id = ?3)",
    )?;
    Ok(stmt.query_row([account, list, item], |r| r.get(0))?)
}

/// Whether the item kept as `item` of the container is being moved for somebody who waits for
/// the answer, or did before Aperio ended: what takes its place, or that of something below
/// it, is still to be created, or its deletion is still to go out. Until then the item is
/// shown.
pub(super) fn is_being_moved(
    c: &Connection,
    (account, list): (&str, &str),
    item: &str,
) -> DbResult<bool> {
    let sql = format!(
        "SELECT EXISTS (SELECT 1
           FROM replaced_items r JOIN write_operations o ON o.id = r.operation_id
          WHERE r.account_id = ?1 AND r.list_id = ?2 AND r.item_id = ?3
            AND o.queued = 0 AND o.state IN {open})
             OR EXISTS (SELECT 1 FROM write_operations
          WHERE account_id = ?1 AND list_id = ?2 AND item_id = ?3 AND by_itself = 1
            AND queued = 0 AND state IN {open} AND kind IN {deletions})",
        open = journal::words(OperationState::is_open),
        deletions = journal::kinds(OperationKind::is_deletion),
    );
    let mut stmt = c.prepare_cached(&sql)?;
    Ok(stmt.query_row([account, list, item], |r| r.get(0))?)
}

/// `ops` without those that complete a turn of a task while a new one is still to take its
/// place, or what is below it is still to follow: the turn is the new one's to complete, and
/// here it would be over before that was made. They go out where nothing comes of it, and are
/// gone with the task otherwise. One that may have arrived is looked up all the same.
pub(super) fn without_moved_turns(
    c: &Connection,
    mut ops: Vec<AnyOperation>,
) -> DbResult<Vec<AnyOperation>> {
    let sql = format!(
        "SELECT r.account_id, r.list_id, r.item_id
           FROM replaced_items r JOIN write_operations o ON o.id = r.operation_id
          WHERE o.state IN {} AND {}",
        journal::words(OperationState::is_open),
        journal::of::<TaskChange>()
    );
    let mut stmt = c.prepare_cached(&sql)?;
    let moved = stmt.query_map([], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?]))?;
    let moved: HashSet<[String; 3]> = moved.collect::<Result<_, _>>()?;
    ops.retain(|op| {
        let place = [op.account.clone(), op.list.clone(), op.item.clone()];
        let may_go = op.unsure || op.state != OperationState::Waiting || !moved.contains(&place);
        let change = || op.clone().of_a_task()?.change;
        may_go || !change().is_some_and(|change| change.completes_a_turn())
    });
    Ok(ops)
}

/// What the new item of `op` is to take the place of, as its store has it now, with its account.
pub(super) fn original_as_it_is<T: Waits>(
    c: &Connection,
    op: &str,
) -> DbResult<Option<(String, T)>> {
    let Some(it) = of_change::<T>(c, op)?.into_iter().find(|it| it.own) else {
        return Ok(None);
    };
    let Some(seen) = &it.seen else {
        return Ok(None);
    };
    let now = T::original_now(c, (&it.account, &it.list), seen.id())?;
    Ok(now.map(|now| (it.account, now)))
}

/// The parts of the item `whole` whose place a new one was to take: those whose new one may
/// still be created (`comes`), or those whose new one was turned away, so that they are parts
/// again.
pub(super) fn parts_of<T: Waits>(
    c: &Connection,
    (account, list): (&str, &str),
    whole: &str,
    comes: bool,
) -> DbResult<Vec<String>> {
    let from = format!("{whole}{}", cal_core::OVERRIDE_ID_MARKER);
    let until = prefix_end(&from);
    let sql = format!(
        "SELECT r.item_id
           FROM replaced_items r JOIN write_operations o ON o.id = r.operation_id
          WHERE r.account_id = ?1 AND r.list_id = ?2 AND r.item_id >= ?3 AND r.item_id < ?4
            AND (o.state IN {}) = ?5 AND {}",
        journal::words(OperationState::is_open),
        journal::of::<Change<T>>()
    );
    let mut stmt = c.prepare_cached(&sql)?;
    let rows = stmt.query_map(params![account, list, from, until, comes], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The changes that may still create what takes the place of an occurrence of the series
/// `whole`, the oldest first.
pub(super) fn creations_for_parts_of<T: Waits>(
    c: &Connection,
    (account, list): (&str, &str),
    whole: &str,
) -> DbResult<Vec<Operation<Change<T>>>> {
    let from = format!("{whole}{}", cal_core::OVERRIDE_ID_MARKER);
    let until = prefix_end(&from);
    let sql = format!(
        "SELECT o.id FROM replaced_items r JOIN write_operations o ON o.id = r.operation_id
          WHERE r.account_id = ?1 AND r.list_id = ?2 AND r.item_id >= ?3 AND r.item_id < ?4
            AND o.state IN {} AND {}
          ORDER BY o.seq",
        journal::words(OperationState::is_open),
        journal::of::<Change<T>>()
    );
    let mut stmt = c.prepare_cached(&sql)?;
    let ids = stmt.query_map(params![account, list, from, until], |r| r.get(0))?;
    let ids: Vec<String> = ids.collect::<Result<_, _>>()?;
    let ops = ids.iter().map(|id| journal::get(c, id));
    Ok(ops
        .collect::<DbResult<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect())
}

/// `landed`, a change of the item `whole`, arrived and left `row` at the provider: what new
/// items take the place of, that one or parts of it, starts from there. Its deletion asks
/// about what others changed, not about that. Where the new one stands already, it does not
/// have that change: there the deletion asks about it, too. Nor may one that was turned away:
/// what it lacks is news to it, and goes along once it is tried again ([`caught_up`]). What
/// you saw already as you made the new one is in it in any case.
pub(super) fn starts_after<T: Waits>(
    tx: &Connection,
    (account, list, whole): (&str, &str, &str),
    landed: &Change<T>,
    row: Option<&T>,
) -> DbResult<()> {
    let from = format!("{whole}{}", cal_core::OVERRIDE_ID_MARKER);
    let until = prefix_end(&from);
    let sql = format!(
        "SELECT {COLUMNS}, o.id, r.yours_json
           FROM replaced_items r JOIN write_operations o ON o.id = r.operation_id
          WHERE r.account_id = ?1 AND r.list_id = ?2
            AND (r.item_id = ?3 OR (r.item_id >= ?4 AND r.item_id < ?5)) AND {}",
        journal::of::<Change<T>>()
    );
    let mut stmt = tx.prepare_cached(&sql)?;
    let place = params![account, list, whole, from, until];
    let found = stmt.query_map(place, |r| {
        Ok((
            read::<T>(r)?,
            r.get::<_, String>(7)?,
            rows_of::<T>(r.get(8)?),
        ))
    })?;
    for (it, op, yours) in found.collect::<Result<Vec<_>, _>>()? {
        let now = match it.item == whole {
            true => row.cloned(),
            false => T::row(tx, account, list, &it.item)?,
        };
        let is_part = whole_of(T::SUBJECT, &it.item).is_some();
        let Some((seen, now)) = it.seen.as_ref().zip(now) else {
            continue;
        };
        let mut then = Change::deletion(seen.clone())
            .once_landed(landed, &now)
            .base;
        if !is_part {
            let mut mine = None;
            for row in yours {
                if T::key(tx, (account, list), row.id())? == it.item {
                    mine = Some(row);
                }
            }
            let by_itself = T::goes_on_by_itself(landed);
            let is_said = |field| landed.fields.contains(&field) && !by_itself.contains(&field);
            // However its provider writes down what you wanted, it is no news to you.
            let is_mine = |field, mine| {
                let wanted = landed.target.as_ref().filter(|_| is_said(field));
                T::same(field, mine, &then) || wanted.is_some_and(|it| T::same(field, mine, it))
            };
            let mut lacks = lacking(tx, (&it, &op), &then)?;
            lacks.retain(|field| mine.as_ref().is_none_or(|mine| !is_mine(*field, mine)));
            then = T::with(&then, seen, &lacks);
        }
        is_seen(tx, it.id, &then)?;
    }
    Ok(())
}

/// Of what `it` is `now` otherwise than it was seen: what its new one may not say. One that
/// stands has nothing of it, and the change `op`, which is still to create it, says that itself.
fn lacking<T: Waits>(
    tx: &Connection,
    (it, op): (&Replaced<T>, &str),
    now: &T,
) -> DbResult<Vec<T::Field>> {
    let Some(seen) = &it.seen else {
        return Ok(Vec::new());
    };
    let mut fields = changed(now, seen);
    if it.own {
        let op = journal::get::<Change<T>>(tx, op)?;
        match op.and_then(|op| op.change) {
            Some(change) => fields.retain(|field| !T::same(*field, &change.base, now)),
            None => fields.clear(),
        }
    }
    Ok(fields)
}

/// What the new item of the change `op`, which was turned away, is to take the place of, or
/// what is to go with that, where something waits that you changed of it since: its account,
/// container and key. Only once that arrived the new one can take it along, and only then is it
/// known that this is to stay. A part of a series is left as it is.
pub(super) fn still_changes<T: Waits>(
    c: &Connection,
    op: &str,
) -> DbResult<Option<(String, String, String)>> {
    for it in of_change::<T>(c, op)? {
        if whole_of(T::SUBJECT, &it.item).is_some() {
            continue;
        }
        let is_edit = |op: &Operation<Change<T>>| {
            let change = op.change.as_ref();
            op.state.is_open() && change.is_some_and(|change| change.target.is_some())
        };
        let ops = journal::of_item::<Change<T>>(c, &it.account, &it.list, &it.item)?;
        // One of its parts that goes is something you changed of it as well, and so is one that
        // is to be an item of its own.
        let parts = T::of_parts(c, &it.account, &it.list, &it.item)?;
        let news = creations_for_parts_of::<T>(c, (&it.account, &it.list), &it.item)?;
        let waits = ops.iter().any(is_edit) || parts.iter().any(|part| part.state.is_open());
        if waits || !news.is_empty() {
            return Ok(Some((it.account, it.list, it.item)));
        }
    }
    Ok(None)
}

/// `copy`, the new item of the change `op`, with what somebody else changed since of what it
/// takes the place of. Where both of you changed the same, yours stays, and a provider's
/// original is not deleted before you were asked about that (S2). `None` where nothing is to
/// be taken along. `wanted` is `copy` with what you saved over it since. Both are as the
/// account of `copy` keeps them, which `kept_by` makes of any item.
pub(super) fn caught_up<T: Waits>(
    tx: &Connection,
    op: &str,
    (copy, wanted): (&T, &T),
    kept_by: impl Fn(T) -> DbResult<T>,
) -> DbResult<Option<T>> {
    let mut items = of_change::<T>(tx, op)?.into_iter();
    let Some(it) = items.find(|it| it.own) else {
        return Ok(None);
    };
    let Some(seen) = &it.seen else {
        return Ok(None);
    };
    let Some(now) = T::original_now(tx, (&it.account, &it.list), seen.id())? else {
        return Ok(None);
    };
    let theirs = changed(&now, seen);
    if theirs.is_empty() {
        return Ok(None);
    }
    let (before, there) = (kept_by(seen.clone())?, kept_by(now.clone())?);
    let mut yours = changed(copy, &before);
    yours.extend(changed(wanted, copy));
    let of_its_list = |field: &T::Field| T::OF_ITS_LIST.contains(field);
    let is_theirs = |field| [copy, wanted].iter().all(|it| !T::same(field, &there, it));
    let (both, others): (Vec<_>, Vec<_>) = changed(&there, &before)
        .into_iter()
        .partition(|field| !of_its_list(field) && yours.contains(field) && is_theirs(*field));
    if both.is_empty() || it.account == LOCAL_ID {
        let known = T::known_as(tx, (&it.account, &it.list), (seen, now.clone()))?;
        is_seen(tx, it.id, &known)?;
    } else {
        // What makes a difference where both changed the same is still to be asked about.
        let mut known = seen.clone();
        for field in theirs {
            let with = T::with(&known, &now, &[field]);
            let kept = kept_by(with.clone())?;
            if !changed(&kept, &before).iter().any(|it| both.contains(it)) {
                known = with;
            }
        }
        is_seen(tx, it.id, &known)?;
    }
    // What you saved over it is still to be done to it: a task created completed would never
    // come to its next turn.
    let is_to_come = |field: &T::Field| !T::same(*field, copy, wanted);
    let along = others.into_iter();
    let along = along.filter(|it| !of_its_list(it) && !is_to_come(it));
    let along: Vec<_> = along.collect();
    Ok((!along.is_empty()).then(|| T::with(copy, &there, &along)))
}

fn is_seen<T: Waits>(tx: &Connection, id: i64, seen: &T) -> DbResult<()> {
    let seen = journal::json(seen)?;
    let mut stmt = tx.prepare_cached("UPDATE replaced_items SET item_json = ?2 WHERE id = ?1")?;
    stmt.execute(params![id, seen])?;
    Ok(())
}

/// The new item of the change `op` stands: what it takes the place of is to be deleted, and
/// so is what was left to it. Aperio does that by itself, and its guests hear of it only
/// where it calls something off ([`called_off`]).
pub(super) fn goes_on<T: Waits>(tx: &Connection, op: &str, now: i64) -> DbResult<()> {
    all_go::<T>(tx, op, || called_off::<T>(tx, op), now)
}

/// [`goes_on`] where that new item was created somewhere else instead: what counts is whether
/// its guests were mailed from there (`told`).
pub(super) fn goes_on_elsewhere<T: Waits>(
    tx: &Connection,
    op: &str,
    told: bool,
    now: i64,
) -> DbResult<()> {
    all_go::<T>(tx, op, || Ok((true, told)), now)
}

fn all_go<T: Waits>(
    tx: &Connection,
    op: &str,
    slot: impl Fn() -> DbResult<(bool, bool)>,
    now: i64,
) -> DbResult<()> {
    split::new_part_stands(tx, op, now)?;
    let items = of_change::<T>(tx, op)?;
    go(tx, Some(op), items, |it| {
        let how = how_goes(&it, &slot)?;
        over(tx, it, how, now)
    })
}

/// How `it` goes once its new one stands: as `slot` says where it is an occurrence whose new
/// event that is, as its guests would have both otherwise. Anything else only goes somewhere
/// else, which is no cancellation.
fn how_goes<T>(
    it: &Replaced<T>,
    slot: impl Fn() -> DbResult<(bool, bool)>,
) -> DbResult<(bool, bool)> {
    match it.own && series_master_id(&it.item) != it.item {
        true => slot(),
        false => Ok((true, false)),
    }
}

/// How an occurrence goes whose new event the change `op` created: whether Aperio does that by
/// itself, and whether the guests hear of it. They do where they were invited to the event.
/// Where you deleted that meanwhile, they hear as much of this as you said then; you are asked
/// about the mail where the event had sent none.
fn called_off<T: Waits>(tx: &Connection, op: &str) -> DbResult<(bool, bool)> {
    let Some(op) = journal::get::<Change<T>>(tx, op)? else {
        return Ok((true, false));
    };
    // A word about mail is none where nobody is left to get it.
    let mails = match &op.change {
        Some(change) if op.tells => op.mailed(tx, &change.base, true)?,
        _ => None,
    };
    let invited = mails == Some(MailTo::Guests);
    let tells = deleted_since(tx, &op)?.map_or(invited, |deletion| deletion.tells);
    Ok((invited || !tells, tells))
}

/// The changes that what is kept as `ids` was left to create nothing any more, as you deleted
/// the originals of that: it stands elsewhere, and is to be deleted.
pub(super) fn wait_no_longer<T: Waits>(tx: &Connection, ids: &[i64], now: i64) -> DbResult<()> {
    let sql = format!("SELECT {COLUMNS} FROM replaced_items r WHERE r.id = ?1");
    let mut stmt = tx.prepare_cached(&sql)?;
    let items = ids.iter().map(|id| stmt.query_row([id], read::<T>));
    let items = items.collect::<Result<_, _>>()?;
    go(tx, None, items, |it| over(tx, it, (true, false), now))
}

/// `items`, which were kept with the change `op`, are to be deleted, what is below another
/// one first: `goes` keeps that. One with something below it that is still to be created
/// elsewhere is left to the change that does that.
fn go<T: Waits>(
    tx: &Connection,
    op: Option<&str>,
    mut items: Vec<Replaced<T>>,
    mut goes: impl FnMut(Replaced<T>) -> DbResult<()>,
) -> DbResult<()> {
    while !items.is_empty() {
        let is_lowest = |it: &Replaced<T>| !items.iter().any(|other| other.is_below(&it.item));
        let lowest = items.iter().position(is_lowest);
        let it = items.remove(lowest.unwrap_or_default());
        match change_below(tx, &it, op)? {
            Some(other) => {
                let mut stmt = tx.prepare_cached(
                    "UPDATE replaced_items SET operation_id = ?2, own = 0 WHERE id = ?1",
                )?;
                stmt.execute(params![it.id, other])?;
            }
            None => goes(it)?,
        }
    }
    Ok(())
}

/// The change, other than `but`, that creates what takes the place of something below `it`,
/// or to which such a thing was left.
fn change_below<T: Waits>(
    c: &Connection,
    it: &Replaced<T>,
    but: Option<&str>,
) -> DbResult<Option<String>> {
    // A task may stand below one of another list.
    let sql = format!(
        "SELECT {COLUMNS}, o.id
           FROM replaced_items r JOIN write_operations o ON o.id = r.operation_id
          WHERE r.account_id = ?1 AND o.id IS NOT ?2 AND {}
          ORDER BY o.seq DESC",
        journal::of::<Change<T>>()
    );
    let mut stmt = c.prepare_cached(&sql)?;
    let place = params![it.account, but];
    let rows = stmt.query_map(place, |r| Ok((read::<T>(r)?, r.get(7)?)))?;
    for row in rows {
        let (other, op) = row?;
        if other.is_below(&it.item) {
            return Ok(Some(op));
        }
    }
    Ok(None)
}

/// `it`, whose copy stands elsewhere by now, is to be deleted. Where something below it is
/// still to be created there, it is left to the change that does that, and `true`.
pub(super) fn is_left_to_one_below<T: Waits>(
    tx: &Connection,
    it: &Replaces<'_, T>,
    made_for: Option<String>,
) -> DbResult<bool> {
    let key = T::key(tx, (it.account, it.list), it.item.id())?;
    let sql = "SELECT EXISTS (SELECT 1 FROM replaced_items
                 WHERE account_id = ?1 AND list_id = ?2 AND item_id = ?3 AND own = 0
                   AND operation_id IS NOT NULL)";
    let mut is_left = tx.prepare_cached(sql)?;
    if is_left.query_row(params![it.account, it.list, key], |r| r.get(0))? {
        return Ok(true);
    }
    let yours = as_you_see(tx, it, &key)?;
    let it = Replaced {
        id: 0,
        own: false,
        account: it.account.to_owned(),
        list: it.list.to_owned(),
        item: key,
        made_for,
        seen: Some(it.item.clone()),
    };
    let Some(op) = change_below(tx, &it, None)? else {
        return Ok(false);
    };
    tx.execute(
        "INSERT INTO replaced_items
            (operation_id, own, subject, account_id, list_id, item_id, made_for, item_json,
             yours_json)
         VALUES (?1, 0, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            op,
            T::SUBJECT.word(),
            it.account,
            it.list,
            it.item,
            it.made_for,
            journal::json(&it.seen)?,
            journal::json(&yours)?
        ],
    )?;
    Ok(true)
}

/// `it` is to be deleted now, and is kept here no longer. What stands on this device is
/// deleted once that is written down ([`due_here`]). It stays where it was changed since its
/// new one went out, which does not have that: it was shown again meanwhile, or another device
/// changed it.
fn over<T: Waits>(tx: &Connection, it: Replaced<T>, how: (bool, bool), now: i64) -> DbResult<()> {
    if it.account == LOCAL_ID {
        let (by_itself, _) = how;
        if by_itself && is_changed_here(tx, &it)? {
            tracing::info!("a moved item of this device was changed since, so it stays");
            return is_over(tx, it.id);
        }
        let mut stmt =
            tx.prepare_cached("UPDATE replaced_items SET operation_id = NULL WHERE id = ?1")?;
        stmt.execute([it.id])?;
        return Ok(());
    }
    is_over(tx, it.id)?;
    delete(tx, it, how, now)
}

/// Whether `it`, of this device, is another one by now than its new one was made of.
fn is_changed_here<T: Waits>(tx: &Connection, it: &Replaced<T>) -> DbResult<bool> {
    let now = T::original_now(tx, (&it.account, &it.list), &it.item)?;
    let both = it.seen.as_ref().zip(now);
    Ok(both.is_some_and(|(seen, now)| !changed(&now, seen).is_empty()))
}

/// What is kept as `id` is kept no longer.
pub(super) fn is_over(tx: &Connection, id: i64) -> DbResult<()> {
    let mut stmt = tx.prepare_cached("DELETE FROM replaced_items WHERE id = ?1")?;
    stmt.execute([id])?;
    Ok(())
}

/// An item of this device whose copy stands elsewhere, so that it is to be deleted.
pub(super) struct DueHere {
    /// What it is kept as.
    pub id: i64,
    pub subject: Subject,
    pub list: String,
    pub item: String,
}

/// Every [`DueHere`]. What is below another one comes first.
pub(super) fn due_here(c: &Connection) -> DbResult<Vec<DueHere>> {
    let mut stmt = c.prepare_cached(
        "SELECT id, subject, list_id, item_id FROM replaced_items
          WHERE operation_id IS NULL AND account_id = ?1
          ORDER BY id DESC",
    )?;
    let rows = stmt.query_map([LOCAL_ID], |r| {
        let subject: String = r.get(1)?;
        let is_it = |it: &Subject| it.word() == subject;
        Ok(DueHere {
            id: r.get(0)?,
            subject: [Subject::Event, Subject::Contact]
                .into_iter()
                .find(is_it)
                .unwrap_or(Subject::Task),
            list: r.get(2)?,
            item: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The new item of the change `op` stands, and whoever created it deletes what it takes the
/// place of right after: that deletion, on its way from `holder` already. Were Aperio to end
/// before, it is found and goes out later. `None` where there is no such item, or its
/// deletion joins other changes of it ([`goes_on`]).
pub(super) fn goes_at_once<T: Waits>(
    tx: &Connection,
    op: &str,
    holder: &str,
    now: i64,
) -> DbResult<Option<Operation<Change<T>>>> {
    let (own, left): (Vec<_>, Vec<_>) = of_change::<T>(tx, op)?.into_iter().partition(|it| it.own);
    go(tx, Some(op), left, |it| over(tx, it, (true, false), now))?;
    let Some(it) = own.into_iter().next() else {
        return Ok(None);
    };
    if it.account == LOCAL_ID {
        // Nothing waits to be told anybody: it is deleted where it is.
        return is_over(tx, it.id).map(|()| None);
    }
    match how_goes(&it, || called_off::<T>(tx, op))? {
        (true, tells) => sent_from_here(tx, it, tells, holder, now),
        asks => over(tx, it, asks, now).map(|()| None),
    }
}

/// The new task of the change `op` stands, and whoever created it deletes the originals that
/// are `its`, later on: the deletions of those that may go now, on their way from `holder`
/// already. Were Aperio to end before, they are found and go out later. One of this device is
/// only not shown any more ([`due_here`]).
pub(super) fn goes_later<T: Waits>(
    tx: &Connection,
    op: &str,
    holder: &str,
    its: impl Fn(&Replaced<T>) -> bool,
    now: i64,
) -> DbResult<Vec<Operation<Change<T>>>> {
    let mut sent = Vec::new();
    go(tx, Some(op), of_change::<T>(tx, op)?, |it| {
        if it.account == LOCAL_ID || !(it.own || its(&it)) {
            return over(tx, it, (true, false), now);
        }
        sent.extend(sent_from_here(tx, it, false, holder, now)?);
        Ok(())
    })?;
    Ok(sent)
}

/// `it` is kept here no longer: its deletion, on its way from `holder`. `None` where that joins
/// other changes of it. `tells`: its guests are to be told.
fn sent_from_here<T: Waits>(
    tx: &Connection,
    it: Replaced<T>,
    tells: bool,
    holder: &str,
    now: i64,
) -> DbResult<Option<Operation<Change<T>>>> {
    is_over(tx, it.id)?;
    let ops = journal::of_item::<Change<T>>(tx, &it.account, &it.list, &it.item)?;
    let is_alone = !ops.iter().any(|op| op.state.is_open());
    match it.seen.clone().filter(|_| is_alone) {
        Some(seen) => {
            let mut op = deletion(&it, seen, (true, tells), now);
            op.queued = false;
            op.send_by(holder);
            journal::put(tx, &op)?;
            Ok(Some(op))
        }
        None => delete(tx, it, (true, tells), now).map(|()| None),
    }
}

/// The deletion of `it`, which was `seen` like that.
fn deletion<T: Waits>(
    it: &Replaced<T>,
    seen: T,
    (by_itself, tells): (bool, bool),
    now: i64,
) -> Operation<Change<T>> {
    let mut op = Operation::new(&it.account, &it.list, &it.item, Change::deletion(seen), now);
    op.made_for.clone_from(&it.made_for);
    op.by_itself = by_itself;
    op.tells = tells;
    op
}

/// You deleted the new item of the change `op` before it was created: what it takes the
/// place of is what you deleted. `tells` says whether its guests hear of that. What is
/// below that goes with it, as it would have in the other list. What was left to the
/// change stands elsewhere, and has nothing more to wait for here.
pub(super) fn goes_too<T: Waits>(tx: &Connection, op: &str, tells: bool, now: i64) -> DbResult<()> {
    let (own, left): (Vec<_>, Vec<_>) = of_change::<T>(tx, op)?.into_iter().partition(|it| it.own);
    own.into_iter()
        .try_for_each(|it| over(tx, it, (false, tells), now))?;
    go(tx, Some(op), left, |it| over(tx, it, (true, false), now))
}

/// `item` of `place`, which Aperio created a moment ago for the account that was `made_for`,
/// is to go again. `tells` says whether its guests hear of that, as you agreed to. One of this
/// device waits for nobody ([`due_here`]).
pub(super) fn deleted_again<T: Waits>(
    tx: &Connection,
    (account, list): (&str, &str),
    made_for: Option<String>,
    item: T,
    tells: bool,
    now: i64,
) -> DbResult<()> {
    let it = Replaced {
        id: 0,
        own: false,
        account: account.to_owned(),
        list: list.to_owned(),
        item: T::key(tx, (account, list), item.id())?,
        made_for,
        seen: Some(item),
    };
    if account == LOCAL_ID {
        tx.execute(
            "INSERT INTO replaced_items
                (operation_id, own, subject, account_id, list_id, item_id, made_for, item_json)
             VALUES (NULL, 0, ?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                T::SUBJECT.word(),
                it.account,
                it.list,
                it.item,
                it.made_for,
                journal::json(&it.seen)?
            ],
        )?;
        return Ok(());
    }
    let key = it.item.clone();
    // It is the original of nothing.
    delete(tx, it, (false, tells), now)?;
    let last = journal::of_item::<Change<T>>(tx, account, list, &key)?.pop();
    if let Some(mut op) = last.filter(|op| tells && op.is_deletion() && op.state.is_open()) {
        op.mail = Some(MailConsent::Given);
        journal::put(tx, &op)?;
    }
    Ok(())
}

/// What the new item of `op` takes the place of, and what was left to that change.
fn of_change<T: Waits>(c: &Connection, op: &str) -> DbResult<Vec<Replaced<T>>> {
    let sql =
        format!("SELECT {COLUMNS} FROM replaced_items r WHERE r.operation_id = ?1 ORDER BY r.id");
    let mut stmt = c.prepare_cached(&sql)?;
    let rows = stmt.query_map([op], read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

impl<T: Waits> Replaced<T> {
    /// Whether it is right below the item kept as `item`.
    fn is_below(&self, item: &str) -> bool {
        self.seen.as_ref().is_some_and(|seen| seen.is_below(item))
    }
}

/// Keep the deletion of `it`, with the changes of it that wait.
fn delete<T: Waits>(
    tx: &Connection,
    mut it: Replaced<T>,
    (by_itself, tells): (bool, bool),
    now: i64,
) -> DbResult<()> {
    let place = (it.account.as_str(), it.list.as_str());
    let mut ops = journal::of_item::<Change<T>>(tx, place.0, place.1, &it.item)?;
    ops.retain(|op| op.state.is_open());
    let is_deleted = |op: &Operation<_>| op.is_deletion() && !op.taken_back;
    if ops.last().is_some_and(is_deleted) {
        return Ok(());
    }
    // What somebody else made of it since is not to go unseen, whether or not that was read
    // by now.
    let seen = match it.seen.take() {
        Some(seen) => Some(seen),
        None => T::row(tx, place.0, place.1, &it.item)?,
    };
    let Some(seen) = seen else {
        tracing::warn!(account = %it.account, "what a new item replaces is not known any more");
        return Ok(());
    };
    // What waits for an account that is another one by now, or that this build cannot
    // read, takes in nothing.
    let joins_none = ops.iter().any(|op| op.cannot_be_joined(&it.made_for));
    if ops.is_empty() || joins_none {
        let mut op = deletion(&it, seen, (by_itself, tells), now);
        op.after = ops.pop().map(|last| last.id);
        return journal::put(tx, &op);
    }
    let open: Vec<&Operation<Change<T>>> = ops.iter().collect();
    let joins = Joins {
        made_for: it.made_for,
        by_itself,
        tells,
        carried: false,
        apart: false,
        again: None,
    };
    keep_behind(tx, &seen, &open, Next::Delete, joins, now)?;
    Ok(())
}
