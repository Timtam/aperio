//! One date of a series can have a meeting of its own. That of the series leaves it out then,
//! and each of the two goes and stays for itself.

use super::split::{goes_on, TWICE};
use super::*;
use crate::cache::unbounded_window;
use crate::event_save::split::{split_series, SeriesSplit, SeriesSplitOutcome};

/// The date of [`mondays`] on that day, by its id.
fn id_of(day: u32) -> String {
    override_id("ev-1", date(day))
}

/// The date of 10 August with the link of a meeting of its own.
fn apart() -> Event {
    with_other(row_of(10))
}

fn with_other(event: Event) -> Event {
    Event {
        location: Some(OTHER.into()),
        description: Some(format!("Join: {OTHER}")),
        ..event
    }
}

/// [`apart`] as a date of [`moved_to_ten`], on that day.
fn at_ten(day: u32) -> Event {
    let ten = date(day) + Duration::hours(2);
    Event {
        id: override_id("ev-1", ten),
        start: ten,
        end: ten + Duration::hours(1),
        ..apart()
    }
}

/// `event` with the link of no meeting.
fn bare(event: Event) -> Event {
    Event {
        location: None,
        description: Some("Agenda".into()),
        ..event
    }
}

impl Office {
    /// The date has m-10 for its own.
    fn bind_date(&self, date: &Event, origin: Origin) {
        let shared = self.store.db.shared();
        let bound = MeetingsRepo::new(&shared).bind_to(date, ("webex", "m-10"), OTHER, origin);
        bound.unwrap();
    }

    /// [`mondays`] with a meeting, and [`apart`] with one of its own. Both services know.
    async fn with_apart(provider: Provider) -> Self {
        let mut office = Self::with(&mondays(), Provider::default(), Rooms::default());
        caches(&office.store, &[mondays(), apart()]);
        office.bind_date(&apart(), Origin::Made);
        let told = office.saves(mondays()).await;
        assert_eq!(told, ["change m-9, not on 08-10"]);
        office.answers(provider);
        office
    }

    /// Which events' meetings did not take yet what became of those.
    fn looks_again(&self) -> Vec<String> {
        let came = self.store.db.with_read_conn(crate::meetings::came);
        came.unwrap().into_iter().map(|(_, id)| id).collect()
    }

    /// Every meeting took all there is to take.
    fn settles(&self) {
        let sql = "UPDATE event_meetings SET came = NULL";
        self.store.db.with_conn(|c| c.execute(sql, [])).unwrap();
    }

    /// The question about the meeting before the event is deleted: how many more go.
    fn asks(&self, id: &str) -> Option<u32> {
        let asked = self.meetings().before_deletion(&at(id, "cal-a"));
        asked.unwrap().map(|asked| asked.more)
    }

    /// Delete the event with what meetings it has.
    async fn deletes_with(&self, id: &str) -> cal_core::Result<()> {
        let meetings = self.meetings();
        let gone = meetings.delete_event(id, Some("cal-a"), false, true, true);
        gone.await.map(drop)
    }

    /// The meetings there are, each by the event that has it.
    fn whose(&self) -> Vec<(String, String)> {
        let own = self.own().into_iter();
        let mut whose: Vec<_> = own.map(|own| (own.meeting_id, own.event_id)).collect();
        whose.sort();
        whose
    }
}

/// The two meetings, by the events that have them.
fn two(series: &str, date: &str) -> Vec<(String, String)> {
    vec![
        ("m-10".to_owned(), date.to_owned()),
        ("m-9".to_owned(), series.to_owned()),
    ]
}

