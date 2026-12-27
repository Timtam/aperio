//! A series that waits to be moved, before its copy is created.
//!
//! The copy was made of the series as it was then, with its changed occurrences. What
//! somebody changed since stands only at its provider, and is gone with the original. So
//! that one is read once more just before the copy goes out: what the copy can take along
//! it takes along, and you are asked about the rest ([`SeriesSince`]). Its title and the
//! like are the runner's ([`super::replaced::caught_up`]).

use std::time::Duration;

use cal_core::change::Item;
use cal_core::event_change::{EventChange, EventPart};
use cal_core::event_diff::takes_place_alike;
use cal_core::operation::{changed, hold, Hold, OperationState, Subject};
use cal_core::{override_id, series_master_id, split_override_id, Error, Event, WriteError};
use chrono::{DateTime, Utc};
use rusqlite::Connection;

use super::days::day_of_this_device;
use super::journal::{self, Operation};
use super::list::SeriesSince;
use super::new_items::creation;
use super::replaced::{self, Replaced};
use super::runner::{Run, READS};
use super::{hold_lane, pause_until, Operations, Waits};
use crate::account_gate::now_ms;
use crate::builtin_adapters::recurrence_capabilities_for_account;
use crate::cache::{series_of, tell_refreshed, SyncScope};
use crate::db::DbResult;
use crate::registry::LOCAL_ID;
use crate::reminders::{occurrence_at, same_slot};

/// Whether the copy `op` creates says what became of its series, so that it may go out.
/// Where it does not, `op` waits for another try, or for you.
pub(super) async fn catches_up(ops: &Operations, op: &Operation<EventChange>, run: &Run) -> bool {
    match catch_up(ops, op, run).await {
        Ok(may_go) => may_go,
        Err(err) => {
            tracing::warn!(account = op.account, %err, "what became of a moved series is unknown");
            false
        }
    }
}

/// A series at a provider that a copy waits to take the place of.
pub(crate) struct Original {
    pub account: String,
    pub calendar: String,
    /// How it was when the copy was made of it, with what stood apart of it.
    pub seen: Event,
    pub apart: Vec<Event>,
}

impl Operations {
    /// The series that the new event `id` of the calendar is to take the place of.
    pub(crate) fn series_it_replaces(
        &self,
        (account, calendar): (&str, &str),
        id: &str,
    ) -> DbResult<Option<Original>> {
        self.db.with_read_conn(|c| {
            let ops = journal::of_item::<EventChange>(c, account, calendar, id)?;
            let Some(op) = creation(&ops) else {
                return Ok(None);
            };
            let original = original(self, c, &op.id)?;
            Ok(original.map(|(it, seen, apart)| Original {
                account: it.account,
                calendar: it.list,
                seen,
                apart,
            }))
        })
    }
}

/// The series at a provider that the event `op` creates takes the place of, with how it was
/// and what stood apart of it. `None` where its account is another one by now.
fn original(
    ops: &Operations,
    c: &Connection,
    op: &str,
) -> DbResult<Option<(Replaced<Event>, Event, Vec<Event>)>> {
    let Some((mut it, apart)) = replaced::own_of::<Event>(c, op)? else {
        return Ok(None);
    };
    let now = ops.account_state(c, &it.account)?;
    let is_same = it.account != LOCAL_ID && it.is_made_for(now.as_deref());
    let is_series = |seen: &Event| seen.recurrence.is_some() && series_of(&seen.id).is_none();
    let seen = it.seen.take().filter(|seen| is_same && is_series(seen));
    Ok(seen.map(|seen| (it, seen, apart)))
}

async fn catch_up(ops: &Operations, op: &Operation<EventChange>, run: &Run) -> DbResult<bool> {
    let series = ops.db.with_read_conn(|c| original(ops, c, &op.id))?;
    let Some((it, seen, _)) = series else {
        return ops.db.with_immediate_tx(|tx| still_takes_place(tx, op));
    };
    if let Some(left) = is_left_alone(ops, &it.account, run)? {
        not_read(ops, op, &it, Unread::Unasked(left))?;
        return Ok(false);
    }
    match read(ops, &it, &seen).await {
        Ok(rows) => ops.db.with_immediate_tx(|tx| decide(ops, tx, op, &rows)),
        Err(err) => {
            not_read(ops, op, &it, Unread::Failed(&err))?;
            Ok(false)
        }
    }
}

