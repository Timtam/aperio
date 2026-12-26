//! The meeting of an event goes where its event goes. It takes the title and the time the
//! event was saved with ([`follows`]), the meeting of a series also how that repeats and
//! which of its dates are different ([`crate::meeting_plan`]). Where that goes on as another
//! series, it goes over to that ([`crate::meeting_successors`]). And it goes too where that
//! was asked for as the event was deleted
//! ([`crate::meetings::MeetingsRepo::goes_along`]). Only once the event has
//! arrived, so a change that is turned away leaves the meeting as it is. What cannot arrive at
//! once waits like any other change: a meeting nobody moves or takes down stands in the
//! calendars of its guests.

use std::ops::ControlFlow;
use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::attendee::MailTo;
use cal_core::booked_meeting::{BookedMeeting, MeetingField};
use cal_core::operation::{Change, Next, OperationKind, OperationState, PendingMark, Subject};
use cal_core::{occurrence_of, override_id, series_master_id, split_override_id};
use cal_core::{Event, WriteRefusal};
use chrono::{DateTime, Utc};
use rusqlite::Connection;
use vc_core::{MeetingRemoval, VcError};

use super::journal::{self, Operation};
use super::list::{PendingEdit, PendingWhat};
use super::runner::{Adapters, Ready, Sending};
use super::{go_on_without, keep_behind, laid, links, Joins, Note, Operations, Run, Waits};
use crate::account_gate::now_ms;
use crate::cache::{event_key, kept_series_rows, names_the_same};
use crate::cache::{CacheStore, SeriesReach, SeriesRows, SyncScope};
use crate::db::{DbError, DbResult};
use crate::event_meetings::{carries, take_down};
use crate::meeting_plan::{has_date, is_to_come, told, until_it_passes, wanted};
use crate::meeting_successors::{
    falls_out, goes_on_as, next_of, next_of_each, passes_on, successor, Successor,
};
use crate::meetings::{
    booked, bound_dates, bound_to, came, comes_again, dates_come, follows, said, seen,
    service_tells, settled, takes_along, unbooked, EventMeeting, MeetingsRepo,
};
use crate::vc_calendar;

impl Waits for BookedMeeting {
    fn row(c: &Connection, account: &str, _list: &str, id: &str) -> DbResult<Option<Self>> {
        booked(c, account, id)
    }

    /// None is created here.
    fn rows_like(_c: &Connection, _place: (&str, &str), _item: &Self) -> DbResult<Vec<Self>> {
        Ok(Vec::new())
    }

    fn created(
        _c: &Connection,
        _account: &str,
        _list: &str,
        _created: &str,
    ) -> DbResult<Option<Self>> {
        Ok(None)
    }

    fn put_row(&self, c: &Connection, account: &str, _list: &str, _id: &str) -> DbResult<()> {
        said(c, account, self)
    }

    fn drop_row(c: &Connection, account: &str, _list: &str, id: &str) -> DbResult<()> {
        unbooked(c, account, id)
    }

    /// Nothing of it is compared: it goes whatever it has become.
    async fn reread(
        _cache: &CacheStore,
        _adapters: &Adapters,
        _op: &Operation<Change<Self>>,
    ) -> cal_core::Result<DbResult<Option<bool>>> {
        Ok(Ok(Some(false)))
    }

    async fn send(
        _cache: &CacheStore,
        adapters: &Adapters,
        _account: &str,
        sending: Sending<Self>,
    ) -> cal_core::Result<Option<Self>> {
        let service = adapters.meetings()?;
        if sending.kind.is_deletion() {
            let removal = MeetingRemoval::new(sending.item.id, sending.tells);
            take_down(service, removal).await?;
            return Ok(None);
        }
        // What nobody wrote down is told anew.
        let had = sending.over.unwrap_or_default();
        let now = sending.item;
        if let Some(change) = told(&had, &now, sending.tells, instant(now_ms())) {
            let done = service.update_meeting(change).await;
            done.map_err(VcError::into_core)?;
        }
        Ok(Some(now))
    }

