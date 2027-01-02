//! Moving, copying and duplicating an event as you do it ([`crate::event_anew`]): what is
//! asked before, what is written then, and what is said after.

use cal_core::message::spoken::say;
use cal_core::outcome::Stands;
use cal_core::question::{Said, Step};
use cal_core::written_anew::Way;

use super::removal::{august, done, mondays, row_of, tells_by_itself, with_guests, yes};
use super::*;
use crate::event_anew::{EventBrought, EventMoves, EventToBring};

/// "ev-1" of "cal-a", into "cal-b".
fn bring(way: Way) -> EventToBring {
    EventToBring {
        event_id: "ev-1".into(),
        calendar_id: "cal-a".into(),
        title: "Standup".into(),
        occurrence: None,
        only_this: false,
        way,
        into: Some("cal-b".into()),
        language: "de".into(),
    }
}

/// How far a call comes: the first look, and going ahead once `answers` are given.
const LOOK: bool = false;
const GO: bool = true;

impl Office {
    async fn bring(&self, bring: &EventToBring, agrees: bool, go: bool) -> Step<EventBrought> {
        let EventMeetings { reads, writes } = self.meetings();
        let moves = EventMoves { reads, writes };
        let mut said = Said::default();
        if agrees {
            let Step::Ask(question) = moves.bring(bring, &said).await else {
                panic!("it asks nothing")
            };
            said.answers = yes(&question);
        }
        said.go = go;
        moves.bring(bring, &said).await
    }

    /// It is through without a question. What was said, and whether something stands.
    async fn brought(&self, bring: &EventToBring) -> (String, Stands) {
        let EventBrought { outcome, .. } = done(self.bring(bring, false, LOOK).await);
        (say("de", &outcome.said), outcome.stands)
    }
}

#[tokio::test]
async fn an_event_goes_where_you_send_it() {
    let rows = [event("ev-1", "cal-a")];
    let created = "create Standup in cal-b, 0 rows";
    for (way, asked, said) in [
        (
            Way::Move,
            vec![created, "delete ev-1 in cal-a"],
            "verschoben",
        ),
        (Way::Copy, vec![created], "kopiert"),
        // A duplicate stays, whatever it is sent to.
        (
            Way::Duplicate,
            vec!["create Standup in cal-a, 0 rows"],
            "dupliziert",
        ),
    ] {
        let office = Office::holding(&rows, Provider::default());
        let (words, stands) = office.brought(&bring(way)).await;
        assert_eq!(words, format!("„Standup\" wurde {said}."));
        assert_eq!(stands, Stands::Whole);
        assert_eq!(office.provider.asked(), asked);
    }
}

#[tokio::test]
async fn an_event_that_is_there_already_goes_nowhere() {
    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
    let stays = EventToBring {
        into: Some("cal-a".into()),
        ..bring(Way::Move)
    };
    assert_eq!(office.brought(&stays).await, (String::new(), Stands::Whole));
    assert!(office.provider.asked().is_empty());
}

#[tokio::test]
async fn what_it_loses_is_asked_before_anything_is_written() {
    let cancelled = Event {
        cancelled: true,
        ..event("ev-1", "cal-a")
    };
    let office = Office::holding(&[cancelled], Provider::default());
    let copy = bring(Way::Copy);
    // Who goes ahead without an answer is asked all the same.
    for go in [LOOK, GO] {
        let Step::Ask(question) = office.bring(&copy, false, go).await else {
            panic!("it asks nothing")
        };
        assert_eq!(question.id, "anew");
        assert!(say("de", &question.text).contains("abgesagt"));
        assert!(question.then.is_some());
    }
    assert!(matches!(
        office.bring(&copy, true, LOOK).await,
        Step::Ready(_)
    ));
    assert!(office.provider.asked().is_empty());
    done(office.bring(&copy, true, GO).await);
    assert_eq!(office.provider.asked(), ["create Standup in cal-b, 0 rows"]);
}

/// The guests it has are not invited in a calendar whose server would do that at once: you
/// hear of that before.
#[tokio::test]
async fn a_copy_that_loses_its_guests_is_asked_about() {
    let meeting = with_guests(event("ev-1", "cal-a"));
    let office = Office::holding(&[meeting], Provider::default());
    office.list([calendar("cal-a"), tells_by_itself("cal-b")]);
    for way in [Way::Copy, Way::Move] {
        let Step::Ask(question) = office.bring(&bring(way), false, GO).await else {
            panic!("it asks nothing")
        };
        let text = say("de", &question.text);
        assert!(
            text.contains("iCloud würde sie sonst gleich einladen."),
            "{text}"
        );
    }
    assert!(office.provider.asked().is_empty());
    // In its own calendar nobody is mailed by itself.
    assert_eq!(
        office.brought(&bring(Way::Duplicate)).await.1,
        Stands::Whole
    );
}

