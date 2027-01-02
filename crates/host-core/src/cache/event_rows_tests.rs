//! Single events in the store. What waits of them is tested with the queue
//! (`operations/events_tests.rs`).

use cal_core::EventRecurrence;
use chrono::{TimeZone, Utc};

use super::*;
use crate::cache::tests::{event, setup_in, ACC, CAL};
use crate::db::DbHandle;

const SLOT: &str = "2026-05-30T10:00:00+00:00";

fn occurrence(series: &str) -> String {
    format!("{series}{}{SLOT}", cal_core::OVERRIDE_ID_MARKER)
}

fn daily(id: &str) -> Event {
    Event {
        recurrence: Some(EventRecurrence::new("FREQ=DAILY".into(), Vec::new())),
        ..event(id, 8, 9)
    }
}

fn day() -> DateRange {
    let midnight = |day| Utc.with_ymd_and_hms(2026, 5, day, 0, 0, 0).unwrap();
    DateRange::new(midnight(30), midnight(31))
}

/// A store whose calendar has `rows`.
fn with(rows: &[Event]) -> CacheStore {
    let store = setup_in(DbHandle::open_in_memory().unwrap());
    let kept = store.replace_calendar_events(ACC, CAL, day(), rows);
    assert_eq!(kept.unwrap(), !rows.is_empty());
    store
}

fn ids(store: &CacheStore) -> Vec<String> {
    let rows = store.read_events(ACC, CAL, day()).unwrap();
    let mut ids: Vec<_> = rows.into_iter().map(|row| row.id).collect();
    ids.sort();
    ids
}

fn put(store: &CacheStore, event: &Event) {
    store
        .db
        .with_tx(|tx| put_event(tx, ACC, CAL, event))
        .unwrap();
}

/// An event is found by what stays the same of its id. An occurrence with a row of its
/// own is another event than its series, and a longer id that begins alike names
/// another resource.
#[test]
fn an_event_is_found_under_any_version_of_its_id() {
    let rows = [
        daily("M:A|ck1"),
        event(&occurrence("M:A|ck1"), 10, 11),
        event("S:AB|ck1", 12, 13),
    ];
    let store = with(&rows);
    let found = |id: &str| {
        let row = store.db.with_conn(|c| event_row(c, ACC, CAL, id, Ok));
        row.unwrap().map(|row| row.id)
    };
    for id in ["M:A|ck1", "M:A|ck7", "S:A|ck1", "A"] {
        assert_eq!(found(id).as_deref(), Some("M:A|ck1"), "{id}");
    }
    for id in ["M:A|ck1", "M:A|ck7", "A"] {
        assert_eq!(found(&occurrence(id)), Some(occurrence("M:A|ck1")), "{id}");
    }
    assert_eq!(found("AB").as_deref(), Some("S:AB|ck1"));
    assert_eq!(found("B"), None);

    let apart = |id: &str| {
        store
            .db
            .with_conn(|c| has_occurrences_apart(c, ACC, CAL, id))
    };
    assert!(apart("M:A|ck7").unwrap());
    assert!(!apart("S:AB|ck1").unwrap());
}

/// A saved event may come back under a new id (Exchange's ChangeKey). The next read
/// serves it under the id it has now, or the healing would take a group member back to
/// the old one (Toni's manual round, 2026-11-28).
#[test]
fn a_saved_event_takes_the_place_of_the_one_before() {
    // The store may have read a newer version than the one that was saved.
    for held in ["M:A|ck1", "M:A|ck1b"] {
        let rows = [
            daily(held),
            event(&occurrence(held), 10, 11),
            event("S:B|ck1", 12, 13),
        ];
        let store = with(&rows);
        let saved = Event {
            title: "Renamed".into(),
            send_invitations: true,
            truncate_tail_overrides: true,
            ..daily("M:A|ck2")
        };
        put(&store, &saved);
        let moved = occurrence("M:A|ck2");
        assert_eq!(ids(&store), ["M:A|ck2", moved.as_str(), "S:B|ck1"]);
        let series = store.read_event(ACC, CAL, "M:A|ck2").unwrap().unwrap();
        assert_eq!(series.title, "Renamed");
        // Stored as a read carries it: a later write built from the row must not mail
        // the guests or cut the series because this save did.
        assert!(!series.send_invitations && !series.truncate_tail_overrides);
        let there = store.read_event(ACC, CAL, &moved).unwrap().unwrap();
        assert_eq!(there.title, rows[1].title, "moved unchanged");

        // One occurrence saved leaves its series alone.
        let changed = Event {
            title: "Only this one".into(),
            ..event(&moved, 14, 15)
        };
        put(&store, &changed);
        assert_eq!(ids(&store), ["M:A|ck2", moved.as_str(), "S:B|ck1"]);
        let there = store.read_event(ACC, CAL, &moved).unwrap().unwrap();
        assert_eq!(there.title, "Only this one");
    }
}

