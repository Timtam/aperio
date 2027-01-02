//! Aperio's local SQLite schema + migration runner.
//!
//! The schema (one append-only `.sql` file per version under `src/sql/`)
//! and the `user_version`-tracked runner live here so the desktop and the
//! mobile app share one source of truth: each opens
//! its own [`rusqlite::Connection`] (desktop via the file DB + read pool,
//! mobile in the app sandbox), then calls [`run`] to bring it up to
//! [`CURRENT_SCHEMA_VERSION`]. The higher layers (`adapter-local`,
//! the sync engine) only ever operate on an already-migrated connection.
//!
//! Migrations are append-only. Never edit a published migration — add a
//! new `.sql` file + `Migration` entry instead.

use rusqlite::Connection;
use thiserror::Error;

/// The schema version the current code expects. [`run`] applies every
/// migration up to and including this one.
pub const CURRENT_SCHEMA_VERSION: u32 = 81;

#[derive(Debug, Error)]
pub enum MigrationError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration to schema version {target} failed: {message}")]
    Failed { target: u32, message: String },
}

struct Migration {
    target: u32,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        target: 1,
        sql: include_str!("sql/0001_init.sql"),
    },
    Migration {
        target: 2,
        sql: include_str!("sql/0002_search.sql"),
    },
    Migration {
        target: 3,
        sql: include_str!("sql/0003_accounts.sql"),
    },
    Migration {
        target: 4,
        sql: include_str!("sql/0004_container_overrides.sql"),
    },
    Migration {
        target: 5,
        sql: include_str!("sql/0005_user_prefs.sql"),
    },
    Migration {
        target: 6,
        sql: include_str!("sql/0006_task_time_fields.sql"),
    },
    Migration {
        target: 7,
        sql: include_str!("sql/0007_contacts.sql"),
    },
    Migration {
        target: 8,
        sql: include_str!("sql/0008_contacts_fts.sql"),
    },
    Migration {
        target: 9,
        sql: include_str!("sql/0009_contact_members.sql"),
    },
    Migration {
        target: 10,
        sql: include_str!("sql/0010_contact_photos.sql"),
    },
    Migration {
        target: 11,
        sql: include_str!("sql/0011_contact_addresses.sql"),
    },
    Migration {
        target: 12,
        sql: include_str!("sql/0012_sync_applied_events.sql"),
    },
    Migration {
        target: 13,
        sql: include_str!("sql/0013_sync_conflicts.sql"),
    },
    Migration {
        target: 14,
        sql: include_str!("sql/0014_sync_log.sql"),
    },
    Migration {
        target: 15,
        sql: include_str!("sql/0015_sync_assets_pushed.sql"),
    },
    Migration {
        target: 16,
        sql: include_str!("sql/0016_remote_plugins.sql"),
    },
    Migration {
        target: 17,
        sql: include_str!("sql/0017_device_names.sql"),
    },
    Migration {
        target: 18,
        sql: include_str!("sql/0018_task_sections.sql"),
    },
    Migration {
        target: 19,
        sql: include_str!("sql/0019_external_cache.sql"),
    },
    Migration {
        target: 20,
        sql: include_str!("sql/0020_cache_native_id.sql"),
    },
    Migration {
        target: 21,
        sql: include_str!("sql/0021_recurring_cache_rewarm.sql"),
    },
    Migration {
        target: 22,
        sql: include_str!("sql/0022_container_color_labels.sql"),
    },
    Migration {
        target: 23,
        sql: include_str!("sql/0023_color_label_ad_hoc.sql"),
    },
    Migration {
        target: 24,
        sql: include_str!("sql/0024_section_color.sql"),
    },
    Migration {
        target: 25,
        sql: include_str!("sql/0025_section_color_overrides.sql"),
    },
    Migration {
        target: 26,
        sql: include_str!("sql/0026_event_color_overrides.sql"),
    },
    Migration {
        target: 27,
        sql: include_str!("sql/0027_cache_search.sql"),
    },
    Migration {
        target: 28,
        sql: include_str!("sql/0028_task_resurface_series.sql"),
    },
    Migration {
        target: 29,
        sql: include_str!("sql/0029_event_recurrence_tzid.sql"),
    },
    Migration {
        target: 30,
        sql: include_str!("sql/0030_task_effort.sql"),
    },
    Migration {
        target: 31,
        sql: include_str!("sql/0031_task_deadline_reminder_days.sql"),
    },
    Migration {
        target: 32,
        sql: include_str!("sql/0032_cache_sections.sql"),
    },
    Migration {
        target: 33,
        sql: include_str!("sql/0033_cache_refresh_failure_count.sql"),
    },
    Migration {
        target: 34,
        sql: include_str!("sql/0034_event_meetings.sql"),
    },
    Migration {
        target: 35,
        sql: include_str!("sql/0035_event_groups.sql"),
    },
    Migration {
        target: 36,
        sql: include_str!("sql/0036_event_group_tombstones.sql"),
    },
    Migration {
        target: 37,
        sql: include_str!("sql/0037_event_group_suggestion_declines.sql"),
    },
    Migration {
        target: 38,
        sql: include_str!("sql/0038_suggestion_decline_cleared.sql"),
    },
    Migration {
        target: 39,
        sql: include_str!("sql/0039_task_scheduled_end_time.sql"),
    },
    Migration {
        target: 40,
        sql: include_str!("sql/0040_contact_labels.sql"),
    },
    Migration {
        target: 41,
        sql: include_str!("sql/0041_day_markers.sql"),
    },
    Migration {
        target: 42,
        sql: include_str!("sql/0042_contact_name_affixes.sql"),
    },
    Migration {
        target: 43,
        sql: include_str!("sql/0043_event_local_reminders.sql"),
    },
    Migration {
        target: 44,
        sql: include_str!("sql/0044_event_color_override_signature.sql"),
    },
    Migration {
        target: 45,
        sql: include_str!("sql/0045_event_meeting_signature.sql"),
    },
    Migration {
        target: 46,
        sql: include_str!("sql/0046_cache_failure_kind.sql"),
    },
    Migration {
        target: 47,
        sql: include_str!("sql/0047_event_ical_uid.sql"),
    },
    Migration {
        target: 48,
        sql: include_str!("sql/0048_event_organizer.sql"),
    },
    Migration {
        target: 49,
        sql: include_str!("sql/0049_sync_row_clock.sql"),
    },
    Migration {
        target: 50,
        sql: include_str!("sql/0050_alarm_read_rewarm.sql"),
    },
    Migration {
        target: 51,
        sql: include_str!("sql/0051_app_start_rung.sql"),
    },
    Migration {
        target: 52,
        sql: include_str!("sql/0052_alarm_end_week_rewarm.sql"),
    },
    Migration {
        target: 53,
        sql: include_str!("sql/0053_event_zone.sql"),
    },
    Migration {
        target: 54,
        sql: include_str!("sql/0054_account_gates.sql"),
    },
    Migration {
        target: 55,
        sql: include_str!("sql/0055_account_own_identity.sql"),
    },
    Migration {
        target: 56,
        sql: include_str!("sql/0056_write_operations.sql"),
    },
    Migration {
        target: 57,
        sql: include_str!("sql/0057_deletion_taken_back.sql"),
    },
    Migration {
        target: 58,
        sql: include_str!("sql/0058_change_made_by_itself.sql"),
    },
    Migration {
        target: 59,
        sql: include_str!("sql/0059_lane_of_a_family.sql"),
    },
    Migration {
        target: 60,
        sql: include_str!("sql/0060_zone_of_the_days.sql"),
    },
    Migration {
        target: 61,
        sql: include_str!("sql/0061_mail_waits_for_consent.sql"),
    },
    Migration {
        target: 62,
        sql: include_str!("sql/0062_new_items_wait.sql"),
    },
    Migration {
        target: 63,
        sql: include_str!("sql/0063_new_contact_photos.sql"),
    },
    Migration {
        target: 64,
        sql: include_str!("sql/0064_replaced_items.sql"),
    },
    Migration {
        target: 65,
        sql: include_str!("sql/0065_event_colours_one_spelling.sql"),
    },
    Migration {
        target: 66,
        sql: include_str!("sql/0066_series_go_on.sql"),
    },
    Migration {
        target: 67,
        sql: include_str!("sql/0067_series_parts.sql"),
    },
    Migration {
        target: 68,
        sql: include_str!("sql/0068_meeting_goes_along.sql"),
    },
    Migration {
        target: 69,
        sql: include_str!("sql/0069_what_the_meeting_was_told.sql"),
    },
    Migration {
        target: 70,
        sql: include_str!("sql/0070_how_the_meeting_repeats.sql"),
    },
    Migration {
        target: 71,
        sql: include_str!("sql/0071_meeting_successors.sql"),
    },
    Migration {
        target: 72,
        sql: include_str!("sql/0072_originals_of_a_move.sql"),
    },
    Migration {
        target: 73,
        sql: include_str!("sql/0073_moved_events.sql"),
    },
    Migration {
        target: 74,
        sql: include_str!("sql/0074_waiting_splits.sql"),
    },
    Migration {
        target: 75,
        sql: include_str!("sql/0075_what_you_changed_yourself.sql"),
    },
    Migration {
        target: 76,
        sql: include_str!("sql/0076_task_moved_from.sql"),
    },
    Migration {
        target: 77,
        sql: include_str!("sql/0077_group_members_rewarm.sql"),
    },
    Migration {
        target: 78,
        sql: include_str!("sql/0078_heeded_requests.sql"),
    },
    Migration {
        target: 79,
        sql: include_str!("sql/0079_task_local_reminders.sql"),
    },
    Migration {
        target: 80,
        sql: include_str!("sql/0080_unread_repeat_rewarm.sql"),
    },
    Migration {
        target: 81,
        sql: include_str!("sql/0081_sync_row_clock_fields.sql"),
    },
];

