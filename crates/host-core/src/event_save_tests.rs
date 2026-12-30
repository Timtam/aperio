//! The one write path of an existing event, against the real local store, cache
//! and sync log, with a recording provider and a recording notice.

use std::sync::{Mutex, OnceLock};

use async_trait::async_trait;
use cal_core::operation::OperationState;
use cal_core::{
    BusyDetail, BusyReach, Calendar, DateRange, ErrorClass, EventRecurrence, FreeBusy, MovedEvent,
    NewEvent, SeriesLoss, SeriesRewrite,
};
use chrono::TimeZone as _;

use super::*;
use crate::cache::tests::calendar;
use crate::event_groups::{EventGroupsRepo, NewMember};
use crate::meetings::MeetingsRepo;
use crate::operations::Run;
use crate::overrides::OverridesRepo;
use crate::write_fixture::{event, knows_server, spoken, Store};

const ACC: &str = "acc-x";

/// A provider that says what it was asked, and answers as the test says.
#[derive(Default)]
struct Provider {
    asked: Mutex<Vec<String>>,
    /// What it was given to create.
    made: Mutex<Vec<NewEvent>>,
    /// And what to change.
    changed: Mutex<Vec<Event>>,
    /// Where this store's tied event lay when a deletion was asked for.
    watches: OnceLock<DbHandle>,
    tied_then: Mutex<(Vec<String>, Vec<String>)>,
    /// These fail, busy: "create", "update", "delete", "skip", "move".
    busy: &'static [&'static str],
    /// And these break off, so that nobody knows whether they landed.
    lost: &'static [&'static str],
    /// And these it turns down.
    refused: &'static [&'static str],
    /// And for these, and for "read", there is no connection.
    unreached: &'static [&'static str],
    /// Whether it moves an event itself, and whether it can read it back there.
    moves: bool,
    unread: bool,
    /// Every save gives the event a new id, as Exchange does.
    mints: bool,
    /// The event as it stands there, where saves are held against its version.
    stands: Option<Event>,
    /// Its occurrences that were changed on their own.
    apart: Vec<Event>,
    /// Whether it says that the event is gone.
    gone: bool,
    /// The deleted occurrences a save brings back and leaves there.
    leaves_back: Vec<DateTime<Utc>>,
    /// A save makes an event of its own, and the one it was made from stays beside it.
    leaves_original: bool,
    /// A save of a series would lose two of its occurrences, unless that is agreed to.
    loses: bool,
    /// What happens on this device while it is read, once.
    meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Provider {
    fn answer(&self, what: &str, asked: String) -> cal_core::Result<()> {
        self.asked.lock().unwrap().push(format!("{what} {asked}"));
        if self.busy.contains(&what) {
            let (detail, reach) = (BusyDetail::TooManyRequests, BusyReach::Account);
            return Err(Error::provider_busy(detail, reach));
        }
        if self.refused.contains(&what) {
            return Err(Error::server_refused(403, "read only"));
        }
        if self.unreached.contains(&what) {
            return Err(Error::unreached("offline"));
        }
        match self.lost.contains(&what) {
            true => Err(Error::Network("connection reset".into())),
            false => Ok(()),
        }
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

#[async_trait]
impl CalendarFeature for Provider {
    async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        Ok(Vec::new())
    }
    async fn get_events(&self, calendar: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
        if self.unreached.contains(&"read") {
            return Err(Error::unreached("offline"));
        }
        if let Some(happens) = self.meanwhile.lock().unwrap().take() {
            happens();
        }
        let there = self.stands.iter().filter(|row| row.calendar_id == calendar);
        Ok(there.cloned().collect())
    }
    async fn create_event(&self, calendar: &str, new: NewEvent) -> cal_core::Result<Event> {
        let rows = new.changed_occurrences.len();
        self.answer(
            "create",
            format!("{} in {calendar}, {rows} rows", new.title),
        )?;
        let made = Event {
            title: new.title.clone(),
            start: new.start,
            end: new.end,
            location: new.location.clone(),
            recurrence: new.recurrence.clone(),
            ..event("made", calendar)
        };
        self.made.lock().unwrap().push(new);
        Ok(made)
    }
    /// What it was given to create without an answer never arrived.
    async fn created_event_id(
        &self,
        _calendar: &str,
        _new: &NewEvent,
    ) -> cal_core::Result<Option<String>> {
        Ok(None)
    }
    async fn get_series_rows(&self, _: &Event) -> cal_core::Result<Vec<Event>> {
        if self.gone {
            return Err(Error::NotFound("the event is gone".into()));
        }
        if self.unreached.contains(&"read") {
            return Err(Error::unreached("offline"));
        }
        let stands = self.stands.clone();
        let rows = stands.map(|event| [vec![event], self.apart.clone()].concat());
        rows.ok_or_else(|| Error::Unsupported("reads no single event".into()))
    }
    async fn update_event(&self, event: Event) -> cal_core::Result<Event> {
        let stands = self.stands.as_ref();
        if stands.is_some_and(|stands| stands.etag != event.etag) {
            return Err(Error::Conflict("changed".into()));
        }
        let Event {
            id, calendar_id, ..
        } = &event;
        self.answer("update", format!("{id} in {calendar_id}"))?;
        if self.loses && !event.accepts_exception_loss {
            let loss = SeriesLoss::new(SeriesRewrite::Slot, 2, 0);
            return Err(Error::exceptions_would_be_lost(ErrorClass::Forbidden, loss));
        }
        self.changed.lock().unwrap().push(event.clone());
        let id = match self.mints {
            true => format!("{id}+"),
            false => id.clone(),
        };
        let left = self.leaves_original.then(|| cal_core::OriginalLeft {
            container: calendar_id.clone(),
            deletion: OriginalDeletion::Busy,
        });
        Ok(Event {
            id: if left.is_some() { "single".into() } else { id },
            deletions_left: self.leaves_back.clone(),
            original_left_in: left,
            ..event
        })
    }
    async fn delete_event(&self, event: &ItemRef, tell: bool) -> cal_core::Result<()> {
        if let Some(db) = self.watches.get() {
            *self.tied_then.lock().unwrap() = tied_in(db);
        }
        let tell = if tell { ", telling" } else { "" };
        self.answer(
            "delete",
            format!("{} in {}{tell}", event.id, event.container_id),
        )
    }
    async fn add_event_exdate(
        &self,
        series: &ItemRef,
        at: DateTime<Utc>,
        tell: bool,
    ) -> cal_core::Result<()> {
        let tell = if tell { ", telling" } else { "" };
        let (id, calendar) = (&series.id, &series.container_id);
        self.answer(
            "skip",
            format!("{id} in {calendar} on {}{tell}", at.date_naive()),
        )
    }
    fn moves_events(&self) -> bool {
        self.moves
    }
    async fn move_event(&self, id: &str, from: &str, to: &str) -> cal_core::Result<MovedEvent> {
        if !self.moves {
            return Err(Error::Unsupported("moves nothing".into()));
        }
        self.answer("move", format!("{id} from {from} to {to}"))?;
        let gone = || Error::Network("connection reset".into()).to_write_error();
        Ok(MovedEvent {
            id: "moved".into(),
            calendar_id: to.into(),
            event: (!self.unread).then(|| Event {
                invites_by_file: true,
                ..event("moved", to)
            }),
            read_error: self.unread.then(gone),
        })
    }
    async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
        Ok(Vec::new())
    }
}

