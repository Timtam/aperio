//! "This and all following" that waits: both parts are shown at once, the new one goes out
//! first, and the old one is cut only once that stands.

use std::time::Duration;

use cal_core::{BusyDetail, BusyReach, ErrorClass};
use chrono::TimeZone;

use super::links::before;
use super::new_events::new;
use super::occurrences::{midnight, of_days, standup, FAR, SEVENTEENTH, TENTH};
use super::*;
use crate::event_save::{
    split_series, update_event, EventCreate, EventSave, SeriesSplit, SeriesSplitOutcome,
};
use crate::meetings::{MeetingsRepo, Origin};
use crate::operations::SeriesSince;
use crate::overrides::OverridesRepo;
use crate::write_fixture::learns_caldav;

/// "Standup" goes on as "Planning" from the 17th on.
fn planning(f: &Fixture) -> SeriesSplit {
    let mut tail = new("Planning");
    (tail.start, tail.end) = (at("17T08:00"), at("17T09:00"));
    tail.recurrence = weekly(&[]);
    SeriesSplit {
        opened: f.shown("Standup").unwrap(),
        head_rule: "FREQ=WEEKLY;UNTIL=20260816T235959Z".into(),
        cut_at: at("17T08:00"),
        tells: false,
        tail: EventCreate {
            calendar_id: CAL.into(),
            event: tail,
            use_calendar_defaults: false,
            may_wait: true,
            asked: Default::default(),
        },
        private_reminders: None,
        kept: None,
    }
}

fn with_guests(mut split: SeriesSplit) -> SeriesSplit {
    split.tail.event.attendees = split.opened.attendees.clone();
    split.tail.event.send_invitations = true;
    split.tells = true;
    split
}

/// A fixture whose "Standup" has a guest.
fn a_meeting() -> Fixture {
    let f = standup(false);
    let mut rows = f.diary.rows.lock().unwrap().clone();
    for row in &mut rows {
        if row.id == "Standup" {
            row.attendees = vec!["ada@example.org".into()];
        }
    }
    *f.diary.rows.lock().unwrap() = rows.clone();
    let cache = &f.store.cache;
    cache
        .replace_calendar_events(ACC, CAL, august(), &rows)
        .unwrap();
    f
}

impl Fixture {
    /// Both parts of `split`, as they are shown now.
    async fn splits(&self, split: SeriesSplit) -> (Event, Event) {
        match split_series(&self.host(), split).await {
            Ok(SeriesSplitOutcome::Done { head, tail }) => (*head, *tail),
            other => panic!("{other:?}"),
        }
    }

    /// [`Self::splits`] without a connection.
    async fn splits_later(&self) -> (Event, Event) {
        self.offline();
        let parts = self.splits(planning(self)).await;
        self.diary.asked();
        parts
    }

    /// The new part stands, and the cut waits.
    async fn cuts_later(&self, split: SeriesSplit) -> (Event, Event) {
        self.answers(Answer::Goes);
        self.offline();
        let (head, tail) = self.splits(split).await;
        assert_eq!((tail.pending, tail.id.as_str()), (None, "Planning-there"));
        assert_eq!(head.pending, Some(PendingMark::NotSent));
        self.diary.asked();
        (head, tail)
    }

    fn is_cut(&self) -> bool {
        let series = self.shown("Standup").unwrap().recurrence.unwrap();
        series.rrule.contains("UNTIL")
    }

    fn is_cut_there(&self) -> bool {
        let series = self.diary.row("Standup").unwrap().recurrence.unwrap();
        series.rrule.contains("UNTIL")
    }

    /// The titles shown of the series, without those that are on their way out.
    fn titles(&self) -> Vec<String> {
        let shown = self.shown_in(august()).into_iter();
        let shown = shown.filter(|row| !cal_core::operation::is_leaving(row.pending));
        let titles = shown.map(|row| row.title);
        titles.filter(|title| title != "Call").collect()
    }

    fn stands(&self, title: &str) -> bool {
        let rows = self.diary.rows.lock().unwrap();
        rows.iter().any(|row| row.title == title)
    }

    /// How much the journal keeps of splits and of anything else.
    fn kept_of_splits(&self) -> i64 {
        let kept = |c: &rusqlite::Connection| {
            let sql = "SELECT (SELECT COUNT(*) FROM write_operations)
                            + (SELECT COUNT(*) FROM series_splits)";
            c.query_row(sql, [], |r| r.get(0))
        };
        self.store.db.with_conn(kept).unwrap()
    }

    /// The change that cuts "Standup".
    fn the_cut(&self) -> PendingChange {
        let mut listed = self.listed().into_iter();
        listed
            .find(|change| change.list_id == CAL && !change.id.is_empty() && is_cut(change))
            .unwrap()
    }
}

fn is_cut(change: &PendingChange) -> bool {
    matches!(&change.what, Some(PendingWhat::Event(what)) if what.fields == [EventPart::Repeat])
}

fn turned_away() -> Answer {
    Answer::Fails(Error::server_refused(403, "read only"))
}

/// The new part goes out first, and the old one is cut after that. The list has one entry.
#[tokio::test]
async fn both_parts_wait_and_the_new_one_goes_first() {
    let f = standup(false);
    let (head, tail) = f.splits_later().await;
    let waits = Some(PendingMark::NotSent);
    assert_eq!((head.pending, tail.pending), (waits, waits));
    assert!(f.is_cut());
    assert_eq!(f.titles(), ["Standup", "Planning"]);
    assert_eq!(f.listed().len(), 1);
    assert!(!f.is_cut_there());

    let asked = f.later().await;
    let place = |what: &str| asked.iter().position(|call| call.starts_with(what));
    let (made, cut) = (place("create Planning in cal-a"), place("save Standup"));
    assert!(made.is_some() && made < cut, "{asked:?}");
    assert!(f.is_cut_there());
    assert_eq!(f.titles(), ["Planning", "Standup"]);
    assert!(f.shown_in(august()).iter().all(|row| row.pending.is_none()));
    assert!(f.states().iter().all(|state| !state.is_open()));
}

/// Wherever Aperio ends while it splits a series, it goes on when it runs again: nothing is
/// there twice, and nothing is missing.
#[tokio::test]
async fn a_split_aperio_ended_in_goes_on() {
    for ends in ["before create", "after create", "before save", "after save"] {
        let f = standup(false);
        *f.diary.ends.lock().unwrap() = Some(ends);
        let host = f.host();
        let splitting = split_series(&host, planning(&f));
        let ended = tokio::time::timeout(Duration::from_millis(200), splitting).await;
        assert!(ended.is_err(), "{ends}: {ended:?}");
        // While it goes out right away, nothing of it is pending.
        assert!(!f.is_cut() && f.listed().is_empty(), "{ends}");
        // Without a connection the series is shown cut from then on, and the list says it.
        f.offline();
        f.later().await;
        assert!(f.is_cut(), "{ends}");
        let states = f.states().into_iter();
        let open = states.filter(|state| state.is_open()).count();
        assert_eq!(open, usize::from(ends != "after save"), "{ends}");

        let mut asked = f.later().await;
        asked.extend(f.later().await);
        assert!(f.is_cut_there(), "{ends}: {asked:?}");
        let rows = f.diary.rows.lock().unwrap().clone();
        let made = rows.iter().filter(|row| row.title == "Planning").count();
        assert_eq!(made, 1, "{ends}: {asked:?}");
        let cache = &f.store.cache;
        let read = cache.replace_calendar_events(ACC, CAL, august(), &rows);
        read.unwrap();
        assert_eq!(f.titles(), ["Planning", "Standup"], "{ends}");
        let waits = |row: &Event| row.pending.is_some();
        assert!(!f.shown_in(august()).iter().any(waits), "{ends}");
        assert!(f.states().iter().all(|state| !state.is_open()), "{ends}");
    }
}

/// A series that is split right away is in no list of what is pending, and nothing of it is
/// kept once it is done.
#[tokio::test]
async fn a_split_that_goes_at_once_is_no_pending_change() {
    let f = standup(false);
    f.splits(planning(&f)).await;
    assert!(f.is_cut_there());
    assert_eq!(f.listed().len(), 0);
    assert_eq!(f.kept_of_splits(), 0);
}

/// It is shown cut as soon as Aperio runs again, though its account is stopped.
#[tokio::test]
async fn a_split_aperio_ended_in_is_shown_in_a_stopped_account() {
    let f = standup(false);
    *f.diary.ends.lock().unwrap() = Some("before create");
    let host = f.host();
    let splitting = split_series(&host, planning(&f));
    let ended = tokio::time::timeout(Duration::from_millis(200), splitting).await;
    assert!(ended.is_err());
    f.operations.pause(ACC, true).unwrap();
    f.later().await;
    assert!(f.is_cut());
    assert_eq!(f.titles(), ["Standup", "Planning"]);
    assert_eq!(f.listed().len(), 1);
}

/// Where the cut is turned away right away, the new part is taken back, and nothing of it
/// stays in the list. Where it waits, its guests hear of it without another question.
#[tokio::test]
async fn a_cut_that_fails_at_once_is_said_at_once() {
    let f = a_meeting();
    f.answers(Answer::Goes);
    f.answers(turned_away());
    let outcome = split_series(&f.host(), with_guests(planning(&f))).await;
    let taken_back = matches!(outcome, Ok(SeriesSplitOutcome::TakenBack { .. }));
    assert!(taken_back, "{outcome:?}");
    assert!(!f.stands("Planning") && !f.is_cut());
    assert!(f.listed().is_empty(), "{:?}", f.listed());
    assert_eq!(f.kept_of_splits(), 0);

    f.cuts_later(with_guests(planning(&f))).await;
    f.later().await;
    assert!(f.is_cut_there(), "{:?}", f.listed());
}

/// Deleted while it is split right away, the whole series is meant, as it is shown: that is not
/// forgotten where the new part is turned away, however often you said it.
#[tokio::test]
async fn a_series_deleted_while_it_is_split_goes_though_no_new_part_comes() {
    for times in [1, 2] {
        let f = standup(false);
        *f.diary.ends.lock().unwrap() = Some("before create");
        let host = f.host();
        let splitting = split_series(&host, planning(&f));
        let ended = tokio::time::timeout(Duration::from_millis(200), splitting).await;
        assert!(ended.is_err());
        for _ in 0..times {
            let deleted = delete_event(&host, "Standup", Some(CAL), false, true, None).await;
            assert!(deleted.is_ok(), "{deleted:?}");
        }
        f.answers(turned_away());
        f.later().await;
        assert!(!f.stands("Planning") && !f.stands("Standup"), "{times}");
    }
}

/// A new part that is turned away right away leaves nothing of the split behind.
#[tokio::test]
async fn a_split_that_is_refused_at_once_never_was() {
    let f = standup(false);
    f.answers(turned_away());
    let refused = split_series(&f.host(), planning(&f)).await.unwrap_err();
    assert!(refused.never_landed(), "{refused:?}");
    assert!(!f.is_cut() && f.listed().is_empty());
    f.saves("Standup", title("Daily")).await.unwrap();
    assert_eq!(f.kept_of_splits(), 0);
    f.splits(planning(&f)).await;
    assert!(f.is_cut_there());
}

/// The private reminders of the series are with its new part as soon as that stands.
#[tokio::test]
async fn a_new_part_made_at_once_has_the_private_reminders() {
    let f = standup(false);
    let mut split = planning(&f);
    split.private_reminders = Some(before(15));
    let (_, tail) = f.splits(split).await;
    assert_eq!(tail.id, "Planning-there");
    let shared = f.store.db.shared();
    let kept = crate::event_reminders::EventRemindersRepo::new(&shared);
    let row = kept.get(CAL, &tail.id).unwrap().unwrap();
    assert_eq!(row.reminders, before(15));
}

/// Nothing is gone from the cut on where the new part is turned away.
#[tokio::test]
async fn a_new_part_that_is_turned_away_leaves_the_series_whole() {
    let f = standup(false);
    f.splits_later().await;
    f.answers(turned_away());
    f.later().await;
    assert!(!f.is_cut());
    assert!(!f.is_cut_there());
    assert_eq!(f.titles(), ["Standup"]);
    let listed = f.listed();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].state, OperationState::Refused);
    assert_eq!(f.operations.news().unwrap().len(), 1);

    // Tried again, both are on their way as before.
    f.operations.retry(&listed[0].id).await.unwrap();
    f.later().await;
    assert!(f.is_cut_there());
    assert_eq!(f.titles(), ["Planning", "Standup"]);
}

