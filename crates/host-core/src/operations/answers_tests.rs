//! Your answers to invitations: they wait beside the changes of the event, and for your
//! word before they go out.

use cal_core::attendee::MailTo;
use cal_core::operation::OperationKind;
use cal_core::AttendeeResponse;

use super::*;
use crate::cache::has_snapshot;
use crate::event_save::{answer_event, AnswerOutcome, Answered};

const ADA: &str = "ada@example.org";
const TENTH: &str = "Standup::rid::2026-08-10T08:00:00Z";

use AttendeeStatus::{Accepted, Declined, NeedsAction, Tentative};

/// Somebody else invited you and Ada, and neither has answered.
fn invited(row: &mut Event) {
    row.organized_elsewhere = true;
    row.attendees = [ME, ADA].map(String::from).into();
    let none = |email: &str| AttendeeResponse {
        email: email.into(),
        name: None,
        status: NeedsAction,
    };
    row.attendee_responses = [ME, ADA].map(none).into();
}

fn rings(row: &mut Event) {
    row.reminders = vec![Reminder {
        kind: ReminderKind::Relative { minutes_before: 10 },
        sound: None,
    }];
}

/// What you and Ada answered to `row`.
fn answers(row: &Event) -> (AttendeeStatus, AttendeeStatus) {
    let of = |who: &str| {
        let mut answers = row.attendee_responses.iter();
        answers.find(|answer| answer.email == who).unwrap().status
    };
    (of(ME), of(ADA))
}

impl Fixture {
    /// "Call" and "Standup" are invitations, there and in the store.
    fn invitations() -> Self {
        let f = Self::new();
        for id in ["Call", "Standup"] {
            f.diary.elsewhere(id, invited);
            f.reads(id);
        }
        f.store.cache.note_address(ACC, Some(ME)).unwrap();
        f
    }

    /// What became of an answer to what you saw.
    async fn answers_with(
        &self,
        id: &str,
        status: AttendeeStatus,
        seen: Option<&Event>,
    ) -> cal_core::Result<Answered> {
        let host = self.host();
        answer_event(&host, id, CAL, status, seen).await
    }

    async fn replies(&self, id: &str, status: AttendeeStatus) -> cal_core::Result<Option<Event>> {
        Ok(self.answers_with(id, status, None).await?.event)
    }

    /// Whether the calendar is to be read: its provider names no version of what it has
    /// after an answer.
    fn is_read_again(&self) -> bool {
        let state = self.store.cache.get_sync_state(ACC, SyncScope::Events, CAL);
        !has_snapshot(&state.unwrap())
    }

    fn kinds(&self) -> Vec<OperationKind> {
        let listed = self.listed().into_iter();
        listed.map(|change| change.kind).collect()
    }
}

/// Without a connection your answer is kept and shown, to an event, a series and one
/// occurrence of it. It goes to the organizer, so you are asked before that.
#[tokio::test]
async fn an_answer_is_sent_with_your_word() {
    for (id, read) in [
        ("Call", "read Call"),
        ("Standup", "read Standup"),
        (TENTH, "read Standup"),
    ] {
        let f = Fixture::invitations();
        f.offline();
        let shown = f.replies(id, Accepted).await.unwrap().unwrap();
        assert_eq!(shown.pending, Some(PendingMark::NotSent));
        assert_eq!(answers(&shown), (Accepted, NeedsAction));
        assert_eq!(f.kinds(), [OperationKind::AnswerEvent]);
        let waits = f.listed().remove(0);
        assert_eq!(waits.mails, Some(MailTo::Organizer));
        assert_eq!(waits.occurrence.is_some(), id == TENTH);

        assert_eq!(f.later().await, [read], "{id}");
        assert_eq!(f.states(), [OperationState::Question]);
        assert!(f.listed()[0].asks_for_mail);
        f.agrees();
        let sent = f.later().await;
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(sent[1].starts_with("answer ") && sent[1].ends_with(": Accepted"));
        assert!(f.is_read_again());
        assert_eq!(f.states(), [OperationState::Landed]);
        let rows = f.diary.rows.lock().unwrap().clone();
        let accepted = rows.iter().filter(|row| !row.attendee_responses.is_empty());
        let accepted: Vec<_> = accepted.filter(|row| answers(row).0 == Accepted).collect();
        assert_eq!(accepted.len(), 1, "that one alone: {id}");
        assert!(names_the_same(&accepted[0].id, id, false));
    }
}

