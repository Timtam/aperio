//! Changes that would mail somebody, and wait for your word before they do.

use std::time::Duration;

use cal_core::attendee::MailTo;

use super::*;

impl Fixture {
    /// The store has the event `id` as its provider has it now.
    pub(super) fn reads(&self, id: &str) {
        let row = self.diary.row(id).unwrap();
        let kept = |tx: &rusqlite::Transaction<'_>| put_event(tx, ACC, CAL, &row);
        self.store.db.with_tx(kept).unwrap();
    }

    /// "Call" has a guest, there and in the store.
    fn meeting() -> Self {
        let f = Self::new();
        f.diary.elsewhere("Call", guest);
        f.reads("Call");
        f
    }

    /// The calendar is one that can do what `change` says.
    pub(super) fn listed_as(&self, change: impl FnOnce(&mut Calendar)) {
        let mut calendar = crate::cache::tests::calendar(CAL);
        change(&mut calendar);
        self.store
            .cache
            .replace_calendars(ACC, &[calendar])
            .unwrap();
    }

    /// Save the event with a change `edit`, and that its guests are told.
    async fn tells(&self, id: &str, edit: impl FnOnce(&mut Event)) -> cal_core::Result<Event> {
        let told = |row: &mut Event| {
            edit(row);
            row.send_invitations = true;
        };
        self.saves(id, told).await
    }

    /// Delete the event, and that its guests are told.
    async fn cancels(&self, id: &str) -> Option<Event> {
        let host = self.host();
        let gone = delete_event(&host, id, Some(CAL), true, true, None).await;
        gone.unwrap()
    }

    pub(super) fn agrees(&self) {
        let id = self.listed().pop().unwrap().id;
        assert!(self.operations.decide(&id, true).unwrap());
    }
}

/// An occurrence that came back with a save its guests were told of goes with your word.
#[tokio::test]
async fn a_deletion_left_undone_asks_before_it_mails() {
    for agrees in [false, true] {
        let f = Fixture::with(super::occurrences::leaves_back(&["10T08:00"]), &[]);
        f.diary.elsewhere("Standup", guest);
        f.reads("Standup");
        f.skips("10T08:00").await;
        f.tells("Standup", title("Daily")).await.unwrap();
        // It asks once it could go out, and nothing goes out before your word.
        assert_eq!(f.later().await, ["read Standup"]);
        let left = f.listed().pop().unwrap();
        assert!(left.asks_for_mail, "{left:?}");
        assert!(f.operations.decide(&left.id, agrees).unwrap());
        f.later().await;
        let skipped: &[_] = if agrees { &[at("10T08:00")] } else { &[] };
        assert_eq!(f.skipped(), skipped);
    }
}

/// The change of a meeting waits like any other. Before it goes out you are asked, and
/// its guests are mailed only with your word.
#[tokio::test]
async fn a_meeting_is_sent_with_your_word() {
    for deletes in [false, true] {
        for agrees in [false, true] {
            let f = Fixture::meeting();
            f.offline();
            let shown = match deletes {
                true => f.deletes("Call").await.unwrap().unwrap(),
                false => f.saves("Call", title("Mine")).await.unwrap(),
            };
            let marks = match deletes {
                true => (PendingMark::Deleting, PendingMark::DeletionQuestion),
                false => (PendingMark::NotSent, PendingMark::Question),
            };
            assert_eq!(shown.pending, Some(marks.0));
            let waits = f.listed().remove(0);
            assert_eq!(waits.mails, Some(MailTo::Guests));
            assert!(!waits.asks_for_mail, "not before it can go out");

            assert_eq!(f.later().await, ["read Call"]);
            assert_eq!(f.shown("Call").unwrap().pending, Some(marks.1));
            let asks = f.listed().remove(0);
            assert_eq!(asks.state, OperationState::Question);
            assert!(asks.asks_for_mail);
            assert_eq!(asks.mails, Some(MailTo::Guests));
            assert_eq!(f.later().await, [] as [String; 0], "it stays with you");

            assert!(f.operations.decide(&asks.id, agrees).unwrap());
            let sent = f.later().await;
            if !agrees {
                assert_eq!(sent, [] as [String; 0]);
                assert!(f.listed().is_empty());
                assert_eq!(f.shown("Call"), f.diary.row("Call"));
                continue;
            }
            let write = match deletes {
                true => "delete Call in cal-a",
                false => "save Mine, with a guest",
            };
            assert_eq!(sent, ["read Call", write]);
            assert_eq!(f.states(), [OperationState::Landed]);
            assert_eq!(f.listed()[0].mails, None, "nothing goes out any more");
        }
    }
}

