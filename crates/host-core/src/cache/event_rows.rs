//! One event in the store, found by what stays the same of its id, and the events of
//! a calendar as they are shown while changes of them wait.
//!
//! The store finds a calendar's events by when they take place. A change that waits
//! may put one on another day, so what is shown of a range is more than its rows with
//! the changes laid over: an event may leave the range, and one from outside may come
//! into it.

use std::collections::{HashMap, HashSet};

use cal_core::occurrence_moves::times_along;
use cal_core::operation::{is_leaving, PendingMark};
use cal_core::{same_slot, DateRange, Event, MovedOccurrence};
use chrono::{DateTime, TimeDelta, Utc};
use rusqlite::{params, Connection};

use super::series::{carried, prefix_end};
use super::{
    insert_event, native_id, now_ts, range_end_utc, rows_to_structs, ts, CacheStore, SyncScope,
};
use crate::db::DbResult;
use crate::operations::{WaitingChanges, Waits};
use crate::reminders::{device_clock, occurrence_at};

/// The key of one event of one native resource, whatever version of it and whatever
/// kind (Exchange: a single that became a series) its id was minted from. A key is its
/// own key.
pub(crate) fn event_key(id: &str) -> String {
    match cal_core::split_override_id(id) {
        Ok(Some((series, slot))) => cal_core::override_id(native_id(series), slot),
        _ => native_id(id).to_string(),
    }
}

/// The [`event_key`] of the series an occurrence belongs to; `None` for any other event.
pub(crate) fn series_of(id: &str) -> Option<&str> {
    let at = id.find(cal_core::OVERRIDE_ID_MARKER)?;
    Some(native_id(&id[..at]))
}

/// Whether two ids name the same event, whatever version of it. An occurrence of a
/// series of whole days (`by_day`) goes by the day its slot names, which every writer
/// spells as an instant of its own.
pub(crate) fn names_the_same(one: &str, other: &str, by_day: bool) -> bool {
    if event_key(one) == event_key(other) {
        return true;
    }
    let slot = |id| cal_core::split_override_id(id).ok().flatten();
    match (slot(one), slot(other)) {
        (Some((a, at)), Some((b, there))) => {
            native_id(a) == native_id(b) && same_slot(at, there, by_day)
        }
        _ => false,
    }
}

