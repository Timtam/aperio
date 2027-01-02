//! A change that waits for its provider (stage 4 of the pending changes,
//! `DESIGN-write-operations.md` §3 and §9.4): what is kept of it, what an
//! adapter's answer makes of it, how long it waits, how a later change of the
//! same task joins it, and what is still to be sent once somebody else changed
//! the task meanwhile.
//!
//! These are the rules; they read no clock and keep nothing. The host stores
//! the changes, one journal per device, and carries them out
//! (`host_core::operations`). Nearly every change to a task, a contact or an event can
//! wait: a new one, an edit, a deletion, a move, an answer to an invitation, a split of a
//! series, what a completed turn of a repeating task leaves to create, and what a meeting
//! needs ([`crate::booked_meeting`]). Which changes of an event cannot, says
//! [`crate::event_change::can_wait`], and which new ones,
//! [`crate::NewEvent::can_wait_to_be_made`]. What of a change is the same for all is
//! [`crate::change`]'s; here stands what only a task knows, above all its turns.

use std::cmp::Ordering;
use std::time::Duration;

use chrono::{NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

use crate::account_gate::LONGEST_WAIT;
use crate::attendee::MailTo;
pub use crate::change::{
    changed, is_own_name, own_name, unique_part, Change, Found, Item, Next, Remaining,
};
use crate::contact_diff::{self, contact_against_deletion, with_contact_fields, ContactField};
use crate::message::{key, Sentence};
use crate::spawn::{is_counted_down, next_trigger, turn_day};
use crate::step_write::OCCURRENCES_STEP;
use crate::task_diff::{
    brought_times, changed_task_fields, completes_a_turn, due_time, planned_time, unfit_times,
    with_task_fields, TaskField,
};
use crate::{
    recurrence_needs_extras, Contact, Error, ErrorClass, Landed, Task, TaskRecurrence, TaskStatus,
    WriteError,
};

/// What a waiting change does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum OperationKind {
    CreateTask,
    EditTask,
    DeleteTask,
    /// The next turn of a repeating task you completed, where its provider cannot
    /// hold the rule ([`crate::follows_completion`]).
    NextTurn,
    /// The turn you completed, kept as done where the provider moves the task on
    /// to its next one.
    TurnRecord,
    CreateContact,
    EditContact,
    DeleteContact,
    CreateEvent,
    EditEvent,
    DeleteEvent,
    /// Your answer to an invitation.
    AnswerEvent,
    /// The meeting of an event you changed takes its title and its time.
    EditMeeting,
    /// The meeting of an event you deleted goes along.
    DeleteMeeting,
}

/// What a change is made to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    Task,
    Contact,
    Event,
    /// A meeting at a videoconference service.
    Meeting,
}

impl Subject {
    pub const ALL: [Self; 4] = [Self::Task, Self::Contact, Self::Event, Self::Meeting];

    /// The word the store names it by.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Contact => "contact",
            Self::Event => "event",
            Self::Meeting => "meeting",
        }
    }
}

impl OperationKind {
    /// Every kind.
    pub const ALL: [Self; 14] = [
        Self::CreateTask,
        Self::EditTask,
        Self::DeleteTask,
        Self::NextTurn,
        Self::TurnRecord,
        Self::CreateContact,
        Self::EditContact,
        Self::DeleteContact,
        Self::CreateEvent,
        Self::EditEvent,
        Self::DeleteEvent,
        Self::AnswerEvent,
        Self::EditMeeting,
        Self::DeleteMeeting,
    ];

    /// The word the journal names it by.
    pub const fn word(self) -> &'static str {
        match self {
            Self::CreateTask => "task.create",
            Self::EditTask => "task.edit",
            Self::DeleteTask => "task.delete",
            Self::NextTurn => "task.turn",
            Self::TurnRecord => "task.record",
            Self::CreateContact => "contact.create",
            Self::EditContact => "contact.edit",
            Self::DeleteContact => "contact.delete",
            Self::CreateEvent => "event.create",
            Self::EditEvent => "event.edit",
            Self::DeleteEvent => "event.delete",
            Self::AnswerEvent => "event.answer",
            Self::EditMeeting => "meeting.edit",
            Self::DeleteMeeting => "meeting.delete",
        }
    }

    /// What it is made to.
    pub const fn subject(self) -> Subject {
        match self {
            Self::CreateTask
            | Self::EditTask
            | Self::DeleteTask
            | Self::NextTurn
            | Self::TurnRecord => Subject::Task,
            Self::CreateContact | Self::EditContact | Self::DeleteContact => Subject::Contact,
            Self::CreateEvent | Self::EditEvent | Self::DeleteEvent | Self::AnswerEvent => {
                Subject::Event
            }
            Self::EditMeeting | Self::DeleteMeeting => Subject::Meeting,
        }
    }

    pub const fn is_deletion(self) -> bool {
        matches!(
            self,
            Self::DeleteTask | Self::DeleteContact | Self::DeleteEvent | Self::DeleteMeeting
        )
    }

    /// Whether its provider has nothing yet of what it is made to: you created that.
    pub const fn is_new(self) -> bool {
        matches!(
            self,
            Self::CreateTask | Self::CreateContact | Self::CreateEvent
        )
    }

    /// Whether it creates a task beside the one that was completed. That one shows
    /// nothing of it, and its own changes go their way.
    pub const fn is_of_a_turn(self) -> bool {
        matches!(self, Self::NextTurn | Self::TurnRecord)
    }

    /// Whether it creates something.
    pub const fn creates(self) -> bool {
        self.is_new() || self.is_of_a_turn()
    }

    /// Whether it goes to its provider in a request of its own, never as one with a save
    /// of what it is made to.
    pub const fn stands_alone(self) -> bool {
        matches!(self, Self::AnswerEvent)
    }

    /// The kind a stored word names; `None` for a word this build does not
    /// know.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }
}

