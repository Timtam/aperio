//! What to say of a failure: which sentence, by the facts the error carries
//! ([`crate::WriteError`]), with the reason in words where one is known. A
//! machine's word never reaches the reader, and nothing that failed is
//! swallowed: what has no sentence is said as it came.
//!
//! A sentence stands alone; a reason is a clause for the sentence of a caller
//! who has more to say, and so never says that nothing was changed.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::message::{key, words, Message, Sentence, Slot};
use crate::question::{Ahead, Choices, Question};
use crate::shell_error::{after_others_landed, read_shell_error, HandedError};
use crate::step_write::{INVITATION, OUT_OF_TIME, PROVIDER_BUSY};
use crate::zone_list::zone_city;
use crate::{
    Error, ErrorClass, Landed, ReadRefusal, SeriesLoss, SeriesRewrite, WriteError, WriteLeftover,
    WriteRefusal,
};

/// A failure as a frontend met it: what its host handed it, or what went wrong
/// in the frontend itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Failure {
    #[serde(default)]
    pub code: Option<String>,
    pub message: String,
    /// What it is called where it has neither a code nor words.
    #[serde(default)]
    pub name: String,
    /// Where one action made several writes, and one was refused while another
    /// may have landed.
    #[serde(skip)]
    pub beside: Option<Box<RefusedBeside>>,
}

impl From<&Error> for Failure {
    /// As the hosts hand a core error to a frontend.
    fn from(err: &Error) -> Self {
        Self {
            code: Some(err.code().to_owned()),
            message: err.shell_message(),
            ..Self::default()
        }
    }
}

impl From<&WriteError> for Failure {
    /// As it is handed on beside what came through.
    fn from(facts: &WriteError) -> Self {
        Self::from(&Error::from(facts.clone()))
    }
}

impl Failure {
    fn handed(&self) -> HandedError {
        HandedError {
            code: self.code.clone(),
            message: self.message.clone(),
        }
    }

    /// What it becomes where another write of the action landed.
    fn after_others(&self, step: WritesStep) -> Self {
        let HandedError { code, message } = after_others_landed(&self.handed(), step.word());
        Self {
            code,
            message,
            ..Self::default()
        }
    }
}

/// A write that was refused beside one that may have landed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedBeside {
    pub step: WritesStep,
    pub refused: Failure,
    pub may_stand: Failure,
}

/// An action that makes several writes and says one failure for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WritesStep {
    /// A task is checked off with those above and below it.
    Cascade,
    /// The day start writes several tasks.
    Batch,
    /// And takes them back.
    Undo,
}

impl WritesStep {
    fn word(self) -> &'static str {
        match self {
            Self::Cascade => "cascade",
            Self::Batch => "batch",
            Self::Undo => "undo",
        }
    }
}

/// The caller's own sentence about a failure, and the slot its reason goes in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Frame {
    pub key: String,
    pub reason: String,
    /// What else the sentence names.
    #[serde(default)]
    pub slots: BTreeMap<String, Slot>,
}

impl Frame {
    fn around(self, reason: Message) -> Message {
        let Self {
            key,
            reason: slot,
            slots,
        } = self;
        Sentence::Key { key, slots }.with(&slot, reason).into()
    }
}

/// What a save would write anew, and what that loses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LossWords {
    pub what: Message,
    pub lost: Message,
}

/// A failure, read.
struct Met<'a> {
    code: Option<String>,
    /// Its own words, without its facts.
    text: String,
    name: &'a str,
    facts: Option<WriteError>,
    beside: Option<&'a RefusedBeside>,
}

impl<'a> Met<'a> {
    fn of(failure: &'a Failure) -> Self {
        let read = read_shell_error(&HandedError {
            code: failure.code.clone(),
            message: failure.message.clone(),
        });
        let text = match &read.error {
            Some(facts) => facts.detail.clone(),
            None => failure.message.clone(),
        };
        Self {
            code: read.code,
            text,
            name: &failure.name,
            facts: read.error,
            beside: failure.beside.as_deref(),
        }
    }

    /// Why a leftover is one.
    fn cause(cause: &WriteError) -> Met<'static> {
        let err = Error::from(cause.clone());
        let facts = err.to_write_error();
        Met {
            code: Some(err.code().to_owned()),
            text: facts.detail.clone(),
            name: "",
            facts: Some(facts),
            beside: None,
        }
    }

    fn is(&self, code: &str) -> bool {
        self.code.as_deref() == Some(code)
    }

    fn refusal(&self) -> Option<WriteRefusal> {
        self.facts.as_ref()?.refusal
    }

    fn leftover(&self) -> Option<(&WriteError, WriteLeftover)> {
        let facts = self.facts.as_ref()?;
        Some((facts, facts.leftover?))
    }

    /// The request never went out: its code is a lost answer's, whose write may
    /// stand.
    fn unreached(&self) -> bool {
        self.facts
            .as_ref()
            .is_some_and(|facts| facts.class == ErrorClass::Unreached)
    }

    /// The provider turned it away because it is busy, or a new series was taken
    /// back because it was.
    fn busy(&self) -> bool {
        self.facts.as_ref().is_some_and(|facts| {
            facts.refusal == Some(WriteRefusal::ProviderBusy)
                || (facts.refusal == Some(WriteRefusal::DeletionsNotKept)
                    && facts.why.as_deref() == Some(PROVIDER_BUSY))
        })
    }

    /// As it came: its words, else its code, else its name.
    fn as_it_came(&self) -> Sentence {
        if !self.text.trim().is_empty() {
            return words(&self.text);
        }
        words(self.code.as_deref().unwrap_or(self.name))
    }
}

