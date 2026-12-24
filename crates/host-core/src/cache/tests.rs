//! Unit tests for the external-adapter snapshot cache (CACHE-0).

use super::{
    drop_task, insert_event, listing_delta, now_ts, put_task, Attempt, CacheStore, Delta,
    ListingDelta, RefreshCause, RefreshCoordinator, SyncScope,
};
use crate::db::DbHandle;
use cal_core::event_diff::EventField;
use cal_core::{
    Calendar, Contact, ContactList, DateRange, Event, EventRecurrence, Section, Task, TaskList,
    TaskPriority, TaskStatus,
};
use chrono::{DateTime, TimeZone, Utc};
use rusqlite::params;

pub(crate) const ACC: &str = "acc-1";
pub(crate) const CAL: &str = "cal-1";
pub(crate) const LIST: &str = "list-1";

/// The covered event window for `cal`, if a refresh recorded one.
fn event_window(
    store: &CacheStore,
    acc: &str,
    cal: &str,
) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let state = store.get_sync_state(acc, SyncScope::Events, cal).unwrap()?;
    Some((state.window_start?, state.window_end?))
}

/// Put one event row into the cache, the way a refresh stores it, without
/// touching the window or freshness.
fn upsert_event(store: &CacheStore, acc: &str, cal: &str, ev: &Event) {
    store
        .db
        .with_conn(|c| insert_event(c, acc, cal, ev, &now_ts()))
        .unwrap();
}

/// Drop one event row from the cache.
fn remove_event(store: &CacheStore, acc: &str, cal: &str, id: &str) {
    store
        .db
        .with_conn(|c| {
            c.execute(
                "DELETE FROM cache_events WHERE account_id = ?1 AND calendar_id = ?2 AND id = ?3",
                params![acc, cal, id],
            )
        })
        .unwrap();
}

fn setup() -> CacheStore {
    setup_in(DbHandle::open_in_memory().unwrap())
}

pub(crate) fn setup_in(db: DbHandle) -> CacheStore {
    let store = CacheStore::new(db);
    // Cache rows FK onto an account, so seed an external one.
    store
        .db
        .with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES (?1, 'caldav', 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                params![ACC],
            )
        })
        .unwrap();
    store
}

fn range(start_h: u32, end_h: u32) -> DateRange {
    DateRange::new(
        Utc.with_ymd_and_hms(2026, 5, 30, start_h, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 5, 30, end_h, 0, 0).unwrap(),
    )
}

/// Whole-day range (midnight to next midnight) for "read everything" assertions.
fn wide() -> DateRange {
    DateRange::new(
        Utc.with_ymd_and_hms(2026, 5, 30, 0, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 5, 31, 0, 0, 0).unwrap(),
    )
}

pub(crate) fn event(id: &str, start_h: u32, end_h: u32) -> Event {
    Event {
        original_left_in: None,
        keep_attendees: false,
        keep_fields: Vec::new(),
        clear_attendees: false,
        clear_recurrence: false,
        clear_zone: false,
        clear_end_zone: false,
        zone_changed: false,
        end_zone_changed: false,
        zones_read_only: false,
        organized_elsewhere: false,
        id: id.into(),
        calendar_id: CAL.into(),
        title: format!("Event {id}"),
        description: None,
        location: None,
        start: Utc.with_ymd_and_hms(2026, 5, 30, start_h, 0, 0).unwrap(),
        end: Utc.with_ymd_and_hms(2026, 5, 30, end_h, 0, 0).unwrap(),
        all_day: false,
        recurrence: None,
        tzid: None,
        end_tzid: None,
        color_label: None,
        color_hex: None,
        reminders: Vec::new(),
        sound: None,
        attendees: Vec::new(),
        send_invitations: false,
        truncate_tail_overrides: false,
        accepts_exception_loss: false,
        occurrence_shift_minutes: None,
        deletions_not_restored: Vec::new(),
        last_look_error: None,
        created_at: Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
        updated_at: Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
        etag: Some(format!("etag-{id}")),
        organizer: None,
        attendee_responses: Vec::new(),
        cancelled: false,
        scheduling_silenced: false,
        invites_by_file: false,
        ical_uid: None,
    }
}

pub(crate) fn task(id: &str) -> Task {
    Task {
        left_out: Vec::new(),
        pending: None,
        original_left_in: None,
        assignees: Vec::new(),
        id: id.into(),
        list_id: LIST.into(),
        title: format!("Task {id}"),
        description: None,
        status: TaskStatus::Open,
        priority: TaskPriority::Medium,
        effort: cal_core::TaskEffort::Medium,
        deadline_reminder_days: None,
        scheduled_date: None,
        scheduled_time: None,
        scheduled_end_time: None,
        deadline_date: None,
        deadline_time: None,
        recurrence: None,
        resurface_date: None,
        series_id: None,
        parent_id: None,
        section_id: None,
        color_label: None,
        reminders: Vec::new(),
        sound: None,
        created_at: Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
        updated_at: Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
        completed_at: None,
        etag: None,
    }
}

pub(crate) fn section(id: &str, order: u32) -> Section {
    Section {
        id: id.into(),
        list_id: LIST.into(),
        name: format!("Section {id}"),
        color_label: None,
        order,
    }
}

pub(crate) fn contact(id: &str) -> Contact {
    Contact {
        urls: Vec::new(),
        anniversary: None,
        job_title: None,
        department: None,
        name_prefix: None,
        name_suffix: None,
        id: id.into(),
        list_id: LIST.into(),
        display_name: format!("Person {id}"),
        given_name: None,
        family_name: None,
        organization: None,
        emails: Vec::new(),
        phone_numbers: Vec::new(),
        birthday: None,
        notes: None,
        members: None,
        has_photo: false,
        addresses: Vec::new(),
        created_at: Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
        updated_at: Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
        etag: None,
        pending: None,
    }
}

pub(crate) fn calendar(id: &str) -> Calendar {
    Calendar {
        color_label: None,
        supports_scheduling: false,
        supports_event_color: false,
        always_notifies_attendees: false,
        invitations_reply_only: false,
        stores_occurrence_exceptions: false,
        notifier_name: None,
        invites_by_file: false,
        id: id.into(),
        name: format!("Cal {id}"),
        color: None,
        read_only: false,
        default_sound: None,
        invitation_import: Default::default(),
        keeps_uid: false,
        time_zones: cal_core::CalendarZones::Every,
        end_zone: true,
        occurrence_zone: false,
        clears_zone: true,
    }
}

pub(crate) fn task_list(id: &str) -> TaskList {
    TaskList {
        color_label: None,
        id: id.into(),
        name: format!("List {id}"),
        color: None,
        default_sound: None,
        embedded_in_calendar: None,
        parent_id: None,
        read_only: false,
    }
}

pub(crate) fn contact_list(id: &str) -> ContactList {
    ContactList {
        color_label: None,
        id: id.into(),
        name: format!("Book {id}"),
        color: None,
        read_only: false,
    }
}

#[test]
fn events_roundtrip_and_window_coverage() {
    let store = setup();
    store
        .replace_calendar_events(
            ACC,
            CAL,
            range(8, 18),
            &[event("e1", 8, 9), event("e2", 12, 13)],
        )
        .unwrap();

    // Whole-window read returns both, ordered by start.
    let all = store.read_events(ACC, CAL, range(8, 18)).unwrap();
    assert_eq!(
        all.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["e1", "e2"]
    );
    // Payload round-trips fully (etag preserved).
    assert_eq!(all[0].etag.as_deref(), Some("etag-e1"));

    // Narrow half-open overlap [8,10): e1 (8-9) in, e2 (12-13) out.
    let narrow = store.read_events(ACC, CAL, range(8, 10)).unwrap();
    assert_eq!(
        narrow.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["e1"]
    );

    // The covered window is recorded so callers can tell
    // "cached, empty" from "not cached".
    assert_eq!(
        event_window(&store, ACC, CAL),
        Some((range(8, 18).start, range(8, 18).end))
    );
}

/// The reader's mark that a row's zones are not its own (H4) is kept with
/// the row, and a row without it reads unmarked, as one cached before it.
#[test]
fn a_row_marked_on_read_keeps_its_mark_in_the_cache() {
    let store = setup();
    let marked = Event {
        zones_read_only: true,
        ..event("e1", 8, 9)
    };
    store
        .replace_calendar_events(ACC, CAL, range(8, 18), &[marked, event("e2", 12, 13)])
        .unwrap();
    let read = store.read_events(ACC, CAL, range(8, 18)).unwrap();
    assert_eq!(
        read.iter()
            .map(|e| (e.id.as_str(), e.zones_read_only))
            .collect::<Vec<_>>(),
        [("e1", true), ("e2", false)]
    );
}

// ── Recurring masters with a past start (iCloud/CalDAV) ──────────────
//
// A weekly meeting that began long ago has its `start`/`end` in the past,
// but recurs into the current view. The cache must still return the
// master for a future range so the frontend can expand its occurrences —
// the row's `end_utc` column reflects the recurrence reach, not the first
// occurrence's end.

/// Build a recurring master whose first occurrence is `start_h..end_h` on
/// 2025-01-06 (well before the 2026 read ranges below).
fn recurring_master(id: &str, rrule: &str) -> Event {
    let mut ev = event(id, 0, 0);
    ev.start = Utc.with_ymd_and_hms(2025, 1, 6, 10, 0, 0).unwrap();
    ev.end = Utc.with_ymd_and_hms(2025, 1, 6, 11, 0, 0).unwrap();
    ev.recurrence = Some(EventRecurrence {
        rrule: rrule.into(),
        exceptions: Vec::new(),
    });
    ev
}

/// June 2026 — a month a year and a half after the master's first run.
fn june_2026() -> DateRange {
    DateRange::new(
        Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).unwrap(),
    )
}

#[test]
fn open_ended_recurring_master_survives_a_future_range_read() {
    let store = setup();
    store
        .replace_calendar_events(
            ACC,
            CAL,
            june_2026(),
            &[recurring_master("weekly", "FREQ=WEEKLY")],
        )
        .unwrap();
    // The regression: an interval-overlap query on the first occurrence
    // (Jan 2025) would drop this master; the recurrence-aware end_utc
    // keeps it so the frontend can expand June's occurrences.
    let rows = store.read_events(ACC, CAL, june_2026()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "weekly");
    // The payload round-trips the TRUE (past) start — only row selection
    // changed, not the event the frontend expands.
    assert_eq!(
        rows[0].start,
        Utc.with_ymd_and_hms(2025, 1, 6, 10, 0, 0).unwrap()
    );
}

#[test]
fn recurring_master_with_until_in_the_past_is_excluded() {
    let store = setup();
    store
        .replace_calendar_events(
            ACC,
            CAL,
            june_2026(),
            &[recurring_master(
                "expired",
                "FREQ=WEEKLY;UNTIL=20250201T100000Z",
            )],
        )
        .unwrap();
    // A series that ended Feb 2025 has no occurrences in June 2026.
    assert!(store.read_events(ACC, CAL, june_2026()).unwrap().is_empty());
}

#[test]
fn a_series_through_a_day_on_its_clock_reaches_its_last_evening() {
    // Daily 20:00 New York, "through 5 November" (DESIGN-series-time-zone.md,
    // 101b): its last occurrence starts 6 November 01:00 UTC, past the end of
    // the UTC day its UNTIL spells, where the row's reach used to stop.
    let store = setup();
    let mut ny = recurring_master("ny", "FREQ=DAILY;UNTIL=20261105T235959Z");
    ny.start = Utc.with_ymd_and_hms(2026, 11, 2, 1, 0, 0).unwrap();
    ny.end = Utc.with_ymd_and_hms(2026, 11, 2, 2, 0, 0).unwrap();
    ny.tzid = Some("America/New_York".into());
    ny.end_tzid = ny.tzid.clone();
    let after_the_utc_day = DateRange::new(
        Utc.with_ymd_and_hms(2026, 11, 6, 0, 30, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 11, 7, 0, 0, 0).unwrap(),
    );
    store
        .replace_calendar_events(ACC, CAL, after_the_utc_day, &[ny])
        .unwrap();
    assert_eq!(
        store
            .read_events(ACC, CAL, after_the_utc_day)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn non_recurring_past_event_is_not_widened() {
    let store = setup();
    let mut once = event("once", 0, 0);
    once.start = Utc.with_ymd_and_hms(2025, 1, 6, 10, 0, 0).unwrap();
    once.end = Utc.with_ymd_and_hms(2025, 1, 6, 11, 0, 0).unwrap();
    store
        .replace_calendar_events(ACC, CAL, june_2026(), &[once])
        .unwrap();
    // The fix must not leak one-off events into unrelated ranges.
    assert!(store.read_events(ACC, CAL, june_2026()).unwrap().is_empty());
}

#[test]
fn recurrence_until_parses_ical_forms() {
    assert_eq!(
        super::recurrence_until("FREQ=WEEKLY;UNTIL=20270101T100000Z"),
        Some(Utc.with_ymd_and_hms(2027, 1, 1, 10, 0, 0).unwrap()),
    );
    // Date-only UNTIL covers the whole day.
    assert_eq!(
        super::recurrence_until("FREQ=DAILY;UNTIL=20270101"),
        Some(Utc.with_ymd_and_hms(2027, 1, 1, 23, 59, 59).unwrap()),
    );
    // COUNT-based / open-ended → no UNTIL.
    assert!(super::recurrence_until("FREQ=WEEKLY;COUNT=10").is_none());
    assert!(super::recurrence_until("FREQ=WEEKLY").is_none());
}

#[test]
fn events_delta_upserts_changes_and_removes_deletions() {
    let store = setup();
    store
        .replace_calendar_events(
            ACC,
            CAL,
            range(8, 18),
            &[event("e1", 8, 9), event("e2", 12, 13)],
        )
        .unwrap();

    store
        .apply_events_delta(
            ACC,
            CAL,
            &Delta {
                // e2 moves to the afternoon; e3 is new.
                changes: vec![event("e2", 14, 15), event("e3", 16, 17)],
                deletions: vec!["e1".into()],
                new_token: Some("tok-2".into()),
            },
        )
        .unwrap();

    let all = store.read_events(ACC, CAL, wide()).unwrap();
    assert_eq!(
        all.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["e2", "e3"]
    );
    // e2 was updated in place (moved to 14:00), not duplicated.
    assert_eq!(
        all[0].start,
        Utc.with_ymd_and_hms(2026, 5, 30, 14, 0, 0).unwrap()
    );

    let state = store
        .get_sync_state(ACC, SyncScope::Events, CAL)
        .unwrap()
        .unwrap();
    assert_eq!(state.sync_token.as_deref(), Some("tok-2"));
    // Delta keeps the window the full refresh established.
    assert_eq!(state.window_start, Some(range(8, 18).start));
}

/// A save that handed a series back under a new id (Exchange's ChangeKey) is
/// written through under it: the saved row replaces the series' own, and the
/// occurrences kept apart move under the new id unchanged, so the next read
/// serves the event under the id it has now and the healing cannot take a
/// group member back to the old one (Toni's manual round, 2026-11-28).
#[test]
fn a_series_saved_under_a_new_id_is_written_through_under_it() {
    let store = setup();
    let marker = cal_core::OVERRIDE_ID_MARKER;
    let slot = "2026-05-30T10:00:00+00:00";
    let kept_apart = format!("M:A|ck1{marker}{slot}");
    store
        .replace_calendar_events(
            ACC,
            CAL,
            wide(),
            &[
                event("M:A|ck1", 8, 9),
                event(&kept_apart, 10, 11),
                event("S:B|ck1", 12, 13),
            ],
        )
        .unwrap();
    let ids = |store: &CacheStore| {
        let mut ids: Vec<String> = store
            .read_events(ACC, CAL, wide())
            .unwrap()
            .into_iter()
            .map(|e| e.id)
            .collect();
        ids.sort();
        ids
    };

    let mut saved = event("M:A|ck2", 8, 9);
    saved.title = "Renamed".into();
    saved.recurrence = Some(EventRecurrence {
        rrule: "FREQ=DAILY".into(),
        exceptions: Vec::new(),
    });
    saved.send_invitations = true;
    saved.truncate_tail_overrides = true;
    store
        .write_through_renamed_series(ACC, CAL, "M:A|ck1", None, &saved)
        .unwrap();
    let moved = format!("M:A|ck2{marker}{slot}");
    assert_eq!(ids(&store), ["M:A|ck2", moved.as_str(), "S:B|ck1"]);
    let series = store.read_event(ACC, CAL, "M:A|ck2").unwrap().unwrap();
    assert_eq!(series.title, "Renamed");
    // Stored as a read carries it: a later write built from the row must not
    // mail the attendees or cut the series because this save did.
    assert!(!series.send_invitations && !series.truncate_tail_overrides);
    let occurrence = store.read_event(ACC, CAL, &moved).unwrap().unwrap();
    assert_eq!(
        occurrence.title,
        format!("Event {kept_apart}"),
        "moved unchanged"
    );

    // A save that kept its id, and one occurrence saved, move nothing.
    store
        .write_through_renamed_series(ACC, CAL, "S:B|ck1", None, &event("S:B|ck1", 14, 15))
        .unwrap();
    store
        .write_through_renamed_series(
            ACC,
            CAL,
            &moved,
            None,
            &event(&format!("M:A|ck3{marker}{slot}"), 10, 11),
        )
        .unwrap();
    assert_eq!(ids(&store), ["M:A|ck2", moved.as_str(), "S:B|ck1"]);
}

/// An editor opened before a refresh re-minted the series sends the old id;
/// the cache holds the newer one, which the write-through replaces too, so
/// the series does not stand twice.
#[test]
fn a_series_held_under_a_newer_id_is_replaced_once() {
    let store = setup();
    let marker = cal_core::OVERRIDE_ID_MARKER;
    let slot = "2026-05-30T10:00:00+00:00";
    let mut newer = event("M:A|ck1b", 8, 9);
    newer.recurrence = Some(EventRecurrence {
        rrule: "FREQ=DAILY".into(),
        exceptions: Vec::new(),
    });
    store
        .replace_calendar_events(
            ACC,
            CAL,
            wide(),
            &[
                newer.clone(),
                event(&format!("M:A|ck1b{marker}{slot}"), 10, 11),
            ],
        )
        .unwrap();
    let mut saved = newer.clone();
    saved.id = "M:A|ck2".into();
    store
        .write_through_renamed_series(ACC, CAL, "M:A|ck1", Some("M:A|ck1b"), &saved)
        .unwrap();
    let mut ids: Vec<String> = store
        .read_events(ACC, CAL, wide())
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    ids.sort();
    assert_eq!(
        ids,
        ["M:A|ck2".to_string(), format!("M:A|ck2{marker}{slot}")]
    );
}

/// A save that took the repeat away leaves no occurrence of the old series
/// standing as an orphan next to the single.
#[test]
fn a_series_saved_as_a_single_drops_its_occurrences() {
    let store = setup();
    let marker = cal_core::OVERRIDE_ID_MARKER;
    let slot = "2026-05-30T10:00:00+00:00";
    store
        .replace_calendar_events(
            ACC,
            CAL,
            wide(),
            &[
                event("M:A|ck1", 8, 9),
                event(&format!("M:A|ck1{marker}{slot}"), 10, 11),
            ],
        )
        .unwrap();
    store
        .write_through_renamed_series(ACC, CAL, "M:A|ck1", None, &event("S:A|ck2", 8, 9))
        .unwrap();
    let ids: Vec<String> = store
        .read_events(ACC, CAL, wide())
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, ["S:A|ck2"]);
}

/// A by-id lookup still holding the id from before a save re-minted it finds
/// the row under the new one, as it stands in the rows the caller read; an
/// exact id wins, and an id of no item finds nothing.
#[test]
fn a_lookup_by_an_older_id_finds_the_row_under_its_new_one() {
    let store = setup();
    store
        .replace_calendar_events(
            ACC,
            CAL,
            wide(),
            &[event("M:A|ck2", 8, 9), event("S:B|ck1", 12, 13)],
        )
        .unwrap();
    let rows = store.read_events(ACC, CAL, wide()).unwrap();
    let mut coloured = rows.clone();
    coloured[0].title = "as the caller read it".into();
    let found = store
        .pick_event(ACC, CAL, "M:A|ck1", coloured.clone())
        .unwrap();
    assert_eq!(found.id, "M:A|ck2");
    assert_eq!(found.title, "as the caller read it");
    assert_eq!(
        store
            .pick_event(ACC, CAL, "S:B|ck1", rows.clone())
            .unwrap()
            .id,
        "S:B|ck1"
    );
    assert!(store.pick_event(ACC, CAL, "S:C|ck1", rows).is_none());
}

/// The item an id names: an Exchange id without its ChangeKey, kind and slot
/// kept; every other id unchanged, `|` or not.
#[test]
fn the_item_of_an_id_drops_only_an_exchange_version() {
    use super::item_key;
    let marker = cal_core::OVERRIDE_ID_MARKER;
    assert_eq!(item_key("M:AAMk1|ck1"), "M:AAMk1");
    assert_eq!(item_key("M:AAMk1|ck2"), item_key("M:AAMk1|ck1"));
    assert_ne!(item_key("S:AAMk1|ck2"), item_key("M:AAMk1|ck1"));
    assert_eq!(
        item_key(&format!("M:AAMk1|ck2{marker}2026-06-10T09:00:00+00:00")),
        format!("M:AAMk1{marker}2026-06-10T09:00:00+00:00")
    );
    // CalDAV and iCal ids fold no version, `|` or not.
    assert_eq!(
        item_key("https://dav/e.ics|uid-1"),
        "https://dav/e.ics|uid-1"
    );
    assert_eq!(item_key("fixture|1001"), "fixture|1001");
    assert_eq!(item_key("x:feed|7"), "x:feed|7");
    assert_eq!(item_key("abc123"), "abc123");
}

#[test]
fn tasks_roundtrip_and_delta() {
    let store = setup();
    store
        .replace_list_tasks(ACC, LIST, &[task("t1"), task("t2")])
        .unwrap();
    assert_eq!(store.read_tasks(ACC, LIST).unwrap().len(), 2);

    let delta = Delta {
        changes: vec![task("t3")],
        deletions: vec!["t1".into()],
        new_token: Some("tt".into()),
    };
    // One from before a change of this app's is dropped whole.
    store.invalidate(ACC, SyncScope::Tasks, LIST).unwrap();
    let now = store.refresh_generation(ACC, SyncScope::Tasks, LIST);
    let kept = store.apply_tasks_delta_if_current(ACC, LIST, &delta, now - 1);
    assert_eq!(kept.unwrap(), None);
    assert_eq!(store.read_tasks(ACC, LIST).unwrap().len(), 2);
    let kept = store.apply_tasks_delta_if_current(ACC, LIST, &delta, now);
    assert_eq!(kept.unwrap(), Some(true));
    let ids: Vec<String> = store
        .read_tasks(ACC, LIST)
        .unwrap()
        .into_iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(ids, ["t2", "t3"]);
    assert_eq!(
        store
            .get_sync_state(ACC, SyncScope::Tasks, LIST)
            .unwrap()
            .unwrap()
            .sync_token
            .as_deref(),
        Some("tt")
    );
}

/// A provider answered the save of a task with this row.
fn answered(store: &CacheStore, row: &Task) {
    store
        .changing_tasks(ACC, LIST, |tx| put_task(tx, ACC, LIST, row))
        .unwrap();
}

#[test]
fn a_saved_task_updates_retained_rows_and_marks_stale() {
    let store = setup();
    store
        .replace_list_tasks(ACC, LIST, &[task("t1"), task("t2")])
        .unwrap();

    // A check-off write-through: the returned row lands in the snapshot
    // immediately, so the SWR retained fallback serves the truth instead of
    // the pre-write state — and the list is marked stale for reconciling.
    let mut done = task("t1");
    done.status = TaskStatus::Completed;
    answered(&store, &done);
    let rows = store.read_tasks(ACC, LIST).unwrap();
    let t1 = rows.iter().find(|t| t.id == "t1").unwrap();
    assert_eq!(t1.status, TaskStatus::Completed);
    let state = store
        .get_sync_state(ACC, SyncScope::Tasks, LIST)
        .unwrap()
        .unwrap();
    assert!(state.last_refreshed_at.is_none(), "must be marked stale");

    // Removal write-through drops the row so it can't resurrect.
    store
        .changing_tasks(ACC, LIST, |tx| drop_task(tx, ACC, LIST, "t2"))
        .unwrap();
    let ids: Vec<String> = store
        .read_tasks(ACC, LIST)
        .unwrap()
        .into_iter()
        .map(|t| t.id)
        .collect();
    assert!(!ids.contains(&"t2".to_string()));
}

#[test]
fn a_saved_task_replaces_the_row_with_its_former_id() {
    // EWS rotates the ChangeKey suffix of a task's id on every edit, so an
    // update returns `item|ckB` for the row the snapshot holds as `item|ckA`.
    // A plain upsert (keyed on the full id) would leave BOTH — the task would
    // show twice, one copy still open. The write-through purges the native
    // group (everything before `|`) first, so the stale row is replaced, not
    // duplicated.
    let store = setup();
    let mut before = task("item|ckA");
    before.status = TaskStatus::Open;
    store.replace_list_tasks(ACC, LIST, &[before]).unwrap();

    let mut after = task("item|ckB");
    after.status = TaskStatus::Completed;
    answered(&store, &after);

    let rows = store.read_tasks(ACC, LIST).unwrap();
    assert_eq!(rows.len(), 1, "the rotated id must not duplicate the row");
    assert_eq!(rows[0].id, "item|ckB");
    assert_eq!(rows[0].status, TaskStatus::Completed);
}

#[test]
fn a_saved_task_is_not_planted_in_a_never_warmed_list() {
    // No snapshot, no rows: the cold fallback live-reads, and planting a
    // lone row here would masquerade as the whole list. The write-through
    // must leave the cache row-less.
    let store = setup();
    answered(&store, &task("t1"));
    assert!(store.read_tasks(ACC, LIST).unwrap().is_empty());
}

#[test]
fn sections_roundtrip_and_replace_stamps_freshness() {
    let store = setup();
    // Cold: no snapshot yet.
    assert!(store
        .get_sync_state(ACC, SyncScope::Sections, LIST)
        .unwrap()
        .is_none());
    assert!(store.read_sections(ACC, LIST).unwrap().is_empty());

    // A full replace mirrors the provider set + stamps freshness.
    store
        .replace_sections(ACC, LIST, &[section("s1", 0), section("s2", 1)])
        .unwrap();
    let ids: Vec<String> = store
        .read_sections(ACC, LIST)
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids, ["s1", "s2"]);
    assert!(super::has_snapshot(
        &store
            .get_sync_state(ACC, SyncScope::Sections, LIST)
            .unwrap()
    ));

    // A second replace mirrors the new set, not the union (replace, not append).
    store
        .replace_sections(ACC, LIST, &[section("only", 0)])
        .unwrap();
    let after: Vec<String> = store
        .read_sections(ACC, LIST)
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(after, ["only"]);

    // Sections are scoped per (account, list) — a different list is unaffected.
    assert!(store.read_sections(ACC, "other-list").unwrap().is_empty());
}

