//! An event that waits to be moved to another account. What becomes of it meanwhile where it
//! still stands goes along, or you are asked about it.

use cal_core::operation::Hold;
use cal_core::{BusyDetail, BusyReach};
use chrono::TimeZone;

use super::links::before;
use super::new_events::new;
use super::occurrences::{midnight as day_at, of_days, standup, FAR, TENTH};
use super::*;
use cal_core::account_gate::Family;

use crate::account_gate::AccountGates;
use crate::event_reminders::EventRemindersRepo;
use crate::event_save::{detach_occurrence, skip_occurrence, Detach, EventCreate};
use crate::gate_observer::ObservedCalendar;
use crate::meeting_successors::successor;
use crate::meetings::{MeetingsRepo, Origin};
use crate::operations::{PendingOrigin, SeriesSince};
use crate::overrides::OverridesRepo;
use crate::write_fixture::learns_caldav;

const THERE: &str = "acc-g";
const TO: &str = "cal-g";

/// The account of a [`Fixture`], and another one its events are moved to.
struct Moves {
    f: Fixture,
    there: Arc<Diary>,
}

impl Moves {
    /// The other account is of the kind `kind`, and its calendar is empty.
    fn of(f: Fixture, kind: &str) -> Self {
        let there = Arc::new(Diary::default());
        learns_caldav(f.store.registry.plugins());
        f.store.calendar_account(THERE, kind, there.clone(), &[TO]);
        Self { f, there }
    }

    /// Move the event `id`, as an editor opened just now shows it, with what `change` makes
    /// of it. The other account cannot be reached.
    async fn waits(&self, id: &str, change: impl FnOnce(&mut Event)) -> Event {
        let no_route = Answer::Fails(Error::unreached("no route"));
        self.there.writes.lock().unwrap().push_back(no_route);
        let mut save = self.of_shown(id);
        change(&mut save.event);
        let shown = update_event(&self.f.host(), save).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::NotSent));
        self.there.asked();
        shown
    }

    /// The move of the event `id` as it is shown.
    fn of_shown(&self, id: &str) -> EventSave {
        let opened = self.f.shown(id).unwrap();
        let apart = format!("{id}::rid::");
        let rows = self.f.shown_in(august()).into_iter();
        let rows = rows.filter(|row| row.id.starts_with(&apart));
        let (off, changed): (Vec<_>, Vec<_>) = rows.partition(|row| row.cancelled);
        let mut event = Event {
            calendar_id: TO.into(),
            ..opened.clone()
        };
        if let Some(rule) = &mut event.recurrence {
            let slots = off.iter().filter_map(crate::series_read::slot_of);
            rule.exceptions.extend(slots);
        }
        EventSave {
            event,
            previous_calendar_id: Some(CAL.into()),
            before: Some(opened),
            changed_occurrences: changed,
            may_wait: true,
            kept: None,
        }
    }

    /// Somebody changes the event `id`, and Aperio reads its calendar.
    fn is_read_again(&self, id: &str, change: impl FnOnce(&mut Event)) {
        self.f.diary.elsewhere(id, change);
        let rows = self.f.diary.rows.lock().unwrap().clone();
        let cache = &self.f.store.cache;
        assert!(cache
            .replace_calendar_events(ACC, CAL, august(), &rows)
            .unwrap());
    }

    /// The move of the series that waits to be created, on to the calendar `to`.
    fn moves_on(&self, to: &str) -> EventSave {
        let mut rows = self.shown();
        let at = rows.iter().position(|row| row.recurrence.is_some());
        let opened = rows.remove(at.unwrap());
        EventSave {
            event: Event {
                calendar_id: to.into(),
                ..opened.clone()
            },
            previous_calendar_id: Some(TO.into()),
            before: Some(opened),
            changed_occurrences: rows,
            may_wait: true,
            kept: None,
        }
    }

    /// Send what waits, once every pause is over. What the old account was asked for that,
    /// and what the new one, where the copy is read once it is created.
    async fn later(&self) -> (Vec<String>, Vec<String>) {
        let old = self.f.later().await;
        let mut new = self.there.asked();
        new.retain(|what| !what.starts_with("read "));
        (old, new)
    }

    /// What is shown in the calendar the events are moved to.
    fn shown(&self) -> Vec<Event> {
        let rows = self.f.store.cache.shown_events(THERE, TO, august());
        let mut rows = rows.unwrap();
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        rows
    }

    /// The change that creates the copy of the series.
    fn of_the_series(&self) -> PendingChange {
        let mut listed = self.f.listed().into_iter();
        let is_it = |it: &PendingChange| it.occurrence.is_none() && it.list_id == TO;
        listed.find(is_it).unwrap()
    }

    /// The only change that asks you, and what became of its series.
    fn asks(&self) -> (String, Option<SeriesSince>) {
        let mut asking = self.f.listed();
        asking.retain(|change| change.state == OperationState::Question);
        let [change] = &asking[..] else {
            panic!("{:?}", self.f.states());
        };
        (change.id.clone(), change.since)
    }
}

/// Where the rows of its changed occurrences say they stand.
fn slots(rows: &[Event]) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let mut slots: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            let (_, at) = cal_core::split_override_id(&row.id).unwrap()?;
            Some((at, row.start))
        })
        .collect();
    slots.sort();
    slots
}

/// The occurrence of "Standup" on the 24th, from ten to eleven.
fn on_the_24th() -> Event {
    Event {
        start: at("24T10:00"),
        end: at("24T11:00"),
        ..named("Standup::rid::2026-08-24T08:00:00+00:00")
    }
}

/// It is shown where it is to stand, and only there. What somebody deleted of it and changed
/// in it meanwhile goes along, and the original goes last.
#[tokio::test]
async fn a_series_goes_as_it_is_by_then() {
    let m = Moves::of(standup(true), "caldav");
    m.waits("Standup", title("Daily")).await;
    let shown = m.shown();
    assert!(shown
        .iter()
        .all(|row| row.pending == Some(PendingMark::NotSent)));
    assert_eq!(slots(&shown), [(at("10T08:00"), at("10T14:00"))]);
    let left = m.f.shown_in(august());
    assert_eq!(left.iter().map(|row| &row.id).collect::<Vec<_>>(), ["Call"]);
    let origin = PendingOrigin {
        list_id: CAL.into(),
        of_series: false,
    };
    assert_eq!(m.f.listed()[0].origin, Some(origin));

    m.f.diary
        .elsewhere("Standup", |row| row.recurrence = weekly(&["17T08:00"]));
    let tenth = Event {
        start: at("10T16:00"),
        end: at("10T17:00"),
        ..m.f.diary.row(&moved_occurrence().id).unwrap()
    };
    m.f.puts(TENTH, tenth);
    m.f.diary.rows.lock().unwrap().push(on_the_24th());

    let (old, new) = m.later().await;
    assert_eq!(old, ["read Standup"]);
    assert_eq!(new, ["create Daily in cal-g"]);
    let made = m.there.row("Daily-there").unwrap();
    assert_eq!(made.recurrence, weekly(&["17T08:00"]));
    let moved = [
        (at("10T08:00"), at("10T16:00")),
        (at("24T08:00"), at("24T10:00")),
    ];
    assert_eq!(slots(&m.there.rows.lock().unwrap()), moved);

    let (old, new) = m.later().await;
    assert_eq!(old, ["read Standup", "delete Standup in cal-a"]);
    assert_eq!(new, [""; 0]);
    assert!(m
        .f
        .states()
        .iter()
        .all(|state| *state == OperationState::Landed));
}

/// Somebody deleted it: it is created only where you say so, and nothing is left to delete.
#[tokio::test]
async fn a_series_deleted_meanwhile_is_asked_about() {
    for goes_on in [true, false] {
        let m = Moves::of(standup(true), "caldav");
        m.waits("Standup", |_| ()).await;
        m.f.diary.rows.lock().unwrap().clear();
        let (old, new) = m.later().await;
        assert_eq!((old.len(), new.len()), (1, 0), "{old:?} {new:?}");
        let (id, since) = m.asks();
        assert_eq!(since, Some(SeriesSince::Gone));
        assert_eq!(m.later().await, (vec![], vec![]), "asked once");

        assert!(m.f.operations.decide(&id, goes_on).unwrap());
        // With nothing left to move, it is one more event to create.
        assert!(m.f.listed().iter().all(|change| change.origin.is_none()));
        let (_, new) = m.later().await;
        let (old, _) = m.later().await;
        assert!(
            !old.iter().any(|what| what.starts_with("delete")),
            "{old:?}"
        );
        match goes_on {
            true => assert_eq!(new, ["create Standup in cal-g"]),
            false => assert_eq!(new, [""; 0]),
        }
        assert_eq!(m.shown().is_empty(), !goes_on);
        assert!(m.f.shown("Standup").is_none(), "it is gone");
    }
}

