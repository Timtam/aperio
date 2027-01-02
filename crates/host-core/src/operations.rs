//! The changes that wait for their provider on this device (stage 4 of the
//! pending changes, `DESIGN-write-operations.md` §3 and §9.4). The rules are the
//! core's ([`cal_core::operation`]); here they meet the store.
//!
//! - A save that may wait asks [`Operations::begin`] first. It is sent at once
//!   where nothing speaks against it, and its row in the journal says so in
//!   case the app ends before the answer. Where the account is held, or an
//!   earlier change of the same task has not arrived, it waits.
//! - What waits is laid over the provider's rows wherever they are shown
//!   ([`WaitingChanges`]); the rows themselves stay as the provider had them.
//! - The runner ([`Operations::run`]) sends what waits, one account beside the
//!   other and one change after the other within it.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use adapter_local::LocalAdapter;
use cal_core::account_gate::{self, Family, GateScope};
use cal_core::attendee::MailTo;
use cal_core::contact_diff::ContactField;
use cal_core::operation::{
    self, can_wait, hold, is_own_name, kept_error, pause_after, pending_mark, step_outcome,
    BroughtUp, Change, ContactChange, Hold, MadeFrom, MailConsent, Next, OperationKind,
    OperationState, PendingMark, Remaining, SavedBy, StepOutcome, Subject, TaskChange, Turns,
};
use cal_core::task_diff::{completes_a_turn, on_one_date, TaskField};
use cal_core::{
    recurrence_needs_extras, stands_already, Contact, ContactList, ContactPhoto, Error, ErrorClass,
    Landed, Task, TaskStatus, WriteRefusal, PHOTO_STEP,
};
use plugin_core::TaskCapabilities;
use rusqlite::Connection;
use sync_core::{IdPayload, SyncEvent};
use sync_engine::{change_of, ConflictKind};
use tokio::sync::{Notify, OwnedMutexGuard};

use crate::account_gate::now_ms;
use crate::builtin_adapters::task_capabilities_for_account;
use crate::cache::{
    contact_list_row, contact_row, contact_rows, drop_contact, drop_task, event_key, family_of,
    native_id, put_contact, put_task, reread_contacts, reread_tasks, series_of, task_row,
    task_rows, CacheObserver, CacheStore, CacheUpdatedPayload, SyncScope,
};
use crate::calendar_facts::forget_colour;
use crate::db::{DbError, DbHandle, DbResult};
use crate::event_links::EventLinks;
use crate::event_log::EventLogWriter;
use crate::registry::{AdapterRegistry, LOCAL_ID};
use crate::task_reminders::TaskReminders;

mod ahead;
mod days;
mod events;
mod items;
mod journal;
mod leave;
pub(crate) mod links;
mod list;
mod meetings;
mod moved_series;
mod new_items;
mod replaced;
mod runner;
mod split;
mod turns;

pub(crate) use ahead::{Ahead, CopyAhead};
pub(crate) use events::still_in;
pub(crate) use items::{ItemBegun, ItemSent, Meant, Shown};
pub(crate) use journal::{clear_lane, give_up_account};
pub use leave::Left;
pub use list::{
    OldSeries, PendingAccount, PendingChange, PendingChanges, PendingEdit, PendingNews,
    PendingOrigin, PendingWhat, SeriesSince,
};
pub(crate) use new_items::{key_of_new, name_for, stands_as, still_to_come, Along};
pub(crate) use replaced::{gives_way, Replaces};
pub use runner::Run;
use split::SplitPart;
pub(crate) use split::{Cut, NewPart};
pub(crate) use turns::{is_device_account, NextTurn};

use items::{keep_behind, laid, First, Joins};
use journal::{pause_until, AnyOperation, Kept, KeptItem, Operation};
use replaced::Replaced;
use runner::{Adapters, Ready, Sending};

/// At which stop of its own in a row something new that stands in part counts as turned
/// away: about an hour after the first.
const GOES_ON: u32 = 8;

/// What a change of `subject` is told to the surfaces as, and which of the account's
/// gates holds it.
pub(crate) const fn scope_of(subject: Subject) -> SyncScope {
    match subject {
        Subject::Task => SyncScope::Tasks,
        Subject::Contact => SyncScope::Contacts,
        Subject::Event | Subject::Meeting => SyncScope::Events,
    }
}

/// What names the item `id` of `subject` in the journal: what stays the same of its
/// id, whatever version of it that was minted from. A key is its own key.
fn key_of(subject: Subject, id: &str) -> String {
    match subject {
        Subject::Task | Subject::Contact => native_id(id).to_owned(),
        // An occurrence with a row of its own is another item than its series.
        Subject::Event => event_key(id),
        Subject::Meeting => id.to_owned(),
    }
}

/// The item of `subject` that `item` is a part of: the series of an occurrence. What
/// waits of it arrives first, as it says where the part stands. `None` for one that
/// stands on its own.
fn whole_of(subject: Subject, item: &str) -> Option<&str> {
    match subject {
        Subject::Task | Subject::Contact | Subject::Meeting => None,
        Subject::Event => series_of(item),
    }
}

/// The new task `task` is a subtask of, by the name Aperio gave that. It waits for it: a
/// provider can only be told of a task it has.
fn hangs_on(task: &Task) -> Option<&str> {
    task.parent_id
        .as_deref()
        .filter(|parent| is_own_name(parent))
}

/// Why Aperio does not delete the original of a moved task by itself.
fn subtasks_below() -> Error {
    let (class, below) = (ErrorClass::Conflict, WriteRefusal::SubtasksBelow);
    Error::refused(class, below, "original-of-a-move")
}

/// The family `subject` belongs to: one busy answer may hold all of it.
fn family(subject: Subject) -> Family {
    family_of(scope_of(subject))
}

/// What the failure `err` of a call for `subject` holds, where it holds anything.
fn held_by(err: &Error, subject: Subject) -> GateScope {
    account_gate::held_by(err, family(subject))
}

/// Whether the provider is busy with what is made to `subject` alone: the other
/// changes of the account may still arrive.
fn is_busy_with(err: &Error, subject: Subject) -> bool {
    hold(err) == Some(Hold::Busy) && held_by(err, subject) != GateScope::Account
}

/// Do `$does` with the operation `$op`, whatever it is made to.
macro_rules! whatever {
    ($op:expr, $one:ident => $does:expr) => {
        match $op.apart() {
            $crate::operations::journal::Apart::Task($one) => $does,
            $crate::operations::journal::Apart::Contact($one) => $does,
            $crate::operations::journal::Apart::Event($one) => $does,
            $crate::operations::journal::Apart::Meeting($one) => $does,
        }
    };
}
use whatever;

/// Something whose changes wait here, and what of the queue differs with it.
pub(crate) trait Waits: KeptItem {
    /// Whether a new one is found by its key alone ([`Self::by_key`]). Any other whose
    /// provider cannot be asked by that is looked for among the rows of its container, by
    /// what it holds.
    const ONLY_BY_KEY: bool = false;

    /// What it says that means something in its own container only.
    const OF_ITS_LIST: &'static [Self::Field] = &[];

    /// The key the changes of the item `id` are kept under.
    fn key(_c: &Connection, _place: (&str, &str), id: &str) -> DbResult<String> {
        Ok(key_of(Self::SUBJECT, id))
    }

    /// Whether the item kept under `key` is this one, though its own key is another.
    fn is_named(&self, _key: &str) -> bool {
        false
    }