#[test]
fn prune_account_wipes_cached_sections() {
    let store = setup();
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    assert_eq!(store.read_sections(ACC, LIST).unwrap().len(), 1);
    store.prune_account(ACC).unwrap();
    assert!(store.read_sections(ACC, LIST).unwrap().is_empty());
    assert!(store
        .get_sync_state(ACC, SyncScope::Sections, LIST)
        .unwrap()
        .is_none());
}

#[test]
fn contacts_roundtrip_and_delta() {
    let store = setup();
    store
        .replace_list_contacts(ACC, LIST, &[contact("c1"), contact("c2")])
        .unwrap();
    assert_eq!(store.read_contacts(ACC, LIST).unwrap().len(), 2);

    store
        .apply_contacts_delta_if_current(
            ACC,
            LIST,
            &Delta {
                changes: vec![contact("c3")],
                deletions: vec!["c2".into()],
                new_token: None,
            },
            store.refresh_generation(ACC, SyncScope::Contacts, LIST),
        )
        .unwrap();
    let ids: Vec<String> = store
        .read_contacts(ACC, LIST)
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, ["c1", "c3"]);
}

#[test]
fn listings_replace_is_not_append() {
    let store = setup();
    store
        .replace_calendars(ACC, &[calendar("a"), calendar("b")])
        .unwrap();
    store.replace_task_lists(ACC, &[task_list("x")]).unwrap();
    store
        .replace_contact_lists(ACC, &[contact_list("z")])
        .unwrap();

    assert_eq!(store.read_calendars(ACC).unwrap().len(), 2);
    assert_eq!(store.read_task_lists(ACC).unwrap()[0].id, "x");
    assert_eq!(store.read_contact_lists(ACC).unwrap()[0].id, "z");

    // A second replace mirrors the new set, not the union.
    store.replace_calendars(ACC, &[calendar("only")]).unwrap();
    let cals = store.read_calendars(ACC).unwrap();
    assert_eq!(
        cals.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["only"]
    );

    // Listing scope freshness was stamped.
    assert!(store
        .get_sync_state(ACC, SyncScope::Calendars, "")
        .unwrap()
        .unwrap()
        .last_refreshed_at
        .is_some());
}

#[test]
fn mark_error_keeps_token_and_window() {
    let store = setup();
    store
        .replace_calendar_events(ACC, CAL, range(8, 18), &[])
        .unwrap();
    store
        .set_token(ACC, SyncScope::Events, CAL, Some("abc"))
        .unwrap();

    // mark_error stamps the error without clobbering token/window.
    store
        .mark_error(ACC, SyncScope::Events, CAL, "timeout", false)
        .unwrap();
    let after = store
        .get_sync_state(ACC, SyncScope::Events, CAL)
        .unwrap()
        .unwrap();
    assert_eq!(after.last_error.as_deref(), Some("timeout"));
    assert_eq!(after.sync_token.as_deref(), Some("abc"));
    assert_eq!(after.window_start, Some(range(8, 18).start));
    assert_eq!(after.window_end, Some(range(8, 18).end));
}

#[test]
fn prune_account_wipes_every_scope() {
    let store = setup();
    store
        .replace_calendar_events(ACC, CAL, range(8, 18), &[event("e1", 8, 9)])
        .unwrap();
    store.replace_list_tasks(ACC, LIST, &[task("t1")]).unwrap();
    store
        .replace_list_contacts(ACC, LIST, &[contact("c1")])
        .unwrap();
    store.replace_calendars(ACC, &[calendar("a")]).unwrap();

    store.prune_account(ACC).unwrap();

    assert!(store.read_events(ACC, CAL, wide()).unwrap().is_empty());
    assert!(store.read_tasks(ACC, LIST).unwrap().is_empty());
    assert!(store.read_contacts(ACC, LIST).unwrap().is_empty());
    assert!(store.read_calendars(ACC).unwrap().is_empty());
    assert!(store
        .get_sync_state(ACC, SyncScope::Events, CAL)
        .unwrap()
        .is_none());
}

#[test]
fn deleting_account_cascades_cache_rows() {
    let store = setup();
    store
        .replace_calendar_events(ACC, CAL, range(8, 18), &[event("e1", 8, 9)])
        .unwrap();
    // Removing the owning account must take its cache with it (FK
    // ON DELETE CASCADE) — no orphaned snapshot rows.
    store
        .db
        .with_conn(|c| c.execute("DELETE FROM accounts WHERE id = ?1", params![ACC]))
        .unwrap();
    assert!(store.read_events(ACC, CAL, wide()).unwrap().is_empty());
}

#[test]
fn invalidate_forces_next_read_cold() {
    let store = setup();
    store
        .replace_calendar_events(ACC, CAL, range(8, 18), &[event("e1", 8, 9)])
        .unwrap();
    // Covered + fresh before invalidation.
    assert!(event_window(&store, ACC, CAL).is_some());

    store.invalidate(ACC, SyncScope::Events, CAL).unwrap();
    // Window cleared → the command's coverage check fails → cold fetch.
    assert!(event_window(&store, ACC, CAL).is_none());
    // The cached rows survive as an offline fallback.
    assert_eq!(store.read_events(ACC, CAL, wide()).unwrap().len(), 1);

    // For a listing scope, invalidation drops the freshness stamp.
    store.replace_task_lists(ACC, &[task_list("p1")]).unwrap();
    store.invalidate(ACC, SyncScope::TaskLists, "").unwrap();
    assert!(store
        .get_sync_state(ACC, SyncScope::TaskLists, "")
        .unwrap()
        .unwrap()
        .last_refreshed_at
        .is_none());
}

use std::sync::Arc;

use async_trait::async_trait;
use cal_core::{NewTask, TasksFeature};

/// A fake tasks adapter whose `get_tasks` invalidates the list MID-FETCH —
/// simulating a local mutation (e.g. completing a task in the day-start review)
/// landing while a slow warm refresh is already in flight. Proves the generation
/// guard in `refresh_tasks` drops the now-stale write.
struct MidFetchInvalidator {
    cache: Arc<CacheStore>,
    tasks: Vec<Task>,
}

#[async_trait]
impl TasksFeature for MidFetchInvalidator {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(vec![])
    }
    async fn get_tasks(&self, _list_id: &str) -> cal_core::Result<Vec<Task>> {
        // The mutation lands DURING the fetch (before this returns its snapshot).
        self.cache.invalidate(ACC, SyncScope::Tasks, LIST).unwrap();
        Ok(self.tasks.clone())
    }
    async fn create_task(&self, _list_id: &str, _task: NewTask) -> cal_core::Result<Task> {
        unreachable!("not exercised by the refresh path")
    }
    async fn update_task(&self, _task: Task) -> cal_core::Result<Task> {
        unreachable!("not exercised by the refresh path")
    }
    async fn delete_task(&self, _task_id: &str) -> cal_core::Result<()> {
        unreachable!("not exercised by the refresh path")
    }
}

#[test]
fn invalidate_bumps_the_refresh_generation_per_container() {
    let store = setup();
    assert_eq!(store.refresh_generation(ACC, SyncScope::Tasks, LIST), 0);
    store.invalidate(ACC, SyncScope::Tasks, LIST).unwrap();
    store.invalidate(ACC, SyncScope::Tasks, LIST).unwrap();
    assert_eq!(store.refresh_generation(ACC, SyncScope::Tasks, LIST), 2);
    // Independent per container + per scope.
    assert_eq!(
        store.refresh_generation(ACC, SyncScope::Tasks, "other-list"),
        0
    );
    assert_eq!(store.refresh_generation(ACC, SyncScope::Events, LIST), 0);
}

#[tokio::test]
async fn refresh_drops_a_write_whose_fetch_predates_an_invalidate() {
    let store = Arc::new(setup());
    // Warm the list with task t1.
    store.replace_list_tasks(ACC, LIST, &[task("t1")]).unwrap();

    // The fake invalidates the list mid-fetch (a local mutation), then returns a
    // DIFFERENT snapshot (t2). The generation guard must drop that stale write,
    // leaving the warmed t1 in place (the invalidation forces a cold re-read).
    let adapter = MidFetchInvalidator {
        cache: store.clone(),
        tasks: vec![task("t2")],
    };
    super::refresh_tasks(&store, &adapter, ACC, LIST)
        .await
        .unwrap();

    let cached = store.read_tasks(ACC, LIST).unwrap();
    let ids: Vec<&str> = cached.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        ids,
        ["t1"],
        "a refresh whose fetch predates an invalidate must not overwrite the cache",
    );
}

/// A fake tasks adapter whose delta is always the whole list, with a token.
struct WholeList;

#[async_trait]
impl TasksFeature for WholeList {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(vec![])
    }
    async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
        unreachable!("it has a delta")
    }
    async fn get_tasks_delta(
        &self,
        _: &str,
        _: Option<&str>,
    ) -> cal_core::Result<cal_core::ChangeSet<Task>> {
        Ok(cal_core::ChangeSet {
            changes: vec![task("t2")],
            deletions: Vec::new(),
            new_token: Some("new".into()),
            full_resync: true,
            complete: false,
            unfetched: Vec::new(),
        })
    }
    async fn create_task(&self, _: &str, _: NewTask) -> cal_core::Result<Task> {
        unreachable!("not exercised by the refresh path")
    }
    async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
        unreachable!("not exercised by the refresh path")
    }
    async fn delete_task(&self, _: &str) -> cal_core::Result<()> {
        unreachable!("not exercised by the refresh path")
    }
}

/// A fake tasks adapter with neither a delta nor sections, and that says so.
struct Plain;

#[async_trait]
impl TasksFeature for Plain {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(vec![])
    }
    async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
        Ok(vec![task("t1")])
    }
    fn offers_changes(&self) -> bool {
        false
    }
    async fn get_tasks_delta(
        &self,
        _: &str,
        _: Option<&str>,
    ) -> cal_core::Result<cal_core::ChangeSet<Task>> {
        unreachable!("it offers none")
    }
    fn offers_sections(&self) -> bool {
        false
    }
    async fn list_sections(&self, _: &str) -> cal_core::Result<Vec<cal_core::Section>> {
        unreachable!("it offers none")
    }
    async fn create_task(&self, _: &str, _: NewTask) -> cal_core::Result<Task> {
        unreachable!("not exercised by the refresh path")
    }
    async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
        unreachable!("not exercised by the refresh path")
    }
    async fn delete_task(&self, _: &str) -> cal_core::Result<()> {
        unreachable!("not exercised by the refresh path")
    }
}

/// What an adapter does not offer is not asked: each call takes a turn of the
/// account (stage 4-4). Its lists have no sections, and are known to have none.
#[tokio::test]
async fn what_an_adapter_does_not_offer_is_not_asked() {
    let store = setup();
    assert!(super::refresh_tasks(&store, &Plain, ACC, LIST)
        .await
        .unwrap());
    assert_eq!(store.read_tasks(ACC, LIST).unwrap().len(), 1);
    super::refresh_sections(&store, &Plain, ACC, LIST)
        .await
        .unwrap();
    assert!(store.ever_loaded(ACC, SyncScope::Sections, LIST).unwrap());
    let asked = super::sections_unless_held(&store, &Plain, ACC, LIST, true).await;
    assert_eq!(asked.unwrap(), []);
}

/// Rows that could not be stored leave the token where it was: ahead of them it
/// would let the next delta skip what is missing.
#[tokio::test]
async fn a_token_is_kept_only_with_its_rows() {
    for stored in [false, true] {
        let store = setup();
        store.replace_list_tasks(ACC, LIST, &[task("t1")]).unwrap();
        store
            .set_token(ACC, SyncScope::Tasks, LIST, Some("old"))
            .unwrap();
        if !stored {
            let full = "CREATE TRIGGER full BEFORE INSERT ON cache_tasks
                        BEGIN SELECT RAISE(ABORT, 'full'); END";
            store.db.with_conn(|c| c.execute(full, [])).unwrap();
        }
        let kept = super::reread_tasks(&store, &WholeList, ACC, LIST).await;
        assert_eq!(kept.unwrap().is_ok(), stored);
        let state = store.get_sync_state(ACC, SyncScope::Tasks, LIST).unwrap();
        let token = if stored { "new" } else { "old" };
        assert_eq!(state.unwrap().sync_token.as_deref(), Some(token));
    }
}

/// A fake tasks adapter that returns a fixed SECTION set from `list_sections`
/// and counts the calls — so a warm read (served from the cache) can be proven
/// NOT to hit the adapter, and a cold one to hit it exactly once and warm.
struct SectionAdapter {
    sections: Vec<Section>,
    calls: Arc<std::sync::atomic::AtomicUsize>,
}

#[async_trait]
impl TasksFeature for SectionAdapter {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(vec![])
    }
    async fn get_tasks(&self, _list_id: &str) -> cal_core::Result<Vec<Task>> {
        Ok(vec![])
    }
    async fn list_sections(&self, _list_id: &str) -> cal_core::Result<Vec<Section>> {
        self.calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(self.sections.clone())
    }
    async fn create_task(&self, _list_id: &str, _task: NewTask) -> cal_core::Result<Task> {
        unreachable!("not exercised by the sections refresh path")
    }
    async fn update_task(&self, _task: Task) -> cal_core::Result<Task> {
        unreachable!("not exercised by the sections refresh path")
    }
    async fn delete_task(&self, _task_id: &str) -> cal_core::Result<()> {
        unreachable!("not exercised by the sections refresh path")
    }
}

#[tokio::test]
async fn refresh_sections_warms_the_cache_from_the_adapter() {
    let store = Arc::new(setup());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let adapter = SectionAdapter {
        sections: vec![section("s1", 0), section("s2", 1)],
        calls: calls.clone(),
    };
    // Cold: no snapshot → a section read would go live. The refresh hits the
    // adapter once and warms the cache with its sections.
    super::refresh_sections(&store, &adapter, ACC, LIST)
        .await
        .unwrap();
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
    let ids: Vec<String> = store
        .read_sections(ACC, LIST)
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids, ["s1", "s2"]);
    // Warm: the sections now serve from the cache — `has_snapshot` is true, so
    // the SWR read path uses `read_sections` instead of the live adapter call.
    assert!(super::has_snapshot(
        &store
            .get_sync_state(ACC, SyncScope::Sections, LIST)
            .unwrap()
    ));
}

#[tokio::test]
async fn refresh_sections_drops_a_write_whose_fetch_predates_an_invalidate() {
    let store = Arc::new(setup());
    // Warm the list's sections with s1.
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();

    // Invalidate mid-fetch (a section edit landing during a slow warm), then the
    // adapter returns a DIFFERENT set (s2). The generation guard must drop that
    // stale write, leaving the warmed s1 in place.
    struct MidFetchSectionInvalidator {
        cache: Arc<CacheStore>,
        sections: Vec<Section>,
    }
    #[async_trait]
    impl TasksFeature for MidFetchSectionInvalidator {
        async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
            Ok(vec![])
        }
        async fn get_tasks(&self, _l: &str) -> cal_core::Result<Vec<Task>> {
            Ok(vec![])
        }
        async fn list_sections(&self, _l: &str) -> cal_core::Result<Vec<Section>> {
            self.cache
                .invalidate(ACC, SyncScope::Sections, LIST)
                .unwrap();
            Ok(self.sections.clone())
        }
        async fn create_task(&self, _l: &str, _t: NewTask) -> cal_core::Result<Task> {
            unreachable!()
        }
        async fn update_task(&self, _t: Task) -> cal_core::Result<Task> {
            unreachable!()
        }
        async fn delete_task(&self, _id: &str) -> cal_core::Result<()> {
            unreachable!()
        }
    }

    let adapter = MidFetchSectionInvalidator {
        cache: store.clone(),
        sections: vec![section("s2", 0)],
    };
    super::refresh_sections(&store, &adapter, ACC, LIST)
        .await
        .unwrap();

    let ids: Vec<String> = store
        .read_sections(ACC, LIST)
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(
        ids,
        ["s1"],
        "a sections refresh whose fetch predates an invalidate must not overwrite the cache",
    );
}

#[test]
fn native_id_strips_kind_prefix_and_change_key() {
    use super::native_id;
    // EWS: `{kind}:{item_id}|{change_key}` → item_id.
    assert_eq!(native_id("S:AAA|CK"), "AAA");
    assert_eq!(native_id("M:item-1|ck-v2"), "item-1");
    assert_eq!(native_id("S:noCK"), "noCK");
    // CalDAV: `{href}|{uid}` → href (no `X:` prefix to strip).
    assert_eq!(native_id("https://h/p/e.ics|uid@h"), "https://h/p/e.ics");
    // Already-native (Google / Graph / Vikunja / local) → unchanged.
    assert_eq!(native_id("plain-id-123"), "plain-id-123");
}

#[test]
fn delta_deletes_by_native_id() {
    let store = setup();
    // An EWS-style event: composite cal-core id, native id "item-1".
    let ev = event("S:item-1|ck-v1", 8, 9);
    store
        .replace_calendar_events(ACC, CAL, range(8, 18), &[ev])
        .unwrap();
    assert_eq!(store.read_events(ACC, CAL, wide()).unwrap().len(), 1);

    // The delta deletion carries ONLY the native id (no change key).
    store
        .apply_events_delta(
            ACC,
            CAL,
            &Delta {
                changes: Vec::new(),
                deletions: vec!["item-1".into()],
                new_token: Some("c2".into()),
            },
        )
        .unwrap();
    assert!(store.read_events(ACC, CAL, wide()).unwrap().is_empty());
}

#[test]
fn delta_update_replaces_stale_change_key_row() {
    let store = setup();
    // An EWS-style single: native id "item-1", composite id carries ck-v1.
    store
        .replace_calendar_events(ACC, CAL, wide(), &[event("S:item-1|ck-v1", 8, 9)])
        .unwrap();
    assert_eq!(store.read_events(ACC, CAL, wide()).unwrap().len(), 1);

    // The item is edited: same native ItemId, rotated ChangeKey ⇒ a NEW
    // composite cal-core id arrives as a delta change (with no matching
    // deletion, the way SyncFolderItems reports an Update).
    store
        .apply_events_delta(
            ACC,
            CAL,
            &Delta {
                changes: vec![event("S:item-1|ck-v2", 8, 10)],
                deletions: Vec::new(),
                new_token: Some("c2".into()),
            },
        )
        .unwrap();

    // Exactly one row survives — the pre-update ck-v1 copy was purged via
    // its native id, not left behind as a duplicate.
    let rows = store.read_events(ACC, CAL, wide()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "S:item-1|ck-v2");
    assert_eq!(
        rows[0].end,
        Utc.with_ymd_and_hms(2026, 5, 30, 10, 0, 0).unwrap()
    );
}