/// Somebody moved it to another time. The copy is created as you made it, if you say so.
#[tokio::test]
async fn a_series_at_another_time_is_asked_about() {
    let m = Moves::of(standup(false), "caldav");
    m.waits("Standup", |_| ()).await;
    m.f.diary.elsewhere("Standup", |row| {
        row.start = at("03T12:00");
        row.end = at("03T13:00");
    });
    assert_eq!(m.later().await.1, [""; 0]);
    let (id, since) = m.asks();
    assert_eq!(since, Some(SeriesSince::Times));

    assert!(m.f.operations.decide(&id, true).unwrap());
    assert_eq!(m.f.listed()[0].since, None);
    assert_eq!(m.later().await.1, ["create Standup in cal-g"]);
    assert_eq!(m.there.row("Standup-there").unwrap().start, at("03T08:00"));
    m.later().await;
    assert_eq!(m.f.diary.row("Standup"), None);
}

/// What the new calendar cannot take along is counted, and lost only where you say so. Google
/// creates a series step by step, and changes nothing in one that is over.
#[tokio::test]
async fn occurrences_that_cannot_go_along_are_counted() {
    for goes_on in [true, false] {
        let m = Moves::of(standup(false), "google");
        m.waits("Standup", |_| ()).await;
        m.f.puts(TENTH, moved_occurrence());
        m.f.diary.rows.lock().unwrap().push(on_the_24th());
        assert_eq!(m.later().await.1, [""; 0]);
        let (id, since) = m.asks();
        assert_eq!(since, Some(SeriesSince::Dates(2)));

        assert!(m.f.operations.decide(&id, goes_on).unwrap());
        let (_, new) = m.later().await;
        m.later().await;
        assert_eq!(new.is_empty(), !goes_on, "{new:?}");
        assert_eq!(m.f.diary.row("Standup").is_none(), goes_on);
        // Shown where it stands.
        assert_eq!(m.f.shown("Standup").is_none(), goes_on);
        assert_eq!(m.shown().is_empty(), !goes_on);
    }
}

/// What Aperio reads of the series while you are still asked what the move loses is news to
/// you, though it knows that by the time you move it.
#[tokio::test]
async fn an_occurrence_read_while_you_were_asked_is_counted() {
    for told in [false, true] {
        let m = Moves::of(standup(false), "google");
        m.f.puts(TENTH, moved_occurrence());
        m.f.reads_all();
        let save = EventSave {
            kept: m.f.as_told(told.then(moved_occurrence)),
            // The calendar it goes to takes none.
            changed_occurrences: Vec::new(),
            ..m.of_shown("Standup")
        };
        update_event(&m.f.host(), save).await.unwrap();
        let (_, new) = m.later().await;
        assert_eq!(new.is_empty(), !told, "{new:?}");
        if !told {
            assert_eq!(m.asks().1, Some(SeriesSince::Dates(1)));
        }
    }
}

/// So is a date deleted while you were asked: it does not come back in the new calendar.
#[tokio::test]
async fn a_date_deleted_while_you_were_asked_stays_deleted() {
    let m = Moves::of(standup(false), "caldav");
    let save = EventSave {
        kept: m.f.as_told(None),
        ..m.of_shown("Standup")
    };
    m.is_read_again("Standup", |row| {
        let repeat = row.recurrence.as_mut().unwrap();
        repeat.exceptions.push(at("24T08:00"));
    });
    update_event(&m.f.host(), save).await.unwrap();
    for _ in 0..3 {
        m.later().await;
    }
    let made = m.there.rows.lock().unwrap()[0].clone();
    let repeat = made.recurrence.unwrap();
    assert!(repeat.exceptions.contains(&at("24T08:00")), "{repeat:?}");
    assert!(m.f.diary.row("Standup").is_none());
}

/// Your own change of a date or of the series that arrives while you are asked is no news,
/// also where the new calendar cannot keep it: you were asked about that already.
#[tokio::test]
async fn your_own_change_that_arrives_meanwhile_is_no_question() {
    for (of_the_series, arrives_first) in
        [(false, true), (true, true), (false, false), (true, false)]
    {
        let m = Moves::of(standup(false), "google");
        m.f.offline();
        match of_the_series {
            true => {
                let saved =
                    m.f.saves("Standup", |row| row.location = Some("Room 3".into()));
                saved.await.unwrap();
            }
            false => m.f.calls("24T08:00", "Retro").await,
        }
        let whole = m.f.is_kept(TO).await;
        let save = EventSave {
            kept: whole.kept,
            changed_occurrences: Vec::new(),
            ..m.of_shown("Standup")
        };
        if arrives_first {
            m.f.later().await;
        }
        update_event(&m.f.host(), save).await.unwrap();
        if !arrives_first {
            m.f.operations.pause(THERE, true).unwrap();
            m.f.later().await;
            m.f.operations.pause(THERE, false).unwrap();
        }
        for _ in 0..3 {
            m.later().await;
        }
        assert_eq!(m.there.rows.lock().unwrap().len(), 1, "{:?}", m.f.listed());
        assert!(m.f.diary.row("Standup").is_none(), "{:?}", m.f.listed());
    }
}

/// Somebody deletes what stands of the copy before that is whole. The original does not go
/// for it: the copy is made once more, also where it was turned away and you try it again.
#[tokio::test]
async fn an_original_does_not_go_for_a_copy_that_was_deleted_in_part() {
    for refused in [false, true] {
        let m = Moves::of(standup(false), "caldav");
        m.waits("Standup", |row| {
            let repeat = row.recurrence.as_mut().unwrap();
            repeat.exceptions.push(at("24T08:00"));
        })
        .await;
        let answers = |answer| m.there.writes.lock().unwrap().push_back(answer);
        answers(Answer::Lost(Error::Network("timed out".into())));
        answers(Answer::Fails(Error::created_may_stand("time", false, None)));
        m.later().await;
        m.later().await;
        let half = m.of_the_series();
        assert!(half.in_part, "{half:?}");
        if refused {
            let no = Error::left_unfinished(Error::Forbidden("no".into()));
            answers(Answer::Fails(no));
            m.later().await;
            assert_eq!(m.of_the_series().state, OperationState::Refused);
        }
        m.there.rows.lock().unwrap().clear();
        if refused {
            m.f.operations.retry(&half.id).await.unwrap();
        }
        for _ in 0..3 {
            m.later().await;
        }
        let made = m.there.rows.lock().unwrap().clone();
        assert_eq!(made.len(), 1, "{refused}: {:?}", m.f.listed());
        let repeat = made[0].recurrence.as_ref().unwrap();
        assert_eq!(repeat.exceptions, [at("24T08:00")]);
        assert!(m.f.diary.row("Standup").is_none(), "{refused}");
    }
}

/// Made once more, the copy says what became of the original until then, and is not made of
/// one that is gone.
#[tokio::test]
async fn a_copy_made_once_more_is_made_of_the_series_as_it_is_now() {
    for is_gone in [false, true] {
        let m = Moves::of(standup(false), "caldav");
        m.waits("Standup", |row| {
            let repeat = row.recurrence.as_mut().unwrap();
            repeat.exceptions.push(at("24T08:00"));
        })
        .await;
        let answers = |answer| m.there.writes.lock().unwrap().push_back(answer);
        answers(Answer::Lost(Error::Network("timed out".into())));
        answers(Answer::Fails(Error::created_may_stand("time", false, None)));
        m.later().await;
        m.later().await;
        assert!(m.of_the_series().in_part);
        m.there.rows.lock().unwrap().clear();
        match is_gone {
            true => m.f.diary.rows.lock().unwrap().clear(),
            false => m.f.diary.elsewhere("Standup", |row| {
                let repeat = row.recurrence.as_mut().unwrap();
                repeat.exceptions.push(at("31T08:00"));
            }),
        }
        for _ in 0..3 {
            m.later().await;
        }
        let made = m.there.rows.lock().unwrap().clone();
        if is_gone {
            assert_eq!(made, []);
            assert_eq!(m.asks().1, Some(SeriesSince::Gone));
            continue;
        }
        let repeat = made[0].recurrence.as_ref().unwrap();
        assert_eq!(repeat.exceptions, [at("24T08:00"), at("31T08:00")]);
        assert!(m.f.diary.row("Standup").is_none());
    }
}

