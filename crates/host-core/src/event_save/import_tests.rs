//! Events of a file on their way into a calendar ([`crate::event_import`]): what the calendar
//! is asked, the question before, the writes, and what is said after.

use cal_core::file_import::ImportedEvent;
use cal_core::import_into::{FileIntoCalendar, FromFile};
use cal_core::message::spoken::say;
use cal_core::outcome::Stands;
use cal_core::question::{Said, Step};
use cal_core::save_question::{Held, ImportedAs};
use cal_core::CalendarZones;

use super::removal::{august, done};
use super::*;
use crate::event_anew::EventMoves;
use crate::event_import::{CameIn, EventsImported, EventsToImport};

fn from_file(title: &str) -> ImportedEvent {
    let event = serde_json::json!({
        "uid": title, "title": title, "start": august(5, 18), "end": august(5, 20),
        "all_day": false,
    });
    serde_json::from_value(event).unwrap()
}

/// The one of that title, as it lies in "cal-b".
fn there(title: &str) -> Event {
    Event {
        ical_uid: Some(title.into()),
        start: august(5, 18),
        end: august(5, 20),
        ..event(title, "cal-b")
    }
}

fn in_new_york(title: &str) -> ImportedEvent {
    ImportedEvent {
        tzid: Some("America/New_York".into()),
        end_tzid: Some("America/New_York".into()),
        ..from_file(title)
    }
}

/// `events` for "cal-b", which has none of them.
fn import(events: &[ImportedEvent]) -> EventsToImport {
    let new = |event: &ImportedEvent| FromFile {
        event: event.clone(),
        into: ImportedAs::New,
        held: Held::No,
    };
    EventsToImport {
        calendar_id: "cal-b".into(),
        events: events.iter().map(new).collect(),
        language: "de".into(),
    }
}

fn two() -> EventsToImport {
    import(&[from_file("Chor"), from_file("Probe")])
}

/// An office whose "cal-b" is this one. Nobody ever read its events.
fn office(provider: Provider, cal_b: Calendar) -> Office {
    let office = Office::holding(&[], provider);
    office.list([crate::cache::tests::calendar("cal-a"), cal_b]);
    office
}

fn cal_b() -> Calendar {
    Calendar {
        keeps_uid: true,
        ..crate::cache::tests::calendar("cal-b")
    }
}

impl Office {
    async fn looks(&self, events: &[ImportedEvent]) -> FileIntoCalendar {
        let EventMeetings { reads, writes } = self.meetings();
        let moves = EventMoves { reads, writes };
        moves.look_into("cal-b", events, "de").await.unwrap()
    }

    async fn imports(&self, import: &EventsToImport, said: Said) -> Step<EventsImported> {
        let EventMeetings { reads, writes } = self.meetings();
        EventMoves { reads, writes }.import(import, &said).await
    }

    /// Without a question. What is said, how much stands, and what became of each.
    async fn imported(&self, import: &EventsToImport) -> (String, Stands, Vec<CameIn>) {
        let EventsImported { outcome, came } = done(self.imports(import, Said::default()).await);
        (say("de", &outcome.said), outcome.stands, came)
    }
}

/// A time nobody ever read is read before anything is said of it: none there would be taken
/// for the answer.
#[tokio::test]
async fn a_time_never_read_is_read_first() {
    let office = office(standing(&there("Chor")), cal_b());
    office.store.views.take();
    let look = office.looks(&[from_file("Chor"), from_file("Probe")]).await;
    let held: Vec<_> = look.rows.iter().map(|row| row.held).collect();
    assert_eq!(held, [Held::Yes, Held::No]);
    assert!(say("de", &look.said).starts_with("Schon in „Cal cal-b“: „Chor“."));
    // Whoever shows the calendar hears of what the read brought.
    assert_eq!(office.store.views.take(), ["cal-b"]);
}

#[tokio::test]
async fn it_is_read_again_where_something_was_written_meanwhile() {
    let office = office(standing(&there("Chor")), cal_b());
    let cache = Arc::clone(&office.store.cache);
    let written = move || cache.invalidate(ACC, SyncScope::Events, "cal-b").unwrap();
    *office.provider.meanwhile.lock().unwrap() = Some(Box::new(written));
    let look = office.looks(&[from_file("Chor")]).await;
    assert_eq!(look.rows[0].held, Held::Yes);
}

#[tokio::test]
async fn a_calendar_that_cannot_be_read_says_so() {
    let offline = Provider {
        unreached: &["read"],
        ..Provider::default()
    };
    let office = office(offline, cal_b());
    let look = office.looks(&[from_file("Chor")]).await;
    assert_eq!(look.rows[0].held, Held::Failed);
    assert!(say("de", &look.said).contains("nicht prüfen"));

    // What was there when it was read last still is, as far as anybody knows.
    let cache = &office.store.cache;
    fill(cache, "cal-b", &[there("Chor")]);
    cache.invalidate(ACC, SyncScope::Events, "cal-b").unwrap();
    let look = office.looks(&[from_file("Chor"), from_file("Probe")]).await;
    let held: Vec<_> = look.rows.iter().map(|row| row.held).collect();
    assert_eq!(held, [Held::Yes, Held::Failed]);
}