    /// It takes what its event has, whatever its service was told since. Taken out of the
    /// event meanwhile, or told that already, it has nothing to take; nor has it where the
    /// event has begun while this waited ([`told`]).
    fn prepared(
        _operations: &Operations,
        tx: &Connection,
        mut op: Operation<Change<Self>>,
        row: Option<&Self>,
        now: i64,
    ) -> DbResult<ControlFlow<Ready<Self>, Operation<Change<Self>>>> {
        if op.is_deletion() {
            return Ok(ControlFlow::Continue(op));
        }
        let wanted = op.change.as_ref().and_then(|change| change.target.as_ref());
        let change = row
            .zip(wanted)
            .filter(|(row, wanted)| told(row, wanted, op.tells, instant(now)).is_some())
            .and_then(|(row, wanted)| Change::edit(row.clone(), wanted.clone()));
        let Some(change) = change else {
            withdraw(tx, &op, row)?;
            return Ok(ControlFlow::Break(Ready::Settled));
        };
        op.set_change(change);
        Ok(ControlFlow::Continue(op))
    }

    /// The meeting keeps what it has, and is not told the same at the next save of its
    /// event: that is as good as said.
    fn stays_when_dropped(
        tx: &Connection,
        op: &Operation<Change<Self>>,
        _now: i64,
    ) -> DbResult<bool> {
        let ops = journal::of_item::<Change<Self>>(tx, &op.account, &op.list, &op.item)?;
        let is_last = ops.last().is_some_and(|last| last.id == op.id);
        let row = Self::row(tx, &op.account, &op.list, &op.item)?;
        if let (true, false, Some(row)) = (is_last, op.is_deletion(), row) {
            said(tx, &op.account, &laid(&row, &[op]))?;
        }
        Ok(false)
    }

    /// Its service mails the guests where nobody else tells them.
    fn mailed(
        _c: &Connection,
        _op: &Operation<Change<Self>>,
        _row: &Self,
        _edit: Option<&Self>,
        tells: bool,
    ) -> DbResult<Option<MailTo>> {
        Ok(tells.then_some(MailTo::Guests))
    }

    /// The calendar that lists the account's meetings showed it.
    fn is_over(
        operations: &Operations,
        _kind: OperationKind,
        (account, list): (&str, &str),
        _id: &str,
        _row: Option<&Self>,
    ) {
        let _ = operations
            .cache
            .invalidate(account, SyncScope::Events, list);
    }

    fn marked(self, _pending: Option<PendingMark>) -> Self {
        self
    }

    fn that_was(self, _name: &str) -> Self {
        self
    }

    fn what(edit: PendingEdit<Self, MeetingField>) -> PendingWhat {
        PendingWhat::Meeting(Box::new(edit))
    }
}

/// Whether the calendar was read since something was written to it.
fn is_read(rows: &SeriesRows) -> bool {
    !matches!(rows.reach, SeriesReach::Unknown)
}

fn instant(now: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(now).unwrap_or_default()
}

/// The meeting that its service had like `row` before the change `op`, of which nobody knows
/// how much arrived. It may repeat by now.
fn unknown_after(op: &Operation<Change<BookedMeeting>>, row: &BookedMeeting) -> BookedMeeting {
    let wanted = op.change.as_ref().and_then(|change| change.target.as_ref());
    let repeat = || wanted.and_then(|wanted| wanted.repeat.clone());
    BookedMeeting {
        end: None,
        repeat: row.repeat.clone().or_else(repeat),
        ..row.clone()
    }
}

/// The change `op` of a meeting that its service has like `row` is not to go out any more.
/// Where its answer was lost, nobody knows whether the service has it, so the meeting is
/// told everything with the next change.
fn withdraw(
    tx: &Connection,
    op: &Operation<Change<BookedMeeting>>,
    row: Option<&BookedMeeting>,
) -> DbResult<()> {
    if let Some(row) = row.filter(|_| op.unsure) {
        said(tx, &op.account, &unknown_after(op, row))?;
    }
    tracing::info!("a change of a meeting is not sent any more");
    go_on_without(tx, op)?;
    journal::remove(tx, &op.id)
}

