//! An event let go on another day, or on a time of it ([`crate::event_drop`]): what is asked
//! before, what is written then, and what is said after. This device is in Berlin.

use cal_core::event_drop::DropPlace;
use cal_core::message::spoken::say;
use cal_core::outcome::Stands;
use cal_core::question::{Answers, Question, Said, Step};

use super::removal::{august, by_file, done, mondays, row_of, tells_by_itself, with_guests};
use super::*;
use crate::event_anew::{EventBrought, EventMoves};
use crate::event_drop::EventToDrop;

/// "ev-1" of "cal-a" on that day of August, or its occurrence of the day `picked`.
fn onto(day: u32, picked: Option<u32>) -> EventToDrop {
    EventToDrop {
        event_id: "ev-1".into(),
        calendar_id: "cal-a".into(),
        title: "Standup".into(),
        occurrence: picked.map(|day| august(day, 8)),
        to: DropPlace {
            day: august(day, 0).date_naive(),
            minute: None,
        },
        device: Some("Europe/Berlin".into()),
        language: "de".into(),
    }
}

impl Office {
    async fn drop(&self, drop: &EventToDrop, answers: &[(&str, &str)]) -> Step<EventBrought> {
        let EventMeetings { reads, writes } = self.meetings();
        let answers = answers
            .iter()
            .map(|(id, one)| ((*id).into(), (*one).into()));
        let said = Said {
            answers: Answers::from_iter(answers),
            // Its questions say themselves that they are the last.
            go: true,
        };
        EventMoves { reads, writes }.drop(drop, &said).await
    }

    /// What is said once it went there, and whether all of it stands.
    async fn dropped(&self, drop: &EventToDrop, answers: &[(&str, &str)]) -> (String, Stands) {
        let EventBrought { outcome, .. } = done(self.drop(drop, answers).await);
        (say("de", &outcome.said), outcome.stands)
    }

    /// The question before it. Nothing is written yet.
    async fn asks_before(&self, drop: &EventToDrop, answers: &[(&str, &str)]) -> Question {
        match self.drop(drop, answers).await {
            Step::Ask(question) => question,
            step => panic!("it asks nothing: {step:?}"),
        }
    }

    pub(super) fn changed(&self) -> Event {
        self.provider.changed.lock().unwrap().remove(0)
    }
}

const ONE: &[(&str, &str)] = &[("along", "occurrence")];
const ALL: &[(&str, &str)] = &[("along", "series")];

#[tokio::test]
async fn an_event_goes_to_the_day_it_was_let_go_on() {
    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
    let (words, stands) = office.dropped(&onto(5, None), &[]).await;
    assert_eq!(words, "„Standup“ auf 5. August 2026 verschoben.");
    assert_eq!(stands, Stands::Whole);
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"]);
    let there = office.changed();
    assert_eq!((there.start, there.end), (august(5, 8), august(5, 9)));

    // In the grid, on a time.
    let mut to_noon = onto(6, None);
    to_noon.to.minute = Some(12 * 60);
    let (words, _) = office.dropped(&to_noon, &[]).await;
    assert_eq!(words, "„Standup“ auf 6. August 2026 um 12:00 verschoben.");
    assert_eq!(office.changed().start, august(6, 10));
}

#[tokio::test]
async fn where_it_is_already_nothing_is_written_or_said() {
    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
    let said = office.dropped(&onto(3, None), &[]).await;
    assert_eq!(said, (String::new(), Stands::Whole));
    assert!(office.provider.asked().is_empty());
}

/// A changed occurrence, let go at the time its series has.
#[tokio::test]
async fn a_series_that_would_not_move_is_not_written() {
    let mut row = row_of(17);
    (row.start, row.end) = (august(17, 12), august(17, 13));
    let office = Office::holding(&[mondays(), row], Provider::default());
    let mut back = onto(17, Some(17));
    back.to.minute = Some(10 * 60);
    let said = office.dropped(&back, ALL).await;
    assert_eq!(said, (String::new(), Stands::Whole));
    assert!(office.provider.asked().is_empty());
}

