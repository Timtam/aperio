//! Sync-conflict repository (DESIGN.md §19.3).
//!
//! Storage layer for the `sync_conflicts` table introduced in
//! migration 0013. The applier writes a row here every time it
//! detects a true field-level divergence; the shells read them out and hand
//! over the user's choice, which [`ConflictsRepo::resolve`] carries out.
//!
//! See [`ConflictRecord`] for the full row shape.

use adapter_local::LocalAdapter;
use chrono::{DateTime, Utc};
use rusqlite::params;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sync_core::{EventPayload, SyncEvent};
use sync_engine::{change_of, stays_of};
use thiserror::Error;

use crate::db::SharedConn;
use crate::event_log::EventLogWriter;

/// `ConflictKind` (which synchronisable table a conflict belongs to) and
/// its `as_str`/`from_str` round-trip are defined in the `sync-engine`
/// crate — the applier, which lives there now, records conflicts with it.
/// Re-exported here because this module owns the `sync_conflicts` table it
/// serialises into. The stored/read shape ([`ConflictRecord`]) and the
/// repository stay desktop-side.
pub use sync_engine::ConflictKind;

/// One pending or resolved conflict. Both `local_value` and
/// `remote_value` are JSON-encoded; a frontend is shown them in words
/// ([`crate::pending_words::ConflictCard`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictRecord {
    pub id: i64,
    pub detected_at: DateTime<Utc>,
    pub row_kind: ConflictKind,
    pub row_id: String,
    pub field: String,
    pub local_value: Option<String>,
    pub remote_value: Option<String>,
    pub remote_device_id: String,
    pub remote_timestamp: DateTime<Utc>,
    /// [`NewConflict::remote_moved`]. Nothing to show.
    pub remote_moved: Option<String>,
    pub resolved: bool,
    pub resolution: Option<ResolutionChoice>,
    pub resolved_at: Option<DateTime<Utc>>,
}

/// Choice the user picks in the §19.3 dialog. Stored as the
/// `resolution` column so we have an audit trail of who decided
/// what.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum ResolutionChoice {
    /// "Meine Version behalten" — no data change.
    KeepLocal,
    /// "Andere Version nehmen" — apply the remote value locally.
    TakeRemote,
}

impl ResolutionChoice {
    pub fn as_str(&self) -> &'static str {
        match self {
            ResolutionChoice::KeepLocal => "keep_local",
            ResolutionChoice::TakeRemote => "take_remote",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "keep_local" => Some(ResolutionChoice::KeepLocal),
            "take_remote" => Some(ResolutionChoice::TakeRemote),
            _ => None,
        }
    }
}

/// Insert-side shape — defined in `sync-engine` (the applier builds it
/// there when it can't auto-merge a field). Same fields as
/// [`ConflictRecord`] minus the SQLite-assigned `id` and the resolution
/// columns. Re-exported so `ConflictsRepo::record` keeps its signature.
pub use sync_engine::NewConflict;

#[derive(Debug, Error)]
pub enum ConflictsError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("invalid conflict kind: {0}")]
    InvalidKind(String),
    #[error("invalid resolution choice: {0}")]
    InvalidResolution(String),
    #[error("conflict {0} not found")]
    NotFound(i64),
}

pub type ConflictsResult<T> = Result<T, ConflictsError>;

impl From<ConflictsError> for cal_core::Error {
    fn from(err: ConflictsError) -> Self {
        let text = err.to_string();
        match err {
            ConflictsError::NotFound(_) => Self::NotFound(text),
            ConflictsError::InvalidKind(_) | ConflictsError::InvalidResolution(_) => {
                Self::InvalidInput(text)
            }
            ConflictsError::Sqlite(_) => Self::internal(text),
        }
    }
}

/// SQLite-backed repository for the `sync_conflicts` table. The applier calls
/// `record` when it can't auto-merge; the shells call `list_unresolved` to
/// render the dialog and `resolve` with the user's choice.
pub struct ConflictsRepo<'a> {
    db: &'a SharedConn,
}

impl<'a> ConflictsRepo<'a> {
    pub fn new(db: &'a SharedConn) -> Self {
        Self { db }
    }