/// A change of a meeting, as it was put into the queue.
struct Kept {
    account: String,
    /// `None` where nothing is left to send: it took back what waited.
    op: Option<String>,
}

/// What becomes of a meeting of `account`.
struct Meant {
    account: String,
    /// As its service was told of it.
    meeting: BookedMeeting,
    next: Next<BookedMeeting>,
    /// Whether its service tells the guests.
    tells: bool,
}

impl Operations {
    /// The event `id` of `calendar` was deleted at once, as you asked. Its meeting goes at
    /// once too, where nothing holds its account; the event is gone either way.
    pub(crate) async fn meeting_goes(self: &Arc<Self>, calendar: &str, id: &str) {
        for kept in self.keep_meetings(calendar, id) {
            self.meeting_at_once(kept).await;
        }
    }

    /// The event stands as `event` now, at once. So does its meeting, where nothing holds
    /// its account.
    pub(crate) async fn meeting_moves(self: &Arc<Self>, event: &Event) {
        for kept in self.kept_moves(event) {
            self.meeting_at_once(kept).await;
        }
    }

    /// Send the change `kept`, or let it wait where something holds its account.
    async fn meeting_at_once(self: &Arc<Self>, kept: Kept) {
        let goes = self.goes_at_once(&kept.account);
        if let Some(op) = kept.op.filter(|_| goes) {
            // What you do now goes out with its mail, and it is said here what became of it.
            let _asked = Note::take(&self.asked, vec![op.clone()]);
            let _agreed = Note::take(&self.agreed, vec![op.clone()]);
            self.run(Run::Operation(op.clone())).await;
            self.meeting_went(&op);
        }
        self.list_changed();
        self.wake.notify_one();
    }

    /// The occurrence `id` of a series in `calendar` was deleted at once. So the meeting of
    /// the series does not take place then either. Any other event may have left its meeting
    /// to the series it goes on as, or have been that series.
    pub(crate) async fn meeting_skips(self: &Arc<Self>, calendar: &str, id: &str) {
        match self.kept_skip(calendar, id) {
            Some(kept) => self.meeting_at_once(kept).await,
            None => self.wake.notify_one(),
        }
    }

    /// The series at `from` (its calendar and its id) is to end where `tail` goes on, which
    /// takes over its meeting then. Its service is not told of that end.
    pub(crate) fn meeting_goes_on_as(&self, from: (&str, &str), tail: &Event) {
        let kept = self.db.with_immediate_tx(|tx| goes_on_as(tx, from, tail));
        if let Err(err) = kept {
            tracing::warn!(%err, "the meeting of a series stays with its old part");
        }
    }

    /// A series was split: it ends as `head`, and goes on as `tail`. The dates that are of the
    /// new part now take the meetings of their own along.
    pub(crate) fn dates_go_on(&self, head: &Event, tail: &Event) {
        let from = (head.calendar_id.as_str(), head.id.as_str());
        let moved = self
            .db
            .with_read_conn(|c| bound_dates(c, from))
            .and_then(|dates| {
                for bound in dates {
                    let slot = split_override_id(&bound.event_id).ok().flatten();
                    let Some((_, slot)) = slot.filter(|(_, slot)| !has_date(head, *slot)) else {
                        continue;
                    };
                    let id = override_id(&tail.id, slot);
                    self.is_now((from.0, &bound.event_id), (&tail.calendar_id, &id))?;
                }
                Ok(())
            });
        if let Err(err) = moved {
            tracing::warn!(%err, "the meetings of some dates stay with the old part of a series");
        }
    }

    /// The meeting of the event at `from` (its calendar and its id) is that of the one at `to`
    /// now.
    fn is_now(&self, from: (&str, &str), to: (&str, &str)) -> DbResult<()> {
        let moved = MeetingsRepo::new(&self.db.shared()).moved(from, to);
        moved.map_err(|err| DbError::Invariant(err.to_string()))
    }