#[tokio::test]
async fn a_series_asks_how_much_of_it_goes_along() {
    let office = || Office::holding(&[mondays()], Provider::default());
    let asked = office();
    let question = asked.asks_before(&onto(18, Some(17)), &[]).await;
    assert_eq!(question.choices.len(), 2);
    assert!(question.then.is_some());
    assert!(asked.provider.asked().is_empty());

    // Its series cannot hold it changed: it becomes an event of its own.
    let office_of_one = office();
    let (words, _) = office_of_one.dropped(&onto(18, Some(17)), ONE).await;
    assert_eq!(words, "„Standup“ auf 18. August 2026 verschoben.");
    let asked = office_of_one.provider.asked();
    assert_eq!(
        asked,
        [
            "create Standup in cal-a, 0 rows",
            "skip ev-1 in cal-a on 2026-08-17"
        ]
    );

    let office = office();
    let (words, _) = office.dropped(&onto(18, Some(17)), ALL).await;
    assert_eq!(words, "„Standup“ auf 18. August 2026 verschoben.");
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"]);
    let there = office.changed();
    assert_eq!(there.start, august(4, 8));
    assert_eq!(there.recurrence.unwrap().rrule, "FREQ=WEEKLY;BYDAY=TU");
    assert!(there.moved_occurrences.is_empty());

    let office = Office::holding(&[mondays(), row_of(24)], Provider::default());
    office.dropped(&onto(18, Some(17)), ALL).await;
    let along = cal_core::MovedOccurrence {
        from: august(24, 8),
        to: august(25, 8),
    };
    assert_eq!(office.changed().moved_occurrences, [along]);
}

/// By the calendar's word, or because it stands there changed already (79b).
#[tokio::test]
async fn an_occurrence_stays_in_its_series_where_that_holds_it() {
    let holds = Office::holding(&[mondays()], Provider::default());
    holds.list(["cal-a", "cal-b"].map(|id| Calendar {
        stores_occurrence_exceptions: true,
        ..calendar(id)
    }));
    let changed = Office::holding(&[mondays(), row_of(17)], Provider::default());
    for office in [holds, changed] {
        office.dropped(&onto(19, Some(17)), ONE).await;
        let id = override_id("ev-1", august(17, 8));
        assert_eq!(office.provider.asked(), [format!("update {id} in cal-a")]);
        let there = office.changed();
        assert_eq!(there.start.date_naive(), august(19, 0).date_naive());
        assert_eq!(there.recurrence, None);
    }
}

/// Exchange keeps no occurrence on or past its neighbour: you say whether it leaves its
/// series for that, whether you picked up the occurrence or its own row.
#[tokio::test]
async fn an_occurrence_that_passes_its_neighbour_asks_whether_it_leaves() {
    let id = override_id("ev-1", august(17, 8));
    let by_row = EventToDrop {
        event_id: id.clone(),
        ..onto(25, None)
    };
    for (drop, along) in [(onto(25, Some(17)), ONE), (by_row, &[])] {
        let crosses = Provider {
            crosses: true,
            ..Provider::default()
        };
        let rows = [mondays(), with_guests(row_of(17))];
        let office = Office::holding(&rows, crosses).telling();
        let tells = [along, &[("guests", "tell")]].concat();
        let question = office.asks_before(&drop, &tells).await;
        assert_eq!(question.id, "leaves_series");
        assert!(question.then.is_some());
        let text = say("de", &question.text);
        assert!(
            text.contains("eine Absage und eine neue Einladung"),
            "{text}"
        );
        assert_eq!(office.provider.asked(), [format!("update {id} in cal-a")]);

        let yes = [&*tells, &[("leaves_series", "yes")]].concat();
        let (words, stands) = office.dropped(&drop, &yes).await;
        assert_eq!(words, "„Standup“ auf 25. August 2026 verschoben.");
        assert_eq!(stands, Stands::Whole);
        let gone = format!("delete {id} in cal-a, telling");
        let asked = office.provider.asked();
        assert_eq!(asked, ["create Standup in cal-a, 0 rows", &*gone]);
    }
}

/// What you left alone goes along as it stands there: the row on this device may not know.
#[tokio::test]
async fn an_occurrence_leaves_its_series_as_it_stands_there() {
    let stands = |apart: Event| Provider {
        stands: Some(mondays()),
        apart: vec![apart],
        ..Provider::default()
    };
    let yes = [ONE, &[("leaves_series", "yes")]].concat();
    let in_the_hall = Event {
        location: Some("Aula".into()),
        ..row_of(17)
    };
    let office = Office::holding(&[mondays(), row_of(17)], stands(in_the_hall));
    office.dropped(&onto(25, Some(17)), &yes).await;
    let made = office.made();
    assert_eq!(made.location.as_deref(), Some("Aula"));
    assert_eq!((made.start, made.recurrence), (august(25, 10), None));

    // Somebody moved it meanwhile.
    let later = Event {
        start: august(18, 8),
        end: august(18, 9),
        ..row_of(17)
    };
    let office = Office::holding(&[mondays(), row_of(17)], stands(later));
    let step = office.drop(&onto(25, Some(17)), &yes).await;
    assert!(matches!(step, Step::Refused { .. }), "{step:?}");
    assert!(office.provider.asked().is_empty());
}