/// The last word of a refusal's keys: its sentence stands under
/// `dialogs.event.writeError`, its reason under `reason` there.
const fn refusal_word(refusal: WriteRefusal) -> &'static str {
    match refusal {
        WriteRefusal::ReplyOnlyInvitation => "replyOnly",
        WriteRefusal::ServerRefused => "serverRefused",
        WriteRefusal::IdentityUnknown => "identityUnknown",
        WriteRefusal::OccurrenceNotWritable => "occurrenceNotWritable",
        WriteRefusal::UnsafeToWrite => "unsafeToWrite",
        WriteRefusal::AccessNotGranted => "accessNotGranted",
        WriteRefusal::DayZoneUnreadable => "dayZoneUnreadable",
        WriteRefusal::CopyUnreadable => "copyUnreadable",
        WriteRefusal::ExceptionsWouldBeLost => "exceptionsWouldBeLost",
        WriteRefusal::DeletionsNotKept => "deletionsNotKept",
        WriteRefusal::ProviderBusy => "providerBusy",
        WriteRefusal::UidTaken => "uidTaken",
        WriteRefusal::SeriesZoneNotStorable => "seriesZoneNotStorable",
        WriteRefusal::SectionFull => "sectionFull",
        WriteRefusal::SeriesNotStorable => "seriesNotStorable",
        WriteRefusal::RuleNotStorable => "ruleNotStorable",
        WriteRefusal::RepeatNeedsDay => "repeatNeedsDay",
        WriteRefusal::EarlierChangeWaits => "earlierChangeWaits",
        WriteRefusal::SubtasksBelow => "subtasksBelow",
        WriteRefusal::MeetingRuleNotStorable => "meetingRuleNotStorable",
        WriteRefusal::OccurrenceCrossesNeighbour => "occurrenceCrossesNeighbour",
    }
}

/// As [`refusal_word`], for what a write left behind.
const fn leftover_word(leftover: WriteLeftover) -> &'static str {
    match leftover {
        WriteLeftover::CreatedMayStand => "createdMayStand",
        WriteLeftover::MeetingMayStand => "meetingMayStand",
        WriteLeftover::PartlySaved => "partlySaved",
    }
}

/// Where a save made in part stopped, where the step writes something the reader
/// knows: [`crate::PARTLY_SAVED_PARTS`], and the two steps of the host itself, the
/// subtasks after a parent and the colour after a section. Any other
/// is said without its place: a provider's own steps have no word a reader
/// knows, and a task's status stands for more than the status.
fn part_word(step: &str) -> Option<&'static str> {
    Some(match step {
        crate::ASSIGNEES_STEP => "assignees",
        crate::SECTION_STEP => "section",
        crate::PARENT_STEP => "parent",
        crate::MEMBERS_STEP => "members",
        crate::PHOTO_STEP => "photo",
        "subtasks" => "subtasks",
        crate::SECTION_COLOUR_STEP => "sectionColor",
        _ => return None,
    })
}

/// The kinds a reason has words of its own for.
fn code_word(code: &str) -> Option<&'static str> {
    Some(match code {
        "auth" => "auth",
        "not_found" => "notFound",
        "network" => "network",
        "protocol" => "protocol",
        "invalid_input" => "invalidInput",
        "internal" => "internal",
        _ => return None,
    })
}

fn sentence(name: &str) -> Sentence {
    key(format!("dialogs.event.writeError.{name}"))
}

fn reason(name: &str) -> Sentence {
    key(format!("dialogs.event.writeError.reason.{name}"))
}

/// `said` with what a refusal's sentence or reason names, where it names
/// something. Any other refusal's detail is a word for the log.
fn filled(said: Sentence, facts: &WriteError, refusal: WriteRefusal) -> Sentence {
    match refusal {
        WriteRefusal::ServerRefused => said.with("detail", facts.detail.trim()),
        WriteRefusal::SeriesZoneNotStorable => {
            said.with("city", zone_city(facts.zone.as_deref().unwrap_or_default()))
        }
        _ => said,
    }
}

