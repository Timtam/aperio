//! The list of the pending changes (`DESIGN-write-operations.md` §9.4.7): what
//! it shows of each, and what you can do with it. What ended or needs you while
//! no list was open is told once ([`Operations::news`]).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use cal_core::account_gate::GateEntry;
use cal_core::attendee::MailTo;
use cal_core::booked_meeting::{BookedMeeting, MeetingField};
use cal_core::contact_diff::ContactField;
use cal_core::event_change::EventPart;
use cal_core::operation::{
    is_own_name, kept_error, Change, Hold, MailConsent, OperationKind, OperationState, Subject,
};
use cal_core::task_diff::TaskField;
use cal_core::{Contact, Error, ErrorClass, Event, Task, WriteError, WriteRefusal};
use chrono::{DateTime, Utc};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::journal::{self, AnyOperation, Kept, Lane, Operation};
use super::new_items::{drop_new, moves_below};
use super::runner::is_put_off;
use super::split::{self, SplitPart};
use super::{
    go_beside, go_on_without, key_of, replaced, scope_of, whatever, Note, Operations, Run, Waits,
};
use crate::account_gate::now_ms;
use crate::db::DbResult;
use crate::meetings;

/// The pending changes of this device.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingChanges {
    /// The accounts with a change that may still arrive, and those you stopped.
    pub accounts: Vec<PendingAccount>,
    /// The changes, the oldest first: those that wait, those that need you, and
    /// the last ones that are over.
    pub changes: Vec<PendingChange>,
}

/// An account in the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingAccount {
    pub account_id: String,
    /// You stopped it: nothing is sent until you let it go on.
    pub paused: bool,
    /// Why nothing reaches it just now.
    pub hold: Option<Hold>,
    /// When Aperio tries again by itself, in milliseconds since the Unix epoch;
    /// `None` where nothing holds it, or you stopped it.
    #[cfg_attr(feature = "ts-export", ts(type = "number | null"))]
    pub next_at_ms: Option<i64>,
}

/// A change in the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingChange {
    pub id: String,
    pub account_id: String,
    /// The account's name once it is gone.
    pub account_name: Option<String>,
    pub list_id: String,
    /// The task, contact or event as the views know it; `None` where the provider has
    /// none any more.
    pub item_id: Option<String>,
    pub kind: OperationKind,
    /// A deletion Aperio makes itself: the event or task was moved, and this is its
    /// original.
    pub of_a_move: bool,
    /// Of something new that takes the place of something else: where that was.
    pub origin: Option<PendingOrigin>,
    /// Of a new series that takes the place of another: what became of that, which it
    /// asks about.
    pub since: Option<SeriesSince>,
    pub state: OperationState,
    pub title: String,
    /// Of one occurrence of a series: when it took place as you changed it, which
    /// tells it from its siblings of the same name.
    pub occurrence: Option<DateTime<Utc>>,
    /// What it changes; `None` where another version of Aperio wrote it in a
    /// form this one does not know. Such a change can only be discarded.
    pub what: Option<PendingWhat>,
    /// What the provider said last.
    pub reason: Option<WriteError>,
    /// A request went out whose answer never came: it may have arrived.
    pub unsure: bool,
    /// It is a new series of which its provider has a part. Dropped, it asks about that.
    pub in_part: bool,
    /// A deletion of something you saved again after its request went out: it is not
    /// sent once more.
    pub taken_back: bool,
    /// It is a question because the account has other settings than when it was
    /// made: what it changes may be something else there.
    pub account_changed: bool,
    /// Who gets mail from the provider once it goes out, as long as you did not agree
    /// to that: you are asked before.
    pub mails: Option<MailTo>,
    /// It asks you only whether that mail may go out.
    pub asks_for_mail: bool,
    /// It waits for another change of the same item.
    pub behind_another: bool,
    /// It creates the new part of a series that is split, or cuts the old one.
    pub of_split: bool,
    /// The series it creates the new part of, as long as nothing else in the list tells of
    /// that.
    pub old_series: Option<OldSeries>,
    /// Why it does not go now: what holds its account, or what its own last try met
    /// that would meet it again.
    pub hold: Option<Hold>,
    /// When Aperio tries again by itself, as [`PendingAccount::next_at_ms`].
    #[cfg_attr(feature = "ts-export", ts(type = "number | null"))]
    pub next_at_ms: Option<i64>,
    #[cfg_attr(feature = "ts-export", ts(type = "number"))]
    pub created_at_ms: i64,
    #[cfg_attr(feature = "ts-export", ts(type = "number"))]
    pub changed_at_ms: i64,
}