/// It goes by another key: its provider may know the one that was deleted by the first. So it
/// is where the original has nothing any more that takes several steps.
#[tokio::test]
async fn a_copy_made_once_more_goes_by_another_key() {
    let m = Moves::of(standup(false), "caldav");
    m.is_read_again("Standup", |row| {
        let repeat = row.recurrence.as_mut().unwrap();
        repeat.exceptions.push(at("24T08:00"));
    });
    m.waits("Standup", |_| {}).await;
    let answers = |answer| m.there.writes.lock().unwrap().push_back(answer);
    answers(Answer::Lost(Error::Network("timed out".into())));
    answers(Answer::Fails(Error::created_may_stand("time", false, None)));
    m.later().await;
    m.later().await;
    assert!(m.of_the_series().in_part);
    m.there.rows.lock().unwrap().clear();
    m.f.diary.elsewhere("Standup", |row| {
        row.recurrence.as_mut().unwrap().exceptions.clear();
    });
    for _ in 0..3 {
        m.later().await;
    }
    let made = m.there.rows.lock().unwrap()[0].clone();
    assert!(made.recurrence.unwrap().exceptions.is_empty());
    let keys = m.there.keys.lock().unwrap().clone();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert_ne!(keys[0].0, keys[1].0);
}

/// So does one its provider took back and turned down, though it needs no steps any more.
#[tokio::test]
async fn a_copy_that_was_taken_back_goes_by_another_key() {
    let m = Moves::of(standup(false), "caldav");
    let skips = |slots: Vec<DateTime<Utc>>| {
        m.is_read_again("Standup", |row| {
            row.recurrence.as_mut().unwrap().exceptions = slots;
        });
    };
    skips(vec![at("24T08:00")]);
    m.waits("Standup", |_| {}).await;
    let no = Error::server_refused(403, "read only");
    m.there.writes.lock().unwrap().push_back(Answer::Lost(no));
    m.later().await;
    m.there.rows.lock().unwrap().clear();
    let refused = m.of_the_series();
    assert_eq!(refused.state, OperationState::Refused);
    skips(Vec::new());
    m.f.operations.retry(&refused.id).await.unwrap();
    for _ in 0..3 {
        m.later().await;
    }
    let made = m.there.rows.lock().unwrap()[0].clone();
    assert!(made.recurrence.unwrap().exceptions.is_empty());
    let keys = m.there.keys.lock().unwrap().clone();
    let (first, last) = (&keys[0].0, &keys[keys.len() - 1].0);
    assert!(keys.len() > 1 && first != last, "{keys:?}");
}

/// The provider of a series could not be asked when it was moved. Its copy is made of what
/// Aperio last read, so it does not go out before the series is read, whatever the new
/// account would take.
#[tokio::test]
async fn a_series_moved_as_last_read_is_read_before_its_copy_goes_out() {
    let m = Moves::of(standup(true), "caldav");
    m.f.diary.asked();
    let as_kept = |id| EventSave {
        kept: m.f.as_told(None),
        ..m.of_shown(id)
    };
    // One that may not wait would lose what was changed there since.
    let at_once = EventSave {
        may_wait: false,
        ..as_kept("Standup")
    };
    let failed = update_event(&m.f.host(), at_once).await;
    let said = failed.unwrap_err().to_string();
    assert!(said.contains("cannot be read before it moves"), "{said}");
    assert!(m.f.listed().is_empty());

    let shown = update_event(&m.f.host(), as_kept("Standup")).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(m.of_the_series().since, Some(SeriesSince::Unread));
    assert_eq!(m.there.asked(), [""; 0]);
    assert_eq!(m.f.diary.asked(), [""; 0]);
    assert!(m.f.shown("Standup").is_none());

    m.f.puts(TENTH, moved_occurrence());
    let (old, new) = m.later().await;
    assert_eq!(old[0], "read Standup");
    assert_eq!(new, ["create Standup in cal-g"]);
    let created = m.there.keys.lock().unwrap().len();
    assert_eq!(created, 1);
}

/// Where what waits cannot be written down, such a copy does not go out either.
#[tokio::test]
async fn a_series_moved_as_last_read_goes_nowhere_without_the_journal() {
    let m = Moves::of(standup(false), "caldav");
    let save = EventSave {
        kept: m.f.as_told(None),
        ..m.of_shown("Standup")
    };
    let full = "CREATE TRIGGER full BEFORE INSERT ON write_operations
                BEGIN SELECT RAISE(ABORT, 'full'); END";
    m.f.store.db.with_conn(|c| c.execute_batch(full)).unwrap();
    let failed = update_event(&m.f.host(), save).await.unwrap_err();
    assert!(failed.to_string().contains("cannot be read"), "{failed}");
    assert_eq!(m.there.asked(), [""; 0]);
    assert!(m.f.shown("Standup").is_some());
}

/// Moved on while it waits, a series is read before it goes out as well, and goes only to
/// the last calendar.
#[tokio::test]
async fn a_series_that_moves_on_goes_as_it_is_by_then() {
    let m = Moves::of(standup(true), "caldav");
    let third = Arc::new(Diary::default());
    let place = &["cal-h"];
    m.f.store
        .calendar_account("acc-h", "caldav", third.clone(), place);
    m.waits("Standup", |_| ()).await;
    m.f.diary
        .elsewhere("Standup", |row| row.recurrence = weekly(&["17T08:00"]));

    // This device has nothing that would read it first.
    let here = EventSave {
        changed_occurrences: Vec::new(),
        ..m.moves_on("cal-here")
    };
    let here = update_event(&m.f.host(), here).await;
    let said = here.unwrap_err().to_string();
    assert!(said.contains("not created yet"), "{said}");
    let at_once = EventSave {
        may_wait: false,
        ..m.moves_on("cal-h")
    };
    assert!(update_event(&m.f.host(), at_once).await.is_err());

    let shown = update_event(&m.f.host(), m.moves_on("cal-h"))
        .await
        .unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(third.asked(), [""; 0]);
    assert!(m.shown().is_empty());
    let places = "SELECT COUNT(*) FROM replaced_items WHERE own = 1";
    let count = |c: &rusqlite::Connection| c.query_row(places, [], |row| row.get::<_, u32>(0));
    assert_eq!(m.f.store.db.with_conn(count).unwrap(), 1);

    let (old, new) = m.later().await;
    assert_eq!((old, new), (vec!["read Standup".to_owned()], vec![]));
    assert_eq!(third.asked()[0], "create Standup in cal-h");
    let made = third.row("Standup-there").unwrap();
    assert_eq!(made.recurrence, weekly(&["17T08:00"]));
    let (old, new) = m.later().await;
    assert_eq!(old, ["read Standup", "delete Standup in cal-a"]);
    assert_eq!(new, [""; 0]);
}

/// Deleted meanwhile, it asks from its new place as well. Discarded, the original is back.
#[tokio::test]
async fn a_series_that_moves_on_can_go_back() {
    for is_gone in [true, false] {
        let m = Moves::of(standup(true), "caldav");
        let third = Arc::new(Diary::default());
        let place = &["cal-h"];
        m.f.store
            .calendar_account("acc-h", "caldav", third.clone(), place);
        m.waits("Standup", |_| ()).await;
        let on = m.moves_on("cal-h");
        let shown = update_event(&m.f.host(), on).await.unwrap();
        if is_gone {
            m.f.diary.rows.lock().unwrap().clear();
            m.later().await;
            let (id, since) = m.asks();
            assert_eq!(since, Some(SeriesSince::Gone));
            assert!(m.f.operations.decide(&id, false).unwrap());
        } else {
            assert!(m.f.shown("Standup").is_none());
            let mut kept = m.f.listed();
            kept.retain(|change| change.state == OperationState::Waiting);
            m.f.operations.discard(&kept[0].id).unwrap();
        }
        m.later().await;
        assert_eq!(third.asked(), [""; 0]);
        assert!(m
            .f
            .store
            .cache
            .shown_events("acc-h", "cal-h", august())
            .unwrap()
            .is_empty());
        assert_eq!(m.f.shown("Standup").is_none(), is_gone, "{}", shown.id);
    }
}

