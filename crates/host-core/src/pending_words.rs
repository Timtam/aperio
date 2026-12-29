//! The changes that wait for their provider, need you or are over
//! ([`crate::operations`]), as a frontend shows them: what each is called, where it stands,
//! what it changes and what can be done with it, all in words
//! (`DESIGN-write-operations.md` §9.4.7). What became of them is said here too.
//!
//! The words are messages (`cal_core::message`), and nothing here reads a clock: whoever
//! asks brings the time and the zone of the device.

use std::collections::{BTreeSet, HashMap};

use cal_core::message::{key, Message, Sentence, Slot};
use cal_core::operation::{OperationState, Subject};
use cal_core::task_diff::TaskField;
use cal_core::task_priority::PriorityScale;
use cal_core::Zone;
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::operations::{Left, PendingChange, PendingChanges, PendingWhat};

mod change;
mod conflicts;
mod news;
mod parts;

pub use change::find;
pub use conflicts::{ConflictCard, ConflictField};
pub use news::{RefusedRequest, RequestedItem, ToldNews};

/// The changes as a frontend shows them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingList {
    /// The entries by account. An account you stopped that has none is no group: it is
    /// named among the `accounts`.
    pub groups: Vec<PendingGroup>,
    /// The accounts with a change that may still arrive, and those you stopped.
    pub accounts: Vec<PendingAccountRow>,
    /// What the way into the list is called: how many there are, and how many of them wait
    /// for you or failed.
    pub button: Message,
    /// What is pending in a sentence or two, for a control that stands for all of it: what
    /// waits and when it goes next, what waits for you, and what failed. Empty where nothing
    /// is.
    pub status: Message,
    /// How many go no further without you, those that wait for your decision and those that
    /// failed: what a badge counts.
    pub needs_you: u32,
}

/// An account's entries in the list. What needs you comes first, then what is not there
/// yet, then what is over, the newest first.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingGroup {
    pub account_id: String,
    pub name: String,
    pub entries: Vec<PendingEntry>,
}

/// A change in the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingEntry {
    pub id: String,
    pub title: Message,
    /// What it does.
    pub does: Message,
    /// What it is called after its title: what it does, where it stands and when it goes.
    pub summary: Message,
    pub state: OperationState,
    /// Where it stands and what comes next, in whole sentences.
    pub standing: Message,
    /// What it changes, a sentence for each part of the item.
    pub parts: Vec<Message>,
    /// Why yours cannot be kept, where the question does not say so.
    pub cannot_keep: Option<Message>,
    pub can: PendingActions,
}

/// What you can do with an entry now.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingActions {
    /// Send it now, or try it anew.
    pub retry: bool,
    /// Decide for yours, or let it go out with the mail it asks for: what the button is
    /// called.
    pub keep_mine: Option<Message>,
    /// Decide for the provider's: what the button is called.
    pub keep_theirs: Option<Message>,
    pub open: Option<OpensItem>,
    /// Give it up: what that costs, for the question before it.
    pub discard: Option<Message>,
    /// Take it out of the list: it is over anyway.
    pub remove: bool,
}

/// The item of an entry, as the views know it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "of", rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum OpensItem {
    Task { id: String, list_id: String },
    Contact { id: String, list_id: String },
    Event { id: String, calendar_id: String },
}

/// An account in the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingAccountRow {
    pub account_id: String,
    pub name: String,
    /// You stopped it: nothing is sent until you let it go on.
    pub paused: bool,
    /// What holds it.
    pub state: Option<Message>,
}

/// Where a change stands once you had it sent.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct RetriedChange {
    /// `None`: it is not in the list any more.
    pub state: Option<OperationState>,
    pub said: Message,
}

/// What is left of the changes, and what of it needs you.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct PendingLeft {
    #[serde(flatten)]
    pub left: Left,
    /// What needs you, for a notification: what waits for your decision, failed, or goes
    /// once you signed in again. Empty where nothing does.
    #[serde(rename = "forYou")]
    pub for_you: Message,
}

