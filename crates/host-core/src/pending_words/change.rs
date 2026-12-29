//! One pending change in words: what it is called, where it stands, what it asks you and
//! what can be done with it.

use cal_core::attendee::MailTo;
use cal_core::failure_words::{write_failure_reason, Failure};
use cal_core::message::{words, Message, Sentence, Slot};
use cal_core::operation::{mail_before, Hold, OperationKind, OperationState, Subject};
use cal_core::{Error, ErrorClass, WriteError, WriteLeftover, WriteRefusal, PHOTO_STEP};
use chrono::{DateTime, Utc};

use super::{
    beside, said, subject_word, OpensItem, PendingActions, PendingEntry, PendingWords,
    RetriedChange,
};
use crate::operations::{
    PendingAccount, PendingChange, PendingChanges, PendingNews, PendingOrigin, PendingWhat,
    SeriesSince,
};

/// What a change is of, as the list and the news of it tell.
pub(super) struct Told<'a> {
    kind: OperationKind,
    title: &'a str,
    occurrence: Option<DateTime<Utc>>,
    of_a_move: bool,
    origin: Option<&'a PendingOrigin>,
    of_split: bool,
}

/// What a change is for you where its kind says something else.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Instead {
    /// What it creates is not new: you moved it.
    Move,
    /// You made one occurrence of a series an event of its own.
    Detach,
    /// It creates the new part of a series that is split.
    Split,
    /// It ends the old one, whose new part stands already.
    Cut,
}

impl Instead {
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Detach => "detach",
            Self::Split => "split",
            Self::Cut => "cut",
        }
    }
}

impl<'a> From<&'a PendingChange> for Told<'a> {
    fn from(change: &'a PendingChange) -> Self {
        Self {
            kind: change.kind,
            title: &change.title,
            occurrence: change.occurrence,
            of_a_move: change.of_a_move,
            origin: change.origin.as_ref(),
            of_split: change.of_split,
        }
    }
}

impl<'a> From<&'a PendingNews> for Told<'a> {
    fn from(news: &'a PendingNews) -> Self {
        Self {
            kind: news.kind,
            title: &news.title,
            occurrence: news.occurrence,
            of_a_move: news.of_a_move,
            origin: news.origin.as_ref(),
            of_split: news.of_split,
        }
    }
}

impl Told<'_> {
    pub(super) fn instead(&self) -> Option<Instead> {
        if self.of_split {
            return Some(match self.kind.is_new() {
                true => Instead::Split,
                false => Instead::Cut,
            });
        }
        let origin = self.origin.filter(|_| self.kind.is_new())?;
        Some(match origin.of_series {
            true => Instead::Detach,
            false => Instead::Move,
        })
    }

    /// The word for its like of any subject.
    pub(super) fn word(&self) -> &'static str {
        use OperationKind as K;
        match self.kind {
            K::CreateTask | K::CreateContact | K::CreateEvent => "create",
            K::EditTask | K::EditContact | K::EditEvent | K::EditMeeting => "edit",
            K::DeleteTask | K::DeleteContact | K::DeleteEvent | K::DeleteMeeting => "delete",
            K::NextTurn => "next_turn",
            K::TurnRecord => "turn_record",
            K::AnswerEvent => "answer",
        }
    }

    /// The word for an original Aperio deletes itself: the item was moved, or one
    /// occurrence of a series became an event of its own.
    fn original_word(&self) -> &'static str {
        match self.kind.subject() {
            Subject::Task => "originalTask",
            Subject::Contact => "originalContact",
            _ if self.occurrence.is_some() => "detached",
            _ => "original",
        }
    }

    /// What it does.
    fn does(&self) -> Sentence {
        let of = subject_word(self.kind.subject());
        let word = match self.instead() {
            _ if self.of_a_move => self.original_word().to_owned(),
            Some(Instead::Move) => format!("move_{of}"),
            Some(instead) => instead.word().to_owned(),
            None if self.kind.is_of_a_turn() => self.word().to_owned(),
            None => format!("{}_{of}", self.word()),
        };
        said(&format!("kind.{word}"))
    }
}

/// What the reason of a change says of what became of it.
pub(super) fn arrived_in_part(reason: Option<&WriteError>) -> bool {
    reason.is_some_and(|reason| reason.leftover == Some(WriteLeftover::PartlySaved))
}

/// Whether a new contact arrived without its photo.
pub(super) fn lacks_its_photo(reason: Option<&WriteError>) -> bool {
    arrived_in_part(reason) && reason.and_then(|it| it.step.as_deref()) == Some(PHOTO_STEP)
}

