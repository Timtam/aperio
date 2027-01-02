//! Saves and deletions against a server that keeps versions, as CalDAV, Google and
//! Exchange do.

use std::sync::Mutex;

use async_trait::async_trait;
use cal_core::event_diff::EventField;
use cal_core::{
    series_master_id, split_override_id, Calendar, DateRange, EventRecurrence, FreeBusy,
    MovedOccurrence, NewEvent, Reminder, ReminderKind,
};
use chrono::{DateTime, Utc};

use super::*;
use crate::write_fixture::{event, Store};

const ACC: &str = "acc-x";
const CAL: &str = "cal-a";

/// A server that writes only over the version it holds.
#[derive(Default)]
struct Server {
    rows: Mutex<Vec<Event>>,
    /// The versions each write named, in order.
    asked: Mutex<Vec<Option<String>>>,
    /// Somebody changes the event anew before each of this many writes.
    busy_hands: Mutex<u32>,
    /// Its own version is no answer to it (a weak ETag).
    weak: bool,
    /// It never reads one series.
    unread: bool,
    /// It cannot be read just now.
    away: bool,
    /// Its answer to a write names the version from before it.
    unsaid: bool,
}

impl Server {
    fn with(rows: &[Event]) -> Self {
        Self {
            rows: Mutex::new(rows.to_vec()),
            ..Self::default()
        }
    }

    /// Somebody else changes the event `id` there.
    fn change(&self, id: &str, change: impl FnOnce(&mut Event)) {
        let mut rows = self.rows.lock().unwrap();
        let row = rows.iter_mut().find(|row| row.id == id).unwrap();
        change(row);
        row.etag = Some(format!("{}+", row.etag.as_deref().unwrap_or_default()));
    }

    fn row(&self, id: &str) -> Event {
        let rows = self.rows.lock().unwrap();
        rows.iter().find(|row| row.id == id).unwrap().clone()
    }

    fn asked(&self) -> Vec<Option<String>> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    /// Whether a write under `version` goes to the event `id`.
    fn admits(&self, id: &str, version: Option<&String>) -> cal_core::Result<()> {
        self.asked.lock().unwrap().push(version.cloned());
        let mut hands = self.busy_hands.lock().unwrap();
        if *hands > 0 {
            *hands -= 1;
            let title = format!("by hand {hands}");
            self.change(id, |row| row.location = Some(title));
        }
        drop(hands);
        let rows = self.rows.lock().unwrap();
        match rows.iter().find(|row| same_event(&row.id, id)) {
            // The first change of an occurrence is held against its series.
            None if !self.weak && split_override_id(id).unwrap().is_none() => {
                Err(Error::NotFound("not here".into()))
            }
            row => match version {
                Some(_) if self.weak => Err(Error::Conflict("weak".into())),
                Some(seen) if row.and_then(|row| row.etag.as_ref()) != Some(seen) => {
                    Err(Error::Conflict("changed".into()))
                }
                _ => Ok(()),
            },
        }
    }
}

#[async_trait]
impl CalendarFeature for Server {
    async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        Ok(Vec::new())
    }
    async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
        Ok(Vec::new())
    }
    async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
        unreachable!("nothing is created here")
    }
    async fn update_event(&self, event: Event) -> cal_core::Result<Event> {
        self.admits(&event.id, event.etag.as_ref())?;
        let mut rows = self.rows.lock().unwrap();
        let at = rows.iter().position(|row| same_event(&row.id, &event.id));
        let held = at.map(|at| rows.remove(at)).and_then(|row| row.etag);
        let saved = Event {
            etag: Some(format!("{}+", held.as_deref().unwrap_or_default())),
            ..event
        };
        rows.push(saved.as_read());
        Ok(match self.unsaid {
            true => Event {
                etag: held,
                ..saved
            },
            false => saved,
        })
    }
    async fn delete_event(&self, event: &ItemRef, _: bool) -> cal_core::Result<()> {
        self.admits(&event.id, event.version.as_ref())?;
        let mut rows = self.rows.lock().unwrap();
        rows.retain(|row| !same_event(&row.id, &event.id));
        Ok(())
    }
    async fn get_series_rows(&self, series: &Event) -> cal_core::Result<Vec<Event>> {
        if self.unread {
            return Err(Error::Unsupported("reads no single event".into()));
        }
        if self.away {
            return Err(Error::Network("timed out".into()));
        }
        let rows = self.rows.lock().unwrap();
        let of_it = |row: &&Event| same_event(series_master_id(&row.id), &series.id);
        let of_it: Vec<Event> = rows.iter().filter(of_it).cloned().collect();
        if of_it.is_empty() {
            return Err(Error::NotFound("not here".into()));
        }
        Ok(of_it)
    }
    async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
        Ok(Vec::new())
    }
}

