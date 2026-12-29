//! What is said of something moved beyond that it was: an original that is still where
//! it came from, a copy that stands without a part of it, and a family of tasks that
//! stopped at a subtask.
//!
//! A move to another account writes the copy there and then deletes the original. Where
//! that is still there, the move stands all the same, and moving it again would make a
//! second copy: so the words say what becomes of the original, and never to do it again.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::failure_words::{
    met_busy, partly_saved_reason, provider_is_busy, write_failure_reason, Failure,
};
use crate::message::{key, Message, Sentence, Slot};
use crate::{
    Event, Landed, LeftOut, OriginalDeletion, OriginalLeft, Task, TaskPart, WriteError,
    WriteRefusal,
};

/// A row of a move, as its write gave it back.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
#[serde(default)]
pub struct MovedRow {
    pub title: String,
    /// The calendar, the list or the contact book it stands in now.
    pub container: String,
    pub original_left_in: Option<OriginalLeft>,
    /// The parts of a task its copy stands without.
    #[cfg_attr(feature = "ts-export", ts(as = "Option<Vec<LeftOut>>", optional))]
    pub left_out: Vec<LeftOut>,
}

impl From<&Task> for MovedRow {
    fn from(task: &Task) -> Self {
        Self {
            title: task.title.clone(),
            container: task.list_id.clone(),
            original_left_in: task.original_left_in.clone(),
            left_out: task.left_out.clone(),
        }
    }
}

impl From<&Event> for MovedRow {
    fn from(event: &Event) -> Self {
        Self {
            title: event.title.clone(),
            container: event.calendar_id.clone(),
            original_left_in: event.original_left_in.clone(),
            left_out: Vec::new(),
        }
    }
}

impl MovedRow {
    fn left_as(&self, deletion: OriginalDeletion) -> Option<&str> {
        let left = self.original_left_in.as_ref()?;
        (left.deletion == deletion).then_some(left.container.as_str())
    }

    fn lacks(&self, part: TaskPart) -> bool {
        self.left_out.iter().any(|left| left.part == part)
    }
}

/// A family of tasks that stopped at a subtask on its way.
pub struct Stopped<'a> {
    pub failure: &'a WriteError,
    /// The titles of those that did not go, the failing one first.
    pub missing: &'a [String],
    /// One of them belongs below another subtask, not below the task itself.
    pub deeper: bool,
    /// The save changed a status the subtasks were to take after the move.
    pub status_left: bool,
    /// The task stayed the one it was, as in a move to another section: what is missing
    /// is under it still, and needs only to be moved.
    pub in_place: bool,
}

/// The names of calendars, lists and contact books, by their ids. One without a name is
/// called by its id.
pub type ContainerNames = BTreeMap<String, String>;

fn named<'a>(names: &'a ContainerNames, id: &'a str) -> &'a str {
    names.get(id).map_or(id, String::as_str)
}

/// Titles as a list, each in quotes.
pub fn quoted_titles<'a>(titles: impl IntoIterator<Item = &'a str>) -> Slot {
    let quoted = |title: &str| Slot::from(key("actions.quotedTitle").with("title", title));
    let titles: Vec<_> = titles.into_iter().map(quoted).collect();
    titles.into()
}