/// Dropped before it goes out, it was never split.
#[tokio::test]
async fn a_split_that_is_dropped_leaves_the_series_whole() {
    let f = standup(false);
    f.splits_later().await;
    f.operations.discard(&f.listed()[0].id).unwrap();
    assert!(!f.is_cut());
    assert_eq!(f.titles(), ["Standup"]);
    assert_eq!(f.listed().len(), 0);
    assert!(f.later().await.iter().all(|call| call.starts_with("read")));
    assert!(!f.is_cut_there());
}

/// The series goes on elsewhere, and both would stand beside each other: the new part is
/// deleted again where the old one cannot be cut.
#[tokio::test]
async fn a_cut_that_is_turned_away_takes_the_new_part_back() {
    for stands_already in [false, true] {
        let f = standup(false);
        match stands_already {
            true => drop(f.cuts_later(planning(&f)).await),
            false => {
                f.splits_later().await;
                f.answers(Answer::Goes);
            }
        }
        f.answers(turned_away());
        f.later().await;
        f.later().await;
        assert!(!f.is_cut(), "{stands_already}");
        assert!(!f.stands("Planning"), "{stands_already}");
        assert_eq!(f.titles(), ["Standup"]);
        let cut = f.the_cut();
        assert_eq!(cut.state, OperationState::Refused);

        // Tried again, the new part is made anew first.
        f.operations.retry(&cut.id).await.unwrap();
        f.later().await;
        f.later().await;
        assert!(f.stands("Planning"), "{stands_already}");
        assert!(f.is_cut_there(), "{stands_already}");
        assert_eq!(f.titles(), ["Planning", "Standup"]);
    }
}

/// The guests heard of the new part, so you are asked whether both stay.
#[tokio::test]
async fn you_are_asked_where_the_guests_know_of_the_new_part() {
    for both_stay in [true, false] {
        let f = a_meeting();
        f.cuts_later(with_guests(planning(&f))).await;
        f.answers(turned_away());
        f.later().await;
        let cut = f.the_cut();
        assert_eq!(cut.state, OperationState::Question);
        assert_eq!(cut.since, Some(SeriesSince::UncutTold));
        assert!(f.stands("Planning"));

        assert!(f.operations.decide(&cut.id, both_stay).unwrap());
        let asked = f.later().await;
        assert_eq!(f.stands("Planning"), both_stay);
        assert!(!f.is_cut());
        let told = "delete Planning-there in cal-a, told".to_string();
        assert_eq!(asked.contains(&told), !both_stay, "{asked:?}");
    }
}

/// You drop the cut of a series whose new part stands: whether that goes too is asked.
#[tokio::test]
async fn dropping_the_cut_asks_about_the_new_part() {
    for both_stay in [true, false] {
        let f = standup(false);
        f.cuts_later(planning(&f)).await;
        f.operations.discard(&f.the_cut().id).unwrap();
        let cut = f.the_cut();
        assert_eq!(cut.since, Some(SeriesSince::Uncut));
        assert!(f.operations.decide(&cut.id, both_stay).unwrap());
        f.later().await;
        assert_eq!(f.stands("Planning"), both_stay);
        assert!(!f.is_cut() && !f.is_cut_there());
    }
}

/// Only the cut waits where the new part arrived.
#[tokio::test]
async fn the_cut_alone_waits_once_the_new_part_stands() {
    let f = standup(false);
    f.cuts_later(planning(&f)).await;
    assert!(f.is_cut());
    assert_eq!(f.listed().len(), 1);
    let asked = f.later().await;
    assert!(asked.contains(&"save Standup".to_string()), "{asked:?}");
    assert!(!asked.iter().any(|call| call.starts_with("create")));
    assert!(f.is_cut_there() && f.stands("Planning"));
}

/// Until it is cut the series takes place as it did: it is not moved, given other times nor
/// split again. Another title goes along.
#[tokio::test]
async fn a_series_that_waits_to_be_cut_keeps_its_times() {
    let f = standup(false);
    f.splits_later().await;
    let waits = Some(cal_core::WriteRefusal::EarlierChangeWaits);
    let later = f
        .saves("Standup", |row| row.end = at("03T10:00"))
        .await
        .unwrap_err();
    assert_eq!(later.refusal(), waits);
    // So it is for a save that cannot wait itself.
    let opened = f.shown("Standup").unwrap();
    let at_once = EventSave {
        event: Event {
            end: at("03T10:00"),
            ..opened.clone()
        },
        previous_calendar_id: None,
        before: Some(opened),
        changed_occurrences: Vec::new(),
        may_wait: false,
        kept: None,
    };
    let at_once = update_event(&f.host(), at_once).await.unwrap_err();
    assert_eq!(at_once.refusal(), waits);
    // Nor is it ended elsewhere: that would be another cut.
    let ended = |row: &mut Event| {
        let repeat = row.recurrence.as_mut().unwrap();
        repeat.rrule = "FREQ=WEEKLY;UNTIL=20260810T080000Z".into();
    };
    let ended = f.saves("Standup", ended).await.unwrap_err();
    assert_eq!(ended.refusal(), waits);
    // "Delete this and all following" is such a cut, and names no event it was opened as.
    let mut shorter = f.shown("Standup").unwrap();
    let repeat = shorter.recurrence.as_mut().unwrap();
    repeat.rrule = "FREQ=WEEKLY;UNTIL=20260810T075959Z".into();
    shorter.truncate_tail_overrides = true;
    let shorter = EventSave {
        event: shorter,
        previous_calendar_id: None,
        before: None,
        changed_occurrences: Vec::new(),
        may_wait: true,
        kept: None,
    };
    let shorter = update_event(&f.host(), shorter).await.unwrap_err();
    assert_eq!(shorter.refusal(), waits);
    let again = split_series(&f.host(), planning(&f)).await.unwrap_err();
    assert_eq!(again.refusal(), waits);
    let opened = f.shown("Standup").unwrap();
    let moved = EventSave {
        event: Event {
            calendar_id: "cal-b".into(),
            ..opened.clone()
        },
        previous_calendar_id: Some(CAL.into()),
        before: Some(opened),
        changed_occurrences: Vec::new(),
        may_wait: true,
        kept: None,
    };
    let moved = update_event(&f.host(), moved).await.unwrap_err();
    assert_eq!(moved.refusal(), waits);

    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.later().await;
    f.later().await;
    assert_eq!(f.titles(), ["Planning", "Daily"]);
    assert!(f.is_cut_there());
}

/// Somebody deleted one of its dates since, and changed another: the new part takes both.
#[tokio::test]
async fn dates_changed_meanwhile_go_along() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    f.splits_later().await;
    let mut row = f.diary.row("Standup").unwrap();
    row.recurrence = weekly(&["24T08:00"]);
    row.location = Some("Room 1".into());
    let mut apart = occurrence_at(&row, at("31T08:00")).unwrap();
    apart.id = cal_core::override_id("Standup", at("31T08:00"));
    apart.title = "Retro".into();
    f.puts("Standup", row);
    f.puts(&apart.id.clone(), apart);
    f.later().await;
    let there = f.diary.row("Planning-there").unwrap();
    // What it says as a whole goes along as well, but for what you gave the new part.
    assert_eq!(there.location.as_deref(), Some("Room 1"));
    assert_eq!(there.recurrence.unwrap().exceptions, [at("24T08:00")]);
    assert!(f.stands("Retro") && f.is_cut_there());
}

/// Somebody gave the whole series other times since: whether it is split then is asked.
#[tokio::test]
async fn a_series_with_other_times_by_now_is_asked_about() {
    let f = standup(false);
    f.splits_later().await;
    let mut row = f.diary.row("Standup").unwrap();
    row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;INTERVAL=2".into();
    f.puts("Standup", row);
    f.later().await;
    let change = f.listed().remove(0);
    assert_eq!(change.state, OperationState::Question);
    assert_eq!(change.since, Some(SeriesSince::Times));
    assert!(!f.stands("Planning") && !f.is_cut_there());
    assert!(f.operations.decide(&change.id, true).unwrap());
    f.later().await;
    assert!(f.stands("Planning") && f.is_cut_there());
}

/// One of a date that stays with the old part is no question.
#[tokio::test]
async fn a_date_before_the_cut_is_no_question() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    f.splits_later().await;
    let mut row = f.diary.row("Standup").unwrap();
    row.recurrence = weekly(&["10T08:00"]);
    row.title = "Daily".into();
    let mut apart = occurrence_at(&row, at("03T08:00")).unwrap();
    apart.id = cal_core::override_id("Standup", at("03T08:00"));
    apart.title = "Retro".into();
    f.puts("Standup", row);
    f.puts(&apart.id.clone(), apart);
    f.later().await;
    let titles = f.titles();
    let retros = titles.iter().filter(|title| *title == "Retro");
    assert_eq!(retros.count(), 1, "{titles:?}");
    assert!(f.stands("Planning") && f.is_cut_there());
    let there = f.diary.row("Standup").unwrap();
    assert_eq!(there.title, "Daily");
    assert_eq!(there.recurrence.unwrap().exceptions, [at("10T08:00")]);
}

/// The new part takes the private reminders along while it waits, and the cut takes none from
/// the old one.
#[tokio::test]
async fn both_parts_ring_as_the_series_did() {
    let f = standup(false);
    f.ties("Standup");
    let (_, tail) = f.splits_later().await;
    assert_eq!(f.tied_in(CAL, &tail.id), ["reminders"]);
    f.later().await;
    assert_eq!(f.tied_in(CAL, "Planning-there"), ["reminders"]);
    let left = f.tied_in(CAL, "Standup");
    assert!(
        left.contains(&"reminders") && left.contains(&"meeting"),
        "{left:?}"
    );
}

/// You delete the new part before it goes out: the series ends where you cut it.
#[tokio::test]
async fn a_new_part_deleted_before_it_goes_out_leaves_the_cut() {
    let f = standup(false);
    let (_, tail) = f.splits_later().await;
    f.deletes(&tail.id).await.unwrap();
    assert_eq!(f.titles(), ["Standup"]);
    let asked = f.later().await;
    assert!(
        !asked.iter().any(|call| call.starts_with("create")),
        "{asked:?}"
    );
    assert!(f.is_cut_there());
}

/// Occurrences changed by themselves are split with the series: one ahead of the cut stays.
#[tokio::test]
async fn an_occurrence_ahead_of_the_cut_stays() {
    let f = standup(true);
    f.splits_later().await;
    f.later().await;
    let rows = f.diary.rows.lock().unwrap().clone();
    assert!(rows.iter().any(|row| names_the_same(&row.id, TENTH, false)));
    assert!(!rows
        .iter()
        .any(|row| names_the_same(&row.id, SEVENTEENTH, false)));
}

/// Whatever keeps the new part from going out for now, both wait, and nothing is written.
#[tokio::test]
async fn a_busy_provider_lets_both_parts_wait() {
    let busy = |reach| Error::provider_busy(BusyDetail::TooManyRequests, reach);
    for err in [busy(BusyReach::Account), busy(BusyReach::Family)] {
        let f = standup(false);
        f.answers(Answer::Fails(err));
        let (head, tail) = f.splits(planning(&f)).await;
        assert!(head.pending.is_some() && tail.pending.is_some());
        assert_eq!(f.titles(), ["Standup", "Planning"]);
        assert!(!f.stands("Planning") && !f.is_cut_there());
    }
}

/// The new part goes on in the calendar of another account, and the old one is cut once it
/// stands there.
#[tokio::test]
async fn the_new_part_may_go_on_in_another_account() {
    let f = standup(false);
    let there = Arc::new(Diary::default());
    f.store
        .calendar_account("acc-g", "caldav", there.clone(), &["cal-g"]);
    let no_route = Answer::Fails(Error::unreached("no route"));
    there.writes.lock().unwrap().push_back(no_route);
    let mut split = planning(&f);
    split.tail.calendar_id = "cal-g".into();
    let (head, tail) = f.splits(split).await;
    assert!(head.pending.is_some() && tail.pending.is_some());
    assert_eq!(tail.calendar_id, "cal-g");
    there.asked();

    f.later().await;
    f.later().await;
    assert!(there.asked().contains(&"create Planning in cal-g".into()));
    assert!(f.is_cut_there());
    assert!(f.states().iter().all(|state| !state.is_open()));
}

