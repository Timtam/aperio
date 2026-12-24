//! One event in the store, found by what stays the same of its id, and the events of
//! a calendar as they are shown while changes of them wait.
//!
//! The store finds a calendar's events by when they take place. A change that waits
//! may put one on another day, so what is shown of a range is more than its rows with
//! the changes laid over: an event may leave the range, and one from outside may come
//! into it.

use cal_core::operation::is_leaving;
use cal_core::{DateRange, Event};
use rusqlite::{params, Connection};

use super::series::prefix_end;
use super::{
    insert_event, native_id, now_ts, range_end_utc, rows_to_structs, CacheStore, SyncScope,
};
use crate::db::DbResult;
use crate::operations::WaitingChanges;

/// The key of one event of one native resource, whatever version of it and whatever
/// kind (Exchange: a single that became a series) its id was minted from. A key is its
/// own key.
pub(crate) fn event_key(id: &str) -> String {
    match cal_core::split_override_id(id) {
        Ok(Some((series, slot))) => cal_core::override_id(native_id(series), slot),
        _ => native_id(id).to_string(),
    }
}

/// The [`event_key`] of the series an occurrence with a row of its own belongs to;
/// `None` for any other event.
fn series_of(id: &str) -> Option<&str> {
    let at = id.find(cal_core::OVERRIDE_ID_MARKER)?;
    Some(native_id(&id[..at]))
}

/// The events of the resource `id` names: the event itself, and for a series the
/// occurrences it keeps apart. Some providers name those by an id of their own that
/// begins with the series'.
fn group(c: &Connection, account: &str, calendar: &str, id: &str) -> DbResult<Vec<Event>> {
    let key = event_key(id);
    let native = series_of(id).unwrap_or(&key).to_owned();
    let from = format!("{native}{}", cal_core::OVERRIDE_ID_MARKER);
    let mut stmt = c.prepare_cached(
        "SELECT payload FROM cache_events
          WHERE account_id = ?1 AND calendar_id = ?2
            AND (native_id = ?3 OR (id >= ?4 AND id < ?5))
          ORDER BY cached_at DESC",
    )?;
    let until = prefix_end(&from);
    let rows = stmt.query_map(params![account, calendar, native, from, until], |r| {
        r.get::<_, String>(0)
    })?;
    rows_to_structs(rows, "cache_events")
}

/// The provider's copy of the event `id` in the store.
pub(crate) fn event_row(
    c: &Connection,
    account: &str,
    calendar: &str,
    id: &str,
) -> DbResult<Option<Event>> {
    let key = event_key(id);
    let rows = group(c, account, calendar, id)?;
    Ok(rows.into_iter().find(|row| event_key(&row.id) == key))
}

/// Whether the series `id` has occurrences with rows of their own.
pub(crate) fn has_occurrences_apart(
    c: &Connection,
    account: &str,
    calendar: &str,
    id: &str,
) -> DbResult<bool> {
    let rows = group(c, account, calendar, id)?;
    Ok(rows.iter().any(|row| series_of(&row.id).is_some()))
}

fn delete(c: &Connection, account: &str, calendar: &str, id: &str) -> DbResult<()> {
    c.execute(
        "DELETE FROM cache_events WHERE account_id = ?1 AND calendar_id = ?2 AND id = ?3",
        params![account, calendar, id],
    )?;
    Ok(())
}

/// Put `event`, as its provider answered a save of it, in the place of the copy the
/// store has. An id may change with every version (the ChangeKey of an Exchange id):
/// the occurrences a series keeps apart move under the new one. Those of an event that
/// does not repeat any more are gone. Nothing for a calendar without rows, as for
/// [`super::put_task`].
pub(crate) fn put_event(
    c: &Connection,
    account: &str,
    calendar: &str,
    event: &Event,
) -> DbResult<()> {
    let marker = cal_core::OVERRIDE_ID_MARKER;
    let has_rows: bool = c.query_row(
        "SELECT EXISTS (SELECT 1 FROM cache_events WHERE account_id = ?1 AND calendar_id = ?2)",
        params![account, calendar],
        |r| r.get(0),
    )?;
    if !has_rows {
        return Ok(());
    }
    let event = event.as_read();
    let now = now_ts();
    let key = event_key(&event.id);
    for row in group(c, account, calendar, &event.id)? {
        if event_key(&row.id) == key {
            delete(c, account, calendar, &row.id)?;
        } else if series_of(&row.id) == Some(key.as_str()) {
            delete(c, account, calendar, &row.id)?;
            let slot = row.id.split_once(marker).map(|(_, slot)| slot.to_owned());
            if let Some(slot) = slot.filter(|_| event.recurrence.is_some()) {
                let id = format!("{}{marker}{slot}", event.id);
                insert_event(c, account, calendar, &Event { id, ..row }, &now)?;
            }
        }
    }
    insert_event(c, account, calendar, &event, &now)
}

/// The event `id` is gone at its provider, and with a series its occurrences.
pub(crate) fn drop_event(c: &Connection, account: &str, calendar: &str, id: &str) -> DbResult<()> {
    let key = event_key(id);
    for row in group(c, account, calendar, id)? {
        if event_key(&row.id) == key || series_of(&row.id) == Some(key.as_str()) {
            delete(c, account, calendar, &row.id)?;
        }
    }
    Ok(())
}