#[test]
fn delta_update_replaces_master_and_its_overrides() {
    let store = setup();
    // A recurring master plus a synthetic occurrence override. Both share
    // native id "master-1" — the override's cal-core id is derived from
    // the master's ItemId, so it strips down to the same native id.
    store
        .replace_calendar_events(
            ACC,
            CAL,
            wide(),
            &[
                event("M:master-1|ck-v1", 8, 9),
                event(
                    "M:master-1|ck-v1#override:2026-05-30T08:00:00+00:00",
                    10,
                    11,
                ),
            ],
        )
        .unwrap();
    assert_eq!(store.read_events(ACC, CAL, wide()).unwrap().len(), 2);

    // The master is edited: ChangeKey rotates and its single override moves
    // to a new slot. The delta carries the fresh master + its one current
    // override (both ck-v2). The whole native group must be replaced — no
    // ck-v1 leftovers from either row.
    store
        .apply_events_delta(
            ACC,
            CAL,
            &Delta {
                changes: vec![
                    event("M:master-1|ck-v2", 8, 9),
                    event(
                        "M:master-1|ck-v2#override:2026-05-30T08:00:00+00:00",
                        12,
                        13,
                    ),
                ],
                deletions: Vec::new(),
                new_token: Some("c2".into()),
            },
        )
        .unwrap();

    let rows = store.read_events(ACC, CAL, wide()).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|e| e.id.contains("ck-v2")));
}

#[test]
fn change_set_wire_defaults_and_roundtrip() {
    use cal_core::ChangeSet;

    // Minimal payload: only `changes`; the rest default (deletions
    // empty, no token, not a full resync).
    let cs: ChangeSet<String> = serde_json::from_str(r#"{"changes":["a","b"]}"#).unwrap();
    assert_eq!(cs.changes, ["a", "b"]);
    assert!(cs.deletions.is_empty());
    assert!(cs.new_token.is_none());
    assert!(!cs.full_resync);

    let full = ChangeSet {
        changes: vec![1, 2, 3],
        deletions: vec!["x".into()],
        new_token: Some("tok".into()),
        full_resync: true,
        // Non-default so the round-trip also proves `complete` survives
        // the serde boundary the FFI shim ships ChangeSets across.
        complete: true,
        unfetched: Vec::new(),
    };
    let encoded = serde_json::to_string(&full).unwrap();
    let back: ChangeSet<i32> = serde_json::from_str(&encoded).unwrap();
    assert_eq!(back, full);
}

#[test]
fn folder_complete_window_round_trips_and_covers_any_range() {
    // Regression: the folder-complete "unbounded" snapshot window must
    // survive the cache's text-timestamp round-trip. `DateTime::MIN_UTC`/
    // `MAX_UTC` format to non-4-digit years (`-262143-…` / `+262142-…`) that
    // `parse_from_rfc3339` rejects, so they'd be dropped on read —
    // `event_window` would return None, `covers` would never hold, and an
    // external read would spin forever in the cold path (refresh →
    // cache-updated → re-read → refresh). Representable sentinels (year
    // 1 … 9999) round-trip and cover every realistic range.
    let store = setup();
    let window = super::unbounded_window();
    store
        .replace_calendar_events(ACC, CAL, window, &[])
        .unwrap();

    let (ws, we) = event_window(&store, ACC, CAL).expect("unbounded window must read back");
    // Covers a present-day view range …
    let view = range(8, 18);
    assert!(ws <= view.start && we >= view.end);
    // … and a far-future one, proving it is effectively unbounded.
    let far = DateRange::new(
        Utc.with_ymd_and_hms(2099, 1, 1, 0, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2099, 12, 31, 0, 0, 0).unwrap(),
    );
    assert!(ws <= far.start && we >= far.end);
}

#[test]
fn refresh_coordinator_dedups_until_released() {
    let coord = RefreshCoordinator::new();
    let key = "events:acc-1:cal-1";
    // First claim wins; a second concurrent claim at the SAME generation is
    // rejected so we never stack redundant background refreshes.
    assert!(coord.try_claim(key, 0));
    assert!(!coord.try_claim(key, 0));
    // A different container is independent.
    assert!(coord.try_claim("events:acc-1:cal-2", 0));
    // Once released, the key can be claimed again (next refresh cycle).
    coord.release(key);
    assert!(coord.try_claim(key, 0));
}

#[test]
fn a_refresh_in_flight_does_not_shield_a_container_that_has_since_changed() {
    // The "I created something and had to wait for it" shape. A refresh is
    // running; the user creates an event, which invalidates the container and
    // bumps its generation. The in-flight refresh was started BEFORE that, so
    // its write is discarded by the generation guard — and refusing the new
    // claim used to leave the fresh data unfetched entirely, until something
    // unrelated happened to refresh later.
    let coord = RefreshCoordinator::new();
    let key = "events:acc-1:cal-1";
    assert!(coord.try_claim(key, 0), "nothing running yet");
    assert!(!coord.try_claim(key, 0), "same generation is redundant");
    assert!(
        coord.try_claim(key, 1),
        "a newer generation must get its own refresh"
    );
    // And that newer one now owns the key.
    assert!(!coord.try_claim(key, 1));
    // An OLDER request arriving late is still redundant — the running refresh
    // already covers it.
    assert!(!coord.try_claim(key, 0));
}

// ── External-cache full-text search (migration 0027 + cache/search.rs) ──

use adapter_local::SearchFilters;

#[test]
fn search_finds_cached_external_event_by_prefix() {
    // The reported bug: an Exchange event "WG: Diversity Audit" was
    // unfindable via "diver" because only LOCAL tables were indexed.
    let store = setup();
    let mut ev = event("e1", 9, 10);
    ev.title = "WG: Diversity Audit".into();
    store
        .replace_calendar_events(ACC, CAL, wide(), &[ev])
        .unwrap();

    let hits = store
        .search_events_fts("diver*", &SearchFilters::default())
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "WG: Diversity Audit");

    // Unrelated terms stay quiet.
    assert!(store
        .search_events_fts("zzznope*", &SearchFilters::default())
        .unwrap()
        .is_empty());
}

#[test]
fn search_index_follows_upserts_and_deletes() {
    let store = setup();
    let mut ev = event("e1", 9, 10);
    ev.title = "Quarterly Review".into();
    store
        .replace_calendar_events(ACC, CAL, wide(), &[ev.clone()])
        .unwrap();

    // Upsert with a new title: the old term must stop matching, the new
    // one must match exactly once (no duplicate index rows).
    ev.title = "Team Offsite".into();
    upsert_event(&store, ACC, CAL, &ev);
    assert!(store
        .search_events_fts("quarter*", &SearchFilters::default())
        .unwrap()
        .is_empty());
    let hits = store
        .search_events_fts("offsite*", &SearchFilters::default())
        .unwrap();
    assert_eq!(hits.len(), 1);

    // Removal clears the index row.
    remove_event(&store, ACC, CAL, "e1");
    assert!(store
        .search_events_fts("offsite*", &SearchFilters::default())
        .unwrap()
        .is_empty());
}

#[test]
fn search_event_calendar_filter_restricts() {
    let store = setup();
    let mut ev = event("e1", 9, 10);
    ev.title = "Diversity Audit".into();
    store
        .replace_calendar_events(ACC, CAL, wide(), &[ev])
        .unwrap();

    let other_cal = SearchFilters {
        calendar_ids: vec!["some-other-cal".into()],
        ..Default::default()
    };
    assert!(store
        .search_events_fts("diver*", &other_cal)
        .unwrap()
        .is_empty());

    let this_cal = SearchFilters {
        calendar_ids: vec![CAL.into()],
        ..Default::default()
    };
    assert_eq!(
        store.search_events_fts("diver*", &this_cal).unwrap().len(),
        1
    );
}

#[test]
fn search_finds_cached_external_task_with_status_filter() {
    let store = setup();
    let mut t1 = task("t1");
    t1.title = "Diversity training prep".into();
    store.replace_list_tasks(ACC, LIST, &[t1]).unwrap();

    let hits = store
        .search_tasks_fts("diver*", &SearchFilters::default())
        .unwrap();
    assert_eq!(hits.len(), 1);

    // Status whitelist that excludes 'open' hides the task.
    let filters = SearchFilters {
        task_statuses: vec!["completed".into()],
        ..Default::default()
    };
    assert!(store
        .search_tasks_fts("diver*", &filters)
        .unwrap()
        .is_empty());
}

/// A task with a change that waits is found by what it shows, filters included.
#[test]
fn a_search_finds_a_task_by_the_change_that_waits() {
    use cal_core::operation::{PendingMark, TaskChange};
    let store = setup();
    let titled = |id: &str, title: &str| Task {
        title: title.into(),
        ..task(id)
    };
    let rows = [
        titled("t1", "Bins out"),
        titled("t2", "Bins in"),
        titled("t3|v1", "Bins washed"),
    ];
    store.replace_list_tasks(ACC, LIST, &rows).unwrap();
    let mut renamed = rows[0].clone();
    renamed.title = "Compost, ÜBER the fence".into();
    let mut done = rows[1].clone();
    done.status = TaskStatus::Completed;
    let [first, second, third] = rows;
    let wait = |change| crate::operations::tests::keep(&store.db, ACC, LIST, change);
    wait(TaskChange::edit(first, renamed).unwrap());
    wait(TaskChange::edit(second, done).unwrap());
    wait(TaskChange::deletion(third));
    let find = |query: &str, statuses: &[&str]| {
        let filters = SearchFilters {
            task_statuses: statuses.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let mut hits = store.search_tasks_fts(query, &filters).unwrap();
        hits.sort_by(|a, b| a.id.cmp(&b.id));
        hits.into_iter()
            .map(|hit| (hit.id, hit.pending))
            .collect::<Vec<_>>()
    };
    let not_sent = |id: &str| (id.to_string(), Some(PendingMark::NotSent));
    let deleting = ("t3|v1".to_string(), Some(PendingMark::Deleting));
    assert_eq!(find("uber*", &[]), [not_sent("t1")]);
    assert_eq!(find("bins*", &[]), [not_sent("t2"), deleting.clone()]);
    assert_eq!(find("bins*", &["completed"]), [not_sent("t2")]);
    assert_eq!(find("bins*", &["open"]), [deleting]);
}

// ── Cache-generation auto re-bootstrap (reconcile_cache_generation) ──

#[test]
fn reconcile_cache_generation_resets_external_accounts_once() {
    use crate::accounts::AccountsRepo;
    use crate::user_prefs::UserPrefsRepo;

    let db = DbHandle::open_in_memory().unwrap();
    let store = CacheStore::new(db.clone());
    let shared = db.shared();
    let prefs = UserPrefsRepo::new(&shared);

    // One external (caldav) account — the implicit 'local' account already
    // exists from the migrations. Give each a sync-state row carrying a token +
    // window so a reset is observable as those going NULL.
    db.with_conn(|c| {
        c.execute(
            "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
             VALUES ('ext','caldav','Work','{}','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')",
            params![],
        )?;
        for acc in ["ext", "local"] {
            c.execute(
                "INSERT INTO cache_sync_state
                   (account_id, scope, container_id, sync_token, window_start, window_end, last_refreshed_at)
                 VALUES (?1, 'events', 'c1', 'tok', '2026-01-01T00:00:00Z', '2026-02-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                params![acc],
            )?;
        }
        Ok::<_, rusqlite::Error>(())
    })
    .unwrap();

    let accounts = AccountsRepo::new(&shared).list().unwrap();
    let window_of = |acc: &str| -> Option<String> {
        db.with_conn(|c| {
            c.query_row(
                "SELECT window_start FROM cache_sync_state WHERE account_id = ?1",
                params![acc],
                |r| r.get::<_, Option<String>>(0),
            )
        })
        .unwrap()
    };

    // First run: only the EXTERNAL account is reset; the generation is recorded.
    let n = super::reconcile_cache_generation(&store, &accounts, &prefs).unwrap();
    assert_eq!(n, 1, "exactly the external account's sync-state row reset");
    assert!(window_of("ext").is_none(), "external sync window cleared");
    assert!(window_of("local").is_some(), "local account left intact");
    assert_eq!(
        prefs.get(super::CACHE_GENERATION_KEY).unwrap().as_deref(),
        Some(super::CACHE_GENERATION.to_string().as_str()),
    );

    // Second run is a no-op — the generation is already applied.
    assert_eq!(
        super::reconcile_cache_generation(&store, &accounts, &prefs).unwrap(),
        0,
    );

    // A device that applied an older generation re-reads once more: from 1,
    // for 2 (the organizer is never an invitee, 67a); from 2, for 3 (CalDAV
    // knows the account by every address it has, live round 5); from 3, for
    // 4 (calendars say whether an invitation is read-only, 77a); from 10, for
    // 11 (CalDAV, iCal subscriptions and files read the zones of every event
    // with times but a changed occurrence); and from 11, for 12 (Google and
    // Microsoft 365 read them too; DESIGN-event-time-zone.md, T7).
    for older in ["1", "2", "3", "10", "11"] {
        db.with_conn(|c| {
            c.execute(
                "UPDATE cache_sync_state SET window_start = '2026-01-01T00:00:00Z' WHERE account_id = 'ext'",
                params![],
            )
        })
        .unwrap();
        prefs.set(super::CACHE_GENERATION_KEY, older).unwrap();
        assert_eq!(
            super::reconcile_cache_generation(&store, &accounts, &prefs).unwrap(),
            1,
            "from generation {older}"
        );
        assert!(window_of("ext").is_none());
        assert_eq!(
            prefs.get(super::CACHE_GENERATION_KEY).unwrap().as_deref(),
            Some(super::CACHE_GENERATION.to_string().as_str())
        );
    }
}

/// The host's write guard, as both hosts call it before an update (decisions
/// 67a, 70a, 71a).
#[test]
fn the_write_guard_compares_with_the_cached_read() {
    let store = setup();
    // As an older read left it in the cache: the organizer among the invitees.
    let mut read = event("ev-1", 9, 10);
    read.organizer = Some("toni@example.com".into());
    read.attendees = vec!["Toni <toni@example.com>".into(), "bob@example.com".into()];
    upsert_event(&store, ACC, CAL, &read);

    // A title edit: the same invitees, so the adapter leaves the list alone.
    let mut edit = read.clone();
    edit.title = "Renamed".into();
    edit.send_invitations = true;
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut edit);
    assert_eq!(edit.attendees, ["bob@example.com"], "never the organizer");
    assert!(edit.keep_attendees);
    assert!(
        edit.send_invitations,
        "the account organizes it, bob is invited"
    );

    // Carol invited: the list is written.
    let mut invite = read.clone();
    invite.attendees.push("carol@example.com".into());
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut invite);
    assert!(!invite.keep_attendees);

    // Someone else's meeting notifies nobody.
    let mut theirs = read.clone();
    theirs.organized_elsewhere = true;
    theirs.send_invitations = true;
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut theirs);
    assert!(!theirs.send_invitations);

    // Moved from another calendar: compared with the read there, and with
    // nothing cached there, the list is written as always.
    let mut moved = read.clone();
    let _ = crate::event_write::guard_update(&store, ACC, "other-cal", &mut moved);
    assert!(!moved.keep_attendees);

    // What the row said about its way of inviting, whatever the save says.
    let by_file = |edit: &mut Event| {
        crate::event_write::guard_update(&store, ACC, CAL, edit).stored_by_file()
    };
    assert!(!by_file(&mut read.clone()));
    read.invites_by_file = true;
    upsert_event(&store, ACC, CAL, &read);
    let mut back = read.clone();
    back.invites_by_file = false;
    assert!(by_file(&mut back));
}

/// Decision 280: the guard tells the adapter to take a repeat away only when
/// the cached copy has one and the edit was made from that very copy. A
/// series whose rule the editor could not read arrives without one too, from
/// an older server state, and must keep its repeat.
#[test]
fn the_write_guard_clears_a_repeat_only_from_the_copy_it_read() {
    let store = setup();
    let mut read = event("ev-1", 9, 10);
    read.recurrence = Some(EventRecurrence {
        rrule: "FREQ=WEEKLY;BYDAY=SA".into(),
        exceptions: vec![],
    });
    upsert_event(&store, ACC, CAL, &read);

    let mut single = read.clone();
    single.recurrence = None;
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut single);
    assert!(single.clear_recurrence);

    let mut stale = single.clone();
    stale.clear_recurrence = false;
    stale.etag = Some("etag-older".into());
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut stale);
    assert!(!stale.clear_recurrence, "a different server state");

    // Always assigned: a flag an event brings along never survives the guard.
    let mut kept = read.clone();
    kept.clear_recurrence = true;
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut kept);
    assert!(!kept.clear_recurrence, "the repeat is still there");

    // Nothing cached in the calendar it moved from: nothing proves the clear.
    let mut moved = single.clone();
    moved.clear_recurrence = false;
    let _ = crate::event_write::guard_update(&store, ACC, "other-cal", &mut moved);
    assert!(!moved.clear_recurrence);
}

/// 3d, D1: the guard tells the adapter to take a zone away only when the
/// cached copy has one there and the edit was made from that very copy. A copy
/// read before its reader named zones arrives without them too, and must not
/// take the provider's away.
#[test]
fn the_write_guard_clears_a_zone_only_from_the_copy_it_read() {
    let store = setup();
    let mut read = event("ev-1", 9, 10);
    read.tzid = Some("Europe/Berlin".into());
    read.end_tzid = Some("America/New_York".into());
    upsert_event(&store, ACC, CAL, &read);

    let mut none = read.clone();
    none.tzid = None;
    none.end_tzid = None;
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut none);
    assert_eq!((none.clear_zone, none.clear_end_zone), (true, true));

    let mut end_only = read.clone();
    end_only.end_tzid = None;
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut end_only);
    assert_eq!(
        (end_only.clear_zone, end_only.clear_end_zone),
        (false, true)
    );

    let mut stale = none.clone();
    stale.etag = Some("etag-older".into());
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut stale);
    assert_eq!(
        (stale.clear_zone, stale.clear_end_zone),
        (false, false),
        "a different server state"
    );

    // Always assigned: a flag an event brings along never survives the guard.
    let mut kept = read.clone();
    kept.clear_zone = true;
    kept.clear_end_zone = true;
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut kept);
    assert_eq!(
        (kept.clear_zone, kept.clear_end_zone),
        (false, false),
        "the zones are still there"
    );

    // Nothing cached in the calendar it moved from: nothing proves the clear.
    let mut moved = none.clone();
    let _ = crate::event_write::guard_update(&store, ACC, "other-cal", &mut moved);
    assert_eq!((moved.clear_zone, moved.clear_end_zone), (false, false));
}

/// 2f: the guard marks each edge whose zone the edit names anew, compared
/// as text with the cached copy, without the version proof a removal needs:
/// a device row has no tag, and a respelling takes nothing away.
#[test]
fn guard_update_marks_a_changed_zone_without_proof() {
    let store = setup();
    let mut read = event("ev-1", 9, 10);
    read.etag = None;
    read.tzid = Some("Asia/Calcutta".into());
    read.end_tzid = Some("Europe/Berlin".into());
    upsert_event(&store, ACC, CAL, &read);

    let mut chosen = read.clone();
    chosen.tzid = Some("Asia/Tokyo".into());
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut chosen);
    assert_eq!(
        (chosen.zone_changed, chosen.end_zone_changed),
        (true, false)
    );

    let mut end = read.clone();
    end.etag = Some("etag-older".into());
    end.end_tzid = Some("America/New_York".into());
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut end);
    assert_eq!(
        (end.zone_changed, end.end_zone_changed),
        (false, true),
        "no version proof"
    );

    // Left as read, the zones go back as read (3a).
    let mut untouched = read.clone();
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut untouched);
    assert_eq!(
        (untouched.zone_changed, untouched.end_zone_changed),
        (false, false)
    );

    // Nothing cached in the calendar it moved from: nothing to compare with.
    let mut moved = chosen.clone();
    let _ = crate::event_write::guard_update(&store, ACC, "other-cal", &mut moved);
    assert_eq!((moved.zone_changed, moved.end_zone_changed), (false, false));
}

/// 2f: always assigned, never merged: a mark an event brings along (a row
/// sent again after a save) never survives the guard. Nor does the hint of the
/// create that returned the row.
#[test]
fn guard_update_resets_what_an_answer_carried() {
    let store = setup();
    let mut read = event("ev-1", 9, 10);
    read.tzid = Some("Europe/Berlin".into());
    read.end_tzid = Some("Europe/Berlin".into());
    upsert_event(&store, ACC, CAL, &read);

    let mut resent = read.clone();
    resent.zone_changed = true;
    resent.end_zone_changed = true;
    resent.last_look_error = Some(cal_core::Error::Network("time".into()).to_write_error());
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut resent);
    assert_eq!(resent.last_look_error, None);
    assert_eq!(
        (resent.zone_changed, resent.end_zone_changed),
        (false, false),
        "the zones are as read"
    );
}

/// Stage 13, 95a: the shift a zone change made reaches the adapter as the
/// editor sent it. The guard compares nothing about it and must not drop it,
/// or a CalDAV series' changed occurrences stay on their old slots.
#[test]
fn the_write_guard_keeps_the_occurrence_shift() {
    let store = setup();
    let mut read = event("ev-1", 9, 10);
    read.recurrence = Some(EventRecurrence {
        rrule: "FREQ=WEEKLY;BYDAY=MO".into(),
        exceptions: vec![],
    });
    upsert_event(&store, ACC, CAL, &read);

    let mut zoned = read.clone();
    zoned.recurrence = Some(EventRecurrence {
        ..read.recurrence.clone().unwrap()
    });
    zoned.tzid = Some("Europe/Berlin".into());
    zoned.end_tzid = zoned.tzid.clone();
    zoned.occurrence_shift_minutes = Some(-1380);
    let _ = crate::event_write::guard_update(&store, ACC, CAL, &mut zoned);
    assert_eq!(zoned.occurrence_shift_minutes, Some(-1380));

    // Nothing cached to compare with: still kept.
    let _ = crate::event_write::guard_update(&store, ACC, "other-cal", &mut zoned);
    assert_eq!(zoned.occurrence_shift_minutes, Some(-1380));
}

/// A whole-calendar refresh through the SWR path, answered with `rows`.
async fn refresh_with(store: &CacheStore, rows: Vec<Event>) {
    let adapter = PartialBootstrapAdapter {
        changes: rows,
        unfetched: Vec::new(),
    };
    super::swr::refresh_events(store, &adapter, ACC, CAL, wide())
        .await
        .unwrap();
}

/// Decision 106: after a refresh, the guard marks the fields the edit left as
/// the cached copy has them.
#[tokio::test]
async fn the_write_guard_marks_what_the_edit_left_alone() {
    let store = setup();
    let read = event("ev-1", 9, 10);
    refresh_with(&store, vec![read.clone()]).await;

    let mut edit = read.clone();
    edit.title = "Renamed".into();
    let write = crate::event_write::guard_update(&store, ACC, CAL, &mut edit);
    assert_eq!(
        edit.keep_fields,
        [
            EventField::Description,
            EventField::Location,
            EventField::Start,
            EventField::End,
            EventField::AllDay,
            EventField::Recurrence,
            EventField::Zone,
            EventField::EndZone,
            EventField::Reminders,
        ]
    );
    drop(write);

    // Always assigned, never merged: a list an event brings along is replaced.
    refresh_with(&store, vec![read.clone()]).await;
    let mut resent = read.clone();
    resent.keep_fields = vec![EventField::Title];
    resent.title = "Renamed again".into();
    let _write = crate::event_write::guard_update(&store, ACC, CAL, &mut resent);
    assert!(!resent.keep_fields.is_empty(), "proven: something is kept");
    assert!(!resent.keep_fields.contains(&EventField::Title));
}

