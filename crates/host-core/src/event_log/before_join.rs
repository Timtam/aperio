//! What stands here before this device takes in a dataset, kept in the database beside it until
//! the device syncs with that dataset. A join that fails, or that the app does not live to see
//! the end of, is taken back with it: every row, its clock and every setting is what it was, and
//! so is where this device syncs.

use rusqlite::{Connection, OptionalExtension};
use sync_core::SyncError;

use crate::db::{DbError, DbResult, SharedConn};

/// The tables a join writes to, and those that lose something with the rows in them. What a row
/// is in or names comes before it.
const TABLES: [&str; 22] = [
    "accounts",
    "color_labels",
    "container_color_overrides",
    "section_color_overrides",
    "event_color_overrides",
    "contact_lists",
    "calendars",
    "task_lists",
    "sections",
    "events",
    "tasks",
    "day_markers",
    "day_log",
    "event_groups",
    "event_group_members",
    "event_group_tombstones",
    "event_group_suggestion_declines",
    "event_local_reminders",
    "user_prefs",
    "sync_applied_events",
    "sync_row_clock",
    "sync_conflicts",
];

fn copy_of(table: &str) -> String {
    format!("before_join_{table}")
}

/// Keeps what stands now.
pub(crate) fn keep(db: &SharedConn) -> DbResult<()> {
    let mut conn = db.lock().expect("db mutex poisoned");
    let tx = conn.transaction()?;
    for table in TABLES {
        let copy = copy_of(table);
        tx.execute_batch(&format!(
            "DROP TABLE IF EXISTS {copy}; CREATE TABLE {copy} AS SELECT * FROM {table};"
        ))?;
    }
    Ok(tx.commit()?)
}

/// What stands now is to stay.
pub(crate) fn let_go(db: &SharedConn) -> DbResult<()> {
    let mut conn = db.lock().expect("db mutex poisoned");
    let tx = conn.transaction()?;
    for table in TABLES {
        tx.execute_batch(&format!("DROP TABLE IF EXISTS {};", copy_of(table)))?;
    }
    Ok(tx.commit()?)
}

/// Whether something is kept.
pub(crate) fn is_kept(db: &SharedConn) -> DbResult<bool> {
    let conn = db.lock().expect("db mutex poisoned");
    let kept = "SELECT 1 FROM sqlite_master WHERE name = ?";
    let kept = conn.query_row(kept, [copy_of(TABLES[0])], |_| Ok(()));
    Ok(kept.optional()?.is_some())
}

/// Puts back what was kept, and answers whether anything was.
pub(crate) fn put_back(db: &SharedConn) -> DbResult<bool> {
    if !is_kept(db)? {
        return Ok(false);
    }
    let mut conn = db.lock().expect("db mutex poisoned");
    // Every row goes and comes back: nothing else may go along with it.
    conn.pragma_update(None, "foreign_keys", false)?;
    let done = put_back_in(&mut conn);
    conn.pragma_update(None, "foreign_keys", true)?;
    done.map(|()| true)
}

fn put_back_in(conn: &mut Connection) -> DbResult<()> {
    let tx = conn.transaction()?;
    for table in TABLES.iter().rev() {
        tx.execute(&format!("DELETE FROM {table}"), [])?;
    }
    for table in TABLES {
        let copy = copy_of(table);
        // By name: the app may have been updated since.
        let columns = {
            let mut columns = tx.prepare("SELECT name FROM pragma_table_info(?)")?;
            let names = columns.query_map([&copy], |row| row.get::<_, String>(0))?;
            let names: Result<Vec<_>, _> = names.collect();
            names?.join("\", \"")
        };
        tx.execute_batch(&format!(
            "INSERT INTO {table} (\"{columns}\") SELECT \"{columns}\" FROM {copy};
             DROP TABLE {copy};"
        ))?;
    }
    // A secret may be the dataset's by now.
    tx.execute("DELETE FROM sync_row_clock WHERE kind = 'credential'", [])?;
    // What was read of the accounts that came goes with them.
    let adrift: Vec<(String, i64)> = {
        let mut adrift = tx.prepare(
            "SELECT DISTINCT \"table\", rowid FROM pragma_foreign_key_check
             WHERE rowid IS NOT NULL",
        )?;
        let rows = adrift.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    // What was put back is what it was.
    let adrift = adrift.into_iter();
    for (table, row) in adrift.filter(|(table, _)| !TABLES.contains(&&**table)) {
        tx.execute(&format!("DELETE FROM {table} WHERE rowid = ?"), [row])?;
    }
    Ok(tx.commit()?)
}

pub(crate) fn failed(err: DbError) -> SyncError {
    SyncError::internal(format!("what stood here before the join: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbHandle;
    use adapter_local::LocalAdapter;

    /// What went comes back with all that went along, what came goes with all that hangs on it,
    /// and what is read of an account that was there all along stays.
    #[test]
    fn what_came_and_went_during_a_join_did_not() {
        let dir = tempfile::tempdir().unwrap();
        let db = DbHandle::open(dir.path().join("aperio.sqlite")).unwrap();
        let shared = db.shared();
        let local = LocalAdapter::new(db.shared());
        let run = |sql: &str| shared.lock().unwrap().execute_batch(sql).unwrap();
        let count = |sql: &str| -> i64 {
            let conn = shared.lock().unwrap();
            conn.query_row(sql, [], |row| row.get(0)).unwrap()
        };
        let account = |id: &str| {
            run(&format!(
                "INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
                 VALUES ('{id}', 'x', '{id}', '', '');
                 INSERT INTO account_gates (account_id, scope, not_before_ms, anchored_at_ms)
                 VALUES ('{id}', 's', 1, 1);"
            ));
        };
        account("there");
        let list = local
            .create_task_list("List", None, None, None, None)
            .unwrap();
        local.create_section(&list.id, "Heading", 0, None).unwrap();
        assert!(!put_back(&shared).unwrap());

        keep(&shared).unwrap();
        local.delete_task_list(&list.id).unwrap();
        account("came");
        assert!(put_back(&shared).unwrap());
        assert!(!put_back(&shared).unwrap());

        let lists = local.list_task_lists_sync().unwrap();
        assert!(lists.iter().any(|it| it.id == list.id));
        assert_eq!(count("SELECT count(*) FROM sections"), 1);
        assert_eq!(
            count("SELECT count(*) FROM accounts WHERE id IN ('there', 'came')"),
            1
        );
        assert_eq!(count("SELECT count(*) FROM account_gates"), 1);
        assert_eq!(
            count("SELECT count(*) FROM account_gates WHERE account_id = 'there'"),
            1
        );
        assert_eq!(count("PRAGMA foreign_keys"), 1);
        let left = "SELECT count(*) FROM sqlite_master WHERE name LIKE 'before_join%'";
        assert_eq!(count(left), 0);
    }
}