/// The meeting is made for that one date, and its link stands there alone. An editor opened
/// before saves what it changed.
#[tokio::test]
async fn one_date_gets_a_meeting_of_its_own() {
    let office = Office::new(Provider::default(), Rooms::default());
    caches(&office.store, &[bare(mondays())]);
    let opened = office.meetings().reads.event_or_date(&id_of(10), "cal-a");
    let opened = opened.unwrap().unwrap();
    let made = office.attach(&id_of(10), "cal-a").await.unwrap();
    assert_eq!(made.id, id_of(10));
    assert_eq!(made.location.as_deref(), Some(LINK));
    assert_eq!(office.rooms.asked(), ["make Standup []"]);
    let update = format!("update {} in cal-a", id_of(10));
    assert_eq!(office.provider.asked(), [update]);
    assert_eq!(office.bound(), [id_of(10)]);
    assert_eq!(office.own()[0].starts_at, date(10).to_rfc3339());
    assert_eq!(office.row("ev-1").location, None);

    let save = EventSave {
        event: titled(&opened, "Review"),
        previous_calendar_id: None,
        before: Some(opened),
        changed_occurrences: Vec::new(),
        may_wait: false,
        kept: None,
    };
    let saved = update_event(&host(&office.store), save).await.unwrap();
    assert_eq!(saved.location.as_deref(), Some(LINK));
    assert_eq!(office.rooms.asked(), ["change m-9 Review"]);
}

/// The meeting of the series leaves out a date that has its own, and has it again once that is
/// removed.
#[tokio::test]
async fn a_date_with_a_meeting_of_its_own_is_not_in_that_of_the_series() {
    let mut office = Office::with(&mondays(), Provider::default(), Rooms::default());
    // Its link leads to the meeting of the series, so it has one.
    let second = office.attach(&id_of(10), "cal-a").await;
    assert_eq!(second.unwrap_err().class(), ErrorClass::InvalidInput);
    office.meets(Rooms {
        again: true,
        ..Rooms::default()
    });
    assert!(office.saves(bare(row_of(10))).await.is_empty());
    office.attach(&id_of(10), "cal-a").await.unwrap();
    assert_eq!(
        office.rooms.asked(),
        ["make Standup []", "change m-9, not on 08-10"]
    );
    assert_eq!(office.whose(), two("ev-1", &id_of(10)));
    // What becomes of the date is told its own meeting.
    let there = office.row(&id_of(10));
    let later = titled(&there, "Review");
    assert_eq!(office.saves(later).await, ["change m-10 Review"]);

    office.detach(&id_of(10), "cal-a").await.unwrap();
    assert_eq!(office.bound(), ["ev-1"]);
    assert_eq!(office.row(&id_of(10)).location, None);
    let again = format!("change m-9 08:00-09:00 {WEEKLY}, 08-10 on 08-10 08:00 Review");
    assert_eq!(office.rooms.asked(), ["drop m-10, telling", &again]);
}

/// The meeting of the series is removed from one of its dates. The link goes from every date
/// that has a row, and a date without one is not given one for it.
#[tokio::test]
async fn the_meeting_of_a_series_goes_from_all_its_dates() {
    let office = Office::with(&mondays(), Provider::default(), Rooms::default());
    let changed = titled(&row_of(10), "Review");
    caches(&office.store, &[mondays(), changed]);
    // Nobody joins that one any more.
    let over = linked(event("over", "cal-b"));
    fill(&office.store.cache, "cal-b", &[over]);
    let cleared = office.detach(&id_of(17), "cal-a").await.unwrap().unwrap();
    assert_eq!((cleared.id, cleared.location), (id_of(17), None));
    assert_eq!(office.rooms.asked(), ["drop m-9, telling"]);
    let mut asked = office.provider.asked();
    asked.sort();
    let of_date = format!("update {} in cal-a", id_of(10));
    assert_eq!(asked, ["update ev-1 in cal-a".to_owned(), of_date]);
    assert!(office.bound().is_empty());
    for id in ["ev-1", &id_of(10)] {
        assert_eq!(office.row(id).location, None);
    }
}

/// The same with a meeting Aperio did not make: the dates of a series are its own, whatever
/// else may lead there.
#[tokio::test]
async fn an_adopted_meeting_goes_from_all_dates_of_its_series() {
    let office = Office::new(Provider::default(), Rooms::default());
    let over = Event {
        start: "2020-08-10T08:00:00Z".parse().unwrap(),
        end: "2020-08-10T09:00:00Z".parse().unwrap(),
        ..row_of(24)
    };
    caches(
        &office.store,
        &[mondays(), titled(&row_of(10), "Review"), over],
    );
    let other = Event {
        start: clock(8),
        end: clock(9),
        ..linked(event("other", "cal-b"))
    };
    fill(&office.store.cache, "cal-b", &[other]);
    office.bind_as(&mondays(), Origin::Adopted);
    office.detach("ev-1", "cal-a").await.unwrap();
    let mut asked = office.provider.asked();
    asked.sort();
    let of_date = format!("update {} in cal-a", id_of(10));
    assert_eq!(asked, ["update ev-1 in cal-a".to_owned(), of_date]);
}