/// With a connection it goes out at once: you pressed the button, and nobody asks.
#[tokio::test]
async fn an_answer_goes_out_at_once() {
    let f = Fixture::invitations();
    f.diary.asked();
    f.views.0.lock().unwrap().clear();
    let shown = f.replies("Call", Tentative).await.unwrap().unwrap();
    assert_eq!((shown.pending, answers(&shown).0), (None, Tentative));
    assert_eq!(f.diary.asked(), ["answer Call: Tentative"]);
    assert!(f.listed().is_empty());
    assert_eq!(answers(&f.shown("Call").unwrap()).0, Tentative);
    assert!(f.is_read_again());

    // Refused, it is not kept.
    f.answers(Answer::Fails(Error::server_refused(403, "no")));
    let failed = f.replies("Call", Accepted).await.unwrap_err();
    assert_eq!(failed.refusal(), Some(WriteRefusal::ServerRefused));
    assert!(f.listed().is_empty());
}

/// Of two answers the last one counts, and nothing is left where that is the one the
/// provider has.
#[tokio::test]
async fn your_last_answer_counts() {
    let f = Fixture::invitations();
    f.diary.elsewhere("Call", |row| replied(row, ME, Tentative));
    f.reads("Call");
    for status in [Accepted, Declined] {
        f.offline();
        let shown = f.replies("Call", status).await.unwrap().unwrap();
        assert_eq!(answers(&shown).0, status);
        assert_eq!(f.kinds(), [OperationKind::AnswerEvent]);
    }
    f.offline();
    let answered = f.answers_with("Call", Tentative, None).await.unwrap();
    assert_eq!(answered.outcome, AnswerOutcome::AsBefore);
    let shown = answered.event.unwrap();
    assert_eq!((shown.pending, answers(&shown).0), (None, Tentative));
    assert!(f.listed().is_empty());

    // What you changed between two answers makes no difference.
    for (last, left) in [
        (
            Declined,
            vec![OperationKind::EditEvent, OperationKind::AnswerEvent],
        ),
        (Tentative, vec![OperationKind::EditEvent]),
    ] {
        f.offline();
        f.replies("Call", Accepted).await.unwrap();
        f.offline();
        f.saves("Call", rings).await.unwrap();
        assert_eq!(f.kinds().len(), 2);
        f.offline();
        let answered = f.answers_with("Call", last, None).await.unwrap();
        // The edit waits still.
        let outcome = match last {
            Declined => AnswerOutcome::Waits,
            _ => AnswerOutcome::AsBefore,
        };
        assert_eq!(answered.outcome, outcome);
        let shown = answered.event.unwrap();
        assert_eq!((answers(&shown).0, shown.reminders.len()), (last, 1));
        assert_eq!(f.kinds(), left);
    }
    f.offline();
    f.replies("Call", Accepted).await.unwrap();
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    f.offline();
    f.deletes("Call").await.unwrap();
    assert_eq!(
        f.kinds(),
        [OperationKind::DeleteEvent],
        "nor does a deletion"
    );
}

/// Given once more while nobody knows whether it arrived, an answer still waits.
#[tokio::test]
async fn an_answer_that_may_have_arrived_still_waits() {
    let f = Fixture::invitations();
    f.answers(Answer::Lost(Error::Network("reset".into())));
    for _ in 0..2 {
        let answered = f.answers_with("Call", Accepted, None).await.unwrap();
        assert_eq!(answered.outcome, AnswerOutcome::Waits);
        let shown = answered.event.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
        assert_eq!(f.kinds(), [OperationKind::AnswerEvent]);
    }
}