/// Whole days are the same in another zone, also those of a series that is still to be
/// split.
#[tokio::test]
async fn a_split_of_whole_days_waits_in_another_zone() {
    for zone in FAR {
        let f = Fixture::with(Diary::default(), &[of_days("FREQ=DAILY")]);
        let mut split = planning(&f);
        split.opened = f.shown("Days").unwrap();
        split.head_rule = "FREQ=DAILY;UNTIL=20260816".into();
        split.cut_at = midnight(17);
        let tail = &mut split.tail.event;
        (tail.start, tail.end) = (midnight(17), midnight(18));
        tail.all_day = true;
        tail.recurrence = of_days("FREQ=DAILY").recurrence;
        f.offline();
        f.splits(split).await;
        let begins = || {
            let sql = "SELECT slot_ms FROM series_splits";
            let one = |c: &rusqlite::Connection| c.query_row(sql, [], |r| r.get::<_, i64>(0));
            let slot = f.store.db.with_conn(one).unwrap();
            DateTime::from_timestamp_millis(slot).unwrap()
        };
        assert_eq!(begins(), midnight(17));
        f.is_in(zone);
        let clock = cal_core::Zone::named(zone).unwrap();
        let there = clock.with_ymd_and_hms(2026, 8, 17, 0, 0, 0).unwrap();
        assert_eq!(begins(), there.with_timezone(&Utc), "{zone}");
        f.is_home();
        assert_eq!(begins(), midnight(17), "{zone}");
        f.later().await;
        assert!(f.stands("Planning"), "{zone}: {:?}", f.states());
        assert!(f.states().iter().all(|state| !state.is_open()), "{zone}");
    }
}

/// A date with a meeting of its own keeps that, in the part it is in.
#[tokio::test]
async fn dates_with_meetings_go_on_with_their_part() {
    for stands_already in [false, true] {
        let f = standup(false);
        let shared = f.store.db.shared();
        let meetings = MeetingsRepo::new(&shared);
        for (day, name) in [("10T08:00", "early"), ("24T08:00", "late")] {
            let date = occurrence_at(&f.shown("Standup").unwrap(), at(day)).unwrap();
            let link = format!("https://example.org/{name}");
            let bound = meetings.bind_to(&date, ("webex", name), &link, Origin::Made);
            bound.unwrap();
        }
        match stands_already {
            true => drop(f.cuts_later(planning(&f)).await),
            false => drop(f.splits_later().await),
        }
        f.later().await;
        let bound = |id: &str| {
            let sql = "SELECT COUNT(*) FROM event_meetings WHERE event_id = ?1";
            let one = |c: &rusqlite::Connection| c.query_row(sql, [id], |r| r.get::<_, i64>(0));
            f.store.db.with_conn(one).unwrap()
        };
        let of = |series: &str, day: &str| bound(&cal_core::override_id(series, at(day)));
        assert_eq!(of("Standup", "10T08:00"), 1, "{stands_already}");
        assert_eq!(of("Standup", "24T08:00"), 0, "{stands_already}");
        assert_eq!(of("Planning-there", "24T08:00"), 1, "{stands_already}");
    }
}

/// Made anew after it was taken back, the new part has its changed dates again.
#[tokio::test]
async fn a_new_part_made_anew_has_its_changed_dates() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    let mut split = planning(&f);
    let series = f.shown("Standup").unwrap();
    let mut apart = occurrence_at(&series, at("24T08:00")).unwrap();
    apart.id = cal_core::override_id("Standup", at("24T08:00"));
    apart.title = "Retro".into();
    split.tail.event.changed_occurrences = vec![apart];
    f.cuts_later(split).await;
    assert!(f.stands("Retro"));
    f.answers(turned_away());
    f.later().await;
    f.later().await;
    f.offline();
    f.operations.retry(&f.the_cut().id).await.unwrap();
    // Until then they are shown as dates of the new part that is to come.
    let shown = f.shown_in(august());
    let shown = |title: &str| shown.iter().find(|row| row.title == title).unwrap();
    assert_eq!(
        cal_core::series_master_id(&shown("Retro").id),
        shown("Planning").id
    );
    f.later().await;
    f.later().await;
    let rows = f.diary.rows.lock().unwrap().clone();
    let retro = rows.iter().find(|row| row.title == "Retro").unwrap();
    assert!(
        retro.id.starts_with("Planning-there::rid::"),
        "{}",
        retro.id
    );
    assert!(f.is_cut_there());
}

/// What else you change of the series is no part of the cut: that is dropped alone.
#[tokio::test]
async fn a_title_stays_where_the_cut_is_dropped() {
    let f = standup(false);
    f.cuts_later(planning(&f)).await;
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.operations.discard(&f.the_cut().id).unwrap();
    assert!(f.operations.decide(&f.the_cut().id, true).unwrap());
    f.later().await;
    f.later().await;
    let there = f.diary.row("Standup").unwrap();
    assert_eq!(there.title, "Daily");
    assert!(!f.is_cut_there() && f.stands("Planning"));
}

impl Fixture {
    /// "Standup" at its provider, as `change` makes it.
    fn becomes(&self, change: impl FnOnce(&mut Event)) {
        let mut row = self.diary.row("Standup").unwrap();
        change(&mut row);
        self.puts("Standup", row);
    }

    /// Its provider has the event as `row` by now, and the calendar was read.
    fn is_read_as(&self, row: Event) {
        self.puts(&row.id.clone(), row);
        let rows = self.diary.rows.lock().unwrap().clone();
        let cache = &self.store.cache;
        let read = cache.replace_calendar_events(ACC, CAL, august(), &rows);
        read.unwrap();
    }

    /// `event` is moved on to `calendar`.
    async fn moves_on(&self, event: Event, calendar: &str) -> cal_core::Result<Event> {
        let from = event.calendar_id.clone();
        let on = EventSave {
            event: Event {
                calendar_id: calendar.into(),
                ..event.clone()
            },
            previous_calendar_id: Some(from),
            before: Some(event),
            changed_occurrences: Vec::new(),
            may_wait: true,
            kept: None,
        };
        update_event(&self.host(), on).await
    }

    fn is_waiting(&self) -> bool {
        self.states().iter().any(|state| state.is_open())
    }
}

const EARLIER: Option<cal_core::WriteRefusal> = Some(cal_core::WriteRefusal::EarlierChangeWaits);

/// Where one of the accounts holds its changes back, the new part does not go out alone.
#[tokio::test]
async fn a_stopped_account_holds_both_parts() {
    let f = standup(false);
    f.operations.pause(ACC, true).unwrap();
    let (head, tail) = f.splits(planning(&f)).await;
    assert!(head.pending.is_some() && tail.pending.is_some());
    f.later().await;
    assert!(!f.stands("Planning") && !f.is_cut_there());
    f.operations.pause(ACC, false).unwrap();
    f.later().await;
    assert!(f.stands("Planning") && f.is_cut_there());
}

/// The new part stands, and somebody changes a date it has by now: the cut would take that
/// along, so you are asked.
#[tokio::test]
async fn a_date_changed_before_the_cut_goes_is_asked_about() {
    for ends in [true, false] {
        let f = standup(false);
        f.cuts_later(planning(&f)).await;
        f.becomes(|row| row.recurrence = weekly(&["10T08:00", "24T08:00"]));
        f.later().await;
        let cut = f.the_cut();
        assert_eq!(cut.state, OperationState::Question);
        assert_eq!(cut.since, Some(SeriesSince::Dates(1)));
        assert!(!f.is_cut_there() && f.stands("Planning"));

        assert!(f.operations.decide(&cut.id, ends).unwrap());
        f.later().await;
        assert_eq!(f.is_cut_there(), ends);
        if !ends {
            let cut = f.the_cut();
            assert_eq!(cut.since, Some(SeriesSince::Uncut));
            assert!(f.operations.decide(&cut.id, false).unwrap());
            f.later().await;
            assert!(!f.stands("Planning"));
        }
        assert!(!f.is_waiting());
    }
}

