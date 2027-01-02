//! What stands here before this device syncs with another dataset, kept until it does: the rows
//! in the database beside them, and a secret that changes meanwhile in the keychain beside it.
//! A join that fails, or that the app does not live to see the end of, is taken back with it:
//! every row, its clock, every setting and every secret is what it was, and so is where this
//! device syncs.

use std::fmt::Display;

use rusqlite::{params, Connection, OptionalExtension};
use sync_core::{SyncError, SyncResult};
use sync_engine::{SecretError, SecretSlot, SecretStore, WrittenOver};

use crate::db::{DbError, DbResult, SharedConn};
use crate::operations::give_up_account;

/// The tables a join writes to, and those that lose something with the rows in them. What a row
/// is in or names comes before it. What waits to be sent is not among them: it may have gone out
/// since, and is given up only with an account that is really gone ([`let_go`]).
const TABLES: [&str; 25] = [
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
    "task_local_reminders",
    "user_prefs",
    "remote_plugins",
    "sync_assets_pushed",
    "sync_applied_events",
    "sync_row_clock",
    "sync_conflicts",
];

/// The secrets that changed since, without their values. There from the first step to the last.
const SECRETS: &str = "before_join_secrets";

/// The copies in the keychain nobody needs any more, until they are gone ([`sweep`]).
const COPIES: &str = "before_join_copies";

/// The copy of a secret that was not there: not every keychain takes an empty one.
const NOTHING: &str = "-";

fn copy_of(table: &str) -> String {
    format!("before_join_{table}")
}

/// Where the keychain holds what an account's secrets were.
fn kept_for(account: &str) -> String {
    format!("before-join.{account}")
}

fn is_there(conn: &Connection, table: &str) -> DbResult<bool> {
    let sql = "SELECT 1 FROM sqlite_master WHERE name = ?";
    let there = conn.query_row(sql, [table], |_| Ok(())).optional()?;
    Ok(there.is_some())
}

/// Whether the rows here may be another dataset's, and what they were lies beside them.
pub(crate) fn is_on(conn: &Connection) -> DbResult<bool> {
    is_there(conn, &copy_of(TABLES[0]))
}

/// Whether a join is neither [through](let_go) nor wholly taken back.
pub(crate) fn is_kept(db: &SharedConn) -> SyncResult<bool> {
    let conn = db.lock().expect("db mutex poisoned");
    is_there(&conn, SECRETS).map_err(failed)
}

/// Keeps what stands now.
pub(crate) fn keep(db: &SharedConn) -> SyncResult<()> {
    let keep = || -> DbResult<()> {
        let mut conn = db.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        create_notes(&tx, SECRETS)?;
        for table in TABLES {
            let copy = copy_of(table);
            tx.execute_batch(&format!("CREATE TABLE {copy} AS SELECT * FROM {table};"))?;
        }
        Ok(tx.commit()?)
    };
    keep().map_err(failed)
}

fn create_notes(conn: &Connection, table: &str) -> DbResult<()> {
    Ok(conn.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS {table} (
            account_id TEXT NOT NULL,
            slot       TEXT NOT NULL,
            was_there  INTEGER NOT NULL,
            PRIMARY KEY (account_id, slot)
         );"
    ))?)
}

/// What stands now is to stay, and nothing is kept any more.
pub(crate) fn let_go(db: &SharedConn, secrets: &dyn SecretStore) -> SyncResult<()> {
    let let_go = || -> DbResult<()> {
        let mut conn = db.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        if is_on(&tx)? {
            give_up_gone_accounts(&tx)?;
        }
        for table in TABLES {
            tx.execute_batch(&format!("DROP TABLE IF EXISTS {};", copy_of(table)))?;
        }
        create_notes(&tx, COPIES)?;
        tx.execute_batch(&format!(
            "INSERT OR REPLACE INTO {COPIES} SELECT * FROM {SECRETS};
             DROP TABLE {SECRETS};"
        ))?;
        Ok(tx.commit()?)
    };
    let_go().map_err(failed)?;
    // The join stands: what is left is done the next time.
    if let Err(err) = sweep(db, secrets) {
        tracing::warn!(?err, "copies of secrets stay in the keychain for now");
    }
    Ok(())
}