/// The event as opened: "Standup", 8 to 9.
fn opened() -> Event {
    Event {
        title: "Standup".into(),
        etag: Some("1".into()),
        ..event("ev-1", CAL)
    }
}

/// Saved over `opened`, as the host saves it.
async fn save_over(
    store: &Store,
    server: &Server,
    edit: Event,
    opened: Option<Event>,
) -> cal_core::Result<Event> {
    save(server, &store.cache, ACC, edit, opened).await
}

async fn delete_seen(store: &Store, server: &Server) -> cal_core::Result<()> {
    delete(server, &store.cache, ACC, CAL, "ev-1", false).await
}

/// What the cache holds of the calendar. Once a test: its account comes with it.
fn caches(store: &Store, rows: &[Event]) {
    store.account_row(ACC, "server");
    let day = |day: &str| day.parse().unwrap();
    let august = DateRange::new(day("2026-08-01T00:00:00Z"), day("2026-08-31T00:00:00Z"));
    let kept = store.cache.replace_calendar_events(ACC, CAL, august, rows);
    assert!(kept.unwrap());
}

fn retitled(event: &Event, title: &str) -> Event {
    Event {
        title: title.into(),
        ..event.clone()
    }
}

/// Somebody else moved the event to another room while the user renamed it: both
/// stand, and the adapter is told that only the title is the user's.
#[tokio::test]
async fn what_somebody_else_changed_stays_beside_what_you_changed() {
    let (store, server) = (Store::new(), Server::with(&[opened()]));
    server.change("ev-1", |row| row.location = Some("Room 2".into()));

    let saved = save_over(&store, &server, retitled(&opened(), "Sync"), Some(opened()));

    let saved = saved.await.unwrap();
    assert_eq!(saved.title, "Sync");
    assert_eq!(server.row("ev-1").title, "Sync");
    assert_eq!(server.row("ev-1").location.as_deref(), Some("Room 2"));
    assert_eq!(server.asked(), [Some("1".into()), Some("1+".into())]);
    let kept = &saved.keep_fields;
    assert!(kept.contains(&EventField::Location), "{kept:?}");
    assert!(!kept.contains(&EventField::Title), "{kept:?}");
}

/// Exchange folds the version into the id, so a changed event comes back under
/// another one. It is the same event all the same, to a save and to a deletion.
#[tokio::test]
async fn an_event_changed_elsewhere_is_known_under_its_new_id() {
    let store = Store::new();
    let opened = Event {
        id: "S:item|1".into(),
        ..opened()
    };
    let changed = || {
        let server = Server::with(std::slice::from_ref(&opened));
        server.change("S:item|1", |row| {
            row.id = "S:item|2".into();
            row.reminders.push(AN_HOUR_BEFORE);
        });
        server
    };

    let server = changed();
    let edit = retitled(&opened, "Sync");
    let saved = save_over(&store, &server, edit, Some(opened.clone())).await;
    assert_eq!(saved.unwrap().id, "S:item|2");
    assert_eq!(server.row("S:item|2").title, "Sync");
    assert_eq!(server.row("S:item|2").reminders, [AN_HOUR_BEFORE]);

    let (store, server) = (Store::new(), changed());
    caches(&store, std::slice::from_ref(&opened));
    let deleted = delete(&server, &store.cache, ACC, CAL, "S:item|1", false).await;
    deleted.unwrap();
    assert!(server.rows.lock().unwrap().is_empty());
}

/// Both renamed it: nothing is written, and the save says so.
#[tokio::test]
async fn the_same_thing_changed_twice_is_refused() {
    let (store, server) = (Store::new(), Server::with(&[opened()]));
    server.change("ev-1", |row| row.title = "Retro".into());

    let saved = save_over(&store, &server, retitled(&opened(), "Sync"), Some(opened()));

    assert!(matches!(saved.await, Err(Error::Conflict(_))));
    assert_eq!(server.row("ev-1").title, "Retro");
    assert_eq!(server.asked().len(), 1);
}