/// Whether an event may show something in `range`, as the store's own read asks.
fn is_in(event: &Event, range: DateRange) -> bool {
    event.start < range.end && range_end_utc(event) > range.start
}

impl CacheStore {
    /// Keep `rows`, what the provider has of the event `id` and, for a series, of its
    /// occurrences, as read now: all there is of it. `None` where this app wrote the
    /// calendar since the read began at `generation`; otherwise whether anything is
    /// another than before.
    pub(crate) fn keep_event_if_current(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
        rows: &[Event],
        generation: u64,
    ) -> DbResult<Option<bool>> {
        self.db.with_immediate_tx(|tx| {
            if self.refresh_generation(account, SyncScope::Events, calendar) != generation {
                return Ok(None);
            }
            let before = group(tx, account, calendar, id)?;
            let same = before.len() == rows.len() && rows.iter().all(|row| before.contains(row));
            if same {
                return Ok(Some(false));
            }
            drop_event(tx, account, calendar, id)?;
            let now = now_ts();
            for row in rows {
                insert_event(tx, account, calendar, row, &now)?;
            }
            Ok(Some(true))
        })
    }

    /// The events of a calendar that touch `range`, as they are shown: the provider's
    /// rows with the changes that wait laid over.
    pub(crate) fn shown_events(
        &self,
        account: &str,
        calendar: &str,
        range: DateRange,
    ) -> DbResult<Vec<Event>> {
        let rows = self.read_events(account, calendar, range)?;
        Ok(self.shown_over_events(account, calendar, range, rows))
    }

    /// `rows`, the provider's events of a calendar that touch `range`, as they are
    /// shown. As they came where the changes that wait cannot be read.
    pub(crate) fn shown_over_events(
        &self,
        account: &str,
        calendar: &str,
        range: DateRange,
        rows: Vec<Event>,
    ) -> Vec<Event> {
        let shown = self.db.with_read_conn(|c| -> DbResult<_> {
            let tx = c.unchecked_transaction()?;
            let waiting = WaitingChanges::of(&tx, account, calendar)?;
            match waiting.is_empty() {
                true => Ok(None),
                false => shown_among(&tx, (account, calendar), range, &waiting, &rows).map(Some),
            }
        });
        match shown {
            Ok(shown) => shown.unwrap_or(rows),
            Err(err) => {
                tracing::warn!(account, %err, "the changes that wait could not be read");
                rows
            }
        }
    }

    /// `event` as it is shown.
    pub(crate) fn shown_event(&self, account: &str, event: Event) -> DbResult<Event> {
        self.db.with_read_conn(|c| {
            let waiting = WaitingChanges::of(c, account, &event.calendar_id)?;
            Ok(over(&waiting, event))
        })
    }
}

/// `row` with its changes laid over.
fn over(waiting: &WaitingChanges<Event>, row: Event) -> Event {
    with_mark_of_series(waiting, waiting.laid_over_one(row))
}

/// `event`; an occurrence with a row of its own says what its series says of its
/// changes, where it has none itself, and always where the series is to be deleted.
fn with_mark_of_series(waiting: &WaitingChanges<Event>, event: Event) -> Event {
    let Some(mark) = series_of(&event.id).and_then(|series| waiting.mark(series)) else {
        return event;
    };
    let own = event.pending.filter(|_| !is_leaving(Some(mark)));
    Event {
        pending: own.or(Some(mark)),
        ..event
    }
}

/// `event` of a calendar, its own changes laid over already, with what its series says
/// ([`over`]).
pub(super) fn said_by_series(
    c: &Connection,
    account: &str,
    calendar: &str,
    event: Event,
) -> DbResult<Event> {
    if series_of(&event.id).is_none() {
        return Ok(event);
    }
    let waiting = WaitingChanges::of(c, account, calendar)?;
    Ok(with_mark_of_series(&waiting, event))
}

/// `rows`, the events of a calendar that touch `range`, as they are shown. An event
/// that a change that waits takes to another time is where you put it, and one whose row
/// has left the store meanwhile stands as the change was made from it.
fn shown_among(
    c: &Connection,
    (account, calendar): (&str, &str),
    range: DateRange,
    waiting: &WaitingChanges<Event>,
    rows: &[Event],
) -> DbResult<Vec<Event>> {
    let mut elsewhere = waiting.items();
    let mut shown = Vec::with_capacity(rows.len());
    for row in rows {
        let changed = elsewhere.remove(event_key(&row.id).as_str());
        let row = over(waiting, row.clone());
        if !changed || is_in(&row, range) {
            shown.push(row);
        }
    }
    for key in elsewhere {
        let row = match event_row(c, account, calendar, key)? {
            Some(row) => Some(row),
            None => waiting.made_from(key),
        };
        let row = row.map(|row| over(waiting, row));
        shown.extend(row.filter(|row| is_in(row, range)));
    }
    Ok(shown)
}

#[cfg(test)]
#[path = "event_rows_tests.rs"]
mod tests;