/// Why a leftover is one, where words say it. A busy provider's sentences say
/// themselves to try the rest later, and so do those of a cause nobody named.
fn worded_cause(facts: &WriteError) -> Option<Met<'static>> {
    let cause = facts.cause.as_deref()?;
    (cause.refusal != Some(WriteRefusal::ProviderBusy)).then(|| Met::cause(cause))
}

/// A leftover's sentence, and that the invited may have heard of it.
fn leftover_said(facts: &WriteError, leftover: WriteLeftover) -> Message {
    let because = |cause: Met| reason_of(&cause);
    let said = match leftover {
        WriteLeftover::CreatedMayStand => {
            let said = Message::from(sentence(leftover_word(leftover)));
            return if facts.invited {
                said.then(sentence("invitationsMayHaveGone"))
            } else {
                said
            };
        }
        WriteLeftover::MeetingMayStand => match worded_cause(facts) {
            Some(cause) => sentence("meetingMayStandBecause").with("reason", because(cause)),
            None => sentence(leftover_word(leftover)),
        },
        WriteLeftover::PartlySaved => {
            let part = facts.step.as_deref().and_then(part_word);
            let part = part.map(|part| sentence(&format!("part.{part}")));
            match (part, worded_cause(facts)) {
                (Some(part), Some(cause)) => sentence("partlySavedWithoutBecause")
                    .with("part", part)
                    .with("reason", because(cause)),
                (Some(part), None) => sentence("partlySavedWithout").with("part", part),
                (None, Some(cause)) => {
                    sentence("partlySavedBecause").with("reason", because(cause))
                }
                (None, None) => sentence(leftover_word(leftover)),
            }
        }
    };
    said.into()
}

/// A refusal's sentence. A new series that was taken back says why, and where
/// invitations may have gone out, that their cancellation did too.
fn refusal_said(facts: &WriteError, refusal: WriteRefusal) -> Message {
    if refusal == WriteRefusal::ExceptionsWouldBeLost {
        if let Some(loss) = &facts.loss {
            let LossWords { what, lost } = loss_words(*loss);
            return sentence("exceptionsWouldBeLostDetail")
                .with("what", what)
                .with("lost", lost)
                .into();
        }
    }
    if refusal != WriteRefusal::DeletionsNotKept {
        return filled(sentence(refusal_word(refusal)), facts, refusal).into();
    }
    let said = Message::from(sentence(taken_back(facts)));
    if facts.invited {
        said.then(sentence("invitationsCancelledToo"))
    } else {
        said
    }
}

/// Why a new series was taken back: the same word for sentence and reason.
fn taken_back(facts: &WriteError) -> &'static str {
    match facts.why.as_deref() {
        Some(OUT_OF_TIME) => "deletionsNotKeptTime",
        Some(PROVIDER_BUSY) => "deletionsNotKeptBusy",
        Some(INVITATION) => "invitationFailed",
        _ => refusal_word(WriteRefusal::DeletionsNotKept),
    }
}

/// A failed write of an event, as the sentence of its editor.
pub fn event_write_failed(failure: &Failure) -> Message {
    event_said(&Met::of(failure))
}

fn event_said(met: &Met) -> Message {
    if let Some(both) = met.beside {
        let whose = match both.step {
            WritesStep::Cascade => "family",
            WritesStep::Batch | WritesStep::Undo => "tasks",
        };
        return sentence(&format!("refusedBesideMayStand.{whose}"))
            .with("reason", write_failure_reason(&both.refused))
            .with("lost", write_failure_reason(&both.may_stand))
            .into();
    }
    if let Some((facts, leftover)) = met.leftover() {
        return leftover_said(facts, leftover);
    }
    if let (Some(facts), Some(refusal)) = (&met.facts, met.refusal()) {
        return refusal_said(facts, refusal);
    }
    let with_detail = |name| sentence(name).with("detail", met.text.as_str());
    let said = match met.code.as_deref() {
        Some("forbidden") => with_detail("forbidden"),
        Some("conflict") => sentence("changedOnServer"),
        // Without its text: that names an id, or a server's page.
        Some("not_found") => sentence("gone"),
        _ if met.unreached() => with_detail("unreached"),
        Some("unsupported") => with_detail("unsupported"),
        Some(code) if code_word(code).is_some() => {
            sentence("failed").with("reason", reason_of(met))
        }
        _ => met.as_it_came(),
    };
    said.into()
}

/// A failed write of anything else.
pub fn write_failed(failure: &Failure) -> Message {
    let met = Met::of(failure);
    let told = met.beside.is_some()
        || met.leftover().is_some()
        || met.refusal().is_some()
        || met.unreached()
        || met.is("not_found");
    if told {
        return event_said(&met);
    }
    if met.is("conflict") {
        return key("common.changedOnServer").into();
    }
    met.as_it_came().into()
}