/// Deletes the copies nobody needs any more. Where the keychain refuses, the next start or join
/// does.
pub(crate) fn sweep(db: &SharedConn, secrets: &dyn SecretStore) -> SyncResult<()> {
    let copies = noted(&db.lock().expect("db mutex poisoned"), COPIES).map_err(failed)?;
    let refused = copies.iter().filter(|it| !forgets_copy(secrets, it));
    if refused.count() > 0 {
        return Ok(());
    }
    let conn = db.lock().expect("db mutex poisoned");
    let gone = conn.execute_batch(&format!("DROP TABLE IF EXISTS {COPIES};"));
    gone.map_err(failed)
}

/// What waited for an account the dataset does not have never arrives.
fn give_up_gone_accounts(conn: &Connection) -> DbResult<()> {
    let gone: Vec<(String, String)> = {
        let mut gone = conn.prepare(
            "SELECT id, display_name FROM before_join_accounts
             WHERE id NOT IN (SELECT id FROM accounts)",
        )?;
        let rows = gone.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for (account, name) in gone {
        conn.execute(
            "UPDATE write_operations SET account_name = ?2 WHERE account_id = ?1",
            params![account, name],
        )?;
        give_up_account(conn, &account)?;
    }
    Ok(())
}

/// Puts back what was kept: the rows, and then the secrets. What is back stays back, so a second
/// try goes on where the first one failed, and a secret this device [wrote itself](OwnSecrets)
/// since stays.
pub(crate) fn put_back(db: &SharedConn, secrets: &dyn SecretStore) -> SyncResult<()> {
    let changed = {
        let mut conn = db.lock().expect("db mutex poisoned");
        put_rows_back(&mut conn).map_err(failed)?;
        noted(&conn, SECRETS).map_err(failed)?
    };
    for it in changed {
        put_secret_back(secrets, &it).map_err(failed)?;
        if forgets_copy(secrets, &it) {
            let back = format!("DELETE FROM {SECRETS} WHERE account_id = ? AND slot = ?");
            let conn = db.lock().expect("db mutex poisoned");
            let back = conn.execute(&back, [&it.account, it.slot.wire_name()]);
            back.map_err(failed)?;
        }
    }
    Ok(())
}

/// Puts the rows back, where they are not. Before the schema is brought up to date where the app
/// starts: what comes back has the one it was kept with.
pub(crate) fn put_rows_back(conn: &mut Connection) -> DbResult<()> {
    if !is_on(conn)? {
        return Ok(());
    }
    // Every row goes and comes back: nothing else may go along with it.
    conn.pragma_update(None, "foreign_keys", false)?;
    let done = rows_back(conn);
    conn.pragma_update(None, "foreign_keys", true)?;
    done
}

fn rows_back(conn: &mut Connection) -> DbResult<()> {
    let tx = conn.transaction()?;
    // An older version kept fewer: of a table it did not know there is nothing to put back.
    let mut kept = Vec::new();
    for table in TABLES {
        if is_there(&tx, &copy_of(table))? {
            kept.push(table);
        }
    }
    for table in kept.iter().rev() {
        tx.execute(&format!("DELETE FROM {table}"), [])?;
    }
    for table in kept {
        let copy = copy_of(table);
        // By name: where it failed at the start, the schema is a newer one by now.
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

/// A secret that changed since.
struct Changed {
    account: String,
    slot: SecretSlot,
    was_there: bool,
}

/// The secrets noted in `table`, none where it is not there.
fn noted(conn: &Connection, table: &str) -> DbResult<Vec<Changed>> {
    if !is_there(conn, table)? {
        return Ok(Vec::new());
    }
    let mut changed = conn.prepare(&format!("SELECT * FROM {table}"))?;
    let rows = changed.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    let rows: Vec<(String, String, bool)> = rows.collect::<Result<_, _>>()?;
    let changed = rows.into_iter().filter_map(|(account, slot, was_there)| {
        let slot = SecretSlot::ALL.iter().find(|it| it.wire_name() == slot);
        slot.map(|&slot| Changed {
            account,
            slot,
            was_there,
        })
    });
    Ok(changed.collect())
}

fn put_secret_back(secrets: &dyn SecretStore, it: &Changed) -> Result<(), SecretError> {
    match secrets.retrieve(&kept_for(&it.account), it.slot) {
        Ok(before) if it.was_there => secrets.store(&it.account, it.slot, &before),
        Ok(_) => secrets.delete(&it.account, it.slot),
        // It was not written over yet, or this device wrote there itself since.
        Err(SecretError::NotFound) => Ok(()),
        Err(err) => Err(err),
    }
}

/// Whether the copy of this secret is gone.
fn forgets_copy(secrets: &dyn SecretStore, it: &Changed) -> bool {
    let gone = secrets.delete(&kept_for(&it.account), it.slot);
    if let Err(err) = &gone {
        tracing::warn!(?err, "a copy of a secret stays in the keychain for now");
    }
    gone.is_ok()
}

/// The secrets the join wrote over, and nobody here since.
pub(crate) fn written_over(
    db: &SharedConn,
    secrets: &dyn SecretStore,
) -> SyncResult<Vec<WrittenOver>> {
    let noted = noted(&db.lock().expect("db mutex poisoned"), SECRETS).map_err(failed)?;
    let before = |it: Changed| {
        let before = secrets.retrieve(&kept_for(&it.account), it.slot);
        let (account, slot) = (it.account, it.slot);
        let over = before.map(|before| WrittenOver {
            account,
            slot,
            before,
        });
        present(over).map_err(failed).transpose()
    };
    let noted = noted.into_iter().filter(|it| it.was_there);
    noted.filter_map(before).collect()
}

/// A secret that is not there is none; one that cannot be read is an error.
fn present<T>(found: Result<T, SecretError>) -> Result<Option<T>, SecretError> {
    match found {
        Ok(secret) => Ok(Some(secret)),
        Err(SecretError::NotFound) => Ok(None),
        Err(err) => Err(err),
    }
}

/// The keychain, for whoever writes to it during a join: what is overwritten or deleted there is
/// kept first.
pub(crate) struct KeptSecrets<'a> {
    pub db: &'a SharedConn,
    pub secrets: &'a dyn SecretStore,
}

impl KeptSecrets<'_> {
    fn keep(&self, account: &str, slot: SecretSlot) -> Result<(), SecretError> {
        let unnoted = |err: DbError| SecretError::Backend(err.to_string());
        let known = {
            let conn = self.db.lock().expect("db mutex poisoned");
            if !is_on(&conn).map_err(unnoted)? {
                return Ok(());
            }
            let noted = noted(&conn, SECRETS).map_err(unnoted)?;
            let mut noted = noted.iter();
            noted.any(|it| it.account == account && it.slot == slot)
        };
        let copy = kept_for(account);
        if present(self.secrets.retrieve(&copy, slot))?.is_some() {
            if known {
                return Ok(());
            }
            // Left by an earlier join: it would be taken for the one of this.
            self.secrets.delete(&copy, slot)?;
        }
        let before = present(self.secrets.retrieve(account, slot))?;
        // The note first: a copy nobody knows of would stay for good.
        let note = format!("INSERT OR REPLACE INTO {SECRETS} VALUES (?, ?, ?)");
        let values = params![account, slot.wire_name(), before.is_some()];
        let conn = self.db.lock().expect("db mutex poisoned");
        conn.execute(&note, values)
            .map_err(|err| unnoted(err.into()))?;
        drop(conn);
        let before = before.as_deref().unwrap_or(NOTHING);
        self.secrets.store(&copy, slot, before)
    }
}

impl SecretStore for KeptSecrets<'_> {
    fn store(&self, account_id: &str, slot: SecretSlot, value: &str) -> Result<(), SecretError> {
        self.keep(account_id, slot)?;
        self.secrets.store(account_id, slot, value)
    }

    fn retrieve(&self, account_id: &str, slot: SecretSlot) -> Result<String, SecretError> {
        self.secrets.retrieve(account_id, slot)
    }

    fn delete(&self, account_id: &str, slot: SecretSlot) -> Result<(), SecretError> {
        self.keep(account_id, slot)?;
        self.secrets.delete(account_id, slot)
    }

    fn delete_all(&self, account_id: &str) -> Result<(), SecretError> {
        for slot in SecretSlot::ALL {
            self.keep(account_id, *slot)?;
        }
        self.secrets.delete_all(account_id)
    }
}