/// Whether `rows`, those of one resource, are of a series of whole days.
fn is_of_days(rows: &[Event]) -> bool {
    rows.iter()
        .any(|row| row.all_day && series_of(&row.id).is_none())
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

/// The provider's copy of the event `id` in the store. An occurrence without a row of
/// its own stands as its series has it, under no version. `series_now` says how the
/// series stands for that, once the changes made to it before are in.
///
/// `None` for an occurrence that does not take place.
pub(crate) fn event_row(
    c: &Connection,
    account: &str,
    calendar: &str,
    id: &str,
    series_now: impl FnOnce(Event) -> DbResult<Event>,
) -> DbResult<Option<Event>> {
    let mut rows = group(c, account, calendar, id)?;
    let by_day = is_of_days(&rows);
    let own = rows
        .iter()
        .position(|row| names_the_same(&row.id, id, by_day));
    let own = own.map(|at| rows.swap_remove(at));
    let Ok(Some((_, slot))) = cal_core::split_override_id(id) else {
        return Ok(own);
    };
    if own.is_some() {
        return Ok(own.filter(|row| !row.cancelled));
    }
    let series = rows.into_iter().find(|row| series_of(&row.id).is_none());
    let series = series.map(series_now).transpose()?;
    Ok(series.and_then(|series| occurrence_at(&series, slot)))
}

/// The provider's copy in the store of the event that its creation was answered with as
/// `id`. Some providers answer with its UID alone, or spell the address it is kept at
/// otherwise than the calendar does that is read later.
pub(crate) fn created_event(
    c: &Connection,
    account: &str,
    calendar: &str,
    id: &str,
) -> DbResult<Option<Event>> {
    if let Some(row) = event_row(c, account, calendar, id, Ok)? {
        return Ok(Some(row));
    }
    let uid = id.split_once('|').map_or(id, |(_, uid)| uid);
    let mut stmt = c.prepare_cached(
        "SELECT payload FROM cache_events
          WHERE account_id = ?1 AND calendar_id = ?2
            AND json_extract(payload, '$.ical_uid') = ?3
          ORDER BY cached_at DESC",
    )?;
    let rows = stmt.query_map(params![account, calendar, uid], |r| r.get::<_, String>(0))?;
    let rows: Vec<Event> = rows_to_structs(rows, "cache_events")?;
    Ok(rows.into_iter().find(|row| series_of(&row.id).is_none()))
}

/// The events of a calendar that begin at `start`, but for the occurrences a series keeps
/// apart.
pub(crate) fn events_at(
    c: &Connection,
    account: &str,
    calendar: &str,
    start: DateTime<Utc>,
) -> DbResult<Vec<Event>> {
    let mut stmt = c.prepare_cached(
        "SELECT payload FROM cache_events
          WHERE account_id = ?1 AND calendar_id = ?2 AND start_utc = ?3
          ORDER BY id",
    )?;
    let rows = stmt.query_map(params![account, calendar, ts(&start)], |r| {
        r.get::<_, String>(0)
    })?;
    let mut rows: Vec<Event> = rows_to_structs(rows, "cache_events")?;
    rows.retain(|row| series_of(&row.id).is_none());
    Ok(rows)
}

/// The occurrences of the series `id` with rows of their own.
pub(crate) fn occurrences_apart(
    c: &Connection,
    account: &str,
    calendar: &str,
    id: &str,
) -> DbResult<Vec<Event>> {
    if series_of(id).is_some() {
        return Ok(Vec::new());
    }
    let mut rows = group(c, account, calendar, id)?;
    rows.retain(|row| series_of(&row.id).is_some());
    Ok(rows)
}

/// Whether the series `id` has any [`occurrences_apart`].
pub(crate) fn has_occurrences_apart(
    c: &Connection,
    account: &str,
    calendar: &str,
    id: &str,
) -> DbResult<bool> {
    Ok(!occurrences_apart(c, account, calendar, id)?.is_empty())
}

fn delete(c: &Connection, account: &str, calendar: &str, id: &str) -> DbResult<()> {
    c.execute(
        "DELETE FROM cache_events WHERE account_id = ?1 AND calendar_id = ?2 AND id = ?3",
        params![account, calendar, id],
    )?;
    Ok(())
}

fn has_event(c: &Connection, account: &str, calendar: &str, id: &str) -> DbResult<bool> {
    let sql = "SELECT EXISTS (SELECT 1 FROM cache_events
                WHERE account_id = ?1 AND calendar_id = ?2 AND id = ?3)";
    Ok(c.query_row(sql, params![account, calendar, id], |r| r.get(0))?)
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
    let moved = event.moved_occurrences.clone();
    let event = event.as_read();
    let now = now_ts();
    let key = event_key(&event.id);
    let rows = group(c, account, calendar, &event.id)?;
    let by_day = is_of_days(&rows);
    let was = rows.iter().find(|row| row.dates_are_rows());
    if let Some(was) = was.filter(|_| event.dates_are_rows()).cloned() {
        // Its dates follow it here at once.
        for row in &rows {
            delete(c, account, calendar, &row.id)?;
        }
        let (_, dates): (Vec<_>, Vec<_>) = rows.into_iter().partition(Event::dates_are_rows);
        for date in carried(dates, &was, &event) {
            insert_event(c, account, calendar, &date, &now)?;
        }
        return insert_event(c, account, calendar, &event, &now);
    }
    let is_master = |row: &&Event| names_the_same(&row.id, &event.id, by_day);
    let master = rows.iter().find(is_master).cloned();
    let is_it = |row: &Event| names_the_same(&row.id, &event.id, by_day);
    let of_it = |row: &Event| is_it(row) || series_of(&row.id) == Some(key.as_str());
    // All of them first: an occurrence may go to the slot of another one.
    for row in rows.iter().filter(|row| of_it(row)) {
        delete(c, account, calendar, &row.id)?;
    }
    for row in rows {
        if is_it(&row) || !of_it(&row) {
            continue;
        }
        let slot = row.id.split_once(marker).map(|(_, slot)| slot.to_owned());
        if let Some(slot) = slot.filter(|_| event.recurrence.is_some()) {
            let id = format!("{}{marker}{slot}", event.id);
            let row = along(Event { id, ..row }, master.as_ref(), (&event, &moved));
            insert_event(c, account, calendar, &row, &now)?;
        }
    }
    insert_event(c, account, calendar, &event, &now)
}

