//! What Aperio ties to an event itself, and what the other devices are told of it.

use cal_core::ReminderKind;

use super::*;
use crate::write_fixture::{event, Store};

const START: &str = "2026-08-03T08:00:00Z";

fn member(calendar: &str, event: &str) -> NewMember {
    NewMember {
        calendar_id: calendar.into(),
        event_id: event.into(),
        title: "Standup".into(),
        starts_at: START.into(),
    }
}

/// The links of a store, and what was told of them last.
struct Fixture {
    store: Store,
    told: usize,
}

impl Fixture {
    fn new() -> Self {
        let store = Store::new();
        Self { store, told: 0 }
    }

    fn links(&self) -> EventLinks<'_> {
        EventLinks::new(&self.store.db, &self.store.log)
    }

    /// The events `ids`, each in the calendar of its name, in one group.
    fn grouped(&self, ids: &[&str]) -> EventGroup {
        let members: Vec<_> = ids.iter().map(|id| member(id, id)).collect();
        self.links().group(&members).unwrap()
    }

    fn rings(&self, calendar: &str, id: &str) {
        let ten = Reminder {
            kind: ReminderKind::Relative { minutes_before: 10 },
            sound: None,
        };
        let set = self
            .links()
            .set_reminders(calendar, id, &[ten], "Standup", START);
        assert_eq!(set.unwrap().reminders.len(), 1);
    }

    /// What was told since it was asked last.
    async fn told(&mut self) -> Vec<String> {
        let mut all = self.store.told().await;
        let new = all.split_off(self.told);
        self.told += new.len();
        new
    }
}

/// Grouping tells the group, and that a refusal it overrode stands no more.
/// Refusing tells the pair.
#[tokio::test]
async fn grouping_takes_a_refusal_back_everywhere() {
    let mut f = Fixture::new();
    let links = f.links();
    links.decline_suggestion(("a", "a"), ("b", "b")).unwrap();
    assert_eq!(f.told().await, ["event_group_suggestion.declined a a b b"]);
    let id = f.grouped(&["a", "b"]).id;
    let told = [
        format!("event_group.updated {id}"),
        "event_group_suggestion.declined a a b b".to_string(),
    ];
    assert_eq!(f.told().await, told);
}

/// What the user takes out of a group is another appointment than the rest, and is
/// told as such; what Aperio takes out is not. With one member left the group is
/// gone.
#[tokio::test]
async fn an_event_leaves_its_group_as_the_user_or_as_aperio_says() {
    let refused = "event_group_suggestion.declined";
    for (removal, refusals) in [(Removal::ByUser, 2), (Removal::Bookkeeping, 0)] {
        let mut f = Fixture::new();
        let id = f.grouped(&["a", "b", "c"]).id;
        f.told().await;
        let left = f.links().ungroup("a", "a", removal).unwrap().unwrap();
        assert_eq!(left.members.len(), 2);
        let told = f.told().await;
        assert_eq!(told[0], format!("event_group.updated {id}"));
        assert_eq!(told.len() - 1, refusals);
        assert!(told[1..].iter().all(|t| t.starts_with(refused)), "{told:?}");

        assert!(f.links().ungroup("b", "b", removal).unwrap().is_none());
        let told = f.told().await;
        assert_eq!(told[0], format!("event_group.dissolved {id}"));
        assert_eq!(told.len() - 1, refusals / 2);

        assert!(f.links().ungroup("b", "b", removal).unwrap().is_none());
        assert_eq!(f.told().await, [] as [String; 0], "it is in none");
    }
}

#[tokio::test]
async fn a_dissolved_group_is_told_with_every_pair_of_it() {
    let mut f = Fixture::new();
    let id = f.grouped(&["a", "b", "c"]).id;
    f.told().await;
    f.links().dissolve(&id).unwrap();
    let told = f.told().await;
    assert_eq!(told[0], format!("event_group.dissolved {id}"));
    assert_eq!(told.len(), 4, "{told:?}");
    f.links().dissolve(&id).unwrap();
    assert_eq!(f.told().await, [] as [String; 0]);
}

/// A refusal goes along with an event that moved, and is told: no other device can
/// see where the event went.
#[tokio::test]
async fn a_refusal_moves_with_its_event() {
    let mut f = Fixture::new();
    let id = f.grouped(&["a", "b"]).id;
    let links = f.links();
    links.decline_suggestion(("a", "a"), ("x", "x")).unwrap();
    f.told().await;
    f.links().moved("a", "a", Some("a"), ("n", "new"));
    let told = [
        format!("event_group.updated {id}"),
        "event_group_suggestion.declined n new x x".to_string(),
    ];
    assert_eq!(f.told().await, told, "once, also where both ids are one");
}

