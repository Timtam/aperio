//! New events that wait to be created: shown under a name of Aperio's own until their
//! provider has them, and created once, however often that is tried.

use std::time::Duration;

use cal_core::operation::{is_own_name, unique_part, Asked};
use cal_core::{override_id, BusyDetail, BusyReach, ErrorClass};

use super::occurrences::{midnight, of_days, FAR};
use super::*;
use crate::cache::RefreshCoordinator;
use crate::event_save::{create_event, skip_occurrence, EventCreate};
use crate::operations::{SeriesSince, GOES_ON};
use crate::overrides::OverridesRepo;
use crate::reads::ReadHost;
use crate::write_fixture::{spoken, NoViews};

/// Nothing was asked for.
const NOTHING: [&str; 0] = [];

/// An event on Wednesday the 12th from twelve to one.
pub(super) fn new(title: &str) -> NewEvent {
    let event = Event {
        title: title.into(),
        start: at("12T12:00"),
        end: at("12T13:00"),
        ..event("", "")
    };
    crate::event_write::event_at_target(&event, Vec::new(), true)
}

/// [`new`] every week.
fn new_series(title: &str) -> NewEvent {
    NewEvent {
        recurrence: weekly(&[]),
        ..new(title)
    }
}

/// [`new_series`] without the second Wednesday: its provider makes it in steps.
fn new_with_a_gap(title: &str) -> NewEvent {
    NewEvent {
        recurrence: weekly(&["19T12:00"]),
        ..new(title)
    }
}

/// [`new_series`] whose second Wednesday is a day later and called "Pilates".
fn new_with_a_change(title: &str) -> NewEvent {
    let changed = Event {
        id: override_id("one", at("19T12:00")),
        title: "Pilates".into(),
        start: at("20T12:00"),
        end: at("20T13:00"),
        ..event("", "")
    };
    NewEvent {
        changed_occurrences: vec![changed],
        ..new_series(title)
    }
}

/// [`new`] with a guest, who is to be told.
fn new_meeting(title: &str) -> NewEvent {
    NewEvent {
        attendees: vec!["guest@example.org".into()],
        send_invitations: true,
        ..new(title)
    }
}

impl Fixture {
    pub(super) async fn creates(&self, event: NewEvent) -> cal_core::Result<Event> {
        self.creates_by(Asked::default(), event).await
    }

    async fn creates_by(&self, asked: Asked, event: NewEvent) -> cal_core::Result<Event> {
        let create = EventCreate {
            calendar_id: CAL.into(),
            event,
            use_calendar_defaults: false,
            may_wait: true,
            asked,
        };
        create_event(&self.host(), create).await
    }

    /// Create `event` without a connection.
    pub(super) async fn creates_later(&self, event: NewEvent) -> Event {
        self.offline();
        let shown = self.creates(event).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::NotSent));
        assert!(is_own_name(&shown.id));
        self.diary.asked();
        shown
    }

    /// Create `event`, whose answer gets lost; it `arrived`, or not.
    async fn loses(&self, event: NewEvent, arrived: bool) -> Event {
        let lost = Error::Network("timed out".into());
        self.answers(match arrived {
            true => Answer::Lost(lost),
            false => Answer::Fails(lost),
        });
        let shown = self.creates(event).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
        self.diary.asked();
        shown
    }

    /// Create a series with a gap that its provider has without the gap, as it did not get
    /// further, and find that out. Its name here.
    async fn leaves_half(&self, title: &str) -> String {
        let shown = self.loses(new_with_a_gap(title), true).await;
        self.stops();
        let asked = self.later().await;
        assert_eq!(asked[0], format!("look for {title} in cal-a"));
        assert_eq!(asked.last(), Some(&format!("go on with {title}-there")));
        assert_eq!(self.states(), [OperationState::Waiting]);
        shown.id
    }

    /// The next write stops before its series is whole, for no reason that stays.
    fn stops(&self) {
        self.answers(Answer::Fails(Error::created_may_stand("time", false, None)));
    }

    /// Whether its provider has the series `title` with its gap.
    fn is_whole(&self, title: &str) -> bool {
        let row = self.diary.row(&format!("{title}-there")).unwrap();
        row.recurrence == weekly(&["19T12:00"])
    }

    /// What a surface reads by.
    pub(super) fn read_host<'a>(&'a self, coord: &'a Arc<RefreshCoordinator>) -> ReadHost<'a> {
        ReadHost {
            local: &self.store.local,
            registry: &self.store.registry,
            cache: &self.store.cache,
            coord,
            db: &self.store.db,
            event_log: &self.store.log,
            runtime: tokio::runtime::Handle::current(),
            observer: Arc::new(NoViews),
        }
    }

    /// The ids of what is shown in August beside "Call" and "Standup".
    fn new_ones(&self) -> Vec<String> {
        let ids = self.shown_in(august()).into_iter().map(|row| row.id);
        ids.filter(|id| !["Call", "Standup"].contains(&id.as_str()))
            .collect()
    }

    /// The key the only change in the journal went out under last.
    fn sent_key(&self) -> Option<String> {
        let sql = "SELECT creation_key FROM write_operations";
        let read = |c: &Connection| c.query_row(sql, [], |row| row.get(0));
        self.store.db.with_conn(read).unwrap()
    }

    /// How many events with this title the provider has.
    pub(super) fn how_many(&self, title: &str) -> usize {
        let rows = self.diary.rows.lock().unwrap();
        rows.iter().filter(|row| row.title == title).count()
    }
}

/// Where nothing holds the account it goes out at once, under a key of its own, and
/// leaves no trace.
#[tokio::test]
async fn a_new_event_that_arrives_waits_nowhere() {
    let f = Fixture::new();
    let created = f.creates(new("Lunch")).await.unwrap();
    assert_eq!(
        (created.id.as_str(), created.pending),
        ("Lunch-there", None)
    );
    assert!(created.was.as_deref().is_some_and(is_own_name));
    f.reads("Lunch-there");
    assert_eq!(f.shown("Lunch-there").unwrap().was, created.was);
    assert_eq!(f.diary.asked(), ["create Lunch in cal-a"]);
    assert_eq!(f.diary.keys.lock().unwrap().len(), 1);
    assert!(f.listed().is_empty());
}

/// Without a connection it is shown on its day, once, and goes out later. From then on it
/// is the one its provider has.
#[tokio::test]
async fn a_new_event_waits_and_arrives() {
    let f = Fixture::new();
    let shown = f.creates_later(new("Lunch")).await;
    assert_eq!(f.new_ones(), std::slice::from_ref(&shown.id));
    assert_eq!(f.shown(&shown.id), Some(shown.clone()));
    assert_eq!(shown.was.as_ref(), Some(&shown.id));
    let on = |range| f.shown_in(range).iter().any(|row| row.id == shown.id);
    assert!(on(day(12)) && !on(day(13)));
    assert_eq!(f.how_many("Lunch"), 0);
    assert_eq!(f.states(), [OperationState::Waiting]);

    let asked = f.later().await;
    assert_eq!(asked.first().unwrap(), "create Lunch in cal-a");
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.new_ones(), ["Lunch-there"]);
    let row = f.shown("Lunch-there").unwrap();
    assert_eq!(row.was, shown.was, "a surface knows it by that");
    let row = Event { was: None, ..row };
    assert_eq!(Some(row), f.diary.row("Lunch-there"));
    let key = f.diary.keys.lock().unwrap()[0].0.clone();
    assert!(shown.id.ends_with(&key), "it can be looked for by its name");
    assert_eq!(f.later().await, NOTHING);
}