impl PendingChange {
    /// Whether it is sent as soon as nothing holds it.
    fn goes_next(&self) -> bool {
        self.state == OperationState::Waiting && !self.behind_another
    }
}

/// Where something was before it was moved, or became an event of its own.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingOrigin {
    /// Its list or calendar.
    pub list_id: String,
    /// It was one occurrence of a series.
    pub of_series: bool,
}

/// The series that a change creates the new part of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OldSeries {
    pub account_id: String,
    /// You stopped that account: the new part waits for it.
    pub paused: bool,
}

/// What became, in its old calendar, of an event that waits to be moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum SeriesSince {
    /// It is not there any more.
    Gone,
    /// The new part of it stands, and it is not cut.
    Uncut,
    /// So it is, and guests know of the new part: they hear of it when that goes.
    UncutTold,
    /// It was called off.
    Cancelled,
    /// It takes place at other times, or repeats otherwise.
    Times,
    /// So many of its dates were changed or deleted in a way that cannot go along.
    Dates(u32),
    /// Nobody knows: that calendar could not be read yet, which holds the change up.
    Unread,
    /// It is a new one, of which a part stands at its provider, and you dropped it.
    InPart,
    /// So it is, and guests may know of it: they hear of it when that part goes.
    InPartTold,
}

impl SeriesSince {
    /// Whether the new part of a series stands beside it.
    pub(super) fn is_uncut(self) -> bool {
        matches!(self, Self::Uncut | Self::UncutTold)
    }

    /// Whether you are asked what stays, and nothing is to be sent any more.
    pub(super) fn asks_what_stays(self) -> bool {
        self.is_uncut() || matches!(self, Self::InPart | Self::InPartTold)
    }
}

/// What a change does, by what it is made to.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "of", rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum PendingWhat {
    Task(Box<PendingEdit<Task, TaskField>>),
    Contact(Box<PendingEdit<Contact, ContactField>>),
    Event(Box<PendingEdit<Event, EventPart>>),
    Meeting(Box<PendingEdit<BookedMeeting, MeetingField>>),
}

/// What a change does to its item.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingEdit<T, F> {
    pub before: T,
    /// `None` for a deletion.
    pub after: Option<T>,
    /// What you changed, and for a change you decide about what else becomes as `after`
    /// has it once you insist; empty for a deletion.
    pub fields: Vec<F>,
    /// The provider's copy as it is now, for a change you decide about; `None`
    /// for any other, and where the item is gone.
    pub theirs: Option<T>,
    /// What somebody else changed there since.
    pub their_fields: Vec<F>,
    /// Whether you can decide for yours.
    pub can_keep_mine: bool,
}

/// A change that is over, or needs you, to be told once.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingNews {
    pub id: String,
    /// What it changes. For one that is still to be created the id its save gave back.
    pub item: String,
    pub account_id: String,
    /// The account's name once it is gone.
    pub account_name: Option<String>,
    pub kind: OperationKind,
    /// As [`PendingChange::of_a_move`].
    pub of_a_move: bool,
    /// As [`PendingChange::origin`].
    pub origin: Option<PendingOrigin>,
    /// As [`PendingChange::of_split`].
    pub of_split: bool,
    /// The cut of a series was turned away, and its new part is not deleted for that: it
    /// cannot be, or stands alone.
    pub new_part_stays: bool,
    pub state: OperationState,
    pub title: String,
    /// As [`PendingChange::occurrence`].
    pub occurrence: Option<DateTime<Utc>>,
    /// Why it is not saved, or not all of it.
    pub reason: Option<WriteError>,
    /// The deleted occurrences of the series its provider brought back as it was
    /// saved, and that could not be deleted again.
    pub back: Vec<DateTime<Utc>>,
}