/// Who makes a save, and so whether anybody is there to be told that it was turned
/// away.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum SavedBy {
    /// You, where a surface says what becomes of it.
    #[default]
    You,
    /// You, where none does: on the home screen's widget, or asked of Siri.
    Widget,
    /// Aperio by itself, as with what the morning carries over.
    Aperio,
}

impl SavedBy {
    /// Whether it is said at once that the save was turned away. Any other stays in
    /// the list, which says so.
    pub const fn is_told(self) -> bool {
        matches!(self, Self::You)
    }
}

/// Who asks for something new or for another status, and as what.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct Asked {
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<SavedBy>", optional))]
    pub by: SavedBy,
    /// The id (a UUID) of a request that is kept until it was heard what became of it, as
    /// one asked of Siri is, or a tick on the widget. Asked for again under the same id,
    /// nothing more is created or changed.
    #[serde(default)]
    pub request: Option<String>,
}

impl From<SavedBy> for Asked {
    fn from(by: SavedBy) -> Self {
        Self { by, request: None }
    }
}

/// Where a change stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum OperationState {
    /// To be sent, or sent and to be looked up.
    Waiting,
    /// A request for it is on its way. Found after a restart, nobody knows
    /// whether it arrived.
    Sending,
    /// You decide: somebody else changed the same thing.
    Question,
    /// The provider turned it away for good. It stays in the list until you
    /// try again or discard it (E5, F7, E11).
    Refused,
    /// Its account is gone. It stays readable (E9).
    GivenUp,
    /// It arrived.
    Landed,
}

impl OperationState {
    /// Every state.
    pub const ALL: [Self; 6] = [
        Self::Waiting,
        Self::Sending,
        Self::Question,
        Self::Refused,
        Self::GivenUp,
        Self::Landed,
    ];

    /// The word the journal names it by.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Sending => "sending",
            Self::Question => "question",
            Self::Refused => "refused",
            Self::GivenUp => "given_up",
            Self::Landed => "landed",
        }
    }

    /// The state a stored word names; `None` for a word this build does not
    /// know.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.word() == word)
    }

    /// Whether the change may still reach the provider without you asking for
    /// it anew: its task shows what you want, not what the provider holds.
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Waiting | Self::Sending | Self::Question)
    }

    /// Whether you are told once a change stands here: it needs you, or it is
    /// over.
    pub const fn is_news(self) -> bool {
        !matches!(self, Self::Waiting | Self::Sending)
    }

    /// Whether you can discard a change that stands here. One on its way may be
    /// arriving, and one that arrived cannot be taken back.
    pub const fn can_discard(self) -> bool {
        !matches!(self, Self::Sending | Self::Landed)
    }
}

/// That Aperio asks you before a change of this kind goes out, and why: somebody gets
/// mail with it. `None` where nobody does.
pub fn mail_before(kind: OperationKind, mails: Option<MailTo>) -> Option<Sentence> {
    let said = match (kind, mails?) {
        (OperationKind::AnswerEvent, _) => "answer",
        (_, MailTo::Organizer) => "decline",
        (_, MailTo::Guests) if kind.is_deletion() => "delete",
        (_, MailTo::Guests) => "edit",
    };
    let of = match kind.subject() {
        Subject::Meeting => "_meeting",
        _ => "",
    };
    Some(key(format!("pendingChanges.mail.before.{said}{of}")))
}

/// What a task, a contact or an event says about a change of it that has not arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum PendingMark {
    /// Not sent yet: it shows what you saved.
    NotSent,
    /// It went out, or part of it did, and no clear answer says that all of it
    /// arrived.
    Unconfirmed,
    /// It will be deleted (F1: it stays in sight until then).
    Deleting,
    /// It waits for your decision.
    Question,
    /// It will be deleted, once you have decided so.
    DeletionQuestion,
    /// Your change was turned away: it shows what the provider holds.
    NotSaved,
}