/// Whether the event that the copy `seen` takes the place of was not called off since: as
/// it is kept here, one that is no series is not read once more. Where it was, you are asked.
fn still_takes_place(tx: &Connection, seen: &Operation<EventChange>) -> DbResult<bool> {
    let Some(op) = still_to_go(tx, seen)? else {
        return Ok(true);
    };
    let Some((it, stood)) = replaced::own_of::<Event>(tx, &op.id)? else {
        return Ok(true);
    };
    let Some(was) = &it.seen else {
        return Ok(true);
    };
    match Event::original_now(tx, (&it.account, &it.list), &was.id)? {
        Some(now) => is_not_called_off(tx, op, (&it, was, &stood), &now),
        None => Ok(true),
    }
}

/// `was`, whose place the copy `op` takes, is `now`. Where it was called off since, `op`
/// asks you, and `false`. Where it takes place again, that is no news later. Anything else is
/// compared once you said that it goes on.
fn is_not_called_off(
    tx: &Connection,
    mut op: Operation<EventChange>,
    (it, was, stood): (&Replaced<Event>, &Event, &[Event]),
    now: &Event,
) -> DbResult<bool> {
    if now.cancelled == was.cancelled {
        return Ok(true);
    }
    let known = Event {
        cancelled: now.cancelled,
        ..was.clone()
    };
    replaced::is_seen_with(tx, it, &known, stood)?;
    if !now.cancelled {
        return Ok(true);
    }
    op.ask(now_ms());
    op.since = Some(SeriesSince::Cancelled);
    journal::put(tx, &op)?;
    Ok(false)
}

/// How long the provider of `account` is not asked, since it said that it is busy.
fn is_left_alone(ops: &Operations, account: &str, run: &Run) -> DbResult<Option<Duration>> {
    if run.is_asked_for() {
        return Ok(None);
    }
    let now = now_ms();
    let lane = ops.db.with_read_conn(|c| journal::lane(c, account))?;
    let is_busy = lane.hold() == Some(Hold::Busy) && lane.holds(now);
    let pause = lane.pause.filter(|_| is_busy);
    let all = pause.and_then(|pause| pause.at(now).left(now));
    Ok(all.max(ops.told_to_wait(account, Subject::Event, now)))
}

/// Why it is not known what became of a series.
enum Unread<'e> {
    /// Its provider is not to be asked for so long.
    Unasked(Duration),
    Failed(&'e Error),
}

/// The series as its provider has it now, with every row of it; none where it is not there.
async fn read(
    ops: &Operations,
    it: &Replaced<Event>,
    seen: &Event,
) -> cal_core::Result<Vec<Event>> {
    let (account, calendar) = (it.account.as_str(), it.list.as_str());
    let adapters = ops.adapters(account);
    let ext = adapters.events()?;
    let whole = Event {
        id: series_master_id(&seen.id).to_owned(),
        ..seen.clone()
    };
    for _ in 0..READS {
        let generation = (ops.cache).refresh_generation(account, SyncScope::Events, calendar);
        let rows = match ext.get_series_rows(&whole).await {
            Ok(rows) => rows,
            Err(Error::NotFound(_)) => Vec::new(),
            Err(err) => return Err(err),
        };
        if !ops.adapters(account).are(&adapters) {
            return Err(Error::Internal("the account changed meanwhile".into()));
        }
        let kept =
            (ops.cache).keep_event_if_current(account, calendar, &whole.id, &rows, generation);
        let kept =
            kept.map_err(|err| Error::Internal(format!("the series was not kept: {err}")))?;
        let Some(is_news) = kept else {
            continue;
        };
        if is_news {
            tell_refreshed(
                &*ops.observer,
                &ops.cache,
                SyncScope::Events,
                account,
                calendar,
            );
        }
        return Ok(rows);
    }
    Err(Error::Internal(
        "the calendar changed here every time the series was read".into(),
    ))
}

/// The series `it` could not be read. Only the copy `op` stands back for that: the account
/// it goes to has nothing to do with it.
fn not_read(
    ops: &Operations,
    op: &Operation<EventChange>,
    it: &Replaced<Event>,
    why: Unread<'_>,
) -> DbResult<()> {
    let now = now_ms();
    ops.db.with_immediate_tx(|tx| {
        if let Unread::Failed(err) = why {
            if matches!(hold(err), Some(Hold::Busy | Hold::Offline)) {
                hold_lane(tx, &it.account, Subject::Event, err, now)?;
            }
        }
        let Some(mut op) = still_to_go(tx, op)? else {
            return Ok(());
        };
        match why {
            Unread::Unasked(left) => {
                op.pause = Some(pause_until(now, left));
                // What else held it up before is over, as far as anybody knows.
                let is_busy = |err: &WriteError| hold(&err.clone().into()) == Some(Hold::Busy);
                op.last_error = journal::lane(tx, &it.account)?.last_error.filter(is_busy);
            }
            Unread::Failed(err) => {
                op.stand_back(now);
                op.last_error = Some(op.unread_for(err));
            }
        }
        op.since = Some(SeriesSince::Unread);
        journal::put(tx, &op)
    })
}

