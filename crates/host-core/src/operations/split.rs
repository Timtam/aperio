//! "This and all following" that waits (migration 0074): one change creates the new part of
//! the series, and another cuts the old one ahead of it. Both are kept in one transaction,
//! and shown at once. The cut goes only when the new part stands: the other way round,
//! everything from the cut on could be gone.
//!
//! Where the new part is turned away or dropped, the series is whole again. Where the cut is
//! turned away after that, the new part is deleted again, or both would go on beside each
//! other. Its guests would hear of that, so where they know of it you are asked, and so you
//! are where you drop the cut. Where the series is gone by then, the new part stays: it
//! stands beside nothing.

use cal_core::attendee::{mail_with, parse, same_address, MailTo};
use cal_core::event_change::{self, EventChange, EventPart};
use cal_core::event_diff::takes_place_alike;
use cal_core::operation::{is_leaving, MailConsent, OperationState};
use cal_core::series_cut::end_for;
use cal_core::{
    override_id, series_master_id, split_override_id, Error, ErrorClass, Event, EventRecurrence,
    WriteError,
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::items::call_off;
use super::journal::{self, Operation};
use super::links::{event_by_now, id_by_now};
use super::list::{goes_beside_open, takes_its_place, OldSeries, SeriesSince};
use super::moved_series::{as_told, missed, Source};
use super::new_items::{creation, name_for, still_to_come};
use super::replaced::Replaced;
use super::{go_on_without, refuse, replaced, shown, Operations, Waits};
use crate::account_gate::now_ms;
use crate::cache::{calendar_row, event_key, occurrences_apart};
use crate::db::{DbError, DbResult};
use crate::event_links::EventLinks;
use crate::event_reminders::EventRemindersRepo;
use crate::meetings::{self, dates_go};
use crate::overrides::OverridesRepo;
use crate::registry::LOCAL_ID;
use crate::series_read::{deleted, rows_by_now};

/// What a change has to do with a series that is split.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitPart {
    /// It creates the new part.
    New,
    /// It cuts the series, once the new part stands.
    Waits,
    /// It cuts the series, and the new part stands.
    Cut,
    /// It was turned away, and the new part is gone again.
    TakenBack,
}

/// The cut of a series whose new part is still to be created.
#[derive(Clone, Copy)]
pub(crate) struct Cut<'a> {
    pub account: &'a str,
    pub calendar: &'a str,
    /// The series as it was opened.
    pub opened: &'a Event,
    /// It as its provider has it: what waits of it is no news later.
    pub held: &'a Event,
    /// The occurrences that stand apart of it there.
    pub apart: &'a [Event],
    /// What of it you saw otherwise ([`crate::series_read::seen_otherwise`]).
    pub yours: &'a [Event],
    /// What stays of it.
    pub head: &'a Event,
    /// The occurrence the new part begins with.
    pub slot: DateTime<Utc>,
    /// Both go out right away, one after the other: the series was read for that.
    pub now: bool,
}

/// The new part of a series, as it was created.
#[derive(Serialize, Deserialize)]
pub(crate) struct NewPart {
    pub account: String,
    /// What the account was then ([`journal::account_state`]).
    pub made_for: Option<String>,
    /// The event as it was sent, under the name it was first known by.
    pub event: Event,
    pub apart: Vec<Event>,
    /// Whether its guests know of it.
    pub told: bool,
    /// Guests it was given since, and who were not told.
    pub added: Vec<String>,
}

/// The series of `cut` is cut once the change `tail` created its new part. `queued`: that waits,
/// and the list shows it.
pub(super) fn keep(
    ops: &Operations,
    tx: &Connection,
    (tail, queued): (&str, bool),
    cut: &Cut<'_>,
) -> DbResult<()> {
    let place = (cut.account, cut.calendar);
    let item = Event::key(tx, place, &cut.opened.id)?;
    let Some(change) = EventChange::edit(cut.opened.clone(), cut.head.clone()) else {
        return Err(DbError::Invariant("a cut that cuts nothing".into()));
    };
    let mut op = Operation::new(place.0, place.1, &item, change, now_ms());
    op.made_for = ops.account_state(tx, cut.account)?;
    op.tells = cut.head.send_invitations;
    op.queued = queued;
    // As every save does, this one keeps a series whose deletion still waits.
    call_off::<Event>(tx, cut.account, cut.calendar, &item)?;
    op.after = last_open(tx, &op)?;
    journal::put(tx, &op)?;
    tx.execute(
        "INSERT INTO series_splits
             (cut_id, tail_id, slot_ms, seen_json, apart_json, yours_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            op.id,
            tail,
            cut.slot.timestamp_millis(),
            journal::json(cut.held)?,
            journal::json(&cut.apart)?,
            journal::json(&cut.yours)?
        ],
    )?;
    Ok(())
}

/// The change the cut `op` comes after: the last one of its series that may arrive.
fn last_open(c: &Connection, op: &Operation<EventChange>) -> DbResult<Option<String>> {
    let ops = journal::of_item::<EventChange>(c, &op.account, &op.list, &op.item)?;
    let mut ops = ops.into_iter();
    let last = ops.rfind(|other| other.id != op.id && other.state.is_open());
    Ok(last.map(|op| op.id))
}

/// The cut that waits for what the change `tail` creates.
fn cut_after(c: &Connection, tail: &str) -> DbResult<Option<Operation<EventChange>>> {
    let sql = "SELECT cut_id FROM series_splits WHERE tail_id = ?1 AND stands = 0";
    let id: Option<String> = c.query_row(sql, [tail], |r| r.get(0)).optional()?;
    let cut = id.map(|id| journal::get(c, &id)).transpose()?;
    Ok(cut.flatten())
}

/// The series a change cuts, as it was seen last.
struct Seen {
    series: Event,
    /// What stood apart of it.
    apart: Vec<Event>,
    /// What of it you saw otherwise.
    yours: Vec<Event>,
    /// The occurrence its new part begins with.
    slot: DateTime<Utc>,
}

