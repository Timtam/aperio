//! Deleting an event as you do it ([`crate::event_removal`]): what is asked before, what
//! goes then, and what is said and offered after.

use cal_core::event_removal::RemovalReach;
use cal_core::message::spoken::say;
use cal_core::operation::OperationKind;
use cal_core::question::{Ahead, Answers, Question, Step};
use cal_core::EventRecurrence;

use super::*;
use crate::event_removal::{EventRemoval, EventRemoved};
use crate::invitation_send::OfferedMail;

/// "ev-1" of "cal-a", at that hour of that day of August.
pub(super) fn august(day: u32, hour: u32) -> DateTime<Utc> {
    format!("2026-08-{day:02}T{hour:02}:00:00Z")
        .parse()
        .unwrap()
}

/// "ev-1", every Monday of August from the 3rd on.
pub(super) fn mondays() -> Event {
    Event {
        recurrence: Some(EventRecurrence::new(
            "FREQ=WEEKLY;BYDAY=MO".into(),
            Vec::new(),
        )),
        ..event("ev-1", "cal-a")
    }
}

/// The date of [`mondays`] on that day as a row of its own.
pub(super) fn row_of(day: u32) -> Event {
    Event {
        id: override_id("ev-1", august(day, 8)),
        start: august(day, 10),
        end: august(day, 11),
        recurrence: None,
        ..mondays()
    }
}

pub(super) fn with_guests(event: Event) -> Event {
    Event {
        attendees: vec!["ada@example.com".into()],
        ..event
    }
}

/// The calendar `id`, whose provider tells the guests whatever it is asked.
pub(super) fn tells_by_itself(id: &str) -> Calendar {
    Calendar {
        supports_scheduling: true,
        always_notifies_attendees: true,
        notifier_name: Some("iCloud".into()),
        ..calendar(id)
    }
}

/// Its guests hear of it by the files Aperio offers to send.
pub(super) fn by_file(event: Event) -> Event {
    Event {
        invites_by_file: true,
        ..with_guests(event)
    }
}

fn removal(day: Option<u32>) -> EventRemoval {
    EventRemoval {
        event_id: "ev-1".into(),
        calendar_id: "cal-a".into(),
        title: "Standup".into(),
        occurrence: day.map(|day| august(day, 8)),
        reach: None,
        tells_guests: None,
        language: "de".into(),
        answers: Answers::new(),
        go: false,
    }
}

/// What it answers once it went through.
pub(super) fn done<T: std::fmt::Debug>(step: Step<T>) -> T {
    match step {
        Step::Done(answer) => answer,
        step => panic!("it is not through: {step:?}"),
    }
}

/// `question` is agreed to.
pub(super) fn yes(question: &Question) -> Answers {
    let [choice] = question.choices.as_slice() else {
        panic!("not one choice: {question:?}")
    };
    Answers::from([(question.id.clone(), choice.id.clone())])
}

impl Office {
    /// An office whose "cal-a" has `rows`.
    pub(super) fn holding(rows: &[Event], provider: Provider) -> Self {
        let office = Self::new(provider, Rooms::default());
        let kept = office.store.cache.replace_calendar_events(
            ACC,
            "cal-a",
            crate::cache::unbounded_window(),
            rows,
        );
        kept.unwrap();
        office.list(["cal-a", "cal-b"].map(calendar));
        office
    }

    /// Both calendars can tell the guests.
    pub(super) fn telling(self) -> Self {
        self.list(["cal-a", "cal-b"].map(|id| Calendar {
            supports_scheduling: true,
            ..calendar(id)
        }));
        self
    }

    /// Delete it, with each question answered by its choice in `take`. The questions, and
    /// how far it came: one that `take` does not know is left open.
    async fn remove(
        &self,
        mut removal: EventRemoval,
        take: &[(&str, &str)],
    ) -> (Vec<String>, Step<EventRemoved>) {
        let mut asked = Vec::new();
        loop {
            let step = self.meetings().remove(&removal).await;
            if removal.go {
                return (asked, step);
            }
            // Nothing happens before the last answer.
            assert!(self.provider.asked().is_empty());
            let Step::Ask(question) = &step else {
                if step != Step::Ready(Ahead::default()) {
                    return (asked, step);
                }
                removal.go = true;
                continue;
            };
            assert!(!say("de", &question.text).is_empty());
            asked.push(question.id.clone());
            let taken = take.iter().find(|(id, _)| *id == question.id);
            let Some((id, choice)) = taken else {
                return (asked, step);
            };
            assert!(question.choices.iter().any(|one| one.id == *choice));
            removal.answers.insert((*id).into(), (*choice).into());
        }
    }
}