/// Why the change did not arrive the last time, as a clause; for one that arrived in part,
/// why the rest did not.
pub(super) fn reason_words(reason: &WriteError) -> Message {
    if let Some(cause) = reason
        .cause
        .as_ref()
        .filter(|_| arrived_in_part(Some(reason)))
    {
        return reason_words(cause);
    }
    // The words for these name the provider's own text, which a waiting change does not keep.
    let bare = match (reason.refusal, reason.class) {
        _ if reason.leftover.is_some() => None,
        (Some(WriteRefusal::ServerRefused), _) => Some("serverRefused"),
        (None, ErrorClass::Forbidden) => Some("forbidden"),
        (None, ErrorClass::Unsupported) => Some("unsupported"),
        _ => None,
    };
    match bare {
        Some(word) => said(&format!("reason.{word}")).into(),
        None => write_failure_reason(&Failure::from(&Error::from(reason.clone()))),
    }
}

fn hold_word(hold: Hold) -> &'static str {
    match hold {
        Hold::Busy => "busy",
        Hold::Offline => "offline",
        Hold::SignIn => "sign_in",
    }
}

/// What of the edit is asked about, whatever it is made to.
#[derive(Default)]
struct Asked {
    can_keep_mine: bool,
    is_there: bool,
    nothing_seen: bool,
}

impl From<&PendingWhat> for Asked {
    fn from(what: &PendingWhat) -> Self {
        macro_rules! of {
            ($edit:expr) => {
                Self {
                    can_keep_mine: $edit.can_keep_mine,
                    is_there: $edit.theirs.is_some(),
                    nothing_seen: $edit.their_fields.is_empty(),
                }
            };
        }
        match what {
            PendingWhat::Task(edit) => of!(edit),
            PendingWhat::Contact(edit) => of!(edit),
            PendingWhat::Event(edit) => of!(edit),
            PendingWhat::Meeting(edit) => of!(edit),
        }
    }
}

/// Whether it asks if both parts of a series stay, of which the old one could not be
/// ended.
fn asks_about_both_parts(change: &PendingChange) -> bool {
    matches!(
        change.since,
        Some(SeriesSince::Uncut | SeriesSince::UncutTold)
    )
}

/// Whether it asks if what stands of a new series stays, which you gave up.
fn asks_about_a_part(change: &PendingChange) -> bool {
    matches!(
        change.since,
        Some(SeriesSince::InPart | SeriesSince::InPartTold)
    )
}

/// Whether it asks what became of the series that something new takes the place of, or goes
/// on. Not read yet, that is nothing to ask about.
fn asks_about_its_series(change: &PendingChange) -> bool {
    !matches!(change.since, None | Some(SeriesSince::Unread)) && !asks_about_a_part(change)
}

/// Whether the event you answered for was called off since.
fn cancelled_since(change: &PendingChange) -> bool {
    let Some(PendingWhat::Event(edit)) = &change.what else {
        return false;
    };
    !edit.before.cancelled && edit.theirs.as_ref().is_some_and(|event| event.cancelled)
}

/// Who was invited to an event since you changed it, where nobody was then: sent now, your
/// change may be mailed to them.
fn guests_since(change: &PendingChange) -> &[String] {
    match &change.what {
        Some(PendingWhat::Event(edit)) if edit.before.attendees.is_empty() => {
            edit.theirs.as_ref().map_or(&[], |event| &event.attendees)
        }
        _ => &[],
    }
}

/// What goes out with `change`, where somebody gets mail with it: to the guests that
/// something was changed or is cancelled, or to the organizer that you decline, or what else
/// you answer.
fn mail_word(change: &PendingChange) -> Option<&'static str> {
    Some(match (change.kind, change.mails?) {
        (OperationKind::AnswerEvent, _) => "answer",
        (_, MailTo::Organizer) => "decline",
        (kind, MailTo::Guests) if kind.is_deletion() => "delete",
        (_, MailTo::Guests) => "edit",
    })
}