/// A copy of another version is none the edit was made from: it is refused rather
/// than guessed at, as is an event that cannot be read again.
#[tokio::test]
async fn without_the_copy_or_the_read_a_changed_event_is_refused() {
    let store = Store::new();
    let newer = Event {
        etag: Some("1+".into()),
        ..opened()
    };
    for (copy, unread, away) in [
        (None, false, false),
        (Some(newer), false, false),
        (Some(opened()), true, false),
        (Some(opened()), false, true),
    ] {
        let server = Server {
            unread,
            away,
            ..Server::with(&[opened()])
        };
        server.change("ev-1", |row| row.location = Some("Room 2".into()));
        let saved = save_over(&store, &server, retitled(&opened(), "Sync"), copy).await;
        assert!(matches!(saved, Err(Error::Conflict(_))), "{saved:?}");
        assert_eq!(server.row("ev-1").title, "Standup");
    }
}

/// Whoever changes it faster than it can be read and written wins after three
/// tries; two are nothing to tell the user.
#[tokio::test]
async fn an_event_changed_again_and_again_is_tried_three_times() {
    let store = Store::new();
    for (changes, lands) in [(2, true), (3, false)] {
        let server = Server::with(&[opened()]);
        *server.busy_hands.lock().unwrap() = changes;
        let edit = retitled(&opened(), "Sync");
        let saved = save_over(&store, &server, edit, Some(opened())).await;
        assert_eq!(saved.is_ok(), lands, "{changes}: {saved:?}");
        assert_eq!(server.asked().len(), 3);
        assert_eq!(server.row("ev-1").title == "Sync", lands);
        assert!(server.row("ev-1").location.is_some());
    }
}

/// An event deleted meanwhile is said to be gone, not changed.
#[tokio::test]
async fn an_event_that_is_gone_is_said_to_be() {
    let (store, server) = (Store::new(), Server::with(&[]));
    let saved = save_over(&store, &server, retitled(&opened(), "Sync"), Some(opened())).await;
    assert!(matches!(saved, Err(Error::NotFound(_))), "{saved:?}");
}

/// A server that does not know its own version again (a weak ETag no `If-Match`
/// meets) is asked without one, once the event proved to be the one opened.
#[tokio::test]
async fn a_version_the_server_does_not_know_again_is_left_out() {
    let store = Store::new();
    let server = Server {
        weak: true,
        ..Server::with(&[opened()])
    };
    let edit = retitled(&opened(), "Sync");
    save_over(&store, &server, edit, Some(opened()))
        .await
        .unwrap();
    assert_eq!(server.asked(), [Some("1".into()), None]);

    caches(&store, &[server.row("ev-1")]);
    delete_seen(&store, &server).await.unwrap();
    assert_eq!(server.asked(), [Some("1+".into()), None]);
}

/// The calendar is not read back yet, and the user drags the event a second time
/// from the row still on screen: the later drag counts, and the title saved just
/// before stays.
#[tokio::test]
async fn a_second_change_from_the_old_row_goes_over_your_own_first() {
    let (store, server) = (Store::new(), Server::with(&[opened()]));
    let later = |hours: i64, title: &str| {
        let by = chrono::Duration::hours(hours);
        let (start, end) = (opened().start + by, opened().end + by);
        let title = title.into();
        Event {
            title,
            start,
            end,
            ..opened()
        }
    };
    let first = save_over(&store, &server, later(1, "Sync"), Some(opened()));
    first.await.unwrap();
    let second = save_over(&store, &server, later(2, "Standup"), Some(opened()));
    second.await.unwrap();

    let row = server.row("ev-1");
    assert_eq!(
        (row.title.as_str(), row.start),
        ("Sync", later(2, "").start)
    );
    assert_eq!(server.asked(), [Some("1".into()), Some("1+".into())]);

    // Somebody else moved it in between: that is a conflict again.
    server.change("ev-1", |row| row.start = later(5, "").start);
    let third = save_over(&store, &server, later(3, "Standup"), Some(opened())).await;
    assert!(matches!(third, Err(Error::Conflict(_))), "{third:?}");
}