/// The same for the times of the whole series.
#[tokio::test]
async fn times_changed_before_the_cut_goes_are_asked_about() {
    let f = standup(false);
    f.cuts_later(planning(&f)).await;
    f.becomes(|row| row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;INTERVAL=2".into());
    f.later().await;
    assert_eq!(f.the_cut().since, Some(SeriesSince::Times));
    assert!(!f.is_cut_there());
}

/// The old part cannot be ended any more as somebody changed it: turned away without a word of
/// its provider, the cut takes the new part back as well.
#[tokio::test]
async fn a_cut_nobody_can_send_any_more_takes_the_new_part_back() {
    let f = standup(false);
    f.becomes(|row| row.recurrence = weekly(&["24T08:00"]));
    let row = f.diary.row("Standup").unwrap();
    f.puts("Standup", row.clone());
    let cache = &f.store.cache;
    let rows = f.diary.rows.lock().unwrap().clone();
    cache
        .replace_calendar_events(ACC, CAL, august(), &rows)
        .unwrap();
    f.cuts_later(planning(&f)).await;
    f.becomes(|row| row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;INTERVAL=2".into());
    f.later().await;
    f.later().await;
    assert_eq!(f.the_cut().state, OperationState::Refused);
    assert!(!f.stands("Planning") && !f.is_cut_there());
}

/// The series is gone before it is cut: the new part stands beside nothing, and stays.
#[tokio::test]
async fn the_new_part_stays_where_the_series_is_gone() {
    let f = standup(false);
    f.cuts_later(planning(&f)).await;
    f.diary
        .rows
        .lock()
        .unwrap()
        .retain(|row| row.title != "Standup");
    f.later().await;
    let left = f.listed().remove(0);
    assert_eq!(left.state, OperationState::Refused);
    assert!(f.operations.discard(&left.id).unwrap());
    assert_eq!(f.listed().len(), 0);
    f.later().await;
    assert!(f.stands("Planning"));
}

/// What you change of the new part while the cut waits is in it when it is made anew.
#[tokio::test]
async fn a_new_part_made_anew_is_as_you_changed_it() {
    let f = standup(false);
    f.cuts_later(planning(&f)).await;
    f.reads_all();
    f.answers(Answer::Goes);
    f.saves("Planning-there", title("Planung")).await.unwrap();
    f.answers(turned_away());
    f.later().await;
    f.later().await;
    assert!(!f.stands("Planung"));
    f.operations.retry(&f.the_cut().id).await.unwrap();
    f.later().await;
    f.later().await;
    assert!(f.stands("Planung") && !f.stands("Planning"));
    assert!(f.is_cut_there());
}

/// The new part is created first, and has to be found where the cut takes it back: until the old
/// one is cut it neither moves nor is it split again, whether it stands or not.
#[tokio::test]
async fn a_new_part_stays_where_it_is_until_the_cut() {
    for stands in [true, false] {
        let f = standup(false);
        let (_, tail) = match stands {
            true => f.cuts_later(planning(&f)).await,
            false => f.splits_later().await,
        };
        f.reads_all();
        let moved = f.moves_on(tail.clone(), "cal-b").await.unwrap_err();
        assert_eq!(moved.refusal(), EARLIER, "{stands}");
        let mut again = planning(&f);
        again.opened = f.shown(&tail.id).unwrap();
        let again = split_series(&f.host(), again).await.unwrap_err();
        assert_eq!(again.refusal(), EARLIER, "{stands}");
        f.later().await;
        f.later().await;
        assert!(f.stands("Planning") && f.is_cut_there(), "{stands}");
        f.moves_on(f.shown("Planning-there").unwrap(), "cal-b")
            .await
            .unwrap();
    }
}

/// You opened the new part while it waited, and it was created since: it stays all the same.
#[tokio::test]
async fn a_new_part_opened_before_it_stood_stays_too() {
    let f = standup(false);
    let (_, opened) = f.splits_later().await;
    f.answers(Answer::Goes);
    f.offline();
    f.later().await;
    assert!(
        f.stands("Planning") && !f.is_cut_there(),
        "{:?}",
        f.listed()
    );
    let moved = f.moves_on(opened.clone(), "cal-b").await.unwrap_err();
    assert_eq!(moved.refusal(), EARLIER);
    let mut again = planning(&f);
    again.opened = opened;
    let again = split_series(&f.host(), again).await.unwrap_err();
    assert_eq!(again.refusal(), EARLIER);
}

/// With the account of the old series the cut is gone, and the new part is an event like any
/// other.
#[tokio::test]
async fn a_new_part_moves_on_once_its_series_is_gone() {
    let f = standup(false);
    let there = Arc::new(Diary::default());
    (f.store).calendar_account("acc-g", "caldav", there.clone(), &["cal-g", "cal-h"]);
    let no_route = || Answer::Fails(Error::unreached("no route"));
    there.writes.lock().unwrap().push_back(no_route());
    let mut split = planning(&f);
    split.tail.calendar_id = "cal-g".into();
    let (_, tail) = f.splits(split).await;
    let moved = f.moves_on(tail.clone(), "cal-h").await.unwrap_err();
    assert_eq!(moved.refusal(), EARLIER);
    let gone = |c: &rusqlite::Connection| crate::operations::give_up_account(c, ACC);
    f.store.db.with_conn(gone).unwrap();
    there.writes.lock().unwrap().push_back(no_route());
    f.moves_on(tail, "cal-h").await.unwrap();
}

/// The account is paused, and the series waits to be deleted. You split it all the same: like
/// every other save that keeps it.
#[tokio::test]
async fn a_series_you_split_is_not_deleted_any_more() {
    let f = standup(false);
    f.operations.pause(ACC, true).unwrap();
    f.deletes("Standup").await.unwrap();
    assert_eq!(
        f.shown("Standup").unwrap().pending,
        Some(PendingMark::Deleting)
    );
    f.splits(planning(&f)).await;
    f.operations.pause(ACC, false).unwrap();
    for _ in 0..3 {
        f.later().await;
    }
    assert!(f.stands("Planning") && f.is_cut_there(), "{:?}", f.listed());
}

/// A change of the whole series still waited when you split it. Once it arrives it is no news
/// for the new part, in which you took it back, and nothing to ask about.
#[tokio::test]
async fn what_you_changed_before_you_split_it_is_no_news() {
    let f = standup(false);
    f.operations.pause(ACC, true).unwrap();
    let room = |row: &mut Event| row.location = Some("Room 1".into());
    f.saves("Standup", room).await.unwrap();
    let split = planning(&f);
    assert_eq!(split.opened.location.as_deref(), Some("Room 1"));
    assert_eq!(split.tail.event.location, None);
    f.splits(split).await;
    f.operations.pause(ACC, false).unwrap();
    for _ in 0..4 {
        f.later().await;
    }
    let location = |id: &str| f.diary.row(id).unwrap().location;
    assert_eq!(location("Standup").as_deref(), Some("Room 1"));
    assert_eq!(location("Planning-there"), None);
    assert!(f.is_cut_there() && !f.is_waiting(), "{:?}", f.listed());
}

/// Nor is an end you gave it before.
#[tokio::test]
async fn an_end_you_gave_it_before_is_no_news() {
    let f = standup(false);
    f.operations.pause(ACC, true).unwrap();
    let ends = |row: &mut Event| {
        row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;UNTIL=20260830T235959Z".into();
        row.truncate_tail_overrides = true;
    };
    f.saves("Standup", ends).await.unwrap();
    f.splits(planning(&f)).await;
    f.operations.pause(ACC, false).unwrap();
    for _ in 0..4 {
        f.later().await;
    }
    assert!(f.stands("Planning") && f.is_cut_there(), "{:?}", f.listed());
    assert!(!f.is_waiting(), "{:?}", f.listed());
}

/// What somebody else did meanwhile is news all the same, though it comes back with what you
/// changed before: a date that was deleted, and that the series was called off.
#[tokio::test]
async fn what_comes_back_with_your_change_may_be_news() {
    for called_off in [false, true] {
        let f = standup(false);
        f.operations.pause(ACC, true).unwrap();
        let yours = |row: &mut Event| match called_off {
            true => row.location = Some("Room 1".into()),
            false => {
                row.recurrence.as_mut().unwrap().rrule =
                    "FREQ=WEEKLY;UNTIL=20260906T235959Z".into();
                row.truncate_tail_overrides = true;
            }
        };
        f.saves("Standup", yours).await.unwrap();
        f.splits(planning(&f)).await;
        f.diary.elsewhere("Standup", |row| match called_off {
            true => row.cancelled = true,
            false => {
                let repeat = row.recurrence.as_mut().unwrap();
                repeat.exceptions.push(at("24T08:00"));
            }
        });
        f.operations.pause(ACC, false).unwrap();
        for _ in 0..4 {
            f.later().await;
        }
        if called_off {
            let asks = f.listed();
            assert!(
                asks.iter()
                    .any(|it| it.since == Some(SeriesSince::Cancelled)),
                "{asks:?}"
            );
            continue;
        }
        let new = f.diary.row("Planning-there").unwrap().recurrence.unwrap();
        assert_eq!(new.exceptions, [at("24T08:00")]);
    }
}

/// A date deleted behind the end you gave the series before is in neither part: it is no
/// question, though the new part takes place at another time.
#[tokio::test]
async fn a_date_deleted_behind_your_end_is_no_news() {
    let f = standup(false);
    f.operations.pause(ACC, true).unwrap();
    let yours = |row: &mut Event| {
        row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;UNTIL=20260906T235959Z".into();
        row.truncate_tail_overrides = true;
    };
    f.saves("Standup", yours).await.unwrap();
    let mut split = planning(&f);
    split.tail.event.start += chrono::Duration::hours(2);
    split.tail.event.end += chrono::Duration::hours(2);
    f.splits(split).await;
    f.diary.elsewhere("Standup", |row| {
        let deleted = "2026-09-14T08:00:00Z".parse().unwrap();
        row.recurrence.as_mut().unwrap().exceptions.push(deleted);
    });
    f.operations.pause(ACC, false).unwrap();
    for _ in 0..4 {
        f.later().await;
    }
    assert!(
        f.states().iter().all(|state| !state.is_open()),
        "{:?}",
        f.states()
    );
    assert!(f.diary.row("Planning-there").is_some());
}

/// Aperio asks whether one of its dates is to be deleted: whether the new part has it is for
/// you to say first. One that the old part keeps is no matter.
#[tokio::test]
async fn what_you_are_asked_about_comes_first() {
    for (skipped, comes_first) in [("24T08:00", true), ("10T08:00", false)] {
        let f = standup(false);
        f.offline();
        f.skips(skipped).await.unwrap();
        f.diary
            .elsewhere("Standup", |row| row.title = "Theirs".into());
        f.later().await;
        assert_eq!(f.states(), [OperationState::Question]);
        let split = split_series(&f.host(), planning(&f)).await;
        match comes_first {
            true => assert_eq!(split.unwrap_err().refusal(), EARLIER),
            false => assert!(split.is_ok(), "{split:?}"),
        }
    }
}

/// So it is where it was turned away while you had it open.
#[tokio::test]
async fn a_new_part_turned_away_goes_nowhere_else() {
    let f = standup(false);
    let (_, tail) = f.splits_later().await;
    f.answers(turned_away());
    f.later().await;
    let moved = f.moves_on(tail, "cal-b").await.unwrap_err();
    assert_eq!(moved.refusal(), EARLIER);
    assert_eq!(f.states(), [OperationState::Refused]);
    assert!(!f.is_cut());
}

/// You delete the old part while both wait, and the new one is turned away: you never meant
/// the dates it was to have, so the series stays.
#[tokio::test]
async fn deleting_the_old_part_deletes_no_more_than_that() {
    for (renamed, arrives) in [(false, false), (true, false), (false, true), (true, true)] {
        let f = standup(false);
        f.splits_later().await;
        if renamed {
            f.offline();
            f.saves("Standup", title("Daily")).await.unwrap();
        }
        f.offline();
        f.deletes("Standup").await.unwrap();
        assert_eq!(f.titles(), ["Planning"]);
        f.answers(if arrives { Answer::Goes } else { turned_away() });
        f.later().await;
        f.later().await;
        f.later().await;
        let is_there = f.diary.row("Standup").is_some();
        assert_eq!((is_there, f.stands("Planning")), (!arrives, arrives));
        assert!(arrives || !f.is_cut_there());
        assert!(!f.is_waiting(), "{renamed} {arrives}");
    }
}

/// Deleted once the new part stands, the old one needs no cut any more.
#[tokio::test]
async fn deleting_the_old_part_leaves_the_new_one() {
    let f = standup(false);
    f.cuts_later(planning(&f)).await;
    f.offline();
    f.deletes("Standup").await.unwrap();
    f.later().await;
    f.later().await;
    assert!(f.diary.row("Standup").is_none() && f.stands("Planning"));
    assert!(!f.is_waiting());
}

/// The account the new part was to go to is removed: the series stays whole.
#[tokio::test]
async fn the_series_is_whole_where_the_other_account_goes() {
    let f = standup(false);
    let there = Arc::new(Diary::default());
    f.store
        .calendar_account("acc-g", "caldav", there.clone(), &["cal-g"]);
    let no_route = Answer::Fails(Error::unreached("no route"));
    there.writes.lock().unwrap().push_back(no_route);
    let mut split = planning(&f);
    split.tail.calendar_id = "cal-g".into();
    f.splits(split).await;
    assert!(f.is_cut());
    let gone = |c: &rusqlite::Connection| crate::operations::give_up_account(c, "acc-g");
    f.store.db.with_conn(gone).unwrap();
    assert!(!f.is_cut());
    let left = f.listed();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].state, OperationState::GivenUp);
    assert!(left[0].of_split);
    f.offline();
    f.saves("Standup", |row| row.end = at("03T10:00"))
        .await
        .unwrap();
}

/// A new part in a calendar of this device is deleted there, and you are asked first.
#[tokio::test]
async fn a_new_part_of_this_device_goes_again() {
    let f = standup(false);
    let local = &f.store.local;
    let home = local.create_calendar("Home", None, None, None).unwrap().id;
    let mut split = planning(&f);
    split.tail.calendar_id.clone_from(&home);
    f.offline();
    let (head, tail) = f.splits(split).await;
    assert!(head.pending.is_some() && tail.pending.is_none());
    f.answers(turned_away());
    f.later().await;
    let cut = f.the_cut();
    assert_eq!(cut.since, Some(SeriesSince::Uncut));
    assert!(f.store.local.get_event_by_id(&tail.id).unwrap().is_some());
    assert!(f.operations.decide(&cut.id, false).unwrap());
    assert!(f.store.local.get_event_by_id(&tail.id).unwrap().is_none());
    assert_eq!(f.listed().len(), 0);
    assert!(!f.is_cut());
}

/// Whether the cut arrived is not known: dropped with the new part, everything from there on
/// could be gone.
#[tokio::test]
async fn a_cut_that_may_have_arrived_is_not_dropped() {
    let f = standup(false);
    f.answers(Answer::Goes);
    f.answers(Answer::Lost(Error::Network("reset".into())));
    f.splits(planning(&f)).await;
    let cut = f.the_cut();
    assert!(cut.unsure);
    assert!(!f.operations.discard(&cut.id).unwrap());
    f.later().await;
    assert!(f.stands("Planning") && f.is_cut_there());
    assert!(!f.is_waiting());
}

/// You agree once to the mail of both parts, before the first of them goes: also where only the
/// old one has guests. Where they go out with the save itself, that is your word.
#[tokio::test]
async fn the_mail_of_both_parts_is_one_question() {
    for (has_guests, at_once) in [(true, false), (false, false), (true, true), (false, true)] {
        let f = a_meeting();
        let mut split = with_guests(planning(&f));
        if !has_guests {
            split.tail.event.attendees.clear();
        }
        if !at_once {
            f.offline();
        }
        f.splits(split).await;
        f.later().await;
        if !at_once {
            let asks = f.listed().remove(0);
            assert!(asks.asks_for_mail, "{has_guests} {asks:?}");
            assert!(!f.stands("Planning") && !f.is_cut_there());
            assert!(f.operations.decide(&asks.id, true).unwrap());
        }
        f.later().await;
        f.later().await;
        assert!(
            f.stands("Planning") && f.is_cut_there(),
            "{has_guests} {:?}",
            f.listed()
        );
    }
}