/// Whether an item with this mark is on its way out: Aperio leaves it alone and
/// counts it no more. Saving it yourself takes the deletion back, so nothing that
/// writes several tasks at once may write it.
pub fn is_leaving(mark: Option<PendingMark>) -> bool {
    matches!(
        mark,
        Some(PendingMark::Deleting | PendingMark::DeletionQuestion)
    )
}

/// The mark of an item with a change of this kind in this state; `None` for one
/// that is over, and for one that creates another task beside it. `taken_back`: a deletion you
/// do not want any more, so the item stays. `unsure`: a request of it went out that
/// may have arrived.
pub const fn pending_mark(
    kind: OperationKind,
    taken_back: bool,
    state: OperationState,
    unsure: bool,
) -> Option<PendingMark> {
    if kind.is_of_a_turn() {
        return None;
    }
    match (state, kind.is_deletion() && !taken_back) {
        (OperationState::Waiting, false) if !unsure => Some(PendingMark::NotSent),
        (OperationState::Waiting | OperationState::Sending, false) => {
            Some(PendingMark::Unconfirmed)
        }
        (OperationState::Waiting | OperationState::Sending, true) => Some(PendingMark::Deleting),
        (OperationState::Question, false) => Some(PendingMark::Question),
        (OperationState::Question, true) => Some(PendingMark::DeletionQuestion),
        (OperationState::Refused, _) => Some(PendingMark::NotSaved),
        (OperationState::GivenUp | OperationState::Landed, _) => None,
    }
}

/// Whether mail may go out with a change that waited: what did not go out with the save
/// itself needs your word (E12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MailConsent {
    /// You are asked.
    Asked,
    /// You agreed. That holds until the change arrives, or you change it.
    Given,
}

impl MailConsent {
    /// The word the journal names it by.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Asked => "asked",
            Self::Given => "given",
        }
    }

    /// The consent a stored word names; `None`, not asked yet, for a word this build
    /// does not know.
    pub fn from_word(word: &str) -> Option<Self> {
        [Self::Asked, Self::Given]
            .into_iter()
            .find(|consent| consent.word() == word)
    }
}

/// Why nothing can reach an account just now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum Hold {
    /// The provider is busy.
    Busy,
    /// No connection was made.
    Offline,
    /// The account must be signed in to again.
    SignIn,
}

/// What a provider's answer makes of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
    /// The change arrived.
    Landed,
    /// Nothing was changed, and nothing else would reach the account either:
    /// all its changes wait.
    Held(Hold),
    /// It may have arrived, or did in part. The item is read before anything
    /// is sent again; the account's other changes go on.
    Unsure,
    /// The provider has another version of the item than the one the change was
    /// made from: it is read, and the change laid over it.
    Outdated,
    /// Turned away for good.
    Refused,
}

/// What a failure makes of a change of `kind`. A deletion of something that is
/// gone is done. A change that stands in part counts by what stopped the rest,
/// but is never as good as unsent. What is to be created has no other version, and
/// where it stands in part it is looked for, never created once more, unless what is
/// missing are occurrences of a series, and its provider refuses those for good.
pub fn step_outcome(kind: OperationKind, err: &Error) -> StepOutcome {
    if kind.is_deletion() && err.class() == ErrorClass::NotFound {
        return StepOutcome::Landed;
    }
    if err.landed() == Landed::Partly {
        let step = err.to_write_error().step;
        let is_known = !kind.is_new() || step.as_deref() == Some(OCCURRENCES_STEP);
        return match is_known && rest_is_turned_away(err) {
            true => StepOutcome::Refused,
            false => StepOutcome::Unsure,
        };
    }
    if let Some(hold) = hold(err) {
        return StepOutcome::Held(hold);
    }
    match err.landed() {
        Landed::Maybe | Landed::Partly => StepOutcome::Unsure,
        // A conflict that names its reason is another one, such as a UID that is
        // taken.
        Landed::Never
            if err.class() == ErrorClass::Conflict
                && err.refusal().is_none()
                && !kind.creates() =>
        {
            StepOutcome::Outdated
        }
        Landed::Never => StepOutcome::Refused,
    }
}

/// Whether `err` says that nothing reaches the account just now, and why.
pub fn hold(err: &Error) -> Option<Hold> {
    if err.is_provider_busy() {
        return Some(Hold::Busy);
    }
    match err.class() {
        ErrorClass::Unreached => Some(Hold::Offline),
        ErrorClass::Auth => Some(Hold::SignIn),
        _ => None,
    }
}

/// Whether part of a change stands (`err`), and its provider turned the rest away.
fn rest_is_turned_away(err: &Error) -> bool {
    let cause = err.to_write_error().cause;
    err.landed() == Landed::Partly
        && cause.is_some_and(|cause| {
            let cause = Error::from(*cause);
            hold(&cause).is_none() && cause.landed() == Landed::Never
        })
}