fn count(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

/// Everything a move says beyond "moved"; nothing where all of it went. `rows` are the
/// item and the subtasks that went with it.
pub fn moved_words(rows: &[MovedRow], names: &ContainerNames) -> Message {
    let rows: Vec<_> = rows.iter().collect();
    let kept = whose_original_stayed(&rows);
    let busy_said = kept_by_busy(&kept);
    originals(&rows, names).then(left_out(&rows, &kept, busy_said))
}

/// What a save says that made one occurrence of a series an event of its own, while its
/// place in the series is still taken; nothing where that is gone. In another calendar it
/// is a move whose original stayed. In the series' own nothing moved: it was an edit, and
/// saving again would make a second event.
pub fn detached_words(detached: &MovedRow, names: &ContainerNames) -> Message {
    let word = match &detached.original_left_in {
        Some(left) if left.container == detached.container => match left.deletion {
            OriginalDeletion::Busy => "actions.occurrenceKept",
            OriginalDeletion::Waits => "actions.occurrenceWaits",
            OriginalDeletion::Refused => "actions.occurrenceRefused",
            OriginalDeletion::Failed => "actions.occurrenceFailed",
            // An occurrence has nothing below it for whose sake it would be left.
            OriginalDeletion::Kept => return originals(&[detached], names),
        },
        _ => return originals(&[detached], names),
    };
    key(word)
        .with("title", detached.title.as_str())
        .with("source", named(names, &detached.container))
        .into()
}

/// What the move of a family says that stopped at a subtask, after `rows` came to stand
/// where they go: which subtasks are missing and why, which originals stayed, and what to
/// do. Open the moved task there, add again what is missing, and only then delete the
/// original with what is under it. No other way puts them under the copy: a subtask moved
/// on its own takes its old parent along, and nothing hangs a task under another.
pub fn stopped_words(rows: &[MovedRow], stopped: &Stopped<'_>, names: &ContainerNames) -> Message {
    let Some(task) = rows.first() else {
        return Message::default();
    };
    let title = task.title.as_str();
    let busy = met_busy(stopped.failure);
    let mut said = why_stopped(title, stopped);
    // Right after the stop it follows from: its "for the same reason" must not lean on
    // what a later sentence names. The moved subtasks missed it, and the missing ones.
    if stopped.status_left {
        let missed = rows.len() - 1 + stopped.missing.len();
        said = said.then(
            key("actions.subtasksStoppedStatusLeft")
                .with("title", title)
                .with("count", count(missed)),
        );
    }
    // The task's own original stands for those below it that Aperio left with it, in the
    // same list. A subtask can come from another one, and is named there.
    let own = task.left_as(OriginalDeletion::Kept);
    let rows: Vec<_> = rows.iter().collect();
    let below = |row: &&MovedRow| own.is_none() || row.left_as(OriginalDeletion::Kept) != own;
    let shown: Vec<_> = std::iter::once(task)
        .chain(rows[1..].iter().copied().filter(below))
        .collect();
    let kept = whose_original_stayed(&shown);
    let busy_said = busy || kept_by_busy(&kept);
    said = said
        .then(originals(&shown, names))
        .then(left_out(&rows, &kept, busy_said));
    if stopped.in_place {
        return said.then(key("actions.subtasksStoppedInPlace").with("title", title));
    }

    let again = match busy {
        true => "actions.subtasksStoppedAddAgainLater",
        false => "actions.subtasksStoppedAddAgain",
    };
    said = said.then(
        key(again)
            .with("title", title)
            .with("target", named(names, &task.container))
            .with("section", key("dialogs.task.subtasks.heading")),
    );
    if stopped.deeper {
        said = said.then(key("actions.subtasksStoppedDeeper"));
    }
    let mut sources: Vec<&str> = Vec::new();
    for source in rows
        .iter()
        .filter_map(|row| row.left_as(OriginalDeletion::Kept))
    {
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    said.then(match sources[..] {
        [] => key("actions.subtasksStoppedThenDeleteOld"),
        [one] => key("actions.subtasksStoppedThenDelete").with("source", named(names, one)),
        _ => key("actions.subtasksStoppedThenDeleteAll").with(
            "sources",
            quoted_titles(sources.iter().map(|id| named(names, id))),
        ),
    })
}

/// Which subtasks are missing, and why. The first may stand all the same, where its answer
/// was lost.
fn why_stopped(title: &str, stopped: &Stopped<'_>) -> Message {
    let failure = Failure::from(stopped.failure);
    // Without a reason of its own it was a busy provider.
    let reason = partly_saved_reason(&failure).unwrap_or_else(provider_is_busy);
    let titles = |of: &[String]| quoted_titles(of.iter().map(String::as_str));
    let cause = stopped.failure.cause.as_deref();
    let (Some((first, rest)), Some(_)) = (
        stopped.missing.split_first(),
        cause.filter(|cause| cause.landed() != Landed::Never),
    ) else {
        return key("actions.subtasksStopped")
            .with("title", title)
            .with("missing", titles(stopped.missing))
            .with("count", count(stopped.missing.len()))
            .with("reason", reason)
            .into();
    };
    let unclear = key("actions.subtasksStoppedUnclear")
        .with("title", title)
        .with("missing", titles(std::slice::from_ref(first)))
        .with("reason", reason);
    let unclear = Message::from(unclear);
    if rest.is_empty() {
        return unclear;
    }
    unclear.then(
        key("actions.subtasksStoppedRest")
            .with("missing", titles(rest))
            .with("count", count(rest.len())),
    )
}

fn whose_original_stayed<'a>(rows: &[&'a MovedRow]) -> Vec<&'a MovedRow> {
    let stayed = |row: &&&MovedRow| row.original_left_in.is_some();
    rows.iter().filter(stayed).copied().collect()
}

