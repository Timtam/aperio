//! What an editor offers of the meeting of its event, and what is said of what becomes of it.

use std::sync::LazyLock;

use cal_core::change::own_name;
use cal_core::event_zone_form::EditScope;
use cal_core::message::spoken::say;
use cal_core::outcome::Stands;
use cal_core::question::{Answers, Said, Step};
use plugin_core::PluginManager;

use super::*;
use crate::event_meetings::{
    MeetingAct, MeetingAsked, MeetingChanged, MeetingOffered, MeetingShown,
};
use crate::write_fixture::{learns_caldav, learns_webex};

const LOOKING: &str = "Aperio sieht noch nach, ob dieser Termin schon ein Meeting hat.";
const OWNED: &str = "Für diesen Termin wurde ein Meeting angelegt.";
const OF_SERIES: &str = "Für die ganze Serie wurde ein Meeting angelegt.";
const OWN_EVENT_FIRST: &str = "In diesem Kalender wird dieser Termin beim Speichern ein eigener \
    Termin außerhalb der Serie. Speichere ihn zuerst, dann kannst du ihn öffnen und ein Meeting \
    dafür erzeugen.";

fn knows_webex() -> &'static PluginManager {
    static PLUGINS: LazyLock<PluginManager> = LazyLock::new(|| {
        let plugins = PluginManager::new("0.1.0");
        learns_caldav(&plugins);
        learns_webex(&plugins);
        plugins
    });
    &PLUGINS
}

/// The event itself.
fn on(id: &str) -> MeetingAsked {
    MeetingAsked {
        event_id: id.into(),
        calendar_id: "cal-a".into(),
        slot: None,
        scope: EditScope::Occurrence,
    }
}

/// [`mondays`] opened from that day.
fn on_date(day: u32, scope: EditScope) -> MeetingAsked {
    MeetingAsked {
        slot: Some(date(day)),
        scope,
        ..on("ev-1")
    }
}

/// `change` agreed to.
fn agreed() -> Said {
    Said {
        answers: Answers::from([("sure".to_owned(), "yes".to_owned())]),
        go: true,
    }
}

fn german(sentence: &cal_core::message::Sentence) -> String {
    say("de", &sentence.clone().into())
}

/// The button there is, the note beside it, and who is invited.
fn in_words(shown: &MeetingShown) -> Vec<String> {
    match shown {
        MeetingShown::NotYet { why } => vec![german(why)],
        MeetingShown::ToMake(make) => {
            let notes = [&make.note, &make.waits].into_iter().flatten();
            let make = std::iter::once("Meeting erzeugen".to_owned());
            make.chain(notes.map(german)).collect()
        }
        MeetingShown::There(there) => {
            let lines = there.invited.iter().flat_map(|invited| &invited.lines);
            let words = [&there.label, &there.note];
            words.into_iter().chain(lines).map(german).collect()
        }
    }
}

impl Office {
    /// Its accounts have the plugins that serve them.
    fn served(&self) -> EventMeetings<'_> {
        let mut meetings = self.meetings();
        meetings.writes.plugins = knows_webex();
        meetings
    }

    /// The button, the notes, and whether the accounts are asked for more.
    fn shows(&self, on: &MeetingAsked) -> (Vec<String>, bool) {
        let MeetingOffered { shown, looks } = self.served().offered(Some(on), "de");
        (in_words(&shown.unwrap()), looks)
    }

    async fn finds(&self, on: &MeetingAsked) -> Vec<String> {
        in_words(&self.served().looked(on, "de").await.unwrap())
    }

    async fn does(&self, on: &MeetingAsked, act: MeetingAct) -> MeetingChanged {
        match self.served().change(on, act, &agreed(), "de").await {
            Step::Done(changed) => changed,
            step => panic!("it is not through: {step:?}"),
        }
    }

    /// The question before the meeting is removed.
    async fn asks_to_remove(&self, on: &MeetingAsked) -> String {
        let act = MeetingAct::Remove;
        let step = self.served().change(on, act, &Said::default(), "de").await;
        match step {
            Step::Ask(question) => say("de", &question.text),
            step => panic!("nothing is asked: {step:?}"),
        }
    }

    /// Whether a changed date stays in its series.
    fn keeps_dates(&self, stores_occurrence_exceptions: bool) {
        self.list(["cal-a", "cal-b"].map(|id| Calendar {
            stores_occurrence_exceptions,
            ..calendar(id)
        }));
    }
}