impl PendingWords {
    /// What it is called: one occurrence of a series with its day, since its siblings have
    /// the same name, as the original of something moved has. A meeting has the name of its
    /// event, so it says that it is the meeting.
    pub(super) fn title(&self, told: &Told<'_>) -> Message {
        if told.kind.subject() == Subject::Meeting {
            return match told.title.is_empty() {
                true => said("meeting"),
                false => said("meetingOf").with("title", told.title),
            }
            .into();
        }
        let named: Sentence = match told.occurrence {
            Some(at) => said("occurrence")
                .with("title", told.title)
                .with("day", self.day_of(at)),
            None => words(told.title),
        };
        match told.of_a_move {
            true => said("original").with("title", named).into(),
            false => named.into(),
        }
    }

    pub(super) fn entry(&self, change: &PendingChange, list: &PendingChanges) -> PendingEntry {
        let told = Told::from(change);
        let account = account_of(change, list);
        PendingEntry {
            id: change.id.clone(),
            title: self.title(&told),
            does: told.does().into(),
            summary: self.summary(change, account),
            state: change.state,
            standing: self.standing(change, account),
            parts: self.parts(change).into_iter().map(Into::into).collect(),
            cannot_keep: self.cannot_keep(change),
            can: self.actions(change),
        }
    }

    /// What an entry is called after its title: what it does, where it stands and when it
    /// goes.
    fn summary(&self, change: &PendingChange, account: Option<&PendingAccount>) -> Message {
        let paused = change.state == OperationState::Waiting && account.is_some_and(|a| a.paused);
        let went_out = change.state == OperationState::Waiting && change.unsure;
        let may_be_partial = went_out || change.state == OperationState::Refused;
        // Of one that went out without a clear answer, "not sent yet" would not be true.
        let stands = match change.state {
            _ if may_be_partial && arrived_in_part(change.reason.as_ref()) => "partly",
            OperationState::Waiting if went_out => "unsure",
            OperationState::Waiting => "waiting",
            OperationState::Sending => "sending",
            OperationState::Question => "question",
            OperationState::Refused => "refused",
            OperationState::GivenUp => "given_up",
            OperationState::Landed => "landed",
        };
        let mut summary = Told::from(change).does();
        if !paused || stands != "waiting" {
            summary = beside(summary, said(&format!("short.{stands}")));
        }
        if paused {
            summary = beside(summary, said("short.paused"));
        }
        if let Some(at) = change.next_at_ms {
            summary = beside(summary, said("short.next").with("time", self.moment(at)));
        }
        summary.into()
    }

    /// Where a change stands and what comes next, in whole sentences. `account` is its
    /// account in the list, where that is there.
    pub(super) fn standing(
        &self,
        change: &PendingChange,
        account: Option<&PendingAccount>,
    ) -> Message {
        match change.state {
            OperationState::Sending => said("state.sending").into(),
            OperationState::Landed => said(match lacks_its_photo(change.reason.as_ref()) {
                true => "state.landedWithoutPhoto",
                false => "state.landed",
            })
            .with("time", self.moment(change.changed_at_ms))
            .into(),
            OperationState::GivenUp => said("state.givenUp").into(),
            OperationState::Refused => match &change.reason {
                None => said("state.refused"),
                Some(reason) => said(match arrived_in_part(Some(reason)) {
                    true => "state.partlyBecause",
                    false => "state.refusedBecause",
                })
                .with("reason", reason_words(reason)),
            }
            .into(),
            OperationState::Question => self.question(change),
            OperationState::Waiting => {
                let waits = self.waiting(change, account.is_some_and(|account| account.paused));
                let waits = self.with_next(waits, change.next_at_ms);
                match mail_before(change.kind, change.mails) {
                    Some(mail) => waits.then(mail),
                    None => waits,
                }
            }
        }
    }

    /// What holds an account; `None` where nothing does.
    pub(super) fn account_standing(&self, account: &PendingAccount) -> Option<Message> {
        if account.paused {
            return Some(said("account.paused").into());
        }
        if account.hold.is_none() && account.next_at_ms.is_none() {
            return None;
        }
        let why = said(&format!("hold.{}", account.hold.map_or("none", hold_word)));
        Some(self.with_next(why.into(), account.next_at_ms))
    }

    fn with_next(&self, message: Message, at: Option<i64>) -> Message {
        match at {
            Some(at) => message.then(said("next").with("time", self.moment(at))),
            None => message,
        }
    }