/// [`write_failed`] where it is said on its own: what only came as somebody's words, or as a
/// code, has a sentence around it, which says what that means where it is known.
pub fn write_failed_said(failure: &Failure) -> Message {
    let said = write_failed(failure);
    if !matches!(said.0.as_slice(), [Sentence::Words { .. }]) {
        return said;
    }
    let reason = write_failure_reason(failure);
    let failed = sentence("failed");
    match reason.0.as_slice() {
        [Sentence::Words { words }] => failed.with("reason", words.trim_end_matches('.')),
        _ => failed.with("reason", reason),
    }
    .into()
}

/// Why a write failed.
pub fn write_failure_reason(failure: &Failure) -> Message {
    reason_of(&Met::of(failure))
}

fn reason_of(met: &Met) -> Message {
    if let Some(both) = met.beside {
        return reason("refusedBesideMayStand")
            .with("reason", write_failure_reason(&both.refused))
            .with("lost", write_failure_reason(&both.may_stand))
            .into();
    }
    if let Some((facts, leftover)) = met.leftover() {
        let cause = worded_cause(facts).filter(|_| leftover == WriteLeftover::PartlySaved);
        return match cause {
            Some(cause) => reason("partlySavedBecause").with("reason", reason_of(&cause)),
            None => reason(leftover_word(leftover)),
        }
        .into();
    }
    if let (Some(facts), Some(refusal)) = (&met.facts, met.refusal()) {
        let word = match refusal {
            WriteRefusal::DeletionsNotKept => taken_back(facts),
            _ => refusal_word(refusal),
        };
        return filled(reason(word), facts, refusal).into();
    }
    let with_detail = |name| reason(name).with("detail", met.text.as_str());
    let known = match met.code.as_deref() {
        Some("forbidden") => return with_detail("forbidden").into(),
        Some("conflict") => return reason("changedOnServer").into(),
        Some("unsupported") => return with_detail("unsupported").into(),
        _ if met.unreached() => Some("unreached"),
        code => code.and_then(code_word),
    };
    let Some(known) = known else {
        return met.as_it_came().into();
    };
    let known = reason(&format!("code.{known}"));
    match met.text.trim() {
        "" => known,
        detail => reason("withDetail")
            .with("reason", known)
            .with("detail", detail),
    }
    .into()
}

/// A failed write in the caller's own sentence. Where part of it landed, what
/// stands is said instead.
pub fn write_failed_in(frame: Frame, failure: &Failure) -> Message {
    let met = Met::of(failure);
    if met.leftover().is_some() {
        return event_said(&met);
    }
    later(frame.around(reason_of(&met)), met.busy())
}

/// Why a save stands only in part, where words say it.
pub fn partly_saved_reason(failure: &Failure) -> Option<Message> {
    let met = Met::of(failure);
    let (facts, leftover) = met.leftover()?;
    let cause = worded_cause(facts).filter(|_| leftover == WriteLeftover::PartlySaved)?;
    Some(reason_of(&cause))
}

/// A failed read. It changed nothing, and says nothing of that.
pub fn read_failed(failure: &Failure) -> Message {
    let met = Met::of(failure);
    match met.refusal() {
        Some(WriteRefusal::ProviderBusy) => key("common.providerBusy"),
        Some(WriteRefusal::AccessNotGranted) => key("common.accessNotGranted"),
        _ => met.as_it_came(),
    }
    .into()
}

/// A failed read in the caller's own sentence.
pub fn read_failed_in(frame: Frame, failure: &Failure) -> Message {
    let met = Met::of(failure);
    let why = match met.refusal() {
        Some(refusal @ (WriteRefusal::ProviderBusy | WriteRefusal::AccessNotGranted)) => {
            reason(refusal_word(refusal))
        }
        _ => met.as_it_came(),
    };
    let busy = met.refusal() == Some(WriteRefusal::ProviderBusy);
    later(frame.around(why.into()), busy)
}

/// Any failure, as it came.
pub fn failure_words(failure: &Failure) -> Message {
    Met::of(failure).as_it_came().into()
}

/// Why a read was refused, where the error says it.
pub fn read_refused(failure: &Failure) -> Option<Message> {
    let facts = Met::of(failure).facts?;
    Some(match facts.read_refusal? {
        ReadRefusal::TokenRefused => key("dialogs.task.assignees.tokenRefused")
            .with("permission", facts.detail.trim())
            .into(),
        ReadRefusal::ImportTooLarge => key("fileImport.reason.tooLarge").into(),
    })
}