/// An occurrence says what its series says, so the same answer to it waits with the one to
/// that. One the provider keeps apart has an answer of its own.
#[tokio::test]
async fn an_answer_an_occurrence_has_from_its_series_waits_with_that() {
    let f = Fixture::invitations();
    f.offline();
    f.replies("Standup", Accepted).await.unwrap();
    let answered = f.answers_with(TENTH, Accepted, None).await.unwrap();
    assert_eq!(answered.outcome, AnswerOutcome::Waits);
    let shown = answered.event.unwrap();
    assert_eq!(
        (shown.id.as_str(), shown.pending),
        (TENTH, Some(PendingMark::NotSent))
    );
    assert_eq!(f.kinds(), [OperationKind::AnswerEvent]);

    let mut own = named(TENTH);
    invited(&mut own);
    replied(&mut own, ME, Accepted);
    f.puts(TENTH, own);
    f.reads(TENTH);
    let answered = f.answers_with(TENTH, Accepted, None).await.unwrap();
    assert_eq!(answered.outcome, AnswerOutcome::AsBefore);
    assert_eq!(f.kinds(), [OperationKind::AnswerEvent]);
}

/// An answer that goes out beside a change that waits is sent, whatever becomes of that.
#[tokio::test]
async fn an_answer_is_sent_beside_an_edit() {
    for (edit, mark) in [
        (None, None),
        (
            Some(Answer::Fails(Error::Forbidden("no".into()))),
            Some(PendingMark::NotSaved),
        ),
    ] {
        let f = Fixture::invitations();
        f.offline();
        f.saves("Call", rings).await.unwrap();
        f.diary.writes.lock().unwrap().clear();
        edit.into_iter().for_each(|edit| f.answers(edit));
        let answered = f.answers_with("Call", Accepted, None).await.unwrap();
        assert_eq!(answered.outcome, AnswerOutcome::Sent, "{mark:?}");
        assert_eq!(answered.event.unwrap().pending, mark);
        assert_eq!(answers(&f.diary.row("Call").unwrap()).0, Accepted);
    }
}

/// Nobody knows whether your answer arrived, and you gave another one since. It did not:
/// nobody asks you about it any more, and the second goes over what the provider has. So
/// does a deletion after a save.
#[tokio::test]
async fn an_answer_goes_on_without_the_one_before() {
    let f = Fixture::invitations();
    f.answers(Answer::Lost(Error::Network("reset".into())));
    f.replies("Call", Accepted).await.unwrap();
    f.diary
        .elsewhere("Call", |row| replied(row, ME, NeedsAction));
    f.offline();
    f.saves("Call", rings).await.unwrap();
    f.offline();
    f.replies("Call", Declined).await.unwrap();
    f.diary.writes.lock().unwrap().clear();
    f.later().await;
    let kinds = [OperationKind::EditEvent, OperationKind::AnswerEvent];
    assert_eq!(f.kinds(), kinds, "without the first");
    f.agrees_to_the_answer();
    f.later().await;
    let there = f.diary.row("Call").unwrap();
    assert_eq!((answers(&there).0, there.reminders.len()), (Declined, 1));

    let f = Fixture::new();
    f.answers(Answer::Lost(Error::Network("reset".into())));
    f.saves("Call", title("Mine")).await.unwrap();
    f.diary.elsewhere("Call", |row| row.title = "Call".into());
    f.offline();
    f.deletes("Call").await.unwrap();
    assert_eq!(f.kinds().len(), 2);
    f.diary.asked();
    let sent = ["read Call", "delete Call in cal-a"];
    assert_eq!(f.later().await, sent, "it is not saved once more");
}

