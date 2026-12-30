//! The answers to an invitation as an editor shows them, and yours as you give it there
//! (DESIGN-core-frontends.md §3.44).

use cal_core::attendee::same_address;
use cal_core::event_zone_form::EditScope;
use cal_core::message::{key, Message, Sentence};
use cal_core::outcome::Outcome;
use cal_core::{override_id, series_master_id, split_override_id};
use cal_core::{AttendeeResponse, AttendeeStatus, Error, Event};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::cache::Lookup;
use crate::event_actions::event_failed;
use crate::event_save::{answer_event, AnswerOutcome, EventWriteHost};
use crate::invitation_reply::{guest_answers_from, PrefAnswerStore};
use crate::reads::ReadHost;
use crate::waiting_words::{SavedItem, WaitingFacts};

/// What an event shows of the answers to its invitation.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventAnswers {
    /// You invited: what your guests answered.
    pub guests: Option<GuestAnswers>,
    /// You are invited.
    pub yours: Option<YourAnswer>,
}

/// What the guests of your event answered.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct GuestAnswers {
    pub label: Sentence,
    /// One for each guest, or why they cannot be read.
    pub lines: Vec<Sentence>,
}

/// Your answer to an invitation.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct YourAnswer {
    pub label: Sentence,
    /// What you answered so far.
    pub given: AttendeeStatus,
    pub offered: Vec<AnswerOffered>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AnswerOffered {
    pub answer: AttendeeStatus,
    pub label: Sentence,
}

/// The answer you give to an invitation that is open in an editor.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AnswerToGive {
    /// The event the editor was opened on, as it showed it.
    pub event: Event,
    /// The place of that occurrence in its series.
    pub slot: Option<DateTime<Utc>>,
    /// How much of the series is meant.
    pub scope: EditScope,
    pub answer: AttendeeStatus,
}

fn word(status: AttendeeStatus) -> &'static str {
    match status {
        AttendeeStatus::NeedsAction => "needs-action",
        AttendeeStatus::Accepted => "accepted",
        AttendeeStatus::Declined => "declined",
        AttendeeStatus::Tentative => "tentative",
    }
}

/// `status` as an answer of yours is called.
pub(crate) fn answer_word(status: AttendeeStatus) -> Sentence {
    key(format!("dialogs.event.rsvp.status.{}", word(status)))
}

fn line(name: Option<&str>, address: &str, status: AttendeeStatus) -> Sentence {
    let name = name.map(str::trim).filter(|name| !name.is_empty());
    let status = key(format!(
        "dialogs.event.guestAnswers.status.{}",
        word(status)
    ));
    key("dialogs.event.guestAnswers.row")
        .with("guest", name.unwrap_or(address))
        .with("status", status)
}

/// The answers to the invitation of `event`, of which `slot` is open where it is an
/// occurrence of a series.
pub async fn event_answers(
    reads: &ReadHost<'_>,
    event: &Event,
    slot: Option<DateTime<Utc>>,
) -> EventAnswers {
    let by_file = kept_answers(reads, event, slot);
    // Who invited by a file is you: only your own meetings go out that way.
    if by_file.is_some() || event.attendee_responses.is_empty() {
        return EventAnswers {
            guests: by_file,
            yours: None,
        };
    }
    // It hardly ever changes, so nobody waits for the account each time an editor opens.
    let lookup = match reads.knows_own_address(&event.calendar_id) {
        true => Lookup::OnlyUnknown,
        false => Lookup::Asks,
    };
    let you = reads.own_address(&event.calendar_id, lookup).await;
    let is_you = |address: &str| you.as_deref().is_some_and(|you| same_address(address, you));
    let answers = &event.attendee_responses;
    if event.organizer.as_deref().is_some_and(is_you) {
        return EventAnswers {
            guests: Some(reported(answers)),
            yours: None,
        };
    }
    let yours = answers.iter().find(|it| is_you(&it.email));
    EventAnswers {
        guests: None,
        yours: yours.map(|it| YourAnswer {
            label: key("dialogs.event.rsvp.yourResponseLabel"),
            given: it.status,
            offered: [
                AttendeeStatus::Accepted,
                AttendeeStatus::Tentative,
                AttendeeStatus::Declined,
            ]
            .map(|answer| AnswerOffered {
                answer,
                label: key(format!("dialogs.event.rsvp.action.{}", word(answer))),
            })
            .into(),
        }),
    }
}

