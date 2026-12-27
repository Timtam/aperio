//! The meeting of an event that is saved takes its title and its time, once the event has
//! arrived.

use cal_core::operation::Hold;
use chrono::Duration;

use super::*;
use crate::operations::PendingWhat;

#[path = "meeting_series_tests.rs"]
mod series;

/// "ev-1" of cal-a, still to come, with the link of a meeting.
fn to_come() -> Event {
    Event {
        start: clock(8),
        end: clock(9),
        ..linked(event("ev-1", "cal-a"))
    }
}

fn clock(hour: u32) -> DateTime<Utc> {
    format!("2099-08-03T{hour:02}:00:00Z").parse().unwrap()
}

/// `event` by another title.
fn titled(event: &Event, title: &str) -> Event {
    Event {
        title: title.into(),
        ..event.clone()
    }
}

/// `event`, moved to that hour.
fn moved(event: &Event, hour: u32) -> Event {
    Event {
        start: clock(hour),
        end: clock(hour + 1),
        ..event.clone()
    }
}

/// `event` with something the meeting has nothing of.
fn noted(event: &Event, note: &str) -> Event {
    Event {
        description: Some(format!("{note}\n\nJoin: {LINK}")),
        ..event.clone()
    }
}

fn busy(_: String) -> VcError {
    let (detail, reach) = (BusyDetail::TooManyRequests, BusyReach::Account);
    VcError::Provider(Error::provider_busy(detail, reach))
}

fn refuses(text: String) -> VcError {
    VcError::Provider(Error::server_refused(403, &text))
}

fn keeping(error: fn(String) -> VcError) -> Rooms {
    Rooms {
        keeps: Some(error),
        ..Rooms::default()
    }
}

impl Office {
    /// `event` has a meeting that was made for it.
    fn with(event: &Event, provider: Provider, rooms: Rooms) -> Self {
        let office = Self::new(provider, rooms);
        caches(&office.store, std::slice::from_ref(event));
        office.bind_as(event, Origin::Made);
        office
    }

    /// Save the event as you do in the app, where it may wait. What the meetings' service was
    /// asked meanwhile.
    async fn saves(&self, event: Event) -> Vec<String> {
        let reads = self.meetings().reads;
        let before = reads.event(&event.id, Some(&event.calendar_id)).unwrap();
        let save = EventSave {
            event,
            previous_calendar_id: None,
            before,
            changed_occurrences: Vec::new(),
            may_wait: true,
            as_kept: false,
        };
        update_event(&host(&self.store), save).await.unwrap();
        self.rooms.asked()
    }

    /// What the meetings' service is asked soon.
    async fn is_asked(&self) -> Vec<String> {
        for _ in 0..250 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            let asked = self.rooms.asked();
            if !asked.is_empty() {
                return asked;
            }
        }
        Vec::new()
    }

    /// The changes of meetings that did not arrive.
    fn changes(&self) -> Vec<PendingChange> {
        let mut changes = self.listed(OperationKind::EditMeeting);
        changes.retain(|change| change.state != OperationState::Landed);
        changes
    }
}

/// The answer to a save was lost. That it arrived is seen only later, and the meeting follows
/// then.
#[tokio::test]
async fn a_meeting_follows_a_save_whose_answer_was_lost() {
    let row = to_come();
    let lost = Provider {
        lost: &["update"],
        ..standing(&row)
    };
    let mut office = Office::with(&row, lost, Rooms::default());
    assert!(office.saves(moved(&row, 10)).await.is_empty());
    office.answers(standing(&moved(&row, 10)));
    office.later().await;
    assert!(office.provider.asked().is_empty());
    office.later().await;
    assert_eq!(office.rooms.asked(), ["change m-9 10:00-11:00"]);
}

/// Only what became different is told, and only once.
#[tokio::test]
async fn a_meeting_takes_the_title_and_the_time_of_its_event() {
    let row = to_come();
    let office = Office::with(&row, Provider::default(), Rooms::default());
    assert!(office.saves(noted(&row, "Agenda")).await.is_empty());
    let review = titled(&row, "Review");
    assert_eq!(office.saves(review.clone()).await, ["change m-9 Review"]);
    assert!(office.saves(noted(&review, "Agenda")).await.is_empty());
    let later = moved(&review, 10);
    assert_eq!(
        office.saves(later.clone()).await,
        ["change m-9 10:00-11:00"]
    );
    assert!(office.saves(later).await.is_empty());
    assert_eq!(office.saves(row).await, ["change m-9 Standup 08:00-09:00"]);
    assert!(office.store.operations.list().unwrap().changes.is_empty());
    assert!(office.news().is_empty());
}