impl Operations {
    /// What the list shows now.
    pub fn list(&self) -> DbResult<PendingChanges> {
        let now = now_ms();
        let (accounts, mut changes) = self.db.with_read_conn(|c| -> DbResult<_> {
            let tx = c.unchecked_transaction()?;
            let ops = replaced::without_moved_turns(&tx, journal::every(&tx)?)?;
            let listed = |op: &AnyOperation| {
                let before: Option<AnyOperation> = match &op.after {
                    Some(before) => journal::get(&tx, before)?,
                    None => None,
                };
                let mut op = op.clone();
                let mut behind = before.is_some() || is_put_off(&ops, &op);
                if let Some(before) = before.filter(AnyOperation::is_dropped_unsure) {
                    // The list says nothing of a check-off you discarded, but what holds
                    // that holds this one.
                    behind = false;
                    op.pause = op.pause.or(before.pause);
                    op.last_error = op.last_error.or(before.last_error);
                }
                whatever!(op, op => self.listed(&tx, *op, behind, now))
            };
            // The new part says all of a split until it stands.
            let is_told = |op: &&AnyOperation| op.split != Some(SplitPart::Waits);
            let changes: DbResult<Vec<_>> = ops.iter().filter(is_told).map(listed).collect();
            Ok((accounts(&tx, now)?, changes?))
        })?;
        for (account, subjects) in &accounts {
            for subject in subjects {
                let account = self.with_gates(account, [subject], now);
                let held = |change: &&mut PendingChange| {
                    change.account_id == account.account_id
                        && change.kind.subject() == *subject
                        && change.goes_next()
                };
                for change in changes.iter_mut().filter(held) {
                    if account.paused || account.hold.is_some() {
                        // Its own account holds it up now, whatever became of the old one.
                        change.since = change.since.filter(|it| *it != SeriesSince::Unread);
                    }
                    change.hold = account.hold.or(change.hold);
                    let old = change.old_series.as_ref().is_some_and(|old| old.paused);
                    let is_stopped = old && change.since == Some(SeriesSince::Unread);
                    change.next_at_ms = match account.paused || is_stopped {
                        true => None,
                        false => change.next_at_ms.max(account.next_at_ms),
                    };
                }
            }
        }
        let gated = accounts.iter();
        let gated = gated.map(|(account, subjects)| self.with_gates(account, subjects, now));
        let accounts: Vec<_> = gated.collect();
        // It may be something else than the surfaces were told last, and over
        // before the next look finds that: that one tells them in any case.
        let mut told = self.told.lock().expect("told accounts poison");
        if told.as_ref() != Some(&accounts) {
            *told = None;
        }
        drop(told);
        Ok(PendingChanges { accounts, changes })
    }

    /// The accounts of the list; `None` where they cannot be read.
    pub(super) fn holds(&self) -> Option<Vec<PendingAccount>> {
        let now = now_ms();
        let accounts = match self.db.with_read_conn(|c| accounts(c, now)) {
            Ok(accounts) => accounts,
            Err(err) => {
                tracing::warn!(%err, "what holds the changes that wait is unknown");
                return None;
            }
        };
        let gated = accounts.iter();
        let gated = gated.map(|(account, subjects)| self.with_gates(account, subjects, now));
        Some(gated.collect())
    }