    /// Insert a fresh conflict (or supersede the existing
    /// unresolved one for the same (kind, id, field) — the
    /// partial UNIQUE INDEX in migration 0013 handles the
    /// supersede automatically via INSERT OR REPLACE-style
    /// semantics, but we do it explicitly so the SQL stays
    /// readable.
    pub fn record(&self, c: NewConflict) -> ConflictsResult<i64> {
        let conn = self.db.lock().expect("db mutex poisoned");
        // First clear any prior unresolved conflict on the same
        // field — the user resolves the latest divergence, not
        // every intermediate one. Without this, the UNIQUE INDEX
        // would reject the insert.
        conn.execute(
            "DELETE FROM sync_conflicts
              WHERE row_kind = ? AND row_id = ? AND field = ? AND resolved = 0",
            params![c.row_kind.as_str(), c.row_id, c.field],
        )?;
        conn.execute(
            "INSERT INTO sync_conflicts (
                detected_at, row_kind, row_id, field,
                local_value, remote_value,
                remote_device_id, remote_timestamp,
                remote_moved, resolved
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
            params![
                Utc::now().to_rfc3339(),
                c.row_kind.as_str(),
                c.row_id,
                c.field,
                c.local_value,
                c.remote_value,
                c.remote_device_id,
                c.remote_timestamp.to_rfc3339(),
                c.remote_moved,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Read every unresolved conflict, newest first.
    pub fn list_unresolved(&self) -> ConflictsResult<Vec<ConflictRecord>> {
        let conn = self.db.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, detected_at, row_kind, row_id, field,
                    local_value, remote_value,
                    remote_device_id, remote_timestamp,
                    resolved, resolution, resolved_at, remote_moved
               FROM sync_conflicts
              WHERE resolved = 0
              ORDER BY detected_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_conflict)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r??);
        }
        Ok(out)
    }

    /// Auto-resolve stored conflicts that a newer build no longer considers
    /// genuine — a `recurrence` serialization-drift conflict recorded before
    /// `canonicalize_recurrence` existed, or a metadata field. The applier's
    /// live check only guards NEW envelopes, so without this a pre-fix spurious
    /// conflict lingers in the dialog forever after the user updates. Idempotent
    /// (once pruned there's nothing left to re-check). Clears with `KeepLocal` —
    /// a pure-bookkeeping no-op, since the two values are equal under today's
    /// rules. Returns how many were pruned. Real divergences are untouched.
    pub fn prune_stale(&self) -> ConflictsResult<usize> {
        let parse = |v: &Option<String>| {
            v.as_deref()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                .unwrap_or(serde_json::Value::Null)
        };
        let mut pruned = 0;
        for c in self.list_unresolved()? {
            if !sync_engine::conflict_still_genuine(
                c.row_kind,
                &c.field,
                &parse(&c.local_value),
                &parse(&c.remote_value),
            ) {
                self.mark_resolved(c.id, ResolutionChoice::KeepLocal)?;
                pruned += 1;
            }
        }
        Ok(pruned)
    }

    /// Fetch one conflict by id. Returns `Err(NotFound)` when no
    /// row matches — the command layer translates that to a
    /// "stale dialog" message.
    pub fn get(&self, id: i64) -> ConflictsResult<ConflictRecord> {
        let conn = self.db.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, detected_at, row_kind, row_id, field,
                    local_value, remote_value,
                    remote_device_id, remote_timestamp,
                    resolved, resolution, resolved_at, remote_moved
               FROM sync_conflicts
              WHERE id = ?",
        )?;

        stmt.query_row(params![id], row_to_conflict)
            .map_err(|err| match err {
                rusqlite::Error::QueryReturnedNoRows => ConflictsError::NotFound(id),
                other => ConflictsError::Sqlite(other),
            })?
    }

    /// Settle conflict `id` as the user chose. Keeping the local value changes no
    /// row: the merge kept it already. Taking the other device's writes its value
    /// into the row. Either way the other devices are told, under a new time: they
    /// may hold the other value, and a patch still on its way does not raise the
    /// same conflict again. Answers what kind of row it was about.
    pub fn resolve(
        &self,
        id: i64,
        choice: ResolutionChoice,
        store: &LocalAdapter,
        log: &EventLogWriter,
    ) -> cal_core::Result<ConflictKind> {
        let record = self.get(id)?;
        match choice {
            ResolutionChoice::TakeRemote => log.append(take_remote(store, &record)?),
            // Nothing is left to keep of a row that is gone.
            ResolutionChoice::KeepLocal => {
                if let Some(kept) = kept_local(store, &record)? {
                    log.append(kept);
                }
            }
        }
        self.mark_resolved(id, choice)?;
        Ok(record.row_kind)
    }

    /// Flip `resolved = 1` and record the choice + timestamp.
    fn mark_resolved(&self, id: i64, choice: ResolutionChoice) -> ConflictsResult<()> {
        let conn = self.db.lock().expect("db mutex poisoned");
        let affected = conn.execute(
            "UPDATE sync_conflicts
                SET resolved = 1,
                    resolution = ?,
                    resolved_at = ?
              WHERE id = ?",
            params![choice.as_str(), Utc::now().to_rfc3339(), id,],
        )?;
        if affected == 0 {
            return Err(ConflictsError::NotFound(id));
        }
        Ok(())
    }

    /// Count of unresolved rows. Used by the status indicator so
    /// the badge can flip on without loading the full list.
    pub fn unresolved_count(&self) -> ConflictsResult<usize> {
        let conn = self.db.lock().expect("db mutex poisoned");
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sync_conflicts WHERE resolved = 0",
            [],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }
}