/// Your word counts until the change arrives, however often the provider is out of
/// reach, and for what you agreed to: another save asks anew.
#[tokio::test]
async fn your_word_holds_until_the_change_arrives() {
    let f = Fixture::meeting();
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    f.later().await;
    f.agrees();
    f.offline();
    let sent = ["read Call", "save Mine, with a guest"];
    assert_eq!(f.later().await, sent);
    assert_eq!(f.states(), [OperationState::Waiting]);
    assert_eq!(f.listed()[0].mails, None, "you agreed already");
    assert_eq!(f.later().await, sent);
    assert_eq!(f.states(), [OperationState::Landed]);

    let f = Fixture::meeting();
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    f.later().await;
    f.agrees();
    f.offline();
    f.later().await;
    f.offline();
    f.saves("Call", place("Turin")).await.unwrap();
    assert_eq!(f.listed()[0].mails, Some(MailTo::Guests));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Question]);
}

/// A calendar that tells the guests only when you want that.
fn quiet(calendar: &mut Calendar) {
    calendar.supports_scheduling = true;
}

/// A save that mails nobody goes out as it was meant: by itself where the calendar tells
/// the guests only when you want that, and with your word where you do.
#[tokio::test]
async fn only_what_mails_asks() {
    let f = Fixture::meeting();
    f.listed_as(quiet);
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    assert_eq!(f.listed()[0].mails, None);
    assert_eq!(f.later().await, ["read Call", "save Mine, with a guest"]);

    f.offline();
    f.tells("Call", place("Turin")).await.unwrap();
    assert_eq!(f.listed().last().unwrap().mails, Some(MailTo::Guests));
    assert_eq!(f.later().await, ["read Call"]);
    f.agrees();
    let sent = ["read Call", "save Mine, with a guest, told"];
    assert_eq!(f.later().await, sent);

    // What you wanted told once is told, whatever you change after it.
    f.offline();
    f.tells("Call", place("Genoa")).await.unwrap();
    f.offline();
    f.saves("Call", title("Yours")).await.unwrap();
    assert_eq!(f.listed().last().unwrap().mails, Some(MailTo::Guests));
}

/// What you wanted told waits for your word. A save after it that tells nobody is no such
/// word, and joins it, nor is one that changes nothing. A deletion takes its place, and
/// tells who that is to tell.
#[tokio::test]
async fn a_silent_save_is_no_word_for_a_mail() {
    let asks = || async {
        let f = Fixture::meeting();
        f.listed_as(quiet);
        f.offline();
        f.tells("Call", title("Mine")).await.unwrap();
        f.later().await;
        assert_eq!(f.states(), [OperationState::Question]);
        f
    };
    let f = asks().await;
    let shown = f.saves("Call", place("Turin")).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(f.later().await, ["read Call"]);
    assert!(f.listed()[0].asks_for_mail);
    f.agrees();
    let sent = ["read Call", "save Mine, with a guest, told"];
    assert_eq!(f.later().await, sent);

    let f = asks().await;
    f.tells("Call", |_| ()).await.unwrap();
    assert_eq!(f.diary.asked(), [] as [String; 0]);
    assert_eq!(f.later().await, ["read Call"]);
    assert!(f.listed()[0].asks_for_mail);

    let f = asks().await;
    f.deletes("Call").await.unwrap();
    assert_eq!(f.later().await, ["read Call", "delete Call in cal-a"]);

    // And the other way round.
    let f = Fixture::meeting();
    f.listed_as(quiet);
    f.offline();
    f.cancels("Call").await;
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    assert_eq!(f.later().await, ["read Call", "save Mine, with a guest"]);
}

/// Who was to be told may not be by now: its guests are invited by file.
#[tokio::test]
async fn nobody_is_told_who_is_invited_by_file_by_now() {
    let f = Fixture::meeting();
    f.listed_as(quiet);
    f.offline();
    f.cancels("Call").await;
    assert_eq!(f.listed()[0].mails, Some(MailTo::Guests));
    f.diary.elsewhere("Call", |row| row.invites_by_file = true);
    assert_eq!(f.later().await, ["read Call", "delete Call in cal-a"]);
}

/// Its guests may be gone by the time you are asked. Agreed that it goes out, that is no
/// word for the mail to one who is invited after it.
#[tokio::test]
async fn what_mails_nobody_any_more_is_no_word_for_a_mail() {
    let f = Fixture::meeting();
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    f.later().await;
    assert!(f.listed()[0].asks_for_mail);
    f.diary.elsewhere("Call", |row| row.attendees.clear());
    f.reads("Call");
    assert_eq!(f.listed()[0].mails, None);
    f.agrees();
    f.diary.elsewhere("Call", guest);
    assert_eq!(f.later().await, ["read Call"]);
    assert!(f.listed()[0].asks_for_mail);
    f.agrees();
    let sent = ["read Call", "save Mine, with a guest"];
    assert_eq!(f.later().await, sent);
}

/// A guest may be invited to one occurrence alone. With the series that is cancelled too.
#[tokio::test]
async fn the_guest_of_an_occurrence_hears_that_its_series_goes() {
    let mut invited = moved_occurrence();
    guest(&mut invited);
    let f = Fixture::with(Diary::default(), &[invited]);
    f.offline();
    f.deletes("Standup").await.unwrap();
    assert_eq!(f.listed()[0].mails, Some(MailTo::Guests));
    assert_eq!(f.later().await, ["read Standup"]);
    assert!(f.listed()[0].asks_for_mail);
}