/// The series the change `cut` cuts.
fn seen_by(c: &Connection, cut: &str) -> DbResult<Option<Seen>> {
    let sql = "SELECT slot_ms, seen_json, apart_json, yours_json FROM series_splits
                WHERE cut_id = ?1";
    let kept = |r: &Row<'_>| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?));
    let kept: Option<(i64, String, String, Option<String>)> =
        c.query_row(sql, [cut], kept).optional()?;
    let Some((slot, seen, apart, yours)) = kept else {
        return Ok(None);
    };
    let (seen, apart) = (serde_json::from_str(&seen), serde_json::from_str(&apart));
    let slot = DateTime::from_timestamp_millis(slot);
    let (Ok(series), Ok(apart), Some(slot)) = (seen, apart, slot) else {
        tracing::warn!("a series that is to be split is unreadable");
        return Ok(None);
    };
    Ok(Some(Seen {
        series,
        apart,
        yours: replaced::rows_of(yours),
        slot,
    }))
}

/// The series whose new part the change `tail` creates. Not one whose account was removed.
pub(super) fn source_of(c: &Connection, tail: &str) -> DbResult<Option<Source>> {
    let cut = cut_after(c, tail)?.filter(|cut| cut.state != OperationState::GivenUp);
    let Some(cut) = cut else {
        return Ok(None);
    };
    let seen = seen_by(c, &cut.id)?;
    Ok(seen.map(|seen| Source {
        place: Replaced::of_series(&cut),
        seen: seen.series,
        apart: seen.apart,
        yours: seen.yours,
        cut: Some((cut.id, seen.slot)),
    }))
}

/// `account` goes on after you had stopped it: so do the new parts of its series, which waited
/// for that.
pub(super) fn goes_on(tx: &Connection, account: &str) -> DbResult<()> {
    let sql = "SELECT s.tail_id FROM series_splits s JOIN write_operations o ON o.id = s.cut_id
                WHERE s.stands = 0 AND o.account_id = ?1";
    let mut stmt = tx.prepare(sql)?;
    let tails = stmt.query_map([account], |r| r.get::<_, String>(0))?;
    for tail in tails.collect::<Result<Vec<_>, _>>()? {
        let new = journal::get::<EventChange>(tx, &tail)?;
        if let Some(mut new) = new.filter(|new| new.since == Some(SeriesSince::Unread)) {
            new.pause = None;
            journal::put(tx, &new)?;
        }
    }
    Ok(())
}

/// The account of the series the change `op` creates the new part of, as long as that one
/// alone says what becomes of both.
pub(super) fn old_series<C: journal::Kept>(
    c: &Connection,
    op: &Operation<C>,
) -> DbResult<Option<OldSeries>> {
    if op.split != Some(SplitPart::New) {
        return Ok(None);
    }
    let cut = cut_after(c, &op.id)?.filter(|cut| cut.state.is_open());
    let old = cut.map(|cut| {
        let paused = journal::lane(c, &cut.account)?.paused;
        let account_id = cut.account;
        Ok::<_, DbError>(OldSeries { account_id, paused })
    });
    old.transpose()
}

/// Where the other part of the series is that the change `op` splits: its account and its
/// calendar.
pub(super) fn other_place(c: &Connection, op: &str) -> DbResult<Option<(String, String)>> {
    if let Some(cut) = cut_after(c, op)? {
        return Ok(Some((cut.account, cut.list)));
    }
    let part = new_part(c, op)?;
    Ok(part.map(|part| (part.account.clone(), part.place(c).0)))
}

/// Who gets mail with the cut that goes out once the change `tail` created its new part: you
/// are asked about both before the first of them.
pub(super) fn cut_mails(c: &Connection, tail: &str) -> DbResult<Option<MailTo>> {
    let Some(cut) = cut_after(c, tail)?.filter(|cut| cut.state.is_open()) else {
        return Ok(None);
    };
    match Event::row(c, &cut.account, &cut.list, &cut.item)? {
        Some(row) => cut.mailed(c, &row, cut.tells),
        None => Ok(None),
    }
}

/// You agreed to the mail of what the change `tail` creates, and with it to that of the cut that
/// goes once it stands.
pub(super) fn cut_may_mail(tx: &Connection, tail: &str) -> DbResult<()> {
    let Some(mut cut) = cut_after(tx, tail)? else {
        return Ok(());
    };
    cut.mail = Some(MailConsent::Given);
    journal::put(tx, &cut)
}

/// Whether the guests of `new`, a new part that `account` created, were told of it. Some
/// calendars tell them, whatever you say.
fn guests_know(c: &Connection, account: &str, new: &Event, tells: bool) -> DbResult<bool> {
    let calendar = calendar_row(c, account, &new.calendar_id)?;
    Ok(mail_with(calendar.as_ref(), new, Some(new), tells) == Some(MailTo::Guests))
}

/// Whether the edit `op` tells the guests of its event.
fn mails_guests(c: &Connection, op: &Operation<EventChange>) -> DbResult<bool> {
    let Some((change, target)) =
        (op.change.as_ref()).and_then(|it| Some((it, it.target.as_ref()?)))
    else {
        return Ok(false);
    };
    let calendar = calendar_row(c, &op.account, &op.list)?;
    let mailed = mail_with(calendar.as_ref(), &change.base, Some(target), op.tells);
    Ok(mailed == Some(MailTo::Guests))
}

/// The change `op` arrived. Where it was one of the new part of a series that is still to be
/// cut, or of one of its dates, that is as it says, and its guests may know of it.
pub(super) fn guests_hear(tx: &Connection, op: &Operation<EventChange>) -> DbResult<()> {
    let change = op.change.as_ref().filter(|_| op.split.is_none());
    let Some((base, row)) = change.and_then(|it| Some((&it.base, it.target.as_ref()?))) else {
        return Ok(());
    };
    let at = (op.account.as_str(), op.list.as_str(), op.item.as_str());
    is_saved_as(tx, at, (Some(base), row), || mails_guests(tx, op))
}

/// The event `at` (its account, its calendar and its key) was saved as `row`, which nothing
/// in the journal says ([`guests_hear`]). `tells`: its guests were to be told.
pub(super) fn is_saved(
    tx: &Connection,
    at: (&str, &str, &str),
    row: &Event,
    tells: bool,
) -> DbResult<()> {
    let stood = match Event::row(tx, at.0, at.1, at.2)? {
        Some(stood) => Some(stood),
        None => Event::row(tx, at.0, at.1, series_master_id(at.2))?,
    };
    is_saved_as(tx, at, (stood.as_ref(), row), || {
        let calendar = calendar_row(tx, at.0, at.1)?;
        Ok(mail_with(calendar.as_ref(), row, Some(row), tells) == Some(MailTo::Guests))
    })
}