/// Whether one arrived whose answer got lost is asked by its key first, so it never
/// stands there twice.
#[tokio::test]
async fn a_lost_new_event_is_looked_for_by_its_key() {
    for arrived in [true, false] {
        let f = Fixture::new();
        f.loses(new("Lunch"), arrived).await;
        let asked = f.later().await;
        assert_eq!(asked[0], "look for Lunch in cal-a");
        let again = asked.contains(&"create Lunch in cal-a".to_owned());
        assert_eq!(again, !arrived, "{asked:?}");
        assert_eq!(f.how_many("Lunch"), 1);
        assert_eq!(f.states(), [OperationState::Landed]);
        assert_eq!(f.new_ones(), ["Lunch-there"]);
    }
}

/// Where the provider cannot find it by a key, you are asked, and it is created again
/// only with your word.
#[tokio::test]
async fn a_lost_new_event_nobody_can_look_for_is_yours_to_decide() {
    for again in [true, false] {
        let diary = Diary {
            knows_no_key: true,
            ..Diary::default()
        };
        let f = Fixture::with(diary, &[]);
        f.loses(new("Lunch"), false).await;
        assert_eq!(f.later().await, ["look for Lunch in cal-a"]);
        let asks = f.listed().remove(0);
        assert_eq!(asks.state, OperationState::Question);
        let class = asks.reason.map(|reason| reason.class);
        assert_eq!(class, Some(cal_core::ErrorClass::Unsupported));
        assert!(!asks.asks_for_mail);
        assert_eq!(f.later().await, NOTHING, "it stays with you");

        assert!(f.operations.decide(&asks.id, again).unwrap());
        let asked = f.later().await;
        match again {
            true => assert_eq!(asked[0], "create Lunch in cal-a"),
            false => assert_eq!(asked, NOTHING),
        }
        assert_eq!(f.how_many("Lunch"), usize::from(again));
        assert_eq!(f.new_ones().len(), usize::from(again));
    }
}

/// Guests get their invitation only with your word where it did not go out with the save.
#[tokio::test]
async fn a_new_meeting_invites_with_your_word() {
    for agrees in [true, false] {
        let f = Fixture::new();
        f.creates_later(new_meeting("Lunch")).await;
        assert_eq!(f.listed()[0].mails, Some(MailTo::Guests));
        assert_eq!(f.later().await, NOTHING);
        let asks = f.listed().remove(0);
        assert!(asks.asks_for_mail);
        assert!(f.operations.decide(&asks.id, agrees).unwrap());
        let asked = f.later().await;
        match agrees {
            true => assert_eq!(asked[0], "create Lunch in cal-a, told"),
            false => assert_eq!(asked, NOTHING),
        }
        assert_eq!(f.new_ones().len(), usize::from(agrees));
    }
}

/// What you change before it went out is a part of what is created.
#[tokio::test]
async fn a_change_before_it_goes_out_is_a_part_of_it() {
    let f = Fixture::new();
    let shown = f.creates_later(new("Lunch")).await;
    let shown = f.saves(&shown.id, title("Dinner")).await.unwrap();
    assert_eq!(Some(&shown), f.shown(&shown.id).as_ref());
    f.saves(&shown.id, from("13T19:00")).await.unwrap();
    assert_eq!(f.listed().len(), 1);
    assert_eq!(f.new_ones(), [shown.id]);
    assert_eq!(f.shown_in(day(12)).len(), 1, "it is on another day now");
    let asked = f.later().await;
    assert_eq!(asked[0], "create Dinner in cal-a");
    assert!(!asked.iter().any(|asked| asked.starts_with("save")));
    assert_eq!(f.diary.row("Dinner-there").unwrap().start, at("13T19:00"));
}

/// Deleted before it went out it asks nobody anything.
#[tokio::test]
async fn a_new_event_deleted_here_asks_nothing() {
    let f = Fixture::new();
    let shown = f.creates_later(new("Lunch")).await;
    assert_eq!(f.deletes(&shown.id).await.unwrap(), None);
    assert_eq!(f.new_ones(), NOTHING);
    assert!(f.listed().is_empty());
    assert_eq!(f.later().await, NOTHING);
}

/// Deleted after its answer got lost it is looked for, and goes from there too.
#[tokio::test]
async fn a_lost_new_event_you_delete_goes_where_it_arrived() {
    for arrived in [true, false] {
        let f = Fixture::new();
        let shown = f.loses(new("Lunch"), arrived).await;
        let shown = f.deletes(&shown.id).await.unwrap().unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Deleting));
        let asked = f.later().await;
        assert_eq!(asked[0], "look for Lunch in cal-a");
        assert!(!asked.contains(&"create Lunch in cal-a".to_owned()));
        assert_eq!((f.how_many("Lunch"), f.new_ones().len()), (0, 0));
    }
}

/// What you change after its answer got lost comes behind it, each time you save, and
/// goes to the event as it stands.
#[tokio::test]
async fn a_lost_new_event_you_change_twice_keeps_both_changes() {
    for arrived in [true, false] {
        let f = Fixture::new();
        let lost = f.loses(new("Lunch"), arrived).await;
        f.saves(&lost.id, title("Dinner")).await.unwrap();
        let place = |row: &mut Event| row.location = Some("Room 1".into());
        let shown = f.saves(&lost.id, place).await.unwrap();
        assert_eq!(shown.title, "Dinner");
        assert_eq!(f.listed().len(), 2, "{arrived}");
        f.later().await;
        f.later().await;
        assert_eq!(f.new_ones().len(), 1, "{arrived}");
        let row = f.shown(&f.new_ones()[0]).unwrap();
        let there = (row.title.as_str(), row.location.as_deref());
        assert_eq!(there, ("Dinner", Some("Room 1")), "{arrived}");
        assert_eq!(f.how_many("Lunch") + f.how_many("Dinner"), 1, "{arrived}");
    }
}

/// Changed and then deleted it is gone, wherever it arrived.
#[tokio::test]
async fn a_lost_new_event_you_change_and_delete_is_gone() {
    for arrived in [true, false] {
        let f = Fixture::new();
        let lost = f.loses(new("Lunch"), arrived).await;
        f.saves(&lost.id, title("Dinner")).await.unwrap();
        let shown = f.deletes(&lost.id).await.unwrap().unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Deleting));
        let asked = f.later().await;
        assert!(!asked.contains(&"create Lunch in cal-a".to_owned()));
        assert_eq!(f.how_many("Lunch") + f.how_many("Dinner"), 0, "{arrived}");
        assert_eq!(f.new_ones(), NOTHING, "{arrived}");
    }
}

