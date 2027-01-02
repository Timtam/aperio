//! Carrying a saved change to the other copies of its appointment ([`crate::event_carry`]):
//! what is asked before, what is written with what each copy is, and what is said after.
//! "ev-1" is the changed one; its copies are in "Cal cal-b". This device is in Berlin.

use cal_core::event_edit::EditedEvent;
use cal_core::event_zone_form::EditScope;
use cal_core::group_carry::Reach;
use cal_core::message::spoken::say;
use cal_core::question::{Answers, Question, Said, Step};
use cal_core::{Reminder, ReminderKind};

use super::editor::{of, of_date, renamed};
use super::removal::{august, done, mondays, row_of, tells_by_itself, with_guests, yes};
use super::*;
use crate::event_anew::EventMoves;
use crate::event_carry::{ChangeCarried, ChangeToCarry};
use crate::event_edit::EventToSave;

/// `event` once more in "cal-b".
fn copy_of(event: Event, id: &str) -> Event {
    let (id, calendar_id) = (id.into(), "cal-b".into());
    Event {
        id,
        calendar_id,
        ..event
    }
}

/// Its provider has `copy`, and says what it is asked anew.
fn has(copy: Event) -> Provider {
    Provider {
        stands: Some(copy),
        ..Provider::default()
    }
}

fn refuses() -> Provider {
    Provider {
        refused: &["update"],
        ..Provider::default()
    }
}

/// An hour later.
fn later(edited: &mut EditedEvent) {
    let hour = chrono::Duration::hours(1);
    (edited.start, edited.end) = (edited.start + hour, edited.end + hour);
}

fn read(question: &Question) -> String {
    say("de", &question.text)
}

impl Office {
    /// `event` of "cal-a" and `copies` of "cal-b" are one appointment, and `provider` has
    /// `event` while it is saved.
    fn grouped(event: &Event, copies: &[Event]) -> Self {
        let office = Self::holding(std::slice::from_ref(event), has(event.clone()));
        fill(&office.store.cache, "cal-b", copies);
        office.group(&[std::slice::from_ref(event), copies].concat());
        office
    }

    /// What of `save` may go to the copies, whose provider answers as `provider` from then on.
    async fn saves_what_changes(
        &mut self,
        save: EventToSave,
        provider: Provider,
    ) -> Option<ChangeToCarry> {
        let (_, saved) = self.saved(&save, &[]).await;
        self.answers(provider);
        saved.carry
    }

    async fn carry(
        &self,
        change: &ChangeToCarry,
        answers: Answers,
        go: bool,
    ) -> Step<ChangeCarried> {
        let EventMeetings { reads, writes } = self.meetings();
        let said = Said { answers, go };
        EventMoves { reads, writes }.carry(change, &said).await
    }

    /// The question before anything is written, and what became of it once that was agreed
    /// to.
    async fn carried(&self, change: &ChangeToCarry) -> (String, ChangeCarried) {
        let question = self.offers_to_carry(change).await;
        let step = self.carry(change, yes(&question), true).await;
        (read(&question), done(step))
    }

    async fn offers_to_carry(&self, change: &ChangeToCarry) -> Question {
        match self.carry(change, Answers::new(), false).await {
            Step::Ask(question) => {
                assert!(self.provider.asked().is_empty());
                question
            }
            step => panic!("it asks nothing: {step:?}"),
        }
    }

    /// The question `carried` ends with is answered: by its choice, or by none.
    async fn goes_on(&self, carried: &ChangeCarried, takes: bool) -> ChangeCarried {
        let question = carried.next.as_ref().unwrap();
        let answers = match takes {
            true => yes(question),
            false => Answers::new(),
        };
        let rest = carried.rest.as_ref().unwrap();
        done(self.carry(rest, answers, true).await)
    }

    /// The copies that are one appointment with this one.
    fn together_with(&self, calendar: &str, id: &str) -> Vec<String> {
        let shared = self.store.db.shared();
        let held = EventGroupsRepo::new(&shared).holding(calendar, id).unwrap();
        let members = held.into_iter().flat_map(|(group, _)| group.members);
        let mut names: Vec<_> = members
            .map(|it| format!("{} {}", it.calendar_id, it.event_id))
            .collect();
        names.sort();
        names
    }
}