/// An editor is told whether the meeting is the date's own or that of its series.
#[tokio::test]
async fn a_date_says_whose_meeting_it_has() {
    let office = Office::with_apart(standing(&mondays())).await;
    for (id, whose, of_series) in [
        (id_of(17), "m-9", true),
        (id_of(10), "m-10", false),
        ("ev-1".to_owned(), "m-9", false),
    ] {
        let known = office.meetings().inspect(at(&id, "cal-a")).await.unwrap();
        assert_eq!(known.binding.unwrap().meeting_id, whose);
        assert_eq!(known.of_series, of_series);
    }
}

/// A meeting of another program becomes that of the series where the date has it from there.
#[tokio::test]
async fn a_link_a_date_has_from_its_series_is_that_of_the_series() {
    let takes_over = |id: String, meeting: &str, link: &str| AdoptMeetingRequest {
        at: at(&id, "cal-a"),
        account_id: "webex".into(),
        meeting_id: meeting.into(),
        join_url: link.into(),
    };
    let office = Office::new(Provider::default(), Rooms::default());
    caches(&office.store, &[mondays(), apart()]);
    let own = office.meetings().adopt(takes_over(id_of(17), "m-9", LINK));
    assert_eq!(own.unwrap().event_id, "ev-1");
    let own = office
        .meetings()
        .adopt(takes_over(id_of(10), "m-10", OTHER));
    assert_eq!(own.unwrap().event_id, id_of(10));
    // That one is told at once that it leaves the date out.
    assert_eq!(office.hears().await, ["change m-9, not on 08-10"]);
}

/// A date with a link of its own had it in no meeting of the series, and nothing is left to
/// save once that is removed.
#[tokio::test]
async fn a_series_has_a_date_again_that_lost_its_meeting() {
    let office = Office::with_apart(standing(&mondays())).await;
    caches(&office.store, &[mondays(), bare(row_of(10))]);
    office.settles();
    let runner = tokio::spawn(office.store.operations.clone().keep_running());
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    office.detach(&id_of(10), "cal-a").await.unwrap();
    assert!(office.provider.asked().is_empty());
    // All its dates are named anew, and none is left out.
    let again = format!("change m-9 08:00-09:00 {WEEKLY}");
    let mut heard = office.rooms.asked();
    if heard.len() < 2 {
        heard.extend(office.is_asked().await);
    }
    runner.abort();
    assert_eq!(heard, ["drop m-10, telling", &again]);
}

/// The calendar would tell the guests of a date, but that knows of none. So the service does,
/// also where nobody changed the date before.
#[tokio::test]
async fn the_service_tells_the_guests_a_date_does_not_know() {
    let office = Office::new(Provider::default(), Rooms::default());
    office.list(["cal-a", "cal-b"].map(|id| Calendar {
        supports_scheduling: true,
        ..calendar(id)
    }));
    caches(&office.store, &[bare(mondays())]);
    office.bind_date(&apart(), Origin::Made);
    office.detach(&id_of(10), "cal-a").await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-10, telling"]);
    assert!(office.bound().is_empty());
}

/// The meeting of the series has other dates than that of a date only where these are two.
#[tokio::test]
async fn a_date_with_the_meeting_of_its_series_is_in_it() {
    let office = Office::with(&mondays(), Provider::default(), Rooms::default());
    caches(&office.store, &[mondays(), row_of(10)]);
    let shared = office.store.db.shared();
    let same =
        MeetingsRepo::new(&shared).bind_to(&row_of(10), ("webex", "m-9"), LINK, Origin::Made);
    same.unwrap();
    assert!(office.saves(mondays()).await.is_empty());
    // It is one meeting to delete, too.
    assert_eq!(office.asks("ev-1"), Some(0));
}