/// Only the change behind it is taken back, not the event.
#[tokio::test]
async fn a_change_behind_a_lost_new_event_is_dropped_alone() {
    let f = Fixture::new();
    let lost = f.loses(new("Lunch"), true).await;
    f.saves(&lost.id, title("Dinner")).await.unwrap();
    let is_edit = |op: &&PendingChange| op.kind == OperationKind::EditEvent;
    let edit = f.listed().iter().find(is_edit).unwrap().id.clone();
    f.operations.discard(&edit).unwrap();
    assert_eq!(f.shown(&lost.id).unwrap().title, "Lunch");
    f.later().await;
    assert_eq!(f.new_ones(), ["Lunch-there"]);
}

/// Deleted at its provider before your change got there, it is not created anew.
#[tokio::test]
async fn a_change_to_a_new_event_deleted_elsewhere_creates_nothing() {
    let f = Fixture::new();
    let lost = f.loses(new("Lunch"), true).await;
    f.saves(&lost.id, title("Dinner")).await.unwrap();
    f.diary.gone_once_found.store(true, Ordering::Relaxed);
    let asked = f.later().await;
    let writes = |line: &&String| line.starts_with("create") || line.starts_with("save");
    assert_eq!(asked.iter().find(writes), None, "{asked:?}");
    assert_eq!(asked.last().unwrap(), "read Lunch-there", "{asked:?}");
    let said = [OperationState::Landed, OperationState::Refused];
    assert_eq!(f.states(), said);
    assert_eq!(f.how_many("Lunch") + f.how_many("Dinner"), 0);
}

/// It is moved to another calendar here, and only created there.
#[tokio::test]
async fn a_new_event_is_moved_before_it_goes_out() {
    let f = Fixture::new();
    let shown = f.creates_later(new("Lunch")).await;
    let to_the_other = |row: &mut Event| row.calendar_id = "cal-b".into();
    f.offline();
    let moved = f.saves(&shown.id, to_the_other).await.unwrap();
    assert_eq!(moved.calendar_id, "cal-b");
    assert_eq!(moved.pending, Some(PendingMark::NotSent));
    assert_eq!(f.new_ones(), NOTHING);
    assert_eq!(f.listed().len(), 1);
    assert_eq!(f.later().await[0], "create Lunch in cal-b");
    assert_eq!(f.how_many("Lunch"), 1);
}

/// So is a new series: the whole of it is here, and nobody is asked for it. A view from
/// before it stood reads what it became, under the name that view has.
#[tokio::test]
async fn a_new_series_is_moved_whole() {
    let f = Fixture::new();
    let coord = Arc::new(RefreshCoordinator::new());
    let reads = f.read_host(&coord);
    let shown = f.creates_later(new_series("Yoga")).await;
    let whole = reads.whole_series(shown.clone(), true, None).await.unwrap();
    assert_eq!((whole.series.pending, whole.rows.len()), (None, 0));
    assert_eq!(whole.series.recurrence, shown.recurrence);
    assert_eq!(f.diary.asked(), NOTHING);
    f.offline();
    let to_the_other = |row: &mut Event| row.calendar_id = "cal-b".into();
    let mut there = named("Theatre");
    to_the_other(&mut there);
    let cache = &f.store.cache;
    let kept = cache.replace_calendar_events(ACC, "cal-b", august(), &[there]);
    assert!(kept.unwrap());
    let moved = f.saves(&shown.id, to_the_other).await.unwrap();
    assert_eq!(moved.pending, Some(PendingMark::NotSent));
    assert_eq!(f.later().await[0], "create Yoga in cal-b");
    assert_eq!(f.how_many("Yoga"), 1);
    // It goes by the name of the creation it became.
    let stands = reads.event(&moved.id, Some(CAL)).unwrap().unwrap();
    assert_eq!((&*stands.id, &*stands.calendar_id), ("Yoga-there", "cal-b"));
    let whole = reads.whole_series(moved, true, None).await.unwrap();
    assert_eq!(whole.series.calendar_id, "cal-b");

    let f = Fixture::new();
    let reads = f.read_host(&coord);
    let shown = f.creates_later(new_series("Yoga")).await;
    f.later().await;
    let slot = at("19T12:00");
    let opened = Event {
        id: override_id("Yoga-there", slot),
        ..occurrence_at(&shown, slot).unwrap()
    };
    f.saves_over(opened, title("Pilates")).await.unwrap();
    f.diary.asked();
    let whole = reads.whole_series(shown.clone(), true, None).await.unwrap();
    assert_eq!(f.diary.asked(), ["read Yoga-there"]);
    assert_eq!(whole.series.id, shown.id);
    let occurrences: Vec<_> = whole
        .rows
        .iter()
        .map(|row| (&*row.id, &*row.title))
        .collect();
    assert_eq!(occurrences, [(&*override_id(&shown.id, slot), "Pilates")]);
}

/// A meeting is made at another provider, which tells the guests right away: none for an
/// event that is not there yet.
#[tokio::test]
async fn a_new_event_gets_its_meeting_once_it_stands() {
    let f = Fixture::new();
    let coord = Arc::new(RefreshCoordinator::new());
    let reads = f.read_host(&coord);
    let shown = f.creates_later(new_meeting("Lunch")).await;
    let refused = reads.event_for_meeting(&shown.id, CAL).unwrap_err();
    assert_eq!(refused.refusal(), Some(WriteRefusal::EarlierChangeWaits));
    assert_eq!(refused.landed(), Landed::Never);
    let call = reads.event_for_meeting("Call", CAL).unwrap();
    assert_eq!(call.unwrap().id, "Call");

    let shown = f.creates_later(new("Dinner")).await;
    f.later().await;
    let stands = reads.event_for_meeting(&shown.id, CAL).unwrap();
    assert_eq!(stands.unwrap().id, "Dinner-there");
}

/// Its occurrences are its provider's: nothing about a single one can be kept before the
/// series stands, and it says so instead of losing it.
#[tokio::test]
async fn an_occurrence_of_a_new_series_is_left_until_it_stands() {
    let f = Fixture::new();
    let series = f.creates_later(new_series("Yoga")).await;
    let slot = at("19T12:00");
    let opened = Event {
        id: override_id(&series.id, slot),
        ..occurrence_at(&series, slot).unwrap()
    };
    let changed = f.saves_over(opened, title("Pilates")).await;
    let host = f.host();
    let skipped = skip_occurrence(&host, &series.id, slot, CAL, false, None).await;
    for refused in [changed.unwrap_err(), skipped.unwrap_err()] {
        let why = Some(WriteRefusal::EarlierChangeWaits);
        assert_eq!(refused.refusal(), why, "{refused:?}");
        assert_eq!(refused.landed(), Landed::Never);
    }
    assert_eq!(f.diary.asked(), NOTHING);
    assert_eq!(f.listed().len(), 1);
    assert_eq!(f.new_ones(), [series.id]);
}