/// Each with what it is there: its own reminder stays.
#[tokio::test]
async fn every_copy_takes_the_change_and_keeps_the_rest() {
    let standup = event("ev-1", "cal-a");
    let ten = Reminder {
        kind: ReminderKind::Relative { minutes_before: 10 },
        sound: None,
    };
    let copy = Event {
        reminders: vec![ten.clone()],
        ..copy_of(standup.clone(), "copy")
    };
    let copies = [copy, copy_of(standup.clone(), "third")];
    let mut office = Office::grouped(&standup, &copies);
    let change = office.saves_what_changes(of(&standup, renamed), Provider::default());
    let change = change.await.unwrap();

    let (asked, carried) = office.carried(&change).await;
    assert_eq!(
        asked,
        "Diese Verabredung steht auch in Cal cal-b. Die Änderung (Titel) mitziehen?"
    );
    assert_eq!(say("de", &carried.said), "2 Kopien aktualisiert.");
    assert_eq!((carried.next, carried.rest), (None, None));
    let written = ["update copy in cal-b", "update third in cal-b"];
    assert_eq!(office.provider.asked(), written);
    let there = office.written();
    assert_eq!(
        (there.title.as_str(), there.reminders),
        ("Plenum", vec![ten])
    );
    let all = ["cal-a ev-1", "cal-b copy", "cal-b third"];
    assert_eq!(office.together_with("cal-a", "ev-1"), all);
}

#[tokio::test]
async fn nothing_is_asked_where_no_other_copy_would_change() {
    let standup = event("ev-1", "cal-a");
    let alone = Office::holding(std::slice::from_ref(&standup), Provider::default());
    let (_, saved) = alone.saved(&of(&standup, renamed), &[]).await;
    assert_eq!(saved.carry, None);

    let has_it = Event {
        title: "Plenum".into(),
        ..copy_of(standup.clone(), "copy")
    };
    let mut office = Office::grouped(&standup, &[has_it]);
    let change = office.saves_what_changes(of(&standup, renamed), Provider::default());
    if let Some(change) = change.await {
        let step = office.carry(&change, Answers::new(), false).await;
        assert_eq!(done(step), ChangeCarried::default());
    }

    // It only repeats from here on, which is no part of the others.
    let mut office = Office::grouped(&standup, &[copy_of(standup.clone(), "copy")]);
    let weekly = |edited: &mut EditedEvent| {
        edited.repeat.rrule = Some("FREQ=WEEKLY".into());
        // The editor gives it the clock it stood on already.
        (edited.tzid, edited.end_tzid) = (
            "Europe/Berlin".to_owned().into(),
            "Europe/Berlin".to_owned().into(),
        );
    };
    let change = office.saves_what_changes(of(&standup, weekly), Provider::default());
    if let Some(change) = change.await {
        let step = office.carry(&change, Answers::new(), false).await;
        assert_eq!(done(step), ChangeCarried::default());
    }
}

/// A copy that cannot be written is named before you decide, and left.
#[tokio::test]
async fn a_calendar_that_can_only_be_read_is_named_before() {
    let standup = event("ev-1", "cal-a");
    let beside = event("beside", "cal-a");
    let copy = copy_of(standup.clone(), "copy");
    let mut office = Office::holding(&[standup.clone(), beside.clone()], Provider::default());
    fill(&office.store.cache, "cal-b", std::slice::from_ref(&copy));
    office.group(&[standup.clone(), beside, copy]);
    office.list([
        calendar("cal-a"),
        Calendar {
            read_only: true,
            ..calendar("cal-b")
        },
    ]);
    let change = office.saves_what_changes(of(&standup, renamed), Provider::default());
    let change = change.await.unwrap();
    let (asked, carried) = office.carried(&change).await;
    assert!(
        asked.starts_with("Diese Verabredung steht auch in Cal cal-a."),
        "{asked}"
    );
    let left = "Die Kopie in Cal cal-b kann nicht geändert werden";
    assert!(asked.contains(left), "{asked}");
    // You were told, so it is not said again.
    assert_eq!(say("de", &carried.said), "Eine Kopie aktualisiert.");
    assert_eq!(office.provider.asked(), ["update beside in cal-a"]);
}