/// Its old calendar cannot be read. Only this one waits for that, and tries again by itself.
#[tokio::test]
async fn an_old_calendar_that_cannot_be_read_holds_up_nothing_else() {
    let busy = Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account);
    for (err, asks_again) in [(Error::unreached("no route"), true), (busy, false)] {
        let m = Moves::of(standup(false), "caldav");
        m.waits("Standup", |_| ()).await;
        m.waits("Call", |_| ()).await;
        m.f.diary.unread.lock().unwrap().push_back(err);
        let (old, new) = m.later().await;
        assert_eq!(old[0], "read Standup");
        assert_eq!(new, ["create Call in cal-g"]);
        // The deletion of the other original waits with its account.
        let left = [
            OperationState::Waiting,
            OperationState::Landed,
            OperationState::Waiting,
        ];
        assert_eq!(m.f.states(), left);
        assert_eq!(m.of_the_series().since, Some(SeriesSince::Unread));
        m.f.operations.run(Run::Due).await;
        assert_eq!(m.f.diary.asked(), [""; 0], "not before its time");
        if !asks_again {
            // Its account is held as well, and is not asked for the copy's sake.
            let sql = "UPDATE write_operations SET not_before_ms = anchored_at_ms";
            m.f.store.db.with_conn(|c| c.execute(sql, [])).unwrap();
            m.f.operations.run(Run::Due).await;
            assert_eq!(m.f.diary.asked(), [""; 0], "it said to wait");
            let held = m.of_the_series();
            assert_eq!(
                (held.since, held.hold),
                (Some(SeriesSince::Unread), Some(Hold::Busy))
            );
        }
        assert_eq!(m.there.asked(), [""; 0]);
        assert_eq!(m.later().await.1, ["create Standup in cal-g"]);
        assert_eq!(m.of_the_series().since, None);
    }
}

/// Nor is its old calendar read while its provider said to leave it alone, unless you send the
/// copy yourself. What was read then is shown.
#[tokio::test]
async fn an_old_calendar_is_left_alone_until_you_ask() {
    let m = Moves::of(standup(false), "caldav");
    m.waits("Standup", |_| ()).await;
    let wait = Some(std::time::Duration::from_secs(1800));
    let busy = Error::provider_busy_waiting(BusyDetail::TooManyRequests, BusyReach::Family, wait);
    AccountGates::new(m.f.store.db.clone())
        .note(ACC, Some(Family::Calendars), &busy)
        .unwrap();
    assert_eq!(m.later().await, (vec![], vec![]));
    let held = m.of_the_series();
    assert_eq!(held.since, Some(SeriesSince::Unread));

    let mut there = m.f.diary.rows.lock().unwrap().clone().into_iter();
    let mut row = there.find(|row| row.id == "Standup").unwrap();
    place("Room 2")(&mut row);
    m.f.puts("Standup", row);
    m.f.views.0.lock().unwrap().clear();
    m.f.operations.retry(&held.id).await.unwrap();
    assert_eq!(m.f.diary.asked()[0], "read Standup");
    assert_eq!(m.there.asked()[0], "create Standup in cal-g");
    assert!(m.f.views.0.lock().unwrap().contains(&CAL.to_string()));
}

/// Where the old calendar wants a sign-in, its copy goes on once that one is read again, and
/// not when the new one is.
#[tokio::test]
async fn a_sign_in_at_the_old_calendar_lets_the_copy_go_on() {
    let m = Moves::of(standup(false), "caldav");
    m.waits("Standup", |_| ()).await;
    let expired = Error::authentication("expired");
    m.f.diary.unread.lock().unwrap().push_back(expired);
    assert_eq!(m.later().await.1, [""; 0]);
    let held = || {
        (
            m.of_the_series().hold,
            m.of_the_series().next_at_ms.is_some(),
        )
    };
    assert_eq!(held(), (Some(Hold::SignIn), true));

    // An edit of the copy says nothing of the old account.
    let mut save = m.moves_on(TO);
    save.previous_calendar_id = None;
    title("Daily")(&mut save.event);
    save.changed_occurrences = Vec::new();
    update_event(&m.f.host(), save).await.unwrap();
    assert_eq!(held(), (Some(Hold::SignIn), true));
    assert_eq!(m.of_the_series().since, Some(SeriesSince::Unread));

    let reads = [(THERE, TO, true), (ACC, "cal-b", true), (ACC, CAL, false)];
    for diary in [&m.f.diary, &m.there] {
        diary.is_read.store(true, Ordering::Relaxed);
    }
    for (account, calendar, is_held) in reads {
        let adapter = m.f.store.registry.calendar_adapter(account).unwrap();
        let gates = AccountGates::new(m.f.store.db.clone());
        let watched = ObservedCalendar::new(account, gates, adapter);
        watched.get_events(calendar, august()).await.unwrap();
        let hold = is_held.then_some(Hold::SignIn);
        assert_eq!(held(), (hold, is_held), "{calendar}");
    }
    m.f.operations.run(Run::Due).await;
    assert_eq!(m.there.asked()[0], "create Daily in cal-g");
}

/// What holds up the account it goes to is what is said of a series that waits, though
/// nobody knows either what became of the old one.
#[tokio::test]
async fn a_series_waits_for_its_new_account_first() {
    let m = Moves::of(standup(false), "caldav");
    m.waits("Standup", |_| ()).await;
    let expired = Error::authentication("expired");
    m.f.diary.unread.lock().unwrap().push_back(expired);
    m.later().await;
    assert_eq!(m.of_the_series().since, Some(SeriesSince::Unread));
    m.f.operations.pause(THERE, true).unwrap();
    assert_eq!(m.of_the_series().since, None);
    m.f.operations.pause(THERE, false).unwrap();
    assert_eq!(m.of_the_series().since, Some(SeriesSince::Unread));
}

/// A series that waits to move is not split where it was: its new part would be created, and
/// then taken back.
#[tokio::test]
async fn a_series_that_waits_to_move_is_not_settled() {
    let m = Moves::of(standup(false), "caldav");
    let opened = m.f.shown("Standup");
    m.waits("Standup", |_| ()).await;
    let settled = settle_event(&m.f.host(), "Standup", CAL, opened).await;
    assert!(matches!(settled, Err(Error::NotFound(_))), "{settled:?}");
}

/// Whole days are the same days on a device in another zone, where the original is read
/// with them.
#[tokio::test]
async fn whole_days_are_the_same_in_another_zone() {
    for zone in FAR {
        let changed = Event {
            recurrence: None,
            ..of_days("FREQ=DAILY")
        };
        let changed = Event {
            id: cal_core::override_id("Days", day_at(5)),
            start: day_at(6),
            end: day_at(7),
            ..changed
        };
        let days = Fixture::with(Diary::default(), &[of_days("FREQ=DAILY"), changed]);
        let m = Moves::of(days, "caldav");
        m.waits("Days", |_| ()).await;
        let id = &m.f.listed()[0].id;
        let original = || {
            let own = |c: &rusqlite::Connection| replaced::own_of::<Event>(c, id);
            let (it, apart, _) = m.f.store.db.with_conn(own).unwrap().unwrap();
            (it.seen.unwrap(), apart)
        };
        let here = original();
        m.f.is_in(zone);
        let clock = cal_core::Zone::named(zone).unwrap();
        let midnight = |day| {
            let at = clock.with_ymd_and_hms(2026, 8, day, 0, 0, 0);
            at.unwrap().with_timezone(&Utc)
        };
        let (there, apart) = original();
        assert_eq!(
            (there.start, there.end),
            (midnight(3), midnight(4)),
            "{zone}"
        );
        let slot = cal_core::override_id("Days", midnight(5));
        assert_eq!(
            (apart[0].id.as_str(), apart[0].start),
            (slot.as_str(), midnight(6)),
            "{zone}"
        );
        m.f.is_home();
        assert_eq!(original(), here, "{zone}");
        assert_eq!(m.later().await.1, ["create Days in cal-g"], "{zone}");
    }
}