/// A change you give up is out of what was made over it, but not out of what was made over
/// a later one that says the same thing anew.
#[tokio::test]
async fn what_was_said_anew_stays_with_the_changes_after_it() {
    let f = Fixture::invitations();
    f.offline();
    f.saves("Call", title("First")).await.unwrap();
    f.offline();
    f.replies("Call", Accepted).await.unwrap();
    f.offline();
    f.saves("Call", title("Second")).await.unwrap();
    f.offline();
    f.replies("Call", Declined).await.unwrap();
    assert_eq!(
        f.kinds().len(),
        3,
        "the last answer took the place of the first"
    );
    let first = f.listed().remove(0);
    assert!(f.operations.discard(&first.id).unwrap());
    let all = |c: &rusqlite::Connection| journal::of_all::<EventChange>(c);
    let left = f.store.db.with_conn(all).unwrap().into_iter();
    let left = left.map(|op| (op.kind, op.change.unwrap().base.title));
    let left: Vec<_> = left.collect();
    let said = [
        (OperationKind::EditEvent, "Call".to_owned()),
        (OperationKind::AnswerEvent, "Second".to_owned()),
    ];
    assert_eq!(left, said);
}

/// A save that changes nothing is no word for an answer that waits for one.
#[tokio::test]
async fn a_save_sends_no_answer() {
    let f = Fixture::invitations();
    f.offline();
    f.replies("Call", Accepted).await.unwrap();
    f.later().await;
    assert!(f.listed()[0].asks_for_mail);
    for saves in 0..2 {
        match saves {
            0 => f.saves("Call", |_| ()).await.unwrap(),
            _ => f.saves("Call", rings).await.unwrap(),
        };
        assert_eq!(f.diary.asked(), [] as [String; 0], "{saves}");
        assert!(f.listed().iter().any(|change| change.asks_for_mail));
    }
}

/// You answer what you see: where it takes place at another time by now, nothing goes out.
#[tokio::test]
async fn an_answer_is_to_what_you_saw() {
    let f = Fixture::invitations();
    let seen = f.shown("Call").unwrap();
    f.diary.elsewhere("Call", |row| row.title = "Theirs".into());
    f.reads("Call");
    let answered = f.answers_with("Call", Accepted, Some(&seen)).await.unwrap();
    assert_eq!(answered.outcome, AnswerOutcome::Sent);
    f.diary.elsewhere("Call", from("05T10:00"));
    f.reads("Call");
    f.diary.asked();
    let changed = f.answers_with("Call", Declined, Some(&seen)).await;
    assert!(matches!(changed, Err(Error::Conflict(_))), "{changed:?}");
    assert_eq!(f.diary.asked(), [] as [String; 0]);
    assert!(f.listed().is_empty());
}

/// So is one occurrence, and a series you opened at one: the views show it with what its
/// series says beside. It may stand elsewhere by now, or not at all.
#[tokio::test]
async fn an_answer_is_to_the_occurrence_you_saw() {
    let own = |start: &str| {
        let mut row = named(TENTH);
        invited(&mut row);
        from(start)(&mut row);
        row
    };
    for id in [TENTH, "Standup"] {
        let f = Fixture::invitations();
        let series = f.shown("Standup").unwrap();
        let held = f.store.cache.held_and_shown(ACC, CAL, TENTH).unwrap();
        let seen = Event {
            recurrence: series.recurrence.clone(),
            tzid: Some("Europe/Berlin".into()),
            etag: series.etag.clone(),
            ..held.unwrap().1
        };
        let answered = f.answers_with(id, Accepted, Some(&seen)).await.unwrap();
        assert_eq!(answered.outcome, AnswerOutcome::Sent, "{id}");

        f.puts(TENTH, own("10T15:00"));
        f.reads(TENTH);
        f.diary.asked();
        let moved = f.answers_with(id, Declined, Some(&seen)).await;
        assert!(matches!(moved, Err(Error::Conflict(_))), "{id}: {moved:?}");
        let as_now = own("10T15:00");
        f.answers_with(id, Declined, Some(&as_now)).await.unwrap();

        f.skips("10T08:00").await;
        f.reads("Standup");
        f.diary.asked();
        let gone = f.answers_with(id, Accepted, Some(&seen)).await;
        assert!(matches!(gone, Err(Error::Conflict(_))), "{id}: {gone:?}");
        assert_eq!(f.diary.asked(), [] as [String; 0]);
    }
}