/// A frontend takes the last question off the screen before the deletion, which may wait
/// for its provider.
#[tokio::test]
async fn it_says_that_nothing_is_left_to_ask() {
    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
    let sure = EventRemoval {
        answers: Answers::from([("sure".into(), "yes".into())]),
        ..removal(None)
    };
    let ready = office.meetings().remove(&sure).await;
    assert_eq!(ready, Step::Ready(Ahead::default()));
    assert!(office.provider.asked().is_empty());
    // Who goes ahead without an answer is asked all the same.
    let unasked = EventRemoval {
        go: true,
        ..removal(None)
    };
    let step = office.meetings().remove(&unasked).await;
    assert!(matches!(step, Step::Ask(_)));
    assert!(office.provider.asked().is_empty());
}

#[tokio::test]
async fn an_event_goes_once_you_said_so() {
    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
    let (asked, step) = office.remove(removal(None), &[]).await;
    assert_eq!(asked, ["sure"]);
    assert!(matches!(step, Step::Ask(_)));

    let (_, step) = office.remove(removal(None), &[("sure", "yes")]).await;
    let removed = done(step);
    assert_eq!(office.provider.asked(), ["delete ev-1 in cal-a"]);
    assert!(say("de", &removed.said).contains("Standup"));
    assert_eq!((removed.to_send, removed.series_id), (Vec::new(), None));
}

#[tokio::test]
async fn of_a_series_goes_as_much_as_you_choose() {
    for (reach, asked) in [
        ("occurrence", "skip ev-1 in cal-a on 2026-08-17"),
        ("this_and_future", "update ev-1 in cal-a"),
        ("series", "delete ev-1 in cal-a"),
    ] {
        let office = Office::holding(&[mondays()], Provider::default());
        let (questions, step) = office.remove(removal(Some(17)), &[("reach", reach)]).await;
        assert_eq!(questions, ["reach"], "{reach}");
        done(step);
        assert_eq!(office.provider.asked(), [asked], "{reach}");
    }
}

/// The series from its own row, where no date was picked, goes as a whole.
#[tokio::test]
async fn a_series_without_a_date_goes_as_a_whole() {
    let office = Office::holding(&[mondays()], Provider::default());
    let whole = EventRemoval {
        reach: Some(RemovalReach::ThisAndFuture),
        ..removal(None)
    };
    let (asked, step) = office.remove(whole, &[("sure", "yes")]).await;
    assert_eq!(asked, ["sure"]);
    done(step);
    assert_eq!(office.provider.asked(), ["delete ev-1 in cal-a"]);
}

/// The earlier dates stay, and whoever holds the series finds it by the id it has now.
#[tokio::test]
async fn a_series_ends_before_the_date_you_picked() {
    let mints = Provider {
        mints: true,
        ..Provider::default()
    };
    let office = Office::holding(&[mondays()], mints);
    let (_, step) = office
        .remove(removal(Some(17)), &[("reach", "this_and_future")])
        .await;
    assert_eq!(done(step).series_id.as_deref(), Some("ev-1+"));
    let reads = office.meetings().reads;
    let kept = reads.event("ev-1+", Some("cal-a")).unwrap().unwrap();
    let rrule = kept.recurrence.unwrap().rrule;
    assert!(rrule.contains("UNTIL=202608"), "{rrule}");
    assert!(!rrule.contains("UNTIL=20260817T08"), "{rrule}");
}

/// Nothing of it would be left to see: a rule that ends before it starts went on ringing
/// (118).
#[tokio::test]
async fn a_series_with_nothing_before_goes_as_a_whole() {
    let take = [("reach", "this_and_future")];
    let first_deleted = Event {
        recurrence: Some(EventRecurrence {
            exceptions: vec![august(3, 8)],
            ..mondays().recurrence.unwrap()
        }),
        ..mondays()
    };
    let called_off = Event {
        cancelled: true,
        ..row_of(3)
    };
    for (rows, day) in [
        (vec![mondays()], 3),
        (vec![first_deleted.clone()], 10),
        (vec![mondays(), called_off], 10),
    ] {
        let office = Office::holding(&rows, Provider::default());
        let (_, step) = office.remove(removal(Some(day)), &take).await;
        let said = say("de", &done(step).said);
        assert_eq!(office.provider.asked(), ["delete ev-1 in cal-a"], "{said}");
    }
    // One its provider keeps apart is still there, though the series leaves its place out
    // (125).
    let office = Office::holding(&[first_deleted, row_of(3)], Provider::default());
    let (_, step) = office.remove(removal(Some(10)), &take).await;
    done(step);
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"]);
}