/// Nobody wrote down what the service was told of a meeting from before. It is told all of
/// it once.
#[tokio::test]
async fn a_meeting_from_before_is_told_everything_once() {
    let row = to_come();
    let office = Office::with(&row, Provider::default(), Rooms::default());
    let sql = "UPDATE event_meetings SET said_title = NULL, said_start = NULL, said_end = NULL";
    office.store.db.with_conn(|c| c.execute(sql, [])).unwrap();
    assert_eq!(
        office.saves(noted(&row, "Agenda")).await,
        ["change m-9 Standup 08:00-09:00"]
    );
    assert!(office.saves(row).await.is_empty());
}

/// Its guests are not told of what only its service hears anew, but of what became different.
#[tokio::test]
async fn the_guests_of_a_meeting_from_before_hear_only_of_changes() {
    let row = Event {
        attendees: vec!["ada@example.com".into()],
        ..to_come()
    };
    let asked = [
        (noted(&row, "Agenda"), "change m-9 Standup 08:00-09:00"),
        (moved(&row, 10), "change m-9 Standup 10:00-11:00, telling"),
    ];
    for (event, asked) in asked {
        let office = Office::with(&row, Provider::default(), Rooms::default());
        let sql = "UPDATE event_meetings SET said_title = NULL, said_start = NULL, said_end = NULL";
        office.store.db.with_conn(|c| c.execute(sql, [])).unwrap();
        office.list(["cal-a", "cal-b"].map(calendar));
        assert_eq!(office.saves(event).await, [asked]);
    }
}

/// The guests hear of it once: from the calendar where that can, and else from the service.
#[tokio::test]
async fn a_service_tells_the_guests_what_no_calendar_can() {
    for (can_invite, asked) in [
        (true, "change m-9 10:00-11:00"),
        (false, "change m-9 10:00-11:00, telling"),
    ] {
        let row = Event {
            attendees: vec!["ada@example.com".into()],
            ..to_come()
        };
        let office = Office::with(&row, Provider::default(), Rooms::default());
        let listed = |id| Calendar {
            supports_scheduling: can_invite,
            ..calendar(id)
        };
        office.list(["cal-a", "cal-b"].map(listed));
        assert_eq!(office.saves(moved(&row, 10)).await, [asked]);
    }
}

/// While the event waits, everybody else still has it as it was. So has the meeting.
#[tokio::test]
async fn a_meeting_follows_only_once_its_event_arrived() {
    let row = to_come();
    let provider = Provider {
        unreached: &["update"],
        ..standing(&row)
    };
    let mut office = Office::with(&row, provider, Rooms::default());
    assert!(office.saves(moved(&row, 10)).await.is_empty());
    office.later().await;
    assert!(office.rooms.asked().is_empty());
    assert!(office.changes().is_empty());

    office.answers(standing(&row));
    office.later().await;
    office.later().await;
    assert_eq!(office.rooms.asked(), ["change m-9 10:00-11:00"]);
    let landed = OperationState::Landed;
    let (event, meeting) = (OperationKind::EditEvent, OperationKind::EditMeeting);
    assert_eq!(office.news(), [(event, landed), (meeting, landed)]);
}

/// An event its calendar turns down leaves the meeting as it is.
#[tokio::test]
async fn an_event_that_was_not_saved_moves_no_meeting() {
    let row = to_come();
    for provider in [
        Provider {
            refused: &["update"],
            ..Provider::default()
        },
        Provider {
            lost: &["update"],
            ..Provider::default()
        },
    ] {
        let office = Office::with(&row, provider, Rooms::default());
        save(&office.store, moved(&row, 10), None)
            .await
            .unwrap_err();
        assert!(office.rooms.asked().is_empty());
    }
}

