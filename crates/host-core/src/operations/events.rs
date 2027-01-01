//! The changes of events that wait. What is the same for every item is
//! [`super::items`]' and the runner's.
//!
//! Before an event goes out only it is read, not its calendar, so "not in the store"
//! says nothing before that: the store may hold no more than some months of a calendar.
//! Where its guests would get mail you are asked then ([`Waits::mailed`]).
//!
//! An occurrence of a series waits by itself, after what waits of its series. Its
//! provider need not have a row of it: it stands as its series has it then, and what
//! goes out makes one. One behind the end a change that waits gives its series
//! ([`ends_before`]) is not shown any more, and what waits of it is over once that
//! arrived; until then you may discard the one and have the other again.
//!
//! Your answer to an invitation is no save of the event: it goes out in a request of its
//! own ([`rsvp`]), beside the changes of the event, and always with your word.

use std::collections::HashMap;
use std::ops::ControlFlow;

use cal_core::attendee::{mail_with, mail_with_answer, MailTo};
use cal_core::change::Item;
use cal_core::event_change::{
    self, after_its_series, answer_between, answers_nothing, given_answer, EventChange, EventPart,
};
use cal_core::operation::{is_own_name, OperationKind, PendingMark};
use cal_core::series_cut::LastSlot;
use cal_core::{AttendeeStatus, Error, Event, ItemRef, NewEvent};
use chrono::{DateTime, Utc};
use rusqlite::Connection;

use super::items::laid;
use super::journal::{self, Operation};
use super::runner::{deleted, Adapters, Ready, Run, Sending};
use super::{
    are_shown, key_of_new, landed, moved_series, new_items, replaced, split, taken_back,
    Operations, PendingEdit, PendingWhat, SplitPart, Undone, WaitingChanges, Waits,
};
use crate::cache::{
    calendar_row, created_event, drop_event, drop_occurrences, event_key, event_row, events_at,
    has_occurrences_apart, names_the_same, native_id, occurrences_apart, put_event, series_of,
    CacheStore, SyncScope,
};
use crate::calendar_facts::forget_colour;
use crate::db::{DbError, DbResult};
use crate::event_links::EventLinks;
use crate::event_versions;
use crate::event_write;
use crate::meetings;
use crate::registry::LOCAL_ID;
use crate::reminders::occurrence_at;
use crate::rsvp;

/// The new event `event` as it goes out, under the key its provider finds it by later, with
/// those of `occurrences`, which differ from it, that it reaches. `tells`: its guests are
/// told.
fn to_create(event: &Event, occurrences: &[Event], tells: bool) -> NewEvent {
    let with_it = still_in(event, occurrences).cloned().collect();
    NewEvent {
        send_invitations: tells,
        key: key_of_new(&event.id),
        resumes: None,
        ..event_write::event_at_target(event, with_it, false)
    }
}

/// Those of `occurrences` that `series` does not end before.
pub(crate) fn still_in<'a>(
    series: &'a Event,
    occurrences: &'a [Event],
) -> impl Iterator<Item = &'a Event> {
    let is_in = |row: &&Event| !ends_before(series, &row.id);
    occurrences.iter().filter(is_in)
}

/// Whether the `cut` of a series leaves out the slot of its occurrence `id`.
fn ends_before(cut: &Event, id: &str) -> bool {
    let slot = || Some(cal_core::split_override_id(id).ok()??.1);
    let last = LastSlot::of(cut);
    last.zip(slot())
        .is_some_and(|(last, slot)| last.is_before(slot))
}

/// The changes among `ops` that are still to arrive.
fn to_arrive(ops: &[Operation<EventChange>]) -> impl DoubleEndedIterator<Item = &EventChange> {
    let open = |op: &&Operation<EventChange>| op.state.is_open() && !op.is_dropped_unsure();
    ops.iter().filter(open).filter_map(|op| op.change.as_ref())
}