fn kept_by_busy(rows: &[&MovedRow]) -> bool {
    rows.iter()
        .any(|row| row.left_as(OriginalDeletion::Busy).is_some())
}

/// What becomes of the originals that stayed: one sentence for each thing that does and for
/// each place, first what you are to know first.
fn originals(rows: &[&MovedRow], names: &ContainerNames) -> Message {
    use OriginalDeletion as D;
    let words = [
        (D::Kept, "actions.originalStays", "actions.originalsStay"),
        (D::Busy, "actions.originalKept", "actions.originalsKept"),
        (D::Waits, "actions.originalWaits", "actions.originalsWait"),
        (
            D::Refused,
            "actions.originalRefused",
            "actions.originalsRefused",
        ),
        (
            D::Failed,
            "actions.originalFailed",
            "actions.originalsFailed",
        ),
    ];
    let mut said = Message::default();
    for (deletion, one, several) in words {
        // A family can come from several lists.
        let mut places: Vec<(&str, Vec<&str>)> = Vec::new();
        for row in rows {
            let Some(place) = row.left_as(deletion) else {
                continue;
            };
            match places.iter_mut().find(|(had, _)| *had == place) {
                Some((_, titles)) => titles.push(&row.title),
                None => places.push((place, vec![&row.title])),
            }
        }
        for (place, titles) in places {
            let sentence = match titles[..] {
                [title] => key(one).with("title", title),
                _ => key(several).with("titles", quoted_titles(titles)),
            };
            said = said.then(sentence.with("source", named(names, place)));
        }
    }
    said
}

/// Why `left` was left out; `None` where its provider filed it elsewhere without an error.
fn why_left_out(left: &LeftOut) -> Option<Message> {
    let cause = left.cause.as_ref()?;
    Some(match is_busy(cause) {
        true => provider_is_busy(),
        false => write_failure_reason(&Failure::from(cause)),
    })
}

fn is_busy(cause: &WriteError) -> bool {
    cause.refusal == Some(WriteRefusal::ProviderBusy)
}