    /// `account` with how long its provider asked the calls for `subjects` to leave it
    /// alone: until the first of them goes on, and nothing where one goes now. That
    /// takes a reader itself, so it is asked outside of any other's.
    fn with_gates<'a>(
        &self,
        account: &PendingAccount,
        subjects: impl IntoIterator<Item = &'a Subject>,
        now: i64,
    ) -> PendingAccount {
        let mut account = account.clone();
        let told =
            |subject: &Subject| ends(self.told_to_wait(&account.account_id, *subject, now), now);
        let told: Option<Vec<i64>> = subjects.into_iter().map(told).collect();
        if let Some(until) = told.and_then(|told| told.into_iter().min()) {
            account.hold = Some(Hold::Busy);
            account.next_at_ms = account.next_at_ms.max(Some(until));
        }
        if account.paused {
            account.next_at_ms = None;
        }
        account
    }

    /// Send a change now, whatever holds it (E10), and those of the same item
    /// that have to arrive before it. One that was turned away is tried anew. The
    /// change as it stands then, which counts as told; `None` where it is not
    /// there any more.
    pub async fn retry(self: &Arc<Self>, id: &str) -> DbResult<Option<PendingChange>> {
        // Whoever sends it: a run that goes on already may.
        let _asked = Note::take(&self.asked, vec![id.to_owned()]);
        self.wait_anew(id).await?;
        // Something may have to go out ahead of it, which stands for both.
        let first = self.db.with_read_conn(|c| split::creates_first(c, id))?;
        let _first = (first.as_ref()).map(|id| Note::take(&self.asked, vec![id.clone()]));
        let id = first.as_deref().unwrap_or(id);
        self.run(Run::Operation(id.to_owned())).await;
        // Of a split series both parts go, also where you stopped the account of the old one.
        if let Some(cut) = self.db.with_read_conn(|c| split::goes_next(c, id))? {
            let _cut = Note::take(&self.asked, vec![cut.clone()]);
            self.run(Run::Operation(cut)).await;
        }
        // It may wait for another try now, which the runner knows nothing of.
        self.look_again();
        self.db.with_immediate_tx(|tx| -> DbResult<()> {
            match journal::untold(tx)?.iter().any(|op| op.id == id) {
                true => journal::told(tx, id),
                false => Ok(()),
            }
        })?;
        let changes = self.list()?.changes;
        Ok(changes.into_iter().find(|change| change.id == id))
    }

    /// Let the change `id` wait again where it was turned away.
    async fn wait_anew(self: &Arc<Self>, id: &str) -> DbResult<()> {
        let op: Option<AnyOperation> = self.db.with_read_conn(|c| journal::get(c, id))?;
        match op {
            Some(op) => whatever!(op, op => self.item_waits_anew(*op).await),
            None => Ok(()),
        }
    }

    /// [`Self::wait_anew`] for the change `op`. Another one it cannot wait beside goes out
    /// first, as before a save by hand; where that cannot, this one stays turned away.
    async fn item_waits_anew<T: Waits>(self: &Arc<Self>, op: Operation<Change<T>>) -> DbResult<()> {
        type Found<T> = DbResult<Option<Operation<Change<T>>>>;
        let refused =
            |op: &Operation<Change<T>>| op.state == OperationState::Refused && op.change.is_some();
        if !refused(&op) {
            return Ok(());
        }
        let mut sent = None;
        while let Some(place) = self.db.with_read_conn(|c| is_in_the_way(c, &op))? {
            if sent.as_ref() == Some(&place) {
                break;
            }
            let (account, list, item) = (place.0.as_str(), place.1.as_str(), place.2.as_str());
            // What a new one takes the place of is deleted once that stands, so that comes last.
            let made = self.create_parts_first::<T>(account, list, item).await;
            let went = self.send_first::<T>(account, list, item, false).await;
            if let Err(err) = made.and(went) {
                tracing::debug!(account, %err, "a change tried anew has to wait for another");
                break;
            }
            sent = Some(place);
        }
        // A later change of the item that is on its way can no longer go after it.
        // Once that arrived, this one may be over.
        let mut turn = self.turn_of(T::SUBJECT, &op.account, &op.item).await;
        let ops =
            |c: &Connection| journal::of_item::<Change<T>>(c, &op.account, &op.list, &op.item);
        let sent = |op: &Operation<Change<T>>| op.state == OperationState::Sending;
        if self.db.with_read_conn(ops)?.iter().any(sent) {
            // A save by hand is on its way before its turn has come. It waits for
            // that behind this one, so this one steps back.
            drop(turn);
            turn = self.turn_of(T::SUBJECT, &op.account, &op.item).await;
        }
        let find = |c: &Connection| -> Found<T> { Ok(journal::get(c, &op.id)?.filter(refused)) };
        let anew = self.db.with_immediate_tx(|tx| match find(tx)? {
            Some(mut op) if is_in_the_way(tx, &op)?.is_some() => {
                let (class, why) = (ErrorClass::Conflict, WriteRefusal::EarlierChangeWaits);
                op.last_error = Some(kept_error(&Error::refused(class, why, "it stays")));
                journal::put(tx, &op)?;
                Ok(Some(op))
            }
            Some(op) => self.start_again(tx, op, now_ms()).map(Some),
            None => Ok(None),
        })?;
        drop(turn);
        if let Some(op) = anew {
            T::waits_anew(self, &op);
            self.changed(T::SUBJECT, &op.account, &op.list);
            self.changed_there(T::SUBJECT, self.places_it_takes(&op.id));
        }
        Ok(())
    }

    /// Stop sending the changes of an account, or go on.
    pub fn pause(&self, account: &str, paused: bool) -> DbResult<()> {
        self.db.with_immediate_tx(|tx| {
            let mut lane = journal::lane(tx, account)?;
            lane.paused = paused;
            journal::put_lane(tx, account, &lane)?;
            match paused {
                true => Ok(()),
                false => split::goes_on(tx, account),
            }
        })?;
        self.list_changed();
        self.look_again();
        Ok(())
    }

    /// Drop a change. `false` where it is not there any more, is on its way, or
    /// arrived meanwhile.
    pub fn discard(&self, id: &str) -> DbResult<bool> {
        self.drop_change(id, OperationState::can_discard)
    }

    /// Decide about a change somebody else's stands against, or that mails its guests:
    /// yours is sent over what the provider has now, or discarded. `false` where it is
    /// no question any more, or yours cannot be kept.
    pub fn decide(&self, id: &str, keep_mine: bool) -> DbResult<bool> {
        let is_asked = |state| state == OperationState::Question;
        if !keep_mine {
            return match self.other_part_goes(id)? {
                true => Ok(true),
                false => self.drop_change(id, is_asked),
            };
        }
        if self.asks_what_stays(id)? {
            return self.drop_change(id, is_asked);
        }
        let now = now_ms();
        let kept = self.db.with_immediate_tx(|tx| -> DbResult<_> {
            let op: Option<AnyOperation> = journal::get(tx, id)?;
            let Some(op) = op.filter(|op| op.state == OperationState::Question) else {
                return Ok(None);
            };
            let of = (op.kind.subject(), op.account.clone(), op.list.clone());
            let insists = whatever!(op, op => self.insist(tx, *op, now))?;
            Ok(insists.then_some(of))
        })?;
        if let Some((subject, account, list)) = &kept {
            self.changed(*subject, account, list);
            self.look_again();
        }
        Ok(kept.is_some())
    }

    /// Whether the change `id` asks what of a series stays.
    fn asks_what_stays(&self, id: &str) -> DbResult<bool> {
        let op: Option<AnyOperation> = self.db.with_read_conn(|c| journal::get(c, id))?;
        Ok(op.is_some_and(|op| op.asks_what_stays()))
    }

    /// The change `id` asked whether both parts of a series stay, or what stands of a new
    /// one: the new one goes. `false` where it asks nothing of that kind.
    fn other_part_goes(&self, id: &str) -> DbResult<bool> {
        let gone = self.db.with_immediate_tx(|tx| -> DbResult<_> {
            let op: Option<AnyOperation> = journal::get(tx, id)?;
            let Some(op) = op.filter(|op| op.asks_what_stays()) else {
                return Ok(None);
            };
            let of = (op.kind.subject(), op.account.clone(), op.list.clone());
            // Of a new one that was to be moved, the original is shown again.
            let places = replaced::places_of(tx, &op.id)?;
            whatever!(op, op => part_goes(tx, *op, now_ms()))?;
            Ok(Some((of, places)))
        })?;
        let is_gone = gone.is_some();
        if let Some(((subject, account, list), places)) = gone {
            self.originals_here_go();
            self.changed(subject, &account, &list);
            self.changed_there(subject, places);
            self.look_again();
        }
        Ok(is_gone)
    }

    /// Yours counts: the change `op`, which you were asked about, is sent over what
    /// the provider has now, and with the mail the list named. Whether that is still to
    /// be done. Asked for the mail alone, you said nothing of what somebody else may
    /// have changed since.
    fn insist<T: Waits>(
        &self,
        tx: &Connection,
        mut op: Operation<Change<T>>,
        now: i64,
    ) -> DbResult<bool> {
        let row = T::row(tx, &op.account, &op.list, &op.item)?;
        let made_for = self.account_state(tx, &op.account)?;
        let only_mail = op.asks_for_mail() && op.made_for == made_for;
        // Agreed that nobody gets mail any more, it asks again where somebody would.
        if self.mails(tx, &op, row.as_ref())?.is_some() {
            op.mail = Some(MailConsent::Given);
        }
        if !only_mail {
            let mine = op.change.as_ref();
            let Some(mine) = mine.and_then(|change| change.insisted(row)) else {
                return Ok(false);
            };
            op.set_change(mine);
        }
        if op.looked && op.made_for == made_for {
            // Whatever there is of its name is not it. Asked about the account, you said
            // nothing of that.
            op.unsure = false;
        }
        if op.made_for != made_for {
            op.forget_where_it_stands();
        }
        op.made_for = made_for;
        if op.since == Some(SeriesSince::Gone) {
            // There is nothing to move any more: from here on it is only created.
            journal::forget_origin(tx, &op.id)?;
            split::new_part_dropped(tx, &op.id)?;
            (op.origin, op.split) = (None, None);
        }
        // From here on it is what you want.
        op.by_itself = stays_of_a_move(&op);
        op.start_over(now);
        journal::put(tx, &op)?;
        Ok(true)
    }

    /// What is over, or needs you, since this was last asked: each change is told
    /// once. One you asked to be sent now is told there ([`Self::retry`]), and an
    /// original its calendar would not delete by the move that left it there.
    pub fn news(&self) -> DbResult<Vec<PendingNews>> {
        if self.db.with_read_conn(|c| self.untold(c))?.is_empty() {
            return Ok(Vec::new());
        }
        self.db.with_immediate_tx(|tx| {
            let mut news = Vec::new();
            for op in self.untold(tx)? {
                journal::told(tx, &op.id)?;
                news.push(PendingNews {
                    of_a_move: op.is_of_a_move(),
                    origin: op.origin,
                    of_split: op.split.is_some(),
                    new_part_stays: op.split == Some(SplitPart::Cut)
                        && op.state == OperationState::Refused,
                    id: op.id,
                    item: op.item,
                    account_id: op.account,
                    account_name: op.account_name,
                    kind: op.kind,
                    state: op.state,
                    title: op.title,
                    occurrence: op.change.as_ref().and_then(Kept::occurrence),
                    reason: op.last_error,
                    back: match (op.state, &op.change) {
                        (OperationState::Landed, Some(change)) => change.back(),
                        _ => Vec::new(),
                    },
                });
            }
            Ok(news)
        })
    }

    /// What [`Self::news`] tells next.
    pub(super) fn untold(&self, c: &Connection) -> DbResult<Vec<AnyOperation>> {
        let mut ops = journal::untold(c)?;
        let asked = self.asked.lock().expect("asked changes poison");
        ops.retain(|op| !asked.contains_key(&op.id));
        Ok(ops)
    }

    /// Drop the change `id` where it stands as `may` says. The one after it goes
    /// on without it, once one that has to be was looked up
    /// ([`Waits::stays_when_dropped`]).
    fn drop_change(&self, id: &str, may: impl Fn(OperationState) -> bool) -> DbResult<bool> {
        let now = now_ms();
        let dropped = self.db.with_immediate_tx(|tx| -> DbResult<_> {
            // A save outside the queue may take it along, and be on its way. Nor is there
            // anything left to drop of what was only just created; what is not whole yet
            // stays at its provider as it is.
            let is_made = |op: &AnyOperation| op.stands_as.is_some() && !op.unfinished;
            // Nor of a cut that may have arrived: with the new part, all from there on could go.
            let is_lost_cut = |op: &AnyOperation| op.unsure && op.split == Some(SplitPart::Cut);
            let may = |op: &AnyOperation| {
                may(op.state) && !self.is_carried(id) && !is_made(op) && !is_lost_cut(op)
            };
            let Some(op) = journal::get(tx, id)?.filter(may) else {
                return Ok(None);
            };
            let places = whatever!(op.clone(), op => drop_one(tx, &op, now))?;
            Ok(Some((op, places)))
        })?;
        let Some((op, places)) = dropped else {
            return Ok(false);
        };
        let subject = op.kind.subject();
        if op.unsure {
            // It may have arrived: the next read asks the provider.
            let scope = scope_of(subject);
            if let Err(err) = self.cache.invalidate(&op.account, scope, &op.list) {
                tracing::warn!(%err, "a list that may have changed is not read again");
            }
        }
        self.changed(subject, &op.account, &op.list);
        self.changed_there(subject, places);
        self.look_again();
        Ok(true)
    }

    /// `op` as the list shows it, which stands `behind` another change of its item.
    /// What its account adds to `next_at_ms` comes later.
    fn listed<T: Waits>(
        &self,
        c: &Connection,
        op: Operation<Change<T>>,
        behind: bool,
        now: i64,
    ) -> DbResult<PendingChange> {
        let row = T::row(c, &op.account, &op.list, &op.item)?;
        let account_changed = op.state == OperationState::Question
            && op.change.is_some()
            && op.made_for != self.account_state(c, &op.account)?;
        let mails = self.mails(c, &op, row.as_ref())?;
        let asks_for_mail = op.asks_for_mail() && !account_changed;
        // What was turned away before it stood, nothing shows.
        let is_shown = op.state.is_open() || !is_own_name(&op.item);
        let item_id = row.as_ref().filter(|_| is_shown);
        let item_id = item_id.map(|row| row.id().to_owned());
        let theirs = row.filter(|_| op.state == OperationState::Question && !op.kind.creates());
        // Both parts of a series can stay, whatever became of the one that was to be cut.
        let both_can_stay = op.asks_what_stays();
        let what = |change: Change<T>| {
            let mine = change.insisted(theirs.clone());
            let fields = says_too(&change, mine.as_ref());
            let since = |row| T::changed_since(&change, row);
            let their_fields = theirs.as_ref().map(since);
            T::what(PendingEdit {
                can_keep_mine: mine.is_some() || both_can_stay,
                theirs: theirs.map(|row| T::as_base(&change, row)),
                their_fields: their_fields.unwrap_or_default(),
                before: change.base,
                after: change.target,
                fields,
            })
        };
        let (hold, wants_sign_in) = (op.hold(), op.wants_sign_in());
        let old_series = split::old_series(c, &op)?;
        let in_part = op.part_there().is_some();
        let mut change = PendingChange {
            of_a_move: op.is_of_a_move(),
            origin: op.origin,
            since: op.since,
            of_split: op.split.is_some(),
            old_series,
            id: op.id,
            account_id: op.account,
            account_name: op.account_name,
            list_id: op.list,
            item_id,
            kind: op.kind,
            state: op.state,
            title: op.title,
            occurrence: op.change.as_ref().and_then(Kept::occurrence),
            what: op.change.map(what),
            reason: op.last_error,
            unsure: op.unsure,
            in_part,
            taken_back: op.taken_back,
            account_changed,
            mails,
            asks_for_mail,
            behind_another: behind,
            hold: None,
            next_at_ms: None,
            created_at_ms: op.created_at_ms,
            changed_at_ms: op.changed_at_ms,
        };
        if change.goes_next() {
            change.next_at_ms = over_at(op.pause, now);
            change.hold = hold.filter(|_| change.next_at_ms.is_some() || wants_sign_in);
        }
        Ok(change)
    }
}

