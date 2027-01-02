//! DB-backed integration tests for the event-log applier, which now lives
//! in `sync-engine`. They drive the real `EventLogApplier` against the
//! real `DesktopSyncStore` + `LocalAdapter` over a migrated in-memory
//! SQLite, with an in-memory keychain (`FakeSecrets`) so credential events
//! don't touch the OS store. Moved here when the applier was extracted —
//! same assertions; only the applier construction changed (it now goes
//! through `make_applier`, which wires up the two platform seams).

use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::{Calendar, ColorLabel, Event, Reminder};
use chrono::{TimeZone, Utc};
use rusqlite::params;
use sync_core::{DeviceId, EventEnvelope, EventPayload, IdPayload, SettingsPayload, SyncEvent};
use sync_engine::test_support::FakeSecrets;
use sync_engine::{change_of, EventLogApplier, PassContext};

use crate::conflicts::ConflictKind;
use crate::db::SharedConn;
use crate::event_log::DesktopSyncStore;
use crate::user_prefs::UserPrefsRepo;

/// Set up an in-memory DB + adapter for the test. The
/// LocalAdapter's `open_test_db` already runs every migration
/// including 0012 (sync_applied_events), so the applier can
/// write its idempotency rows.
fn fixture() -> (Arc<LocalAdapter>, SharedConn) {
    let shared = adapter_local::test_support::open_test_db();
    let adapter = Arc::new(LocalAdapter::new(shared.clone()));
    (adapter, shared)
}

/// Build a real `EventLogApplier` over the desktop store + an in-memory
/// keychain. Takes references so call sites keep their `db` / `adapter`
/// handles for post-apply assertions.
fn make_applier(db: &SharedConn, adapter: &Arc<LocalAdapter>, device: DeviceId) -> EventLogApplier {
    let store = Arc::new(DesktopSyncStore::new(db.clone(), Arc::clone(adapter)));
    EventLogApplier::new(
        store,
        Arc::new(FakeSecrets::default()),
        Arc::clone(adapter),
        device,
    )
}

fn fixture_event(id: &str, calendar_id: &str) -> Event {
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
        pending: None,
        was: None,
        zones_read_only: false,
        organized_elsewhere: false,
        id: id.into(),
        calendar_id: calendar_id.into(),
        title: "Synced from elsewhere".into(),
        description: None,
        location: None,
        start: Utc.with_ymd_and_hms(2026, 5, 12, 9, 0, 0).unwrap(),
        end: Utc.with_ymd_and_hms(2026, 5, 12, 10, 0, 0).unwrap(),
        all_day: false,
        recurrence: None,
        tzid: None,
        end_tzid: None,
        color_label: None,
        color_hex: None,
        reminders: Vec::<Reminder>::new(),
        sound: None,
        attendees: Vec::new(),
        send_invitations: false,
        truncate_tail_overrides: false,
        accepts_exception_loss: false,
        moved_occurrences: Vec::new(),
        deletions_not_restored: Vec::new(),
        deletions_left: Vec::new(),
        last_look_error: None,
        created_at: Utc.with_ymd_and_hms(2026, 5, 12, 9, 0, 0).unwrap(),
        updated_at: Utc.with_ymd_and_hms(2026, 5, 12, 9, 0, 0).unwrap(),
        etag: None,
        organizer: None,
        attendee_responses: Vec::new(),
        cancelled: false,
        scheduling_silenced: false,
        invites_by_file: false,
        ical_uid: None,
    }
}

fn fixture_envelope(device_id: DeviceId, event: SyncEvent, timestamp_secs: i64) -> EventEnvelope {
    EventEnvelope {
        id: format!("evt_{:013x}", timestamp_secs),
        device_id,
        timestamp: Utc.timestamp_opt(timestamp_secs, 0).unwrap(),
        event,
    }
}

fn fixture_calendar(id: &str) -> Calendar {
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
        name: "From remote".into(),
        color: None,
        read_only: false,
        default_sound: None,
        invitation_import: Default::default(),
        keeps_uid: false,
        time_zones: cal_core::CalendarZones::Every,
        end_zone: true,
        occurrence_zone: false,
        clears_zone: true,
        organized_by_account: false,
    }
}