/// The rows whose copies stand without a part, as a later request of the create failed
/// after the copy stood, or as the people belong to the list the task left. The move
/// finished all the same, and the original went.
///
/// `kept` are those whose originals stayed, which was just said: a copy among them reads
/// "the copy also …". `busy_said`: that the provider is busy was said already.
fn left_out(rows: &[&MovedRow], kept: &[&MovedRow], busy_said: bool) -> Message {
    let short: Vec<_> = rows.iter().filter(|row| !row.left_out.is_empty()).collect();
    if short.is_empty() {
        return Message::default();
    }
    let parts = |row: &MovedRow| -> Slot {
        let part = |left: &LeftOut| Slot::from(part_words(left.part));
        row.left_out.iter().map(part).collect::<Vec<_>>().into()
    };
    let first = match (&short[..], kept) {
        ([row], [kept]) if std::ptr::eq(**row, *kept) => {
            key("actions.leftOutAlso").with("parts", parts(row))
        }
        ([row], _) => key("actions.leftOut")
            .with("title", row.title.as_str())
            .with("parts", parts(row)),
        _ => {
            let each = short.iter().map(|row| {
                let row = key("actions.leftOutRow")
                    .with("title", row.title.as_str())
                    .with("parts", parts(row));
                Slot::from(row)
            });
            let word = match kept.is_empty() {
                true => "actions.leftOutMany",
                false => "actions.leftOutManyAlso",
            };
            key(word).with("rows", each.collect::<Vec<_>>())
        }
    };
    let mut said = Message::from(first);

    let lefts: Vec<&LeftOut> = short.iter().flat_map(|row| &row.left_out).collect();
    let refused = |left: &LeftOut, why| {
        let cause = left.cause.as_ref();
        cause.and_then(|cause| cause.refusal) == Some(why)
    };
    let is_full = |left: &LeftOut| refused(left, WriteRefusal::SectionFull);
    let is_busy = |left: &LeftOut| refused(left, WriteRefusal::ProviderBusy);
    // A full section is the reason said where there is one: the advice to make room there
    // leans on it.
    let full = lefts.iter().find(|left| is_full(left));
    let reasoned = full.or_else(|| lefts.iter().find(|left| left.cause.is_some()));
    if let Some(left) = reasoned.filter(|left| !(busy_said && is_busy(left))) {
        if let Some(reason) = why_left_out(left) {
            said = said.then(key("actions.leftOutReason").with("reason", reason));
        }
    }
    // An editor hangs no task under another. And the people who stayed with the list the
    // task left may not be in this one.
    let can_be_set = |left: &&&LeftOut| match left.part {
        TaskPart::Parent => false,
        TaskPart::Assignees => left.cause.is_some(),
        TaskPart::Section | TaskPart::Status => true,
    };
    let to_set: Vec<_> = lefts.iter().filter(can_be_set).collect();
    if !to_set.is_empty() {
        // "Later" only for a part whose own provider was busy. A full section turns the
        // same request away until there is room.
        let full = to_set.iter().any(|left| is_full(left));
        let busy = to_set.iter().any(|left| is_busy(left));
        said = said.then(key(match (full, busy) {
            (true, true) => "actions.leftOutSetAgainAfterRoomLater",
            (true, false) => "actions.leftOutSetAgainAfterRoom",
            (false, true) => "actions.leftOutSetAgainLater",
            (false, false) => "actions.leftOutSetAgain",
        }));
    }
    let on_their_own: Vec<_> = short
        .iter()
        .filter(|row| row.lacks(TaskPart::Parent))
        .map(|row| row.title.as_str())
        .collect();
    if !on_their_own.is_empty() {
        said = said.then(
            key("actions.leftOutOnItsOwn")
                .with("count", count(on_their_own.len()))
                .with("titles", quoted_titles(on_their_own)),
        );
    }
    said
}

/// `part`, as it reads after "without".
fn part_words(part: TaskPart) -> Sentence {
    key(match part {
        TaskPart::Assignees => "actions.leftOutPart.assignees",
        TaskPart::Section => "actions.leftOutPart.section",
        TaskPart::Parent => "actions.leftOutPart.parent",
        TaskPart::Status => "actions.leftOutPart.status",
    })
}

/// The places the originals of `rows` are still in, for whoever is to name them.
pub fn places_left<'a>(rows: impl IntoIterator<Item = &'a MovedRow>) -> BTreeSet<&'a str> {
    let left = rows
        .into_iter()
        .filter_map(|row| row.original_left_in.as_ref());
    left.map(|left| left.container.as_str()).collect()
}

#[cfg(test)]
#[path = "moved_words_tests.rs"]
mod tests;