    /// The provider's copy in the store; of one no provider has yet, as it is to be
    /// created.
    fn row(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<Option<Self>>;

    /// The item `id` of the container `place` (account and list), which this new one takes the
    /// place of, as it is by now: what somebody else changed of it goes along. `None` where
    /// that is not looked for.
    fn original_now(_c: &Connection, _place: (&str, &str), _id: &str) -> DbResult<Option<Self>> {
        Ok(None)
    }

    /// `now`, an original as it is by now: what is different from `seen` goes along with the
    /// copy of it. As what of it is known from here on.
    fn known_as(
        _c: &Connection,
        _place: (&str, &str),
        (_seen, now): (&Self, Self),
    ) -> DbResult<Self> {
        Ok(now)
    }

    /// The item as the account gives it back once it is kept there.
    fn kept_by(self, _: &Operations, _c: &Connection, _account: &str) -> DbResult<Self> {
        Ok(self)
    }

    /// The provider's copies in the store that may be the new item `item` of the container
    /// `place` (account and list), and more.
    fn rows_like(c: &Connection, place: (&str, &str), item: &Self) -> DbResult<Vec<Self>>;

    /// What a provider answered `created` for, as the store has it.
    fn created(c: &Connection, account: &str, list: &str, created: &str) -> DbResult<Option<Self>>;

    /// The id of what the new item of `op` became, as its provider finds it by the key it
    /// went out with. `None` where it is not there; `Unsupported` where its provider cannot
    /// be asked for that.
    fn by_key(
        adapters: &Adapters,
        op: &Operation<Change<Self>>,
    ) -> impl Future<Output = cal_core::Result<Option<String>>> + Send;

    /// Whether the new item of `op` says what became of the one it takes the place of, as
    /// far as only the provider of that knows, so that it may go out.
    fn catches_up(
        _operations: &Operations,
        _op: &Operation<Change<Self>>,
        _run: &Run,
    ) -> impl Future<Output = bool> + Send {
        async { true }
    }

    /// Whether the provider makes the new item of `op` in several steps, so that one that
    /// stands may not be whole.
    fn is_made_in_steps(_op: &Operation<Change<Self>>) -> bool {
        false
    }

    /// What is created with the new item `item`, as it is shown with its changes `ops`,
    /// and is a row of its own beside it.
    fn created_with(_ops: &[Operation<Change<Self>>], _item: &Self) -> Vec<Self> {
        Vec::new()
    }

    /// The name of the new item this one waits for, as it is a part of that.
    fn waits_for(&self) -> Option<&str> {
        None
    }

    /// Whether it is right below the item kept as `item`, whose deletion would take it
    /// along.
    fn is_below(&self, _item: &str) -> bool {
        false
    }

    /// The item as a part of what it is one of by now, in the container `place` (account
    /// and list). Where that was a new one that is not to come any more, it stays a part of
    /// what it was `before`.
    fn hangs_now(
        self,
        _c: &Connection,
        _place: (&str, &str),
        _before: Option<&Self>,
    ) -> DbResult<Self> {
        Ok(self)
    }

    /// The new item `name` of the container `place` (account and list) stands as `id`, or
    /// is not to come (`None`): what hangs on it is a part of that, or stands on its own.
    fn hangs_on_now(
        _tx: &Connection,
        _place: (&str, &str),
        _name: &str,
        _id: Option<&str>,
    ) -> DbResult<()> {
        Ok(())
    }

    /// The new item `op` arrived, and `row` says how it stands: what was to go with it is
    /// kept only where that did not come through.
    /// `answered`: as the provider answered, and not as its container was read later.
    fn stands_as_told(
        _tx: &Connection,
        _op: &Operation<Change<Self>>,
        _row: &Self,
        _answered: bool,
    ) -> DbResult<()> {
        Ok(())
    }

    /// Whether the new item of `op`, which arrived as `row`, is without something that only what
    /// it was to take the place of still has. That one stays then. `answered` as for
    /// [`Self::stands_as_told`].
    fn is_less(
        _tx: &Connection,
        _op: &Operation<Change<Self>>,
        _row: &Self,
        _answered: bool,
    ) -> DbResult<bool> {
        Ok(false)
    }

    /// What of `op`, which is over, did not come through; it is not kept any longer.
    fn left_out(_tx: &Connection, _op: &Operation<Change<Self>>) -> DbResult<Option<Error>> {
        Ok(None)
    }

    /// The picture that goes out with the new item `op`.
    fn photo(_c: &Connection, _op: &Operation<Change<Self>>) -> DbResult<Option<ContactPhoto>> {
        Ok(None)
    }

    /// Whether `change` can only be made to an item that stands.
    fn needs_it_to_stand(_change: &Change<Self>) -> bool {
        false
    }

    /// Put the provider's answer to a save of the item `id` in its place.
    fn put_row(&self, c: &Connection, account: &str, list: &str, id: &str) -> DbResult<()>;

    /// It is gone at its provider.
    fn drop_row(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<()>;

    /// Whether a save of the item `row`, its provider's copy in the container `place`
    /// (account and list), can wait at all. `edit` is what is saved, with the fields
    /// that changes; `None` where it is deleted.
    fn can_wait(
        _c: &Connection,
        _place: (&str, &str),
        _row: &Self,
        _edit: Option<(&Self, &[Self::Field])>,
    ) -> DbResult<bool> {
        Ok(true)
    }

    /// Whether an edit can wait beside the change `open` of the same item. What cannot
    /// goes out one after the other ([`Operations::send_first`]).
    fn goes_beside(_open: &Change<Self>, _edit: (&Self, &[Self::Field])) -> bool {
        true
    }

    /// Read what `op` is made to from its provider and keep it: the whole container
    /// ([`crate::cache::reread_tasks`]), or only the item where the container is too
    /// much to read for one ([`Operation::read_with`]).
    fn reread(
        cache: &CacheStore,
        adapters: &Adapters,
        op: &Operation<Change<Self>>,
    ) -> impl Future<Output = cal_core::Result<DbResult<Option<bool>>>> + Send;

    /// Save, create or delete the item. The provider's answer, `None` for one that is
    /// gone, or that was created.
    fn send(
        cache: &CacheStore,
        adapters: &Adapters,
        account: &str,
        sending: Sending<Self>,
    ) -> impl Future<Output = cal_core::Result<Option<Self>>> + Send;

    /// A change of `kind` of the item `id` in the container `place` (account and list) is
    /// over, and that is kept. `row` is what the provider has of it now, `None` where it
    /// is gone.
    fn is_over(
        _operations: &Operations,
        _kind: OperationKind,
        _place: (&str, &str),
        _id: &str,
        _row: Option<&Self>,
    ) {
    }

    /// The copy with what it says of its change.
    fn marked(self, mark: Option<PendingMark>) -> Self;

    /// The copy with the name Aperio gave the item until its provider has it.
    fn that_was(self, name: &str) -> Self;

    /// The name Aperio gave the item, among `names`, those it gave by the keys of what
    /// they became.
    fn name_among(&self, names: &HashMap<String, String>) -> Option<String> {
        names.get(&key_of(Self::SUBJECT, self.id())).cloned()
    }

    /// `row` with the change `op` laid over it.
    fn laid(op: &Operation<Change<Self>>, row: Self) -> Self {
        match &op.change {
            Some(change) => change.over(&row),
            None => row,
        }
    }

    /// The change `op`, now that its container was read and the store has `row`: as it
    /// is to be sent, or what became of it.
    fn prepared(
        _operations: &Operations,
        tx: &Connection,
        op: Operation<Change<Self>>,
        row: Option<&Self>,
        _now: i64,
    ) -> DbResult<ControlFlow<Ready<Self>, Operation<Change<Self>>>> {
        // It stands there still, so the deletion you took back did not arrive.
        Ok(match row.is_some() && taken_back(tx, &op)? {
            true => ControlFlow::Break(Ready::Settled),
            false => ControlFlow::Continue(op),
        })
    }

    /// Who gets mail from the provider when `op` saves `row` as `edit`, or deletes it
    /// (`None`). `tells`: its guests are to be told.
    fn mailed(
        _c: &Connection,
        _op: &Operation<Change<Self>>,
        _row: &Self,
        _edit: Option<&Self>,
        _tells: bool,
    ) -> DbResult<Option<MailTo>> {
        Ok(None)
    }

    /// Whether something stands below `item`, or is about to come there, that many a
    /// provider deletes along with it.
    fn has_below(_c: &Connection, _place: (&str, &str), _item: &str) -> DbResult<bool> {
        Ok(false)
    }

    /// Why `op` cannot go out as it was meant any more, now that its provider has
    /// `row`.
    fn speaks_against(
        _c: &Connection,
        _op: &Operation<Change<Self>>,
        _row: &Self,
    ) -> DbResult<Option<Error>> {
        Ok(None)
    }

    /// The copy as it goes out where its provider turned away the very version it
    /// names itself; `None` where that is a refusal.
    fn unversioned(self) -> Option<Self> {
        None
    }

    /// Whether `op`, which was turned away with `err` in part, is looked up before
    /// it ends.
    fn is_looked_up(
        _c: &Connection,
        _op: &Operation<Change<Self>>,
        _err: &Error,
    ) -> DbResult<bool> {
        Ok(false)
    }

    /// `op`, a part of a series that is split, will not arrive; `word` where you say so.
    /// Whether you are asked about the other part ([`split::cut_is_off`]).
    fn is_off(
        _tx: &Connection,
        _op: &mut Operation<Change<Self>>,
        _word: bool,
        _now: i64,
    ) -> DbResult<bool> {
        Ok(false)
    }

    /// Whether you are asked about `op` before it goes out over `row`, as something somebody
    /// changed since would be lost with it ([`split::asks_about_dates`]).
    fn asks_first(
        _tx: &Connection,
        _op: &mut Operation<Change<Self>>,
        _row: &Self,
        _now: i64,
    ) -> DbResult<bool> {
        Ok(false)
    }

    /// `op`, which was turned away, waits again, and what has to go out ahead of it.
    fn waits_anew(_operations: &Operations, _op: &Operation<Change<Self>>) {}

    /// You were asked about the other part, and it goes ([`split::new_part_goes`]), or about
    /// what stands of a new one.
    fn other_part_goes(
        _tx: &Connection,
        _op: &mut Operation<Change<Self>>,
        _now: i64,
    ) -> DbResult<()> {
        Ok(())
    }

    /// `op`, which was turned away, is tried again ([`split::made_anew`]).
    fn is_made_anew(
        _operations: &Operations,
        _tx: &Connection,
        _op: &mut Operation<Change<Self>>,
        _now: i64,
    ) -> DbResult<bool> {
        Ok(false)
    }

    /// `op` is turned away with `err`: what arrived of it all the same.
    fn refused(
        _operations: &Operations,
        _tx: &Connection,
        _op: &mut Operation<Change<Self>>,
        _err: &Error,
        _now: i64,
    ) -> DbResult<()> {
        Ok(())
    }

    /// The new item of `op` is about to be created: what you did to it since is looked through
    /// once more, as what it takes the place of may have gone on.
    fn starts(
        _operations: &Operations,
        _tx: &Connection,
        _op: &Operation<Change<Self>>,
    ) -> DbResult<()> {
        Ok(())
    }

    /// The provider answered `op` with `row`. Whether that takes the place of the
    /// store's copy.
    fn answered(
        _operations: &Operations,
        _tx: &Connection,
        _op: &Operation<Change<Self>>,
        _row: Option<&Self>,
        _now: i64,
    ) -> DbResult<bool> {
        Ok(true)
    }

    /// `op` arrived: keep what follows from that. Asked before the change after it
    /// starts from there.
    fn followed(
        _operations: &Operations,
        _tx: &Connection,
        _op: &Operation<Change<Self>>,
        _now: i64,
    ) -> DbResult<()> {
        Ok(())
    }

    /// The deletions the provider left undone when it answered a save with `self`.
    fn left_undone(&self) -> Vec<Undone<Self>> {
        Vec::new()
    }

    /// You drop `op`. Whether it stays, out of the list, until it was looked up.
    fn stays_when_dropped(
        _tx: &Connection,
        _op: &Operation<Change<Self>>,
        _now: i64,
    ) -> DbResult<bool> {
        Ok(false)
    }

    /// What the list of the pending changes says of a change.
    fn what(edit: PendingEdit<Self, Self::Field>) -> PendingWhat;

    /// `op` arrived, and the change after it knows.
    fn passed(_tx: &Connection, _op: &Operation<Change<Self>>) -> DbResult<()> {
        Ok(())
    }

    /// The item `at` (its account, its container and its key) was saved as `row`, which is not
    /// kept yet, without a change in the journal. `tells`: the guests of an event were to be
    /// told.
    fn is_saved(
        _tx: &Connection,
        _at: (&str, &str, &str),
        _row: &Self,
        _tells: bool,
    ) -> DbResult<()> {
        Ok(())
    }

    /// The item `at` (its account, its container and its key) was deleted
    /// ([`split::is_gone`]).
    fn is_gone(_tx: &Connection, _at: (&str, &str, &str), _now: i64) -> DbResult<()> {
        Ok(())
    }

    /// Whether the part `part` of an item is over with it where `landed` arrived.
    fn takes_along(landed: &Change<Self>, _part: &str) -> bool {
        landed.target.is_none()
    }

    /// The changes made to the parts of `item` ([`whole_of`]).
    fn of_parts(
        _c: &Connection,
        _account: &str,
        _list: &str,
        _item: &str,
    ) -> DbResult<Vec<Operation<Change<Self>>>> {
        Ok(Vec::new())
    }

    /// Whether more was read of its provider for a change of this item than an answer to
    /// that says again ([`Operation::read_with`]).
    fn is_one_of_more(&self) -> bool {
        false
    }
}

impl Waits for Task {
    const OF_ITS_LIST: &'static [TaskField] = &operation::OF_THE_LIST;

    async fn by_key(adapters: &Adapters, op: &Operation) -> cal_core::Result<Option<String>> {
        let key = new_items::key_sent(op)?;
        adapters.tasks()?.created_task_id(&op.list, &key).await
    }

    fn row(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<Option<Self>> {
        match is_own_name(id) {
            true => new_items::not_yet_there(c, account, list, id),
            false => task_row(c, account, list, id),
        }
    }

    fn original_now(
        c: &Connection,
        (account, list): (&str, &str),
        id: &str,
    ) -> DbResult<Option<Self>> {
        match account {
            LOCAL_ID => {
                adapter_local::task_by_id(c, id).map_err(|err| DbError::Invariant(err.to_string()))
            }
            _ => Self::row(c, account, list, id),
        }
    }

    fn kept_by(self, operations: &Operations, c: &Connection, account: &str) -> DbResult<Self> {
        let keeps = operations.keeps_of_a_task(c, account)?;
        Ok(given_back(self, keeps.one_task_date))
    }

    fn rows_like(
        c: &Connection,
        (account, list): (&str, &str),
        _item: &Self,
    ) -> DbResult<Vec<Self>> {
        task_rows(c, account, list)
    }

    fn created(c: &Connection, account: &str, list: &str, created: &str) -> DbResult<Option<Self>> {
        let mut rows = task_rows(c, account, list)?.into_iter();
        Ok(rows.find(|row| new_items::stands_as(&row.id, created)))
    }

    fn waits_for(&self) -> Option<&str> {
        hangs_on(self)
    }

    fn is_below(&self, item: &str) -> bool {
        let parent = self.parent_id.as_deref();
        parent.is_some_and(|parent| native_id(parent) == item)
    }

    fn hangs_now(
        mut self,
        c: &Connection,
        place: (&str, &str),
        before: Option<&Self>,
    ) -> DbResult<Self> {
        if let Some(parent) = hangs_on(&self) {
            let now = new_items::parent_in(c, place, parent)?;
            let stays = || before.and_then(|before| before.parent_id.clone());
            self.parent_id = now.or_else(stays);
        }
        Ok(self)
    }

    fn hangs_on_now(
        tx: &Connection,
        place: (&str, &str),
        name: &str,
        id: Option<&str>,
    ) -> DbResult<()> {
        new_items::tasks_hang_on(tx, place, name, id)
    }

    /// Created as completed, a repeating task would have no turn to come.
    fn needs_it_to_stand(change: &TaskChange) -> bool {
        change.completes_a_turn()
    }

    fn put_row(&self, c: &Connection, account: &str, list: &str, _id: &str) -> DbResult<()> {
        put_task(c, account, list, self)
    }

    fn drop_row(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<()> {
        drop_task(c, account, list, id)
    }

    async fn reread(
        cache: &CacheStore,
        adapters: &Adapters,
        op: &Operation,
    ) -> cal_core::Result<DbResult<Option<bool>>> {
        reread_tasks(cache, adapters.tasks()?, &op.account, &op.list).await
    }

    async fn send(
        _cache: &CacheStore,
        adapters: &Adapters,
        _account: &str,
        sending: Sending<Self>,
    ) -> cal_core::Result<Option<Self>> {
        runner::send_task(adapters.tasks()?, sending).await
    }

    fn is_over(
        operations: &Operations,
        kind: OperationKind,
        (_, list): (&str, &str),
        id: &str,
        row: Option<&Self>,
    ) {
        if kind.is_deletion() && row.is_none() {
            operations.task_reminders().forget(list, id);
        }
    }

    fn marked(self, pending: Option<PendingMark>) -> Self {
        Self { pending, ..self }
    }

    fn that_was(self, name: &str) -> Self {
        Self {
            was: Some(name.to_owned()),
            ..self
        }
    }

    /// The next turn is not completed.
    fn laid(op: &Operation, row: Self) -> Self {
        op.over(row)
    }

    fn prepared(
        operations: &Operations,
        tx: &Connection,
        op: Operation,
        row: Option<&Self>,
        now: i64,
    ) -> DbResult<ControlFlow<Ready<Self>, Operation>> {
        operations.prepared_task(tx, op, row, now)
    }

    /// One that completes a turn. Its status arrived, so the change after it starts
    /// from where the provider has the task by now.
    fn is_looked_up(c: &Connection, op: &Operation, err: &Error) -> DbResult<bool> {
        let turn = op.change.as_ref().is_some_and(TaskChange::completes_a_turn);
        let turn = turn && err.status_landed();
        Ok(turn && journal::follower::<TaskChange>(c, &op.id)?.is_some())
    }

    /// The turn it completes is over where its status arrived.
    fn refused(
        operations: &Operations,
        tx: &Connection,
        op: &mut Operation,
        err: &Error,
        now: i64,
    ) -> DbResult<()> {
        let turn = op.change.clone().filter(TaskChange::completes_a_turn);
        let Some(change) = turn.filter(|_| err.status_landed()) else {
            return Ok(());
        };
        operations.what_follows(tx, op, true, now)?;
        let left = change.clone().past_its_turn(&change.base);
        let mut arrived = change;
        if let Some(left) = &left {
            arrived.fields.retain(|field| !left.fields.contains(field));
        }
        older_end(tx, op, &arrived, None)?;
        if let Some(left) = left {
            op.set_change(left);
        }
        Ok(())
    }

    fn starts(operations: &Operations, tx: &Connection, op: &Operation) -> DbResult<()> {
        operations.drop_turns_over_there(tx, op)
    }

    /// What was created stands beside its task, which stays as it is. The list is
    /// read again.
    fn answered(
        operations: &Operations,
        tx: &Connection,
        op: &Operation,
        row: Option<&Self>,
        now: i64,
    ) -> DbResult<bool> {
        if let Some((change, row)) = op.change.as_ref().zip(row) {
            operations.did(&op.account, &op.item, |done| done.arrived(change, row));
        }
        if op.kind.is_of_a_turn() {
            return Ok(false);
        }
        created_after_all(tx, (&op.account, &op.list, &op.item), row.is_none(), now)?;
        Ok(true)
    }

    fn followed(
        operations: &Operations,
        tx: &Connection,
        op: &Operation,
        now: i64,
    ) -> DbResult<()> {
        operations.what_follows(tx, op, true, now)?;
        Ok(())
    }

    fn has_below(c: &Connection, (account, list): (&str, &str), item: &str) -> DbResult<bool> {
        let is_below = |task: &Task| {
            let parent = task.parent_id.as_deref();
            task.list_id == list && parent.is_some_and(|parent| native_id(parent) == item)
        };
        if task_rows(c, account, list)?.iter().any(is_below) {
            return Ok(true);
        }
        let comes = |op: AnyOperation| match op.change {
            Some(journal::AnyChange::Task(change)) => change.target.as_ref().is_some_and(is_below),
            _ => false,
        };
        Ok(journal::open_of(c, account)?.into_iter().any(comes))
    }

    /// Aperio does not delete the original of a moved task by itself over what stands
    /// below it: that may go with it, and nobody asked you.
    fn speaks_against(c: &Connection, op: &Operation, _row: &Self) -> DbResult<Option<Error>> {
        if !op.is_of_a_move() || !Self::has_below(c, (&op.account, &op.list), &op.item)? {
            return Ok(None);
        }
        Ok(Some(subtasks_below()))
    }

    fn stays_when_dropped(tx: &Connection, op: &Operation, now: i64) -> DbResult<bool> {
        turns::stays_for_its_turn(tx, op, now)
    }

    fn what(edit: PendingEdit<Self, TaskField>) -> PendingWhat {
        PendingWhat::Task(Box::new(edit))
    }

    fn passed(tx: &Connection, op: &Operation) -> DbResult<()> {
        if op.change.as_ref().is_some_and(TaskChange::reopens) {
            turn_goes_on(tx, &op.account, &op.list, &op.item)?;
        }
        Ok(())
    }
}

/// Whether the new contact of `op`, which stands as `row`, has a picture. Read from its book
/// it says so of itself at some providers without having one.
fn has_photo_there(
    tx: &Connection,
    op: &Operation<ContactChange>,
    row: &Contact,
    answered: bool,
) -> DbResult<bool> {
    if answered || !row.has_photo {
        return Ok(row.has_photo);
    }
    let book = contact_list_row(tx, &op.account, &op.list)?;
    Ok(!book.is_some_and(|book| book.limits.pictures_untold))
}

impl Waits for Contact {
    async fn by_key(
        adapters: &Adapters,
        op: &Operation<ContactChange>,
    ) -> cal_core::Result<Option<String>> {
        let key = new_items::key_sent(op)?;
        let book = adapters.contacts()?;
        book.created_contact_id(&op.list, &key).await
    }

    fn row(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<Option<Self>> {
        match is_own_name(id) {
            true => new_items::not_yet_there(c, account, list, id),
            false => contact_row(c, account, list, id),
        }
    }

    fn original_now(
        c: &Connection,
        (account, list): (&str, &str),
        id: &str,
    ) -> DbResult<Option<Self>> {
        match account {
            LOCAL_ID => adapter_local::contact_by_id(c, id)
                .map_err(|err| DbError::Invariant(err.to_string())),
            _ => Self::row(c, account, list, id),
        }
    }

    /// Where its book does not tell all of it, or it has a picture, which may be another one
    /// now, there may be more to that version than goes along: you are asked before it is
    /// deleted.
    fn known_as(
        c: &Connection,
        (account, list): (&str, &str),
        (seen, now): (&Self, Self),
    ) -> DbResult<Self> {
        let in_part = |book: ContactList| book.limits.listed_in_part;
        let may_hide = now.has_photo
            || seen.has_photo
            || contact_list_row(c, account, list)?.is_some_and(in_part);
        Ok(match may_hide {
            true => Contact {
                etag: seen.etag.clone(),
                ..now
            },
            false => now,
        })
    }

    fn rows_like(
        c: &Connection,
        (account, list): (&str, &str),
        _item: &Self,
    ) -> DbResult<Vec<Self>> {
        contact_rows(c, account, list)
    }

    fn created(c: &Connection, account: &str, list: &str, created: &str) -> DbResult<Option<Self>> {
        let rows = contact_rows(c, account, list)?;
        Ok(new_items::created_among(rows, created))
    }

    /// Its picture is a request of its own at some providers.
    fn stands_as_told(
        tx: &Connection,
        op: &Operation<ContactChange>,
        row: &Self,
        answered: bool,
    ) -> DbResult<()> {
        // A group has none.
        match row.members.is_some() || has_photo_there(tx, op, row, answered)? {
            true => journal::keep_photo(tx, &op.id, None),
            false => Ok(()),
        }
    }

    fn is_less(
        tx: &Connection,
        op: &Operation<ContactChange>,
        row: &Self,
        answered: bool,
    ) -> DbResult<bool> {
        if let Some(members) = &row.members {
            let sent = op
                .change
                .as_ref()
                .map(|change| change.base.members.as_ref());
            let sent = sent.flatten().map_or(0, Vec::len);
            return Ok(members.len() < sent);
        }
        let has_photo = has_photo_there(tx, op, row, answered)?;
        Ok(!has_photo && journal::photo_of(tx, &op.id)?.is_some())
    }

    fn left_out(tx: &Connection, op: &Operation<ContactChange>) -> DbResult<Option<Error>> {
        if journal::photo_of(tx, &op.id)?.is_none() {
            return Ok(None);
        }
        journal::keep_photo(tx, &op.id, None)?;
        let detail = "the picture did not come through";
        let why = Error::refused(ErrorClass::Forbidden, WriteRefusal::ServerRefused, detail);
        Ok(Some(why.after_landed(PHOTO_STEP)))
    }

    fn answered(
        _operations: &Operations,
        tx: &Connection,
        op: &Operation<ContactChange>,
        row: Option<&Self>,
        now: i64,
    ) -> DbResult<bool> {
        let place = (op.account.as_str(), op.list.as_str(), op.item.as_str());
        new_items::arrived_after_all::<Self>(tx, place, row.is_none(), now)?;
        Ok(true)
    }

    fn photo(c: &Connection, op: &Operation<ContactChange>) -> DbResult<Option<ContactPhoto>> {
        journal::photo_of(c, &op.id)
    }

    fn put_row(&self, c: &Connection, account: &str, list: &str, _id: &str) -> DbResult<()> {
        put_contact(c, account, list, self)
    }

    fn drop_row(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<()> {
        drop_contact(c, account, list, id)
    }

    async fn reread(
        cache: &CacheStore,
        adapters: &Adapters,
        op: &Operation<ContactChange>,
    ) -> cal_core::Result<DbResult<Option<bool>>> {
        reread_contacts(cache, adapters.contacts()?, &op.account, &op.list).await
    }

    async fn send(
        _cache: &CacheStore,
        adapters: &Adapters,
        _account: &str,
        sending: Sending<Self>,
    ) -> cal_core::Result<Option<Self>> {
        runner::send_contact(adapters.contacts()?, sending).await
    }

    fn marked(self, pending: Option<PendingMark>) -> Self {
        Self { pending, ..self }
    }

    fn that_was(self, name: &str) -> Self {
        Self {
            was: Some(name.to_owned()),
            ..self
        }
    }

    fn what(edit: PendingEdit<Self, ContactField>) -> PendingWhat {
        PendingWhat::Contact(Box::new(edit))
    }

    /// As a save by hand goes out ([`crate::contact_versions`]).
    fn unversioned(self) -> Option<Self> {
        Some(Self { etag: None, ..self })
    }
}

/// The changes that wait on this device, and what sends them.
pub struct Operations {
    registry: Arc<AdapterRegistry>,
    cache: Arc<CacheStore>,
    db: DbHandle,
    /// Where the user's other devices hear what follows from a change that arrived.
    event_log: Arc<EventLogWriter>,
    observer: Arc<dyn CacheObserver>,
    /// This running Aperio, among those that may share the database.
    holder: String,
    /// Something new waits, or what held it is over.
    wake: Notify,
    /// Who may send a change of an item just now, by account and item.
    turns: Mutex<HashMap<(Subject, String, String), Arc<tokio::sync::Mutex<()>>>>,
    /// The families whose statuses are being changed ([`Operations::family_turn`]), by the
    /// account and the key of the task at their top.
    families_change: Mutex<HashMap<(String, String), Arc<tokio::sync::Mutex<()>>>>,
    /// How many runs go on: the last one to end lets the lease go.
    runs: Mutex<usize>,
    /// The changes whose request is on its way from here.
    flying: Noted,
    /// The changes a save sent outside the queue may take with it.
    carried: Noted,
    /// The changes you asked to be sent now: their answer says what became of them.
    asked: Noted,
    /// The changes a save sends with its mail just now, as you agreed to that when you
    /// saved. It is nowhere written down: what is left after a restart asks you.
    agreed: Noted,
    /// What holds the accounts, as it was when the surfaces were told last. `None`
    /// once one of them was shown something else.
    told: Mutex<Option<Vec<PendingAccount>>>,
    /// The changes given up with their account, as the list was told last.
    given_up: Mutex<HashSet<String>>,
    /// How many saves by hand may have landed without their answer, by account
    /// and list: what a run read of the list before is no longer sure.
    unsettled: Mutex<HashMap<(String, String), u64>>,
    /// What saves from here did to the turns of a task, by account and task.
    done: Mutex<HashMap<(String, String), Turns>>,
    /// Held while the meeting of an event is made or removed
    /// ([`crate::event_meetings`]).
    pub(crate) meetings: tokio::sync::Mutex<()>,
}

/// Ids of changes that are noted down for as long as something goes on with them,
/// with how many times each is.
type Noted = Arc<Mutex<HashMap<String, usize>>>;

/// Notes taken; dropped, they are taken back.
#[derive(Debug, Default)]
struct Note {
    ids: Vec<String>,
    among: Noted,
}

impl Note {
    fn take(among: &Noted, ids: Vec<String>) -> Self {
        let mut note = Self {
            ids: Vec::new(),
            among: Arc::clone(among),
        };
        note.add(ids);
        note
    }

    /// Note down `ids` as well.
    fn add(&mut self, ids: Vec<String>) {
        let mut noted = self.among.lock().expect("noted changes poison");
        for id in ids {
            *noted.entry(id.clone()).or_default() += 1;
            self.ids.push(id);
        }
    }
}

impl Drop for Note {
    fn drop(&mut self) {
        let mut noted = self.among.lock().expect("noted changes poison");
        for id in &self.ids {
            let left = noted.get(id).copied().unwrap_or_default();
            if left > 1 {
                noted.insert(id.clone(), left - 1);
            } else {
                noted.remove(id);
            }
        }
    }
}

/// What a save of a task does next.
#[derive(Debug)]
pub(crate) enum Begun {
    /// It is sent now.
    Goes(OnItsWay),
    /// Nothing is sent now. The task as it is shown from here on.
    Waits(Box<Task>),
    /// It is over already: you deleted a new task before its provider heard of it.
    Over,
    /// Nothing is kept: the new task stands by now, by this id. The save is one of that.
    Named(String),
}

/// A save whose request goes out by hand. What became of it is told to
/// [`Operations::saved`] or [`Operations::failed`].
#[derive(Debug)]
pub(crate) enum OnItsWay {
    /// It is kept in the journal, and can wait where it fails.
    Kept(Box<Flight>),
    /// It is sent outside the queue, as it cannot wait.
    Outside(Box<Carried>),
}

/// What a save does once its turn has come, where nothing is sent.
#[derive(Debug)]
pub(crate) enum Stopped {
    /// All it wanted is there already. The task as it is shown.
    Done(Box<Task>),
    /// It cannot be done any more.
    Fails(Error),
}

/// A deletion its provider left undone ([`Waits::left_undone`]).
pub(crate) struct Undone<T> {
    /// The item as it stands there again.
    pub item: T,
    /// Its guests may be told that it goes, once you agree.
    pub tells: bool,
}

/// A change of the journal for as long as its request is on its way from here.
/// One that is marked as sent without this lost its answer.
#[derive(Debug)]
pub(crate) struct Flight {
    id: String,
    /// What the save was made from; `None` for a deletion, and for one the runner
    /// sends. The journal's own copy moves on as other changes arrive.
    made: Option<MadeFrom>,
    /// What saves had done to the task by then.
    then: Turns,
    by: SavedBy,
    _note: Note,
}

/// A save sent outside the queue, and what becomes of the changes its task has.
#[derive(Debug, Default)]
pub(crate) struct Carried {
    account: String,
    list: String,
    item: String,
    /// What the account was then ([`Operations::account_state`]). A change made
    /// for another one stays out of it.
    made_for: Option<String>,
    /// The store could not be read then: nothing of all this is known.
    unread: bool,
    /// Whether the store had the task then.
    known: bool,
    /// What it was made from; `None` for a deletion.
    made: Option<MadeFrom>,
    /// What it changes at the provider; `None` where that is not known.
    change: Option<TaskChange>,
    /// The turn it completes of a task the store does not have. For any other,
    /// `change` says it.
    turn: Option<Task>,
    /// What it changes itself of what was shown.
    own: Vec<TaskField>,
    /// The changes of its task when it was made.
    seen: Vec<Operation>,
    /// Which of them go out with it.
    laid: HashSet<String>,
    /// Its task goes to another list: all that waits goes with it.
    moves: bool,
    /// What saves had done to the task by then.
    then: Turns,
    by: SavedBy,
    note: Note,
}

/// What a save sent outside the queue becomes once its turn has come.
enum Up {
    Goes(Box<Task>),
    AsMade,
    Stopped(Stopped),
}

impl Carried {
    /// The save `next` of the task `id` as it stands now, made from `before`.
    fn of(
        c: &Connection,
        (account, list, id): (&str, &str, &str),
        next: &Next<Task>,
        before: Option<&Task>,
        made_for: Option<String>,
        then: Turns,
        among: &Noted,
    ) -> DbResult<Self> {
        let item = native_id(id);
        let seen = journal::of_item(c, account, list, item)?;
        let mut carried = Self {
            account: account.to_owned(),
            list: list.to_owned(),
            item: item.to_owned(),
            made_for,
            note: Note::take(among, open_ids(&seen)),
            seen,
            then,
            ..Self::default()
        };
        let Some(row) = task_row(c, account, list, id)? else {
            if let (Next::Edit(target), Some(before)) = (next, before) {
                carried.turn = completes_a_turn(target, before).then(|| Task::clone(target));
            }
            return Ok(carried);
        };
        carried.known = true;
        carried.change = match next {
            Next::Edit(target) => {
                carried.made = before.map(|before| made_from(before, &row, &carried.seen));
                TaskChange::edit(row, (**target).clone())
            }
            Next::Own(own) => Some((**own).clone()),
            Next::Delete => Some(TaskChange::deletion(row)),
        };
        Ok(carried)
    }

    /// The save `task` as it goes out now that its turn has come, over what
    /// became of the other changes of the task meanwhile, and what it changes
    /// then. The saves from here did `now` to the task.
    fn brought_up(
        &mut self,
        c: &Connection,
        task: &Task,
        one_date: bool,
        now: &Turns,
    ) -> DbResult<Up> {
        if now.lost_since(&self.then) {
            // The task may be on its next turn by now, or stand in another list.
            // The list is read again, and shows which.
            let lost = "what became of the save before this one is unknown";
            return Ok(Up::Stopped(Stopped::Fails(Error::Conflict(lost.into()))));
        }
        let Some(row) = task_row(c, &self.account, &self.list, &self.item)? else {
            // Copied once more it would stand there twice, or come back.
            return Ok(if self.moves && (self.known || now.moved_elsewhere()) {
                let gone = "the task to move is gone";
                Up::Stopped(Stopped::Fails(Error::NotFound(gone.into())))
            } else {
                Up::AsMade
            });
        };
        let Some(made) = &self.made else {
            return Ok(Up::AsMade);
        };
        // What was shown goes with it, but for what became a question: that
        // stays one, and the provider's value goes out. In another list there is
        // nobody left to ask, so there the task stands as you saw it.
        let was_shown = are_shown(&self.seen);
        let mut current = row.clone();
        let mut laid = HashSet::new();
        let ops = journal::of_item(c, &self.account, &self.list, &self.item)?;
        for op in &ops {
            let goes = self.moves || (was_shown && self.saw(op));
            let goes = goes && op.state.is_open() && !op.is_dropped_unsure();
            let goes = goes && op.made_for == self.made_for;
            let Some(change) = op.change.as_ref().filter(|_| goes) else {
                continue;
            };
            let asks = change.target.is_some()
                && matches!(change.remaining(Some(&current)), Remaining::Ask(_));
            // Nobody but Aperio knows the parent it names.
            let hangs = change.target.as_ref().and_then(hangs_on).is_some();
            if self.moves || !(asks || hangs) {
                current = change.over(&current);
                laid.insert(op.id.clone());
            }
        }
        // Another list keeps the day and the deadline apart, if this one does not.
        let task = given_back(task.clone(), one_date && !self.moves);
        let own = made.own_fields(&task);
        let turn = made.turn(&task, &row, &self.then, now);
        let sent = match made.brought_up(&task, &row, &current, self.moves, turn) {
            BroughtUp::Goes(sent) => sent,
            BroughtUp::AsMade => return Ok(Up::AsMade),
            BroughtUp::TurnOver => {
                // All it wanted besides, such as you as the one who does it, may
                // have come with the save before.
                let there =
                    |field: &TaskField| *field == TaskField::Status || field.same(&row, &task);
                let done = !self.moves && own.iter().all(there);
                return Ok(Up::Stopped(if done {
                    Stopped::Done(Box::new(shown(row, &ops)))
                } else {
                    let over = "the turn of the task is over already";
                    Stopped::Fails(Error::Conflict(over.into()))
                }));
            }
            BroughtUp::TurnUnknown => {
                let moved = "the task is on another day by now";
                return Ok(Up::Stopped(Stopped::Fails(Error::Conflict(moved.into()))));
            }
        };
        self.own = own;
        // Some may have come since: what is saved from now on comes after them.
        self.note.add(laid.iter().cloned().collect());
        self.laid = laid;
        self.change = TaskChange::edit(row, given_back(Task::clone(&sent), one_date));
        Ok(Up::Goes(sent))
    }

    /// The turn it completes, as that stands once it arrived.
    fn completed_turn(&self) -> Option<Task> {
        match &self.change {
            Some(change) => change.completed_turn(),
            None => self.turn.clone(),
        }
    }

    /// Whether the task had `op` when the save was made, as it is now. What was
    /// changed since then is a wish of its own.
    fn saw(&self, op: &Operation) -> bool {
        let wish = |op: &Operation| {
            let change = op.change.clone()?;
            Some((change.target, change.fields))
        };
        let mut seen = self.seen.iter();
        seen.any(|seen| seen.id == op.id && wish(seen) == wish(op))
    }

    /// Whether `op`, which did not go out with it, stays whatever the save says about
    /// it: something you wanted does, where Aperio saves by itself.
    fn leaves(&self, op: &Operation) -> bool {
        self.by == SavedBy::Aperio && !op.by_itself
    }

    /// Whether `op` ends as the save arrives: it went out with it, or the save
    /// says something about all it wanted. Where the task is `gone`, nothing is
    /// left to want.
    fn takes(&self, op: &Operation, gone: bool) -> bool {
        if self.laid.contains(&op.id) {
            return self.saw(op);
        }
        if !gone && self.leaves(op) {
            return false;
        }
        let ends = gone && op.state.is_open();
        self.saw(op)
            && match (&op.change, &self.change) {
                (Some(_), _) if ends => true,
                (Some(old), Some(new)) => new.covers(old),
                // What this build cannot read was not shown, so only a deletion
                // leaves nothing of it to want.
                (None, Some(new)) => new.target.is_none(),
                (_, None) => false,
            }
    }

    /// The save arrived and left `row` at the provider (`None`: the task is
    /// gone).
    fn landed(&self, tx: &Connection, row: Option<&Task>) -> DbResult<()> {
        let mut ops = journal::of_item(tx, &self.account, &self.list, &self.item)?;
        ops.retain(|op| op.made_for == self.made_for);
        let takes = |op: &Operation| self.takes(op, row.is_none());
        let (mut taken, left): (Vec<_>, Vec<_>) = ops.into_iter().partition(takes);
        for mut op in left {
            if self.saw(&op) && !self.leaves(&op) {
                // It stays, but for what the save decided.
                match op.change.take().map(|change| change.less(&self.own)) {
                    Some(Some(change)) => op.set_change(change),
                    Some(None) => {
                        taken.push(op);
                        continue;
                    }
                    None => {}
                }
            }
            let gone = |after: &String| taken.iter().find(|gone| gone.id == *after);
            while let Some(gone) = op.after.as_ref().and_then(gone) {
                op.after.clone_from(&gone.after);
            }
            if let (Some(landed), Some(row)) = (&self.change, row) {
                op.starts_after(landed, row);
            }
            journal::put(tx, &op)?;
        }
        for op in &taken {
            journal::remove(tx, &op.id)?;
        }
        if self.change.as_ref().is_some_and(TaskChange::reopens) {
            turn_goes_on(tx, &self.account, &self.list, &self.item)?;
        }
        Ok(())
    }
}

/// The ids of the changes that may still arrive.
fn open_ids<C>(ops: &[Operation<C>]) -> Vec<String> {
    let open = ops.iter().filter(|op| op.state.is_open());
    open.map(|op| op.id.clone()).collect()
}

/// The right to send a change of one item. Nobody else sends one meanwhile.
pub(crate) type Turn = OwnedMutexGuard<()>;

impl Operations {
    pub fn new(
        registry: Arc<AdapterRegistry>,
        cache: Arc<CacheStore>,
        db: DbHandle,
        event_log: Arc<EventLogWriter>,
        observer: Arc<dyn CacheObserver>,
    ) -> Self {
        Self {
            registry,
            cache,
            db,
            event_log,
            observer,
            holder: uuid::Uuid::new_v4().to_string(),
            wake: Notify::new(),
            turns: Mutex::default(),
            families_change: Mutex::default(),
            runs: Mutex::default(),
            flying: Noted::default(),
            carried: Noted::default(),
            asked: Noted::default(),
            agreed: Noted::default(),
            told: Mutex::new(Some(Vec::new())),
            given_up: Mutex::default(),
            unsettled: Mutex::default(),
            done: Mutex::default(),
            meetings: tokio::sync::Mutex::default(),
        }
    }

    /// The request of the change `id` goes out from here, until the value is
    /// dropped.
    fn flight(&self, id: &str) -> Flight {
        Flight {
            id: id.to_owned(),
            made: None,
            then: Turns::default(),
            by: SavedBy::default(),
            _note: Note::take(&self.flying, vec![id.to_owned()]),
        }
    }

    /// Whether a save on its way outside the queue may take the change `id` with
    /// it.
    fn is_carried(&self, id: &str) -> bool {
        let carried = self.carried.lock().expect("carried changes poison");
        carried.contains_key(id)
    }

    /// How many saves by hand on a list may have landed without their answer.
    fn unsettled(&self, account: &str, list: &str) -> u64 {
        let unsettled = self.unsettled.lock().expect("unsettled lists poison");
        let key = (account.to_owned(), list.to_owned());
        unsettled.get(&key).copied().unwrap_or_default()
    }

    /// What saves from here did to the task `item`. Asked for after its row was
    /// read: a save that is in the row has been noted down before.
    pub(crate) fn done_to(&self, account: &str, item: &str) -> Turns {
        let done = self.done.lock().expect("task turns poison");
        let key = (account.to_owned(), native_id(item).to_owned());
        done.get(&key).cloned().unwrap_or_default()
    }

    /// Note down what a save did to the task `item`, before its row is.
    pub(crate) fn did(&self, account: &str, item: &str, note: impl FnOnce(&mut Turns)) {
        let mut done = self.done.lock().expect("task turns poison");
        let key = (account.to_owned(), native_id(item).to_owned());
        note(done.entry(key).or_default());
    }

    /// Wait until no other change of the task `id` is on its way, and send
    /// nothing else of it while the turn is held.
    pub(crate) async fn turn(&self, account: &str, id: &str) -> Turn {
        self.turn_of(Subject::Task, account, id).await
    }

    /// [`Self::turn`] for an item of `subject`.
    pub(crate) async fn turn_of(&self, subject: Subject, account: &str, id: &str) -> Turn {
        let turn = {
            let mut turns = self.turns.lock().expect("task turns poison");
            turns.retain(|_, turn| Arc::strong_count(turn) > 1);
            let item = key_of(subject, id);
            let item = whole_of(subject, &item).map_or(item.clone(), str::to_owned);
            let key = (subject, account.to_owned(), item);
            turns.entry(key).or_default().clone()
        };
        turn.lock_owned().await
    }

    /// Wait until nobody else changes the statuses of the family below the task `top`. Taken
    /// before the turn of any of its tasks.
    pub(crate) async fn family_turn(&self, account: &str, top: &str) -> Turn {
        let turn = {
            let mut turns = self.families_change.lock().expect("family turns poison");
            turns.retain(|_, turn| Arc::strong_count(turn) > 1);
            let key = (account.to_owned(), key_of(Subject::Task, top));
            turns.entry(key).or_default().clone()
        };
        turn.lock_owned().await
    }

    /// Decide what the save `next` of the task `id` does, and keep it. `before` is
    /// the task as the surface showed it, for an edit, and `by` who makes it. Where
    /// the journal cannot be used, the save goes out as ever.
    pub(crate) fn begin(
        &self,
        account: &str,
        list: &str,
        id: &str,
        next: Next<Task>,
        before: Option<&Task>,
        by: SavedBy,
    ) -> Begun {
        let next = self.as_given_back(account, next);
        match self.try_begin((account, list, id), &next, before, by) {
            Ok(begun) => {
                if matches!(begun, Begun::Waits(_) | Begun::Over) {
                    self.list_changed();
                    self.wake.notify_one();
                }
                begun
            }
            Err(err) => {
                tracing::warn!(account, %err, "a change could not be kept; it is sent at once");
                Begun::Goes(self.outside(account, list, id, next, before, by))
            }
        }
    }

    /// The save `next` of the task `id`, made from `before`, goes out outside the
    /// queue.
    pub(crate) fn outside(
        &self,
        account: &str,
        list: &str,
        id: &str,
        next: Next<Task>,
        before: Option<&Task>,
        by: SavedBy,
    ) -> OnItsWay {
        let next = self.as_given_back(account, next);
        let mut carried = self.carried_now((account, list, id), &next, before);
        carried.by = by;
        OnItsWay::Outside(Box::new(carried))
    }

    /// [`Self::carried`] as the store stands now.
    fn carried_now(
        &self,
        at: (&str, &str, &str),
        next: &Next<Task>,
        before: Option<&Task>,
    ) -> Carried {
        let carried = self
            .db
            .with_read_conn(|c| self.carried(c, at, next, before));
        let (account, list, id) = at;
        carried.unwrap_or_else(|err| {
            // They stay, and are compared with what the provider holds then.
            tracing::warn!(account, %err, "the changes a save takes with it are unreadable");
            Carried {
                account: account.to_owned(),
                list: list.to_owned(),
                item: native_id(id).to_owned(),
                unread: true,
                ..Carried::default()
            }
        })
    }

    fn carried(
        &self,
        c: &Connection,
        at: (&str, &str, &str),
        next: &Next<Task>,
        before: Option<&Task>,
    ) -> DbResult<Carried> {
        let made_for = self.account_state(c, at.0)?;
        let then = self.done_to(at.0, at.2);
        Carried::of(c, at, next, before, made_for, then, &self.carried)
    }

    /// `task`, made from `before`, goes from `list` to another one, with all that
    /// waits for it.
    pub(crate) fn moving(&self, account: &str, list: &str, task: &Task, before: &Task) -> OnItsWay {
        let next = Next::Edit(Box::new(task.clone()));
        let mut carried = self.carried_now((account, list, &task.id), &next, Some(before));
        carried.moves = true;
        OnItsWay::Outside(Box::new(carried))
    }

    /// `next` the way the account will give it back once it arrived.
    fn as_given_back(&self, account: &str, next: Next<Task>) -> Next<Task> {
        match next {
            Next::Edit(task) => {
                let one_date = self.keeps_one_date(account);
                Next::Edit(Box::new(given_back(*task, one_date)))
            }
            Next::Own(_) | Next::Delete => next,
        }
    }

    /// Whether the account keeps one date per task.
    fn keeps_one_date(&self, account: &str) -> bool {
        self.task_capabilities(account).one_task_date
    }

    /// What the account can hold of a task.
    pub(crate) fn task_capabilities(&self, account: &str) -> TaskCapabilities {
        let keeps = |c: &Connection| self.keeps_of_a_task(c, account);
        self.db.with_read_conn(keeps).unwrap_or_else(|err| {
            tracing::warn!(account, %err, "what the account keeps of a task is unknown");
            task_capabilities_for_account(self.registry.plugins(), account, &HashMap::new())
        })
    }

    /// [`Self::task_capabilities`] for one that has the store `c` already.
    fn keeps_of_a_task(&self, c: &Connection, account: &str) -> DbResult<TaskCapabilities> {
        let kind = journal::account_kind(c, account)?;
        let kinds = kind.map(|kind| (account.to_owned(), kind));
        let kinds = kinds.into_iter().collect();
        Ok(task_capabilities_for_account(
            self.registry.plugins(),
            account,
            &kinds,
        ))
    }

    /// What the account is now ([`journal::account_state`]).
    fn account_state(&self, c: &Connection, account: &str) -> DbResult<Option<String>> {
        journal::account_state(c, self.registry.plugins(), account)
    }

    fn try_begin(
        &self,
        at: (&str, &str, &str),
        next: &Next<Task>,
        before: Option<&Task>,
        by: SavedBy,
    ) -> DbResult<Begun> {
        let gated = self.told_to_wait(at.0, Subject::Task, now_ms()).is_some();
        self.db.with_immediate_tx(|tx| {
            // It may have arrived while the save waited for the store.
            if let Some(id) = new_items::stands_by_now::<Task>(tx, (at.0, at.1), at.2)? {
                return Ok(Begun::Named(id));
            }
            if let Some(begun) = self.keep(tx, at, next, before, by, gated)? {
                return Ok(begun);
            }
            let mut carried = self.carried(tx, at, next, before)?;
            carried.by = by;
            Ok(Begun::Goes(OnItsWay::Outside(Box::new(carried))))
        })
    }

    /// Keep the save `next`; `None` for one that cannot wait.
    fn keep(
        &self,
        tx: &Connection,
        (account, list, id): (&str, &str, &str),
        next: &Next<Task>,
        before: Option<&Task>,
        by: SavedBy,
        gated: bool,
    ) -> DbResult<Option<Begun>> {
        let now = now_ms();
        let item = native_id(id);
        // Without the provider's copy there is nothing to compare with later.
        let Some(row) = Task::row(tx, account, list, id)? else {
            return Ok(None);
        };
        let mut ops = journal::of_item(tx, account, list, item)?;
        if matches!(next, Next::Delete) && new_items::deleted_here(tx, &ops, false)? {
            return Ok(Some(Begun::Over));
        }
        let made_for = self.account_state(tx, account)?;
        if ops.iter().any(|op| op.cannot_be_joined(&made_for)) {
            return Ok(None);
        }
        let is_new = is_own_name(id);
        let anew = match is_new {
            true => new_items::tried_anew(&mut ops, &made_for, now),
            false => None,
        };
        let open: Vec<&Operation> = ops.iter().filter(|op| op.state.is_open()).collect();
        let current = laid(&row, &open);
        // The save names its parent as it was before this.
        let gated = gated || matches!(next, Next::Edit(task) if hangs_on(task).is_some());
        let place = (account, list);
        let before = before.map(|before| before.clone().hangs_now(tx, place, None));
        let before = before.transpose()?;
        let before = before.as_ref();
        let next = match next {
            Next::Edit(task) => {
                let task = Task::clone(task).hangs_now(tx, place, before)?;
                Next::Edit(Box::new(task))
            }
            Next::Own(_) | Next::Delete => next.clone(),
        };
        let mut made = None;
        let then = self.done_to(account, item);
        let next = match &next {
            // Nobody but you had a hand in it.
            Next::Edit(task) if is_new => {
                let edit = |before: &Task| TaskChange::edit(before.clone(), Task::clone(task));
                Next::Edit(Box::new(match before.map(edit) {
                    Some(Some(edit)) => edit.over(&current),
                    Some(None) => current.clone(),
                    None => Task::clone(task),
                }))
            }
            Next::Edit(task) => {
                made = before.map(|before| made_from(before, &row, &ops));
                let kept = made
                    .as_ref()
                    .and_then(|made| made.over(task, &row, &current));
                // Somebody else had a hand in it: the provider says what became
                // of that, where it knows versions.
                let Some((made, kept)) = made.as_ref().zip(kept) else {
                    return Ok(None);
                };
                // Nor is a turn completed that you did not see.
                if made.completes_a_turn(task, &row, &kept)
                    && made.turn(task, &row, &then, &then) != operation::Turn::Same
                {
                    return Ok(None);
                }
                Next::Edit(Box::new(kept))
            }
            Next::Own(_) | Next::Delete => next.clone(),
        };
        let Some((last, earlier)) = open.split_last() else {
            let how = Meant { by, tells: false };
            let first = self.keep_first(tx, (account, list), row, next, how, gated)?;
            return Ok(first.map(|first| match first {
                First::Waits((task, _)) => Begun::Waits(task),
                First::Goes(mut flight) => {
                    flight.made = made;
                    flight.then = then;
                    Begun::Goes(OnItsWay::Kept(flight))
                }
            }));
        };
        let keeps = matches!(next, Next::Edit(_));
        // A turn that is over at the provider takes nothing more along. Nor does the
        // check-off of one end with its task: once it arrived there is a next one. Opened
        // again behind one that may have arrived, it goes out first: only that says that no
        // next one is to come.
        let to_follow = |op: &&Operation| op.change.as_ref().is_some_and(leaves_a_next_turn);
        let says = |change: &TaskChange| {
            leaves_a_next_turn(change) || (change.reopens() && open.iter().any(to_follow))
        };
        let turned = last.is_past(&row) || (!keeps && last.change.as_ref().is_some_and(says));
        // Nor is a new task created as one whose turn is over.
        let completes = |next: &Next<Task>| matches!(next, Next::Edit(task) if completes_a_turn(task, &current));
        let turned = turned || (last.kind.is_new() && completes(&next));
        // Joined with one of yours, what Aperio does by itself would count as yours, and
        // end what you wanted and was turned away.
        let others = last.by_itself != (by == SavedBy::Aperio) && !last.is_deletion();
        let refused = |op: &Operation| op.state == OperationState::Refused && !op.by_itself;
        let apart = keeps && others && !is_new && ops.iter().any(refused);
        // What a check-off you discarded wanted and you want once more counts from the task
        // without that. All else stays as you said it over the check-off, which may have
        // arrived.
        let dropped = earlier.iter().find(|op| op.is_dropped_unsure());
        let dropped = dropped.and_then(|op| op.change.clone());
        let again = match &next {
            Next::Edit(task) => dropped.map(|dropped| dropped.wanted_by(task)),
            Next::Own(_) | Next::Delete => None,
        };
        let joins = Joins {
            made_for,
            by_itself: by == SavedBy::Aperio,
            tells: false,
            carried: self.is_carried(&last.id),
            apart: turned || apart,
            again,
        };
        if let Some(op) = &anew {
            journal::put(tx, op)?;
        }
        keep_behind(tx, &row, &open, next, joins, now)?;
        // Of a new task the row is what it is to be created as.
        let row = match is_new {
            true => Task::row(tx, account, list, id)?.unwrap_or(row),
            false => row,
        };
        let ops = journal::of_item(tx, account, list, item)?;
        Ok(Some(Begun::Waits(Box::new(shown(row, &ops)))))
    }

    /// The edit or move `task`, whose turn has come, as it goes out: over what
    /// became of the task's other changes since the save was made
    /// ([`MadeFrom::brought_up`]).
    pub(crate) fn brought_up(&self, task: Task, sent: &mut OnItsWay) -> Result<Task, Stopped> {
        let up = match sent {
            OnItsWay::Outside(carried) => {
                let one_date = self.keeps_one_date(&carried.account);
                // Nothing is saved meanwhile that could join what it takes along.
                let now = self.done_to(&carried.account, &carried.item);
                self.db
                    .with_immediate_tx(|tx| carried.brought_up(tx, &task, one_date, &now))
            }
            OnItsWay::Kept(flight) => self.kept_brought_up(&task, flight),
        };
        match up {
            Ok(Up::Goes(up)) => Ok(*up),
            Ok(Up::AsMade) => Ok(task),
            Ok(Up::Stopped(stopped)) => Err(stopped),
            Err(err) => {
                tracing::warn!(%err, "what became of a task's changes is unknown to its save");
                Ok(task)
            }
        }
    }

    fn kept_brought_up(&self, task: &Task, flight: &Flight) -> DbResult<Up> {
        let Some(made) = &flight.made else {
            return Ok(Up::AsMade);
        };
        let kept = self
            .db
            .with_read_conn(|c| journal::get::<TaskChange>(c, &flight.id))?;
        let one_date = kept.is_some_and(|op| self.keeps_one_date(&op.account));
        let task = given_back(task.clone(), one_date);
        let up = self.db.with_immediate_tx(|tx| {
            let kept = journal::get::<TaskChange>(tx, &flight.id)?;
            let Some(mut op) = kept.filter(|op| op.is_sent_by(&self.holder)) else {
                return Ok(Up::AsMade);
            };
            let row = task_row(tx, &op.account, &op.list, &op.item)?;
            let Some((change, row)) = op.change.clone().zip(row) else {
                return Ok(Up::AsMade);
            };
            let now = self.done_to(&op.account, &op.item);
            // Nothing else waited when it was made.
            let up = made.brought_up(
                &task,
                &row,
                &row,
                false,
                made.turn(&task, &row, &flight.then, &now),
            );
            let lost = now.lost_since(&flight.then);
            let up = match up {
                BroughtUp::Goes(up) if !lost => up,
                // Only the provider can say what is left of it: its list is read
                // first, and the change decided about like any that waits.
                up => {
                    // What another save from here completed is over for certain.
                    let left = match up {
                        BroughtUp::TurnOver => change.past_its_turn(&row),
                        _ => Some(change),
                    };
                    match left {
                        Some(left) => {
                            op.set_change(left);
                            op.queued = true;
                            op.rest(OperationState::Waiting, now_ms());
                            // Not this one went out, but one that may have done
                            // the same.
                            op.unsure = lost;
                            journal::put(tx, &op)?;
                        }
                        None => {
                            go_on_without(tx, &op)?;
                            journal::remove(tx, &op.id)?;
                        }
                    }
                    let ops = journal::of_item(tx, &op.account, &op.list, &op.item)?;
                    return Ok(Up::Stopped(Stopped::Done(Box::new(shown(row, &ops)))));
                }
            };
            if row != change.base && !made.clashes(&task, &row) {
                op.set_change(change.made_from(row));
                journal::put(tx, &op)?;
            }
            Ok(Up::Goes(up))
        })?;
        if matches!(up, Up::Stopped(_)) {
            self.list_changed();
            self.wake.notify_one();
        }
        Ok(up)
    }

    /// The save `sent` arrived. In one transaction the store takes `row`, the
    /// provider's answer (`None`: the task `id` is gone), what the save did or took
    /// with it ends, and what it leaves to create is kept: `Some` is to be created
    /// at once ([`Self::create`]), before the turn of the save ends.
    pub(crate) fn saved(
        &self,
        account: &str,
        list: &str,
        id: &str,
        row: Option<&Task>,
        sent: OnItsWay,
    ) -> Option<NextTurn> {
        let now = now_ms();
        // One that is kept says it itself ([`Self::what_follows`]).
        let completed = match &sent {
            OnItsWay::Outside(carried) => carried.completed_turn(),
            OnItsWay::Kept(_) => None,
        };
        let completed = completed.filter(|_| !self.is_device_account(account));
        let held = self.told_to_wait(account, Subject::Task, now).is_some();
        let mut is_known = true;
        let done = self.cache.changing_tasks(account, list, |tx| {
            let mut created = false;
            // Whoever took it for lost meanwhile need not look any more.
            let kept = match &sent {
                OnItsWay::Kept(flight) => {
                    journal::get(tx, &flight.id)?.filter(|op| op.state.is_open())
                }
                OnItsWay::Outside(_) => None,
            };
            let made_for = match &sent {
                OnItsWay::Kept(_) => kept.as_ref().map(|op| &op.made_for),
                OnItsWay::Outside(carried) => (!carried.unread).then_some(&carried.made_for),
            };
            // Another server by now, where the same ids name something else.
            let another = match made_for {
                Some(made_for) => *made_for != self.account_state(tx, account)?,
                None => false,
            };
            if !another {
                let change = match &sent {
                    OnItsWay::Kept(_) => kept.as_ref().and_then(|op| op.change.as_ref()),
                    OnItsWay::Outside(carried) => carried.change.as_ref(),
                };
                if let Some((change, row)) = change.zip(row) {
                    self.did(account, id, |done| done.arrived(change, row));
                }
                created = created_after_all(tx, (account, list, id), row.is_none(), now)?;
                // One that was only just created may go by another id once its list was read, and
                // a row kept under this one would stay beside it.
                is_known = match &sent {
                    OnItsWay::Outside(sent) if !sent.known && !sent.unread => {
                        task_row(tx, account, list, id)?.is_some()
                    }
                    _ => true,
                };
                if is_known || row.is_none() {
                    put_or_drop(tx, account, list, id, row)?;
                }
                clear_lane(tx, account, Some(Family::Tasks))?;
            }
            let is_listed = |tx: &Connection| -> DbResult<bool> {
                let item = native_id(id);
                let mut ops = journal::of_item(tx, account, list, item)?;
                ops.append(&mut journal::to_create(tx, account, list, item)?);
                Ok(ops.iter().any(|op| op.queued))
            };
            let waited = is_listed(tx)?;
            let next = match (&sent, kept) {
                (OnItsWay::Kept(_), Some(op)) => {
                    let next = match another {
                        false => self.what_follows(tx, &op, held, now)?,
                        true => None,
                    };
                    landed(tx, op, row, now)?;
                    next
                }
                (OnItsWay::Kept(_), None) => None,
                (OnItsWay::Outside(carried), _) => {
                    carried.landed(tx, row)?;
                    match &completed {
                        Some(completed) if !another => {
                            self.turn_over(tx, account, completed.clone(), held, now)?
                        }
                        _ => None,
                    }
                }
            };
            Ok((created || waited || is_listed(tx)?, next))
        });
        let next = match done {
            Ok((waited, next)) => {
                if waited {
                    self.list_changed();
                }
                if !is_known {
                    let _ = self.cache.invalidate(account, SyncScope::Tasks, list);
                }
                next
            }
            Err(err) => {
                tracing::warn!(account, %err, "a saved task could not be kept; its list is read again");
                let next = completed.and_then(|task| self.turn_over_unkept(account, task));
                let _ = self.cache.invalidate(account, SyncScope::Tasks, list);
                next
            }
        };
        self.wake.notify_one();
        next
    }

    /// The save `sent` failed with `err`. `Some`, the task as it is shown from
    /// here on, where it waits now; `None` where it failed as ever. One turned away
    /// that nobody is told of ([`SavedBy::is_told`]) is in the list then.
    pub(crate) fn failed(&self, sent: OnItsWay, err: &Error) -> Option<Task> {
        let unsure = err.landed() != Landed::Never;
        let flight = match sent {
            OnItsWay::Kept(flight) => flight,
            OnItsWay::Outside(carried) => {
                if unsure {
                    self.unsettle(&carried.account, &carried.list);
                    let change = carried.change.as_ref();
                    if carried.moves || change.is_some_and(TaskChange::completes_a_turn) {
                        self.did(&carried.account, &carried.item, Turns::lost);
                    }
                }
                self.drop_taken_back(&carried);
                if !carried.by.is_told() {
                    self.keep_refused(&carried, err);
                }
                return None;
            }
        };
        let now = now_ms();
        let mut refused = None;
        let waits = self.db.with_immediate_tx(|tx| {
            let Some(op) = journal::get(tx, &flight.id)?.filter(|op| op.state.is_open()) else {
                return Ok(None);
            };
            let (account, list, item) = (op.account.clone(), op.list.clone(), op.item.clone());
            if unsure {
                self.unsettle(&account, &list);
            }
            // Another running Aperio may have taken it for lost: it still waits.
            if op.is_sent_by(&self.holder) {
                let stays = !flight.by.is_told() || Task::is_looked_up(tx, &op, err)?;
                if !can_wait(op.kind, err) && !stays {
                    go_on_without(tx, &op)?;
                    journal::remove(tx, &op.id)?;
                    return Ok(None);
                }
                if self.settle(tx, op, err, now)? == StepOutcome::Refused {
                    refused = Some((account, list));
                    return Ok(None);
                }
            }
            let Some(row) = task_row(tx, &account, &list, &item)? else {
                return Ok(None);
            };
            let ops = journal::of_item(tx, &account, &list, &item)?;
            Ok(Some(shown(row, &ops)))
        });
        let waits = waits.unwrap_or_else(|kept| {
            tracing::warn!(err = %kept, "a failed save could not be kept; it says so");
            None
        });
        match refused {
            // Its task says so from here on.
            Some((account, list)) => self.changed(Subject::Task, &account, &list),
            None => self.list_changed(),
        }
        self.wake.notify_one();
        waits
    }

    /// The save `carried`, made outside the queue, was turned away with `err`, all of
    /// it or what is missing, and nobody is told of it: the list says so. Not for the
    /// phone's own reminders, which nothing waits for.
    fn keep_refused(&self, carried: &Carried, err: &Error) {
        let (account, list) = (&carried.account, &carried.list);
        let refused = step_outcome(OperationKind::EditTask, err) == StepOutcome::Refused;
        if err.landed() != Landed::Never && !refused {
            // Whether it arrived is seen once the list was read again.
            return;
        }
        // What waits says itself what becomes of it.
        let own = |field: &TaskField| carried.laid.is_empty() || carried.own.contains(field);
        let change = carried.change.clone().and_then(|change| {
            let others: Vec<_> = change.fields.iter().copied().filter(|f| !own(f)).collect();
            change.less(&others)
        });
        // The turn it completes is over, and says itself what comes of that.
        let change = change.and_then(|change| {
            let turned = err.status_landed() && change.completes_a_turn();
            let base = change.base.clone();
            match turned {
                true => change.past_its_turn(&base),
                false => Some(change),
            }
        });
        let Some(change) = change.filter(|_| !self.is_device_account(account)) else {
            return;
        };
        let now = now_ms();
        let mut op = Operation::new(account, list, &carried.item, change, now);
        op.made_for.clone_from(&carried.made_for);
        op.by_itself = carried.by == SavedBy::Aperio;
        op.last_error = Some(kept_error(err));
        let kept = self.db.with_immediate_tx(|tx| {
            refuse(tx, &mut op, now)?;
            journal::put(tx, &op)
        });
        match kept {
            Ok(()) => self.changed(Subject::Task, account, list),
            Err(err) => tracing::warn!(account, %err, "a refused save is not in the list"),
        }
    }

    /// The save `carried` failed, so no deletion you took back meanwhile went out
    /// with it. One that was never sent itself is over, without a look at the list.
    fn drop_taken_back(&self, carried: &Carried) {
        let (account, list, item) = (&carried.account, &carried.list, &carried.item);
        let dropped = self.db.with_immediate_tx(|tx| {
            let ops = journal::of_item(tx, account, list, item)?;
            let unsent = |op: &&Operation| op.state == OperationState::Waiting && !op.unsure;
            let mut dropped = false;
            for op in ops.iter().filter(unsent) {
                dropped |= taken_back(tx, op)?;
            }
            Ok::<_, DbError>(dropped)
        });
        match dropped {
            Ok(true) => self.changed(Subject::Task, account, list),
            Ok(false) => {}
            // It is dropped once the list was read.
            Err(err) => tracing::warn!(account, %err, "a deletion taken back stays in the list"),
        }
    }

    /// The turn of the deletion `sent` has come. `Some`, the task as it is shown,
    /// where you took it back meanwhile: it is not sent, and what you saved since
    /// goes on without it.
    pub(crate) fn kept_after_all(&self, sent: &OnItsWay) -> Option<Task> {
        let OnItsWay::Kept(flight) = sent else {
            return None;
        };
        let kept = self.db.with_immediate_tx(|tx| {
            let op = journal::get::<TaskChange>(tx, &flight.id)?;
            let Some(op) = op.filter(|op| op.is_sent_by(&self.holder)) else {
                return Ok(None);
            };
            let row = task_row(tx, &op.account, &op.list, &op.item)?;
            let Some(row) = row.filter(|_| op.taken_back) else {
                return Ok(None);
            };
            taken_back(tx, &op)?;
            let ops = journal::of_item(tx, &op.account, &op.list, &op.item)?;
            Ok(Some(shown(row, &ops)))
        });
        let kept = kept.unwrap_or_else(|err| {
            tracing::warn!(%err, "whether a deletion was taken back is unknown; it is sent");
            None
        });
        if kept.is_some() {
            self.list_changed();
            self.wake.notify_one();
        }
        kept
    }

    /// What the failure `err` makes of the change `op` that was sent.
    fn settle<T: Waits>(
        &self,
        tx: &Connection,
        mut op: Operation<Change<T>>,
        err: &Error,
        now: i64,
    ) -> DbResult<StepOutcome> {
        // What stands in part may stand now, as may what an earlier request got no answer to.
        op.unsure |= op.kind.is_new() && err.landed() == Landed::Partly;
        // It waits for its provider then, which is no failure of its own.
        let waits = op.kind.is_new() && (err.waits_for_provider() || op.got_no_answer(err));
        let outcome = match step_outcome(op.kind, err) {
            StepOutcome::Refused if T::is_looked_up(tx, &op, err)? => StepOutcome::Unsure,
            // It is read whether what was to be finished is gone.
            StepOutcome::Refused if op.unfinished && err.class() == ErrorClass::NotFound => {
                StepOutcome::Unsure
            }
            StepOutcome::Unsure if op.unfinished && !waits && op.failures + 1 >= GOES_ON => {
                StepOutcome::Refused
            }
            outcome => outcome,
        };
        op.last_error = Some(kept_error(err));
        op.queued = true;
        split::cut_waits_too(tx, &op.id)?;
        if op.made_for != self.account_state(tx, &op.account)? {
            // The server before said so. The one the account has now neither waits
            // for that, nor gets the change unasked.
            op.unsure |= err.landed() != Landed::Never;
            if !taken_back(tx, &op)? {
                op.ask(now);
                journal::put(tx, &op)?;
            }
            return Ok(outcome);
        }
        match outcome {
            StepOutcome::Held(_) => {
                hold_lane(tx, &op.account, T::SUBJECT, err, now)?;
                op.rest(OperationState::Waiting, now);
            }
            StepOutcome::Unsure => {
                op.rest(OperationState::Waiting, now);
                op.unsure = true;
                match (waits, err.wait_busy()) {
                    (false, _) => op.stand_back(now),
                    // Its account holds for as long as its provider asked.
                    (true, Some(_)) => {
                        op.pause = Some(pause_until(now, pause_after(op.failures.max(1))));
                    }
                    (true, None) => op.wait_longer(now),
                }
            }
            StepOutcome::Outdated => {
                clear_lane(tx, &op.account, Some(family(T::SUBJECT)))?;
                op.rest(OperationState::Waiting, now);
                op.outdated = true;
            }
            // A failure is never `Landed` but for a deletion of what is gone, which
            // the caller takes for done.
            StepOutcome::Refused | StepOutcome::Landed => {
                clear_lane(tx, &op.account, Some(family(T::SUBJECT)))?;
                // Its provider did not know its key, and has now turned it down under it. One
                // that says the key is taken may mean what the lost request made.
                let taken = err.refusal() == Some(WriteRefusal::UidTaken);
                if op.kind.is_new() && err.landed() == Landed::Never && !taken {
                    op.unsure = false;
                }
                if op.kind.is_new() && taken_back(tx, &op)? {
                    return Ok(outcome);
                }
                T::refused(self, tx, &mut op, err, now)?;
                give_up(tx, &mut op, now)?;
            }
        }
        // Unsure, a deletion you took back stays until the list was read.
        if outcome == StepOutcome::Unsure || !taken_back(tx, &op)? {
            journal::put(tx, &op)?;
        }
        Ok(outcome)
    }

    /// A save by hand on `list` may have landed: what a run read of it before is
    /// no longer sure.
    fn unsettle(&self, account: &str, list: &str) {
        let mut unsettled = self.unsettled.lock().expect("unsettled lists poison");
        let key = (account.to_owned(), list.to_owned());
        *unsettled.entry(key).or_default() += 1;
    }

    /// A change of an item of `list` stands somewhere else now.
    fn changed(&self, subject: Subject, account: &str, list: &str) {
        self.list_changed();
        self.tell(subject, account, list);
    }

    /// The containers (account and list) of what is not shown because of the change `op`
    /// ([`replaced::places_of`]). Asked for before a step of that change, which may end it.
    fn places_it_takes(&self, op: &str) -> Vec<(String, String)> {
        let places = self.db.with_read_conn(|c| {
            let mut places = replaced::places_of(c, op)?;
            places.extend(split::other_place(c, op)?);
            Ok::<_, DbError>(places)
        });
        places.unwrap_or_else(|err| {
            tracing::warn!(%err, "what a new item replaces could not be read");
            Vec::new()
        })
    }

    /// Something was done with a new item: what it takes the place of, in the containers
    /// `places` ([`Self::places_it_takes`]), is another one now, or its deletion waits.
    fn changed_there(&self, subject: Subject, places: Vec<(String, String)>) {
        if places.is_empty() {
            return;
        }
        self.originals_here_go();
        for (account, list) in places {
            self.changed(subject, &account, &list);
        }
        self.wake.notify_one();
    }

    /// Delete what is of this device and whose copy stands in another account by now. Aperio
    /// may end between the two, so it is looked for at each start as well.
    pub(crate) fn originals_here_go(&self) {
        let due = match self.db.with_read_conn(replaced::due_here) {
            Ok(due) => due,
            Err(err) => {
                tracing::warn!(%err, "what was moved from this device could not be looked for");
                return;
            }
        };
        let local = LocalAdapter::new(self.db.shared());
        for it in due {
            let deleted = match it.subject {
                Subject::Event => self.event_here_goes(&local, (&it.list, &it.item)),
                // Contacts are not on the sync log.
                Subject::Contact => match local.delete_contact_sync(&it.item) {
                    Err(Error::NotFound(_)) => Ok(()),
                    deleted => deleted,
                },
                _ => match delete_original_here(&local, &self.event_log, &it.item) {
                    // Aperio may have ended before it told the other devices.
                    Err(Error::NotFound(_)) => {
                        let id = it.item.clone();
                        self.event_log
                            .append(SyncEvent::TaskDeleted(IdPayload { id }));
                        Ok(())
                    }
                    deleted => deleted,
                },
            };
            if let Err(err) = deleted {
                tracing::warn!(%err, "what was moved from this device could not be deleted");
                continue;
            }
            let over = self.db.with_immediate_tx(|tx| replaced::is_over(tx, it.id));
            if let Err(err) = over {
                tracing::warn!(%err, "what was moved from this device is looked for once more");
            }
            self.changed(it.subject, LOCAL_ID, &it.list);
        }
    }

    /// Delete the event `id` of this device, whose copy stands elsewhere, with what was
    /// tied to it here. Aperio may have ended before it told the other devices.
    fn event_here_goes(
        &self,
        local: &LocalAdapter,
        (calendar, id): (&str, &str),
    ) -> cal_core::Result<()> {
        match local.delete_event_sync(id) {
            Ok(()) | Err(Error::NotFound(_)) => {}
            Err(err) => return Err(err),
        }
        let gone = IdPayload { id: id.to_owned() };
        self.event_log.append(SyncEvent::EventDeleted(gone));
        EventLinks::new(&self.db, &self.event_log).forget(calendar, id);
        forget_colour(&self.db.shared(), id);
        Ok(())
    }

    /// The item `id` of the container `place` (account and list), which is about to be moved,
    /// as its store has it.
    pub(crate) fn original<T: Waits>(&self, place: (&str, &str), id: &str) -> Option<T> {
        let row = self.db.with_read_conn(|c| T::original_now(c, place, id));
        row.unwrap_or_else(|err| {
            tracing::warn!(%err, "an item that is moved could not be read");
            None
        })
    }

    /// The contact `seen` of `place` was read again by itself, and is `now`. The cache follows:
    /// against an older row a field somebody added since would count as one taken away.
    pub(crate) fn was_read_again(&self, place: (&str, &str), seen: &Contact, now: &Contact) {
        let (account, list) = place;
        let follows = self.db.with_immediate_tx(|tx| {
            let row = contact_row(tx, account, list, &seen.id)?;
            if row.as_ref() == Some(seen) && seen != now {
                drop_contact(tx, account, list, &seen.id)?;
                put_contact(tx, account, list, now)?;
            }
            Ok::<_, DbError>(())
        });
        if let Err(err) = follows {
            tracing::warn!(%err, "a contact read again is not in the cache");
        }
    }

    /// The copy of `it` stands elsewhere. Whether `it` is deleted later, with what is below it
    /// and still to be created there.
    pub(crate) fn goes_with_one_below<T: Waits>(&self, it: &Replaces<'_, T>) -> bool {
        let left = self.db.with_immediate_tx(|tx| {
            let made_for = self.account_state(tx, it.account)?;
            replaced::is_left_to_one_below(tx, it, made_for)
        });
        let left = left.unwrap_or_else(|err| {
            tracing::warn!(%err, "what is below a moved item is unknown");
            false
        });
        if left {
            self.changed(T::SUBJECT, it.account, it.list);
        }
        left
    }

    /// Whether the item `id` of the container is not shown there any more: one that waits
    /// elsewhere takes its place.
    pub(crate) fn is_moved_away<T: Waits>(&self, account: &str, list: &str, id: &str) -> bool {
        self.moves::<T>((account, list), id, replaced::gives_way)
    }

    /// Whether the item `id` of the container is being moved for somebody who waits for the
    /// answer, or did before Aperio ended ([`replaced::is_being_moved`]).
    pub(crate) fn is_being_moved<T: Waits>(&self, account: &str, list: &str, id: &str) -> bool {
        self.moves::<T>((account, list), id, replaced::is_being_moved)
    }

    fn moves<T: Waits>(
        &self,
        place: (&str, &str),
        id: &str,
        asked: impl FnOnce(&Connection, (&str, &str), &str) -> DbResult<bool>,
    ) -> bool {
        let asked = |c: &Connection| asked(c, place, &T::key(c, place, id)?);
        self.db.with_read_conn(asked).unwrap_or_else(|err| {
            tracing::warn!(account = place.0, %err, "whether an item was moved away is unknown");
            false
        })
    }

    /// Whether nothing of the change `id` is left to send: it arrived.
    pub(crate) fn has_arrived(&self, id: &str) -> bool {
        let op = self
            .db
            .with_read_conn(|c| journal::get::<journal::AnyChange>(c, id));
        op.is_ok_and(|op| op.is_none_or(|op| op.state == OperationState::Landed))
    }

    /// The reminders of tasks that Aperio keeps itself.
    fn task_reminders(&self) -> TaskReminders<'_> {
        TaskReminders {
            db: &self.db,
            event_log: &self.event_log,
        }
    }

    /// The list of the pending changes shows something else now.
    fn list_changed(&self) {
        links::follow(&self.db, &self.event_log);
        self.task_reminders().follow();
        self.meetings_follow();
        if let Some(holds) = self.holds() {
            *self.told.lock().expect("told accounts poison") = Some(holds);
        }
        self.observer.pending_changed();
    }

    /// Tell the list where the accounts are held by something else than it was told
    /// last. That comes about without a change having moved: another call met the
    /// busy provider, or a read ended a pause.
    fn tell_holds(&self) {
        let holds = self.holds();
        let told = self.told.lock().expect("told accounts poison").clone();
        if holds.is_some() && holds != told {
            self.list_changed();
        }
    }

    /// How long the calls for `subject` leave the account alone: as its provider
    /// asked, or by themselves where it was busy with them alone and named no time.
    /// Not to be asked while the store is read: it takes a reader itself.
    fn told_to_wait(&self, account: &str, subject: Subject, now: i64) -> Option<Duration> {
        let family = family(subject);
        let named = self.cache.held_family(account, family);
        let named = named.and_then(|(_, entry)| entry.left(now));
        let scope = GateScope::Family(family);
        let own = self
            .db
            .with_read_conn(|c| journal::lane_of(c, account, scope));
        let own = own.unwrap_or_else(|err| {
            tracing::warn!(account, %err, "how long the changes stand back is unknown");
            journal::Lane::default()
        });
        named.max(own.pause.and_then(|pause| pause.at(now).left(now)))
    }

    /// An account is gone, and its changes with it: they were given up where its row
    /// was deleted.
    pub fn account_gone(&self) {
        self.more_given_up();
        self.list_changed();
        self.look_again();
    }

    /// What other devices did was brought in. An account may be gone with it,
    /// whether this device had an adapter for it or not.
    pub fn accounts_synced(&self) {
        if self.more_given_up() {
            self.list_changed();
            self.look_again();
        } else {
            self.tell_holds();
        }
    }

    /// Whether changes were given up since this was last asked. Not all of them are
    /// news: of one turned away before you were told then.
    fn more_given_up(&self) -> bool {
        let now = match self.db.with_read_conn(journal::every) {
            Ok(ops) => ops
                .into_iter()
                .filter(|op| op.state == OperationState::GivenUp)
                .map(|op| op.id)
                .collect(),
            Err(err) => {
                tracing::warn!(%err, "whether changes were given up is unknown");
                return false;
            }
        };
        let mut known = self.given_up.lock().expect("given up changes poison");
        let more = !known.is_superset(&now);
        *known = now;
        more
    }

    /// The items of `list` show something else now.
    pub(crate) fn tell(&self, subject: Subject, account: &str, list: &str) {
        self.observer.cache_updated(&CacheUpdatedPayload {
            scope: scope_of(subject).as_str().to_owned(),
            account_id: account.to_owned(),
            container_id: list.to_owned(),
        });
    }
}

/// `task` the way an account gives it back that keeps one date per task, or not.
fn given_back(task: Task, one_date: bool) -> Task {
    if one_date {
        on_one_date(task)
    } else {
        task
    }
}

/// What a save was made from: `before`, the task as the surface showed it, over
/// `row`, the one the store has, and its changes `ops`.
fn made_from(before: &Task, row: &Task, ops: &[Operation]) -> MadeFrom {
    // One you discarded counts as well: an editor opened before showed it.
    let waiting = ops.iter().filter(|op| op.state.is_open());
    let waiting = waiting.filter_map(|op| op.change.as_ref());
    MadeFrom::new(before.clone(), row, waiting)
}

/// The provider has `row` now (`None`: the item `id` is gone).
fn put_or_drop<T: Waits>(
    tx: &Connection,
    account: &str,
    list: &str,
    id: &str,
    row: Option<&T>,
) -> DbResult<()> {
    match row {
        Some(row) => row.put_row(tx, account, list, id),
        None => T::drop_row(tx, account, list, id),
    }
}

/// The change `op` arrived and left `row` at the provider (`None`: the item is
/// gone, or was only just created). One you saw waiting stays in the list, with
/// the provider's answer. What a completed turn left to create is no news: you
/// were told of the check-off.
fn landed<T: Waits>(
    tx: &Connection,
    mut op: Operation<Change<T>>,
    row: Option<&T>,
    now: i64,
) -> DbResult<()> {
    if !op.kind.is_of_a_turn() {
        others_go_on(tx, &op, row)?;
    }
    let change = op.change.clone();
    let (account, list, item) = (op.account.clone(), op.list.clone(), op.item.clone());
    if op.queued {
        op.rest(OperationState::Landed, now);
        op.announced = op.kind.is_of_a_turn();
        op.last_error = T::left_out(tx, &op)?.as_ref().map(kept_error);
        let sent = op.change.as_mut().and_then(|change| change.target.as_mut());
        if let (Some(sent), Some(answer)) = (sent, row) {
            sent.keep_said(answer);
        }
        journal::put(tx, &op)?;
        journal::trim_arrived(tx)?;
    } else {
        journal::remove(tx, &op.id)?;
    }
    match change {
        Some(change) => {
            let item = (account.as_str(), list.as_str(), item.as_str());
            if change.target.is_none() {
                T::is_gone(tx, item, now)?;
            }
            parts_go_on(tx, item, &change)?;
            replaced::starts_after(tx, item, &change, row)
        }
        None => Ok(()),
    }
}

/// The change `op` arrived and left `row` at the provider: the one after it starts
/// from there, and the older ones that were turned away end where it says something
/// about them ([`older_end`]).
fn others_go_on<T: Waits>(
    tx: &Connection,
    op: &Operation<Change<T>>,
    row: Option<&T>,
) -> DbResult<()> {
    if let Some(mut next) = journal::follower::<Change<T>>(tx, &op.id)? {
        next.after.clone_from(&op.after);
        if let (Some(change), Some(row)) = (&op.change, row) {
            next.starts_after(change, row);
        }
        journal::put(tx, &next)?;
    }
    if let Some(change) = &op.change {
        older_end(tx, op, change, row)?;
    }
    T::passed(tx, op)
}

/// `landed`, a change of `item`, arrived: the changes of its parts start from what those
/// are now, and those of the ones it took along are over.
fn parts_go_on<T: Waits>(
    tx: &Connection,
    (account, list, item): (&str, &str, &str),
    landed: &Change<T>,
) -> DbResult<()> {
    let mut parts = T::of_parts(tx, account, list, item)?;
    parts.retain(|part| part.state != OperationState::Landed);
    for mut part in parts {
        if T::takes_along(landed, &part.item) {
            journal::remove(tx, &part.id)?;
        } else if part.state.is_open() {
            if let Some(row) = T::row(tx, account, list, &part.item)? {
                part.starts_after(landed, &row);
                journal::put(tx, &part)?;
            }
        }
    }
    Ok(())
}

/// Whether the change `one` can wait beside `other` ([`Waits::goes_beside`]).
fn go_beside<T: Waits>(one: &Change<T>, other: &Change<T>) -> bool {
    let target = other.target.as_ref();
    target.is_none_or(|target| T::goes_beside(one, (target, &other.fields)))
}

/// `change` without what `new`, which cannot wait beside it, says as well.
fn without_said<T: Waits>(change: Change<T>, new: &Change<T>) -> Option<Change<T>> {
    let mut said = new.fields.clone();
    said.retain(|field| {
        let fields = vec![*field];
        let new = new.clone();
        go_beside(&change, &Change { fields, ..new })
    });
    change.less(&said)
}

/// Of the change `op`, `new` arrived and left `row` at the provider: what that says
/// something about is over in the older ones of its item that were turned away.
/// Something you wanted stays, where Aperio made `op` by itself, until its item is
/// gone. So does what could not wait beside the other ([`Waits::goes_beside`]): as it
/// was made for the item before that, you are asked once it is tried anew.
fn older_end<T: Waits>(
    tx: &Connection,
    op: &Operation<Change<T>>,
    new: &Change<T>,
    row: Option<&T>,
) -> DbResult<()> {
    let ops = journal::of_item::<Change<T>>(tx, &op.account, &op.list, &op.item)?;
    let older = ops.into_iter().take_while(|old| old.id != op.id);
    for mut old in older.filter(|old| old.state == OperationState::Refused) {
        if old.split == Some(SplitPart::Waits) {
            // It goes with the new part, which is still in the list.
            continue;
        }
        if new.target.is_none() {
            journal::remove(tx, &old.id)?;
            continue;
        }
        let Some(change) = old.change.clone() else {
            continue;
        };
        let is_beside = go_beside(&change, new);
        let left = if op.by_itself && !old.by_itself {
            Some(change)
        } else if is_beside {
            change.less(&new.fields)
        } else {
            without_said(change, new)
                .filter(|left| !matches!(left.remaining(row), Remaining::Nothing))
        };
        let Some(left) = left else {
            journal::remove(tx, &old.id)?;
            continue;
        };
        old.set_change(left);
        if let Some(row) = row.filter(|_| is_beside) {
            old.starts_after(new, row);
        }
        journal::put(tx, &old)?;
    }
    Ok(())
}

/// The turn `op` completes is over at the provider, which has `row`, and it still
/// wants `left`. The change after it starts from there, and the older ones that were
/// turned away end with the turn: once `left` arrived, that says nothing of it any
/// more.
fn turn_ended(tx: &Connection, op: &mut Operation, row: &Task, left: TaskChange) -> DbResult<()> {
    if let Some(whole) = &op.change {
        if let Some(mut next) = journal::follower(tx, &op.id)? {
            next.starts_after(whole, row);
            journal::put(tx, &next)?;
        }
        older_end(tx, op, whole, Some(row))?;
    }
    op.set_change(left);
    Ok(())
}

/// [`new_items::arrived_after_all`] for the task `id`; looked for later, one that was
/// completed would come back as well. Nor is the next turn of a task to come that stood
/// open again.
fn created_after_all(
    tx: &Connection,
    (account, list, id): (&str, &str, &str),
    gone: bool,
    now: i64,
) -> DbResult<bool> {
    let mut arrived = new_items::arrived_after_all::<Task>(tx, (account, list, id), gone, now)?;
    if let Some(row) = task_row(tx, account, list, id)? {
        let ops = journal::open_of(tx, account)?.into_iter();
        let ops = ops.filter_map(AnyOperation::of_a_task);
        for mut op in ops.filter(|op| op.list == list && op.unsure) {
            let change = op.change.as_ref().filter(|_| op.kind.is_of_a_turn());
            let is_it = |change: &TaskChange| {
                let created = change.target.as_ref();
                created.is_some_and(|created| stands_already(&change.base, created, [&row]))
            };
            if change.is_some_and(is_it) {
                op.unsure = false;
                landed(tx, op, None, now)?;
                arrived = true;
            }
        }
    }
    Ok(arrived)
}

/// Whether the change `change` leaves the task it completes where it is, with a
/// next turn beside it.
fn leaves_a_next_turn(change: &TaskChange) -> bool {
    let rule = |task: Task| task.recurrence;
    let rule = change.completed_turn().and_then(rule);
    rule.is_some_and(|rule| recurrence_needs_extras(&rule))
}

/// A completed task was opened again: what its completion left to create is not to
/// come. One whose request went out may stand, and that is looked up.
fn turn_goes_on(tx: &Connection, account: &str, list: &str, item: &str) -> DbResult<()> {
    for op in journal::to_create(tx, account, list, item)? {
        if op.state != OperationState::Sending && !op.unsure {
            journal::remove(tx, &op.id)?;
        }
    }
    Ok(())
}

/// `op` will not arrive. What went out ahead of it goes again, or you are asked about that
/// ([`Waits::is_off`]); otherwise it was turned away.
fn give_up<T: Waits>(tx: &Connection, op: &mut Operation<Change<T>>, now: i64) -> DbResult<()> {
    match T::is_off(tx, op, false, now)? {
        true => Ok(()),
        false => refuse(tx, op, now),
    }
}

/// `op` was turned away for good. The change after it goes on without it, and one
/// turned away before that it stands for ends: made every morning, the same change
/// would fill the list. What Aperio makes by itself is said once, not every time.
fn refuse<T: Waits>(tx: &Connection, op: &mut Operation<Change<T>>, now: i64) -> DbResult<()> {
    match op.kind.is_new() {
        // It is looked for as it was sent, and the others wait for that. A series it is the
        // new part of is whole until it is found.
        true if op.may_stand() => split::new_part_refused(tx, &op.id, now)?,
        // There is nothing the others could be made to.
        true => {
            new_items::takes_in_the_rest(tx, op)?;
            split::new_part_refused(tx, &op.id, now)?;
        }
        false => go_on_without(tx, op)?,
    }
    op.turned_away(now);
    let ops = journal::of_item::<Change<T>>(tx, &op.account, &op.list, &op.item)?;
    let older = ops.iter().take_while(|old| old.id != op.id);
    let refused = older.filter(|old| old.state == OperationState::Refused);
    // The cut of a series goes with its new part, which is still in the list.
    let mut refused = refused.filter(|old| old.split != Some(SplitPart::Waits));
    let over: Vec<_> = refused.by_ref().filter(|old| op.stands_for(old)).collect();
    for old in over {
        journal::remove(tx, &old.id)?;
        op.announced |= op.by_itself && old.announced;
    }
    Ok(())
}

/// `given_up` will not arrive any more: the change after it need not wait for
/// it, but for what `given_up` itself waited for, and those behind that were not made
/// over what it wanted, as far as nothing between says it anew. Nor do the changes of its
/// item's parts wait for it.
fn go_on_without<T: Waits>(tx: &Connection, given_up: &Operation<Change<T>>) -> DbResult<()> {
    let set_without = |mut op: Operation<Change<T>>, before: Option<&Change<T>>| {
        if let (Some(change), Some(before)) = (op.change.clone(), before) {
            op.set_change(change.without(before));
        }
        journal::put(tx, &op)
    };
    let parts = T::of_parts(tx, &given_up.account, &given_up.list, &given_up.item)?;
    for part in parts.into_iter().filter(|part| part.state.is_open()) {
        set_without(part, given_up.change.as_ref())?;
    }
    let mut before = given_up.change.clone();
    let mut last = given_up.id.clone();
    while let Some(mut next) = journal::follower::<Change<T>>(tx, &last)? {
        if next.after.as_ref() == Some(&given_up.id) {
            next.after.clone_from(&given_up.after);
        }
        last.clone_from(&next.id);
        let says = next
            .change
            .as_ref()
            .map_or(Vec::new(), |next| next.fields.clone());
        set_without(next, before.as_ref())?;
        if let Some(before) = &mut before {
            before.fields.retain(|field| !says.contains(field));
        }
    }
    Ok(())
}

/// You keep the item after all: the deletions among its changes `open` are taken
/// back. Whether one of them arrived is seen once the list was read again; none is
/// sent once more to find out, nor asks you any longer.
fn take_back<C: Kept + Clone>(tx: &Connection, open: &[&Operation<C>], now: i64) -> DbResult<()> {
    let deletions = open.iter().filter(|op| op.is_deletion());
    for op in deletions.filter(|op| !op.taken_back) {
        let mut op = Operation::<C>::clone(op);
        op.taken_back = true;
        if op.state == OperationState::Question {
            op.rest(OperationState::Waiting, now);
        }
        journal::put(tx, &op)?;
    }
    Ok(())
}

/// Whether `op` is a change you took back, or creates what you deleted since. It is
/// dropped then: it did not arrive, or is not to be looked for any more, and what you
/// saved since goes on without it. Something new that may stand is looked for all the
/// same: it is to be deleted there.
fn taken_back<T: Waits>(tx: &Connection, op: &Operation<Change<T>>) -> DbResult<bool> {
    if op.kind.is_new() {
        return Ok(!op.may_stand() && new_items::drop_new_if_over(tx, op)?);
    }
    if op.taken_back {
        go_on_without(tx, op)?;
        journal::remove(tx, &op.id)?;
    }
    Ok(op.taken_back)
}

/// `err` met a change made to `subject`, and would meet every other of the account,
/// or every other of that family where the provider is busy with it alone: these
/// wait, for the time the provider named (the account gate holds that) or for
/// Aperio's own pause, which grows with every failure that did not fall into the
/// last one. A pause for another reason is over: the provider that answers now is
/// reached again.
fn hold_lane(
    tx: &Connection,
    account: &str,
    subject: Subject,
    err: &Error,
    now: i64,
) -> DbResult<()> {
    let scope = held_by(err, subject);
    if scope != GateScope::Account {
        let all = journal::lane(tx, account)?;
        if all.hold().is_some_and(|reason| reason != Hold::Busy) {
            let over = journal::Lane {
                paused: all.paused,
                ..journal::Lane::default()
            };
            journal::put_lane(tx, account, &over)?;
        }
    }
    let mut lane = journal::lane_of(tx, account, scope)?;
    let (before, reason) = (lane.hold(), hold(err));
    if before != reason && before == Some(Hold::Offline) {
        lane.failures = 0;
    }
    if before != reason || !lane.holds(now) {
        lane.failures = lane.failures.saturating_add(1);
        lane.pause = err
            .provider_wait()
            .is_none()
            .then(|| pause_until(now, pause_after(lane.failures)));
    }
    lane.last_error = Some(kept_error(err));
    journal::put_lane_of(tx, account, scope, &lane)
}

/// A call for the tasks or the contacts of `account` that started at `started_ms`
/// succeeded: a pause for want of a connection or a sign-in is over, where the call
/// came after it. How often it failed so far still counts, until a change arrives.
pub(crate) fn reached(db: &DbHandle, account: &str, started_ms: i64) -> DbResult<()> {
    let over = |lane: &journal::Lane| {
        matches!(lane.hold(), Some(Hold::Offline | Hold::SignIn))
            && lane
                .pause
                .is_some_and(|pause| pause.anchored_at_ms <= started_ms)
    };
    // Nearly every call finds nothing: look on a reader first.
    if !over(&db.with_read_conn(|c| journal::lane(c, account))?) {
        return Ok(());
    }
    db.with_immediate_tx(|tx| {
        let mut lane = journal::lane(tx, account)?;
        if over(&lane) {
            lane.pause = None;
            journal::put_lane(tx, account, &lane)?;
        }
        Ok(())
    })
}

/// The items `T` of `list` were read by a call that started at `started_ms`: the
/// changes that stand back because it wanted a sign-in need not any longer.
/// Another list's do: that may be one you have no right to any more.
pub(crate) fn list_was_read<T: Waits>(
    db: &DbHandle,
    account: &str,
    list: &str,
    started_ms: i64,
) -> DbResult<()> {
    let over = |op: &Operation<Change<T>>| {
        op.state == OperationState::Waiting
            && op.hold() == Some(Hold::SignIn)
            && op
                .pause
                .is_some_and(|pause| pause.anchored_at_ms <= started_ms)
    };
    let held = |c: &Connection| -> DbResult<Vec<_>> {
        let mut ops = journal::of_list::<Change<T>>(c, account, list)?;
        // Those are held up by another list.
        ops.retain(|op| op.since != Some(SeriesSince::Unread));
        ops.extend(replaced::wait_to_read(c, (account, list))?);
        ops.retain(over);
        Ok(ops)
    };
    // As in [`reached`], nearly every call finds nothing.
    if db.with_read_conn(held)?.is_empty() {
        return Ok(());
    }
    db.with_immediate_tx(|tx| {
        for mut op in held(tx)? {
            op.pause = None;
            journal::put(tx, &op)?;
        }
        Ok(())
    })
}

/// Whether you are asked about an item of `list`, or of any (`None`).
pub(crate) fn asks_about(db: &DbHandle, account: &str, list: Option<&str>) -> DbResult<bool> {
    db.with_read_conn(|c| journal::asks_about(c, account, list))
}

/// What the tasks of one list, the contacts of one book, or the events of one calendar
/// show of their changes, and the names Aperio gave those it created, by their keys. And
/// which of them are not shown, as a new one that waits takes their place.
pub(crate) struct WaitingChanges<T: Waits> {
    changes: HashMap<String, Vec<Operation<Change<T>>>>,
    names: HashMap<String, String>,
    replaced: Vec<Replaced<T>>,
}

impl<T: Waits> WaitingChanges<T> {
    pub(crate) fn of(c: &Connection, account: &str, list: &str) -> DbResult<Self> {
        let mut waiting: HashMap<String, Vec<_>> = HashMap::new();
        for op in journal::of_list(c, account, list)? {
            waiting.entry(op.item.clone()).or_default().push(op);
        }
        Ok(Self {
            changes: waiting,
            names: journal::own_names(c, account, list)?,
            replaced: replaced::in_list(c, account, list)?,
        })
    }

    /// `rows`, the provider's items of the list, as they are shown: with their
    /// changes laid over, and what each says about its own. One that is gone from
    /// the provider shows nothing. What it is still to create comes after them.
    pub(crate) fn laid_over(&self, rows: Vec<T>) -> Vec<T> {
        if self.is_empty() {
            return rows;
        }
        let new = new_items::shown_beside(self.changes.values(), &rows);
        let rows = rows.into_iter().filter(|row| !self.gives_way(row.id()));
        let rows = rows.map(|row| self.laid_over_one(row));
        rows.chain(new).collect()
    }

    /// Whether a new item that waits takes the place of the item `id`, which its provider
    /// still has.
    pub(crate) fn gives_way(&self, id: &str) -> bool {
        let key = key_of(T::SUBJECT, id);
        let is_seen = |seen: &T| seen.is_named(id);
        self.replaced
            .iter()
            .any(|one| one.item == key || one.seen.as_ref().is_some_and(is_seen))
    }

    /// [`Self::laid_over`] for one of them.
    pub(crate) fn laid_over_one(&self, row: T) -> T {
        let key = key_of(T::SUBJECT, row.id());
        let row = match row.name_among(&self.names) {
            Some(name) => row.that_was(&name),
            None => row,
        };
        let mut others = self.changes.iter();
        let ops = match self.changes.get(&key) {
            Some(ops) => Some(ops),
            None => others
                .find(|(key, _)| row.is_named(key))
                .map(|(_, ops)| ops),
        };
        match ops {
            Some(ops) => shown(row, ops),
            None => row,
        }
    }

    /// Whether the rows of the list are shown as they are, and say nothing of any change,
    /// nor of a name.
    pub(crate) fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.names.is_empty() && self.replaced.is_empty()
    }

    /// The items with a change, by their keys.
    pub(crate) fn items(&self) -> HashSet<&str> {
        self.changes.keys().map(String::as_str).collect()
    }

    /// The id that the new item with the key `item` has at its provider, where that is
    /// known already, and it is whole.
    pub(crate) fn stands_as(&self, item: &str) -> Option<&str> {
        let mut ops = self.changes.get(item)?.iter();
        let made = ops.find(|op| op.stands_as.is_some() && !op.unfinished)?;
        made.stands_as.as_deref()
    }

    /// What is created with the new item `item`, shown as `row`, and is a row of its own.
    pub(crate) fn created_with(&self, item: &str, row: &T) -> Vec<T> {
        let ops = self.changes.get(item).filter(|ops| are_shown(ops));
        ops.map_or_else(Vec::new, |ops| T::created_with(ops, row))
    }

    /// What the item with the key `item` says of its changes.
    pub(crate) fn mark(&self, item: &str) -> Option<PendingMark> {
        mark_of(self.changes.get(item)?)
    }

    /// The provider's copy the oldest change of the item with the key `item` was made
    /// from, where one may still arrive.
    pub(crate) fn made_from(&self, item: &str) -> Option<T> {
        let ops = self.changes.get(item).filter(|ops| are_shown(ops))?;
        let first = ops.iter().find(|op| op.state.is_open())?;
        Some(first.change.as_ref()?.base.clone())
    }
}

/// Every item that shows something of a change, as it is shown, with its account and
/// its container.
pub(crate) fn changed_items<T: Waits>(c: &Connection) -> DbResult<Vec<(String, String, T)>> {
    let mut items: Vec<Vec<Operation<Change<T>>>> = Vec::new();
    let mut at: HashMap<(String, String, String), usize> = HashMap::new();
    for op in journal::of_every_list::<Change<T>>(c)? {
        let key = (op.account.clone(), op.list.clone(), op.item.clone());
        let index = *at.entry(key).or_insert_with(|| {
            items.push(Vec::new());
            items.len() - 1
        });
        items[index].push(op);
    }
    let mut changed = Vec::new();
    for ops in items {
        let Some(op) = ops.first() else {
            continue;
        };
        let (account, list) = (op.account.clone(), op.list.clone());
        if is_own_name(&op.item) {
            let stands_as = ops.iter().find_map(|op| op.stands_as.as_deref());
            let there = stands_as.map(|id| T::created(c, &account, &list, id));
            let there = Vec::from_iter(there.transpose()?.flatten());
            for new in new_items::shown_beside([&ops], &there) {
                let with_it = T::created_with(&ops, &new);
                let all = std::iter::once(new).chain(with_it);
                changed.extend(all.map(|new| (account.clone(), list.clone(), new)));
            }
        } else if let Some(row) = T::row(c, &account, &list, &op.item)? {
            changed.push((account, list, shown(row, &ops)));
        }
    }
    Ok(changed)
}

/// Whether an item with the changes `ops` shows those that may still arrive. A
/// save still waiting for its first answer shows nothing, unless a later change
/// builds on it.
fn are_shown<C>(ops: &[Operation<C>]) -> bool {
    ops.iter().any(|op| op.queued && op.state.is_open())
}

/// What an item says of its changes `ops`, the oldest first. The last one that is
/// open says what will become of it; one that asks holds up all of them.
fn mark_of<C>(ops: &[Operation<C>]) -> Option<PendingMark> {
    if !are_shown(ops) {
        let refused = ops.iter().any(|op| op.state == OperationState::Refused);
        return refused.then_some(PendingMark::NotSaved);
    }
    let open = || ops.iter().filter(|op| op.state.is_open());
    let asks = open().find(|op| op.state == OperationState::Question);
    let last = open().next_back()?;
    let state = asks.map_or(last.state, |op| op.state);
    pending_mark(last.kind, last.taken_back, state, last.unsure)
}

/// The item `row` as it is shown with its changes `ops`, the oldest first.
fn shown<T: Waits>(row: T, ops: &[Operation<Change<T>>]) -> T {
    let Some(mark) = mark_of(ops) else {
        return row;
    };
    let row = match are_shown(ops) {
        true => {
            let open = ops.iter().filter(|op| op.state.is_open());
            open.fold(row, |row, op| T::laid(op, row))
        }
        false => row,
    };
    let own_name = is_own_name(row.id()).then(|| row.id().to_owned());
    let row = row.marked(Some(mark));
    match own_name {
        Some(name) => row.that_was(&name),
        None => row,
    }
}

/// Delete the task `id` of this device, whose copy stands in another account. What stands
/// below it still came there since its subtasks were copied, or is left there: it stays, as
/// tasks of its own.
pub(crate) fn delete_original_here(
    local: &LocalAdapter,
    event_log: &EventLogWriter,
    id: &str,
) -> cal_core::Result<()> {
    for left in local.delete_moved_task_sync(id)? {
        let below = Task {
            parent_id: Some(id.to_owned()),
            ..left.clone()
        };
        if let Ok(change) = change_of(ConflictKind::Task, &left.id, Some(&below), &left) {
            event_log.append(SyncEvent::TaskUpdated(change));
        }
    }
    let id = id.to_owned();
    event_log.append(SyncEvent::TaskDeleted(IdPayload { id }));
    Ok(())
}

impl Operation {
    /// `row` with this change laid over it. The next turn is not completed.
    fn over(&self, row: Task) -> Task {
        if self.is_dropped_unsure() {
            return row;
        }
        let change = self.change.clone();
        let change = match self.is_past(&row) {
            true => change.and_then(|change| change.past_its_turn(&row)),
            false => change,
        };
        match change {
            Some(change) => change.over(&row),
            None => row,
        }
    }

    /// Whether the turn it completes is over at the provider, which has `row`.
    fn is_past(&self, row: &Task) -> bool {
        let change = self.change.as_ref();
        change.is_some_and(|change| change.is_past(row, self.unsure))
    }

    /// What is left of it where the turn it completes is over at the provider: that
    /// has `row`, on its next turn or done. `None` where the turn goes on, or it
    /// completes none.
    fn after_its_turn<'a>(&self, row: &'a Task) -> Option<(&'a Task, Option<TaskChange>)> {
        let change = self.change.as_ref()?;
        let done = row.status == TaskStatus::Completed;
        let left = match done && change.completes_a_turn() {
            // It stays on its day, which may be a new one.
            true => change.clone().less(&[TaskField::Status]),
            false if self.is_past(row) => change.clone().past_its_turn(row),
            false => return None,
        };
        Some((row, left))
    }
}

impl<T: KeptItem> Operation<Change<T>> {
    /// Whether it says all there is to say of `old`, which was turned away before it.
    /// Something you wanted stays until you want the same again, whatever Aperio
    /// does by itself.
    fn stands_for(&self, old: &Self) -> bool {
        let both = self.change.as_ref().zip(old.change.as_ref());
        both.is_some_and(|(new, before)| match (self.by_itself, old.by_itself) {
            (_, true) => new.covers(before),
            (false, false) => new.wants_the_same(before),
            (true, false) => false,
        })
    }

    /// `landed`, another change of the item, arrived before it and left `row` at
    /// the provider.
    fn starts_after(&mut self, landed: &Change<T>, row: &T) {
        if let Some(change) = self.change.clone() {
            let refused = change.base.version().map(str::to_owned);
            let change = change.once_landed(landed, row);
            // Another version than the one that was turned away.
            self.outdated &= change.base.version() == refused.as_deref();
            self.set_change(change);
        }
    }
}

impl<C> Operation<C> {
    /// Whether it is still a change of the list `seen`, a copy of it, was made in.
    fn is_where(&self, seen: &Self) -> bool {
        (&self.account, &self.list) == (&seen.account, &seen.list)
    }

    fn is_deletion(&self) -> bool {
        self.kind.is_deletion()
    }

    /// Whether it is a check-off you discarded while nobody knew whether it arrived
    /// ([`turns::stays_for_its_turn`]). Nothing shows it any more.
    fn is_dropped_unsure(&self) -> bool {
        self.taken_back && !self.is_deletion()
    }

    /// Its request goes out now, from the running Aperio `holder`.
    fn send_by(&mut self, holder: &str) {
        self.state = OperationState::Sending;
        self.sent_by = Some(holder.to_owned());
        // What stands in part stands, whatever this request comes to.
        self.unsure = self.unfinished;
        self.outdated = false;
    }

    /// No request of it is on its way any more. Of where it stands now you were
    /// not told. Once it is over it waits for no other.
    fn rest(&mut self, state: OperationState, now: i64) {
        self.state = state;
        if !state.is_open() {
            self.after = None;
        }
        self.looked = false;
        self.sent_by = None;
        self.since = None;
        self.announced = false;
        self.changed_at_ms = now;
    }

    /// Whether it creates something new of which nobody knows that it does not stand: its
    /// answer got lost, or its container could not be read since.
    fn may_stand(&self) -> bool {
        self.kind.is_new() && (self.unsure || self.stands_as.is_some())
    }

    /// Whether `err` says that the run to finish it, which stands in part, never got an
    /// answer.
    fn got_no_answer(&self, err: &Error) -> bool {
        let says_why = err.facts().is_some_and(|facts| facts.why.is_some());
        self.unfinished && err.class() == ErrorClass::Network && !says_why
    }

    /// It was turned away for good. Something new may stand all the same.
    fn turned_away(&mut self, now: i64) {
        self.unsure = self.may_stand();
        if !self.unfinished {
            self.stands_as = None;
        }
        // The series it was to go on from is whole again. Tried anew once somebody deleted
        // what stood of it, it is made anew: that series is not cut for nothing.
        self.was_seen &= self.split.is_none();
        self.outdated = false;
        self.rest(OperationState::Refused, now);
    }

    /// Only you can tell whether it is to be sent. It waits for nothing else then. Tried
    /// anew, something new that may stand is looked for first.
    fn ask(&mut self, now: i64) {
        self.wait_for_you(now);
        self.forget_where_it_stands();
    }

    fn wait_for_you(&mut self, now: i64) {
        self.unsure = self.may_stand();
        self.outdated = false;
        self.rest(OperationState::Question, now);
        self.pause = None;
        // You agreed to the mail of something else than what you are asked about now.
        self.mail = None;
    }

    /// It is to be looked for once more: under which id it stands says nothing any more.
    fn forget_where_it_stands(&mut self) {
        self.stands_as = None;
        self.unfinished = false;
        self.was_seen = false;
    }

    /// Mail would go out with it, which you were not asked about. What stands of it in
    /// part is still gone on with then.
    fn ask_for_mail(&mut self, now: i64) {
        self.wait_for_you(now);
        self.mail = Some(MailConsent::Asked);
    }

    /// Whether that is what it asks you.
    fn asks_for_mail(&self) -> bool {
        self.state == OperationState::Question && self.mail == Some(MailConsent::Asked)
    }

    /// Whether nothing has to arrive before it.
    fn is_next(&self) -> bool {
        let waits_for_new = self.split == Some(SplitPart::Waits);
        self.state == OperationState::Waiting && self.after.is_none() && !waits_for_new
    }

    /// Whether it asks you if both parts of a series stay, which it was to cut, or what
    /// stands of a new one.
    fn asks_what_stays(&self) -> bool {
        let since = self
            .since
            .filter(|_| self.state == OperationState::Question);
        since.is_some_and(SeriesSince::asks_what_stays)
    }

    /// The id of what its provider has of something new so far, where that is not all of it.
    fn part_there(&self) -> Option<&str> {
        let part = self.stands_as.as_deref();
        part.filter(|_| self.kind.is_new() && self.unfinished)
    }

    /// Whether it asks you what is to become of it, as what it takes the place of is another
    /// one by now.
    fn asks_about_the_original(&self) -> bool {
        self.state == OperationState::Question && self.since.is_some()
    }

    /// One more failure of its own: it stands back for a while.
    fn stand_back(&mut self, now: i64) {
        self.failures = self.failures.saturating_add(1);
        self.pause = Some(pause_until(now, pause_after(self.failures)));
    }

    /// It waits for its provider, which named no time: twice as long as the last time.
    fn wait_longer(&mut self, now: i64) {
        let last = self.pause.map_or(0, |last| {
            last.not_before_ms.saturating_sub(last.anchored_at_ms)
        });
        let last = Duration::from_millis(u64::try_from(last).unwrap_or(0));
        let twice = last.saturating_mul(2);
        let pause = twice.clamp(pause_after(1), pause_after(u32::MAX));
        self.pause = Some(pause_until(now, pause));
    }

    /// You changed it: it is new again, unless its list wants a sign-in, or that of what
    /// it takes the place of. That one still does.
    fn start_over(&mut self, now: i64) {
        let unread = self.since.filter(|since| *since == SeriesSince::Unread);
        self.rest(OperationState::Waiting, now);
        self.outdated = false;
        self.taken_back = false;
        if self.wants_sign_in() {
            self.since = unread;
            return;
        }
        self.failures = 0;
        self.pause = None;
        self.last_error = None;
    }
}

impl<T: Waits> Operation<Change<T>> {
    /// Who gets mail with it, as its provider has `row` now. `tells`: the guests are to be
    /// told.
    fn mailed(&self, c: &Connection, row: &T, tells: bool) -> DbResult<Option<MailTo>> {
        let Some(change) = &self.change else {
            return Ok(None);
        };
        let edit = (!self.is_deletion()).then(|| change.over(row));
        T::mailed(c, self, row, edit.as_ref(), tells)
    }
}

impl Operations {
    /// Whether the mail of `op` may go out: you agreed to it in the list, or with the
    /// save that sends it just now. Where Aperio tells somebody by itself, that follows from
    /// a mail that went out: an occurrence is off whose new event they were invited to. What
    /// you are asked about for something else names its mail all the same.
    fn has_word<C>(&self, op: &Operation<C>) -> bool {
        let agreed = self.agreed.lock().expect("agreed changes poison");
        let follows = op.by_itself && op.tells && op.state != OperationState::Question;
        op.mail == Some(MailConsent::Given) || follows || agreed.contains_key(&op.id)
    }

    /// Who gets mail with `op`, now that its provider has `row`, and may only with your
    /// word, which it does not have yet.
    fn mails<T: Waits>(
        &self,
        c: &Connection,
        op: &Operation<Change<T>>,
        row: Option<&T>,
    ) -> DbResult<Option<MailTo>> {
        let (waiting, question) = (OperationState::Waiting, OperationState::Question);
        let goes = [waiting, question].contains(&op.state) && !op.taken_back;
        match row.filter(|_| goes && !self.has_word(op)) {
            Some(row) => op.mailed(c, row, op.tells),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
#[path = "operations/tests.rs"]
pub(crate) mod tests;
