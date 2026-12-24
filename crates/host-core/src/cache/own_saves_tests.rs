use super::*;
use crate::write_fixture::event;

const ACC: &str = "acc";
const CAL: &str = "cal";

fn store() -> CacheStore {
    CacheStore::new(crate::db::DbHandle::open_in_memory().unwrap())
}

fn version(id: &str, etag: &str) -> Event {
    Event {
        etag: Some(etag.into()),
        ..event(id, CAL)
    }
}

/// Every copy a save replaced leads to what the last one left, under whatever id
/// Exchange gave the event since; that copy itself, and one nobody saved over, lead
/// nowhere.
#[test]
fn every_replaced_copy_leads_to_the_last_save() {
    let cache = store();
    let first = version("S:item|1", "1");
    let opened = Some(first.clone());
    cache.note_own_save(ACC, opened, Some(&first), &version("S:item|2", "2"));
    // The single became a series.
    cache.note_own_save(ACC, None, None, &version("M:item|3", "3"));
    let over = |etag: &str| {
        cache
            .own_save_over(ACC, CAL, "S:item|1", Some(etag))
            .map(|(copy, own)| (copy.id, own.saved.id))
    };
    let last = "M:item|3".to_string();
    assert_eq!(over("1"), Some(("S:item|1".into(), last.clone())));
    assert_eq!(over("2"), Some(("S:item|2".into(), last.clone())));
    assert_eq!(over("3"), None);
    assert_eq!(over("9"), None);
    assert!(cache.own_save_over(ACC, CAL, "S:item|1", None).is_none());
    let own = |calendar: &str, id: &str| {
        let own = cache.own_save(ACC, calendar, id, None);
        own.map(|own| own.saved)
    };
    assert_eq!(own(CAL, "S:item|9").unwrap().id, last);
    assert!(own(CAL, "S:other|1").is_none());
    assert!(own("elsewhere", "S:item|1").is_none());
    // An occurrence is an event of its own, however its slot is spelled.
    let slot = "M:item|3::rid::2026-08-10T08:00:00";
    assert!(own(CAL, &format!("{slot}Z")).is_none());
    cache.note_own_save(ACC, None, None, &version(&format!("{slot}Z"), "4"));
    assert!(own(CAL, &format!("{slot}+00:00")).is_some());
}

/// A cached row of a version none of this app's saves replaced or left was read
/// after them, and counts instead.
#[test]
fn a_newer_row_in_the_cache_counts_instead_of_the_own_save() {
    let cache = store();
    let opened = version("ev-1", "1");
    cache.note_own_save(ACC, Some(opened), None, &version("ev-1", "2"));
    for (shown, counts) in [("1", true), ("2", true), ("3", false)] {
        let shown = version("ev-1", shown);
        let own = cache.own_save(ACC, CAL, "ev-1", Some(&shown));
        assert_eq!(own.is_some(), counts, "{:?}", shown.etag);
    }
}

/// What somebody else changed is told of every copy from before it, and of none that
/// shows it.
#[test]
fn what_others_changed_is_noted_beside_the_older_copies() {
    let cache = store();
    let placed = |etag: &str, place: &str, title: &str| Event {
        location: Some(place.into()),
        title: title.into(),
        ..version("ev-1", etag)
    };
    let (first, theirs) = (placed("1", "Rome", "Call"), placed("2", "Turin", "Call"));
    let mine = placed("3", "Turin", "Sync");
    cache.note_own_save(ACC, Some(first.clone()), Some(&theirs), &mine);
    let others = |row: Option<&Event>| cache.own_save(ACC, CAL, "ev-1", row).unwrap().others;
    assert_eq!(others(Some(&first)), [EventField::Location]);
    assert_eq!(others(Some(&mine)), []);

    // Your next save goes over a title of theirs.
    let theirs = placed("4", "Turin", "Retro");
    cache.note_own_save(
        ACC,
        Some(mine.clone()),
        Some(&theirs),
        &placed("5", "Bonn", "Retro"),
    );
    assert_eq!(
        others(Some(&first)),
        [EventField::Location, EventField::Title]
    );
    assert_eq!(others(Some(&mine)), [EventField::Title]);
    assert_eq!(others(None).len(), 3, "whichever copy the user saw");
    let (_, own) = cache.own_save_over(ACC, CAL, "ev-1", Some("3")).unwrap();
    assert_eq!(own.others, [EventField::Title]);
}

/// A refresh that began after the save has read it; one that began before may not
/// have.
#[test]
fn a_whole_read_begun_after_the_save_makes_it_forgotten() {
    let cache = store();
    let before = cache.event_proof_mark(ACC, CAL);
    cache.begin_event_write(ACC, CAL);
    cache.note_own_save(ACC, None, None, &version("ev-1", "2"));
    cache.end_event_write(ACC, CAL);

    cache.mark_events_refreshed(ACC, CAL, before);
    assert!(cache.own_save(ACC, CAL, "ev-1", None).is_some());
    cache.mark_events_refreshed(ACC, CAL, cache.event_proof_mark(ACC, CAL));
    assert!(cache.own_save(ACC, CAL, "ev-1", None).is_none());
}