/// `row`, a changed occurrence of the series `was`, as it stands in `now`, whose provider
/// `moved` some of them with it.
fn along(row: Event, was: Option<&Event>, (now, moved): (&Event, &[MovedOccurrence])) -> Event {
    let slot = cal_core::split_override_id(&row.id).ok().flatten();
    let went = slot.and_then(|(_, slot)| moved.iter().find(|it| it.from == slot));
    let Some(went) = went else {
        return row;
    };
    let times =
        was.and_then(|was| times_along(&row, (was, went.from), (now, went.to), device_clock()));
    let (start, end) = times.map_or((row.start, row.end), |it| (it.start, it.end));
    Event {
        id: cal_core::override_id(&now.id, went.to),
        start,
        end,
        all_day: if times.is_some() {
            now.all_day
        } else {
            row.all_day
        },
        ..row
    }
}

/// The event `id` is gone at its provider, and with a series its occurrences. Of an
/// occurrence its series knows from here on.
pub(crate) fn drop_event(c: &Connection, account: &str, calendar: &str, id: &str) -> DbResult<()> {
    let key = event_key(id);
    let slot = cal_core::split_override_id(id).ok().flatten();
    let rows = group(c, account, calendar, id)?;
    let by_day = is_of_days(&rows);
    for mut row in rows {
        let series = series_of(&row.id);
        if names_the_same(&row.id, id, by_day) || series == Some(key.as_str()) {
            delete(c, account, calendar, &row.id)?;
        } else if let (None, Some((_, slot))) = (series, slot) {
            let repeat = row.recurrence.as_mut();
            let Some(repeat) = repeat.filter(|repeat| !repeat.exceptions.contains(&slot)) else {
                continue;
            };
            repeat.exceptions.push(slot);
            insert_event(c, account, calendar, &row, &now_ts())?;
        }
    }
    Ok(())
}

/// The occurrences of the series `id` that keep a row of their own and `are_over` are
/// gone with a part of the series: it says itself that it has none there.
pub(crate) fn drop_occurrences(
    c: &Connection,
    account: &str,
    calendar: &str,
    id: &str,
    are_over: impl Fn(&Event) -> bool,
) -> DbResult<()> {
    let rows = occurrences_apart(c, account, calendar, id)?;
    for row in rows.iter().filter(|row| are_over(row)) {
        delete(c, account, calendar, &row.id)?;
    }
    Ok(())
}