/// What `change` says, and what else becomes as you have it once you insist on it, as it
/// is then sent as `mine`.
fn says_too<T: Waits>(change: &Change<T>, mine: Option<&Change<T>>) -> Vec<T::Field> {
    let mut fields = change.fields.clone();
    let Some((mine, target)) = mine.and_then(|mine| Some((mine, mine.target.as_ref()?))) else {
        return fields;
    };
    let more = mine.fields.iter().copied();
    let more = more.filter(|field| !change.fields.contains(field));
    fields.extend(more.filter(|field| !T::alike(*field, &mine.base, target)));
    fields
}

impl<C> Operation<C> {
    /// As [`PendingChange::of_a_move`]. Nothing else is deleted that you did not delete.
    pub(super) fn is_of_a_move(&self) -> bool {
        let deletes = matches!(
            self.kind,
            OperationKind::DeleteEvent | OperationKind::DeleteTask | OperationKind::DeleteContact
        );
        self.by_itself && deletes
    }
}

fn part_goes<T: Waits>(tx: &Connection, mut op: Operation<Change<T>>, now: i64) -> DbResult<()> {
    T::other_part_goes(tx, &mut op, now)
}

/// Whether `op`, which goes out as you say now, stays Aperio's deletion of an original:
/// that still looks for what is below it. Turned away for that, it goes over it.
fn stays_of_a_move<C>(op: &Operation<C>) -> bool {
    let refusal = op.last_error.as_ref().and_then(|err| err.refusal);
    op.is_of_a_move() && refusal != Some(WriteRefusal::SubtasksBelow)
}