/// A create changes no row the cache holds, so it keeps what a refresh proved
/// about them (decision 106): a split creates its new series first and
/// truncates the old one right after (136), and the truncate must still leave
/// the fields it did not change as the provider has them. The calendar is
/// still invalidated: the next read fetches the new row.
#[tokio::test]
async fn a_create_keeps_what_the_calendar_proved() {
    let store = setup();
    let read = event("ev-1", 9, 10);
    refresh_with(&store, vec![read.clone()]).await;
    assert!(store.events_proven(ACC, CAL));
    let generation = store.refresh_generation(ACC, SyncScope::Events, CAL);

    store.invalidate_after_create(ACC, CAL).unwrap();

    assert!(store.events_proven(ACC, CAL), "a create disproves nothing");
    assert!(
        store.refresh_generation(ACC, SyncScope::Events, CAL) > generation,
        "a refresh in flight must still drop what it read",
    );
    assert!(
        event_window(&store, ACC, CAL).is_none(),
        "the next read fetches"
    );
    let mut truncate = read.clone();
    truncate.recurrence = Some(EventRecurrence {
        rrule: "FREQ=WEEKLY;UNTIL=20260824T075959Z".into(),
        exceptions: Vec::new(),
    });
    drop(crate::event_write::guard_update(
        &store,
        ACC,
        CAL,
        &mut truncate,
    ));
    assert!(
        truncate.keep_fields.contains(&EventField::Title),
        "{:?}",
        truncate.keep_fields,
    );
}

/// ...but it proves nothing new: a calendar not proven before, or one where a
/// write is in flight, stays unproven.
#[tokio::test]
async fn a_create_proves_nothing_new() {
    let store = setup();
    store.invalidate_after_create(ACC, CAL).unwrap();
    assert!(!store.events_proven(ACC, CAL), "never read");

    let read = event("ev-1", 9, 10);
    refresh_with(&store, vec![read.clone()]).await;
    let mut edit = read.clone();
    let ticket = crate::event_write::guard_update(&store, ACC, CAL, &mut edit);
    store.invalidate_after_create(ACC, CAL).unwrap();
    drop(ticket);
    assert!(!store.events_proven(ACC, CAL), "a write was in flight");
}

/// A write only marks the cache stale; the row stays the one from BEFORE the
/// write. An edit rebuilt from it — a split's restore, a revert right after a
/// save — must not look untouched, or it is never written. So after a write,
/// however it ended, nothing is kept until a refresh has read the calendar
/// again; an invalidation alone does the same (a create's does not:
/// `a_create_keeps_what_the_calendar_proved`).
#[tokio::test]
async fn a_write_keeps_nothing_until_the_calendar_is_read_again() {
    let store = setup();
    let read = event("ev-1", 9, 10);
    refresh_with(&store, vec![read.clone()]).await;

    // A save — here one that failed after the provider may have applied it:
    // the ticket is dropped on the error path like any other.
    let mut truncate = read.clone();
    truncate.title = "Cut short".into();
    drop(crate::event_write::guard_update(
        &store,
        ACC,
        CAL,
        &mut truncate,
    ));

    let mut restore = read.clone();
    drop(crate::event_write::guard_update(
        &store,
        ACC,
        CAL,
        &mut restore,
    ));
    assert!(restore.keep_fields.is_empty(), "{:?}", restore.keep_fields);

    // The refresh brings the server's copy, at its new version: an edit still
    // carrying the old one proves nothing either.
    let refreshed = Event {
        etag: Some("etag-ev-1-v2".into()),
        ..read.clone()
    };
    refresh_with(&store, vec![refreshed.clone()]).await;
    let mut stale = read.clone();
    drop(crate::event_write::guard_update(
        &store, ACC, CAL, &mut stale,
    ));
    assert!(stale.keep_fields.is_empty(), "{:?}", stale.keep_fields);

    // An edit made from the refreshed copy is proven again...
    refresh_with(&store, vec![refreshed.clone()]).await;
    let mut fresh = refreshed.clone();
    drop(crate::event_write::guard_update(
        &store, ACC, CAL, &mut fresh,
    ));
    assert!(!fresh.keep_fields.is_empty());

    // ...until anything invalidates the calendar.
    refresh_with(&store, vec![refreshed.clone()]).await;
    store.invalidate(ACC, SyncScope::Events, CAL).unwrap();
    let mut after = refreshed.clone();
    drop(crate::event_write::guard_update(
        &store, ACC, CAL, &mut after,
    ));
    assert!(after.keep_fields.is_empty(), "{:?}", after.keep_fields);
}

/// The race the review of #90 found: a refresh that BEGAN before a write and
/// commits after it — after the save's invalidation, even — must not count.
/// The proof is the mark the refresh began at, compared when asked, so the
/// order the two reach the database in does not matter — here even for a
/// write that got past the generation check.
#[tokio::test]
async fn a_refresh_that_began_before_a_write_proves_nothing() {
    let store = setup();
    let read = event("ev-1", 9, 10);
    refresh_with(&store, vec![read.clone()]).await;

    // The refresh begins and reads the provider...
    let began = store.event_proof_mark(ACC, CAL);
    // ...a save runs to its end and invalidates...
    let mut save = read.clone();
    save.title = "Saved".into();
    drop(crate::event_write::guard_update(
        &store, ACC, CAL, &mut save,
    ));
    store.invalidate(ACC, SyncScope::Events, CAL).unwrap();
    // ...and only then does the refresh write what it read before the save.
    store
        .replace_calendar_events(ACC, CAL, wide(), std::slice::from_ref(&read))
        .unwrap();
    store.mark_events_refreshed(ACC, CAL, began);

    let mut revert = read.clone();
    drop(crate::event_write::guard_update(
        &store,
        ACC,
        CAL,
        &mut revert,
    ));
    assert!(revert.keep_fields.is_empty(), "{:?}", revert.keep_fields);
}

/// A refresh that fetched before an invalidation cannot write at all: it is
/// asked again under the writer lock, so it can never land after a newer
/// refresh that already holds the save.
#[test]
fn a_refresh_from_before_an_invalidation_cannot_write() {
    let store = setup();
    let old = event("ev-1", 9, 10);
    let began = store.refresh_generation(ACC, SyncScope::Events, CAL);
    store.invalidate(ACC, SyncScope::Events, CAL).unwrap();
    let written = store
        .replace_calendar_events_if_current(ACC, CAL, wide(), std::slice::from_ref(&old), began)
        .unwrap();
    assert_eq!(written, None);
    let delta = Delta {
        changes: vec![old],
        deletions: Vec::new(),
        new_token: Some("t".into()),
    };
    let written = store
        .apply_events_delta_if_current(ACC, CAL, &delta, began)
        .unwrap();
    assert_eq!(written, None);
    assert!(store.read_events(ACC, CAL, wide()).unwrap().is_empty());
}

/// A save that fails does not throw away a refresh running beside it: nothing
/// would start another one, and the view would stay stale. The refresh still
/// proves nothing about that save.
#[tokio::test]
async fn a_failed_write_leaves_a_refresh_running_beside_it_alone() {
    let store = setup();
    let read = event("ev-1", 9, 10);
    refresh_with(&store, vec![read.clone()]).await;

    let began = store.refresh_generation(ACC, SyncScope::Events, CAL);
    let mark = store.event_proof_mark(ACC, CAL);
    let mut failed = read.clone();
    failed.title = "Never saved".into();
    drop(crate::event_write::guard_update(
        &store,
        ACC,
        CAL,
        &mut failed,
    ));

    let newer = Event {
        title: "From the server".into(),
        ..read.clone()
    };
    let written = store
        .replace_calendar_events_if_current(ACC, CAL, wide(), std::slice::from_ref(&newer), began)
        .unwrap();
    assert_eq!(written, Some(true), "the refresh still writes");
    store.mark_events_refreshed(ACC, CAL, mark);
    assert!(!store.events_proven(ACC, CAL), "but proves nothing");
}

/// While a write is in flight, a refresh that began after it started may still
/// have read the provider before the write landed: nothing is kept for a
/// second save meanwhile, nor after the write ends.
#[tokio::test]
async fn a_write_in_flight_proves_nothing() {
    let read = event("ev-1", 9, 10);

    // A second save while the first is in flight.
    let store = setup();
    refresh_with(&store, vec![read.clone()]).await;
    let mut first = read.clone();
    first.title = "First".into();
    let in_flight = crate::event_write::guard_update(&store, ACC, CAL, &mut first);
    refresh_with(&store, vec![read.clone()]).await;
    let mut second = read.clone();
    drop(crate::event_write::guard_update(
        &store,
        ACC,
        CAL,
        &mut second,
    ));
    assert!(second.keep_fields.is_empty(), "{:?}", second.keep_fields);
    drop(in_flight);

    // The next save after the write ended, however it ended, with only that
    // refresh in between.
    let store = setup();
    refresh_with(&store, vec![read.clone()]).await;
    let mut first = read.clone();
    first.title = "First".into();
    let in_flight = crate::event_write::guard_update(&store, ACC, CAL, &mut first);
    refresh_with(&store, vec![read.clone()]).await;
    drop(in_flight);
    let mut next = read.clone();
    drop(crate::event_write::guard_update(
        &store, ACC, CAL, &mut next,
    ));
    assert!(next.keep_fields.is_empty(), "{:?}", next.keep_fields);
}

/// A full replace that carried rows over unread proves nothing about them.
#[tokio::test]
async fn a_refresh_that_carried_unread_rows_proves_nothing() {
    let store = setup();
    let kept = event("hrefA|uid-a", 8, 9);
    store
        .replace_calendar_events(ACC, CAL, wide(), std::slice::from_ref(&kept))
        .unwrap();
    let adapter = PartialBootstrapAdapter {
        changes: vec![event("hrefB|uid-b", 10, 11)],
        unfetched: vec!["hrefA".into()],
    };
    super::swr::refresh_events(&store, &adapter, ACC, CAL, wide())
        .await
        .unwrap();

    let mut edit = kept.clone();
    drop(crate::event_write::guard_update(
        &store, ACC, CAL, &mut edit,
    ));
    assert!(edit.keep_fields.is_empty(), "{:?}", edit.keep_fields);
}

/// A row only ever stored, never refreshed as a calendar, proves nothing.
#[test]
fn a_calendar_never_refreshed_keeps_nothing() {
    let store = setup();
    let read = event("ev-1", 9, 10);
    upsert_event(&store, ACC, CAL, &read);
    let mut edit = read.clone();
    drop(crate::event_write::guard_update(
        &store, ACC, CAL, &mut edit,
    ));
    assert!(edit.keep_fields.is_empty(), "{:?}", edit.keep_fields);
}

/// The write guard compares an edit with the event as last read; this is the
/// read it takes.
#[test]
fn read_event_finds_one_cached_row_by_id() {
    let store = setup();
    let mut ev = event("ev-1", 9, 10);
    ev.attendees = vec!["bob@example.com".into()];
    upsert_event(&store, ACC, "c1", &ev);
    upsert_event(&store, ACC, "c1", &event("ev-2", 11, 12));
    let read = store.read_event(ACC, "c1", "ev-1").unwrap().unwrap();
    assert_eq!(read.attendees, ["bob@example.com"]);
    assert!(store.read_event(ACC, "c2", "ev-1").unwrap().is_none());
    assert!(store.read_event(ACC, "c1", "ev-3").unwrap().is_none());
}

/// Exchange changes the ChangeKey in an id with every change on the server,
/// and the cache follows. An editor opened before that still holds the old
/// id; the row of the same item and the same occurrence slot is found anyway,
/// so the write guard compares with it (decision 71a).
#[test]
fn read_event_finds_a_row_whose_change_key_moved_on() {
    let store = setup();
    let mut master = event("S:item-1|ck-v1", 8, 9);
    master.attendees = vec!["bob@example.com".into()];
    let mut moved = event("S:item-1|ck-v1::rid::1780000000", 10, 11);
    moved.attendees = vec!["carol@example.com".into()];
    store
        .replace_calendar_events(ACC, CAL, wide(), &[master, moved])
        .unwrap();
    let mut master = event("S:item-1|ck-v2", 8, 9);
    master.attendees = vec!["bob@example.com".into()];
    let mut moved = event("S:item-1|ck-v2::rid::1780000000", 10, 11);
    moved.attendees = vec!["carol@example.com".into()];
    store
        .apply_events_delta(
            ACC,
            CAL,
            &Delta {
                changes: vec![master, moved],
                deletions: Vec::new(),
                new_token: Some("c2".into()),
            },
        )
        .unwrap();

    let read = store
        .read_event(ACC, CAL, "S:item-1|ck-v1")
        .unwrap()
        .unwrap();
    assert_eq!(read.id, "S:item-1|ck-v2");
    let read = store
        .read_event(ACC, CAL, "S:item-1|ck-v1::rid::1780000000")
        .unwrap()
        .unwrap();
    assert_eq!(read.id, "S:item-1|ck-v2::rid::1780000000");
    assert!(store
        .read_event(ACC, CAL, "S:item-1|ck-v1::rid::1790000000")
        .unwrap()
        .is_none());
    assert!(store
        .read_event(ACC, CAL, "S:item-2|ck-v1")
        .unwrap()
        .is_none());
}

// ── Change detection (no-op refreshes stay UI-silent) ────────────────
//
// The replace_*/apply_*_delta writes report whether cached CONTENT
// changed so the refresh paths can skip `cache-updated` notifications.
// A warm pass that re-fetches identical data must not trigger frontend
// reload waves (the app-start entry-count oscillation).

#[test]
fn replace_identical_events_reports_unchanged() {
    let store = setup();
    let events = [event("e1", 8, 9), event("e2", 10, 11)];
    assert!(
        store
            .replace_calendar_events(ACC, CAL, wide(), &events)
            .unwrap(),
        "first write populates → changed"
    );
    assert!(
        !store
            .replace_calendar_events(ACC, CAL, wide(), &events)
            .unwrap(),
        "byte-identical re-fetch → unchanged"
    );
    // Freshness is still stamped on the unchanged path.
    let state = store
        .get_sync_state(ACC, SyncScope::Events, CAL)
        .unwrap()
        .unwrap();
    assert!(state.last_refreshed_at.is_some());
}

#[test]
fn replace_detects_edits_additions_and_removals() {
    let store = setup();
    store
        .replace_calendar_events(ACC, CAL, wide(), &[event("e1", 8, 9), event("e2", 10, 11)])
        .unwrap();

    // Same ids, one edited payload → changed.
    let mut edited = event("e1", 8, 9);
    edited.title = "Renamed".into();
    assert!(store
        .replace_calendar_events(ACC, CAL, wide(), &[edited.clone(), event("e2", 10, 11)])
        .unwrap());

    // Removal (subset) → changed.
    assert!(store
        .replace_calendar_events(ACC, CAL, wide(), &[edited.clone()])
        .unwrap());

    // Addition → changed.
    assert!(store
        .replace_calendar_events(ACC, CAL, wide(), &[edited, event("e3", 12, 13)])
        .unwrap());
}

#[test]
fn replace_identical_content_still_updates_the_window() {
    // A wide warm pass after a narrow fetch of the SAME rows must record
    // the wider window (coverage bookkeeping) even though content — and
    // thus the UI notification — is unchanged.
    let store = setup();
    let events = [event("e1", 8, 9)];
    store
        .replace_calendar_events(ACC, CAL, range(8, 18), &events)
        .unwrap();
    let changed = store
        .replace_calendar_events(ACC, CAL, wide(), &events)
        .unwrap();
    assert!(!changed, "identical rows → unchanged");
    let (ws, we) = event_window(&store, ACC, CAL).unwrap();
    assert_eq!(ws, wide().start);
    assert_eq!(we, wide().end);
}

#[test]
fn empty_events_delta_reports_unchanged_but_persists_the_token() {
    let store = setup();
    store
        .replace_calendar_events(ACC, CAL, wide(), &[event("e1", 8, 9)])
        .unwrap();
    let changed = store
        .apply_events_delta(
            ACC,
            CAL,
            &Delta {
                changes: Vec::new(),
                deletions: Vec::new(),
                new_token: Some("cursor-2".into()),
            },
        )
        .unwrap();
    assert!(!changed, "token-only delta → unchanged");
    let state = store
        .get_sync_state(ACC, SyncScope::Events, CAL)
        .unwrap()
        .unwrap();
    assert_eq!(state.sync_token.as_deref(), Some("cursor-2"));
}

#[test]
fn delta_deleting_a_phantom_row_reports_unchanged() {
    let store = setup();
    store
        .replace_calendar_events(ACC, CAL, wide(), &[event("e1", 8, 9)])
        .unwrap();
    let changed = store
        .apply_events_delta(
            ACC,
            CAL,
            &Delta {
                changes: Vec::new(),
                deletions: vec!["never-cached".into()],
                new_token: None,
            },
        )
        .unwrap();
    assert!(!changed, "deletion that matched no row → unchanged");
}

#[test]
fn delta_with_a_real_change_or_deletion_reports_changed() {
    let store = setup();
    store
        .replace_calendar_events(ACC, CAL, wide(), &[event("e1", 8, 9)])
        .unwrap();
    assert!(store
        .apply_events_delta(
            ACC,
            CAL,
            &Delta {
                changes: vec![event("e2", 10, 11)],
                deletions: Vec::new(),
                new_token: None,
            },
        )
        .unwrap());
    assert!(store
        .apply_events_delta(
            ACC,
            CAL,
            &Delta {
                changes: Vec::new(),
                deletions: vec!["e1".into()],
                new_token: None,
            },
        )
        .unwrap());
}

#[test]
fn replace_identical_tasks_and_sections_report_unchanged() {
    let store = setup();
    let tasks = [task("t1"), task("t2")];
    assert!(store.replace_list_tasks(ACC, LIST, &tasks).unwrap());
    assert!(!store.replace_list_tasks(ACC, LIST, &tasks).unwrap());

    let sections = [section("s1", 0)];
    assert!(store.replace_sections(ACC, LIST, &sections).unwrap());
    assert!(!store.replace_sections(ACC, LIST, &sections).unwrap());
}

#[test]
fn replace_identical_listings_report_unchanged() {
    let store = setup();
    let cals = [calendar("a"), calendar("b")];
    assert!(store.replace_calendars(ACC, &cals).unwrap());
    assert!(!store.replace_calendars(ACC, &cals).unwrap());
    // Reordering the slice is NOT a change — comparison is by id.
    assert!(!store
        .replace_calendars(ACC, &[calendar("b"), calendar("a")])
        .unwrap());

    let lists = [task_list("x")];
    assert!(store.replace_task_lists(ACC, &lists).unwrap());
    assert!(!store.replace_task_lists(ACC, &lists).unwrap());

    let books = [contact_list("z")];
    assert!(store.replace_contact_lists(ACC, &books).unwrap());
    assert!(!store.replace_contact_lists(ACC, &books).unwrap());
}

#[test]
fn empty_tasks_delta_reports_unchanged() {
    let store = setup();
    store.replace_list_tasks(ACC, LIST, &[task("t1")]).unwrap();
    let nothing = Delta {
        changes: Vec::new(),
        deletions: Vec::new(),
        new_token: Some("cursor-9".into()),
    };
    let changed = store.apply_tasks_delta_if_current(ACC, LIST, &nothing, 0);
    assert_eq!(changed.unwrap(), Some(false));
}

// ── Full-resync preservation of unfetched resources ──────────────────

/// A fake calendar adapter whose delta reports a FULL RESYNC that could
/// not fetch some enumerated resources (`unfetched`) — the CalDAV
/// partial-multiget shape. The host must preserve those resources'
/// previously cached rows instead of dropping them with the replace.
struct PartialBootstrapAdapter {
    changes: Vec<Event>,
    unfetched: Vec<String>,
}

#[async_trait]
impl cal_core::CalendarFeature for PartialBootstrapAdapter {
    async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        Ok(vec![])
    }
    async fn get_events(
        &self,
        _calendar_id: &str,
        _range: DateRange,
    ) -> cal_core::Result<Vec<Event>> {
        unreachable!("delta path is used")
    }
    async fn get_events_delta(
        &self,
        _calendar_id: &str,
        _range: DateRange,
        since_token: Option<&str>,
    ) -> cal_core::Result<cal_core::ChangeSet<Event>> {
        Ok(cal_core::ChangeSet {
            changes: self.changes.clone(),
            // The first read is a full one; once it holds a token, the
            // adapter answers with a delta, as a real one would.
            full_resync: since_token.is_none(),
            complete: true,
            unfetched: self.unfetched.clone(),
            new_token: Some("token".into()),
            ..Default::default()
        })
    }
    async fn create_event(
        &self,
        _calendar_id: &str,
        _event: cal_core::NewEvent,
    ) -> cal_core::Result<Event> {
        unreachable!()
    }
    async fn update_event(&self, _event: Event) -> cal_core::Result<Event> {
        unreachable!()
    }
    async fn delete_event(
        &self,
        _event_id: &cal_core::ItemRef,
        _send_cancellations: bool,
    ) -> cal_core::Result<()> {
        unreachable!()
    }
    async fn get_free_busy(
        &self,
        _emails: &[&str],
        _range: DateRange,
    ) -> cal_core::Result<Vec<cal_core::FreeBusy>> {
        unreachable!()
    }
    async fn add_event_exdate(
        &self,
        _event_id: &cal_core::ItemRef,
        _date: chrono::DateTime<chrono::Utc>,
        _send_cancellations: bool,
    ) -> cal_core::Result<()> {
        unreachable!()
    }
}

#[tokio::test]
async fn full_resync_preserves_unfetched_resources() {
    let store = setup();
    // Warm snapshot: two resources (CalDAV-style `href|uid` ids, so the
    // native id is the href).
    let kept = event("hrefA|uid-a", 8, 9);
    let refreshed = event("hrefB|uid-b", 10, 11);
    store
        .replace_calendar_events(ACC, CAL, wide(), &[kept.clone(), refreshed.clone()])
        .unwrap();

    // Re-bootstrap: the server refused hrefA this time; the full set only
    // carries an UPDATED hrefB.
    let mut updated = event("hrefB|uid-b", 10, 12);
    updated.title = "Updated".into();
    let adapter = PartialBootstrapAdapter {
        changes: vec![updated.clone()],
        unfetched: vec!["hrefA".into()],
    };
    let changed = super::swr::refresh_events(&store, &adapter, ACC, CAL, wide())
        .await
        .unwrap();
    assert!(changed, "the update to hrefB is a real change");

    let events = store.read_events(ACC, CAL, wide()).unwrap();
    let mut ids: Vec<&str> = events.iter().map(|e| e.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(
        ids,
        vec!["hrefA|uid-a", "hrefB|uid-b"],
        "the unfetched resource's cached row survives the full replace"
    );
    let b = events.iter().find(|e| e.id == "hrefB|uid-b").unwrap();
    assert_eq!(b.title, "Updated");
}

#[test]
fn read_events_by_native_matches_the_native_column() {
    let store = setup();
    store
        .replace_calendar_events(
            ACC,
            CAL,
            wide(),
            &[event("hrefA|uid-a", 8, 9), event("hrefB|uid-b", 10, 11)],
        )
        .unwrap();
    let rows = store
        .read_events_by_native(ACC, CAL, &["hrefA".into()])
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "hrefA|uid-a");
}