/// Your save took along that somebody else moved the event. You have not seen that: a
/// drag from the old row is no later word on it, and a deletion of what you saw is none
/// of what it became. What they did not touch is still yours to change.
#[tokio::test]
async fn what_your_own_save_took_along_is_still_somebody_elses() {
    let hour = chrono::Duration::hours(1);
    for deletes in [false, true] {
        let (store, server) = (Store::new(), Server::with(&[opened()]));
        caches(&store, &[opened()]);
        server.change("ev-1", |row| row.start += hour * 3);
        let renamed = save_over(&store, &server, retitled(&opened(), "Sync"), Some(opened()));
        renamed.await.unwrap();
        let theirs = server.row("ev-1").start;
        if deletes {
            let deleted = delete_seen(&store, &server).await;
            assert!(matches!(deleted, Err(Error::Conflict(_))), "{deleted:?}");
        } else {
            let mut dragged = opened();
            dragged.start += hour;
            let dragged = save_over(&store, &server, dragged, Some(opened())).await;
            assert!(matches!(dragged, Err(Error::Conflict(_))), "{dragged:?}");
            let again = retitled(&opened(), "Retro");
            let again = save_over(&store, &server, again, Some(opened())).await;
            assert_eq!(again.unwrap().title, "Retro");
        }
        assert_eq!(server.row("ev-1").start, theirs);
    }
}

/// Your last save was made from a copy newer than the one still open: what somebody
/// else changed between the two is no change of yours.
#[tokio::test]
async fn an_older_copy_than_your_save_was_made_from_meets_what_came_between() {
    let hour = chrono::Duration::hours(1);
    let (store, server) = (Store::new(), Server::with(&[opened()]));
    server.change("ev-1", |row| row.start += hour * 3);
    let theirs = server.row("ev-1");
    let renamed = save_over(
        &store,
        &server,
        retitled(&theirs, "Sync"),
        Some(theirs.clone()),
    );
    renamed.await.unwrap();

    let mut dragged = opened();
    dragged.start += hour;
    let dragged = save_over(&store, &server, dragged, Some(opened())).await;
    assert!(matches!(dragged, Err(Error::Conflict(_))), "{dragged:?}");
    assert_eq!(server.row("ev-1").start, theirs.start);
}

/// A server that does not say which version a save left: the next change from the
/// old row meets a version nobody knows, and what stands there is your own.
#[tokio::test]
async fn your_own_save_is_known_again_where_its_answer_named_no_version() {
    let store = Store::new();
    let server = Server {
        unsaid: true,
        ..Server::with(&[opened()])
    };
    for title in ["Sync", "Retro"] {
        let edit = retitled(&opened(), title);
        let saved = save_over(&store, &server, edit, Some(opened())).await;
        saved.unwrap();
        assert_eq!(server.row("ev-1").title, title);
    }

    server.change("ev-1", |row| row.title = "Interview".into());
    let edit = retitled(&opened(), "Sync");
    let third = save_over(&store, &server, edit, Some(opened())).await;
    assert!(matches!(third, Err(Error::Conflict(_))), "{third:?}");
}

const SLOT: &str = "2026-08-10T08:00:00Z";
const AN_HOUR_BEFORE: Reminder = Reminder {
    kind: ReminderKind::Relative { minutes_before: 60 },
    sound: None,
};

fn series(exceptions: &[&str]) -> Event {
    Event {
        recurrence: Some(EventRecurrence::new(
            "FREQ=WEEKLY".into(),
            exceptions
                .iter()
                .map(|slot| slot.parse().unwrap())
                .collect(),
        )),
        ..opened()
    }
}

/// The occurrence of [`SLOT`] as its series has it, under the series' version, as
/// a surface's edit of it carries.
fn shown() -> Event {
    Event {
        etag: Some("1".into()),
        ..crate::reminders::date_of(&series(&[]), SLOT.parse().unwrap())
    }
}

/// The occurrence with a row of its own at its provider.
fn own_row(change: impl FnOnce(&mut Event)) -> Event {
    let mut row = Event {
        etag: Some("7".into()),
        ..shown()
    };
    change(&mut row);
    row
}