fn make() -> MeetingAct {
    MeetingAct::Make {
        account_id: "webex".into(),
        room: false,
        language: "de".into(),
    }
}

fn of(changed: &MeetingChanged) -> (String, Stands) {
    let outcome = &changed.outcome;
    (say("de", &outcome.said), outcome.stands)
}

#[tokio::test]
async fn an_event_without_a_link_is_offered_one_at_once() {
    let office = Office::new(Provider::default(), Rooms::default());
    let words = vec!["Meeting erzeugen".to_owned()];
    assert_eq!(office.shows(&on("ev-1")), (words, false));
    let offered = office.served().offered(Some(&on("ev-1")), "en-GB").shown;
    let Some(MeetingShown::ToMake(make)) = offered else {
        panic!("none is offered: {offered:?}");
    };
    let accounts: Vec<_> = make.accounts.iter().map(|it| it.name.as_str()).collect();
    let languages: Vec<_> = make.languages.iter().map(|it| german(&it.name)).collect();
    assert_eq!((accounts, make.language.as_str()), (vec!["Work"], "en"));
    assert_eq!(languages, ["Deutsch", "Englisch"]);
    assert!(office.rooms.asked().is_empty());
}

#[tokio::test]
async fn nothing_is_offered_where_no_account_makes_meetings() {
    let office = Office::new(Provider::default(), Rooms::default());
    // This manager knows no plugin that does.
    let meetings = office.meetings();
    let offered = meetings.offered(Some(&on("ev-1")), "de");
    assert_eq!(offered, MeetingOffered::default());
    assert!(meetings.looked(&on("ev-1"), "de").await.is_none());
}

/// Neither one nobody saved, nor one its provider does not have yet.
#[tokio::test]
async fn an_event_that_is_not_there_yet_says_so() {
    let office = Office::new(Provider::default(), Rooms::default());
    let unsaved = office.served().offered(None, "de");
    let says = in_words(&unsaved.shown.unwrap());
    let first = "Speichere den Termin, dann kannst du ein Meeting dafür anlegen.";
    assert_eq!((says, unsaved.looks), (vec![first.to_owned()], false));

    let (says, looks) = office.shows(&on(&own_name("1")));
    assert!(says[0].contains("noch nicht beim Anbieter angekommen"));
    assert_eq!((says.len(), looks), (1, false));
}

/// Until it is known whose the link is, a second meeting would stand beside the first.
#[tokio::test]
async fn a_link_of_someone_else_can_be_taken_over() {
    let office = Office::new(Provider::default(), Rooms::default());
    caches(&office.store, &[linked(event("ev-1", "cal-a"))]);
    let looking = vec!["Meeting erzeugen".to_owned(), LOOKING.to_owned()];
    assert_eq!(office.shows(&on("ev-1")), (looking, true));

    let shown = office.served().looked(&on("ev-1"), "de").await.unwrap();
    let words = in_words(&shown);
    assert_eq!(words[0], "Meeting übernehmen");
    assert!(words[1].contains("das Aperio nicht angelegt hat"));
    let MeetingShown::There(there) = shown else {
        panic!("none is there");
    };
    let changed = office.does(&on("ev-1"), there.act).await;
    let adopted = "Meeting übernommen. Es kann jetzt auch entfernt werden.".to_owned();
    assert_eq!(of(&changed), (adopted, Stands::Whole));
    let now = in_words(&changed.shown.unwrap());
    assert_eq!(now, ["Meeting entfernen", OWNED]);
    assert!(changed.event.is_none());
    assert_eq!(office.bound(), ["ev-1"]);
}