/// What its provider moved with the series stands there at once, or it would be shown
/// twice until the next read.
#[test]
fn a_changed_occurrence_goes_with_its_series() {
    let slot = |day, hour| Utc.with_ymd_and_hms(2026, 5, day, hour, 0, 0).unwrap();
    let was = Event {
        start: slot(28, 10),
        end: slot(28, 11),
        ..daily("ev")
    };
    let renamed = event(&occurrence("ev"), 10, 11);
    let later = Event {
        id: cal_core::override_id("ev", slot(31, 10)),
        start: slot(30, 20),
        end: slot(30, 21),
        ..renamed.clone()
    };
    let store = with(&[was.clone(), renamed, later]);
    let saved = Event {
        start: slot(28, 12),
        end: slot(28, 14),
        moved_occurrences: [30, 31]
            .map(|day| MovedOccurrence {
                from: slot(day, 10),
                to: slot(day, 12),
            })
            .to_vec(),
        ..was
    };
    put(&store, &saved);
    let row = |day| {
        let id = cal_core::override_id("ev", slot(day, 12));
        let row = store.read_event(ACC, CAL, &id).unwrap().unwrap();
        (row.start, row.end)
    };
    assert_eq!(row(30), (slot(30, 12), slot(30, 14)));
    assert_eq!(row(31), (slot(30, 20), slot(30, 21)), "its own time");
    assert_eq!(ids(&store).len(), 3);
    let series = store.read_event(ACC, CAL, "ev").unwrap().unwrap();
    assert!(series.moved_occurrences.is_empty());
}

/// Moved by one of its own steps, one goes where the next one was.
#[test]
fn changed_occurrences_beside_each_other_all_go_with_their_series() {
    let slot = |day| Utc.with_ymd_and_hms(2026, 5, day, 10, 0, 0).unwrap();
    for (from, by) in [([30, 31], 1), ([31, 30], 1), ([30, 31], -1), ([31, 30], -1)] {
        let was = Event {
            start: slot(28),
            end: slot(28) + chrono::Duration::hours(1),
            ..daily("ev")
        };
        let to = |at| at + chrono::Duration::days(by);
        let apart = from.map(|day| Event {
            id: cal_core::override_id("ev", slot(day)),
            title: format!("of {day}"),
            start: slot(day),
            end: slot(day) + chrono::Duration::hours(1),
            recurrence: None,
            ..was.clone()
        });
        let store = with(&[vec![was.clone()], apart.to_vec()].concat());
        let along = from.map(|day| MovedOccurrence {
            from: slot(day),
            to: to(slot(day)),
        });
        let saved = Event {
            start: to(was.start),
            end: to(was.end),
            moved_occurrences: along.to_vec(),
            ..was
        };
        put(&store, &saved);
        for day in from {
            let id = cal_core::override_id("ev", to(slot(day)));
            let row = store.read_event(ACC, CAL, &id).unwrap();
            let title = row.map(|row| row.title);
            assert_eq!(title, Some(format!("of {day}")), "{from:?} by {by}");
        }
    }
}