/// Put every event of the store as `anew` spells it in its place. `anew` is told whether an
/// occurrence belongs to a series of whole days, as far as the store knows that. Where the
/// store has one under that name already, that was read since and counts. The calendars,
/// each with its account, where one is another now.
pub(crate) fn respell_events(
    c: &Connection,
    anew: impl Fn(&Event, Option<bool>) -> Event,
) -> DbResult<HashSet<(String, String)>> {
    let mut of_days = HashMap::new();
    let mut rows = Vec::new();
    let sql = "SELECT account_id, calendar_id, payload, cached_at FROM cache_events";
    let mut stmt = c.prepare(sql)?;
    let mut all = stmt.query([])?;
    while let Some(row) = all.next()? {
        let json: String = row.get(2)?;
        let Ok(event) = serde_json::from_str::<Event>(&json) else {
            continue;
        };
        let place: (String, String) = (row.get(0)?, row.get(1)?);
        if event.recurrence.is_some() {
            of_days.insert((place.clone(), event_key(&event.id)), event.all_day);
        }
        if event.all_day || series_of(&event.id).is_some() {
            rows.push((place, event, row.get::<_, String>(3)?));
        }
    }
    let others = rows.into_iter().filter_map(|(place, row, at)| {
        let series = series_of(&row.id).map(|series| (place.clone(), series.to_owned()));
        let event = anew(
            &row,
            series.and_then(|series| of_days.get(&series).copied()),
        );
        (event != row).then_some((place, row.id, event, at))
    });
    let others: Vec<_> = others.collect();
    // All of them first: one may take the id another had.
    for ((account, calendar), id, ..) in &others {
        delete(c, account, calendar, id)?;
    }
    for ((account, calendar), _, event, at) in &others {
        if !has_event(c, account, calendar, &event.id)? {
            insert_event(c, account, calendar, event, at)?;
        }
    }
    Ok(others.into_iter().map(|(place, ..)| place).collect())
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
            let mut shown = match waiting.is_empty() {
                true => rows.clone(),
                false => shown_among(&tx, (account, calendar), range, &waiting, &rows)?,
            };
            let elsewhere = taken_elsewhere(&tx, (account, calendar), range, &waiting, &shown)?;
            shown.extend(elsewhere);
            Ok(shown)
        });
        match shown {
            Ok(shown) => shown,
            Err(err) => {
                tracing::warn!(account, %err, "the changes that wait could not be read");
                rows
            }
        }
    }

    /// `event`, its provider's copy, as it is shown.
    pub(crate) fn shown_event(&self, account: &str, event: Event) -> DbResult<Event> {
        self.db.with_read_conn(|c| {
            let waiting = WaitingChanges::of(c, account, &event.calendar_id)?;
            Ok(over(&waiting, event))
        })
    }

    /// The event `id` as its provider has it, and as it is shown. The provider's copy of
    /// an occurrence without a row of its own is the one its series gives, with what
    /// waits of that. `None` for one that is not shown any more ([`Self::leaves_out`]).
    pub(crate) fn held_and_shown(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
    ) -> DbResult<Option<(Event, Event)>> {
        self.db.with_read_conn(|c| {
            let tx = c.unchecked_transaction()?;
            let waiting = WaitingChanges::of(&tx, account, calendar)?;
            let now = |series| Ok(waiting.laid_over_one(series));
            let row = event_row(&tx, account, calendar, id, now)?;
            let row = row.filter(|row| !is_left_out(&waiting, row));
            Ok(row.map(|row| (row.clone(), over(&waiting, row))))
        })
    }

    /// Whether the event `id` is not shown any more, though its provider still has it: a
    /// change that waits cuts it off its series, or a new event that does takes its place.
    pub(crate) fn leaves_out(&self, account: &str, calendar: &str, id: &str) -> DbResult<bool> {
        self.db.with_read_conn(|c| {
            let waiting = WaitingChanges::<Event>::of(c, account, calendar)?;
            Ok(waiting.is_left_out(&event_key(id)))
        })
    }

    /// `series` and its changed occurrences `rows`, as the provider has them, with what
    /// waits of all of them. An occurrence you deleted is among the exceptions, one you
    /// changed among the rows.
    pub(crate) fn shown_series(
        &self,
        account: &str,
        series: Event,
        rows: Vec<Event>,
    ) -> DbResult<(Event, Vec<Event>)> {
        let calendar = series.calendar_id.clone();
        let waiting = self
            .db
            .with_read_conn(|c| WaitingChanges::of(c, account, &calendar))?;
        let series = waiting.laid_over_one(series);
        let mut all = occurrences_shown(&waiting, &series, rows);
        all.retain(|row| row.pending != Some(PendingMark::Deleting));
        Ok((without_deleted(&waiting, series), all))
    }

    /// The changed occurrences the new series `id` is to be created with, as they are
    /// shown.
    pub(crate) fn created_with(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
    ) -> DbResult<Vec<Event>> {
        self.db.with_read_conn(|c| {
            let tx = c.unchecked_transaction()?;
            let waiting = WaitingChanges::of(&tx, account, calendar)?;
            let series = Event::row(&tx, account, calendar, id)?;
            let with_it = series.map(|row| waiting.created_with(id, &over(&waiting, row)));
            Ok(with_it.unwrap_or_default())
        })
    }

    /// The occurrences of the series `id` its provider has rows of their own of, as far as
    /// this app has read them or made them so. None where the cache cannot say.
    pub(crate) fn apart(&self, account: &str, calendar: &str, id: &str) -> Vec<Event> {
        let rows = self
            .db
            .with_read_conn(|c| occurrences_apart(c, account, calendar, id));
        rows.unwrap_or_else(|err| {
            tracing::warn!(?err, "reading the changed occurrences of a series failed");
            Vec::new()
        })
    }

    /// `rows`, the provider's changed and cancelled occurrences of the series `id`, with
    /// what waits of its occurrences: one you deleted is a cancelled one, and so is one
    /// whose place a new event takes. One you changed is among them.
    pub(crate) fn shown_occurrences(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
        rows: Vec<Event>,
    ) -> DbResult<Vec<Event>> {
        self.db.with_read_conn(|c| {
            let tx = c.unchecked_transaction()?;
            let waiting = WaitingChanges::of(&tx, account, calendar)?;
            let series = match waiting.is_empty() {
                true => None,
                false => event_row(&tx, account, calendar, id, Ok)?,
            };
            let Some(series) = series else {
                return Ok(rows);
            };
            let series = waiting.laid_over_one(series);
            let rows = occurrences_shown(&waiting, &series, rows);
            let skipped = |row: Event| match row.pending {
                Some(PendingMark::Deleting) => left_empty(&row).unwrap_or(row),
                _ => row,
            };
            let given_up = waiting.slots_given_up(&event_key(&series.id)).into_iter();
            let given_up = given_up.filter_map(|slot| left_empty(&occurrence_at(&series, slot)?));
            Ok(rows.into_iter().map(skipped).chain(given_up).collect())
        })
    }
}