impl From<Left> for PendingLeft {
    fn from(left: Left) -> Self {
        let counts = [
            ("status.question", &left.questions),
            ("status.failed", &left.failed),
            ("status.signIn", &left.sign_in),
        ];
        let counts = counts.into_iter().filter(|(_, ids)| !ids.is_empty());
        let for_you = Message(counts.map(|(word, ids)| counted(word, ids.len())).collect());
        Self { left, for_you }
    }
}

/// What the things a change names are called here. One that is not in it has no name.
#[derive(Debug, Clone, Default)]
pub struct Names {
    /// The lists, contact books and calendars, by what is in them.
    pub containers: HashMap<(Subject, String), String>,
    pub sections: HashMap<String, String>,
    pub colours: HashMap<String, String>,
}

impl Names {
    fn container(&self, of: Subject, id: &str) -> Option<&str> {
        self.containers
            .get(&(of, id.to_owned()))
            .map(String::as_str)
    }
}

/// What a list needs [`Names`] of.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NamesWanted {
    /// Of what the containers are.
    pub containers: BTreeSet<Subject>,
    /// The lists whose sections are named.
    pub sections_of: BTreeSet<String>,
    pub colours: bool,
}

impl NamesWanted {
    pub fn of(list: &PendingChanges) -> Self {
        let mut wanted = Self::default();
        for change in &list.changes {
            if change.origin.is_some() {
                wanted.containers.insert(change.kind.subject());
            }
            if let Some(PendingWhat::Task(edit)) = &change.what {
                let names =
                    |field| edit.fields.contains(&field) || edit.their_fields.contains(&field);
                if names(TaskField::Section) {
                    wanted.sections_of.insert(change.list_id.clone());
                }
                wanted.colours |= names(TaskField::Color);
            }
        }
        wanted
    }
}

/// Puts the changes into words.
#[derive(Debug, Clone)]
pub struct PendingWords {
    /// The zone of the device.
    pub device: Zone,
    /// A time today is said without its day.
    pub now: DateTime<Utc>,
    /// How many levels of priority you chose between.
    pub scale: PriorityScale,
    pub names: Names,
}

impl PendingWords {
    /// The list, by the accounts there are (their ids and names, in their order); those
    /// that are gone come last.
    pub fn list(&self, list: &PendingChanges, accounts: &[(String, String)]) -> PendingList {
        let known = |id: &str| accounts.iter().find(|(account, _)| account == id);
        let name_of = |id: &str| {
            let gone = || {
                let of_it = list.changes.iter().find(|change| change.account_id == id);
                of_it.and_then(|change| change.account_name.as_deref())
            };
            let name = known(id).map(|(_, name)| name.as_str());
            name.or_else(gone).unwrap_or(id).to_owned()
        };
        let mut ids: Vec<&str> = accounts.iter().map(|(id, _)| id.as_str()).collect();
        for change in &list.changes {
            if !ids.contains(&change.account_id.as_str()) {
                ids.push(&change.account_id);
            }
        }
        let groups = ids.into_iter().filter_map(|id| {
            let of_it = list.changes.iter().rev().filter(|it| it.account_id == id);
            let mut of_it: Vec<_> = of_it.collect();
            of_it.sort_by_key(|change| rank(change.state));
            (!of_it.is_empty()).then(|| PendingGroup {
                account_id: id.to_owned(),
                name: name_of(id),
                entries: of_it
                    .iter()
                    .map(|change| self.entry(change, list))
                    .collect(),
            })
        });
        PendingList {
            groups: groups.collect(),
            accounts: list
                .accounts
                .iter()
                .map(|account| PendingAccountRow {
                    account_id: account.account_id.clone(),
                    name: name_of(&account.account_id),
                    paused: account.paused,
                    state: self.account_standing(account),
                })
                .collect(),
            button: button(list),
            status: self.status(list),
            needs_you: Counts::of(list).needs_you(),
        }
    }