/// You drop `op`, and the one after it goes on without it. The meeting of an event you do
/// not create after all, or do not delete, stays. What was to move below one that stays where
/// it is stays there as well. Says which containers show again what was not shown there.
pub(super) fn drop_one<T: Waits>(
    tx: &Connection,
    op: &Operation<Change<T>>,
    now: i64,
) -> DbResult<Vec<(String, String)>> {
    if op.part_there().is_some() && !op.asks_what_stays() {
        // Nobody would know of that part any more.
        let mut asks = op.clone();
        asks.wait_for_you(now);
        asks.last_error = None;
        // Whether an answer that got lost told them, nobody knows.
        asks.since = Some(match op.tells {
            true => SeriesSince::InPartTold,
            false => SeriesSince::InPart,
        });
        journal::put(tx, &asks)?;
        return Ok(Vec::new());
    }
    let mut places = replaced::places_of(tx, &op.id)?;
    if op.kind.is_new() || op.is_deletion() {
        meetings::stays(tx, (&op.list, &op.item))?;
    }
    if op.kind.is_new() {
        let below = moves_below(tx, op)?;
        if let Some(part) = op.part_there() {
            // It stays, and with it what is tied to its name here.
            let (place, part) = ((&*op.account, &*op.list), key_of(T::SUBJECT, part));
            journal::name_became(tx, &op.item, place, &part, now)?;
        }
        drop_new(tx, op)?;
        for one in &below {
            places.extend(drop_one(tx, one, now)?);
        }
        return Ok(places);
    }
    let mut asks = op.clone();
    if T::is_off(tx, &mut asks, true, now)? {
        // Its new part stands, and nobody would know of that any more.
        journal::put(tx, &asks)?;
        return Ok(places);
    }
    if !T::stays_when_dropped(tx, op, now)? {
        go_on_without(tx, op)?;
        journal::remove(tx, &op.id)?;
    }
    Ok(places)
}