#[tokio::test]
async fn a_rule_that_cannot_move_leaves_the_occurrence_alone() {
    let mut second = mondays();
    second.recurrence.as_mut().unwrap().rrule = "FREQ=MONTHLY;BYDAY=1MO".into();
    let office = Office::holding(&[second], Provider::default());
    // Also where somebody still says "all of it".
    for answers in [&[], ALL] {
        let question = office.asks_before(&onto(4, Some(3)), answers).await;
        assert_eq!(question.choices.len(), 1);
        assert!(say("de", &question.text).contains("gezählten Wochentag"));
    }
    // The series by its own row has none to move instead.
    let Step::Refused { why } = office.drop(&onto(4, None), &[]).await else {
        panic!("it goes")
    };
    assert!(say("de", &why).ends_with("Es wurde nichts verschoben."));
    assert!(office.provider.asked().is_empty());
}

#[tokio::test]
async fn what_you_cannot_change_stays() {
    let read_only = Calendar {
        read_only: true,
        ..calendar("cal-a")
    };
    let answers_only = Calendar {
        invitations_reply_only: true,
        ..calendar("cal-a")
    };
    let theirs = Event {
        organized_elsewhere: true,
        ..mondays()
    };
    for (source, event, why) in [
        (read_only, mondays(), "nicht bearbeiten kann"),
        (answers_only, theirs, "organisiert jemand anderes"),
    ] {
        let office = Office::holding(&[event], Provider::default());
        office.list([source, calendar("cal-b")]);
        // It is not asked how much of it goes first.
        let Step::Refused { why: said } = office.drop(&onto(18, Some(17)), &[]).await else {
            panic!("it goes: {why}")
        };
        assert!(say("de", &said).contains(why), "{said:?}");
        assert!(office.provider.asked().is_empty());
    }
}

/// Its provider alone knows, from its own copy (250).
#[tokio::test]
async fn a_series_that_would_lose_occurrences_asks_once_more() {
    let loses = Provider {
        loses: true,
        ..Provider::default()
    };
    let office = Office::holding(&[mondays()], loses);
    let question = office.asks_before(&onto(18, Some(17)), ALL).await;
    assert_eq!(question.id, "loss");
    assert!(say("de", &question.text).ends_with("Trotzdem speichern?"));
    let yes = [ALL[0], ("loss", "yes")];
    let (_, stands) = office.dropped(&onto(18, Some(17)), &yes).await;
    assert_eq!(stands, Stands::Whole);
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"; 2]);
}

/// The guests of what goes are the last question, and what is written says whether they
/// hear of it.
#[tokio::test]
async fn whoever_invited_guests_is_asked_whether_they_hear_of_it() {
    let moved = "„Standup“ auf 5. August 2026 verschoben.";
    for (choice, tells) in [("tell", true), ("leave", false)] {
        let rows = [with_guests(event("ev-1", "cal-a"))];
        let office = Office::holding(&rows, Provider::default()).telling();
        let question = office.asks_before(&onto(5, None), &[]).await;
        assert_eq!(question.id, "guests");
        assert!(office.provider.asked().is_empty());
        let said = office.dropped(&onto(5, None), &[("guests", choice)]).await;
        assert_eq!(said, (moved.into(), Stands::Whole));
        assert_eq!(office.changed().send_invitations, tells);
    }

    // Nobody is asked who has none, or where it lies already.
    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default()).telling();
    office.dropped(&onto(5, None), &[]).await;
    let rows = [with_guests(event("ev-1", "cal-a"))];
    let office = Office::holding(&rows, Provider::default()).telling();
    let said = office.dropped(&onto(3, None), &[]).await;
    assert_eq!(said, (String::new(), Stands::Whole));
}

/// Also of a series, after how much of it goes.
#[tokio::test]
async fn a_series_with_guests_asks_of_them_last() {
    for (along, tells) in [(ONE, true), (ONE, false), (ALL, true), (ALL, false)] {
        let office = Office::holding(&[with_guests(mondays())], Provider::default()).telling();
        let to_tuesday = onto(18, Some(17));
        let first = office.asks_before(&to_tuesday, &[]).await;
        assert_eq!((first.id.as_str(), first.then), ("along", None));
        let second = office.asks_before(&to_tuesday, along).await;
        assert_eq!(second.id, "guests");
        assert!(second.then.is_some());
        let guests = ("guests", if tells { "tell" } else { "leave" });
        let (_, stands) = office.dropped(&to_tuesday, &[along[0], guests]).await;
        assert_eq!(stands, Stands::Whole);
        let told = match along == ONE {
            true => office.provider.made.lock().unwrap()[0].send_invitations,
            false => office.changed().send_invitations,
        };
        assert_eq!(told, tells, "{along:?}");
        // Whoever is invited to the new time hears that the old one is off.
        let asked = office.provider.asked();
        let is_off = asked
            .iter()
            .any(|it| it.ends_with("on 2026-08-17, telling"));
        assert_eq!(is_off, tells && along == ONE, "{asked:?}");
    }
}