/// Exchange gives it another id with every save.
#[tokio::test]
async fn the_group_is_found_by_the_id_the_save_gave() {
    let standup = event("ev-1", "cal-a");
    let mut office = Office::grouped(&standup, &[copy_of(standup.clone(), "copy")]);
    office.answers(Provider {
        mints: true,
        ..has(standup.clone())
    });
    let change = office.saves_what_changes(of(&standup, renamed), Provider::default());
    let change = change.await.unwrap();
    assert_eq!(change.anchor.event_id, "ev-1+");
    office.carried(&change).await;
    assert_eq!(office.provider.asked(), ["update copy in cal-b"]);
}

/// With the reason, and nothing that stands already is written again.
#[tokio::test]
async fn a_copy_that_was_turned_down_can_be_tried_again() {
    let standup = event("ev-1", "cal-a");
    let mut office = Office::grouped(&standup, &[copy_of(standup.clone(), "copy")]);
    let change = office.saves_what_changes(of(&standup, renamed), refuses());
    let change = change.await.unwrap();
    let (_, carried) = office.carried(&change).await;
    let question = carried.next.as_ref().unwrap();
    let report = read(question);
    let why = "Die Kopie in Cal cal-b wurde nicht geändert: ";
    assert!(report.starts_with(why), "{report}");
    assert_eq!(
        say("de", &question.choices[0].label),
        "Rest erneut versuchen"
    );
    office.provider.asked();

    let left = office.goes_on(&carried, false).await;
    assert_eq!(left, ChangeCarried::default());
    assert!(office.provider.asked().is_empty());

    let again = office.goes_on(&carried, true).await;
    assert!(again.next.is_some() && again.rest.is_some());

    office.answers(Provider::default());
    let through = office.goes_on(&again, true).await;
    assert_eq!(say("de", &through.said), "Eine Kopie aktualisiert.");
    assert_eq!((through.next, through.rest), (None, None));
    assert_eq!(office.provider.asked(), ["update copy in cal-b"]);
}

/// It counts as done, and says that it waits.
#[tokio::test]
async fn a_copy_nobody_can_reach_waits() {
    let standup = event("ev-1", "cal-a");
    let mut office = Office::grouped(&standup, &[copy_of(standup.clone(), "copy")]);
    let offline = Provider {
        unreached: &["update"],
        ..Provider::default()
    };
    let change = office.saves_what_changes(of(&standup, renamed), offline);
    let change = change.await.unwrap();
    let (_, carried) = office.carried(&change).await;
    assert_eq!(carried.next, None);
    let said = say("de", &carried.said);
    let done = "Eine Kopie aktualisiert.";
    assert!(said.starts_with(done) && said.len() > done.len(), "{said}");
    assert_eq!(office.listed(OperationKind::EditEvent).len(), 1);
}

/// Only its provider knows, so that is asked after all the others are through (251).
#[tokio::test]
async fn a_loss_is_asked_about_after_the_others() {
    let series = mondays();
    let mut office = Office::grouped(&series, &[copy_of(series.clone(), "copy")]);
    let loses = || Provider {
        loses: true,
        ..Provider::default()
    };
    let change = office.saves_what_changes(of(&series, renamed), loses());
    let change = change.await.unwrap();
    let (_, carried) = office.carried(&change).await;
    let question = carried.next.as_ref().unwrap();
    assert_eq!(question.id, "loss");
    let asked = read(question);
    assert!(asked.contains("Cal cal-b: "), "{asked}");
    assert!(carried.said == Default::default());

    let kept = office.goes_on(&carried, false).await;
    let left = "Die Kopie in Cal cal-b wurde nicht geändert.";
    assert_eq!(say("de", &kept.said), left);
    assert_eq!(kept.next, None);
    assert!(office.provider.changed.lock().unwrap().is_empty());

    let through = office.goes_on(&carried, true).await;
    assert_eq!(say("de", &through.said), "Eine Kopie aktualisiert.");
    assert!(office.written().accepts_exception_loss);
}