/// `rows`, the provider's occurrences of `series`, with what waits of them, and those
/// that a change that waits makes.
fn occurrences_shown(
    waiting: &WaitingChanges<Event>,
    series: &Event,
    rows: Vec<Event>,
) -> Vec<Event> {
    let stand = rows.into_iter().filter(|row| !is_left_out(waiting, row));
    let mut rows: Vec<Event> = stand.map(|row| waiting.laid_over_one(row)).collect();
    let known = rows.len();
    for (item, mark, slot) in waiting_of(waiting, series) {
        let is_known = |row: &Event| names_the_same(item, &row.id, series.all_day);
        // One that was turned away stands as its series has it, and so does one you are
        // asked about before it is deleted.
        let as_ever = matches!(mark, PendingMark::NotSaved | PendingMark::DeletionQuestion);
        if as_ever || rows[..known].iter().any(is_known) {
            continue;
        }
        let made = occurrence_at(series, slot).map(|row| waiting.laid_over_one(row));
        rows.extend(made);
    }
    rows
}

/// Whether `row` is not shown any more ([`CacheStore::leaves_out`]).
fn is_left_out(waiting: &WaitingChanges<Event>, row: &Event) -> bool {
    waiting.is_left_out(&event_key(&row.id))
}

/// The occurrences of `series` that say something of their changes: the key of each, what
/// it says, and its slot. Not those that are not shown any more.
fn waiting_of<'a>(
    waiting: &'a WaitingChanges<Event>,
    series: &Event,
) -> Vec<(&'a str, PendingMark, DateTime<Utc>)> {
    let key = event_key(&series.id);
    let of_series = |item: &&str| series_of(item) == Some(key.as_str());
    let items = waiting.items().into_iter().filter(of_series);
    let items = items.filter(|item| !waiting.is_left_out(item));
    let marked = items.filter_map(|item| {
        let (_, slot) = cal_core::split_override_id(item).ok()??;
        Some((item, waiting.mark(item)?, slot))
    });
    let mut marked: Vec<_> = marked.collect();
    marked.sort_by_key(|(_, _, slot)| *slot);
    marked
}

/// `series` as it is shown, skipping the occurrences you deleted and those whose place a new
/// event takes. What is made from it, a part of it say, must not bring one back before its
/// deletion arrived. One you are still asked about stands. Any other event as it is.
fn without_deleted(waiting: &WaitingChanges<Event>, mut series: Event) -> Event {
    if series.recurrence.is_none() {
        return series;
    }
    let by_day = series.all_day;
    let marked = waiting_of(waiting, &series).into_iter();
    let deleted = marked.filter(|(_, mark, _)| *mark == PendingMark::Deleting);
    let mut skipped: Vec<_> = deleted.map(|(_, _, slot)| slot).collect();
    skipped.extend(waiting.slots_given_up(&event_key(&series.id)));
    if let Some(repeat) = &mut series.recurrence {
        for slot in skipped {
            let known = |at: &DateTime<Utc>| same_slot(*at, slot, by_day);
            if !repeat.exceptions.iter().any(known) {
                repeat.exceptions.push(slot);
            }
        }
    }
    series
}