/// Nobody has read yet what the date with a meeting of its own became. The series knows of it
/// all the same.
#[tokio::test]
async fn a_date_nobody_has_read_yet_is_left_out() {
    let office = Office::with(&mondays(), Provider::default(), Rooms::default());
    office.bind_date(&apart(), Origin::Made);
    assert_eq!(office.saves(mondays()).await, ["change m-9, not on 08-10"]);
}

/// A date has the meeting of its series, which stays with the others. One of its own can go
/// with it, and with the whole series.
#[tokio::test]
async fn a_question_counts_the_meetings_of_the_dates() {
    let office = Office::with_apart(standing(&mondays())).await;
    assert_eq!(office.asks(&id_of(17)), None);
    assert_eq!(office.asks(&id_of(10)), Some(0));
    assert_eq!(office.asks("ev-1"), Some(1));
    // An event that is over needs no meeting any more.
    let over = with_other(event("over", "cal-b"));
    fill(&office.store.cache, "cal-b", &[over]);
    assert_eq!(office.asks("ev-1"), Some(1));
    fill(&office.store.cache, "cal-b", &[]);
    // Another date leads to that of the first, and goes with the series only.
    caches(&office.store, &[mondays(), apart(), with_other(row_of(24))]);
    assert_eq!(office.asks(&id_of(10)), None);
    assert_eq!(office.asks("ev-1"), Some(1));
    // One that was taken out before left its meeting for good.
    let out = Event {
        cancelled: true,
        ..apart()
    };
    caches(&office.store, &[mondays(), out]);
    assert_eq!(office.asks("ev-1"), Some(0));
    caches(&office.store, &[mondays(), apart()]);
    // A room stays with its account.
    office.bind_date(&apart(), Origin::Room);
    assert_eq!(office.asks("ev-1"), Some(0));

    // Only one of the dates has a meeting.
    let office = Office::new(Provider::default(), Rooms::default());
    caches(&office.store, &[bare(mondays()), apart()]);
    office.bind_date(&apart(), Origin::Made);
    assert_eq!(office.asks("ev-1"), Some(0));
    office.deletes_with("ev-1").await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-10"]);
    assert!(office.bound().is_empty());
}

/// With the whole series go the meetings of its dates, at once or once the deletion arrived.
/// One that another event leads to as well stays.
#[tokio::test]
async fn the_meetings_of_the_dates_go_with_the_series() {
    let office = Office::with_apart(Provider::default()).await;
    office.deletes_with("ev-1").await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-9", "drop m-10"]);
    assert!(office.bound().is_empty());

    let away = Provider {
        unreached: &["delete"],
        ..standing(&mondays())
    };
    let mut office = Office::with_apart(away).await;
    office.deletes_with("ev-1").await.unwrap();
    assert!(office.rooms.asked().is_empty());
    office.answers(standing(&mondays()));
    office.later().await;
    office.later().await;
    let mut dropped = office.rooms.asked();
    dropped.sort();
    assert_eq!(dropped, ["drop m-10", "drop m-9"]);
    assert!(office.bound().is_empty());

    let office = Office::with_apart(Provider::default()).await;
    let names_it = Event {
        start: clock(8),
        end: clock(9),
        ..with_other(event("other", "cal-b"))
    };
    fill(&office.store.cache, "cal-b", &[names_it]);
    office.deletes_with("ev-1").await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-9"]);
    assert_eq!(office.bound(), [id_of(10)]);
}

/// The series has other dates since, and nobody read yet what became of the one with a meeting
/// of its own. That goes with the series. The meeting of one you deleted alone does not: you
/// were asked about it then.
#[tokio::test]
async fn the_meeting_of_a_date_that_is_no_more_goes_with_the_series() {
    let office = Office::with_apart(Provider::default()).await;
    office.saves(moved_to_ten(&mondays())).await;
    assert_eq!(office.asks("ev-1"), Some(1));
    caches(&office.store, &[moved_to_ten(&mondays())]);
    assert_eq!(office.asks("ev-1"), Some(1));

    let office = Office::with_apart(standing(&mondays())).await;
    let meetings = office.meetings();
    let skipped = meetings.skip_occurrence("ev-1", date(10), "cal-a", false, false, true);
    skipped.await.unwrap();
    assert_eq!(office.asks("ev-1"), Some(0));
}