/// Aperio ends while a save with mail is on its way. That was agreed to for then only.
#[tokio::test]
async fn what_you_agreed_to_with_a_save_ends_with_it() {
    let f = Fixture::meeting();
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    f.diary.stalls.store(true, Ordering::Relaxed);
    let saving = f.saves("Call", place("Turin"));
    let ended = tokio::time::timeout(Duration::from_millis(200), saving).await;
    assert!(ended.is_err(), "{ended:?}");
    f.diary.stalls.store(false, Ordering::Relaxed);
    assert_eq!(f.listed()[0].mails, Some(MailTo::Guests));
    assert_eq!(f.later().await, ["read Call"]);
    assert!(f.listed()[0].asks_for_mail);
}

/// Somebody else's invitation goes with word to the one who invited you, on a calendar
/// that tells them. Your own reminder on it is nobody's business.
#[tokio::test]
async fn an_invitation_deleted_later_is_a_question() {
    let invited = || {
        let f = Fixture::new();
        f.diary.elsewhere("Call", |row| {
            guest(row);
            row.organized_elsewhere = true;
        });
        f.reads("Call");
        f.listed_as(|calendar| {
            calendar.supports_scheduling = true;
            calendar.always_notifies_attendees = true;
            calendar.invitations_reply_only = true;
        });
        f.offline();
        f
    };
    let f = invited();
    f.deletes("Call").await.unwrap();
    assert_eq!(f.listed()[0].mails, Some(MailTo::Organizer));
    assert_eq!(f.later().await, ["read Call"]);
    f.agrees();
    assert_eq!(f.later().await, ["read Call", "delete Call in cal-a"]);

    let f = invited();
    let rings = |row: &mut Event| {
        row.reminders = vec![Reminder {
            kind: ReminderKind::Relative { minutes_before: 10 },
            sound: None,
        }];
    };
    f.saves("Call", rings).await.unwrap();
    assert_eq!(f.listed()[0].mails, None);
    assert_eq!(f.later().await, ["read Call", "save Call, with a guest"]);
}

/// You save a meeting while something of it waits: with a connection both go out at once,
/// as one, and nobody asks. Without one it waits, and asks.
#[tokio::test]
async fn a_meeting_saved_now_takes_what_waits_along() {
    let f = Fixture::new();
    f.offline();
    f.saves("Call", from("12T10:00")).await.unwrap();
    f.diary.elsewhere("Call", place("Turin"));
    f.diary.asked();
    let saved = f.saves("Call", guest).await.unwrap();
    assert_eq!(saved.pending, None);
    assert_eq!(f.diary.asked(), ["read Call", "save Call, with a guest"]);
    let row = f.diary.row("Call").unwrap();
    assert_eq!((row.start, row.attendees.len()), (at("12T10:00"), 1));
    assert_eq!(row.location.as_deref(), Some("Turin"));
    assert_eq!(f.shown("Call"), Some(row));
    assert_eq!(f.states(), [OperationState::Landed]);
    assert!(f.operations.news().unwrap().is_empty(), "the save said it");

    let f = Fixture::new();
    f.offline();
    f.saves("Call", from("12T10:00")).await.unwrap();
    f.offline();
    let shown = f.saves("Call", guest).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(
        f.listed()[0].mails,
        Some(MailTo::Guests),
        "not agreed for later"
    );
    assert_eq!(f.later().await, ["read Call"]);
    assert_eq!(f.states(), [OperationState::Question]);

    // Turned away, the save says so itself.
    let f = Fixture::new();
    f.offline();
    f.saves("Call", from("12T10:00")).await.unwrap();
    f.answers(Answer::Fails(Error::server_refused(403, "read only")));
    let failed = f.saves("Call", guest).await.unwrap_err();
    assert_eq!(failed.refusal(), Some(WriteRefusal::ServerRefused));
    assert_eq!(f.states(), [OperationState::Refused]);
}

/// Somebody else changed the same: that is one question, and with yours goes the mail.
/// Your word for the mail alone says nothing of what somebody changes after it.
#[tokio::test]
async fn somebody_elses_change_is_a_question_of_its_own() {
    let f = Fixture::meeting();
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    f.diary.elsewhere("Call", title("Theirs"));
    f.later().await;
    let asks = f.listed().remove(0);
    assert_eq!(asks.state, OperationState::Question);
    assert!(!asks.asks_for_mail);
    assert_eq!(asks.mails, Some(MailTo::Guests), "the question names it");
    f.agrees();
    assert_eq!(f.later().await, ["read Call", "save Mine, with a guest"]);

    let f = Fixture::meeting();
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    f.later().await;
    f.agrees();
    f.diary.elsewhere("Call", title("Theirs"));
    assert_eq!(f.later().await, ["read Call"]);
    let asks = f.listed().remove(0);
    assert_eq!(asks.state, OperationState::Question);
    assert!(!asks.asks_for_mail);
    assert_eq!(asks.mails, Some(MailTo::Guests), "and names it again");
}
