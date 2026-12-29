//! The meeting of an event ([`crate::event_meetings`]): made, removed and taken over, with
//! what is left where one of the steps fails.

use cal_core::event_anchor::override_id;
use cal_core::operation::OperationKind;
use cal_core::WriteLeftover;
use vc_core::{Meeting, MeetingChange, MeetingId, MeetingRemoval, NewMeeting, Repeats, VcAdapter};

use super::*;
use crate::cache::RefreshCoordinator;
use crate::event_meetings::{
    AdoptMeetingRequest, AttachMeetingRequest, EventMeetings, MeetingEvent,
};
use crate::meetings::{EventMeeting, Origin};
use crate::operations::PendingChange;
use crate::reads::ReadHost;
use crate::write_fixture::NoViews;

#[path = "anew_tests.rs"]
mod anew;
#[path = "carry_tests.rs"]
mod carry;
#[path = "meeting_deletion_tests.rs"]
mod deletion;
#[path = "drop_tests.rs"]
mod drop;
#[path = "editor_tests.rs"]
mod editor;
#[path = "meeting_follows_tests.rs"]
mod follows;
#[path = "import_tests.rs"]
mod import;
#[path = "removal_tests.rs"]
mod removal;

const LINK: &str = "https://acme.webex.com/acme/j.php?MTID=m9";
/// The link of m-10, the meeting [`Rooms::again`] makes.
const OTHER: &str = "https://acme.webex.com/acme/j.php?MTID=m10";

