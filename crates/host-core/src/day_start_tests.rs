//! What the start of a day does with the tasks of this device and of a provider, and what
//! you decide in its review.

use std::sync::Arc;

use cal_core::message::spoken::say;
use cal_core::{NewTask, TaskList};

use super::*;
use crate::cache::tests::task_list;
use crate::cache::RefreshCoordinator;
use crate::reads::ReadHost;
use crate::task_family::tests::{Fixture, ACC};
use crate::task_status::tests::{open, person, today};

const WHOLE: DayStartDue = DayStartDue {
    pin: true,
    carry: true,
    review: true,
};
const REVIEW: DayStartDue = DayStartDue {
    pin: false,
    carry: true,
    review: true,
};
/// It was put off.
const AGAIN: DayStartDue = DayStartDue {
    pin: false,
    carry: false,
    review: true,
};
const NONE: DayStartDue = DayStartDue {
    pin: false,
    carry: false,
    review: false,
};

/// In December. It is the 25th.
fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
}

fn undated(id: &str, parent: Option<&str>) -> Task {
    Task {
        deadline_date: None,
        deadline_time: None,
        ..open(id, parent)
    }
}

fn planned(id: &str, on: u32) -> Task {
    Task {
        scheduled_date: Some(day(on)),
        ..undated(id, None)
    }
}

fn due(id: &str, on: u32) -> Task {
    Task {
        deadline_date: Some(day(on)),
        ..undated(id, None)
    }
}

struct Morning {
    f: Fixture,
    coord: Arc<RefreshCoordinator>,
    shown: Visibility,
}

impl std::ops::Deref for Morning {
    type Target = Fixture;
    fn deref(&self) -> &Fixture {
        &self.f
    }
}

impl Morning {
    /// Must run inside a Tokio runtime ([`Fixture::new`]).
    fn new() -> Self {
        Self {
            f: Fixture::new(),
            coord: Arc::new(RefreshCoordinator::new()),
            shown: Visibility::default(),
        }
    }

    fn starts(&self) -> DayStarts<'_> {
        let store = &self.store;
        DayStarts {
            tasks: TaskActions {
                reads: ReadHost {
                    local: &store.local,
                    registry: &store.registry,
                    cache: &store.cache,
                    coord: &self.coord,
                    db: &store.db,
                    event_log: &store.log,
                    runtime: tokio::runtime::Handle::current(),
                    observer: store.views.clone(),
                },
                writes: self.host(),
            },
            shown: self.shown.clone(),
            today: today(),
        }
    }

    /// The provider has them in `L1`, and Aperio read them.
    fn read(&self, tasks: &[Task]) {
        self.provider.has.lock().unwrap().extend_from_slice(tasks);
        self.has("L1", tasks);
    }

    fn list_does(&self, list: &str, carry_over: &str) {
        let set = format!(r#"{{"{list}": {{"carryOverDefault": "{carry_over}"}}}}"#);
        self.says("tasks.listOverrides", &set);
    }

    async fn begins(&self, due: DayStartDue) -> (DayBegun, DayStartDue) {
        self.begins_with(due, AccountsRead::Once).await
    }

    async fn begins_with(&self, due: DayStartDue, read: AccountsRead) -> (DayBegun, DayStartDue) {
        self.starts().begin(due, read).await.unwrap()
    }

    /// What of a day with nothing is over, by how well the accounts were read.
    async fn is_over_by(&self, by: [(AccountsRead, DayStartDue); 3]) {
        for (read, over) in by {
            let (begun, was_over) = self.begins_with(WHOLE, read).await;
            assert_eq!(was_over, over, "{read:?}");
            assert_eq!(begun.said, Message::default());
            assert!(!begun.opens && begun.notice.is_none());
        }
    }

    /// The titles of what the review asks about.
    async fn slipped(&self) -> Vec<String> {
        let review = self.starts().review().await.unwrap();
        let rows = review.slipped.into_iter().map(|row| row.task.title);
        rows.collect()
    }

    async fn counts(&self, days: &[(NaiveDate, bool)]) -> Vec<usize> {
        self.starts().comes_up(days).await.unwrap()
    }

    async fn decides(&self, decision: ReviewDecision) -> (String, Stands, Vec<String>) {
        let ReviewDecided { outcome, gone, .. } = self.starts().decide(decision).await;
        (say("de", &outcome.said), outcome.stands, gone)
    }

    /// Where the tasks the provider was sent stand, by their title.
    fn went(&self) -> Vec<(String, Option<NaiveDate>)> {
        let sent = self.sent().into_iter();
        sent.map(|task| (task.title, task.scheduled_date)).collect()
    }
}

