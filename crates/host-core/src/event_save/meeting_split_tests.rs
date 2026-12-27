//! Both parts of a series you split keep its meeting. That stays one series at its service,
//! and goes over to the new part once the old one has no date left.

use cal_core::NewEvent;
use rusqlite::Connection;

use super::*;
use crate::event_save::split::{split_series, SeriesSplit, SeriesSplitOutcome};
use crate::meeting_successors::{falls_out, next_of_each, passes_on};

/// What [`mondays`] repeats by once it is split ahead of 17 August.
pub(super) const TWICE: &str = "FREQ=WEEKLY;UNTIL=20990816T235959Z";
const ENDED: &str = "FREQ=WEEKLY;INTERVAL=1;BYDAY=MO;UNTIL=20990816T235959Z";

/// The new part of `series`, from `start` on and for two hours each time.
pub(super) fn goes_on(series: &Event, start: DateTime<Utc>) -> NewEvent {
    NewEvent {
        start,
        end: start + Duration::hours(2),
        location: series.location.clone(),
        description: series.description.clone(),
        recurrence: series.recurrence.clone(),
        ..new_event("Standup")
    }
}

fn split(opened: &Event, head_rule: &str, tail: NewEvent) -> SeriesSplit {
    SeriesSplit {
        opened: opened.clone(),
        head_rule: head_rule.into(),
        cut_at: tail.start,
        tells: false,
        tail: EventCreate {
            calendar_id: opened.calendar_id.clone(),
            event: tail,
            use_calendar_defaults: false,
            may_wait: true,
            asked: Asked::default(),
        },
        private_reminders: None,
        kept: None,
    }
}

/// [`mondays`], which have taken place since August of 2026.
fn mondays_by_now(of: &Event) -> Event {
    let start: DateTime<Utc> = "2026-08-03T08:00:00Z".parse().unwrap();
    Event {
        start,
        end: start + Duration::hours(1),
        ..of.clone()
    }
}

/// A series of this device like `like`, whose meeting was made for it.
async fn at_home(office: &Office, like: Event) -> Event {
    let home = local_calendar(&office.store, "Home");
    let made = local_event(&office.store, &home).await;
    let series = Event {
        id: made.id,
        calendar_id: home,
        etag: made.etag,
        ..like
    };
    let series = office.store.local.update_event(series).await.unwrap();
    office.bind_as(&series, Origin::Made);
    series
}

impl Office {
    /// Split the series at a time ahead of `start`. Both parts.
    async fn splits(&self, series: &Event, head: &str, start: DateTime<Utc>) -> (Event, Event) {
        let split = split(series, head, goes_on(series, start));
        let done = split_series(&host(&self.store), split).await.unwrap();
        let SeriesSplitOutcome::Done { head, tail } = done else {
            panic!("it is split")
        };
        (*head, *tail)
    }

    /// Delete the event, and leave the meeting.
    async fn deletes(&self, event: &Event) {
        let calendar = Some(event.calendar_id.as_str());
        let host = host(&self.store);
        let gone = delete_event(&host, &event.id, calendar, false, true, None).await;
        gone.unwrap();
    }

    /// The events that take over a meeting later.
    fn next(&self) -> Vec<String> {
        let ids = |c: &Connection| -> rusqlite::Result<Vec<String>> {
            let mut stmt =
                c.prepare("SELECT event_id FROM meeting_successors ORDER BY starts_at")?;
            let ids = stmt.query_map([], |row| row.get(0))?;
            ids.collect()
        };
        self.store.db.with_read_conn(ids).unwrap()
    }
}

/// The old part has dates to come: its service keeps the series it has. What you change of
/// the old part, it is told all the same.
#[tokio::test]
async fn a_meeting_stays_whole_while_the_old_part_has_dates() {
    let series = mondays();
    let office = Office::with(&series, standing(&series), Rooms::default());
    assert_eq!(office.skips(24).await, ["change m-9, not on 08-24"]);
    let series = office.row("ev-1");
    let (head, tail) = office.splits(&series, TWICE, date(17)).await;
    assert!(office.rooms.asked().is_empty());
    assert_eq!(office.bound(), ["ev-1"]);
    assert_eq!(office.next(), [tail.id.as_str()]);

    let renamed = office.saves(titled(&head, "Review")).await;
    assert_eq!(renamed, ["change m-9 Review"]);
    assert_eq!(office.skips(10).await, ["change m-9, not on 08-10"]);
    // The rule is the one of both, and so is what is different behind the end of the old
    // part.
    let anew = format!("change m-9 10:00-11:00 {WEEKLY}, not on 08-10, not on 08-24");
    let head = moved_to_ten(&office.row("ev-1"));
    assert_eq!(office.saves(head).await, [anew]);
    // What you change of the new part has to wait for its turn.
    assert!(office.saves(titled(&tail, "Planning")).await.is_empty());
    assert!(office.hears().await.is_empty());
}