/// Each is one of its own then, and those are one appointment.
#[tokio::test]
async fn one_occurrence_goes_to_the_one_that_stands_for_it() {
    let series = mondays();
    let copy = copy_of(series.clone(), "copy");
    let mut office = Office::grouped(&series, &[copy]);
    let one = of_date(17, EditScope::Occurrence, renamed);
    let change = office
        .saves_what_changes(one, Provider::default())
        .await
        .unwrap();
    let (asked, carried) = office.carried(&change).await;
    assert!(
        asked.contains("Betrifft nur dieses eine Vorkommen."),
        "{asked}"
    );
    assert_eq!(say("de", &carried.said), "Eine Kopie aktualisiert.");
    let written = [
        "create Plenum in cal-b, 0 rows",
        "skip copy in cal-b on 2026-08-17",
    ];
    assert_eq!(office.provider.asked(), written);
    let apart = ["cal-a made", "cal-b made"];
    assert_eq!(office.together_with("cal-a", "made"), apart);
    let series = ["cal-a ev-1", "cal-b copy"];
    assert_eq!(office.together_with("cal-a", "ev-1"), series);
}

/// Its calendar keeps changed occurrences in their series, but not this one where it is to
/// go: you are asked whether it leaves that there, and nothing else helps.
#[tokio::test]
async fn an_occurrence_of_a_copy_leaves_its_series_only_if_you_say_so() {
    let series = mondays();
    let mut office = Office::grouped(&series, &[copy_of(series.clone(), "copy")]);
    office.list(["cal-a", "cal-b"].map(|id| Calendar {
        stores_occurrence_exceptions: true,
        ..calendar(id)
    }));
    office.answers(Provider::default());
    let crosses = Provider {
        crosses: true,
        ..Provider::default()
    };
    let one = of_date(17, EditScope::Occurrence, later);
    let change = office.saves_what_changes(one, crosses).await.unwrap();
    let (_, carried) = office.carried(&change).await;
    let question = carried.next.as_ref().unwrap();
    assert_eq!(question.id, "leaves_series");
    assert_eq!(
        read(question),
        "Cal cal-b: Zu dieser Zeit käme der Termin einem anderen seiner Serie in die Quere, und \
         das lässt der Kalender nicht zu. Soll er dort die Serie verlassen und ein eigener \
         Termin werden?"
    );
    office.provider.asked();

    let kept = office.goes_on(&carried, false).await;
    let left = "Die Kopie in Cal cal-b wurde nicht geändert.";
    assert_eq!(say("de", &kept.said), left);
    assert_eq!(kept.next, None);
    assert!(office.provider.asked().is_empty());

    // Somebody else gave it another room since it was read, and it takes that along.
    let moved_room = Event {
        id: override_id("copy", august(17, 8)),
        start: august(17, 8),
        end: august(17, 9),
        location: Some("Raum 5".into()),
        ..copy_of(row_of(17), "copy")
    };
    office.answers(Provider {
        crosses: true,
        apart: vec![moved_room],
        ..has(copy_of(series, "copy"))
    });
    let through = office.goes_on(&carried, true).await;
    assert_eq!(say("de", &through.said), "Eine Kopie aktualisiert.");
    let written = [
        "create Standup in cal-b, 0 rows",
        "skip copy in cal-b on 2026-08-17",
    ];
    assert_eq!(office.provider.asked(), written);
    let made = office.provider.made.lock().unwrap().remove(0);
    assert_eq!(made.location.as_deref(), Some("Raum 5"));
    assert_eq!(made.start, august(17, 9));
}