/// An editor opened before it arrived saves what it became. It names no version of that,
/// so it is laid over what stands there; a field both changed is nobody's to overwrite.
#[tokio::test]
async fn an_editor_opened_before_it_arrived_saves_what_it_became() {
    for both in [false, true] {
        let f = Fixture::new();
        let opened = f.creates_later(new("Lunch")).await;
        f.later().await;
        f.diary.elsewhere("Lunch-there", place("Turin"));
        f.reads("Lunch-there");
        let saved = match both {
            true => f.saves_over(opened, place("Milan")).await,
            false => f.saves_over(opened, title("Dinner")).await,
        };
        let there = f.diary.row("Lunch-there").unwrap();
        assert_eq!(there.location.as_deref(), Some("Turin"));
        if both {
            assert!(matches!(saved.unwrap_err(), Error::Conflict(_)));
            continue;
        }
        assert_eq!(saved.unwrap().id, "Lunch-there");
        assert_eq!(there.title, "Dinner");
    }
}

/// So is what else you do from a view that still shows it under its first name.
#[tokio::test]
async fn what_a_view_from_before_asks_for_is_done_to_what_it_became() {
    let f = Fixture::new();
    let series = f.creates_later(new_series("Yoga")).await;
    f.later().await;
    let slot = at("19T12:00");
    let opened = Event {
        id: override_id(&series.id, slot),
        ..occurrence_at(&series, slot).unwrap()
    };
    f.saves_over(opened, title("Pilates")).await.unwrap();
    let one = override_id("Yoga-there", slot);
    assert_eq!(f.diary.row(&one).unwrap().title, "Pilates");
    let was = |id: &str| f.shown(id).unwrap().was;
    assert_eq!(was("Yoga-there"), Some(series.id.clone()));
    assert_eq!(was(&one), Some(override_id(&series.id, slot)));
    let host = f.host();
    let slot = at("26T12:00");
    let skipped = skip_occurrence(&host, &series.id, slot, CAL, false, None).await;
    assert_eq!(skipped.unwrap(), None);
    let there = f.diary.row("Yoga-there").unwrap();
    assert_eq!(there.recurrence.unwrap().exceptions, [slot]);
    let settled = settle_event(&host, &series.id, CAL, None).await;
    settled.unwrap();
    assert_eq!(f.deletes(&series.id).await.unwrap(), None);
    assert_eq!(f.diary.row("Yoga-there"), None);
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// What builds on what the provider has waits for no event that is not there yet.
#[tokio::test]
async fn a_new_series_is_not_split_before_it_stands() {
    let f = Fixture::new();
    let series = f.creates_later(new_series("Yoga")).await;
    let split = settle_event(&f.host(), &series.id, CAL, Some(series.clone())).await;
    assert_eq!(split.unwrap_err().landed(), Landed::Never);
    assert_eq!(f.diary.asked(), NOTHING);
    assert_eq!(f.listed().len(), 1);
}

/// Cut short before it went out it is created that short; behind a creation nobody knows
/// the end of, the cut follows it.
#[tokio::test]
async fn a_new_series_is_cut_before_it_stands() {
    const SHORT: &str = "FREQ=WEEKLY;UNTIL=20260826T115959Z";
    let cut = |row: &mut Event| {
        row.truncate_tail_overrides = true;
        row.recurrence.as_mut().unwrap().rrule = SHORT.into();
    };
    for is_lost in [false, true] {
        let f = Fixture::new();
        let series = match is_lost {
            true => f.loses(new_series("Yoga"), true).await,
            false => f.creates_later(new_series("Yoga")).await,
        };
        let shown = f.saves(&series.id, cut).await.unwrap();
        assert_eq!(shown.recurrence.unwrap().rrule, SHORT, "lost: {is_lost}");
        assert!(shown.pending.is_some() && !shown.truncate_tail_overrides);
        let asked = f.later().await;
        let is_saved = asked.iter().any(|asked| asked.starts_with("save"));
        assert_eq!(is_saved, is_lost, "{asked:?}");
        let there = f.diary.row("Yoga-there").unwrap();
        assert_eq!(there.recurrence.unwrap().rrule, SHORT);
        assert_eq!(f.how_many("Yoga"), 1);
        assert!(!f.states().iter().any(|state| state.is_open()));
    }
}

/// A series waits with its changed occurrences, which are shown beside it, and is created
/// with them. Where only the series arrived, it is gone on with.
#[tokio::test]
async fn a_new_series_waits_with_its_changed_occurrences() {
    let slot = at("19T12:00");
    let coord = Arc::new(RefreshCoordinator::new());
    for is_lost in [false, true] {
        let f = Fixture::new();
        let reads = f.read_host(&coord);
        let shown = match is_lost {
            true => f.loses(new_with_a_change("Yoga"), true).await,
            false => f.creates_later(new_with_a_change("Yoga")).await,
        };
        let changed = override_id(&shown.id, slot);
        assert_eq!(f.new_ones(), [&*shown.id, &changed]);
        let row = f.shown(&changed).unwrap();
        assert_eq!((&*row.title, row.start), ("Pilates", at("20T12:00")));
        assert_eq!((row.pending, &*row.calendar_id), (shown.pending, CAL));
        let one = reads.event(&changed, Some(CAL)).unwrap().unwrap();
        assert_eq!((&*one.title, one.start), ("Pilates", at("20T12:00")));
        let whole = reads.whole_series(shown.clone(), true, None).await.unwrap();
        assert_eq!(whole.rows.len(), 1);
        assert_eq!((&whole.rows[0].id, whole.rows[0].pending), (&changed, None));
        let asked = f.later().await;
        let last = match is_lost {
            true => "go on with Yoga-there",
            false => "create Yoga in cal-a",
        };
        assert!(asked.iter().any(|asked| asked == last), "{asked:?}");
        assert_eq!(f.states(), [OperationState::Landed]);
        let there = override_id("Yoga-there", slot);
        assert_eq!(f.diary.row(&there).unwrap().title, "Pilates");
        assert_eq!(f.new_ones(), ["Yoga-there", &*there]);
        let whole = reads.whole_series(shown, true, None).await.unwrap();
        let ids: Vec<_> = whole.rows.iter().map(|row| &row.id).collect();
        assert_eq!(ids, [&changed]);
    }
}

/// Another time would leave its changed occurrences without their place, as with a series
/// that stands. Another title does not, and a cut takes those behind it along.
#[tokio::test]
async fn a_new_series_keeps_its_changed_occurrences_while_it_is_changed() {
    let f = Fixture::new();
    let shown = f.creates_later(new_with_a_change("Yoga")).await;
    let changed = override_id(&shown.id, at("19T12:00"));
    let later = |row: &mut Event| {
        row.start = at("12T14:00");
        row.end = at("12T15:00");
    };
    let refused = f.saves(&shown.id, later).await.unwrap_err();
    assert_eq!(refused.refusal(), Some(WriteRefusal::EarlierChangeWaits));
    f.saves(&shown.id, title("Theatre")).await.unwrap();
    assert_eq!(f.new_ones(), [&*shown.id, &changed]);
    let cut = |row: &mut Event| {
        row.truncate_tail_overrides = true;
        row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;UNTIL=20260819T115959Z".into();
    };
    f.saves(&shown.id, cut).await.unwrap();
    assert_eq!(f.new_ones(), std::slice::from_ref(&shown.id));
    assert_eq!(f.later().await[0], "create Theatre in cal-a");
    assert_eq!(f.how_many("Pilates"), 0);
}

/// Moved to another calendar before it stands, it takes them along, with the colours they
/// have on this device alone.
#[tokio::test]
async fn a_new_series_is_moved_with_its_changed_occurrences() {
    let f = Fixture::new();
    let coord = Arc::new(RefreshCoordinator::new());
    let shown = f.creates_later(new_with_a_change("Yoga")).await;
    let red = f.store.local.create_color_label("Red", "#ff0000");
    let red = red.unwrap().id;
    let shared = f.store.db.shared();
    let colours = OverridesRepo::new(&shared);
    let slot = at("19T12:00");
    let changed = override_id(&shown.id, slot);
    colours
        .set_event_color_label(&changed, red.as_str())
        .unwrap();
    let host = f.read_host(&coord);
    let whole = host.whole_series(shown.clone(), true, None).await.unwrap();
    assert_eq!(whole.rows[0].color_label.as_ref(), Some(&red));
    let save = EventSave {
        event: Event {
            calendar_id: "cal-b".into(),
            ..whole.series
        },
        previous_calendar_id: Some(CAL.into()),
        before: Some(shown),
        changed_occurrences: whole.rows,
        may_wait: true,
        kept: None,
    };
    f.offline();
    let moved = update_event(&f.host(), save).await.unwrap();
    assert_eq!(f.new_ones(), NOTHING);
    let account = f.store.cache.created_with(ACC, "cal-b", &moved.id).unwrap();
    assert_eq!(account[0].id, override_id(&moved.id, slot));
    assert_eq!(account[0].calendar_id, "cal-b");
    assert_eq!(f.later().await[0], "create Yoga in cal-b");
    let there = override_id("Yoga-there", slot);
    assert_eq!(f.diary.row(&there).unwrap().calendar_id, "cal-b");
    let kept = colours.list_event_color_overrides().unwrap();
    let kept: Vec<_> = kept.iter().map(|row| row.event_id.as_str()).collect();
    assert_eq!(kept, [there]);
}

/// A surface that leaves the changed occurrences to the provider's own move does not know
/// that none of them stands there: they are not dropped with it. Where the provider moves
/// nothing, the surface asked, and you let them go.
#[tokio::test]
async fn a_new_series_moves_nowhere_without_its_changed_occurrences() {
    for moves in [true, false] {
        let diary = Diary {
            moves,
            ..Diary::default()
        };
        let f = Fixture::with(diary, &[]);
        let shown = f.creates_later(new_with_a_change("Yoga")).await;
        let save = EventSave {
            event: Event {
                calendar_id: "cal-b".into(),
                attendees: vec!["guest@example.org".into()],
                invites_by_file: true,
                ..shown.clone()
            },
            previous_calendar_id: Some(CAL.into()),
            before: Some(shown.clone()),
            changed_occurrences: Vec::new(),
            may_wait: true,
            kept: None,
        };
        let saved = update_event(&f.host(), save).await;
        if !moves {
            assert_eq!(saved.unwrap().calendar_id, "cal-b");
            assert_eq!((f.how_many("Yoga"), f.how_many("Pilates")), (1, 0));
            continue;
        }
        let refused = saved.unwrap_err().refusal();
        assert_eq!(refused, Some(WriteRefusal::EarlierChangeWaits));
        let changed = override_id(&shown.id, at("19T12:00"));
        assert_eq!(f.new_ones(), [&*shown.id, &changed]);
        assert_eq!(f.later().await[0], "create Yoga in cal-a");
        assert_eq!((f.how_many("Yoga"), f.how_many("Pilates")), (1, 1));
    }
}

/// Whole days are spelled as the device reads them where it is now, and so are the
/// changed ones a new series waits with.
#[tokio::test]
async fn a_new_series_of_days_takes_its_changed_days_on_a_journey() {
    for zone in FAR {
        let f = Fixture::new();
        let of = |id: &str, day| Event {
            id: override_id(id, midnight(day)),
            title: "Pilates".into(),
            all_day: true,
            start: midnight(day),
            end: midnight(day + 1),
            ..event("", "")
        };
        let days = of_days("FREQ=DAILY;COUNT=20");
        let new = NewEvent {
            all_day: true,
            start: days.start,
            end: days.end,
            recurrence: days.recurrence,
            changed_occurrences: vec![of("one", 10)],
            ..new("Yoga")
        };
        let shown = f.creates_later(new).await;
        let far = f.is_in(zone).remove(0).1.target.unwrap().start - midnight(3);
        let there = f.store.cache.created_with(ACC, CAL, &shown.id).unwrap();
        let day = midnight(10) + far;
        assert_eq!(there[0].id, override_id(&shown.id, day), "{zone}");
        assert_eq!((there[0].start, there[0].end), (day, midnight(11) + far));
        f.is_home();
        f.later().await;
        assert_eq!(f.states(), [OperationState::Landed], "{zone}");
        let own = f.diary.row(&override_id("Yoga-there", midnight(10)));
        let own = own.unwrap();
        assert_eq!((own.start, own.end), (midnight(10), midnight(11)));
    }
}

/// A calendar that always mails tells the guest of a changed occurrence too, so you are
/// asked first. Any other tells nobody of a series without guests.
#[tokio::test]
async fn a_guest_of_a_changed_occurrence_is_told_with_your_word() {
    for always in [false, true] {
        let f = Fixture::new();
        f.listed_as(|calendar| {
            calendar.supports_scheduling = true;
            calendar.always_notifies_attendees = always;
        });
        let mut new = new_with_a_change("Yoga");
        new.changed_occurrences[0].attendees = vec!["guest@example.org".into()];
        f.creates_later(new).await;
        assert_eq!(f.listed()[0].mails, always.then_some(MailTo::Guests));
        if always {
            assert_eq!(f.later().await, NOTHING);
            f.agrees();
        }
        assert_eq!(f.later().await[0], "create Yoga in cal-a");
    }
}

/// The guest of an occurrence that a cut took from the series before it was created is
/// told nothing.
#[tokio::test]
async fn a_guest_of_an_occurrence_cut_off_is_told_nothing() {
    let f = Fixture::new();
    f.listed_as(|calendar| {
        calendar.supports_scheduling = true;
        calendar.always_notifies_attendees = true;
    });
    let mut new = new_with_a_change("Yoga");
    new.changed_occurrences[0].attendees = vec!["guest@example.org".into()];
    let shown = f.creates_later(new).await;
    let cut = |row: &mut Event| {
        row.truncate_tail_overrides = true;
        row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;UNTIL=20260819T115959Z".into();
    };
    f.saves(&shown.id, cut).await.unwrap();
    assert_eq!(f.listed()[0].mails, None);
    assert_eq!(f.later().await[0], "create Yoga in cal-a");
}

/// A series whose changed occurrences cannot be read any more is not created without
/// them: what becomes of it is yours to say, and they are kept.
#[tokio::test]
async fn a_new_series_is_not_created_without_its_changed_occurrences() {
    let f = Fixture::new();
    f.creates_later(new_with_a_change("Yoga")).await;
    let sql = "UPDATE write_operations SET occurrences_json = '[7]'";
    f.store.db.with_conn(|c| c.execute(sql, [])).unwrap();
    assert_eq!(f.later().await, NOTHING);
    assert_eq!(f.states(), [OperationState::Question]);
    let sql = "SELECT occurrences_json FROM write_operations";
    let read = |c: &Connection| c.query_row(sql, [], |row| row.get::<_, String>(0));
    assert_eq!(f.store.db.with_conn(read).unwrap(), "[7]");
}

/// One that no surface can show, or that nobody lets wait, does not.
#[tokio::test]
async fn not_every_new_event_waits() {
    let f = Fixture::new();
    let imported = NewEvent {
        uid_to_keep: Some("one@example.org".into()),
        ..new("Lunch")
    };
    f.offline();
    let failed = f.creates(imported).await.unwrap_err();
    assert_eq!(failed.landed(), Landed::Never);
    f.offline();
    let create = EventCreate {
        calendar_id: CAL.into(),
        event: new("Lunch"),
        use_calendar_defaults: false,
        may_wait: false,
        asked: Asked::default(),
    };
    assert!(create_event(&f.host(), create).await.is_err());
    assert!(f.listed().is_empty());
    assert_eq!(f.new_ones(), NOTHING);
}

/// One its provider turns away stays in the list alone, and can be tried anew.
#[tokio::test]
async fn a_new_event_turned_away_is_in_the_list_alone() {
    let f = Fixture::new();
    f.creates_later(new("Lunch")).await;
    f.answers(Answer::Fails(Error::server_refused(400, "no")));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Refused]);
    assert_eq!(f.new_ones(), NOTHING);
    let id = f.listed().remove(0).id;
    f.operations.retry(&id).await.unwrap();
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.new_ones(), ["Lunch-there"]);
}