fn went(title: &str, day: Option<NaiveDate>) -> (String, Option<NaiveDate>) {
    (title.to_owned(), day)
}

#[tokio::test]
async fn what_is_due_today_is_planned_for_today() {
    let f = Morning::new();
    f.read(&[due("pay", 25), due("later", 31)]);
    let (begun, over) = f.begins(WHOLE).await;
    assert_eq!(f.went(), [went("pay", Some(today()))]);
    let said = say("de", &begun.said);
    let pinned = "1 Aufgabe hat heute ihre Deadline und wurde auf heute eingeplant.";
    assert_eq!(said, format!("{pinned} 1 Aufgabe ist heute fällig"));
    assert_eq!((over, begun.opens), (WHOLE, true));
    let notice = begun.notice.unwrap();
    assert_eq!(
        say("de", &notice.body),
        "1 Aufgabe braucht heute deine Aufmerksamkeit."
    );
    assert!(begun.offers.is_empty());
}

/// A task of this device with a time: without a day it can have none.
#[tokio::test]
async fn a_task_left_over_goes_to_the_backlog_and_back() {
    let f = Morning::new();
    f.has("L1", &[]);
    f.has("L2", &[]);
    let list = f.local_list("Home");
    f.list_does(&list, "backlog");
    let hour = |hour| chrono::NaiveTime::from_hms_opt(hour, 0, 0);
    let left = Task {
        scheduled_time: hour(10),
        scheduled_end_time: hour(11),
        ..planned("Pack", 24)
    };
    let local = &f.store.local;
    let made = local.create_task_sync(&list, NewTask::copy_of(&left));
    let id = made.unwrap().id;
    let stands = || {
        let now = local.get_task_by_id(&id).unwrap().unwrap();
        (
            now.scheduled_date,
            now.scheduled_time,
            now.scheduled_end_time,
        )
    };

    let (begun, over) = f.begins(REVIEW).await;
    assert_eq!(stands(), (None, None, None));
    let said = say("de", &begun.said);
    assert_eq!(said, "1 Aufgabe automatisch ins Backlog verschoben.");
    assert_eq!((over, begun.opens), (REVIEW, false));

    let [offer] = <[CarryOffer; 1]>::try_from(begun.offers).unwrap();
    let said = say("de", &offer.said);
    assert_eq!(said, "1 Aufgabe ins Backlog verschoben.");
    // As a frontend hands it back.
    let back = serde_json::to_value(offer.back.unwrap()).unwrap();
    let take_back = || async {
        let back = serde_json::from_value(back.clone()).unwrap();
        let outcome = f.starts().take_back(back).await;
        (say("de", &outcome.said), outcome.stands)
    };
    let (said, how) = take_back().await;
    assert_eq!(said, "Übernahme für 1 Aufgabe rückgängig gemacht.");
    assert_eq!(how, Stands::Whole);
    assert_eq!(stands(), (Some(day(24)), hour(10), hour(11)));
    // A review that was put off does not take it again, but asks about it.
    let counts = f.counts(&[(today(), true), (today(), false)]).await;
    assert_eq!(counts, [0, 1]);
    let (begun, over) = f.begins(AGAIN).await;
    assert_eq!((begun.said, over), (Message::default(), AGAIN));
    assert!(begun.opens && begun.notice.is_some());
    assert_eq!(stands().0, Some(day(24)));
    // By now it stands elsewhere than where the start of the day put it.
    let (said, _) = take_back().await;
    assert!(said.starts_with("Nichts rückgängig zu machen"), "{said}");
}