fn host(store: &Store) -> EventWriteHost<'_> {
    EventWriteHost {
        local: &store.local,
        registry: &store.registry,
        cache: &store.cache,
        db: &store.db,
        plugins: knows_server(),
        event_log: &store.log,
        operations: &store.operations,
        notice: &store.heard,
    }
}

/// The store with `provider` serving "cal-a" and "cal-b".
fn served_by(provider: Provider) -> (Store, Arc<Provider>) {
    let (store, provider) = (Store::new(), Arc::new(provider));
    store.calendar_account(ACC, "server", provider.clone(), &["cal-a", "cal-b"]);
    (store, provider)
}

/// Save `event`, read from `previous` where it moves.
async fn save(store: &Store, event: Event, previous: Option<&str>) -> cal_core::Result<Event> {
    let save = EventSave {
        event,
        previous_calendar_id: previous.map(str::to_string),
        before: None,
        changed_occurrences: Vec::new(),
        may_wait: false,
        kept: None,
    };
    update_event(&host(store), save).await
}

/// What the cache holds of "cal-a": `rows`.
fn caches(store: &Store, rows: &[Event]) {
    let day = |day: &str| day.parse().unwrap();
    let august = DateRange::new(day("2026-08-01T00:00:00Z"), day("2026-08-31T00:00:00Z"));
    let kept = store
        .cache
        .replace_calendar_events(ACC, "cal-a", august, rows);
    assert!(kept.unwrap());
}

/// Tie a group (with "copy" in "cal-z") and a private reminder to an event.
fn tie(store: &Store, calendar: &str, id: &str) {
    let member = |calendar: &str, event: &str| NewMember {
        calendar_id: calendar.into(),
        event_id: event.into(),
        title: "Standup".into(),
        starts_at: "2026-08-03T08:00:00Z".into(),
    };
    let shared = store.db.shared();
    EventGroupsRepo::new(&shared)
        .group(&[member(calendar, id), member("cal-z", "copy")])
        .unwrap();
    let ten = cal_core::Reminder {
        kind: cal_core::ReminderKind::Relative { minutes_before: 10 },
        sound: None,
    };
    EventRemindersRepo::new(&shared)
        .set(
            calendar,
            id,
            &[ten],
            "Standup",
            "2026-08-03T08:00:00Z",
            "2026-08-01T00:00:00Z",
        )
        .unwrap();
}

/// The events [`tie`] tied something to, as they are now: those in a group, and
/// those with a private reminder.
fn tied(store: &Store) -> (Vec<String>, Vec<String>) {
    tied_in(&store.db)
}

fn tied_in(db: &DbHandle) -> (Vec<String>, Vec<String>) {
    let shared = db.shared();
    let copy = [("cal-z".to_string(), "copy".to_string())];
    let groups = EventGroupsRepo::new(&shared).groups_for_events(&copy);
    let members = groups.unwrap().into_iter().flat_map(|group| group.members);
    let others = members.filter(|member| member.event_id != "copy");
    let rows = EventRemindersRepo::new(&shared).list().unwrap();
    let ringing = rows.into_iter().filter(|row| !row.reminders.is_empty());
    let name = |calendar: String, id: String| format!("{calendar} {id}");
    (
        others.map(|m| name(m.calendar_id, m.event_id)).collect(),
        ringing.map(|r| name(r.calendar_id, r.event_id)).collect(),
    )
}

fn both(at: &str) -> (Vec<String>, Vec<String>) {
    (vec![at.to_string()], vec![at.to_string()])
}

fn generation(store: &Store, calendar: &str) -> u64 {
    store
        .cache
        .refresh_generation(ACC, SyncScope::Events, calendar)
}

fn local_calendar(store: &Store, name: &str) -> String {
    let made = store.local.create_calendar(name, None, None, None);
    made.unwrap().id
}

/// An event of `calendar` as the views read it.
async fn local_event(store: &Store, calendar: &str) -> Event {
    let new = event_write::event_at_target(&event("", calendar), Vec::new(), true);
    let made = store.local.create_event(calendar, new).await.unwrap();
    store.local.get_event_by_id(&made.id).unwrap().unwrap()
}

/// An editor is open a while, and a refresh brings somebody else's change under it.
/// The cache has only the newer copy then; what the user opened comes with the save.
#[tokio::test]
async fn a_save_is_compared_with_the_copy_the_editor_opened() {
    let version = |etag: &str, room: &str| Event {
        etag: Some(etag.into()),
        location: Some(room.into()),
        ..event("ev-1", "cal-a")
    };
    let (opened, now) = (version("1", "Room 1"), version("2", "Room 2"));
    for before in [Some(opened.clone()), None] {
        let (store, _) = served_by(Provider {
            stands: Some(now.clone()),
            ..Provider::default()
        });
        caches(&store, std::slice::from_ref(&now));
        let known = before.is_some();
        let save = EventSave {
            event: Event {
                title: "Sync".into(),
                ..opened.clone()
            },
            previous_calendar_id: Some("cal-a".into()),
            before,
            changed_occurrences: Vec::new(),
            may_wait: false,
            kept: None,
        };
        let saved = update_event(&host(&store), save).await;
        if known {
            let saved = saved.unwrap();
            assert_eq!(saved.title, "Sync");
            assert_eq!(saved.location.as_deref(), Some("Room 2"));
        } else {
            assert!(matches!(saved, Err(Error::Conflict(_))), "{saved:?}");
        }
    }
}

/// Another device changed a local event while an editor stood open here, and a sync
/// brought it: what each of the two changed stays, in place and on a move.
#[tokio::test]
async fn a_local_save_keeps_what_another_device_changed() {
    let store = Store::new();
    let (home, work) = (
        local_calendar(&store, "Home"),
        local_calendar(&store, "Work"),
    );
    let over = |opened: &Event, edit: Event, to: &str| EventSave {
        event: Event {
            calendar_id: to.into(),
            ..edit
        },
        previous_calendar_id: Some(home.clone()),
        before: Some(opened.clone()),
        changed_occurrences: Vec::new(),
        may_wait: false,
        kept: None,
    };
    for to in [&home, &work] {
        let opened = local_event(&store, &home).await;
        let synced = Event {
            location: Some("Room 2".into()),
            ..opened.clone()
        };
        store.local.update_event(synced).await.unwrap();
        let edit = Event {
            title: "Sync".into(),
            ..opened.clone()
        };
        let saved = update_event(&host(&store), over(&opened, edit, to)).await;
        let saved = saved.unwrap();
        assert_eq!((saved.title.as_str(), &saved.calendar_id), ("Sync", to));
        assert_eq!(saved.location.as_deref(), Some("Room 2"));
        let stored = store.local.get_event_by_id(&saved.id).unwrap().unwrap();
        assert_eq!(
            (stored.title, stored.location),
            (saved.title, saved.location)
        );

        // The same thing changed twice is for the user to settle.
        let edit = Event {
            location: Some("Room 3".into()),
            ..opened.clone()
        };
        let refused = update_event(&host(&store), over(&opened, edit, to)).await;
        assert!(matches!(refused, Err(Error::Conflict(_))), "{refused:?}");
    }
}