/// So does one asked of Siri that is turned away at once: nobody stands in an editor.
#[tokio::test]
async fn a_spoken_event_turned_away_at_once_is_in_the_list() {
    let f = Fixture::new();
    f.answers(Answer::Fails(Error::server_refused(400, "no")));
    f.creates(new("Lunch")).await.unwrap_err();
    assert!(f.listed().is_empty());
    f.answers(Answer::Fails(Error::server_refused(400, "no")));
    let turned_away = f.creates_by(spoken(), new("Lunch")).await.unwrap();
    assert_eq!(turned_away.pending, Some(PendingMark::NotSaved));
    f.creates_by(spoken(), new("Lunch")).await.unwrap();
    assert_eq!(f.states(), [OperationState::Refused]);
    assert_eq!(f.new_ones(), NOTHING);
    let id = f.listed().remove(0).id;
    f.operations.retry(&id).await.unwrap();
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.new_ones(), ["Lunch-there"]);
}

/// Siri's request is asked for again where Aperio ended before it heard what became of
/// it: that makes no second event, whether the first one waits or stands by now.
#[tokio::test]
async fn a_spoken_event_asked_for_again_is_created_once() {
    for waits in [true, false] {
        let f = Fixture::new();
        if waits {
            f.offline();
        }
        let first = f.creates_by(spoken(), new("Lunch")).await.unwrap();
        assert_eq!(first.pending.is_some(), waits);
        f.creates_by(spoken(), new("Lunch")).await.unwrap();
        assert_eq!(f.listed().len(), usize::from(waits));
        if waits {
            f.later().await;
        }
        f.creates_by(spoken(), new("Lunch")).await.unwrap();
        assert_eq!(f.how_many("Lunch"), 1);
    }
}