#[tokio::test]
async fn a_meeting_is_made_and_removed_in_words() {
    let office = Office::new(Provider::default(), Rooms::default());
    let made = office.does(&on("ev-1"), make()).await;
    let said = "Meeting angelegt und mit dem Termin verknüpft.".to_owned();
    assert_eq!(of(&made), (said, Stands::Whole));
    let now = in_words(&made.shown.unwrap());
    assert_eq!(now, ["Meeting entfernen", OWNED]);
    assert_eq!(made.event.unwrap().location.as_deref(), Some(LINK));
    assert_eq!((made.was.as_str(), made.of_series), ("ev-1", false));

    // Its own is known here, and shown before its provider says who is invited.
    let own = vec!["Meeting entfernen".to_owned(), OWNED.to_owned()];
    assert_eq!(office.shows(&on("ev-1")), (own, true));
    let asked = office.asks_to_remove(&on("ev-1")).await;
    assert!(asked.contains("löscht es bei Cisco Webex"), "{asked}");
    office.rooms.asked();

    let gone = office.does(&on("ev-1"), MeetingAct::Remove).await;
    assert_eq!(of(&gone), ("Meeting entfernt.".to_owned(), Stands::Whole));
    assert_eq!(in_words(&gone.shown.unwrap()), ["Meeting erzeugen"]);
    assert_eq!(gone.event.unwrap().location, None);
    assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
}

/// The meeting is gone at once, and its link as soon as the calendar can be reached.
#[tokio::test]
async fn what_still_waits_is_said_of_a_meeting_that_is_removed() {
    let away = Provider {
        unreached: &["update"],
        ..Provider::default()
    };
    let office = Office::new(away, Rooms::default());
    office.with_copies();
    let gone = office.does(&on("ev-1"), MeetingAct::Remove).await;
    let (said, stands) = of(&gone);
    let waits = "Meeting entfernt. 3 Änderungen sind bisher nur auf diesem Gerät gespeichert.";
    assert!(said.starts_with(waits), "{said}");
    assert_eq!(stands, Stands::Whole);
}

/// It stands at its service, so it is there to be removed.
#[tokio::test]
async fn one_that_was_made_in_part_is_there_to_be_removed() {
    let lost = Provider {
        lost: &["update"],
        ..Provider::default()
    };
    let office = Office::new(lost, Rooms::default());
    let made = office.does(&on("ev-1"), make()).await;
    assert_eq!(made.outcome.stands, Stands::Partly);
    assert_eq!(in_words(&made.shown.unwrap())[0], "Meeting entfernen");
    assert!(made.event.is_none());
}

#[tokio::test]
async fn a_refusal_leaves_what_the_editor_shows() {
    let refuses = Rooms {
        makes: Some(Error::Forbidden),
        ..Rooms::default()
    };
    let office = Office::new(Provider::default(), refuses);
    let made = office.does(&on("ev-1"), make()).await;
    let (said, stands) = of(&made);
    assert!(said.starts_with("Das Meeting konnte nicht bearbeitet werden: "));
    assert_eq!((stands, made.shown), (Stands::Nothing, None));
}

/// Why it did not work is said in the words of the meeting, and where nobody knows whether it
/// was made, where to look first.
#[tokio::test]
async fn a_failure_says_what_to_do_about_it() {
    const NO_ROOM: &str = "This Webex account has no Personal Meeting Room link.";
    let cases: [(fn(String) -> Error, &str); 2] = [
        (
            Error::Network,
            "Bitte sieh beim Anbieter nach, bevor du noch ein Meeting erzeugst: Ob dieses \
             angelegt wurde, ist unklar, denn die Verbindung zum Anbieter ist gescheitert (no).",
        ),
        (
            |_| Error::Unsupported(NO_ROOM.into()),
            "Das Meeting konnte nicht bearbeitet werden: ",
        ),
    ];
    for (makes, begins) in cases {
        let rooms = Rooms {
            makes: Some(makes),
            ..Rooms::default()
        };
        let office = Office::new(Provider::default(), rooms);
        let (said, _) = of(&office.does(&on("ev-1"), make()).await);
        assert!(said.starts_with(begins), "{said}");
        assert_eq!(said.contains(NO_ROOM), begins.ends_with(": "), "{said}");
    }
}

/// Removed in part it is gone, though an event still has its link. The editor gets the event
/// as it stands, and the meeting cannot be removed once more.
#[tokio::test]
async fn one_that_was_removed_in_part_is_not_there_any_more() {
    let mut office = Office::with(&mondays(), Provider::default(), Rooms::default());
    office.answers(Provider {
        refused: &["update"],
        ..Provider::default()
    });
    let whole = MeetingAsked {
        scope: EditScope::Series,
        ..on("ev-1")
    };
    let gone = office.does(&whole, MeetingAct::Remove).await;
    assert_eq!(gone.outcome.stands, Stands::Partly);
    assert_eq!(in_words(&gone.shown.unwrap()), ["Meeting erzeugen"]);
    assert_eq!(gone.event.unwrap().id, "ev-1");
}