/// What Aperio read since you opened it goes along with the copy, but for what you both
/// changed.
#[tokio::test]
async fn a_change_read_since_it_was_opened_goes_along() {
    for is_same in [false, true] {
        let m = Moves::of(Fixture::new(), "caldav");
        let mut save = m.of_shown("Call");
        if is_same {
            place("Room 3")(&mut save.event);
        } else {
            title("Phone")(&mut save.event);
        }
        m.is_read_again("Call", place("Room 2"));
        let moved = update_event(&m.f.host(), save).await;
        if is_same {
            let failed = moved.unwrap_err().to_string();
            assert!(failed.contains("changed meanwhile"), "{failed}");
            assert_eq!(m.there.asked(), [""; 0]);
            continue;
        }
        let moved = moved.unwrap();
        assert_eq!(moved.title, "Phone");
        assert_eq!(moved.location.as_deref(), Some("Room 2"));
    }
}

/// A calendar without colours leaves out that of the event, whatever somebody else made of it.
#[tokio::test]
async fn a_colour_changed_meanwhile_is_no_reason_not_to_move() {
    let m = Moves::of(Fixture::new(), "caldav");
    m.is_read_again("Call", |row| row.color_hex = Some("#ff0000".into()));
    let mut save = m.of_shown("Call");
    save.event.color_hex = None;
    m.is_read_again("Call", |row| row.color_hex = Some("#0000ff".into()));
    let moved = update_event(&m.f.host(), save).await.unwrap();
    assert_eq!(moved.color_hex, None);
}

/// What you were asked about a series is still asked once you save its copy, and nobody
/// moves that on before you answered.
#[tokio::test]
async fn a_question_about_a_series_outlives_a_save_of_its_copy() {
    let m = Moves::of(standup(false), "caldav");
    let third = Arc::new(Diary::default());
    m.f.store
        .calendar_account("acc-h", "caldav", third.clone(), &["cal-h"]);
    m.waits("Standup", |_| ()).await;
    m.f.diary.elsewhere("Standup", |row| {
        row.start = at("03T10:00");
        row.end = at("03T10:30");
    });
    m.later().await;
    let (id, since) = m.asks();
    assert_eq!(since, Some(SeriesSince::Times));

    for change in [title("Daily"), title("Daily")] {
        let mut save = m.moves_on(TO);
        save.previous_calendar_id = None;
        save.changed_occurrences = Vec::new();
        change(&mut save.event);
        let shown = update_event(&m.f.host(), save).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Question));
        assert_eq!(m.asks(), (id.clone(), since));
    }
    let moved_on = update_event(&m.f.host(), m.moves_on("cal-h")).await;
    let refused = moved_on.unwrap_err().refusal();
    assert_eq!(refused, Some(cal_core::WriteRefusal::EarlierChangeWaits));
    assert_eq!(m.later().await, (vec![], vec![]));

    assert!(m.f.operations.decide(&id, true).unwrap());
    assert_eq!(m.later().await.1, ["create Daily in cal-g"]);
    assert_eq!(third.asked(), [""; 0]);
}

/// Called off in its old calendar since, it goes only where you say so.
#[tokio::test]
async fn an_event_called_off_meanwhile_is_asked_about() {
    for (name, goes_on) in [
        ("Standup", true),
        ("Standup", false),
        ("Call", true),
        ("Call", false),
    ] {
        let m = Moves::of(standup(true), "caldav");
        m.waits(name, |_| ()).await;
        m.is_read_again(name, |row| row.cancelled = true);
        assert_eq!(m.later().await.1, [""; 0], "{name}");
        let (id, since) = m.asks();
        assert_eq!(since, Some(SeriesSince::Cancelled), "{name}");

        assert!(m.f.operations.decide(&id, goes_on).unwrap());
        let mut old = m.f.later().await;
        let created = m
            .there
            .asked()
            .iter()
            .any(|what| what.starts_with("create"));
        assert_eq!(created, goes_on, "{name}");
        old.extend(m.f.later().await);
        let is_deleted = old.contains(&format!("delete {name} in cal-a"));
        assert_eq!(is_deleted, goes_on, "{name}: {old:?}");
        assert_eq!(m.f.shown(name).is_none(), goes_on, "{name}");
    }
}

/// Exchange marks each changed date of a series cancelled once that is. Where you move it all
/// the same, they go along.
#[tokio::test]
async fn the_changed_dates_of_a_series_called_off_go_along() {
    let m = Moves::of(standup(true), "caldav");
    m.waits("Standup", |_| ()).await;
    let rows = m.f.diary.rows.lock().unwrap().clone();
    for row in rows.iter().filter(|row| row.id.starts_with("Standup")) {
        m.is_read_again(&row.id, |row| row.cancelled = true);
    }
    let changed = rows
        .iter()
        .filter(|row| row.id.starts_with("Standup::rid::"));
    let changed = changed.count();
    assert!(changed > 0);
    m.later().await;
    let (id, since) = m.asks();
    assert_eq!(since, Some(SeriesSince::Cancelled));
    assert!(m.f.operations.decide(&id, true).unwrap());
    m.later().await;
    let made = m.there.rows.lock().unwrap().clone();
    let apart = made.iter().filter(|row| row.id.contains("::rid::"));
    assert_eq!(apart.count(), changed, "{made:?} {:?}", m.f.listed());
}

/// One that was called off by itself before, while the series still took place, stays so.
#[tokio::test]
async fn a_date_called_off_before_its_series_stays_so() {
    let series = Fixture::with(Diary::default(), &[moved_occurrence(), on_the_24th()]);
    let m = Moves::of(series, "caldav");
    let mut dates = m.f.diary.rows.lock().unwrap().clone();
    dates.retain(|row| row.id.starts_with("Standup::rid::"));
    assert_eq!(dates.len(), 2);
    m.is_read_again(&dates[0].id, |row| row.cancelled = true);
    m.waits("Standup", |_| ()).await;
    m.is_read_again("Standup", |row| row.cancelled = true);
    for row in &dates {
        m.is_read_again(&row.id, |row| row.cancelled = true);
    }
    m.later().await;
    let (id, since) = m.asks();
    assert_eq!(since, Some(SeriesSince::Cancelled));
    assert!(m.f.operations.decide(&id, true).unwrap());
    m.later().await;
    let made = m.there.rows.lock().unwrap().clone();
    let apart = made.iter().filter(|row| row.id.contains("::rid::"));
    assert_eq!(
        apart.count(),
        dates.len() - 1,
        "{made:?} {:?}",
        m.f.listed()
    );
    let slot = crate::series_read::slot_of(&dates[0]).unwrap();
    let series = made.iter().find(|row| row.recurrence.is_some()).unwrap();
    let gone = &series.recurrence.as_ref().unwrap().exceptions;
    assert!(gone.contains(&slot), "{gone:?}");
}

/// One that was called off, moves all the same as you say so, and takes place again before that:
/// its original is deleted without another question.
#[tokio::test]
async fn an_event_that_takes_place_again_moves() {
    for name in ["Standup", "Call"] {
        let m = Moves::of(standup(true), "caldav");
        m.waits(name, |_| ()).await;
        m.is_read_again(name, |row| row.cancelled = true);
        m.later().await;
        let (id, _) = m.asks();
        m.f.operations.pause(THERE, true).unwrap();
        assert!(m.f.operations.decide(&id, true).unwrap());
        m.is_read_again(name, |row| row.cancelled = false);
        m.f.operations.pause(THERE, false).unwrap();
        let mut old = m.f.later().await;
        old.extend(m.f.later().await);
        let is_deleted = old.contains(&format!("delete {name} in cal-a"));
        assert!(is_deleted, "{name}: {old:?} {:?}", m.f.states());
    }
}