/// A series with a gap waits as it is to be. Where an answer got lost it goes out under the
/// same key again, by which its provider can tell that it has it already.
#[tokio::test]
async fn a_new_series_with_a_gap_waits_and_arrives() {
    let f = Fixture::new();
    let shown = f.creates_later(new_with_a_gap("Yoga")).await;
    assert_eq!(shown.recurrence, weekly(&["19T12:00"]));
    assert_eq!(f.new_ones(), std::slice::from_ref(&shown.id));
    f.answers(Answer::Fails(Error::Network("reset".into())));
    f.later().await;
    let tried = f.sent_key();
    let asked = f.later().await;
    assert_eq!(
        asked[..2],
        ["look for Yoga in cal-a", "create Yoga in cal-a"]
    );
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.new_ones(), ["Yoga-there"]);
    assert!(f.is_whole("Yoga"));
    let keys = f.diary.keys.lock().unwrap();
    assert_eq!(Some(&keys[0].0), tried.as_ref());
}

/// Its provider did not find it by its key once. It may stand all the same, so where the
/// next request gets no answer about it either, it is looked for again and keeps its key.
#[tokio::test]
async fn a_lost_series_keeps_its_key_until_it_is_turned_down() {
    let busy = Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account);
    for next in [busy, Error::unreached("no route")] {
        let f = Fixture::new();
        let shown = f.loses(new_with_a_gap("Yoga"), false).await;
        f.answers(Answer::Fails(next));
        let asked = f.later().await;
        assert_eq!(asked, ["look for Yoga in cal-a", "create Yoga in cal-a"]);
        assert!(f.listed()[0].unsure);
        let asked = f.later().await;
        assert_eq!(
            asked[..2],
            ["look for Yoga in cal-a", "create Yoga in cal-a"]
        );
        assert_eq!(f.states(), [OperationState::Landed]);
        assert!(f.is_whole("Yoga"));
        // The first request went out under the one its name here holds.
        let keys = f.diary.keys.lock().unwrap();
        assert_eq!(Some(keys[0].0.as_str()), unique_part(&shown.id));
    }
}

/// Its answer got lost, its provider did not know its key, and turned it down under it:
/// nothing stands. What you changed meanwhile is part of what is tried anew, and the key
/// is used up.
#[tokio::test]
async fn a_lost_series_that_is_turned_down_is_tried_as_you_want_it_now() {
    for refused in [
        Error::Forbidden("not that title".into()),
        Error::deletions_not_kept("time", false, None),
    ] {
        let f = Fixture::new();
        let shown = f.loses(new_with_a_gap("Yoga"), false).await;
        f.saves(&shown.id, title("Pilates")).await.unwrap();
        f.answers(Answer::Fails(refused));
        let asked = f.later().await;
        assert_eq!(asked, ["look for Yoga in cal-a", "create Yoga in cal-a"]);
        assert_eq!(f.states(), [OperationState::Refused]);
        let change = f.listed().remove(0);
        assert!(!change.unsure);
        f.operations.retry(&change.id).await.unwrap();
        assert_eq!(f.states(), [OperationState::Landed]);
        assert_eq!(f.new_ones(), ["Pilates-there"]);
        assert!(f.is_whole("Pilates"));
        let keys = f.diary.keys.lock().unwrap();
        assert_ne!(Some(keys[0].0.as_str()), unique_part(&shown.id));
    }
}

/// Its key is taken there, maybe by what the lost request made. Tried anew it is looked for
/// first, and goes out under the same key.
#[tokio::test]
async fn a_lost_series_whose_key_is_taken_keeps_it() {
    let f = Fixture::new();
    let shown = f.loses(new_with_a_gap("Yoga"), false).await;
    let taken = Error::refused(ErrorClass::Conflict, WriteRefusal::UidTaken, "elsewhere");
    f.answers(Answer::Fails(taken));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Refused]);
    let change = f.listed().remove(0);
    assert!(change.unsure);
    f.diary.asked();
    f.operations.retry(&change.id).await.unwrap();
    assert_eq!(f.diary.asked()[0], "look for Yoga in cal-a");
    assert_eq!(f.states(), [OperationState::Landed]);
    let keys = f.diary.keys.lock().unwrap();
    assert_eq!(Some(keys[0].0.as_str()), unique_part(&shown.id));
}