#[test]
fn apply_event_created_inserts_row() {
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    // Need a calendar locally for the FK to succeed —
    // apply CalendarCreated first.
    let cal = fixture_calendar("cal-x");
    let env_cal = fixture_envelope(
        other.clone(),
        SyncEvent::CalendarCreated(EventPayload::new(
            cal.id.clone(),
            serde_json::to_value(&cal).unwrap(),
        )),
        1000,
    );
    let env_ev = fixture_envelope(
        other,
        SyncEvent::EventCreated(EventPayload::new(
            "ev-1".into(),
            serde_json::to_value(fixture_event("ev-1", "cal-x")).unwrap(),
        )),
        2000,
    );

    let report = applier
        .apply_envelopes(vec![env_ev, env_cal]) // out of order on purpose
        .unwrap();
    assert_eq!(report.applied, 2);
    assert_eq!(report.skipped_already_applied, 0);
    assert_eq!(report.failed, 0);

    // Row should be queryable from SQLite.
    let conn = db.lock().unwrap();
    let title: String = conn
        .query_row(
            "SELECT title FROM events WHERE id = ?",
            params!["ev-1"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(title, "Synced from elsewhere");
}

#[test]
fn applying_same_envelope_twice_is_idempotent() {
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    let cal = fixture_calendar("cal-x");
    let envelopes = vec![
        fixture_envelope(
            other.clone(),
            SyncEvent::CalendarCreated(EventPayload::new(
                cal.id.clone(),
                serde_json::to_value(&cal).unwrap(),
            )),
            1000,
        ),
        fixture_envelope(
            other,
            SyncEvent::EventCreated(EventPayload::new(
                "ev-1".into(),
                serde_json::to_value(fixture_event("ev-1", "cal-x")).unwrap(),
            )),
            2000,
        ),
    ];

    let first = applier.apply_envelopes(envelopes.clone()).unwrap();
    assert_eq!(first.applied, 2);

    let second = applier.apply_envelopes(envelopes).unwrap();
    // Second pass: both rows hit sync_applied_events.
    assert_eq!(second.applied, 0);
    assert_eq!(second.skipped_already_applied, 2);
}

#[test]
fn applying_own_device_envelopes_skips_them() {
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me.clone());

    let cal = fixture_calendar("cal-x");
    // Both envelopes from this device — the applier should
    // count them as `skipped_own` and not touch the DB.
    let envelopes = vec![
        fixture_envelope(
            me.clone(),
            SyncEvent::CalendarCreated(EventPayload::new(
                cal.id.clone(),
                serde_json::to_value(&cal).unwrap(),
            )),
            1000,
        ),
        fixture_envelope(
            me,
            SyncEvent::EventCreated(EventPayload::new(
                "ev-1".into(),
                serde_json::to_value(fixture_event("ev-1", "cal-x")).unwrap(),
            )),
            2000,
        ),
    ];
    let report = applier.apply_envelopes(envelopes).unwrap();
    assert_eq!(report.applied, 0);
    assert_eq!(report.skipped_own, 2);
    // Calendar table is empty — own-device envelopes never
    // touched it.
    let conn = db.lock().unwrap();
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM calendars WHERE id = 'cal-x'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn apply_event_deleted_removes_row() {
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    let cal = fixture_calendar("cal-x");
    // Apply create + delete.
    applier
        .apply_envelopes(vec![
            fixture_envelope(
                other.clone(),
                SyncEvent::CalendarCreated(EventPayload::new(
                    cal.id.clone(),
                    serde_json::to_value(&cal).unwrap(),
                )),
                1000,
            ),
            fixture_envelope(
                other.clone(),
                SyncEvent::EventCreated(EventPayload::new(
                    "ev-1".into(),
                    serde_json::to_value(fixture_event("ev-1", "cal-x")).unwrap(),
                )),
                2000,
            ),
            fixture_envelope(
                other,
                SyncEvent::EventDeleted(IdPayload { id: "ev-1".into() }),
                3000,
            ),
        ])
        .unwrap();

    let conn = db.lock().unwrap();
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM events WHERE id = 'ev-1'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn apply_color_label_created_inserts_row() {
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    let label = ColorLabel {
        id: cal_core::ColorLabelId::new("lbl-a"),
        name: "Work".into(),
        hex: "#ff0000".into(),
        ad_hoc: false,
    };
    let env = fixture_envelope(
        other,
        SyncEvent::ColorLabelCreated(EventPayload::new(
            "lbl-a".into(),
            serde_json::to_value(&label).unwrap(),
        )),
        1000,
    );
    applier.apply_envelopes(vec![env]).unwrap();

    let conn = db.lock().unwrap();
    let name: String = conn
        .query_row(
            "SELECT name FROM color_labels WHERE id = ?",
            params!["lbl-a"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(name, "Work");
}

#[test]
fn settings_updated_writes_user_prefs() {
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    let env = fixture_envelope(
        other.clone(),
        SyncEvent::SettingsUpdated(SettingsPayload {
            key: "view.startOnToday".into(),
            value: serde_json::json!(true),
        }),
        1000,
    );
    let env_delete = fixture_envelope(
        other,
        SyncEvent::SettingsUpdated(SettingsPayload {
            key: "view.weekNumbers".into(),
            value: serde_json::Value::Null,
        }),
        2000,
    );
    // Pre-seed a value the delete event will remove.
    {
        let shared = db.clone();
        let repo = UserPrefsRepo::new(&shared);
        repo.set("view.weekNumbers", "true").unwrap();
    }

    let report = applier.apply_envelopes(vec![env, env_delete]).unwrap();

    let shared = db.clone();
    let repo = UserPrefsRepo::new(&shared);
    // The set event arrived as a bool — encoded as "true".
    let start_on_today = repo.get("view.startOnToday").unwrap();
    assert_eq!(start_on_today.as_deref(), Some("true"));
    // The delete event wiped the seeded row.
    assert!(repo.get("view.weekNumbers").unwrap().is_none());
    // …and the report NAMES both keys. The frontend holds these settings in
    // memory and would otherwise show the old value until the next launch;
    // a count could not tell it what to re-read. A delete counts too — the
    // key going away is a change like any other.
    assert_eq!(
        report.settings_keys,
        vec![
            "view.startOnToday".to_string(),
            "view.weekNumbers".to_string(),
        ],
    );
}

#[test]
fn a_settings_event_that_did_not_land_is_not_reported() {
    // Own-device envelopes were applied at write time, so the loopback pass
    // changes nothing — announcing them would make every device re-read its
    // own settings after every round it pushed.
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me.clone());

    let mine = fixture_envelope(
        me,
        SyncEvent::SettingsUpdated(SettingsPayload {
            key: "tasks.twoLevelPriority".into(),
            value: serde_json::json!("true"),
        }),
        1000,
    );

    let report = applier.apply_envelopes(vec![mine]).unwrap();

    assert_eq!(report.skipped_own, 1);
    assert!(report.settings_keys.is_empty());
}

#[test]
fn a_day_marker_round_says_so_and_writes_both_halves() {
    // The whole point of markers being synced: a day ticked on another device
    // has to reach this one. The rows landing is half of it — the running app
    // holds them in memory, so the round also has to SAY it carried them, or
    // the desktop shows an unmarked day until the next launch.
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    let marker = cal_core::DayMarker {
        id: "mrk-sport".into(),
        name: "Sport".into(),
        symbol: Some("S".into()),
        color_label: None,
        position: 0,
        created_at: Utc.timestamp_opt(1000, 0).unwrap(),
        updated_at: Utc.timestamp_opt(1000, 0).unwrap(),
    };
    let log = cal_core::DayLog {
        day: chrono::NaiveDate::from_ymd_opt(2026, 8, 17).unwrap(),
        markers: vec!["mrk-sport".into()],
        rating: None,
        updated_at: Utc.timestamp_opt(2000, 0).unwrap(),
    };

    let report = applier
        .apply_envelopes(vec![
            fixture_envelope(
                other.clone(),
                SyncEvent::DayMarkerWritten(EventPayload::new(
                    marker.id.clone(),
                    serde_json::to_value(&marker).unwrap(),
                )),
                1000,
            ),
            fixture_envelope(
                other,
                SyncEvent::DayLogSet(EventPayload::new(
                    log.day.to_string(),
                    serde_json::to_value(&log).unwrap(),
                )),
                2000,
            ),
        ])
        .unwrap();

    assert_eq!(report.applied, 2);
    assert!(report.day_markers_touched);

    // Both halves are really on disk — a flag with nothing behind it would
    // just make every device re-read the same empty day.
    let stored = adapter.list_day_markers().unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Sport");
    let stored_log = adapter.day_log(log.day).unwrap();
    assert_eq!(stored_log.markers, vec!["mrk-sport".to_string()]);
}

#[test]
fn a_round_without_day_markers_stays_quiet() {
    // Almost every round. The flag has to be false so a frontend does not
    // re-read the vocabulary after every quiet sync.
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    let report = applier
        .apply_envelopes(vec![fixture_envelope(
            other,
            SyncEvent::SettingsUpdated(SettingsPayload {
                key: "view.startOnToday".into(),
                value: serde_json::json!(true),
            }),
            1000,
        )])
        .unwrap();

    assert_eq!(report.applied, 1);
    assert!(!report.day_markers_touched);
}

#[test]
fn unsupported_variants_count_as_skipped_not_failed() {
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    let env = fixture_envelope(
        other,
        SyncEvent::ShortcutSet(sync_core::ShortcutPayload {
            action: "event.save".into(),
            binding: "Mod+S".into(),
        }),
        1000,
    );
    let report = applier.apply_envelopes(vec![env]).unwrap();
    // We don't have a shortcut store yet — counted as
    // skipped_unsupported, not failed.
    assert_eq!(report.applied, 0);
    assert_eq!(report.skipped_unsupported, 1);
    assert_eq!(report.failed, 0);
}

#[test]
fn apply_section_created_then_deleted() {
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    // Seed the owning list so the section's FK is satisfied.
    let list = cal_core::TaskList {
        color_label: None,
        id: "list-1".into(),
        name: "Inbox".into(),
        color: None,
        default_sound: None,
        embedded_in_calendar: None,
        parent_id: None,
        read_only: false,
    };
    adapter.upsert_task_list_from_sync(&list).unwrap();

    let section = cal_core::Section {
        id: "sec-1".into(),
        list_id: "list-1".into(),
        name: "Doing".into(),
        color_label: None,
        order: 0,
    };
    let create = fixture_envelope(
        other.clone(),
        SyncEvent::SectionCreated(EventPayload::new(
            "sec-1".into(),
            serde_json::to_value(&section).unwrap(),
        )),
        1000,
    );
    let report = applier.apply_envelopes(vec![create]).unwrap();
    assert_eq!(report.applied, 1);
    assert_eq!(
        adapter.get_section_by_id("sec-1").unwrap().unwrap().name,
        "Doing",
    );

    let delete = fixture_envelope(
        other,
        SyncEvent::SectionDeleted(IdPayload { id: "sec-1".into() }),
        2000,
    );
    let report = applier.apply_envelopes(vec![delete]).unwrap();
    assert_eq!(report.applied, 1);
    assert!(adapter.get_section_by_id("sec-1").unwrap().is_none());
}

// -----------------------------------------------------------------
// Field-level merge + conflict detection.
// -----------------------------------------------------------------

use crate::conflicts::ConflictsRepo;

fn seed_event(adapter: &Arc<LocalAdapter>, id: &str) {
    let cal = fixture_calendar("cal-merge");
    adapter.upsert_calendar_from_sync(&cal).unwrap();
    let mut ev = fixture_event(id, "cal-merge");
    ev.title = "Original".into();
    ev.location = Some("Room A".into());
    // Seed a known updated_at so the merge timestamp math is
    // deterministic.
    ev.updated_at = Utc.with_ymd_and_hms(2026, 5, 12, 9, 0, 0).unwrap();
    adapter.upsert_event_from_sync(&ev).unwrap();
}

#[test]
fn merge_auto_merges_when_local_was_updated_before_envelope() {
    // Local last edited at T1 = 09:00. Remote envelope at T2 = 10:00.
    // The remote update is "newer" — auto-merge takes the remote
    // value for the differing field; no conflict recorded.
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let other = DeviceId::from_string("dev-other".into());
    let applier = make_applier(&db, &adapter, me);

    seed_event(&adapter, "ev-merge-1");

    // Build the patch — only the title changed remotely.
    let env = fixture_envelope(
        other.clone(),
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-merge-1".into(),
            serde_json::json!({
                "title": "Updated remotely",
            }),
        )),
        // 10:00:00 UTC == 2026-05-12T10:00:00Z
        Utc.with_ymd_and_hms(2026, 5, 12, 10, 0, 0)
            .unwrap()
            .timestamp(),
    );

    let report = applier.apply_envelopes(vec![env]).unwrap();
    assert_eq!(report.applied, 1);

    // Local row reflects the remote title; location preserved.
    let row = adapter.get_event_by_id("ev-merge-1").unwrap().unwrap();
    assert_eq!(row.title, "Updated remotely");
    assert_eq!(row.location.as_deref(), Some("Room A"));

    // No conflict recorded.
    let shared = db.clone();
    let repo = ConflictsRepo::new(&shared);
    assert_eq!(repo.unresolved_count().unwrap(), 0);
}

#[test]
fn merge_records_conflict_when_local_was_updated_after_envelope() {
    // Local last edited at T2 = 11:00 (e.g. user just made a
    // change). Remote envelope arrives with timestamp T1 = 10:00
    // — divergent timelines on the same field. The merge keeps
    // the local value and records a conflict row.
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let other = DeviceId::from_string("dev-other".into());
    let applier = make_applier(&db, &adapter, me);

    // Seed with a row whose updated_at is at T2.
    let cal = fixture_calendar("cal-conflict");
    adapter.upsert_calendar_from_sync(&cal).unwrap();
    let mut ev = fixture_event("ev-conflict", "cal-conflict");
    ev.title = "Local title".into();
    ev.updated_at = Utc.with_ymd_and_hms(2026, 5, 12, 11, 0, 0).unwrap();
    adapter.upsert_event_from_sync(&ev).unwrap();

    // Remote envelope at T1 (older than local's updated_at).
    let env = fixture_envelope(
        other,
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-conflict".into(),
            serde_json::json!({
                "title": "Remote title",
            }),
        )),
        Utc.with_ymd_and_hms(2026, 5, 12, 10, 0, 0)
            .unwrap()
            .timestamp(),
    );

    applier.apply_envelopes(vec![env]).unwrap();

    // Local row keeps its value.
    let row = adapter.get_event_by_id("ev-conflict").unwrap().unwrap();
    assert_eq!(row.title, "Local title");

    // A conflict row was recorded.
    let shared = db.clone();
    let repo = ConflictsRepo::new(&shared);
    let conflicts = repo.list_unresolved().unwrap();
    assert_eq!(conflicts.len(), 1);
    let c = &conflicts[0];
    assert_eq!(c.field, "title");
    assert_eq!(c.row_kind, ConflictKind::Event);
    assert_eq!(c.row_id, "ev-conflict");
    // Values are JSON-encoded strings, so `"Local title"` not
    // `Local title`.
    assert_eq!(c.local_value.as_deref(), Some("\"Local title\""));
    assert_eq!(c.remote_value.as_deref(), Some("\"Remote title\""));
}

#[test]
fn merge_only_touches_changed_fields() {
    // Patch carries the full row but only the title differs from
    // local. Other fields (location, start, end) shouldn't
    // produce conflicts even when local's updated_at is newer —
    // they're equal, so the diff check short-circuits.
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let other = DeviceId::from_string("dev-other".into());
    let applier = make_applier(&db, &adapter, me);

    let cal = fixture_calendar("cal-equal");
    adapter.upsert_calendar_from_sync(&cal).unwrap();
    let mut ev = fixture_event("ev-equal", "cal-equal");
    ev.title = "Local".into();
    ev.location = Some("Room X".into());
    ev.updated_at = Utc.with_ymd_and_hms(2026, 5, 12, 11, 0, 0).unwrap();
    adapter.upsert_event_from_sync(&ev).unwrap();

    // Remote patch carries the FULL row (which is how the
    // current writer emits) but only the title differs.
    let mut patched = ev.clone();
    patched.title = "Remote".into();
    let env = fixture_envelope(
        other,
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-equal".into(),
            serde_json::to_value(&patched).unwrap(),
        )),
        // Envelope older than local's updated_at → conflict
        // territory.
        Utc.with_ymd_and_hms(2026, 5, 12, 10, 0, 0)
            .unwrap()
            .timestamp(),
    );

    applier.apply_envelopes(vec![env]).unwrap();
    let shared = db.clone();
    let repo = ConflictsRepo::new(&shared);
    let conflicts = repo.list_unresolved().unwrap();
    // Exactly one conflict: the title. Location / start / end
    // matched on both sides so no conflict for those.
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].field, "title");
}

#[test]
fn merge_skips_conflict_detection_on_metadata_fields() {
    // `updated_at` / `created_at` / `etag` diverge mechanically.
    // The applier silently takes the remote value for these,
    // never as a user-facing conflict.
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let other = DeviceId::from_string("dev-other".into());
    let applier = make_applier(&db, &adapter, me);

    let cal = fixture_calendar("cal-meta");
    adapter.upsert_calendar_from_sync(&cal).unwrap();
    let mut ev = fixture_event("ev-meta", "cal-meta");
    ev.updated_at = Utc.with_ymd_and_hms(2026, 5, 12, 11, 0, 0).unwrap();
    ev.etag = Some("local-etag".into());
    adapter.upsert_event_from_sync(&ev).unwrap();

    // Remote patch: only `updated_at` differs (an "older" T1).
    let env = fixture_envelope(
        other,
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-meta".into(),
            serde_json::json!({
                "updated_at": "2026-05-12T10:00:00Z",
                "etag": "remote-etag",
            }),
        )),
        Utc.with_ymd_and_hms(2026, 5, 12, 10, 0, 0)
            .unwrap()
            .timestamp(),
    );
    applier.apply_envelopes(vec![env]).unwrap();

    // No conflict surfaced for metadata-only divergence.
    let shared = db.clone();
    let repo = ConflictsRepo::new(&shared);
    assert_eq!(repo.unresolved_count().unwrap(), 0);
}