/// The event `at` was `stood`, and is saved as `row`. Whether that `mails` its guests.
fn is_saved_as(
    tx: &Connection,
    (account, calendar, item): (&str, &str, &str),
    (stood, row): (Option<&Event>, &Event),
    mails: impl Fn() -> DbResult<bool>,
) -> DbResult<()> {
    let at = (account, calendar, series_master_id(item));
    for cut in cuts_with_new_part(tx)? {
        let Some(mut part) = new_part(tx, &cut)?.filter(|part| !part.told) else {
            continue;
        };
        if !part.is_at(tx, at)? {
            continue;
        }
        part.told = stood.is_some_and(|stood| part.has_others(stood)) || mails()?;
        if !part.told {
            part.added.extend(row.attendees.iter().cloned());
        }
        let sql = "UPDATE series_splits SET tail_json = ?2 WHERE cut_id = ?1";
        tx.execute(sql, params![cut, journal::json(&part)?])?;
        let asks = journal::get::<EventChange>(tx, &cut)?;
        let asks = asks.filter(|op| part.told && op.since == Some(SeriesSince::Uncut));
        if let Some(mut op) = asks {
            op.since = Some(SeriesSince::UncutTold);
            journal::put(tx, &op)?;
        }
    }
    Ok(())
}

fn keep_seen(tx: &Connection, cut: &str, seen: &Event, apart: &[Event]) -> DbResult<()> {
    let sql = "UPDATE series_splits SET seen_json = ?2, apart_json = ?3 WHERE cut_id = ?1";
    tx.execute(
        sql,
        params![cut, journal::json(seen)?, journal::json(&apart)?],
    )?;
    Ok(())
}

/// The change `op` is about to cut its series, which is `row` by now, and the new part stands.
/// What somebody changed since about the dates that are to go is not in that one, and would be
/// lost: you are asked. Whether you are.
pub(super) fn asks_about_dates(
    tx: &Connection,
    op: &mut Operation<EventChange>,
    row: &Event,
    now: i64,
) -> DbResult<bool> {
    if op.split != Some(SplitPart::Cut) {
        return Ok(false);
    }
    let Some((it, part)) = seen_by(tx, &op.id)?.zip(new_part(tx, &op.id)?) else {
        return Ok(false);
    };
    let rows = occurrences_apart(tx, &op.account, &op.list, &row.id)?;
    let rows = rows_by_now(row, rows, &it.apart);
    let (seen, stood) = as_told((it.series, it.apart), &it.yours, (row, &rows));
    let since = match takes_place_alike(row, &seen) {
        false => SeriesSince::Times,
        true => {
            let made = (part.event, part.apart);
            match missed((&seen, &stood), (row, &rows), made, it.slot) {
                0 => return Ok(false),
                dates => SeriesSince::Dates(dates),
            }
        }
    };
    keep_seen(tx, &op.id, row, &rows)?;
    op.ask(now);
    op.since = Some(since);
    Ok(true)
}

/// The series the change `cut` cuts was read as `seen`, with `apart`: it is cut as it is now.
pub(super) fn is_seen_with(
    tx: &Connection,
    cut: &str,
    seen: &Event,
    apart: &[Event],
) -> DbResult<()> {
    keep_seen(tx, cut, seen, apart)?;
    let Some(mut op) = journal::get::<EventChange>(tx, cut)? else {
        return Ok(());
    };
    let Some(head) = op.change.as_ref().and_then(|change| change.target.clone()) else {
        return Ok(());
    };
    // Where it takes place at another hour by now, it ends before the same day.
    let is_moved = !EventPart::Time.same(&head, seen);
    let end = is_moved.then(|| end_for(&head, seen)).flatten();
    let rule = end.or(head.recurrence.map(|repeat| repeat.rrule));
    let head = Event {
        recurrence: rule.map(|rrule| {
            EventRecurrence::new(
                rrule,
                seen.recurrence
                    .iter()
                    .flat_map(|it| it.exceptions.clone())
                    .collect(),
            )
        }),
        send_invitations: head.send_invitations,
        truncate_tail_overrides: true,
        ..seen.clone()
    };
    match EventChange::edit(seen.clone(), head) {
        Some(change) => op.set_change(change),
        // It ends there by now without you.
        None => return Ok(()),
    }
    journal::put(tx, &op)
}

/// The new part of the series the change `cut` cuts, where that stood once.
fn new_part(c: &Connection, cut: &str) -> DbResult<Option<NewPart>> {
    let sql = "SELECT tail_json FROM series_splits WHERE cut_id = ?1";
    let part: Option<Option<String>> = c.query_row(sql, [cut], |r| r.get(0)).optional()?;
    let part = part.flatten().map(|part| serde_json::from_str(&part));
    Ok(part.transpose().unwrap_or_else(|err| {
        tracing::warn!(%err, "the new part of a series is unreadable");
        None
    }))
}

/// What the change `op` creates stands: where that is the new part of a series, the old one
/// can be cut. It may have been turned away before, and be found only now.
pub(super) fn new_part_stands(tx: &Connection, op: &str, now: i64) -> DbResult<()> {
    // It stands once its provider took it, and again once its calendar was read.
    let Some(cut) = cut_after(tx, op)? else {
        return Ok(());
    };
    let Some(op) = journal::get::<EventChange>(tx, op)? else {
        return Ok(());
    };
    if is_kept_by(tx, &op.id)?.is_none() {
        tried_again(tx, &op.id, now)?;
    }
    let told = match &op.change {
        Some(new) => guests_know(tx, &op.account, &new.base, op.tells)?,
        None => false,
    };
    let part = op.change.map(|change| NewPart {
        account: op.account,
        made_for: op.made_for,
        told,
        event: change.base,
        apart: op.occurrences,
        added: Vec::new(),
    });
    tx.execute(
        "UPDATE series_splits SET stands = 1, tail_json = ?2 WHERE tail_id = ?1",
        params![op.id, part.as_ref().map(journal::json).transpose()?],
    )?;
    let Some(mut cut) = journal::get::<EventChange>(tx, &cut.id)? else {
        return Ok(());
    };
    // So far the list showed the new part alone.
    cut.queued = true;
    if cut.state == OperationState::Refused {
        // Turned away before, it was not tried again: the series is to take place otherwise by
        // now, and is not cut.
        cut.last_error = Some(still_to_come().to_write_error());
        cut.announced = false;
        cut_is_off(tx, &mut cut, false, now)?;
    }
    journal::put(tx, &cut)
}