/// `row` with its changes laid over.
fn over(waiting: &WaitingChanges<Event>, row: Event) -> Event {
    let row = with_mark_of_series(waiting, waiting.laid_over_one(row));
    without_deleted(waiting, row)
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
/// ([`over`]). `None` for one that is not shown any more.
pub(super) fn said_by_series(
    c: &Connection,
    account: &str,
    calendar: &str,
    event: Event,
) -> DbResult<Option<Event>> {
    let waiting = WaitingChanges::of(c, account, calendar)?;
    let event = Some(event).filter(|event| !is_left_out(&waiting, event));
    Ok(event.map(|event| with_mark_of_series(&waiting, event)))
}

/// `rows`, the events of a calendar that touch `range`, as they are shown. An event
/// that a change that waits takes to another time is where you put it, and one whose row
/// has left the store meanwhile stands as the change was made from it. An occurrence that
/// is not shown any more is not among them, nor does the series have it.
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
        if is_left_out(waiting, row) {
            continue;
        }
        let row = over(waiting, row.clone());
        match !changed || is_in(&row, range) {
            true => shown.push(row),
            false => shown.extend(left_empty(&row)),
        }
    }
    let elsewhere = elsewhere.into_iter();
    for key in elsewhere.filter(|key| !waiting.is_left_out(key)) {
        // What was new stands under the id its provider gave it.
        if let Some(created) = waiting.stands_as(key) {
            if created_event(c, account, calendar, created)?.is_some() {
                continue;
            }
        }
        let now = |series| Ok(waiting.laid_over_one(series));
        let row = match event_row(c, account, calendar, key, now)? {
            Some(row) => Some(row),
            None => waiting.made_from(key),
        };
        let Some(row) = row.map(|row| beside(rows, over(waiting, row))) else {
            continue;
        };
        // One whose slot its provider spells in its own way.
        shown.retain(|other| other.id != row.id);
        let with_it = waiting.created_with(key, &row);
        for row in std::iter::once(row).chain(with_it) {
            match is_in(&row, range) {
                true => shown.push(row),
                false => shown.extend(left_empty(&row)),
            }
        }
    }
    Ok(shown)
}

/// What stands for the occurrences of the series among `rows` that were deleted, or take
/// place outside of `range` now, while their old place reaches into it ([`left_empty`]):
/// the night shift of yesterday that is off would otherwise show its end this morning.
fn taken_elsewhere(
    c: &Connection,
    (account, calendar): (&str, &str),
    range: DateRange,
    waiting: &WaitingChanges<Event>,
    rows: &[Event],
) -> DbResult<Vec<Event>> {
    let known: HashSet<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    let mut stmt = c.prepare_cached(
        "SELECT id, payload FROM cache_events
          WHERE account_id = ?1 AND calendar_id = ?2 AND id >= ?3 AND id < ?4",
    )?;
    let mut taken = Vec::new();
    let series = |row: &&Event| row.recurrence.is_some() && series_of(&row.id).is_none();
    for row in rows.iter().filter(series) {
        // A slot of whole days names its day by an instant of its writer's own.
        let reach = (row.end - row.start).max(TimeDelta::zero()) + TimeDelta::days(1);
        let from = format!("{}{}", row.id, cal_core::OVERRIDE_ID_MARKER);
        let until = prefix_end(&from);
        let mut apart = stmt.query(params![account, calendar, from, until])?;
        while let Some(found) = apart.next()? {
            let id: String = found.get(0)?;
            let Ok(Some((_, slot))) = cal_core::split_override_id(&id) else {
                continue;
            };
            let is_near = slot < range.end + reach && slot + reach > range.start;
            // One that is not shown any more leaves nothing: its series ends before it, or
            // knows that something else has its place.
            let is_left_out = waiting.is_left_out(&event_key(&id));
            if !is_near || is_left_out || known.contains(id.as_str()) {
                continue;
            }
            let payload: String = found.get(1)?;
            let read = serde_json::from_str(&payload).ok();
            taken.extend(read.as_ref().and_then(left_empty));
        }
    }
    Ok(taken)
}

/// `row`, made from what the store has, as one of `rows`: an occurrence is named by the
/// series among them, which may be a newer version of it (Exchange has that in its ids).
/// By that name the series is known to have it apart, and its own row to be the same: its
/// slot stays as its provider spells it.
fn beside(rows: &[Event], row: Event) -> Event {
    let series = cal_core::series_master_id(&row.id);
    let slot = &row.id[series.len()..];
    if slot.is_empty() {
        return row;
    }
    let is_series =
        |other: &&Event| other.recurrence.is_some() && native_id(&other.id) == native_id(series);
    match rows.iter().find(is_series) {
        Some(series) => Event {
            id: format!("{}{slot}", series.id),
            ..row
        },
        None => row,
    }
}

/// What stands for an occurrence that takes place outside of the range: its series would
/// show it in its old place there, as it does not know of the change. It is the row a
/// deleted one has. `None` for any other event.
fn left_empty(row: &Event) -> Option<Event> {
    let (_, slot) = cal_core::split_override_id(&row.id).ok()??;
    Some(Event {
        cancelled: true,
        start: slot,
        end: slot,
        pending: None,
        was: None,
        ..row.clone()
    })
}

#[cfg(test)]
#[path = "event_rows_tests.rs"]
mod tests;