/// All dates that are left are the new part's: the meeting is that one's at once.
#[tokio::test]
async fn a_meeting_goes_over_to_the_part_that_has_dates_left() {
    let series = mondays_by_now(&mondays());
    let office = Office::with(&series, standing(&series), Rooms::default());
    let from = series.start + Duration::days(7);
    let until = "FREQ=WEEKLY;UNTIL=20260809T235959Z";
    let (_, tail) = office.splits(&series, until, from).await;
    assert_eq!(
        office.rooms.asked(),
        [format!("change m-9 08:00-10:00 {WEEKLY}")]
    );
    assert_eq!(office.bound(), [tail.id.as_str()]);
    assert!(office.next().is_empty());
    assert_eq!(
        office.saves(titled(&tail, "Review")).await,
        ["change m-9 Review"]
    );
}

/// The new part is deleted, or meets elsewhere, also where that is only read from its
/// calendar: the meeting ends with the old one then.
#[tokio::test]
async fn a_meeting_ends_with_the_old_part_where_the_new_one_goes() {
    for goes in ["deleted", "saved elsewhere", "read elsewhere"] {
        let office = Office::new(Provider::default(), Rooms::default());
        let series = at_home(&office, mondays()).await;
        let (_, tail) = office.splits(&series, TWICE, date(17)).await;
        assert!(office.hears().await.is_empty());
        let elsewhere = Event {
            location: Some("Room 1".into()),
            description: None,
            ..tail.clone()
        };
        match goes {
            "deleted" => office.deletes(&tail).await,
            "saved elsewhere" => drop(office.saves(elsewhere).await),
            _ => drop(office.store.local.update_event(elsewhere).await.unwrap()),
        }
        assert_eq!(
            office.hears().await,
            [format!("change m-9 08:00-09:00 {ENDED}")],
            "{goes}"
        );
        assert!(office.next().is_empty());
        assert_eq!(office.bound(), [series.id.as_str()]);
    }
}

/// The old part is deleted without its meeting, which is the next one's from there on. Of
/// several it is the first.
#[tokio::test]
async fn a_meeting_goes_over_where_the_old_part_is_deleted() {
    let office = Office::new(Provider::default(), Rooms::default());
    let series = at_home(&office, mondays()).await;
    let (head, second) = office.splits(&series, TWICE, date(17)).await;
    let until = "FREQ=WEEKLY;UNTIL=20990823T235959Z";
    let (second, third) = office.splits(&second, until, date(24)).await;
    assert_eq!(office.next(), [second.id.as_str(), third.id.as_str()]);
    assert!(office.rooms.asked().is_empty());

    office.deletes(&head).await;
    assert_eq!(office.bound(), [second.id.as_str()]);
    // Its rule is still the one of all that come after it.
    assert_eq!(
        office.hears().await,
        [format!("change m-9 08:00-10:00 {WEEKLY}")]
    );
    office.deletes(&second).await;
    assert_eq!(office.bound(), [third.id.as_str()]);
    assert!(office.next().is_empty());
    assert_eq!(
        office.hears().await,
        [format!("change m-9 08:00-10:00 {WEEKLY}")]
    );
}

/// The old one could not be ended, so the new one is taken back: nothing is left of it.
#[tokio::test]
async fn a_split_that_is_taken_back_leaves_the_meeting_alone() {
    let series = mondays();
    let provider = Provider {
        refused: &["update"],
        ..standing(&series)
    };
    let office = Office::with(&series, provider, Rooms::default());
    let split = split(&series, TWICE, goes_on(&series, date(17)));
    let outcome = split_series(&host(&office.store), split).await.unwrap();
    assert!(matches!(outcome, SeriesSplitOutcome::TakenBack { .. }));
    assert!(office.next().is_empty());
    assert!(office.rooms.asked().is_empty());
    assert_eq!(office.bound(), ["ev-1"]);
}

