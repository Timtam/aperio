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
        recurrence: Some(EventRecurrence {
            rrule: "FREQ=DAILY".into(),
            exceptions: Vec::new(),
        }),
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
