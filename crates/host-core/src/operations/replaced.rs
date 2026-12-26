//! What a new item that waits is to take the place of, such as an occurrence that is to
//! stand on its own (migration 0064).
//!
//! Until the new one stands, the other is only not shown ([`in_list`]). Its deletion is
//! written in the transaction that says the new one stands ([`goes_on`]): Aperio may end at
//! any moment, and neither may be lost, nor stand twice for good. What is kept here goes
//! with the change that creates the new one. Where you take that back, the other is as it
//! was.

use cal_core::operation::{Change, Next, OperationState};
use rusqlite::{params, Connection, OptionalExtension, Row};

use super::items::{keep_behind, Joins};
use super::journal::{self, Operation};
use super::Waits;
use crate::cache::prefix_end;
use crate::db::DbResult;

/// The item a new one takes the place of, as its provider has it.
pub(crate) struct Replaces<'a, T> {
    pub account: &'a str,
    pub list: &'a str,
    pub item: &'a T,
}

/// What a new item takes the place of, as it is kept.
pub(super) struct Replaced<T> {
    pub account: String,
    pub list: String,
    /// What its changes are kept under.
    pub item: String,
    /// What its account was ([`Operation::made_for`]).
    made_for: Option<String>,
    /// How it was when the new one was made of it; `None` where this build cannot read that.
    pub seen: Option<T>,
}

const COLUMNS: &str = "r.account_id, r.list_id, r.item_id, r.made_for, r.item_json";

fn read<T: Waits>(r: &Row<'_>) -> rusqlite::Result<Replaced<T>> {
    let seen: String = r.get(4)?;
    Ok(Replaced {
        account: r.get(0)?,
        list: r.get(1)?,
        item: r.get(2)?,
        made_for: r.get(3)?,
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
    tx.execute("DELETE FROM replaced_items WHERE operation_id = ?1", [op])?;
    tx.execute(
        "INSERT INTO replaced_items
            (operation_id, account_id, list_id, item_id, made_for, item_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![op, it.account, it.list, key, made_for, seen],
    )?;
    Ok(())
}

/// The container of what the new item of `op` takes the place of.
pub(super) fn place_of(c: &Connection, op: &str) -> DbResult<Option<(String, String)>> {
    let found = c.query_row(
        "SELECT account_id, list_id FROM replaced_items WHERE operation_id = ?1",
        [op],
        |r| Ok((r.get(0)?, r.get(1)?)),
    );
    Ok(found.optional()?)
}

/// What the new item of `op` was to take the place of: its container, and the item.
pub(super) fn original_of(c: &Connection, op: &str) -> DbResult<Option<(String, String)>> {
    let found = c.query_row(
        "SELECT list_id, item_id FROM replaced_items WHERE operation_id = ?1",
        [op],
        |r| Ok((r.get(0)?, r.get(1)?)),
    );
    Ok(found.optional()?)
}

/// The change `op` creates the new item no more; `other` does.
pub(super) fn goes_with(tx: &Connection, op: &str, other: &str) -> DbResult<()> {
    tx.execute(
        "UPDATE replaced_items SET operation_id = ?2 WHERE operation_id = ?1",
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
/// about what others changed, not about that.
pub(super) fn starts_after<T: Waits>(
    tx: &Connection,
    (account, list, whole): (&str, &str, &str),
    landed: &Change<T>,
    row: Option<&T>,
) -> DbResult<()> {
    let from = format!("{whole}{}", cal_core::OVERRIDE_ID_MARKER);
    let until = prefix_end(&from);
    let sql = format!(
        "SELECT {COLUMNS}, r.operation_id
           FROM replaced_items r JOIN write_operations o ON o.id = r.operation_id
          WHERE r.account_id = ?1 AND r.list_id = ?2
            AND (r.item_id = ?3 OR (r.item_id >= ?4 AND r.item_id < ?5)) AND {}",
        journal::of::<Change<T>>()
    );
    let mut stmt = tx.prepare_cached(&sql)?;
    let place = params![account, list, whole, from, until];
    let found = stmt.query_map(place, |r| Ok((read::<T>(r)?, r.get::<_, String>(5)?)))?;
    for (it, op) in found.collect::<Result<Vec<_>, _>>()? {
        let now = match it.item == whole {
            true => row.cloned(),
            false => T::row(tx, account, list, &it.item)?,
        };
        let Some((seen, now)) = it.seen.zip(now) else {
            continue;
        };
        let seen = Change::deletion(seen).once_landed(landed, &now).base;
        tx.execute(
            "UPDATE replaced_items SET item_json = ?2 WHERE operation_id = ?1",
            params![op, journal::json(&seen)?],
        )?;
    }
    Ok(())
}

/// The new item of the change `op` stands: what it takes the place of is to be deleted.
/// Aperio does that by itself, and it is no cancellation, so nobody is told. Whether it
/// took the place of one.
pub(super) fn goes_on<T: Waits>(tx: &Connection, op: &str, now: i64) -> DbResult<bool> {
    let Some(it) = take::<T>(tx, op)? else {
        return Ok(false);
    };
    delete(tx, it, (true, false), now)?;
    Ok(true)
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
    let Some(it) = take::<T>(tx, op)? else {
        return Ok(None);
    };
    let ops = journal::of_item::<Change<T>>(tx, &it.account, &it.list, &it.item)?;
    let is_alone = !ops.iter().any(|op| op.state.is_open());
    match it.seen.clone().filter(|_| is_alone) {
        Some(seen) => {
            let mut op = deletion(&it, seen, (true, false), now);
            op.queued = false;
            op.send_by(holder);
            journal::put(tx, &op)?;
            Ok(Some(op))
        }
        None => delete(tx, it, (true, false), now).map(|()| None),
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
/// place of is what you deleted. `tells` says whether its guests hear of that.
pub(super) fn goes_too<T: Waits>(tx: &Connection, op: &str, tells: bool, now: i64) -> DbResult<()> {
    match take::<T>(tx, op)? {
        Some(it) => delete(tx, it, (false, tells), now),
        None => Ok(()),
    }
}

/// What the new item of `op` takes the place of, which is not kept any longer.
fn take<T: Waits>(tx: &Connection, op: &str) -> DbResult<Option<Replaced<T>>> {
    let sql = format!("SELECT {COLUMNS} FROM replaced_items r WHERE r.operation_id = ?1");
    let it = tx.query_row(&sql, [op], read).optional()?;
    tx.execute("DELETE FROM replaced_items WHERE operation_id = ?1", [op])?;
    Ok(it)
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