/// A copy of a date takes over its meeting once that is gone, and is deleted with it.
#[tokio::test]
async fn the_meeting_of_a_date_that_is_gone_goes_with_its_copy() {
    let office = Office::with_apart(standing(&mondays())).await;
    let copy = Event {
        start: clock(8),
        end: clock(9),
        ..with_other(event("copy", "cal-b"))
    };
    fill(&office.store.cache, "cal-b", &[copy]);
    let meetings = office.meetings();
    let skipped = meetings.skip_occurrence("ev-1", date(10), "cal-a", false, false, true);
    skipped.await.unwrap();
    let gone = meetings.delete_event("copy", Some("cal-b"), false, true, true);
    gone.await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-10"]);
    assert_eq!(office.bound(), ["ev-1"]);
}

/// A copy of the series takes over its meeting once that is gone. It is the copy's then, and
/// not that of one of its dates.
#[tokio::test]
async fn the_meeting_of_a_series_that_is_gone_goes_to_none_of_the_dates() {
    let office = Office::new(Provider::default(), Rooms::default());
    let gone = Event {
        id: "gone".into(),
        ..mondays()
    };
    office.bind_as(&gone, Origin::Made);
    let copy = Event {
        id: "copy".into(),
        calendar_id: "cal-b".into(),
        ..mondays()
    };
    fill(&office.store.cache, "cal-b", &[copy]);
    let of_date = at(&override_id("copy", date(10)), "cal-b");
    let known = office.meetings().inspect(of_date).await.unwrap();
    assert_eq!(known.binding.unwrap().meeting_id, "m-9");
    assert!(known.of_series);
}

/// The series was not deleted after all. The next deletion may leave the meetings alone.
#[tokio::test]
async fn the_meetings_of_the_dates_stay_with_a_series_that_does() {
    let refused = Provider {
        refused: &["delete"],
        ..standing(&mondays())
    };
    let mut office = Office::with_apart(refused).await;
    office.deletes_with("ev-1").await.unwrap_err();
    office.answers(Provider {
        unreached: &["delete"],
        ..standing(&mondays())
    });
    let host = host(&office.store);
    let waits = delete_event(&host, "ev-1", Some("cal-a"), false, true, None).await;
    assert!(waits.unwrap().is_some());
    office.answers(standing(&mondays()));
    office.later().await;
    office.later().await;
    let deletion = office.listed(OperationKind::DeleteEvent).remove(0);
    assert_eq!(deletion.state, OperationState::Landed);
    assert!(office.rooms.asked().is_empty());
    assert_eq!(office.whose(), two("ev-1", &id_of(10)));
}

/// A series with the same id in another calendar is another one, and so are its dates.
#[tokio::test]
async fn the_dates_of_a_series_elsewhere_are_not_its_own() {
    let office = Office::with_apart(standing(&mondays())).await;
    let elsewhere = Event {
        calendar_id: "cal-b".into(),
        ..with_other(row_of(17))
    };
    let shared = office.store.db.shared();
    let m11 = ("webex", "m-11");
    let m11 = MeetingsRepo::new(&shared).bind_to(&elsewhere, m11, OTHER, Origin::Made);
    m11.unwrap();
    assert_eq!(office.asks("ev-1"), Some(1));
    office.deletes_with("ev-1").await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-9", "drop m-10"]);
    assert_eq!(office.bound(), [id_of(17)]);
}

/// The series moves to another calendar, and its dates with their meetings along with it.
#[tokio::test]
async fn the_meetings_of_the_dates_move_with_the_series() {
    let office = Office::with_apart(Provider::default()).await;
    let save = EventSave {
        event: Event {
            calendar_id: "cal-b".into(),
            ..mondays()
        },
        previous_calendar_id: Some("cal-a".into()),
        before: Some(mondays()),
        changed_occurrences: vec![apart()],
        may_wait: false,
        kept: None,
    };
    let there = update_event(&host(&office.store), save).await.unwrap();
    assert_eq!(there.calendar_id, "cal-b");
    let date = override_id(&there.id, date(10));
    assert_eq!(office.whose(), two(&there.id, &date));
}