/// Bring `conn` up to [`CURRENT_SCHEMA_VERSION`] by applying every
/// migration whose target exceeds the connection's current
/// `user_version`, each inside its own transaction (so a mid-run failure
/// leaves the schema at the last good version, never half-applied). A
/// no-op when the connection is already current.
pub fn run(conn: &mut Connection) -> Result<(), MigrationError> {
    // Read the current version first; if we're already at target, do
    // nothing (no transaction, no churn).
    let current: u32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;

    if current >= CURRENT_SCHEMA_VERSION {
        return Ok(());
    }

    for migration in MIGRATIONS {
        if migration.target <= current {
            continue;
        }

        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)
            .map_err(|e| MigrationError::Failed {
                target: migration.target,
                message: e.to_string(),
            })?;
        // PRAGMA user_version cannot be parameterised; format the literal
        // in. The value is a hard-coded constant so this is safe.
        tx.execute_batch(&format!("PRAGMA user_version = {};", migration.target))
            .map_err(|e| MigrationError::Failed {
                target: migration.target,
                message: e.to_string(),
            })?;
        tx.commit()?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn run_brings_a_fresh_db_to_current_version() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        run(&mut conn).unwrap();
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn run_is_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        run(&mut conn).unwrap();
        // Running again on the same connection must not error or move the
        // version.
        run(&mut conn).unwrap();
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
    }

    /// Migration 0050 drops the cached events and their sync state, so the
    /// next refresh reads every appointment again with the new alarm rules,
    /// and leaves every other cache alone.
    #[test]
    fn migration_0050_re_fetches_the_cached_events_only() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 50) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
               VALUES ('acc', 'caldav', 'iCloud', '2026-11-08', '2026-11-08');
             INSERT INTO cache_events (account_id, calendar_id, id, start_utc, end_utc, payload, cached_at)
               VALUES ('acc', 'cal', 'e1', '2026-12-14T09:00:00Z', '2026-12-14T10:00:00Z', '{}', '2026-11-08');
             INSERT INTO cache_sync_state (account_id, scope, container_id, sync_token)
               VALUES ('acc', 'events', 'cal', 'token-1'), ('acc', 'contacts', 'book', 'token-2');",
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0050_alarm_read_rewarm.sql"))
            .unwrap();
        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(count("SELECT COUNT(*) FROM cache_events"), 0);
        assert_eq!(
            count("SELECT COUNT(*) FROM cache_sync_state WHERE scope = 'events'"),
            0
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM cache_sync_state WHERE scope = 'contacts'"),
            1
        );
    }

    /// Migration 0052 does the same after the next read change (alarms from
    /// the end, weeks): the cached events and their sync state go, every
    /// other cache stays.
    #[test]
    fn migration_0052_re_fetches_the_cached_events_only() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 52) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
               VALUES ('acc', 'caldav', 'iCloud', '2026-11-09', '2026-11-09');
             INSERT INTO cache_events (account_id, calendar_id, id, start_utc, end_utc, payload, cached_at)
               VALUES ('acc', 'cal', 'e1', '2026-12-14T09:00:00Z', '2026-12-14T10:00:00Z', '{}', '2026-11-09');
             INSERT INTO cache_sync_state (account_id, scope, container_id, sync_token)
               VALUES ('acc', 'events', 'cal', 'token-1'), ('acc', 'contacts', 'book', 'token-2');",
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0052_alarm_end_week_rewarm.sql"))
            .unwrap();
        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(count("SELECT COUNT(*) FROM cache_events"), 0);
        assert_eq!(
            count("SELECT COUNT(*) FROM cache_sync_state WHERE scope = 'events'"),
            0
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM cache_sync_state WHERE scope = 'contacts'"),
            1
        );
    }

    /// Migration 0077 has the groups read again, and leaves the people in sight until then.
    #[test]
    fn migration_0077_re_fetches_the_groups() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 77) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            r#"INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
                 VALUES ('acc', 'caldav', 'iCloud', '2027-01-01', '2027-01-01');
               INSERT INTO cache_contacts (account_id, list_id, id, payload, cached_at)
                 VALUES ('acc', 'book', 'ada', '{"members":null}', '2027-01-01'),
                        ('acc', 'book', 'bo', '{}', '2027-01-01'),
                        ('acc', 'book', 'team', '{"members":[]}', '2027-01-01'),
                        ('acc', 'book', 'broken', 'x', '2027-01-01');
               INSERT INTO cache_sync_state (account_id, scope, container_id, sync_token)
                 VALUES ('acc', 'events', 'cal', 'token-1'), ('acc', 'contacts', 'book', 'token-2');"#,
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0077_group_members_rewarm.sql"))
            .unwrap();
        let text = |sql: &str| -> String { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
        let left = "SELECT group_concat(id) FROM (SELECT id FROM cache_contacts ORDER BY id)";
        assert_eq!(text(left), "ada,bo");
        let synced = "SELECT group_concat(scope) FROM cache_sync_state";
        assert_eq!(text(synced), "events");
    }

    /// Migration 0080 has the tasks read again, and leaves them in sight until then.
    #[test]
    fn migration_0080_re_fetches_the_tasks() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 80) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            r#"INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
                 VALUES ('acc', 'caldav', 'iCloud', '2027-01-02', '2027-01-02');
               INSERT INTO cache_tasks (account_id, list_id, id, payload, cached_at)
                 VALUES ('acc', 'list', 'water', '{}', '2027-01-02');
               INSERT INTO cache_sync_state (account_id, scope, container_id, sync_token)
                 VALUES ('acc', 'events', 'cal', 'token-1'), ('acc', 'tasks', 'list', 'token-2');"#,
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0080_unread_repeat_rewarm.sql"))
            .unwrap();
        let text = |sql: &str| -> String { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(text("SELECT group_concat(id) FROM cache_tasks"), "water");
        let synced = "SELECT group_concat(scope) FROM cache_sync_state";
        assert_eq!(text(synced), "events");
    }

    /// Migration 0053 moves the zone from the rule onto the event: the local
    /// column is renamed and the end zone follows the start, and a cached
    /// series' payload carries the zone on the event instead of in the rule.
    /// A single event stays as it was.
    #[test]
    fn migration_0053_lifts_the_zone_onto_the_event() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 53) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            r#"INSERT INTO calendars (id, name, source, created_at, updated_at)
                 VALUES ('cal', 'Mine', 'local', '2026-12-04', '2026-12-04');
               INSERT INTO events (id, calendar_id, title, start_utc, end_utc, rrule, rrule_tzid, created_at, updated_at)
                 VALUES ('series', 'cal', 'Weekly', '2026-12-14T09:00:00Z', '2026-12-14T10:00:00Z',
                         'FREQ=WEEKLY', 'Europe/Berlin', '2026-12-04', '2026-12-04'),
                        ('single', 'cal', 'Once', '2026-12-14T09:00:00Z', '2026-12-14T10:00:00Z',
                         NULL, NULL, '2026-12-04', '2026-12-04');
               INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
                 VALUES ('acc', 'caldav', 'iCloud', '2026-12-04', '2026-12-04');
               INSERT INTO cache_events (account_id, calendar_id, id, start_utc, end_utc, payload, cached_at)
                 VALUES ('acc', 'cal', 'zoned', '2026-12-14T09:00:00Z', '2026-12-14T10:00:00Z',
                         '{"id":"zoned","recurrence":{"rrule":"FREQ=DAILY","exceptions":[],"tzid":"America/New_York"}}', '2026-12-04'),
                        ('acc', 'cal', 'floating', '2026-12-14T09:00:00Z', '2026-12-14T10:00:00Z',
                         '{"id":"floating","recurrence":{"rrule":"FREQ=DAILY","exceptions":[],"tzid":null}}', '2026-12-04'),
                        ('acc', 'cal', 'once', '2026-12-14T09:00:00Z', '2026-12-14T10:00:00Z',
                         '{"id":"once","recurrence":null}', '2026-12-04');"#,
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0053_event_zone.sql"))
            .unwrap();
        let zones = |id: &str| -> (Option<String>, Option<String>) {
            conn.query_row(
                "SELECT tzid, end_tzid FROM events WHERE id = ?",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
        };
        let berlin = Some("Europe/Berlin".to_string());
        assert_eq!(zones("series"), (berlin.clone(), berlin));
        assert_eq!(zones("single"), (None, None));
        let payload = |id: &str| -> String {
            conn.query_row(
                "SELECT payload FROM cache_events WHERE id = ?",
                [id],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(
            payload("zoned"),
            r#"{"id":"zoned","recurrence":{"rrule":"FREQ=DAILY","exceptions":[]},"tzid":"America/New_York","end_tzid":"America/New_York"}"#
        );
        assert_eq!(
            payload("floating"),
            r#"{"id":"floating","recurrence":{"rrule":"FREQ=DAILY","exceptions":[]},"tzid":null,"end_tzid":null}"#
        );
        assert_eq!(payload("once"), r#"{"id":"once","recurrence":null}"#);
    }

    /// Migration 0054 adds the account gate's table and touches nothing
    /// else; its rows go with their account.
    #[test]
    fn migration_0054_adds_the_account_gates() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 54) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
               VALUES ('acc', 'google', 'Work', '2026-12-20', '2026-12-20'),
                      ('other', 'caldav', 'iCloud', '2026-12-20', '2026-12-20');
             INSERT INTO cache_sync_state (account_id, scope, container_id, last_error)
               VALUES ('acc', 'calendars', '', 'provider-busy: http-429');",
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0054_account_gates.sql"))
            .unwrap();
        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(
            count("SELECT COUNT(*) FROM accounts WHERE id IN ('acc', 'other')"),
            2
        );
        assert_eq!(count("SELECT COUNT(*) FROM cache_sync_state"), 1);
        assert_eq!(count("SELECT COUNT(*) FROM account_gates"), 0);
        conn.execute_batch(
            "INSERT INTO account_gates
               (account_id, scope, not_before_ms, noted_at_ms, anchored_at_ms, detail)
               VALUES ('acc', 'account', 1766000600000, 1766000000000, 1766000000000,
                       'http-429'),
                      ('other', 'tasks', 1766000600000, 1766000000000, 1766000000000, NULL),
                      ('other', 'calendars', 1766000600000, NULL, 1766000000000, NULL);
             DELETE FROM accounts WHERE id = 'acc';",
        )
        .unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM account_gates"), 2);
        assert_eq!(
            count("SELECT COUNT(*) FROM account_gates WHERE account_id = 'other'"),
            2
        );
    }

    /// Migration 0055 adds the table of who you are at each account and
    /// touches nothing else; its rows go with their account.
    #[test]
    fn migration_0055_adds_the_own_identity() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 55) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
               VALUES ('acc', 'vikunja', 'Work', '2026-12-21', '2026-12-21'),
                      ('other', 'google', 'Home', '2026-12-21', '2026-12-21');
             INSERT INTO account_gates
               (account_id, scope, not_before_ms, noted_at_ms, anchored_at_ms, detail)
               VALUES ('acc', 'tasks', 1766000600000, 1766000000000, 1766000000000, NULL);",
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0055_account_own_identity.sql"))
            .unwrap();
        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(
            count("SELECT COUNT(*) FROM accounts WHERE id IN ('acc', 'other')"),
            2
        );
        assert_eq!(count("SELECT COUNT(*) FROM account_gates"), 1);
        assert_eq!(count("SELECT COUNT(*) FROM account_own_identity"), 0);
        conn.execute_batch(
            "INSERT INTO account_own_identity
               (account_id, noted_for, person, person_noted_at_ms, address, address_noted_at_ms)
               VALUES ('acc', '2026-12-21', '{\"id\":\"7\",\"name\":\"Toni\"}',
                       1766000000000, NULL, NULL),
                      ('other', '2026-12-21', NULL, NULL, 'me@example.org', 1766000000000);
             DELETE FROM accounts WHERE id = 'acc';",
        )
        .unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM account_own_identity"), 1);
        assert_eq!(
            count("SELECT COUNT(*) FROM account_own_identity WHERE account_id = 'other'"),
            1
        );
    }

    /// Migration 0056 adds the tables of the changes that wait and touches
    /// nothing else. They stay when their account goes: what was still to be
    /// sent is told, not lost.
    #[test]
    fn migration_0056_adds_the_waiting_changes() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 56) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
               VALUES ('acc', 'vikunja', 'Work', '2026-12-23', '2026-12-23');
             INSERT INTO account_gates
               (account_id, scope, not_before_ms, noted_at_ms, anchored_at_ms, detail)
               VALUES ('acc', 'tasks', 1766000600000, 1766000000000, 1766000000000, NULL);",
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0056_write_operations.sql"))
            .unwrap();
        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(count("SELECT COUNT(*) FROM accounts WHERE id = 'acc'"), 1);
        assert_eq!(count("SELECT COUNT(*) FROM account_gates"), 1);
        assert_eq!(count("SELECT COUNT(*) FROM write_operations"), 0);
        conn.execute_batch(
            "INSERT INTO write_operations
               (id, account_id, kind, state, list_id, item_id, title, version, base_json,
                target_json, fields_json, queued, created_at_ms, changed_at_ms)
               VALUES ('op', 'acc', 'task.edit', 'waiting', 'list', 'item', 'Bins out', 1,
                       '{}', '{}', '[]', 1, 1766000000000, 1766000000000);
             INSERT INTO write_lanes (account_id) VALUES ('acc');
             INSERT INTO write_lease (one, holder, expires_at_ms) VALUES (1, 'me', 1766000000000);
             DELETE FROM accounts WHERE id = 'acc';",
        )
        .unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM write_operations"), 1);
        assert_eq!(count("SELECT COUNT(*) FROM write_lanes"), 1);
        assert!(
            conn.execute_batch(
                "INSERT INTO write_lease (one, holder, expires_at_ms) VALUES (2, 'you', 0);"
            )
            .is_err(),
            "one holder for the whole journal"
        );
    }

    /// Migration 0059 tells apart what holds an account and what holds one kind of
    /// its changes. What held an account before goes on holding all of it.
    #[test]
    fn migration_0059_keeps_what_holds_an_account() {
        let mut conn = Connection::open_in_memory().unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 59) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO write_lanes
               (account_id, paused, failures, not_before_ms, anchored_at_ms, last_error)
               VALUES ('yours', 1, 0, NULL, NULL, NULL),
                      ('busy', 0, 3, 1766000120000, 1766000000000, '{}');",
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0059_lane_of_a_family.sql"))
            .unwrap();
        conn.execute_batch(
            "INSERT INTO write_lanes (account_id, scope, failures) VALUES ('busy', 'tasks', 1);",
        )
        .unwrap();
        let mut rows = conn
            .prepare(
                "SELECT account_id || ' ' || scope || ' ' || paused || ' ' || failures || ' '
                        || COALESCE(not_before_ms, '-') || ' ' || COALESCE(anchored_at_ms, '-')
                        || ' ' || COALESCE(last_error, '-')
                   FROM write_lanes ORDER BY account_id, scope",
            )
            .unwrap();
        let rows = rows.query_map([], |row| row.get(0)).unwrap();
        let rows: Vec<String> = rows.map(Result::unwrap).collect();
        assert_eq!(
            rows,
            [
                "busy account 0 3 1766000120000 1766000000000 {}",
                "busy tasks 0 1 - - -",
                "yours account 1 0 - - -",
            ]
        );
    }

    /// A change that waited before 0061 told nobody, and nobody was asked about mail.
    #[test]
    fn migration_0061_keeps_what_waits() {
        let mut conn = Connection::open_in_memory().unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 61) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO write_operations
               (id, account_id, kind, list_id, item_id, state, title, version, base_json,
                fields_json, queued, created_at_ms, changed_at_ms)
               VALUES ('op', 'a', 'edit_event', 'c', 'e', 'waiting', 'Standup', 1, '{}', '[]',
                       1, 1, 2);",
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0061_mail_waits_for_consent.sql"))
            .unwrap();
        let kept: (String, i64, Option<String>) = conn
            .query_row(
                "SELECT title, tells, mail FROM write_operations",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(kept, ("Standup".to_owned(), 0, None));
    }

    /// A changed occurrence's colour stands under one spelling of its slot. Where both
    /// had a row, one is left.
    #[test]
    fn migration_0065_spells_the_slot_one_way() {
        let mut conn = Connection::open_in_memory().unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 65) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        let slot = "::rid::2026-08-10T08:00:00";
        conn.execute_batch(&format!(
            "INSERT INTO color_labels (id, name, hex) VALUES ('red', 'Red', '#ff0000');
             INSERT INTO color_labels (id, name, hex) VALUES ('blue', 'Blue', '#0000ff');
             INSERT INTO event_color_overrides (event_id, color_label_id, updated_at) VALUES
               ('M:A{slot}+00:00', 'red', 'now'),
               ('M:B{slot}Z', 'blue', 'now'),
               ('M:B{slot}+00:00', 'red', 'now'),
               ('M:C{slot}Z', 'red', 'now'),
               ('M:D+00:00', 'red', 'now');",
        ))
        .unwrap();
        conn.execute_batch(include_str!("sql/0065_event_colours_one_spelling.sql"))
            .unwrap();
        let sql = "SELECT event_id || ' ' || color_label_id FROM event_color_overrides ORDER BY 1";
        let mut read = conn.prepare(sql).unwrap();
        let rows = read.query_map([], |row| row.get(0)).unwrap();
        let rows: Vec<String> = rows.map(Result::unwrap).collect();
        assert_eq!(
            rows,
            [
                format!("M:A{slot}Z red"),
                format!("M:B{slot}Z red"),
                format!("M:C{slot}Z red"),
                "M:D+00:00 red".to_owned(),
            ]
        );
    }

    /// A meeting whose account is gone can only be joined, and its link stands in the
    /// event. Of the others nobody knows where they came from.
    #[test]
    fn migration_0068_lets_go_of_meetings_nobody_can_remove() {
        let mut conn = Connection::open_in_memory().unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 68) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
               VALUES ('w', 'webex', 'Webex', 'now', 'now');
             INSERT INTO event_meetings (event_id, account_id, meeting_id, join_url, created_at)
               VALUES ('kept', 'w', 'm1', 'https://a', 'now'),
                      ('left', 'gone', 'm2', 'https://b', 'now');",
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0068_meeting_goes_along.sql"))
            .unwrap();
        let sql = "SELECT event_id, origin, goes FROM event_meetings";
        let mut read = conn.prepare(sql).unwrap();
        let rows = read.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)));
        let rows: Vec<(String, Option<String>, Option<i64>)> =
            rows.unwrap().map(Result::unwrap).collect();
        assert_eq!(rows, [("kept".to_owned(), None, None)]);
    }

    /// What waited before 0062 changes what stands: it was never created by Aperio, and
    /// nothing is looked for.
    #[test]
    fn migration_0062_keeps_what_waits() {
        let mut conn = Connection::open_in_memory().unwrap();
        let tx = conn.transaction().unwrap();
        for migration in MIGRATIONS.iter().filter(|m| m.target < 62) {
            tx.execute_batch(migration.sql).unwrap();
        }
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO write_operations
               (id, account_id, kind, list_id, item_id, state, title, version, base_json,
                fields_json, queued, created_at_ms, changed_at_ms)
               VALUES ('op', 'a', 'edit_task', 'l', 't', 'waiting', 'Bins', 1, '{}', '[]',
                       1, 1, 2);",
        )
        .unwrap();
        conn.execute_batch(include_str!("sql/0062_new_items_wait.sql"))
            .unwrap();
        let kept: (String, Option<String>, Option<String>, bool) = conn
            .query_row(
                "SELECT title, stands_as, known, looked FROM write_operations",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(kept, ("Bins".to_owned(), None, None, false));
        let names: i64 = conn
            .query_row("SELECT count(*) FROM own_names", [], |row| row.get(0))
            .unwrap();
        assert_eq!(names, 0);
    }

    /// The picture of a new contact goes with the change that would create it.
    #[test]
    fn a_new_contacts_picture_goes_with_its_change() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        run(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO write_operations
               (id, account_id, kind, list_id, item_id, state, title, version, base_json,
                fields_json, queued, created_at_ms, changed_at_ms)
               VALUES ('op', 'a', 'create_contact', 'l', 'aperio-new-1', 'waiting', 'Emmy', 1,
                       '{}', '[]', 1, 1, 2);
             INSERT INTO new_contact_photos VALUES ('op', 'image/png', x'01');
             DELETE FROM write_operations;",
        )
        .unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM new_contact_photos", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(left, 0);
    }

    /// What a new item replaces stays where the change that would create it goes.
    #[test]
    fn a_replaced_item_is_left_with_the_change_that_replaces_it() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        run(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO write_operations
               (id, account_id, kind, list_id, item_id, state, title, version, base_json,
                fields_json, queued, created_at_ms, changed_at_ms)
               VALUES ('op', 'a', 'create_event', 'l', 'aperio-new-1', 'waiting', 'Standup', 1,
                       '{}', '[]', 1, 1, 2);
             INSERT INTO replaced_items (operation_id, account_id, list_id, item_id, item_json)
               VALUES ('op', 'b', 'm', 'series::ovr::1', '{}');
             DELETE FROM write_operations;",
        )
        .unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM replaced_items", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    /// Migration 0006 collapses the old `deadline_type` enum into the
    /// new (scheduled, deadline) pair. The data-preservation rules are
    /// documented in the migration header; this test pins all four
    /// branches in one shot.
    #[test]
    fn migration_0006_preserves_legacy_task_dates() {
        // To exercise the migration on real legacy rows we build a
        // snapshot DB at v5 (apply 0001…0005 explicitly), seed the
        // legacy shape, then run 0006 and inspect the output.
        let legacy = Connection::open_in_memory().unwrap();
        legacy.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        legacy
            .execute_batch(include_str!("sql/0001_init.sql"))
            .unwrap();
        legacy
            .execute_batch(include_str!("sql/0002_search.sql"))
            .unwrap();
        legacy
            .execute_batch(include_str!("sql/0003_accounts.sql"))
            .unwrap();
        legacy
            .execute_batch(include_str!("sql/0004_container_overrides.sql"))
            .unwrap();
        legacy
            .execute_batch(include_str!("sql/0005_user_prefs.sql"))
            .unwrap();

        // Migration 0003 already seeds the 'local' account row; skip
        // re-inserting (the SQL we execute_batch'd ran every step).
        legacy
            .execute(
                "INSERT INTO task_lists (id, name, source, account_id, created_at, updated_at)
                 VALUES ('L1', 'List', 'local', 'local',
                         '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .unwrap();

        // Four rows covering each branch of the migration.
        let mk = |id: &str,
                  sd: Option<&str>,
                  dt: Option<&str>,
                  dd: Option<&str>,
                  dtime: Option<&str>| {
            legacy
                .execute(
                    "INSERT INTO tasks (
                        id, list_id, title, status, priority,
                        scheduled_date, deadline_type, deadline_date, deadline_time,
                        created_at, updated_at
                     ) VALUES (?, 'L1', ?, 'open', 'medium', ?, ?, ?, ?,
                               '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    params![id, id, sd, dt, dd, dtime],
                )
                .unwrap();
        };

        // a: legacy "by" deadline — keep deadline as-is.
        mk("a", None, Some("by"), Some("2026-07-31"), None);
        // b: legacy "on" with no scheduled — move to scheduled.
        mk("b", None, Some("on"), Some("2026-08-15"), Some("14:30:00"));
        // c: legacy "on" with scheduled = same day — keep schedule, clear deadline.
        mk(
            "c",
            Some("2026-09-01"),
            Some("on"),
            Some("2026-09-01"),
            None,
        );
        // d: legacy "on" with scheduled = different day — keep both,
        // deadline degrades to "by".
        mk(
            "d",
            Some("2026-10-05"),
            Some("on"),
            Some("2026-10-10"),
            Some("17:00:00"),
        );

        // Apply 0006.
        legacy
            .execute_batch(include_str!("sql/0006_task_time_fields.sql"))
            .unwrap();

        let read = |id: &str| -> (
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ) {
            legacy
                .query_row(
                    "SELECT scheduled_date, scheduled_time, deadline_date, deadline_time
                       FROM tasks WHERE id = ?",
                    params![id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .unwrap()
        };

        // a — "by" preserved verbatim, schedule untouched.
        assert_eq!(
            read("a"),
            (None, None, Some("2026-07-31".to_string()), None)
        );
        // b — "on" without schedule → schedule takes the date+time.
        assert_eq!(
            read("b"),
            (
                Some("2026-08-15".to_string()),
                Some("14:30:00".to_string()),
                None,
                None
            )
        );
        // c — "on" same day as schedule → schedule kept, deadline cleared.
        assert_eq!(
            read("c"),
            (Some("2026-09-01".to_string()), None, None, None)
        );
        // d — "on" different day → both preserved (Plan + Soft-Deadline).
        assert_eq!(
            read("d"),
            (
                Some("2026-10-05".to_string()),
                None,
                Some("2026-10-10".to_string()),
                Some("17:00:00".to_string())
            )
        );
    }
}