/// Its provider turned it down, and an earlier try took back what it had made: the key of
/// that one is used up.
#[tokio::test]
async fn a_series_that_was_taken_back_goes_out_under_another_key() {
    let f = Fixture::new();
    f.creates_later(new_with_a_gap("Yoga")).await;
    f.answers(Answer::Fails(Error::deletions_not_kept(
        "time", false, None,
    )));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Refused]);
    let tried = f.sent_key().unwrap();
    let refused = f.listed().remove(0);
    f.operations.retry(&refused.id).await.unwrap();
    assert_eq!(f.states(), [OperationState::Landed]);
    let keys = f.diary.keys.lock().unwrap();
    assert_ne!(keys[0].0, tried, "what is gone may hold it");
}

/// The try whose answer got lost took back what it had made, and its provider still knows
/// that by its key: nobody ever saw it, so it is made anew.
#[tokio::test]
async fn a_series_nobody_ever_saw_is_made_anew() {
    let f = Fixture::new();
    f.loses(new_with_a_gap("Yoga"), true).await;
    f.diary.gone_once_found.store(true, Ordering::Relaxed);
    let asked = f.later().await;
    assert_eq!(asked[0], "look for Yoga in cal-a");
    let made = asked.iter().filter(|asked| asked.starts_with("create"));
    assert_eq!(made.count(), 1);
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.new_ones(), ["Yoga-there"]);
    assert!(f.is_whole("Yoga"));
    let keys = f.diary.keys.lock().unwrap();
    assert_ne!(keys[0].0, keys[1].0);
}

/// What its provider did not finish is gone on with, never made once more. It is shown as
/// it is to be until it is whole.
#[tokio::test]
async fn a_new_series_that_stands_in_part_is_gone_on_with() {
    let f = Fixture::new();
    let name = f.leaves_half("Yoga").await;
    assert!(!f.is_whole("Yoga"));
    assert_eq!(f.new_ones(), std::slice::from_ref(&name));
    let shown = f.shown(&name).unwrap();
    assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
    assert_eq!(shown.recurrence, weekly(&["19T12:00"]));

    // What its provider has of it was read with its calendar, and is found nowhere either.
    let ids = f.stored().into_iter().map(|row| row.id);
    assert!(ids.into_iter().any(|id| id == "Yoga-there"));
    assert_eq!(f.finds("\"Yoga\""), ["Yoga"]);

    let asked = f.later().await;
    assert!(
        asked.contains(&"go on with Yoga-there".to_owned()),
        "{asked:?}"
    );
    assert!(!asked.iter().any(|asked| asked.starts_with("create")));
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.new_ones(), ["Yoga-there"]);
    assert!(f.is_whole("Yoga"));
    assert_eq!(f.how_many("Yoga"), 1);
}

/// So it is where the calendar reads it under its address, and is asked for its UID.
#[tokio::test]
async fn a_series_in_part_that_is_read_under_its_address_is_gone_on_with() {
    let by_address = Diary {
        by_address: true,
        ..Diary::default()
    };
    let f = Fixture::with(by_address, &[]);
    f.loses(new_with_a_gap("Yoga"), true).await;
    f.stops();
    for _ in 0..2 {
        let asked = f.later().await;
        let goes_on = "go on with /cal/Yoga.ics|Yoga-there".to_owned();
        assert!(asked.contains(&goes_on), "{asked:?}");
        assert!(!asked.iter().any(|asked| asked.starts_with("create")));
        assert_eq!(f.new_ones().len(), 1);
    }
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.how_many("Yoga"), 1);
    let made = f.diary.row("/cal/Yoga.ics|Yoga-there").unwrap();
    assert_eq!(made.recurrence, weekly(&["19T12:00"]));
}

/// A provider that is out of reach or busy is no failure to finish it, however often.
#[tokio::test]
async fn a_series_in_part_waits_for_its_provider_as_long_as_it_takes() {
    let f = Fixture::new();
    f.leaves_half("Yoga").await;
    let busy = || Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account);
    for _ in 0..GOES_ON {
        f.offline();
        f.later().await;
        let minute = Some(Duration::from_secs(60));
        let stands = Error::created_may_stand("busy", false, minute);
        f.answers(Answer::Fails(stands.with_wait_busy(busy().busy())));
        f.later().await;
        assert_eq!(f.states(), [OperationState::Waiting]);
        for why in [cal_core::PROVIDER_BUSY, cal_core::NO_CONNECTION] {
            f.answers(Answer::Fails(Error::created_may_stand(why, false, None)));
            f.later().await;
            assert_eq!(f.states(), [OperationState::Waiting], "{why}");
        }
        f.answers(Answer::Fails(Error::Network("reset".into())));
        f.later().await;
        assert_eq!(f.states(), [OperationState::Waiting]);
    }
    f.later().await;
    assert_eq!(f.states(), [OperationState::Landed]);
    assert!(f.is_whole("Yoga"));
}

/// While its provider names no time, it waits twice as long each time.
#[tokio::test]
async fn a_series_in_part_waits_longer_each_time() {
    let f = Fixture::new();
    f.leaves_half("Yoga").await;
    let pause = || {
        let sql = "SELECT not_before_ms - anchored_at_ms FROM write_operations";
        let read = |c: &Connection| c.query_row(sql, [], |row| row.get::<_, i64>(0));
        f.store.db.with_conn(read).unwrap()
    };
    let first = pause();
    for times in [2, 4, 8] {
        let hours_ago = "UPDATE write_operations SET not_before_ms = not_before_ms - 36000000,
            anchored_at_ms = anchored_at_ms - 36000000";
        f.store.db.with_conn(|c| c.execute(hours_ago, [])).unwrap();
        let why = cal_core::NO_CONNECTION;
        f.answers(Answer::Fails(Error::created_may_stand(why, false, None)));
        f.operations.run(Run::Due).await;
        assert_eq!(pause(), first * times);
    }
}

/// One that never gets whole is yours after a while. Tried anew it is read as it stands
/// there, and gone on with.
#[tokio::test]
async fn a_series_that_stays_in_part_is_turned_away() {
    let f = Fixture::new();
    f.leaves_half("Yoga").await;
    for _ in 1..GOES_ON {
        assert_eq!(f.states(), [OperationState::Waiting]);
        f.stops();
        f.later().await;
    }
    assert_eq!(f.states(), [OperationState::Refused]);
    let refused = f.listed().remove(0);
    assert!(refused.unsure);
    assert_eq!(f.new_ones(), ["Yoga-there"], "as its provider has it");
    f.diary.asked();
    f.operations.retry(&refused.id).await.unwrap();
    let asked = f.diary.asked();
    assert_eq!(asked[0], "read Yoga-there");
    assert!(!asked.iter().any(|asked| asked.starts_with("create")));
    assert_eq!(f.states(), [OperationState::Landed]);
    assert!(f.is_whole("Yoga"));
}