/// You answered one occurrence and the series, and both waited. What the series brought
/// the occurrence is your own answer, no change of somebody else.
#[tokio::test]
async fn an_answer_to_an_occurrence_goes_over_the_one_to_its_series() {
    let f = Fixture::invitations();
    let mut own = named(TENTH);
    invited(&mut own);
    f.puts(TENTH, own);
    f.reads(TENTH);
    f.offline();
    f.replies(TENTH, Declined).await.unwrap();
    f.offline();
    f.replies("Standup", Accepted).await.unwrap();
    f.later().await;
    f.agrees_to_the_answer();
    f.later().await;
    f.diary.elsewhere(TENTH, |row| replied(row, ME, Accepted));
    f.later().await;
    let open = f.listed().into_iter().find(|change| change.asks_for_mail);
    assert!(open.is_some(), "{:?}", f.states());
    f.agrees_to_the_answer();
    f.later().await;
    assert_eq!(answers(&f.diary.row(TENTH).unwrap()).0, Declined);
}

/// An answer is no save of the event: whichever comes first, both go out by themselves,
/// the second over what the provider made of the first.
#[tokio::test]
async fn an_answer_and_an_edit_are_two_changes() {
    for answers_first in [false, true] {
        let f = Fixture::invitations();
        for answer in [answers_first, !answers_first] {
            f.offline();
            let shown = match answer {
                true => f.replies("Call", Accepted).await.unwrap().unwrap(),
                false => f.saves("Call", rings).await.unwrap(),
            };
            assert_eq!(shown.pending, Some(PendingMark::NotSent));
        }
        let mut kinds = [OperationKind::EditEvent, OperationKind::AnswerEvent];
        if answers_first {
            kinds.reverse();
        }
        assert_eq!(f.kinds(), kinds);
        let shown = f.shown("Call").unwrap();
        assert_eq!((answers(&shown).0, shown.reminders.len()), (Accepted, 1));

        // The edit, which mails nobody, does not try at once behind the answer.
        f.diary.writes.lock().unwrap().clear();
        f.later().await;
        f.agrees_to_the_answer();
        f.later().await;
        assert_eq!(f.states(), [OperationState::Landed; 2], "{answers_first}");
        let there = f.diary.row("Call").unwrap();
        assert_eq!((answers(&there).0, there.reminders.len()), (Accepted, 1));
    }
}

impl Fixture {
    fn agrees_to_the_answer(&self) {
        let mut asks = self
            .listed()
            .into_iter()
            .filter(|change| change.asks_for_mail);
        let answer = asks.next().unwrap();
        assert_eq!(answer.kind, OperationKind::AnswerEvent);
        assert!(self.operations.decide(&answer.id, true).unwrap());
    }
}

/// You answered for another time than it takes place at by now, or it was called off:
/// that is a question. What the others answer, or how it is called, is none.
#[tokio::test]
async fn an_answer_to_what_was_moved_is_a_question() {
    type Theirs = fn(&mut Event);
    let moved: Theirs = |row| from("05T10:00")(row);
    let called_off: Theirs = |row| row.cancelled = true;
    let other: Theirs = |row| {
        replied(row, ADA, Declined);
        row.title = "Theirs".into();
    };
    for (theirs, is_doubtful) in [(moved, true), (called_off, true), (other, false)] {
        let f = Fixture::invitations();
        f.offline();
        f.replies("Call", Accepted).await.unwrap();
        f.diary.elsewhere("Call", theirs);
        assert_eq!(f.later().await, ["read Call"]);
        let asks = f.listed().remove(0);
        assert_eq!(asks.state, OperationState::Question);
        assert_eq!(asks.asks_for_mail, !is_doubtful);
        assert_eq!(asks.mails, Some(MailTo::Organizer));
        let Some(PendingWhat::Event(what)) = asks.what else {
            panic!("an event")
        };
        assert_eq!(what.fields, [EventPart::Answer]);
        assert!(!what.their_fields.contains(&EventPart::Answer));
        assert!(what.can_keep_mine);
        let held = what.theirs.unwrap().attendee_responses;
        let emails: Vec<_> = held.iter().map(|answer| answer.email.as_str()).collect();
        assert_eq!(emails, [ME], "yours alone");

        f.agrees();
        assert_eq!(f.later().await, ["read Call", "answer Call: Accepted"]);
        assert_eq!(f.states(), [OperationState::Landed]);
    }
}