/// It is a whole day on its own, in a series with a time of day: that says how its place is
/// read.
#[tokio::test]
async fn a_changed_date_has_the_place_its_series_gives_it() {
    let series = mondays();
    let row = Event {
        all_day: true,
        start: august(16, 22),
        end: august(17, 22),
        ..row_of(17)
    };
    let mut office = Office::grouped(&series, &[copy_of(series.clone(), "copy")]);
    fill(&office.store.cache, "cal-a", &[series, row.clone()]);
    let mut one = of(&row, renamed);
    let opened = one.opened.as_mut().unwrap();
    opened.occurrence = Some(august(17, 8));
    opened.scope = EditScope::Occurrence;
    office.answers(Provider::default());
    let change = office.saves_what_changes(one, Provider::default());
    let reach = change.await.unwrap().change.reach;
    let slot = august(17, 8);
    assert_eq!(
        reach,
        Reach::Occurrence {
            slot,
            by_day: false
        }
    );
}

/// The answer to the first try was lost, and it stands an hour later by now. It began on
/// another day than the changed one, so it was moved by that hour, not to its time.
#[tokio::test]
async fn a_copy_that_moved_unheard_is_not_moved_again() {
    let series = mondays();
    let mut copy = Event {
        start: august(10, 8),
        end: august(10, 9),
        ..copy_of(series.clone(), "copy")
    };
    // With one deleted, its move does not wait.
    copy.recurrence.as_mut().unwrap().exceptions = vec![august(24, 8)];
    let mut office = Office::grouped(&series, std::slice::from_ref(&copy));
    let lost = Provider {
        lost: &["update"],
        ..Provider::default()
    };
    let change = office.saves_what_changes(of(&series, later), lost);
    let change = change.await.unwrap();
    let (_, carried) = office.carried(&change).await;
    assert!(carried.next.is_some(), "{}", say("de", &carried.said));
    // The next try surely does not arrive, which says nothing of the first one.
    office.answers(Provider {
        unreached: &["update"],
        ..Provider::default()
    });
    let carried = office.goes_on(&carried, true).await;
    assert!(carried.next.is_some(), "{}", say("de", &carried.said));

    (copy.start, copy.end) = (august(10, 9), august(10, 10));
    copy.recurrence.as_mut().unwrap().exceptions = vec![august(24, 9)];
    office.answers(Provider::default());
    fill(&office.store.cache, "cal-b", &[copy]);
    let through = office.goes_on(&carried, true).await;
    assert_eq!(say("de", &through.said), "Eine Kopie aktualisiert.");
    assert_eq!((through.next, through.rest), (None, None));
    assert!(office.provider.asked().is_empty());
}

/// All of it moved to an earlier time, unheard. Where the changed one stood before, only the
/// next date is not over yet by now: it is no new part that starts there.
#[tokio::test]
async fn a_copy_that_moved_back_unheard_is_not_cut() {
    let series = mondays();
    let mut copy = copy_of(series.clone(), "copy");
    copy.recurrence.as_mut().unwrap().exceptions = vec![august(24, 8)];
    let mut office = Office::grouped(&series, std::slice::from_ref(&copy));
    let lost = Provider {
        lost: &["update"],
        ..Provider::default()
    };
    let earlier = |edited: &mut EditedEvent| {
        (edited.start, edited.end) = (august(3, 7), august(3, 8));
    };
    let from_first = of_date(3, EditScope::ThisAndFuture, earlier);
    let change = office.saves_what_changes(from_first, lost).await.unwrap();
    let (_, carried) = office.carried(&change).await;
    assert!(carried.next.is_some(), "{}", say("de", &carried.said));

    (copy.start, copy.end) = (august(3, 7), august(3, 8));
    copy.recurrence.as_mut().unwrap().exceptions = vec![august(24, 7)];
    fill(&office.store.cache, "cal-b", std::slice::from_ref(&copy));
    office.answers(has(copy));
    let through = office.goes_on(&carried, true).await;
    assert_eq!(say("de", &through.said), "Eine Kopie aktualisiert.");
    assert!(office.provider.asked().is_empty());
}