// ── Range-scoped replace (no-delta adapters) ─────────────────────────

#[test]
fn in_range_replace_keeps_rows_outside_the_fetched_range() {
    let store = setup();
    // Warm cache: morning + afternoon events over the whole day.
    store
        .replace_calendar_events(ACC, CAL, wide(), &[event("m", 8, 9), event("a", 14, 15)])
        .unwrap();

    // A view-sized refresh over the morning half replaces only that swath.
    let mut renamed = event("m", 8, 10);
    renamed.title = "Extended".into();
    let changed = store
        .replace_calendar_events_in_range(ACC, CAL, range(6, 12), &[renamed])
        .unwrap();
    assert!(changed);

    let events = store.read_events(ACC, CAL, wide()).unwrap();
    let mut ids: Vec<&str> = events.iter().map(|e| e.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(
        ids,
        vec!["a", "m"],
        "afternoon row survives the morning refresh"
    );
    // Window is the union (the fetched range touches/overlaps the wide one).
    let (ws, we) = event_window(&store, ACC, CAL).unwrap();
    assert_eq!(ws, wide().start);
    assert_eq!(we, wide().end);
}

#[test]
fn in_range_replace_reports_unchanged_for_identical_rows() {
    let store = setup();
    store
        .replace_calendar_events(ACC, CAL, wide(), &[event("m", 8, 9), event("a", 14, 15)])
        .unwrap();
    assert!(!store
        .replace_calendar_events_in_range(ACC, CAL, range(6, 12), &[event("m", 8, 9)])
        .unwrap());
}

#[test]
fn in_range_replace_disjoint_window_records_only_the_fetched_range() {
    let store = setup();
    // Existing window: morning only.
    store
        .replace_calendar_events(ACC, CAL, range(6, 8), &[])
        .unwrap();
    // Disjoint fetch (afternoon) — union across the gap would fabricate
    // coverage of the 8–14h hole, so only the fetched range is recorded.
    store
        .replace_calendar_events_in_range(ACC, CAL, range(14, 18), &[event("a", 14, 15)])
        .unwrap();
    let (ws, we) = event_window(&store, ACC, CAL).unwrap();
    assert_eq!(ws, range(14, 18).start);
    assert_eq!(we, range(14, 18).end);
}

// ── Listing prune ────────────────────────────────────────────────────

#[test]
fn dropping_a_calendar_from_the_listing_prunes_its_cached_events() {
    let store = setup();
    store
        .replace_calendars(ACC, &[calendar(CAL), calendar("other")])
        .unwrap();
    store
        .replace_calendar_events(ACC, CAL, wide(), &[event("e1", 8, 9)])
        .unwrap();
    store
        .replace_calendar_events(ACC, "other", wide(), &[event("o1", 10, 11)])
        .unwrap();

    // The provider no longer lists CAL — an authoritative removal.
    store.replace_calendars(ACC, &[calendar("other")]).unwrap();

    assert!(
        store.read_events(ACC, CAL, wide()).unwrap().is_empty(),
        "dropped calendar's event rows pruned"
    );
    assert!(
        store
            .get_sync_state(ACC, SyncScope::Events, CAL)
            .unwrap()
            .is_none(),
        "dropped calendar's sync state pruned"
    );
    assert_eq!(
        store.read_events(ACC, "other", wide()).unwrap().len(),
        1,
        "surviving calendar untouched"
    );
}

#[test]
fn dropping_a_task_list_prunes_tasks_and_sections() {
    let store = setup();
    store.replace_task_lists(ACC, &[task_list(LIST)]).unwrap();
    store.replace_list_tasks(ACC, LIST, &[task("t1")]).unwrap();
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();

    store.replace_task_lists(ACC, &[]).unwrap();

    assert!(store.read_tasks(ACC, LIST).unwrap().is_empty());
    assert!(store.read_sections(ACC, LIST).unwrap().is_empty());
}

/// The rows of a list go with it, also where the listing before did not name it:
/// a read that was under way when the list went writes them back.
#[test]
fn a_listing_leaves_nothing_of_what_it_does_not_name() {
    let store = setup();
    store.replace_task_lists(ACC, &[task_list("kept")]).unwrap();
    for list in [LIST, "kept"] {
        store.replace_list_tasks(ACC, list, &[task(list)]).unwrap();
    }
    store.replace_task_lists(ACC, &[task_list("kept")]).unwrap();
    assert!(store.read_tasks(ACC, LIST).unwrap().is_empty());
    let state = |list: &str| store.get_sync_state(ACC, SyncScope::Tasks, list).unwrap();
    assert!(state(LIST).is_none());
    assert_eq!(store.read_tasks(ACC, "kept").unwrap().len(), 1);
    assert!(state("kept").is_some());
}

/// What an adapter read is not kept once another one is there, whatever the read
/// was of.
#[test]
fn a_read_of_the_adapter_before_is_not_written() {
    let store = setup();
    let generation = |scope, container: &str| store.refresh_generation(ACC, scope, container);
    let tasks = generation(SyncScope::Tasks, LIST);
    let events = generation(SyncScope::Events, CAL);
    let of_another = store.refresh_generation("acc-2", SyncScope::Tasks, LIST);
    store.adapter_replaced(ACC, false);
    let kept = store.replace_list_tasks_if_current(ACC, LIST, &[task("t1")], tasks);
    assert_eq!(kept.unwrap(), None);
    assert_ne!(generation(SyncScope::Events, CAL), events);
    assert_eq!(
        store.refresh_generation("acc-2", SyncScope::Tasks, LIST),
        of_another
    );
    let now = generation(SyncScope::Tasks, LIST);
    let kept = store.replace_list_tasks_if_current(ACC, LIST, &[task("t1")], now);
    assert_eq!(kept.unwrap(), Some(true));

    // Nor does it fail for the one there is now.
    let failed = |generation| {
        let err = cal_core::Error::Authentication("401".into());
        let attempt = Attempt::Read { generation };
        store
            .mark_failure(ACC, SyncScope::Tasks, LIST, &err, attempt)
            .unwrap();
        let state = store.get_sync_state(ACC, SyncScope::Tasks, LIST).unwrap();
        state.unwrap().last_error.is_some()
    };
    store.invalidate(ACC, SyncScope::Tasks, LIST).unwrap();
    assert!(!failed(tasks));
    assert!(failed(now), "this app only changed the list meanwhile");

    // The same server's rows stay, another one's do not.
    store.adapter_replaced(ACC, false);
    assert_eq!(store.read_tasks(ACC, LIST).unwrap().len(), 1);
    store.adapter_replaced(ACC, true);
    assert!(store.read_tasks(ACC, LIST).unwrap().is_empty());
}

// ── Forced rewrite after a sync-state reset ──────────────────────────

#[test]
fn identical_replace_after_reset_rewrites_rows() {
    let store = setup();
    let events = [event("e1", 8, 9)];
    store
        .replace_calendar_events(ACC, CAL, wide(), &events)
        .unwrap();
    let stamp_before: String = store
        .db
        .with_conn(|c| {
            c.query_row(
                "SELECT cached_at FROM cache_events WHERE id = 'e1'",
                [],
                |r| r.get(0),
            )
        })
        .unwrap();

    // A generation reset / re-sync-from-scratch NULLs the freshness; the
    // next full fetch must REWRITE even byte-identical rows so payload-
    // derived columns are recomputed with current code…
    store.reset_account_sync(ACC).unwrap();
    // cached_at is millisecond-precision — make sure the rewrite lands on a
    // distinct stamp even on a fast machine.
    std::thread::sleep(std::time::Duration::from_millis(3));
    let changed = store
        .replace_calendar_events(ACC, CAL, wide(), &events)
        .unwrap();
    assert!(
        !changed,
        "…while still reporting unchanged content to the UI"
    );
    let stamp_after: String = store
        .db
        .with_conn(|c| {
            c.query_row(
                "SELECT cached_at FROM cache_events WHERE id = 'e1'",
                [],
                |r| r.get(0),
            )
        })
        .unwrap();
    assert_ne!(stamp_before, stamp_after, "row was physically rewritten");
}

// ── Per-account refresh-error surface ────────────────────────────────

#[test]
fn refresh_errors_groups_per_account_and_resolves_names() {
    let store = setup();
    // A listed calendar whose events refresh failed → named entry.
    store.replace_calendars(ACC, &[calendar(CAL)]).unwrap();
    store
        .mark_error(ACC, SyncScope::Events, CAL, "HTTP 401 Unauthorized", false)
        .unwrap();
    // A task list the listing does NOT know → unnamed entry, non-auth.
    store
        .mark_error(
            ACC,
            SyncScope::Tasks,
            "list-unknown",
            "connection timed out",
            true,
        )
        .unwrap();

    // A SECOND account failing independently → its own group, and its
    // non-auth error must not inherit the first account's auth flag.
    store
        .db
        .with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES ('acc-2', 'caldav', 'Home', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
        })
        .unwrap();
    store
        .mark_error("acc-2", SyncScope::Contacts, "", "connection reset", true)
        .unwrap();

    let errors = store.refresh_errors().unwrap();
    assert_eq!(errors.len(), 2, "one group per failing account");
    let acc = errors.iter().find(|a| a.account_id == ACC).unwrap();
    assert!(acc.auth_suspected, "401 counts as auth-shaped");
    assert_eq!(acc.errors.len(), 2);
    let events_err = acc.errors.iter().find(|e| e.scope == "events").unwrap();
    assert_eq!(events_err.container_name.as_deref(), Some("Cal cal-1"));
    let tasks_err = acc.errors.iter().find(|e| e.scope == "tasks").unwrap();
    assert!(tasks_err.container_name.is_none());
    let other = errors.iter().find(|a| a.account_id == "acc-2").unwrap();
    assert!(
        !other.auth_suspected,
        "auth flag must not leak across accounts"
    );
    assert_eq!(other.errors.len(), 1);
}

#[test]
fn refresh_errors_prefer_the_rename_override() {
    let store = setup();
    store.replace_calendars(ACC, &[calendar(CAL)]).unwrap();
    store
        .db
        .with_conn(|c| {
            c.execute(
                "INSERT INTO container_name_overrides (container_id, kind, name, updated_at)
                 VALUES (?1, 'calendar', 'Arbeit', '2026-01-01T00:00:00Z')",
                rusqlite::params![CAL],
            )
        })
        .unwrap();
    store
        .mark_error(ACC, SyncScope::Events, CAL, "HTTP 401 Unauthorized", false)
        .unwrap();

    let errors = store.refresh_errors().unwrap();
    let err = &errors[0].errors[0];
    assert_eq!(
        err.container_name.as_deref(),
        Some("Arbeit"),
        "the error surface must use the same name as every other surface"
    );
}

#[test]
fn refresh_errors_skip_containers_dropped_from_the_listing() {
    let store = setup();
    // Non-empty calendar listing that does NOT contain "cal-gone": the
    // container was deleted server-side; a refresh against a stale
    // persisted selection re-created its sync-state row. Without the
    // orphan filter this would be a permanent unnamed warning.
    store.replace_calendars(ACC, &[calendar(CAL)]).unwrap();
    store
        .mark_error(
            ACC,
            SyncScope::Events,
            "cal-gone",
            "HTTP 404 Not Found",
            true,
        )
        .unwrap();
    assert!(
        store.refresh_errors().unwrap().is_empty(),
        "orphaned container rows must not surface"
    );

    // But with a COLD (empty) listing the same row must surface — the
    // listing has no authority yet (it may itself be what is failing).
    store
        .mark_error(
            ACC,
            SyncScope::Tasks,
            "list-cold",
            "connection timed out",
            true,
        )
        .unwrap();
    let errors = store.refresh_errors().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].errors[0].container_id, "list-cold");
}

#[test]
fn refresh_errors_skip_containers_after_the_listing_emptied() {
    let store = setup();
    // The account's ONLY calendar is deleted server-side: a successful
    // listing pass replaces the listing with the EMPTY set. A refresh
    // against a stale persisted selection then 404s and re-creates the
    // sync-state row. Empty + succeeded-at-least-once = authoritative,
    // so the orphan must not surface (it could never clear).
    store.replace_calendars(ACC, &[calendar(CAL)]).unwrap();
    store.replace_calendars(ACC, &[]).unwrap();
    store
        .mark_error(ACC, SyncScope::Events, CAL, "HTTP 404 Not Found", true)
        .unwrap();
    assert!(
        store.refresh_errors().unwrap().is_empty(),
        "authoritatively-empty listing must orphan the row"
    );
}

#[test]
fn refresh_errors_clear_after_a_successful_write() {
    let store = setup();
    store
        .mark_error(ACC, SyncScope::Tasks, LIST, "boom", true)
        .unwrap();
    assert_eq!(store.refresh_errors().unwrap().len(), 1);
    // Any successful replace clears last_error for the container.
    store.replace_list_tasks(ACC, LIST, &[task("t1")]).unwrap();
    assert!(store.refresh_errors().unwrap().is_empty());
}

#[test]
fn refresh_errors_confirm_non_auth_over_two_attempts() {
    let store = setup();
    // One non-auth (network) failure is UNCONFIRMED — a cold-start blip
    // heals on its next attempt, so it must not surface yet.
    store
        .mark_error(ACC, SyncScope::Tasks, LIST, "connection timed out", false)
        .unwrap();
    assert!(
        store.refresh_errors().unwrap().is_empty(),
        "a single non-auth failure is an unconfirmed blip"
    );
    // A second consecutive failure confirms the outage.
    store
        .mark_error(ACC, SyncScope::Tasks, LIST, "connection timed out", false)
        .unwrap();
    assert_eq!(
        store.refresh_errors().unwrap().len(),
        1,
        "a second consecutive failure confirms the error"
    );
}

#[test]
fn refresh_errors_surface_auth_on_the_first_attempt() {
    let store = setup();
    // Auth-shaped failures never self-heal, so they surface at once —
    // no confirming second attempt.
    store
        .mark_error(ACC, SyncScope::Tasks, LIST, "HTTP 401 Unauthorized", false)
        .unwrap();
    let errors = store.refresh_errors().unwrap();
    assert_eq!(
        errors.len(),
        1,
        "an auth failure surfaces on the first attempt"
    );
    assert!(errors[0].auth_suspected);
}

#[test]
fn refresh_errors_forced_floors_an_existing_reset_row() {
    let store = setup();
    // A container that failed, was healed (counter reset to 0 on the
    // existing row), then a FORCED (manual) failure lands: the ON-CONFLICT
    // floor must lift it straight to the threshold so the manual refresh's
    // result shows at once — not sit at 1 waiting for another attempt.
    store
        .mark_error(ACC, SyncScope::Tasks, LIST, "boom", false)
        .unwrap();
    store.replace_list_tasks(ACC, LIST, &[task("t1")]).unwrap();
    assert!(store.refresh_errors().unwrap().is_empty());
    store
        .mark_error(ACC, SyncScope::Tasks, LIST, "boom", true)
        .unwrap();
    assert_eq!(
        store.refresh_errors().unwrap().len(),
        1,
        "a forced failure on a reset row surfaces immediately (ON-CONFLICT floor)"
    );
}

#[test]
fn refresh_errors_surface_forced_on_the_first_attempt() {
    let store = setup();
    // A user-forced pass (manual refresh) floors the counter at the
    // threshold, so its result shows immediately.
    store
        .mark_error(ACC, SyncScope::Tasks, LIST, "connection timed out", true)
        .unwrap();
    assert_eq!(
        store.refresh_errors().unwrap().len(),
        1,
        "a forced (manual-refresh) failure surfaces immediately"
    );
}

#[test]
fn refresh_errors_success_resets_the_confirmation() {
    let store = setup();
    // Confirm an error (two consecutive failures), then heal it.
    for _ in 0..2 {
        store
            .mark_error(ACC, SyncScope::Tasks, LIST, "boom", false)
            .unwrap();
    }
    assert_eq!(store.refresh_errors().unwrap().len(), 1);
    store.replace_list_tasks(ACC, LIST, &[task("t1")]).unwrap();
    assert!(store.refresh_errors().unwrap().is_empty());
    // The reset must ZERO the counter, not leave it at 2: a single fresh
    // failure is again unconfirmed and must not surface.
    store
        .mark_error(ACC, SyncScope::Tasks, LIST, "boom", false)
        .unwrap();
    assert!(
        store.refresh_errors().unwrap().is_empty(),
        "a success must reset the failure count, forcing re-confirmation"
    );
}

#[test]
fn auth_shaped_heuristic() {
    assert!(super::is_auth_shaped("HTTP 401 Unauthorized"));
    assert!(super::is_auth_shaped("server said: invalid credentials"));
    assert!(super::is_auth_shaped("403 Forbidden"));
    // Revoked OAuth grant: the token endpoint's HTTP 400 body embedded in
    // a protocol error — the shape builtin-oauth adapters and older plugin
    // builds record — and as Google and Graph report it now.
    assert!(super::is_auth_shaped(
        "protocol error: Google HTTP 400: {\"error\":\"invalid_grant\",\
         \"error_description\":\"Token has been expired or revoked.\"}"
    ));
    assert!(super::is_auth_shaped(
        "authentication failed: token refresh refused (HTTP 400): {\"error\":\"invalid_grant\"}"
    ));
    assert!(!super::is_auth_shaped("connection reset by peer"));
    assert!(!super::is_auth_shaped("timeout after 30s"));
}

#[test]
fn a_listing_change_names_what_stayed_went_and_came() {
    // After a phone move this is how the log tells whether the OS kept its
    // container ids: a new id for an old calendar is one dropped, one added.
    let old = vec![
        "cal-a".to_string(),
        "cal-b".to_string(),
        "cal-c".to_string(),
    ];
    let delta = listing_delta(&old, ["cal-c", "cal-d", "cal-a"].into_iter());
    assert_eq!(
        delta,
        ListingDelta {
            kept: 2,
            dropped: vec!["cal-b".to_string()],
            added: vec!["cal-d".to_string()],
        }
    );
    let same = listing_delta(&old, old.iter().map(String::as_str));
    assert_eq!((same.kept, same.dropped.len(), same.added.len()), (3, 0, 0));
}

/// Everything `run` logged at info level or above, as text.
pub(crate) fn logged(run: impl FnOnce()) -> String {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);
    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let sink = Sink::default();
    let writer = sink.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, run);
    let bytes = sink.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn a_listing_that_recovers_unchanged_says_so_once() {
    // After a phone move the cache still holds the old phone's listing, and
    // when the OS kept its ids the first success lists exactly that. Without
    // a line for it, "ids kept" read the same as "never succeeded".
    let store = setup();
    let cals = vec![calendar("cal-a"), calendar("cal-b")];
    store.replace_calendars(ACC, &cals).unwrap();
    store
        .mark_error(
            ACC,
            SyncScope::Calendars,
            "",
            "EventKit catalog empty",
            true,
        )
        .unwrap();

    let recovered = logged(|| {
        store.replace_calendars(ACC, &cals).unwrap();
    });
    assert!(
        recovered.contains("container listing recovered unchanged") && recovered.contains("kept=2"),
        "{recovered}"
    );

    let again = logged(|| {
        store.replace_calendars(ACC, &cals).unwrap();
    });
    assert!(!again.contains("container listing"), "{again}");
}

fn withheld(detail: &str) -> cal_core::Error {
    cal_core::Error::AccessNotGranted(detail.to_string())
}

#[test]
fn a_withheld_os_grant_is_one_fact_per_family_and_never_a_login_problem() {
    // Toni's phone after the move: every calendar and every list failed
    // with the same withheld grant, and the surface listed 13 ids. The text
    // here even carries "403", which the old heuristic read as a login.
    let store = setup();
    for cal in ["cal-a", "cal-b"] {
        store
            .mark_failure(
                ACC,
                SyncScope::Events,
                cal,
                &withheld("calendars 1403ABCD: Denied"),
                Attempt::Read { generation: 0 },
            )
            .unwrap();
    }
    store
        .mark_failure(
            ACC,
            SyncScope::Tasks,
            LIST,
            &withheld("reminders: Denied"),
            Attempt::Read { generation: 0 },
        )
        .unwrap();

    let errors = store.refresh_errors().unwrap();
    assert_eq!(errors.len(), 1);
    let acc = &errors[0];
    assert!(acc.no_access);
    assert!(!acc.auth_suspected, "a withheld grant is no login problem");
    assert_eq!(acc.cause, RefreshCause::Access);
    assert_eq!(acc.rank, RefreshCause::Access.rank());
    let shown: Vec<(&str, &str)> = acc
        .errors
        .iter()
        .map(|e| (e.scope.as_str(), e.container_id.as_str()))
        .collect();
    assert_eq!(shown, vec![("calendars", ""), ("task_lists", "")]);
}

/// A plugin's error that carries facts reads by them and by its kind: a
/// refused token (a read refusal under auth) is a login problem, an access
/// refusal under any kind a withheld grant.
#[test]
fn a_carried_error_reads_as_its_refusal_and_its_kind_say() {
    let token = cal_core::Error::read_refused(
        cal_core::ErrorClass::Auth,
        cal_core::ReadRefusal::TokenRefused,
        "tasks:read",
    );
    assert!(matches!(token, cal_core::Error::Write(_)), "{token:?}");
    assert_eq!(super::failure_kind(&token), Some(super::FAILURE_AUTH));
    let access = cal_core::Error::refused(
        cal_core::ErrorClass::Auth,
        cal_core::WriteRefusal::AccessNotGranted,
        "calendars",
    );
    assert!(matches!(access, cal_core::Error::Write(_)), "{access:?}");
    assert_eq!(super::failure_kind(&access), Some(super::FAILURE_ACCESS));
}

fn busy() -> cal_core::Error {
    cal_core::Error::provider_busy(
        cal_core::BusyDetail::RateLimit,
        cal_core::BusyReach::Account,
    )
}

/// How many failures the row of `scope`/`container` has counted.
fn counted(store: &CacheStore, scope: SyncScope, container: &str) -> i64 {
    store
        .db
        .with_read_conn(|c| {
            c.query_row(
                "SELECT consecutive_failures FROM cache_sync_state
                 WHERE account_id = ?1 AND scope = ?2 AND container_id = ?3",
                params![ACC, scope.as_str(), container],
                |r| r.get(0),
            )
        })
        .unwrap()
}

/// A read's busy failure never counts toward the warning (decision 271):
/// reads come with every view, and the warm pass decides.
#[test]
fn a_busy_read_never_counts_toward_the_warning() {
    let store = setup();
    for _ in 0..3 {
        store
            .mark_failure(
                ACC,
                SyncScope::Events,
                CAL,
                &busy(),
                Attempt::Read { generation: 0 },
            )
            .unwrap();
    }
    assert_eq!(counted(&store, SyncScope::Events, CAL), 0);
    assert!(store.refresh_errors().unwrap().is_empty());
}