/// A save that took the repeat away leaves no occurrence of the old series standing as
/// an orphan next to the single.
#[test]
fn a_series_saved_as_a_single_drops_its_occurrences() {
    let store = with(&[daily("M:A|ck1"), event(&occurrence("M:A|ck1"), 10, 11)]);
    put(&store, &event("S:A|ck2", 8, 9));
    assert_eq!(ids(&store), ["S:A|ck2"]);
}

/// A calendar nobody has read shows nothing rather than one event as if it were all.
#[test]
fn a_calendar_without_rows_gets_none() {
    let store = with(&[]);
    put(&store, &event("S:A|ck1", 8, 9));
    assert_eq!(ids(&store), [] as [String; 0]);
}

#[test]
fn a_series_goes_with_its_occurrences_and_an_occurrence_alone() {
    let rows = [
        daily("M:A|ck1"),
        event(&occurrence("M:A|ck1"), 10, 11),
        event("S:AB|ck1", 12, 13),
    ];
    for (gone, left) in [
        ("M:A|ck2".to_string(), vec!["S:AB|ck1"]),
        (occurrence("M:A|ck2"), vec!["M:A|ck1", "S:AB|ck1"]),
    ] {
        let store = with(&rows);
        let dropped = store.db.with_tx(|tx| drop_event(tx, ACC, CAL, &gone));
        dropped.unwrap();
        assert_eq!(ids(&store), left, "{gone}");
    }
}

/// One event is read again: what came back is all there is of it, unless this app wrote
/// the calendar meanwhile.
#[test]
fn an_event_read_again_replaces_what_the_store_has_of_it() {
    let store = with(&[
        daily("M:A|ck1"),
        event(&occurrence("M:A|ck1"), 10, 11),
        event("S:B|ck1", 12, 13),
    ]);
    let current = || store.refresh_generation(ACC, SyncScope::Events, CAL);
    let keep = |rows: &[Event], generation: u64| {
        store
            .keep_event_if_current(ACC, CAL, "M:A|ck1", rows, generation)
            .unwrap()
    };
    let as_it_was = [event(&occurrence("M:A|ck1"), 10, 11), daily("M:A|ck1")];
    assert_eq!(keep(&as_it_was, current()), Some(false));

    let before = current();
    store.invalidate(ACC, SyncScope::Events, CAL).unwrap();
    assert_eq!(keep(&[daily("M:A|ck2")], before), None);
    assert_eq!(ids(&store).len(), 3);

    assert_eq!(keep(&[daily("M:A|ck2")], current()), Some(true));
    assert_eq!(ids(&store), ["M:A|ck2", "S:B|ck1"]);
    assert_eq!(keep(&[], current()), Some(true));
    assert_eq!(ids(&store), ["S:B|ck1"]);
    assert_eq!(keep(&[], current()), Some(false));
}

/// A series knows nothing of its occurrences that were deleted, or moved, as a row of
/// their own. Where such a row lies outside of what is read, the old place of it must not
/// show there: neither by its end, as last night's shift does, nor whole.
#[test]
fn what_a_series_has_elsewhere_leaves_its_place_empty() {
    let at = |day, hour| Utc.with_ymd_and_hms(2026, 5, day, hour, 0, 0).unwrap();
    let nights = Event {
        start: at(20, 22),
        end: at(21, 6),
        ..daily("nights")
    };
    let apart = |day, start, end, cancelled| {
        let marker = cal_core::OVERRIDE_ID_MARKER;
        let slot = at(day, 22).to_rfc3339();
        Event {
            id: format!("nights{marker}{slot}"),
            start,
            end,
            cancelled,
            ..event("nights", 8, 9)
        }
    };
    let rows = [
        nights,
        // Off since the 25th, whose end no other day shows.
        apart(25, at(25, 22), at(25, 22), true),
        // Off last night, as Google says it: without a time of its own.
        apart(29, at(29, 22), at(29, 22), true),
        // Tonight's was moved to the next month.
        apart(
            30,
            at(30, 22) + TimeDelta::days(9),
            at(31, 6) + TimeDelta::days(9),
            false,
        ),
    ];
    let store = with(&rows);
    let shown = store.shown_events(ACC, CAL, day()).unwrap();
    let empty: Vec<_> = shown[1..]
        .iter()
        .map(|row| (row.id.as_str(), row.start, row.end, row.cancelled))
        .collect();
    let left = |row: &Event, day| (at(day, 22), row.id.clone());
    let expected = [left(&rows[2], 29), left(&rows[3], 30)];
    assert_eq!(shown[0].id, "nights");
    assert_eq!(empty.len(), 2);
    for ((id, start, end, cancelled), (slot, expected)) in empty.into_iter().zip(&expected) {
        assert_eq!((id, start, end), (expected.as_str(), *slot, *slot));
        assert!(cancelled);
    }

    // One that is read itself is not there twice.
    let whole = DateRange::new(at(20, 0), at(31, 0) + TimeDelta::days(30));
    assert_eq!(store.shown_events(ACC, CAL, whole).unwrap().len(), 4);
}