/// All of it moved unheard, and its start is what it was: a week back over a deleted date, or
/// onto another clock.
#[tokio::test]
async fn a_copy_that_moved_unheard_may_start_where_it_did() {
    let deleted = |event: Event, days: &[u32]| {
        let mut event = event;
        let days = days.iter().map(|day| august(*day, 8)).collect();
        event.recurrence.as_mut().unwrap().exceptions = days;
        event
    };
    let week_back = |edited: &mut EditedEvent| {
        (edited.start, edited.end) = (august(3, 8), august(3, 9));
    };
    let berlin = |event: Event| Event {
        tzid: Some("Europe/Berlin".into()),
        end_tzid: Some("Europe/Berlin".into()),
        ..event
    };
    let london = |event: Event| Event {
        tzid: Some("Europe/London".into()),
        end_tzid: Some("Europe/London".into()),
        ..event
    };
    let gone = deleted(mondays(), &[3]);
    let ended = deleted(berlin(mondays()), &[17]);
    let a_week_later = Event {
        start: august(10, 8),
        end: august(10, 9),
        ..ended.clone()
    };
    for (series, save, before, after) in [
        (
            gone.clone(),
            of_date(10, EditScope::ThisAndFuture, week_back),
            gone.clone(),
            deleted(gone, &[]),
        ),
        (
            berlin(mondays()),
            of(&berlin(mondays()), later),
            a_week_later.clone(),
            london(a_week_later),
        ),
    ] {
        let mut save = save;
        let opened = save.opened.as_mut().unwrap();
        opened.series = opened.series.is_some().then(|| series.clone());
        let mut office = Office::grouped(&series, &[copy_of(before, "copy")]);
        let lost = Provider {
            lost: &["update"],
            ..Provider::default()
        };
        let change = office.saves_what_changes(save, lost).await.unwrap();
        let (_, carried) = office.carried(&change).await;
        assert!(carried.next.is_some(), "{}", say("de", &carried.said));

        let after = copy_of(after, "copy");
        fill(&office.store.cache, "cal-b", std::slice::from_ref(&after));
        office.answers(has(after));
        let through = office.goes_on(&carried, true).await;
        assert_eq!(say("de", &through.said), "Eine Kopie aktualisiert.");
        assert!(office.provider.asked().is_empty());
    }
}

/// The answer was lost, and the change with it: the occurrence stands where it did.
#[tokio::test]
async fn an_occurrence_that_did_not_move_unheard_is_written_again() {
    let series = mondays();
    let copy = Event {
        // Invited by a file, a change of it does not wait.
        invites_by_file: true,
        ..copy_of(series.clone(), "copy")
    };
    let mut office = Office::grouped(&series, &[copy]);
    office.list(["cal-a", "cal-b"].map(|id| Calendar {
        stores_occurrence_exceptions: true,
        ..calendar(id)
    }));
    let lost = Provider {
        lost: &["update"],
        ..Provider::default()
    };
    let one = of_date(17, EditScope::Occurrence, later);
    let change = office.saves_what_changes(one, lost).await.unwrap();
    let (_, carried) = office.carried(&change).await;
    assert!(carried.next.is_some(), "{}", say("de", &carried.said));

    office.answers(Provider::default());
    let through = office.goes_on(&carried, true).await;
    assert_eq!(say("de", &through.said), "Eine Kopie aktualisiert.");
    let written = office.written();
    let moved = (august(17, 9), august(17, 10));
    assert_eq!((written.start, written.end), moved, "{}", written.id);
}

/// As the cut of the changed one itself does.
#[tokio::test]
async fn the_cut_of_a_copy_nobody_can_reach_waits() {
    let series = mondays();
    let mut office = Office::grouped(&series, &[copy_of(series.clone(), "copy")]);
    let offline = Provider {
        unreached: &["read", "create", "update"],
        ..Provider::default()
    };
    let rest = of_date(17, EditScope::ThisAndFuture, renamed);
    let change = office.saves_what_changes(rest, offline).await.unwrap();
    let (_, carried) = office.carried(&change).await;
    let said = say("de", &carried.said);
    let done = "Eine Kopie aktualisiert.";
    assert!(said.starts_with(done) && said.len() > done.len(), "{said}");
    assert_eq!(carried.next, None);
    // The new part says both.
    let waits = office.listed(OperationKind::CreateEvent);
    assert_eq!(
        waits.iter().map(|it| it.of_split).collect::<Vec<_>>(),
        [true]
    );
}