#[test]
fn merge_falls_back_to_upsert_when_local_row_absent() {
    // Apply an `EventUpdated` before the corresponding
    // `EventCreated`. The merge path detects "no local row",
    // falls back to the regular upsert with the full payload —
    // same end state as if Created had arrived.
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let other = DeviceId::from_string("dev-other".into());
    let applier = make_applier(&db, &adapter, me);

    let cal = fixture_calendar("cal-absent");
    adapter.upsert_calendar_from_sync(&cal).unwrap();

    let new_event = fixture_event("ev-absent", "cal-absent");
    let env = fixture_envelope(
        other,
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-absent".into(),
            serde_json::to_value(&new_event).unwrap(),
        )),
        Utc.with_ymd_and_hms(2026, 5, 12, 10, 0, 0)
            .unwrap()
            .timestamp(),
    );
    applier.apply_envelopes(vec![env]).unwrap();

    let row = adapter.get_event_by_id("ev-absent").unwrap().unwrap();
    assert_eq!(row.title, "Synced from elsewhere");
}

/// The canonical field-level-merge scenario from DESIGN.md
/// §19.3: two devices each touch a different field of the
/// same event; both edits arrive at this device and both
/// must land without raising a conflict. This is the
/// promise that distinguishes Aperio from last-write-wins
/// designs.
#[test]
fn merge_concurrent_edits_to_different_fields_both_land() {
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let device_a = DeviceId::from_string("dev-a".into());
    let device_b = DeviceId::from_string("dev-b".into());
    let applier = make_applier(&db, &adapter, me);
    seed_event(&adapter, "ev-multifield");

    // Device A pushes a title change at T1=10:00.
    let env_a = fixture_envelope(
        device_a,
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-multifield".into(),
            serde_json::json!({ "title": "Title from A" }),
        )),
        Utc.with_ymd_and_hms(2026, 5, 12, 10, 0, 0)
            .unwrap()
            .timestamp(),
    );
    // Device B pushes a location change at T2=11:00 — touches
    // a *different* field than device A.
    let env_b = fixture_envelope(
        device_b,
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-multifield".into(),
            serde_json::json!({ "location": "Room from B" }),
        )),
        Utc.with_ymd_and_hms(2026, 5, 12, 11, 0, 0)
            .unwrap()
            .timestamp(),
    );

    applier.apply_envelopes(vec![env_a, env_b]).unwrap();

    // Both edits landed.
    let row = adapter.get_event_by_id("ev-multifield").unwrap().unwrap();
    assert_eq!(row.title, "Title from A");
    assert_eq!(row.location.as_deref(), Some("Room from B"));

    // No conflicts — the edits touched disjoint fields, so
    // the per-field "remote vs local" check never had a
    // reason to fire.
    let shared = db.clone();
    let repo = ConflictsRepo::new(&shared);
    assert_eq!(repo.unresolved_count().unwrap(), 0);
}

/// Order-independence of the previous scenario. Applying
/// device B's envelope first then device A's should produce
/// the same end state. Two devices reaching cluster-wide
/// consistency via the event log must not depend on the
/// order envelopes happen to be downloaded in.
#[test]
fn merge_concurrent_edits_converge_regardless_of_apply_order() {
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let device_a = DeviceId::from_string("dev-a".into());
    let device_b = DeviceId::from_string("dev-b".into());
    let applier = make_applier(&db, &adapter, me);
    seed_event(&adapter, "ev-order");

    let env_a = fixture_envelope(
        device_a,
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-order".into(),
            serde_json::json!({ "title": "Title from A" }),
        )),
        Utc.with_ymd_and_hms(2026, 5, 12, 10, 0, 0)
            .unwrap()
            .timestamp(),
    );
    let env_b = fixture_envelope(
        device_b,
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-order".into(),
            serde_json::json!({ "location": "Room from B" }),
        )),
        Utc.with_ymd_and_hms(2026, 5, 12, 11, 0, 0)
            .unwrap()
            .timestamp(),
    );

    // Apply in REVERSE order — B then A.
    applier.apply_envelopes(vec![env_b, env_a]).unwrap();

    let row = adapter.get_event_by_id("ev-order").unwrap().unwrap();
    assert_eq!(row.title, "Title from A");
    assert_eq!(row.location.as_deref(), Some("Room from B"));
    let shared = db.clone();
    let repo = ConflictsRepo::new(&shared);
    assert_eq!(repo.unresolved_count().unwrap(), 0);
}

/// Successive updates from the same device to the same
/// field LWW correctly — the second envelope's value wins,
/// no conflicts. Covers the simple "device A made two edits
/// in a row to the title; we get both eventually" case.
#[test]
fn merge_sequential_updates_from_same_device_last_write_wins() {
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let device_a = DeviceId::from_string("dev-a".into());
    let applier = make_applier(&db, &adapter, me);
    seed_event(&adapter, "ev-lww");

    let env_t1 = fixture_envelope(
        device_a.clone(),
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-lww".into(),
            serde_json::json!({ "title": "First edit" }),
        )),
        Utc.with_ymd_and_hms(2026, 5, 12, 10, 0, 0)
            .unwrap()
            .timestamp(),
    );
    let env_t2 = fixture_envelope(
        device_a,
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-lww".into(),
            serde_json::json!({ "title": "Second edit" }),
        )),
        Utc.with_ymd_and_hms(2026, 5, 12, 11, 0, 0)
            .unwrap()
            .timestamp(),
    );

    applier.apply_envelopes(vec![env_t1, env_t2]).unwrap();

    let row = adapter.get_event_by_id("ev-lww").unwrap().unwrap();
    assert_eq!(row.title, "Second edit");
    let shared = db.clone();
    let repo = ConflictsRepo::new(&shared);
    assert_eq!(repo.unresolved_count().unwrap(), 0);
}

