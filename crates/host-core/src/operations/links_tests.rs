//! What is tied to a new event stays on this device until its provider has it, and goes
//! along to it then.

use cal_core::operation::is_own_name;
use cal_core::override_id;

use super::new_events::new;
use super::*;
use crate::event_links::EventLinks;
use crate::event_reminders::EventRemindersRepo;
use crate::meetings::MeetingsRepo;
use crate::overrides::OverridesRepo;

fn member(calendar: &str, event: &str) -> NewMember {
    NewMember {
        calendar_id: calendar.into(),
        event_id: event.into(),
        title: "Lunch".into(),
        starts_at: "2026-08-12T12:00:00Z".into(),
    }
}

pub(super) fn before(minutes_before: i64) -> Vec<Reminder> {
    vec![Reminder {
        kind: ReminderKind::Relative { minutes_before },
        sound: None,
    }]
}

impl Fixture {
    fn links(&self) -> EventLinks<'_> {
        EventLinks::new(&self.store.db, &self.store.log)
    }

    /// The event `id` is grouped with an event of another calendar, is no copy of
    /// "Call", rings half an hour before, is blue and has a meeting.
    pub(super) fn ties(&self, id: &str) {
        let links = self.links();
        links
            .group(&[member(CAL, id), member("cal-z", "Copy")])
            .unwrap();
        links.decline_suggestion((CAL, id), (CAL, "Call")).unwrap();
        self.rings(id, &before(30));
        let shared = self.store.db.shared();
        let blue = self.store.local.create_color_label("Blue", "#0000ff");
        OverridesRepo::new(&shared)
            .set_event_color_label(id, blue.unwrap().id.as_str())
            .unwrap();
        MeetingsRepo::new(&shared)
            .bind(id, "webex", "meeting-1", "https://example.org/1")
            .unwrap();
    }

    fn rings(&self, id: &str, reminders: &[Reminder]) {
        let start = "2026-08-12T12:00:00Z";
        self.links()
            .set_reminders(CAL, id, reminders, "Lunch", start)
            .unwrap();
    }

    /// What of [`Self::ties`] is found under `id`, or under one of its occurrences.
    fn tied(&self, id: &str) -> Vec<&'static str> {
        self.tied_in(CAL, id)
    }

    pub(super) fn tied_in(&self, calendar: &str, id: &str) -> Vec<&'static str> {
        let shared = self.store.db.shared();
        let key = [(calendar.to_string(), id.to_string())];
        let grouped = EventGroupsRepo::new(&shared)
            .groups_for_events(&key)
            .unwrap();
        let declined = "SELECT COUNT(*) FROM event_group_suggestion_declines
                         WHERE ?1 IN (event_a, event_b)";
        let count = |sql: &str| -> i64 {
            let one = |c: &rusqlite::Connection| c.query_row(sql, [id], |r| r.get(0));
            self.store.db.with_read_conn(one).unwrap()
        };
        let coloured = "SELECT COUNT(*) FROM event_color_overrides WHERE event_id = ?1";
        let meeting = "SELECT COUNT(*) FROM event_meetings WHERE event_id = ?1";
        let reminders = EventRemindersRepo::new(&shared).get(calendar, id).unwrap();
        let found = [
            ("group", !grouped.is_empty()),
            ("declined", count(declined) > 0),
            (
                "reminders",
                reminders.is_some_and(|row| !row.reminders.is_empty()),
            ),
            ("colour", count(coloured) > 0),
            ("meeting", count(meeting) > 0),
        ];
        let found = found.into_iter().filter(|(_, is_there)| *is_there);
        found.map(|(what, _)| what).collect()
    }
}

const ALL: [&str; 5] = ["group", "declined", "reminders", "colour", "meeting"];
const NOTHING: [&str; 0] = [];

/// All of it is known here at once, and nobody else is told a name that means nothing to
/// them. Once the event stands it is all found there, and the other devices hear of it.
#[tokio::test]
async fn what_is_tied_to_a_new_event_goes_along_once_it_stands() {
    let f = Fixture::new();
    let shown = f.creates_later(new("Lunch")).await;
    f.ties(&shown.id);
    assert_eq!(f.tied(&shown.id), ALL);
    let told = f.store.log_text().await;
    assert!(!told.contains(&shown.id), "{told}");

    f.later().await;
    assert_eq!(f.tied("Lunch-there"), ALL);
    assert_eq!(f.tied(&shown.id), NOTHING);
    let told = f.store.log_text().await;
    assert!(!told.contains(&shown.id), "{told}");
    let kinds = [
        "event_group.updated",
        "event_local_reminders.set",
        "event_group_suggestion.declined",
    ];
    for kind in kinds {
        let of_it = |line: &&str| line.contains(kind) && line.contains("Lunch-there");
        assert_eq!(told.lines().filter(of_it).count(), 1, "{kind}: {told}");
    }
}

/// CalDAV answers with the UID of the new event, and reads it under its address as well.
#[tokio::test]
async fn it_goes_along_to_an_event_that_is_read_under_its_address() {
    let by_address = Diary {
        by_address: true,
        ..Diary::default()
    };
    let f = Fixture::with(by_address, &[]);
    let shown = f.creates_later(new("Lunch")).await;
    f.ties(&shown.id);
    f.later().await;
    assert_eq!(f.tied("/cal/Lunch.ics|Lunch-there"), ALL);
    assert_eq!(f.tied(&shown.id), NOTHING);
    let august = f.shown_in(august()).into_iter();
    assert_eq!(august.filter(|row| row.title == "Lunch").count(), 1);

    // It is found by the UID alone as well, where nothing else was known of it.
    let forget = "UPDATE own_names SET item_id = 'Lunch-there'";
    let forget = |c: &rusqlite::Connection| c.execute(forget, []);
    assert_eq!(f.store.db.with_conn(forget).unwrap(), 1);
    f.rings(&shown.id, &before(5));
    assert_eq!(f.tied(&shown.id), NOTHING);
}