/// The keychain, for what this device writes to it by itself and no dataset: a join that is
/// taken back does not bring back what was there before.
pub(crate) struct OwnSecrets<'a>(pub &'a dyn SecretStore);

/// What is written stands, even if the copy cannot go.
fn told(gone: Result<(), SecretError>) {
    if let Err(err) = gone {
        tracing::warn!(?err, "what a secret was before a join stays");
    }
}

impl SecretStore for OwnSecrets<'_> {
    fn store(&self, account_id: &str, slot: SecretSlot, value: &str) -> Result<(), SecretError> {
        self.0.store(account_id, slot, value)?;
        told(self.0.delete(&kept_for(account_id), slot));
        Ok(())
    }

    fn retrieve(&self, account_id: &str, slot: SecretSlot) -> Result<String, SecretError> {
        self.0.retrieve(account_id, slot)
    }

    fn delete(&self, account_id: &str, slot: SecretSlot) -> Result<(), SecretError> {
        self.0.delete(account_id, slot)?;
        told(self.0.delete(&kept_for(account_id), slot));
        Ok(())
    }

    fn delete_all(&self, account_id: &str) -> Result<(), SecretError> {
        self.0.delete_all(account_id)?;
        told(self.0.delete_all(&kept_for(account_id)));
        Ok(())
    }
}