/// Whether a save that met `err` can wait instead of failing: where the
/// account is held, and where nobody knows whether it arrived. What the
/// provider turned away is said at once, with the editor still open.
pub fn can_wait(kind: OperationKind, err: &Error) -> bool {
    match step_outcome(kind, err) {
        StepOutcome::Held(_) => true,
        StepOutcome::Unsure => !rest_is_turned_away(err),
        StepOutcome::Landed | StepOutcome::Outdated | StepOutcome::Refused => false,
    }
}

/// The first pause of Aperio's own.
const FIRST_PAUSE: Duration = Duration::from_secs(30);

/// How long to wait after `failures` failures in a row, where the provider named
/// no wait: half a minute, doubled each time, an hour at most.
pub fn pause_after(failures: u32) -> Duration {
    let doubled = 1u32
        .checked_shl(failures.saturating_sub(1))
        .and_then(|times| FIRST_PAUSE.checked_mul(times));
    doubled.map_or(LONGEST_WAIT, |pause| pause.min(LONGEST_WAIT))
}

/// An error as the journal keeps it: what it says as facts, without the text a
/// provider or the network layer put in it, which may hold a whole address or
/// answer.
#[must_use]
pub fn kept_error(err: &Error) -> WriteError {
    fn bare(mut error: WriteError) -> WriteError {
        error.detail.clear();
        error.cause = error.cause.map(|cause| Box::new(bare(*cause)));
        error
    }
    bare(err.to_write_error())
}

/// What becomes another as a turn of a repeating task is over.
const OF_THE_TURN: [TaskField; 5] = [
    TaskField::Status,
    TaskField::ScheduledDate,
    TaskField::DeadlineDate,
    TaskField::Recurrence,
    TaskField::Resurface,
];

/// [`OF_THE_TURN`] by a repeat nobody here can read.
const OF_AN_UNREAD_TURN: [TaskField; 8] = [
    TaskField::Status,
    TaskField::ScheduledDate,
    TaskField::ScheduledTime,
    TaskField::ScheduledEnd,
    TaskField::DeadlineDate,
    TaskField::DeadlineTime,
    TaskField::Recurrence,
    TaskField::Resurface,
];

/// The days of a turn.
const DAYS_OF_A_TURN: [TaskField; 2] = [TaskField::ScheduledDate, TaskField::DeadlineDate];

/// When a turn is, by a repeat nobody here can read: it may come again on the same day.
const WHEN_A_TURN_IS: [TaskField; 5] = [
    TaskField::ScheduledDate,
    TaskField::ScheduledTime,
    TaskField::ScheduledEnd,
    TaskField::DeadlineDate,
    TaskField::DeadlineTime,
];

/// What a turn of a task says of when it is.
fn when(is_unread: bool) -> &'static [TaskField] {
    match is_unread {
        true => &WHEN_A_TURN_IS,
        false => &DAYS_OF_A_TURN,
    }
}

/// What means something in one list only.
pub const OF_THE_LIST: [TaskField; 3] =
    [TaskField::Section, TaskField::Parent, TaskField::Assignees];

/// A change of a task, as it waits. Or a task to create beside it
/// ([`Self::creation`]).
pub type TaskChange = Change<Task>;

/// A change of a contact, as it waits.
pub type ContactChange = Change<Contact>;

impl Item for Task {
    type Field = TaskField;