/// The change `op`, which was turned away, waits again: after the one of its item that was made
/// before it, and before the one made after.
pub(super) fn takes_its_place<T: Waits>(
    tx: &Connection,
    op: &mut Operation<Change<T>>,
) -> DbResult<()> {
    let ops = journal::of_item::<Change<T>>(tx, &op.account, &op.list, &op.item)?;
    let Some(at) = ops.iter().position(|other| other.id == op.id) else {
        return Ok(());
    };
    let (before, after) = ops.split_at(at);
    let open = |other: &&Operation<Change<T>>| other.state.is_open();
    op.after = before.iter().rev().find(open).map(|op| op.id.clone());
    if let Some(mut next) = after.iter().find(open).cloned() {
        next.after = Some(op.id.clone());
        journal::put(tx, &next)?;
    }
    Ok(())
}

/// Whether the change `op`, which was turned away, can wait beside those of its item that
/// wait by now ([`Waits::goes_beside`]).
pub(super) fn goes_beside_open<T: Waits>(
    c: &Connection,
    op: &Operation<Change<T>>,
) -> DbResult<bool> {
    let Some(change) = &op.change else {
        return Ok(true);
    };
    let ops = journal::of_item::<Change<T>>(c, &op.account, &op.list, &op.item)?;
    let open = ops.iter().filter(|other| other.state.is_open());
    let mut open = open.filter_map(|other| other.change.as_ref());
    Ok(open.all(|open| go_beside(open, change)))
}