/// Private reminders may stand under both ids of an event: another device set some
/// under the old one after this device had followed the event to the new. The later
/// list goes along; a key that was given up says nothing.
#[tokio::test]
async fn the_later_reminders_of_a_moved_event_go_along() {
    let list = |minutes_before: i64| {
        let kind = ReminderKind::Relative { minutes_before };
        vec![Reminder { kind, sound: None }]
    };
    let (early, late) = ("2026-08-01T00:00:00Z", "2026-08-02T00:00:00Z");
    for (sent, held, stays) in [(early, late, 20), (late, early, 10)] {
        let f = Fixture::new();
        let shared = f.store.db.shared();
        let rows = EventRemindersRepo::new(&shared);
        for (id, minutes, at) in [("sent", 10, sent), ("held", 20, held)] {
            rows.set("a", id, &list(minutes), "Standup", START, at)
                .unwrap();
        }
        f.links().moved("a", "sent", Some("held"), ("n", "new"));
        let there = rows.get("n", "new").unwrap().unwrap();
        assert_eq!(there.reminders, list(stays));
        for id in ["sent", "held"] {
            assert!(rows.get("a", id).unwrap().unwrap().is_empty(), "{id}");
        }
    }

    let f = Fixture::new();
    let shared = f.store.db.shared();
    let rows = EventRemindersRepo::new(&shared);
    rows.set("a", "held", &list(20), "Standup", START, early)
        .unwrap();
    rows.retire("a", "sent", late).unwrap();
    f.links().moved("a", "sent", Some("held"), ("n", "new"));
    let there = rows.get("n", "new").unwrap().unwrap();
    assert_eq!(there.reminders, list(20));
}

/// A save in place that gives the event a new id is told to nobody: every device
/// sees the new id itself. The rest of a move is told, for the reminders.
#[tokio::test]
async fn a_new_id_in_place_is_followed_in_silence() {
    let mut f = Fixture::new();
    f.grouped(&["a", "b"]);
    f.rings("a", "a");
    f.told().await;
    f.links().saved("a", "a", None, &event("a+", "a"));
    assert_eq!(f.told().await, [] as [String; 0]);
    let shared = f.store.db.shared();
    let group = |id: &str| {
        let asked = [("a".to_string(), id.to_string())];
        let found = EventGroupsRepo::new(&shared).groups_for_events(&asked);
        found.unwrap().len()
    };
    assert_eq!((group("a"), group("a+")), (0, 1));

    f.links().saved_after_move(("a", "a+"), &event("a++", "a"));
    assert_eq!((group("a+"), group("a++")), (0, 1));
    assert_eq!(f.told().await, [] as [String; 0], "no reminder stood there");
    f.links().saved_after_move(("a", "a"), &event("a++", "a"));
    let told = [
        "event_local_reminders.set a a++",
        "event_local_reminders.set a a",
    ];
    assert_eq!(f.told().await, told);
}

/// A deleted event leaves its group without a refusal, and its private reminders
/// are emptied on every device, once.
#[tokio::test]
async fn a_deleted_event_is_forgotten_once() {
    let mut f = Fixture::new();
    let id = f.grouped(&["a", "b"]).id;
    f.rings("a", "a");
    f.told().await;
    f.links().forget("a", "a");
    let told = [
        format!("event_group.dissolved {id}"),
        "event_local_reminders.set a a".to_string(),
    ];
    assert_eq!(f.told().await, told);
    let shared = f.store.db.shared();
    let row = EventRemindersRepo::new(&shared).get("a", "a").unwrap();
    let row = row.unwrap();
    assert!(row.reminders.is_empty() && row.title.is_empty(), "{row:?}");
    f.links().forget("a", "a");
    assert_eq!(f.told().await, [] as [String; 0]);
}

/// The groups a deleted calendar leaves are told. Its private reminders go without
/// a word: its own deletion is what the other devices hear.
#[tokio::test]
async fn a_deleted_calendar_takes_its_links_along() {
    let mut f = Fixture::new();
    let id = f.grouped(&["a", "b", "c"]).id;
    f.rings("a", "a");
    f.rings("b", "b");
    f.told().await;
    f.links().forget_calendar("a");
    assert_eq!(f.told().await, [format!("event_group.updated {id}")]);
    let rows = EventRemindersRepo::new(&f.store.db.shared())
        .list()
        .unwrap();
    let left: Vec<_> = rows.iter().map(|row| row.event_id.as_str()).collect();
    assert_eq!(left, ["b"]);
}