    /// A series was split at once: it ends as `head`, and goes on as `tail`. Where the old
    /// part has no date left, the meeting is the other one's at once too, where nothing holds
    /// its account.
    pub(crate) async fn meeting_passes(self: &Arc<Self>, head: &Event, tail: &Event) {
        self.meetings_pass(&[head, tail]);
        self.meeting_moves(tail).await;
    }

    /// The meetings whose series has no date left go over to the series that one goes on
    /// as, and on from there where that has none left either. How the events `saved` just
    /// now stand, no calendar was read for yet.
    fn meetings_pass(&self, saved: &[&Event]) {
        // Each time there is one less that is to take over a meeting.
        loop {
            let found = self.db.with_read_conn(next_of_each);
            let found = found.unwrap_or_else(|err| {
                tracing::warn!(%err, "whether a meeting goes over to another series is unknown");
                Vec::new()
            });
            let passed = found.iter().filter(|next| {
                self.passes_to(next, saved).unwrap_or_else(|err| {
                    tracing::warn!(%err, "a meeting could not go over to another series");
                    false
                })
            });
            if passed.count() == 0 {
                return;
            }
        }
    }

    /// [`Self::meetings_pass`] for one. It stays where it is unless both are at hand, and
    /// for good where the new part was given another place to meet. Whether it was settled.
    fn passes_to(&self, next: &Successor, saved: &[&Event]) -> DbResult<bool> {
        let at_hand = |(calendar, id): &(String, String)| {
            let key = event_key(id);
            let is_it =
                |event: &&&Event| event.calendar_id == *calendar && event_key(&event.id) == key;
            match saved.iter().find(is_it) {
                Some(event) => Ok(Some(Event::clone(event))),
                None => self.at_hand(calendar, id),
            }
        };
        let Some(tail) = at_hand(&next.event)? else {
            return Ok(false);
        };
        if !carries(&tail, &next.link) {
            self.db.with_immediate_tx(|tx| falls_out(tx, next))?;
            return Ok(true);
        }
        let Some(head) = at_hand(&next.of)? else {
            return Ok(false);
        };
        let (account, id) = (&next.meeting.0, &next.meeting.1);
        let had = self.db.with_read_conn(|c| booked(c, account, id))?;
        let had = had.unwrap_or_default();
        let left = wanted(id, &head, &self.dates_of(&head), &had.apart);
        // While it takes place its service may take nothing.
        let begun = instant(now_ms()) - (head.end - head.start);
        if is_to_come(&left, begun) {
            return Ok(false);
        }
        self.db.with_immediate_tx(|tx| passes_on(tx, next))?;
        Ok(true)
    }

    /// The deletion of the event `id` of `calendar` waited, and arrived now.
    pub(super) fn meeting_follows(&self, calendar: &str, id: &str) {
        let gone = !self.keep_meetings(calendar, id).is_empty();
        if gone || self.kept_skip(calendar, id).is_some() {
            self.list_changed();
            self.wake.notify_one();
        }
    }

    /// The save of an event waited and arrived now, as `event`.
    pub(super) fn meeting_moves_too(&self, event: &Event) {
        if !self.kept_moves(event).is_empty() {
            self.list_changed();
            self.wake.notify_one();
        }
    }

    /// The meeting of the event `id` of `calendar` did not take all yet that became of that
    /// ([`came`]). Whether there is something to tell it; nothing where the event is not at
    /// hand, so that it is looked at another time.
    fn meeting_comes(&self, calendar: &str, id: &str) -> DbResult<bool> {
        if series_master_id(id) != id {
            return self.date_comes(calendar, id);
        }
        let Some(event) = self.at_hand(calendar, id)? else {
            return Ok(false);
        };
        let is_all = event.recurrence.is_none() || is_read(&self.dates_of(&event));
        let moves = self.keep_move(&event)?.is_some();
        self.db
            .with_immediate_tx(|tx| seen(tx, id, &event, is_all))?;
        Ok(moves)
    }