/// The event is saved, its meeting not yet: that waits in the list and names both.
#[tokio::test]
async fn a_meeting_that_cannot_follow_now_waits() {
    let row = to_come();
    let mut office = Office::with(&row, Provider::default(), keeping(busy));
    assert_eq!(
        office.saves(moved(&row, 10)).await,
        ["change m-9 10:00-11:00"]
    );
    let waits = office.changes().remove(0);
    assert_eq!(waits.state, OperationState::Waiting);
    assert_eq!(waits.hold, Some(Hold::Busy));
    assert_eq!(waits.title, "Standup");
    let Some(PendingWhat::Meeting(what)) = waits.what else {
        panic!("{:?}", waits.what);
    };
    assert_eq!(
        (what.before.start, what.before.end),
        (Some(clock(8)), Some(clock(9)))
    );
    let after = what.after.unwrap();
    assert_eq!((after.start, after.end), (Some(clock(10)), Some(clock(11))));

    // It takes what the event has by then.
    office.meets(Rooms::default());
    let review = titled(&moved(&row, 12), "Review");
    assert!(office.saves(review).await.is_empty());
    assert_eq!(office.changes().len(), 1);
    office.later().await;
    assert_eq!(office.rooms.asked(), ["change m-9 Review 12:00-13:00"]);
    assert!(office.changes().is_empty());
    let landed = OperationState::Landed;
    assert_eq!(office.news(), [(OperationKind::EditMeeting, landed)]);
}

/// A change of a meeting that waits for an account whose settings are others now asks before
/// it goes out, and by then it says what the event has become.
#[tokio::test]
async fn a_meeting_of_another_account_asks_with_what_its_event_is_now() {
    let row = to_come();
    let mut office = Office::with(&row, Provider::default(), keeping(busy));
    office.saves(moved(&row, 10)).await;
    office.meets(Rooms::default());
    let sql = "UPDATE write_operations SET made_for = 'another'";
    office.store.db.with_conn(|c| c.execute(sql, [])).unwrap();
    assert!(office.saves(moved(&row, 12)).await.is_empty());
    office.later().await;
    assert!(office.rooms.asked().is_empty());
    let asks = office.changes().remove(0);
    assert_eq!(asks.state, OperationState::Question);
    assert!(office.store.operations.decide(&asks.id, true).unwrap());
    office.later().await;
    assert_eq!(office.rooms.asked(), ["change m-9 12:00-13:00"]);
    assert!(office.changes().is_empty());
}

/// Changed back before the meeting could follow, there is nothing left to follow.
#[tokio::test]
async fn a_change_you_take_back_is_not_sent() {
    let row = to_come();
    let mut office = Office::with(&row, Provider::default(), keeping(busy));
    office.saves(moved(&row, 10)).await;
    office.meets(Rooms::default());
    office.saves(row).await;
    assert!(office.changes().is_empty());
    office.later().await;
    assert!(office.rooms.asked().is_empty());
}

/// What the service turns down is said, and not tried again with every save. Once the event
/// is what the meeting has, there is nothing to say any more.
#[tokio::test]
async fn a_meeting_its_service_does_not_change_is_said_once() {
    for error in [
        refuses as fn(String) -> VcError,
        VcError::NotFound,
        VcError::Unsupported,
    ] {
        let row = to_come();
        let office = Office::with(&row, Provider::default(), keeping(error));
        let later = moved(&row, 10);
        assert_eq!(
            office.saves(later.clone()).await,
            ["change m-9 10:00-11:00"]
        );
        let refused = office.changes().remove(0);
        assert_eq!(refused.state, OperationState::Refused);
        assert!(office.saves(noted(&later, "Agenda")).await.is_empty());
        assert_eq!(office.changes().len(), 1);

        assert_eq!(
            office.saves(titled(&later, "Review")).await,
            ["change m-9 Review 10:00-11:00"]
        );
        assert_eq!(office.changes().len(), 1);
        assert!(office.saves(row).await.is_empty());
        assert!(office.changes().is_empty());
    }
}

/// Discarded, the change leaves the meeting as it is. The next save does not bring it back.
#[tokio::test]
async fn a_change_you_discard_stays_away() {
    for error in [busy as fn(String) -> VcError, refuses] {
        let row = to_come();
        let mut office = Office::with(&row, Provider::default(), keeping(error));
        let later = moved(&row, 10);
        office.saves(later.clone()).await;
        office.discard(OperationKind::EditMeeting);
        office.meets(Rooms::default());
        office.saves(noted(&later, "Agenda")).await;
        office.later().await;
        assert!(office.rooms.asked().is_empty());
        let mut asked = office.saves(titled(&later, "Review")).await;
        office.later().await;
        asked.extend(office.rooms.asked());
        assert_eq!(asked, ["change m-9 Review"]);
    }
}

/// The meeting goes with its event, whatever it was still to take from that.
#[tokio::test]
async fn a_deletion_takes_the_place_of_a_change_that_waits() {
    let row = to_come();
    let mut office = Office::with(&row, Provider::default(), keeping(busy));
    let later = moved(&row, 10);
    office.saves(later.clone()).await;
    let meetings = office.meetings();
    let deleted = meetings.delete_event("ev-1", Some("cal-a"), false, true, true);
    deleted.await.unwrap();
    assert!(office.changes().is_empty());
    office.meets(Rooms::default());
    office.later().await;
    assert_eq!(office.rooms.asked(), ["drop m-9"]);
    assert!(office.bound().is_empty());
}