    const FIELDS: &'static [TaskField] = &TaskField::ALL;
    const TITLE: TaskField = TaskField::Title;
    /// As [`crate::TaskPart`].
    const OF_THE_PARTS: &'static [TaskField] = &[
        TaskField::Status,
        TaskField::Parent,
        TaskField::Section,
        TaskField::Assignees,
    ];

    /// Vikunja puts every new task in its default bucket first, others in their inbox.
    const FILED: &'static [TaskField] = &[TaskField::Section];

    fn token(field: TaskField) -> &'static str {
        field.token()
    }

    fn same(field: TaskField, a: &Self, b: &Self) -> bool {
        field.same(a, b)
    }

    fn with(row: &Self, from: &Self, fields: &[TaskField]) -> Self {
        with_task_fields(row, from, fields)
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn version(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn kind(change: &TaskChange) -> OperationKind {
        match &change.target {
            None => OperationKind::DeleteTask,
            Some(_) if !change.fields.is_empty() => OperationKind::EditTask,
            Some(_) if is_own_name(&change.base.id) => OperationKind::CreateTask,
            Some(created) if created.status == TaskStatus::Completed => OperationKind::TurnRecord,
            Some(_) => OperationKind::NextTurn,
        }
    }

    fn against_deletion(now: &Self, seen: &Self) -> Vec<TaskField> {
        let mut theirs = changed_task_fields(now, seen);
        // A provider may take a task out of its section once it is done: nobody
        // else did that.
        if now.status == TaskStatus::Completed && now.section_id.is_none() {
            theirs.retain(|field| *field != TaskField::Section);
        }
        theirs
    }

    /// A time whose day went. Times that do not fit on one side alone are nobody's
    /// clash: a task taken off its day keeps its time, and the provider drops that.
    /// The deadline and the day it is planned for do not touch each other.
    fn torn(a: &Self, b: &Self, merged: &Self) -> Vec<TaskField> {
        let before = [unfit_times(a), unfit_times(b)].concat();
        let mut torn = unfit_times(merged);
        torn.retain(|field| !before.contains(field));
        torn
    }

    /// The task is on another day: it would be completed for a turn you never saw.
    fn is_doubtful(change: &TaskChange, row: &Self, merged: &Self) -> bool {
        completes_a_turn(merged, row) && change.turn(row, false) != Turn::Same
    }

    fn is_blank(field: TaskField, task: &Self) -> bool {
        field.is_blank(task)
    }

    fn may_be(row: &Self, created: &Self) -> bool {
        let mut fields = TaskField::ALL.into_iter();
        fields.all(|field| {
            Self::FILED.contains(&field) || field.same(row, created) || field.is_blank(row)
        })
    }

    /// The next turn, of one that was completed.
    fn goes_on_by_itself(change: &TaskChange) -> &'static [TaskField] {
        match change.completes_a_turn() {
            true if change.base.unread_repeat.is_some() => &OF_AN_UNREAD_TURN,
            true => &OF_THE_TURN,
            false => &[],
        }
    }

    /// After a turn was completed, a deletion starts from the next one: that came
    /// with the change that arrived, not from somebody else. So does the change that
    /// opens the task again, which takes it back to the turn it was on, with as many
    /// left as there were.
    fn once_landed(mut change: TaskChange, landed: &TaskChange, row: &Self) -> TaskChange {
        let moved_on = row.status != TaskStatus::Completed;
        let back = moved_on && change.reopens();
        let turned = landed.completes_a_turn() && (back || change.target.is_none());
        let when = when(row.unread_repeat.is_some() || landed.base.unread_repeat.is_some());
        if let Some(target) = change.target.as_ref().filter(|_| turned) {
            let moved = |field: &TaskField| when.contains(field) && !field.same(target, row);
            let rules = row.recurrence.as_ref().zip(target.recurrence.as_ref());
            let counted = rules.is_some_and(|(now, then)| is_counted_down(now, then));
            let wants = |field: &TaskField| {
                let turns = *field == TaskField::Recurrence && counted;
                change.fields.contains(field) || moved(field) || turns
            };
            change.fields = TaskField::ALL.into_iter().filter(wants).collect();
        }
        change.starts_from(row, |field| {
            let of_turn = OF_THE_TURN.contains(&field) || when.contains(&field);
            landed.fields.contains(&field) || (turned && of_turn)
        })
    }
}

impl Item for Contact {
    type Field = ContactField;

    const FIELDS: &'static [ContactField] = &ContactField::ALL;
    const TITLE: ContactField = ContactField::Name;
    /// Who is in a group.
    const OF_THE_PARTS: &'static [ContactField] = &[ContactField::Members];