/// The old parts stay one appointment, and the new ones are another.
#[tokio::test]
async fn from_one_on_every_copy_is_cut() {
    let series = mondays();
    let copy = copy_of(series.clone(), "copy");
    let mut office = Office::grouped(&series, std::slice::from_ref(&copy));
    let rest = of_date(17, EditScope::ThisAndFuture, renamed);
    let change = office.saves_what_changes(rest, has(copy)).await.unwrap();
    let (asked, carried) = office.carried(&change).await;
    assert!(
        asked.contains("dieses und alle folgenden Vorkommen"),
        "{asked}"
    );
    assert_eq!(say("de", &carried.said), "Eine Kopie aktualisiert.");
    let written = ["create Plenum in cal-b, 0 rows", "update copy in cal-b"];
    assert_eq!(office.provider.asked(), written);
    let ended = office.written().recurrence.unwrap();
    assert!(ended.rrule.contains("UNTIL=2026081"), "{}", ended.rrule);
    let new = ["cal-a made", "cal-b made"];
    assert_eq!(office.together_with("cal-b", "made"), new);
    let old = ["cal-a ev-1", "cal-b copy"];
    assert_eq!(office.together_with("cal-b", "copy"), old);
}

/// Its provider knows of a changed date Aperio had not read: you are asked again.
#[tokio::test]
async fn a_date_that_would_go_is_told_before_the_cut() {
    let series = mondays();
    let copy = copy_of(series.clone(), "copy");
    let mut office = Office::grouped(&series, std::slice::from_ref(&copy));
    let rest = of_date(17, EditScope::ThisAndFuture, later);
    let apart = Event {
        id: override_id("copy", august(24, 8)),
        ..copy_of(row_of(24), "")
    };
    let there = Provider {
        apart: vec![apart],
        ..has(copy)
    };
    let change = office.saves_what_changes(rest, there).await.unwrap();
    let first = office.offers_to_carry(&change).await;
    let lost = "In Cal cal-b geht die Änderung an einem einzeln geänderten Termin verloren.";
    assert!(!read(&first).contains(lost));
    let second = match office.carry(&change, yes(&first), true).await {
        Step::Ask(question) => question,
        step => panic!("it asks nothing: {step:?}"),
    };
    assert!(read(&second).contains(lost), "{}", read(&second));
    assert!(office.provider.asked().is_empty());

    let carried = done(office.carry(&change, yes(&second), true).await);
    assert_eq!(say("de", &carried.said), "Eine Kopie aktualisiert.");
    assert_eq!(office.provider.asked().len(), 2);
}

/// Trying it once more could make a third: it is only told, with its day.
#[tokio::test]
async fn a_new_part_that_may_stand_twice_is_told_and_left() {
    let series = mondays();
    let copy = copy_of(series.clone(), "copy");
    // Invited by file, it cannot wait until that is known.
    let copy = Event {
        invites_by_file: true,
        ..copy
    };
    let mut office = Office::grouped(&series, std::slice::from_ref(&copy));
    let rest = of_date(17, EditScope::ThisAndFuture, renamed);
    let nobody_knows = Provider {
        lost: &["create"],
        ..has(copy)
    };
    let change = office.saves_what_changes(rest, nobody_knows).await.unwrap();
    let (_, carried) = office.carried(&change).await;
    let report = carried.next.as_ref().unwrap();
    assert!(report.choices.is_empty() && carried.rest.is_none());
    let said = read(report);
    let twice = "In Cal cal-b steht die Serie ab 17. August 2026 möglicherweise doppelt";
    assert!(said.contains(twice), "{said}");
}