/// `seen` as it waits now; `None` where you decided something else about it meanwhile.
fn still_to_go(
    tx: &Connection,
    seen: &Operation<EventChange>,
) -> DbResult<Option<Operation<EventChange>>> {
    let op = journal::get::<EventChange>(tx, &seen.id)?;
    Ok(op.filter(|op| {
        op.state == OperationState::Waiting
            && op.after.is_none()
            && op.stands_as.is_none()
            && op.is_where(seen)
    }))
}

/// Make the copy of `seen` say what `rows`, the series now, says; or ask you.
fn decide(
    ops: &Operations,
    tx: &Connection,
    seen: &Operation<EventChange>,
    rows: &[Event],
) -> DbResult<bool> {
    // What became of it otherwise is judged where it goes out.
    let Some(mut op) = still_to_go(tx, seen)? else {
        return Ok(true);
    };
    let Some((it, stood)) = replaced::own_of::<Event>(tx, &op.id)? else {
        return Ok(true);
    };
    let (Some(was), Some(change)) = (&it.seen, &op.change) else {
        return Ok(true);
    };
    let now = now_ms();
    let is_apart = |row: &&Event| series_of(&row.id).is_some();
    let Some(master) = rows.iter().find(|row| !is_apart(row)) else {
        replaced::is_left_to_caller(tx, &op.id)?;
        op.ask(now);
        op.since = Some(SeriesSince::Gone);
        journal::put(tx, &op)?;
        return Ok(false);
    };
    if !is_not_called_off(tx, op.clone(), (&it, was, &stood), master)? {
        return Ok(false);
    }
    let rows: Vec<Event> = rows.iter().filter(is_apart).cloned().collect();
    // When it takes place is judged here, and is no news for what comes after.
    let photo = Event {
        start: master.start,
        end: master.end,
        all_day: master.all_day,
        tzid: master.tzid.clone(),
        end_tzid: master.end_tzid.clone(),
        recurrence: master.recurrence.clone(),
        cancelled: master.cancelled,
        ..was.clone()
    };
    let mut copy = Copy {
        series: change.base.clone(),
        apart: op.occurrences.clone(),
    };
    let since = match takes_place_alike(master, was) {
        false => Some(SeriesSince::Times),
        true => {
            let keeps = ops.keeps_of_a_series(tx, &op.account)?;
            let lost = taken_along((was, &stood), (&photo, &rows), &mut copy, &keeps);
            (lost > 0).then_some(SeriesSince::Dates(lost))
        }
    };
    replaced::is_seen_with(tx, &it, &photo, &rows)?;
    op.set_change(EventChange::new_item(copy.series));
    op.occurrences = copy.apart;
    if since.is_some() {
        op.ask(now);
    }
    op.since = since;
    journal::put(tx, &op)?;
    Ok(since.is_none())
}

impl Operations {
    /// What of a series `account` keeps, as far as its copy is concerned.
    fn keeps_of_a_series(&self, c: &rusqlite::Connection, account: &str) -> DbResult<Keeps> {
        let kind = journal::account_kind(c, account)?;
        let kinds = kind.map(|kind| (account.to_owned(), kind));
        let kinds = kinds.into_iter().collect();
        let can = recurrence_capabilities_for_account(self.registry.plugins(), account, &kinds);
        Ok(Keeps {
            changed: can.takes_changed_occurrences,
            in_steps: can.deletions_in_steps,
            now: Utc::now(),
        })
    }
}

/// What the account the copy goes to keeps of a series.
struct Keeps {
    /// Occurrences that differ from it.
    changed: bool,
    /// Deleted and changed ones only one after the other, once it stands: what is over
    /// does not go along.
    in_steps: bool,
    now: DateTime<Utc>,
}

/// The copy of a series, as it is to be created.
struct Copy {
    series: Event,
    /// Its occurrences that differ from it.
    apart: Vec<Event>,
}

impl Copy {
    /// `slot` of the original, as this device spells it.
    fn slot(&self, slot: DateTime<Utc>) -> DateTime<Utc> {
        match self.series.all_day {
            true => day_of_this_device(slot),
            false => slot,
        }
    }