/// Over a local event nobody else changed the edit stands to the letter, with what is
/// no difference to a provider.
#[tokio::test]
async fn a_local_save_over_an_unchanged_event_stands_as_it_is() {
    let store = Store::new();
    let home = local_calendar(&store, "Home");
    let opened = local_event(&store, &home).await;
    let edit = Event {
        title: format!("{} ", opened.title),
        ..opened.clone()
    };
    let save = EventSave {
        event: edit.clone(),
        previous_calendar_id: None,
        before: Some(opened),
        changed_occurrences: Vec::new(),
        may_wait: false,
        kept: None,
    };
    let saved = update_event(&host(&store), save).await.unwrap();
    assert_eq!(saved.title, edit.title);
}

/// In place, a local event is told to the other devices. One of a provider is not:
/// that brings it to them itself. Its calendar is read again. An editor names the
/// calendar it read the event from, which makes no move of it.
#[tokio::test]
async fn a_save_in_place_reaches_the_other_devices_one_way() {
    let (store, provider) = served_by(Provider::default());
    let home = local_calendar(&store, "Home");
    let mine = local_event(&store, &home).await;
    let id = mine.id.clone();
    let title = "Mine".to_string();
    let saved = save(&store, Event { title, ..mine }, Some(&home)).await;
    assert_eq!(saved.unwrap().title, "Mine");
    assert_eq!(store.told().await, [format!("event.updated {id}")]);
    assert_eq!(store.heard.take(), ["changed"]);

    for read_from in [None, Some("cal-a")] {
        let before = generation(&store, "cal-a");
        let saved = save(&store, event("ev-1", "cal-a"), read_from).await;
        assert_eq!(saved.unwrap().id, "ev-1");
        assert_eq!(provider.asked(), ["update ev-1 in cal-a"]);
        assert_eq!(store.told().await.len(), 1);
        assert_eq!(store.heard.take(), ["written cal-a", "changed"]);
        assert!(generation(&store, "cal-a") > before);
    }
}

/// Exchange gives an event a new id with every save. The group follows at once,
/// from the id sent and from the one the cache held, and so does the cached event:
/// read under the old id again, it would take the group back.
#[tokio::test]
async fn what_hangs_on_an_event_follows_a_save_that_renames_it() {
    let renaming = || {
        served_by(Provider {
            mints: true,
            ..Provider::default()
        })
    };
    for held in ["S:ev|1", "S:ev|2"] {
        let (store, _) = renaming();
        caches(&store, &[event(held, "cal-a")]);
        tie(&store, "cal-a", held);
        let saved = save(&store, event("S:ev|1", "cal-a"), None).await;
        assert_eq!(saved.unwrap().id, "S:ev|1+");
        // The reminder scan heals the private ones.
        assert_eq!(tied(&store).0, ["cal-a S:ev|1+"], "the cache held {held}");
        let native = ["ev".to_string()];
        let cached = store.cache.read_events_by_native(ACC, "cal-a", &native);
        let ids: Vec<String> = cached.unwrap().into_iter().map(|row| row.id).collect();
        assert_eq!(ids, ["S:ev|1+"], "the cache held {held}");
        assert_eq!(store.told().await, [] as [String; 0], "a repair is silent");
    }
    // Of an event no cache holds, only the id sent is known.
    let (store, _) = renaming();
    tie(&store, "cal-a", "S:ev|1");
    save(&store, event("S:ev|1", "cal-a"), None).await.unwrap();
    assert_eq!(tied(&store).0, ["cal-a S:ev|1+"]);
}

/// A write that failed may have landed in part, so its calendar is read again. One
/// to a calendar nothing serves any more never went out.
#[tokio::test]
async fn a_failed_write_reads_the_calendar_again() {
    let failing = &["update", "delete", "skip"];
    let (store, provider) = served_by(Provider {
        lost: failing,
        ..Provider::default()
    });
    tie(&store, "cal-a", "ev-1");
    let at = "2026-08-10T08:00:00Z".parse().unwrap();
    for write in failing {
        let before = generation(&store, "cal-a");
        let host = host(&store);
        let failed = match *write {
            "update" => save(&store, event("ev-1", "cal-a"), None).await.map(drop),
            "delete" => delete_event(&host, "ev-1", Some("cal-a"), false, false, None)
                .await
                .map(drop),
            _ => skip_occurrence(&host, "ev-1", at, "cal-a", false, None)
                .await
                .map(drop),
        };
        assert!(matches!(failed, Err(Error::Network(_))), "{write}");
        assert!(provider.asked()[0].starts_with(write));
        assert!(generation(&store, "cal-a") > before, "{write}");
        assert_eq!(store.heard.take(), ["written cal-a", "changed"], "{write}");
    }
    assert_eq!(tied(&store), both("cal-a ev-1"));

    store.registry.note_calendar_route("cal-gone", "acc-gone");
    let host = host(&store);
    for refused in [
        save(&store, event("ev-1", "cal-gone"), None)
            .await
            .map(drop),
        delete_event(&host, "ev-1", Some("cal-gone"), false, false, None)
            .await
            .map(drop),
        skip_occurrence(&host, "ev-1", at, "cal-gone", false, None)
            .await
            .map(drop),
    ] {
        assert!(matches!(refused, Err(Error::NotFound(_))), "{refused:?}");
    }
    assert_eq!(store.heard.take(), [] as [String; 0]);
}

/// Between two local calendars a move is one change, and the group and the private
/// reminders go along and are told: no other device can see them go.
#[tokio::test]
async fn a_local_move_is_one_change() {
    let store = Store::new();
    let (home, work) = (
        local_calendar(&store, "Home"),
        local_calendar(&store, "Work"),
    );
    let mut moved = local_event(&store, &home).await;
    let id = moved.id.clone();
    tie(&store, &home, &id);
    moved.calendar_id.clone_from(&work);
    let saved = save(&store, moved, Some(&home)).await.unwrap();
    assert_eq!((&saved.id, &saved.calendar_id), (&id, &work));
    assert_eq!(tied(&store), both(&format!("{work} {id}")));
    let told = store.told().await;
    assert!(told[0].starts_with("event_group.updated "), "{told:?}");
    let rest = [
        format!("event_local_reminders.set {work} {id}"),
        format!("event_local_reminders.set {home} {id}"),
        format!("event.updated {id}"),
    ];
    assert_eq!(told[1..], rest);
    assert_eq!(store.heard.take(), ["changed"]);
}