/// Whether the series with the changes `ops` ends before its occurrence `id` once they
/// arrived.
fn is_cut_off(ops: &[Operation<EventChange>], id: &str) -> bool {
    let mut open = to_arrive(ops).rev();
    let last = open.find(|change| change.fields.contains(&EventPart::Repeat));
    let cut = last.and_then(event_change::cut_of);
    cut.is_some_and(|cut| ends_before(cut, id))
}

/// Whether a new event that waits takes the place of an occurrence of the series `key`,
/// which is deleted then.
fn is_to_lose_one(c: &Connection, place: (&str, &str), key: &str) -> DbResult<bool> {
    Ok(!replaced::creations_for_parts_of::<Event>(c, place, key)?.is_empty())
}

impl WaitingChanges<Event> {
    /// Whether the event `id` is not shown any more, though its provider still has it.
    pub(crate) fn is_left_out(&self, id: &str) -> bool {
        // What a series gives way to has its occurrences too.
        let key = event_key(id);
        let of_one = series_of(&key).is_some_and(|series| self.gives_way(series));
        of_one || self.gives_way(id) || self.is_cut_off(id) || self.is_half_made(id)
    }

    /// Whether the event `id` is an occurrence whose series ends before it, once a change
    /// of that which waits arrived.
    fn is_cut_off(&self, id: &str) -> bool {
        let ops = series_of(id).and_then(|series| self.changes.get(series));
        ops.is_some_and(|ops| are_shown(ops) && is_cut_off(ops, id))
    }

    /// Whether the event `id` is, or belongs to, a new series that its provider has not
    /// whole yet: that is shown as it is to be.
    fn is_half_made(&self, id: &str) -> bool {
        let key = event_key(id);
        let series = series_of(&key).unwrap_or(&key);
        let is_it = |op: &Operation<EventChange>| {
            // Turned away, it is shown as its provider has it.
            let made = op.part_there().filter(|_| op.state.is_open());
            made.is_some_and(|made| new_items::stands_as(series, made))
        };
        let mut shown = self.changes.values().filter(|ops| are_shown(ops));
        shown.any(|ops| ops.iter().any(is_it))
    }

    /// The slots of the series `key` whose occurrences new events that wait take the
    /// place of.
    pub(crate) fn slots_given_up(&self, key: &str) -> Vec<DateTime<Utc>> {
        let of_series = |item: &&str| series_of(item) == Some(key);
        let slot = |item: &str| Some(cal_core::split_override_id(item).ok()??.1);
        let items = self.replaced.iter().map(|one| one.item.as_str());
        items.filter(of_series).filter_map(slot).collect()
    }
}

impl Waits for Event {
    const ONLY_BY_KEY: bool = true;

    /// An occurrence of a series of days may be spelled in another way than when it was
    /// changed: its slot names a day, as an instant every writer chooses for itself.
    fn key(c: &Connection, (account, list): (&str, &str), id: &str) -> DbResult<String> {
        let key = event_key(id);
        let Some(series) = series_of(&key) else {
            return Ok(key);
        };
        let parts = journal::of_occurrences::<EventChange>(c, account, list, series)?;
        if parts.iter().any(|op| op.item == key) {
            return Ok(key);
        }
        let of_days = |op: &&Operation<EventChange>| {
            op.change
                .as_ref()
                .is_some_and(|change| change.base.is_named(&op.item))
        };
        let same = |op: &&Operation<EventChange>| names_the_same(&op.item, &key, true);
        let known = parts.iter().filter(of_days).find(same);
        Ok(known.map_or(key, |op| op.item.clone()))
    }

    fn is_named(&self, key: &str) -> bool {
        self.all_day && series_of(&self.id).is_some() && names_the_same(key, &self.id, true)
    }