/// The phone may have dates far before the first it names, that were changed on their own.
#[tokio::test]
async fn what_the_phone_has_before_the_first_date_stays() {
    let mut series = mondays();
    series.recurrence.as_mut().unwrap().dates_are_rows = true;
    let earlier = Event {
        id: override_id("ev-1", august(3, 8) - chrono::Duration::weeks(30)),
        ..row_of(3)
    };
    for (stands, apart, asked) in [
        (mondays(), vec![earlier], "update ev-1 in cal-a"),
        (mondays(), Vec::new(), "delete ev-1 in cal-a"),
        // One whose rule does not tell its dates can go as a whole all the same.
        (series.clone(), vec![row_of(3)], "delete ev-1 in cal-a"),
    ] {
        let phone = Provider {
            stands: Some(stands),
            apart,
            ..Provider::default()
        };
        let office = Office::holding(&[series.clone(), row_of(3)], phone);
        let take = [("reach", "this_and_future")];
        let (_, step) = office.remove(removal(Some(3)), &take).await;
        done(step);
        assert_eq!(office.provider.asked(), [asked]);
    }
}

/// Guests its provider can tell: the menu entry says it, or you are asked.
#[tokio::test]
async fn the_guests_hear_of_it_where_you_want_that() {
    for (said_before, take, told) in [
        (None, &[("guests", "tell")][..], ", telling"),
        (None, &[("guests", "leave")], ""),
        (Some(true), &[("sure", "yes")], ", telling"),
        (Some(false), &[("sure", "yes")], ""),
    ] {
        let rows = [with_guests(event("ev-1", "cal-a"))];
        let office = Office::holding(&rows, Provider::default()).telling();
        let removal = EventRemoval {
            tells_guests: said_before,
            ..removal(None)
        };
        let (asked, step) = office.remove(removal, take).await;
        assert_eq!(asked, [take[0].0]);
        done(step);
        let deleted = format!("delete ev-1 in cal-a{told}");
        assert_eq!(office.provider.asked(), [deleted]);
    }
}

/// Also of a series that only ends sooner. What its provider keeps of the dates after the
/// end goes with them.
#[tokio::test]
async fn a_shortened_series_tells_the_guests_too() {
    for (choice, tells) in [("tell", true), ("leave", false)] {
        let office = Office::holding(&[with_guests(mondays())], Provider::default()).telling();
        let take = [("reach", "this_and_future"), ("guests", choice)];
        let (asked, step) = office.remove(removal(Some(17)), &take).await;
        assert_eq!(asked, ["reach", "guests"]);
        done(step);
        let changed = office.provider.changed.lock().unwrap();
        let [shortened] = &changed[..] else {
            panic!("it is written once: {changed:?}");
        };
        assert_eq!(shortened.send_invitations, tells);
        assert!(shortened.truncate_tail_overrides);
    }
}

/// Where the provider tells the guests, there is no mail to send as well.
#[tokio::test]
async fn a_provider_that_tells_the_guests_leaves_no_mail() {
    for reach in ["occurrence", "this_and_future", "series"] {
        let office = Office::holding(&[with_guests(mondays())], Provider::default()).telling();
        let take = [("reach", reach), ("guests", "tell")];
        let (_, step) = office.remove(removal(Some(17)), &take).await;
        assert!(done(step).to_send.is_empty(), "{reach}");
    }
}

/// Its online meeting is a question of its own, the last one.
#[tokio::test]
async fn the_meeting_goes_where_you_want_that() {
    for (choice, dropped) in [("keep", &[][..]), ("delete", &["drop m-9"])] {
        let office = Office::new(Provider::default(), Rooms::default());
        office.attach("ev-1", "cal-a").await.unwrap();
        office.provider.asked();
        office.rooms.asked();
        let take = [("sure", "yes"), ("meeting", choice)];
        let (asked, step) = office.remove(removal(None), &take).await;
        assert_eq!(asked, ["sure", "meeting"]);
        done(step);
        assert_eq!(office.rooms.asked(), dropped);
    }
}