fn new_event(title: &str) -> NewEvent {
    let event = Event {
        title: title.into(),
        ..event("", "")
    };
    event_write::event_at_target(&event, Vec::new(), true)
}

async fn create(store: &Store, calendar: &str, event: NewEvent) -> cal_core::Result<Event> {
    let create = EventCreate {
        calendar_id: calendar.into(),
        event,
        use_calendar_defaults: false,
        may_wait: false,
        asked: Asked::default(),
    };
    create_event(&host(store), create).await
}

/// A new event of a local calendar is told to the other devices. One of an external
/// calendar its provider brings them; the calendar is read again, also after a create that
/// failed, which may have landed.
#[tokio::test]
async fn a_new_event_is_told_or_read_again() {
    let store = Store::new();
    let home = local_calendar(&store, "Home");
    let made = create(&store, &home, new_event("Mine")).await.unwrap();
    assert_eq!(store.told().await, [format!("event.created {}", made.id)]);
    assert_eq!(store.heard.take(), ["changed"]);

    let lost = Provider {
        lost: &["create"],
        ..Provider::default()
    };
    for (provider, fails) in [(Provider::default(), false), (lost, true)] {
        let (store, provider) = served_by(provider);
        let before = generation(&store, "cal-a");
        let made = create(&store, "cal-a", new_event("Theirs")).await;
        assert_eq!(made.is_err(), fails);
        assert_eq!(provider.asked(), ["create Theirs in cal-a, 0 rows"]);
        assert!(generation(&store, "cal-a") > before);
        assert_eq!(store.told().await, [] as [String; 0]);
        assert_eq!(store.heard.take(), ["written cal-a", "changed"]);
    }
}

/// Siri's request is asked for again where Aperio ended before it was off Siri's list. The
/// second try goes nowhere, also where it falls back to one of Aperio's own calendars.
#[tokio::test]
async fn a_spoken_event_of_an_own_calendar_is_created_once() {
    let store = Store::new();
    let (home, garden) = (
        local_calendar(&store, "Home"),
        local_calendar(&store, "Garden"),
    );
    for calendar in [&home, &home, &garden] {
        let create = EventCreate {
            calendar_id: calendar.clone(),
            event: new_event("Lunch"),
            use_calendar_defaults: false,
            may_wait: true,
            asked: spoken(),
        };
        create_event(&host(&store), create).await.unwrap();
    }
    assert_eq!(store.told().await.len(), 1);
}

/// A creation sent once names no key and takes up no unfinished one, whatever it came
/// with: with a key, a provider may leave a series half made for the next try.
#[tokio::test]
async fn a_creation_nobody_sends_again_names_no_key() {
    let (store, provider) = served_by(Provider::default());
    for key in [None, Some("a copied one".to_string())] {
        let event = NewEvent {
            resumes: key.clone(),
            key,
            ..new_event("Theirs")
        };
        create(&store, "cal-a", event).await.unwrap();
    }
    let made = provider.made.lock().unwrap();
    assert_eq!(made.len(), 2);
    assert!(made
        .iter()
        .all(|new| new.key.is_none() && new.resumes.is_none()));
}

/// What a new event may bring along. The organizer is no guest of their own meeting,
/// nobody hears of one that somebody else organizes, and changed occurrences go only into
/// a calendar that takes them.
#[tokio::test]
async fn a_new_event_brings_what_may_stand_there() {
    let (store, dav) = served_by(Provider::default());
    let other = Arc::new(Provider::default());
    store.calendar_account("acc-g", "microsoft_graph", other.clone(), &["cal-g"]);
    let guests = ["me@example.org", "guest@example.org"].map(str::to_string);
    let meeting = |elsewhere: bool| NewEvent {
        organizer: Some("me@example.org".into()),
        organized_elsewhere: elsewhere,
        attendees: guests.to_vec(),
        send_invitations: true,
        ..new_event("Standup")
    };
    for elsewhere in [false, true] {
        create(&store, "cal-a", meeting(elsewhere)).await.unwrap();
        let made = dav.made.lock().unwrap().pop().unwrap();
        assert_eq!(made.send_invitations, !elsewhere);
        assert_eq!(made.attendees, guests[1..]);
    }

    let series = || NewEvent {
        recurrence: Some(EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: Vec::new(),
        }),
        changed_occurrences: vec![event("ev-1::rid::2026-08-10T08:00:00Z", "cal-a")],
        ..new_event("Weekly")
    };
    create(&store, "cal-a", series()).await.unwrap();
    let refused = create(&store, "cal-g", series()).await;
    assert!(matches!(refused, Err(Error::InvalidInput(_))));
    assert_eq!(other.asked(), [] as [String; 0]);
}

/// Any other move creates the event at the target, takes what hangs on it along and
/// then deletes the original, telling no guest. Each local side is told, and each
/// external one read again.
#[tokio::test]
async fn a_move_across_creates_first_and_then_deletes() {
    // Between two calendars of one provider. The editor held an older id.
    let (store, provider) = served_by(Provider::default());
    let _ = provider.watches.set(store.db.clone());
    for held in ["S:ev|1", "S:ev|2"] {
        caches(&store, &[event("S:ev|2", "cal-a")]);
        tie(&store, "cal-a", held);
        let saved = save(&store, event("S:ev|1", "cal-b"), Some("cal-a")).await;
        let saved = saved.unwrap();
        assert_eq!((saved.id.as_str(), saved.original_left_in), ("made", None));
        let asked = ["create Standup in cal-b, 0 rows", "delete S:ev|1 in cal-a"];
        assert_eq!(provider.asked(), asked);
        assert_eq!(tied(&store), both("cal-b made"), "from {held}");
        // Nothing takes the event for a deleted one in between.
        assert_eq!(*provider.tied_then.lock().unwrap(), both("cal-b made"));
        let heard = ["written cal-b", "written cal-a", "changed"];
        assert_eq!(store.heard.take(), heard);
        delete_event(&host(&store), "made", Some("cal-b"), false, false, None)
            .await
            .unwrap();
        provider.asked();
        store.heard.take();
    }

    // Out of the local store, and into it.
    let (store, provider) = served_by(Provider::default());
    let home = local_calendar(&store, "Home");
    let mut mine = local_event(&store, &home).await;
    let id = mine.id.clone();
    mine.calendar_id = "cal-a".into();
    save(&store, mine, Some(&home)).await.unwrap();
    assert_eq!(provider.asked(), ["create Standup in cal-a, 0 rows"]);
    assert_eq!(store.told().await, [format!("event.deleted {id}")]);
    assert_eq!(store.heard.take(), ["written cal-a", "changed"]);
    assert!(store.local.get_event_by_id(&id).unwrap().is_none());

    let saved = save(&store, event("ev-1", &home), Some("cal-a")).await;
    let id = saved.unwrap().id;
    assert_eq!(provider.asked(), ["delete ev-1 in cal-a"]);
    assert_eq!(store.told().await[1..], [format!("event.created {id}")]);
    assert_eq!(store.heard.take(), ["written cal-a", "changed"]);
}