/// The change `tail` was to create its new part right away, and waits now: so does the cut
/// after it, and the series is shown cut.
pub(super) fn cut_waits_too(tx: &Connection, tail: &str) -> DbResult<()> {
    let mut stmt = tx.prepare_cached(
        "UPDATE write_operations SET queued = 1
          WHERE queued = 0 AND id IN (SELECT cut_id FROM series_splits WHERE tail_id = ?1)",
    )?;
    stmt.execute([tail])?;
    Ok(())
}

/// The change `tail` created its new part, and whoever sent that cuts the series right after:
/// that change, on its way from `holder` already. Were Aperio to end before, it is found and
/// goes out later. `None` where there is no such series, or something else of it goes first.
pub(super) fn goes_at_once(
    tx: &Connection,
    tail: &str,
    holder: &str,
    now: i64,
) -> DbResult<Option<Operation<EventChange>>> {
    new_part_stands(tx, tail, now)?;
    let Some(cut) = goes_next(tx, tail)? else {
        return Ok(None);
    };
    let told = new_part(tx, &cut)?.is_some_and(|part| part.told);
    let op = journal::get::<EventChange>(tx, &cut)?;
    let Some(mut op) = op.filter(|op| op.after.is_none()) else {
        return Ok(None);
    };
    if told {
        // You agreed to that for the new part, and the cut has the same guests.
        op.mail = Some(MailConsent::Given);
    }
    op.queued = false;
    op.send_by(holder);
    journal::put(tx, &op)?;
    Ok(Some(op))
}

/// The change that has to create the new part before the change `cut` goes.
pub(super) fn creates_first(c: &Connection, cut: &str) -> DbResult<Option<String>> {
    let sql =
        "SELECT tail_id FROM series_splits WHERE cut_id = ?1 AND stands = 0 AND tail_id <> ''";
    Ok(c.query_row(sql, [cut], |r| r.get(0)).optional()?)
}

/// The cuts that are still to go, or that ask you, and whose new part stands.
fn cuts_with_new_part(c: &Connection) -> DbResult<Vec<String>> {
    let sql = format!(
        "SELECT s.cut_id FROM series_splits s JOIN write_operations o ON o.id = s.cut_id
          WHERE s.stands = 1 AND o.state IN {}",
        journal::words(OperationState::is_open)
    );
    let mut stmt = c.prepare_cached(&sql)?;
    let found = stmt.query_map([], |r| r.get(0))?;
    Ok(found.collect::<Result<_, _>>()?)
}

/// Your deletion of the series the change `cut` cuts, which goes out after that.
fn deletion_behind(
    c: &Connection,
    cut: &Operation<EventChange>,
) -> DbResult<Option<Operation<EventChange>>> {
    let ops = journal::of_item::<EventChange>(c, &cut.account, &cut.list, &cut.item)?;
    let mut behind = ops.into_iter().skip_while(|op| op.id != cut.id).skip(1);
    Ok(behind.find(is_open_deletion))
}

fn is_open_deletion(op: &Operation<EventChange>) -> bool {
    op.state.is_open() && op.is_deletion() && !op.taken_back
}

/// Whether what you deleted with `deletion` was what the change `cut` was to leave of its
/// series, and not the whole of it, as it is shown once that was turned away.
fn is_of_the_rest(deletion: &Operation<EventChange>, cut: &Operation<EventChange>) -> bool {
    let rule = |op: &Operation<EventChange>| {
        let seen = op.change.as_ref().map(|change| &change.base);
        seen.and_then(|seen| seen.recurrence.as_ref().map(|it| it.rrule.clone()))
    };
    rule(deletion) != rule(cut)
}

/// The change `cut` will not cut its series, as no new part comes or that goes again. What
/// you deleted since was only what the cut was to leave, so the series stays.
fn stays_whole(tx: &Connection, cut: &Operation<EventChange>) -> DbResult<()> {
    let deletion = deletion_behind(tx, cut)?;
    let Some(deletion) = deletion.filter(|deletion| is_of_the_rest(deletion, cut)) else {
        return Ok(());
    };
    meetings::stays(tx, (&deletion.list, &deletion.item))?;
    go_on_without(tx, &deletion)?;
    journal::remove(tx, &deletion.id)
}

/// The change `op` was turned away: a series it was to create the new part of stays whole.
pub(super) fn new_part_refused(tx: &Connection, op: &str, now: i64) -> DbResult<()> {
    match cut_after(tx, op)? {
        Some(mut cut) if cut.state.is_open() => {
            stays_whole(tx, &cut)?;
            refuse(tx, &mut cut, now)?;
            // What is told of is the new part.
            cut.announced = true;
            journal::put(tx, &cut)
        }
        _ => Ok(()),
    }
}

/// The cut that waits for nothing any more, since the change `tail` created its new part.
pub(super) fn goes_next(c: &Connection, tail: &str) -> DbResult<Option<String>> {
    let sql = "SELECT s.cut_id FROM series_splits s JOIN write_operations o ON o.id = s.cut_id
                WHERE s.tail_id = ?1 AND s.stands = 1 AND o.state = ?2";
    let waiting = OperationState::Waiting.word();
    Ok(c.query_row(sql, [tail, waiting], |r| r.get(0)).optional()?)
}

/// The series (its account, its calendar and its key) the change `op`, which was turned away,
/// creates the new part of, where that cannot be cut beside what waits of it
/// ([`goes_beside_open`]), or where one of its dates is to be an event of its own: only once
/// that arrived `op` can be tried again.
pub(super) fn is_kept_by(c: &Connection, op: &str) -> DbResult<Option<(String, String, String)>> {
    let Some(cut) = cut_after(c, op)?.filter(|cut| cut.state == OperationState::Refused) else {
        return Ok(None);
    };
    let series = (cut.account.as_str(), cut.list.as_str());
    let news = replaced::creations_for_parts_of::<Event>(c, series, &cut.item)?;
    let is_free = news.is_empty() && goes_beside_open(c, &cut)?;
    Ok((!is_free).then_some((cut.account, cut.list, cut.item)))
}