/// One below another goes along and is not counted. That of somebody else stays.
#[tokio::test]
async fn a_family_left_over_goes_to_today_together() {
    let mut f = Morning::new();
    f.list_does("L1", "today");
    f.you_are("1");
    let theirs = Task {
        assignees: vec![person("2")],
        ..undated("theirs", Some("trip"))
    };
    let below = undated("pack", Some("trip"));
    f.read(&[planned("trip", 24), below, theirs]);
    f.store.cache.note_person(ACC, Some(&person("1"))).unwrap();
    let (begun, _) = f.begins(REVIEW).await;
    let to_today = [went("trip", Some(today())), went("pack", Some(today()))];
    assert_eq!(f.went(), to_today);
    let said = say("de", &begun.said);
    assert!(
        said.starts_with("1 Aufgabe automatisch auf heute übernommen."),
        "{said}"
    );
    let [offer] = <[CarryOffer; 1]>::try_from(begun.offers).unwrap();
    let taken = f.starts().take_back(offer.back.unwrap()).await;
    let said = say("de", &taken.said);
    assert_eq!(said, "Übernahme für 1 Aufgabe rückgängig gemacht.");
    let back = [went("trip", Some(day(24))), went("pack", None)];
    assert_eq!(f.went()[2..], back);
    // Hidden, its list is none of the day's.
    f.shown.set(SourceKind::Tasks, vec!["L1".into()], false);
    assert_eq!(f.counts(&[(today(), true)]).await, [0]);
}

/// Its place is today, so there is nothing to take back.
#[tokio::test]
async fn one_due_today_is_not_taken_back() {
    let f = Morning::new();
    f.list_does("L1", "backlog");
    let late = Task {
        scheduled_date: Some(day(24)),
        ..due("pay", 25)
    };
    f.read(&[late, planned("walk", 24)]);
    let (begun, _) = f.begins(REVIEW).await;
    assert_eq!(f.went(), [went("pay", Some(today())), went("walk", None)]);
    let back = begun.offers.iter().map(|offer| {
        let back = offer.back.as_ref();
        back.map(|back| (back.day, back.tasks.len()))
    });
    assert_eq!(back.collect::<Vec<_>>(), [None, Some((None, 1))]);
}

/// Whether there is nothing can only be said of accounts that were read.
#[tokio::test]
async fn a_day_with_nothing_is_over_once_everything_was_read() {
    use AccountsRead::{Again, InPart, Once};
    let mut f = Morning::new();
    let once_more = [(InPart, NONE), (Once, NONE), (Again, WHOLE)];
    let at_once = [(InPart, NONE), (Once, WHOLE), (Again, WHOLE)];
    f.read(&[planned("walk", 28)]);
    // `L2` was never read.
    f.is_over_by(once_more).await;
    f.has("L2", &[]);
    f.is_over_by(at_once).await;
    // Of another account not even the lists are known.
    let unknown = Arc::clone(&f.provider);
    f.store.task_account("acc-new", "vikunja", unknown, &[]);
    f.is_over_by(once_more).await;
    f.store.cache.replace_task_lists("acc-new", &[]).unwrap();
    // Nor is there anything where no list is shown: that is no reason to look again.
    let lists = ["L1", "L2"].map(str::to_owned).to_vec();
    f.shown.set(SourceKind::Tasks, lists, false);
    assert_eq!(f.begins(WHOLE).await.1, WHOLE);
}

fn yours_and_theirs() -> [Task; 2] {
    let theirs = Task {
        assignees: vec![person("2")],
        ..planned("theirs", 24)
    };
    [planned("walk", 24), theirs]
}