/// An occurrence nobody changed on its own has no row, and the version its edit
/// carries is the series': it goes out without one, whether or not its provider can
/// be asked first. So does one whose own row went back to the series meanwhile.
#[tokio::test]
async fn an_occurrence_as_its_series_has_it_names_no_version() {
    let edit = retitled(&shown(), "Sync");
    for (cached, copy, unread) in [
        (true, None, false),
        (false, Some(series(&[])), false),
        (true, None, true),
        (false, None, false),
    ] {
        let store = Store::new();
        if cached {
            caches(&store, &[series(&[])]);
        }
        let server = Server {
            unread,
            ..Server::with(&[series(&[])])
        };
        let saved = save_over(&store, &server, edit.clone(), copy).await;
        saved.unwrap();
        assert_eq!(server.asked(), [None]);
        assert_eq!(server.row(&shown().id).title, "Sync");
    }

    let (store, server) = (Store::new(), Server::with(&[series(&[])]));
    let row = own_row(|_| ());
    let edit = retitled(&row, "Sync");
    let saved = save_over(&store, &server, edit, Some(row)).await;
    saved.unwrap();
    assert_eq!(server.asked(), [Some("7".into()), None]);
}

/// The provider has no version to turn away, so an occurrence is read before its
/// first change: somebody may have given it a row of its own since. What they
/// changed stays, and the same thing changed twice is refused. A provider's
/// `+00:00` names the same slot as `Z`.
#[tokio::test]
async fn an_occurrence_is_read_before_its_first_change() {
    type Change = fn(&mut Event);
    let changes: [(Change, bool); 3] = [
        (|row| row.location = Some("Room 2".into()), true),
        (|row| row.id = row.id.replace('Z', "+00:00"), true),
        (|row| row.title = "Retro".into(), false),
    ];
    for (at, (change, lands)) in changes.into_iter().enumerate() {
        let store = Store::new();
        let server = Server::with(&[series(&[]), own_row(change)]);
        let edit = retitled(&shown(), "Sync");
        let saved = save_over(&store, &server, edit, Some(series(&[]))).await;
        match lands {
            true => {
                assert_eq!(server.asked(), [Some("7".into())], "{at}");
                assert_eq!(saved.unwrap().location, own_row(change).location);
            }
            false => {
                assert!(matches!(saved, Err(Error::Conflict(_))), "{saved:?}");
                assert_eq!(server.asked(), []);
            }
        }
    }
}

/// Whom it invites only its series says. That the last guest went is known once that is read.
#[tokio::test]
async fn the_guests_of_an_occurrence_hear_that_they_are_off_it() {
    let invites = |event: Event| Event {
        attendees: vec!["bob@example.com".into()],
        organizer: Some("toni@example.com".into()),
        ..event
    };
    let (store, meeting) = (Store::new(), invites(series(&[])));
    let server = Server::with(std::slice::from_ref(&meeting));
    let mut edit = Event {
        attendees: Vec::new(),
        send_invitations: true,
        ..invites(shown())
    };
    cal_core::attendee::guard_update(&mut edit, None);
    let saved = save_over(&store, &server, edit, Some(meeting))
        .await
        .unwrap();
    assert!(saved.clear_attendees && saved.send_invitations);

    // It never had any, so nobody is told.
    let (store, server) = (Store::new(), Server::with(&[series(&[])]));
    let mut edit = Event {
        send_invitations: true,
        ..retitled(&shown(), "Sync")
    };
    cal_core::attendee::guard_update(&mut edit, None);
    let saved = save_over(&store, &server, edit, Some(series(&[]))).await;
    assert!(!saved.unwrap().send_invitations);
}

/// The save says where the changed occurrences it knows of go with their series. One that
/// was changed elsewhere since goes along in the same way.
#[tokio::test]
async fn a_series_takes_an_occurrence_along_that_nobody_here_knew() {
    let day = chrono::Duration::days(1);
    let moved = Event {
        start: opened().start + day,
        end: opened().end + day,
        ..series(&[])
    };
    let elsewhere = Event {
        tzid: Some("America/New_York".into()),
        ..moved.clone()
    };
    let cut = Event {
        truncate_tail_overrides: true,
        ..moved.clone()
    };
    let apart = own_row(|row| row.title = "Retro".into());
    let along = MovedOccurrence {
        from: SLOT.parse().unwrap(),
        to: SLOT.parse::<DateTime<Utc>>().unwrap() + day,
    };
    for (edit, known, went) in [
        (moved.clone(), false, Some(vec![along])),
        // The edit would have said so itself.
        (moved, true, Some(vec![])),
        (retitled(&series(&[]), "Sync"), false, Some(vec![])),
        // Its new part has it already.
        (cut, false, Some(vec![])),
        // Where to on another clock only the edit knows.
        (elsewhere, false, None),
    ] {
        let (store, server) = (Store::new(), Server::with(&[series(&[]), apart.clone()]));
        let rows = [series(&[]), apart.clone()];
        caches(&store, if known { &rows } else { &rows[..1] });
        server.change("ev-1", |_| ());
        let saved = save_over(&store, &server, edit, Some(series(&[]))).await;
        let saved = saved.ok().map(|saved| saved.moved_occurrences);
        assert_eq!(saved, went, "{known}");
    }
}