/// Automatic rounds count toward the warning, but rounds less than a minute
/// apart count once (Toni, 2026-10-23): one opening of the phone starts two
/// or three. Two rounds a minute apart show it; any failure kind.
#[test]
fn automatic_rounds_under_a_minute_apart_count_once() {
    for err in [busy, || cal_core::Error::Network("down".into())] {
        let store = setup();
        let round = || {
            store
                .mark_failure(
                    ACC,
                    SyncScope::Events,
                    CAL,
                    &err(),
                    Attempt::Background { generation: 0 },
                )
                .unwrap()
        };
        round();
        round();
        round();
        assert_eq!(counted(&store, SyncScope::Events, CAL), 1);
        assert!(store.refresh_errors().unwrap().is_empty());
        store.age_counted_round(ACC, SyncScope::Events, CAL);
        round();
        assert_eq!(counted(&store, SyncScope::Events, CAL), 2);
        assert_eq!(store.refresh_errors().unwrap().len(), 1);
    }
}

/// A round someone started shows a busy provider at once.
#[test]
fn a_forced_busy_round_shows_at_once() {
    let store = setup();
    store
        .mark_failure(
            ACC,
            SyncScope::Events,
            CAL,
            &busy(),
            Attempt::Forced { generation: 0 },
        )
        .unwrap();
    assert_eq!(store.refresh_errors().unwrap().len(), 1);
}

/// A read claimed before Aperio's own write whose busy answer comes after a
/// newer read's never lifts the newer pause, nor forgets what it noted
/// (decision 271).
#[test]
fn an_older_reads_busy_answer_keeps_the_newer_pause() {
    let store = setup();
    let week = DateRange::new(
        chrono::Utc.with_ymd_and_hms(2026, 6, 15, 0, 0, 0).unwrap(),
        chrono::Utc.with_ymd_and_hms(2026, 6, 22, 0, 0, 0).unwrap(),
    );
    // Aperio's own write moves the calendar to generation 1.
    store.invalidate(ACC, SyncScope::Events, "cal-1").unwrap();
    let now = store.refresh_generation(ACC, SyncScope::Events, "cal-1");
    assert!(now > 0);
    // The newer read, claimed at it, meets the busy provider for a week.
    store
        .mark_failure(
            ACC,
            SyncScope::Events,
            "cal-1",
            &busy(),
            Attempt::Read { generation: now },
        )
        .unwrap();
    store.note_uncovered_busy(ACC, SyncScope::Events, "cal-1", now, week);
    assert!(store.busy_paused(ACC, SyncScope::Events, "cal-1"));
    assert!(!store.ask_uncovered(ACC, SyncScope::Events, "cal-1", week));
    // The older read's busy answer comes last.
    store
        .mark_failure(
            ACC,
            SyncScope::Events,
            "cal-1",
            &busy(),
            Attempt::Read {
                generation: now - 1,
            },
        )
        .unwrap();
    assert!(store.busy_paused(ACC, SyncScope::Events, "cal-1"));
    assert!(!store.ask_uncovered(ACC, SyncScope::Events, "cal-1", week));
}

/// The busy pause ends on a success, on another kind of failure and on
/// Aperio's own write, and outlives a restart.
#[test]
fn the_busy_pause_ends_and_outlives_a_restart() {
    let store = setup();
    store
        .mark_failure(
            ACC,
            SyncScope::Calendars,
            "",
            &busy(),
            Attempt::Read { generation: 0 },
        )
        .unwrap();
    assert!(store.busy_paused(ACC, SyncScope::Calendars, ""));
    // A restart: a new store on the same database.
    let restarted = CacheStore::new(store.db.clone());
    assert!(restarted.busy_paused(ACC, SyncScope::Calendars, ""));
    // Another kind of failure lifts it.
    store
        .mark_failure(
            ACC,
            SyncScope::Calendars,
            "",
            &cal_core::Error::Network("down".into()),
            Attempt::Read { generation: 0 },
        )
        .unwrap();
    assert!(!store.busy_paused(ACC, SyncScope::Calendars, ""));
    // Busy again, then a success.
    store
        .mark_failure(
            ACC,
            SyncScope::Calendars,
            "",
            &busy(),
            Attempt::Read { generation: 0 },
        )
        .unwrap();
    assert!(store.busy_paused(ACC, SyncScope::Calendars, ""));
    store.replace_calendars(ACC, &[]).unwrap();
    assert!(!store.busy_paused(ACC, SyncScope::Calendars, ""));
    // Busy again, then Aperio's own write.
    store
        .mark_failure(
            ACC,
            SyncScope::Calendars,
            "",
            &busy(),
            Attempt::Read { generation: 0 },
        )
        .unwrap();
    store.invalidate(ACC, SyncScope::Calendars, "").unwrap();
    assert!(!store.busy_paused(ACC, SyncScope::Calendars, ""));
}

/// An account leads with the most severe of its rows: access before auth
/// before a busy provider before anything else (decisions 181, 272).
#[test]
fn an_account_ranks_busy_between_other_and_auth() {
    let lead = |rows: &[(&str, cal_core::Error)]| {
        let store = setup();
        for (cal, err) in rows {
            store
                .mark_failure(
                    ACC,
                    SyncScope::Events,
                    cal,
                    err,
                    Attempt::Forced { generation: 0 },
                )
                .unwrap();
        }
        let errors = store.refresh_errors().unwrap();
        (errors[0].cause, errors[0].rank)
    };
    let other = || cal_core::Error::Network("down".into());
    let auth = || cal_core::Error::Authentication("refused".into());
    assert_eq!(
        lead(&[("a", other()), ("b", busy())]),
        (RefreshCause::Busy, 1)
    );
    assert_eq!(
        lead(&[("a", busy()), ("b", auth())]),
        (RefreshCause::Auth, 2)
    );
    assert_eq!(lead(&[("a", other())]), (RefreshCause::Other, 0));
    assert_eq!(RefreshCause::Access.rank(), 3);
}

/// A busy row never reads as a login problem, even when its text holds
/// "403": its kind is busy, and the kind decides.
#[test]
fn a_busy_row_never_reads_as_a_login_problem() {
    let store = setup();
    // A plugin's busy answer that names no word of its own, its detail as
    // the provider said it.
    let busy = cal_core::Error::from(cal_core::WriteError {
        refusal: Some(cal_core::WriteRefusal::ProviderBusy),
        ..cal_core::WriteError::new(cal_core::ErrorClass::Forbidden, "user-rate-limit (403)")
    });
    assert_eq!(busy.message(), "provider-busy: user-rate-limit (403)");
    store
        .mark_failure(
            ACC,
            SyncScope::Events,
            CAL,
            &busy,
            Attempt::Forced { generation: 0 },
        )
        .unwrap();
    let errors = store.refresh_errors().unwrap();
    assert_eq!(errors.len(), 1);
    assert!(!errors[0].auth_suspected, "{errors:?}");
}

#[test]
fn an_account_leads_with_its_most_severe_row() {
    // A network failure on the calendar listing, listed FIRST, and a withheld
    // task-list listing after it: the account leads with the grant (decision
    // 181), whatever order the rows come in, and each row keeps its own
    // cause for the lines that list them.
    let store = setup();
    store
        .mark_failure(
            ACC,
            SyncScope::Calendars,
            "",
            &cal_core::Error::Network("down".into()),
            Attempt::Forced { generation: 0 },
        )
        .unwrap();
    store
        .mark_failure(
            ACC,
            SyncScope::Tasks,
            LIST,
            &withheld("reminders: Denied"),
            Attempt::Read { generation: 0 },
        )
        .unwrap();
    let errors = store.refresh_errors().unwrap();
    let acc = &errors[0];
    assert_eq!(acc.cause, RefreshCause::Access);
    assert_eq!(acc.rank, RefreshCause::Access.rank());
    let causes: Vec<(&str, RefreshCause)> = acc
        .errors
        .iter()
        .map(|e| (e.scope.as_str(), e.cause))
        .collect();
    assert_eq!(
        causes,
        vec![
            ("calendars", RefreshCause::Other),
            ("task_lists", RefreshCause::Access)
        ]
    );
}

#[test]
fn a_withheld_family_hides_its_older_container_errors_too() {
    // The upgrade: Toni's phone carries container rows from before
    // migration 46, with no kind and the old text ("permission denied"
    // reads as a login problem to the text heuristic). Once the listing is
    // withheld nothing writes them again, so the family has to hide them.
    let store = setup();
    for cal in ["cal-a", "cal-b"] {
        store
            .mark_error(
                ACC,
                SyncScope::Events,
                cal,
                "device calendar permission denied",
                true,
            )
            .unwrap();
    }
    store
        .mark_failure(
            ACC,
            SyncScope::Calendars,
            "",
            &withheld("calendars: Denied"),
            Attempt::Read { generation: 0 },
        )
        .unwrap();

    let errors = store.refresh_errors().unwrap();
    assert_eq!(errors.len(), 1);
    let acc = &errors[0];
    assert!(acc.no_access);
    assert!(
        !acc.auth_suspected,
        "the hidden rows' text says nothing now"
    );
    let shown: Vec<(&str, &str)> = acc
        .errors
        .iter()
        .map(|e| (e.scope.as_str(), e.container_id.as_str()))
        .collect();
    assert_eq!(shown, vec![("calendars", "")]);
}

#[test]
fn a_withheld_family_blocks_its_reads_until_the_listing_succeeds() {
    let store = setup();
    assert!(!store.access_withheld(ACC, SyncScope::Events));
    store
        .mark_failure(
            ACC,
            SyncScope::Events,
            CAL,
            &withheld("calendars: Denied"),
            Attempt::Read { generation: 0 },
        )
        .unwrap();
    assert!(store.access_withheld(ACC, SyncScope::Events));
    assert!(store.access_withheld(ACC, SyncScope::Calendars));
    assert!(
        !store.access_withheld(ACC, SyncScope::Tasks),
        "each family on its own"
    );
    // A grant: the warm pass lists the calendars again.
    store.replace_calendars(ACC, &[calendar(CAL)]).unwrap();
    assert!(!store.access_withheld(ACC, SyncScope::Events));
}

#[test]
fn another_failure_does_not_block_the_reads() {
    let store = setup();
    store
        .mark_failure(
            ACC,
            SyncScope::Calendars,
            "",
            &cal_core::Error::Network("down".into()),
            Attempt::Forced { generation: 0 },
        )
        .unwrap();
    assert!(!store.access_withheld(ACC, SyncScope::Events));
}

#[test]
fn a_failure_is_news_once() {
    let store = setup();
    let err = withheld("calendars: Denied");
    assert!(store
        .mark_failure(
            ACC,
            SyncScope::Events,
            CAL,
            &err,
            Attempt::Read { generation: 0 }
        )
        .unwrap());
    assert!(!store
        .mark_failure(
            ACC,
            SyncScope::Events,
            CAL,
            &err,
            Attempt::Read { generation: 0 }
        )
        .unwrap());
    let other = cal_core::Error::Network("down".into());
    assert!(store
        .mark_failure(
            ACC,
            SyncScope::Events,
            CAL,
            &other,
            Attempt::Read { generation: 0 }
        )
        .unwrap());
}

/// Only the wait the core carries as a fact stays out of a stored row
/// (stage 2-3g): words that merely spell one differ like any other words.
#[test]
fn a_spelled_wait_is_read_as_its_words() {
    let store = setup();
    let mark = |text: &str| {
        store
            .mark_failure(
                ACC,
                SyncScope::Events,
                CAL,
                &cal_core::Error::Network(text.into()),
                Attempt::Read { generation: 0 },
            )
            .unwrap()
    };
    assert!(mark("down wait=5"));
    assert!(mark("down wait=7"));
    assert!(!mark("down wait=7"));
}

#[test]
fn a_busy_provider_naming_another_wait_is_no_news() {
    let store = setup();
    let busy = |secs| {
        cal_core::Error::provider_busy_waiting(
            cal_core::BusyDetail::ServerBusy,
            cal_core::BusyReach::Account,
            Some(std::time::Duration::from_secs(secs)),
        )
    };
    let mark = |err: &cal_core::Error| {
        store
            .mark_failure(
                ACC,
                SyncScope::Events,
                CAL,
                err,
                Attempt::Read { generation: 0 },
            )
            .unwrap()
    };
    assert!(mark(&busy(30)));
    assert!(!mark(&busy(25)));
    // The row keeps the error without its wait (stage 2-3g).
    let stored = store
        .get_sync_state(ACC, SyncScope::Events, CAL)
        .unwrap()
        .unwrap()
        .last_error
        .unwrap();
    assert!(!stored.contains("wait="), "{stored}");
    assert_eq!(stored, busy(25).text_without_wait());
    assert!(!mark(&cal_core::Error::provider_busy_waiting(
        cal_core::BusyDetail::ServerBusy,
        cal_core::BusyReach::Account,
        None
    )));
    assert!(mark(&busy_otherwise()));
}

/// Busy for another reason than the rows before.
fn busy_otherwise() -> cal_core::Error {
    cal_core::Error::provider_busy_waiting(
        cal_core::BusyDetail::TooManyRequests,
        cal_core::BusyReach::Account,
        Some(std::time::Duration::from_secs(30)),
    )
}

#[test]
fn a_full_resync_keeps_the_last_success_of_an_address_book() {
    let store = setup();
    store
        .replace_list_contacts(ACC, LIST, &[contact("c1")])
        .unwrap();
    store.reset_account_sync(ACC).unwrap();
    store
        .mark_failure(
            ACC,
            SyncScope::Contacts,
            LIST,
            &cal_core::Error::Network("down".into()),
            Attempt::Forced { generation: 0 },
        )
        .unwrap();
    let errors = store.refresh_errors().unwrap();
    assert!(errors[0].errors[0].last_success_at.is_some());
}

#[test]
fn a_full_resync_keeps_the_last_success() {
    // "Re-sync" on a failing account used to make the surface say it had
    // never been updated successfully.
    let store = setup();
    store.replace_calendars(ACC, &[calendar(CAL)]).unwrap();
    store.reset_account_sync(ACC).unwrap();
    store
        .mark_failure(
            ACC,
            SyncScope::Calendars,
            "",
            &withheld("calendars: Denied"),
            Attempt::Forced { generation: 0 },
        )
        .unwrap();
    let errors = store.refresh_errors().unwrap();
    assert!(errors[0].errors[0].last_success_at.is_some());
}

// ── Families an account's adapter no longer serves (drop_unserved_caches) ──

/// A contacts adapter the tests below only register, never call.
struct RegisteredContacts;

#[async_trait]
impl cal_core::ContactsFeature for RegisteredContacts {
    async fn list_contact_lists(&self) -> cal_core::Result<Vec<ContactList>> {
        unreachable!("only registered")
    }
    async fn get_contacts(&self, _list_id: &str) -> cal_core::Result<Vec<Contact>> {
        unreachable!("only registered")
    }
    async fn search_contacts(&self, _query: &str) -> cal_core::Result<Vec<Contact>> {
        unreachable!("only registered")
    }
    async fn create_contact(
        &self,
        _list_id: &str,
        _contact: cal_core::NewContact,
    ) -> cal_core::Result<Contact> {
        unreachable!("only registered")
    }
    async fn update_contact(&self, _contact: Contact) -> cal_core::Result<Contact> {
        unreachable!("only registered")
    }
    async fn delete_contact(&self, _contact_id: &cal_core::ItemRef) -> cal_core::Result<()> {
        unreachable!("only registered")
    }
}

const BOOK: &str = "book-1";

fn bare_registry() -> crate::registry::AdapterRegistry {
    crate::registry::AdapterRegistry::new(
        Arc::new(plugin_core::PluginManager::new("0.1.0")),
        Arc::new(sync_engine::test_support::FakeSecrets::default()),
    )
}

/// Something cached in every family, a task-list error recorded the way a
/// failed listing records one, and a name the user gave the task list.
fn seed_every_family(store: &CacheStore) {
    store.replace_calendars(ACC, &[calendar(CAL)]).unwrap();
    store
        .replace_calendar_events(ACC, CAL, range(8, 18), &[event("e1", 8, 9)])
        .unwrap();
    store.replace_task_lists(ACC, &[task_list(LIST)]).unwrap();
    store.replace_list_tasks(ACC, LIST, &[task("t1")]).unwrap();
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    store
        .replace_contact_lists(ACC, &[contact_list(BOOK)])
        .unwrap();
    store
        .replace_list_contacts(ACC, BOOK, &[contact("c1")])
        .unwrap();
    store
        .mark_failure(
            ACC,
            SyncScope::TaskLists,
            "",
            &cal_core::Error::Network("down".into()),
            Attempt::Forced { generation: 0 },
        )
        .unwrap();
    store
        .db
        .with_conn(|c| {
            c.execute(
                "INSERT INTO container_name_overrides (container_id, kind, name, updated_at)
                 VALUES (?1, 'task_list', 'Mine', '2026-01-01T00:00:00Z')",
                params![LIST],
            )
        })
        .unwrap();
}

fn count(store: &CacheStore, sql: &str) -> i64 {
    store
        .db
        .with_conn(|c| c.query_row(sql, [], |r| r.get::<_, i64>(0)))
        .unwrap()
}

fn accounts_of(store: &CacheStore) -> Vec<crate::accounts::Account> {
    let shared = store.db.shared();
    crate::accounts::AccountsRepo::new(&shared).list().unwrap()
}

#[test]
fn an_adapter_that_stops_serving_tasks_loses_their_cache() {
    let store = setup();
    seed_every_family(&store);
    assert!(!store.refresh_errors().unwrap().is_empty(), "seeded error");
    // The account's adapter is loaded and serves calendars and contacts, but
    // no longer tasks: a new version of its plugin stopped declaring them.
    let registry = bare_registry();
    registry.register_host_adapter(
        ACC,
        Some(Arc::new(PartialBootstrapAdapter {
            changes: vec![],
            unfetched: vec![],
        })),
        None,
    );
    registry.register_host_contacts(ACC, Arc::new(RegisteredContacts));

    let dropped = super::drop_unserved_caches(&store, &registry, &accounts_of(&store)).unwrap();

    assert_eq!(dropped, 1, "only the task family");
    assert!(store.read_task_lists(ACC).unwrap().is_empty());
    assert!(store.read_tasks(ACC, LIST).unwrap().is_empty());
    assert!(store.read_sections(ACC, LIST).unwrap().is_empty());
    assert_eq!(
        count(&store, "SELECT COUNT(*) FROM cache_tasks_fts"),
        0,
        "no search hits"
    );
    assert_eq!(
        count(
            &store,
            "SELECT COUNT(*) FROM cache_sync_state
              WHERE scope IN ('task_lists', 'tasks', 'sections')"
        ),
        0,
        "no task sync state, tokens or errors"
    );
    assert!(
        store.refresh_errors().unwrap().is_empty(),
        "the old task error no longer names the account as failing"
    );
    // What the adapter still serves is untouched.
    assert_eq!(store.read_calendars(ACC).unwrap().len(), 1);
    assert_eq!(store.read_events(ACC, CAL, wide()).unwrap().len(), 1);
    assert_eq!(store.read_contacts(ACC, BOOK).unwrap().len(), 1);
    // What the user set is not cache.
    assert_eq!(
        count(&store, "SELECT COUNT(*) FROM container_name_overrides"),
        1,
        "the user's name for the list stays"
    );
    // Nothing left to drop on the next start.
    assert_eq!(
        super::drop_unserved_caches(&store, &registry, &accounts_of(&store)).unwrap(),
        0
    );
}

#[test]
fn an_account_without_its_adapter_keeps_its_cache() {
    let store = setup();
    seed_every_family(&store);
    // No adapter at all: its plugin is gone, switched off or not loading.
    let registry = bare_registry();

    let dropped = super::drop_unserved_caches(&store, &registry, &accounts_of(&store)).unwrap();

    assert_eq!(dropped, 0);
    assert_eq!(store.read_task_lists(ACC).unwrap().len(), 1);
    assert_eq!(store.read_tasks(ACC, LIST).unwrap().len(), 1);
    assert_eq!(store.read_calendars(ACC).unwrap().len(), 1);
    assert_eq!(store.read_contacts(ACC, BOOK).unwrap().len(), 1);
    assert!(!store.refresh_errors().unwrap().is_empty(), "error kept");
}

fn calendar_adapter() -> Arc<PartialBootstrapAdapter> {
    Arc::new(PartialBootstrapAdapter {
        changes: vec![],
        unfetched: vec![],
    })
}

fn tasks_adapter() -> Arc<SectionAdapter> {
    Arc::new(SectionAdapter {
        sections: vec![],
        calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    })
}

#[test]
fn an_adapter_that_stops_serving_calendars_loses_their_cache() {
    let store = setup();
    seed_every_family(&store);
    store
        .mark_failure(
            ACC,
            SyncScope::Events,
            CAL,
            &cal_core::Error::Network("down".into()),
            Attempt::Forced { generation: 0 },
        )
        .unwrap();
    assert!(count(&store, "SELECT COUNT(*) FROM cache_events_fts") > 0);
    let registry = bare_registry();
    registry.register_host_adapter(ACC, None, Some(tasks_adapter()));
    registry.register_host_contacts(ACC, Arc::new(RegisteredContacts));

    let dropped = super::drop_unserved_caches(&store, &registry, &accounts_of(&store)).unwrap();

    assert_eq!(dropped, 1, "only the calendar family");
    assert!(store.read_calendars(ACC).unwrap().is_empty());
    assert!(store.read_events(ACC, CAL, wide()).unwrap().is_empty());
    assert_eq!(
        count(&store, "SELECT COUNT(*) FROM cache_events"),
        0,
        "no event rows"
    );
    assert_eq!(
        count(&store, "SELECT COUNT(*) FROM cache_events_fts"),
        0,
        "no event search rows"
    );
    assert_eq!(
        count(
            &store,
            "SELECT COUNT(*) FROM cache_sync_state WHERE scope IN ('calendars', 'events')"
        ),
        0,
        "no calendar sync state"
    );
    assert_eq!(store.read_task_lists(ACC).unwrap().len(), 1);
    assert_eq!(store.read_tasks(ACC, LIST).unwrap().len(), 1);
    assert_eq!(store.read_contacts(ACC, BOOK).unwrap().len(), 1);
}

#[test]
fn an_adapter_that_stops_serving_contacts_loses_their_cache() {
    let store = setup();
    seed_every_family(&store);
    store
        .mark_failure(
            ACC,
            SyncScope::Contacts,
            BOOK,
            &cal_core::Error::Network("down".into()),
            Attempt::Forced { generation: 0 },
        )
        .unwrap();
    let registry = bare_registry();
    registry.register_host_adapter(ACC, Some(calendar_adapter()), Some(tasks_adapter()));

    let dropped = super::drop_unserved_caches(&store, &registry, &accounts_of(&store)).unwrap();

    assert_eq!(dropped, 1, "only the contact family");
    assert!(store.read_contacts(ACC, BOOK).unwrap().is_empty());
    assert!(store.read_contact_lists(ACC).unwrap().is_empty());
    assert_eq!(
        count(
            &store,
            "SELECT COUNT(*) FROM cache_sync_state WHERE scope IN ('contact_lists', 'contacts')"
        ),
        0,
        "no contact sync state"
    );
    assert_eq!(store.read_calendars(ACC).unwrap().len(), 1);
    assert_eq!(store.read_events(ACC, CAL, wide()).unwrap().len(), 1);
    assert_eq!(store.read_tasks(ACC, LIST).unwrap().len(), 1);
}