/// A date of a series that is on its way is neither deleted nor made an event of its own
/// where it was: the series takes it along.
#[tokio::test]
async fn the_dates_of_a_series_on_its_way_take_no_change() {
    let m = Moves::of(Fixture::new(), "caldav");
    m.there.is_slow.store(true, Ordering::Relaxed);
    let local = &m.f.store.local;
    let home = local.create_calendar("Home", None, None, None).unwrap().id;
    let series = Event {
        recurrence: weekly(&[]),
        ..event("Mine", &home)
    };
    let new = crate::event_write::event_at_target(&series, Vec::new(), true);
    let mine = local.create_event(&home, new).await.unwrap();
    let slot = mine.start + chrono::Duration::days(7);
    let moved = EventSave {
        event: Event {
            calendar_id: TO.into(),
            ..mine.clone()
        },
        previous_calendar_id: Some(home.clone()),
        before: Some(mine.clone()),
        changed_occurrences: Vec::new(),
        may_wait: true,
        kept: None,
    };
    let alone = Event {
        recurrence: None,
        title: "Alone".into(),
        ..mine.clone()
    };
    let detach = Detach {
        calendar_id: home.clone(),
        series: mine.id.clone(),
        occurrence: slot,
        event: EventCreate {
            calendar_id: TO.into(),
            event: crate::event_write::event_at_target(&alone, Vec::new(), true),
            use_calendar_defaults: false,
            may_wait: true,
            asked: Default::default(),
        },
        private_reminders: None,
    };
    let host = m.f.host();
    let (moved, skipped, detached) = tokio::join!(
        update_event(&host, moved),
        skip_occurrence(&host, &mine.id, slot, &home, false, None),
        detach_occurrence(&host, detach),
    );
    assert!(moved.is_ok(), "{moved:?}");
    assert!(skipped.is_err(), "{skipped:?}");
    assert!(detached.is_err(), "{detached:?}");
    assert_eq!(m.there.asked().len(), 1, "{:?}", m.there.asked());
}

/// While an event moves nobody changes what it was: that would be lost with it.
#[tokio::test]
async fn an_event_on_its_way_takes_no_change_where_it_was() {
    for waits in [false, true] {
        let m = Moves::of(Fixture::new(), "caldav");
        let third = Arc::new(Diary::default());
        m.f.store
            .calendar_account("acc-h", "caldav", third.clone(), &["cal-h"]);
        m.there.is_slow.store(true, Ordering::Relaxed);
        if waits {
            let no_route = Answer::Fails(Error::unreached("no route"));
            m.there.writes.lock().unwrap().push_back(no_route);
        }
        let to = |calendar: &str| {
            let mut save = m.of_shown("Call");
            save.event.calendar_id = calendar.into();
            save
        };
        let mut edit = to(CAL);
        edit.previous_calendar_id = None;
        title("Phone")(&mut edit.event);
        let host = m.f.host();
        let (moved, edited, again, deleted) = tokio::join!(
            update_event(&host, to(TO)),
            update_event(&host, edit),
            update_event(&host, to("cal-h")),
            delete_event(&host, "Call", Some(CAL), false, true, None),
        );
        assert_eq!(moved.unwrap().pending.is_some(), waits);
        let is_gone = |done: cal_core::Result<Event>| matches!(done, Err(Error::NotFound(_)));
        assert!(is_gone(edited), "{waits}");
        assert!(is_gone(again), "{waits}");
        if waits {
            assert!(matches!(deleted, Err(Error::NotFound(_))), "{deleted:?}");
        }
        assert_eq!(third.asked(), [""; 0], "{waits}");
        // Saved after its move, it is not there any more.
        let old = m.f.diary.asked();
        match waits {
            true => assert_eq!(old, [""; 0]),
            false => assert_eq!(old[0], "delete Call in cal-a"),
        }
    }
}

/// Its copy stands, and only the deletion of the original waits: a second move that was asked
/// for meanwhile makes no second copy.
#[tokio::test]
async fn an_event_whose_original_is_still_to_go_moves_once() {
    let m = Moves::of(Fixture::new(), "caldav");
    m.there.is_slow.store(true, Ordering::Relaxed);
    let no_route = Answer::Fails(Error::unreached("no route"));
    m.f.diary.writes.lock().unwrap().push_back(no_route);
    let host = m.f.host();
    let (moved, again) = tokio::join!(
        update_event(&host, m.of_shown("Call")),
        update_event(&host, m.of_shown("Call")),
    );
    assert!(moved.unwrap().original_left_in.is_some());
    assert!(matches!(again, Err(Error::NotFound(_))), "{again:?}");
    let created = m.there.asked();
    assert_eq!(created, ["create Call in cal-g"]);
}

/// Neither is one of this device changed, or moved again, while its copy goes out.
#[tokio::test]
async fn an_event_of_this_device_on_its_way_takes_no_change() {
    let m = Moves::of(Fixture::new(), "caldav");
    m.there.is_slow.store(true, Ordering::Relaxed);
    let local = &m.f.store.local;
    let home = local.create_calendar("Home", None, None, None).unwrap().id;
    let new = crate::event_write::event_at_target(&event("Mine", &home), Vec::new(), true);
    let mine = local.create_event(&home, new).await.unwrap();
    let to = |calendar: &str, previous: Option<&String>| EventSave {
        event: Event {
            calendar_id: calendar.into(),
            title: "Phone".into(),
            ..mine.clone()
        },
        previous_calendar_id: previous.cloned(),
        before: Some(mine.clone()),
        changed_occurrences: Vec::new(),
        may_wait: true,
        kept: None,
    };
    let host = m.f.host();
    let (moved, edited, again) = tokio::join!(
        update_event(&host, to(TO, Some(&home))),
        update_event(&host, to(&home, None)),
        update_event(&host, to(TO, Some(&home))),
    );
    assert!(moved.is_ok(), "{moved:?}");
    assert!(edited.is_err(), "{edited:?}");
    assert!(matches!(again, Err(Error::NotFound(_))), "{again:?}");
    assert_eq!(m.there.asked(), ["create Phone in cal-g"]);
}

/// The same for one of this device, whose copy waits.
#[tokio::test]
async fn a_moved_event_of_this_device_takes_no_change() {
    let m = Moves::of(Fixture::new(), "caldav");
    let local = &m.f.store.local;
    let home = local.create_calendar("Home", None, None, None).unwrap().id;
    let series = Event {
        recurrence: weekly(&[]),
        ..event("Mine", &home)
    };
    let new = crate::event_write::event_at_target(&series, Vec::new(), true);
    let mine = local.create_event(&home, new).await.unwrap();
    let to = |calendar: &str, previous: Option<&String>| EventSave {
        event: Event {
            calendar_id: calendar.into(),
            title: "Phone".into(),
            ..mine.clone()
        },
        previous_calendar_id: previous.cloned(),
        before: Some(mine.clone()),
        changed_occurrences: Vec::new(),
        may_wait: true,
        kept: None,
    };
    let no_route = Answer::Fails(Error::unreached("no route"));
    m.there.writes.lock().unwrap().push_back(no_route);
    let host = m.f.host();
    let moved = update_event(&host, to(TO, Some(&home))).await.unwrap();
    assert_eq!(moved.pending, Some(PendingMark::NotSent));

    let edited = update_event(&host, to(&home, None)).await;
    assert!(matches!(edited, Err(Error::NotFound(_))), "{edited:?}");
    let deleted = delete_event(&host, &mine.id, Some(&home), false, true, None).await;
    assert!(matches!(deleted, Err(Error::NotFound(_))), "{deleted:?}");
    let slot = mine.start + chrono::Duration::days(7);
    let skipped = skip_occurrence(&host, &mine.id, slot, &home, false, None).await;
    assert!(matches!(skipped, Err(Error::NotFound(_))), "{skipped:?}");
}

/// While its copy waits, an event of this device is neither in the calendar, nor found, nor
/// does it ring where it was. Discarded, it is and does again.
#[tokio::test]
async fn a_moved_event_of_this_device_is_seen_only_where_it_goes() {
    let m = Moves::of(Fixture::new(), "caldav");
    let store = &m.f.store;
    let calendar = store.local.create_calendar("Home", None, None, None);
    let home = calendar.unwrap().id;
    let series = Event {
        title: "Lunch".into(),
        recurrence: weekly(&[]),
        reminders: before(30),
        ..event("Mine", &home)
    };
    let new = crate::event_write::event_at_target(&series, Vec::new(), true);
    let mine = store.local.create_event(&home, new).await.unwrap();
    let shared = store.db.shared();
    let seen = || {
        let rung = crate::reminders::enumerate_local_triggers(&shared, day(2).start, day(5).end);
        let found = store.local.search("Lunch", &SearchFilters::default());
        (rung.len(), found.unwrap().events.len())
    };
    let shown = || async { store.local.get_events(&home, august()).await.unwrap().len() };
    assert_eq!((shown().await, seen()), (1, (1, 1)));

    let save = EventSave {
        event: Event {
            calendar_id: TO.into(),
            ..mine.clone()
        },
        previous_calendar_id: Some(home.clone()),
        before: Some(mine.clone()),
        changed_occurrences: Vec::new(),
        may_wait: true,
        kept: None,
    };
    let no_route = Answer::Fails(Error::unreached("no route"));
    m.there.writes.lock().unwrap().push_back(no_route);
    update_event(&m.f.host(), save).await.unwrap();
    assert_eq!((shown().await, seen()), (0, (0, 0)));

    m.f.operations.discard(&m.f.listed()[0].id).unwrap();
    assert_eq!((shown().await, seen()), (1, (1, 1)));
}