/// The change `op`, which was turned away, is tried again, and with it the cut that waits for
/// what it creates.
pub(super) fn tried_again(tx: &Connection, op: &str, now: i64) -> DbResult<()> {
    match cut_after(tx, op)? {
        Some(mut cut) if cut.state == OperationState::Refused => {
            takes_its_place(tx, &mut cut)?;
            cut.start_over(now);
            journal::put(tx, &cut)
        }
        _ => Ok(()),
    }
}

/// The change `op` is dropped, and with it the cut that waits for what it was to create.
pub(super) fn new_part_dropped(tx: &Connection, op: &str) -> DbResult<()> {
    let Some(cut) = cut_after(tx, op)? else {
        return Ok(());
    };
    if cut.state.is_open() {
        stays_whole(tx, &cut)?;
        go_on_without(tx, &cut)?;
    }
    journal::remove(tx, &cut.id)
}

/// You deleted what the change `op` was to create. Where that was the new part of a series,
/// this ends where you cut it, and nothing goes on.
pub(super) fn ends_there(tx: &Connection, op: &str) -> DbResult<()> {
    tx.execute("DELETE FROM series_splits WHERE tail_id = ?1", [op])?;
    Ok(())
}

/// Whether the new part does not stand beside the series that the change `op` does not cut:
/// that is gone, or goes as you deleted it. That goes only after `op` where this is still to
/// go: dropped by your `word`, it may be followed by the deletion.
fn stands_alone(c: &Connection, op: &Operation<EventChange>, word: bool) -> DbResult<bool> {
    let is_gone = |err: &WriteError| err.class == ErrorClass::NotFound;
    Ok(op.last_error.as_ref().is_some_and(is_gone)
        || Event::row(c, &op.account, &op.list, &op.item)?.is_none()
        || (!(word && op.state.is_open()) && deletion_behind(c, op)?.is_some()))
}

/// What became of the new part of its series is nothing to the change `op` any more.
fn forget(tx: &Connection, op: &mut Operation<EventChange>) -> DbResult<()> {
    tx.execute("DELETE FROM series_splits WHERE cut_id = ?1", [&op.id])?;
    op.split = None;
    Ok(())
}

/// The event `item` was deleted. Where that was the new part of a series that is still to be
/// cut, this ends where you cut it, and nothing goes on. Nor is there anything left to ask
/// about both. Whether it was one.
pub(super) fn is_gone(tx: &Connection, at: (&str, &str, &str), now: i64) -> DbResult<bool> {
    let mut is_one = false;
    for cut in cuts_with_new_part(tx)? {
        let is_it = new_part(tx, &cut)?.map(|part| part.is_at(tx, at));
        if !is_it.transpose()?.unwrap_or(false) {
            continue;
        }
        let Some(mut op) = journal::get::<EventChange>(tx, &cut)? else {
            continue;
        };
        is_one = true;
        forget(tx, &mut op)?;
        match op.since {
            Some(since) if since.is_uncut() => {
                op.since = None;
                if op.last_error.is_none() {
                    go_on_without(tx, &op)?;
                    journal::remove(tx, &op.id)?;
                    continue;
                }
                refuse(tx, &mut op, now)?;
            }
            // It asked about dates that the new part has otherwise.
            Some(_) if op.state == OperationState::Question => op.start_over(now),
            _ => {}
        }
        journal::put(tx, &op)?;
    }
    Ok(is_one)
}

/// The cut `op` will not arrive, and the new part of its series stands. That is deleted
/// again, or you are asked first, where its guests know of it or the cut is dropped by your
/// `word`. Whether you are asked. One of this device could not be created anew where the cut
/// is tried again, so you are asked about that as well.
pub(super) fn cut_is_off(
    tx: &Connection,
    op: &mut Operation<EventChange>,
    word: bool,
    now: i64,
) -> DbResult<bool> {
    if op.split != Some(SplitPart::Cut) || op.since.is_some_and(SeriesSince::is_uncut) {
        return Ok(false);
    }
    let Some(part) = new_part(tx, &op.id)? else {
        return Ok(false);
    };
    if part.is_deleted(tx)? {
        // The series ends where you cut it, and nothing goes on.
        forget(tx, op)?;
        return Ok(false);
    }
    // Nothing is deleted any more in an account that was removed.
    if !part.is_served(tx)? || stands_alone(tx, op, word)? {
        return Ok(false);
    }
    let is_here = part.account == LOCAL_ID;
    let is_told = part.is_told(tx)?;
    if word || is_told || is_here {
        if word {
            // Nobody turned it away.
            op.last_error = None;
        }
        op.ask(now);
        op.since = Some(match is_told {
            true => SeriesSince::UncutTold,
            false => SeriesSince::Uncut,
        });
        return Ok(true);
    }
    take_back(tx, op, part, false, now)?;
    Ok(false)
}

/// You were asked whether the new part of the series the change `op` could not cut stays:
/// it goes, and its guests hear of it. The cut can be tried again where its provider turned
/// it away, and the new part created anew.
pub(super) fn new_part_goes(
    tx: &Connection,
    op: &mut Operation<EventChange>,
    now: i64,
) -> DbResult<()> {
    stays_whole(tx, op)?;
    let part = new_part(tx, &op.id)?;
    let is_here = part.as_ref().is_some_and(|part| part.account == LOCAL_ID);
    if let Some(part) = part {
        // Nothing is deleted any more in an account that was removed.
        if part.is_served(tx)? {
            let tells = part.is_told(tx)?;
            take_back(tx, op, part, tells, now)?;
        }
    }
    if is_here || op.last_error.is_none() {
        go_on_without(tx, op)?;
        return journal::remove(tx, &op.id);
    }
    op.since = None;
    refuse(tx, op, now)?;
    op.announced = true;
    journal::put(tx, op)
}

impl NewPart {
    /// Where it stands by now: its calendar, and its id there.
    fn place(&self, c: &Connection) -> (String, String) {
        let made = || (self.event.calendar_id.clone(), self.event.id.clone());
        let now = event_by_now(c, &self.event.id);
        now.or_else(|| self.stood(c)).unwrap_or_else(made)
    }

    /// Where it stood last under the id its provider gave it, also once that is gone.
    fn stood(&self, c: &Connection) -> Option<(String, String)> {
        let place = journal::place_of(c, &self.event.id).unwrap_or_else(|err| {
            tracing::warn!(%err, "where the new part of a series stood is unknown");
            None
        });
        let place = place.filter(|(account, ..)| *account == self.account);
        place.map(|(_, calendar, item)| (calendar, item))
    }