/// The day waits for who you are, and the review, which is read after each decision, goes by
/// what was noted then.
#[tokio::test]
async fn who_you_are_is_asked_once() {
    let f = Morning::new();
    f.you_are("1");
    f.read(&yours_and_theirs());
    f.begins(REVIEW).await;
    for _ in 0..2 {
        assert_eq!(f.slipped().await, ["walk"]);
        assert_eq!(f.provider.me.lock().unwrap().1, 1);
    }
}

/// Until it is known each task counts as yours.
#[tokio::test]
async fn the_review_does_not_wait_for_who_you_are() {
    let f = Morning::new();
    f.you_are("1");
    f.read(&yours_and_theirs());
    assert_eq!(f.slipped().await, ["theirs", "walk"]);
}

#[tokio::test]
async fn one_that_fails_lets_the_others_go() {
    let f = Morning::new();
    f.list_does("L1", "today");
    f.provider
        .stops_at("walk", || Error::Forbidden("not yours".into()));
    f.read(&[planned("walk", 24), planned("read", 24)]);
    let (begun, over) = f.begins(REVIEW).await;
    assert_eq!(f.went(), [went("read", Some(today()))]);
    let said = say("de", &begun.said);
    assert!(
        said.starts_with("1 Aufgabe automatisch auf heute übernommen."),
        "{said}"
    );
    assert_eq!(over, REVIEW);
}

/// Between the look at the tasks and the write somebody planned it for another day.
#[tokio::test]
async fn one_that_was_changed_meanwhile_is_left_alone() {
    let f = Morning::new();
    f.read(&[planned("walk", 28)]);
    let was = [
        planned("walk", 24),
        planned("gone", 24),
        Task {
            scheduled_date: Some(today()),
            ..planned("walk", 24)
        },
    ];
    for was in was {
        let put = f.starts().put(vec![(was, true)], Some(today())).await;
        assert!(put.is_empty());
    }
    assert!(f.sent().is_empty());
}

#[tokio::test]
async fn what_you_carry_takes_along_what_is_below_it() {
    let f = Morning::new();
    let trip = planned("trip", 24);
    let theirs = Task {
        assignees: vec![person("2")],
        ..undated("theirs", Some("trip"))
    };
    f.read(&[trip.clone(), undated("pack", Some("trip")), theirs]);
    let carry = |to| ReviewDecision::Carry {
        task: trip.clone(),
        to,
    };
    let (said, stands, gone) = f.decides(carry(CarryTo::Tomorrow)).await;
    assert_eq!(
        said,
        "„trip\" auf morgen übernommen. 2 weitere Aufgaben wurden mit aktualisiert."
    );
    assert_eq!((stands, gone.len()), (Stands::Whole, 3));
    let days = f.went().into_iter().map(|(_, day)| day);
    assert_eq!(days.collect::<Vec<_>>(), [Some(day(26)); 3]);
}

#[tokio::test]
async fn what_did_not_go_along_stays_in_the_review() {
    let f = Morning::new();
    let trip = planned("trip", 24);
    f.provider
        .stops_at("pack", || Error::Forbidden("not yours".into()));
    let pack = Task {
        parent_id: Some("trip".into()),
        ..planned("pack", 26)
    };
    // It is in the backlog already.
    f.read(&[trip.clone(), pack, undated("shop", Some("trip"))]);
    let decision = ReviewDecision::Carry {
        task: trip.clone(),
        to: CarryTo::Backlog,
    };
    let (said, stands, gone) = f.decides(decision).await;
    assert!(
        said.starts_with("„trip\" zurück ins Backlog. 0 von 1 weiteren"),
        "{said}"
    );
    assert_eq!((stands, gone), (Stands::Partly, vec!["trip".to_owned()]));

    f.provider
        .stops_at("trip", || Error::Forbidden("not yours".into()));
    let decision = ReviewDecision::Carry {
        task: trip,
        to: CarryTo::Today,
    };
    let (_, stands, gone) = f.decides(decision).await;
    assert_eq!((stands, gone), (Stands::Nothing, Vec::new()));
}