    /// [`Self::meeting_comes`] for a date with a meeting of its own. Its series was saved
    /// since, so it may be another date by now: then it is found by its link.
    fn date_comes(&self, calendar: &str, id: &str) -> DbResult<bool> {
        let Some(series) = self.at_hand(calendar, series_master_id(id))? else {
            return Ok(false);
        };
        let rows = self.rows_of(&series);
        let bound = self.db.with_read_conn(|c| bound_to(c, (calendar, id)))?;
        let Some(bound) = bound.filter(|_| is_read(&rows)) else {
            return Ok(false);
        };
        let place = (calendar, series.id.as_str());
        let mut others = self.db.with_read_conn(|c| bound_dates(c, place))?;
        others.retain(|other| other.event_id != bound.event_id);
        let is_others = |row: &Event| {
            let is_it = |id: &str| names_the_same(&row.id, id, series.all_day);
            others.iter().any(|other| is_it(&other.event_id))
        };
        let names_it = |row: &&Event| names_the_same(&row.id, id, series.all_day);
        let leads_there = |row: &&Event| carries(row, &bound.join_url);
        let held = || rows.rows.iter().filter(|row| !row.cancelled);
        // Where several lead there, none of them is known to be it.
        let only = || {
            let mut led = held().filter(|row| leads_there(row) && !is_others(row));
            led.next().filter(|_| led.next().is_none())
        };
        let row = held()
            .find(|row| names_it(row) && leads_there(row))
            .or_else(only)
            .or_else(|| held().find(names_it));
        let Some(row) = row else {
            let slot = split_override_id(&bound.event_id).ok().flatten();
            // One further ahead than the calendar was read is found another time.
            if slot.is_some_and(|(_, slot)| rows.reach.holds(slot)) {
                self.db
                    .with_immediate_tx(|tx| settled(tx, &bound.event_id))?;
            }
            return Ok(false);
        };
        self.is_now((calendar, &bound.event_id), (&row.calendar_id, &row.id))?;
        let moves = !self.kept_moves(row).is_empty();
        self.db
            .with_immediate_tx(|tx| seen(tx, &row.id, row, true))?;
        Ok(moves)
    }

    /// [`Self::rows_of`] as the meeting of the series is to have them: a date with a meeting of
    /// its own is none of that.
    fn dates_of(&self, event: &Event) -> SeriesRows {
        if event.recurrence.is_none() {
            return SeriesRows {
                rows: Vec::new(),
                reach: SeriesReach::Complete,
            };
        }
        let mut found = self.rows_of(event);
        let place = (event.calendar_id.as_str(), event.id.as_str());
        let bound = self
            .db
            .with_read_conn(|c| DbResult::Ok((bound_to(c, place)?, bound_dates(c, place)?)));
        let (own, dates) = bound.unwrap_or_else(|err| {
            tracing::warn!(%err, "which dates of a series have meetings of their own is unknown");
            (None, Vec::new())
        });
        let meeting = |bound: &EventMeeting| (bound.account_id.clone(), bound.meeting_id.clone());
        let own = own.as_ref().map(meeting);
        for date in dates.iter().filter(|date| own != Some(meeting(date))) {
            let Ok(Some((_, slot))) = split_override_id(&date.event_id) else {
                continue;
            };
            let is_it = |row: &&mut Event| names_the_same(&row.id, &date.event_id, event.all_day);
            match found.rows.iter_mut().find(is_it) {
                Some(row) => row.cancelled = true,
                None => found.rows.push(Event {
                    cancelled: true,
                    ..occurrence_of(event, slot)
                }),
            }
        }
        found
    }

    /// The dates of the series `event` that are different, as far as they are known.
    pub(crate) fn rows_of(&self, event: &Event) -> SeriesRows {
        let place = (&event.calendar_id, &event.id);
        let rows = kept_series_rows(&self.registry, &self.cache, place.0, place.1);
        rows.unwrap_or_else(|err| {
            tracing::warn!(%err, "which dates of a series are different is unknown");
            SeriesRows {
                rows: Vec::new(),
                reach: SeriesReach::Unknown,
            }
        })
    }