/// The new one was turned away, so nothing is to take over the meeting.
#[tokio::test]
async fn a_new_part_that_is_turned_away_takes_over_no_meeting() {
    let series = mondays();
    let provider = Provider {
        refused: &["create"],
        ..standing(&series)
    };
    let office = Office::with(&series, provider, Rooms::default());
    let split = split(&series, TWICE, goes_on(&series, date(17)));
    split_series(&host(&office.store), split).await.unwrap_err();
    assert!(office.next().is_empty());
    assert!(office.hears().await.is_empty());
    assert_eq!(office.bound(), ["ev-1"]);
}

/// The new part meets elsewhere from the start: the meeting ends with the old one.
#[tokio::test]
async fn a_meeting_ends_where_the_new_part_is_without_it() {
    let series = mondays();
    let office = Office::with(&series, standing(&series), Rooms::default());
    let tail = NewEvent {
        location: None,
        description: None,
        ..goes_on(&series, date(17))
    };
    let split = split(&series, TWICE, tail);
    let done = split_series(&host(&office.store), split).await.unwrap();
    assert!(matches!(done, SeriesSplitOutcome::Done { .. }));
    assert_eq!(
        office.rooms.asked(),
        [format!("change m-9 08:00-09:00 {ENDED}")]
    );
    assert!(office.next().is_empty());
}

/// The new part goes into another calendar meanwhile, and gets another id there.
#[tokio::test]
async fn a_new_part_that_moves_takes_over_all_the_same() {
    let office = Office::new(Provider::default(), Rooms::default());
    let series = at_home(&office, mondays()).await;
    let (head, tail) = office.splits(&series, TWICE, date(17)).await;
    let there = Event {
        calendar_id: "cal-a".into(),
        ..tail.clone()
    };
    let moved = save(&office.store, there, Some(&tail.calendar_id))
        .await
        .unwrap();
    assert_ne!(moved.id, tail.id);
    assert_eq!(office.next(), [moved.id.as_str()]);
    office.deletes(&head).await;
    assert_eq!(office.bound(), [moved.id.as_str()]);
    assert!(office.next().is_empty());
}

/// The new part was given the meeting by hand while it still was the old one's.
#[tokio::test]
async fn a_meeting_goes_over_to_a_part_that_was_given_it() {
    let office = Office::new(standing(&mondays()), Rooms::default());
    let series = at_home(&office, mondays()).await;
    let (head, tail) = office.splits(&series, TWICE, date(17)).await;
    office.bind_as(&tail, Origin::Adopted);
    assert_eq!(office.bound().len(), 2);

    office.deletes(&head).await;
    assert_eq!(office.bound(), [tail.id.as_str()]);
    assert!(office.next().is_empty());
    // It goes with that as it went with the other one.
    let made = "SELECT origin FROM event_meetings";
    let origin = |c: &Connection| c.query_row(made, [], |row| row.get::<_, String>(0));
    assert_eq!(office.store.db.with_read_conn(origin).unwrap(), "made");
    assert_eq!(
        office.hears().await,
        [format!("change m-9 08:00-10:00 {WEEKLY}")]
    );
}

/// Only the new part has the meeting any more, by hand: it takes it over from nobody.
#[tokio::test]
async fn a_part_that_has_the_meeting_alone_does_not_wait_for_it() {
    let office = Office::new(standing(&mondays()), Rooms::default());
    let series = at_home(&office, mondays()).await;
    let (head, tail) = office.splits(&series, TWICE, date(17)).await;
    office.bind_as(&tail, Origin::Adopted);
    let shared = office.store.db.shared();
    MeetingsRepo::new(&shared).unbind(&head.id).unwrap();
    let next = office.store.db.with_read_conn(next_of_each).unwrap();
    assert!(next.is_empty());
}