#[tokio::test]
async fn nothing_is_decided_in_a_list_only_to_be_read() {
    let f = Morning::new();
    let only_read = TaskList {
        read_only: true,
        ..task_list("L1")
    };
    f.store.cache.replace_task_lists(ACC, &[only_read]).unwrap();
    let walk = planned("walk", 24);
    f.read(&[walk.clone(), due("pay", 25)]);
    let (begun, _) = f.begins(WHOLE).await;
    // You are reminded all the same.
    assert_eq!(say("de", &begun.said), "1 Aufgabe ist heute fällig");
    let decision = ReviewDecision::Carry {
        task: walk,
        to: CarryTo::Today,
    };
    let (said, stands, gone) = f.decides(decision).await;
    assert!(said.contains("nicht bearbeiten kann"), "{said}");
    assert_eq!((stands, gone), (Stands::Nothing, Vec::new()));
    assert!(f.sent().is_empty());
}

#[tokio::test]
async fn one_overdue_gets_another_deadline_or_none() {
    let f = Morning::new();
    let pay = Task {
        scheduled_date: Some(day(20)),
        ..due("pay", 20)
    };
    f.read(std::slice::from_ref(&pay));
    let task = || pay.clone();
    let (said, _, gone) = f.decides(ReviewDecision::DueToday { task: task() }).await;
    assert_eq!(
        said,
        "„pay\" ist jetzt heute fällig und für heute eingeplant."
    );
    assert_eq!(gone, ["pay"]);
    let sent = &f.sent()[0];
    let both = (sent.deadline_date, sent.scheduled_date);
    assert_eq!(both, (Some(today()), Some(today())));

    let f = Morning::new();
    f.read(std::slice::from_ref(&pay));
    let (said, ..) = f.decides(ReviewDecision::Undate { task: pay }).await;
    assert_eq!(said, "„pay\" zurück in Backlog.");
    let sent = &f.sent()[0];
    assert_eq!((sent.deadline_date, sent.scheduled_date), (None, None));
}

/// What is above them follows, and is not counted with them.
#[tokio::test]
async fn all_that_is_overdue_is_done_at_once() {
    let f = Morning::new();
    let below = |id: &str| Task {
        parent_id: Some("trip".into()),
        ..due(id, 20)
    };
    let tasks = vec![below("pack"), below("book")];
    f.read(&[undated("trip", None), below("pack"), below("book")]);
    let decision = ReviewDecision::All {
        tasks,
        act: DecidedForAll::Done,
    };
    let (said, stands, gone) = f.decides(decision).await;
    assert!(
        said.starts_with("2 Aufgaben als erledigt markiert."),
        "{said}"
    );
    assert_eq!((stands, gone.len()), (Stands::Whole, 2));
    let last = f.sent().pop().unwrap();
    assert_eq!((&*last.title, last.status), ("trip", TaskStatus::Completed));
}

#[tokio::test]
async fn all_that_was_left_over_goes_at_once() {
    let f = Morning::new();
    f.provider
        .stops_at("read", || Error::Forbidden("not yours".into()));
    let tasks = vec![planned("walk", 24), planned("read", 23)];
    f.read(&tasks);
    let act = DecidedForAll::Backlog;
    let (said, stands, gone) = f.decides(ReviewDecision::All { tasks, act }).await;
    assert!(said.starts_with("1 Aufgabe zurück ins Backlog."), "{said}");
    assert!(said.len() > 40, "nor why the other did not: {said}");
    assert_eq!((stands, gone), (Stands::Partly, vec!["walk".to_owned()]));
}

/// As a phone plans its rings for the days to come.
#[tokio::test]
async fn what_comes_up_is_counted_for_other_days_too() {
    let f = Morning::new();
    f.read(&[planned("walk", 26), due("pay", 26)]);
    let days = [today(), day(26), day(27)].map(|day| (day, true));
    let counts = f.counts(&days).await;
    // Tomorrow both are reminded of, the day after both are decided about.
    assert_eq!(counts[1..], [2, 2]);
}
