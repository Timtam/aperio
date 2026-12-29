//! The question before an editor saves something its calendar does not keep (Toni,
//! 2026-11-30, 2026-12-22): one question with all its reasons, never one after the other.

use serde::{Deserialize, Serialize};

use crate::message::{key, Message, Sentence};
use crate::question::{Agree, Ahead, Question};
use crate::written_anew::{anyway, reminder_reasons, RemindersLost};
use crate::zone_list::zone_city;

/// A new series that goes on UTC, as its calendar cannot store the zone of this device
/// (22a).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct OnUtc {
    /// The zone it cannot store.
    pub zone: String,
    /// No other one can be chosen before it is saved (138a).
    pub waits: bool,
}

/// What an event from a file goes into a calendar as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "kebab-case")]
pub enum ImportedAs {
    /// Nobody organizes it, or you do.
    New,
    /// Somebody else's meeting, kept as theirs.
    Invitation,
    /// Somebody else's meeting, without its people: the calendar cannot keep those.
    SetAside,
}

/// Whether a calendar has an event from a file already.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "kebab-case")]
pub enum Held {
    No,
    Yes,
    /// The calendar keeps no UID of a file, so nobody can tell.
    Unknowable,
    /// It could not be asked.
    Failed,
}

/// What of an event from a file is asked about before it is created in `calendar` (I4, I6).
pub fn import_reasons(
    organizer: Option<&str>,
    has_uid: bool,
    into: ImportedAs,
    held: Held,
    calendar: &str,
) -> Vec<Sentence> {
    let of = |word: &str| key(format!("fileImport.{word}"));
    let mut reasons = Vec::new();
    if into == ImportedAs::SetAside {
        let organizer = organizer.unwrap_or_default().trim();
        reasons.push(
            of("invitation.setAside")
                .with("organizer", organizer)
                .with("calendar", calendar),
        );
    }
    // Somebody else's meeting keeps its UID, so its calendar refuses a second one itself.
    let may_be_there = has_uid && into != ImportedAs::Invitation;
    match held {
        Held::Yes => reasons.push(of("held.editor").with("calendar", calendar)),
        Held::Unknowable if may_be_there => {
            reasons.push(of("held.editorUnknowable").with("calendar", calendar));
            reasons.push(of("confirm.doubled"));
        }
        Held::Failed if may_be_there => {
            reasons.push(of("held.editorFailed").with("calendar", calendar));
            reasons.push(of("confirm.mayDouble"));
        }
        _ => {}
    }
    reasons
}

/// What a save loses in the calendar it goes to.
#[derive(Clone, Debug, Default)]
pub struct SaveLoses<'a> {
    pub calendar: &'a str,
    /// Of an event from a file ([`import_reasons`]).
    pub import: Vec<Sentence>,
    /// Of an event that is written anew ([`crate::written_anew::reasons`]).
    pub anew: Vec<Sentence>,
    pub on_utc: Option<&'a OnUtc>,
    /// Of its reminders.
    pub reminders: RemindersLost,
    /// Of those of the changed occurrences that go with it.
    pub of_changed: RemindersLost,
    /// A reminder can be kept by Aperio alone instead, which the editor offers.
    pub can_keep_reminders: bool,
    /// Something goes that nobody gets back.
    pub takes_away: bool,
}

/// The question before the save; `None` where nothing is lost.
pub fn ask_save(loses: SaveLoses<'_>, then: Ahead) -> Option<Question> {
    let calendar = loses.calendar;
    let words = |word: &str| key(format!("fileImport.confirm.{word}"));
    let (title, closing, yes) = match loses.import.is_empty() {
        true => (anyway("title"), anyway("ask"), anyway("yes")),
        false => (words("titleEditor"), words("askEditor"), words("yesEditor")),
    };
    let mut reasons = loses.import;
    reasons.extend(loses.anew);
    if let Some(on_utc) = loses.on_utc {
        let said = anyway("utc").with("calendar", calendar);
        reasons.push(said.with("clock", zone_city(&on_utc.zone)));
        // What helps where no zone can be chosen now.
        if on_utc.waits {
            let said = anyway("utcZoneWaits").with("edge", key("dialogs.event.zone.startTitle"));
            reasons.push(said.with("allDay", key("dialogs.event.fields.allDay")));
        }
    }
    let (own, theirs) = (loses.reminders, loses.of_changed);
    let all = RemindersLost {
        after_start: own.after_start + theirs.after_start,
        from_end: own.from_end + theirs.from_end,
        beyond_first: own.beyond_first + theirs.beyond_first,
    };
    reasons.extend(reminder_reasons(all, calendar));
    // Those of a changed occurrence cannot be kept by Aperio.
    match (own.count(), theirs.count()) {
        (0, _) => {}
        _ if !loses.can_keep_reminders => {}
        (count, 0) => reasons.push(anyway("keepInAperio").with("count", count)),
        _ => reasons.push(anyway("keepSeriesInAperio")),
    }
    if reasons.is_empty() {
        return None;
    }
    let yes = Agree {
        label: yes,
        destructive: loses.takes_away,
    };
    let text = Message(reasons).then(closing);
    Some(Question::to_agree(QUESTION, title, text, yes, then))
}

/// The name of the question.
pub const QUESTION: &str = "save";

#[cfg(test)]
#[path = "save_question_tests.rs"]
mod tests;