/// AccountCreated from another device should land as an
/// upsert in the local `accounts` table; AccountUpdated
/// on the same id mutates the row; AccountDeleted drops it.
#[test]
fn account_events_round_trip_through_applier() {
    use sync_core::AccountPayload;
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    let envs = vec![
        fixture_envelope(
            other.clone(),
            SyncEvent::AccountCreated(AccountPayload {
                id: "acc-1".into(),
                adapter_kind: "server".into(),
                display_name: "Work".into(),
                config_json: r#"{"server_url":"https://dav.example.com"}"#.into(),
                created_at: "2026-05-12T09:14:22Z".into(),
                updated_at: "2026-05-12T09:14:22Z".into(),
            }),
            1000,
        ),
        fixture_envelope(
            other.clone(),
            SyncEvent::AccountUpdated(AccountPayload {
                id: "acc-1".into(),
                adapter_kind: "server".into(),
                display_name: "Work (renamed)".into(),
                config_json: r#"{"server_url":"https://dav.example.com"}"#.into(),
                created_at: "2026-05-12T09:14:22Z".into(),
                updated_at: "2026-05-12T09:20:00Z".into(),
            }),
            2000,
        ),
    ];
    let report = applier.apply_envelopes(envs).unwrap();
    assert_eq!(report.applied, 2);
    assert_eq!(report.failed, 0);

    let conn = db.lock().unwrap();
    let name: String = conn
        .query_row(
            "SELECT display_name FROM accounts WHERE id = ?",
            params!["acc-1"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(name, "Work (renamed)");
    drop(conn);

    let env_del = fixture_envelope(
        other,
        SyncEvent::AccountDeleted(IdPayload { id: "acc-1".into() }),
        3000,
    );
    let report = applier.apply_envelopes(vec![env_del]).unwrap();
    assert_eq!(report.applied, 1);

    let conn = db.lock().unwrap();
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM accounts WHERE id = ?",
            params!["acc-1"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

/// The whole event-group chain over the real applier: one device groups, the
/// other applies, and what the second device ends up holding is what the first
/// one said.
///
/// Every layer of this has unit tests of its own; none of them proves the
/// layers are wired to each other. This is the only test that goes through the
/// real `EventLogApplier`, the real store and the real migrations, so a wire
/// crossed between `SyncEvent`, the applier arm and the adapter's writer shows
/// up here and nowhere else.
///
/// ## Two clocks, one scale
///
/// The group carries its own `updated_at`; the dissolve carries only an id, so
/// its authority is the ENVELOPE's timestamp. Those are two different fields,
/// and this test has to keep them on one scale — the first version did not,
/// and "failed" purely because `fixture_envelope` counts seconds from 1970
/// while the repository stamps `Utc::now()`.
///
/// In production they agree by construction: both are the emitting device's
/// wall clock, taken at the same moment as the mutation, and an envelope is
/// stamped no earlier than the change it carries. So a dissolve's tombstone is
/// never older than the state it dissolves.
#[test]
fn a_group_travels_between_devices_and_a_dissolve_sticks() {
    use crate::event_groups::EventGroupsRepo;
    use cal_core::{EventGroup, EventGroupMember};

    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me);

    // The group as the other device wrote it, stamped on the envelope scale
    // (see above). Built as the value that actually travels rather than
    // through the repository, so the payload is the wire shape and the
    // timestamps stay comparable with the envelopes below.
    let at = |secs: i64| Utc.timestamp_opt(secs, 0).unwrap().to_rfc3339();
    let member = |calendar: &str, event: &str| EventGroupMember {
        calendar_id: calendar.into(),
        event_id: event.into(),
        title: "Wochenplanung".into(),
        starts_at: "2026-08-10T08:00:00Z".into(),
        added_at: at(1000),
    };
    let group = EventGroup {
        id: "g-shared".into(),
        created_at: at(1000),
        updated_at: at(1000),
        members: vec![member("work", "ev-a"), member("private", "ev-b")],
    };

    let env = fixture_envelope(
        other.clone(),
        SyncEvent::EventGroupUpdated(EventPayload::new(
            group.id.clone(),
            serde_json::to_value(&group).unwrap(),
        )),
        1000,
    );
    let report = applier.apply_envelopes(vec![env.clone()]).unwrap();
    assert_eq!(report.applied, 1, "the group event must be understood");
    assert_eq!(report.failed, 0);

    // This device now holds the same group, read back through the same
    // repository the UI uses.
    let here = EventGroupsRepo::new(&db).get(&group.id).unwrap().unwrap();
    assert_eq!(here.members.len(), 2);
    assert!(here.members.iter().any(|m| m.event_id == "ev-a"));

    // Replaying the same envelope changes nothing — idempotency is what makes
    // re-downloading a log file safe.
    let again = applier.apply_envelopes(vec![env]).unwrap();
    assert_eq!(again.applied, 0);
    assert_eq!(again.skipped_already_applied, 1);

    // The other device dissolves it.
    let dissolve = fixture_envelope(
        other.clone(),
        SyncEvent::EventGroupDissolved(IdPayload {
            id: group.id.clone(),
        }),
        2000,
    );
    applier.apply_envelopes(vec![dissolve]).unwrap();
    assert_eq!(EventGroupsRepo::new(&db).get(&group.id).unwrap(), None);

    // And an UPDATE written before that device heard about the dissolve — the
    // straggler that used to bring the group back to life on this device only.
    let stale = fixture_envelope(
        other,
        SyncEvent::EventGroupUpdated(EventPayload::new(
            group.id.clone(),
            serde_json::to_value(&group).unwrap(),
        )),
        1500,
    );
    applier.apply_envelopes(vec![stale]).unwrap();
    assert_eq!(
        EventGroupsRepo::new(&db).get(&group.id).unwrap(),
        None,
        "a dissolved group must stay dissolved",
    );
}

// ---- The row's clock (DESIGN-sync-snapshot-coverage.md, review round 1 of
// #130; Toni, 2026-10-30: fix it in this PR) -----------------------------

fn set_start_on_today(device: &DeviceId, value: bool, at: i64) -> EventEnvelope {
    fixture_envelope(
        device.clone(),
        SyncEvent::SettingsUpdated(SettingsPayload {
            key: "view.startOnToday".into(),
            value: serde_json::json!(value),
        }),
        at,
    )
}

fn label_event(id: &str, name: &str, at: i64, created: bool) -> EventEnvelope {
    let label = ColorLabel {
        id: cal_core::ColorLabelId::new(id),
        name: name.into(),
        hex: "#ff0000".into(),
        ad_hoc: false,
    };
    let payload = EventPayload::new(id.into(), serde_json::to_value(&label).unwrap());
    fixture_envelope(
        DeviceId::from_string("dev-other".into()),
        if created {
            SyncEvent::ColorLabelCreated(payload)
        } else {
            SyncEvent::ColorLabelUpdated(payload)
        },
        at,
    )
}

fn label_deleted(id: &str, at: i64) -> EventEnvelope {
    fixture_envelope(
        DeviceId::from_string("dev-other".into()),
        SyncEvent::ColorLabelDeleted(IdPayload { id: id.into() }),
        at,
    )
}

fn label_name(db: &SharedConn, id: &str) -> Option<String> {
    let conn = db.lock().unwrap();
    conn.query_row(
        "SELECT name FROM color_labels WHERE id = ?",
        params![id],
        |row| row.get(0),
    )
    .ok()
}

#[test]
fn an_older_setting_arriving_late_does_not_overwrite_a_newer_one() {
    // A whole-row kind: the newer change already reached the row, so a
    // change written earlier and uploaded late is skipped, in its own pass
    // as in a later one.
    let (adapter, db) = fixture();
    let other = DeviceId::from_string("dev-other".into());
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    applier
        .apply_envelopes(vec![set_start_on_today(&other, true, 2000)])
        .unwrap();
    let older = set_start_on_today(&other, false, 1000);
    let older_id = older.id.clone();
    let report = applier.apply_envelopes(vec![older]).unwrap();
    assert_eq!(report.skipped_older, 1);
    assert_eq!(report.applied, 0);
    let shared = db.clone();
    assert_eq!(
        UserPrefsRepo::new(&shared)
            .get("view.startOnToday")
            .unwrap()
            .as_deref(),
        Some("true"),
    );
    // Recorded as applied: a re-fetch does not weigh it again, and the
    // compactor counts it as held (else its file would never go).
    let recorded: i64 = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM sync_applied_events WHERE event_id = ?",
            params![older_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(recorded, 1);
}

#[test]
fn an_older_delete_spares_a_row_changed_after_it_and_a_delete_keeps_its_clock() {
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    // Changed at 2000; a delete from 1000 arriving late does not remove it.
    applier
        .apply_envelopes(vec![label_event("lbl-kept", "Arbeit", 2000, true)])
        .unwrap();
    applier
        .apply_envelopes(vec![label_deleted("lbl-kept", 1000)])
        .unwrap();
    assert_eq!(label_name(&db, "lbl-kept").as_deref(), Some("Arbeit"));
    // Deleted at 3000; a create from 2500 arriving late does not bring it back.
    applier
        .apply_envelopes(vec![
            label_event("lbl-gone", "Privat", 1000, true),
            label_deleted("lbl-gone", 3000),
        ])
        .unwrap();
    applier
        .apply_envelopes(vec![label_event("lbl-gone", "Privat", 2500, true)])
        .unwrap();
    assert_eq!(label_name(&db, "lbl-gone"), None);
}

/// An appointment in a calendar that is deleted can never be taken in, and counts as taken. One
/// whose calendar nobody has heard of may still get it.
#[test]
fn what_is_in_something_deleted_is_done_with() {
    let (adapter, db) = fixture();
    let device = DeviceId::from_string("other".into());
    let applier = make_applier(&db, &adapter, DeviceId::from_string("this".into()));
    let of = |id: &str, row: serde_json::Value| EventPayload::new(id.to_owned(), row);
    let calendar = serde_json::to_value(fixture_calendar("gone")).unwrap();
    let made = SyncEvent::CalendarCreated(of("gone", calendar));
    let deleted = SyncEvent::CalendarDeleted(IdPayload { id: "gone".into() });
    let event_in = |id: &str, calendar: &str| {
        let event = serde_json::to_value(fixture_event(id, calendar)).unwrap();
        SyncEvent::EventCreated(of(id, event))
    };
    let report = applier.apply_envelopes(vec![
        fixture_envelope(device.clone(), made, 1_000),
        fixture_envelope(device.clone(), deleted, 2_000),
    ]);
    assert_eq!(report.unwrap().applied, 2);

    let late = vec![
        fixture_envelope(device.clone(), event_in("late", "gone"), 3_000),
        fixture_envelope(device, event_in("early", "unheard-of"), 3_001),
    ];
    let report = applier.apply_envelopes(late.clone()).unwrap();
    assert_eq!(
        (report.applied, report.skipped_older, report.failed),
        (0, 1, 1)
    );
    let report = applier.apply_envelopes(late).unwrap();
    assert_eq!((report.skipped_already_applied, report.failed), (1, 1));
}

#[test]
fn an_older_update_of_a_kind_without_its_own_time_is_a_conflict_not_a_win() {
    // Colour labels have no `updated_at`; the merge used the envelope's own
    // time, so any late update won. With a clock, it is weighed like an
    // event's: the newer value stays and the user is asked.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    applier
        .apply_envelopes(vec![
            label_event("lbl-a", "Work", 1000, true),
            label_event("lbl-a", "Arbeit", 3000, false),
        ])
        .unwrap();
    let report = applier
        .apply_envelopes(vec![label_event("lbl-a", "Job", 2000, false)])
        .unwrap();
    assert_eq!(label_name(&db, "lbl-a").as_deref(), Some("Arbeit"));
    assert_eq!(report.conflicts, 1);
}

#[test]
fn the_catch_up_keeps_a_newer_row_quietly_and_brings_a_reverted_one_back() {
    // DESIGN-sync-snapshot-coverage.md (Toni, 2026-10-30): the catch-up
    // takes every event again — already applied ones too — and a change
    // wins only where it is newer than its row, without a conflict.
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let other = DeviceId::from_string("dev-other".into());
    let applier = make_applier(&db, &adapter, me);
    seed_event(&adapter, "ev-catch");
    let at = |hour: u32| {
        Utc.with_ymd_and_hms(2026, 5, 12, hour, 0, 0)
            .unwrap()
            .timestamp()
    };
    let title = |text: &str, hour: u32| {
        fixture_envelope(
            other.clone(),
            SyncEvent::EventUpdated(EventPayload::new(
                "ev-catch".into(),
                serde_json::json!({ "title": text }),
            )),
            at(hour),
        )
    };
    // Applied once at 10:00 …
    applier.apply_envelopes(vec![title("Zehn", 10)]).unwrap();
    // … then reverted under the record, as an old snapshot's upsert does.
    let mut reverted = adapter.get_event_by_id("ev-catch").unwrap().unwrap();
    reverted.title = "Original".into();
    reverted.updated_at = Utc.with_ymd_and_hms(2026, 5, 12, 9, 0, 0).unwrap();
    adapter.upsert_event_from_sync(&reverted).unwrap();

    // The catch-up: an older change (08:00) differs from the row and stays
    // out without a conflict; the applied 10:00 change comes back.
    let report = applier
        .catch_up_envelopes(
            vec![title("Acht", 8), title("Zehn", 10)],
            &PassContext::default(),
        )
        .unwrap();
    assert_eq!(report.conflicts, 0);
    assert_eq!(
        adapter.get_event_by_id("ev-catch").unwrap().unwrap().title,
        "Zehn",
    );
    let shared = db.clone();
    assert_eq!(ConflictsRepo::new(&shared).unresolved_count().unwrap(), 0);
}

#[test]
fn a_rows_clock_never_goes_back_and_a_field_merge_leaves_its_whole_row_time() {
    use sync_engine::{RowClock, RowWrite, SyncStore};
    let (adapter, db) = fixture();
    let store = DesktopSyncStore::new(db.clone(), Arc::clone(&adapter));
    let key = sync_core::RowKey {
        kind: "color_label",
        id: "lbl-a".into(),
    };
    let at = |secs: i64| Utc.timestamp_opt(secs, 0).unwrap();
    let clock = |changed: i64, written: Option<i64>| {
        Some(RowClock {
            changed: at(changed),
            written: written.map(at),
            deleted: false,
            seeded: false,
            fields: None,
        })
    };
    // A field merge alone writes no whole-row time.
    store
        .advance_row_clock(&key, at(2000), RowWrite::Fields(None))
        .unwrap();
    assert_eq!(store.row_clock(&key).unwrap(), clock(2000, None));
    // An older whole-row write: its time comes, the change time stays.
    store
        .advance_row_clock(&key, at(1000), RowWrite::Whole)
        .unwrap();
    assert_eq!(store.row_clock(&key).unwrap(), clock(2000, Some(1000)));
    // A newer field merge leaves the whole-row time.
    store
        .advance_row_clock(&key, at(3000), RowWrite::Fields(None))
        .unwrap();
    assert_eq!(store.row_clock(&key).unwrap(), clock(3000, Some(1000)));
    // Nothing goes back.
    store
        .advance_row_clock(&key, at(500), RowWrite::Whole)
        .unwrap();
    assert_eq!(store.row_clock(&key).unwrap(), clock(3000, Some(1000)));
}

#[test]
fn a_delete_wins_over_a_newer_field_edit() {
    // An edit cannot bring the row back on the device that deleted it: if
    // the delete lost here, the two devices would part for good. It loses
    // only to a newer write of the whole row.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    applier
        .apply_envelopes(vec![
            label_event("lbl-edit", "Arbeit", 1000, true),
            label_event("lbl-edit", "Job", 3000, false),
        ])
        .unwrap();
    let report = applier
        .apply_envelopes(vec![label_deleted("lbl-edit", 2000)])
        .unwrap();
    assert_eq!(report.applied, 1);
    assert_eq!(label_name(&db, "lbl-edit"), None);
}

#[test]
fn an_older_create_does_not_overwrite_a_newer_appointment() {
    // An appointment keeps its own time: a snapshot wrote the row, not the
    // clock. A create from before it — a file the join fetches whole — is
    // older than the row and does not reset it.
    let (adapter, db) = fixture();
    seed_event(&adapter, "ev-newer");
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let mut created = fixture_event("ev-newer", "cal-merge");
    created.title = "Created".into();
    let report = applier
        .apply_envelopes(vec![fixture_envelope(
            DeviceId::from_string("dev-other".into()),
            SyncEvent::EventCreated(EventPayload::new(
                "ev-newer".into(),
                serde_json::to_value(&created).unwrap(),
            )),
            Utc.with_ymd_and_hms(2026, 5, 12, 8, 0, 0)
                .unwrap()
                .timestamp(),
        )])
        .unwrap();
    assert_eq!(report.skipped_older, 1);
    assert_eq!(
        adapter.get_event_by_id("ev-newer").unwrap().unwrap().title,
        "Original",
    );
}

fn set_interval(value: &str, at: i64) -> EventEnvelope {
    fixture_envelope(
        DeviceId::from_string("dev-other".into()),
        SyncEvent::SettingsUpdated(SettingsPayload {
            key: "sync.intervalMinutes".into(),
            value: serde_json::json!(value),
        }),
        at,
    )
}

fn interval(db: &SharedConn) -> Option<String> {
    UserPrefsRepo::new(db).get("sync.intervalMinutes").unwrap()
}

/// The clocks before this version: none.
fn forget_clocks(db: &SharedConn) {
    db.lock()
        .unwrap()
        .execute("DELETE FROM sync_row_clock", [])
        .unwrap();
}

#[test]
fn the_catch_up_leaves_a_row_of_unknown_time_as_it_is() {
    // A row no change has stamped (its clock came with this version) holds
    // what it applied or something newer, maybe from a file already gone:
    // an applied change is not taken again, its time becomes the clock.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    applier
        .apply_envelopes(vec![set_interval("30", 1000)])
        .unwrap();
    forget_clocks(&db);
    UserPrefsRepo::new(&db)
        .set("sync.intervalMinutes", "90")
        .unwrap();

    applier
        .catch_up_envelopes(vec![set_interval("30", 1000)], &PassContext::default())
        .unwrap();

    assert_eq!(interval(&db).as_deref(), Some("90"));
    // From here on the row has a time: an older change no longer wins.
    let report = applier
        .apply_envelopes(vec![set_interval("15", 500)])
        .unwrap();
    assert_eq!(report.skipped_older, 1);
    assert_eq!(interval(&db).as_deref(), Some("90"));
}

#[test]
fn the_catch_up_weighs_applied_changes_again_once_it_changed_the_row() {
    // A change never applied comes in between two applied ones: once it
    // changed the row, the later applied change is taken again, in order.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    applier
        .apply_envelopes(vec![set_interval("30", 1000), set_interval("60", 3000)])
        .unwrap();
    forget_clocks(&db);

    applier
        .catch_up_envelopes(
            vec![
                set_interval("30", 1000),
                set_interval("45", 2000),
                set_interval("60", 3000),
            ],
            &PassContext::default(),
        )
        .unwrap();

    assert_eq!(interval(&db).as_deref(), Some("60"));
}

// ---- Review round 2 of #130 --------------------------------------------

#[test]
fn an_older_merge_does_not_lower_the_rows_time() {
    // The merge took an older patch's `updated_at` as bookkeeping: the row
    // lost its time, and the next older change won over it.
    let (adapter, db) = fixture();
    seed_event(&adapter, "ev-time");
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let edit = |title: &str, hour: u32, minute: u32| {
        let at = Utc.with_ymd_and_hms(2026, 5, 12, hour, minute, 0).unwrap();
        fixture_envelope(
            DeviceId::from_string("dev-other".into()),
            SyncEvent::EventUpdated(EventPayload::new(
                "ev-time".into(),
                serde_json::json!({ "title": title, "updated_at": at.to_rfc3339() }),
            )),
            at.timestamp(),
        )
    };
    // The row is from 09:00; both edits are older.
    applier.apply_envelopes(vec![edit("Acht", 8, 0)]).unwrap();
    applier
        .apply_envelopes(vec![edit("Halb neun", 8, 30)])
        .unwrap();
    assert_eq!(
        adapter.get_event_by_id("ev-time").unwrap().unwrap().title,
        "Original",
    );
}

#[test]
fn the_catch_up_keeps_a_newer_row_against_this_devices_own_older_change() {
    // Our own change counts as applied: our rows hold it. On a row of
    // unknown time, holding something newer from a file already gone, it is
    // not taken again.
    let (adapter, db) = fixture();
    let me = DeviceId::from_string("dev-me".into());
    let applier = make_applier(&db, &adapter, me.clone());
    UserPrefsRepo::new(&db)
        .set("sync.intervalMinutes", "90")
        .unwrap();
    let own = fixture_envelope(
        me,
        SyncEvent::SettingsUpdated(SettingsPayload {
            key: "sync.intervalMinutes".into(),
            value: serde_json::json!("30"),
        }),
        1000,
    );

    applier
        .catch_up_envelopes(vec![own], &PassContext::default())
        .unwrap();

    assert_eq!(interval(&db).as_deref(), Some("90"));
}

#[test]
fn the_catch_up_keeps_a_row_set_again_after_an_applied_delete() {
    // A delete applied long ago, the label set again by a change whose file
    // is gone, no time known: the delete is not taken again.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    applier
        .apply_envelopes(vec![
            label_event("lbl-back", "Rot", 500, true),
            label_deleted("lbl-back", 1000),
        ])
        .unwrap();
    applier
        .apply_envelopes(vec![label_event("lbl-back", "Wieder da", 2000, true)])
        .unwrap();
    forget_clocks(&db);

    applier
        .catch_up_envelopes(
            vec![label_deleted("lbl-back", 1000)],
            &PassContext::default(),
        )
        .unwrap();

    assert_eq!(label_name(&db, "lbl-back").as_deref(), Some("Wieder da"));
}

#[test]
fn a_field_edit_does_not_bring_back_a_label_deleted_here() {
    // Review round 2 of #130: a merge onto a missing row upserted it, so the
    // device that deleted it had it again while the editing device deleted
    // it. Older or newer, the edit stays out.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    applier
        .apply_envelopes(vec![
            label_event("lbl-gone", "Rot", 1000, true),
            label_deleted("lbl-gone", 3000),
        ])
        .unwrap();

    let report = applier
        .apply_envelopes(vec![
            label_event("lbl-gone", "Älter", 2000, false),
            label_event("lbl-gone", "Neuer", 4000, false),
        ])
        .unwrap();

    assert_eq!(report.skipped_older, 2);
    assert_eq!(label_name(&db, "lbl-gone"), None);
}

#[test]
fn a_field_edit_does_not_bring_back_an_appointment_deleted_here() {
    let (adapter, db) = fixture();
    adapter
        .upsert_calendar_from_sync(&fixture_calendar("cal-gone"))
        .unwrap();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let other = DeviceId::from_string("dev-other".into());
    let row = fixture_event("ev-gone", "cal-gone");
    let full = || EventPayload::new("ev-gone".into(), serde_json::to_value(&row).unwrap());
    applier
        .apply_envelopes(vec![
            fixture_envelope(other.clone(), SyncEvent::EventCreated(full()), 1000),
            fixture_envelope(
                other.clone(),
                SyncEvent::EventDeleted(IdPayload {
                    id: "ev-gone".into(),
                }),
                3000,
            ),
        ])
        .unwrap();

    applier
        .apply_envelopes(vec![fixture_envelope(
            other,
            SyncEvent::EventUpdated(full()),
            4000,
        )])
        .unwrap();

    assert!(adapter.get_event_by_id("ev-gone").unwrap().is_none());
}

#[test]
fn a_device_catching_up_over_create_delete_and_a_later_edit_ends_deleted() {
    // A third device sees all three: it ends like the device that deleted
    // and the one that edited, deleted.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-third".into()));

    applier
        .catch_up_envelopes(
            vec![
                label_event("lbl-third", "Rot", 1000, true),
                label_deleted("lbl-third", 3000),
                label_event("lbl-third", "Neuer", 4000, false),
            ],
            &PassContext::default(),
        )
        .unwrap();

    assert_eq!(label_name(&db, "lbl-third"), None);
}

#[test]
fn a_snapshots_clocks_never_move_a_row_back() {
    use sync_engine::{RowClock, RowWrite, SyncStore};
    let (adapter, db) = fixture();
    let store = DesktopSyncStore::new(db.clone(), Arc::clone(&adapter));
    let at = |secs: i64| Utc.timestamp_opt(secs, 0).unwrap();
    let key = sync_core::RowKey {
        kind: "task_list",
        id: "list-1".into(),
    };
    store
        .advance_row_clock(&key, at(5000), RowWrite::Fields(None))
        .unwrap();
    store
        .advance_row_clocks(&[(
            key.clone(),
            RowClock {
                changed: at(3000),
                written: Some(at(2000)),
                deleted: false,
                seeded: false,
                fields: None,
            },
        )])
        .unwrap();
    assert_eq!(
        store.row_clock(&key).unwrap(),
        Some(RowClock {
            changed: at(5000),
            written: Some(at(2000)),
            deleted: false,
            seeded: false,
            fields: None,
        }),
    );
    assert_eq!(store.row_clocks().unwrap().len(), 1);
}

// ---- Review round 3 of #130 --------------------------------------------

#[test]
fn a_delete_takes_away_an_appointment_a_snapshot_brought_back() {
    // The row is there again, with its own time: the applied delete is
    // weighed, not taken as a row of unknown time.
    let (adapter, db) = fixture();
    adapter
        .upsert_calendar_from_sync(&fixture_calendar("cal-back"))
        .unwrap();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let other = DeviceId::from_string("dev-other".into());
    let row = fixture_event("ev-back", "cal-back");
    let delete = fixture_envelope(
        other.clone(),
        SyncEvent::EventDeleted(IdPayload {
            id: "ev-back".into(),
        }),
        3000,
    );
    applier
        .apply_envelopes(vec![
            fixture_envelope(
                other,
                SyncEvent::EventCreated(EventPayload::new(
                    "ev-back".into(),
                    serde_json::to_value(&row).unwrap(),
                )),
                1000,
            ),
            delete.clone(),
        ])
        .unwrap();
    forget_clocks(&db);
    adapter.upsert_event_from_sync(&row).unwrap();

    applier
        .catch_up_envelopes(vec![delete], &PassContext::default())
        .unwrap();

    assert!(adapter.get_event_by_id("ev-back").unwrap().is_none());
}

#[test]
fn an_appointment_moved_out_of_a_calendar_deleted_meanwhile_stays() {
    // Review round 3 of #130: the calendar's delete took the appointment
    // along, without a delete of its own; the move from another device
    // brings it into the other calendar there, so it must here too. Only a
    // row deleted itself keeps an edit out.
    let (adapter, db) = fixture();
    for id in ["cal-old", "cal-new"] {
        adapter
            .upsert_calendar_from_sync(&fixture_calendar(id))
            .unwrap();
    }
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let other = DeviceId::from_string("dev-other".into());
    let row = fixture_event("ev-moved", "cal-old");
    applier
        .apply_envelopes(vec![
            fixture_envelope(
                other.clone(),
                SyncEvent::EventCreated(EventPayload::new(
                    "ev-moved".into(),
                    serde_json::to_value(&row).unwrap(),
                )),
                1000,
            ),
            fixture_envelope(
                other.clone(),
                SyncEvent::CalendarDeleted(IdPayload {
                    id: "cal-old".into(),
                }),
                2000,
            ),
        ])
        .unwrap();
    assert!(adapter.get_event_by_id("ev-moved").unwrap().is_none());

    let mut moved = row.clone();
    moved.calendar_id = "cal-new".into();
    applier
        .apply_envelopes(vec![fixture_envelope(
            other,
            SyncEvent::EventUpdated(EventPayload::new(
                "ev-moved".into(),
                serde_json::to_value(&moved).unwrap(),
            )),
            3000,
        )])
        .unwrap();

    assert_eq!(
        adapter
            .get_event_by_id("ev-moved")
            .unwrap()
            .map(|event| event.calendar_id),
        Some("cal-new".to_string()),
    );
}

#[test]
fn the_delete_mark_follows_the_newest_whole_row_write() {
    use sync_engine::{RowWrite, SyncStore};
    let (adapter, db) = fixture();
    let store = DesktopSyncStore::new(db.clone(), Arc::clone(&adapter));
    let at = |secs: i64| Utc.timestamp_opt(secs, 0).unwrap();
    let key = sync_core::RowKey {
        kind: "color_label",
        id: "lbl-mark".into(),
    };
    let deleted = || store.row_clock(&key).unwrap().unwrap().deleted;
    store
        .advance_row_clock(&key, at(2000), RowWrite::Delete)
        .unwrap();
    assert!(deleted());
    store
        .advance_row_clock(&key, at(1000), RowWrite::Whole)
        .unwrap();
    assert!(deleted(), "an older write does not undo it");
    store
        .advance_row_clock(&key, at(3000), RowWrite::Whole)
        .unwrap();
    assert!(!deleted(), "a newer one does");
    store
        .advance_row_clock(&key, at(4000), RowWrite::Fields(None))
        .unwrap();
    assert!(!deleted(), "a field merge leaves it");
}

// ---- Review round 4 of #130 --------------------------------------------

#[test]
fn a_held_change_does_not_win_when_it_is_met_again() {
    // The seeded clock stood exactly on the change, and a snapshot carried
    // it on: a device meeting the change again, never applied there, took
    // it and went back to the older value. The clock goes just past it.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let old = set_interval("30", 1000);
    applier.apply_envelopes(vec![old.clone()]).unwrap();
    forget_clocks(&db);
    UserPrefsRepo::new(&db)
        .set("sync.intervalMinutes", "90")
        .unwrap();
    applier
        .catch_up_envelopes(vec![old.clone()], &PassContext::default())
        .unwrap();
    assert_eq!(interval(&db).as_deref(), Some("90"));
    // As on a device taking this one's snapshot: the change is new to it.
    db.lock()
        .unwrap()
        .execute("DELETE FROM sync_applied_events", [])
        .unwrap();

    applier.apply_envelopes(vec![old]).unwrap();

    assert_eq!(interval(&db).as_deref(), Some("90"));
}

#[test]
fn a_held_create_of_a_missing_row_marks_it_deleted() {
    // The create was applied, the row is gone: it was deleted after it, by
    // a change whose file is gone. A later edit must not bring it back.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let create = label_event("lbl-zombie", "Rot", 1000, true);
    applier.apply_envelopes(vec![create.clone()]).unwrap();
    forget_clocks(&db);
    db.lock()
        .unwrap()
        .execute("DELETE FROM color_labels WHERE id = 'lbl-zombie'", [])
        .unwrap();

    applier
        .catch_up_envelopes(vec![create], &PassContext::default())
        .unwrap();
    applier
        .apply_envelopes(vec![label_event("lbl-zombie", "Neu", 2000, false)])
        .unwrap();

    assert_eq!(label_name(&db, "lbl-zombie"), None);
}

#[test]
fn a_held_delete_of_a_row_made_again_is_not_marked_deleted() {
    // The row is there after an applied delete: it was made again, so its
    // newest whole-row write is no delete, and an edit moving it out of a
    // container deleted later still applies.
    use sync_engine::SyncStore;
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let delete = label_deleted("lbl-again", 2000);
    applier
        .apply_envelopes(vec![
            label_event("lbl-again", "Rot", 1000, true),
            delete.clone(),
        ])
        .unwrap();
    applier
        .apply_envelopes(vec![label_event("lbl-again", "Wieder", 3000, true)])
        .unwrap();
    forget_clocks(&db);

    applier
        .catch_up_envelopes(vec![delete], &PassContext::default())
        .unwrap();

    let store = DesktopSyncStore::new(db.clone(), Arc::clone(&adapter));
    let key = sync_core::RowKey {
        kind: "color_label",
        id: "lbl-again".into(),
    };
    assert!(!store.row_clock(&key).unwrap().unwrap().deleted);
    assert_eq!(label_name(&db, "lbl-again").as_deref(), Some("Wieder"));
}

// ---- Review round 5 of #130 --------------------------------------------

#[test]
fn the_catch_up_brings_back_an_appointment_moved_out_of_a_calendar_deleted_meanwhile() {
    // The calendar's delete took the appointment along, with no delete of its
    // own; the move another device made before it was missed. A held create
    // of the missing row seeded "deleted", and the move then stayed out.
    let (adapter, db) = fixture();
    for id in ["cal-old", "cal-new"] {
        adapter
            .upsert_calendar_from_sync(&fixture_calendar(id))
            .unwrap();
    }
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let other = DeviceId::from_string("dev-other".into());
    let row = fixture_event("ev-moved", "cal-old");
    let create = fixture_envelope(
        other.clone(),
        SyncEvent::EventCreated(EventPayload::new(
            "ev-moved".into(),
            serde_json::to_value(&row).unwrap(),
        )),
        1000,
    );
    let calendar_gone = fixture_envelope(
        other.clone(),
        SyncEvent::CalendarDeleted(IdPayload {
            id: "cal-old".into(),
        }),
        2000,
    );
    applier
        .apply_envelopes(vec![create.clone(), calendar_gone.clone()])
        .unwrap();
    forget_clocks(&db);
    let mut moved = row.clone();
    moved.calendar_id = "cal-new".into();
    let move_it = fixture_envelope(
        other.clone(),
        SyncEvent::EventUpdated(EventPayload::new(
            "ev-moved".into(),
            serde_json::to_value(&moved).unwrap(),
        )),
        1500,
    );

    applier
        .catch_up_envelopes(
            vec![create, move_it, calendar_gone],
            &PassContext::default(),
        )
        .unwrap();

    assert_eq!(
        adapter
            .get_event_by_id("ev-moved")
            .unwrap()
            .map(|event| event.calendar_id),
        Some("cal-new".to_string()),
    );
    // And a later edit still applies.
    let mut renamed = moved;
    renamed.title = "Later".into();
    applier
        .apply_envelopes(vec![fixture_envelope(
            other,
            SyncEvent::EventUpdated(EventPayload::new(
                "ev-moved".into(),
                serde_json::to_value(&renamed).unwrap(),
            )),
            // After the row's own `updated_at`.
            1_800_000_000,
        )])
        .unwrap();
    assert_eq!(
        adapter
            .get_event_by_id("ev-moved")
            .unwrap()
            .map(|event| event.title),
        Some("Later".to_string()),
    );
}

#[test]
fn the_catch_up_brings_back_a_task_moved_out_of_a_list_deleted_meanwhile() {
    let (adapter, db) = fixture();
    for id in ["list-old", "list-new"] {
        adapter
            .upsert_task_list_from_sync(&cal_core::TaskList {
                color_label: None,
                id: id.into(),
                name: id.into(),
                color: None,
                default_sound: None,
                embedded_in_calendar: None,
                parent_id: None,
                read_only: false,
            })
            .unwrap();
    }
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let other = DeviceId::from_string("dev-other".into());
    let task = |list: &str| {
        serde_json::json!({
            "id": "task-moved",
            "list_id": list,
            "title": "Milch",
            "status": "open",
            "priority": "medium",
            "reminders": [],
            "created_at": "2026-10-28T08:00:00Z",
            "updated_at": "2026-10-28T08:00:00Z",
        })
    };
    let create = fixture_envelope(
        other.clone(),
        SyncEvent::TaskCreated(EventPayload::new("task-moved".into(), task("list-old"))),
        1000,
    );
    let list_gone = fixture_envelope(
        other.clone(),
        SyncEvent::TaskListDeleted(IdPayload {
            id: "list-old".into(),
        }),
        2000,
    );
    applier
        .apply_envelopes(vec![create.clone(), list_gone.clone()])
        .unwrap();
    assert!(adapter.get_task_by_id("task-moved").unwrap().is_none());
    forget_clocks(&db);
    let move_it = fixture_envelope(
        other,
        SyncEvent::TaskUpdated(EventPayload::new("task-moved".into(), task("list-new"))),
        1500,
    );

    applier
        .catch_up_envelopes(vec![create, move_it, list_gone], &PassContext::default())
        .unwrap();

    assert_eq!(
        adapter
            .get_task_by_id("task-moved")
            .unwrap()
            .map(|task| task.list_id),
        Some("list-new".to_string()),
    );
}

#[test]
fn a_clock_seeded_in_an_earlier_catch_up_still_holds_an_applied_change() {
    // The first catch-up did not reach the second change (its file was torn,
    // or the pass was cut short) and seeded the row from the first. The next
    // took the seed for a known time and the second change won: the value a
    // change whose file is gone had set since was lost here alone.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let first = set_interval("30", 1000);
    let second = set_interval("45", 2000);
    applier
        .apply_envelopes(vec![first.clone(), second.clone()])
        .unwrap();
    forget_clocks(&db);
    UserPrefsRepo::new(&db)
        .set("sync.intervalMinutes", "90")
        .unwrap();

    applier
        .catch_up_envelopes(vec![first.clone()], &PassContext::default())
        .unwrap();
    applier
        .catch_up_envelopes(vec![first, second], &PassContext::default())
        .unwrap();

    assert_eq!(interval(&db).as_deref(), Some("90"));
}

#[test]
fn a_seed_marks_only_a_clock_of_unknown_time() {
    use sync_engine::{RowWrite, SyncStore};
    let (adapter, db) = fixture();
    let store = DesktopSyncStore::new(db.clone(), Arc::clone(&adapter));
    let at = |secs: i64| Utc.timestamp_opt(secs, 0).unwrap();
    let key = |id: &str| sync_core::RowKey {
        kind: "color_label",
        id: id.into(),
    };
    let seeded = |id: &str| store.row_clock(&key(id)).unwrap().unwrap().seeded;

    store
        .seed_row_clock(&key("lbl-a"), at(1000), RowWrite::Whole)
        .unwrap();
    assert!(seeded("lbl-a"));
    store
        .seed_row_clock(&key("lbl-a"), at(2000), RowWrite::Whole)
        .unwrap();
    assert!(seeded("lbl-a"), "a second seed keeps it unknown");
    store
        .advance_row_clock(&key("lbl-a"), at(1500), RowWrite::Fields(None))
        .unwrap();
    assert!(
        seeded("lbl-a"),
        "an older change taken left the row as it was"
    );
    store
        .advance_row_clock(&key("lbl-a"), at(2500), RowWrite::Fields(None))
        .unwrap();
    assert!(
        !seeded("lbl-a"),
        "a newer change taken makes the time known"
    );

    store
        .advance_row_clock(&key("lbl-b"), at(2000), RowWrite::Whole)
        .unwrap();
    store
        .seed_row_clock(&key("lbl-b"), at(2000), RowWrite::Whole)
        .unwrap();
    assert!(
        !seeded("lbl-b"),
        "a seed does not make a known time unknown"
    );
    // A resume: its own older, known clock under a snapshot's seeded one.
    store
        .seed_row_clock(&key("lbl-b"), at(3000), RowWrite::Whole)
        .unwrap();
    assert!(seeded("lbl-b"), "a newer seed is the row's time now");

    // A change held again keeps its first decision about the delete.
    let deleted = |id: &str| store.row_clock(&key(id)).unwrap().unwrap().deleted;
    store
        .seed_row_clock(&key("lbl-c"), at(1000), RowWrite::Delete)
        .unwrap();
    store
        .seed_row_clock(&key("lbl-c"), at(1000), RowWrite::Whole)
        .unwrap();
    assert!(deleted("lbl-c"));
    store
        .advance_row_clock(&key("lbl-c"), at(1000), RowWrite::Whole)
        .unwrap();
    assert!(!deleted("lbl-c"), "a real write at the same time decides");
}

#[test]
fn an_older_change_taken_between_two_catch_ups_does_not_make_the_seed_known() {
    // The first catch-up seeded the label from its second applied change; an
    // older, never applied edit then changed nothing (the row is newer), but
    // made the seed a known time, and the next catch-up let a later applied
    // change win over what a change whose file is gone had set since.
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let made = label_event("lbl-z", "A", 1000, true);
    let named = label_event("lbl-z", "B", 2000, false);
    let later = label_event("lbl-z", "D", 4000, false);
    applier
        .apply_envelopes(vec![made.clone(), named.clone(), later.clone()])
        .unwrap();
    forget_clocks(&db);
    db.lock()
        .unwrap()
        .execute("UPDATE color_labels SET name = 'Z' WHERE id = 'lbl-z'", [])
        .unwrap();

    applier
        .catch_up_envelopes(vec![made.clone(), named.clone()], &PassContext::default())
        .unwrap();
    let older = label_event("lbl-z", "N", 1500, false);
    applier
        .catch_up_envelopes(vec![made, older, named, later], &PassContext::default())
        .unwrap();

    assert_eq!(label_name(&db, "lbl-z").as_deref(), Some("Z"));
}

fn task_fields(id: &str, list: &str, parent: Option<&str>) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "list_id": list,
        "parent_id": parent,
        "title": id,
        "status": "open",
        "priority": "medium",
        "reminders": [],
        // Before every change below: the changes are newer than the row.
        "created_at": "1970-01-01T00:00:00Z",
        "updated_at": "1970-01-01T00:00:00Z",
    })
}

fn task_lists(adapter: &Arc<LocalAdapter>, ids: &[&str]) {
    for id in ids {
        adapter
            .upsert_task_list_from_sync(&cal_core::TaskList {
                color_label: None,
                id: (*id).into(),
                name: (*id).into(),
                color: None,
                default_sound: None,
                embedded_in_calendar: None,
                parent_id: None,
                read_only: false,
            })
            .unwrap();
    }
}

fn task_event(id: &str, fields: serde_json::Value, at: i64, created: bool) -> EventEnvelope {
    let payload = EventPayload::new(id.into(), fields);
    fixture_envelope(
        DeviceId::from_string("dev-other".into()),
        if created {
            SyncEvent::TaskCreated(payload)
        } else {
            SyncEvent::TaskUpdated(payload)
        },
        at,
    )
}

#[test]
fn the_catch_up_brings_back_a_subtask_promoted_before_its_parent_was_deleted() {
    // Deleting a task takes its subtasks along, with no delete of their own;
    // the parent is their container as a list is.
    let (adapter, db) = fixture();
    task_lists(&adapter, &["list-a"]);
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let parent = task_event("task-p", task_fields("task-p", "list-a", None), 900, true);
    let child = task_event(
        "task-s",
        task_fields("task-s", "list-a", Some("task-p")),
        1000,
        true,
    );
    let parent_gone = fixture_envelope(
        DeviceId::from_string("dev-other".into()),
        SyncEvent::TaskDeleted(IdPayload {
            id: "task-p".into(),
        }),
        2000,
    );
    applier
        .apply_envelopes(vec![parent.clone(), child.clone(), parent_gone.clone()])
        .unwrap();
    assert!(adapter.get_task_by_id("task-s").unwrap().is_none());
    forget_clocks(&db);
    let promoted = task_event("task-s", task_fields("task-s", "list-a", None), 1500, false);

    applier
        .catch_up_envelopes(
            vec![parent, child, promoted, parent_gone],
            &PassContext::default(),
        )
        .unwrap();

    assert_eq!(
        adapter
            .get_task_by_id("task-s")
            .unwrap()
            .map(|task| task.parent_id),
        Some(None),
    );
}

#[test]
fn the_newest_held_change_decides_whether_a_missing_task_was_taken_along() {
    // Made in a list that is still there, moved into one deleted since: the
    // move, held after the create, decides — not deleted itself, so the
    // move elsewhere that this device missed still applies.
    let (adapter, db) = fixture();
    task_lists(&adapter, &["list-l", "list-m", "list-n"]);
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let made = task_event("task-t", task_fields("task-t", "list-l", None), 1000, true);
    let into_m = task_event("task-t", task_fields("task-t", "list-m", None), 2000, false);
    let m_gone = fixture_envelope(
        DeviceId::from_string("dev-other".into()),
        SyncEvent::TaskListDeleted(IdPayload {
            id: "list-m".into(),
        }),
        3000,
    );
    applier
        .apply_envelopes(vec![made.clone(), into_m.clone(), m_gone.clone()])
        .unwrap();
    assert!(adapter.get_task_by_id("task-t").unwrap().is_none());
    forget_clocks(&db);
    let into_n = task_event("task-t", task_fields("task-t", "list-n", None), 2500, false);

    applier
        .catch_up_envelopes(vec![made, into_m, into_n, m_gone], &PassContext::default())
        .unwrap();

    assert_eq!(
        adapter
            .get_task_by_id("task-t")
            .unwrap()
            .map(|task| task.list_id),
        Some("list-n".to_string()),
    );
}

#[test]
fn where_a_task_was_moved_from_goes_with_the_newer_change() {
    // It says nothing beside other days than its own, so nobody is asked about it.
    for (at, day, moved_from, asked) in [
        (2000, "2099-08-12", None, &[][..]),
        (1000, "2099-08-10", Some("2099-08-07"), &["scheduled_date"]),
    ] {
        let (adapter, db) = fixture();
        task_lists(&adapter, &["list-a"]);
        let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
        let on = |day: &str, moved_from: Option<&str>, at: i64| {
            let mut fields = task_fields("task-t", "list-a", None);
            let from = moved_from.map(|from| serde_json::json!({ "from": from, "to": day }));
            fields["scheduled_date"] = day.into();
            fields["moved_from"] = serde_json::json!({ "scheduled": from, "deadline": null });
            fields["updated_at"] = serde_json::json!(chrono::DateTime::from_timestamp(at, 0));
            fields
        };
        let here = on("2099-08-10", Some("2099-08-07"), 1500);
        adapter
            .upsert_task_from_sync(&serde_json::from_value(here).unwrap())
            .unwrap();
        let there = match at {
            2000 => on("2099-08-12", None, at),
            _ => on("2099-08-08", Some("2099-08-01"), at),
        };

        applier
            .apply_envelopes(vec![task_event("task-t", there, at, false)])
            .unwrap();

        let row = adapter.get_task_by_id("task-t").unwrap().unwrap();
        let date = |day: &str| day.parse::<chrono::NaiveDate>().unwrap();
        assert_eq!(row.scheduled_date, Some(date(day)));
        assert_eq!(
            row.moved_from.scheduled.and_then(|moved| moved.from),
            moved_from.map(date)
        );
        let asks = ConflictsRepo::new(&db).list_unresolved().unwrap();
        let fields: Vec<_> = asks.iter().map(|it| it.field.as_str()).collect();
        assert_eq!(fields, asked);
        // The other day keeps where it was moved from there.
        let moved = asks.iter().filter_map(|it| it.remote_moved.as_deref());
        let moved: Vec<cal_core::MovedDay> =
            moved.map(|it| serde_json::from_str(it).unwrap()).collect();
        let from: Vec<_> = moved.iter().filter_map(|it| it.from).collect();
        let there = asked.iter().map(|_| date("2099-08-01"));
        assert_eq!(from, there.collect::<Vec<_>>());
    }
}

/// A task may come in after its list, as it changed before that did. The heading it stands
/// under may be deleted by then, in the same batch or an earlier one: it comes in without.
#[test]
fn what_stands_under_a_deleted_heading_comes_in_without() {
    let (there, _) = fixture();
    let list = there.create_task_list("List", None, None, None, None);
    let list = list.unwrap();
    let heading = there.create_section(&list.id, "Heading", 0, None).unwrap();
    let task = serde_json::json!({
        "title": "Task", "priority": "medium", "status": "open", "reminders": [],
        "section_id": heading.id
    });
    let task = serde_json::from_value(task).unwrap();
    let task = there.create_task_sync(&list.id, task).unwrap();
    fn row(id: &str, row: &impl serde::Serialize) -> EventPayload {
        EventPayload::new(id.into(), serde_json::to_value(row).unwrap())
    }
    let change = |event, at| fixture_envelope(DeviceId::from_string("there".into()), event, at);
    let id = heading.id.clone();
    let task_told = change(SyncEvent::TaskCreated(row(&task.id, &task)), 1_000);
    let others = vec![
        change(SyncEvent::SectionCreated(row(&id, &heading)), 2_000),
        change(SyncEvent::TaskListCreated(row(&list.id, &list)), 4_000),
        change(SyncEvent::SectionDeleted(IdPayload { id }), 5_000),
    ];
    for batches in [
        vec![[vec![task_told.clone()], others.clone()].concat()],
        vec![others, vec![task_told]],
    ] {
        let (here, db) = fixture();
        let applier = make_applier(&db, &here, DeviceId::from_string("here".into()));
        for batch in batches {
            let report = applier.apply_envelopes(batch).unwrap();
            assert_eq!(report.failed, 0);
        }
        let task = here
            .get_task_by_id(&task.id)
            .unwrap()
            .expect("its list is there");
        assert_eq!((task.list_id, task.section_id), (list.id.clone(), None));
    }
}

/// `row` with the other values of `fields`, as a device tells it that changed only those.
fn event_changed(row: &Event, fields: serde_json::Value, at: i64, from: &str) -> EventEnvelope {
    let mut after = serde_json::to_value(row).unwrap();
    let (after, fields) = (after.as_object_mut().unwrap(), fields);
    let fields = fields.as_object().unwrap().clone();
    after.extend(fields);
    let after: Event = serde_json::from_value(serde_json::to_value(after).unwrap()).unwrap();
    let change = change_of(ConflictKind::Event, &row.id, Some(row), &after).unwrap();
    let from = DeviceId::from_string(from.into());
    fixture_envelope(from, SyncEvent::EventUpdated(change), at)
}

/// A device tells the whole row with every edit. What it did not change says nothing there, in
/// whatever order the edits of two devices come in, and nobody is asked.
#[test]
fn an_edit_leaves_alone_what_it_did_not_change() {
    let day = Utc.with_ymd_and_hms(2026, 5, 12, 9, 0, 0).unwrap();
    let at = |hours: i64| day.timestamp() + hours * 3600;
    for turned in [false, true] {
        let (adapter, db) = fixture();
        let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
        seed_event(&adapter, "ev");
        let row = adapter.get_event_by_id("ev").unwrap().unwrap();
        // Neither has seen the other's.
        let title = serde_json::json!({ "title": "Dinner" });
        let room = serde_json::json!({ "location": "Room B" });
        let mut edits = vec![
            event_changed(&row, title, at(1), "dev-a"),
            event_changed(&row, room, at(2), "dev-b"),
        ];
        if turned {
            edits.reverse();
        }

        for edit in edits {
            applier.apply_envelopes(vec![edit]).unwrap();
        }

        let row = adapter.get_event_by_id("ev").unwrap().unwrap();
        assert_eq!(row.title, "Dinner");
        assert_eq!(row.location.as_deref(), Some("Room B"));
        assert_eq!(ConflictsRepo::new(&db).unresolved_count().unwrap(), 0);
    }
}

/// The same field changed on both sides is asked about, and a new start never comes with the
/// old end.
#[test]
fn the_times_of_an_appointment_go_together() {
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    seed_event(&adapter, "ev");
    let row = adapter.get_event_by_id("ev").unwrap().unwrap();
    let hour = chrono::Duration::hours(1);
    let at = |hours: i64| row.updated_at.timestamp() + hours * 3600;
    // Made longer here, moved as a whole there, and told late.
    let longer = serde_json::json!({ "end": row.end + hour });
    let (start, end) = (row.start - hour, row.end - hour);
    let moved = serde_json::json!({ "start": start, "end": end });

    let edits = vec![event_changed(&row, longer, at(2), "dev-a")];
    applier.apply_envelopes(edits).unwrap();
    let edits = vec![event_changed(&row, moved, at(1), "dev-b")];
    applier.apply_envelopes(edits).unwrap();

    let now = adapter.get_event_by_id("ev").unwrap().unwrap();
    assert_eq!((now.start, now.end), (row.start, row.end + hour));
    let asks = ConflictsRepo::new(&db).list_unresolved().unwrap();
    let mut asked: Vec<_> = asks.iter().map(|it| it.field.as_str()).collect();
    asked.sort_unstable();
    assert_eq!(asked, ["end", "start"]);
}

/// An emptied field is one that changed, also where a row leaves out what it does not hold.
#[test]
fn what_was_emptied_is_emptied() {
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    seed_event(&adapter, "ev");
    let row = adapter.get_event_by_id("ev").unwrap().unwrap();
    let mut edit = event_changed(
        &row,
        serde_json::json!({ "location": null }),
        row.updated_at.timestamp() + 60,
        "dev-a",
    );
    if let SyncEvent::EventUpdated(change) = &mut edit.event {
        assert_eq!(change.changed.as_deref(), Some(&["location".into()][..]));
        change.fields.as_object_mut().unwrap().remove("location");
    }

    applier.apply_envelopes(vec![edit]).unwrap();

    let now = adapter.get_event_by_id("ev").unwrap().unwrap();
    assert_eq!((now.title.as_str(), now.location), ("Original", None));
}

/// A calendar that came and was deleted, an appointment of it, and a way to edit that.
fn gone_calendar(applier: &EventLogApplier) -> Event {
    let other = DeviceId::from_string("dev-a".into());
    let row = serde_json::to_value(fixture_calendar("gone")).unwrap();
    let made = SyncEvent::CalendarCreated(EventPayload::new("gone".into(), row));
    let deleted = SyncEvent::CalendarDeleted(IdPayload { id: "gone".into() });
    let report = applier.apply_envelopes(vec![
        fixture_envelope(other.clone(), made, 1_000),
        fixture_envelope(other, deleted, 2_000),
    ]);
    assert_eq!(report.unwrap().applied, 2);
    fixture_event("ev", "gone")
}

/// An edit of something that went with its calendar or its list has nothing to edit, and is
/// done with. Not while a file is missing that may bring that back.
#[test]
fn an_edit_in_something_deleted_is_done_with() {
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    let event = gone_calendar(&applier);
    task_lists(&adapter, &["list"]);
    let id = "list".to_owned();
    let list_gone = SyncEvent::TaskListDeleted(IdPayload { id });
    let other = DeviceId::from_string("dev-a".into());
    applier
        .apply_envelopes(vec![fixture_envelope(other, list_gone, 2_500)])
        .unwrap();

    let title = serde_json::json!({ "title": "Dinner" });
    let edits = vec![
        event_changed(&event, title, 3_000, "dev-a"),
        task_event("task", task_fields("task", "list", None), 3_001, false),
    ];
    let has_gaps = PassContext {
        has_gaps: true,
        ..PassContext::default()
    };
    let report = applier.apply_round(edits.clone(), &has_gaps).unwrap();
    assert_eq!((report.failed, report.skipped_older), (2, 0));
    let report = applier.apply_envelopes(edits.clone()).unwrap();
    assert_eq!((report.failed, report.skipped_older), (0, 2));
    let report = applier.apply_envelopes(edits).unwrap();
    assert_eq!(report.skipped_already_applied, 2);
}

/// Moved by one device into a calendar another one deleted, it stays where it is, with whatever
/// else was changed of it.
#[test]
fn what_is_moved_into_something_deleted_stays() {
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    gone_calendar(&applier);
    seed_event(&adapter, "ev");
    let row = adapter.get_event_by_id("ev").unwrap().unwrap();
    let moved = serde_json::json!({ "calendar_id": "gone", "title": "Dinner" });
    let at = row.updated_at.timestamp() + 60;

    let report = applier
        .apply_envelopes(vec![event_changed(&row, moved, at, "dev-a")])
        .unwrap();

    assert_eq!((report.applied, report.failed), (1, 0));
    let now = adapter.get_event_by_id("ev").unwrap().unwrap();
    assert_eq!(now.calendar_id, row.calendar_id);
    assert_eq!(now.title, "Dinner");
}

/// It was renamed here and went with its calendar, and another device had moved it away
/// meanwhile: it is back with the name from there, and the pass says that a newer one may be
/// known. Weighed together, every change stands.
#[test]
fn an_edit_that_brings_older_values_back_says_so() {
    for renamed_later in [false, true] {
        let (adapter, db) = fixture();
        let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
        seed_event(&adapter, "ev");
        let row = adapter.get_event_by_id("ev").unwrap().unwrap();
        let other = fixture_calendar("cal-other");
        adapter.upsert_calendar_from_sync(&other).unwrap();
        let at = |minutes: i64| row.updated_at.timestamp() + minutes * 60;
        let named = serde_json::json!({ "title": "Dinner" });
        let renamed = if renamed_later { at(2) } else { at(0) };
        let gone = SyncEvent::CalendarDeleted(IdPayload {
            id: row.calendar_id.clone(),
        });
        let from = DeviceId::from_string("dev-a".into());
        let mut changes = vec![
            event_changed(&row, named, renamed, "dev-a"),
            fixture_envelope(from, gone, at(3)),
        ];
        let pass = applier.apply_envelopes(changes.clone());
        assert!(!pass.unwrap().brought_older);
        assert!(adapter.get_event_by_id("ev").unwrap().is_none());

        let moved = serde_json::json!({ "calendar_id": "cal-other" });
        let moved = event_changed(&row, moved, at(1), "dev-b");
        changes.push(moved.clone());
        let report = applier.apply_envelopes(vec![moved]).unwrap();
        let now = || adapter.get_event_by_id("ev").unwrap().unwrap();
        assert_eq!(now().title, row.title);
        assert!(report.brought_older);
        let context = PassContext::default();
        let report = applier.catch_up_envelopes(changes, &context).unwrap();
        assert!(!report.brought_older);
        assert_eq!(
            (now().title.as_str(), now().calendar_id.as_str()),
            ("Dinner", "cal-other")
        );
    }
}

/// What is told of a colour label fills the place a row kept for it whole, whatever of it changed.
#[test]
fn a_change_of_a_label_nobody_told_of_brings_all_of_it() {
    let (adapter, db) = fixture();
    let applier = make_applier(&db, &adapter, DeviceId::from_string("dev-me".into()));
    seed_event(&adapter, "ev");
    let row = adapter.get_event_by_id("ev").unwrap().unwrap();
    let at = row.updated_at.timestamp() + 60;
    let coloured = serde_json::json!({ "color_label": "lbl" });
    let coloured = event_changed(&row, coloured, at, "dev-a");
    applier.apply_envelopes(vec![coloured]).unwrap();
    let label = || adapter.get_color_label_by_id("lbl").unwrap().unwrap();
    assert_eq!((label().name.as_str(), label().hex.as_str()), ("", ""));

    let told =
        serde_json::json!({ "id": "lbl", "name": "Work", "hex": "#112233", "ad_hoc": false });
    let renamed = SyncEvent::ColorLabelUpdated(EventPayload {
        changed: Some(vec!["name".into()]),
        ..EventPayload::new("lbl".into(), told)
    });
    let other = DeviceId::from_string("dev-a".into());
    let renamed = fixture_envelope(other, renamed, at + 60);
    applier.apply_envelopes(vec![renamed]).unwrap();
    assert_eq!(
        (label().name.as_str(), label().hex.as_str()),
        ("Work", "#112233")
    );
}