    /// The event `id` of `calendar` as its provider has it, where that is known here.
    fn at_hand(&self, calendar: &str, id: &str) -> DbResult<Option<Event>> {
        let Some(account) = self.registry.account_for_calendar(calendar) else {
            let event = LocalAdapter::new(self.db.shared()).get_event_by_id(id);
            return event.map_err(|err| DbError::Invariant(err.to_string()));
        };
        self.db
            .with_read_conn(|c| Event::row(c, &account, calendar, id))
    }

    /// The meetings of new events of which it is known by now what became of them: those that
    /// stand take their meeting along, and those you deleted are not to come any more, though
    /// something of them had gone out already, so their meetings go. And those of series whose
    /// dates are read by now, or that go on as another one. Whether something is to be sent for
    /// that.
    pub(super) fn meetings_follow(&self) -> bool {
        self.meetings_pass(&[]);
        let found = self
            .db
            .with_read_conn(|c| DbResult::Ok((came(c)?, links::gone_with_their_meeting(c)?)));
        let (stand, gone) = match found {
            Ok(found) => found,
            Err(err) => {
                tracing::warn!(%err, "whether a meeting goes with its event is unknown");
                return false;
            }
        };
        let mut follows = false;
        for (calendar, id) in stand {
            match self.meeting_comes(&calendar, &id) {
                Ok(moves) => follows |= moves,
                Err(err) => tracing::warn!(%err, "the meeting of an event could not be told of it"),
            }
        }
        for (calendar, name) in gone {
            follows |= !self.keep_meetings(&calendar, &name).is_empty();
        }
        if follows {
            self.wake.notify_one();
        }
        follows
    }

    /// [`Self::keep_meeting`] for the event `id` of `calendar`, and where that is a series for
    /// each of its dates.
    fn keep_meetings(&self, calendar: &str, id: &str) -> Vec<Kept> {
        let dates = self.db.with_read_conn(|c| bound_dates(c, (calendar, id)));
        let dates = dates.unwrap_or_else(|err| {
            tracing::warn!(%err, "the meetings of the dates of a deleted series are unknown");
            Vec::new()
        });
        let dates = dates.iter().map(|bound| bound.event_id.as_str());
        let of = std::iter::once(id).chain(dates);
        of.filter_map(|id| self.keep_meeting(calendar, id))
            .collect()
    }

    /// Put the deletion of the meeting the event `id` of `calendar` had into the queue,
    /// where it goes with the event.
    fn keep_meeting(&self, calendar: &str, id: &str) -> Option<Kept> {
        let kept = self.db.with_immediate_tx(|tx| {
            let Some((account, meeting, tells)) = takes_along(tx, (calendar, id))? else {
                return Ok(None);
            };
            let next = Next::Delete;
            let meant = Meant {
                account,
                meeting,
                next,
                tells,
            };
            let op = self.keep_meant(tx, &meant)?;
            let account = meant.account;
            Ok(op.map(|op| Kept {
                account,
                op: Some(op),
            }))
        });
        kept.unwrap_or_else(|err| {
            tracing::warn!(%err, "the meeting of a deleted event could not be put into the queue");
            None
        })
    }

    /// [`Self::kept_move`] for the series of the occurrence `id` of `calendar`, which is
    /// gone. Nothing for an event that is no occurrence.
    fn kept_skip(&self, calendar: &str, id: &str) -> Option<Kept> {
        let series = series_master_id(id);
        if series == id {
            return None;
        }
        let series = self.at_hand(calendar, series).unwrap_or_else(|err| {
            tracing::warn!(%err, "the series of a deleted occurrence could not be read");
            None
        });
        self.kept_move(&series?)
    }