/// A dialog still open under the first name writes and reads what the event became.
#[tokio::test]
async fn a_dialog_from_before_ties_it_to_what_the_event_became() {
    let f = Fixture::new();
    let shown = f.creates_later(new("Lunch")).await;
    f.later().await;
    let links = f.links();
    links
        .group(&[member(CAL, &shown.id), member("cal-z", "Copy")])
        .unwrap();
    f.rings(&shown.id, &before(30));
    assert_eq!(f.tied("Lunch-there"), ["group", "reminders"]);
    assert_eq!(f.tied(&shown.id), NOTHING);
    let left = links.ungroup(CAL, &shown.id, crate::event_groups::Removal::Bookkeeping);
    left.unwrap();
    assert_eq!(f.tied("Lunch-there"), ["reminders"]);
}

/// What was given to the event after it arrived is newer than what waited.
#[tokio::test]
async fn later_reminders_are_not_replaced() {
    let f = Fixture::new();
    let shown = f.creates_later(new("Lunch")).await;
    f.rings(&shown.id, &before(30));
    let late = before(5);
    let later = "9999-01-01T00:00:00Z";
    let shared = f.store.db.shared();
    EventRemindersRepo::new(&shared)
        .set(
            CAL,
            "Lunch-there",
            &late,
            "Lunch",
            "2026-08-12T12:00:00Z",
            later,
        )
        .unwrap();
    f.later().await;
    let kept = EventRemindersRepo::new(&shared)
        .get(CAL, "Lunch-there")
        .unwrap();
    assert_eq!(kept.unwrap().reminders, late);
    assert_eq!(
        EventRemindersRepo::new(&shared)
            .get(CAL, &shown.id)
            .unwrap(),
        None
    );
}

/// An event that is not to come leaves nothing behind but its meeting, which stands at
/// its own provider and can still be ended there.
#[tokio::test]
async fn what_was_tied_to_an_event_that_does_not_come_goes_with_it() {
    let f = Fixture::new();
    let shown = f.creates_later(new("Lunch")).await;
    f.ties(&shown.id);
    f.deletes(&shown.id).await.unwrap();
    assert_eq!(f.tied(&shown.id), ["meeting"]);
    assert_eq!(f.tied("Call"), NOTHING);
    let told = f.store.log_text().await;
    assert!(!told.contains(&shown.id), "{told}");
}

/// A group that loses a member and has only one left that is created goes on for the
/// other devices as well: gone for them, it would take their own new events along.
#[tokio::test]
async fn a_group_left_with_one_event_that_stands_is_told_as_it_is() {
    let f = Fixture::new();
    let shown = f.creates_later(new("Lunch")).await;
    let links = f.links();
    let all = [
        member(CAL, "Call"),
        member("cal-z", "Copy"),
        member(CAL, &shown.id),
    ];
    let group = links.group(&all).unwrap();
    let told = async |kind: &str| {
        let told = f.store.log_text().await;
        let of_it = |line: &&str| line.contains(kind) && line.contains(&group.id);
        told.lines().filter(of_it).count()
    };
    assert_eq!(told("event_group.updated").await, 1);
    let removal = crate::event_groups::Removal::Bookkeeping;
    let left = links.ungroup("cal-z", "Copy", removal).unwrap().unwrap();
    assert_eq!(left.members.len(), 2, "here it goes on");
    assert_eq!(told("event_group.updated").await, 2);
    assert!(!f.store.log_text().await.contains(&shown.id));
    f.later().await;
    assert_eq!(told("event_group.updated").await, 3);
    assert_eq!(told("event_group.dissolved").await, 0);
}

/// It goes along to the calendar the event is moved to before it stands.
#[tokio::test]
async fn it_follows_an_event_moved_before_it_stands() {
    let f = Fixture::new();
    let shown = f.creates_later(new("Lunch")).await;
    f.ties(&shown.id);
    let to_the_other = |row: &mut Event| row.calendar_id = "cal-b".into();
    f.saves(&shown.id, to_the_other).await.unwrap();
    f.later().await;
    let shared = f.store.db.shared();
    let key = [("cal-b".to_string(), "Lunch-there".to_string())];
    let grouped = EventGroupsRepo::new(&shared)
        .groups_for_events(&key)
        .unwrap();
    assert_eq!(grouped.len(), 1);
    let rings = EventRemindersRepo::new(&shared)
        .get("cal-b", "Lunch-there")
        .unwrap();
    assert_eq!(rings.unwrap().reminders, before(30));
    let told = f.store.log_text().await;
    assert!(!told.contains("aperio-new-"), "{told}");
}

/// An occurrence is tied by the name of its series, and follows that.
#[tokio::test]
async fn what_is_tied_to_an_occurrence_follows_its_series() {
    let f = Fixture::new();
    let series = NewEvent {
        recurrence: weekly(&[]),
        ..new("Yoga")
    };
    let series = f.creates_later(series).await;
    let slot = at("19T12:00");
    let one = override_id(&series.id, slot);
    assert!(is_own_name(&one));
    f.rings(&one, &before(30));
    f.later().await;
    assert_eq!(f.tied(&override_id("Yoga-there", slot)), ["reminders"]);
    assert_eq!(f.tied(&one), NOTHING);
}