/// A series that only ends sooner keeps its meeting, and nobody is asked about it.
#[tokio::test]
async fn a_series_that_stays_keeps_its_meeting() {
    let office = Office::holding(&[linked(mondays())], Provider::default());
    office.bind_as(&linked(mondays()), Origin::Made);
    let take = [("reach", "this_and_future"), ("meeting", "delete")];
    let (asked, step) = office.remove(removal(Some(17)), &take).await;
    assert_eq!(asked, ["reach"]);
    done(step);
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"]);
    assert_eq!(office.bound(), ["ev-1"]);

    // From its first date on it goes as a whole, and its meeting is asked about.
    let (asked, step) = office.remove(removal(Some(3)), &take).await;
    assert_eq!(asked, ["reach", "meeting"]);
    done(step);
    assert!(office.bound().is_empty());
}

#[tokio::test]
async fn what_cannot_be_deleted_is_not_asked_about() {
    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
    office.list(["cal-a", "cal-b"].map(|id| Calendar {
        read_only: true,
        ..calendar(id)
    }));
    // A birthday is in such a calendar, and kept nowhere.
    let unkept = || EventRemoval {
        event_id: "ev-9".into(),
        ..removal(None)
    };
    let writable = Office::holding(&[], Provider::default());
    for (office, removal, is_named) in [
        (&office, removal(None), true),
        (&office, unkept(), true),
        (&writable, unkept(), false),
    ] {
        let (asked, step) = office.remove(removal, &[]).await;
        assert!(asked.is_empty());
        let Step::Refused { why } = step else {
            panic!("it is refused");
        };
        assert_eq!(say("de", &why).contains("Standup"), is_named);
        assert!(office.provider.asked().is_empty());
    }
}

#[tokio::test]
async fn a_provider_that_refuses_is_said_in_words() {
    let refuses = Provider {
        refused: &["delete"],
        ..Provider::default()
    };
    let office = Office::holding(&[event("ev-1", "cal-a")], refuses);
    let (_, step) = office.remove(removal(None), &[("sure", "yes")]).await;
    assert!(matches!(step, Step::Refused { .. }));
}

/// Its guests hear of it by the file you send, so its deletion never waits: it goes out
/// at once, or not at all.
#[tokio::test]
async fn a_meeting_by_file_goes_at_once_or_not_at_all() {
    let whole = (event("ev-1", "cal-a"), None, "delete ev-1 in cal-a");
    let date = (mondays(), Some(17), "skip ev-1 in cal-a on 2026-08-17");
    for ((row, day, asked), sent) in [
        (whole.clone(), true),
        (whole, false),
        (date.clone(), true),
        (date, false),
    ] {
        let provider = Provider {
            lost: if sent { &[] } else { &["delete", "skip"] },
            ..Provider::default()
        };
        let office = Office::holding(&[by_file(row)], provider);
        office.store.operations.pause(ACC, true).unwrap();
        let take = [("sure", "yes"), ("reach", "occurrence")];
        let (_, step) = office.remove(removal(day), &take).await;
        assert_eq!(office.provider.asked(), [asked]);
        match step {
            Step::Done(removed) => assert!(sent && !removed.to_send.is_empty()),
            Step::Refused { .. } => assert!(!sent),
            step => panic!("nothing is left to ask: {step:?}"),
        }
    }
}

#[tokio::test]
async fn a_deletion_that_waits_says_so() {
    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
    let take = [("sure", "yes")];
    let (_, step) = office.remove(removal(None), &take).await;
    let gone = say("de", &done(step).said);

    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
    office.store.operations.pause(ACC, true).unwrap();
    let (_, step) = office.remove(removal(None), &take).await;
    let waits = say("de", &done(step).said);
    assert!(office.provider.asked().is_empty());
    assert!(!waits.is_empty() && waits != gone, "{waits}");
}

/// So does a series that is to end sooner, and it does not claim that the guests know.
#[tokio::test]
async fn a_shortened_series_that_waits_says_so() {
    let shortened = |guests, unreached| async move {
        let provider = Provider {
            unreached,
            ..Provider::default()
        };
        // Only what is known in one version can wait to be changed.
        let read = Event {
            etag: Some("v1".into()),
            ..with_guests(mondays())
        };
        let office = Office::holding(&[read], provider).telling();
        let take = [("reach", "this_and_future"), ("guests", guests)];
        let (_, step) = office.remove(removal(Some(17)), &take).await;
        say("de", &done(step).said)
    };
    let told = shortened("tell", &[]).await;
    let quiet = shortened("leave", &[]).await;
    let waits = shortened("tell", &["update"]).await;
    assert_ne!(told, quiet);
    assert!(waits.starts_with(&quiet) && waits != quiet, "{waits}");
}