    /// [`Self::kept_move`], and for a date with a meeting of its own also for its series, whose
    /// meeting leaves it out.
    fn kept_moves(&self, event: &Event) -> Vec<Kept> {
        let own = self.kept_move(event);
        let of_series = match self.has_its_own(event) {
            Ok(true) => self.kept_skip(&event.calendar_id, &event.id),
            _ => None,
        };
        own.into_iter().chain(of_series).collect()
    }

    /// Whether `event` is a date of a series with a meeting of its own.
    fn has_its_own(&self, event: &Event) -> DbResult<bool> {
        let place = (event.calendar_id.as_str(), event.id.as_str());
        let bound = match series_master_id(place.1) == place.1 {
            true => None,
            false => self.db.with_read_conn(|c| bound_to(c, place))?,
        };
        Ok(bound.is_some())
    }

    /// [`Self::keep_move`] for an event that stands either way.
    fn kept_move(&self, event: &Event) -> Option<Kept> {
        self.keep_move(event).unwrap_or_else(|err| {
            tracing::warn!(%err, "the meeting of an event could not be told what that became");
            None
        })
    }

    /// Put into the queue what the meeting of `event` is to take of that: nothing where it
    /// is told already, or was turned away, or where somebody else organizes the event. Once
    /// the event has begun, what waited for its meeting comes too late as well. An
    /// occurrence without a meeting of its own has that of its series, and is a date of that
    /// which is different.
    fn keep_move(&self, event: &Event) -> DbResult<Option<Kept>> {
        if event.organized_elsewhere {
            return Ok(None);
        }
        let series = series_master_id(&event.id);
        if series != event.id && !self.has_its_own(event)? {
            let series = self.at_hand(&event.calendar_id, series)?;
            return series.map_or(Ok(None), |series| self.keep_move(&series));
        }
        let place = (event.calendar_id.as_str(), event.id.as_str());
        self.stays_out(event)?;
        let rows = self.dates_of(event);
        let is_unread = !is_read(&rows);
        if is_unread {
            self.db.with_immediate_tx(|tx| dates_come(tx, place))?;
        }
        let Some((account, id)) = self.db.with_read_conn(|c| follows(c, place))? else {
            return Ok(None);
        };
        let tells = service_tells(&self.registry, &self.cache, event);
        let now = instant(now_ms());
        self.db.with_immediate_tx(|tx| {
            if is_unread {
                comes_again(tx, place)?;
            }
            let Some(mut meeting) = booked(tx, &account, &id)? else {
                return Ok(None);
            };
            let list = vc_calendar::calendar_id_for(&account);
            let key = BookedMeeting::key(tx, (&account, &list), &meeting.id)?;
            let mut left = journal::of_item::<Change<BookedMeeting>>(tx, &account, &list, &key)?;
            left.retain(|op| op.state != OperationState::Landed && !op.is_deletion());
            let has = laid(&meeting, &left.iter().collect::<Vec<_>>());
            let mut wanted = wanted(&id, event, &rows, &has.apart);
            if next_of(tx, (&account, &id))?.is_some() {
                wanted = until_it_passes(wanted, &has);
            }
            if told(&has, &wanted, tells, now).is_none() {
                if is_to_come(&wanted, now) {
                    return Ok(None);
                }
                left.retain(|op| op.state != OperationState::Sending);
                for op in &left {
                    withdraw(tx, op, Some(&meeting))?;
                }
                return Ok((!left.is_empty()).then_some(Kept { account, op: None }));
            }
            // Nobody is told of a meeting that only its service hears of anew.
            let is_known = meeting.end.is_some();
            let of_before = BookedMeeting {
                end: wanted.end,
                ..meeting.clone()
            };
            let is_changed = of_before != wanted;
            // What was turned away is not to come any more: this says all there is to say
            // of the meeting, and tried again the other would take it from its event. Of
            // several dates its service may have taken some, unless it was never asked.
            let was_asked = |op: &Operation<Change<BookedMeeting>>| {
                let refusal = op.last_error.as_ref().and_then(|err| err.refusal);
                refusal != Some(WriteRefusal::MeetingRuleNotStorable)
            };
            for op in left.iter().filter(|op| !op.state.is_open()) {
                let target = op.change.as_ref().and_then(|change| change.target.as_ref());
                let target = target.filter(|_| was_asked(op));
                if target.is_some_and(|target| target.apart != meeting.apart) {
                    meeting = unknown_after(op, &meeting);
                    said(tx, &account, &meeting)?;
                }
                journal::remove(tx, &op.id)?;
            }
            let next = Next::Edit(Box::new(wanted));
            let meant = Meant {
                account,
                meeting,
                next,
                tells: tells && (is_known || is_changed),
            };
            let op = self.keep_meant(tx, &meant)?;
            let account = meant.account;
            Ok(Some(Kept { account, op }))
        })
    }