    /// Why a change that waits does.
    fn waiting(&self, change: &PendingChange, paused: bool) -> Message {
        if change.behind_another {
            // The original of a moved task also waits for those of its subtasks.
            let of_tasks = change.of_a_move && change.kind == OperationKind::DeleteTask;
            return said(match of_tasks {
                true => "state.behindSubtask",
                false => "state.behindAnother",
            })
            .into();
        }
        // Its old calendar is what it waits for then, which may be another account's.
        let unread = change.since == Some(SeriesSince::Unread);
        let old = match unread && !change.of_split {
            true => "old_",
            false => "",
        };
        if change.taken_back || change.unsure {
            // Something went out: "not sent yet" would not be true. Nobody can look up what a
            // meeting was told: that goes once more.
            let known: Message = if change.taken_back {
                let title = self.title(&Told::from(change));
                said("waiting.takenBack").with("title", title)
            } else if arrived_in_part(change.reason.as_ref()) {
                said("waiting.partly")
            } else if change.kind.subject() == Subject::Meeting {
                said("waiting.unsure_meeting")
            } else {
                said("waiting.unsure")
            }
            .into();
            return match change.hold {
                _ if paused => known.then(said("account.paused")),
                Some(hold) => known.then(said(&format!("hold.{old}{}", hold_word(hold)))),
                None => known,
            };
        }
        if paused {
            return said("state.paused").into();
        }
        if let Some(hold) = change.hold {
            return said(&format!("waiting.{old}{}", hold_word(hold))).into();
        }
        if unread && change.old_series.as_ref().is_some_and(|old| old.paused) {
            return said("waiting.split_paused").into();
        }
        let series = match unread && change.of_split {
            true => "split_",
            false => old,
        };
        match &change.reason {
            None => said(&format!("waiting.{series}none")),
            Some(reason) => {
                said(&format!("waiting.{series}because")).with("reason", reason_words(reason))
            }
        }
        .into()
    }

    /// What the change asks you, and who gets mail where yours counts.
    fn question(&self, change: &PendingChange) -> Message {
        let told = Told::from(change);
        let asked = change.what.as_ref().map(Asked::from).unwrap_or_default();
        let mail = mail_word(change);
        if change.asks_for_mail {
            let words = match mail {
                Some(mail) => Some(format!("mail.question.{mail}")),
                // Whoever would have got mail is not in it any more.
                None if asked.is_there => Some(format!("mail.nobody.{}", told.word())),
                None => None,
            };
            if let Some(words) = words {
                return said(&words).with("title", self.title(&told)).into();
            }
        }
        let question = Message::from(self.asks(change, &told));
        // Neither answer sends the change.
        if asks_about_both_parts(change) || asks_about_a_part(change) {
            return question;
        }
        // One answer is for the account and for what became of the series meanwhile.
        if let Some(became) = self.became(change).filter(|_| change.account_changed) {
            return question.then(became);
        }
        match mail {
            // Who was invited since is named in the question itself.
            Some(mail) if asked.can_keep_mine && guests_since(change).is_empty() => {
                question.then(said(&format!("mail.also.{mail}")))
            }
            _ => question,
        }
    }

    fn asks(&self, change: &PendingChange, told: &Told<'_>) -> Sentence {
        let of = |word: &str| said(&format!("question.{word}")).with("title", self.title(told));
        let Some(what) = &change.what else {
            return said("question.unreadable");
        };
        let asked = Asked::from(what);
        match change.since {
            Some(SeriesSince::Uncut) => return of("splitUncut"),
            Some(SeriesSince::UncutTold) => return of("splitUncutTold"),
            Some(SeriesSince::InPart) => return of("inPart"),
            Some(SeriesSince::InPartTold) => return of("inPartTold"),
            _ => {}
        }
        // Nobody else has a hand in what is to be created.
        if change.account_changed || change.kind.is_of_a_turn() {
            return said("question.accountChanged");
        }
        if change.kind.is_new() {
            let unclear = change
                .reason
                .as_ref()
                .is_some_and(|it| it.class == ErrorClass::Unsupported);
            return self.became(change).unwrap_or_else(|| {
                of(match unclear {
                    true => "createUnclear",
                    false => "create",
                })
            });
        }
        if !asked.is_there {
            return of("missing");
        }
        match change.since {
            Some(SeriesSince::Dates(dates)) if change.of_split => {
                return of("cutDates").with("count", dates);
            }
            Some(_) if change.of_split => return of("cutTimes"),
            _ => {}
        }
        if change.of_a_move {
            let unseen = change.kind == OperationKind::DeleteContact && asked.nothing_seen;
            return of(match unseen {
                true => "originalContactUnseen",
                false => told.original_word(),
            });
        }
        if change.kind.is_deletion() {
            return of("delete");
        }
        if change.kind == OperationKind::AnswerEvent {
            return of(match cancelled_since(change) {
                true => "answerCancelled",
                false => "answer",
            });
        }
        match guests_since(change) {
            [] => of("edit"),
            guests => {
                let guests: Vec<_> = guests.iter().map(|it| Slot::from(it.as_str())).collect();
                of("invited").with("guests", guests)
            }
        }
    }