/// What to tell the other devices of the value that stays: the field as the row has it now. None
/// where the row is gone.
fn kept_local(
    store: &LocalAdapter,
    record: &ConflictRecord,
) -> cal_core::Result<Option<SyncEvent>> {
    fn told<R: Serialize>(
        row: Option<R>,
        record: &ConflictRecord,
        change: fn(EventPayload) -> SyncEvent,
    ) -> cal_core::Result<Option<SyncEvent>> {
        let (kind, id) = (record.row_kind, record.row_id.as_str());
        let row = row.map(|row| stays_of(kind, id, &record.field, &row));
        Ok(row.transpose()?.map(change))
    }
    let id = record.row_id.as_str();
    match record.row_kind {
        ConflictKind::Event => {
            let row = store.get_event_by_id(id)?;
            told(row, record, SyncEvent::EventUpdated)
        }
        ConflictKind::Task => {
            let row = store.get_task_by_id(id)?;
            told(row, record, SyncEvent::TaskUpdated)
        }
        ConflictKind::TaskList => {
            let row = store.get_task_list_by_id(id)?;
            told(row, record, SyncEvent::TaskListUpdated)
        }
        ConflictKind::Calendar => {
            let row = store.get_calendar_by_id(id)?;
            told(row, record, SyncEvent::CalendarUpdated)
        }
        ConflictKind::ColorLabel => {
            let row = store.get_color_label_by_id(id)?;
            told(row, record, SyncEvent::ColorLabelUpdated)
        }
    }
}

/// Write the other device's value into the row the conflict is about, and say
/// what to tell the other devices of it.
fn take_remote(store: &LocalAdapter, record: &ConflictRecord) -> cal_core::Result<SyncEvent> {
    // Null where the other device cleared the field.
    let value: Value = match &record.remote_value {
        Some(raw) => serde_json::from_str(raw).map_err(unreadable)?,
        None => Value::Null,
    };
    let (id, field) = (record.row_id.as_str(), record.field.as_str());
    let kind = record.row_kind;
    Ok(match kind {
        ConflictKind::Event => {
            let before = there(store.get_event_by_id(id)?, "event")?;
            let mine = record.local_value.as_deref();
            let mut row = sync_engine::take_remote_event_field(&before, field, mine, &value)
                .map_err(unreadable)?;
            row.updated_at = Utc::now();
            store.upsert_event_from_sync(&row)?;
            SyncEvent::EventUpdated(change_of(kind, id, Some(&before), &row)?)
        }
        ConflictKind::Task => {
            let before = there(store.get_task_by_id(id)?, "task")?;
            let moved = record.remote_moved.as_deref();
            let mut row = sync_engine::take_remote_task_field(&before, field, &value, moved)
                .map_err(unreadable)?;
            row.updated_at = Utc::now();
            store.upsert_task_from_sync(&row)?;
            SyncEvent::TaskUpdated(change_of(kind, id, Some(&before), &row)?)
        }
        ConflictKind::TaskList => {
            let before = there(store.get_task_list_by_id(id)?, "task list")?;
            let row = patched(&before, field, value)?;
            store.upsert_task_list_from_sync(&row)?;
            SyncEvent::TaskListUpdated(change_of(kind, id, Some(&before), &row)?)
        }
        ConflictKind::Calendar => {
            let before = there(store.get_calendar_by_id(id)?, "calendar")?;
            let row = patched(&before, field, value)?;
            store.upsert_calendar_from_sync(&row)?;
            SyncEvent::CalendarUpdated(change_of(kind, id, Some(&before), &row)?)
        }
        ConflictKind::ColorLabel => {
            let before = there(store.get_color_label_by_id(id)?, "color label")?;
            let row = patched(&before, field, value)?;
            store.upsert_color_label_from_sync(&row)?;
            SyncEvent::ColorLabelUpdated(change_of(kind, id, Some(&before), &row)?)
        }
    })
}

