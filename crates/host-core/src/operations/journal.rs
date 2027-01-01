//! The rows of the waiting changes. Every function works
//! on the connection it is given, so that reading a change, deciding and writing
//! it back stay one transaction of the caller's.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use cal_core::account_gate::{Family, GateEntry, GateScope};
use cal_core::booked_meeting::BookedMeeting;
use cal_core::event_change::EventChange;
use cal_core::operation::{
    hold, Change, ContactChange, Hold, Item, MailConsent, OperationKind, OperationState, Subject,
    TaskChange,
};
use cal_core::{split_override_id, Contact, ContactPhoto, Error, Event, Task, WriteError};
use chrono::{DateTime, Utc};
use plugin_core::PluginManager;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::list::{PendingOrigin, SeriesSince};
use super::split::{self, SplitPart};
use crate::account_gate::now_ms;
use crate::account_setup::{declared_schema, settings_digest};
use crate::accounts::AdapterKind;
use crate::cache::{native_id, prefix_end};
use crate::db::{DbError, DbResult};

/// The form of the three JSON columns this build writes, and the only one it
/// reads.
const VERSION: u32 = 1;

/// What is read of a provider at once ([`Operation::read_with`]): a list, or an address
/// book, or one event of a calendar.
pub(super) type Container = (Subject, String, Option<String>);

/// How long it is known what became of a name Aperio gave, and which requests were carried
/// out.
const NAMES_KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// How many changes that arrived stay in the list.
pub(super) const ARRIVED_KEPT: i64 = 50;

/// What the journal keeps of a change.
pub trait Kept: Sized {
    /// What its kinds are made to; `None` where that differs from row to row.
    const SUBJECT: Option<Subject>;

    fn kind(&self) -> OperationKind;

    /// What the item is called with the change.
    fn title(&self) -> String;

    /// When it takes place, of one occurrence of a series, as you found it.
    fn occurrence(&self) -> Option<DateTime<Utc>>;

    /// The deleted occurrences its provider brought back as it arrived.
    fn back(&self) -> Vec<DateTime<Utc>>;

    /// What stands in the row.
    fn written(&self) -> DbResult<Written>;

    /// The change of a row of `kind`; `None` where this build cannot read all of it: a
    /// field left out would be sent as if you had not changed it.
    fn read(kind: OperationKind, row: &Written) -> Option<Self>;
}

/// A change as its row has it: three columns of JSON.
#[derive(Debug, Clone)]
pub struct Written {
    base: String,
    target: Option<String>,
    fields: String,
}

/// Something a change can wait for, as this journal keeps it.
pub trait KeptItem: Item + Serialize + DeserializeOwned {
    const SUBJECT: Subject;

    /// When it takes place, of one occurrence of a series.
    fn occurrence(&self) -> Option<DateTime<Utc>> {
        None
    }

    /// The deleted occurrences of this series its provider brought back
    /// ([`Event::deletions_not_restored`]).
    fn back(&self) -> &[DateTime<Utc>] {
        &[]
    }

    /// Keep what `answer`, the provider's row, says of the save alone.
    fn keep_said(&mut self, _answer: &Self) {}
}

impl KeptItem for Task {
    const SUBJECT: Subject = Subject::Task;
}

impl KeptItem for Contact {
    const SUBJECT: Subject = Subject::Contact;
}

impl KeptItem for BookedMeeting {
    const SUBJECT: Subject = Subject::Meeting;
}

impl KeptItem for Event {
    const SUBJECT: Subject = Subject::Event;

    fn occurrence(&self) -> Option<DateTime<Utc>> {
        let slot = split_override_id(&self.id).ok()?;
        slot.map(|_| self.start)
    }

    fn back(&self) -> &[DateTime<Utc>] {
        &self.deletions_not_restored
    }

    fn keep_said(&mut self, answer: &Self) {
        self.deletions_not_restored
            .clone_from(&answer.deletions_not_restored);
    }
}

impl<T: KeptItem> Kept for Change<T> {
    const SUBJECT: Option<Subject> = Some(T::SUBJECT);

    fn kind(&self) -> OperationKind {
        Change::kind(self)
    }

    fn title(&self) -> String {
        self.over(&self.base).title().to_owned()
    }

    fn occurrence(&self) -> Option<DateTime<Utc>> {
        self.base.occurrence()
    }

    fn back(&self) -> Vec<DateTime<Utc>> {
        let target = self.target.as_ref();
        target.map_or_else(Vec::new, |target| target.back().to_vec())
    }

    fn written(&self) -> DbResult<Written> {
        let fields: Vec<&str> = self.fields.iter().map(|field| T::token(*field)).collect();
        Ok(Written {
            base: json(&self.base)?,
            target: self.target.as_ref().map(json).transpose()?,
            fields: json(&fields)?,
        })
    }

    fn read(kind: OperationKind, row: &Written) -> Option<Self> {
        let target = match &row.target {
            Some(target) => Some(serde_json::from_str(target).ok()?),
            None => None,
        };
        let fields: Vec<String> = serde_json::from_str(&row.fields).ok()?;
        let fields = fields.iter().map(|token| T::field_of(token));
        let change = Self {
            base: serde_json::from_str(&row.base).ok()?,
            target,
            fields: fields.collect::<Option<_>>()?,
        };
        (change.kind() == kind).then_some(change)
    }
}

/// A change of whatever it is.
#[derive(Debug, Clone, PartialEq)]
pub enum AnyChange {
    Task(Box<TaskChange>),
    Contact(Box<ContactChange>),
    Event(Box<EventChange>),
    Meeting(Box<Change<BookedMeeting>>),
}

impl AnyChange {
    /// Whether it opens a completed task again.
    pub(super) fn reopens(&self) -> bool {
        matches!(self, Self::Task(change) if change.reopens())
    }

    /// The task the one it deletes is a subtask of.
    pub(super) fn deletes_below(&self) -> Option<&str> {
        match self {
            Self::Task(change) if change.target.is_none() => {
                change.base.parent_id.as_deref().map(native_id)
            }
            _ => None,
        }
    }

    /// What it has to wait for, as it makes its item a part of that: a new task no
    /// provider has yet.
    pub(super) fn hangs_on(&self) -> Option<&str> {
        match self {
            Self::Task(change) => super::hangs_on(change.target.as_ref()?),
            Self::Contact(_) | Self::Event(_) | Self::Meeting(_) => None,
        }
    }
}

impl Kept for AnyChange {
    const SUBJECT: Option<Subject> = None;

    fn kind(&self) -> OperationKind {
        match self {
            Self::Task(change) => change.kind(),
            Self::Contact(change) => change.kind(),
            Self::Meeting(change) => change.kind(),
            Self::Event(change) => change.kind(),
        }
    }