#[test]
fn a_host_internal_account_keeps_its_cache_whatever_is_registered() {
    let store = setup();
    // The device calendar registers its surfaces from the host, at its own
    // moment: what is registered at startup says nothing about what it serves.
    store
        .db
        .with_conn(|c| {
            c.execute(
                "UPDATE accounts SET adapter_kind = 'device_calendar' WHERE id = ?1",
                params![ACC],
            )
        })
        .unwrap();
    seed_every_family(&store);
    let registry = bare_registry();
    registry.register_host_adapter(ACC, Some(calendar_adapter()), None);

    let dropped = super::drop_unserved_caches(&store, &registry, &accounts_of(&store)).unwrap();

    assert_eq!(dropped, 0);
    assert_eq!(store.read_tasks(ACC, LIST).unwrap().len(), 1);
    assert_eq!(store.read_contacts(ACC, BOOK).unwrap().len(), 1);
}

#[test]
fn a_registration_that_fails_part_way_keeps_the_cache() {
    let store = setup();
    seed_every_family(&store);
    let registry = bare_registry();
    // The plugin declares calendars and tasks; its calendar surface opened,
    // its tasks surface did not.
    let failed = registry.place_for_tests(ACC, || {
        registry.register_host_adapter(ACC, Some(calendar_adapter()), None);
        Err::<(), _>(crate::registry::RegistryError::Construct(
            "plugin doesn't expose the TasksFeature surface".into(),
        ))
    });
    assert!(failed.is_err());
    assert_eq!(
        registry.served_families(ACC),
        None,
        "a failed registration leaves no adapter behind"
    );

    let dropped = super::drop_unserved_caches(&store, &registry, &accounts_of(&store)).unwrap();

    assert_eq!(dropped, 0);
    assert_eq!(store.read_calendars(ACC).unwrap().len(), 1);
    assert_eq!(store.read_tasks(ACC, LIST).unwrap().len(), 1);
    assert_eq!(store.read_contacts(ACC, BOOK).unwrap().len(), 1);
    assert!(!store.refresh_errors().unwrap().is_empty(), "error kept");
}

/// A busy answer that named a wait pauses nothing under decision 271 by
/// itself, with no held round between: once a success lifts the wait, the
/// next read asks. One that named none stays paused (review round 2 of
/// #344).
#[test]
fn a_busy_answer_that_named_a_wait_is_not_paused_once_lifted() {
    use cal_core::account_gate::Family;
    let store = setup();
    let named = cal_core::Error::provider_busy_waiting(
        cal_core::BusyDetail::TooManyRequests,
        cal_core::BusyReach::Family,
        Some(std::time::Duration::from_secs(600)),
    );
    store.gates.note(ACC, Some(Family::Tasks), &named).unwrap();
    for (list, err) in [("l1", &named), ("l2", &busy())] {
        store
            .mark_failure(
                ACC,
                SyncScope::Tasks,
                list,
                err,
                Attempt::Read { generation: 0 },
            )
            .unwrap();
    }
    store
        .gates
        .succeeded(ACC, Some(Family::Tasks), crate::account_gate::now_ms())
        .unwrap();
    assert!(
        !store.busy_paused(ACC, SyncScope::Tasks, "l1"),
        "named a wait"
    );
    assert!(store.busy_paused(ACC, SyncScope::Tasks, "l2"), "named none");
}

/// A container decision 271 paused before a wait was named stays its: a
/// round the gate held counts there and leaves the pause, so once a busy
/// answer without a wait drops the passed entry, the pause governs again. A
/// container the gate held with no busy failure before is not paused then
/// (review round 2 of #344).
#[test]
fn a_held_round_leaves_a_pause_from_before_the_wait() {
    use cal_core::account_gate::Family;
    let store = setup();
    let t0 = crate::account_gate::now_ms();
    store
        .mark_failure(
            ACC,
            SyncScope::Tasks,
            "l0",
            &busy(),
            Attempt::Read { generation: 0 },
        )
        .unwrap();
    assert!(store.busy_paused(ACC, SyncScope::Tasks, "l0"));
    let named = cal_core::Error::provider_busy_waiting(
        cal_core::BusyDetail::TooManyRequests,
        cal_core::BusyReach::Family,
        Some(std::time::Duration::from_secs(600)),
    );
    store
        .gates
        .note_at(ACC, Some(Family::Tasks), &named, t0)
        .unwrap();
    let (gate, entry) = store
        .gates
        .held_at(ACC, Family::Tasks, t0 + 1_000)
        .unwrap()
        .expect("held");
    store.held_round(ACC, Family::Tasks, gate, &entry).unwrap();
    store
        .held_container(ACC, SyncScope::Tasks, "l1", gate, &entry)
        .unwrap();
    assert_eq!(
        counted(&store, SyncScope::Tasks, "l0"),
        1,
        "the round counts"
    );
    // The wait passes; a busy answer without one drops its entry.
    store
        .gates
        .unnamed_at(ACC, Some(Family::Tasks), &busy(), t0 + 700_000)
        .unwrap();
    assert!(!store.gates.names_wait(ACC, Family::Tasks).unwrap());
    assert!(
        store.busy_paused(ACC, SyncScope::Tasks, "l0"),
        "the pause from before governs again"
    );
    assert!(
        !store.busy_paused(ACC, SyncScope::Tasks, "l1"),
        "what the gate held alone is not paused"
    );
}

/// A wait the provider named for `reach`, noted from a call of `family`.
fn note_wait(
    store: &CacheStore,
    family: cal_core::account_gate::Family,
    reach: cal_core::BusyReach,
) {
    store
        .gates
        .note(
            ACC,
            Some(family),
            &cal_core::Error::provider_busy_waiting(
                cal_core::BusyDetail::TooManyRequests,
                reach,
                Some(std::time::Duration::from_secs(600)),
            ),
        )
        .unwrap();
}

/// While a wait the provider named holds the account's tasks, a host that
/// reads sections live serves what the cache keeps and asks nothing (G1,
/// stage 1b-1b-5b), also for rows an invalidate marked stale; a list never
/// read answers what the gate kept, also one whose first read failed. The
/// read after a section write asks anyway (G2) and is kept, and so is every
/// read once the wait is lifted.
#[tokio::test]
async fn a_held_account_serves_the_sections_it_keeps() {
    use cal_core::account_gate::Family;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let store = setup();
    let calls = Arc::new(AtomicUsize::new(0));
    let adapter = SectionAdapter {
        sections: vec![section("s2", 0)],
        calls: Arc::clone(&calls),
    };
    let ids = |sections: Vec<Section>| sections.into_iter().map(|s| s.id).collect::<Vec<_>>();
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    store.invalidate(ACC, SyncScope::Sections, LIST).unwrap();
    // A wait named for the whole account holds its tasks too.
    note_wait(&store, Family::Calendars, cal_core::BusyReach::Account);
    let kept = super::sections_unless_held(&store, &adapter, ACC, LIST, false)
        .await
        .unwrap();
    assert_eq!(ids(kept), ["s1"], "what the cache keeps, stale or not");
    // A list read once with no sections keeps that.
    store.replace_sections(ACC, "list-2", &[]).unwrap();
    let none = super::sections_unless_held(&store, &adapter, ACC, "list-2", false)
        .await
        .unwrap();
    assert!(none.is_empty());
    // A list never read answers what the gate kept: one without a row, and
    // one whose first read met a failure (a row, but nothing ever loaded).
    store
        .mark_failure(
            ACC,
            SyncScope::Sections,
            "list-4",
            &cal_core::Error::Network("down".into()),
            Attempt::Read { generation: 0 },
        )
        .unwrap();
    for never in ["list-3", "list-4"] {
        let err = super::sections_unless_held(&store, &adapter, ACC, never, false)
            .await
            .unwrap_err();
        let busy = err.busy().expect("a busy answer");
        assert_eq!(
            busy.detail,
            cal_core::BusyDetail::TooManyRequests,
            "{never}"
        );
        assert_eq!(busy.reach, cal_core::BusyReach::Account, "{never}");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0, "nothing asked while held");
    // The read after a write asks, and what it read is kept.
    let fresh = super::sections_unless_held(&store, &adapter, ACC, LIST, true)
        .await
        .unwrap();
    assert_eq!(ids(fresh), ["s2"]);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let kept = super::sections_unless_held(&store, &adapter, ACC, LIST, false)
        .await
        .unwrap();
    assert_eq!(ids(kept), ["s2"], "the read after the write is kept");
    // Lifted by a success: asked again.
    store
        .gates
        .succeeded(ACC, Some(Family::Tasks), crate::account_gate::now_ms())
        .unwrap();
    let read = super::sections_unless_held(&store, &adapter, ACC, "list-3", false)
        .await
        .unwrap();
    assert_eq!(ids(read), ["s2"]);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

/// The wait may be named while a read of the sections stands in line for its turn,
/// or by its own answer: then it serves what the cache keeps as well (stage 4-4).
/// The read after a section write goes anyway (G2).
#[tokio::test]
async fn sections_come_from_the_cache_where_the_wait_is_named_meanwhile() {
    use cal_core::account_gate::Family;
    struct Turned {
        store: CacheStore,
        named: bool,
        heeded: std::sync::Mutex<Vec<bool>>,
    }
    #[async_trait]
    impl TasksFeature for Turned {
        async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
            unreachable!()
        }
        async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<Task>> {
            unreachable!()
        }
        async fn list_sections(&self, _: &str) -> cal_core::Result<Vec<Section>> {
            let heeds = crate::account_traffic::heeds_a_wait();
            self.heeded.lock().unwrap().push(heeds);
            if self.named {
                note_wait(&self.store, Family::Tasks, cal_core::BusyReach::Family);
            }
            Err(cal_core::Error::provider_busy(
                cal_core::BusyDetail::ServerBusy,
                cal_core::BusyReach::Family,
            ))
        }
        async fn create_task(&self, _: &str, _: NewTask) -> cal_core::Result<Task> {
            unreachable!()
        }
        async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
            unreachable!()
        }
        async fn delete_task(&self, _: &str) -> cal_core::Result<()> {
            unreachable!()
        }
    }
    let store = setup();
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    let mut adapter = Turned {
        store: store.clone(),
        named: false,
        heeded: std::sync::Mutex::default(),
    };
    let busy = super::sections_unless_held(&store, &adapter, ACC, LIST, false).await;
    assert!(busy.unwrap_err().busy().is_some(), "no wait named");
    adapter.named = true;
    let kept = super::sections_unless_held(&store, &adapter, ACC, LIST, false).await;
    assert_eq!(kept.unwrap()[0].id, "s1");
    let fresh = super::sections_unless_held(&store, &adapter, ACC, LIST, true).await;
    assert!(fresh.unwrap_err().busy().is_some());
    assert_eq!(*adapter.heeded.lock().unwrap(), [true, true, false]);
}

/// What a host that reads sections live last read is kept, so a wait named
/// later serves it, not what the warm pass read before (review round 1 of
/// #345). A read that a write of this app overtook keeps nothing.
#[tokio::test]
async fn a_live_section_read_is_kept_for_a_later_wait() {
    use cal_core::account_gate::Family;
    let store = setup();
    let adapter = SectionAdapter {
        sections: vec![section("s2", 0)],
        calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    };
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    let read = super::sections_unless_held(&store, &adapter, ACC, LIST, false)
        .await
        .unwrap();
    assert_eq!(read[0].id, "s2");
    assert_eq!(store.read_sections(ACC, LIST).unwrap()[0].id, "s2", "kept");
    note_wait(&store, Family::Tasks, cal_core::BusyReach::Family);
    let kept = super::sections_unless_held(&store, &adapter, ACC, LIST, false)
        .await
        .unwrap();
    assert_eq!(kept[0].id, "s2");
}

/// A live read that a section write of this app overtook keeps nothing:
/// the write's row stays, so a wait named later serves the section as
/// written (review round 2 of #345).
#[tokio::test]
async fn a_live_section_read_overtaken_by_a_write_keeps_nothing() {
    struct RenamedWhileReading {
        cache: Arc<CacheStore>,
    }
    #[async_trait]
    impl TasksFeature for RenamedWhileReading {
        async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
            Ok(vec![])
        }
        async fn get_tasks(&self, _l: &str) -> cal_core::Result<Vec<Task>> {
            Ok(vec![])
        }
        async fn list_sections(&self, _l: &str) -> cal_core::Result<Vec<Section>> {
            // The provider answered before the rename landed; the rename
            // is written through while the answer is on its way.
            let mut renamed = section("s1", 0);
            renamed.name = "Renamed".into();
            self.cache
                .write_through_section(ACC, LIST, &renamed)
                .unwrap();
            Ok(vec![section("s1", 0)])
        }
        async fn create_task(&self, _l: &str, _t: NewTask) -> cal_core::Result<Task> {
            unreachable!()
        }
        async fn update_task(&self, _t: Task) -> cal_core::Result<Task> {
            unreachable!()
        }
        async fn delete_task(&self, _id: &str) -> cal_core::Result<()> {
            unreachable!()
        }
    }
    let store = Arc::new(setup());
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    let adapter = RenamedWhileReading {
        cache: Arc::clone(&store),
    };
    let read = super::sections_unless_held(&store, &adapter, ACC, LIST, false)
        .await
        .unwrap();
    assert_eq!(read[0].name, "Section s1", "the read answers what it read");
    assert_eq!(
        store.read_sections(ACC, LIST).unwrap()[0].name,
        "Renamed",
        "the cache keeps the write"
    );
}

/// A read from before a write is not kept, one from after it is (review
/// round 2 of #345).
#[test]
fn a_section_read_from_before_a_write_is_not_kept() {
    let store = setup();
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    let generation = store.refresh_generation(ACC, SyncScope::Sections, LIST);
    let mut renamed = section("s1", 0);
    renamed.name = "Renamed".into();
    store.write_through_section(ACC, LIST, &renamed).unwrap();
    assert_eq!(
        store
            .replace_sections_if_current(ACC, LIST, &[section("s1", 0)], generation)
            .unwrap(),
        None
    );
    assert_eq!(store.read_sections(ACC, LIST).unwrap()[0].name, "Renamed");
    let current = store.refresh_generation(ACC, SyncScope::Sections, LIST);
    assert_eq!(
        store
            .replace_sections_if_current(ACC, LIST, &[section("s2", 0)], current)
            .unwrap(),
        Some(true)
    );
    assert_eq!(store.read_sections(ACC, LIST).unwrap()[0].id, "s2");
}

/// Holds the database's writer on another thread until the returned
/// sender is dropped or sent to.
fn hold_the_writer(
    store: &Arc<CacheStore>,
) -> (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>) {
    let (held_tx, held_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let store = Arc::clone(store);
    let holder = std::thread::spawn(move || {
        store.db.with_conn(|_| {
            held_tx.send(()).unwrap();
            let _ = release_rx.recv();
        })
    });
    held_rx.recv().unwrap();
    (release_tx, holder)
}

/// A read waiting for the writer asks its generation once it has it: a
/// write that marked the list stale while the read waited keeps the read
/// out. Asked before the wait, the read would land over the write (review
/// rounds 2 and 3 of #345).
#[test]
fn a_section_read_waiting_for_the_writer_is_asked_once_it_has_it() {
    let store = Arc::new(setup());
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    let generation = store.refresh_generation(ACC, SyncScope::Sections, LIST);
    let (release, holder) = hold_the_writer(&store);
    let read = {
        let store = Arc::clone(&store);
        std::thread::spawn(move || {
            store.replace_sections_if_current(ACC, LIST, &[section("s2", 0)], generation)
        })
    };
    // Time for the read to reach the writer; a slower start only lets the
    // old order pass as well, never fails the right one.
    std::thread::sleep(std::time::Duration::from_millis(200));
    store.bump_refresh_generation(ACC, SyncScope::Sections, LIST);
    release.send(()).unwrap();
    holder.join().unwrap();
    assert_eq!(read.join().unwrap().unwrap(), None);
    assert_eq!(store.read_sections(ACC, LIST).unwrap()[0].id, "s1");
}

/// A section write marks the list stale before it waits for the writer, so
/// no read can pass its question between the row and the mark (review
/// rounds 2 and 3 of #345).
#[test]
fn a_section_write_marks_the_list_stale_before_it_waits_for_the_writer() {
    let store = Arc::new(setup());
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    for removal in [false, true] {
        let generation = store.refresh_generation(ACC, SyncScope::Sections, LIST);
        let (release, holder) = hold_the_writer(&store);
        let write = {
            let store = Arc::clone(&store);
            std::thread::spawn(move || {
                if removal {
                    store.write_through_section_removal(ACC, LIST, "s1")
                } else {
                    let mut renamed = section("s1", 0);
                    renamed.name = "Renamed".into();
                    store.write_through_section(ACC, LIST, &renamed)
                }
            })
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while store.refresh_generation(ACC, SyncScope::Sections, LIST) == generation {
            assert!(
                std::time::Instant::now() < deadline,
                "the write waits for the writer unmarked (removal: {removal})"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        release.send(()).unwrap();
        holder.join().unwrap();
        write.join().unwrap().unwrap();
    }
    assert!(store.read_sections(ACC, LIST).unwrap().is_empty());
}

/// Only a wait that reaches the account's tasks holds its sections: one for
/// its calendars alone leaves them asked (G7).
#[tokio::test]
async fn only_a_wait_reaching_the_tasks_holds_the_sections() {
    use cal_core::account_gate::Family;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let store = setup();
    let calls = Arc::new(AtomicUsize::new(0));
    let adapter = SectionAdapter {
        sections: vec![section("s2", 0)],
        calls: Arc::clone(&calls),
    };
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    note_wait(&store, Family::Calendars, cal_core::BusyReach::Family);
    super::sections_unless_held(&store, &adapter, ACC, LIST, false)
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1, "a calendars wait: asked");
    note_wait(&store, Family::Tasks, cal_core::BusyReach::Family);
    super::sections_unless_held(&store, &adapter, ACC, LIST, false)
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1, "a tasks wait: held");
}

/// A cache that cannot be read while the account is held answers what the
/// gate kept, as a list never read does, and asks nothing.
#[tokio::test]
async fn a_held_list_whose_kept_sections_cannot_be_read_answers_the_wait() {
    use cal_core::account_gate::Family;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let store = setup();
    let calls = Arc::new(AtomicUsize::new(0));
    let adapter = SectionAdapter {
        sections: vec![section("s2", 0)],
        calls: Arc::clone(&calls),
    };
    store
        .replace_sections(ACC, LIST, &[section("s1", 0)])
        .unwrap();
    note_wait(&store, Family::Tasks, cal_core::BusyReach::Family);
    store
        .db
        .with_conn(|c| {
            c.execute("DROP TABLE cache_sections", [])?;
            Ok::<_, crate::db::DbError>(())
        })
        .unwrap();
    let err = super::sections_unless_held(&store, &adapter, ACC, LIST, false)
        .await
        .unwrap_err();
    assert!(err.busy().is_some(), "{err}");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

/// A section created, renamed or deleted at the provider is written through
/// to what the cache keeps, so a read the gate holds serves it as written
/// (decision 277, review rounds 1 and 2 of #345); a list never read keeps
/// none, one read as empty keeps its first (round 3), and each marks the
/// list stale, so a refresh under way cannot land over it.
#[test]
fn a_section_write_is_kept_through() {
    let store = setup();
    let ids = |store: &CacheStore, list: &str| {
        store
            .read_sections(ACC, list)
            .unwrap()
            .into_iter()
            .map(|s| (s.id, s.name))
            .collect::<Vec<_>>()
    };
    store
        .replace_sections(ACC, LIST, &[section("s1", 0), section("s2", 1)])
        .unwrap();
    let generation = store.refresh_generation(ACC, SyncScope::Sections, LIST);
    let mut renamed = section("s1", 0);
    renamed.name = "Renamed".into();
    store.write_through_section(ACC, LIST, &renamed).unwrap();
    assert_eq!(
        ids(&store, LIST),
        [
            ("s1".to_string(), "Renamed".to_string()),
            ("s2".to_string(), "Section s2".to_string())
        ]
    );
    assert_ne!(
        store.refresh_generation(ACC, SyncScope::Sections, LIST),
        generation,
        "marked stale"
    );
    let generation = store.refresh_generation(ACC, SyncScope::Sections, LIST);
    store
        .write_through_section_removal(ACC, LIST, "s2")
        .unwrap();
    assert_eq!(
        ids(&store, LIST),
        [("s1".to_string(), "Renamed".to_string())]
    );
    assert_ne!(
        store.refresh_generation(ACC, SyncScope::Sections, LIST),
        generation
    );
    // A created section joins the rows kept.
    let generation = store.refresh_generation(ACC, SyncScope::Sections, LIST);
    store
        .write_through_section(ACC, LIST, &section("s3", 2))
        .unwrap();
    assert_eq!(
        ids(&store, LIST),
        [
            ("s1".to_string(), "Renamed".to_string()),
            ("s3".to_string(), "Section s3".to_string())
        ]
    );
    assert_ne!(
        store.refresh_generation(ACC, SyncScope::Sections, LIST),
        generation
    );
    // A list never read keeps no lone row.
    store
        .write_through_section(ACC, "list-2", &renamed)
        .unwrap();
    assert!(ids(&store, "list-2").is_empty());
    // A list read as empty keeps its first section: the empty read was the
    // whole list.
    store.replace_sections(ACC, "list-3", &[]).unwrap();
    store
        .write_through_section(ACC, "list-3", &section("s4", 0))
        .unwrap();
    assert_eq!(
        ids(&store, "list-3"),
        [("s4".to_string(), "Section s4".to_string())]
    );
}

/// A busy answer that named a wait, and a round the gate held, pause
/// nothing under decision 271: the gate governs them, so once its entry is
/// gone, lifted by a success, the next read of every such container asks
/// (stage 1b-1b-4). A held round counts on the family's busy containers,
/// else on its listing, with the answer the gate kept (G15). A busy answer
/// without a wait pauses as ever.
#[test]
fn what_the_gate_governs_is_not_paused_once_it_lets_go() {
    use cal_core::account_gate::Family;
    let store = setup();
    let named = |reach| {
        cal_core::Error::provider_busy_waiting(
            cal_core::BusyDetail::TooManyRequests,
            reach,
            Some(std::time::Duration::from_secs(600)),
        )
    };
    // Two lists read beside each other meet a wait named for the tasks.
    let tasks = named(cal_core::BusyReach::Family);
    store.gates.note(ACC, Some(Family::Tasks), &tasks).unwrap();
    for list in ["l1", "l2"] {
        store
            .mark_failure(
                ACC,
                SyncScope::Tasks,
                list,
                &tasks,
                Attempt::Read { generation: 0 },
            )
            .unwrap();
        assert_eq!(counted(&store, SyncScope::Tasks, list), 0, "{list}");
    }
    // A held round counts on each of them, not on the listing.
    let (gate, entry) = store.held(ACC, SyncScope::Tasks).expect("held");
    store.held_round(ACC, Family::Tasks, gate, &entry).unwrap();
    for list in ["l1", "l2"] {
        assert_eq!(counted(&store, SyncScope::Tasks, list), 1, "{list}");
    }
    let listing_failed: i64 = store
        .db
        .with_conn(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM cache_sync_state
                 WHERE account_id = ?1 AND scope = ?2 AND last_error IS NOT NULL",
                params![ACC, SyncScope::TaskLists.as_str()],
                |r| r.get(0),
            )
        })
        .unwrap();
    assert_eq!(listing_failed, 0, "not on the listing");
    // A success of the family lifts the wait: neither list is paused.
    store
        .gates
        .succeeded(ACC, Some(Family::Tasks), crate::account_gate::now_ms())
        .unwrap();
    assert!(store.held(ACC, SyncScope::Tasks).is_none());
    for list in ["l1", "l2"] {
        assert!(!store.busy_paused(ACC, SyncScope::Tasks, list), "{list}");
    }
    // A busy answer without a wait pauses as ever.
    store
        .mark_failure(
            ACC,
            SyncScope::Tasks,
            "l2",
            &busy(),
            Attempt::Read { generation: 0 },
        )
        .unwrap();
    assert!(store.busy_paused(ACC, SyncScope::Tasks, "l2"));
    // With no busy calendar, a held round counts on the listing, says what
    // the gate kept, and pauses nothing once lifted.
    store
        .gates
        .note(
            ACC,
            Some(Family::Calendars),
            &named(cal_core::BusyReach::Account),
        )
        .unwrap();
    let (gate, entry) = store.held(ACC, SyncScope::Calendars).expect("held");
    store
        .held_round(ACC, Family::Calendars, gate, &entry)
        .unwrap();
    assert_eq!(counted(&store, SyncScope::Calendars, ""), 1);
    let said: String = store
        .db
        .with_conn(|c| {
            c.query_row(
                "SELECT last_error FROM cache_sync_state
                 WHERE account_id = ?1 AND scope = ?2 AND container_id = ''",
                params![ACC, SyncScope::Calendars.as_str()],
                |r| r.get(0),
            )
        })
        .unwrap();
    assert!(said.contains("http-429"), "{said}");
    store
        .gates
        .succeeded(ACC, Some(Family::Calendars), crate::account_gate::now_ms())
        .unwrap();
    assert!(!store.busy_paused(ACC, SyncScope::Calendars, ""));
}

// ── Who you are at each account (stage 1b-1b-5a) ────────────────────────

/// An account that answers who you are there, counting its answers.
struct Me {
    person: Option<cal_core::TaskUser>,
    address: Option<String>,
    fails: bool,
    no_users: bool,
    asked: Arc<std::sync::atomic::AtomicUsize>,
    /// For each call, whether it heeds a wait named while it stands in line.
    heeded: std::sync::Mutex<Vec<bool>>,
}

impl Me {
    fn answering() -> Self {
        Self {
            person: Some(person("7", "Toni")),
            address: Some("me@example.org".into()),
            fails: false,
            no_users: false,
            asked: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            heeded: std::sync::Mutex::default(),
        }
    }
    fn asked(&self) -> usize {
        self.asked.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn answer<T>(&self, value: T) -> cal_core::Result<T> {
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let heeds = crate::account_traffic::heeds_a_wait();
        self.heeded.lock().unwrap().push(heeds);
        if self.fails {
            Err(cal_core::Error::Network("offline".into()))
        } else {
            Ok(value)
        }
    }
}

#[async_trait]
impl TasksFeature for Me {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(vec![])
    }
    async fn get_tasks(&self, _l: &str) -> cal_core::Result<Vec<Task>> {
        Ok(vec![])
    }
    async fn create_task(&self, _l: &str, _t: NewTask) -> cal_core::Result<Task> {
        unreachable!()
    }
    async fn update_task(&self, _t: Task) -> cal_core::Result<Task> {
        unreachable!()
    }
    async fn delete_task(&self, _id: &str) -> cal_core::Result<()> {
        unreachable!()
    }
    fn offers_current_user(&self) -> bool {
        !self.no_users
    }
    async fn current_user(&self) -> cal_core::Result<Option<cal_core::TaskUser>> {
        // Not at once, so others come meanwhile.
        tokio::task::yield_now().await;
        self.answer(self.person.clone())
    }
}

#[async_trait]
impl cal_core::CalendarFeature for Me {
    async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        Ok(vec![])
    }
    async fn get_events(&self, _c: &str, _r: DateRange) -> cal_core::Result<Vec<Event>> {
        Ok(vec![])
    }
    async fn create_event(&self, _c: &str, _e: cal_core::NewEvent) -> cal_core::Result<Event> {
        unreachable!()
    }
    async fn update_event(&self, _e: Event) -> cal_core::Result<Event> {
        unreachable!()
    }
    async fn delete_event(&self, _id: &cal_core::ItemRef, _send: bool) -> cal_core::Result<()> {
        unreachable!()
    }
    async fn get_free_busy(
        &self,
        _emails: &[&str],
        _range: DateRange,
    ) -> cal_core::Result<Vec<cal_core::FreeBusy>> {
        Ok(vec![])
    }
    async fn current_user_email(&self) -> cal_core::Result<Option<String>> {
        self.answer(self.address.clone())
    }
}