fn of_guests(lines: Vec<Sentence>) -> GuestAnswers {
    GuestAnswers {
        label: key("dialogs.event.guestAnswers.legend"),
        lines,
    }
}

/// The answers as the provider reports them.
fn reported(answers: &[AttendeeResponse]) -> GuestAnswers {
    let lines = answers
        .iter()
        .map(|it| line(it.name.as_deref(), &it.email, it.status));
    of_guests(lines.collect())
}

/// The answers to an invitation that went out as a file: what Aperio keeps of them counts
/// beside what the provider has.
fn kept_answers(
    reads: &ReadHost<'_>,
    event: &Event,
    slot: Option<DateTime<Utc>>,
) -> Option<GuestAnswers> {
    if !event.invites_by_file || event.attendees.is_empty() {
        return None;
    }
    let db = reads.db.shared();
    let store = PrefAnswerStore {
        db: &db,
        event_log: reads.event_log,
    };
    Some(of_guests(match guest_answers_from(event, slot, &store) {
        Ok(answers) => answers
            .iter()
            .map(|it| line(it.name.as_deref(), &it.address, it.status))
            .collect(),
        Err(err) => {
            tracing::warn!(%err, "what the guests answered cannot be read");
            vec![key("dialogs.event.guestAnswers.loadFailed")]
        }
    }))
}

/// Give your answer. It goes to the one occurrence that is open or to the series, and never
/// to the series where one occurrence was meant.
pub async fn give_answer(writes: &EventWriteHost<'_>, given: AnswerToGive) -> Outcome {
    let AnswerToGive {
        event,
        slot,
        scope,
        answer,
    } = given;
    let series = series_master_id(&event.id).to_owned();
    let is_apart = matches!(split_override_id(&event.id), Ok(Some(_)));
    let occurrence = match slot {
        Some(_) if is_apart => Some(event.id.clone()),
        Some(slot) => Some(override_id(&series, slot)),
        None => None,
    };
    let to = match (&occurrence, scope) {
        (Some(_), EditScope::ThisAndFuture) => {
            return Outcome::refused(key("dialogs.event.rsvp.followingNotAnswerable"));
        }
        (Some(occurrence), EditScope::Occurrence) => occurrence.clone(),
        (Some(_), EditScope::Series) => series,
        (None, _) => event.id.clone(),
    };
    let is_one = occurrence.as_ref() == Some(&to);
    // What you had before you: the host refuses where that is another one by now.
    let seen = Event {
        id: occurrence.unwrap_or_else(|| event.id.clone()),
        ..event
    };
    let calendar = seen.calendar_id.clone();
    match answer_event(writes, &to, &calendar, answer, Some(&seen)).await {
        Ok(done) => {
            let sentence = match done.outcome {
                AnswerOutcome::Sent => "dialogs.event.rsvp.responded",
                AnswerOutcome::Waits | AnswerOutcome::AsBefore => "dialogs.event.rsvp.answered",
            };
            let said = Message::from(key(sentence).with("status", answer_word(answer)));
            // Something else of the event may wait still: that is no word about the answer.
            let waiting = done
                .event
                .filter(|_| done.outcome == AnswerOutcome::Waits)
                .map(|event| {
                    let waits = WaitingFacts::read(writes.operations, &writes.db.shared());
                    waits.of_saved(&[SavedItem::from(&event)], false)
                });
            Outcome::whole(said.then(waiting.unwrap_or_default()))
        }
        // The series is never answered instead.
        Err(Error::Unsupported(_)) if is_one => {
            Outcome::refused(key("dialogs.event.rsvp.occurrenceUnsupported"))
        }
        Err(err) => event_failed(&err),
    }
}