/// A meeting is taken for somebody else's until it is known who you are there. It may be
/// yours, and written step by step.
#[tokio::test]
async fn a_meeting_may_be_yours_until_you_are_known() {
    let office = office(Provider::default(), cal_b());
    let is_yours = |into| {
        let EventMeetings { reads, writes } = office.meetings();
        let file = FromFile {
            event: from_file("Chor"),
            into,
            held: Held::No,
        };
        EventMoves { reads, writes }.may_be_yours(&file, "cal-b")
    };
    assert!(is_yours(ImportedAs::Invitation));
    // Nor by an account that named no address: Google says so where it was not reached.
    office.store.cache.note_address(ACC, None).unwrap();
    assert!(is_yours(ImportedAs::Invitation));
    let me = Some("me@example.org");
    office.store.cache.note_address(ACC, me).unwrap();
    assert!(!is_yours(ImportedAs::Invitation));
    assert!(is_yours(ImportedAs::New));
}

#[tokio::test]
async fn a_calendar_that_keeps_no_uid_is_not_asked() {
    let keeps_none = crate::cache::tests::calendar("cal-b");
    let office = office(Provider::default(), keeps_none);
    let look = office.looks(&[from_file("Chor")]).await;
    assert_eq!(look.rows[0].held, Held::Unknowable);
}

#[tokio::test]
async fn all_that_were_chosen_go_in() {
    let office = office(Provider::default(), cal_b());
    let (said, stands, came) = office.imported(&two()).await;
    assert_eq!(said, "2 Termine in „Cal cal-b“ importiert.");
    assert_eq!((stands, came), (Stands::Whole, vec![CameIn::Whole; 2]));
    let made = office.provider.made.lock().unwrap();
    let uids: Vec<_> = made.iter().map(|new| new.uid_to_keep.as_deref()).collect();
    assert_eq!(uids, [Some("Chor"), Some("Probe")]);
}

#[tokio::test]
async fn a_copy_is_agreed_to_first() {
    let office = office(Provider::default(), cal_b());
    let mut copy = two();
    copy.events[1].held = Held::Yes;
    let Step::Ask(question) = office.imports(&copy, Said::default()).await else {
        panic!("it asks nothing")
    };
    assert_eq!(question.id, "import");
    let text = say("de", &question.text);
    assert!(
        text.starts_with("„Probe“ steht schon in „Cal cal-b“"),
        "{text}"
    );
    let yes = |go| Said {
        answers: super::removal::yes(&question),
        go,
    };
    assert!(matches!(
        office.imports(&copy, yes(false)).await,
        Step::Ready(_)
    ));
    assert!(office.provider.asked().is_empty());
    done(office.imports(&copy, yes(true)).await);
    let made = office.provider.made.lock().unwrap();
    assert_eq!(made[1].uid_to_keep, None);
}

/// Where the first met no connection, or a busy provider, the next would too.
#[tokio::test]
async fn the_rest_is_not_tried_where_it_would_meet_the_same() {
    let create: &[&str] = &["create"];
    for (unreached, busy, later) in [(create, &[] as &[&str], false), (&[], create, true)] {
        let provider = Provider {
            unreached,
            busy,
            ..Provider::default()
        };
        let office = office(provider, cal_b());
        let (said, stands, came) = office.imported(&two()).await;
        assert_eq!((stands, came), (Stands::Nothing, vec![CameIn::Not; 2]));
        assert!(said.contains("„Chor“ – "), "{said}");
        assert!(said.contains("„Probe“ – "), "{said}");
        assert_eq!(said.contains("später"), later, "{said}");
        assert_eq!(office.provider.asked(), ["create Chor in cal-b, 0 rows"]);
    }
}

#[tokio::test]
async fn one_turned_down_keeps_no_other_out() {
    let provider = Provider {
        refused: &["create"],
        ..Provider::default()
    };
    let office = office(provider, cal_b());
    let (_, _, came) = office.imported(&two()).await;
    assert_eq!(came, [CameIn::Not, CameIn::Not]);
    assert_eq!(office.provider.asked().len(), 2);
}

#[tokio::test]
async fn an_event_whose_zone_it_cannot_store_stays_out_and_is_named() {
    let only_berlin = Calendar {
        time_zones: CalendarZones::Only(vec!["Europe/Berlin".into()]),
        ..cal_b()
    };
    let office = office(Provider::default(), only_berlin);
    let both = import(&[in_new_york("Flug"), from_file("Chor")]);
    let (said, stands, came) = office.imported(&both).await;
    assert!(
        said.starts_with("1 Termin in „Cal cal-b“ importiert."),
        "{said}"
    );
    assert!(said.contains("„Flug“ (Zeitzone New York)"), "{said}");
    assert_eq!(
        (stands, came),
        (Stands::Partly, vec![CameIn::Not, CameIn::Whole])
    );

    let alone = import(&[in_new_york("Flug")]);
    let Step::Refused { why } = office.imports(&alone, Said::default()).await else {
        panic!("it goes in")
    };
    let why = say("de", &why);
    assert!(why.starts_with("Kein Termin ausgewählt."), "{why}");
}

#[tokio::test]
async fn a_calendar_that_takes_nothing_says_so() {
    let read_only = Calendar {
        read_only: true,
        ..cal_b()
    };
    let office = office(Provider::default(), read_only);
    let step = office.imports(&two(), Said::default()).await;
    assert!(matches!(step, Step::Refused { .. }));
    assert!(office.provider.asked().is_empty());
}