/// Only the edit knows whether it moved the whole series or went on from its second date,
/// where the first is deleted. And where the series stands there already, so do its
/// occurrences: somebody made the same move, or the answer to it got lost.
#[tokio::test]
async fn an_unknown_occurrence_is_not_moved_by_a_guess() {
    let week = chrono::Duration::weeks(1);
    let first = ["2026-08-03T08:00:00Z"];
    let on = |series: Event| Event {
        start: series.start + week,
        end: series.end + week,
        ..series
    };
    let apart = own_row(|row| row.title = "Retro".into());
    let slot = SLOT.parse().unwrap();
    let there = MovedOccurrence {
        from: slot,
        to: slot,
    };
    let longer = Event {
        end: series(&first).end + chrono::Duration::minutes(30),
        ..series(&first)
    };
    for (there, opened, edit, went) in [
        (series(&first), series(&first), on(series(&first)), None),
        (series(&first), series(&first), longer, Some(vec![there])),
        (on(series(&[])), series(&[]), on(series(&[])), Some(vec![])),
    ] {
        let (store, server) = (Store::new(), Server::with(&[there, apart.clone()]));
        caches(&store, std::slice::from_ref(&opened));
        server.change("ev-1", |_| ());
        let saved = save_over(&store, &server, retitled(&edit, "Sync"), Some(opened)).await;
        assert_eq!(saved.ok().map(|saved| saved.moved_occurrences), went);
    }
}

/// Exchange names a changed occurrence among the deleted ones of its series. After the first
/// change of one that is no change of somebody else's.
#[tokio::test]
async fn a_series_can_be_changed_right_after_one_of_its_occurrences() {
    let apart = own_row(|row| row.title = "Retro".into());
    for (known, stands, lands) in [
        (true, true, true),
        (false, true, false),
        (true, false, false),
    ] {
        let there = [series(&[SLOT]), apart.clone()];
        let (store, server) = (
            Store::new(),
            Server::with(&there[..1 + usize::from(stands)]),
        );
        let rows = [series(&[]), apart.clone()];
        caches(&store, if known { &rows } else { &rows[..1] });
        server.change("ev-1", |_| ());
        let daily = Event {
            recurrence: Some(EventRecurrence::new("FREQ=DAILY".into(), Vec::new())),
            ..series(&[])
        };
        let edit = retitled(&daily, "Sync");
        let saved = save_over(&store, &server, edit, Some(series(&[]))).await;
        // Somebody else may have deleted it, also the one known here.
        assert_eq!(saved.is_ok(), lands, "{saved:?}");
    }
}

/// Where the read before it fails, the first change of an occurrence is not written:
/// nobody knows what it would write over.
#[tokio::test]
async fn an_occurrence_that_cannot_be_read_is_not_written() {
    let store = Store::new();
    let theirs = own_row(|row| row.location = Some("Room 2".into()));
    let server = Server {
        away: true,
        ..Server::with(&[series(&[]), theirs])
    };
    let edit = retitled(&shown(), "Sync");
    let saved = save_over(&store, &server, edit, Some(series(&[]))).await;
    assert!(matches!(saved, Err(Error::Network(_))), "{saved:?}");
    assert_eq!(server.asked(), []);
}

/// Opened as its series has it, the occurrence got a row of its own that the cache
/// holds by now: the edit is still laid over that.
#[tokio::test]
async fn an_occurrence_is_laid_over_the_row_it_got_while_open() {
    for (title, lands) in [("Standup", true), ("Retro", false)] {
        let row = own_row(|row| {
            row.location = Some("Room 2".into());
            row.title = title.into();
        });
        let (store, server) = (Store::new(), Server::with(&[series(&[]), row.clone()]));
        let edit = retitled(&shown(), "Sync");
        let saved = save(&server, &store.cache, ACC, edit, [series(&[]), row]).await;
        match lands {
            true => assert_eq!(saved.unwrap().location.as_deref(), Some("Room 2")),
            false => assert!(matches!(saved, Err(Error::Conflict(_))), "{saved:?}"),
        }
    }
}