/// A create that failed leaves the original and what hangs on it alone; it may have
/// written at the target all the same. An original that stays is named, with why it did:
/// nothing waits of one that is not cached, as nothing would tell later which it is.
#[tokio::test]
async fn a_move_across_that_fails_halfway_leaves_two_rather_than_none() {
    let (store, provider) = served_by(Provider {
        lost: &["create"],
        ..Provider::default()
    });
    tie(&store, "cal-a", "ev-1");
    let before = generation(&store, "cal-b");
    let failed = save(&store, event("ev-1", "cal-b"), Some("cal-a")).await;
    assert!(matches!(failed, Err(Error::Network(_))));
    assert!(generation(&store, "cal-b") > before);
    assert_eq!(provider.asked(), ["create Standup in cal-b, 0 rows"]);
    assert_eq!(tied(&store), both("cal-a ev-1"));
    assert_eq!(store.heard.take(), ["written cal-b", "changed"]);

    let busy = Provider {
        busy: &["delete"],
        ..Provider::default()
    };
    let lost = Provider {
        lost: &["delete"],
        ..Provider::default()
    };
    let kept = [
        (busy, OriginalDeletion::Busy),
        (lost, OriginalDeletion::Failed),
    ];
    for (provider, deletion) in kept {
        let (store, _) = served_by(provider);
        let saved = save(&store, event("ev-1", "cal-b"), Some("cal-a")).await;
        assert_eq!(saved.unwrap().original_left_in, left("cal-a", deletion));
        assert!(store.operations.list().unwrap().changes.is_empty());
        let heard = ["written cal-b", "written cal-a", "changed"];
        assert_eq!(store.heard.take(), heard);
    }
}

fn left(container: &str, deletion: OriginalDeletion) -> Option<OriginalLeft> {
    Some(OriginalLeft {
        container: container.into(),
        deletion,
    })
}

/// The event stands at the target, and its original could not be deleted: Aperio does that
/// itself, as soon as the provider takes it. What it turned down stays in the list. The
/// move says which it is, and a held account is not even asked.
#[tokio::test]
async fn an_original_that_stays_is_deleted_later() {
    let busy = Provider {
        busy: &["delete"],
        ..Provider::default()
    };
    let lost = Provider {
        lost: &["delete"],
        ..Provider::default()
    };
    let refused = Provider {
        refused: &["delete"],
        ..Provider::default()
    };
    let (waits, no) = (OriginalDeletion::Waits, OriginalDeletion::Refused);
    let (waiting, refusal) = (OperationState::Waiting, OperationState::Refused);
    for (provider, held, deletion, state) in [
        (busy, false, waits, waiting),
        (lost, false, waits, waiting),
        (refused, false, no, refusal),
        (Provider::default(), true, waits, waiting),
    ] {
        let (store, provider) = served_by(provider);
        caches(&store, &[event("ev-1", "cal-a")]);
        store.operations.pause(ACC, held).unwrap();
        store.heard.take();
        let saved = save(&store, event("ev-1", "cal-b"), Some("cal-a")).await;
        assert_eq!(saved.unwrap().original_left_in, left("cal-a", deletion));
        let asked = ["create Standup in cal-b, 0 rows", "delete ev-1 in cal-a"];
        assert_eq!(provider.asked(), asked[..if held { 1 } else { 2 }]);
        let listed = store.operations.list().unwrap().changes;
        let listed: Vec<_> = listed.iter().map(|c| (c.of_a_move, c.state)).collect();
        assert_eq!(listed, [(true, state)]);
        // The move itself says what became of it.
        assert_eq!(store.operations.news().unwrap().len(), 0);
        let heard = ["written cal-b", "written cal-a", "changed"];
        assert_eq!(store.heard.take(), heard);
    }
}

/// An original that waited goes later: what belongs to the event stays with it where it
/// stands now. You are told once what became of it.
#[tokio::test]
async fn an_original_deleted_later_takes_nothing_along() {
    let refusing = |refused| Provider {
        stands: Some(event("ev-1", "cal-a")),
        refused,
        ..Provider::default()
    };
    for (provider, state) in [
        (refusing(&[]), OperationState::Landed),
        (refusing(&["delete"]), OperationState::Refused),
    ] {
        let (store, provider) = served_by(provider);
        caches(&store, &[event("ev-1", "cal-a")]);
        tie(&store, "cal-a", "ev-1");
        let red = store.local.create_color_label("Red", "#ff0000").unwrap().id;
        let shared = store.db.shared();
        let (colours, meetings) = (OverridesRepo::new(&shared), MeetingsRepo::new(&shared));
        colours.set_event_color_label("ev-1", red.as_str()).unwrap();
        meetings
            .bind("ev-1", "rooms", "m-1", "https://meet")
            .unwrap();
        store.operations.pause(ACC, true).unwrap();
        let moved = Event {
            color_label: Some(red),
            ..event("ev-1", "cal-b")
        };
        let saved = save(&store, moved, Some("cal-a")).await.unwrap();
        let waits = left("cal-a", OriginalDeletion::Waits);
        assert_eq!(saved.original_left_in, waits);
        provider.asked();

        store.operations.pause(ACC, false).unwrap();
        store.operations.run(Run::Due).await;
        let listed = store.operations.list().unwrap();
        assert_eq!(provider.asked(), ["delete ev-1 in cal-a"], "{listed:?}");
        let told = store.operations.news().unwrap();
        let told: Vec<_> = told
            .iter()
            .map(|news| (news.of_a_move, news.state))
            .collect();
        assert_eq!(told, [(true, state)]);
        assert_eq!(store.operations.news().unwrap().len(), 0);
        assert_eq!(tied(&store), both("cal-b made"));
        let coloured = colours.list_event_color_overrides().unwrap();
        let coloured: Vec<_> = coloured.iter().map(|row| row.event_id.as_str()).collect();
        assert_eq!(coloured, ["made"]);
        let bound = meetings.list().unwrap();
        let bound: Vec<_> = bound.iter().map(|row| row.event_id.as_str()).collect();
        assert_eq!(bound, ["made"]);
    }
}