fn there<T>(row: Option<T>, what: &str) -> cal_core::Result<T> {
    row.ok_or_else(|| {
        cal_core::Error::NotFound(format!("the {what} of the conflict no longer exists"))
    })
}

fn unreadable(err: impl std::fmt::Display) -> cal_core::Error {
    cal_core::Error::internal(format!("the other device's value: {err}"))
}

/// `row` with one field of its JSON form replaced.
pub(crate) fn patched<T: Serialize + DeserializeOwned>(
    row: &T,
    field: &str,
    value: Value,
) -> cal_core::Result<T> {
    let mut json = serde_json::to_value(row).map_err(unreadable)?;
    if let Some(fields) = json.as_object_mut() {
        fields.insert(field.to_owned(), value);
    }
    serde_json::from_value(json).map_err(unreadable)
}

fn row_to_conflict(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConflictsResult<ConflictRecord>> {
    let id: i64 = row.get(0)?;
    let detected_at_raw: String = row.get(1)?;
    let row_kind_raw: String = row.get(2)?;
    let row_id: String = row.get(3)?;
    let field: String = row.get(4)?;
    let local_value: Option<String> = row.get(5)?;
    let remote_value: Option<String> = row.get(6)?;
    let remote_device_id: String = row.get(7)?;
    let remote_timestamp_raw: String = row.get(8)?;
    let resolved_int: i64 = row.get(9)?;
    let resolution_raw: Option<String> = row.get(10)?;
    let resolved_at_raw: Option<String> = row.get(11)?;
    let remote_moved: Option<String> = row.get(12)?;
    Ok((|| -> ConflictsResult<ConflictRecord> {
        let row_kind = ConflictKind::from_str(&row_kind_raw)
            .ok_or_else(|| ConflictsError::InvalidKind(row_kind_raw.clone()))?;
        let resolution = match resolution_raw {
            Some(s) => Some(
                ResolutionChoice::from_str(&s)
                    .ok_or_else(|| ConflictsError::InvalidResolution(s))?,
            ),
            None => None,
        };
        Ok(ConflictRecord {
            id,
            detected_at: parse_ts(&detected_at_raw)?,
            row_kind,
            row_id,
            field,
            local_value,
            remote_value,
            remote_device_id,
            remote_timestamp: parse_ts(&remote_timestamp_raw)?,
            remote_moved,
            resolved: resolved_int != 0,
            resolution,
            resolved_at: resolved_at_raw.map(|s| parse_ts(&s)).transpose()?,
        })
    })())
}

fn parse_ts(s: &str) -> ConflictsResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|err| {
            ConflictsError::Sqlite(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(err),
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbHandle;
    use tempfile::TempDir;

    fn fresh_db() -> (TempDir, DbHandle) {
        let dir = TempDir::new().unwrap();
        let db = DbHandle::open(dir.path().join("test.sqlite")).unwrap();
        (dir, db)
    }

    fn fake_conflict(field: &str) -> NewConflict {
        NewConflict {
            row_kind: ConflictKind::Event,
            row_id: "ev-1".into(),
            field: field.into(),
            local_value: Some("\"local\"".into()),
            remote_value: Some("\"remote\"".into()),
            remote_device_id: "dev-other".into(),
            remote_timestamp: Utc::now(),
            remote_moved: None,
        }
    }

    #[test]
    fn record_then_list_returns_one_row() {
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        let repo = ConflictsRepo::new(&shared);
        repo.record(fake_conflict("title")).unwrap();
        let rows = repo.list_unresolved().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].field, "title");
        assert_eq!(rows[0].row_kind, ConflictKind::Event);
        assert!(!rows[0].resolved);
    }

    #[test]
    fn second_conflict_on_same_field_supersedes_prior() {
        // The UNIQUE INDEX is partial on `resolved = 0`; the
        // repo's `record` clears any prior unresolved row before
        // inserting the new one. Net effect: only one unresolved
        // conflict per (kind, id, field).
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        let repo = ConflictsRepo::new(&shared);
        repo.record(NewConflict {
            local_value: Some("\"old-local\"".into()),
            remote_value: Some("\"old-remote\"".into()),
            ..fake_conflict("title")
        })
        .unwrap();
        repo.record(NewConflict {
            local_value: Some("\"new-local\"".into()),
            remote_value: Some("\"new-remote\"".into()),
            ..fake_conflict("title")
        })
        .unwrap();
        let rows = repo.list_unresolved().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].local_value.as_deref(), Some("\"new-local\""));
    }

    #[test]
    fn prune_stale_drops_spurious_recurrence_but_keeps_real_conflict() {
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        let repo = ConflictsRepo::new(&shared);
        // Spurious: the SAME daily recurrence, but the remote payload (older
        // build) omits the §9.12 default axes the current model always emits.
        // These are the exact shapes from a real cross-device conflict.
        repo.record(NewConflict {
            row_kind: ConflictKind::Task,
            row_id: "task-1".into(),
            field: "recurrence".into(),
            local_value: Some(
                r#"{"anchor":"from_date","day_of_month":null,"day_of_week":null,"end":{"type":"never"},"fixed_dates":null,"frequency":"daily","interval":1,"placement":"schedule"}"#
                    .into(),
            ),
            remote_value: Some(
                r#"{"day_of_month":null,"day_of_week":null,"end":{"type":"never"},"frequency":"daily","interval":1}"#
                    .into(),
            ),
            remote_device_id: "dev-other".into(),
            remote_timestamp: Utc::now(),
            remote_moved: None,
        })
        .unwrap();
        // Real: genuinely different status — must survive the prune.
        repo.record(NewConflict {
            row_kind: ConflictKind::Task,
            row_id: "task-1".into(),
            field: "status".into(),
            local_value: Some("\"completed\"".into()),
            remote_value: Some("\"open\"".into()),
            remote_device_id: "dev-other".into(),
            remote_timestamp: Utc::now(),
            remote_moved: None,
        })
        .unwrap();

        assert_eq!(repo.unresolved_count().unwrap(), 2);
        assert_eq!(repo.prune_stale().unwrap(), 1, "only the recurrence one");
        let rows = repo.list_unresolved().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].field, "status", "the real conflict stays");
        // Idempotent — a second pass finds nothing to prune.
        assert_eq!(repo.prune_stale().unwrap(), 0);
    }

    #[test]
    fn mark_resolved_takes_row_out_of_unresolved_list() {
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        let repo = ConflictsRepo::new(&shared);
        let id = repo.record(fake_conflict("title")).unwrap();
        assert_eq!(repo.unresolved_count().unwrap(), 1);
        repo.mark_resolved(id, ResolutionChoice::KeepLocal).unwrap();
        assert_eq!(repo.unresolved_count().unwrap(), 0);
        // The resolved row stays available via direct fetch.
        let row = repo.get(id).unwrap();
        assert!(row.resolved);
        assert_eq!(row.resolution, Some(ResolutionChoice::KeepLocal));
    }

    #[test]
    fn unresolved_count_excludes_resolved() {
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        let repo = ConflictsRepo::new(&shared);
        let id1 = repo.record(fake_conflict("title")).unwrap();
        let _id2 = repo.record(fake_conflict("location")).unwrap();
        repo.mark_resolved(id1, ResolutionChoice::TakeRemote)
            .unwrap();
        assert_eq!(repo.unresolved_count().unwrap(), 1);
    }

    #[test]
    fn resolved_row_does_not_block_new_conflict_on_same_field() {
        // Partial UNIQUE INDEX is filtered by `resolved = 0`, so
        // a resolved row from earlier shouldn't reject a fresh
        // conflict.
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        let repo = ConflictsRepo::new(&shared);
        let id1 = repo.record(fake_conflict("title")).unwrap();
        repo.mark_resolved(id1, ResolutionChoice::KeepLocal)
            .unwrap();
        // Same field, fresh divergence:
        repo.record(fake_conflict("title")).unwrap();
        assert_eq!(repo.unresolved_count().unwrap(), 1);
    }

    #[test]
    fn get_on_missing_id_returns_not_found() {
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        let repo = ConflictsRepo::new(&shared);
        let err = repo.get(9999).unwrap_err();
        assert!(matches!(err, ConflictsError::NotFound(9999)));
    }
}