/// What one action of several writes says where some of them failed; `landed`: another one
/// did not. It never says that nothing was changed while something stands, or may.
///
/// Where another landed, the change stands in part, for the first failure's reason. Where
/// none did for sure, but one may have, it is that one. A refusal beside it is said with
/// it: the first in a check-off, where it is that of the task you pressed, any in what
/// writes several tasks side by side. And where nothing landed, it is the first alone.
pub fn failure_of_writes(step: WritesStep, failures: &[Failure], landed: bool) -> Failure {
    let Some(first) = failures.first() else {
        return Failure::default();
    };
    if landed {
        return first.after_others(step);
    }
    let read = |failure: &Failure| read_shell_error(&failure.handed());
    let lost = |failure: &&Failure| read(failure).landed != Landed::Never;
    let Some(may_stand) = failures.iter().find(lost) else {
        return first.clone();
    };
    let is_busy =
        |failure: &Failure| Met::of(failure).refusal() == Some(WriteRefusal::ProviderBusy);
    if is_busy(first) {
        return first.after_others(step);
    }
    if Met::of(may_stand).leftover().is_some() {
        // Of another item, whose own step says nothing of this action.
        return may_stand.after_others(step);
    }
    let refused = |failure: &&Failure| !lost(failure) && !is_busy(failure);
    let refused = match step {
        WritesStep::Cascade => Some(first).filter(refused),
        WritesStep::Batch | WritesStep::Undo => failures.iter().find(refused),
    };
    let Some(refused) = refused else {
        return may_stand.clone();
    };
    // Read by whoever knows only the one, it is the one that may have landed.
    Failure {
        beside: Some(Box::new(RefusedBeside {
            step,
            refused: refused.clone(),
            may_stand: may_stand.clone(),
        })),
        ..may_stand.clone()
    }
}

/// Whether a write met a busy provider: turned away by it, or saved in part because it
/// turned a later request away.
pub(crate) fn met_busy(facts: &WriteError) -> bool {
    let failure = Failure::from(facts);
    let met = Met::of(&failure);
    let left_by_busy = || {
        met.leftover().is_some_and(|(facts, leftover)| {
            leftover == WriteLeftover::PartlySaved && worded_cause(facts).is_none()
        })
    };
    met.busy() || left_by_busy()
}

/// That the provider is busy, as a reason.
pub(crate) fn provider_is_busy() -> Message {
    reason(refusal_word(WriteRefusal::ProviderBusy)).into()
}

/// `said`, which names only the reason, and to try again later where `failure` says the
/// provider is busy.
pub fn or_later(said: Message, failure: &Failure) -> Message {
    later(said, Met::of(failure).busy())
}

/// `said`, and to try again later where the provider is busy: never how long.
fn later(said: Message, busy: bool) -> Message {
    if busy {
        said.then(key("common.tryAgainLater"))
    } else {
        said
    }
}

/// What a save would write anew, and how many occurrences that loses.
pub fn loss_words(loss: SeriesLoss) -> LossWords {
    let of = |name: &str| key(format!("dialogs.event.exceptionsLoss.{name}"));
    let what = of(match loss.rewrite {
        SeriesRewrite::Slot => "rewrite.slot",
        SeriesRewrite::Zone => "rewrite.zone",
        SeriesRewrite::Pattern => "rewrite.pattern",
    });
    let lost = match (loss.changed, loss.deleted) {
        (changed, 0) => of("lost.changed").with("count", changed),
        (0, deleted) => of("lost.deleted").with("count", deleted),
        (changed, deleted) => of("lost.both")
            .with("changed", of("count.changed").with("count", changed))
            .with("deleted", of("count.deleted").with("count", deleted)),
    };
    LossWords {
        what: what.into(),
        lost: lost.into(),
    }
}

/// You agree to what a write of a series loses, whatever its provider finds by then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LossAccepted;

impl Choices for LossAccepted {
    const QUESTION: &'static str = "loss";
    const ALL: &'static [Self] = &[Self];

    fn id(self) -> &'static str {
        "yes"
    }
}

/// Whether to write the series `title` all the same (250): its provider was asked, turned it
/// away, and nothing is written yet.
pub fn ask_loss(loss: SeriesLoss, title: &str) -> Question {
    let of = |word: &str| key(format!("dialogs.event.exceptionsLoss.{word}"));
    let LossWords { what, lost } = loss_words(loss);
    let text = of("message").with("title", title);
    let text = text.with("what", what).with("lost", lost);
    Question {
        then: Some(Ahead::default()),
        ..LossAccepted::ask(of("title"), text).or(LossAccepted.taking(of("confirm")))
    }
}

/// An occurrence leaves its series, as that cannot hold it where it is to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeavesSeries;

impl Choices for LeavesSeries {
    const QUESTION: &'static str = "leaves_series";
    const ALL: &'static [Self] = &[Self];

    fn id(self) -> &'static str {
        "yes"
    }
}

