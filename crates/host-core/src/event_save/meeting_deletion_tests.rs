//! The meeting of an event that is deleted goes too, where you asked for that, and only
//! once the event is gone.

use cal_core::operation::{Hold, OperationKind};

use super::*;
use crate::accounts::AccountsRepo;
use crate::event_meetings::MeetingToo;
use crate::meetings::Origin;
use crate::operations::{PendingChange, PendingWhat};

impl Office {
    /// Delete the event as you do in the app, where it may wait.
    async fn delete(&self, id: &str, calendar: &str, with_meeting: bool) -> cal_core::Result<()> {
        let meetings = self.meetings();
        let deleted = meetings.delete_event(id, Some(calendar), false, with_meeting, true);
        deleted.await.map(drop)
    }

    /// What the question before deleting the event offers.
    fn offers(&self, id: &str, calendar: &str) -> Option<MeetingToo> {
        self.meetings().before_deletion(&at(id, calendar)).unwrap()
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

    /// A new event of cal-a that waits, with the meeting made for it.
    async fn new_that_waits(&self) -> Event {
        let create = EventCreate {
            calendar_id: "cal-a".into(),
            event: event_write::event_at_target(&linked(event("", "")), Vec::new(), true),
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
        let mut listed = self.store.operations.list().unwrap().changes.into_iter();
        let found = listed.find(|change| change.kind == kind).unwrap();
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

    /// The deletions of meetings in the list.
    fn waiting(&self) -> Vec<PendingChange> {
        let listed = self.store.operations.list().unwrap().changes.into_iter();
        listed
            .filter(|change| change.kind == OperationKind::DeleteMeeting)
            .collect()
    }

    fn news(&self) -> Vec<(OperationKind, OperationState)> {
        let news = self.store.operations.news().unwrap().into_iter();
        news.map(|news| (news.kind, news.state)).collect()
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

fn unreached(event: &Event) -> Provider {
    Provider {
        unreached: &["delete"],
        ..standing(event)
    }
}

fn keeping(error: fn(String) -> VcError) -> Rooms {
    Rooms {
        keeps: Some(error),
        ..Rooms::default()
    }
}

#[tokio::test]
async fn a_meeting_goes_with_its_event_where_you_asked_for_it() {
    for with_meeting in [true, false] {
        let office = Office::new(Provider::default(), Rooms::default());
        office.attach("ev-1", "cal-a").await.unwrap();
        office.provider.asked();
        office.rooms.asked();
        office.delete("ev-1", "cal-a", with_meeting).await.unwrap();
        assert_eq!(office.provider.asked(), ["delete ev-1 in cal-a"]);
        let (dropped, bound): (&[&str], &[&str]) = match with_meeting {
            true => (&["drop m-9"], &[]),
            false => (&[], &["ev-1"]),
        };
        assert_eq!(office.rooms.asked(), dropped);
        assert_eq!(office.bound(), bound);
        // It was done as you watched: nothing waits, and nothing is news.
        assert!(office.waiting().is_empty());
        assert!(office.news().is_empty());
    }
}

/// Exchange names another version of the event with every save, and an editor that is open
/// since before asks by the old one.
#[tokio::test]
async fn a_meeting_goes_with_its_event_by_an_id_from_before() {
    let mints = Provider {
        mints: true,
        ..Provider::default()
    };
    let office = Office::new(mints, Rooms::default());
    caches(&office.store, &[event("S:ev-1|a", "cal-a")]);
    office.attach("S:ev-1|a", "cal-a").await.unwrap();
    assert_eq!(office.bound(), ["S:ev-1|a+"]);
    office.rooms.asked();
    office.delete("S:ev-1|a", "cal-a", true).await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-9"]);
    assert!(office.bound().is_empty());
}

/// The guests hear from the meeting's service only where no calendar can tell them. With
/// the deletion you agreed to that mail.
#[tokio::test]
async fn a_service_tells_the_guests_only_where_no_calendar_can() {
    for (invites, dropped) in [(false, "drop m-9, telling"), (true, "drop m-9")] {
        let office = Office::new(Provider::default(), Rooms::default());
        office.list(["cal-a", "cal-b"].map(|id| Calendar {
            supports_scheduling: invites,
            ..calendar(id)
        }));
        let row = invited("ev-1", "cal-a");
        caches(&office.store, std::slice::from_ref(&row));
        office.bind_as(&row, Origin::Made);
        let offered = office.offers("ev-1", "cal-a").unwrap();
        assert_eq!(offered.tells_guests, !invites);
        office.delete("ev-1", "cal-a", true).await.unwrap();
        assert_eq!(office.rooms.asked(), [dropped]);
        assert!(office.waiting().is_empty());
    }
}

/// An event that is still there keeps its meeting. And the wish counts for that one
/// deletion: the next one may leave the meeting alone.
#[tokio::test]
async fn an_event_that_was_not_deleted_keeps_its_meeting() {
    let refused = Provider {
        refused: &["delete"],
        ..Provider::default()
    };
    let mut office = Office::new(refused, Rooms::default());
    let row = linked(event("ev-1", "cal-a"));
    caches(&office.store, std::slice::from_ref(&row));
    office.bind_as(&row, Origin::Made);
    office.delete("ev-1", "cal-a", true).await.unwrap_err();
    assert!(office.rooms.asked().is_empty());
    assert!(office.waiting().is_empty());
    assert_eq!(office.bound(), ["ev-1"]);

    office.answers(Provider::default());
    office.delete("ev-1", "cal-a", false).await.unwrap();
    assert!(office.rooms.asked().is_empty());
    assert_eq!(office.bound(), ["ev-1"]);
}

/// The deletion of the event waits for a connection. Its meeting waits with it, and goes
/// after it.
#[tokio::test]
async fn a_meeting_goes_only_after_a_deletion_that_waited() {
    let row = linked(event("ev-1", "cal-a"));
    let mut office = Office::new(unreached(&row), Rooms::default());
    caches(&office.store, std::slice::from_ref(&row));
    office.bind_as(&row, Origin::Made);
    office.delete("ev-1", "cal-a", true).await.unwrap();
    office.later().await;
    assert!(office.rooms.asked().is_empty());
    assert!(office.waiting().is_empty());
    assert_eq!(office.bound(), ["ev-1"]);

    office.answers(standing(&row));
    office.later().await;
    office.later().await;
    assert_eq!(office.provider.asked(), ["delete ev-1 in cal-a"]);
    assert_eq!(office.rooms.asked(), ["drop m-9"]);
    assert!(office.bound().is_empty());
    let landed = OperationState::Landed;
    assert_eq!(
        office.news(),
        [
            (OperationKind::DeleteEvent, landed),
            (OperationKind::DeleteMeeting, landed)
        ]
    );
}

/// A deletion you take back leaves the event as it was, and its meeting too.
#[tokio::test]
async fn a_deletion_taken_back_leaves_the_meeting() {
    let row = linked(event("ev-1", "cal-a"));
    let mut office = Office::new(unreached(&row), Rooms::default());
    caches(&office.store, std::slice::from_ref(&row));
    office.bind_as(&row, Origin::Made);
    office.delete("ev-1", "cal-a", true).await.unwrap();
    let waits = office.store.operations.list().unwrap().changes.remove(0);
    office.store.operations.discard(&waits.id).unwrap();
    office.answers(standing(&row));
    office.later().await;
    assert!(office.provider.asked().is_empty());
    assert!(office.rooms.asked().is_empty());
    assert_eq!(office.bound(), ["ev-1"]);
}

/// The new event never went out, so there is nothing to delete at its provider. Its meeting
/// stands all the same, and goes.
#[tokio::test]
async fn a_meeting_goes_with_an_event_that_never_went_out() {
    for with_meeting in [true, false] {
        let office = Office::new(Provider::default(), Rooms::default());
        office.store.operations.pause(ACC, true).unwrap();
        let row = office.new_that_waits().await;
        office.delete(&row.id, "cal-a", with_meeting).await.unwrap();
        assert!(office.provider.asked().is_empty());
        let dropped: &[&str] = if with_meeting { &["drop m-9"] } else { &[] };
        assert_eq!(office.rooms.asked(), dropped);
        assert!(office.store.operations.list().unwrap().changes.is_empty());
    }
}

/// Nobody knew whether the new event had arrived, so your deletion waited for it. It had
/// not: there is nothing to delete, and its meeting goes.
#[tokio::test]
async fn a_meeting_goes_with_an_event_that_did_not_arrive() {
    for with_meeting in [true, false] {
        let (office, _) = office_with_a_lost_event(with_meeting).await;
        office.later().await;
        office.later().await;
        let dropped: &[&str] = if with_meeting { &["drop m-9"] } else { &[] };
        assert_eq!(office.rooms.asked(), dropped);
        assert!(!office
            .provider
            .asked()
            .iter()
            .any(|asked| asked.starts_with("delete")));
    }
}

/// The new event of [`Office::new_that_waits`], of whose creation no answer came, deleted
/// since. Its provider can be reached again, and does not have it.
async fn office_with_a_lost_event(with_meeting: bool) -> (Office, Event) {
    let lost = Provider {
        lost: &["create"],
        ..Provider::default()
    };
    let mut office = Office::new(lost, Rooms::default());
    let row = office.new_that_waits().await;
    office.delete(&row.id, "cal-a", with_meeting).await.unwrap();
    assert!(office.rooms.asked().is_empty());
    assert_eq!(office.bound(), [row.id.as_str()]);
    office.answers(Provider::default());
    (office, row)
}

/// Whoever discards the new event in the list was not asked about its meeting. That holds
/// also where a deletion before that was to take it along.
#[tokio::test]
async fn a_new_event_you_discard_leaves_its_meeting() {
    let (office, _) = office_with_a_lost_event(true).await;
    office.discard(OperationKind::CreateEvent);
    office.later().await;
    assert!(office.rooms.asked().is_empty());
    assert!(office.waiting().is_empty());
}

/// An event whose own deletion waits is no reason to keep the meeting: the other one with
/// the link takes it along.
#[tokio::test]
async fn an_event_on_its_way_out_does_not_keep_the_meeting() {
    let (first, second) = (
        linked(event("ev-1", "cal-a")),
        linked(event("other", "cal-b")),
    );
    let mut office = Office::new(unreached(&first), Rooms::default());
    caches(&office.store, std::slice::from_ref(&first));
    fill(&office.store.cache, "cal-b", std::slice::from_ref(&second));
    office.bind_as(&first, Origin::Made);
    assert_eq!(office.offers("ev-1", "cal-a"), None);
    office.delete("ev-1", "cal-a", false).await.unwrap();
    assert!(office.offers("other", "cal-b").is_some());
    office.answers(standing(&second));
    office.delete("other", "cal-b", true).await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-9"]);
    assert!(office.bound().is_empty());
}

/// Taken out of the other event with its link, the meeting goes. The event it was made for
/// is on its way out: it is not saved without the link, which would keep it. Its guests are
/// its calendar's to tell, or were not to hear of it.
#[tokio::test]
async fn an_event_on_its_way_out_goes_on_leaving() {
    let alone = linked(event("ev-1", "cal-a"));
    for (first, asked) in [
        (alone, "drop m-9, telling"),
        (invited("ev-1", "cal-a"), "drop m-9"),
    ] {
        let second = linked(event("other", "cal-b"));
        let mut office = Office::new(unreached(&first), Rooms::default());
        office.list(["cal-a", "cal-b"].map(|id| Calendar {
            supports_scheduling: true,
            ..calendar(id)
        }));
        caches(&office.store, std::slice::from_ref(&first));
        fill(&office.store.cache, "cal-b", std::slice::from_ref(&second));
        office.bind_as(&first, Origin::Made);
        office.delete("ev-1", "cal-a", false).await.unwrap();
        office.answers(standing(&second));
        let left = office.detach("other", "cal-b").await.unwrap().unwrap();
        assert_eq!(left.location, None);
        assert_eq!(office.rooms.asked(), [asked]);
        let listed = office.store.operations.list().unwrap().changes;
        let deletes = |change: &PendingChange| change.kind == OperationKind::DeleteEvent;
        assert_eq!(listed.iter().filter(|change| deletes(change)).count(), 1);
    }
}

/// You saved the event once more after its deletion, of which no answer came. It had
/// arrived after all, but you wanted to keep the event: its meeting stays.
#[tokio::test]
async fn an_event_saved_after_its_deletion_keeps_its_meeting() {
    for may_wait in [true, false] {
        let row = linked(event("ev-1", "cal-a"));
        let lost = Provider {
            lost: &["delete"],
            ..standing(&row)
        };
        let mut office = Office::new(lost, Rooms::default());
        caches(&office.store, std::slice::from_ref(&row));
        office.bind_as(&row, Origin::Made);
        office.delete("ev-1", "cal-a", true).await.unwrap();
        let again = EventSave {
            event: Event {
                title: "Kept after all".into(),
                ..row.clone()
            },
            previous_calendar_id: None,
            before: Some(row),
            changed_occurrences: Vec::new(),
            may_wait,
        };
        office.answers(Provider {
            gone: true,
            ..Provider::default()
        });
        let saved = update_event(&host(&office.store), again).await;
        assert_eq!(saved.is_ok(), may_wait);
        office.later().await;
        office.later().await;
        assert!(office.rooms.asked().is_empty());
        assert_eq!(office.bound(), ["ev-1"]);
    }
}

/// Nobody watches when a deletion that waited arrives. So mail its meeting's service would
/// send to the guests goes out only when you agree.
#[tokio::test]
async fn mail_of_a_service_waits_for_your_word() {
    let row = invited("ev-1", "cal-a");
    let mut office = Office::new(unreached(&row), Rooms::default());
    // Neither calendar mails anybody.
    office.list(["cal-a", "cal-b"].map(calendar));
    caches(&office.store, std::slice::from_ref(&row));
    office.bind_as(&row, Origin::Made);
    office.delete("ev-1", "cal-a", true).await.unwrap();
    office.answers(standing(&row));
    office.later().await;
    office.later().await;
    assert_eq!(office.provider.asked(), ["delete ev-1 in cal-a"]);
    assert!(office.rooms.asked().is_empty());
    let asks = office.waiting().remove(0);
    assert_eq!(asks.state, OperationState::Question);
    assert!(asks.asks_for_mail);

    office.store.operations.decide(&asks.id, true).unwrap();
    office.later().await;
    assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
    assert!(office.bound().is_empty());
}

/// The event is gone, its meeting not yet: that waits in the list, under the event's name,
/// and is no error of the deletion.
#[tokio::test]
async fn a_meeting_that_cannot_go_now_waits() {
    let busy: fn(String) -> VcError = |_| {
        let (detail, reach) = (BusyDetail::TooManyRequests, BusyReach::Account);
        VcError::Provider(Error::provider_busy(detail, reach))
    };
    let offline: fn(String) -> VcError = |text| VcError::Provider(Error::unreached(text));
    for (error, hold) in [(busy, Hold::Busy), (offline, Hold::Offline)] {
        let mut office = Office::new(Provider::default(), keeping(error));
        let row = linked(event("ev-1", "cal-a"));
        caches(&office.store, std::slice::from_ref(&row));
        office.bind_as(&row, Origin::Made);
        office.delete("ev-1", "cal-a", true).await.unwrap();
        let waits = office.waiting().remove(0);
        assert_eq!(waits.state, OperationState::Waiting);
        assert_eq!(waits.hold, Some(hold));
        assert_eq!(waits.title, "Standup");
        assert_eq!(waits.account_id, "webex");
        let Some(PendingWhat::Meeting(what)) = waits.what else {
            panic!("{:?}", waits.what);
        };
        assert_eq!(what.before.start, Some(row.start));
        assert!(what.after.is_none());

        office.meets(Rooms::default());
        office.later().await;
        assert_eq!(office.rooms.asked(), ["drop m-9"]);
        assert!(office.bound().is_empty());
        assert_eq!(
            office.news(),
            [(OperationKind::DeleteMeeting, OperationState::Landed)]
        );
    }
}

/// A meeting its service does not give up stays in the list as refused. One that is gone
/// already is gone.
#[tokio::test]
async fn a_meeting_its_service_keeps_is_said() {
    let refuses: fn(String) -> VcError =
        |text| VcError::Provider(Error::server_refused(403, &text));
    for (error, left) in [
        (refuses, Some(OperationState::Refused)),
        (VcError::Forbidden, Some(OperationState::Refused)),
        (VcError::NotFound, None),
        (VcError::Unsupported, None),
    ] {
        let office = Office::new(Provider::default(), keeping(error));
        let row = linked(event("ev-1", "cal-a"));
        caches(&office.store, std::slice::from_ref(&row));
        office.bind_as(&row, Origin::Made);
        office.delete("ev-1", "cal-a", true).await.unwrap();
        let states: Vec<_> = office.waiting().iter().map(|op| op.state).collect();
        assert_eq!(states, left.into_iter().collect::<Vec<_>>());
        assert_eq!(office.bound().is_empty(), left.is_none());
    }
}

/// The meeting was made for one of several copies of an appointment. While the others
/// lead to it, nobody is asked to delete it; the last one takes it along.
#[tokio::test]
async fn the_last_copy_takes_the_meeting_along() {
    let office = Office::new(Provider::default(), Rooms::default());
    office.with_copies();
    office.bind_as(&linked(event("ev-1", "cal-a")), Origin::Made);
    assert_eq!(office.offers("ev-1", "cal-a"), None);
    office.delete("ev-1", "cal-a", false).await.unwrap();
    assert_eq!(office.offers("copy", "cal-b"), None);
    office.delete("copy", "cal-b", false).await.unwrap();
    assert!(office.rooms.asked().is_empty());

    let offered = office.offers("third", "cal-b").unwrap();
    assert_eq!(offered.account_id, "webex");
    office.delete("third", "cal-b", true).await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
    assert!(office.bound().is_empty());
}

/// A copy nobody grouped is found by the link it carries.
#[tokio::test]
async fn another_event_with_the_link_keeps_the_meeting() {
    let office = Office::new(Provider::default(), Rooms::default());
    let row = linked(event("ev-1", "cal-a"));
    caches(&office.store, std::slice::from_ref(&row));
    office.bind_as(&row, Origin::Made);
    assert!(office.offers("ev-1", "cal-a").is_some());
    let other = |organized_elsewhere: bool| Event {
        organized_elsewhere,
        title: "Something else".into(),
        ..linked(event("other", "cal-b"))
    };
    fill(&office.store.cache, "cal-b", &[other(false)]);
    assert_eq!(office.offers("ev-1", "cal-a"), None);
    // One somebody else organizes is not yours to keep it for.
    fill(&office.store.cache, "cal-b", &[other(true)]);
    assert!(office.offers("ev-1", "cal-a").is_some());
}

/// Changed occurrences are the series itself.
#[tokio::test]
async fn a_series_is_no_other_event_than_its_occurrences() {
    let office = Office::new(Provider::default(), Rooms::default());
    let series = linked(event("ev-1", "cal-a"));
    let slot = series.start + chrono::Duration::days(1);
    let changed = linked(event(&override_id("ev-1", slot), "cal-a"));
    caches(&office.store, &[series.clone(), changed]);
    office.bind_as(&series, Origin::Made);
    assert!(office.offers("ev-1", "cal-a").is_some());
}

/// The question names the meeting only where it is yours to delete, and is answered with
/// yes beforehand only where Aperio made it for this event.
#[tokio::test]
async fn the_question_names_only_a_meeting_that_can_go() {
    let made = Some(true);
    for (origin, elsewhere, preselected) in [
        (Origin::Made, false, made),
        (Origin::Adopted, false, Some(false)),
        // The account's own room stays for good.
        (Origin::Room, false, None),
        (Origin::Made, true, None),
    ] {
        let office = Office::new(Provider::default(), Rooms::default());
        let row = Event {
            organized_elsewhere: elsewhere,
            ..linked(event("ev-1", "cal-a"))
        };
        caches(&office.store, std::slice::from_ref(&row));
        assert_eq!(office.offers("ev-1", "cal-a"), None);
        office.bind_as(&row, origin);
        let offered = office.offers("ev-1", "cal-a");
        assert_eq!(offered.map(|too| too.preselected), preselected);
    }

    // One from before that was written down is not taken for one Aperio made.
    let office = Office::new(Provider::default(), Rooms::default());
    caches(&office.store, &[linked(event("ev-1", "cal-a"))]);
    office.bind("ev-1");
    assert!(!office.offers("ev-1", "cal-a").unwrap().preselected);

    // And its account is connected.
    let office = Office::new(Provider::default(), Rooms::default());
    let row = linked(event("ev-1", "cal-a"));
    caches(&office.store, std::slice::from_ref(&row));
    let shared = office.store.db.shared();
    let bound = MeetingsRepo::new(&shared).bind_to(&row, ("gone", "m-9"), LINK, Origin::Made);
    bound.unwrap();
    assert_eq!(office.offers("ev-1", "cal-a"), None);
}

/// How a meeting came to its event is written down as that happens.
#[tokio::test]
async fn it_is_written_down_how_a_meeting_came_to_its_event() {
    let office = Office::new(Provider::default(), Rooms::default());
    office.attach("ev-1", "cal-a").await.unwrap();
    assert_eq!(office.own().remove(0).origin, Some(Origin::Made));

    let office = Office::new(Provider::default(), Rooms::default());
    let row = linked(event("ev-1", "cal-a"));
    caches(&office.store, &[row]);
    let adopted = office.meetings().adopt(AdoptMeetingRequest {
        at: at("ev-1", "cal-a"),
        account_id: "webex".into(),
        meeting_id: "m-9".into(),
        join_url: LINK.into(),
    });
    adopted.unwrap();
    assert_eq!(office.own().remove(0).origin, Some(Origin::Adopted));
}

/// A meetings' account that is deleted takes what it made with it: nobody could remove a
/// meeting of it any more, and an account connected later may not own it.
#[tokio::test]
async fn an_account_that_is_deleted_takes_its_meetings_along() {
    let office = Office::new(Provider::default(), Rooms::default());
    office.bind_as(&event("ev-1", "cal-a"), Origin::Made);
    let shared = office.store.db.shared();
    AccountsRepo::new(&shared).delete("webex").unwrap();
    assert!(office.bound().is_empty());
}