/// The colour you gave a single date on this device is its colour in the copy as well, and
/// a series that is to take over the meeting of another one still does.
#[tokio::test]
async fn dates_keep_their_colour_and_a_part_its_turn_at_the_meeting() {
    let m = Moves::of(standup(true), "caldav");
    let db = &m.f.store.db;
    let shared = db.shared();
    let blue = m.f.store.local.create_color_label("Blue", "#0000ff");
    let colours = OverridesRepo::new(&shared);
    colours
        .set_event_color_label(TENTH, blue.unwrap().id.as_str())
        .unwrap();
    let link = "https://example.org/1";
    // Both have dates to come, or the meeting would go over at once.
    for id in ["Call", "Standup"] {
        m.is_read_again(id, |row| {
            row.description = Some(link.into());
            row.recurrence = weekly(&[]);
        });
    }
    let call = m.f.shown("Call").unwrap();
    let bound =
        MeetingsRepo::new(&shared).bind_to(&call, ("webex", "meeting-1"), link, Origin::Made);
    bound.unwrap();
    db.with_conn(|c| {
        c.execute(
            "INSERT INTO meeting_successors
                    (account_id, meeting_id, calendar_id, event_id, starts_at)
             VALUES ('webex', 'meeting-1', ?1, 'Standup', '2026-08-03T08:00:00Z')",
            [CAL],
        )
    })
    .unwrap();
    let is_next = |calendar: &str, id: &str| {
        let next = |c: &rusqlite::Connection| successor(c, (calendar, id));
        db.with_conn(next).unwrap().is_some()
    };
    assert!(is_next(CAL, "Standup"));

    let copy = m.waits("Standup", |_| ()).await;
    let slot = cal_core::override_id(&copy.id, at("10T08:00"));
    let coloured = colours.list_event_color_overrides().unwrap();
    let is_it = |id: &str| names_the_same(id, &slot, false);
    assert!(
        coloured.iter().any(|row| is_it(&row.event_id)),
        "{coloured:?}"
    );
    let next = (is_next(TO, &copy.id), is_next(CAL, "Standup"));
    assert_eq!(next, (true, false));

    m.f.operations.discard(&m.f.listed()[0].id).unwrap();
    assert!(is_next(CAL, "Standup"));
}

/// Once the copy of an event of this device stands, nothing of that is left here, and the other
/// devices hear of it. A series is not read again before: here it is always as it stands.
#[tokio::test]
async fn an_event_of_this_device_leaves_nothing_behind() {
    for recurrence in [None, weekly(&[])] {
        let m = Moves::of(Fixture::new(), "caldav");
        let store = &m.f.store;
        let calendar = store.local.create_calendar("Home", None, None, None);
        let home = calendar.unwrap().id;
        let event = Event {
            recurrence,
            ..event("Mine", &home)
        };
        let new = crate::event_write::event_at_target(&event, Vec::new(), true);
        let mine = store.local.create_event(&home, new).await.unwrap();
        let save = EventSave {
            event: Event {
                calendar_id: TO.into(),
                ..mine.clone()
            },
            previous_calendar_id: Some(home.clone()),
            before: Some(mine.clone()),
            changed_occurrences: Vec::new(),
            may_wait: true,
            kept: None,
        };
        let no_route = Answer::Fails(Error::unreached("no route"));
        m.there.writes.lock().unwrap().push_back(no_route);
        update_event(&m.f.host(), save).await.unwrap();
        m.there.asked();
        // Tied to it again, as where Aperio ended before that went over to the copy.
        let shared = store.db.shared();
        let blue = store.local.create_color_label("Blue", "#0000ff").unwrap();
        let colours = OverridesRepo::new(&shared);
        colours
            .set_event_color_label(&mine.id, blue.id.as_str())
            .unwrap();
        let links = EventLinks::new(&store.db, &store.log);
        let start = mine.start.to_rfc3339();
        links
            .set_reminders(&home, &mine.id, &[], "Mine", &start)
            .unwrap();

        assert_eq!(m.later().await.1, ["create Standup in cal-g"]);
        assert!(store.local.get_event_by_id(&mine.id).unwrap().is_none());
        let coloured = colours.list_event_color_overrides().unwrap();
        assert!(coloured.iter().all(|row| row.event_id != mine.id));
        let rings = EventRemindersRepo::new(&shared).get(&home, &mine.id);
        assert!(rings.unwrap().is_none_or(|row| row.title.is_empty()));
        let told = store.told().await;
        assert!(
            told.contains(&format!("event.deleted {}", mine.id)),
            "{told:?}"
        );
    }
}

/// The original cannot be deleted later where its guests were invited by a file, though its
/// copy invites nobody any more.
#[tokio::test]
async fn an_event_invited_by_file_does_not_wait() {
    let m = Moves::of(Fixture::new(), "caldav");
    m.is_read_again("Call", |row| row.invites_by_file = true);
    let no_route = Answer::Fails(Error::unreached("no route"));
    m.there.writes.lock().unwrap().push_back(no_route);
    let mut save = m.of_shown("Call");
    save.event.invites_by_file = false;
    let moved = update_event(&m.f.host(), save).await;
    assert!(moved.is_err(), "{moved:?}");
    assert!(m.f.listed().is_empty());
}

/// What was read of a series before its copy goes out is shown, also where the copy waits for
/// your answer then.
#[tokio::test]
async fn the_views_show_what_was_read_for_a_move() {
    let m = Moves::of(standup(false), "caldav");
    m.waits("Standup", |_| ()).await;
    let mut there = m.f.diary.row("Standup").unwrap();
    there.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;INTERVAL=2".into();
    m.f.puts("Standup", there);
    m.f.views.0.lock().unwrap().clear();
    m.later().await;
    assert_eq!(m.asks().1, Some(SeriesSince::Times));
    assert!(m.f.views.0.lock().unwrap().contains(&CAL.to_owned()));
}

/// An event of the phone's own calendars is moved at once or not at all: those are always there.
#[tokio::test]
async fn an_event_of_the_phones_own_calendars_does_not_wait() {
    let m = Moves::of(Fixture::new(), "caldav");
    let walk = event("Walk", "cal-d");
    let phone = Arc::new(Diary::default());
    phone.rows.lock().unwrap().push(walk.clone());
    let store = &m.f.store;
    store.calendar_account("acc-d", "device_calendar", phone.clone(), &["cal-d"]);
    store
        .cache
        .replace_calendar_events("acc-d", "cal-d", august(), std::slice::from_ref(&walk))
        .unwrap();
    let no_route = Answer::Fails(Error::unreached("no route"));
    m.there.writes.lock().unwrap().push_back(no_route);
    let save = EventSave {
        event: Event {
            calendar_id: TO.into(),
            ..walk.clone()
        },
        previous_calendar_id: Some("cal-d".into()),
        before: Some(walk),
        changed_occurrences: Vec::new(),
        may_wait: true,
        kept: None,
    };
    let moved = update_event(&m.f.host(), save).await;
    assert!(moved.is_err(), "{moved:?}");
    assert!(m.f.listed().is_empty());
}

/// What is tied to an event is known by its copy as long as that waits, and what it rings and
/// looks like by the original too. Discarded, it is all the original's again.
#[tokio::test]
async fn what_is_tied_to_an_event_waits_with_it() {
    for goes in [true, false] {
        let lunch = Event {
            title: "Lunch".into(),
            ..event("Lunch", CAL)
        };
        let m = Moves::of(
            Fixture::with(Diary::default(), std::slice::from_ref(&lunch)),
            "caldav",
        );
        m.f.ties("Lunch");
        let all = m.f.tied_in(CAL, "Lunch");
        let copy = m.waits("Lunch", |_| ()).await;
        assert_eq!(m.f.tied_in(TO, &copy.id), all);
        let left = m.f.tied_in(CAL, "Lunch");
        assert_eq!(left, ["reminders", "colour"]);
        if goes {
            m.later().await;
            assert_eq!(m.f.tied_in(TO, "Lunch-there"), all);
            // Nothing is left with the original once that is deleted.
            m.later().await;
            assert_eq!(m.f.tied_in(CAL, "Lunch"), [""; 0]);

            // Whoever ties it to the copy only now finds that one under its name by then.
            let m = Moves::of(
                Fixture::with(Diary::default(), std::slice::from_ref(&lunch)),
                "caldav",
            );
            let copy = m.waits("Lunch", |_| ()).await;
            m.later().await;
            m.f.ties("Lunch");
            let links = EventLinks::new(&m.f.store.db, &m.f.store.log);
            links.waits_to_move(CAL, "Lunch", None, (TO, &copy.id));
            assert_eq!(m.f.tied_in(TO, "Lunch-there"), all);
            assert!(m.f.tied_in(CAL, "Lunch").is_empty());
        } else {
            m.f.operations.discard(&m.f.listed()[0].id).unwrap();
            assert_eq!(m.f.tied_in(CAL, "Lunch"), all);
        }
    }
}