    fn place(&self, slot: DateTime<Utc>) -> Option<usize> {
        let by_day = self.series.all_day;
        let is_there = |row: &Event| slot_of(row).is_some_and(|at| same_slot(at, slot, by_day));
        self.apart.iter().position(is_there)
    }

    fn skips(&self, slot: DateTime<Utc>) -> bool {
        let mut skipped = self.series.recurrence.iter().flat_map(|it| &it.exceptions);
        skipped.any(|at| same_slot(*at, slot, self.series.all_day))
    }

    fn gives(&self, slot: DateTime<Utc>) -> bool {
        occurrence_at(&self.series, self.slot(slot)).is_some()
    }

    fn skip(&mut self, slot: DateTime<Utc>) {
        let at = self.slot(slot);
        if let Some(repeat) = &mut self.series.recurrence {
            repeat.exceptions.push(at);
        }
    }

    /// The occurrence at `slot` is there again, as the series says it.
    fn gives_again(&mut self, slot: DateTime<Utc>) {
        let (at, by_day) = (self.slot(slot), self.series.all_day);
        if let Some(repeat) = &mut self.series.recurrence {
            repeat.exceptions.retain(|it| !same_slot(*it, at, by_day));
        }
    }

    /// Whether `row` is an occurrence of the copy now, in place of what it had at `slot`.
    fn takes(&mut self, row: Event, slot: DateTime<Utc>) -> bool {
        let (at, by_day) = (self.slot(slot), self.series.all_day);
        let mut series = self.series.clone();
        if let Some(repeat) = &mut series.recurrence {
            repeat.exceptions.retain(|it| !same_slot(*it, at, by_day));
        }
        if occurrence_at(&series, at).is_none() {
            return false;
        }
        let mut row = Event {
            id: override_id(&series.id, at),
            calendar_id: series.calendar_id.clone(),
            etag: None,
            pending: None,
            was: None,
            recurrence: None,
            ..row
        };
        // As with the copy itself, nobody is invited to somebody else's meeting.
        if row.organized_elsewhere {
            row.attendees.clear();
        }
        match self.place(slot) {
            Some(place) => self.apart[place] = row,
            None => self.apart.push(row),
        }
        self.series = series;
        true
    }
}

fn slot_of(row: &Event) -> Option<DateTime<Utc>> {
    let (_, slot) = split_override_id(&row.id).ok()??;
    Some(slot)
}

/// The row of `rows` that stands for the occurrence `slot`.
fn at_slot(rows: &[Event], slot: DateTime<Utc>, by_day: bool) -> Option<&Event> {
    let is_there = |row: &&Event| slot_of(row).is_some_and(|at| same_slot(at, slot, by_day));
    rows.iter().find(is_there)
}

/// The slots of `series` that are deleted. Some providers name a changed one among the
/// exceptions as well, and some keep a deleted one as a row that is cancelled.
fn deleted(series: &Event, rows: &[Event]) -> Vec<DateTime<Utc>> {
    let live = |slot| at_slot(rows, slot, series.all_day).is_some_and(|row| !row.cancelled);
    let named = series.recurrence.iter().flat_map(|it| &it.exceptions);
    let mut slots: Vec<_> = named.copied().filter(|slot| !live(*slot)).collect();
    let cancelled = rows.iter().filter(|row| row.cancelled);
    for slot in cancelled.filter_map(slot_of) {
        if !slots.iter().any(|at| same_slot(*at, slot, series.all_day)) {
            slots.push(slot);
        }
    }
    slots
}

/// What the occurrence `row` says otherwise than `other`. Who is invited to somebody else's
/// meeting is nothing its copy says.
fn differs(row: &Event, other: &Event) -> Vec<EventPart> {
    let is_elsewhere = row.organized_elsewhere || other.organized_elsewhere;
    let mut parts = changed(row, other);
    parts.retain(|part| match part {
        EventPart::Repeat => false,
        EventPart::Attendees => !is_elsewhere,
        _ => true,
    });
    parts
}

/// `row` of the original as `mine`, its copy, spells it. That goes by other zones where the
/// one of `before` cannot be kept where it goes, and wears no colour where that has none.
fn as_copied(row: &Event, mine: &Event, before: Option<&Event>) -> Event {
    let zones = |it: &Event| (it.tzid.clone(), it.end_tzid.clone());
    let (tzid, end_tzid) = match before.is_some_and(|before| zones(before) == zones(mine)) {
        true => zones(row),
        false => zones(mine),
    };
    let color_hex = match (before.and_then(|it| it.color_hex.as_ref()), &mine.color_hex) {
        (Some(_), None) => None,
        _ => row.color_hex.clone(),
    };
    Event {
        tzid,
        end_tzid,
        color_hex,
        ..row.clone()
    }
}