/// One date is deleted with its own meeting. That of the series stays as it is, and so does
/// the date's where you did not ask for it.
#[tokio::test]
async fn the_meeting_of_a_date_goes_with_that_date() {
    for with_meeting in [true, false] {
        let office = Office::with_apart(standing(&mondays())).await;
        let meetings = office.meetings();
        let skipped =
            meetings.skip_occurrence("ev-1", date(10), "cal-a", false, with_meeting, true);
        skipped.await.unwrap();
        let (dropped, bound): (&[&str], _) = match with_meeting {
            true => (&["drop m-10"], vec!["ev-1".to_owned()]),
            false => (&[], vec!["ev-1".to_owned(), id_of(10)]),
        };
        assert_eq!(office.rooms.asked(), dropped);
        let mut left = office.bound();
        left.sort();
        assert_eq!(left, bound);
    }
    // A date without one asks for none.
    let office = Office::with_apart(standing(&mondays())).await;
    let meetings = office.meetings();
    let skipped = meetings.skip_occurrence("ev-1", date(17), "cal-a", false, true, true);
    skipped.await.unwrap();
    assert_eq!(office.rooms.asked(), ["change m-9, not on 08-17"]);
    // And its row is deleted like it.
    let office = Office::with_apart(standing(&mondays())).await;
    office.deletes_with(&id_of(10)).await.unwrap();
    assert_eq!(office.rooms.asked(), ["drop m-10"]);
    assert_eq!(office.bound(), ["ev-1"]);
}

/// A date that becomes an event of its own keeps its meeting.
#[tokio::test]
async fn a_date_that_leaves_its_series_keeps_its_own_meeting() {
    let office = Office::with_apart(standing(&mondays())).await;
    let mine = NewEvent {
        start: date(11),
        end: date(11) + Duration::hours(1),
        ..new_event("Mine")
    };
    office.detaches_as(mine, "cal-a", "ev-1").await;
    assert_eq!(office.whose(), two("ev-1", "made"));
    assert_eq!(office.rooms.asked(), ["change m-10 Mine 08:00-09:00"]);
}

/// The event a date was to become is discarded before it stands. The date is back in its
/// series, with its meeting.
#[tokio::test]
async fn a_date_that_stays_in_its_series_has_its_own_meeting_again() {
    let away = Provider {
        unreached: &["create"],
        ..standing(&mondays())
    };
    let office = Office::with_apart(away).await;
    office.detaches("cal-a", "ev-1").await;
    let name = office.whose()[0].1.clone();
    assert!(cal_core::operation::is_own_name(&name));
    office.settles();
    office.discard(OperationKind::CreateEvent);
    assert_eq!(office.whose(), two("ev-1", &id_of(10)));
    assert_eq!(office.looks_again(), [id_of(10), "ev-1".to_owned()]);
    let known = office.meetings().inspect(at(&id_of(10), "cal-a")).await;
    assert_eq!(known.unwrap().binding.unwrap().meeting_id, "m-10");
}

/// Its calendar was read meanwhile, and the date is another there.
#[tokio::test]
async fn a_date_that_stays_in_its_series_is_described_as_it_is_now() {
    let away = Provider {
        unreached: &["create"],
        ..standing(&mondays())
    };
    let office = Office::with_apart(away).await;
    office.detaches("cal-a", "ev-1").await;
    let now = Event {
        title: "Mine and yours".into(),
        ..apart()
    };
    caches(&office.store, &[mondays(), now]);
    office.discard(OperationKind::CreateEvent);
    let own = office
        .own()
        .into_iter()
        .find(|own| own.meeting_id == "m-10");
    let own = own.unwrap();
    assert_eq!(
        (own.event_id, own.title),
        (id_of(10), "Mine and yours".into())
    );
}

/// The event a date was to become is turned away, so the date is in its series. Deleting the
/// other then leaves it there with its meeting.
#[tokio::test]
async fn a_date_whose_event_was_turned_away_keeps_its_meeting() {
    let away = Provider {
        unreached: &["create"],
        ..standing(&mondays())
    };
    let mut office = Office::with_apart(away).await;
    office.detaches("cal-a", "ev-1").await;
    let name = office.whose()[0].1.clone();
    office.answers(Provider {
        refused: &["create"],
        ..standing(&mondays())
    });
    office.later().await;
    let meetings = office.meetings();
    let gone = meetings.delete_event(&name, Some("cal-b"), false, true, true);
    gone.await.unwrap();
    office.later().await;
    assert_eq!(office.whose(), two("ev-1", &id_of(10)));
    assert!(office.rooms.asked().is_empty());
}