/// The last date of the old part takes place right now. Its service may take nothing before
/// that is over.
#[tokio::test]
async fn a_meeting_that_takes_place_does_not_go_over_yet() {
    let start = DateTime::from_timestamp(Utc::now().timestamp(), 0).unwrap();
    let series = mondays();
    let series = Event {
        start: start - Duration::minutes(30),
        end: start + Duration::minutes(30),
        ..series
    };
    let office = Office::with(&series, standing(&series), Rooms::default());
    let until = (start + Duration::days(1)).format("FREQ=WEEKLY;UNTIL=%Y%m%dT%H%M%SZ");
    let from = series.start + Duration::days(7);
    let (_, tail) = office.splits(&series, &until.to_string(), from).await;
    assert_eq!(office.bound(), ["ev-1"]);
    assert_eq!(office.next(), [tail.id.as_str()]);
    assert!(office.rooms.asked().is_empty());
}

/// Two parts came to their end since anybody looked.
#[tokio::test]
async fn a_meeting_goes_on_to_the_part_after_the_next() {
    let office = Office::new(Provider::default(), Rooms::default());
    let series = at_home(&office, mondays()).await;
    let (head, second) = office.splits(&series, TWICE, date(17)).await;
    let until = "FREQ=WEEKLY;UNTIL=20990823T235959Z";
    let (second, third) = office.splits(&second, until, date(24)).await;
    for part in [second, head] {
        let over = mondays_by_now(&part);
        let over = repeating(&over, "FREQ=WEEKLY;UNTIL=20260809T235959Z");
        office.store.local.update_event(over).await.unwrap();
    }
    assert_eq!(
        office.hears().await,
        [format!("change m-9 08:00-10:00 {WEEKLY}")]
    );
    assert_eq!(office.bound(), [third.id.as_str()]);
    assert!(office.next().is_empty());
}

/// Who takes over a meeting is read first and written down later. In between it can have
/// been settled.
#[tokio::test]
async fn what_was_settled_meanwhile_is_not_settled_again() {
    let split = || async {
        let office = Office::new(Provider::default(), Rooms::default());
        let series = at_home(&office, mondays()).await;
        let (head, tail) = office.splits(&series, TWICE, date(17)).await;
        let next = office.store.db.with_read_conn(next_of_each).unwrap();
        (office, head, tail, next.into_iter().next().unwrap())
    };
    let (office, head, tail, next) = split().await;
    office.deletes(&tail).await;
    let passed = office.store.db.with_conn(|c| passes_on(c, &next));
    passed.unwrap();
    assert_eq!(office.bound(), [head.id.as_str()]);

    let (office, head, tail, next) = split().await;
    office.deletes(&head).await;
    office.hears().await;
    let fell = office.store.db.with_conn(|c| falls_out(c, &next));
    fell.unwrap();
    let marked = "SELECT count(*) FROM event_meetings WHERE came IS NOT NULL";
    let marked = |c: &Connection| c.query_row(marked, [], |row| row.get::<_, i64>(0));
    assert_eq!(office.store.db.with_read_conn(marked).unwrap(), 0);
    assert_eq!(office.bound(), [tail.id.as_str()]);
}

/// The new part waits for the meeting, so it stays, whatever was asked for before the series
/// was split.
#[tokio::test]
async fn a_meeting_the_new_part_waits_for_does_not_go_with_the_old_one() {
    let office = Office::new(Provider::default(), Rooms::default());
    let series = at_home(&office, mondays()).await;
    let (head, tail) = office.splits(&series, TWICE, date(17)).await;
    let calendar = Some(head.calendar_id.as_str());
    let meetings = office.meetings();
    let gone = meetings.delete_event(&head.id, calendar, false, true, true);
    gone.await.unwrap();
    assert!(office.rooms.asked().is_empty());
    assert_eq!(office.bound(), [tail.id.as_str()]);
}