fn person(id: &str, name: &str) -> cal_core::TaskUser {
    cal_core::TaskUser {
        id: id.into(),
        name: name.into(),
        email: None,
    }
}

/// What an account answers is noted, and a held account answers it without
/// being asked (G1, Toni 2026-12-21).
#[tokio::test]
async fn your_own_person_is_noted_and_answered_while_held() {
    use super::{own_person, Lookup};
    use cal_core::account_gate::Family;
    let store = setup();
    let me = Me::answering();
    let first = own_person(&store, &me, ACC, Lookup::Waits).await.unwrap();
    assert_eq!(first, Some(person("7", "Toni")));
    assert_eq!(me.asked(), 1, "not held: asked");
    assert_eq!(
        store.noted_person(ACC).unwrap(),
        Some(Some(person("7", "Toni")))
    );
    note_wait(&store, Family::Tasks, cal_core::BusyReach::Family);
    for lookup in [Lookup::Waits, Lookup::WaitsUnlessUnknown] {
        let held = own_person(&store, &me, ACC, lookup).await.unwrap();
        assert_eq!(held, Some(person("7", "Toni")), "{lookup:?}");
    }
    assert_eq!(me.asked(), 1, "held: nothing asked");
    // What the user opened asks anyway (G14).
    own_person(&store, &me, ACC, Lookup::Asks).await.unwrap();
    assert_eq!(me.asked(), 2);
}

/// Both apps ask for every list of the account at once: that costs one call, also
/// where it fails. Who comes afterwards asks anew, and who opened something does
/// not wait for another's lookup (stage 4-4).
#[tokio::test]
async fn the_lists_of_an_account_ask_once_who_you_are() {
    use super::{own_person, Lookup};
    let store = setup();
    let me = Arc::new(Me::answering());
    let ask = |me: &Arc<Me>, lookup: Lookup| {
        let (store, me) = (store.clone(), Arc::clone(me));
        async move { own_person(&store, &*me, ACC, lookup).await.ok() }
    };
    let ask_for_every_list = |me: &Arc<Me>| {
        let mut lists = tokio::task::JoinSet::new();
        for _ in 0..5 {
            lists.spawn(ask(me, Lookup::Waits));
        }
        lists.join_all()
    };
    let known = vec![Some(Some(person("7", "Toni"))); 5];
    assert_eq!(ask_for_every_list(&me).await, known);
    assert_eq!(me.asked(), 1);
    assert_eq!(ask_for_every_list(&me).await, known);
    assert_eq!(me.asked(), 2, "who comes afterwards asks anew");
    tokio::join!(ask(&me, Lookup::Waits), ask(&me, Lookup::Asks));
    assert_eq!(me.asked(), 4, "what you opened asks by itself");
    let offline = Arc::new(Me {
        fails: true,
        ..Me::answering()
    });
    assert_eq!(ask_for_every_list(&offline).await, known, "as noted");
    assert_eq!(offline.asked(), 1);
}

/// An answer for the account as it was before an edit is nobody else's.
#[tokio::test]
async fn an_account_edited_meanwhile_is_asked_anew_who_you_are() {
    use super::{own_person, Lookup};
    let store = setup();
    let me = Me::answering();
    let edited = async {
        store
            .db
            .with_conn(|c| c.execute("UPDATE accounts SET updated_at = updated_at || '+'", []))
            .unwrap();
        own_person(&store, &me, ACC, Lookup::Waits).await
    };
    let (before, after) = tokio::join!(own_person(&store, &me, ACC, Lookup::Waits), edited);
    assert_eq!(before.unwrap(), after.unwrap());
    assert_eq!(me.asked(), 2);
}

/// An adapter that knows no users takes no turn of its account, and nothing to say
/// is no wait either (stage 4-4).
#[tokio::test]
async fn an_adapter_without_users_is_not_asked_who_you_are() {
    use super::{own_person, Lookup};
    use cal_core::account_gate::Family;
    let store = setup();
    let me = Me {
        no_users: true,
        ..Me::answering()
    };
    note_wait(&store, Family::Tasks, cal_core::BusyReach::Family);
    for lookup in [Lookup::Waits, Lookup::WaitsUnlessUnknown, Lookup::Asks] {
        let nobody = own_person(&store, &me, ACC, lookup).await.unwrap();
        assert_eq!(nobody, None, "{lookup:?}");
    }
    assert_eq!(me.asked(), 0);
}

/// A lookup that stands in line for its turn heeds a wait named meanwhile, but
/// what you opened or pressed goes where the answer is not known (G1, G14).
#[tokio::test]
async fn only_what_you_opened_is_looked_up_during_a_wait_named_meanwhile() {
    use super::{own_address, own_person, Lookup};
    let heeded = |me: &Me| std::mem::take(&mut *me.heeded.lock().unwrap());
    let lookups = [Lookup::WaitsUnlessUnknown, Lookup::Asks, Lookup::Waits];
    let store = setup();
    let me = Me::answering();
    for lookup in lookups {
        own_person(&store, &me, ACC, lookup).await.unwrap();
    }
    assert_eq!(heeded(&me), [false, false, true], "your person");
    for lookup in lookups {
        own_address(&store, &me, ACC, lookup).await.unwrap();
    }
    assert_eq!(heeded(&me), [false, false, true], "your address");
    let known = Lookup::WaitsUnlessUnknown;
    own_person(&store, &me, ACC, known).await.unwrap();
    own_address(&store, &me, ACC, known).await.unwrap();
    assert_eq!(heeded(&me), [true, true], "known already");
}

/// Held with nothing noted: Aperio's own read answers the wait and asks
/// nothing; what the user opened or pressed asks, and the next wait answers
/// that.
#[tokio::test]
async fn a_held_account_never_noted_answers_the_wait_or_is_asked_once() {
    use super::{own_person, Lookup};
    use cal_core::account_gate::Family;
    let store = setup();
    let me = Me::answering();
    note_wait(&store, Family::Calendars, cal_core::BusyReach::Account);
    let err = own_person(&store, &me, ACC, Lookup::Waits)
        .await
        .unwrap_err();
    assert!(err.busy().is_some(), "{err}");
    assert_eq!(me.asked(), 0);
    let asked = own_person(&store, &me, ACC, Lookup::WaitsUnlessUnknown)
        .await
        .unwrap();
    assert_eq!(asked, Some(person("7", "Toni")));
    assert_eq!(me.asked(), 1);
    let noted = own_person(&store, &me, ACC, Lookup::Waits).await.unwrap();
    assert_eq!(noted, Some(person("7", "Toni")));
    assert_eq!(me.asked(), 1);
}

/// A lookup that fails (offline, a server error) answers what was noted,
/// and its own error where nothing was (Toni 2026-12-21).
#[tokio::test]
async fn a_failed_lookup_answers_what_was_noted() {
    use super::{own_address, own_person, Lookup};
    let store = setup();
    let mut me = Me::answering();
    me.fails = true;
    assert!(own_person(&store, &me, ACC, Lookup::Asks).await.is_err());
    assert!(own_address(&store, &me, ACC, Lookup::Asks).await.is_err());
    // A person the account answered it has none is noted as such.
    store.note_person(ACC, None).unwrap();
    store.note_address(ACC, Some("old@example.org")).unwrap();
    assert_eq!(
        own_person(&store, &me, ACC, Lookup::Asks).await.unwrap(),
        None
    );
    assert_eq!(
        own_address(&store, &me, ACC, Lookup::Asks).await.unwrap(),
        Some("old@example.org".to_string())
    );
}

/// The address follows the same rule, held by a wait over the calendars;
/// one over the tasks leaves it asked (G7).
#[tokio::test]
async fn your_own_address_waits_for_the_calendars_alone() {
    use super::{own_address, Lookup};
    use cal_core::account_gate::Family;
    let store = setup();
    let me = Me::answering();
    own_address(&store, &me, ACC, Lookup::Waits).await.unwrap();
    assert_eq!(me.asked(), 1);
    note_wait(&store, Family::Tasks, cal_core::BusyReach::Family);
    own_address(&store, &me, ACC, Lookup::Waits).await.unwrap();
    assert_eq!(me.asked(), 2, "a tasks wait: asked");
    note_wait(&store, Family::Calendars, cal_core::BusyReach::Family);
    let held = own_address(&store, &me, ACC, Lookup::WaitsUnlessUnknown)
        .await
        .unwrap();
    assert_eq!(held, Some("me@example.org".to_string()));
    assert_eq!(me.asked(), 2, "a calendars wait: held");
}

/// What was noted is written only when the answer changed: the phone looks
/// up often.
#[tokio::test]
async fn the_same_answer_is_not_written_again() {
    use super::{own_person, Lookup};
    let store = setup();
    let mut me = Me::answering();
    own_person(&store, &me, ACC, Lookup::Asks).await.unwrap();
    let noted_at = |store: &CacheStore| -> i64 {
        store
            .db
            .with_conn(|c| {
                c.query_row(
                    "SELECT person_noted_at_ms FROM account_own_identity WHERE account_id = ?1",
                    params![ACC],
                    |row| row.get(0),
                )
            })
            .unwrap()
    };
    store
        .db
        .with_conn(|c| c.execute("UPDATE account_own_identity SET person_noted_at_ms = 1", []))
        .unwrap();
    own_person(&store, &me, ACC, Lookup::Asks).await.unwrap();
    assert_eq!(noted_at(&store), 1, "unchanged: not written");
    me.person = Some(person("8", "Someone else"));
    own_person(&store, &me, ACC, Lookup::Asks).await.unwrap();
    assert_ne!(noted_at(&store), 1, "changed: written");
    assert_eq!(
        store.noted_person(ACC).unwrap(),
        Some(Some(person("8", "Someone else")))
    );
}

/// Only what the user opened or pressed (the task editor, a status change
/// while self-assign is on) asks a held account for your person where nothing
/// is noted; every other read waits (G1, G14; review rounds 1 and 2 of #347).
/// Both devices' commands take this rule.
#[test]
fn only_what_you_open_or_press_asks_a_held_account_for_your_person() {
    use super::Lookup;
    assert_eq!(Lookup::for_task_user(true), Lookup::WaitsUnlessUnknown);
    assert_eq!(Lookup::for_task_user(false), Lookup::Waits);
}

/// An answer to a lookup that began before the account was edited is
/// returned but not kept, your person's and your address alike: it may come
/// from the adapter of before the edit (review rounds 1 and 2 of #347).
#[tokio::test]
async fn an_answer_from_before_an_edit_is_not_kept() {
    use super::{own_address, own_person, Lookup};
    struct EditedWhileAsking {
        store: Arc<CacheStore>,
    }
    #[async_trait]
    impl TasksFeature for EditedWhileAsking {
        async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
            Ok(vec![])
        }
        async fn get_tasks(&self, _l: &str) -> cal_core::Result<Vec<Task>> {
            Ok(vec![])
        }
        async fn create_task(&self, _l: &str, _t: NewTask) -> cal_core::Result<Task> {
            unreachable!()
        }
        async fn update_task(&self, _t: Task) -> cal_core::Result<Task> {
            unreachable!()
        }
        async fn delete_task(&self, _id: &str) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn current_user(&self) -> cal_core::Result<Option<cal_core::TaskUser>> {
            self.edit();
            Ok(Some(person("1", "Before the edit")))
        }
    }
    #[async_trait]
    impl cal_core::CalendarFeature for EditedWhileAsking {
        async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
            Ok(vec![])
        }
        async fn get_events(&self, _c: &str, _r: DateRange) -> cal_core::Result<Vec<Event>> {
            Ok(vec![])
        }
        async fn create_event(&self, _c: &str, _e: cal_core::NewEvent) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _e: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(&self, _id: &cal_core::ItemRef, _send: bool) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(
            &self,
            _emails: &[&str],
            _range: DateRange,
        ) -> cal_core::Result<Vec<cal_core::FreeBusy>> {
            Ok(vec![])
        }
        async fn current_user_email(&self) -> cal_core::Result<Option<String>> {
            self.edit();
            Ok(Some("before@example.org".into()))
        }
    }
    impl EditedWhileAsking {
        /// The account is edited while the adapter answers.
        fn edit(&self) {
            self.store
                .db
                .with_conn(|c| {
                    c.execute(
                        "UPDATE accounts SET updated_at = updated_at || '+' WHERE id = ?1",
                        params![ACC],
                    )
                })
                .unwrap();
        }
    }
    let store = Arc::new(setup());
    let adapter = EditedWhileAsking {
        store: Arc::clone(&store),
    };
    let answer = own_person(&store, &adapter, ACC, Lookup::Waits)
        .await
        .unwrap();
    assert_eq!(answer, Some(person("1", "Before the edit")));
    assert_eq!(store.noted_person(ACC).unwrap(), None, "not kept");
    let address = own_address(&store, &adapter, ACC, Lookup::Waits)
        .await
        .unwrap();
    assert_eq!(address.as_deref(), Some("before@example.org"));
    assert_eq!(store.noted_address(ACC).unwrap(), None, "not kept");
}

/// What was noted outlives a restart, is forgotten when the account is
/// edited (another server or user), and goes with its account.
#[test]
fn the_noted_identity_outlives_a_restart_not_an_edit() {
    let store = setup();
    store.note_person(ACC, Some(&person("7", "Toni"))).unwrap();
    store.note_address(ACC, Some("me@example.org")).unwrap();
    let restarted = CacheStore::new(store.db.clone());
    assert_eq!(
        restarted.noted_person(ACC).unwrap(),
        Some(Some(person("7", "Toni")))
    );
    assert_eq!(
        restarted.noted_address(ACC).unwrap(),
        Some(Some("me@example.org".to_string()))
    );
    // Edited: both halves read as never noted; noting one leaves the other
    // unknown.
    store
        .db
        .with_conn(|c| {
            c.execute(
                "UPDATE accounts SET updated_at = '2026-12-21T00:00:00Z' WHERE id = ?1",
                params![ACC],
            )
        })
        .unwrap();
    assert_eq!(store.noted_person(ACC).unwrap(), None);
    store.note_address(ACC, Some("new@example.org")).unwrap();
    assert_eq!(
        store.noted_address(ACC).unwrap(),
        Some(Some("new@example.org".to_string()))
    );
    assert_eq!(
        store.noted_person(ACC).unwrap(),
        None,
        "dropped with the edit"
    );
    // An account without a row notes nothing.
    store.note_person("gone", Some(&person("1", "Me"))).unwrap();
    assert_eq!(store.noted_person("gone").unwrap(), None);
    store
        .db
        .with_conn(|c| c.execute("DELETE FROM accounts WHERE id = ?1", params![ACC]))
        .unwrap();
    let rows: i64 = store
        .db
        .with_conn(|c| {
            c.query_row("SELECT COUNT(*) FROM account_own_identity", [], |r| {
                r.get(0)
            })
        })
        .unwrap();
    assert_eq!(rows, 0, "gone with its account");
}

/// Every file that reads rows out of the cache, and what for. A task's change
/// that waits is laid over what is SHOWN (`shown_tasks`, `shown_over`), and
/// never over what a write is compared with, written from or stored again
/// (DESIGN-write-operations.md §9.5): a new reader says here which of them it
/// is.
const READS_ROWS: [(&str, &str); 18] = [
    ("reads.rs", "shows them"),
    ("birthdays.rs", "shows them"),
    (
        "reminders.rs",
        "shows them, where the provider does not answer",
    ),
    (
        "cache/series.rs",
        "a series' rows: shown for a split, and written anew by series_read.rs",
    ),
    ("cache/mod.rs", "the store itself"),
    ("cache/search.rs", "the store itself"),
    (
        "cache/swr.rs",
        "stores again what a refresh could not fetch, and shows sections",
    ),
    ("calendar_facts.rs", "asks what a calendar can do"),
    (
        "contact_versions.rs",
        "compares a write with what the provider had",
    ),
    (
        "event_write.rs",
        "compares a write with what the provider had",
    ),
    (
        "event_versions.rs",
        "compares a write with what the provider had",
    ),
    ("invitation_mail.rs", "asks whether the provider may cancel"),
    ("invitation_reply.rs", "finds the meeting a reply is for"),
    (
        "operations.rs",
        "lays what waits over a row, and compares it with what the provider had",
    ),
    ("operations/items.rs", "lays what waits over a row"),
    (
        "operations/list.rs",
        "shows the provider's copy beside a change you decide about",
    ),
    (
        "operations/runner.rs",
        "compares what waits with what the provider has",
    ),
    ("series_read.rs", "writes the series anew, or sends it"),
];

#[test]
fn only_these_read_rows() {
    let calls = [
        "read_calendars",
        "read_task_lists",
        "read_contact_lists",
        "read_events",
        "read_events_by_uid",
        "read_events_by_native",
        "read_event",
        "pick_event",
        "read_tasks",
        "shown_tasks",
        "task_row",
        "read_sections",
        "read_contacts",
        "read_contact",
        "shown_contacts",
        "contact_row",
        "T::row",
        "read_series_rows",
        "search_events_fts",
        "search_tasks_fts",
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = std::collections::BTreeSet::new();
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(&root).unwrap().to_str().unwrap();
            let name = name.replace('\\', "/");
            if path.is_dir() {
                folders.push(path);
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
                // A checkout on Windows may end its lines with CRLF.
                let code = std::fs::read_to_string(&path).unwrap().replace('\r', "");
                let code = code.split("#[cfg(test)]\nmod tests {").next().unwrap();
                let in_a_name = |c: char| c.is_alphanumeric() || c == '_';
                let reads = |call: &&str| {
                    let named = format!("{call}(");
                    code.match_indices(&named)
                        .any(|(at, _)| !code[..at].ends_with(in_a_name))
                        || code.contains(&format!("CacheStore::{call}"))
                };
                if calls.iter().any(reads) {
                    found.insert(name);
                }
            }
        }
    }
    let listed = READS_ROWS.map(|(file, _)| file.to_owned());
    assert_eq!(found, listed.into_iter().collect());
}