/// The event a date was to become is deleted before it stands, and the date with it. So is its
/// meeting, where you want that. One that stays is no more that of a date.
#[tokio::test]
async fn a_date_deleted_before_it_leaves_its_series_takes_its_meeting_along() {
    for (step, with_meeting) in [("create", true), ("create", false), ("lost", true)] {
        let mut office = Office::with_apart(match step {
            "lost" => Provider {
                lost: &["create"],
                ..standing(&mondays())
            },
            _ => Provider {
                unreached: &["create"],
                ..standing(&mondays())
            },
        })
        .await;
        office.detaches("cal-a", "ev-1").await;
        let name = office.whose()[0].1.clone();
        let meetings = office.meetings();
        let gone = meetings.delete_event(&name, Some("cal-b"), false, with_meeting, true);
        gone.await.unwrap();
        office.answers(standing(&mondays()));
        office.later().await;
        office.later().await;
        let mut heard = office.rooms.asked();
        heard.retain(|asked| asked.contains("m-10"));
        let mut bound = office.bound();
        bound.sort();
        match with_meeting {
            true => assert_eq!(
                (heard, bound),
                (vec!["drop m-10".into()], vec!["ev-1".into()])
            ),
            false => assert_eq!((heard, bound), (vec![], vec![name, "ev-1".into()])),
        }
    }
}

/// The same, but the date was given its meeting again meanwhile, by the link in it. It has that
/// once.
#[tokio::test]
async fn a_date_that_has_its_meeting_again_has_it_once() {
    let away = Provider {
        unreached: &["create"],
        ..standing(&mondays())
    };
    let office = Office::with_apart(away).await;
    office.detaches("cal-a", "ev-1").await;
    office.bind_date(&apart(), Origin::Adopted);
    office.discard(OperationKind::CreateEvent);
    assert_eq!(office.whose(), two("ev-1", &id_of(10)));
}

/// Exchange names another version of the series with every save. Its dates are named after it.
#[tokio::test]
async fn the_meeting_of_a_date_is_found_by_a_newer_version_of_its_series() {
    let mints = Provider {
        mints: true,
        ..Provider::default()
    };
    let series = Event {
        id: "S:ev-1|a".into(),
        ..mondays()
    };
    let of = |series: &str| Event {
        id: override_id(series, date(10)),
        ..apart()
    };
    let office = Office::with(&series, mints, Rooms::default());
    caches(&office.store, &[series.clone(), of("S:ev-1|a")]);
    office.bind_date(&of("S:ev-1|a"), Origin::Made);
    office.saves(series).await;
    let newer = "S:ev-1|a+";
    assert_eq!(office.asks(newer), Some(1));
    let meetings = office.meetings();
    let known = meetings.inspect(at(&of(newer).id, "cal-a")).await;
    assert_eq!(known.unwrap().binding.unwrap().meeting_id, "m-10");
    office.deletes_with(newer).await.unwrap();
    assert!(office.bound().is_empty());
}

/// The series moves to another time, and its dates are others then. The one with a meeting of
/// its own is known by the link once somebody read the calendar.
#[tokio::test]
async fn the_meeting_of_a_date_follows_that_to_another_time() {
    let office = Office::with_apart(Provider::default()).await;
    let series = moved_to_ten(&mondays());
    let told = office.saves(series.clone()).await;
    assert_eq!(told, [format!("change m-9 10:00-11:00 {WEEKLY}")]);
    // Which date it is by now nobody knows before that.
    assert!(office.hears().await.is_empty());
    assert_eq!(office.looks_again(), [id_of(10), "ev-1".to_owned()]);
    let there = at_ten(10);
    caches(&office.store, &[series, there.clone()]);
    let mut heard = office.hears().await;
    heard.extend(office.is_asked().await);
    heard.sort();
    assert_eq!(
        heard,
        ["change m-10 10:00-11:00", "change m-9, not on 08-10"]
    );
    assert_eq!(office.whose(), two("ev-1", &there.id));
}