/// A copy that names no version is none its provider has: an occurrence shown as its
/// series has it is read first, beside such a copy of it too.
#[tokio::test]
async fn a_copy_without_a_version_is_none_its_provider_has() {
    let theirs = own_row(|row| row.location = Some("Room 2".into()));
    let (store, server) = (Store::new(), Server::with(&[series(&[]), theirs]));
    let bare = crate::reminders::date_of(&series(&[]), SLOT.parse().unwrap());
    let edit = retitled(&bare, "Sync");
    let saved = save(&server, &store.cache, ACC, edit, [series(&[]), bare]).await;
    assert_eq!(saved.unwrap().location.as_deref(), Some("Room 2"));
    assert_eq!(server.asked(), [Some("7".into())]);
}

/// The whole series was renamed from here a moment ago, and the view shows the old
/// name still: an occurrence renamed from there is your later word.
#[tokio::test]
async fn an_occurrence_goes_over_your_own_change_of_its_series() {
    let (store, server) = (Store::new(), Server::with(&[series(&[])]));
    caches(&store, &[series(&[])]);
    let whole = retitled(&series(&[]), "Sync");
    let whole = save_over(&store, &server, whole, Some(series(&[]))).await;
    whole.unwrap();
    let edit = retitled(&shown(), "Retro");
    let saved = save_over(&store, &server, edit, Some(series(&[]))).await;
    assert_eq!(saved.unwrap().title, "Retro");
}

/// On a day whose clock change skips its hour an occurrence takes place later
/// (`a-daily-series-across-a-change-at-midnight`), and is there to change.
#[tokio::test]
async fn an_occurrence_in_a_skipped_hour_can_be_changed() {
    let at = |time: &str| -> DateTime<Utc> { time.parse().unwrap() };
    let nightly = Event {
        start: at("2026-08-30T04:30:00Z"),
        end: at("2026-08-30T05:30:00Z"),
        tzid: Some("America/Santiago".into()),
        recurrence: Some(EventRecurrence::new("FREQ=DAILY".into(), Vec::new())),
        ..opened()
    };
    let slot = at("2026-09-06T04:30:00Z");
    assert!(occurrence_at(&nightly, slot).is_some());
    let edit = Event {
        etag: nightly.etag.clone(),
        ..retitled(&crate::reminders::date_of(&nightly, slot), "Sync")
    };
    let store = Store::new();
    store.account_row(ACC, "server");
    let weeks = DateRange::new(at("2026-08-01T00:00:00Z"), at("2026-09-30T00:00:00Z"));
    let rows = [nightly.clone()];
    let kept = store.cache.replace_calendar_events(ACC, CAL, weeks, &rows);
    assert!(kept.unwrap());
    let server = Server::with(&rows);
    let saved = save_over(&store, &server, edit.clone(), Some(nightly.clone())).await;
    assert_eq!(saved.unwrap().title, "Sync");

    // So it is where this app has saved the whole series since, whatever the cache
    // holds of it.
    let (store, server) = (Store::new(), Server::with(&rows));
    let whole = retitled(&nightly, "Retro");
    let whole = save_over(&store, &server, whole, Some(nightly.clone())).await;
    whole.unwrap();
    let saved = save_over(&store, &server, edit.clone(), Some(nightly.clone())).await;
    assert_eq!(saved.unwrap().title, "Sync");

    let skipped = Event {
        recurrence: Some(EventRecurrence::new("FREQ=DAILY".into(), vec![slot])),
        ..nightly.clone()
    };
    let (store, server) = (Store::new(), Server::with(&[skipped]));
    let saved = save_over(&store, &server, edit, Some(nightly)).await;
    assert!(matches!(saved, Err(Error::NotFound(_))), "{saved:?}");
}

/// An occurrence that takes place no more, skipped, called off or with its series
/// moved to another day, is gone: before its first change and after.
#[tokio::test]
async fn an_occurrence_that_takes_place_no_more_is_gone() {
    let mut moved = series(&[]);
    moved.start += chrono::Duration::days(1);
    moved.end += chrono::Duration::days(1);
    let called_off = own_row(|row| {
        row.cancelled = true;
        row.etag = Some("8".into());
    });
    for rows in [
        vec![series(&[SLOT])],
        vec![series(&[]), called_off],
        vec![moved],
    ] {
        for opened in [series(&[]), own_row(|_| ())] {
            let (store, server) = (Store::new(), Server::with(&rows));
            let edit = Event {
                etag: opened.etag.clone(),
                ..retitled(&shown(), "Sync")
            };
            let saved = save_over(&store, &server, edit, Some(opened)).await;
            assert!(matches!(saved, Err(Error::NotFound(_))), "{saved:?}");
        }
    }
}