/// What was made is written already: only the tie is tried again.
#[tokio::test]
async fn new_parts_that_could_not_be_tied_are_tied_later() {
    let series = mondays();
    let copy = copy_of(series.clone(), "copy");
    let mut office = Office::grouped(&series, std::slice::from_ref(&copy));
    let rest = of_date(17, EditScope::ThisAndFuture, renamed);
    let change = office.saves_what_changes(rest, has(copy)).await.unwrap();
    // Each of them is already one with something else.
    let other = |id: &str, calendar: &str| [event("made", calendar), event(id, calendar)];
    office.group(&other("x", "cal-a"));
    office.group(&other("y", "cal-b"));
    let (_, carried) = office.carried(&change).await;
    let report = read(carried.next.as_ref().unwrap());
    let apart = "konnten nicht wieder als eine Verabredung verknüpft werden";
    assert!(report.contains(apart), "{report}");
    office.provider.asked();

    let shared = office.store.db.shared();
    let groups = EventGroupsRepo::new(&shared);
    let (held, _) = groups.holding("cal-b", "made").unwrap().unwrap();
    groups.dissolve(&held.id).unwrap();
    let tied = office.goes_on(&carried, true).await;
    assert_eq!(
        say("de", &tied.said),
        "„Plenum“ ist jetzt eine Verabredung."
    );
    assert_eq!((tied.next, tied.rest), (None, None));
    assert!(office.provider.asked().is_empty());
    let together = ["cal-a made", "cal-a x", "cal-b made"];
    assert_eq!(office.together_with("cal-b", "made"), together);
}

/// The guests of a copy hear of it as you say, whatever becomes of the copy; where their
/// provider tells them by itself, that was said before.
#[tokio::test]
async fn the_guests_of_a_copy_hear_of_it_as_you_say() {
    let choices = [
        "Mitziehen & Teilnehmer benachrichtigen",
        "Ohne Benachrichtigung mitziehen",
    ];
    let series = mondays();
    let copy = with_guests(copy_of(series.clone(), "copy"));
    let whole = || of(&series, renamed);
    let one = || of_date(17, EditScope::Occurrence, renamed);
    let rest = || of_date(17, EditScope::ThisAndFuture, renamed);
    for (save, makes) in [(whole(), false), (one(), true), (rest(), true)] {
        // (the calendar tells by itself, the choice, whether they hear of it)
        for (always, which, tells) in [(false, 0, true), (false, 1, false), (true, 0, true)] {
            let mut office = Office::grouped(&series, std::slice::from_ref(&copy));
            let change = office.saves_what_changes(save.clone(), has(copy.clone()));
            let change = change.await.unwrap();
            let office = match always {
                true => {
                    office.list([calendar("cal-a"), tells_by_itself("cal-b")]);
                    office
                }
                false => office.telling(),
            };
            let question = office.offers_to_carry(&change).await;
            let labels = question.choices.iter().map(|it| say("de", &it.label));
            match always {
                true => assert_eq!(labels.collect::<Vec<_>>(), ["Mitziehen"]),
                false => assert_eq!(labels.collect::<Vec<_>>(), choices),
            }
            let answers = Answers::from([(question.id, question.choices[which].id.clone())]);
            let carried = done(office.carry(&change, answers, true).await);
            assert_eq!(carried.next, None);
            let told = match makes {
                true => office.provider.made.lock().unwrap()[0].send_invitations,
                false => office.changed().send_invitations,
            };
            assert_eq!(told, tells, "{always} {makes}");
        }
    }
}

/// What failed is tried again as you said the first time.
#[tokio::test]
async fn trying_again_keeps_what_was_said_of_the_guests() {
    let standup = event("ev-1", "cal-a");
    let copy = with_guests(copy_of(standup.clone(), "copy"));
    let mut office = Office::grouped(&standup, &[copy]);
    let change = office.saves_what_changes(of(&standup, renamed), refuses());
    let change = change.await.unwrap();
    let mut office = office.telling();
    let question = office.offers_to_carry(&change).await;
    let answers = Answers::from([(question.id, question.choices[0].id.clone())]);
    let carried = done(office.carry(&change, answers, true).await);
    office.answers(Provider::default());
    let office = office.telling();
    office.goes_on(&carried, true).await;
    assert!(office.changed().send_invitations);
}
