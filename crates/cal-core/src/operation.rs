//! A change that waits for its provider (stage 4 of the pending changes,
//! `DESIGN-write-operations.md` §3 and §9.4): what is kept of it, what an
//! adapter's answer makes of it, how long it waits, how a later change of the
//! same task joins it, and what is still to be sent once somebody else changed
//! the task meanwhile.
//!
//! These are the rules; they read no clock and keep nothing. The host stores
//! the changes, one journal per device, and carries them out
//! (`host_core::operations`). What waits so far is the edit and the deletion of
//! a task, and what a completed turn of a repeating one leaves to create.

use std::time::Duration;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::account_gate::LONGEST_WAIT;
use crate::spawn::{is_counted_down, next_trigger};
use crate::task_diff::{
    brought_times, changed_task_fields, completes_a_turn, unfit_times, with_task_fields, TaskField,
};
use crate::{
    recurrence_needs_extras, Error, ErrorClass, Landed, Task, TaskRecurrence, TaskStatus,
    WriteError,
};

/// What a waiting change does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum OperationKind {
    EditTask,
    DeleteTask,
    /// The next turn of a repeating task you completed, where its provider cannot
    /// hold the rule ([`crate::follows_completion`]).
    NextTurn,
    /// The turn you completed, kept as done where the provider moves the task on
    /// to its next one.
    TurnRecord,
}

impl OperationKind {
    /// Every kind.
    pub const ALL: [Self; 4] = [
        Self::EditTask,
        Self::DeleteTask,
        Self::NextTurn,
        Self::TurnRecord,
    ];

    /// The word the journal names it by.
    pub const fn word(self) -> &'static str {
        match self {
            Self::EditTask => "task.edit",
            Self::DeleteTask => "task.delete",
            Self::NextTurn => "task.turn",
            Self::TurnRecord => "task.record",
        }
    }

    /// Whether it creates a task beside the one that was completed. That one shows
    /// nothing of it, and its own changes go their way.
    pub const fn creates(self) -> bool {
        matches!(self, Self::NextTurn | Self::TurnRecord)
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
    /// You, where none does: on the home screen's widget.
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

/// What a task says about a change of it that has not arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum PendingMark {
    /// Not sent yet: the task shows what you saved.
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
    /// Your change was turned away: the task shows what the provider holds.
    NotSaved,
}

/// Whether a task with this mark is on its way out: Aperio leaves it alone and
/// counts it no more. Saving it yourself takes the deletion back, so nothing that
/// writes several tasks at once may write it.
pub fn is_leaving(mark: Option<PendingMark>) -> bool {
    matches!(
        mark,
        Some(PendingMark::Deleting | PendingMark::DeletionQuestion)
    )
}