#[tokio::test]
async fn a_calendar_that_cannot_be_written_turns_it_away() {
    let read_only = |id: &str| Calendar {
        read_only: true,
        ..calendar(id)
    };
    for (listed, way, why) in [
        (
            [read_only("cal-a"), calendar("cal-b")],
            Way::Move,
            "nichts verschoben",
        ),
        (
            [read_only("cal-a"), calendar("cal-b")],
            Way::Duplicate,
            "nichts dupliziert",
        ),
        (
            [calendar("cal-a"), read_only("cal-b")],
            Way::Move,
            "nicht verschoben: Aperio kann „Cal cal-b“ nicht bearbeiten",
        ),
        (
            [calendar("cal-a"), read_only("cal-b")],
            Way::Copy,
            "nicht kopiert: Aperio kann „Cal cal-b“ nicht bearbeiten",
        ),
    ] {
        let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
        office.list(listed);
        let Step::Refused { why: said } = office.bring(&bring(way), false, LOOK).await else {
            panic!("it is taken: {why}")
        };
        assert!(say("de", &said).contains(why), "{said:?}");
        assert!(office.provider.asked().is_empty());
    }
    // A copy out of it is all that is left.
    let office = Office::holding(&[event("ev-1", "cal-a")], Provider::default());
    office.list([read_only("cal-a"), calendar("cal-b")]);
    assert_eq!(office.brought(&bring(Way::Copy)).await.1, Stands::Whole);
}

#[tokio::test]
async fn a_calendar_that_does_not_store_its_zone_turns_it_away() {
    let abroad = Event {
        tzid: Some("America/New_York".into()),
        end_tzid: Some("America/New_York".into()),
        ..event("ev-1", "cal-a")
    };
    let office = Office::holding(&[abroad], Provider::default());
    let zones = cal_core::CalendarZones::Only(vec!["Europe/Berlin".into()]);
    let berlin = Calendar {
        time_zones: zones,
        ..calendar("cal-b")
    };
    office.list([calendar("cal-a"), berlin]);
    let Step::Refused { why } = office.bring(&bring(Way::Move), false, LOOK).await else {
        panic!("it is taken")
    };
    assert!(say("de", &why).contains("New York"));
    assert!(office.provider.asked().is_empty());
}

/// The date that was picked says which series; all of it goes, as its provider has it now.
#[tokio::test]
async fn a_series_goes_as_a_whole() {
    let provider = Provider {
        stands: Some(Event {
            title: "Standup, neu".into(),
            ..mondays()
        }),
        ..Provider::default()
    };
    let office = Office::holding(&[mondays()], provider);
    let picked = EventToBring {
        occurrence: Some(august(17, 8)),
        ..bring(Way::Move)
    };
    let (words, _) = office.brought(&picked).await;
    assert_eq!(words, "Die ganze Serie „Standup, neu“ wurde verschoben.");
    let asked = office.provider.asked();
    assert_eq!(
        asked,
        [
            "create Standup, neu in cal-b, 0 rows",
            "delete ev-1 in cal-a"
        ]
    );
}

/// The calendar takes them with the new series (`takes_changed_occurrences`).
#[tokio::test]
async fn its_changed_occurrences_go_along() {
    let office = Office::holding(&[mondays(), row_of(10)], Provider::default());
    let (words, _) = office.brought(&bring(Way::Copy)).await;
    assert!(words.starts_with("Die ganze Serie"));
    assert_eq!(office.provider.asked(), ["create Standup in cal-b, 1 rows"]);
}

#[tokio::test]
async fn one_date_goes_as_an_event_of_its_own() {
    for (way, left) in [
        (Way::Move, Some("skip ev-1 in cal-a on 2026-08-17")),
        (Way::Copy, None),
    ] {
        let office = Office::holding(&[mondays()], Provider::default());
        let one = EventToBring {
            occurrence: Some(august(17, 8)),
            only_this: true,
            ..bring(way)
        };
        let (words, _) = office.brought(&one).await;
        assert!(words.starts_with("„Standup"), "{words}");
        let made = office.provider.made.lock().unwrap().remove(0);
        assert_eq!((made.start, made.recurrence), (august(17, 8), None));
        let created = ["create Standup in cal-b, 0 rows"];
        let asked: Vec<_> = created.into_iter().chain(left).collect();
        assert_eq!(office.provider.asked(), asked);
    }
}

#[tokio::test]
async fn what_went_wrong_is_said_with_what_stands() {
    let one = [event("ev-1", "cal-a")];
    let refused = |refused| Provider {
        refused,
        ..Provider::default()
    };
    let office = Office::holding(&one, refused(&["create"]));
    let (words, stands) = office.brought(&bring(Way::Duplicate)).await;
    assert!(words.contains("Standup"), "{words}");
    assert_eq!(stands, Stands::Nothing);

    // The original stays, so moving it again would make a second one.
    let busy = Provider {
        busy: &["delete"],
        ..Provider::default()
    };
    let office = Office::holding(&one, busy);
    let (words, stands) = office.brought(&bring(Way::Move)).await;
    assert!(words.contains("Original in „Cal cal-a“"), "{words}");
    assert_eq!(stands, Stands::Partly);
}

#[tokio::test]
async fn a_copy_waits_for_its_provider() {
    let offline = Provider {
        unreached: &["create"],
        ..Provider::default()
    };
    let office = Office::holding(&[event("ev-1", "cal-a")], offline);
    let (words, stands) = office.brought(&bring(Way::Copy)).await;
    let said = "„Standup\" wurde kopiert. Auf diesem Gerät gespeichert. Aperio schickt es an \
                Work, sobald Work antwortet.";
    assert_eq!((words.as_str(), stands), (said, Stands::Whole));
}