    fn status(&self, list: &PendingChanges) -> Message {
        let counts = Counts::of(list);
        let mut said_of = Message::default();
        if counts.under_way > 0 {
            said_of = said_of.then(said("status.waiting").with("count", counts.under_way));
            let under_way = list.changes.iter().filter(|it| is_under_way(it.state));
            if let Some(next) = under_way.filter_map(|change| change.next_at_ms).min() {
                said_of = said_of.then(said("next").with("time", self.moment(next)));
            }
        }
        for (word, count) in [
            ("status.question", counts.questions),
            ("status.failed", counts.failed),
        ] {
            if count > 0 {
                said_of = said_of.then(said(word).with("count", count));
            }
        }
        said_of
    }

    /// When something is or was: its time, and its day where that is not today.
    fn moment(&self, ms: i64) -> Slot {
        let at = DateTime::from_timestamp_millis(ms).unwrap_or(self.now);
        match self.day_of(at) == self.day_of(self.now) {
            true => Slot::Time { time: at },
            false => at.into(),
        }
    }

    /// The day of an instant on this device's clock.
    fn day_of(&self, at: DateTime<Utc>) -> Slot {
        let date = self.device.wall(at).date();
        Slot::Date { date }
    }
}

/// The question before the account `id` is removed, which is called `name`: also what has
/// not arrived there yet and is given up with it. `list` is `None` where it could not be
/// read.
pub fn account_removal_question(id: &str, name: &str, list: Option<&PendingChanges>) -> Message {
    let question = Message::from(key("dialogs.accounts.deleteMessage").with("name", name));
    let is_open = |change: &&PendingChange| {
        // The end of an old series goes with its new part, which may be another account's.
        let old = change.old_series.as_ref();
        (change.account_id == id || old.is_some_and(|old| old.account_id == id))
            && (is_under_way(change.state) || change.state == OperationState::Question)
    };
    match list.map_or(0, |list| list.changes.iter().filter(is_open).count()) {
        0 => question,
        open => question.then(counted("removeAccount", open)),
    }
}

fn said(word: &str) -> Sentence {
    key(format!("pendingChanges.{word}"))
}

fn counted(word: &str, count: usize) -> Sentence {
    said(word).with("count", u32::try_from(count).unwrap_or(u32::MAX))
}

/// "one, the next".
fn beside(first: impl Into<Slot>, next: impl Into<Slot>) -> Sentence {
    said("beside").with("first", first).with("next", next)
}

fn subject_word(subject: Subject) -> &'static str {
    match subject {
        Subject::Task => "task",
        Subject::Contact => "contact",
        Subject::Event => "event",
        Subject::Meeting => "meeting",
    }
}

/// Whether a change goes out by itself, or is on its way.
fn is_under_way(state: OperationState) -> bool {
    matches!(state, OperationState::Waiting | OperationState::Sending)
}

fn rank(state: OperationState) -> u8 {
    match state {
        OperationState::Question => 0,
        OperationState::Refused => 1,
        OperationState::Waiting | OperationState::Sending => 2,
        OperationState::GivenUp => 3,
        OperationState::Landed => 4,
    }
}

/// How many changes stand where.
#[derive(Default)]
struct Counts {
    questions: u32,
    failed: u32,
    under_way: u32,
}

impl Counts {
    fn of(list: &PendingChanges) -> Self {
        let mut counts = Self::default();
        for change in &list.changes {
            match change.state {
                OperationState::Question => counts.questions += 1,
                OperationState::Refused | OperationState::GivenUp => counts.failed += 1,
                OperationState::Waiting | OperationState::Sending => counts.under_way += 1,
                OperationState::Landed => {}
            }
        }
        counts
    }

    fn needs_you(&self) -> u32 {
        self.questions + self.failed
    }
}

fn button(list: &PendingChanges) -> Message {
    let counts = Counts::of(list);
    let all = counts.needs_you() + counts.under_way;
    if all == 0 {
        return said("title").into();
    }
    let mut name = said("button").with("count", all);
    for (word, count) in [
        ("buttonQuestions", counts.questions),
        ("buttonFailed", counts.failed),
    ] {
        if count > 0 {
            name = beside(name, said(word).with("count", count));
        }
    }
    name.into()
}

#[cfg(test)]
#[path = "pending_words_tests.rs"]
mod tests;