#[tokio::test]
async fn a_date_of_a_series_says_for_which_of_them_the_meeting_is() {
    let office = Office::new(Provider::default(), Rooms::default());
    caches(&office.store, &[repeating(&event("ev-1", "cal-a"), WEEKLY)]);
    let offers = |scope| office.shows(&on_date(10, scope)).0;
    let one = EditScope::Occurrence;

    office.keeps_dates(true);
    let for_date = "Das Meeting gilt dann nur für diesen Termin der Serie.";
    assert_eq!(offers(one), ["Meeting erzeugen", for_date]);
    let for_series = "Das Meeting gilt dann für die ganze Serie.";
    assert_eq!(
        offers(EditScope::ThisAndFuture),
        ["Meeting erzeugen", for_series]
    );
    assert_eq!(offers(EditScope::Series), ["Meeting erzeugen"]);

    office.keeps_dates(false);
    assert_eq!(offers(one), [OWN_EVENT_FIRST]);
    // Pressed on a button that was offered for something else, none is made for the series.
    let made = office.does(&on_date(10, one), make()).await;
    assert_eq!(of(&made), (OWN_EVENT_FIRST.to_owned(), Stands::Nothing));
    assert_eq!(in_words(&made.shown.unwrap()), [OWN_EVENT_FIRST]);
    assert!(office.rooms.asked().is_empty());
}

/// A changed date has a row of its own. One its provider holds is in the series whatever the
/// calendar can; one that only this device shows is where the calendar keeps those.
#[tokio::test]
async fn a_changed_date_can_have_a_meeting_where_its_provider_holds_it() {
    use cal_core::operation::PendingMark::{Deleting, NotSaved, NotSent};
    let series = repeating(&event("ev-1", "cal-a"), WEEKLY);
    let id = override_id("ev-1", date(10));
    let held = Some("7");
    for (etag, pending, stays) in [
        (held, None, true),
        (held, Some(NotSent), true),
        (None, None, true),
        (None, Some(Deleting), false),
        (None, Some(NotSaved), false),
    ] {
        let office = Office::new(Provider::default(), Rooms::default());
        let changed = Event {
            id: id.clone(),
            etag: etag.map(String::from),
            pending,
            start: date(10),
            end: date(10) + chrono::Duration::hours(1),
            ..event("ev-1", "cal-a")
        };
        caches(&office.store, &[series.clone(), changed]);
        for keeps in [true, false] {
            office.keeps_dates(keeps);
            let (says, _) = office.shows(&on(&id));
            let is_offered = says[0] == "Meeting erzeugen";
            assert_eq!(is_offered, keeps || stays, "{etag:?} {pending:?} {keeps}");
        }
    }
}

/// Opened from one of its dates, the meeting of the series goes from all of them.
#[tokio::test]
async fn the_meeting_of_a_series_is_named_and_removed_as_that() {
    let office = Office::with(&mondays(), Provider::default(), Rooms::default());
    office.keeps_dates(true);
    let on = on_date(10, EditScope::Occurrence);
    let words = ["Meeting entfernen", OF_SERIES];
    assert_eq!(office.shows(&on).0, words);
    assert_eq!(office.finds(&on).await, words);
    let asked = office.asks_to_remove(&on).await;
    assert!(asked.starts_with("Das Meeting gehört zur ganzen Serie."));

    let gone = office.does(&on, MeetingAct::Remove).await;
    assert!(gone.of_series);
    assert_eq!(gone.was, override_id("ev-1", date(10)));
    assert!(office.bound().is_empty());
}

/// There is none to make for a date whose calendar keeps no changed ones. That of its series
/// is there all the same.
#[tokio::test]
async fn a_date_that_will_be_an_event_of_its_own_shows_the_meeting_of_its_series() {
    let office = Office::with(&mondays(), Provider::default(), Rooms::default());
    office.keeps_dates(false);
    let on = on_date(10, EditScope::Occurrence);
    assert_eq!(office.shows(&on).0, ["Meeting entfernen", OF_SERIES]);
    let gone = office.does(&on, MeetingAct::Remove).await;
    assert_eq!(in_words(&gone.shown.unwrap()), [OWN_EVENT_FIRST]);
}