/// A meeting provider that says what it was asked. It makes no meeting where `makes` names
/// the error it answers with, and neither changes one nor takes one down where `keeps` does.
/// `meanwhile` happens while it takes one down. Where it made one `again`, that is another.
#[derive(Default)]
struct Rooms {
    asked: Mutex<Vec<String>>,
    again: bool,
    makes: Option<fn(String) -> Error>,
    keeps: Option<fn(String) -> Error>,
    meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Rooms {
    fn ask(&self, asked: String) {
        self.asked.lock().unwrap().push(asked);
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

fn meeting() -> Meeting {
    let row = serde_json::json!({"id": "m-9", "join_url": LINK, "title": "Standup"});
    serde_json::from_value(row).unwrap()
}

fn telling(tells: bool) -> &'static str {
    if tells {
        ", telling"
    } else {
        ""
    }
}

#[async_trait]
impl VcAdapter for Rooms {
    async fn create_meeting(&self, new: NewMeeting) -> cal_core::Result<Meeting> {
        let (guests, tell) = (new.attendees.join(" "), telling(new.notify_attendees));
        let repeat = new.repeat.map(|repeat| format!(" {}", repeat.rrule));
        let repeat = repeat.unwrap_or_default();
        self.ask(format!("make {} [{guests}]{repeat}{tell}", new.title));
        tokio::task::yield_now().await;
        match self.makes {
            Some(error) => Err(error("no".into())),
            None if self.again => Ok(Meeting {
                id: "m-10".into(),
                join_url: OTHER.into(),
                ..meeting()
            }),
            None => Ok(meeting()),
        }
    }
    async fn get_meeting(&self, id: &MeetingId) -> cal_core::Result<Option<Meeting>> {
        self.ask(format!("read {id}"));
        Ok(Some(meeting()))
    }
    async fn update_meeting(&self, change: MeetingChange) -> cal_core::Result<()> {
        let title = change.title.map(|title| format!(" {title}"));
        let window = change.window.map(|window| {
            let clock = |at: DateTime<Utc>| at.format("%H:%M").to_string();
            let (start, end) = (clock(window.start_time), clock(window.end_time));
            let repeat = match window.repeat {
                Repeats::Once => String::new(),
                Repeats::NoLonger => " no longer".to_owned(),
                Repeats::By(repeat) => format!(" {}", repeat.rrule),
            };
            format!(" {start}-{end}{repeat}")
        });
        let dates = change.occurrences.iter().map(|apart| {
            let slot = apart.slot.format("%m-%d");
            let held = apart.held.as_ref();
            held.map_or(format!(", not on {slot}"), |held| {
                format!(
                    ", {slot} on {} {}",
                    held.start.format("%m-%d %H:%M"),
                    held.title
                )
            })
        });
        let dates: String = dates.collect();
        let (title, window) = (title.unwrap_or_default(), window.unwrap_or_default());
        let tell = telling(change.notify_attendees);
        self.ask(format!("change {}{title}{window}{dates}{tell}", change.id));
        match self.keeps {
            Some(error) => Err(error("no".into())),
            None => Ok(()),
        }
    }
    async fn delete_meeting(&self, removal: MeetingRemoval) -> cal_core::Result<()> {
        let tell = telling(removal.notify_attendees);
        self.ask(format!("drop {}{tell}", removal.id));
        if let Some(happens) = self.meanwhile.lock().unwrap().take() {
            happens();
        }
        match self.keeps {
            Some(error) => Err(error("no".into())),
            None => Ok(()),
        }
    }
    async fn resolve_meeting(&self, link: &str) -> cal_core::Result<Option<Meeting>> {
        self.ask("find".into());
        Ok((link == LINK).then(meeting))
    }
}

/// "ev-1" of "cal-a", served by `provider`, and `rooms` for its meetings.
struct Office {
    store: Store,
    provider: Arc<Provider>,
    rooms: Arc<Rooms>,
    coord: Arc<RefreshCoordinator>,
}

impl Office {
    fn new(provider: Provider, rooms: Rooms) -> Self {
        let (store, provider) = served_by(provider);
        let rooms = Arc::new(rooms);
        store.account_row("webex", "webex");
        store.registry.place_vc_for_tests("webex", rooms.clone());
        caches(&store, &[event("ev-1", "cal-a")]);
        Self {
            store,
            provider,
            rooms,
            coord: Arc::new(RefreshCoordinator::new()),
        }
    }

    fn meetings(&self) -> EventMeetings<'_> {
        EventMeetings {
            reads: ReadHost {
                local: &self.store.local,
                registry: &self.store.registry,
                cache: &self.store.cache,
                coord: &self.coord,
                db: &self.store.db,
                event_log: &self.store.log,
                runtime: tokio::runtime::Handle::current(),
                observer: Arc::new(NoViews),
            },
            writes: host(&self.store),
        }
    }

    async fn attach(&self, id: &str, calendar: &str) -> cal_core::Result<Event> {
        let request = AttachMeetingRequest {
            at: at(id, calendar),
            account_id: "webex".into(),
            use_personal_room: false,
            invitation_lang: None,
        };
        Ok(self.meetings().attach(request).await?.event)
    }

    /// The event the meeting was removed from.
    async fn detach(&self, id: &str, calendar: &str) -> cal_core::Result<Option<Event>> {
        let rows = self.meetings().detach(at(id, calendar)).await?;
        Ok(rows.into_iter().next())
    }

    fn own(&self) -> Vec<EventMeeting> {
        let shared = self.store.db.shared();
        MeetingsRepo::new(&shared).list().unwrap()
    }

    /// The events with a meeting of their own.
    fn bound(&self) -> Vec<String> {
        self.own().into_iter().map(|own| own.event_id).collect()
    }

    /// "ev-1", and "copy" and "third" of "cal-b", are one appointment, all with the link of
    /// the meeting that is the own of "ev-1". The copies have a guest.
    fn with_copies(&self) {
        let copy = |id: &str| Event {
            attendees: vec!["ada@example.com".into()],
            ..linked(event(id, "cal-b"))
        };
        let rows = [linked(event("ev-1", "cal-a")), copy("copy"), copy("third")];
        caches(&self.store, &rows[..1]);
        fill(&self.store.cache, "cal-b", &rows[1..]);
        self.group(&rows);
        self.bind("ev-1");
    }

    /// `rows` are one appointment.
    fn group(&self, rows: &[Event]) {
        let member = |event: &Event| NewMember {
            calendar_id: event.calendar_id.clone(),
            event_id: event.id.clone(),
            title: event.title.clone(),
            starts_at: event.start.to_rfc3339(),
        };
        let members: Vec<_> = rows.iter().map(member).collect();
        let shared = self.store.db.shared();
        EventGroupsRepo::new(&shared).group(&members).unwrap();
    }

    /// The meeting is the own of the event with this id, whose calendar nobody wrote down.
    fn bind(&self, id: &str) {
        let shared = self.store.db.shared();
        let bound = MeetingsRepo::new(&shared).bind(id, "webex", "m-9", LINK);
        bound.unwrap();
    }

    /// The meeting came to the event that way.
    fn bind_as(&self, event: &Event, origin: Origin) {
        let shared = self.store.db.shared();
        let bound = MeetingsRepo::new(&shared).bind_to(event, ("webex", "m-9"), LINK, origin);
        bound.unwrap();
    }

    /// The account and its calendars answer from here on as `provider` does.
    fn answers(&mut self, provider: Provider) {
        self.provider = Arc::new(provider);
        let calendars = Some(self.provider.clone() as Arc<dyn CalendarFeature>);
        let registry = &self.store.registry;
        registry.register_host_adapter(ACC, calendars, None);
    }

    /// The meetings' service answers from here on as `rooms` does.
    fn meets(&mut self, rooms: Rooms) {
        self.rooms = Arc::new(rooms);
        let registry = &self.store.registry;
        registry.place_vc_for_tests("webex", self.rooms.clone());
    }

    /// `new`, a new event of cal-a, waits, with the meeting made for it.
    async fn new_that_waits(&self, new: Event) -> Event {
        let create = EventCreate {
            calendar_id: "cal-a".into(),
            event: event_write::event_at_target(&new, Vec::new(), true),
            use_calendar_defaults: false,
            may_wait: true,
            asked: Asked::default(),
        };
        let row = create_event(&host(&self.store), create).await.unwrap();
        assert!(row.pending.is_some());
        self.bind_as(&row, Origin::Made);
        row
    }

    /// Discard the change of this kind that waits.
    fn discard(&self, kind: OperationKind) {
        let found = self.listed(kind).remove(0);
        assert!(self.store.operations.discard(&found.id).unwrap());
    }

    /// Send what waits, once every pause is over.
    async fn later(&self) {
        for table in ["write_lanes", "write_operations"] {
            let sql = format!("UPDATE {table} SET not_before_ms = anchored_at_ms");
            self.store.db.with_conn(|c| c.execute(&sql, [])).unwrap();
        }
        self.store.operations.run(Run::Due).await;
    }

    /// The changes of this kind in the list.
    fn listed(&self, kind: OperationKind) -> Vec<PendingChange> {
        let listed = self.store.operations.list().unwrap().changes.into_iter();
        listed.filter(|change| change.kind == kind).collect()
    }

    fn news(&self) -> Vec<(OperationKind, OperationState)> {
        let news = self.store.operations.news().unwrap().into_iter();
        news.map(|news| (news.kind, news.state)).collect()
    }

    /// The calendars are `listed` now.
    fn list(&self, listed: [Calendar; 2]) {
        let kept = self.store.cache.replace_calendars(ACC, &listed);
        kept.unwrap();
    }
}

/// An event with a guest and the link of a meeting that was made for it.
fn invited(id: &str, calendar: &str) -> Event {
    Event {
        attendees: vec!["ada@example.com".into()],
        ..linked(event(id, calendar))
    }
}

/// A calendar that can be reached, where `event` still stands.
fn standing(event: &Event) -> Provider {
    Provider {
        stands: Some(event.clone()),
        ..Provider::default()
    }
}

/// The events of `calendar` are `rows` now.
fn fill(cache: &CacheStore, calendar: &str, rows: &[Event]) {
    let day = |day: &str| day.parse().unwrap();
    let august = DateRange::new(day("2026-08-01T00:00:00Z"), day("2026-08-31T00:00:00Z"));
    let kept = cache.replace_calendar_events(ACC, calendar, august, rows);
    assert!(kept.unwrap());
}

fn at(id: &str, calendar: &str) -> MeetingEvent {
    MeetingEvent {
        event_id: id.into(),
        calendar_id: calendar.into(),
    }
}

fn linked(event: Event) -> Event {
    Event {
        location: Some(LINK.into()),
        description: Some(format!("Agenda\n\nJoin: {LINK}")),
        ..event
    }
}

/// Whether the error says that a part of it stands.
fn in_part(err: &Error) -> bool {
    let said = err.to_write_error();
    said.leftover == Some(WriteLeftover::PartlySaved) && said.step.as_deref() == Some("event")
}

#[tokio::test]
async fn a_meeting_is_made_and_removed_again() {
    let office = Office::new(Provider::default(), Rooms::default());
    let made = office.attach("ev-1", "cal-a").await.unwrap();
    assert_eq!(made.location.as_deref(), Some(LINK));
    assert!(made.description.unwrap().contains(LINK));
    assert_eq!(office.rooms.asked(), ["make Standup []"]);
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"]);
    // Described at once, so that another id its provider gives it is recognised.
    let own = office.own().remove(0);
    let described = (own.title.as_str(), own.starts_at, own.calendar_id.as_str());
    let starts = event("ev-1", "cal-a").start.to_rfc3339();
    assert_eq!(described, ("Standup", starts, "cal-a"));

    let left = office.detach("ev-1", "cal-a").await.unwrap().unwrap();
    assert_eq!((left.location, left.description), (None, None));
    // No calendar tells anybody here, so the meeting's provider does.
    assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"]);
    assert!(office.bound().is_empty());
    // And without one, nothing is left to do.
    assert!(office.detach("ev-1", "cal-a").await.unwrap().is_none());
    assert!(office.rooms.asked().is_empty());
}

/// Exchange gives an event another id with every save. The meeting stays its own.
#[tokio::test]
async fn a_meeting_follows_its_event_to_a_new_id() {
    let mints = Provider {
        mints: true,
        ..Provider::default()
    };
    let office = Office::new(mints, Rooms::default());
    let made = office.attach("ev-1", "cal-a").await.unwrap();
    assert_eq!(made.id, "ev-1+");
    assert_eq!(office.bound(), ["ev-1+"]);
    let left = office.detach("ev-1+", "cal-a").await.unwrap().unwrap();
    assert_eq!((left.id.as_str(), left.location), ("ev-1++", None));
    assert_eq!(
        office.rooms.asked(),
        ["make Standup []", "drop m-9, telling"]
    );
    assert!(office.bound().is_empty());

    // An editor that is still open asks by the id from before.
    caches(&office.store, &[event("S:ev-1|a", "cal-a")]);
    office.attach("S:ev-1|a", "cal-a").await.unwrap();
    assert_eq!(office.bound(), ["S:ev-1|a+"]);
    let seen = office.meetings().inspect(at("S:ev-1|a", "cal-a")).await;
    assert!(seen.unwrap().binding.is_some());
    assert_eq!(office.rooms.asked(), ["make Standup []", "read m-9"]);
    let left = office.detach("S:ev-1|a", "cal-a").await.unwrap().unwrap();
    assert_eq!((left.id.as_str(), left.location), ("S:ev-1|a++", None));
    assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
    assert!(office.bound().is_empty());
}

/// The event did not take the link: the meeting goes again. Where it does not, or where
/// nobody knows what became of the save, it stays the event's own, to be removed later.
#[tokio::test]
async fn a_meeting_whose_event_was_not_saved_is_never_out_of_reach() {
    let refused = || Provider {
        refused: &["update"],
        ..Provider::default()
    };
    let unreached = || Provider {
        unreached: &["update"],
        ..Provider::default()
    };
    let lost = || Provider {
        lost: &["update"],
        ..Provider::default()
    };
    let keeps = |error| Rooms {
        keeps: Some(error),
        ..Rooms::default()
    };
    for (provider, rooms, dropped, stays) in [
        (refused(), Rooms::default(), true, false),
        (unreached(), Rooms::default(), true, false),
        // Gone already.
        (refused(), keeps(Error::NotFound), true, false),
        (refused(), keeps(Error::Network), true, true),
        (lost(), Rooms::default(), false, true),
    ] {
        let office = Office::new(provider, rooms);
        let err = office.attach("ev-1", "cal-a").await.unwrap_err();
        let asked = office.rooms.asked();
        assert_eq!(
            asked.contains(&"drop m-9".to_string()),
            dropped,
            "{asked:?}"
        );
        assert_eq!(office.bound().len(), usize::from(stays), "{err:?}");
        assert_eq!(in_part(&err), stays, "{err:?}");
    }
}

/// No answer came to the request for a meeting: it may stand at its provider, and the error
/// says so. One that was turned away or never went out made none, and neither did looking
/// up a room.
#[tokio::test]
async fn a_lost_answer_says_that_the_meeting_may_stand() {
    let unreached: fn(String) -> Error = |text| Error::unreached(text);
    let cases: [(fn(String) -> Error, bool, bool); 5] = [
        (Error::Network, false, true),
        (Error::Protocol, false, true),
        (Error::Network, true, false),
        (Error::Forbidden, false, false),
        (unreached, false, false),
    ];
    for (makes, use_personal_room, may_stand) in cases {
        let rooms = Rooms {
            makes: Some(makes),
            ..Rooms::default()
        };
        let office = Office::new(Provider::default(), rooms);
        let request = AttachMeetingRequest {
            at: at("ev-1", "cal-a"),
            account_id: "webex".into(),
            use_personal_room,
            invitation_lang: None,
        };
        let err = office.meetings().attach(request).await.unwrap_err();
        let said = err.to_write_error();
        let stands = Some(WriteLeftover::MeetingMayStand);
        assert_eq!(said.leftover == stands, may_stand, "{err:?}");
        assert_eq!(said.cause.is_some(), may_stand, "{err:?}");
        assert!(office.bound().is_empty());
        assert!(office.provider.asked().is_empty());
    }
}

/// The meeting is gone, and the calendar cannot be reached: its link goes from the event
/// as soon as it can.
#[tokio::test]
async fn the_link_of_a_meeting_that_is_gone_waits_to_be_removed() {
    let unreached = Provider {
        unreached: &["update"],
        ..Provider::default()
    };
    let office = Office::new(unreached, Rooms::default());
    office.with_copies();
    let left = office.meetings().detach(at("ev-1", "cal-a")).await.unwrap();
    let ids: Vec<_> = left.iter().map(|event| event.id.as_str()).collect();
    assert_eq!(ids, ["ev-1", "copy", "third"]);
    for event in &left {
        assert!(event.pending.is_some(), "{}", event.id);
        assert_eq!(event.location, None, "{}", event.id);
    }
    assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
    assert!(office.bound().is_empty());
    let shown = |id: &str, calendar: &str| {
        let event = office.meetings().reads.event(id, Some(calendar));
        event.unwrap().unwrap().location
    };
    for (id, calendar) in [("ev-1", "cal-a"), ("copy", "cal-b"), ("third", "cal-b")] {
        assert_eq!(shown(id, calendar), None, "{id}");
    }
}

#[tokio::test]
async fn an_event_gets_no_second_meeting() {
    let office = Office::new(Provider::default(), Rooms::default());
    office.with_copies();
    for (id, calendar) in [("ev-1", "cal-a"), ("copy", "cal-b")] {
        let err = office.attach(id, calendar).await.unwrap_err();
        assert!(matches!(err, Error::InvalidInput(_)), "{err:?}");
    }
    assert!(office.rooms.asked().is_empty());
}

/// An editor opened anew asks what its event has, and may be asked for a meeting again.
#[tokio::test]
async fn a_meeting_that_is_being_made_is_waited_for() {
    let office = Office::new(Provider::default(), Rooms::default());
    let meetings = office.meetings();
    let (first, second, seen) = tokio::join!(
        office.attach("ev-1", "cal-a"),
        office.attach("ev-1", "cal-a"),
        meetings.inspect(at("ev-1", "cal-a")),
    );
    assert!(first.is_ok(), "{first:?}");
    assert!(matches!(second, Err(Error::InvalidInput(_))), "{second:?}");
    assert!(seen.unwrap().binding.is_some());
    assert_eq!(office.rooms.asked(), ["make Standup []", "read m-9"]);
}

/// A meeting that is gone, or can never go, does not keep its link in the event. Any other
/// failure leaves both as they are.
#[tokio::test]
async fn a_meeting_that_cannot_be_deleted_lets_go_of_its_event_only_where_it_is_gone() {
    let cases: [(fn(String) -> Error, bool); 3] = [
        (Error::NotFound, true),
        (Error::Unsupported, true),
        (Error::Network, false),
    ];
    for (error, gone) in cases {
        let rooms = Rooms {
            keeps: Some(error),
            ..Rooms::default()
        };
        let office = Office::new(Provider::default(), rooms);
        office.attach("ev-1", "cal-a").await.unwrap();
        office.provider.asked();
        let left = office.detach("ev-1", "cal-a").await;
        assert_eq!(left.is_ok(), gone, "{left:?}");
        assert_eq!(office.bound().is_empty(), gone);
        assert_eq!(office.provider.asked().len(), usize::from(gone));
    }
}

/// Whichever copy it is removed from, the link goes from all of them, also where one of
/// them cannot be written.
#[tokio::test]
async fn removing_a_meeting_clears_every_event_that_had_it() {
    let [first, copy, third] = [
        "update ev-1 in cal-a",
        "update copy in cal-b",
        "update third in cal-b",
    ];
    let cases = [
        (("ev-1", "cal-a"), [first, copy, third]),
        (("copy", "cal-b"), [copy, first, third]),
    ];
    for ((id, calendar), all) in cases {
        let office = Office::new(Provider::default(), Rooms::default());
        office.with_copies();
        let left = office.detach(id, calendar).await.unwrap().unwrap();
        assert_eq!((left.id.as_str(), left.location), (id, None));
        assert_eq!(left.description.as_deref(), Some("Agenda"));
        assert_eq!(office.provider.asked(), all);
        assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
        assert!(office.bound().is_empty());

        let refused = Provider {
            refused: &["update"],
            ..Provider::default()
        };
        let office = Office::new(refused, Rooms::default());
        office.with_copies();
        let err = office.detach(id, calendar).await.unwrap_err();
        assert!(in_part(&err), "{err:?}");
        assert_eq!(office.provider.asked(), all);
        assert!(office.bound().is_empty());
    }
}

/// The meeting's own account shows it in a calendar of its own, and that row is often one
/// appointment with the event. Nobody can write there, so nothing is missing.
#[tokio::test]
async fn a_copy_nobody_can_write_to_is_left_alone() {
    for (id, calendar_id) in [("ev-1", "cal-a"), ("copy", "cal-b")] {
        let office = Office::new(Provider::default(), Rooms::default());
        let listed = ["cal-a", "cal-b"].map(|id| Calendar {
            read_only: id == "cal-b",
            supports_scheduling: id == "cal-b",
            ..calendar(id)
        });
        office.store.cache.replace_calendars(ACC, &listed).unwrap();
        office.with_copies();
        let left = office.detach(id, calendar_id).await.unwrap().unwrap();
        assert_eq!((left.id.as_str(), left.location), (id, None));
        assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"]);
        assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
        assert!(office.bound().is_empty());
    }
}

/// Deleted while the meeting's provider was asked: there is no link left to take out.
#[tokio::test]
async fn a_copy_that_goes_meanwhile_is_not_missed() {
    let office = Office::new(Provider::default(), Rooms::default());
    office.with_copies();
    let cache = office.store.cache.clone();
    let goes = move || fill(&cache, "cal-b", &[linked(event("third", "cal-b"))]);
    *office.rooms.meanwhile.lock().unwrap() = Some(Box::new(goes));
    office.detach("ev-1", "cal-a").await.unwrap();
    let asked = ["update ev-1 in cal-a", "update third in cal-b"];
    assert_eq!(office.provider.asked(), asked);
}

/// At Google the organizer and a guest have the event under one id, each in a calendar of
/// their own, and the guest's follows the organizer's. Which of the two the meeting is
/// kept with depends on the calendar that was read last.
#[tokio::test]
async fn the_link_goes_from_the_organizers_event_and_not_from_a_guests() {
    let mine = |calendar: &str| Event {
        ical_uid: Some("standup@example.com".into()),
        ..linked(event("ev-1", calendar))
    };
    let guests = || Event {
        organized_elsewhere: true,
        ..mine("cal-b")
    };
    for opened in ["cal-a", "cal-b"] {
        for kept_with in ["", "cal-a", "cal-b"] {
            let office = Office::new(Provider::default(), Rooms::default());
            caches(&office.store, &[mine("cal-a")]);
            fill(&office.store.cache, "cal-b", &[guests()]);
            let shared = office.store.db.shared();
            let meetings = MeetingsRepo::new(&shared);
            meetings.bind("ev-1", "webex", "m-9", LINK).unwrap();
            let kept = meetings.refresh_signature("ev-1", kept_with, "", "");
            kept.unwrap();
            let left = office.detach("ev-1", opened).await.unwrap().unwrap();
            assert_eq!((left.calendar_id.as_str(), left.location), (opened, None));
            let asked = office.provider.asked();
            assert_eq!(asked, ["update ev-1 in cal-a"], "{opened}, {kept_with}");
        }
    }

    // Without the organizer's, the guest's is all there is.
    let office = Office::new(Provider::default(), Rooms::default());
    caches(&office.store, &[]);
    fill(&office.store.cache, "cal-b", &[guests()]);
    let shared = office.store.db.shared();
    let bound = MeetingsRepo::new(&shared).bind("ev-1", "webex", "m-9", LINK);
    bound.unwrap();
    office.detach("ev-1", "cal-b").await.unwrap();
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-b"]);
}

/// The organizer's event and a guest's, in two calendars of this device.
fn both(organizers: &str, guests: &str) -> [Event; 2] {
    let meeting = |id: &str, calendar: &str| Event {
        ical_uid: Some("standup@example.com".into()),
        ..linked(event(id, calendar))
    };
    let guests = Event {
        organized_elsewhere: true,
        ..meeting(guests, "cal-b")
    };
    [meeting(organizers, "cal-a"), guests]
}

impl Office {
    /// Both events of a meeting that is the own of the guest's.
    fn with_a_guest(both: &[Event; 2]) -> Self {
        let office = Self::new(Provider::default(), Rooms::default());
        caches(&office.store, &both[..1]);
        fill(&office.store.cache, "cal-b", &both[1..]);
        office.bind(&both[1].id);
        office
    }
}

/// Under an id of its own a guest's event is one that nothing else clears, such as a copy
/// from an invitation file.
#[tokio::test]
async fn a_guests_event_of_its_own_is_cleared_with_the_organizers() {
    let office = Office::with_a_guest(&both("ev-1", "theirs"));
    office.detach("theirs", "cal-b").await.unwrap();
    let asked = ["update theirs in cal-b", "update ev-1 in cal-a"];
    assert_eq!(office.provider.asked(), asked);
}

/// Some calendars take no more than an answer to an invitation.
#[tokio::test]
async fn a_guests_event_that_only_takes_an_answer_is_left_alone() {
    let office = Office::with_a_guest(&both("ev-1", "theirs"));
    office.list(["cal-a", "cal-b"].map(|id| Calendar {
        invitations_reply_only: true,
        ..calendar(id)
    }));
    let left = office.detach("theirs", "cal-b").await.unwrap().unwrap();
    assert_eq!((left.id.as_str(), left.location), ("theirs", None));
    assert_eq!(office.provider.asked(), ["update ev-1 in cal-a"]);
    assert!(office.bound().is_empty());
}

/// At Google a changed occurrence has one id in both calendars as well.
#[tokio::test]
async fn the_link_goes_from_the_organizers_changed_occurrence() {
    let id = override_id("ev-1", event("ev-1", "cal-a").start);
    let office = Office::with_a_guest(&both(&id, &id));
    office.detach(&id, "cal-b").await.unwrap();
    let asked = office.provider.asked();
    assert_eq!(asked, [format!("update {id} in cal-a")]);
}

/// The organizer has a private copy of the event, and the guest's is no part of the group.
#[tokio::test]
async fn the_copies_of_the_organizers_event_are_cleared_from_a_guests() {
    let [organizers, guests] = both("ev-1", "ev-1");
    let private = linked(event("private", "cal-b"));
    let office = Office::with_a_guest(&[organizers.clone(), guests.clone()]);
    fill(&office.store.cache, "cal-b", &[guests, private.clone()]);
    office.group(&[organizers, private]);
    office.detach("ev-1", "cal-b").await.unwrap();
    let asked = ["update ev-1 in cal-a", "update private in cal-b"];
    assert_eq!(office.provider.asked(), asked);
}

/// Two events were given the same personal room before they became one appointment.
#[tokio::test]
async fn a_copy_lets_go_of_the_same_meeting_as_well() {
    let office = Office::new(Provider::default(), Rooms::default());
    office.with_copies();
    office.bind("copy");
    office.detach("ev-1", "cal-a").await.unwrap();
    assert!(office.bound().is_empty(), "{:?}", office.bound());
}

/// A change that waited goes out while the meeting's provider is asked, and Exchange gives
/// the event another id: the meeting is let go of under that one.
#[tokio::test]
async fn a_meeting_is_let_go_of_by_the_id_its_event_has_then() {
    let office = Office::new(Provider::default(), Rooms::default());
    caches(&office.store, &[event("S:ev-1|a", "cal-a")]);
    office.attach("S:ev-1|a", "cal-a").await.unwrap();
    let (cache, shared) = (office.store.cache.clone(), office.store.db.shared());
    let saved = move || {
        fill(&cache, "cal-a", &[linked(event("S:ev-1|b", "cal-a"))]);
        MeetingsRepo::new(&shared)
            .heal("S:ev-1|a", "S:ev-1|b")
            .unwrap();
    };
    *office.rooms.meanwhile.lock().unwrap() = Some(Box::new(saved));
    office.provider.asked();
    let left = office.detach("S:ev-1|a", "cal-a").await.unwrap().unwrap();
    assert_eq!((left.id.as_str(), left.location), ("S:ev-1|b", None));
    assert_eq!(office.provider.asked(), ["update S:ev-1|b in cal-a"]);
    assert!(office.bound().is_empty());
}

/// The calendar of one copy tells the guests, so the meeting's provider does not.
#[tokio::test]
async fn the_calendar_of_a_copy_tells_the_guests_that_a_meeting_is_gone() {
    let office = Office::new(Provider::default(), Rooms::default());
    let listed = ["cal-a", "cal-b"].map(|id| Calendar {
        supports_scheduling: id == "cal-b",
        ..calendar(id)
    });
    office.store.cache.replace_calendars(ACC, &listed).unwrap();
    office.with_copies();
    office.detach("ev-1", "cal-a").await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-9"]);
}

/// The user took the link out by hand: there is nothing to write, and nobody is mailed.
#[tokio::test]
async fn an_event_without_the_link_is_not_written() {
    let office = Office::new(Provider::default(), Rooms::default());
    let shared = office.store.db.shared();
    MeetingsRepo::new(&shared)
        .bind("ev-1", "webex", "m-9", LINK)
        .unwrap();
    let left = office.detach("ev-1", "cal-a").await.unwrap();
    assert_eq!(left.unwrap().id, "ev-1");
    assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
    assert!(office.provider.asked().is_empty());
}

/// Gone meanwhile, the event has no use for its meeting any more. The answer says so.
#[tokio::test]
async fn the_meeting_of_an_event_that_is_gone_can_be_removed() {
    let office = Office::new(Provider::default(), Rooms::default());
    let shared = office.store.db.shared();
    let bound = MeetingsRepo::new(&shared).bind("gone", "webex", "m-9", LINK);
    bound.unwrap();
    let err = office.detach("gone", "cal-a").await.unwrap_err();
    assert!(in_part(&err), "{err:?}");
    assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
    assert!(office.bound().is_empty());
}

/// Exactly one of the two tells the guests: the calendar where it can, else the meeting's
/// provider.
#[tokio::test]
async fn the_guests_hear_of_a_meeting_once() {
    for invites in [true, false] {
        let office = Office::new(Provider::default(), Rooms::default());
        let listed = ["cal-a", "cal-b"].map(|id| Calendar {
            supports_scheduling: invites,
            ..calendar(id)
        });
        office.store.cache.replace_calendars(ACC, &listed).unwrap();
        let invited = Event {
            attendees: vec!["ada@example.com".into()],
            ..event("ev-1", "cal-a")
        };
        caches(&office.store, &[invited]);
        let made = office.attach("ev-1", "cal-a").await.unwrap();
        assert_eq!(made.send_invitations, invites);
        let left = office.detach("ev-1", "cal-a").await.unwrap().unwrap();
        assert_eq!(left.send_invitations, invites);
        let tell = telling(!invites);
        let asked = [
            format!("make Standup [ada@example.com]{tell}"),
            format!("drop m-9{tell}"),
        ];
        assert_eq!(office.rooms.asked(), asked);
    }
}

/// A calendar that can invite tells nobody of an event whose guests get a file from the
/// user, and none at all of an event without guests, whose meeting may have some.
#[tokio::test]
async fn the_meetings_provider_tells_whom_the_calendar_does_not() {
    let by_file = Event {
        attendees: vec!["ada@example.com".into()],
        invites_by_file: true,
        ..event("ev-1", "cal-a")
    };
    let with_nobody = Event {
        description: Some("Agenda".into()),
        ..event("ev-1", "cal-a")
    };
    for (row, made) in [
        (by_file, "make Standup [ada@example.com], telling"),
        (with_nobody, "make Standup []"),
    ] {
        let office = Office::new(Provider::default(), Rooms::default());
        office.list(["cal-a", "cal-b"].map(|id| Calendar {
            supports_scheduling: true,
            ..calendar(id)
        }));
        caches(&office.store, &[row]);
        let attached = office.attach("ev-1", "cal-a").await.unwrap();
        assert!(!attached.send_invitations);
        let left = office.detach("ev-1", "cal-a").await.unwrap().unwrap();
        assert!(!left.send_invitations);
        assert_eq!(office.rooms.asked(), [made, "drop m-9, telling"]);
    }
}

/// A meeting made elsewhere is found by the link in the event, and is asked for by its id
/// once it is the event's own.
#[tokio::test]
async fn a_meeting_made_elsewhere_is_found_and_taken_over() {
    let office = Office::new(Provider::default(), Rooms::default());
    let inspect = || async { office.meetings().inspect(at("ev-1", "cal-a")).await };
    let none = inspect().await.unwrap();
    assert!(none.meeting.is_none() && none.account_id.is_none());
    assert!(office.rooms.asked().is_empty());

    caches(&office.store, &[linked(event("ev-1", "cal-a"))]);
    let found = inspect().await.unwrap();
    assert!(found.binding.is_none());
    assert_eq!(found.account_id.as_deref(), Some("webex"));
    let meeting = found.meeting.unwrap();
    let adopted = office.meetings().adopt(AdoptMeetingRequest {
        at: at("ev-1", "cal-a"),
        account_id: "webex".into(),
        meeting_id: meeting.id,
        join_url: meeting.join_url,
    });
    let adopted = adopted.unwrap();
    assert_eq!(adopted.title, "Standup");
    let known = inspect().await.unwrap();
    assert_eq!(known.binding, Some(adopted));
    assert_eq!(office.rooms.asked(), ["find", "read m-9"]);
    assert!(office.provider.asked().is_empty());

    let gone = AdoptMeetingRequest {
        at: at("gone", "cal-a"),
        account_id: "webex".into(),
        meeting_id: "m-9".into(),
        join_url: LINK.into(),
    };
    let err = office.meetings().adopt(gone).unwrap_err();
    assert!(matches!(err, Error::NotFound(_)), "{err:?}");
}