    fn title(&self) -> String {
        match self {
            Self::Task(change) => Kept::title(change.as_ref()),
            Self::Contact(change) => Kept::title(change.as_ref()),
            Self::Meeting(change) => Kept::title(change.as_ref()),
            Self::Event(change) => Kept::title(change.as_ref()),
        }
    }

    fn occurrence(&self) -> Option<DateTime<Utc>> {
        match self {
            Self::Task(change) => change.occurrence(),
            Self::Contact(change) => change.occurrence(),
            Self::Meeting(change) => change.occurrence(),
            Self::Event(change) => change.occurrence(),
        }
    }

    fn back(&self) -> Vec<DateTime<Utc>> {
        match self {
            Self::Task(change) => change.back(),
            Self::Contact(change) => change.back(),
            Self::Meeting(change) => change.back(),
            Self::Event(change) => change.back(),
        }
    }

    fn written(&self) -> DbResult<Written> {
        match self {
            Self::Task(change) => change.written(),
            Self::Contact(change) => change.written(),
            Self::Meeting(change) => change.written(),
            Self::Event(change) => change.written(),
        }
    }

    fn read(kind: OperationKind, row: &Written) -> Option<Self> {
        match kind.subject() {
            Subject::Task => Kept::read(kind, row).map(|change| Self::Task(Box::new(change))),
            Subject::Contact => Kept::read(kind, row).map(|change| Self::Contact(Box::new(change))),
            Subject::Meeting => Kept::read(kind, row).map(|change| Self::Meeting(Box::new(change))),
            Subject::Event => Kept::read(kind, row).map(|change| Self::Event(Box::new(change))),
        }
    }
}

/// [`Operation`] of whatever it is.
pub type AnyOperation = Operation<AnyChange>;

/// An operation told apart by what it is made to.
pub(super) enum Apart {
    Task(Box<Operation>),
    Contact(Box<Operation<ContactChange>>),
    Event(Box<Operation<EventChange>>),
    Meeting(Box<Operation<Change<BookedMeeting>>>),
}

/// A change that waits, is on its way, or is over and still in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Operation<C = TaskChange> {
    pub id: String,
    pub account: String,
    pub list: String,
    /// What stays the same of the item's id from one version to the next
    /// ([`super::key_of`]).
    pub item: String,
    pub kind: OperationKind,
    pub state: OperationState,
    /// What the item is called, to name a change this build cannot read.
    pub title: String,
    /// What it changes; `None` for one another build wrote in a form this one
    /// does not know. It is never sent, and waits for your decision.
    pub change: Option<C>,
    /// Whether it was put aside. `false` while the save itself still waits for
    /// its first answer: nothing shows it then.
    pub queued: bool,
    /// A request went out whose answer never came, and nobody has looked since.
    pub unsure: bool,
    /// The provider said it has another version, and nobody has looked since.
    pub outdated: bool,
    /// You saved the item again after the request of this deletion went out: you
    /// keep it. Or you discarded this check-off after its request went out.
    /// It is not sent once more, only looked for.
    pub taken_back: bool,
    /// Aperio made it by itself, and nothing you wanted is in it.
    pub by_itself: bool,
    /// You want its guests to be told of it.
    pub tells: bool,
    /// Whether mail may go out with it, once you were asked.
    pub mail: Option<MailConsent>,
    /// Of something new: the id its provider gave it, until its list was read.
    pub stands_as: Option<String>,
    /// Of something new: what its provider had of that name as it was sent, by key.
    pub known: Vec<String>,
    /// Of something new: you are asked since its container was read, and what that has of
    /// its name may be it.
    pub looked: bool,
    /// Of something new that stands as [`Self::stands_as`]: it may not be whole yet, and is
    /// gone on with.
    pub unfinished: bool,
    /// Of something new: the key it went out under last, where that is not the one its own
    /// name holds.
    pub key: Option<String>,
    /// Of something new its provider makes in steps: it was read there, not whole yet. Gone
    /// since, somebody deleted it; never seen, the try that made it took it back.
    pub was_seen: bool,
    /// Of a new series: its occurrences that differ from it, which are created with it.
    pub occurrences: Vec<Event>,
    /// Of something new that takes the place of something else: where that was. Kept with
    /// the change by [`super::replaced`], so [`put`] does not write it.
    pub origin: Option<PendingOrigin>,
    /// Of a new series that takes the place of another: what became of that, which it
    /// asks about.
    pub since: Option<SeriesSince>,
    /// The change of the same item that has to arrive first.
    pub after: Option<String>,
    /// What it has to do with a series that is split. Kept by [`super::split`], so [`put`]
    /// does not write it.
    pub split: Option<SplitPart>,
    /// Failures in a row that were this change's own.
    pub failures: u32,
    /// Aperio's own pause after the last of them.
    pub pause: Option<GateEntry>,
    /// The running Aperio whose request is on its way.
    pub sent_by: Option<String>,
    /// What the provider said last, as facts without its text.
    pub last_error: Option<WriteError>,
    /// What the account was when the change was made ([`account_state`]).
    pub made_for: Option<String>,
    /// You were told that it is over, or needs you.
    pub announced: bool,
    /// The account's name, once that is gone.
    pub account_name: Option<String>,
    pub created_at_ms: i64,
    pub changed_at_ms: i64,
}

impl<C: Kept> Operation<C> {
    /// A change of the item `item` that has not been sent.
    pub(super) fn new(account: &str, list: &str, item: &str, change: C, now: i64) -> Self {
        let mut op = Self {
            id: uuid::Uuid::new_v4().to_string(),
            account: account.to_owned(),
            list: list.to_owned(),
            item: item.to_owned(),
            kind: change.kind(),
            state: OperationState::Waiting,
            title: String::new(),
            change: None,
            queued: true,
            unsure: false,
            outdated: false,
            taken_back: false,
            by_itself: false,
            tells: false,
            mail: None,
            stands_as: None,
            known: Vec::new(),
            looked: false,
            unfinished: false,
            key: None,
            was_seen: false,
            occurrences: Vec::new(),
            origin: None,
            since: None,
            after: None,
            split: None,
            failures: 0,
            pause: None,
            sent_by: None,
            last_error: None,
            made_for: None,
            announced: false,
            account_name: None,
            created_at_ms: now,
            changed_at_ms: now,
        };
        op.set_change(change);
        op
    }

    /// Give it another change, from the start.
    pub(super) fn set_change(&mut self, change: C) {
        self.kind = change.kind();
        self.title = change.title();
        self.change = Some(change);
    }
}