/// What the provider asks once more keeps what was said of the guests.
#[tokio::test]
async fn the_last_question_keeps_what_was_said_of_the_guests() {
    let loses = Provider {
        loses: true,
        ..Provider::default()
    };
    let office = Office::holding(&[with_guests(mondays())], loses).telling();
    let mut answers = vec![ALL[0], ("guests", "tell")];
    let question = office.asks_before(&onto(18, Some(17)), &answers).await;
    assert_eq!(question.id, "loss");
    answers.push(("loss", "yes"));
    office.dropped(&onto(18, Some(17)), &answers).await;
    assert!(office.changed().send_invitations);
}

/// A provider that mails by itself: no mail can be taken back, so you are asked before. One
/// that is kept out of it mails nobody, and that is said.
#[tokio::test]
async fn a_provider_that_always_tells_asks_before_it_goes() {
    let office = |event: Event| {
        let office = Office::holding(&[event], Provider::default());
        office.list(["cal-a", "cal-b"].map(tells_by_itself));
        office
    };
    let meeting = with_guests(event("ev-1", "cal-a"));
    let tells = office(meeting.clone());
    let question = tells.asks_before(&onto(5, None), &[]).await;
    assert_eq!(question.id, "sure");
    assert!(say("de", &question.text).contains("iCloud"));
    tells.dropped(&onto(5, None), &[("sure", "yes")]).await;
    assert!(tells.changed().send_invitations);

    let silenced = Event {
        scheduling_silenced: true,
        ..meeting
    };
    let (words, _) = office(silenced).dropped(&onto(5, None), &[]).await;
    let moved = "„Standup“ auf 5. August 2026 verschoben. ";
    assert!(
        words.starts_with(moved) && words.len() > moved.len(),
        "{words}"
    );
}

/// Guests invited by file: nothing to ask, the new time is offered to be sent.
#[tokio::test]
async fn the_new_time_is_offered_to_guests_invited_by_file() {
    for (row, drop, answers) in [
        (event("ev-1", "cal-a"), onto(5, None), &[][..]),
        (mondays(), onto(18, Some(17)), ALL),
        (mondays(), onto(18, Some(17)), ONE),
    ] {
        let office = Office::holding(&[by_file(row)], Provider::default());
        let brought = done(office.drop(&drop, answers).await);
        assert!(!brought.to_send.is_empty(), "{answers:?}");
    }
    // Nobody is there to be told.
    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
    assert_eq!(done(office.drop(&onto(5, None), &[]).await).to_send, []);
}

#[tokio::test]
async fn what_came_of_it_beside_is_said_after_the_move() {
    let back = Provider {
        leaves_back: vec![august(25, 8)],
        ..Provider::default()
    };
    let office = Office::holding(&[mondays()], back);
    let (words, stands) = office.dropped(&onto(18, Some(17)), ALL).await;
    let back = "„Standup“ auf 18. August 2026 verschoben. Ein gelöschtes";
    assert!(words.starts_with(back), "{words}");
    assert_eq!(stands, Stands::Whole);

    // Its place in the series is still taken: once more would make a second one.
    let busy = Provider {
        busy: &["skip"],
        ..Provider::default()
    };
    let office = Office::holding(&[mondays()], busy);
    let (words, stands) = office.dropped(&onto(18, Some(17)), ONE).await;
    assert!(words.starts_with("„Standup“ auf 18. August 2026 verschoben. "));
    assert!(words.contains("als eigener Termin gespeichert"), "{words}");
    assert_eq!(stands, Stands::Partly);
}

#[tokio::test]
async fn a_drop_that_fails_says_why() {
    let refused = Provider {
        refused: &["update"],
        ..Provider::default()
    };
    let office = Office::holding(&[event("ev-1", "cal-a")], refused);
    let (words, stands) = office.dropped(&onto(5, None), &[]).await;
    assert!(words.contains("read only"), "{words}");
    assert_eq!(stands, Stands::Nothing);
    // Without a connection it waits.
    let unreached = Provider {
        unreached: &["update"],
        ..Provider::default()
    };
    let versioned = Event {
        etag: Some("1".into()),
        ..event("ev-1", "cal-a")
    };
    let office = Office::holding(&[versioned], unreached);
    let (words, stands) = office.dropped(&onto(5, None), &[]).await;
    let waits = "„Standup“ auf 5. August 2026 verschoben. Auf diesem Gerät gespeichert. ";
    assert!(words.starts_with(waits), "{words}");
    assert_eq!(stands, Stands::Whole);
}