/// A series whose dates are rows all of them, and those of `hours`.
fn hourly(rrule: &str, hours: std::ops::Range<u32>) -> (Event, Vec<Event>) {
    let repeat = EventRecurrence {
        dates_are_rows: true,
        ..EventRecurrence::new(rrule.into(), Vec::new())
    };
    let head = Event {
        recurrence: Some(repeat),
        ..event("s", 8, 9)
    };
    let date = |hour| Event {
        title: head.title.clone(),
        ..event("", hour, hour + 1)
    };
    let dates = hours.map(date).map(|date| Event {
        id: cal_core::override_id("s", date.start),
        ..date
    });
    let dates = dates.collect();
    (head, dates)
}

/// Its dates are not read anew before the next refresh, and what is shown and searched until
/// then is to be what was saved.
#[test]
fn the_dates_of_a_saved_series_follow_it() {
    let (head, mut dates) = hourly("FREQ=HOURLY", 8..12);
    dates[2].title = "Elsewhere".into();
    let store = || with(&[vec![head.clone()], dates.clone()].concat());
    let shown = |store: &CacheStore| {
        let rows = store.read_events(ACC, CAL, day()).unwrap().into_iter();
        let mut rows: Vec<_> = rows
            .filter(|row| row.recurrence.is_none())
            .map(|row| {
                let hours =
                    row.start.format("%H:%M").to_string() + &row.end.format("-%H:%M").to_string();
                (hours, row.title)
            })
            .collect();
        rows.sort();
        rows
    };
    let named = |rows: &[(&str, &str)]| -> Vec<(String, String)> {
        rows.iter()
            .map(|(at, title)| (at.to_string(), title.to_string()))
            .collect()
    };

    let renamed = store();
    let quarter = chrono::Duration::minutes(15);
    let new = Event {
        title: "Daily".into(),
        end: head.end - quarter,
        ..head.clone()
    };
    put(&renamed, &new);
    let all = [
        ("08:00-08:45", "Daily"),
        ("09:00-09:45", "Daily"),
        ("10:00-11:00", "Elsewhere"),
        ("11:00-11:45", "Daily"),
    ];
    assert_eq!(shown(&renamed), named(&all));

    // The platform has no date there that the changed one could stand for.
    let moved = store();
    let new = Event {
        start: head.start + quarter,
        end: head.end + quarter,
        recurrence: hourly("FREQ=DAILY", 0..0).0.recurrence,
        ..head.clone()
    };
    put(&moved, &new);
    assert_eq!(shown(&moved), named(&[("08:15-09:15", "Event s")]));

    let cut = store();
    let (new, _) = hourly("FREQ=HOURLY;UNTIL=20260530T093000Z", 0..0);
    put(&cut, &new);
    let left = [("08:00-09:00", "Event s"), ("09:00-10:00", "Event s")];
    assert_eq!(shown(&cut), named(&left));
}