impl<C> Operation<C> {
    /// This operation with what `turn` makes of its change.
    fn map<D>(self, turn: impl FnOnce(C) -> Option<D>) -> Operation<D> {
        Operation {
            id: self.id,
            account: self.account,
            list: self.list,
            item: self.item,
            kind: self.kind,
            state: self.state,
            title: self.title,
            change: self.change.and_then(turn),
            queued: self.queued,
            unsure: self.unsure,
            outdated: self.outdated,
            taken_back: self.taken_back,
            by_itself: self.by_itself,
            tells: self.tells,
            mail: self.mail,
            stands_as: self.stands_as,
            known: self.known,
            looked: self.looked,
            unfinished: self.unfinished,
            key: self.key,
            was_seen: self.was_seen,
            occurrences: self.occurrences,
            origin: self.origin,
            since: self.since,
            after: self.after,
            split: self.split,
            failures: self.failures,
            pause: self.pause,
            sent_by: self.sent_by,
            last_error: self.last_error,
            made_for: self.made_for,
            announced: self.announced,
            account_name: self.account_name,
            created_at_ms: self.created_at_ms,
            changed_at_ms: self.changed_at_ms,
        }
    }

    /// What is read of its provider before it goes out, for all that reads the same:
    /// its list or its address book. Of an event only itself, with its series where it is
    /// an occurrence: a calendar may hold years.
    pub(super) fn read_with(&self) -> Container {
        let subject = self.kind.subject();
        let only = match subject {
            Subject::Task | Subject::Contact | Subject::Meeting => None,
            Subject::Event => {
                let whole = super::whole_of(subject, &self.item);
                Some(whole.unwrap_or(&self.item).to_owned())
            }
        };
        (subject, self.list.clone(), only)
    }

    /// What the last failure of its own would have it wait for.
    pub(super) fn hold(&self) -> Option<Hold> {
        hold(&Error::from(self.last_error.clone()?))
    }

    /// Whether its list wants a sign-in: it did the last time, and nothing got
    /// through since, which would have ended the pause ([`super::list_was_read`]).
    pub(super) fn wants_sign_in(&self) -> bool {
        self.hold() == Some(Hold::SignIn) && self.pause.is_some()
    }

    /// Whether the running Aperio `holder` waits for the answer to it.
    pub(super) fn is_sent_by(&self, holder: &str) -> bool {
        self.state == OperationState::Sending && self.sent_by.as_deref() == Some(holder)
    }
}

impl AnyOperation {
    /// Told apart by what it is made to.
    pub(super) fn apart(self) -> Apart {
        match self.kind.subject() {
            Subject::Task => Apart::Task(Box::new(self.map(|change| match change {
                AnyChange::Task(change) => Some(*change),
                _ => None,
            }))),
            Subject::Contact => Apart::Contact(Box::new(self.map(|change| match change {
                AnyChange::Contact(change) => Some(*change),
                _ => None,
            }))),
            Subject::Meeting => Apart::Meeting(Box::new(self.map(|change| match change {
                AnyChange::Meeting(change) => Some(*change),
                _ => None,
            }))),
            Subject::Event => Apart::Event(Box::new(self.map(|change| match change {
                AnyChange::Event(change) => Some(*change),
                _ => None,
            }))),
        }
    }

    /// The operation where it is made to a task.
    pub(super) fn of_a_task(self) -> Option<Operation> {
        match self.apart() {
            Apart::Task(op) => Some(*op),
            Apart::Contact(_) | Apart::Event(_) | Apart::Meeting(_) => None,
        }
    }
}

/// What holds the changes of an account: all of them, or those made to one family,
/// which its provider alone was busy with ([`lane_of`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lane {
    /// You stopped it.
    pub paused: bool,
    /// Failures in a row that would have met any of them.
    pub failures: u32,
    /// Aperio's own pause after the last of them. A wait the provider named is
    /// the account gate's.
    pub pause: Option<GateEntry>,
    pub last_error: Option<WriteError>,
}

impl Lane {
    /// Why the last failure would have met any of them.
    pub fn hold(&self) -> Option<Hold> {
        hold(&Error::from(self.last_error.clone()?))
    }

    /// Whether the account wants a sign-in, as [`Operation::wants_sign_in`]
    /// ([`super::reached`]).
    pub(super) fn wants_sign_in(&self) -> bool {
        self.hold() == Some(Hold::SignIn) && self.pause.is_some()
    }

    /// Whether a new save waits too instead of being tried: you stopped the
    /// account, or its provider said it is busy. Without a connection or a
    /// sign-in it is tried, as that may be over by now.
    pub(super) fn keeps_saves(&self, now: i64) -> bool {
        self.paused || (self.hold() == Some(Hold::Busy) && self.holds(now))
    }

    /// Whether Aperio's own pause goes on.
    pub(super) fn holds(&self, now: i64) -> bool {
        self.pause.is_some_and(|pause| pause.at(now).holds(now))
    }
}

/// A pause of `ms` milliseconds from `now`.
pub(super) fn pause_until(now: i64, pause: std::time::Duration) -> GateEntry {
    let ms = i64::try_from(pause.as_millis()).unwrap_or(i64::MAX);
    entry(now.saturating_add(ms), now)
}

fn entry(not_before_ms: i64, anchored_at_ms: i64) -> GateEntry {
    GateEntry {
        not_before_ms,
        noted_at_ms: None,
        anchored_at_ms,
        detail: None,
    }
}

const COLUMNS: &str = "id, account_id, list_id, item_id, kind, state, title, version, base_json,
    target_json, fields_json, queued, unsure, outdated, after_id, failures, not_before_ms,
    anchored_at_ms, sent_by, last_error, made_for, account_name, announced, created_at_ms,
    changed_at_ms, taken_back, by_itself, tells, mail, stands_as, known, looked,
    unfinished, creation_key, was_seen, occurrences_json, origin_list, origin_item, since_json,
    (SELECT CASE WHEN s.cut_id <> write_operations.id THEN 0
                 WHEN s.stands = 0 AND s.tail_id = '' THEN 3
                 ELSE 1 + s.stands END
       FROM series_splits s
      WHERE s.cut_id = write_operations.id
         OR (s.tail_id = write_operations.id AND s.stands = 0))";