/// Nobody knows whether the answer arrived. It is looked for, and not sent again where
/// the provider has it, nor where the event left the calendar with what you declined.
#[tokio::test]
async fn an_answer_that_may_have_arrived_is_looked_for() {
    for (status, leaves) in [(Accepted, false), (Declined, false), (Declined, true)] {
        let f = Fixture::invitations();
        f.answers(Answer::Lost(Error::Network("reset".into())));
        let shown = f.replies("Call", status).await.unwrap().unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
        if leaves {
            f.diary.rows.lock().unwrap().retain(|row| row.id != "Call");
        }
        assert_eq!(f.later().await, ["read Call"], "{status:?} {leaves}");
        assert_eq!(f.states(), [OperationState::Landed]);
    }

    // Never sent, there is nothing to answer any more.
    let f = Fixture::invitations();
    f.offline();
    f.replies("Call", Declined).await.unwrap();
    f.diary.rows.lock().unwrap().retain(|row| row.id != "Call");
    assert_eq!(f.later().await, ["read Call"]);
    assert_eq!(f.states(), [OperationState::Refused]);
}

/// The event is still there, and you are not among the invited any more: there is nobody
/// to answer. One you declined may have taken you out itself.
#[tokio::test]
async fn an_answer_nobody_asks_for_is_not_sent() {
    let without_you = |row: &mut Event| {
        row.attendees.retain(|who| who != ME);
        row.attendee_responses.retain(|answer| answer.email != ME);
    };
    for (status, is_lost, ends) in [
        (Accepted, false, OperationState::Refused),
        (Declined, false, OperationState::Refused),
        (Accepted, true, OperationState::Refused),
        (Declined, true, OperationState::Landed),
    ] {
        let f = Fixture::invitations();
        match is_lost {
            true => f.answers(Answer::Lost(Error::Network("reset".into()))),
            false => f.offline(),
        }
        f.replies("Call", status).await.unwrap();
        f.diary.elsewhere("Call", without_you);
        assert_eq!(f.later().await, ["read Call"], "{status:?}");
        assert_eq!(f.states(), [ends], "{status:?} {is_lost}");
        let shown = f.shown("Call").unwrap();
        assert_eq!(shown.attendee_responses.len(), 1, "as it is there");
    }
}

/// Where nobody gets mail from the calendar, nobody asks. Where Aperio does not know
/// which of the invited you are, there is nothing it could keep.
#[tokio::test]
async fn an_answer_without_mail_or_without_an_address() {
    let f = Fixture::invitations();
    f.listed_as(|calendar| calendar.supports_scheduling = false);
    f.offline();
    f.replies("Call", Accepted).await.unwrap();
    assert_eq!(f.listed()[0].mails, None);
    assert_eq!(f.later().await, ["read Call", "answer Call: Accepted"]);

    let f = Fixture::invitations();
    f.store.cache.note_address(ACC, None).unwrap();
    f.offline();
    let failed = f.replies("Call", Accepted).await.unwrap_err();
    assert_eq!(failed.landed(), Landed::Never);
    assert!(f.listed().is_empty());
    f.diary.asked();
    f.replies("Call", Accepted).await.unwrap();
    assert_eq!(f.diary.asked(), ["answer Call: Accepted"]);
}