fn failed(err: impl Display) -> SyncError {
    SyncError::internal(format!("what stood here before the join: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbHandle;
    use crate::event_log::DesktopSyncStore;
    use adapter_local::LocalAdapter;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::Arc;
    use sync_engine::test_support::FakeSecrets;
    use sync_engine::SyncStore;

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

        keep(&shared).unwrap();
        local.delete_task_list(&list.id).unwrap();
        account("came");
        let secrets = FakeSecrets::default();
        put_back(&shared, &secrets).unwrap();
        assert!(is_kept(&shared).unwrap());
        // Once more puts nothing back: there is nothing left to.
        local.create_color_label("Since", "#112233").unwrap();
        put_back(&shared, &secrets).unwrap();
        assert_eq!(count("SELECT count(*) FROM color_labels"), 1);
        let_go(&shared, &secrets).unwrap();
        assert!(!is_kept(&shared).unwrap());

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

    /// A secret the dataset or a new target wrote over is what it was, a deleted one is there
    /// again, and one that came goes. What stands stays, and no copy is left either way.
    #[test]
    fn a_secret_that_changed_during_a_join_did_not() {
        use SecretSlot::{ApiToken, Password, RefreshToken};
        for stands in [true, false] {
            let db = DbHandle::open_in_memory().unwrap();
            let shared = db.shared();
            let keychain = FakeSecrets::default();
            let kept = KeptSecrets {
                db: &shared,
                secrets: &keychain,
            };
            let all = || {
                let of = |account: &str| {
                    let slot = |slot: &SecretSlot| keychain.retrieve(account, *slot).ok();
                    SecretSlot::ALL.iter().filter_map(slot).collect::<Vec<_>>()
                };
                ["a", "b", "came"].map(of)
            };
            kept.store("a", Password, "before").unwrap();
            kept.store("a", ApiToken, "token").unwrap();
            kept.store("b", RefreshToken, "stays").unwrap();
            let before = all();
            assert!(!is_kept(&shared).unwrap());

            keep(&shared).unwrap();
            kept.store("a", Password, "theirs").unwrap();
            kept.store("a", Password, "newer").unwrap();
            kept.delete("b", RefreshToken).unwrap();
            kept.store("came", Password, "came").unwrap();
            kept.delete_all("a").unwrap();
            let after = all();
            assert_ne!(before, after);
            if !stands {
                put_back(&shared, &keychain).unwrap();
                assert_eq!(all(), before);
                // They are this device's again: a second try leaves them alone.
                for (account, before) in [("a", Some("before")), ("came", None)] {
                    kept.store(account, Password, "since").unwrap();
                    put_back(&shared, &keychain).unwrap();
                    assert_eq!(keychain.retrieve(account, Password).unwrap(), "since");
                    match before {
                        Some(before) => kept.store(account, Password, before).unwrap(),
                        None => kept.delete(account, Password).unwrap(),
                    }
                }
            }
            let_go(&shared, &keychain).unwrap();
            assert_eq!(all(), if stands { after } else { before });
            for account in ["a", "b", "came"] {
                for slot in SecretSlot::ALL {
                    keychain.retrieve(&kept_for(account), *slot).unwrap_err();
                }
            }
        }
    }

    /// What this device wrote or deleted itself since stays, unless the dataset went over it once
    /// more.
    #[test]
    fn what_this_device_wrote_itself_stays() {
        use SecretSlot::Password;
        let db = DbHandle::open_in_memory().unwrap();
        let shared = db.shared();
        let keychain = FakeSecrets::default();
        let kept = KeptSecrets {
            db: &shared,
            secrets: &keychain,
        };
        let own = OwnSecrets(&keychain);
        for account in ["changed", "again", "deleted", "gone"] {
            own.store(account, Password, "before").unwrap();
        }
        keep(&shared).unwrap();
        for account in ["changed", "again", "deleted", "gone", "came"] {
            kept.store(account, Password, "theirs").unwrap();
        }
        assert_eq!(written_over(&shared, &keychain).unwrap().len(), 4);
        for account in ["changed", "again", "came"] {
            own.store(account, Password, "own").unwrap();
        }
        own.delete("deleted", Password).unwrap();
        own.delete_all("gone").unwrap();
        assert!(written_over(&shared, &keychain).unwrap().is_empty());
        kept.store("again", Password, "theirs").unwrap();
        let over = written_over(&shared, &keychain).unwrap();
        let again = WrittenOver {
            account: "again".into(),
            slot: Password,
            before: "own".into(),
        };
        assert_eq!(over, [again]);

        put_back(&shared, &keychain).unwrap();
        for account in ["changed", "again", "came"] {
            assert_eq!(keychain.retrieve(account, Password).unwrap(), "own");
        }
        for account in ["deleted", "gone"] {
            keychain.retrieve(account, Password).unwrap_err();
        }
    }

    /// Where the keychain refuses, what is left is done the next time.
    #[test]
    fn a_keychain_that_refuses_is_asked_again() {
        use SecretSlot::Password;
        #[derive(Default)]
        struct Moody {
            keychain: FakeSecrets,
            refuses: AtomicBool,
            is_mute: AtomicBool,
        }
        impl Moody {
            fn asked(&self) -> Result<&FakeSecrets, SecretError> {
                match self.refuses.load(SeqCst) {
                    true => Err(SecretError::Backend("locked".into())),
                    false => Ok(&self.keychain),
                }
            }
        }
        impl SecretStore for Moody {
            fn store(&self, id: &str, slot: SecretSlot, value: &str) -> Result<(), SecretError> {
                self.asked()?.store(id, slot, value)
            }
            fn retrieve(&self, id: &str, slot: SecretSlot) -> Result<String, SecretError> {
                match self.is_mute.load(SeqCst) {
                    true => Err(SecretError::Backend("locked".into())),
                    false => self.keychain.retrieve(id, slot),
                }
            }
            fn delete(&self, id: &str, slot: SecretSlot) -> Result<(), SecretError> {
                self.asked()?.delete(id, slot)
            }
            fn delete_all(&self, id: &str) -> Result<(), SecretError> {
                self.asked()?.delete_all(id)
            }
        }
        for stands in [true, false] {
            let db = DbHandle::open_in_memory().unwrap();
            let shared = db.shared();
            let moody = Moody::default();
            let kept = KeptSecrets {
                db: &shared,
                secrets: &moody,
            };
            kept.store("a", Password, "before").unwrap();
            keep(&shared).unwrap();
            kept.store("a", Password, "theirs").unwrap();
            assert_eq!(written_over(&shared, &moody).unwrap().len(), 1);
            moody.is_mute.store(true, SeqCst);
            written_over(&shared, &moody).unwrap_err();
            moody.is_mute.store(false, SeqCst);
            moody.refuses.store(true, SeqCst);
            match stands {
                true => let_go(&shared, &moody).unwrap(),
                false => drop(put_back(&shared, &moody).unwrap_err()),
            }
            assert_eq!(is_kept(&shared).unwrap(), !stands);
            let copy = || moody.retrieve(&kept_for("a"), Password);
            assert_eq!(copy().unwrap(), "before");
            moody.refuses.store(false, SeqCst);
            match stands {
                true => sweep(&shared, &moody).unwrap(),
                false => put_back(&shared, &moody).unwrap(),
            }
            copy().unwrap_err();
            let is = moody.retrieve("a", Password).unwrap();
            assert_eq!(is, if stands { "theirs" } else { "before" });
            let conn = shared.lock().unwrap();
            assert!(!is_there(&conn, COPIES).unwrap());
        }
    }

    /// The next join makes its own copy, also where the one of the last is still there.
    #[test]
    fn a_copy_that_was_left_is_not_taken_for_a_new_one() {
        use SecretSlot::Password;
        let db = DbHandle::open_in_memory().unwrap();
        let shared = db.shared();
        let keychain = FakeSecrets::default();
        let kept = KeptSecrets {
            db: &shared,
            secrets: &keychain,
        };
        keychain.store("a", Password, "now").unwrap();
        keychain
            .store(&kept_for("a"), Password, "long ago")
            .unwrap();
        keep(&shared).unwrap();
        kept.store("a", Password, "theirs").unwrap();
        put_back(&shared, &keychain).unwrap();
        assert_eq!(keychain.retrieve("a", Password).unwrap(), "now");
    }

    /// What waits to be sent to an account the dataset deleted is given up once the join stands,
    /// with the name the account had. Where it is taken back, it waits on.
    #[test]
    fn what_waits_is_given_up_with_a_join_that_stands() {
        for stands in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let db = DbHandle::open(dir.path().join("aperio.sqlite")).unwrap();
            let shared = db.shared();
            shared
                .lock()
                .unwrap()
                .execute_batch(
                    "INSERT INTO accounts (id, adapter_kind, display_name, created_at, updated_at)
                     VALUES ('work', 'x', 'Work', '', '');
                     INSERT INTO write_operations
                         (id, account_id, kind, state, list_id, item_id, title, version, base_json,
                          fields_json, queued, created_at_ms, changed_at_ms)
                     VALUES ('op', 'work', 'task.edit', 'waiting', 'l', 'i', 'T', 1, '{}', '[]',
                             1, 1, 1);",
                )
                .unwrap();
            let local = Arc::new(LocalAdapter::new(db.shared()));
            let store = DesktopSyncStore::new(db.shared(), local);
            let waits = || -> (String, Option<String>) {
                let conn = shared.lock().unwrap();
                let sql = "SELECT state, account_name FROM write_operations";
                let row = conn.query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?)));
                row.unwrap()
            };
            let before = waits();

            keep(&shared).unwrap();
            store.delete_account("work").unwrap();
            assert_eq!(waits(), before);
            let secrets = FakeSecrets::default();
            if !stands {
                put_back(&shared, &secrets).unwrap();
            }
            let_go(&shared, &secrets).unwrap();
            match stands {
                true => assert_eq!(waits(), ("given_up".into(), Some("Work".into()))),
                false => assert_eq!(waits(), before),
            }
        }
    }

    /// What is put back at the start has the schema of the version that kept it, and the
    /// migrations go over it like over the rest. What that version did not know stays out of it.
    #[test]
    fn what_was_there_comes_back_before_the_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aperio.sqlite");
        let db = DbHandle::open(&path).unwrap();
        let local = LocalAdapter::new(db.shared());
        local.create_color_label("Own", "#112233").unwrap();
        let run = |sql: &str| db.shared().lock().unwrap().execute_batch(sql).unwrap();
        // An older version, and a migration that would stop what goes before it.
        run("ALTER TABLE sync_row_clock DROP COLUMN fields;
             ALTER TABLE tasks DROP COLUMN moved_from;
             ALTER TABLE sync_conflicts DROP COLUMN remote_moved;
             DROP TABLE heeded_requests;
             PRAGMA user_version = 75;");
        keep(&db.shared()).unwrap();
        run("DROP TABLE before_join_day_markers;
             DROP TABLE day_markers;
             DROP TABLE before_join_task_local_reminders;
             DROP TABLE task_local_reminders;
             UPDATE color_labels SET name = 'Foreign';
             CREATE TRIGGER too_late BEFORE DELETE ON color_labels
             WHEN EXISTS (SELECT 1 FROM pragma_table_info('tasks') WHERE name = 'moved_from')
             BEGIN SELECT RAISE(ABORT, 'too late'); END;");
        drop((local, db));

        let db = DbHandle::open(&path).unwrap();
        let labels = LocalAdapter::new(db.shared()).list_color_labels().unwrap();
        assert_eq!(labels[0].name, "Own");
        assert!(!is_on(&db.shared().lock().unwrap()).unwrap());
    }
}