/// An occurrence that waits to be an event of its own would be in neither part where it is
/// turned away, and other times have to arrive before anything is cut by them.
#[tokio::test]
async fn a_split_waits_behind_nothing_it_is_made_of() {
    let f = standup(false);
    f.offline();
    f.detaches_of("Standup", at("24T08:00"), "Lunch")
        .await
        .unwrap();
    f.offline();
    let split = split_series(&f.host(), planning(&f)).await.unwrap_err();
    assert_eq!(split.refusal(), EARLIER);

    let f = standup(false);
    f.offline();
    f.saves("Standup", |row| row.end = at("03T10:00"))
        .await
        .unwrap();
    f.offline();
    let split = split_series(&f.host(), planning(&f)).await.unwrap_err();
    assert_eq!(split.refusal(), EARLIER);
    f.later().await;
    assert!(!f.is_waiting());
}

/// Made anew, the new part rings as the series does, and the list names what goes out first.
#[tokio::test]
async fn a_new_part_made_anew_rings_as_the_series_does() {
    let f = standup(false);
    f.ties("Standup");
    f.cuts_later(planning(&f)).await;
    f.answers(turned_away());
    f.later().await;
    f.later().await;
    assert_eq!(f.tied_in(CAL, "Planning-there").len(), 0);
    f.offline();
    let after = f.operations.retry(&f.the_cut().id).await.unwrap().unwrap();
    assert_eq!(after.title, "Planning");
    f.later().await;
    f.later().await;
    assert!(f.is_cut_there());
    assert_eq!(f.tied_in(CAL, "Planning-there"), ["reminders"]);
}

/// Dropped by you, the cut was turned away by nobody: with the new part it is gone.
#[tokio::test]
async fn a_cut_you_dropped_is_no_failure() {
    let f = standup(false);
    f.cuts_later(planning(&f)).await;
    f.operations.discard(&f.the_cut().id).unwrap();
    assert!(f.operations.decide(&f.the_cut().id, false).unwrap());
    f.later().await;
    assert!(!f.stands("Planning") && !f.is_cut_there());
    let refused = |state: &OperationState| *state == OperationState::Refused;
    assert!(!f.states().iter().any(refused));
}

/// The new part that went to its provider in part is deleted there by somebody: the old one
/// ends where you cut it all the same, and nothing waits for what will not come.
#[tokio::test]
async fn a_new_part_that_stood_in_part_and_is_gone_leaves_the_cut() {
    let f = standup(false);
    f.offline();
    let mut split = planning(&f);
    split.tail.event.recurrence = weekly(&["24T08:00"]);
    f.splits(split).await;
    // Its provider has it without the gap, and does not get further.
    f.answers(Answer::Lost(Error::Network("timed out".into())));
    f.later().await;
    f.answers(Answer::Fails(Error::created_may_stand("time", false, None)));
    f.later().await;
    assert!(f.stands("Planning") && !f.is_cut_there());
    f.diary
        .rows
        .lock()
        .unwrap()
        .retain(|row| row.title != "Planning");
    f.later().await;
    f.later().await;
    assert!(!f.stands("Planning"));
    assert!(f.is_cut_there(), "{:?}", f.states());
    assert!(!f.is_waiting());
}

/// Turned away before that, the old one was whole again when somebody deleted what stood of
/// the new part. Tried anew, that is made once more before the old one is cut.
#[tokio::test]
async fn a_new_part_turned_away_in_part_and_gone_is_made_once_more() {
    let f = standup(false);
    f.offline();
    let mut split = planning(&f);
    split.tail.event.recurrence = weekly(&["24T08:00"]);
    f.splits(split).await;
    f.answers(Answer::Lost(Error::Network("timed out".into())));
    f.later().await;
    f.answers(Answer::Fails(Error::created_may_stand("time", false, None)));
    f.later().await;
    let no = Error::left_unfinished(Error::Forbidden("no".into()));
    f.answers(Answer::Fails(no));
    f.later().await;
    let mut listed = f.listed().into_iter();
    let refused = listed.find(|change| change.in_part).unwrap();
    assert_eq!(refused.state, OperationState::Refused);
    let is_other = |row: &Event| row.title != "Planning";
    f.diary.rows.lock().unwrap().retain(is_other);
    f.operations.retry(&refused.id).await.unwrap();
    for _ in 0..3 {
        f.later().await;
    }
    assert!(f.stands("Planning") && f.is_cut_there(), "{:?}", f.listed());
}

/// What was turned away waits again in the order it was made in, whichever of it you try
/// first, and all of it arrives.
#[tokio::test]
async fn what_is_tried_again_keeps_its_order() {
    for new_part_first in [true, false] {
        let f = standup(false);
        f.splits_later().await;
        f.offline();
        f.saves("Standup", title("Daily")).await.unwrap();
        f.answers(turned_away());
        f.answers(turned_away());
        f.later().await;
        f.later().await;
        f.offline();
        f.saves("Standup", |row| row.description = Some("At nine".into()))
            .await
            .unwrap();
        let refused = f.listed().into_iter();
        let refused = refused.filter(|change| change.state == OperationState::Refused);
        let mut refused: Vec<_> = refused.map(|change| (change.of_split, change.id)).collect();
        refused.sort_by_key(|(of_split, _)| *of_split != new_part_first);
        assert_eq!(refused.len(), 2);
        for (_, id) in &refused {
            f.offline();
            f.operations.retry(id).await.unwrap();
        }
        for _ in 0..3 {
            f.later().await;
        }
        let row = f.diary.row("Standup").unwrap();
        assert_eq!(row.title, "Daily", "{new_part_first}");
        assert_eq!(row.description.as_deref(), Some("At nine"));
        assert!(f.stands("Planning") && f.is_cut_there());
        assert!(!f.is_waiting());
    }
}

/// You stopped the account of the series, and its new part is to go to another one: that
/// waits as well, and says for what, until you let the first go on.
#[tokio::test]
async fn a_stopped_account_holds_the_new_part_in_another_one() {
    for by_hand in [false, true] {
        let f = standup(false);
        let there = Arc::new(Diary::default());
        let calendars = &["cal-g"];
        (f.store).calendar_account("acc-g", "caldav", there.clone(), calendars);
        f.operations.pause(ACC, true).unwrap();
        let mut split = planning(&f);
        split.tail.calendar_id = "cal-g".into();
        f.splits(split).await;
        f.later().await;
        assert!(there.rows.lock().unwrap().is_empty());
        // Nor does it when everything is read anew.
        f.operations.run(Run::Everything).await;
        assert!(there.rows.lock().unwrap().is_empty());
        let new = f.listed().remove(0);
        let old = new.old_series.unwrap();
        assert_eq!((old.account_id.as_str(), old.paused), (ACC, true));
        assert_eq!(new.next_at_ms, None, "nothing goes out by itself");

        f.operations.pause(ACC, by_hand).unwrap();
        match by_hand {
            // Asked for alone, both parts go all the same.
            true => drop(f.operations.retry(&new.id).await.unwrap()),
            // It does not wait for the next look at the account.
            false => {
                f.operations.run(Run::Due).await;
                f.operations.run(Run::Due).await;
            }
        }
        assert_eq!(there.rows.lock().unwrap().len(), 1);
        assert!(f.is_cut_there());
    }
}

/// Guests you invited to the new part since it was created know of it: you are asked about
/// both parts.
#[tokio::test]
async fn guests_invited_since_know_of_the_new_part() {
    let f = standup(false);
    f.cuts_later(planning(&f)).await;
    f.reads_all();
    f.answers(Answer::Goes);
    f.saves("Planning-there", |row| {
        row.attendees = vec!["ada@example.org".into()];
        row.send_invitations = true;
    })
    .await
    .unwrap();
    f.answers(turned_away());
    f.later().await;
    let cut = f.the_cut();
    assert_eq!(cut.since, Some(SeriesSince::UncutTold));
    assert!(f.operations.decide(&cut.id, false).unwrap());
    let asked = f.later().await;
    let told = "delete Planning-there in cal-a, told".to_string();
    assert!(asked.contains(&told), "{asked:?}");
}

/// A deleted date stands at some providers as a row that is called off. Made anew, the new
/// part does not have it again, nor what you did to its dates while the cut waited.
#[tokio::test]
async fn a_new_part_made_anew_has_no_date_it_lost() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    f.cuts_later(planning(&f)).await;
    let series = f.diary.row("Planning-there").unwrap();
    let mut off = occurrence_at(&series, at("24T08:00")).unwrap();
    off.id = cal_core::override_id("Planning-there", at("24T08:00"));
    off.cancelled = true;
    f.puts(&off.id.clone(), off);
    f.reads_all();
    f.offline();
    let date = occurrence_at(&f.shown("Planning-there").unwrap(), at("31T08:00")).unwrap();
    f.saves_over(date, title("Retro")).await.unwrap();
    f.answers(turned_away());
    f.later().await;
    f.later().await;
    f.operations.retry(&f.the_cut().id).await.unwrap();
    f.later().await;
    f.later().await;
    let there = f.diary.row("Planning-there").unwrap();
    assert_eq!(there.recurrence.unwrap().exceptions, [at("24T08:00")]);
    assert!(f.stands("Retro") && f.is_cut_there());
}

/// Split again after the first time was turned away: that can still be tried, and would not
/// create a new part beside a series that goes on.
#[tokio::test]
async fn a_split_made_again_leaves_the_first_one_whole() {
    let f = standup(false);
    f.splits_later().await;
    f.answers(turned_away());
    f.later().await;
    f.splits_later().await;
    f.answers(turned_away());
    f.later().await;
    let listed = f.listed();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|change| change.of_split));
    f.operations.retry(&listed[1].id).await.unwrap();
    f.later().await;
    f.later().await;
    assert!(f.stands("Planning") && f.is_cut_there());
}

/// Somebody moved the series to an earlier hour, and you split it all the same: the day it is
/// cut on is in the new part alone.
#[tokio::test]
async fn an_earlier_hour_leaves_no_date_twice() {
    let f = standup(false);
    let mut split = planning(&f);
    split.head_rule = "FREQ=WEEKLY;UNTIL=20260817T075959Z".into();
    f.offline();
    f.splits(split).await;
    f.becomes(|row| (row.start, row.end) = (at("03T06:00"), at("03T07:00")));
    f.later().await;
    let new = f.listed().remove(0);
    assert_eq!(new.since, Some(SeriesSince::Times));
    assert!(f.operations.decide(&new.id, true).unwrap());
    f.later().await;
    f.later().await;
    let head = f.diary.row("Standup").unwrap();
    assert!(f.stands("Planning") && f.is_cut_there());
    assert!(crate::meeting_plan::has_date(&head, at("10T06:00")));
    assert!(!crate::meeting_plan::has_date(&head, at("17T06:00")));
}

/// You deleted the new part while the cut waited, so nothing is asked about it, and nothing
/// makes it anew: the series ends where you cut it, or does not.
#[tokio::test]
async fn a_new_part_you_deleted_is_not_asked_about() {
    for offline in [false, true] {
        let f = standup(false);
        f.cuts_later(planning(&f)).await;
        f.reads_all();
        f.answers(if offline { turned_away() } else { Answer::Goes });
        match offline {
            // The cut goes first, and is turned away with the deletion behind it.
            true => {
                f.diary.writes.lock().unwrap().clear();
                f.offline();
                f.deletes("Planning-there").await.unwrap();
                f.answers(turned_away());
            }
            false => {
                f.deletes("Planning-there").await.unwrap();
                f.answers(turned_away());
            }
        }
        f.later().await;
        f.later().await;
        assert!(!f.stands("Planning"), "{offline}");
        let cut = f.the_cut();
        assert_eq!((cut.state, cut.since), (OperationState::Refused, None));
        f.operations.retry(&cut.id).await.unwrap();
        f.later().await;
        assert!(f.is_cut_there() && !f.stands("Planning"), "{offline}");
    }
}