/// The same where a refresh brought the moved series while the editor was open.
#[tokio::test]
async fn an_occurrence_of_a_series_that_was_moved_meanwhile_is_gone() {
    let mut moved = Event {
        etag: Some("8".into()),
        ..series(&[])
    };
    moved.start += chrono::Duration::days(1);
    moved.end += chrono::Duration::days(1);
    let (store, server) = (Store::new(), Server::with(&[moved.clone()]));
    caches(&store, &[moved]);
    let edit = retitled(&shown(), "Sync");
    let saved = save_over(&store, &server, edit, Some(series(&[]))).await;
    assert!(matches!(saved, Err(Error::NotFound(_))), "{saved:?}");
    assert!(server.asked().is_empty());
}

/// The calendar is not read back yet: the occurrence dragged right after it was
/// renamed keeps its new name.
#[tokio::test]
async fn a_second_change_of_an_occurrence_goes_over_your_own_first() {
    let (store, server) = (Store::new(), Server::with(&[series(&[])]));
    caches(&store, &[series(&[])]);
    let renamed = retitled(&shown(), "Sync");
    save_over(&store, &server, renamed, None).await.unwrap();
    let hour = chrono::Duration::hours(1);
    let dragged = Event {
        start: shown().start + hour,
        end: shown().end + hour,
        ..shown()
    };
    save_over(&store, &server, dragged, None).await.unwrap();

    let row = server.row(&shown().id);
    assert_eq!(
        (row.title.as_str(), row.start),
        ("Sync", shown().start + hour)
    );
    assert_eq!(server.asked(), [None, Some("+".into())]);
}

/// A deletion names the version the cache shows. Where only a reminder changed
/// since, or an occurrence was skipped, it goes on; where the event became another
/// one, it stays and the user is told.
#[tokio::test]
async fn a_deletion_stops_only_where_the_event_became_another_one() {
    let store = Store::new();
    caches(&store, &[series(&[])]);
    type Change = fn(&mut Event);
    let changes: [(Change, bool); 4] = [
        (|row| row.reminders.push(AN_HOUR_BEFORE), true),
        (|row| *row = series(&[SLOT]), true),
        (|row| row.title = "Interview".into(), false),
        (|row| row.start += chrono::Duration::hours(1), false),
    ];
    for (at, (change, goes)) in changes.into_iter().enumerate() {
        let server = Server::with(&[series(&[])]);
        server.change("ev-1", change);
        let deleted = delete_seen(&store, &server).await;
        assert_eq!(deleted.is_ok(), goes, "{at}: {deleted:?}");
        assert_eq!(server.rows.lock().unwrap().is_empty(), goes, "{at}");
        assert_eq!(server.asked()[0].as_deref(), Some("1"), "{at}");
        if !goes {
            assert!(matches!(deleted, Err(Error::Conflict(_))), "{at}");
        }
    }
}

/// What you saved yourself a moment ago is the event you are deleting, though the
/// cache does not show it yet.
#[tokio::test]
async fn a_deletion_right_after_your_own_save_names_what_it_left() {
    let (store, server) = (Store::new(), Server::with(&[opened()]));
    caches(&store, &[opened()]);
    let edit = retitled(&opened(), "Sync");
    save_over(&store, &server, edit, Some(opened()))
        .await
        .unwrap();
    server.asked();

    delete_seen(&store, &server).await.unwrap();

    assert_eq!(server.asked(), [Some("1+".into())]);
    // Somebody deleted it before, and the server says no more than that the version is
    // another.
    let gone = Server {
        weak: true,
        ..Server::with(&[])
    };
    delete_seen(&store, &gone).await.unwrap();
    // Nobody has seen it: it goes as it stands.
    let server = Server::with(&[Event {
        id: "ev-2".into(),
        ..opened()
    }]);
    let unseen = delete(&server, &store.cache, ACC, CAL, "ev-2", false).await;
    unseen.unwrap();
    assert_eq!(server.asked(), [None]);
}