/// The calendar of the new part gave it another id since the series was split, as Exchange
/// does with each change. And nobody wrote down what the service was told of the old one.
#[tokio::test]
async fn a_new_part_with_a_newer_version_is_known_again() {
    let office = Office::new(Provider::default(), Rooms::default());
    let series = at_home(&office, mondays()).await;
    let (head, tail) = office.splits(&series, TWICE, date(17)).await;
    let there = |c: &Connection| {
        c.execute(
            "UPDATE meeting_successors SET calendar_id = 'cal-a', event_id = 'M:tail|1'",
            [],
        )?;
        c.execute(
            "UPDATE event_meetings SET said_title = NULL, said_start = NULL",
            [],
        )
    };
    office.store.db.with_conn(there).unwrap();
    let newer = Event {
        id: "M:tail|2".into(),
        title: "Review".into(),
        calendar_id: "cal-a".into(),
        ..tail
    };
    caches(&office.store, std::slice::from_ref(&newer));
    office.deletes(&head).await;
    assert_eq!(office.bound(), ["M:tail|1"]);
    assert_eq!(
        office.hears().await,
        [format!("change m-9 Review 08:00-10:00 {WEEKLY}")]
    );
    let own = office.own().remove(0);
    let known = (own.event_id, own.title, own.starts_at);
    let is = (newer.id, newer.title, newer.start.to_rfc3339());
    assert_eq!(known, is);
}

/// The meeting is not offered for deletion with the old part while the new one is to take
/// it over. It is with the new one, although the old one names it for good.
#[tokio::test]
async fn a_meeting_is_deleted_with_the_last_part() {
    let offered = |office: &Office, event: &Event| {
        let place = at(&event.id, &event.calendar_id);
        office.meetings().before_deletion(&place).unwrap().is_some()
    };
    let series = mondays();
    let office = Office::with(&series, standing(&series), Rooms::default());
    assert!(offered(&office, &series));
    let (head, tail) = office.splits(&series, TWICE, date(17)).await;
    assert!(!offered(&office, &head));
    // Now it is the old part's alone.
    office
        .saves(Event {
            location: None,
            description: None,
            ..tail
        })
        .await;
    assert!(offered(&office, &head));

    let series = mondays_by_now(&mondays());
    let office = Office::with(&series, standing(&series), Rooms::default());
    let from = series.start + Duration::days(7);
    let until = "FREQ=WEEKLY;UNTIL=20260809T235959Z";
    let (head, tail) = office.splits(&series, until, from).await;
    caches(&office.store, &[head.clone(), tail.clone()]);
    assert!(offered(&office, &tail));
    assert!(!offered(&office, &head));
}

/// A calendar is deleted, and one of the parts was in it.
#[tokio::test]
async fn a_meeting_outlives_the_calendar_of_the_old_part() {
    for of_the_old in [true, false] {
        let office = Office::new(Provider::default(), Rooms::default());
        let series = at_home(&office, mondays()).await;
        let (head, tail) = office.splits(&series, TWICE, date(17)).await;
        let there = Event {
            calendar_id: "cal-a".into(),
            ..tail.clone()
        };
        let moved = save(&office.store, there, Some(&tail.calendar_id)).await;
        let moved = moved.unwrap();
        let (deleted, left) = match of_the_old {
            true => (&head, &moved),
            false => (&moved, &head),
        };
        let host = host(&office.store);
        host.links().forget_calendar(&deleted.calendar_id);
        assert_eq!(office.bound(), [left.id.as_str()]);
        assert!(office.next().is_empty());
        if !of_the_old {
            assert_eq!(
                office.hears().await,
                [format!("change m-9 08:00-09:00 {ENDED}")]
            );
        }
    }
}

/// The new part meets elsewhere by the time it is its turn.
#[tokio::test]
async fn a_meeting_stays_with_the_old_part_where_the_new_one_has_another() {
    let office = Office::new(standing(&mondays()), Rooms::default());
    let series = at_home(&office, mondays()).await;
    let (head, tail) = office.splits(&series, TWICE, date(17)).await;
    let other = |c: &Connection| {
        c.execute(
            "INSERT INTO event_meetings
                    (event_id, calendar_id, account_id, meeting_id, join_url, title, starts_at,
                     created_at, origin)
             SELECT ?1, calendar_id, account_id, 'm-10', join_url, title, starts_at, created_at,
                    'made'
               FROM event_meetings",
            [&tail.id],
        )
    };
    assert_eq!(office.store.db.with_conn(other).unwrap(), 1);

    office.deletes(&head).await;
    assert!(office.next().is_empty());
    let whose = "SELECT meeting_id FROM event_meetings WHERE event_id = ?1";
    let meeting = |c: &Connection| c.query_row(whose, [&tail.id], |row| row.get::<_, String>(0));
    assert_eq!(office.store.db.with_read_conn(meeting).unwrap(), "m-10");
}