/// The old part is deleted with its meetings while the cut waits: those of the dates that
/// are of the new part stay.
#[tokio::test]
async fn the_meetings_of_the_new_part_stay_with_it() {
    for renamed in [false, true] {
        let f = standup(false);
        let shared = f.store.db.shared();
        let date = occurrence_at(&f.shown("Standup").unwrap(), at("24T08:00")).unwrap();
        let link = "https://example.org/late";
        let meetings = MeetingsRepo::new(&shared);
        (meetings.bind_to(&date, ("webex", "late"), link, Origin::Made)).unwrap();
        f.cuts_later(planning(&f)).await;
        let from = f.operations.cut_from((CAL, "Standup")).unwrap();
        assert_eq!(from, Some(at("17T08:00")));
        f.offline();
        if renamed {
            f.saves("Standup", title("Daily")).await.unwrap();
        }
        f.deletes("Standup").await.unwrap();
        f.later().await;
        f.later().await;
        assert!(f.diary.row("Standup").is_none());
        let id = cal_core::override_id("Planning-there", at("24T08:00"));
        let sql = "SELECT COUNT(*) FROM event_meetings WHERE event_id = ?1";
        let one = |c: &rusqlite::Connection| c.query_row(sql, [&id], |r| r.get::<_, i64>(0));
        assert_eq!(f.store.db.with_conn(one).unwrap(), 1);
    }
}

/// The split was turned away, and you deleted the whole series after that: tried again and
/// turned away once more, it does not take your deletion with it.
#[tokio::test]
async fn deleting_the_whole_series_is_not_undone() {
    let f = standup(false);
    f.splits_later().await;
    f.answers(turned_away());
    f.later().await;
    let new = f.listed().remove(0).id;
    f.offline();
    f.deletes("Standup").await.unwrap();
    f.answers(turned_away());
    f.operations.retry(&new).await.unwrap();
    f.later().await;
    f.later().await;
    assert!(f.diary.row("Standup").is_none());
}

/// The account of a new part that was taken back is removed: nothing is created there any
/// more, and the series stays whole.
#[tokio::test]
async fn nothing_is_made_anew_in_an_account_that_is_gone() {
    let f = standup(false);
    let there = Arc::new(Diary::default());
    (f.store).calendar_account("acc-g", "caldav", there.clone(), &["cal-g"]);
    let mut split = planning(&f);
    split.tail.calendar_id = "cal-g".into();
    f.offline();
    f.splits(split).await;
    f.answers(turned_away());
    for _ in 0..3 {
        f.later().await;
    }
    assert!(there.rows.lock().unwrap().is_empty());
    let gone = |c: &rusqlite::Connection| -> crate::db::DbResult<()> {
        crate::operations::give_up_account(c, "acc-g")?;
        c.execute("DELETE FROM accounts WHERE id = 'acc-g'", [])?;
        Ok(())
    };
    f.store.db.with_conn(gone).unwrap();
    let cut = f.the_cut();
    assert_eq!(cut.state, OperationState::Refused);
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.operations.retry(&cut.id).await.unwrap();
    assert_eq!(f.the_cut().state, OperationState::Refused);
    assert!(!f.is_cut());
    f.later().await;
    assert!(f.stands("Daily") && !f.is_waiting());
}

/// "Standup" waits to go on as `tail` in the account "acc-g", which is reached again later.
async fn goes_on_elsewhere(f: &Fixture, mut split: SeriesSplit) -> Arc<Diary> {
    let there = Arc::new(Diary::default());
    (f.store).calendar_account("acc-g", "caldav", there.clone(), &["cal-g"]);
    let no_route = Answer::Fails(Error::unreached("no route"));
    there.writes.lock().unwrap().push_back(no_route);
    split.tail.calendar_id = "cal-g".into();
    let tells = !split.opened.attendees.is_empty();
    f.splits(split).await;
    if tells {
        f.later().await;
        let asks = f.listed().into_iter().find(|change| change.asks_for_mail);
        assert!(f.operations.decide(&asks.unwrap().id, true).unwrap());
    }
    there
}

/// The new part waited itself, and stands by now, while its series could not be cut. You
/// delete it: nothing asks about it any more, and nothing makes it anew.
#[tokio::test]
async fn a_new_part_that_waited_is_known_once_it_is_deleted() {
    for asks in [true, false] {
        let f = a_meeting();
        let split = planning(&f);
        let there = goes_on_elsewhere(&f, if asks { with_guests(split) } else { split }).await;
        f.answers(match asks {
            true => turned_away(),
            false => Answer::Fails(Error::unreached("no route")),
        });
        let mut runs = 0;
        while !f
            .later()
            .await
            .iter()
            .any(|call| call.starts_with("save Standup"))
        {
            runs += 1;
            assert!(runs < 4, "the series is to be cut");
        }
        assert_eq!(there.rows.lock().unwrap().len(), 1);
        if asks {
            assert_eq!(f.the_cut().since, Some(SeriesSince::UncutTold));
        }
        let id = there.rows.lock().unwrap()[0].id.clone();
        let deleted = delete_event(&f.host(), &id, Some("cal-g"), false, true, None).await;
        assert!(deleted.unwrap().is_none());
        assert!(there.rows.lock().unwrap().is_empty());
        if asks {
            let cut = f.the_cut();
            assert_eq!((cut.state, cut.since), (OperationState::Refused, None));
            f.operations.retry(&cut.id).await.unwrap();
            // Its guest is told, as of any other change you try again.
            assert!(f.the_cut().asks_for_mail);
            f.operations.decide(&cut.id, true).unwrap();
        }
        f.later().await;
        f.later().await;
        assert!(there.rows.lock().unwrap().is_empty(), "{asks}");
        assert!(f.is_cut_there() && !f.is_waiting(), "{asks}");
    }
}

/// So it is with one in a calendar of this device.
#[tokio::test]
async fn a_new_part_of_this_device_you_deleted_is_not_asked_about() {
    let f = standup(false);
    let home = f.store.local.create_calendar("Home", None, None, None);
    let home = home.unwrap().id;
    let mut split = planning(&f);
    split.tail.calendar_id = home.clone();
    f.offline();
    let (_, tail) = f.splits(split).await;
    f.answers(turned_away());
    f.later().await;
    assert_eq!(f.the_cut().since, Some(SeriesSince::Uncut));
    let gone = delete_event(&f.host(), &tail.id, Some(&home), false, true, None).await;
    gone.unwrap();
    let cut = f.the_cut();
    assert_eq!((cut.state, cut.since), (OperationState::Refused, None));
}

/// Asked whether the series is cut though somebody changed a date of the new part, you delete
/// that part: there is nothing left to ask, and the series ends where you cut it. Where it
/// takes place at other times by now, you are asked as about any other cut.
#[tokio::test]
async fn a_question_about_dates_is_over_with_the_new_part() {
    for moved in [false, true] {
        let f = standup(false);
        f.cuts_later(planning(&f)).await;
        f.becomes(|row| match moved {
            true => (row.start, row.end) = (at("03T09:00"), at("03T10:00")),
            false => row.recurrence = weekly(&["10T08:00", "24T08:00"]),
        });
        f.later().await;
        let since = f.the_cut().since;
        assert_eq!(since == Some(SeriesSince::Times), moved);
        assert_eq!(since == Some(SeriesSince::Dates(1)), !moved);
        f.reads_all();
        f.deletes("Planning-there").await.unwrap();
        f.later().await;
        assert_eq!(f.is_cut_there(), !moved);
        assert_eq!(f.is_waiting(), moved);
        if moved {
            let asks = f
                .listed()
                .into_iter()
                .find(|it| it.state == OperationState::Question);
            assert_eq!(asks.unwrap().since, None);
        }
    }
}

/// Guests who were told nothing know nothing of the new part, whatever you change of it: it
/// goes again without a question and without mail.
#[tokio::test]
async fn guests_you_told_nothing_know_nothing_of_the_new_part() {
    let f = a_meeting();
    f.listed_as(|calendar| calendar.supports_scheduling = true);
    let mut split = with_guests(planning(&f));
    split.tail.event.send_invitations = false;
    split.tells = false;
    f.cuts_later(split).await;
    f.reads_all();
    f.answers(Answer::Goes);
    f.saves("Planning-there", |row| {
        row.title = "Planung".into();
        row.send_invitations = false;
    })
    .await
    .unwrap();
    // Its provider knows what they are called.
    let mut row = f.diary.row("Planning-there").unwrap();
    row.attendees = vec!["Ada Lovelace <Ada@example.org>".into()];
    f.is_read_as(row);
    f.answers(turned_away());
    f.later().await;
    assert_eq!(f.the_cut().state, OperationState::Refused);
    let asked = f.later().await;
    assert!(!asked.iter().any(|call| call.contains("told")), "{asked:?}");
    assert!(!f.stands("Planung"));
}

/// The split was turned away, and the series is to repeat otherwise since: that goes out
/// first, or the end it was cut with would be lost with it.
#[tokio::test]
async fn a_split_tried_again_waits_for_the_other_times() {
    let f = standup(false);
    f.splits_later().await;
    f.answers(turned_away());
    f.later().await;
    let new = f.listed().remove(0).id;
    f.offline();
    f.saves("Standup", |row| row.end = at("03T10:00"))
        .await
        .unwrap();
    f.offline();
    f.operations.retry(&new).await.unwrap();
    let turned_away = f
        .listed()
        .into_iter()
        .find(|change| change.id == new)
        .unwrap();
    assert_eq!(turned_away.state, OperationState::Refused);
    assert_eq!(turned_away.reason.unwrap().refusal, EARLIER);
    assert!(!f.is_cut());
    f.later().await;
    // Nothing is in the way any more, and the series takes place otherwise.
    f.operations.retry(&new).await.unwrap();
    let asks = f
        .listed()
        .into_iter()
        .find(|change| change.id == new)
        .unwrap();
    assert_eq!(asks.since, Some(SeriesSince::Times));
}

/// Nor does it go before a date you made an event of its own since: that would take place in the
/// new part as well.
#[tokio::test]
async fn a_split_tried_again_waits_for_a_date_taken_out() {
    let f = standup(false);
    f.splits_later().await;
    f.answers(turned_away());
    f.later().await;
    let new = f.listed().remove(0).id;
    f.detaches_later("24T08:00", "Retro").await;
    f.offline();
    f.operations.retry(&new).await.unwrap();
    let is_new = |change: &PendingChange| change.id == new;
    let tried = f.listed().into_iter().find(is_new).unwrap();
    assert_eq!(tried.state, OperationState::Refused);
    assert!(!f.is_cut());
    for _ in 0..3 {
        f.later().await;
    }
    f.operations.retry(&new).await.unwrap();
    for _ in 0..3 {
        f.later().await;
    }
    assert!(f.stands("Planning") && f.is_cut_there(), "{:?}", f.listed());
    assert_eq!(f.how_many("Retro"), 1);
    let rows = f.diary.rows.lock().unwrap().clone();
    let made = rows.iter().find(|row| row.id == "Planning-there");
    let made = made.or_else(|| rows.iter().find(|row| row.title == "Planning"));
    assert_eq!(made.unwrap().recurrence, weekly(&["24T08:00"]));
}

/// Guests of the new part may have been told by a save that could not wait, or by somebody
/// else: you are asked before it goes again. Those a save gave it without a word are not.
#[tokio::test]
async fn guests_told_past_the_journal_are_asked_about() {
    for (elsewhere, tells) in [(true, true), (false, true), (false, false)] {
        let f = standup(false);
        f.listed_as(|calendar| calendar.supports_scheduling = true);
        f.cuts_later(planning(&f)).await;
        f.reads_all();
        let invites = |row: &mut Event| {
            row.attendees = vec!["ada@example.org".into()];
            row.send_invitations = tells;
        };
        if elsewhere {
            let mut row = f.diary.row("Planning-there").unwrap();
            invites(&mut row);
            f.is_read_as(row);
            // What you save after that without a word changes nothing of it.
            f.answers(Answer::Goes);
            let silent = |row: &mut Event| {
                row.title = "Planung".into();
                row.send_invitations = false;
            };
            f.saves("Planning-there", silent).await.unwrap();
        } else {
            f.answers(Answer::Goes);
            let opened = f.shown("Planning-there").unwrap();
            let mut event = opened.clone();
            invites(&mut event);
            let save = EventSave {
                event,
                previous_calendar_id: Some(CAL.into()),
                before: Some(opened),
                changed_occurrences: Vec::new(),
                may_wait: false,
                kept: None,
            };
            update_event(&f.host(), save).await.unwrap();
        }
        f.answers(turned_away());
        f.later().await;
        let since = f.the_cut().since;
        assert_eq!(
            since,
            tells.then_some(SeriesSince::UncutTold),
            "{elsewhere}"
        );
    }
}