/// Whether the occurrence `title` is to become an event of its own: its provider turned it
/// away ([`WriteRefusal::OccurrenceCrossesNeighbour`]), and nothing is written yet. `tells`:
/// its guests are told, and hear of the one and of the other.
pub fn ask_leave(title: &str, tells: bool) -> Question {
    let of = |word: &str| key(format!("dialogs.event.leavesSeries.{word}"));
    let mut text = Message::from(of("message").with("title", title));
    if tells {
        text = text.then(of("guests"));
    }
    Question {
        then: Some(Ahead::default()),
        ..LeavesSeries::ask(of("title"), text).or(LeavesSeries.choice(of("confirm")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;
    use crate::{BusyDetail, BusyReach};

    fn host(code: &str, message: &str) -> Failure {
        Failure {
            code: Some(code.to_owned()),
            message: message.to_owned(),
            ..Failure::default()
        }
    }

    fn core(err: &Error) -> Failure {
        host(err.code(), &err.shell_message())
    }

    fn busy() -> Error {
        Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account)
    }

    #[test]
    fn a_save_left_in_part_met_a_busy_provider_unless_it_names_another_cause() {
        let partly = |cause: Error| cause.after_landed(crate::STATUS_STEP).to_write_error();
        assert!(met_busy(&busy().to_write_error()));
        assert!(met_busy(&partly(busy())));
        assert!(!met_busy(&partly(Error::NotFound("gone".into()))));
        assert!(!met_busy(&Error::Network("reset".into()).to_write_error()));
    }

    fn undo_frame() -> Frame {
        Frame {
            key: "toast.undoFailed".into(),
            reason: "reason".into(),
            slots: BTreeMap::new(),
        }
    }

    /// One of every kind of failure, as its editor says it, as a reason, and
    /// where it is not about an event.
    #[test]
    fn a_failed_write_is_said_in_words() {
        let lost = Error::Network("reset".into());
        let part = |cause: Error, step: &str| core(&cause.after_landed(step));
        for (failure, event, why, other) in [
            (
                core(&Error::refused(
                    ErrorClass::Forbidden,
                    WriteRefusal::ServerRefused,
                    " no-uid ",
                )),
                "Der Server hat diese Änderung abgelehnt (no-uid). Es wurde nichts geändert.",
                "der Server hat es abgelehnt (no-uid)",
                None,
            ),
            (
                core(&busy()),
                "Der Anbieter ist gerade ausgelastet. Es wurde nichts geändert. Versuche es \
                 später noch einmal.",
                "der Anbieter ist gerade ausgelastet",
                None,
            ),
            (
                core(&Error::Conflict("412".into())),
                "Dieser Termin wurde anderswo geändert, seit du ihn geöffnet hast. Es wurde \
                 nichts geändert. Öffne ihn erneut, um den aktuellen Stand zu sehen.",
                "der Stand auf dem Server hat sich inzwischen geändert",
                Some(
                    "Das wurde inzwischen auf dem Server geändert. Aperio hat nichts geändert. \
                     Sieh dir den aktuellen Stand an und versuche es dann noch einmal.",
                ),
            ),
            (
                core(&Error::NotFound("id-1".into())),
                "Es gibt nicht mehr, was geändert werden sollte. Vielleicht wurde es anderswo \
                 gelöscht. Es wurde nichts geändert.",
                "der Anbieter fand es nicht (id-1)",
                None,
            ),
            (
                core(&Error::unreached("no route")),
                "Aperio hat den Anbieter nicht erreicht (no route). Es wurde nichts geändert.",
                "Aperio hat den Anbieter nicht erreicht (no route)",
                None,
            ),
            (
                core(&lost),
                "Das hat nicht geklappt: die Verbindung zum Anbieter ist gescheitert (reset).",
                "die Verbindung zum Anbieter ist gescheitert (reset)",
                Some("reset"),
            ),
            (
                core(&Error::Protocol(String::new())),
                "Das hat nicht geklappt: die Antwort des Anbieters war unerwartet.",
                "die Antwort des Anbieters war unerwartet",
                Some("protocol"),
            ),
            (
                host("invitation_file", "the disk is full"),
                "the disk is full",
                "the disk is full",
                None,
            ),
            (
                host("invitation_file", " "),
                "invitation_file",
                "invitation_file",
                None,
            ),
            (
                part(busy(), crate::ASSIGNEES_STEP),
                "Die Änderung ist nur zum Teil gespeichert: Sie brach beim Speichern der Personen \
                 ab, weil der Anbieter gerade ausgelastet ist. Prüfe, was angekommen ist, und \
                 versuche den Rest später noch einmal.",
                "die Änderung ist nur zum Teil gespeichert, weil der Anbieter gerade ausgelastet \
                 ist",
                None,
            ),
            (
                part(Error::Conflict("412".into()), "exchange-step"),
                "Die Änderung ist nur zum Teil gespeichert. Grund: der Stand auf dem Server hat \
                 sich inzwischen geändert. Prüfe, was angekommen ist.",
                "die Änderung ist nur zum Teil gespeichert, denn der Stand auf dem Server hat \
                 sich inzwischen geändert",
                None,
            ),
            (
                core(&Error::created_may_stand("time", true, None)),
                "Im Kalender wurde eine neue Serie angelegt, ließ sich aber nicht fertigstellen, \
                 und Aperio konnte nicht alles davon wieder entfernen. Sie oder einzelne Termine \
                 daraus stehen dort möglicherweise zusätzlich. Bitte prüfe den Kalender. \
                 Möglicherweise haben die Eingeladenen eine Einladung bekommen.",
                "eine neue Serie wurde angelegt, ließ sich aber weder fertigstellen noch ganz \
                 wieder entfernen",
                None,
            ),
        ] {
            assert_eq!(say("de", &event_write_failed(&failure)), event);
            assert_eq!(say("de", &write_failure_reason(&failure)), why);
            let other = other.unwrap_or(event);
            assert_eq!(say("de", &write_failed(&failure)), other, "{failure:?}");
        }
    }

    /// In the caller's sentence a busy provider is told to be asked again later;
    /// what landed in part is said instead of it.
    #[test]
    fn a_failure_in_the_callers_sentence() {
        let of = |err: Error| say("de", &write_failed_in(undo_frame(), &core(&err)));
        assert_eq!(
            of(busy()),
            "Das ließ sich nicht rückgängig machen: der Anbieter ist gerade ausgelastet. Versuche \
             es später noch einmal."
        );
        let taken_back = Error::deletions_not_kept(PROVIDER_BUSY, false, None);
        assert!(of(taken_back).ends_with(". Versuche es später noch einmal."));
        assert!(of(Error::Forbidden("no".into())).ends_with("der Anbieter erlaubt es nicht (no)"));
        assert!(of(busy().after_landed("undo")).starts_with("Die Änderung ist nur zum Teil"));
        assert_eq!(
            say("de", &read_failed_in(undo_frame(), &core(&busy()))),
            of(busy())
        );
        let gone = read_failed_in(undo_frame(), &core(&Error::NotFound(String::new())));
        assert!(say("de", &gone).ends_with(": not_found"));
    }

    /// A read changed nothing, and does not say so.
    #[test]
    fn a_failed_read_claims_no_change() {
        for (failure, said) in [
            (
                core(&busy()),
                "Der Anbieter ist gerade ausgelastet. Versuche es später noch einmal.",
            ),
            (core(&Error::Network("reset".into())), "reset"),
        ] {
            assert_eq!(say("de", &read_failed(&failure)), said);
        }
        let access = say(
            "de",
            &read_failed(&core(&Error::AccessNotGranted("x".into()))),
        );
        assert!(access.contains("keinen Zugriff") && !access.contains("geändert"));
    }

    /// Never nothing: without words the code, without a code the name.
    #[test]
    fn a_failure_without_words_goes_by_its_code_or_its_name() {
        assert_eq!(say("de", &failure_words(&host("auth", ""))), "auth");
        let nameless = Failure {
            name: "TypeError".into(),
            ..Failure::default()
        };
        assert_eq!(say("de", &failure_words(&nameless)), "TypeError");
        assert_eq!(say("de", &event_write_failed(&nameless)), "TypeError");
    }

    #[test]
    fn a_refused_write_beside_one_that_may_have_landed_is_said_with_it() {
        let both = |step| Failure {
            beside: Some(Box::new(RefusedBeside {
                step,
                refused: host("forbidden", "no"),
                may_stand: host("network", "reset"),
            })),
            ..host("network", "reset")
        };
        for (step, begins) in [
            (WritesStep::Cascade, "Diese Änderung ist nicht angekommen"),
            (WritesStep::Batch, "Bei einer der Aufgaben"),
            (WritesStep::Undo, "Bei einer der Aufgaben"),
        ] {
            for said in [event_write_failed(&both(step)), write_failed(&both(step))] {
                let said = say("de", &said);
                assert!(said.starts_with(begins), "{said}");
                assert!(said.contains("(no)") && said.contains("(reset)"), "{said}");
            }
        }
        assert_eq!(
            say("de", &write_failure_reason(&both(WritesStep::Undo))),
            "der Anbieter erlaubt es nicht (no); ob ein anderer Teil angekommen ist, ist unklar, \
             denn die Verbindung zum Anbieter ist gescheitert (reset)"
        );
    }

    /// Whatever the core can say of a failure has its text in both languages.
    #[test]
    fn every_sentence_has_its_text() {
        let mut said = Vec::new();
        for refusal in WriteRefusal::ALL {
            for why in [
                None,
                Some(OUT_OF_TIME),
                Some(PROVIDER_BUSY),
                Some(INVITATION),
            ] {
                said.push(WriteError {
                    refusal: Some(refusal),
                    why: why.map(str::to_owned),
                    invited: true,
                    zone: Some("America/Vancouver".into()),
                    ..WriteError::new(ErrorClass::Forbidden, "detail")
                });
            }
        }
        let steps = crate::PARTLY_SAVED_PARTS;
        for leftover in WriteLeftover::ALL {
            for step in steps
                .into_iter()
                .chain(["subtasks", crate::SECTION_COLOUR_STEP, "?"])
            {
                for cause in [None, Some(ErrorClass::Auth)] {
                    said.push(WriteError {
                        leftover: Some(leftover),
                        step: Some(step.to_owned()),
                        cause: cause.map(|class| Box::new(WriteError::new(class, "detail"))),
                        ..WriteError::new(ErrorClass::Network, "detail")
                    });
                }
            }
        }
        for leftover in WriteLeftover::ALL {
            said.push(WriteError {
                leftover: Some(leftover),
                invited: true,
                ..WriteError::new(ErrorClass::Network, "detail")
            });
        }
        said.push(WriteError {
            refusal: Some(WriteRefusal::ExceptionsWouldBeLost),
            loss: Some(SeriesLoss::new(SeriesRewrite::Slot, 1, 2)),
            ..WriteError::new(ErrorClass::Conflict, "detail")
        });
        for class in [
            ErrorClass::Auth,
            ErrorClass::Forbidden,
            ErrorClass::NotFound,
            ErrorClass::Conflict,
            ErrorClass::Network,
            ErrorClass::Unreached,
            ErrorClass::Protocol,
            ErrorClass::InvalidInput,
            ErrorClass::Unsupported,
            ErrorClass::Internal,
        ] {
            said.push(WriteError::new(class, "detail"));
        }
        let mut failures = Vec::from_iter(said.into_iter().map(|facts| core(&Error::from(facts))));
        for step in [WritesStep::Cascade, WritesStep::Batch, WritesStep::Undo] {
            failures.push(Failure {
                beside: Some(Box::new(RefusedBeside {
                    step,
                    refused: host("forbidden", "no"),
                    may_stand: host("network", "reset"),
                })),
                ..host("network", "reset")
            });
        }
        for part in crate::PARTLY_SAVED_PARTS {
            assert!(part_word(part).is_some(), "{part}");
        }
        for failure in failures {
            for language in ["de", "en"] {
                for message in [
                    event_write_failed(&failure),
                    write_failed(&failure),
                    write_failure_reason(&failure),
                    read_failed(&failure),
                    read_failed_in(undo_frame(), &failure),
                ] {
                    assert!(!say(language, &message).trim().is_empty());
                }
            }
        }
        for refusal in ReadRefusal::ALL {
            let refused = core(&Error::read_refused(
                ErrorClass::Forbidden,
                refusal,
                "users",
            ));
            assert!(read_refused(&refused).is_some());
            for language in ["de", "en"] {
                say(language, &read_refused(&refused).unwrap());
            }
        }
        for rewrite in [
            SeriesRewrite::Slot,
            SeriesRewrite::Zone,
            SeriesRewrite::Pattern,
        ] {
            for (changed, deleted) in [(1, 0), (0, 2), (1, 2)] {
                let words = loss_words(SeriesLoss::new(rewrite, changed, deleted));
                for language in ["de", "en"] {
                    say(language, &words.what);
                    say(language, &words.lost);
                }
            }
        }
    }

    #[test]
    fn an_occurrence_is_asked_whether_it_leaves_its_series() {
        let question = ask_leave("Standup", false);
        let text = say("de", &question.text);
        assert!(text.contains("„Standup“"), "{text}");
        assert!(!text.contains("Teilnehmer"), "{text}");
        assert!(!question.choices[0].destructive);
        let told = say("de", &ask_leave("Standup", true).text);
        assert!(told.starts_with(&text) && told.contains("Absage"), "{told}");
    }

    #[test]
    fn a_loss_counts_what_goes() {
        let words = loss_words(SeriesLoss::new(SeriesRewrite::Slot, 1, 2));
        assert_eq!(
            say("de", &words.lost),
            "Exchange verwirft dabei ein einzeln geändertes Vorkommen und 2 gelöschte Vorkommen: \
             Geänderte nehmen wieder die Angaben der Serie an, gelöschte erscheinen wieder."
        );
    }

    #[test]
    fn a_zone_is_said_as_its_city() {
        let zone = |name: &str| WriteError {
            refusal: Some(WriteRefusal::SeriesZoneNotStorable),
            zone: Some(name.to_owned()),
            ..WriteError::new(ErrorClass::Unsupported, "no-id")
        };
        for (name, city) in [
            ("America/Vancouver", "Vancouver"),
            ("America/Indiana/Indianapolis", "Indianapolis (Indiana)"),
            ("Mars/Olympus", "Mars/Olympus"),
        ] {
            let failure = core(&Error::from(zone(name)));
            let said = say("de", &write_failure_reason(&failure));
            let expected = format!("dieser Kalender kann die Zeitzone {city} für eine Serie");
            assert!(said.starts_with(&expected), "{said}");
        }
    }
}