/// The item (its account, its container and its key) of which something waits that `op`, which
/// was turned away, cannot wait beside: its own, the series it creates the new part of, or the
/// one it takes the place of.
fn is_in_the_way<T: Waits>(
    c: &Connection,
    op: &Operation<Change<T>>,
) -> DbResult<Option<(String, String, String)>> {
    match goes_beside_open(c, op)? {
        true => match split::is_kept_by(c, &op.id)? {
            Some(series) => Ok(Some(series)),
            None => replaced::still_changes::<T>(c, &op.id),
        },
        false => Ok(Some((op.account.clone(), op.list.clone(), op.item.clone()))),
    }
}

impl Operations {
    /// The change `op`, which was turned away, waits again, as you want it now, in its
    /// place among those of the same item: after the one made before it, and before the
    /// one made after. What is to be created has no place among them.
    fn start_again<T: Waits>(
        &self,
        tx: &Connection,
        mut op: Operation<Change<T>>,
        now: i64,
    ) -> DbResult<Operation<Change<T>>> {
        takes_its_place(tx, &mut op)?;
        op.by_itself = stays_of_a_move(&op);
        op.start_over(now);
        journal::put(tx, &op)?;
        split::tried_again(tx, &op.id, now)?;
        T::is_made_anew(self, tx, &mut op, now)?;
        Ok(op)
    }
}

/// When `left` from `now` is over; `None` where nothing is left.
fn ends(left: Option<Duration>, now: i64) -> Option<i64> {
    let ms = i64::try_from(left?.as_millis()).unwrap_or(i64::MAX);
    Some(now.saturating_add(ms))
}

/// When Aperio's own pause `pause` is over; `None` where it is.
fn over_at(pause: Option<GateEntry>, now: i64) -> Option<i64> {
    ends(pause.and_then(|pause| pause.at(now).left(now)), now)
}

/// The accounts of the list, without what their gates add, and what the changes are
/// made to that may still arrive there.
fn accounts(c: &Connection, now: i64) -> DbResult<Vec<(PendingAccount, BTreeSet<Subject>)>> {
    let mut open = journal::open_accounts(c)?;
    let mut lanes = journal::lanes(c)?;
    lanes.retain(|account, lane| lane.paused || open.contains_key(account));
    for account in open.keys() {
        lanes.entry(account.clone()).or_default();
    }
    let accounts = lanes.iter().map(|(id, lane)| {
        let subjects = open.remove(id).unwrap_or_default();
        (account(id, lane, now), subjects)
    });
    Ok(accounts.collect())
}

/// An account as the list shows it. What its gate adds comes later.
fn account(account_id: &str, lane: &Lane, now: i64) -> PendingAccount {
    let next_at_ms = over_at(lane.pause, now);
    PendingAccount {
        account_id: account_id.to_owned(),
        paused: lane.paused,
        hold: lane
            .hold()
            .filter(|_| next_at_ms.is_some() || lane.wants_sign_in()),
        next_at_ms,
    }
}