/// Behind the end of the old series its deletion waits. The end goes out all the same: where
/// you take the deletion back, or save a date of the series, it does not go on beside the new
/// part.
#[tokio::test]
async fn a_deletion_you_take_back_leaves_the_end() {
    for (renamed, by_a_date) in [(false, false), (true, false), (false, true), (true, true)] {
        let f = a_meeting();
        f.listed_as(|calendar| calendar.supports_scheduling = true);
        f.cuts_later(planning(&f)).await;
        f.offline();
        if renamed {
            f.saves("Standup", title("Daily")).await.unwrap();
        }
        let deleted = delete_event(&f.host(), "Standup", Some(CAL), true, true, None).await;
        assert!(deleted.unwrap().is_some());
        f.later().await;
        f.later().await;
        let listed = f.listed();
        let deletion = listed
            .iter()
            .find(|it| it.kind == OperationKind::DeleteEvent);
        let deletion = deletion.unwrap();
        assert!(deletion.asks_for_mail, "{renamed}");
        if by_a_date {
            let date = cal_core::override_id("Standup", at("10T08:00"));
            let opened = occurrence_at(&f.diary.row("Standup").unwrap(), at("10T08:00"));
            let opened = Event {
                id: date,
                ..opened.unwrap()
            };
            f.answers(Answer::Goes);
            f.saves_over(opened, title("Retro")).await.unwrap();
        } else {
            f.operations.discard(&deletion.id).unwrap();
        }
        f.later().await;
        f.later().await;
        assert!(f.is_cut_there() && !f.is_waiting(), "{renamed} {by_a_date}");
        assert!(f.stands("Planning"));
    }
}

/// You drop the end of the old series, whose deletion waits behind it: you are asked about the
/// new part, for you may drop the deletion as well.
#[tokio::test]
async fn an_end_dropped_ahead_of_a_deletion_asks() {
    for stays in [true, false] {
        let f = standup(false);
        f.cuts_later(planning(&f)).await;
        f.deletes("Standup").await.unwrap();
        let cut = f.the_cut();
        f.operations.discard(&cut.id).unwrap();
        assert_eq!(f.the_cut().since, Some(SeriesSince::Uncut));
        assert!(f.operations.decide(&cut.id, stays).unwrap());
        for _ in 0..3 {
            f.later().await;
        }
        // Without the new part, what you deleted were only the dates ahead of the cut.
        let left = (f.stands("Planning"), f.diary.row("Standup").is_some());
        assert_eq!(left, (stays, !stays));
        assert!((stays || !f.is_cut_there()) && !f.is_waiting());
    }
}

/// The end was turned away while the deletion of the old series asks about its mail. You drop
/// the end: the new part stays, and there is nothing more to ask but that.
#[tokio::test]
async fn a_refused_end_dropped_ahead_of_a_deletion_is_over() {
    let f = a_meeting();
    f.listed_as(|calendar| calendar.supports_scheduling = true);
    f.cuts_later(planning(&f)).await;
    f.offline();
    let deleted = delete_event(&f.host(), "Standup", Some(CAL), true, true, None).await;
    assert!(deleted.unwrap().is_some());
    f.answers(turned_away());
    f.later().await;
    f.later().await;
    let cut = f.the_cut();
    assert_eq!(cut.state, OperationState::Refused);
    f.operations.discard(&cut.id).unwrap();
    let listed = f.listed();
    let [deletion] = &listed[..] else {
        panic!("{listed:?}");
    };
    f.operations.decide(&deletion.id, true).unwrap();
    f.later().await;
    assert!(f.stands("Planning") && f.diary.row("Standup").is_none());
}

/// The new part arrives in the list again once its calendar was read. The end of the old one
/// may be over by then, and its reason stays the one you were told.
#[tokio::test]
async fn a_refused_end_keeps_its_reason() {
    let f = standup(false);
    let there = goes_on_elsewhere(&f, planning(&f)).await;
    f.answers(Answer::Fails(Error::NotFound("the series".into())));
    for _ in 0..4 {
        f.later().await;
    }
    assert_eq!(there.rows.lock().unwrap().len(), 1);
    let cut = f.the_cut();
    assert_eq!(cut.state, OperationState::Refused);
    let is_gone = |cut: PendingChange| cut.reason.unwrap().class == ErrorClass::NotFound;
    assert!(is_gone(cut));
    let new = f.listed();
    let new = new.iter().find(|it| it.kind == OperationKind::CreateEvent);
    let again = |tx: &rusqlite::Connection| {
        split::new_part_stands(tx, &new.unwrap().id, crate::operations::now_ms())
    };
    f.store.db.with_immediate_tx(|tx| again(tx)).unwrap();
    assert!(is_gone(f.the_cut()));
}

/// The account of the old series is stopped: the new part does not go out ahead of it
/// because its guests are to be told.
#[tokio::test]
async fn a_new_part_with_guests_waits_for_a_stopped_account() {
    let f = a_meeting();
    let there = Arc::new(Diary::default());
    (f.store).calendar_account("acc-g", "caldav", there.clone(), &["cal-g"]);
    f.operations.pause(ACC, true).unwrap();
    let mut split = with_guests(planning(&f));
    split.tail.calendar_id = "cal-g".into();
    f.splits(split).await;
    assert!(there.rows.lock().unwrap().is_empty());
    assert!(f.is_waiting() && !f.is_cut_there());
}

/// After a month the new part is still known by the name it was created with.
#[tokio::test]
async fn a_new_part_is_known_as_long_as_its_series_waits() {
    let f = a_meeting();
    let there = goes_on_elsewhere(&f, with_guests(planning(&f))).await;
    f.answers(turned_away());
    for _ in 0..4 {
        f.later().await;
    }
    let cut = f.the_cut();
    assert_eq!(cut.since, Some(SeriesSince::UncutTold));
    let old = "UPDATE own_names SET named_at_ms = 0";
    f.store.db.with_conn(|c| c.execute(old, [])).unwrap();
    f.creates_later(new("Yoga")).await;
    f.later().await;
    f.operations.decide(&cut.id, false).unwrap();
    for _ in 0..3 {
        f.later().await;
    }
    assert!(there.rows.lock().unwrap().is_empty());
}

/// The series is renamed, and what somebody else called it meanwhile is a question: its end
/// waits for the answer, as it was made after that.
#[tokio::test]
async fn the_end_waits_behind_a_question() {
    let f = standup(false);
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.offline();
    f.splits(planning(&f)).await;
    f.becomes(title("Weekly"));
    for _ in 0..3 {
        f.later().await;
    }
    assert!(f.states().contains(&OperationState::Question));
    assert!(!f.is_cut_there());
    let asks = f
        .listed()
        .into_iter()
        .find(|it| it.state == OperationState::Question);
    f.operations.decide(&asks.unwrap().id, true).unwrap();
    for _ in 0..3 {
        f.later().await;
    }
    assert!(f.is_cut_there() && f.stands("Daily") && !f.is_waiting());
}

/// The split was turned away, and the whole series is gone since: tried again, it asks
/// whether the new part is to stand without it.
#[tokio::test]
async fn a_split_tried_again_asks_where_the_series_is_gone() {
    let f = standup(false);
    f.splits_later().await;
    f.answers(turned_away());
    f.later().await;
    let new = f.listed().remove(0).id;
    f.answers(Answer::Goes);
    f.deletes("Standup").await.unwrap();
    f.later().await;
    assert!(f.diary.row("Standup").is_none());
    f.operations.retry(&new).await.unwrap();
    f.later().await;
    let asks = f.listed().into_iter().find(|it| it.id == new).unwrap();
    assert_eq!(asks.state, OperationState::Question);
    assert_eq!(asks.since, Some(SeriesSince::Gone));
    assert!(!f.stands("Planning"));
}

/// Made from what Aperio last read of the series, it is read again before the new part is
/// created, though its provider answers by now. Where that cannot wait it is refused.
#[tokio::test]
async fn a_split_of_a_series_read_before_reads_it_again() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    let split = |may_wait| {
        let mut split = planning(&f);
        (split.kept, split.tail.may_wait) = (f.as_told(None), may_wait);
        split
    };
    let row = f.diary.row("Standup").unwrap();
    let mut apart = occurrence_at(&row, at("31T08:00")).unwrap();
    apart.id = cal_core::override_id("Standup", at("31T08:00"));
    apart.title = "Retro".into();
    f.puts(&apart.id.clone(), apart);

    let refused = split_series(&f.host(), split(false)).await;
    let refused = refused.unwrap_err();
    assert_eq!(refused.class(), ErrorClass::Unreached);
    assert!(!f.stands("Planning"));
    split_series(&f.host(), split(true)).await.unwrap();
    for _ in 0..3 {
        f.later().await;
    }
    assert!(f.stands("Planning") && f.stands("Retro") && f.is_cut_there());
}

/// What Aperio reads of the series while you are still asked about it is news to you: a
/// date changed elsewhere goes along, though Aperio knows it by the time you split.
#[tokio::test]
async fn a_date_read_while_you_were_asked_goes_along() {
    for told in [false, true] {
        let f = standup(false);
        learns_caldav(f.store.registry.plugins());
        let row = f.diary.row("Standup").unwrap();
        let apart = |slot, title: &str| Event {
            id: cal_core::override_id("Standup", at(slot)),
            title: title.into(),
            ..occurrence_at(&row, at(slot)).unwrap()
        };
        let (known, news) = (apart("24T08:00", "Demo"), apart("31T08:00", "Retro"));
        for row in [&known, &news] {
            f.puts(&row.id, row.clone());
        }
        f.reads_all();
        let mut split = planning(&f);
        split.tail.may_wait = true;
        // Told of both, you let both go.
        split.kept = f.as_told([known].into_iter().chain(told.then_some(news)));
        split_series(&f.host(), split).await.unwrap();
        for _ in 0..3 {
            f.later().await;
        }
        assert!(f.stands("Planning") && f.is_cut_there(), "{told}");
        assert_eq!(f.stands("Retro"), !told);
        assert!(!f.stands("Demo"));
    }
}

/// Your own change of a date, which waits as well, is in the new part, and nobody takes it
/// for one that was undone at the provider.
#[tokio::test]
async fn your_own_change_of_a_date_goes_along() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    f.offline();
    f.calls("31T08:00", "Retro").await;
    let whole = f.is_kept(CAL).await;
    assert_eq!(whole.rows.len(), 1);
    let mut split = planning(&f);
    split.tail.may_wait = true;
    split.tail.event.changed_occurrences = whole.rows;
    split.kept = whole.kept;
    split_series(&f.host(), split).await.unwrap();
    for _ in 0..4 {
        f.later().await;
    }
    assert!(f.stands("Planning") && f.is_cut_there(), "{:?}", f.listed());
    assert!(f.stands("Retro"));
}

/// Where that cannot go along you are asked about it once, not each time you say yes.
#[tokio::test]
async fn a_date_of_yours_that_is_called_off_is_asked_about_once() {
    for is_later in [false, true] {
        let f = standup(false);
        learns_caldav(f.store.registry.plugins());
        f.offline();
        f.calls("31T08:00", "Retro").await;
        let mut split = planning(&f);
        let tail = &mut split.tail.event;
        (tail.start, tail.end) = (at("17T09:00"), at("17T10:00"));
        split.kept = f.is_kept(CAL).await.kept;
        f.later().await;
        let is_called_off = || {
            let id = cal_core::override_id("Standup", at("31T08:00"));
            f.diary.elsewhere(&id, |row| row.cancelled = true);
            f.reads_all();
        };
        if !is_later {
            is_called_off();
        }
        split_series(&f.host(), split).await.unwrap();
        if is_later {
            // The new part stands, and the old one is not cut yet.
            f.answers(Answer::Goes);
            f.offline();
            f.later().await;
            assert!(f.stands("Planning") && !f.is_cut_there());
            is_called_off();
        }
        for _ in 0..4 {
            f.later().await;
        }
        let asks = f.listed().into_iter().find(|it| it.since.is_some());
        let asks = asks.unwrap_or_else(|| panic!("{is_later}: {:?}", f.listed()));
        assert_eq!(asks.since, Some(SeriesSince::Dates(1)));
        f.operations.decide(&asks.id, true).unwrap();
        for _ in 0..4 {
            f.later().await;
        }
        let what = format!("{is_later}: {:?}", f.listed());
        assert!(f.stands("Planning") && f.is_cut_there(), "{what}");
    }
}