    /// What became of the series that something new takes the place of, or goes on, where it
    /// asks about that.
    fn became(&self, change: &PendingChange) -> Option<Sentence> {
        if !asks_about_its_series(change) {
            return None;
        }
        let of = match change.of_split {
            true => "split",
            false => "series",
        };
        let (word, dates) = match change.since? {
            SeriesSince::Gone => ("Gone", None),
            SeriesSince::Cancelled => ("Cancelled", None),
            SeriesSince::Times => ("Times", None),
            SeriesSince::Dates(dates) => ("Dates", Some(dates)),
            SeriesSince::Uncut => ("Uncut", None),
            SeriesSince::UncutTold => ("UncutTold", None),
            SeriesSince::Unread | SeriesSince::InPart | SeriesSince::InPartTold => return None,
        };
        let became =
            said(&format!("question.{of}{word}")).with("title", self.title(&Told::from(change)));
        Some(match dates {
            Some(dates) => became.with("count", dates),
            None => became,
        })
    }

    /// Why yours cannot be kept, for a change that asks; `None` where it can, or where the
    /// question says it already.
    fn cannot_keep(&self, change: &PendingChange) -> Option<Message> {
        let asked = Asked::from(change.what.as_ref()?);
        let is_unsaid = change.state == OperationState::Question
            && change.account_changed
            && !asked.can_keep_mine;
        is_unsaid.then(|| {
            said("question.missing")
                .with("title", self.title(&Told::from(change)))
                .into()
        })
    }

    fn actions(&self, change: &PendingChange) -> PendingActions {
        use OperationState as S;
        let asks = change.state == S::Question && change.what.is_some();
        let can_keep_mine = change
            .what
            .as_ref()
            .is_some_and(|what| Asked::from(what).can_keep_mine);
        // Asked for the mail alone, there is nothing of anybody else's to keep.
        let decides = asks && !change.asks_for_mail;
        let (mine, theirs) = choices(change);
        // The old part may have ended already: without the new one, all its later dates
        // would go.
        let is_half_done = change.unsure && Told::from(change).instead() == Some(Instead::Cut);
        let discards = match change.state {
            S::Waiting => !is_half_done,
            S::Refused => true,
            S::Question => !decides,
            S::Sending | S::GivenUp | S::Landed => false,
        };
        let item = change.item_id.as_ref().filter(|_| {
            // The task it knows is the one that was completed.
            !change.kind.is_of_a_turn()
                && change.state != S::GivenUp
                && !(change.state == S::Landed && change.kind.is_deletion())
        });
        PendingActions {
            retry: change.state == S::Waiting
                || (change.state == S::Refused && change.what.is_some()),
            keep_mine: (asks && can_keep_mine).then(|| mine.into()),
            keep_theirs: decides.then(|| theirs.into()),
            open: item.and_then(|id| {
                let (id, container) = (id.clone(), change.list_id.clone());
                Some(match change.kind.subject() {
                    Subject::Task => OpensItem::Task {
                        id,
                        list_id: container,
                    },
                    Subject::Contact => OpensItem::Contact {
                        id,
                        list_id: container,
                    },
                    Subject::Event => OpensItem::Event {
                        id,
                        calendar_id: container,
                    },
                    // Aperio has no view of a meeting.
                    Subject::Meeting => return None,
                })
            }),
            discard: discards.then(|| self.costs(change)),
            remove: change.state == S::GivenUp,
        }
    }

    /// What giving a change up costs, for the question before it.
    fn costs(&self, change: &PendingChange) -> Message {
        let told = Told::from(change);
        let title = self.title(&told);
        if change.state == OperationState::Refused && !change.kind.creates() {
            return said(match arrived_in_part(change.reason.as_ref()) {
                true => "discardPartlyMessage",
                false => "discardRefusedMessage",
            })
            .with("title", title)
            .into();
        }
        let of = subject_word(change.kind.subject());
        let word = match told.instead() {
            _ if change.kind == OperationKind::EditMeeting => "edit_meeting".to_owned(),
            Some(Instead::Move) => format!("move_{of}"),
            Some(instead) => instead.word().to_owned(),
            None => told.word().to_owned(),
        };
        let costs = Message::from(said(&format!("discardMessage.{word}")).with("title", title));
        match (change.in_part, change.unsure) {
            (true, _) => costs.then(said("discardInPart")),
            (false, true) => costs.then(said("discardUnsure")),
            (false, false) => costs,
        }
    }