/// Taken out of its event, the meeting has nothing to take from it any more.
#[tokio::test]
async fn a_meeting_you_removed_follows_nobody() {
    let row = to_come();
    let mut office = Office::with(&row, Provider::default(), keeping(busy));
    let later = moved(&row, 10);
    office.saves(later.clone()).await;
    office.meets(Rooms::default());
    office.detach("ev-1", "cal-a").await.unwrap();
    office.rooms.asked();
    office.later().await;
    assert!(office.rooms.asked().is_empty());
    assert!(office.store.operations.list().unwrap().changes.is_empty());
}

/// A room stays what it is, and a meeting two events carry the link of follows the one it was
/// made for, or none.
#[tokio::test]
async fn a_meeting_follows_the_one_event_it_belongs_to() {
    let row = to_come();
    let other = Event {
        id: "copy".into(),
        calendar_id: "cal-b".into(),
        ..to_come()
    };
    let (made, adopted, room) = (Origin::Made, Origin::Adopted, Origin::Room);
    for (origin, others, follows) in [
        (made, None, true),
        (made, Some(adopted), true),
        (adopted, None, true),
        (adopted, Some(adopted), false),
        (adopted, Some(made), false),
        (room, None, false),
    ] {
        let office = Office::new(Provider::default(), Rooms::default());
        caches(&office.store, std::slice::from_ref(&row));
        fill(&office.store.cache, "cal-b", std::slice::from_ref(&other));
        office.bind_as(&row, origin);
        if let Some(others) = others {
            office.bind_as(&other, others);
        }
        let asked = office.saves(moved(&row, 10)).await;
        assert_eq!(!asked.is_empty(), follows, "{origin:?} {others:?}");
    }
}

/// The guests of an event that has begun are there, and somebody else's is not yours to move.
#[tokio::test]
async fn an_event_that_has_begun_moves_no_meeting() {
    let now = Utc::now();
    let begun = Event {
        start: now - Duration::minutes(15),
        end: now + Duration::minutes(45),
        ..linked(event("ev-1", "cal-a"))
    };
    let theirs = Event {
        organized_elsewhere: true,
        ..to_come()
    };
    for row in [begun, theirs] {
        let office = Office::with(&row, Provider::default(), Rooms::default());
        assert!(office.saves(titled(&row, "Review")).await.is_empty());
        assert!(office.store.operations.list().unwrap().changes.is_empty());
    }
}

/// The event began while its meeting waited to follow: that comes too late.
#[tokio::test]
async fn a_meeting_that_waited_too_long_stays_as_it_is() {
    let row = to_come();
    let mut office = Office::with(&row, Provider::default(), keeping(busy));
    office.saves(moved(&row, 10)).await;
    let sql = "UPDATE write_operations SET target_json = replace(target_json, '2099-', '2020-')";
    let changed = office.store.db.with_conn(|c| c.execute(sql, []));
    assert_eq!(changed.unwrap(), 1);
    office.meets(Rooms::default());
    office.later().await;
    assert!(office.rooms.asked().is_empty());
    assert!(office.changes().is_empty());

    // What it was told is known all the same.
    assert_eq!(office.saves(row).await, [""; 0]);
}

/// What waits for the meeting is what its event is no more, once that begins at another time.
#[tokio::test]
async fn an_event_that_begins_takes_back_what_waited_for_its_meeting() {
    let row = to_come();
    let mut office = Office::with(&row, Provider::default(), keeping(busy));
    office.saves(moved(&row, 10)).await;
    assert_eq!(office.changes().len(), 1);
    let now = Utc::now();
    let begun = Event {
        start: now - Duration::minutes(15),
        end: now + Duration::minutes(45),
        ..row
    };
    office.saves(begun).await;
    assert!(office.changes().is_empty());
    office.meets(Rooms::default());
    office.later().await;
    assert!(office.rooms.asked().is_empty());
}