/// An event moves from this device to a provider, and its original here cannot be deleted:
/// the other devices are not told that it is gone, as it is not.
#[tokio::test]
async fn an_original_of_this_device_that_stays_is_not_told_as_deleted() {
    let (store, _) = served_by(Provider::default());
    let home = local_calendar(&store, "Home");
    let mut moved = local_event(&store, &home).await;
    let refuses = "CREATE TRIGGER stays BEFORE DELETE ON events
                   BEGIN SELECT RAISE(ABORT, 'no'); END";
    store
        .db
        .shared()
        .lock()
        .unwrap()
        .execute_batch(refuses)
        .unwrap();
    moved.calendar_id = "cal-b".into();
    store.heard.take();
    let saved = save(&store, moved, Some(&home)).await.unwrap();
    assert_eq!(
        saved.original_left_in,
        left(&home, OriginalDeletion::Failed)
    );
    assert_eq!(store.heard.take(), ["written cal-b", "changed"]);
    let told = store.log_text().await;
    assert!(!told.contains("event.deleted"), "{told}");
}

/// What a move creates at the target. The organizer is no guest of their own meeting.
/// Somebody else's meeting comes as an appointment of the account's own, without the
/// guests. One invited by file keeps the UID its guests know in another account, and
/// has a new one in this, where the original still stands.
#[tokio::test]
async fn a_move_across_creates_what_may_stand_there() {
    let (store, here) = served_by(Provider::default());
    let there = Arc::new(Provider::default());
    store.calendar_account("acc-g", "server", there.clone(), &["cal-g"]);
    for (account, id) in [(ACC, "cal-b"), ("acc-g", "cal-g")] {
        let takes_files = Calendar {
            invites_by_file: true,
            ..calendar(id)
        };
        store
            .cache
            .replace_calendars(account, &[takes_files])
            .unwrap();
    }
    let people = |all: &[&str]| all.iter().map(|one| one.to_string()).collect::<Vec<_>>();
    let meeting = |to: &str| Event {
        organizer: Some("me@example.org".into()),
        attendees: people(&["me@example.org", "guest@example.org"]),
        send_invitations: true,
        ical_uid: Some("uid-1".into()),
        ..event("ev-1", to)
    };
    let made = |provider: &Provider| {
        let made = provider.made.lock().unwrap().pop().unwrap();
        assert!(!made.send_invitations && !made.keeps_invitation);
        (made.attendees, made.uid_to_keep, made.invites_by_file)
    };

    for (to, provider) in [("cal-b", &here), ("cal-g", &there)] {
        save(&store, meeting(to), Some("cal-a")).await.unwrap();
        let guests = people(&["guest@example.org"]);
        assert_eq!(made(provider), (guests.clone(), None, false), "{to}");

        let elsewhere = Event {
            organized_elsewhere: true,
            ..meeting(to)
        };
        save(&store, elsewhere, Some("cal-a")).await.unwrap();
        assert_eq!(made(provider), (Vec::new(), None, false), "{to}");

        let by_file = Event {
            invites_by_file: true,
            ..meeting(to)
        };
        save(&store, by_file, Some("cal-a")).await.unwrap();
        let kept = (to == "cal-g").then(|| "uid-1".to_string());
        assert_eq!(made(provider), (guests, kept, true), "{to}");
    }
    // Into a calendar that offers no such meeting.
    let by_file = Event {
        invites_by_file: true,
        ..meeting("cal-a")
    };
    save(&store, by_file, Some("cal-b")).await.unwrap();
    assert!(!made(&here).2);
}

/// A calendar that stores an event's colour itself has it from the save, and the one
/// given on this device goes. In any other calendar that one is all there is.
#[tokio::test]
async fn a_colour_of_this_device_goes_only_where_the_calendar_stores_it() {
    let (store, _) = served_by(Provider {
        moves: true,
        ..Provider::default()
    });
    let red = store.local.create_color_label("Red", "#ff0000").unwrap().id;
    let listed = [("cal-a", true), ("cal-b", false)].map(|(id, stores)| Calendar {
        supports_event_color: stores,
        ..calendar(id)
    });
    store.cache.replace_calendars(ACC, &listed).unwrap();
    let shared = store.db.shared();
    let colours = OverridesRepo::new(&shared);
    for (to, from) in [
        ("cal-a", None),
        ("cal-b", None),
        ("cal-a", Some("cal-b")),
        ("cal-b", Some("cal-a")),
    ] {
        // The provider's own move gives the event this id.
        colours
            .set_event_color_label("moved", red.as_str())
            .unwrap();
        let edited = Event {
            invites_by_file: from.is_some(),
            ..event("moved", to)
        };
        let saved = save(&store, edited, from).await.unwrap();
        assert_eq!(saved.id, "moved");
        let left = colours.list_event_color_overrides().unwrap().len();
        assert_eq!(left, usize::from(to == "cal-b"), "{from:?} to {to}");
    }
}

/// What only this device knows of an event goes along whichever way it moves: its colour
/// where the new calendar stores none, and the meeting made for it. In the calendar it
/// left, the meeting is not taken for that of an event with the same title and start.
#[tokio::test]
async fn a_move_keeps_the_colour_and_the_meeting_of_this_device() {
    let moving = Provider {
        moves: true,
        mints: true,
        ..Provider::default()
    };
    let (store, _) = served_by(moving);
    let red = store.local.create_color_label("Red", "#ff0000").unwrap().id;
    let stores_colours = |cal_b: bool| {
        let listed = [("cal-a", false), ("cal-b", cal_b)].map(|(id, stores)| Calendar {
            supports_event_color: stores,
            ..calendar(id)
        });
        store.cache.replace_calendars(ACC, &listed).unwrap();
    };
    let (home, work) = (
        local_calendar(&store, "Home"),
        local_calendar(&store, "Work"),
    );
    let shared = store.db.shared();
    let colours = OverridesRepo::new(&shared);
    let meetings = MeetingsRepo::new(&shared);
    let kept = || {
        let rows = colours.list_event_color_overrides().unwrap();
        let rows = rows.into_iter().map(|row| row.event_id);
        rows.collect::<Vec<_>>()
    };
    let at_home = local_event(&store, &home).await.id;
    for (id, from, to, by_file, coloured) in [
        ("ev-1", "cal-a", "cal-b", false, true),
        ("ev-1", "cal-a", "cal-b", true, true),
        ("ev-1", "cal-a", "cal-b", false, false),
        ("ev-1", "cal-a", "cal-b", true, false),
        ("ev-1", "cal-a", home.as_str(), false, false),
        (at_home.as_str(), home.as_str(), work.as_str(), false, false),
        (at_home.as_str(), work.as_str(), "cal-b", false, true),
    ] {
        stores_colours(!coloured);
        meetings.bind(id, "rooms", "m-1", "https://meet").unwrap();
        let (title, start) = ("Standup", "2026-08-03T08:00:00Z");
        meetings.refresh_signature(id, from, title, start).unwrap();
        if from == "cal-a" {
            colours.set_event_color_label(id, red.as_str()).unwrap();
        }
        let moved = Event {
            title: "Mine".into(),
            invites_by_file: by_file,
            color_label: Some(red.clone()),
            ..event(id, to)
        };
        let saved = save(&store, moved, Some(from)).await.unwrap();
        let way = format!("{from} to {to}, by file: {by_file}");
        assert_eq!(
            kept(),
            vec![saved.id.clone(); usize::from(coloured)],
            "{way}"
        );
        let look_alike = [event("other", from)];
        let day = (look_alike[0].start, look_alike[0].end);
        crate::meetings::heal_event_meeting_anchors(&meetings, from, &look_alike, day);
        let bound = meetings.list().unwrap();
        let bound: Vec<_> = bound.iter().map(|row| row.event_id.as_str()).collect();
        assert_eq!(bound, [saved.id.as_str()], "{way}");
        colours.clear_event_color_label(&saved.id).unwrap();
        meetings.unbind(&saved.id).unwrap();
    }
}