    /// Whether the event `at` (its account, its calendar and its key) is it.
    fn is_at(&self, c: &Connection, at: (&str, &str, &str)) -> DbResult<bool> {
        let (calendar, id) = self.place(c);
        let is_there = self.account == at.0 && calendar == at.1;
        Ok(is_there && Event::key(c, (at.0, at.1), &id)? == at.2)
    }

    /// Whether anything can be done with it: its account may have been removed.
    fn is_served(&self, c: &Connection) -> DbResult<bool> {
        Ok(self.account == LOCAL_ID || journal::account_kind(c, &self.account)?.is_some())
    }

    /// The changes of it that wait where it stands by now.
    fn changes(&self, c: &Connection) -> DbResult<Vec<Operation<EventChange>>> {
        let (calendar, id) = self.place(c);
        let item = Event::key(c, (&self.account, &calendar), &id)?;
        journal::of_item::<EventChange>(c, &self.account, &calendar, &item)
    }

    /// Whether you deleted it since.
    fn is_deleted(&self, c: &Connection) -> DbResult<bool> {
        if self.account != LOCAL_ID {
            return Ok(self.changes(c)?.iter().any(is_open_deletion));
        }
        let (calendar, id) = self.place(c);
        Ok(Event::original_now(c, (LOCAL_ID, &calendar), &id)?.is_none())
    }

    /// Whether guests know of it, or may: from when it was created, from what you changed
    /// since ([`guests_hear`]), or as somebody else gave it some.
    fn is_told(&self, c: &Connection) -> DbResult<bool> {
        if self.told || self.mails(c, |op| op.unsure || op.state == OperationState::Sending)? {
            return Ok(true);
        }
        let (calendar, id) = self.place(c);
        let row = Event::original_now(c, (&self.account, &calendar), &id)?;
        Ok(row.is_some_and(|row| self.has_others(&row)))
    }

    /// Whether `row` of it has guests nobody here gave it: whoever did may have told them.
    fn has_others(&self, row: &Event) -> bool {
        let is_known = |guest: &String| {
            let guest = parse(guest).1;
            let mut known = self.event.attendees.iter().chain(&self.added);
            known.any(|other| same_address(&parse(other).1, &guest))
        };
        !row.attendees.iter().all(is_known)
    }