/// So is one of which its provider turns the rest away for good, at once.
#[tokio::test]
async fn the_rest_of_a_new_series_can_be_turned_away() {
    let f = Fixture::new();
    f.leaves_half("Yoga").await;
    let refused = Error::left_unfinished(Error::Forbidden("no".into()));
    f.answers(Answer::Fails(refused));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Refused]);
    assert!(f.listed()[0].unsure);
    assert_eq!(f.how_many("Yoga"), 1);
}

/// One deleted elsewhere before it was whole does not come back.
#[tokio::test]
async fn a_series_in_part_deleted_elsewhere_stays_gone() {
    for while_sent in [true, false] {
        let f = Fixture::new();
        f.leaves_half("Yoga").await;
        match while_sent {
            true => f.answers(Answer::Fails(Error::NotFound("gone".into()))),
            false => f.diary.rows.lock().unwrap().clear(),
        }
        if while_sent {
            f.later().await;
            assert_eq!(f.states(), [OperationState::Waiting], "it is read first");
            f.diary.rows.lock().unwrap().clear();
        }
        let asked = f.later().await;
        assert!(!asked.iter().any(|asked| asked.starts_with("create")));
        assert_eq!(f.new_ones(), NOTHING);
        assert_eq!(f.how_many("Yoga"), 0);
        assert_eq!(f.states(), [OperationState::Landed]);
    }
}

/// What you change or delete meanwhile comes behind it, whether its provider answered or
/// was out of reach.
#[tokio::test]
async fn a_series_in_part_is_changed_and_deleted_once_it_is_whole() {
    for offline in [true, false] {
        for deleted in [true, false] {
            let f = Fixture::new();
            let name = f.leaves_half("Yoga").await;
            if offline {
                f.offline();
                f.later().await;
            }
            if deleted {
                f.deletes(&name).await.unwrap();
                f.later().await;
                f.later().await;
                assert_eq!((f.how_many("Yoga"), f.new_ones().len()), (0, 0));
                continue;
            }
            f.saves(&name, title("Pilates")).await.unwrap();
            assert_eq!(f.listed().len(), 2);
            f.later().await;
            f.later().await;
            assert_eq!(f.new_ones(), ["Yoga-there"]);
            let there = f.diary.row("Yoga-there").unwrap();
            assert_eq!(there.title, "Pilates");
            assert_eq!(there.recurrence, weekly(&["19T12:00"]));
        }
    }
}

/// Turned away and tried anew after somebody deleted it, it does not come back either.
#[tokio::test]
async fn a_series_seen_in_part_is_not_made_anew() {
    let f = Fixture::new();
    f.leaves_half("Yoga").await;
    for _ in 1..GOES_ON {
        f.stops();
        f.later().await;
    }
    let refused = f.listed().remove(0);
    f.diary.rows.lock().unwrap().clear();
    f.diary.asked();
    f.operations.retry(&refused.id).await.unwrap();
    let asked = f.diary.asked();
    assert!(!asked.iter().any(|asked| asked.starts_with("create")));
    assert_eq!(f.how_many("Yoga"), 0);
}

/// Before its guests get mail of a series in part you are asked. It is shown once meanwhile,
/// as it is to be, and gone on with once you agreed.
#[tokio::test]
async fn a_meeting_in_part_asks_before_it_is_gone_on_with() {
    for agrees in [true, false] {
        let f = Fixture::new();
        let series = NewEvent {
            recurrence: new_with_a_gap("Yoga").recurrence,
            ..new_meeting("Yoga")
        };
        let name = f.loses(series, true).await.id;
        f.later().await;
        let asks = f.listed().remove(0);
        assert!(asks.asks_for_mail);
        assert_eq!(f.new_ones(), std::slice::from_ref(&name));
        f.diary.asked();
        assert!(f.operations.decide(&asks.id, agrees).unwrap());
        let asked = f.later().await;
        assert!(!asked.iter().any(|asked| asked.starts_with("create")));
        let shown = if agrees { "Yoga-there" } else { &name };
        assert_eq!(f.new_ones(), [shown]);
        assert_eq!(f.is_whole("Yoga"), agrees);
    }
}

/// Discarded, it asks whether what its provider has of it stays: as far as it got, or not at
/// all. So does one that was turned away.
#[tokio::test]
async fn a_series_in_part_can_be_discarded() {
    for (stays, refused) in [(true, false), (false, false), (true, true), (false, true)] {
        let f = Fixture::new();
        let name = f.leaves_half("Yoga").await;
        if refused {
            let no = Error::left_unfinished(Error::Forbidden("no".into()));
            f.answers(Answer::Fails(no));
            f.later().await;
        }
        let change = f.listed().remove(0);
        assert!(change.in_part && change.since.is_none());
        assert!(f.operations.discard(&change.id).unwrap());
        let asks = f.listed().remove(0);
        assert_eq!(asks.state, OperationState::Question);
        assert_eq!((asks.since, asks.reason), (Some(SeriesSince::InPart), None));
        assert_eq!(
            f.new_ones(),
            std::slice::from_ref(&name),
            "it is shown once"
        );
        assert_eq!(
            f.later().await,
            NOTHING,
            "nothing goes out before you answer"
        );

        f.ties(&name);
        assert!(f.operations.decide(&asks.id, stays).unwrap());
        if stays {
            // So does what you tied to it here.
            assert_eq!(f.tied_in(CAL, "Yoga-there").len(), 5);
        } else {
            let deletion = f.listed().remove(0);
            assert!(!deletion.of_a_move, "you said that it goes");
        }
        // Until its deletion arrived it is shown as going.
        assert_eq!(f.new_ones(), ["Yoga-there"]);
        let mark = f.shown("Yoga-there").unwrap().pending;
        assert_eq!(mark, (!stays).then_some(PendingMark::Deleting));
        let asked = f.later().await;
        let deleted = asked.iter().any(|it| it.starts_with("delete Yoga-there"));
        assert_eq!(deleted, !stays, "{asked:?}");
        assert_eq!(f.diary.row("Yoga-there").is_some(), stays);
        assert_eq!(f.new_ones().len(), usize::from(stays));
        // Its meeting follows it now.
        let mut open = f.listed();
        open.retain(|it| it.state.is_open() && it.list_id == CAL);
        assert_eq!(open, []);
    }
}

/// So does one that asks about its mail, where you do not want that.
#[tokio::test]
async fn a_meeting_in_part_you_do_not_send_asks_what_stays() {
    let f = Fixture::new();
    let series = NewEvent {
        recurrence: new_with_a_gap("Yoga").recurrence,
        ..new_meeting("Yoga")
    };
    f.loses(series, true).await;
    f.later().await;
    let id = f.listed().remove(0).id;
    assert!(f.operations.decide(&id, false).unwrap());
    let asks = f.listed().remove(0);
    assert_eq!(
        (asks.since, asks.asks_for_mail),
        (Some(SeriesSince::InPartTold), false)
    );
    assert!(f.operations.decide(&id, false).unwrap());
    let asked = f.later().await;
    assert!(
        asked.contains(&"delete Yoga-there in cal-a, told".to_owned()),
        "{asked:?}"
    );
    assert!(f.diary.row("Yoga-there").is_none());
}