/// Changed occurrences go along into a calendar that takes them, and into no
/// other: nothing is sent then. Their guests go as the series' do.
#[tokio::test]
async fn a_move_brings_the_changed_occurrences_where_they_are_taken() {
    let (store, dav) = served_by(Provider::default());
    let other = Arc::new(Provider::default());
    store.calendar_account("acc-g", "microsoft_graph", other.clone(), &["cal-g"]);
    let moved = |to: &str, elsewhere: bool| EventSave {
        event: Event {
            recurrence: Some(EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            }),
            organizer: Some("me@example.org".into()),
            organized_elsewhere: elsewhere,
            ..event("ev-1", to)
        },
        previous_calendar_id: Some("cal-a".into()),
        before: None,
        changed_occurrences: vec![Event {
            attendees: ["me@example.org", "guest@example.org"]
                .map(str::to_string)
                .into(),
            ..event("ev-1::rid::2026-08-10T08:00:00Z", "cal-a")
        }],
        may_wait: false,
        kept: None,
    };
    let refused = update_event(&host(&store), moved("cal-g", false)).await;
    assert!(
        matches!(refused, Err(Error::InvalidInput(_))),
        "{refused:?}"
    );
    assert_eq!(other.asked(), [] as [String; 0]);
    assert_eq!(store.heard.take(), [] as [String; 0]);
    for (elsewhere, guests) in [(false, vec!["guest@example.org"]), (true, vec![])] {
        let save = moved("cal-b", elsewhere);
        update_event(&host(&store), save).await.unwrap();
        assert_eq!(dav.asked()[0], "create Standup in cal-b, 1 rows");
        let made = dav.made.lock().unwrap().pop().unwrap();
        assert_eq!(made.changed_occurrences[0].attendees, guests);
    }
}

/// A meeting invited by file moves as its provider moves it. What hangs on it goes
/// along as soon as it lies there, whatever becomes of the rest of the save.
#[tokio::test]
async fn a_meeting_invited_by_file_is_moved_by_its_provider() {
    let moves = || Provider {
        moves: true,
        ..Provider::default()
    };
    let by_file = |to: &str| Event {
        invites_by_file: true,
        ..event("ev-1", to)
    };
    let heard = ["written cal-a", "written cal-b", "changed"];

    let (store, provider) = served_by(moves());
    tie(&store, "cal-a", "ev-1");
    let saved = save(&store, by_file("cal-b"), Some("cal-a")).await.unwrap();
    assert_eq!(saved.id, "moved");
    assert_eq!(provider.asked(), ["move ev-1 from cal-a to cal-b"]);
    assert_eq!(tied(&store), both("cal-b moved"));
    assert_eq!(store.heard.take(), heard);

    // It is stored as one, under a newer id than the editor holds, and the save no
    // longer asks for files.
    let (store, provider) = served_by(moves());
    let stored = Event {
        id: "S:ev|2".into(),
        ..by_file("cal-a")
    };
    caches(&store, &[stored]);
    tie(&store, "cal-a", "S:ev|2");
    let saved = save(&store, event("S:ev|1", "cal-b"), Some("cal-a")).await;
    assert_eq!(saved.unwrap().id, "moved");
    let asked = provider.asked();
    assert_eq!(asked[0], "move S:ev|1 from cal-a to cal-b", "{asked:?}");
    assert_eq!(tied(&store), both("cal-b moved"));

    // With a change, which mints yet another id.
    let mints = Provider {
        mints: true,
        ..moves()
    };
    let (store, provider) = served_by(mints);
    tie(&store, "cal-a", "ev-1");
    let title = "Mine".to_string();
    let renamed = Event {
        title,
        ..by_file("cal-b")
    };
    let saved = save(&store, renamed, Some("cal-a")).await.unwrap();
    assert_eq!(saved.id, "moved+");
    assert_eq!(provider.asked()[1], "update moved in cal-b");
    assert_eq!(tied(&store), both("cal-b moved+"));

    // It lies there, and could not be read back.
    let unread = Provider {
        unread: true,
        ..moves()
    };
    let (store, _) = served_by(unread);
    tie(&store, "cal-a", "ev-1");
    let failed = save(&store, by_file("cal-b"), Some("cal-a")).await;
    assert!(failed.is_err());
    assert_eq!(tied(&store), both("cal-b moved"));
    assert_eq!(store.heard.take(), heard);

    // The move itself broke off: nobody knows where it lies.
    let lost = Provider {
        lost: &["move"],
        ..moves()
    };
    let (store, _) = served_by(lost);
    tie(&store, "cal-a", "ev-1");
    let failed = save(&store, by_file("cal-b"), Some("cal-a")).await;
    assert!(matches!(failed, Err(Error::Network(_))));
    assert_eq!(tied(&store), both("cal-a ev-1"));
    assert_eq!(store.heard.take(), heard);

    // A provider that moves nothing: created there and deleted here.
    let (store, provider) = served_by(Provider::default());
    save(&store, by_file("cal-b"), Some("cal-a")).await.unwrap();
    assert_eq!(provider.asked().len(), 2);
}

/// A deleted occurrence that came back with the change written after the move waits to be
/// deleted where the series lies now.
#[tokio::test]
async fn a_deletion_left_undone_after_a_move_waits_there() {
    let slot: DateTime<Utc> = "2026-08-10T08:00:00Z".parse().unwrap();
    let (store, _) = served_by(Provider {
        moves: true,
        leaves_back: vec![slot],
        ..Provider::default()
    });
    let series = Event {
        title: "Mine".into(),
        invites_by_file: true,
        recurrence: Some(cal_core::EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: Vec::new(),
        }),
        ..event("ev-1", "cal-b")
    };
    let saved = save(&store, series, Some("cal-a")).await.unwrap();
    assert_eq!(saved.deletions_left, [slot]);
    let listed = store.operations.list().unwrap().changes;
    let left = listed.iter().map(|left| (&*left.list_id, left.occurrence));
    assert_eq!(left.collect::<Vec<_>>(), [("cal-b", Some(slot))]);
}