/// Whether you changed `mine`, the copy of what was `before`.
fn is_yours(mine: &Event, before: Option<&Event>) -> bool {
    before.is_none_or(|it| !differs(mine, &as_copied(it, mine, before)).is_empty())
}

/// Make `copy`, which was made of the series `seen` with the rows `stood`, say what became
/// of the occurrences since: it is `now` with `rows`, and takes place as it did. How many
/// of them cannot go along.
fn taken_along(
    (seen, stood): (&Event, &[Event]),
    (now, rows): (&Event, &[Event]),
    copy: &mut Copy,
    keeps: &Keeps,
) -> u32 {
    let by_day = seen.all_day;
    let has = |slots: &[DateTime<Utc>], slot| slots.iter().any(|at| same_slot(*at, slot, by_day));
    let (gone_before, gone) = (deleted(seen, stood), deleted(now, rows));
    let stood_live = |slot| at_slot(stood, slot, by_day).filter(|row| !row.cancelled);
    // Where you moved the copy to another time, no slot of it is one of the original.
    let was_moved = copy.series.start != seen.start
        || copy.series.all_day != seen.all_day
        || copy.series.tzid != seen.tzid;
    let mut lost = 0;
    for slot in gone
        .iter()
        .copied()
        .filter(|slot| !has(&gone_before, *slot))
    {
        if was_moved {
            lost += 1;
            continue;
        }
        if let Some(place) = copy.place(slot) {
            if is_yours(&copy.apart[place], stood_live(slot)) {
                lost += 1;
                continue;
            }
            copy.apart.remove(place);
        }
        if !copy.skips(slot) && copy.gives(slot) {
            copy.skip(slot);
        }
    }
    for row in rows.iter().filter(|row| !row.cancelled) {
        let Some(slot) = slot_of(row) else {
            continue;
        };
        let before = stood_live(slot);
        if before.is_some_and(|before| differs(row, before).is_empty()) {
            continue;
        }
        if was_moved {
            lost += 1;
            continue;
        }
        let goes = match copy.place(slot) {
            // You let it go as you moved the series, or deleted it since.
            None if before.is_some() => continue,
            None if copy.skips(slot) && !has(&gone_before, slot) => continue,
            None => Event {
                tzid: copy.series.tzid.clone(),
                end_tzid: copy.series.end_tzid.clone(),
                ..row.clone()
            },
            Some(place) => {
                let mine = &copy.apart[place];
                let row = as_copied(row, mine, before);
                let before = before.map(|it| as_copied(it, mine, before));
                let theirs = differs(&row, before.as_ref().unwrap_or(mine));
                let yours = before.map_or_else(|| theirs.clone(), |it| differs(mine, &it));
                let is_both =
                    |part: &EventPart| yours.contains(part) && !Event::same(*part, &row, mine);
                if theirs.iter().any(is_both) {
                    lost += 1;
                    continue;
                }
                if differs(&row, mine).is_empty() {
                    continue;
                }
                Event::with(mine, &row, &theirs)
            }
        };
        let is_over = row.end <= keeps.now && slot < keeps.now;
        if !keeps.changed || (keeps.in_steps && is_over) || !copy.takes(goes, slot) {
            lost += 1;
        }
    }
    // Deleted no more, and no row says so.
    for slot in gone_before
        .iter()
        .copied()
        .filter(|slot| !has(&gone, *slot))
    {
        if at_slot(rows, slot, by_day).is_some() {
            continue;
        }
        if was_moved {
            lost += 1;
        } else {
            copy.gives_again(slot);
        }
    }
    // Set back to what the series says.
    for before in stood.iter().filter(|row| !row.cancelled) {
        let Some(slot) = slot_of(before) else {
            continue;
        };
        let is_there = at_slot(rows, slot, by_day).is_some() || has(&gone, slot);
        let place = copy.place(slot).filter(|_| !is_there && !was_moved);
        if let Some(place) = place {
            if !is_yours(&copy.apart[place], Some(before)) {
                copy.apart.remove(place);
            }
        }
    }
    lost
}

#[cfg(test)]
#[path = "moved_series_tests.rs"]
mod tests;