    fn row(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<Option<Self>> {
        let now = |series: Self| {
            let ops: Vec<Operation<EventChange>> =
                journal::of_item(c, account, list, &event_key(&series.id))?;
            let open: Vec<_> = ops.iter().filter(|op| op.state.is_open()).collect();
            Ok(laid(&series, &open))
        };
        if !is_own_name(id) {
            return event_row(c, account, list, id, now);
        }
        let Ok(Some((name, slot))) = cal_core::split_override_id(id) else {
            return new_items::not_yet_there(c, account, list, id);
        };
        let series = new_items::not_yet_there(c, account, list, name)?;
        let Some(series) = series.map(now).transpose()? else {
            return Ok(None);
        };
        let ops = journal::of_item(c, account, list, name)?;
        let mut with_it = Self::created_with(&ops, &series).into_iter();
        let own = with_it.find(|row| names_the_same(&row.id, id, series.all_day));
        Ok(own.or_else(|| occurrence_at(&series, slot)))
    }

    /// An occurrence that is to become an event of its own is not told apart from the one it
    /// was then: what is saved of its series meanwhile is meant for that.
    fn original_now(
        c: &Connection,
        (account, list): (&str, &str),
        id: &str,
    ) -> DbResult<Option<Self>> {
        if series_of(id).is_some() {
            return Ok(None);
        }
        match account {
            LOCAL_ID => {
                adapter_local::event_by_id(c, id).map_err(|err| DbError::Invariant(err.to_string()))
            }
            _ => event_row(c, account, list, id, Ok),
        }
    }

    /// Those at its time: at another it is another event.
    fn rows_like(
        c: &Connection,
        (account, list): (&str, &str),
        item: &Self,
    ) -> DbResult<Vec<Self>> {
        events_at(c, account, list, item.start)
    }

    fn created(c: &Connection, account: &str, list: &str, created: &str) -> DbResult<Option<Self>> {
        created_event(c, account, list, created)
    }

    async fn by_key(
        adapters: &Adapters,
        op: &Operation<EventChange>,
    ) -> cal_core::Result<Option<String>> {
        let Some(change) = &op.change else {
            return Ok(None);
        };
        let mut new = to_create(&change.base, &op.occurrences, op.tells);
        new.key = op.key.clone().or(new.key);
        adapters.events()?.created_event_id(&op.list, &new).await
    }

    fn is_made_in_steps(op: &Operation<EventChange>) -> bool {
        let base = op.change.as_ref().map(|change| &change.base);
        let new = base.map(|event| to_create(event, &op.occurrences, op.tells));
        new.is_some_and(|new| new.settles_in_steps())
    }

    /// The occurrences that differ from it. They wait as the series does.
    fn created_with(ops: &[Operation<EventChange>], item: &Self) -> Vec<Self> {
        let Some(new) = new_items::creation(ops) else {
            return Vec::new();
        };
        let with_it = still_in(item, &new.occurrences).map(|row| Event {
            pending: item.pending,
            ..row.clone()
        });
        with_it.collect()
    }

    /// A changed occurrence that became an event of its own answers as that. Its row stays
    /// where its provider still has it.
    fn put_row(&self, c: &Connection, account: &str, list: &str, id: &str) -> DbResult<()> {
        // First the new row: a calendar without any takes none.
        put_event(c, account, list, self)?;
        let is_gone = self.original_left_in.is_none();
        if is_gone && !names_the_same(id, &self.id, self.all_day) {
            drop_event(c, account, list, id)?;
        }
        Ok(())
    }

    fn drop_row(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<()> {
        drop_event(c, account, list, id)
    }

    /// The deleted occurrences that stand again ([`Event::deletions_left`]). Whoever was told
    /// of the save is told of them, once you agree. And the occurrence the provider made an
    /// event of its own of ([`Event::original_left_in`]): guests it invited to that hear that
    /// the other is off, for which your word on the save is enough.
    fn left_undone(&self, saved: Option<&Operation<EventChange>>) -> Vec<Undone<Self>> {
        let there = |slot: &DateTime<Utc>| occurrence_at(&self.as_read(), *slot);
        let left = self
            .deletions_left
            .iter()
            .filter_map(there)
            .map(|item| Undone {
                item,
                tells: self.send_invitations,
                is_agreed: false,
            });
        let original = saved.filter(|_| self.original_left_in.is_some());
        let original = original.and_then(|saved| {
            let item = saved.change.as_ref()?.base.as_read();
            let tells = saved.tells && !item.invites_by_file;
            Some(Undone {
                item,
                tells,
                is_agreed: tells,
            })
        });
        left.chain(original).collect()
    }

    fn can_wait(
        c: &Connection,
        (account, list): (&str, &str),
        row: &Self,
        edit: Option<(&Self, &[EventPart])>,
    ) -> DbResult<bool> {
        let key = event_key(&row.id);
        let ops_of = |item: &str| journal::of_item::<EventChange>(c, account, list, item);
        let ops = ops_of(&key)?;
        let goes_beside = |edit| to_arrive(&ops).all(|open| Self::goes_beside(open, edit));
        if !edit.is_none_or(goes_beside) {
            return Ok(false);
        }
        // Its occurrences are its provider's, once it stands.
        if is_own_name(&row.id) {
            let is_whole = series_of(&row.id).is_none();
            let still_may = |event: &Self| to_create(event, &[], false).can_wait_to_be_made();
            let apart = new_items::creation(&ops).is_some_and(|op| !op.occurrences.is_empty());
            let may = event_change::can_wait(row, edit, apart);
            return Ok(is_whole && may && edit.is_none_or(|(edit, _)| still_may(edit)));
        }
        let is_deletion = |op: &Operation<_>| op.state.is_open() && op.is_deletion();
        let is_over = match series_of(&key) {
            // It goes with what is cut off.
            Some(series) => is_cut_off(&ops_of(series)?, &key),
            // A cut takes back no deletion: what is left of the series would stay.
            None => edit.is_some_and(event_change::cuts) && ops.iter().any(is_deletion),
        };
        if is_over {
            return Ok(false);
        }
        let is_to_have = |parts: Vec<Operation<EventChange>>| {
            let mut parts = parts.iter();
            parts.any(|part| part.state.is_open())
        };
        let apart = has_occurrences_apart(c, account, list, &row.id)?
            || is_to_have(Self::of_parts(c, account, list, &key)?)
            || is_to_lose_one(c, (account, list), &key)?;
        Ok(event_change::can_wait(row, edit, apart))
    }

    fn goes_beside(open: &EventChange, edit: (&Self, &[EventPart])) -> bool {
        event_change::waits_with(open, edit)
    }

    fn is_off(
        tx: &Connection,
        op: &mut Operation<EventChange>,
        word: bool,
        now: i64,
    ) -> DbResult<bool> {
        split::cut_is_off(tx, op, word, now)
    }

    fn asks_first(
        tx: &Connection,
        op: &mut Operation<EventChange>,
        row: &Self,
        now: i64,
    ) -> DbResult<bool> {
        split::asks_about_dates(tx, op, row, now)
    }

    fn waits_anew(operations: &Operations, op: &Operation<EventChange>) {
        if op.split == Some(SplitPart::Waits) {
            operations.new_part_is_tied(op);
        }
    }

    fn other_part_goes(tx: &Connection, op: &mut Operation<EventChange>, now: i64) -> DbResult<()> {
        if !op.kind.is_new() {
            return split::new_part_goes(tx, op, now);
        }
        let place = (op.account.as_str(), op.list.as_str());
        let part = match (op.part_there(), &op.change) {
            (Some(id), Some(change)) => {
                // Its calendar may not have been read since.
                let unread = || Event {
                    id: id.to_owned(),
                    calendar_id: op.list.clone(),
                    ..change.base.clone()
                };
                Some(Self::original_now(tx, place, id)?.unwrap_or_else(unread))
            }
            _ => None,
        };
        meetings::stays(tx, (&op.list, &op.item))?;
        new_items::drop_new(tx, op)?;
        let Some(part) = part else {
            return Ok(());
        };
        // You were told that its guests hear of that.
        replaced::deleted_again(tx, place, op.made_for.clone(), part, op.tells, now)
    }

    fn is_made_anew(
        operations: &Operations,
        tx: &Connection,
        op: &mut Operation<EventChange>,
        now: i64,
    ) -> DbResult<bool> {
        split::made_anew(operations, tx, op, now)
    }

    async fn catches_up(operations: &Operations, op: &Operation<EventChange>, run: &Run) -> bool {
        moved_series::catches_up(operations, op, run).await
    }

    async fn reread(
        cache: &CacheStore,
        adapters: &Adapters,
        op: &Operation<EventChange>,
    ) -> cal_core::Result<DbResult<Option<bool>>> {
        let ext = adapters.events()?;
        // One this build cannot read waits for you.
        let Some(change) = &op.change else {
            return Ok(Ok(Some(false)));
        };
        // One that is still to be created has no row, but for one that stands already.
        let stands = op.stands_as.as_deref();
        if op.kind.is_new() && stands.is_none() {
            return Ok(Ok(Some(false)));
        }
        // What is saved over a new event that was gone before Aperio read it goes by the id
        // it was created under: no row gave it one.
        let base = Some(change.base.id.as_str()).filter(|id| !is_own_name(id));
        let id = stands.or(base).unwrap_or(&op.item);
        let (account, calendar) = (op.account.as_str(), op.list.as_str());
        let generation = cache.refresh_generation(account, SyncScope::Events, calendar);
        // An occurrence is read with its series.
        let whole = Event {
            id: cal_core::series_master_id(id).to_owned(),
            ..change.base.clone()
        };
        let rows = match ext.get_series_rows(&whole).await {
            Ok(rows) => rows,
            Err(Error::NotFound(_)) => Vec::new(),
            Err(err) => return Err(err),
        };
        Ok(cache.keep_event_if_current(account, calendar, &whole.id, &rows, generation))
    }

    async fn send(
        cache: &CacheStore,
        adapters: &Adapters,
        account: &str,
        sending: Sending<Self>,
    ) -> cal_core::Result<Option<Self>> {
        let ext = adapters.events()?;
        let Sending {
            kind,
            item: mut event,
            over,
            tells,
            resumes,
            key,
            occurrences,
            ..
        } = sending;
        if kind.is_deletion() {
            let has_row = event.etag.is_some();
            let mut item = ItemRef::new(&event.calendar_id, &event.id);
            if series_of(&event.id).is_none() {
                item = item.seen_as(event.etag);
            }
            return deleted(
                kind,
                event_versions::remove(ext, &item, has_row, tells).await,
            );
        }
        if kind.is_new() {
            let calendar = event.calendar_id.clone();
            let mut new = to_create(&event, &occurrences, tells);
            new.key = key.or(new.key);
            new.resumes = resumes;
            return ext.create_event(&calendar, new).await.map(Some);
        }
        if kind == OperationKind::AnswerEvent {
            let given = over.as_ref().and_then(|row| answer_between(row, &event));
            let status = given.ok_or_else(|| Error::Internal("no answer to send".into()))?;
            let item = ItemRef::new(&event.calendar_id, &event.id);
            rsvp::respond(ext, &item, status).await?;
            // The provider names no version of what it has now.
            return Ok(Some(event));
        }
        event.send_invitations = tells;
        // Held over the request, as for a save by hand.
        let calendar = event.calendar_id.clone();
        let _write = event_write::guard_update(cache, account, &calendar, &mut event);
        event_write::tell_what_changed(&mut event, over.as_ref(), true);
        let saved = event_versions::update(ext, event).await?;
        cache.note_own_save(account, over.clone(), over.as_ref(), &saved);
        Ok(Some(saved))
    }

    /// A guest may be invited to a changed occurrence alone: with its series that is
    /// cancelled too. With a new series only a calendar that always mails tells them.
    fn mailed(
        c: &Connection,
        op: &Operation<EventChange>,
        row: &Self,
        edit: Option<&Self>,
        tells: bool,
    ) -> DbResult<Option<MailTo>> {
        let (account, list) = (op.account.as_str(), op.list.as_str());
        let calendar = calendar_row(c, account, list)?;
        if op.kind == OperationKind::AnswerEvent {
            return Ok(mail_with_answer(calendar.as_ref(), row));
        }
        let mail = |row, edit| mail_with(calendar.as_ref(), row, edit, tells);
        let own = mail(row, edit);
        if op.kind.is_new() {
            let mut with_it = still_in(row, &op.occurrences);
            let mail = |row| mail_with(calendar.as_ref(), row, Some(row), false);
            return match own.or_else(|| with_it.find_map(mail)) {
                Some(mail) => Ok(Some(mail)),
                None => split::cut_mails(c, &op.id),
            };
        }
        if own.is_some() || edit.is_some() || row.recurrence.is_none() {
            return Ok(own);
        }
        let apart = occurrences_apart(c, account, list, &row.id)?;
        let mut apart = apart.iter().filter(|row| !row.cancelled);
        Ok(apart.find_map(|row| mail(row, None)))
    }

    /// What you declined may leave the calendar: gone, or without you among the invited,
    /// once a request of it went out, your answer arrived. And one to an occurrence goes
    /// over what you answered to its series meanwhile.
    fn prepared(
        _operations: &Operations,
        tx: &Connection,
        mut op: Operation<EventChange>,
        row: Option<&Self>,
        now: i64,
    ) -> DbResult<ControlFlow<Ready<Self>, Operation<EventChange>>> {
        let change = op.change.as_ref();
        let given = change.and_then(given_answer);
        let without_you = |row: &Self| change.is_some_and(|change| answers_nothing(change, row));
        let is_left = row.is_none_or(without_you);
        if is_left && op.unsure && given == Some(AttendeeStatus::Declined) {
            op.unsure = false;
            landed(tx, op, row, now)?;
            return Ok(ControlFlow::Break(Ready::Settled));
        }
        if let (Some(change), Some(row), Some(series)) = (change, row, series_of(&op.item)) {
            let series = event_row(tx, &op.account, &op.list, series, Ok)?;
            let after = series.and_then(|series| after_its_series(change, row, &series));
            if let Some(after) = after {
                op.set_change(after);
            }
        }
        Ok(match row.is_some() && taken_back(tx, &op)? {
            true => ControlFlow::Break(Ready::Settled),
            false => ControlFlow::Continue(op),
        })
    }

    /// Nobody is answered who does not ask you any more. And a series that has changed or
    /// deleted occurrences by now is not moved: nobody asked you what becomes of those.
    fn speaks_against(
        c: &Connection,
        op: &Operation<EventChange>,
        row: &Self,
    ) -> DbResult<Option<Error>> {
        let Some((change, target)) = op.change.as_ref().and_then(|change| {
            let target = change.target.as_ref()?;
            Some((change, target))
        }) else {
            return Ok(None);
        };
        if answers_nothing(change, row) {
            return Ok(Some(Error::NotFound("you are not invited any more".into())));
        }
        let mut left = change.fields.clone();
        left.retain(|part| !Event::alike(*part, row, target));
        let place = (op.account.as_str(), op.list.as_str());
        let apart = has_occurrences_apart(c, place.0, place.1, &row.id)?
            || is_to_lose_one(c, place, &event_key(&row.id))?;
        let moves = event_change::moves_kept_occurrences(row, (target, &left), apart);
        let why = "the series has changed or deleted occurrences by now";
        Ok(moves.then(|| Error::Conflict(why.into())))
    }

    fn is_over(
        operations: &Operations,
        kind: OperationKind,
        (account, list): (&str, &str),
        id: &str,
        row: Option<&Self>,
    ) {
        if kind == OperationKind::AnswerEvent {
            // It has another version now, and one you declined may be gone.
            let _ = operations
                .cache
                .invalidate(account, SyncScope::Events, list);
            return;
        }
        let links = EventLinks::new(&operations.db, &operations.event_log);
        let Some(saved) = row else {
            links.forget(list, id);
            if kind == OperationKind::DeleteEvent {
                // One that was moved still had it, as it might have been shown again.
                forget_colour(&operations.db.shared(), id);
                operations.meeting_follows(list, id);
            }
            return;
        };
        links.saved(list, id, None, saved);
        operations.meeting_moves_too(saved);
    }

    fn of_parts(
        c: &Connection,
        account: &str,
        list: &str,
        item: &str,
    ) -> DbResult<Vec<Operation<EventChange>>> {
        match series_of(item) {
            Some(_) => Ok(Vec::new()),
            None => journal::of_occurrences(c, account, list, item),
        }
    }

    fn is_one_of_more(&self) -> bool {
        self.recurrence.is_some() || series_of(&self.id).is_some()
    }

    fn takes_along(landed: &EventChange, part: &str) -> bool {
        let cut = event_change::cut_of(landed);
        landed.target.is_none() || cut.is_some_and(|cut| ends_before(cut, part))
    }

    /// Its provider has no rows of what a cut took off either.
    fn passed(tx: &Connection, op: &Operation<EventChange>) -> DbResult<()> {
        split::guests_hear(tx, op)?;
        let Some(cut) = op.change.as_ref().and_then(event_change::cut_of) else {
            return Ok(());
        };
        let is_behind = |row: &Self| ends_before(cut, &row.id);
        drop_occurrences(tx, &op.account, &op.list, &op.item, is_behind)?;
        split::was_cut(tx, op)
    }

    fn is_saved(tx: &Connection, at: (&str, &str, &str), row: &Self, tells: bool) -> DbResult<()> {
        split::is_saved(tx, at, row, tells)
    }

    fn is_gone(tx: &Connection, at: (&str, &str, &str), now: i64) -> DbResult<()> {
        split::is_gone(tx, at, now).map(drop)
    }

    /// That a series is cut is a word for its provider, and none of the event.
    fn marked(self, pending: Option<PendingMark>) -> Self {
        Self {
            pending,
            truncate_tail_overrides: false,
            ..self
        }
    }

    fn that_was(self, name: &str) -> Self {
        Self {
            was: Some(name.to_owned()),
            ..self
        }
    }

    /// Its own, and for a changed occurrence its series' with the slot beside it.
    fn name_among(&self, names: &HashMap<String, String>) -> Option<String> {
        let series = cal_core::series_master_id(&self.id);
        let name = names.get(native_id(series))?;
        Some(format!("{name}{}", &self.id[series.len()..]))
    }

    fn what(edit: PendingEdit<Self, EventPart>) -> PendingWhat {
        PendingWhat::Event(Box::new(edit))
    }

    /// As a save by hand goes out ([`crate::event_versions`]).
    fn unversioned(self) -> Option<Self> {
        Some(Self { etag: None, ..self })
    }
}

impl Operations {
    /// Whether an answer of yours to the event `id` waits, or nobody knows whether it
    /// arrived. An occurrence without a row of its own says what its series says, so it
    /// waits with the answer to that.
    pub(crate) fn has_open_answer(&self, account: &str, calendar: &str, id: &str) -> bool {
        let open = self.db.with_read_conn(|c| -> DbResult<bool> {
            let is_open = |item: &str| -> DbResult<bool> {
                let ops = journal::of_item::<EventChange>(c, account, calendar, item)?;
                let mut answers = ops
                    .iter()
                    .filter(|op| op.kind == OperationKind::AnswerEvent);
                Ok(answers.any(|op| op.state.is_open()))
            };
            let item = Event::key(c, (account, calendar), id)?;
            let Some(series) = series_of(&item) else {
                return is_open(&item);
            };
            let mut apart = occurrences_apart(c, account, calendar, series)?.into_iter();
            let is_apart = apart.any(|row| names_the_same(&row.id, &item, row.all_day));
            Ok(is_open(&item)? || (!is_apart && is_open(series)?))
        });
        open.unwrap_or_else(|err| {
            tracing::warn!(account, %err, "the changes that wait could not be read");
            false
        })
    }
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