/// It waits to be deleted as a whole already: that is not taken back by ending it.
#[tokio::test]
async fn a_series_that_is_going_is_not_shortened_instead() {
    let office = Office::holding(&[mondays()], Provider::default());
    office.store.operations.pause(ACC, true).unwrap();
    for (day, take) in [
        (None, ("sure", "yes")),
        (Some(17), ("reach", "this_and_future")),
    ] {
        let (_, step) = office.remove(removal(day), &[take]).await;
        done(step);
    }
    let listed = office.store.operations.list().unwrap().changes;
    let kinds: Vec<_> = listed.iter().map(|change| change.kind).collect();
    assert_eq!(kinds, [OperationKind::DeleteEvent]);
}

/// A deleted date that stands again once the series is written is named.
#[tokio::test]
async fn a_shortened_series_names_what_came_back() {
    let mut series = mondays();
    let skipped = &mut series.recurrence.as_mut().unwrap().exceptions;
    skipped.push(august(10, 8));
    let mut words = Vec::new();
    for leaves_back in [Vec::new(), vec![august(10, 8)]] {
        let provider = Provider {
            leaves_back,
            ..Provider::default()
        };
        let office = Office::holding(&[series.clone()], provider);
        let take = [("reach", "this_and_future")];
        let (_, step) = office.remove(removal(Some(17)), &take).await;
        words.push(say("de", &done(step).said));
    }
    let rest = words[1].strip_prefix(&*words[0]);
    assert!(rest.is_some_and(|rest| rest.contains("10")), "{words:?}");
}

/// The guests of a meeting invited by file: the cancellation of what went, of one date
/// alone with the guests it had, or the series as it ends now.
#[tokio::test]
async fn the_mail_to_the_guests_is_offered() {
    let own_guest = Event {
        attendees: vec!["ben@example.com".into()],
        ..row_of(17)
    };
    let unnamed = Event {
        attendees: vec!["Room 3".into()],
        ..row_of(24)
    };
    let rows = [by_file(mondays()), own_guest.clone(), unnamed];
    for (reach, offer, gone) in [
        ("series", OfferedMail::Cancel, 1),
        ("this_and_future", OfferedMail::Update, 1),
        ("occurrence", OfferedMail::Cancel, 0),
    ] {
        let office = Office::holding(&rows, Provider::default());
        let (_, step) = office.remove(removal(Some(17)), &[("reach", reach)]).await;
        let [offered] = <[_; 1]>::try_from(done(step).to_send).expect(reach);
        let mail = offered.mail;
        assert_eq!(
            (mail.event.id.as_str(), mail.offer),
            ("ev-1", offer),
            "{reach}"
        );
        assert_eq!(mail.gone.len(), gone, "{reach}");
        assert_eq!(
            mail.occurrence.map(|off| (off.slot, off.row.attendees)),
            (reach == "occurrence").then(|| (august(17, 8), own_guest.attendees.clone())),
            "{reach}"
        );
    }
    // Of a date whose guests have no address nobody can be told.
    let office = Office::holding(&rows, Provider::default());
    let (_, step) = office
        .remove(removal(Some(24)), &[("reach", "occurrence")])
        .await;
    assert_eq!(done(step).to_send, []);
    // The dates before the cut stay, with their guests.
    let office = Office::holding(&rows, Provider::default());
    let (_, step) = office
        .remove(removal(Some(24)), &[("reach", "this_and_future")])
        .await;
    assert!(done(step).to_send[0].mail.gone.is_empty());
}

/// A meeting of somebody else is not called off by mail.
#[tokio::test]
async fn nobody_is_written_to_about_somebody_elses_meeting() {
    let theirs = Event {
        organized_elsewhere: true,
        ..by_file(event("ev-1", "cal-a"))
    };
    let office = Office::holding(&[theirs], Provider::default());
    let (_, step) = office.remove(removal(None), &[("sure", "yes")]).await;
    assert_eq!(done(step).to_send, []);
}