/// The mark of a task with a change of this kind in this state; `None` for one
/// that is over, and for one that creates another task. `unsure`: a request of it
/// went out that may have arrived.
pub const fn pending_mark(
    kind: OperationKind,
    state: OperationState,
    unsure: bool,
) -> Option<PendingMark> {
    match (state, kind) {
        (_, OperationKind::NextTurn | OperationKind::TurnRecord) => None,
        (OperationState::Waiting, OperationKind::EditTask) if !unsure => Some(PendingMark::NotSent),
        (OperationState::Waiting | OperationState::Sending, OperationKind::EditTask) => {
            Some(PendingMark::Unconfirmed)
        }
        (OperationState::Waiting | OperationState::Sending, OperationKind::DeleteTask) => {
            Some(PendingMark::Deleting)
        }
        (OperationState::Question, OperationKind::EditTask) => Some(PendingMark::Question),
        (OperationState::Question, OperationKind::DeleteTask) => {
            Some(PendingMark::DeletionQuestion)
        }
        (OperationState::Refused, _) => Some(PendingMark::NotSaved),
        (OperationState::GivenUp | OperationState::Landed, _) => None,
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
    /// It may have arrived, or did in part. The task is read before anything
    /// is sent again; the account's other changes go on.
    Unsure,
    /// The provider has another version of the task than the one the change was
    /// made from: it is read, and the change laid over it.
    Outdated,
    /// Turned away for good.
    Refused,
}

/// What `answer` makes of a change of `kind`. A deletion of something that is
/// gone is done. A change that stands in part counts by what stopped the rest,
/// but is never as good as unsent. What is to be created has no other version.
pub fn step_outcome(kind: OperationKind, answer: Result<(), &Error>) -> StepOutcome {
    let Err(err) = answer else {
        return StepOutcome::Landed;
    };
    if kind == OperationKind::DeleteTask && err.class() == ErrorClass::NotFound {
        return StepOutcome::Landed;
    }
    let object = err.to_write_error();
    if err.landed() == Landed::Partly {
        let turned_away = object.cause.is_some_and(|cause| {
            let cause = Error::from(*cause);
            hold(&cause).is_none() && cause.landed() == Landed::Never
        });
        return if turned_away {
            StepOutcome::Refused
        } else {
            StepOutcome::Unsure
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

/// Whether a save that met `err` can wait instead of failing: where the
/// account is held, and where nobody knows whether it arrived. What the
/// provider turned away is said at once, with the editor still open.
pub fn can_wait(kind: OperationKind, err: &Error) -> bool {
    matches!(
        step_outcome(kind, Err(err)),
        StepOutcome::Held(_) | StepOutcome::Unsure
    )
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

/// What means something in one list only.
const OF_THE_LIST: [TaskField; 3] = [TaskField::Section, TaskField::Parent, TaskField::Assignees];

/// A change of a task, as it waits: what the provider held when it was made, and
/// what it should hold. Or a task to create beside it ([`Self::creation`]).
#[derive(Debug, Clone, PartialEq)]
pub struct TaskChange {
    /// The provider's copy the change was made from. Its values in the changed
    /// fields tell somebody else's change from one that has not arrived yet.
    pub base: Task,
    /// The task as you saved it, or the one to create; `None` for a deletion.
    pub target: Option<Task>,
    /// What you changed. Empty for a deletion, and for a task to create: an edit
    /// changes something.
    pub fields: Vec<TaskField>,
}

/// What is left to do for a change, given the provider's copy as it is now.
#[derive(Debug, Clone, PartialEq)]
pub enum Remaining {
    /// Nothing: the provider holds what the change wants.
    Nothing,
    /// Send this row, or delete it: the provider's copy, with its id and its
    /// version tag, and the change laid over it.
    Send(Box<Task>),
    /// You decide: somebody else changed these fields too, or, for a deletion,
    /// any field.
    Ask(Vec<TaskField>),
    /// The task to change is gone.
    Gone,
}

impl TaskChange {
    /// `target` saved over `base`; `None` where that changes nothing.
    pub fn edit(base: Task, target: Task) -> Option<Self> {
        let fields = changed_task_fields(&target, &base);
        (!fields.is_empty()).then_some(Self {
            base,
            target: Some(target),
            fields,
        })
    }

    /// The deletion of the task `base`.
    pub fn deletion(base: Task) -> Self {
        Self {
            base,
            target: None,
            fields: Vec::new(),
        }
    }

    /// `created` to be created, now that the turn `completed` of a repeating task
    /// is over ([`crate::follows_completion`]).
    pub fn creation(completed: Task, created: Task) -> Self {
        Self {
            base: completed,
            target: Some(created),
            fields: Vec::new(),
        }
    }

    pub fn kind(&self) -> OperationKind {
        match &self.target {
            None => OperationKind::DeleteTask,
            Some(_) if !self.fields.is_empty() => OperationKind::EditTask,
            Some(created) if created.status == TaskStatus::Completed => OperationKind::TurnRecord,
            Some(_) => OperationKind::NextTurn,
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
        let on = days(row);
        let from = [Some(days(&self.base)), self.target.as_ref().map(days)];
        if from.contains(&Some(on)) {
            return Turn::Same;
        }
        let rule = row.recurrence.as_ref();
        let Some(rule) = rule.filter(|rule| !recurrence_needs_extras(rule)) else {
            // Nobody moves it on.
            return Turn::Same;
        };
        let day = |(planned, due): Days| planned.or(due);
        let mut from = from.into_iter().flatten().filter_map(day);
        let next = |from| self.completes_a_turn() && comes_to(rule, from, day(on));
        let later = |from| sent && day(on).is_some_and(|on| on > from);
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
        let mut over = vec![
            TaskField::Status,
            TaskField::ScheduledDate,
            TaskField::DeadlineDate,
        ];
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

    /// The task as it is shown while the change waits: what you saved, laid over
    /// the provider's copy. A deletion changes nothing about it.
    pub fn over(&self, row: &Task) -> Task {
        match &self.target {
            Some(target) => with_task_fields(row, target, &self.fields),
            None => row.clone(),
        }
    }

    /// This change with `next`, a later one of the same task, where nothing of
    /// this one was sent: one change from what the provider held to what you want
    /// now. `None` where nothing is left of the two. `row` is the provider's copy
    /// as it is known now; what the two changes touch is still compared with the
    /// copy the first was made from. An edit comes laid over this change
    /// ([`MadeFrom::over`]).
    pub fn joined(&self, row: &Task, next: Next) -> Option<Self> {
        let base = with_task_fields(row, &self.base, &self.fields);
        match next {
            Next::Edit(target) => Self::edit(base, *target),
            Next::Delete => Some(Self::deletion(base)),
        }
    }

    /// This change made from `row` instead, the provider's copy it is about to be
    /// sent over: what is changed later is compared with that one.
    #[must_use]
    pub fn made_from(self, row: Task) -> Self {
        Self { base: row, ..self }
    }

    /// This change once `landed`, another one of the same task, arrived and left
    /// `row` at the provider: in what that one changed it starts from `row`.
    /// Everything else is still compared with what the provider held before, so
    /// that somebody else's change in between is seen.
    ///
    /// After a turn was completed, a deletion starts from the next one: that came
    /// with the change that arrived, not from somebody else. So does the change that
    /// opens the task again, which takes it back to the turn it was on, with as many
    /// left as there were.
    #[must_use]
    pub fn once_landed(mut self, landed: &TaskChange, row: &Task) -> Self {
        let moved_on = row.status != TaskStatus::Completed;
        let back = moved_on && self.reopens();
        let turned = landed.completes_a_turn() && (back || self.target.is_none());
        if let Some(target) = self.target.as_ref().filter(|_| turned) {
            let day = |field: &TaskField| {
                matches!(field, TaskField::ScheduledDate | TaskField::DeadlineDate)
                    && !field.same(target, row)
            };
            let rules = row.recurrence.as_ref().zip(target.recurrence.as_ref());
            let counted = rules.is_some_and(|(now, then)| is_counted_down(now, then));
            let wants = |field: &TaskField| {
                let turns = *field == TaskField::Recurrence && counted;
                self.fields.contains(field) || day(field) || turns
            };
            self.fields = TaskField::ALL.into_iter().filter(wants).collect();
        }
        let came = |field: &TaskField| {
            landed.fields.contains(field) || (turned && OF_THE_TURN.contains(field))
        };
        let before: Vec<TaskField> = TaskField::ALL
            .into_iter()
            .filter(|field| !came(field))
            .collect();
        let base = with_task_fields(row, &self.base, &before);
        Self { base, ..self }
    }

    /// Whether this change, a later one of the same task, says something about
    /// all that `earlier` wanted. After a deletion nothing is left to want.
    pub fn covers(&self, earlier: &TaskChange) -> bool {
        self.target.is_none()
            || (earlier.target.is_some()
                && earlier
                    .fields
                    .iter()
                    .all(|field| self.fields.contains(field)))
    }

    /// Whether this change and `other`, another one of the same task, want the same.
    pub fn wants_the_same(&self, other: &TaskChange) -> bool {
        let targets = self.target.as_ref().zip(other.target.as_ref());
        let same = |field: &TaskField| targets.is_none_or(|(one, two)| field.same(one, two));
        self.kind() == other.kind() && self.fields == other.fields && self.fields.iter().all(same)
    }

    /// What is left of this change once a later one decided about `fields`;
    /// `None` where that is nothing.
    #[must_use]
    pub fn less(mut self, fields: &[TaskField]) -> Option<Self> {
        if self.target.is_none() {
            return Some(self);
        }
        self.fields.retain(|field| !fields.contains(field));
        (!self.fields.is_empty()).then_some(self)
    }

    /// What of this change `task` wants as well.
    #[must_use]
    pub fn wanted_by(mut self, task: &Task) -> Self {
        let target = self.target.as_ref();
        let wanted = |field: &TaskField| target.is_some_and(|target| field.same(target, task));
        let fields = self.fields.iter().copied().filter(wanted).collect();
        self.fields = fields;
        self
    }

    /// This change once the one before it was given up without arriving: what
    /// that wanted and this one was made over is compared with what the provider
    /// held before either. One turned away and tried anew stands before changes
    /// that were never made over it.
    #[must_use]
    pub fn without(self, given_up: &TaskChange) -> Self {
        let wanted = given_up.target.as_ref();
        let over = |field: &TaskField| wanted.is_some_and(|task| field.same(&self.base, task));
        let fields: Vec<_> = given_up.fields.iter().copied().filter(over).collect();
        let base = with_task_fields(&self.base, &given_up.base, &fields);
        Self { base, ..self }
    }

    /// What is left to do, given the provider's copy as it is now (`None`: it has
    /// none). What only the provider's copy changed stays as it is there. Fields
    /// the provider cannot keep read as not arrived, so the change is sent once
    /// more and its answer ends it.
    pub fn remaining(&self, row: Option<&Task>) -> Remaining {
        let Some(target) = &self.target else {
            let Some(row) = row else {
                return Remaining::Nothing;
            };
            let mut theirs = changed_task_fields(row, &self.base);
            // A provider may take a task out of its section once it is done:
            // nobody else did that.
            if row.status == TaskStatus::Completed && row.section_id.is_none() {
                theirs.retain(|field| *field != TaskField::Section);
            }
            return if theirs.is_empty() {
                Remaining::Send(Box::new(row.clone()))
            } else {
                Remaining::Ask(theirs)
            };
        };
        let Some(row) = row else {
            return Remaining::Gone;
        };
        let arrived = |field: &TaskField| field.same(row, target);
        if self.fields.iter().all(arrived) {
            return Remaining::Nothing;
        }
        let theirs: Vec<TaskField> = self
            .fields
            .iter()
            .copied()
            .filter(|field| !arrived(field) && !field.same(row, &self.base))
            .collect();
        if !theirs.is_empty() {
            return Remaining::Ask(theirs);
        }
        let merged = self.over(row);
        // Each side changed half of what only fits together: a time whose day
        // went. Times that do not fit on one side alone are nobody's clash: a task
        // taken off its day keeps its time, and the provider drops that. Or the
        // task is on another day: it would be completed for a turn you never saw.
        let another = completes_a_turn(&merged, row) && self.turn(row, false) != Turn::Same;
        if another || !torn(target, row, &merged).is_empty() {
            return Remaining::Ask(self.fields.clone());
        }
        Remaining::Send(Box::new(merged))
    }

    /// This change sent after all over `row`, the provider's copy you were asked
    /// about (`None`: it has none any more, and then there is nothing to change or
    /// delete): yours counts, whatever somebody else said in the same fields.
    /// Where the day is yours and its time theirs, or the other way round, and
    /// the two do not fit, both are yours; the deadline and the day it is planned
    /// for do not touch each other. A check-off completes the turn the task is on by
    /// then.
    #[must_use]
    pub fn insisted(&self, row: Option<Task>) -> Option<Self> {
        if self.kind().creates() {
            return Some(self.clone());
        }
        let mut change = self.clone().made_from(row?);
        let Some(target) = &change.target else {
            return Some(change);
        };
        let merged = change.over(&change.base);
        let torn = torn(target, &change.base, &merged);
        if !torn.is_empty() {
            let yours = |field: &TaskField| change.fields.contains(field) || torn.contains(field);
            change.fields = TaskField::ALL.into_iter().filter(yours).collect();
        }
        Some(change)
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
type Days = (Option<NaiveDate>, Option<NaiveDate>);

fn days(task: &Task) -> Days {
    (task.scheduled_date, task.deadline_date)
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
        let (from, to) = (days(&change.base), days(row));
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
        (!clash && torn(task, current, &merged).is_empty()).then_some(merged)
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
        if !torn(task, current, &up).is_empty() {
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

/// The day and times that fit together in `a` and in `b`, but not in what was
/// `merged` of the two: those it is planned for, those it is due, or both.
fn torn(a: &Task, b: &Task, merged: &Task) -> Vec<TaskField> {
    let before = [unfit_times(a), unfit_times(b)].concat();
    let mut torn = unfit_times(merged);
    torn.retain(|field| !before.contains(field));
    torn
}

/// A change of a task, before anything is decided about it.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    /// The task as you saved it now.
    Edit(Box<Task>),
    Delete,
}

#[cfg(test)]
#[path = "operation_tests.rs"]
mod tests;