    fn token(field: ContactField) -> &'static str {
        field.token()
    }

    fn same(field: ContactField, a: &Self, b: &Self) -> bool {
        field.same(a, b)
    }

    fn alike(field: ContactField, a: &Self, b: &Self) -> bool {
        field.alike(a, b)
    }

    fn with(row: &Self, from: &Self, fields: &[ContactField]) -> Self {
        with_contact_fields(row, from, fields)
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn version(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    fn title(&self) -> &str {
        &self.display_name
    }

    fn kind(change: &ContactChange) -> OperationKind {
        match change.target {
            None => OperationKind::DeleteContact,
            Some(_) if change.fields.is_empty() => OperationKind::CreateContact,
            Some(_) => OperationKind::EditContact,
        }
    }

    fn is_called_as(row: &Self, created: &Self) -> bool {
        contact_diff::is_called_as(row, created)
    }

    fn may_be(row: &Self, created: &Self) -> bool {
        contact_diff::may_be(row, created)
    }

    fn is_blank(field: ContactField, contact: &Self) -> bool {
        field.is_blank(contact)
    }

    fn against_deletion(now: &Self, seen: &Self) -> Vec<ContactField> {
        contact_against_deletion(now, seen)
    }

    fn against_leaving(now: &Self, seen: &Self) -> Vec<ContactField> {
        changed(now, seen)
    }

    /// A listing does not tell that somebody chose another picture, and at some providers it
    /// leaves out more. The version tells that there was something.
    fn may_hide_a_change(now: &Self, seen: &Self) -> bool {
        let versions = now.etag.as_ref().zip(seen.etag.as_ref());
        versions.is_some_and(|(now, seen)| now != seen)
    }

    /// The version `landed` left is known from now on where it went out over the one known
    /// before: somebody else left another one in between. A server may name none, and the row
    /// has the one from before then, which says nothing about what the next listing says.
    fn once_landed(change: ContactChange, landed: &ContactChange, row: &Self) -> ContactChange {
        let (known, over) = (&change.base.etag, &landed.base.etag);
        let etag = match known == over {
            true => row.etag.clone().filter(|now| Some(now) != over.as_ref()),
            false => known.clone(),
        };
        let row = Self {
            etag,
            ..row.clone()
        };
        change.starts_from(&row, |field| landed.fields.contains(&field))
    }
}

impl Change<Task> {
    /// `created` to be created, now that the turn `completed` of a repeating task
    /// is over ([`crate::follows_completion`]).
    pub fn creation(completed: Task, created: Task) -> Self {
        Self {
            base: completed,
            target: Some(created),
            fields: Vec::new(),
        }
    }

    /// Whether it completes a turn of a repeating task, whose next turn comes
    /// with it (F11).
    pub fn completes_a_turn(&self) -> bool {
        completes_a_turn(&self.over(&self.base), &self.base)
    }

    /// The turn of a repeating task it completes, as that stands then; `None` for a
    /// change that completes none.
    pub fn completed_turn(&self) -> Option<Task> {
        self.completes_a_turn().then(|| self.over(&self.base))
    }

    /// What became of the turn this change completes, now that its provider has
    /// `row`. Where that keeps the rule itself, it moves the task on to the next
    /// turn once one is completed: then the task is open, on a later day. `sent`: a
    /// request for the change went out, and nobody knows whether it arrived.
    ///
    /// A later day the rule comes to is another turn, whoever completed the last
    /// one. Any other is none the change itself can tell apart from a task somebody
    /// moved, unless it was `sent`: then it arrived.
    pub fn turn(&self, row: &Task, sent: bool) -> Turn {
        let is_unread = row.unread_repeat.is_some();
        let days = |task: &Task| days(task, is_unread);
        let from = [Some(days(&self.base)), self.target.as_ref().map(days)];
        if from.contains(&Some(days(row))) {
            return Turn::Same;
        }
        if is_unread {
            // Which turn comes next nobody can say.
            let tasks = [Some(&self.base), self.target.as_ref()];
            let mut from = tasks.into_iter().flatten();
            let later = sent && from.any(|from| is_later(row, from));
            return if later { Turn::Over } else { Turn::Unknown };
        }
        let rule = row.recurrence.as_ref();
        let Some(rule) = rule.filter(|rule| !recurrence_needs_extras(rule)) else {
            // Nobody moves it on.
            return Turn::Same;
        };
        let to = row.scheduled_date.or(row.deadline_date);
        let mut from = [Some(&self.base), self.target.as_ref()]
            .into_iter()
            .flatten()
            // A provider that does not know what was moved goes by the day it has.
            .flat_map(|task| [turn_day(task), task.scheduled_date.or(task.deadline_date)])
            .flatten();
        let next = |from| self.completes_a_turn() && comes_to(rule, from, to);
        let later = |from| sent && to.is_some_and(|on| on > from);
        if from.any(|from| next(from) || later(from)) {
            Turn::Over
        } else {
            Turn::Unknown
        }
    }

    /// Whether the turn this change completes is over at its provider, which has
    /// `row` ([`Self::turn`]).
    pub fn is_past(&self, row: &Task, sent: bool) -> bool {
        completes_a_turn(&self.over(row), row) && self.turn(row, sent) == Turn::Over
    }

    /// What is left of this change once the turn it completes is over, and the
    /// provider has `row`: the days it says are that turn's, and its rule stands
    /// there where only fewer turns are left of it. `None` where that is
    /// nothing.
    #[must_use]
    pub fn past_its_turn(self, row: &Task) -> Option<Self> {
        let counted = |then: &Task| {
            let rules = row.recurrence.as_ref().zip(then.recurrence.as_ref());
            rules.is_some_and(|(now, then)| is_counted_down(now, then))
        };
        // Where it is the number from before, or may be what is left of that, yours is
        // still to come.
        let before = TaskField::Recurrence.same(row, &self.base) || counted(&self.base);
        let counted = self.target.as_ref().is_some_and(counted) && !before;
        let mut over = vec![TaskField::Status];
        over.extend(DAYS_OF_A_TURN);
        if row.unread_repeat.is_some() {
            // A time of that turn is none of the next one, where that has another.
            let others = WHEN_A_TURN_IS.into_iter();
            over.extend(others.filter(|field| !field.same(row, &self.base)));
        }
        over.extend(counted.then_some(TaskField::Recurrence));
        self.less(&over)
    }

    /// Whether it opens a task again that was completed: the turn goes on, and the
    /// next one is not to come yet.
    pub fn reopens(&self) -> bool {
        let done = |task: &Task| task.status == TaskStatus::Completed;
        self.kind() == OperationKind::EditTask
            && done(&self.base)
            && !self.target.as_ref().is_some_and(done)
    }
}

/// What a save was made from. The surface may have shown the task a while ago, and
/// until the turn of the save comes another change of the task may arrive or fail.
#[derive(Debug, Clone, PartialEq)]
pub struct MadeFrom {
    /// The task as it was shown, with what waited laid over.
    shown: Task,
    /// The provider's copy under that.
    row: Task,
}

/// What a save becomes once its turn has come.
#[derive(Debug, Clone, PartialEq)]
pub enum BroughtUp {
    /// This row is sent.
    Goes(Box<Task>),
    /// It is sent as it was made.
    AsMade,
    /// It completes a turn that is over by now. Nothing is sent: a provider
    /// without version tags would take it for the next turn.
    TurnOver,
    /// It completes a turn, and the task is on another day by now without anyone
    /// knowing why: it may be on its next turn.
    TurnUnknown,
}

/// The days a task is planned for and due on: another turn has others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Days {
    planned: Option<NaiveDate>,
    due: Option<NaiveDate>,
    at: Option<[Option<NaiveTime>; 2]>,
}