/// Private reminders an event no longer has are none of its copy's either: that rings as its
/// calendar says.
#[tokio::test]
async fn a_copy_does_not_take_over_that_nothing_rings() {
    let m = Moves::of(Fixture::new(), "caldav");
    m.f.ties("Call");
    let shared = m.f.store.db.shared();
    let reminders = EventRemindersRepo::new(&shared);
    let later = "2026-12-01T00:00:00Z";
    reminders.retire(CAL, "Call", later).unwrap();
    let copy = m.waits("Call", |_| ()).await;
    assert!(reminders.get(TO, &copy.id).unwrap().is_none());
}

/// What waits of the account goes out at the same time, and with it an earlier change of the
/// event that moves: neither waits for the other.
#[tokio::test]
async fn a_move_that_mails_does_not_hold_up_what_waits() {
    let m = Moves::of(standup(false), "caldav");
    m.is_read_again("Standup", |row| {
        row.attendees = vec!["ada@example.org".into()]
    });
    m.f.creates_later(new("Lunch")).await;
    m.f.offline();
    m.f.saves("Standup", title("Daily")).await.unwrap();
    for table in ["write_lanes", "write_operations"] {
        let sql = format!("UPDATE {table} SET not_before_ms = anchored_at_ms");
        m.f.store.db.with_conn(|c| c.execute(&sql, [])).unwrap();
    }
    let mut save = m.of_shown("Standup");
    save.event.calendar_id = "cal-b".into();
    save.event.send_invitations = true;
    save.kept = m.f.as_told(None);
    m.f.diary.is_slow.store(true, Ordering::Relaxed);
    let host = m.f.host();
    let both = async { tokio::join!(m.f.operations.run(Run::Due), update_event(&host, save)).1 };
    let moved = tokio::time::timeout(std::time::Duration::from_secs(20), both).await;
    let moved = moved.expect("neither waits for the other").unwrap();
    assert_eq!((moved.pending, moved.calendar_id.as_str()), (None, "cal-b"));
}

/// A series that moves as it was last read is read before its copy goes out. Where you were
/// asked for the mail to its guests already, both happen while you save.
#[tokio::test]
async fn a_meeting_moved_as_last_read_goes_at_once() {
    let m = Moves::of(standup(false), "caldav");
    m.is_read_again("Standup", |row| {
        row.attendees = vec!["ada@example.org".into()]
    });
    m.f.ties("Standup");
    let all = m.f.tied_in(CAL, "Standup");
    let mut save = m.of_shown("Standup");
    save.event.send_invitations = true;
    save.kept = m.f.as_told(None);
    let host = m.f.host();
    let moved = update_event(&host, save);
    let moved = tokio::time::timeout(std::time::Duration::from_secs(20), moved).await;
    let moved = moved.expect("nobody waits for the original").unwrap();
    assert_eq!(moved.pending, None);
    assert_eq!(moved.id, "Standup-there");
    assert_eq!(m.there.asked()[0], "create Standup in cal-g");
    let asked = m.f.diary.asked();
    assert_eq!(asked, ["read Standup", "delete Standup in cal-a"]);
    assert_eq!(m.f.tied_in(TO, "Standup-there"), all);
}

/// The occurrences of a series were read for its move: that some were deleted since it was
/// opened is no change of yours.
#[tokio::test]
async fn a_series_opened_before_a_date_was_deleted_moves() {
    let m = Moves::of(standup(false), "caldav");
    let mut save = m.of_shown("Standup");
    save.event.recurrence = weekly(&["17T08:00"]);
    m.is_read_again("Standup", |row| row.recurrence = weekly(&["17T08:00"]));
    let moved = update_event(&m.f.host(), save).await.unwrap();
    assert_eq!(moved.recurrence, weekly(&["17T08:00"]));

    // Nor where you move it to another time, which its deleted ones go along to.
    let m = Moves::of(standup(false), "caldav");
    let mut save = m.of_shown("Standup");
    (save.event.start, save.event.end) = (at("03T09:00"), at("03T10:00"));
    save.event.recurrence = weekly(&["17T09:00"]);
    m.is_read_again("Standup", |row| row.recurrence = weekly(&["17T08:00"]));
    let moved = update_event(&m.f.host(), save).await.unwrap();
    assert_eq!(moved.recurrence, weekly(&["17T09:00"]));
}

/// What somebody changed in a single event goes along; where you both changed the same, yours
/// goes, and theirs is shown before the original is deleted.
#[tokio::test]
async fn a_single_event_takes_a_change_along() {
    for (change, is_asked) in [(place("Room 2"), false), (place("Room 1"), true)] {
        let m = Moves::of(Fixture::new(), "caldav");
        let mine = |row: &mut Event| match is_asked {
            true => row.location = Some("Room 3".into()),
            false => row.title = "Phone".into(),
        };
        m.waits("Call", mine).await;
        m.is_read_again("Call", change);
        m.later().await;
        let made = m.there.rows.lock().unwrap()[0].clone();
        let room = if is_asked { "Room 3" } else { "Room 2" };
        assert_eq!(made.location.as_deref(), Some(room));
        m.later().await;
        assert_eq!(m.f.diary.row("Call").is_some(), is_asked);
        if is_asked {
            assert_eq!(m.asks().1, None);
        }
    }
}

/// A date of a series whose move was turned away that is to be an event of its own is none of
/// the series any more: that waits until the event stands.
#[tokio::test]
async fn a_date_detached_after_the_move_was_turned_away_is_there_once() {
    let m = Moves::of(standup(false), "caldav");
    m.waits("Standup", |_| {}).await;
    let no = Error::server_refused(403, "read only");
    m.there.writes.lock().unwrap().push_back(Answer::Fails(no));
    m.later().await;
    let refused = m.of_the_series();
    assert_eq!(refused.state, OperationState::Refused);
    m.f.detaches_later("24T08:00", "Retro").await;
    m.f.offline();
    m.f.operations.retry(&refused.id).await.unwrap();
    assert_eq!(m.of_the_series().state, OperationState::Refused);
    m.f.no_pause();
    m.f.operations.retry(&refused.id).await.unwrap();
    for _ in 0..3 {
        m.later().await;
    }
    let made = m.there.row("Standup-there").unwrap();
    let skipped = made.recurrence.unwrap().exceptions;
    assert_eq!(skipped, [at("24T08:00")], "{:?}", m.f.listed());
    assert_eq!(m.f.how_many("Retro"), 1);
}

/// A date you delete of a series whose move was turned away is not back in the new calendar,
/// though that still waits when you try it again.
#[tokio::test]
async fn a_date_deleted_after_the_move_was_turned_away_stays_deleted() {
    let m = Moves::of(standup(false), "caldav");
    m.waits("Standup", |_| {}).await;
    let no = Error::server_refused(403, "read only");
    m.there.writes.lock().unwrap().push_back(Answer::Fails(no));
    m.later().await;
    let refused = m.of_the_series();
    assert_eq!(refused.state, OperationState::Refused);
    m.f.offline();
    m.f.skips("24T08:00").await;
    m.f.offline();
    m.f.operations.retry(&refused.id).await.unwrap();
    assert_eq!(m.of_the_series().state, OperationState::Refused);
    m.later().await;
    m.f.operations.retry(&refused.id).await.unwrap();
    for _ in 0..3 {
        m.later().await;
    }
    let made = m.there.row("Standup-there").unwrap();
    let skipped = made.recurrence.unwrap().exceptions;
    assert_eq!(skipped, [at("24T08:00")], "{:?}", m.f.listed());
}