    /// `event` was saved. It does not take over a meeting any more whose link it does not
    /// carry.
    fn stays_out(&self, event: &Event) -> DbResult<()> {
        let place = (event.calendar_id.as_str(), event.id.as_str());
        let next = self.db.with_read_conn(|c| successor(c, place))?;
        if let Some(next) = next.filter(|next| !carries(event, &next.link)) {
            self.db.with_immediate_tx(|tx| falls_out(tx, &next))?;
            self.wake.notify_one();
        }
        Ok(())
    }

    /// Put what is `meant` for a meeting into the queue: one with what waits of it already,
    /// or behind that. Nothing where it is deleted already, or nothing of it is left to send.
    /// Where what waits was made for other settings of the account, that stays so: it asks
    /// before it goes out, and there is nobody to turn this away for.
    fn keep_meant(&self, tx: &Connection, meant: &Meant) -> DbResult<Option<String>> {
        let (account, meeting) = (&meant.account, meant.meeting.clone());
        let (next, tells) = (meant.next.clone(), meant.tells);
        let now = now_ms();
        let made_for = self.account_state(tx, account)?;
        let list = vc_calendar::calendar_id_for(account);
        let key = BookedMeeting::key(tx, (account, &list), &meeting.id)?;
        let ops = journal::of_item::<Change<BookedMeeting>>(tx, account, &list, &key)?;
        let open: Vec<_> = ops.iter().filter(|op| op.state.is_open()).collect();
        let stands = |op: &&Operation<Change<BookedMeeting>>| {
            // Or a newer version of Aperio wrote it.
            op.is_deletion() || op.change.is_none()
        };
        if open.iter().any(stands) {
            return Ok(None);
        }
        let op = if open.is_empty() {
            let change = match next {
                Next::Edit(wanted) => Change::edit(meeting, *wanted),
                Next::Own(own) => Some(*own),
                Next::Delete => Some(Change::deletion(meeting)),
            };
            let Some(change) = change else {
                return Ok(None);
            };
            let mut op = Operation::new(account, &list, &key, change, now);
            op.made_for = made_for;
            op.tells = tells;
            journal::put(tx, &op)?;
            Some(op.id)
        } else {
            let joins = Joins {
                made_for,
                by_itself: false,
                tells,
                carried: false,
                apart: false,
                again: None,
            };
            keep_behind(tx, &meeting, &open, next, joins, now)?
        };
        Ok(op)
    }

    /// Whether nothing holds what is made to the meetings of `account`.
    fn goes_at_once(&self, account: &str) -> bool {
        let now = now_ms();
        let lane = self.db.with_read_conn(|c| journal::lane(c, account));
        self.told_to_wait(account, Subject::Meeting, now).is_none()
            && lane.is_ok_and(|lane| !lane.keeps_saves(now))
    }

    /// The change `op` went out with that of its event: nobody saw it wait, so it is
    /// no news that it arrived.
    fn meeting_went(&self, op: &str) {
        let done = self.db.with_immediate_tx(|tx| {
            let now = journal::get::<Change<BookedMeeting>>(tx, op)?;
            if now.is_some_and(|now| now.state == OperationState::Landed) {
                journal::remove(tx, op)?;
            }
            Ok(())
        });
        if let Err(err) = done {
            tracing::warn!(%err, "a change of a meeting stays in the list");
        }
    }
}