/// A calendar may keep a date otherwise than you said it, as one that has a single reminder.
/// That is no news either.
#[tokio::test]
async fn a_date_kept_otherwise_than_you_said_it_is_no_news() {
    for (slot, is_first) in [("17T08:00", true), ("31T08:00", false)] {
        let f = standup(false);
        learns_caldav(f.store.registry.plugins());
        f.offline();
        let id = cal_core::override_id("Standup", at(slot));
        let series = f.shown("Standup").unwrap();
        let opened = Event {
            id: id.clone(),
            ..crate::reminders::occurrence_at(&series, at(slot)).unwrap()
        };
        let both = [before(60), before(10)].concat();
        let saved = f.saves_over(opened, |row| row.reminders = both).await;
        saved.unwrap();
        let mut split = planning(&f);
        let whole = f.is_kept(CAL).await;
        if !is_first {
            split.tail.event.changed_occurrences = whole.rows;
        }
        split.kept = whole.kept;
        f.later().await;
        f.diary.elsewhere(&id, |row| row.reminders.truncate(1));
        f.reads_all();
        split_series(&f.host(), split).await.unwrap();
        for _ in 0..4 {
            f.later().await;
        }
        let what = format!("{slot}: {:?}", f.listed());
        assert!(f.stands("Planning") && f.is_cut_there(), "{what}");
        let rows = f.diary.rows.lock().unwrap().clone();
        let new = rows.iter().filter(|row| row.id.starts_with("Planning"));
        assert_eq!(new.count(), if is_first { 1 } else { 2 }, "{what}");
    }
}

/// Some calendars name a changed date among those that are left out of its series. That you
/// deleted one is your own word there, too.
#[tokio::test]
async fn a_changed_date_you_delete_is_no_question() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    let id = cal_core::override_id("Standup", at("24T08:00"));
    f.becomes(|row| row.recurrence = weekly(&["24T08:00"]));
    let series = f.diary.row("Standup").unwrap();
    f.is_read_as(Event {
        id: id.clone(),
        title: "Retro".into(),
        recurrence: None,
        start: at("24T08:00"),
        end: at("24T09:00"),
        ..series
    });
    f.offline();
    f.deletes(&id).await.unwrap();
    let deleted = f.shown(&id).unwrap();
    assert_eq!(deleted.pending, Some(PendingMark::Deleting));
    let mut split = planning(&f);
    let tail = &mut split.tail.event;
    (tail.start, tail.end) = (at("17T09:00"), at("17T10:00"));
    split.kept = f.is_kept(CAL).await.kept;
    split_series(&f.host(), split).await.unwrap();
    for _ in 0..4 {
        f.later().await;
    }
    let what = format!("{:?}", f.listed());
    assert!(f.stands("Planning") && f.is_cut_there(), "{what}");
}

/// A date that somebody deleted and gave back takes place, whatever you changed before.
#[tokio::test]
async fn a_date_that_is_given_back_takes_place() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    f.offline();
    let renamed = f.saves("Standup", |row| row.title = "Daily".into()).await;
    renamed.unwrap();
    let mut split = planning(&f);
    split.kept = f.is_kept(CAL).await.kept;
    split_series(&f.host(), split).await.unwrap();
    let is_deleted = |is: bool| {
        f.diary.elsewhere("Standup", |row| {
            let repeat = row.recurrence.as_mut().unwrap();
            repeat.exceptions.retain(|slot| *slot != at("24T08:00"));
            repeat.exceptions.extend(is.then(|| at("24T08:00")));
        });
    };
    is_deleted(true);
    // The other name arrives, and then it is offline again.
    f.answers(Answer::Goes);
    f.offline();
    f.offline();
    f.later().await;
    f.later().await;
    assert!(!f.stands("Planning"));
    is_deleted(false);
    for _ in 0..4 {
        f.later().await;
    }
    assert!(f.stands("Planning") && f.is_cut_there(), "{:?}", f.listed());
    let new = f.diary.row("Planning-there").unwrap();
    assert_eq!(new.recurrence, weekly(&[]));
}

/// You edit a date you changed before once more, with those after it. The older change is no
/// news of somebody else's, whether it arrived while you were asked or not at all.
#[tokio::test]
async fn an_earlier_change_of_the_first_date_does_not_come_back() {
    for arrives in [true, false] {
        let f = standup(false);
        learns_caldav(f.store.registry.plugins());
        f.offline();
        f.calls("17T08:00", "Special").await;
        let mut split = planning(&f);
        split.kept = f.is_kept(CAL).await.kept;
        if arrives {
            f.later().await;
            assert!(f.stands("Special"));
        }
        split_series(&f.host(), split).await.unwrap();
        for _ in 0..4 {
            f.later().await;
        }
        assert!(f.stands("Planning") && f.is_cut_there(), "{:?}", f.listed());
        let rows = f.diary.rows.lock().unwrap().clone();
        let new = rows.iter().filter(|row| row.id.starts_with("Planning"));
        let titles: Vec<_> = new.map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["Planning"], "{arrives}");
    }
}

/// Your own change that arrives only after you split the series is no news of somebody
/// else's either: you were told already what does not go along to another time.
#[tokio::test]
async fn your_own_change_of_a_date_that_arrives_later_is_no_question() {
    for (deletes, is_kept) in [(false, true), (true, true), (false, false), (true, false)] {
        let f = standup(false);
        learns_caldav(f.store.registry.plugins());
        f.offline();
        match deletes {
            true => drop(f.skips("31T08:00").await),
            false => f.calls("31T08:00", "Retro").await,
        }
        let mut split = planning(&f);
        let tail = &mut split.tail.event;
        (tail.start, tail.end) = (at("17T09:00"), at("17T10:00"));
        match is_kept {
            true => split.kept = f.is_kept(CAL).await.kept,
            false => f.offline(),
        }
        split_series(&f.host(), split).await.unwrap();
        assert!(f.is_waiting());
        for _ in 0..4 {
            f.later().await;
        }
        let what = format!("{deletes} {is_kept}: {:?}", f.listed());
        assert!(f.stands("Planning") && f.is_cut_there(), "{what}");
    }
}

/// That a date you had changed was called off is never taken for your own word: it does not
/// take place in the new part either.
#[tokio::test]
async fn a_date_of_yours_that_is_called_off_does_not_come_back() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    f.offline();
    f.calls("31T08:00", "Retro").await;
    let whole = f.is_kept(CAL).await;
    let mut split = planning(&f);
    split.tail.event.changed_occurrences = whole.rows;
    split.kept = whole.kept;
    f.later().await;
    let id = cal_core::override_id("Standup", at("31T08:00"));
    f.diary.elsewhere(&id, |row| row.cancelled = true);
    f.reads_all();
    split_series(&f.host(), split).await.unwrap();
    for _ in 0..4 {
        f.later().await;
    }
    assert!(f.stands("Planning") && f.is_cut_there(), "{:?}", f.listed());
    let rows = f.diary.rows.lock().unwrap().clone();
    let new = rows.iter().filter(|row| row.id.starts_with("Planning"));
    let new: Vec<_> = new.collect();
    assert_eq!(new.len(), 1, "{new:?}");
    assert_eq!(new[0].recurrence, weekly(&["31T08:00"]));
}

/// Nor is it for the series you renamed: you are asked.
#[tokio::test]
async fn a_series_of_yours_that_is_called_off_is_asked_about() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    let mut split = planning(&f);
    split.kept = f.is_kept(CAL).await.kept;
    split_series(&f.host(), split).await.unwrap();
    f.diary.elsewhere("Standup", |row| {
        row.title = "Daily".into();
        row.cancelled = true;
    });
    for _ in 0..3 {
        f.later().await;
    }
    assert!(!f.stands("Planning"));
    let since: Vec<_> = f.listed().into_iter().filter_map(|it| it.since).collect();
    assert_eq!(since, [SeriesSince::Cancelled], "{:?}", f.listed());
}

/// What you had changed before and set back with the split stays as you set it, whatever else
/// became of the series: here its provider keeps a date you deleted in another way.
#[tokio::test]
async fn what_you_set_back_with_the_split_stays_so() {
    let f = standup(false);
    learns_caldav(f.store.registry.plugins());
    f.offline();
    f.skips("31T08:00").await;
    f.offline();
    let room = |row: &mut Event| row.location = Some("Room 2".into());
    f.saves("Standup", room).await.unwrap();
    let mut split = planning(&f);
    split.tail.event.recurrence = weekly(&["31T08:00"]);
    split.kept = f.is_kept(CAL).await.kept;
    f.later().await;
    f.later().await;
    let mut called_off = f.diary.row("Standup").unwrap();
    assert_eq!(called_off.location.as_deref(), Some("Room 2"));
    f.diary
        .elsewhere("Standup", |row| row.recurrence = weekly(&[]));
    let slot = at("31T08:00");
    (called_off.start, called_off.end) = (slot, at("31T09:00"));
    called_off.id = cal_core::override_id("Standup", slot);
    (called_off.recurrence, called_off.cancelled) = (None, true);
    f.diary.rows.lock().unwrap().push(called_off);
    f.reads_all();
    split_series(&f.host(), split).await.unwrap();
    for _ in 0..4 {
        f.later().await;
    }
    assert!(f.stands("Planning") && f.is_cut_there(), "{:?}", f.listed());
    let rows = f.diary.rows.lock().unwrap().clone();
    let made = rows.iter().find(|row| row.title == "Planning").unwrap();
    assert_eq!(made.location, None);
    assert_eq!(made.recurrence, weekly(&["31T08:00"]));
}

/// A date that was deleted when you were asked, and is not any more, is in the new part.
#[tokio::test]
async fn a_date_given_back_while_you_were_asked_is_there() {
    let f = standup(false);
    let is_read_without = |slots: &[&str]| {
        let mut row = f.diary.row("Standup").unwrap();
        let repeat = row.recurrence.as_mut().unwrap();
        repeat.exceptions = slots.iter().map(|slot| at(slot)).collect();
        f.is_read_as(row);
    };
    is_read_without(&["24T08:00"]);
    let mut split = planning(&f);
    split.kept = f.as_told(None);
    split.tail.event.recurrence = weekly(&["24T08:00"]);
    is_read_without(&[]);
    split_series(&f.host(), split).await.unwrap();
    for _ in 0..3 {
        f.later().await;
    }
    assert!(f.stands("Planning") && f.is_cut_there(), "{:?}", f.listed());
    let rows = f.diary.rows.lock().unwrap().clone();
    let made = rows.iter().find(|row| row.title == "Planning").unwrap();
    assert!(made.recurrence.as_ref().unwrap().exceptions.is_empty());
}

/// The colour a single date has on this device is its colour in the new part as well.
#[tokio::test]
async fn the_dates_after_the_cut_keep_their_colour() {
    for waits in [true, false] {
        let f = standup(false);
        let shared = f.store.db.shared();
        let blue = f.store.local.create_color_label("Blue", "#0000ff").unwrap();
        let colours = OverridesRepo::new(&shared);
        for slot in ["10T08:00", "24T08:00"] {
            let date = cal_core::override_id("Standup", at(slot));
            colours
                .set_event_color_label(&date, blue.id.as_str())
                .unwrap();
        }
        let (_, tail) = match waits {
            true => f.splits_later().await,
            false => {
                f.answers(Answer::Goes);
                f.answers(Answer::Goes);
                f.splits(planning(&f)).await
            }
        };
        let rows = colours.list_event_color_overrides().unwrap();
        let mut of_tail: Vec<_> = rows.iter().map(|row| row.event_id.clone()).collect();
        of_tail.retain(|id| id.starts_with(&tail.id));
        assert_eq!(of_tail, [cal_core::override_id(&tail.id, at("24T08:00"))]);
    }
}