/// The changes that match `filter`, the oldest first. One made to something else
/// than `C` is for is left out by the filter ([`of`]).
fn select<C: Kept>(
    c: &Connection,
    filter: &str,
    values: &[&dyn rusqlite::ToSql],
) -> DbResult<Vec<Operation<C>>> {
    let sql = format!("SELECT {COLUMNS} FROM write_operations WHERE {filter} ORDER BY seq");
    let mut stmt = c.prepare_cached(&sql)?;
    let rows = stmt.query_map(values, read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The states whose changes an item shows: the ones that may still arrive, and
/// one that was turned away.
fn shown_states() -> String {
    words(|state| state.is_open() || state == OperationState::Refused)
}

/// The states `wanted` names.
pub(super) fn words(wanted: impl Fn(OperationState) -> bool) -> String {
    let states = OperationState::ALL.into_iter();
    let states = states.filter(|state| wanted(*state));
    quoted(states.map(OperationState::word))
}

/// The changes made to what `C` is for. What a turn leaves to create is left out: the
/// task beside which it is shows nothing of that, and no change of it has to do with that.
/// One of a kind this build does not know is among them: it may be made to any.
pub(super) fn of<C: Kept>() -> String {
    let other = |kind: OperationKind| match C::SUBJECT {
        Some(subject) => kind.subject() != subject,
        None => false,
    };
    let others = kinds(|kind| kind.is_of_a_turn() || other(kind));
    format!("kind NOT IN {others}")
}

/// The kinds `wanted` names.
pub(super) fn kinds(wanted: impl Fn(OperationKind) -> bool) -> String {
    let kinds = OperationKind::ALL.into_iter().filter(|kind| wanted(*kind));
    quoted(kinds.map(OperationKind::word))
}

/// `words` as a list of SQL.
fn quoted(words: impl Iterator<Item = &'static str>) -> String {
    let words: Vec<String> = words.map(|word| format!("'{word}'")).collect();
    format!("({})", words.join(", "))
}

/// Every change the list shows. A save still waiting for its first answer is
/// none.
pub(super) fn every(c: &Connection) -> DbResult<Vec<AnyOperation>> {
    select(c, "queued = 1", params![])
}

/// The saves by hand on their way, which the list does not show.
pub(super) fn by_hand(c: &Connection) -> DbResult<Vec<AnyOperation>> {
    let sent = OperationState::Sending.word();
    select(c, "queued = 0 AND state = ?1", params![sent])
}

/// The changes you took back and that are looked up once more, which the list does not
/// show either.
pub(super) fn dropped(c: &Connection) -> DbResult<Vec<AnyOperation>> {
    let waits = OperationState::Waiting.word();
    let what = "queued = 0 AND taken_back = 1 AND state = ?1";
    select(c, what, params![waits])
}

/// The changes that need you, or are over, and of which you were not told. One
/// this build cannot read needs you, whatever its row says.
pub(super) fn untold(c: &Connection) -> DbResult<Vec<AnyOperation>> {
    let mut ops: Vec<AnyOperation> = select(c, "queued = 1 AND announced = 0", params![])?;
    ops.retain(|op| op.state.is_news());
    Ok(ops)
}

/// You were told of the change `id` as it stands now. Nothing else of its row is
/// touched, as another build may know more of it.
pub(super) fn told(c: &Connection, id: &str) -> DbResult<()> {
    c.execute(
        "UPDATE write_operations SET announced = 1 WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

/// The accounts with a change in the list that may still arrive, and what these are
/// made to.
pub(super) fn open_accounts(c: &Connection) -> DbResult<BTreeMap<String, BTreeSet<Subject>>> {
    // What this build cannot read is open ([`read`]).
    let sql = format!(
        "SELECT DISTINCT account_id, kind FROM write_operations
          WHERE queued = 1 AND state NOT IN {}",
        words(|state| !state.is_open())
    );
    let mut stmt = c.prepare_cached(&sql)?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut accounts: BTreeMap<String, BTreeSet<Subject>> = BTreeMap::new();
    for row in rows {
        let (account, kind): (String, String) = row?;
        accounts
            .entry(account)
            .or_default()
            .insert(kind_of(&kind).subject());
    }
    Ok(accounts)
}

/// The kind a stored word names. One this build does not know counts as a task's:
/// nothing but its name is shown.
fn kind_of(word: &str) -> OperationKind {
    OperationKind::from_word(word).unwrap_or(OperationKind::EditTask)
}

/// What the tasks of a list, the contacts of an address book, or the events of a
/// calendar show of their changes.
pub(super) fn of_list<C: Kept>(
    c: &Connection,
    account: &str,
    list: &str,
) -> DbResult<Vec<Operation<C>>> {
    let filter = format!(
        "account_id = ?1 AND list_id = ?2 AND state IN {} AND {}",
        shown_states(),
        of::<C>()
    );
    select(c, &filter, params![account, list])
}

/// Whether you are asked about something of the list, or of any (`None`).
pub(super) fn asks_about(c: &Connection, account: &str, list: Option<&str>) -> DbResult<bool> {
    let sql = "SELECT EXISTS(SELECT 1 FROM write_operations
                              WHERE account_id = ?1 AND list_id = COALESCE(?2, list_id)
                                AND state = ?3)";
    let question = OperationState::Question.word();
    Ok(c.query_row(sql, params![account, list, question], |r| r.get(0))?)
}

/// [`of_list`] for every list.
pub(super) fn of_every_list<C: Kept>(c: &Connection) -> DbResult<Vec<Operation<C>>> {
    let filter = format!("state IN {} AND {}", shown_states(), of::<C>());
    select(c, &filter, params![])
}

/// All changes made to `C`, whatever became of them.
pub(super) fn of_all<C: Kept>(c: &Connection) -> DbResult<Vec<Operation<C>>> {
    select(c, &of::<C>(), params![])
}

/// What one item shows of its changes.
pub(super) fn of_item<C: Kept>(
    c: &Connection,
    account: &str,
    list: &str,
    item: &str,
) -> DbResult<Vec<Operation<C>>> {
    let filter = format!(
        "account_id = ?1 AND list_id = ?2 AND item_id = ?3 AND state IN {} AND {}",
        shown_states(),
        of::<C>()
    );
    select(c, &filter, params![account, list, item])
}

/// What the occurrences of the series `item` show of their changes ([`of_item`]).
pub(super) fn of_occurrences<C: Kept>(
    c: &Connection,
    account: &str,
    list: &str,
    item: &str,
) -> DbResult<Vec<Operation<C>>> {
    let from = format!("{item}{}", cal_core::OVERRIDE_ID_MARKER);
    let until = prefix_end(&from);
    let filter = format!(
        "account_id = ?1 AND list_id = ?2 AND item_id >= ?3 AND item_id < ?4 AND state IN {} AND {}",
        shown_states(),
        of::<C>()
    );
    select(c, &filter, params![account, list, from, until])
}

/// What is still to be created since a turn of the task was completed, or was
/// turned away.
pub(super) fn to_create(
    c: &Connection,
    account: &str,
    list: &str,
    item: &str,
) -> DbResult<Vec<Operation>> {
    let filter = format!(
        "account_id = ?1 AND list_id = ?2 AND item_id = ?3 AND state IN {} AND kind IN {}",
        shown_states(),
        kinds(OperationKind::is_of_a_turn)
    );
    select(c, &filter, params![account, list, item])
}

/// The changes of an account that may still arrive.
pub(super) fn open_of(c: &Connection, account: &str) -> DbResult<Vec<AnyOperation>> {
    let open = words(OperationState::is_open);
    let filter = format!("account_id = ?1 AND state IN {open}");
    select(c, &filter, params![account])
}

/// What the account is now, to tell whether it still is the one a change was
/// made for; `None` for one without a row.
pub(super) fn account_state(
    c: &Connection,
    plugins: &PluginManager,
    account: &str,
) -> DbResult<Option<String>> {
    let found: Option<(String, String)> = c
        .query_row(
            "SELECT adapter_kind, config_json FROM accounts WHERE id = ?1",
            [account],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(found.map(|(kind, config)| {
        let schema = declared_schema(plugins, &kind);
        settings_digest(schema.as_ref(), &config)
    }))
}

/// The kind of the account; `None` for one without a row.
pub(super) fn account_kind(c: &Connection, account: &str) -> DbResult<Option<AdapterKind>> {
    let sql = "SELECT adapter_kind FROM accounts WHERE id = ?1";
    let kind: Option<String> = c.query_row(sql, [account], |r| r.get(0)).optional()?;
    Ok(kind.map(AdapterKind::from))
}

/// The accounts with a change that waits to be sent.
pub(super) fn waiting_accounts(c: &Connection) -> DbResult<Vec<String>> {
    let mut stmt = c.prepare_cached(
        "SELECT DISTINCT account_id FROM write_operations WHERE state = ?1 ORDER BY account_id",
    )?;
    let rows = stmt.query_map([OperationState::Waiting.word()], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Whether a request is marked as on its way, whoever sent it.
pub(super) fn is_any_sent(c: &Connection) -> DbResult<bool> {
    let sql = "SELECT EXISTS (SELECT 1 FROM write_operations WHERE state = ?1)";
    Ok(c.query_row(sql, [OperationState::Sending.word()], |r| r.get(0))?)
}

/// The change with this id. The caller knows what it is made to, or asks for any.
pub(super) fn get<C: Kept>(c: &Connection, id: &str) -> DbResult<Option<Operation<C>>> {
    Ok(select(c, "id = ?1", params![id])?.into_iter().next())
}

/// The change that waits for `id` to arrive. One that is over waits for none.
pub(super) fn follower<C: Kept>(c: &Connection, id: &str) -> DbResult<Option<Operation<C>>> {
    Ok(select(c, "after_id = ?1", params![id])?.into_iter().next())
}

/// Store a change, a new one or in the place of its earlier version. One this
/// build cannot read keeps what it says.
pub(super) fn put<C: Kept>(c: &Connection, op: &Operation<C>) -> DbResult<()> {
    let pause = op.pause.as_ref();
    let known = (!op.known.is_empty())
        .then(|| json(&op.known))
        .transpose()?;
    let done = c.execute(
        "UPDATE write_operations SET
            state = ?2, queued = ?3, unsure = ?4, outdated = ?5, after_id = ?6, failures = ?7,
            not_before_ms = ?8, anchored_at_ms = ?9, sent_by = ?10, last_error = ?11,
            made_for = ?12, changed_at_ms = ?13, announced = ?14, taken_back = ?15,
            by_itself = ?16, item_id = ?17, tells = ?18, mail = ?19, stands_as = ?20,
            known = ?21, looked = ?22, unfinished = ?23, creation_key = ?24,
            was_seen = ?25, since_json = ?26
          WHERE id = ?1",
        params![
            op.id,
            op.state.word(),
            op.queued,
            op.unsure,
            op.outdated,
            op.after,
            op.failures,
            pause.map(|p| p.not_before_ms),
            pause.map(|p| p.anchored_at_ms),
            op.sent_by,
            op.last_error.as_ref().map(json).transpose()?,
            op.made_for,
            op.changed_at_ms,
            op.announced,
            op.taken_back,
            op.by_itself,
            op.item,
            op.tells,
            op.mail.map(MailConsent::word),
            op.stands_as,
            known,
            op.looked,
            op.unfinished,
            op.key,
            op.was_seen,
            op.since.as_ref().map(json).transpose()?,
        ],
    )?;
    let Some(change) = &op.change else {
        return Ok(());
    };
    let written = change.written()?;
    let occurrences = (!op.occurrences.is_empty())
        .then(|| json(&op.occurrences))
        .transpose()?;
    if done > 0 {
        c.execute(
            "UPDATE write_operations SET
                kind = ?2, title = ?3, version = ?4, base_json = ?5, target_json = ?6,
                fields_json = ?7, occurrences_json = ?8
              WHERE id = ?1",
            params![
                op.id,
                op.kind.word(),
                op.title,
                VERSION,
                written.base,
                written.target,
                written.fields,
                occurrences,
            ],
        )?;
        return Ok(());
    }
    c.execute(
        "INSERT INTO write_operations
            (id, account_id, list_id, item_id, kind, state, title, version, base_json,
             target_json, fields_json, queued, unsure, outdated, after_id, failures,
             not_before_ms, anchored_at_ms, sent_by, last_error, made_for, created_at_ms,
             changed_at_ms, announced, taken_back, by_itself, tells, mail, stands_as, known,
             looked, unfinished, creation_key, was_seen, occurrences_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                 ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31,
                 ?32, ?33, ?34, ?35)",
        params![
            op.id,
            op.account,
            op.list,
            op.item,
            op.kind.word(),
            op.state.word(),
            op.title,
            VERSION,
            written.base,
            written.target,
            written.fields,
            op.queued,
            op.unsure,
            op.outdated,
            op.after,
            op.failures,
            pause.map(|p| p.not_before_ms),
            pause.map(|p| p.anchored_at_ms),
            op.sent_by,
            op.last_error.as_ref().map(json).transpose()?,
            op.made_for,
            op.created_at_ms,
            op.changed_at_ms,
            op.announced,
            op.taken_back,
            op.by_itself,
            op.tells,
            op.mail.map(MailConsent::word),
            op.stands_as,
            known,
            op.looked,
            op.unfinished,
            op.key,
            op.was_seen,
            occurrences,
        ],
    )?;
    Ok(())
}

/// `holder` still waits for the answer to the change `id`, or for its turn, so nobody takes it
/// for lost ([`lost_in`]).
pub(super) fn is_held(c: &Connection, id: &str, holder: &str, now: i64) -> DbResult<()> {
    let mut stmt = c.prepare_cached(
        "UPDATE write_operations SET changed_at_ms = ?3
          WHERE id = ?1 AND sent_by = ?2 AND state = ?4",
    )?;
    let sending = OperationState::Sending.word();
    stmt.execute(params![id, holder, now, sending])?;
    Ok(())
}

/// Where the change `id` stands among all of them.
pub(super) fn seq_of(c: &Connection, id: &str) -> DbResult<Option<i64>> {
    let sql = "SELECT seq FROM write_operations WHERE id = ?1";
    Ok(c.query_row(sql, [id], |r| r.get(0)).optional()?)
}

/// The change `id` takes the place `seq`, which is free.
pub(super) fn stands_at(c: &Connection, id: &str, seq: i64) -> DbResult<()> {
    let sql = "UPDATE write_operations SET seq = ?2 WHERE id = ?1";
    c.execute(sql, params![id, seq])?;
    Ok(())
}

pub(super) fn remove(c: &Connection, id: &str) -> DbResult<()> {
    c.execute("DELETE FROM write_operations WHERE id = ?1", [id])?;
    Ok(())
}

/// The change `id` is made in the container `place` (account and list) from here on.
pub(super) fn goes_to(c: &Connection, id: &str, (account, list): (&str, &str)) -> DbResult<()> {
    let sql = "UPDATE write_operations SET account_id = ?2, list_id = ?3 WHERE id = ?1";
    c.execute(sql, params![id, account, list])?;
    Ok(())
}

/// What the change `id` creates takes the place of nothing.
pub(super) fn forget_origin(c: &Connection, id: &str) -> DbResult<()> {
    let sql = "UPDATE write_operations SET origin_list = NULL, origin_item = NULL WHERE id = ?1";
    c.execute(sql, [id])?;
    Ok(())
}

/// Keep `photo` as the picture of the contact the change `id` creates; `None`: it has none.
pub(super) fn keep_photo(c: &Connection, id: &str, photo: Option<&ContactPhoto>) -> DbResult<()> {
    c.execute(
        "DELETE FROM new_contact_photos WHERE operation_id = ?1",
        [id],
    )?;
    if let Some(photo) = photo {
        c.execute(
            "INSERT INTO new_contact_photos (operation_id, content_type, data)
             VALUES (?1, ?2, ?3)",
            params![id, photo.content_type, photo.data],
        )?;
    }
    Ok(())
}

/// The picture of the contact the change `id` creates.
pub(super) fn photo_of(c: &Connection, id: &str) -> DbResult<Option<ContactPhoto>> {
    let sql = "SELECT content_type, data FROM new_contact_photos WHERE operation_id = ?1";
    let photo = c.query_row(sql, [id], |r| {
        Ok(ContactPhoto {
            content_type: r.get(0)?,
            data: r.get(1)?,
        })
    });
    Ok(photo.optional()?)
}

/// From when on what is kept for [`NAMES_KEPT`] is too old at `now`.
fn too_old(now: i64) -> i64 {
    now.saturating_sub(i64::try_from(NAMES_KEPT.as_millis()).unwrap_or(i64::MAX))
}

/// What `request` asked for goes out now.
pub(super) fn heed(c: &Connection, request: &str, now: i64) -> DbResult<()> {
    let forget = "DELETE FROM heeded_requests WHERE heeded_at_ms < ?1";
    c.execute(forget, [too_old(now)])?;
    let keep = "INSERT OR REPLACE INTO heeded_requests (request, heeded_at_ms) VALUES (?1, ?2)";
    c.execute(keep, params![request, now])?;
    Ok(())
}

/// Whether what `request` asked for went out already.
pub(super) fn is_heeded(c: &Connection, request: &str) -> DbResult<bool> {
    let sql = "SELECT EXISTS (SELECT 1 FROM heeded_requests WHERE request = ?1)";
    Ok(c.query_row(sql, [request], |r| r.get(0))?)
}

/// The item Aperio named `name` stands as `item` in the container `place` (account and
/// list).
pub(super) fn name_became(
    c: &Connection,
    name: &str,
    (account, list): (&str, &str),
    item: &str,
    now: i64,
) -> DbResult<()> {
    // By its name the new part of a split series is found until the old one is cut.
    c.execute(
        "DELETE FROM own_names WHERE named_at_ms < ?1 AND name NOT IN (
            SELECT json_extract(tail_json, '$.event.id') FROM series_splits
             WHERE tail_json IS NOT NULL)",
        [too_old(now)],
    )?;
    c.execute(
        "INSERT OR REPLACE INTO own_names (name, account_id, list_id, item_id, named_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![name, account, list, item, now],
    )?;
    Ok(())
}

/// The names Aperio gave the items of `list` it created there, by the keys they go by now.
pub(super) fn own_names(
    c: &Connection,
    account: &str,
    list: &str,
) -> DbResult<HashMap<String, String>> {
    let sql = "SELECT item_id, name FROM own_names WHERE account_id = ?1 AND list_id = ?2";
    let mut stmt = c.prepare_cached(sql)?;
    let names = stmt.query_map([account, list], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(names.collect::<Result<_, _>>()?)
}

/// The key of what the item Aperio named `name` became; `None` where that never stood,
/// or too long ago.
pub(super) fn became(c: &Connection, account: &str, name: &str) -> DbResult<Option<String>> {
    let sql = "SELECT item_id FROM own_names WHERE account_id = ?1 AND name = ?2";
    let mut stmt = c.prepare_cached(sql)?;
    Ok(stmt.query_row([account, name], |r| r.get(0)).optional()?)
}

/// The account, the container and the key of what the item Aperio named `name` became;
/// `None` as for [`became`].
pub(super) fn place_of(c: &Connection, name: &str) -> DbResult<Option<(String, String, String)>> {
    let sql = "SELECT account_id, list_id, item_id FROM own_names WHERE name = ?1";
    let mut stmt = c.prepare_cached(sql)?;
    let place = stmt.query_row([name], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
    Ok(place.optional()?)
}

/// Whether a change of the item with the key `item` is kept, in whichever state.
pub(super) fn is_kept(c: &Connection, item: &str) -> DbResult<bool> {
    let mut stmt = c.prepare_cached("SELECT 1 FROM write_operations WHERE item_id = ?1")?;
    Ok(stmt.exists([item])?)
}

/// Keep only the newest changes that arrived, and those you were not told of.
pub(super) fn trim_arrived(c: &Connection) -> DbResult<()> {
    c.execute(
        "DELETE FROM write_operations WHERE seq IN (
            SELECT seq FROM write_operations WHERE state = ?1 AND announced = 1
             ORDER BY changed_at_ms DESC, seq DESC LIMIT -1 OFFSET ?2)",
        params![OperationState::Landed.word(), ARRIVED_KEPT],
    )?;
    Ok(())
}

const LANE: &str = "paused, failures, not_before_ms, anchored_at_ms, last_error";

fn read_lane(r: &Row<'_>) -> rusqlite::Result<Lane> {
    Ok(Lane {
        paused: r.get(0)?,
        failures: r.get(1)?,
        pause: pause_of(r, 2, 3)?,
        last_error: error_of(r, 4)?,
    })
}

/// What holds all changes of the account.
pub(super) fn lane(c: &Connection, account: &str) -> DbResult<Lane> {
    lane_of(c, account, GateScope::Account)
}

/// What holds the changes of `scope`.
pub(super) fn lane_of(c: &Connection, account: &str, scope: GateScope) -> DbResult<Lane> {
    let sql = format!("SELECT {LANE} FROM write_lanes WHERE account_id = ?1 AND scope = ?2");
    let lane = c.query_row(&sql, [account, scope.word()], read_lane);
    Ok(lane.optional()?.unwrap_or_default())
}

/// What holds all changes of the accounts, by account; one nothing holds may be
/// missing.
pub(super) fn lanes(c: &Connection) -> DbResult<BTreeMap<String, Lane>> {
    let sql = format!("SELECT {LANE}, account_id FROM write_lanes WHERE scope = ?1");
    let mut stmt = c.prepare_cached(&sql)?;
    let rows = stmt.query_map([GateScope::Account.word()], |r| {
        Ok((r.get(5)?, read_lane(r)?))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(super) fn put_lane(c: &Connection, account: &str, lane: &Lane) -> DbResult<()> {
    put_lane_of(c, account, GateScope::Account, lane)
}

pub(super) fn put_lane_of(
    c: &Connection,
    account: &str,
    scope: GateScope,
    lane: &Lane,
) -> DbResult<()> {
    if *lane == Lane::default() {
        c.execute(
            "DELETE FROM write_lanes WHERE account_id = ?1 AND scope = ?2",
            [account, scope.word()],
        )?;
        return Ok(());
    }
    c.execute(
        "INSERT INTO write_lanes
            (account_id, scope, paused, failures, not_before_ms, anchored_at_ms, last_error)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(account_id, scope) DO UPDATE SET
            paused = excluded.paused, failures = excluded.failures,
            not_before_ms = excluded.not_before_ms, anchored_at_ms = excluded.anchored_at_ms,
            last_error = excluded.last_error",
        params![
            account,
            scope.word(),
            lane.paused,
            lane.failures,
            lane.pause.as_ref().map(|p| p.not_before_ms),
            lane.pause.as_ref().map(|p| p.anchored_at_ms),
            lane.last_error.as_ref().map(json).transpose()?,
        ],
    )?;
    Ok(())
}

/// Something of the family `reached` came through at the account, or it became
/// another (`None`): nothing holds these changes but you.
pub(crate) fn clear_lane(
    c: &Connection,
    account: &str,
    reached: Option<Family>,
) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM write_lanes
          WHERE account_id = ?1 AND NOT paused AND (?3 IS NULL OR scope IN (?2, ?3))",
        params![
            account,
            GateScope::Account.word(),
            reached.map(Family::word)
        ],
    )?;
    c.execute(
        "UPDATE write_lanes
            SET failures = 0, not_before_ms = NULL, anchored_at_ms = NULL, last_error = NULL
          WHERE account_id = ?1 AND paused",
        [account],
    )?;
    Ok(())
}

/// How long a running Aperio may send without saying that it still does.
pub(super) const LEASE: Duration = Duration::from_secs(90);

/// Take the right to send for `holder`, or keep it: `false` while another
/// running Aperio on this database has it. An end further away than the right
/// ever lasts was set by a clock that ran ahead, and counts as passed.
pub(super) fn take_lease(c: &Connection, holder: &str, now: i64) -> DbResult<bool> {
    let lasts = lease_ms();
    let held: Option<(String, i64)> = c
        .query_row("SELECT holder, expires_at_ms FROM write_lease", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    let mine = held.as_ref().is_some_and(|(by, _)| by == holder);
    let running = held.is_some_and(|(_, ends)| ends > now && ends <= now.saturating_add(lasts));
    if !mine && running {
        return Ok(false);
    }
    c.execute(
        "INSERT INTO write_lease (one, holder, expires_at_ms) VALUES (1, ?1, ?2)
         ON CONFLICT(one) DO UPDATE SET
            holder = excluded.holder, expires_at_ms = excluded.expires_at_ms",
        params![holder, now.saturating_add(lasts)],
    )?;
    Ok(true)
}

fn lease_ms() -> i64 {
    i64::try_from(LEASE.as_millis()).unwrap_or(i64::MAX)
}

/// How long until the request of `op`, sent by another running Aperio, counts as
/// one nobody waits for any more: none takes longer than the right to send lasts.
pub(super) fn lost_in<C>(op: &Operation<C>, now: i64) -> Duration {
    LEASE.saturating_sub(Duration::from_millis(now.abs_diff(op.changed_at_ms)))
}

/// The requests nobody waits for any more: those of `holder` that are not in
/// `flying`, and another's that went out too long ago ([`lost_in`]). Whether they
/// arrived nobody knows, so they are looked up. These changes.
pub(super) fn free_lost(
    c: &Connection,
    holder: &str,
    flying: &HashSet<String>,
    now: i64,
) -> DbResult<Vec<AnyOperation>> {
    let mut freed = Vec::new();
    let sent = OperationState::Sending.word();
    for mut op in select::<AnyChange>(c, "state = ?1", params![sent])? {
        let lost = if op.is_sent_by(holder) {
            !flying.contains(&op.id)
        } else {
            lost_in(&op, now).is_zero()
        };
        if lost {
            op.rest(OperationState::Waiting, now);
            op.unsure = true;
            op.queued = true;
            put(c, &op)?;
            split::cut_waits_too(c, &op.id)?;
            freed.push(op);
        }
    }
    Ok(freed)
}

/// The clock may have been set back: a pause that began later than now starts
/// again from now, once ([`GateEntry::at`]).
pub(super) fn settle_clock(c: &Connection, now: i64) -> DbResult<()> {
    for table in ["write_lanes", "write_operations"] {
        let mut stmt = c.prepare_cached(&format!(
            "SELECT rowid, not_before_ms, anchored_at_ms FROM {table} WHERE anchored_at_ms > ?1"
        ))?;
        let later = stmt.query_map([now], |r| Ok((r.get(0)?, pause_of(r, 1, 2)?)))?;
        let later: Vec<(i64, Option<GateEntry>)> = later.collect::<Result<_, _>>()?;
        for (id, pause) in later {
            let Some(pause) = pause.map(|pause| pause.at(now)) else {
                continue;
            };
            c.execute(
                &format!(
                    "UPDATE {table} SET not_before_ms = ?2, anchored_at_ms = ?3 WHERE rowid = ?1"
                ),
                params![id, pause.not_before_ms, pause.anchored_at_ms],
            )?;
        }
    }
    Ok(())
}

/// Let another running Aperio send at once.
pub(super) fn end_lease(c: &Connection, holder: &str) -> DbResult<()> {
    c.execute(
        "UPDATE write_lease SET expires_at_ms = 0 WHERE holder = ?1",
        [holder],
    )?;
    Ok(())
}

/// The account goes: what has not arrived never will, and stays readable (E9),
/// with the account's name. Asked before the account's row goes, and once more
/// where another device deleted the account too.
pub(crate) fn give_up_account(c: &Connection, account: &str) -> DbResult<()> {
    // A save still waiting for its first answer says itself how it ended.
    c.execute(
        "DELETE FROM write_operations WHERE account_id = ?1 AND queued = 0",
        [account],
    )?;
    let sql = format!(
        "UPDATE write_operations
            SET state = ?2, sent_by = NULL, after_id = NULL, stands_as = NULL, unfinished = 0,
                was_seen = 0, since_json = NULL,
                -- What was turned away before, and told, ends no other way now.
                announced = CASE WHEN state = '{refused}' THEN announced ELSE 0 END
          WHERE account_id = ?1 AND state IN {shown}",
        refused = OperationState::Refused.word(),
        shown = shown_states()
    );
    c.execute(&sql, params![account, OperationState::GivenUp.word()])?;
    // A series of another account whose new part was to come here stays whole.
    let mut stmt = c.prepare(
        "SELECT s.tail_id FROM series_splits s JOIN write_operations o ON o.id = s.tail_id
          WHERE s.stands = 0 AND o.account_id = ?1",
    )?;
    let new_parts = stmt.query_map([account], |r| r.get::<_, String>(0))?;
    for new_part in new_parts.collect::<Result<Vec<_>, _>>()? {
        split::new_part_refused(c, &new_part, now_ms())?;
    }
    c.execute(
        "UPDATE write_operations
            SET account_name = COALESCE(
                (SELECT display_name FROM accounts WHERE id = ?1), account_name)
          WHERE account_id = ?1",
        [account],
    )?;
    c.execute("DELETE FROM write_lanes WHERE account_id = ?1", [account])?;
    // What another account is still to create takes the place of nothing any more.
    c.execute(
        "UPDATE write_operations SET origin_list = NULL, origin_item = NULL
          WHERE account_id <> ?1
            AND id IN (SELECT operation_id FROM replaced_items WHERE account_id = ?1 AND own = 1)",
        [account],
    )?;
    c.execute(
        "DELETE FROM replaced_items WHERE account_id = ?1",
        [account],
    )?;
    // Its meetings can only be joined from now on, by the links in their events.
    c.execute(
        "DELETE FROM event_meetings WHERE account_id = ?1",
        [account],
    )?;
    Ok(())
}

pub(super) fn json<T: Serialize>(value: &T) -> DbResult<String> {
    serde_json::to_string(value)
        .map_err(|err| DbError::Invariant(format!("a waiting change is not serialisable: {err}")))
}

fn read<C: Kept>(r: &Row<'_>) -> rusqlite::Result<Operation<C>> {
    let (kind, state): (String, String) = (r.get(4)?, r.get(5)?);
    let (kind, state) = (
        OperationKind::from_word(&kind),
        OperationState::from_word(&state),
    );
    let change = match (kind, r.get::<_, u32>(7)?) {
        (Some(kind), VERSION) => {
            let written = Written {
                base: r.get(8)?,
                target: r.get(9)?,
                fields: r.get(10)?,
            };
            C::read(kind, &written)
        }
        _ => None,
    };
    let occurrences = r.get::<_, Option<String>>(35)?;
    let occurrences = occurrences.map_or(Ok(Vec::new()), |rows| serde_json::from_str(&rows));
    // A new series is not made without the occurrences it is to have.
    let change = change.filter(|_| occurrences.is_ok());
    // Unread, nothing of it can be sent: it is yours to decide.
    let state = match state {
        Some(state) if change.is_some() || !state.is_open() => state,
        _ => OperationState::Question,
    };
    let consent: Option<String> = r.get(28)?;
    let known: Option<String> = r.get(30)?;
    let since: Option<String> = r.get(38)?;
    Ok(Operation {
        id: r.get(0)?,
        account: r.get(1)?,
        list: r.get(2)?,
        item: r.get(3)?,
        kind: kind.unwrap_or(OperationKind::EditTask),
        state,
        title: r.get(6)?,
        change,
        queued: r.get(11)?,
        unsure: r.get(12)?,
        outdated: r.get(13)?,
        after: r.get(14)?,
        failures: r.get(15)?,
        pause: pause_of(r, 16, 17)?,
        sent_by: r.get(18)?,
        last_error: error_of(r, 19)?,
        made_for: r.get(20)?,
        account_name: r.get(21)?,
        announced: r.get(22)?,
        created_at_ms: r.get(23)?,
        changed_at_ms: r.get(24)?,
        taken_back: r.get(25)?,
        by_itself: r.get(26)?,
        tells: r.get(27)?,
        mail: consent.as_deref().and_then(MailConsent::from_word),
        stands_as: r.get(29)?,
        known: known
            .and_then(|known| serde_json::from_str(&known).ok())
            .unwrap_or_default(),
        looked: r.get(31)?,
        unfinished: r.get(32)?,
        key: r.get(33)?,
        was_seen: r.get(34)?,
        occurrences: occurrences.unwrap_or_default(),
        origin: origin_of(r, 36, 37)?,
        since: since.and_then(|since| serde_json::from_str(&since).ok()),
        split: r.get::<_, Option<u8>>(39)?.map(|part| match part {
            0 => SplitPart::New,
            1 => SplitPart::Waits,
            2 => SplitPart::Cut,
            _ => SplitPart::TakenBack,
        }),
    })
}

fn origin_of(r: &Row<'_>, list: usize, item: usize) -> rusqlite::Result<Option<PendingOrigin>> {
    let (list, item): (Option<String>, Option<String>) = (r.get(list)?, r.get(item)?);
    Ok(list.zip(item).map(|(list_id, item)| PendingOrigin {
        list_id,
        of_series: item.contains(cal_core::OVERRIDE_ID_MARKER),
    }))
}

fn pause_of(r: &Row<'_>, ends: usize, anchor: usize) -> rusqlite::Result<Option<GateEntry>> {
    let (ends, anchor): (Option<i64>, Option<i64>) = (r.get(ends)?, r.get(anchor)?);
    Ok(ends.zip(anchor).map(|(ends, anchor)| entry(ends, anchor)))
}

/// What the provider said last. Another build may have written it in a form this
/// one does not know: the change waits just as well without its reason.
fn error_of(r: &Row<'_>, column: usize) -> rusqlite::Result<Option<WriteError>> {
    let text: Option<String> = r.get(column)?;
    Ok(text.and_then(|text| serde_json::from_str(&text).ok()))
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