    /// Whether a change of it that waits, of those that are `such`, mails its guests.
    fn mails(
        &self,
        c: &Connection,
        such: impl Fn(&Operation<EventChange>) -> bool,
    ) -> DbResult<bool> {
        for op in self.changes(c)?.iter().filter(|op| op.state.is_open()) {
            if such(op) && mails_guests(c, op)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// It is `row` by now, and is to be so where it is created anew: you may have changed it
    /// since it was created, or one of its dates.
    fn is_now(&mut self, c: &Connection, row: &Event) -> DbResult<()> {
        let (account, calendar) = (self.account.as_str(), row.calendar_id.as_str());
        let mut row = shown(row.clone(), &self.changes(c)?);
        if is_leaving(row.pending) {
            return Ok(());
        }
        let mut apart = occurrences_apart(c, account, calendar, &row.id)?;
        let item = Event::key(c, (account, calendar), &row.id)?;
        let waiting = journal::of_occurrences::<EventChange>(c, account, calendar, &item)?;
        for (at, op) in waiting.iter().enumerate() {
            // All of one date at once.
            if waiting[..at].iter().any(|other| other.item == op.item) {
                continue;
            }
            let ops: Vec<_> = waiting
                .iter()
                .filter(|it| it.item == op.item)
                .cloned()
                .collect();
            let stood = apart.iter().position(|row| event_key(&row.id) == op.item);
            let stood = stood.map(|at| apart.remove(at));
            let base = || op.change.as_ref().map(|change| change.base.clone());
            if let Some(date) = stood.or_else(base) {
                let date = shown(date, &ops);
                apart.push(Event {
                    cancelled: date.cancelled || is_leaving(date.pending),
                    pending: None,
                    ..date
                });
            }
        }
        // A deleted one is named by its series, or stands there as one that is called off.
        let gone = deleted(&row, &apart);
        if let Some(repeat) = &mut row.recurrence {
            repeat.exceptions = gone;
        }
        apart.retain(|row| !row.cancelled);
        self.apart = apart;
        self.told = self.is_told(c)? || self.mails(c, |_| true)?;
        if let Some(edit) = EventChange::edit(self.event.clone(), row) {
            self.event = edit.over(&self.event);
        }
        Ok(())
    }
}

/// Delete `part` again, which the change `cut` was to make room for.
fn take_back(
    tx: &Connection,
    cut: &mut Operation<EventChange>,
    mut part: NewPart,
    tells: bool,
    now: i64,
) -> DbResult<()> {
    let (calendar, id) = part.place(tx);
    let (account, made_for) = (part.account.clone(), part.made_for.clone());
    let place = (account.as_str(), calendar.as_str());
    let row = match Event::original_now(tx, place, &id)? {
        Some(row) => {
            if account != LOCAL_ID {
                part.is_now(tx, &row)?;
            }
            row
        }
        // Its calendar may not have been read since it was created.
        None => Event {
            id,
            calendar_id: calendar.clone(),
            ..part.event.clone()
        },
    };
    replaced::deleted_again(tx, place, made_for, row, tells, now)?;
    let sql = "UPDATE series_splits SET stands = 0, tail_id = '', tail_json = ?2
                WHERE cut_id = ?1";
    tx.execute(sql, params![cut.id, journal::json(&part)?])?;
    cut.split = Some(SplitPart::TakenBack);
    Ok(())
}

/// The cut `op`, which was turned away, is tried again, and its new part is created anew.
pub(super) fn made_anew(
    ops: &Operations,
    tx: &Connection,
    op: &mut Operation<EventChange>,
    now: i64,
) -> DbResult<bool> {
    if op.split != Some(SplitPart::TakenBack) {
        return Ok(false);
    }
    let Some(part) = new_part(tx, &op.id)? else {
        return Ok(false);
    };
    if !part.is_served(tx)? {
        let gone = Error::NotFound("the calendar of the new part is gone".into());
        op.last_error = Some(gone.to_write_error());
        // What came after it is not to wait for it.
        go_on_without(tx, op)?;
        op.turned_away(now);
        journal::put(tx, op)?;
        return Ok(true);
    }
    let id = name_for(None);
    let calendar = part.event.calendar_id.clone();
    let named = |row: Event| match split_override_id(&row.id) {
        Ok(Some((_, slot))) => Event {
            id: override_id(&id, slot),
            ..row
        },
        _ => row,
    };
    let event = Event {
        id: id.clone(),
        ..part.event.clone()
    };
    let mut new = Operation::new(
        &part.account,
        &calendar,
        &id,
        EventChange::new_item(event),
        now,
    );
    new.made_for = ops.account_state(tx, &part.account)?;
    new.occurrences = part.apart.into_iter().map(named).collect();
    new.tells = part.told;
    journal::put(tx, &new)?;
    let sql = "UPDATE series_splits SET stands = 0, tail_id = ?2 WHERE cut_id = ?1";
    tx.execute(sql, [&op.id, &new.id])?;
    op.split = Some(SplitPart::Waits);
    Ok(true)
}

/// The change `op` cut its series, and the new part stands: the dates that are of that one
/// now take the meetings of their own along.
pub(super) fn was_cut(tx: &Connection, op: &Operation<EventChange>) -> DbResult<()> {
    if op.split != Some(SplitPart::Cut) {
        return Ok(());
    }
    let sql = "SELECT slot_ms FROM series_splits WHERE cut_id = ?1";
    let slot: Option<i64> = tx.query_row(sql, [&op.id], |r| r.get(0)).optional()?;
    let slot = slot.and_then(DateTime::from_timestamp_millis);
    if let (Some(part), Some(slot)) = (new_part(tx, &op.id)?, slot) {
        let to = part.place(tx);
        let from = (op.list.as_str(), op.item.as_str());
        dates_go(tx, from, (&to.0, &to.1), Some(slot))?;
    }
    Ok(())
}

/// What is kept of a series that is to be split, to be spelled anew ([`super::days`]).
pub(super) struct KeptSplit {
    pub slot: DateTime<Utc>,
    pub seen: Event,
    pub apart: Vec<Event>,
    pub yours: Vec<Event>,
    pub new_part: Option<NewPart>,
}

/// Spell the whole days of what is kept of split series `anew`. One this build cannot read
/// stays as it is.
pub(super) fn respell(c: &Connection, anew: impl Fn(&mut KeptSplit)) -> DbResult<()> {
    let mut stmt = c.prepare("SELECT cut_id FROM series_splits")?;
    let cuts = stmt.query_map([], |r| r.get(0))?;
    for cut in cuts.collect::<Result<Vec<String>, _>>()? {
        let Some(seen) = seen_by(c, &cut)? else {
            continue;
        };
        let mut kept = KeptSplit {
            slot: seen.slot,
            seen: seen.series,
            apart: seen.apart,
            yours: seen.yours,
            new_part: new_part(c, &cut)?,
        };
        anew(&mut kept);
        c.execute(
            "UPDATE series_splits
                SET slot_ms = ?2, seen_json = ?3, apart_json = ?4, yours_json = ?5,
                    tail_json = coalesce(?6, tail_json)
              WHERE cut_id = ?1",
            params![
                cut,
                kept.slot.timestamp_millis(),
                journal::json(&kept.seen)?,
                journal::json(&kept.apart)?,
                journal::json(&kept.yours)?,
                kept.new_part.as_ref().map(journal::json).transpose()?
            ],
        )?;
    }
    Ok(())
}

impl Operations {
    /// The event `id` of the calendar `calendar` of this device was deleted ([`is_gone`]).
    pub(crate) fn is_gone_here(&self, calendar: &str, id: &str) {
        let done = self.db.with_immediate_tx(|tx| {
            let item = Event::key(tx, (LOCAL_ID, calendar), id)?;
            is_gone(tx, (LOCAL_ID, calendar, &item), now_ms())
        });
        match done {
            Ok(true) => {
                self.list_changed();
                self.look_again();
            }
            Ok(false) => {}
            Err(err) => tracing::warn!(%err, "a deleted event is still taken for a new part"),
        }
    }

    /// The first date that is not of the series `id` of `calendar` any more, once a change that
    /// waits has cut it: from there on it goes on in another one.
    pub(crate) fn cut_from(&self, place: (&str, &str)) -> DbResult<Option<DateTime<Utc>>> {
        self.db.with_read_conn(|c| {
            let sql = "SELECT s.slot_ms, o.list_id, o.item_id FROM series_splits s
                         JOIN write_operations o ON o.id = s.cut_id
                        WHERE o.list_id = ?1 AND o.state IN ";
            let sql = format!("{sql}{}", journal::words(OperationState::is_open));
            let mut stmt = c.prepare_cached(&sql)?;
            let rows = stmt.query_map([place.0], |r| Ok((r.get(0)?, r.get::<_, String>(2)?)))?;
            let key = event_key(place.1);
            for row in rows {
                let (slot, item): (i64, String) = row?;
                if item == key {
                    return Ok(DateTime::from_timestamp_millis(slot));
                }
            }
            Ok(None)
        })
    }

    /// The last change of the series `id` of `calendar` cuts it at `slot`, and waits. Its new
    /// part stands. `seen`: the series as its provider had it, and what stands apart of it.
    pub(crate) fn cut_waits(
        &self,
        (account, calendar, id): (&str, &str, &str),
        (seen, apart): (&Event, &[Event]),
        slot: DateTime<Utc>,
        mut new_part: NewPart,
    ) {
        let kept = self.db.with_immediate_tx(|tx| {
            let item = Event::key(tx, (account, calendar), id)?;
            let mut ops = journal::of_item::<EventChange>(tx, account, calendar, &item)?;
            ops.retain(|op| op.state.is_open());
            // It went out meanwhile.
            let Some(mut op) = ops.pop() else {
                return Ok(());
            };
            new_part.made_for = self.account_state(tx, &new_part.account)?;
            let NewPart { account, event, .. } = &new_part;
            new_part.told = guests_know(tx, account, event, new_part.told)?;
            if new_part.told {
                // You agreed to that for the new part, and the cut has the same guests.
                op.mail = Some(MailConsent::Given);
                journal::put(tx, &op)?;
            }
            tx.execute(
                "INSERT OR IGNORE INTO series_splits
                     (cut_id, tail_id, slot_ms, seen_json, apart_json, stands, tail_json)
                 VALUES (?1, '', ?2, ?3, ?4, 1, ?5)",
                params![
                    op.id,
                    slot.timestamp_millis(),
                    journal::json(seen)?,
                    journal::json(&apart)?,
                    journal::json(&new_part)?
                ],
            )?;
            Ok::<_, DbError>(())
        });
        if let Err(err) = kept {
            tracing::warn!(%err, "a cut that is turned away leaves the new part of its series");
        }
    }

    /// The new part of the series the change `cut` cuts is to be created anew: it rings as
    /// the series does, looks as it did, and takes over its meeting.
    pub(super) fn new_part_is_tied(&self, cut: &Operation<EventChange>) {
        let new = self.db.with_read_conn(|c| {
            let op = creates_first(c, &cut.id)?.map(|op| journal::get::<EventChange>(c, &op));
            Ok::<_, DbError>(op.transpose()?.flatten().and_then(|op| op.change))
        });
        let new = new.unwrap_or_else(|err| {
            tracing::warn!(%err, "the new part of a series is unknown");
            None
        });
        let Some((new, change)) = new.zip(cut.change.as_ref()) else {
            return;
        };
        let (new, shared) = (new.base, self.db.shared());
        let from = (cut.list.as_str(), change.base.id.as_str());
        let to = (new.calendar_id.as_str(), new.id.as_str());
        let links = EventLinks::new(&self.db, &self.event_log);
        let reminders = EventRemindersRepo::new(&shared).get(from.0, from.1);
        if let Ok(Some(row)) = reminders {
            let starts = new.start.to_rfc3339();
            let set = links.set_reminders(to.0, to.1, &row.reminders, &new.title, &starts);
            if let Err(err) = set {
                tracing::warn!(%err, "a new event is without its private reminders");
            }
        }
        if let Some(label) = &new.color_label {
            let colours = OverridesRepo::new(&shared);
            if let Err(err) = colours.set_event_color_label(&new.id, label.as_str()) {
                tracing::warn!(?err, "a new event is without its colour");
            }
        }
        self.meeting_goes_on_as(from, &new);
    }

    /// An error where a change of the times of the series `id` waits: the cut to `head` says by
    /// those what goes with it, so they have to arrive first.
    pub(crate) fn keeps_its_times(
        &self,
        (account, calendar): (&str, &str),
        id: &str,
        head: &Event,
    ) -> cal_core::Result<()> {
        let waits = self.db.with_read_conn(|c| {
            let item = Event::key(c, (account, calendar), id)?;
            let ops = journal::of_item::<EventChange>(c, account, calendar, &item)?;
            let open = ops.iter().filter(|op| op.state.is_open());
            let mut open = open.filter_map(|op| op.change.as_ref());
            let cut = (head, &[EventPart::Repeat][..]);
            Ok::<_, DbError>(open.any(|open| !event_change::waits_with(open, cut)))
        });
        match waits.unwrap_or(true) {
            true => Err(still_to_come()),
            false => Ok(()),
        }
    }

    /// An error where Aperio asks you about the series `id`, or about one of its occurrences from
    /// `slot` on: which of them the new part has is for you to say first.
    pub(crate) fn asks_nothing(
        &self,
        (account, calendar): (&str, &str),
        id: &str,
        slot: DateTime<Utc>,
    ) -> cal_core::Result<()> {
        let asks = self.db.with_read_conn(|c| {
            let item = Event::key(c, (account, calendar), id)?;
            let mut ops = journal::of_item::<EventChange>(c, account, calendar, &item)?;
            let mut parts = <Event as Waits>::of_parts(c, account, calendar, &item)?;
            parts.retain(|op| {
                let at = cal_core::split_override_id(&op.item).ok().flatten();
                at.is_none_or(|(_, at)| at >= slot)
            });
            ops.append(&mut parts);
            Ok::<_, DbError>(ops.iter().any(|op| op.state == OperationState::Question))
        });
        match asks.unwrap_or(true) {
            true => Err(still_to_come()),
            false => Ok(()),
        }
    }

    /// An error where the event `id` of `calendar` is the new part of a series that waits to be
    /// cut: that is created first, and turned away, the cut takes the new part back, and has to
    /// find it whole where it is.
    pub(crate) fn is_no_new_part(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
    ) -> cal_core::Result<()> {
        let is_one = self.db.with_read_conn(|c| {
            // It may have been opened under the name Aperio gave it, and stand by now.
            let item = Event::key(c, (account, calendar), &id_by_now(c, id))?;
            let ops = journal::of_item::<EventChange>(c, account, calendar, &item)?;
            if let Some(op) = creation(&ops) {
                // One given up with the account of the series has nothing left to cut.
                let cut = cut_after(c, &op.id)?;
                if cut.is_some_and(|cut| cut.state != OperationState::GivenUp) {
                    return Ok(true);
                }
            }
            for cut in cuts_with_new_part(c)? {
                let part = new_part(c, &cut)?.filter(|part| part.account == account);
                let Some((list, id)) = part.map(|part| part.place(c)) else {
                    continue;
                };
                if list == calendar && Event::key(c, (account, calendar), &id)? == item {
                    return Ok(true);
                }
            }
            Ok::<_, DbError>(false)
        });
        let is_one = is_one.unwrap_or_else(|err| {
            tracing::warn!(%err, "whether an event is the new part of a series is unknown");
            false
        });
        match is_one {
            true => Err(still_to_come()),
            false => Ok(()),
        }
    }

    /// An error where the series `id` of `calendar` waits to be cut: it is no other one yet,
    /// so its times are not changed, nor is it split again or moved.
    pub(crate) fn is_whole(&self, account: &str, calendar: &str, id: &str) -> cal_core::Result<()> {
        let waits = self.db.with_read_conn(|c| {
            let item = Event::key(c, (account, calendar), &id_by_now(c, id))?;
            let ops = journal::of_item::<EventChange>(c, account, calendar, &item)?;
            let cuts = |op: &Operation<_>| op.split.is_some_and(|part| part != SplitPart::New);
            Ok::<_, DbError>(ops.iter().any(|op| op.state.is_open() && cuts(op)))
        });
        let waits = waits.unwrap_or_else(|err| {
            tracing::warn!(%err, "whether a series is being split is unknown");
            false
        });
        match waits {
            true => Err(still_to_come()),
            false => Ok(()),
        }
    }
}