/// The same where the series has no meeting itself. The rows from before the save are still
/// there, and none of them is taken for what became of the date.
#[tokio::test]
async fn a_date_waits_until_its_calendar_is_read() {
    let series = bare(mondays());
    let office = Office::new(Provider::default(), Rooms::default());
    caches(&office.store, &[series.clone(), apart()]);
    office.bind_date(&apart(), Origin::Made);
    let later = moved_to_ten(&series);
    office.saves(later.clone()).await;
    assert!(office.hears().await.is_empty());
    assert_eq!(office.looks_again(), [id_of(10)]);
    caches(&office.store, &[later, at_ten(10)]);
    office.hears().await;
    assert_eq!(office.whose(), [("m-10".to_owned(), at_ten(10).id)]);
}

/// The old place of the date is still in the calendar, cancelled, and has the link as well.
/// Another date leads there too, and has a meeting of its own.
#[tokio::test]
async fn the_meeting_of_a_date_goes_to_none_that_is_cancelled_or_has_one() {
    let office = Office::with_apart(Provider::default()).await;
    let series = moved_to_ten(&mondays());
    office.saves(series.clone()).await;
    let shared = office.store.db.shared();
    let m11 = ("webex", "m-11");
    let m11 = MeetingsRepo::new(&shared).bind_to(&at_ten(3), m11, OTHER, Origin::Made);
    m11.unwrap();
    let cancelled = Event {
        cancelled: true,
        ..apart()
    };
    let rows = [series, cancelled, at_ten(3), at_ten(10)];
    caches(&office.store, &rows);
    office.hears().await;
    let whose = office.whose();
    assert_eq!(whose[0], ("m-10".to_owned(), at_ten(10).id));
}

/// Two dates have the link, and none of them is the one with the meeting. None is taken for
/// it, and nothing is asked about it again.
#[tokio::test]
async fn the_meeting_of_a_date_goes_to_none_of_two() {
    let office = Office::with_apart(Provider::default()).await;
    let series = moved_to_ten(&mondays());
    office.saves(series.clone()).await;
    let there = [series, at_ten(17), at_ten(24)];
    caches(&office.store, &there);
    let mut heard = office.hears().await;
    heard.retain(|asked| asked.contains("m-10"));
    assert!(heard.is_empty());
    assert_eq!(office.whose(), two("ev-1", &id_of(10)));
    // The calendar was not read as far as that date yet.
    assert_eq!(office.looks_again(), [id_of(10)]);
    let cache = &office.store.cache;
    let read = cache.replace_calendar_events(ACC, "cal-a", unbounded_window(), &there);
    read.unwrap();
    assert!(office.hears().await.is_empty());
    assert!(office.looks_again().is_empty());
}

/// A series is split. The dates of the new part take their meetings along.
#[tokio::test]
async fn the_meetings_of_the_dates_go_over_to_the_new_part() {
    let office = Office::with_apart(standing(&mondays())).await;
    let third = with_other(row_of(24));
    let shared = office.store.db.shared();
    let m11 = MeetingsRepo::new(&shared).bind_to(&third, ("webex", "m-11"), OTHER, Origin::Made);
    m11.unwrap();
    caches(&office.store, &[mondays(), apart(), third]);
    let split = SeriesSplit {
        opened: mondays(),
        head_rule: TWICE.into(),
        cut_at: date(17),
        tells: false,
        tail: EventCreate {
            calendar_id: "cal-a".into(),
            event: goes_on(&mondays(), date(17)),
            use_calendar_defaults: false,
            may_wait: false,
            asked: Asked::default(),
        },
        private_reminders: None,
        kept: None,
    };
    let done = split_series(&host(&office.store), split).await.unwrap();
    assert!(matches!(done, SeriesSplitOutcome::Done { .. }));
    let mut whose = office.whose();
    whose.retain(|(meeting, _)| meeting != "m-9");
    let with = |meeting: &str, id: String| (meeting.to_owned(), id);
    assert_eq!(
        whose,
        [
            with("m-10", id_of(10)),
            with("m-11", override_id("made", date(24)))
        ]
    );
    // It is looked at once the new part has been read.
    assert!(office
        .looks_again()
        .contains(&override_id("made", date(24))));
}