/// A changed occurrence the provider could only make an event of its own of, without getting
/// to delete it: that waits, and nothing is created again.
#[tokio::test]
async fn an_occurrence_left_beside_its_new_event_waits_to_be_deleted() {
    let slot: DateTime<Utc> = "2026-08-10T08:00:00Z".parse().unwrap();
    let series = Event {
        recurrence: Some(cal_core::EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: Vec::new(),
        }),
        ..event("ev-1", "cal-a")
    };
    let changed = Event {
        start: slot,
        end: slot + chrono::Duration::hours(1),
        ..event(&cal_core::override_id("ev-1", slot), "cal-a")
    };
    let (store, provider) = served_by(Provider {
        leaves_original: true,
        stands: Some(changed.clone()),
        ..Provider::default()
    });
    caches(&store, &[series, changed.clone()]);
    let later = Event {
        start: slot + chrono::Duration::days(7),
        end: slot + chrono::Duration::days(7) + chrono::Duration::hours(1),
        ..changed.clone()
    };
    let edit = EventSave {
        event: later,
        previous_calendar_id: None,
        before: Some(changed.clone()),
        changed_occurrences: Vec::new(),
        may_wait: true,
        kept: None,
    };
    let saved = update_event(&host(&store), edit).await.unwrap();
    let left = saved.original_left_in.unwrap();
    assert_eq!(
        (&*saved.id, left.deletion),
        ("single", OriginalDeletion::Waits)
    );
    // Its provider still has it.
    let there = store
        .cache
        .read_events_by_native(ACC, "cal-a", std::slice::from_ref(&changed.id));
    assert_eq!(there.unwrap().len(), 1);
    let listed = store.operations.list().unwrap().changes;
    let left = listed.iter().map(|left| (&*left.list_id, left.occurrence));
    assert_eq!(left.collect::<Vec<_>>(), [("cal-a", Some(slot))]);

    store
        .operations
        .run(crate::operations::Run::Everything)
        .await;
    let asked = provider.asked();
    // From its series, and nobody is told.
    assert_eq!(asked.last().unwrap(), "skip ev-1 in cal-a on 2026-08-10");
}

/// A series that becomes one of whole days still names its deleted occurrence at the time it
/// had. Where that came back, it stands and waits to be deleted.
#[tokio::test]
async fn a_deletion_left_undone_is_found_by_its_day_once_the_series_has_no_time() {
    let on = |day, hour| {
        let at = chrono::Local.with_ymd_and_hms(2026, 8, day, hour, 0, 0);
        at.unwrap().with_timezone(&Utc)
    };
    let (store, _) = served_by(Provider {
        leaves_back: vec![on(10, 0)],
        ..Provider::default()
    });
    let timed = Event {
        start: on(3, 9),
        end: on(3, 10),
        recurrence: Some(cal_core::EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: vec![on(10, 9)],
        }),
        ..event("ev-1", "cal-a")
    };
    caches(&store, std::slice::from_ref(&timed));
    let of_days = Event {
        all_day: true,
        start: on(3, 0),
        end: on(4, 0),
        ..timed
    };
    let saved = save(&store, of_days, None).await.unwrap();
    assert_eq!(saved.deletions_left, [on(10, 0)]);
    assert!(saved.recurrence.unwrap().exceptions.is_empty());
    let listed = store.operations.list().unwrap().changes;
    let left = listed.iter().map(|left| left.occurrence);
    assert_eq!(left.collect::<Vec<_>>(), [Some(on(10, 0))]);
}

/// What is deleted takes its group and its private reminders along. The provider
/// tells the guests only where you ask, and never those of a meeting invited by
/// file. A skipped occurrence leaves the series, and all that hangs on it, alone.
#[tokio::test]
async fn a_deletion_ends_what_hangs_on_the_event() {
    let (store, provider) = served_by(Provider::default());
    let by_file = Event {
        invites_by_file: true,
        ..event("ev-2", "cal-a")
    };
    caches(&store, &[event("ev-1", "cal-a"), by_file]);
    tie(&store, "cal-a", "ev-1");
    let host = host(&store);
    let at = "2026-08-10T08:00:00Z".parse().unwrap();
    for id in ["ev-1", "ev-2"] {
        let skipped = skip_occurrence(&host, id, at, "cal-a", true, None).await;
        assert_eq!(skipped.unwrap(), None);
        assert_eq!(store.heard.take(), ["written cal-a", "changed"]);
    }
    assert_eq!(tied(&store), both("cal-a ev-1"));
    for id in ["ev-1", "ev-2"] {
        let deleted = delete_event(&host, id, Some("cal-a"), true, false, None).await;
        deleted.unwrap();
        assert_eq!(store.heard.take(), ["written cal-a", "changed"]);
    }
    let asked = [
        "skip ev-1 in cal-a on 2026-08-10, telling",
        "skip ev-2 in cal-a on 2026-08-10",
        "delete ev-1 in cal-a, telling",
        "delete ev-2 in cal-a",
    ];
    assert_eq!(provider.asked(), asked);
    assert_eq!(tied(&store), (vec![], vec![]));
    let told = store.told().await;
    assert!(told[0].starts_with("event_group.dissolved "), "{told:?}");
    assert_eq!(told[1..], ["event_local_reminders.set cal-a ev-1"]);
}

/// A local event is told to the other devices, deleted or with one occurrence less,
/// also where the caller does not name its calendar.
#[tokio::test]
async fn a_local_deletion_and_a_skip_are_told() {
    let store = Store::new();
    let home = local_calendar(&store, "Home");
    let mut series = local_event(&store, &home).await;
    series.recurrence = Some(EventRecurrence {
        rrule: "FREQ=WEEKLY".into(),
        exceptions: Vec::new(),
    });
    let id = store.local.update_event(series).await.unwrap().id;
    let host = host(&store);
    let at: DateTime<Utc> = "2026-08-10T08:00:00Z".parse().unwrap();
    let skipped = skip_occurrence(&host, &id, at, &home, false, None).await;
    assert_eq!(skipped.unwrap(), None, "a local calendar takes it at once");
    let there = store.local.get_event_by_id(&id).unwrap().unwrap();
    assert_eq!(there.recurrence.unwrap().exceptions, [at]);
    delete_event(&host, &id, None, false, false, None)
        .await
        .unwrap();
    assert!(store.local.get_event_by_id(&id).unwrap().is_none());
    let told = [format!("event.updated {id}"), format!("event.deleted {id}")];
    assert_eq!(store.told().await, told);
    assert_eq!(store.heard.take(), ["changed", "changed"]);
    let text = store.log_text().await;
    assert!(text.contains("2026-08-10"), "the skipped day is told");

    // Nothing was written, so nobody hears of it.
    let gone = delete_event(&host, &id, None, false, false, None).await;
    assert!(matches!(gone, Err(Error::NotFound(_))), "{gone:?}");
    assert_eq!(store.heard.take(), [] as [String; 0]);
}

#[path = "event_save/colour_tests.rs"]
mod colour;
#[path = "event_save/detach_tests.rs"]
mod detach;
#[path = "event_save/meetings_tests.rs"]
mod meetings;
#[path = "event_save/split_tests.rs"]
mod split;