/// `is_unread`: nobody here can read how the task repeats now. It may come again on the same
/// day then, so its times count as well. A copy from before its provider's task was read
/// again does not say that itself.
fn days(task: &Task, is_unread: bool) -> Days {
    Days {
        planned: task.scheduled_date,
        due: task.deadline_date,
        at: is_unread.then(|| [planned_time(task), due_time(task)]),
    }
}

/// Whether `row` is planned for later than `from`, or due later where that says nothing: of a
/// day without a time the deadline says which turn it is.
fn is_later(row: &Task, from: &Task) -> bool {
    type At = Option<(NaiveDate, Option<NaiveTime>)>;
    let planned = |task: &Task| Some((task.scheduled_date?, planned_time(task)));
    let due = |task: &Task| Some((task.deadline_date?, due_time(task)));
    let order = |on: At, from: At| Some(on?.cmp(&from?)).filter(|it| it.is_ne());
    let planned = order(planned(row), planned(from));
    let is_at = planned_time(row).is_some();
    let due = || order(due(row), due(from)).filter(|_| !is_at);
    planned.or_else(due) == Some(Ordering::Greater)
}

/// Whether the days `rule` gives after `from` come to `on`.
fn comes_to(rule: &TaskRecurrence, from: NaiveDate, on: Option<NaiveDate>) -> bool {
    let later = |day: &NaiveDate| next_trigger(*day, rule).filter(|next| next > day);
    std::iter::successors(later(&from), later)
        .take_while(|day| on.is_some_and(|on| *day <= on))
        .any(|day| Some(day) == on)
}

/// What the saves of a running Aperio did to the turns of one task. The task
/// itself does not say why it is on another day: you may have moved the turn it
/// is on, or completed it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Turns {
    /// How many turns were completed.
    completed: u64,
    /// How many saves may have completed one, or taken the task elsewhere, with
    /// nobody knowing.
    unknown: u64,
    /// How many saves took the task to another list.
    left: u64,
    /// The days the turn it is on had, the latest last, where a save moved it.
    days: Vec<Days>,
    /// The days the turn had that was completed last.
    last: Vec<Days>,
}

/// What became of the turn a change was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// The task is still on it.
    Same,
    /// It was completed.
    Over,
    /// The task is on another day, and nobody knows why.
    Unknown,
}

impl Turns {
    /// The save `change` arrived and left `row` at the provider.
    pub fn arrived(&mut self, change: &TaskChange, row: &Task) {
        let is_unread = row.unread_repeat.is_some();
        let (from, to) = (days(&change.base, is_unread), days(row, is_unread));
        let known = self.days.last() == Some(&from);
        if change.completes_a_turn() {
            let had = std::mem::take(&mut self.days);
            self.last = if known { had } else { vec![from] };
            self.completed += 1;
        } else if from != to {
            if !known {
                self.days = vec![from];
            }
            self.days.push(to);
        }
    }

    /// A save that completes a turn or takes the task elsewhere may have done so.
    pub fn lost(&mut self) {
        self.unknown += 1;
    }

    /// Whether [`Self::lost`] was told of a save since the task was `then`.
    pub fn lost_since(&self, then: &Self) -> bool {
        self.unknown != then.unknown
    }

    /// A save took the task to another list.
    pub fn moved_away(&mut self) {
        self.left += 1;
    }

    /// Whether [`Self::moved_away`] was told of a save since the task was `then`.
    pub fn left_since(&self, then: &Self) -> bool {
        self.left != then.left
    }

    /// Whether [`Self::moved_away`] was ever told of a save. Where the task is
    /// gone, that is why.
    pub fn moved_elsewhere(&self) -> bool {
        self.left > 0
    }
}