/// The iPhone names the first date nobody changed. Ended before it, the series has those alone
/// that were changed before.
#[test]
fn a_series_that_ends_before_its_first_date_keeps_what_was_changed_before_that() {
    let (head, mut dates) = hourly("FREQ=DAILY", 10..11);
    let changed = |day: i64| {
        let slot = head.start + chrono::Duration::days(day);
        Event {
            id: cal_core::override_id("s", slot),
            start: slot + chrono::Duration::hours(1),
            end: slot + chrono::Duration::hours(2),
            title: "Elsewhere".into(),
            recurrence: None,
            ..head.clone()
        }
    };
    dates[0].start = head.start;
    dates[0].end = head.end;
    dates[0].id = cal_core::override_id("s", head.start);
    dates.extend([changed(-2), changed(-1)]);
    let store = with(&[vec![head.clone()], dates].concat());
    let (new, _) = hourly("FREQ=DAILY;UNTIL=20260529T075959Z", 0..0);
    put(&store, &new);
    let whole = crate::cache::unbounded_window();
    let rows = store.read_events(ACC, CAL, whole).unwrap().into_iter();
    let left: Vec<_> = rows.filter(|row| row.recurrence.is_none()).collect();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].id, changed(-2).id);
}

/// Each date comes to where the next one stood, or the one before it.
#[test]
fn a_series_moved_by_a_whole_turn_keeps_its_dates() {
    let (head, mut dates) = hourly("FREQ=HOURLY", 8..12);
    dates[2].title = "Elsewhere".into();
    let hours = |by: i64| {
        let store = with(&[vec![head.clone()], dates.clone()].concat());
        let by = chrono::Duration::hours(by);
        let new = Event {
            start: head.start + by,
            end: head.end + by,
            ..head.clone()
        };
        put(&store, &new);
        let rows = store.read_events(ACC, CAL, day()).unwrap().into_iter();
        let mut rows: Vec<_> = rows
            .filter(|row| row.recurrence.is_none())
            .map(|row| row.start.format("%H ").to_string() + &row.title)
            .collect();
        rows.sort();
        rows
    };
    let changed = "10 Elsewhere";
    assert_eq!(
        hours(1),
        ["09 Event s", changed, "11 Event s", "12 Event s"]
    );
    assert_eq!(
        hours(-1),
        ["07 Event s", "08 Event s", "09 Event s", changed]
    );
}

/// Aperio's own rule does not make the day it starts on, and the phone shows it all the same.
#[test]
fn a_start_off_the_rule_stays() {
    // The 30th of May 2026 is a Saturday.
    let (head, dates) = hourly("FREQ=WEEKLY;BYDAY=MO", 8..9);
    let store = with(&[vec![head.clone()], dates].concat());
    let quarter = chrono::Duration::minutes(15);
    for by in [chrono::Duration::zero(), quarter] {
        let new = Event {
            title: "Daily".into(),
            start: head.start + by,
            ..head.clone()
        };
        put(&store, &new);
        let rows = store.read_events(ACC, CAL, day()).unwrap().into_iter();
        let mut dates = rows.filter(|row| row.recurrence.is_none());
        let date = dates.next().expect("its first date");
        assert_eq!((date.start, date.title.as_str()), (new.start, "Daily"));
        assert!(dates.next().is_none());
    }
}

/// The platform says nothing of what was deleted: it is what the rule makes and nobody lists.
#[test]
fn a_date_that_is_not_listed_was_deleted() {
    let (head, mut dates) = hourly("FREQ=HOURLY;UNTIL=20260530T123000Z", 8..13);
    dates[3].title = "Elsewhere".into();
    dates.remove(1);
    let store = with(&[vec![head], dates].concat());
    let different = || {
        let rows = store.read_series_rows(ACC, CAL, "s").unwrap().rows;
        rows.into_iter()
            .map(|row| (row.start.format("%H").to_string(), row.cancelled))
            .collect::<Vec<_>>()
    };
    let changed = ("11".to_string(), false);
    assert_eq!(different(), [changed.clone(), ("09".to_string(), true)]);
    // Nothing is known once the calendar was written to.
    store.invalidate(ACC, SyncScope::Events, CAL).unwrap();
    assert_eq!(different(), [changed]);
}