/// The answer to a change was lost, and it is too late to ask again. The service may have it
/// all the same, so it is told everything as soon as there is something to tell.
#[tokio::test]
async fn a_change_that_may_have_arrived_is_set_right() {
    let row = to_come();
    let lost = |_| VcError::Provider(Error::Network("timed out".into()));
    let mut office = Office::with(&row, Provider::default(), keeping(lost));
    office.saves(moved(&row, 10)).await;
    let sql = "UPDATE write_operations SET target_json = replace(target_json, '2099-', '2020-')";
    office.store.db.with_conn(|c| c.execute(sql, [])).unwrap();
    office.meets(Rooms::default());
    office.later().await;
    assert!(office.rooms.asked().is_empty());
    assert!(office.changes().is_empty());
    assert_eq!(office.saves(row).await, ["change m-9 Standup 08:00-09:00"]);
}

/// An event that moves to another calendar takes its meeting along, with what you changed.
#[tokio::test]
async fn a_meeting_follows_into_another_calendar() {
    let row = to_come();
    let office = Office::with(&row, standing(&row), Rooms::default());
    let there = Event {
        calendar_id: "cal-b".into(),
        ..titled(&row, "Review")
    };
    let saved = save(&office.store, there, Some("cal-a")).await.unwrap();
    assert_eq!(office.rooms.asked(), ["change m-9 Review"]);
    assert_eq!(office.bound(), [saved.id]);
}

/// A new event may be changed while it waits, after its meeting was made. That follows once
/// the event is there.
#[tokio::test]
async fn a_meeting_follows_a_new_event_that_waited() {
    let provider = Provider {
        unreached: &["create"],
        ..Provider::default()
    };
    let mut office = Office::new(provider, Rooms::default());
    let row = office.new_that_waits(to_come()).await;
    assert!(office.saves(moved(&row, 10)).await.is_empty());
    office.later().await;
    assert!(office.rooms.asked().is_empty());

    let made = Event {
        id: "made".into(),
        ..moved(&to_come(), 10)
    };
    office.answers(standing(&made));
    office.later().await;
    assert_eq!(office.provider.asked(), ["create Standup in cal-a, 0 rows"]);
    office.later().await;
    assert_eq!(office.rooms.asked(), ["change m-9 10:00-11:00"]);
    assert_eq!(office.bound(), ["made"]);
}

/// A view that reads the calendar may find the new event standing before anybody else does.
/// The meeting takes what became of that all the same, and once.
#[tokio::test]
async fn a_new_event_a_view_finds_takes_its_meeting_along() {
    let away = Provider {
        unreached: &["create"],
        ..Provider::default()
    };
    let mut office = Office::new(away, Rooms::default());
    let row = office.new_that_waits(to_come()).await;
    office.saves(moved(&row, 10)).await;
    let made = Event {
        id: "made".into(),
        ..moved(&to_come(), 10)
    };
    office.answers(standing(&made));
    office.later().await;
    let operations = &office.store.operations;
    office.coord.set_operations(operations.clone());
    let runner = tokio::spawn(operations.clone().keep_running());
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    office.rooms.asked();
    // As before anybody looked what became of it, and the run has nothing to do.
    let unseen = [
        "DELETE FROM write_operations WHERE kind = 'meeting.edit'".to_owned(),
        format!(
            "UPDATE event_meetings SET event_id = '{}', said_title = 'Before'",
            row.id
        ),
    ];
    for sql in unseen {
        office.store.db.with_conn(|c| c.execute(&sql, [])).unwrap();
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(office.rooms.asked().is_empty());

    let day = |day: &str| day.parse().unwrap();
    let august = DateRange::new(day("2099-08-01T00:00:00Z"), day("2099-08-31T00:00:00Z"));
    office
        .meetings()
        .reads
        .events("cal-a", august)
        .await
        .unwrap();
    let asked = office.is_asked().await;
    runner.abort();
    assert_eq!(asked, ["change m-9 Standup"]);
    assert_eq!(office.bound(), ["made"]);
}

/// The new event stands, but is not at hand to look at. Its meeting takes what became of it
/// as soon as it is.
#[tokio::test]
async fn a_new_event_that_is_not_at_hand_takes_its_meeting_along_later() {
    let row = to_come();
    let office = Office::with(&row, Provider::default(), Rooms::default());
    let sets = |sql: &str| office.store.db.with_conn(|c| c.execute(sql, [])).unwrap();
    sets("UPDATE event_meetings SET came = 1, said_title = 'Before'");
    sets("UPDATE cache_events SET calendar_id = 'away'");
    let runner = tokio::spawn(office.store.operations.clone().keep_running());
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(office.rooms.asked().is_empty());

    sets("UPDATE cache_events SET calendar_id = 'cal-a'");
    office.store.operations.look_again();
    let asked = office.is_asked().await;
    runner.abort();
    assert_eq!(asked, ["change m-9 Standup"]);
}