impl MadeFrom {
    /// The task was `shown`, and the store has `row` with `waiting`, its changes
    /// that may still arrive.
    pub fn new<'a>(
        shown: Task,
        row: &Task,
        waiting: impl IntoIterator<Item = &'a TaskChange>,
    ) -> Self {
        // Where it showed a change that waits, what is under that is the store's.
        let mut covered = Vec::new();
        for change in waiting {
            let Some(target) = &change.target else {
                continue;
            };
            let shows = |field: &&TaskField| field.same(target, &shown);
            covered.extend(change.fields.iter().filter(shows));
        }
        let row = with_task_fields(&shown, row, &covered);
        Self { shown, row }
    }

    /// What the save `task` changes itself.
    pub fn own_fields(&self, task: &Task) -> Vec<TaskField> {
        changed_task_fields(task, &self.shown)
    }

    /// Whether the save `task` itself completes a turn, kept as `kept` over `row`,
    /// the provider's copy.
    pub fn completes_a_turn(&self, task: &Task, row: &Task, kept: &Task) -> bool {
        !TaskField::Status.same(task, &self.shown) && completes_a_turn(kept, row)
    }

    /// What became of the turn the save `task` was made from, now that the store
    /// has `row`: the saves of this Aperio did `now` to the task, and had done
    /// `then`.
    pub fn turn(&self, task: &Task, row: &Task, then: &Turns, now: &Turns) -> Turn {
        let is_unread = row.unread_repeat.is_some();
        let days = |task: &Task| days(task, is_unread);
        let from = [days(&self.shown), days(&self.row)];
        let on = days(row);
        let had = |turn: &[Days]| from.iter().any(|days| turn.contains(days));
        if now.completed != then.completed {
            // A read may bring the next turn before the save that completed the
            // last one is through: then it was made from that already, unless it
            // says the days of the one that is over.
            let over = had(&now.last) || now.last.contains(&days(task));
            return match from.contains(&on) && !over {
                true => Turn::Same,
                false => Turn::Over,
            };
        }
        if from.contains(&on) || (now.days.last() == Some(&on) && had(&now.days)) {
            Turn::Same
        } else if had(&now.last) {
            Turn::Over
        } else {
            Turn::Unknown
        }
    }

    /// The save `task` as it is kept: what it changes itself, laid over `current`,
    /// the task as it stands by now. That is `row`, the provider's copy, with what
    /// waits laid over, whether it was shown or not. In a field Aperio itself
    /// changed since, the later word counts.
    ///
    /// `None` where somebody else changed the same field since, or half of what
    /// only fits together: that is the provider's to say.
    pub fn over(&self, task: &Task, row: &Task, current: &Task) -> Option<Task> {
        let own = self.own_fields(task);
        let theirs =
            |field: &TaskField| !field.same(row, &self.shown) && !field.same(row, &self.row);
        let clash = own
            .iter()
            .any(|field| theirs(field) && self.differs(*field, task, current));
        let merged = with_task_fields(current, task, &own);
        (!clash && Task::torn(task, current, &merged).is_empty()).then_some(merged)
    }

    /// The save `task` as it goes out now: what it changes itself, and all else
    /// as the task stands by now, which is `current`, the provider's copy `row`
    /// with what still waits laid over. Sent as it was made it would take back
    /// what arrived meanwhile.
    ///
    /// Where somebody else changed the same field, it keeps the version it was
    /// made from, so that a provider with version tags turns it away.
    ///
    /// Where it `moves` the task to another list, it alone says what belongs to
    /// that list, and what it says is what the copy there gets.
    ///
    /// Where it completes a turn, `turn` says whether that one is still to be
    /// completed.
    pub fn brought_up(
        &self,
        task: &Task,
        row: &Task,
        current: &Task,
        moves: bool,
        turn: Turn,
    ) -> BroughtUp {
        let own = self.own_fields(task);
        // A day it sets where there is none by now comes with its times.
        let brought = brought_times(current, &own);
        let kept = |field: &TaskField| {
            own.contains(field) || brought.contains(field) || (moves && OF_THE_LIST.contains(field))
        };
        let others: Vec<TaskField> = TaskField::ALL
            .into_iter()
            .filter(|field| !kept(field) && !field.same(current, task))
            .collect();
        let mut up = with_task_fields(task, current, &others);
        if completes_a_turn(task, &self.shown) && row.status == TaskStatus::Completed {
            return BroughtUp::TurnOver;
        }
        if completes_a_turn(&up, row) {
            match turn {
                Turn::Same => {}
                Turn::Over => return BroughtUp::TurnOver,
                Turn::Unknown => return BroughtUp::TurnUnknown,
            }
        }
        if !Task::torn(task, current, &up).is_empty() {
            return BroughtUp::AsMade;
        }
        if moves || !self.clashes(task, current) {
            up.id.clone_from(&row.id);
            up.etag.clone_from(&row.etag);
        }
        BroughtUp::Goes(Box::new(up))
    }

    /// Whether `current` says something else by now in a field the save `task`
    /// changes itself, and not what that wants.
    pub fn clashes(&self, task: &Task, current: &Task) -> bool {
        let own = self.own_fields(task);
        own.into_iter()
            .any(|field| self.differs(field, task, current))
    }

    /// Whether `field` of `current` is neither what was shown nor what the save
    /// `task` wants.
    fn differs(&self, field: TaskField, task: &Task, current: &Task) -> bool {
        !field.same(current, &self.shown) && !field.same(current, task)
    }
}

#[cfg(test)]
#[path = "operation_tests.rs"]
mod tests;