    // ── What is said once something was done with a change ──────────────────

    /// What a "try now" says, by where the change stands after it; `None`: it is not in the
    /// list any more. An account you stopped is no reason: this one was tried all the same.
    pub fn retried(&self, after: Option<&PendingChange>) -> RetriedChange {
        RetriedChange {
            state: after.map(|change| change.state),
            said: match after {
                Some(change) => self.standing(change, None),
                None => said("gone").into(),
            },
        }
    }

    /// Where the change `id` stands in `list`, or that it is gone: what is said where Aperio
    /// could not do with it what you asked, such as discarding one that is on its way by
    /// then.
    pub fn stands_now(&self, id: &str, list: &PendingChanges) -> Message {
        match find(id, list) {
            Some(change) => self.standing(change, account_of(change, list)),
            None => said("gone").into(),
        }
    }

    /// What dropping `change` says, by the list as it is afterwards. Where the end of an old
    /// series was given up, the entry asks whether both parts are to stay, and nothing is
    /// discarded yet.
    pub fn dropped(&self, change: &PendingChange, after: &PendingChanges) -> Message {
        if change.state == OperationState::GivenUp {
            return said("removed").into();
        }
        match asks_next(change, after) {
            true => self.stands_now(&change.id, after),
            false => said("discarded").into(),
        }
    }

    /// What your answer to the question of `change` says: for yours (`mine`) that it goes
    /// out, unless something holds it in the list as it is afterwards.
    pub fn decided(&self, change: &PendingChange, mine: bool, after: &PendingChanges) -> Message {
        if asks_about_both_parts(change) {
            return said(match mine {
                true => "decidedSplit.both",
                false => "decidedSplit.newPartGoes",
            })
            .into();
        }
        if asks_about_a_part(change) {
            return said(match mine {
                true => "decidedInPart.stays",
                false => "decidedInPart.goes",
            })
            .into();
        }
        if !mine {
            // Where the old part of a series is not ended, it asks about the new one next.
            return match asks_next(change, after) {
                true => self.stands_now(&change.id, after),
                false => said("decidedTheirs").into(),
            };
        }
        let is_held = find(&change.id, after).is_some_and(|now| match now.state {
            OperationState::Refused | OperationState::Question => true,
            OperationState::Waiting => {
                now.hold.is_some()
                    || now.behind_another
                    || account_of(now, after).is_some_and(|account| account.paused)
            }
            _ => false,
        });
        match is_held {
            true => self.stands_now(&change.id, after),
            false => said("decidedMine").into(),
        }
    }
}

/// The two answers to a change that asks: yours and theirs.
fn choices(change: &PendingChange) -> (Sentence, Sentence) {
    let told = Told::from(change);
    // A series that is gone is created, and neither moved nor split any more.
    let of_series = asks_about_its_series(change) && change.since != Some(SeriesSince::Gone);
    let word = match told.instead() {
        _ if asks_about_a_part(change) => "inPart",
        _ if !of_series => told.word(),
        Some(Instead::Cut) if !asks_about_both_parts(change) => "end",
        Some(instead @ (Instead::Split | Instead::Cut)) => instead.word(),
        Some(Instead::Move | Instead::Detach) | None => "move",
    };
    let mine = match change.asks_for_mail {
        true => format!("keep.withMail.{}", told.word()),
        false => format!("keep.mine.{word}"),
    };
    (said(&mine), said(&format!("keep.theirs.{word}")))
}

pub fn find<'a>(id: &str, list: &'a PendingChanges) -> Option<&'a PendingChange> {
    list.changes.iter().find(|change| change.id == id)
}

/// The account of `change` in `list`: there as long as something of it is open, or you
/// stopped it.
fn account_of<'a>(change: &PendingChange, list: &'a PendingChanges) -> Option<&'a PendingAccount> {
    let mut accounts = list.accounts.iter();
    accounts.find(|account| account.account_id == change.account_id)
}

/// Whether `change`, which you gave up, asks you something in `after`.
fn asks_next(change: &PendingChange, after: &PendingChanges) -> bool {
    find(&change.id, after).is_some_and(|now| now.state == OperationState::Question)
}
