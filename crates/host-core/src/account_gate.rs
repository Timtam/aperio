//! The account gate's entries (stage 1b-1b, `DESIGN-write-operations.md`
//! §9.4.5a): the wait a provider named, kept per account and scope in
//! `account_gates` (migration 0054). They stay on this device (never
//! synced), go with their account, and outlive a restart. The rules are the
//! core's ([`cal_core::account_gate`]); this reads the clock and keeps the
//! entries. A handle keeps no entry in memory, so every handle on one
//! database agrees; another process on the same file is waited for, not
//! overwritten (`BEGIN IMMEDIATE`). Within one process the notes and
//! successes of an account keep their order ([`GateOrder`]); a success does
//! not wait for another process's note.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use cal_core::account_gate::{self, Family, GateEntry, GateScope};
use rusqlite::{params, Connection, OptionalExtension};

use crate::account_traffic::AccountTraffic;
use crate::db::{DbHandle, DbResult};
use crate::operations::Waits;

/// The order of the gate's notes, successes and busy answers without a
/// wait on one database, per account ([`DbHandle`] keeps one for all its
/// clones). A note takes its account's turn from reading the clock until it
/// is stored, a success from looking for an entry until it lifted it, and a
/// busy answer without a wait from reading the clock until it dropped the
/// entries that passed ([`AccountGates::unnamed`]): an account's notes are
/// stored in the order of their times, and neither a success nor such an
/// answer misses a note whose time came before its call started. Accounts
/// never wait for each other; a success or an answer of an account waits
/// only while another of the same account holds the turn.
#[derive(Default)]
pub struct GateOrder {
    turns: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl GateOrder {
    fn turn(&self, account: &str) -> Arc<Mutex<()>> {
        let mut turns = self.turns.lock().unwrap_or_else(|e| e.into_inner());
        turns.entry(account.to_owned()).or_default().clone()
    }
}

/// The account gate of every account on one database. Every handle on the
/// same [`DbHandle`] shares its order ([`GateOrder`]).
#[derive(Clone)]
pub struct AccountGates {
    db: DbHandle,
}

impl AccountGates {
    pub fn new(db: DbHandle) -> Self {
        Self { db }
    }

    /// Keep the wait `err` names for a call of the family `call` (`None`
    /// for a meeting provider's) at `account`, as far as its answer reaches
    /// (G7). Returns the scope it holds now; `None` where the error names no
    /// wait. One longer than Aperio keeps is cut, and the log says so (G12, E5).
    /// An account removed meanwhile is an error of the database: its
    /// entries went with it.
    pub fn note(
        &self,
        account: &str,
        call: Option<Family>,
        err: &cal_core::Error,
    ) -> DbResult<Option<GateScope>> {
        self.note_when(account, call, err, now_ms)
    }

    /// [`Self::note`] at `now_ms`, for tests: the clock is the gate's own.
    #[cfg(test)]
    pub(crate) fn note_at(
        &self,
        account: &str,
        call: Option<Family>,
        err: &cal_core::Error,
        now_ms: i64,
    ) -> DbResult<Option<GateScope>> {
        self.note_when(account, call, err, || now_ms)
    }

    fn note_when(
        &self,
        account: &str,
        call: Option<Family>,
        err: &cal_core::Error,
        clock: impl FnOnce() -> i64,
    ) -> DbResult<Option<GateScope>> {
        let Some(note) = account_gate::wait_of(err, call) else {
            return Ok(None);
        };
        if note.cut {
            tracing::info!(
                account,
                scope = note.scope.word(),
                seconds = note.wait.as_secs(),
                "the provider named a longer wait than Aperio keeps; the account waits this long"
            );
        }
        let turn = self.db.gate_order().turn(account);
        let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
        let now_ms = clock();
        self.db.with_immediate_tx(|tx| {
            let kept = entry(tx, account, note.scope)?;
            let noted = GateEntry::noted(kept, &note, now_ms);
            write(tx, account, note.scope, &noted)?;
            Ok(())
        })?;
        Ok(Some(note.scope))
    }

    /// A call of the family `call` that started at `started_ms` succeeded at
    /// the provider: it lifts its family's wait and the whole account's
    /// (G3), each where it started no earlier than the wait was named;
    /// another family's wait stays (G7). Only a call that reached the
    /// provider may say so.
    pub fn succeeded(&self, account: &str, call: Option<Family>, started_ms: i64) -> DbResult<()> {
        self.succeeded_when(account, call, started_ms, now_ms)
    }

    /// [`Self::succeeded`] at `now_ms`, for tests.
    #[cfg(test)]
    pub(crate) fn succeeded_at(
        &self,
        account: &str,
        call: Option<Family>,
        started_ms: i64,
        now_ms: i64,
    ) -> DbResult<()> {
        self.succeeded_when(account, call, started_ms, || now_ms)
    }

    fn succeeded_when(
        &self,
        account: &str,
        call: Option<Family>,
        started_ms: i64,
        clock: impl FnOnce() -> i64,
    ) -> DbResult<()> {
        let scopes = GateScope::lifted_by(call);
        // A note of the account still being stored is waited for.
        let turn = self.db.gate_order().turn(account);
        let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
        let now_ms = clock();
        // Nearly every call meets no gate: look on a reader first, and take
        // the writer only for an entry there is.
        let any = self.db.with_read_conn(|c| {
            scopes.iter().try_fold(false, |any, scope| {
                Ok::<_, rusqlite::Error>(any || entry(c, account, *scope)?.is_some())
            })
        })?;
        if !any {
            return Ok(());
        }
        self.db.with_immediate_tx(|tx| {
            for scope in scopes {
                if let Some(kept) = entry(tx, account, scope)? {
                    if kept.lifted_by(started_ms, now_ms) {
                        tx.execute(
                            "DELETE FROM account_gates WHERE account_id = ?1 AND scope = ?2",
                            params![account, scope.word()],
                        )?;
                    }
                }
            }
            Ok(())
        })
    }

    /// A call for the tasks or the contacts of `account` that started at
    /// `started_ms` succeeded: the changes that wait for a connection or a
    /// sign-in need not stand back any longer.
    pub(crate) fn reached(&self, account: &str, started_ms: i64) -> DbResult<()> {
        crate::operations::reached(&self.db, account, started_ms)
    }

    /// The items `T` of `list` were read by such a call ([`Self::reached`]).
    pub(crate) fn list_was_read<T: Waits>(
        &self,
        account: &str,
        list: &str,
        started_ms: i64,
    ) -> DbResult<()> {
        crate::operations::list_was_read::<T>(&self.db, account, list, started_ms)
    }

    /// Whether the gate holds a read of `family` at `account`: the scope and
    /// the entry that hold it longest, the whole account's or the family's;
    /// `None` where neither does. A read never waits for the database's
    /// writer, so a caller may ask inside a transaction of its own. An entry
    /// that reads otherwise now (passed, or a clock set back) is written
    /// back as it reads, so its wait runs on from there, where the writer is
    /// free at once; else a later read stores it, and until then a wait
    /// taken up again after a clock set back runs from each read anew. A
    /// write-back that fails is logged, and the answer stands.
    pub fn held(&self, account: &str, family: Family) -> DbResult<Option<(GateScope, GateEntry)>> {
        self.held_when(account, &GateScope::holding(family), now_ms)
    }

    /// [`Self::held`] at `now_ms`, for tests.
    #[cfg(test)]
    pub(crate) fn held_at(
        &self,
        account: &str,
        family: Family,
        now_ms: i64,
    ) -> DbResult<Option<(GateScope, GateEntry)>> {
        self.held_when(account, &GateScope::holding(family), || now_ms)
    }

    /// [`Self::held`] for a call of the family `call`; one of no family, a
    /// meeting provider's, is held by a wait of the whole account.
    pub(crate) fn held_call(
        &self,
        account: &str,
        call: Option<Family>,
    ) -> DbResult<Option<(GateScope, GateEntry)>> {
        match call {
            Some(family) => self.held(account, family),
            None => self.held_when(account, &[GateScope::Account], now_ms),
        }
    }

    /// The turns and the lane of `account` ([`crate::account_traffic`]).
    pub(crate) fn traffic(&self, account: &str) -> Arc<AccountTraffic> {
        self.db.traffic(account)
    }

    /// The clock is read after the entries: a note stored while they were
    /// read never looks newer than it.
    fn held_when(
        &self,
        account: &str,
        scopes: &[GateScope],
        clock: impl FnOnce() -> i64,
    ) -> DbResult<Option<(GateScope, GateEntry)>> {
        let stored = self.db.with_read_conn(|c| {
            let mut stored = Vec::new();
            for &scope in scopes {
                if let Some(kept) = entry(c, account, scope)? {
                    stored.push((scope, kept));
                }
            }
            Ok::<_, rusqlite::Error>(stored)
        })?;
        let now_ms = clock();
        let mut read = Vec::with_capacity(stored.len());
        for (scope, kept) in stored {
            let now = kept.at(now_ms);
            if now != kept {
                match self
                    .db
                    .try_with_conn(|c| write_back(c, account, scope, &kept, &now))
                {
                    Some(Ok(_)) => {}
                    Some(Err(err)) => tracing::warn!(
                        account,
                        scope = scope.word(),
                        error = %err,
                        "the account gate could not store how a wait reads now; the next read tries again"
                    ),
                    None => tracing::debug!(
                        account,
                        scope = scope.word(),
                        "the database's writer is busy; the next read stores how the wait reads now"
                    ),
                }
            }
            read.push((scope, now));
        }
        Ok(account_gate::holding(read, now_ms))
    }

    /// Whether a wait the provider named speaks for the reads of `family`
    /// at `account`: an entry of the family's or of the whole account's is
    /// kept, holding or passed. While one is, the gate decides when the
    /// reads ask again, not decision 271's busy pause (stage 1b-1b-4): a
    /// success lifts it, and a busy answer that names no wait drops it once
    /// it has passed ([`Self::unnamed`]). Reads only.
    pub fn names_wait(&self, account: &str, family: Family) -> DbResult<bool> {
        let named = self.db.with_read_conn(|c| {
            GateScope::holding(family)
                .into_iter()
                .try_fold(false, |named, scope| {
                    Ok::<_, rusqlite::Error>(named || entry(c, account, scope)?.is_some())
                })
        })?;
        Ok(named)
    }

    /// A busy answer `err` that names no wait, to a call of the family
    /// `call` (`None` for a meeting provider's): an entry of the scopes it
    /// reaches whose wait has passed is dropped, so decision 271's busy
    /// pause governs the reads again; one still holding stays
    /// ([`account_gate::unnamed_busy`]). Any other error leaves the gate as
    /// it is. Takes the database's writer only for such an entry, after a
    /// note of the account being stored, as a success does.
    pub fn unnamed(
        &self,
        account: &str,
        call: Option<Family>,
        err: &cal_core::Error,
    ) -> DbResult<()> {
        self.unnamed_when(account, call, err, now_ms)
    }

    /// [`Self::unnamed`] at `now_ms`, for tests.
    #[cfg(test)]
    pub(crate) fn unnamed_at(
        &self,
        account: &str,
        call: Option<Family>,
        err: &cal_core::Error,
        now_ms: i64,
    ) -> DbResult<()> {
        self.unnamed_when(account, call, err, || now_ms)
    }

    fn unnamed_when(
        &self,
        account: &str,
        call: Option<Family>,
        err: &cal_core::Error,
        clock: impl FnOnce() -> i64,
    ) -> DbResult<()> {
        let Some(reach) = account_gate::unnamed_busy(err, call) else {
            return Ok(());
        };
        let scopes = reach.reached();
        let turn = self.db.gate_order().turn(account);
        let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
        let now_ms = clock();
        let any = self.db.with_read_conn(|c| {
            scopes.iter().try_fold(false, |any, scope| {
                let passed = entry(c, account, *scope)?.is_some_and(|kept| kept.passed(now_ms));
                Ok::<_, rusqlite::Error>(any || passed)
            })
        })?;
        if !any {
            return Ok(());
        }
        self.db.with_immediate_tx(|tx| {
            for scope in scopes {
                if entry(tx, account, scope)?.is_some_and(|kept| kept.passed(now_ms)) {
                    tx.execute(
                        "DELETE FROM account_gates WHERE account_id = ?1 AND scope = ?2",
                        params![account, scope.word()],
                    )?;
                }
            }
            Ok(())
        })
    }
}

/// Store `now` for `scope` at `account` in place of `kept`, the entry a
/// read saw: only that entry, so a note stored since stays.
fn write_back(
    c: &Connection,
    account: &str,
    scope: GateScope,
    kept: &GateEntry,
    now: &GateEntry,
) -> rusqlite::Result<usize> {
    c.execute(
        "UPDATE account_gates SET not_before_ms = ?3, noted_at_ms = ?4, anchored_at_ms = ?5
         WHERE account_id = ?1 AND scope = ?2
           AND not_before_ms = ?6 AND noted_at_ms IS ?7 AND anchored_at_ms = ?8",
        params![
            account,
            scope.word(),
            now.not_before_ms,
            now.noted_at_ms,
            now.anchored_at_ms,
            kept.not_before_ms,
            kept.noted_at_ms,
            kept.anchored_at_ms
        ],
    )
}

/// Forget the waits kept for `account`: another server named them.
pub(crate) fn forget_gates(c: &Connection, account: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM account_gates WHERE account_id = ?1", [account])?;
    Ok(())
}

/// The wall clock, in milliseconds since the Unix epoch: the only place the
/// gate reads it.
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The entry kept for `scope` at `account`. A detail this build does not
/// know reads as none.
fn entry(c: &Connection, account: &str, scope: GateScope) -> rusqlite::Result<Option<GateEntry>> {
    c.query_row(
        "SELECT not_before_ms, noted_at_ms, anchored_at_ms, detail FROM account_gates
         WHERE account_id = ?1 AND scope = ?2",
        params![account, scope.word()],
        |r| {
            let detail: Option<String> = r.get(3)?;
            Ok(GateEntry {
                not_before_ms: r.get(0)?,
                noted_at_ms: r.get(1)?,
                anchored_at_ms: r.get(2)?,
                detail: detail.as_deref().and_then(detail_of),
            })
        },
    )
    .optional()
}

fn write(
    c: &Connection,
    account: &str,
    scope: GateScope,
    entry: &GateEntry,
) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO account_gates
           (account_id, scope, not_before_ms, noted_at_ms, anchored_at_ms, detail)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(account_id, scope) DO UPDATE SET
           not_before_ms = excluded.not_before_ms,
           noted_at_ms = excluded.noted_at_ms,
           anchored_at_ms = excluded.anchored_at_ms,
           detail = excluded.detail",
        params![
            account,
            scope.word(),
            entry.not_before_ms,
            entry.noted_at_ms,
            entry.anchored_at_ms,
            entry.detail.map(cal_core::BusyDetail::word)
        ],
    )?;
    Ok(())
}

fn detail_of(word: &str) -> Option<cal_core::BusyDetail> {
    cal_core::BusyDetail::ALL
        .into_iter()
        .find(|detail| detail.word() == word)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use cal_core::{BusyDetail, BusyReach, Error};

    use super::*;

    const MIN: i64 = 60_000;
    const NOW: i64 = 1_766_000_000_000;

    fn busy(reach: BusyReach, mins: u64) -> Error {
        Error::provider_busy_waiting(
            BusyDetail::RateLimit,
            reach,
            Some(Duration::from_secs(mins * 60)),
        )
    }

    fn with_account(db: &DbHandle, id: &str) {
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json,
                                       created_at, updated_at)
                 VALUES (?1, 'google', 'Work', '{}', '2026-12-20', '2026-12-20')",
                params![id],
            )
        })
        .expect("account");
    }

    /// A gate on a file, so reads go through the read pool, as on a device.
    fn gates() -> (tempfile::TempDir, DbHandle, AccountGates) {
        let dir = tempfile::tempdir().expect("dir");
        let db = DbHandle::open(dir.path().join("aperio.sqlite")).expect("db");
        with_account(&db, "acc");
        let gates = AccountGates::new(db.clone());
        (dir, db, gates)
    }

    fn stored(db: &DbHandle, scope: GateScope) -> Option<GateEntry> {
        db.with_conn(|c| entry(c, "acc", scope)).expect("entry")
    }

    fn rows(db: &DbHandle) -> Vec<(String, String)> {
        db.with_conn(|c| {
            let mut stmt = c
                .prepare("SELECT account_id, scope FROM account_gates ORDER BY account_id, scope")
                .expect("prepare");
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .expect("query")
                .collect::<rusqlite::Result<Vec<_>>>()
                .expect("rows")
        })
    }

    fn unnamed(reach: BusyReach) -> Error {
        Error::provider_busy(BusyDetail::ServerBusy, reach)
    }

    /// A busy answer without a wait drops a passed wait where it reaches,
    /// never a running one, and nothing elsewhere.
    #[test]
    fn a_busy_answer_without_a_wait_drops_only_a_passed_wait() {
        let (_dir, db, gates) = gates();
        let calendars = Some(Family::Calendars);
        gates
            .note_at("acc", calendars, &busy(BusyReach::Account, 10), NOW)
            .expect("note");
        gates
            .note_at("acc", Some(Family::Tasks), &busy(BusyReach::Family, 5), NOW)
            .expect("note");
        // Still running: it stays.
        gates
            .unnamed_at("acc", calendars, &unnamed(BusyReach::Family), NOW + 5 * MIN)
            .expect("unnamed");
        assert_eq!(rows(&db).len(), 2);
        assert!(gates.names_wait("acc", Family::Calendars).expect("named"));
        // Passed: the calendars' answer drops the whole account's entry, not
        // the tasks' (passed too, but out of its reach).
        gates
            .unnamed_at(
                "acc",
                calendars,
                &unnamed(BusyReach::Family),
                NOW + 10 * MIN,
            )
            .expect("unnamed");
        assert_eq!(rows(&db), vec![("acc".to_owned(), "tasks".to_owned())]);
        assert!(!gates.names_wait("acc", Family::Calendars).expect("named"));
        assert!(gates.names_wait("acc", Family::Tasks).expect("named"));
        // A named wait is noted, not taken for one without.
        gates
            .unnamed_at(
                "acc",
                calendars,
                &busy(BusyReach::Account, 1),
                NOW + 10 * MIN,
            )
            .expect("unnamed");
        assert_eq!(rows(&db), vec![("acc".to_owned(), "tasks".to_owned())]);
        // The whole account's answer reaches every family.
        gates
            .unnamed_at(
                "acc",
                calendars,
                &unnamed(BusyReach::Account),
                NOW + 10 * MIN,
            )
            .expect("unnamed");
        assert_eq!(rows(&db), Vec::<(String, String)>::new());
        // A passed wait beside a running one, both in its reach: only the
        // passed one goes.
        gates
            .note_at("acc", calendars, &busy(BusyReach::Account, 10), NOW)
            .expect("note");
        gates
            .note_at("acc", calendars, &busy(BusyReach::Family, 20), NOW)
            .expect("note");
        gates
            .unnamed_at(
                "acc",
                calendars,
                &unnamed(BusyReach::Family),
                NOW + 10 * MIN,
            )
            .expect("unnamed");
        assert_eq!(rows(&db), vec![("acc".to_owned(), "calendars".to_owned())]);
        assert!(gates.names_wait("acc", Family::Calendars).expect("named"));
    }

    /// A kept entry names a wait, holding or passed, until a success lifts
    /// it.
    #[test]
    fn a_kept_wait_speaks_for_its_family_until_lifted() {
        let (_dir, _db, gates) = gates();
        let tasks = Some(Family::Tasks);
        gates
            .note_at("acc", tasks, &busy(BusyReach::Family, 10), NOW)
            .expect("note");
        assert!(gates.names_wait("acc", Family::Tasks).expect("named"));
        assert!(!gates.names_wait("acc", Family::Calendars).expect("named"));
        assert!(gates
            .held_at("acc", Family::Tasks, NOW + 10 * MIN)
            .expect("held")
            .is_none());
        assert!(gates.names_wait("acc", Family::Tasks).expect("named"));
        gates
            .succeeded_at("acc", tasks, NOW + 10 * MIN, NOW + 10 * MIN)
            .expect("lift");
        assert!(!gates.names_wait("acc", Family::Tasks).expect("named"));
    }

    #[test]
    fn a_wait_survives_a_restart() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("aperio.sqlite");
        {
            let db = DbHandle::open(&path).expect("db");
            with_account(&db, "acc");
            let gates = AccountGates::new(db);
            let scope = gates
                .note_at(
                    "acc",
                    Some(Family::Tasks),
                    &busy(BusyReach::Account, 10),
                    NOW,
                )
                .expect("note");
            assert_eq!(scope, Some(GateScope::Account));
        }
        let gates = AccountGates::new(DbHandle::open(&path).expect("reopen"));
        let (scope, entry) = gates
            .held_at("acc", Family::Calendars, NOW + MIN)
            .expect("held")
            .expect("still held");
        assert_eq!(scope, GateScope::Account);
        assert_eq!(entry.not_before_ms, NOW + 10 * MIN);
        assert_eq!(entry.detail, Some(BusyDetail::RateLimit));
        assert_eq!(entry.left(NOW + MIN), Some(Duration::from_secs(9 * 60)));
    }

    #[test]
    fn a_family_wait_holds_only_its_family() {
        let (_dir, _db, gates) = gates();
        gates
            .note_at(
                "acc",
                Some(Family::Tasks),
                &busy(BusyReach::Family, 10),
                NOW,
            )
            .expect("note");
        let held = gates.held_at("acc", Family::Tasks, NOW).expect("held");
        assert_eq!(
            held.map(|(scope, _)| scope),
            Some(GateScope::Family(Family::Tasks))
        );
        assert_eq!(
            gates.held_at("acc", Family::Calendars, NOW).expect("held"),
            None
        );
        assert_eq!(
            gates.held_at("acc", Family::Contacts, NOW).expect("held"),
            None
        );
        // Another account waits for nothing.
        assert_eq!(
            gates.held_at("other", Family::Tasks, NOW).expect("held"),
            None
        );
    }

    #[test]
    fn once_the_time_has_passed_nothing_holds() {
        let (_dir, db, gates) = gates();
        gates
            .note_at(
                "acc",
                Some(Family::Calendars),
                &busy(BusyReach::Account, 10),
                NOW,
            )
            .expect("note");
        assert_eq!(
            gates
                .held_at("acc", Family::Calendars, NOW + 10 * MIN)
                .expect("held"),
            None
        );
        // The entry stays until a success lifts it, its end moved back
        // before any clock: a clock set back behind the note holds nothing
        // again, however often it goes back.
        assert_eq!(rows(&db), vec![("acc".to_owned(), "account".to_owned())]);
        let passed = stored(&db, GateScope::Account).expect("kept");
        assert_eq!(passed.not_before_ms, i64::MIN);
        for back in [NOW - 60 * MIN, NOW - 90 * MIN] {
            assert_eq!(
                gates.held_at("acc", Family::Calendars, back).expect("held"),
                None
            );
            assert_eq!(
                stored(&db, GateScope::Account).map(|e| e.not_before_ms),
                Some(i64::MIN)
            );
        }
    }

    #[test]
    fn a_read_whose_write_back_fails_still_answers() {
        let (_dir, db, gates) = gates();
        gates
            .note_at(
                "acc",
                Some(Family::Calendars),
                &busy(BusyReach::Account, 10),
                NOW,
            )
            .expect("note");
        let noted = stored(&db, GateScope::Account).expect("kept");
        db.with_conn(|c| {
            c.execute_batch(
                "CREATE TEMP TRIGGER refuse BEFORE UPDATE ON account_gates
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
        })
        .expect("trigger");
        // Passed: the read says so, and the row stays as it was.
        assert_eq!(
            gates
                .held_at("acc", Family::Calendars, NOW + 11 * MIN)
                .expect("held"),
            None
        );
        assert_eq!(stored(&db, GateScope::Account), Some(noted));
        // A clock set back: the wait holds again from there, unstored.
        let back = NOW - 60 * MIN;
        let (_, entry) = gates
            .held_at("acc", Family::Calendars, back)
            .expect("held")
            .expect("holds");
        assert_eq!(entry.left(back), Some(Duration::from_secs(10 * 60)));
        assert_eq!(stored(&db, GateScope::Account), Some(noted));
    }

    #[test]
    fn a_read_never_waits_for_the_writer() {
        let (_dir, db, gates) = gates();
        gates
            .note_at(
                "acc",
                Some(Family::Calendars),
                &busy(BusyReach::Account, 10),
                NOW,
            )
            .expect("note");
        let noted = stored(&db, GateScope::Account).expect("kept");
        // Another thread holds the writer while the wait passes.
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let writer = {
            let db = db.clone();
            std::thread::spawn(move || {
                db.with_conn(|_| {
                    held_tx.send(()).expect("held");
                    release_rx.recv().expect("release");
                })
            })
        };
        held_rx.recv().expect("writer held");
        let (answer_tx, answer_rx) = std::sync::mpsc::channel();
        let reader = {
            let gates = gates.clone();
            std::thread::spawn(move || {
                let answer = gates.held_at("acc", Family::Calendars, NOW + 11 * MIN);
                answer_tx.send(answer).ok();
            })
        };
        let answer = answer_rx.recv_timeout(Duration::from_secs(2));
        release_tx.send(()).expect("release");
        writer.join().expect("writer");
        reader.join().expect("reader");
        let answer = answer.expect("the read answered without the writer");
        assert_eq!(answer.expect("held"), None);
        // The row waits for a read with the writer free.
        assert_eq!(stored(&db, GateScope::Account), Some(noted));
        // This thread holding the writer itself, the read answers as well.
        let inside = db.with_conn(|_| gates.held_at("acc", Family::Calendars, NOW + 11 * MIN));
        assert_eq!(inside.expect("held"), None);
        gates
            .held_at("acc", Family::Calendars, NOW + 11 * MIN)
            .expect("held");
        assert_eq!(
            stored(&db, GateScope::Account).map(|e| e.not_before_ms),
            Some(i64::MIN)
        );
    }

    #[test]
    fn another_process_is_waited_for_not_overwritten() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("aperio.sqlite");
        let db = DbHandle::open(&path).expect("db");
        with_account(&db, "acc");
        let gates = AccountGates::new(db.clone());
        // Another process holds the writer, noting a longer wait a moment
        // after this one's clock.
        let other = Connection::open(&path).expect("other");
        other.busy_timeout(Duration::from_secs(5)).expect("timeout");
        other
            .execute_batch(&format!(
                "BEGIN IMMEDIATE;
                 INSERT INTO account_gates
                   (account_id, scope, not_before_ms, noted_at_ms, anchored_at_ms, detail)
                 VALUES ('acc', 'account', {ends}, {at}, {at}, 'server-busy');",
                ends = NOW + 30 * MIN,
                at = NOW + 1_000,
            ))
            .expect("other's note");
        let noting = std::thread::spawn(move || {
            gates.note_at(
                "acc",
                Some(Family::Tasks),
                &busy(BusyReach::Account, 10),
                NOW,
            )
        });
        std::thread::sleep(Duration::from_millis(200));
        other.execute_batch("COMMIT").expect("commit");
        let scope = noting.join().expect("thread").expect("note");
        assert_eq!(scope, Some(GateScope::Account));
        // The two notes are joined: the later end, the newest note's time,
        // and this note's answer.
        assert_eq!(
            stored(&db, GateScope::Account),
            Some(GateEntry {
                not_before_ms: NOW + 30 * MIN,
                noted_at_ms: Some(NOW + 1_000),
                anchored_at_ms: NOW + 1_000,
                detail: Some(BusyDetail::RateLimit),
            })
        );
    }

    #[test]
    fn a_write_back_leaves_a_note_stored_since_alone() {
        let (_dir, db, gates) = gates();
        let tasks = busy(BusyReach::Account, 10);
        gates
            .note_at("acc", Some(Family::Tasks), &tasks, NOW)
            .expect("note");
        let seen = stored(&db, GateScope::Account).expect("kept");
        // A longer wait is noted after a read saw the first one.
        gates
            .note_at(
                "acc",
                Some(Family::Tasks),
                &busy(BusyReach::Account, 30),
                NOW + MIN,
            )
            .expect("note");
        let noted = stored(&db, GateScope::Account).expect("kept");
        let anchored = seen.at(NOW - 60 * MIN);
        let written = db
            .with_conn(|c| write_back(c, "acc", GateScope::Account, &seen, &anchored))
            .expect("write back");
        assert_eq!(written, 0);
        assert_eq!(stored(&db, GateScope::Account), Some(noted));
    }

    #[test]
    fn a_word_this_build_does_not_know_reads_as_none() {
        let (_dir, db, gates) = gates();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO account_gates
                   (account_id, scope, not_before_ms, noted_at_ms, anchored_at_ms, detail)
                 VALUES ('acc', 'account', ?1, ?2, ?2, 'http-418')",
                params![NOW + 10 * MIN, NOW],
            )
        })
        .expect("insert");
        let (_, entry) = gates
            .held_at("acc", Family::Tasks, NOW)
            .expect("held")
            .expect("holds");
        assert_eq!(entry.detail, None);
    }

    #[test]
    fn a_success_waits_for_a_note_being_stored() {
        // A note waits for the writer, which a long transaction holds; a
        // success of a call that started after the note's time comes in
        // meanwhile. It waits for the note and lifts it.
        let (_dir, db, gates) = gates();
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let writer = {
            let db = db.clone();
            std::thread::spawn(move || {
                db.with_tx(|_| {
                    held_tx.send(()).expect("held");
                    release_rx.recv().expect("release");
                    Ok(())
                })
                .expect("tx");
            })
        };
        held_rx.recv().expect("writer held");
        let noting = {
            let gates = gates.clone();
            std::thread::spawn(move || {
                gates
                    .note_at(
                        "acc",
                        Some(Family::Tasks),
                        &busy(BusyReach::Account, 10),
                        NOW,
                    )
                    .expect("note");
            })
        };
        // The note has taken its turn and now waits for the writer.
        while db.gate_order().turn("acc").try_lock().is_ok() {
            std::thread::yield_now();
        }
        // Another handle on the same database keeps the same order.
        let other = AccountGates::new(db.clone());
        let lifting = {
            let gates = other;
            std::thread::spawn(move || {
                gates
                    .succeeded_at("acc", Some(Family::Tasks), NOW + 1, NOW + 2)
                    .expect("lift");
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(100));
        release_tx.send(()).expect("release");
        for thread in [writer, noting, lifting] {
            thread.join().expect("thread");
        }
        assert!(rows(&db).is_empty());
    }

    #[test]
    fn another_account_never_waits_for_a_note_being_stored() {
        let (_dir, db, gates) = gates();
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let writer = {
            let db = db.clone();
            std::thread::spawn(move || {
                db.with_tx(|_| {
                    held_tx.send(()).expect("held");
                    release_rx.recv().expect("release");
                    Ok(())
                })
                .expect("tx");
            })
        };
        held_rx.recv().expect("writer held");
        let noting = {
            let gates = gates.clone();
            std::thread::spawn(move || {
                gates
                    .note_at(
                        "acc",
                        Some(Family::Tasks),
                        &busy(BusyReach::Account, 10),
                        NOW,
                    )
                    .expect("note");
            })
        };
        while db.gate_order().turn("acc").try_lock().is_ok() {
            std::thread::yield_now();
        }
        // A success of another account, with no entry, answers while the
        // note still waits for the writer.
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let lifting = {
            let gates = gates.clone();
            std::thread::spawn(move || {
                gates
                    .succeeded_at("other", Some(Family::Tasks), NOW + 1, NOW + 2)
                    .expect("lift");
                done_tx.send(()).expect("done");
            })
        };
        let answered = done_rx.recv_timeout(std::time::Duration::from_secs(5));
        release_tx.send(()).expect("release");
        for thread in [writer, noting, lifting] {
            thread.join().expect("thread");
        }
        assert!(answered.is_ok(), "the other account waited for the note");
        assert_eq!(rows(&db).len(), 1);
    }

    #[test]
    fn a_read_whose_clock_came_before_a_note_changes_nothing() {
        // A clock a moment before the note (another process's note, stored
        // after this process read its clock) is no clock set back.
        let (_dir, db, gates) = gates();
        gates
            .note_at(
                "acc",
                Some(Family::Tasks),
                &busy(BusyReach::Account, 10),
                NOW,
            )
            .expect("note");
        let before = stored(&db, GateScope::Account).expect("kept");
        let (_, entry) = gates
            .held_at("acc", Family::Tasks, NOW - 3_000)
            .expect("held")
            .expect("holds");
        assert_eq!(entry, before);
        assert_eq!(stored(&db, GateScope::Account), Some(before));
        // A call that started before the note still lifts nothing.
        gates
            .succeeded_at("acc", Some(Family::Tasks), NOW - 2_000, NOW - 1_000)
            .expect("lift");
        assert_eq!(rows(&db).len(), 1);
    }

    #[test]
    fn after_a_clock_set_back_any_success_lifts() {
        let (_dir, db, gates) = gates();
        gates
            .note_at(
                "acc",
                Some(Family::Calendars),
                &busy(BusyReach::Account, 10),
                NOW,
            )
            .expect("note");
        // The clock goes back an hour. A call starts, a read re-anchors the
        // wait, and the call succeeds: it lifts, as the order of its start
        // and the note cannot be told.
        let back = NOW - 60 * MIN;
        assert!(gates
            .held_at("acc", Family::Calendars, back + 30_000)
            .expect("held")
            .is_some());
        assert_eq!(
            stored(&db, GateScope::Account).and_then(|e| e.noted_at_ms),
            None
        );
        gates
            .succeeded_at("acc", Some(Family::Calendars), back, back + MIN)
            .expect("lift");
        assert!(rows(&db).is_empty());
    }

    #[test]
    fn an_error_without_a_wait_keeps_nothing() {
        let (_dir, db, gates) = gates();
        let unnamed = Error::provider_busy(BusyDetail::ServerBusy, BusyReach::Account);
        assert_eq!(
            gates.note_at("acc", None, &unnamed, NOW).expect("note"),
            None
        );
        assert!(rows(&db).is_empty());
    }

    #[test]
    fn a_success_lifts_its_family_and_the_account_but_no_other_family() {
        let (_dir, db, gates) = gates();
        gates
            .note_at(
                "acc",
                Some(Family::Tasks),
                &busy(BusyReach::Family, 10),
                NOW,
            )
            .expect("note");
        gates
            .note_at(
                "acc",
                Some(Family::Contacts),
                &busy(BusyReach::Family, 10),
                NOW,
            )
            .expect("note");
        gates
            .note_at(
                "acc",
                Some(Family::Calendars),
                &busy(BusyReach::Account, 10),
                NOW,
            )
            .expect("note");
        gates
            .succeeded_at("acc", Some(Family::Tasks), NOW + MIN, NOW + 2 * MIN)
            .expect("lift");
        assert_eq!(rows(&db), vec![("acc".to_owned(), "contacts".to_owned())]);
        assert!(gates
            .held_at("acc", Family::Contacts, NOW + 2 * MIN)
            .expect("held")
            .is_some());
    }

    #[test]
    fn a_call_that_started_before_the_wait_lifts_nothing() {
        let (_dir, db, gates) = gates();
        gates
            .note_at(
                "acc",
                Some(Family::Calendars),
                &busy(BusyReach::Account, 10),
                NOW,
            )
            .expect("note");
        gates
            .succeeded_at("acc", Some(Family::Calendars), NOW - 1, NOW + MIN)
            .expect("lift");
        assert_eq!(rows(&db).len(), 1);
        // A meeting provider's call lifts the account's wait.
        gates
            .succeeded_at("acc", None, NOW, NOW + MIN)
            .expect("lift");
        assert!(rows(&db).is_empty());
    }

    #[test]
    fn a_clock_set_back_is_written_back_once() {
        let (_dir, db, gates) = gates();
        gates
            .note_at(
                "acc",
                Some(Family::Calendars),
                &busy(BusyReach::Account, 10),
                NOW,
            )
            .expect("note");
        let back = NOW - 60 * MIN;
        let (_, entry) = gates
            .held_at("acc", Family::Calendars, back)
            .expect("held")
            .expect("held after the clock went back");
        assert_eq!(entry.not_before_ms, back + 10 * MIN);
        // It runs on from where it was anchored, not from each read.
        let (_, later) = gates
            .held_at("acc", Family::Calendars, back + 5 * MIN)
            .expect("held")
            .expect("still held");
        assert_eq!(later.not_before_ms, back + 10 * MIN);
        assert_eq!(
            gates
                .held_at("acc", Family::Calendars, back + 10 * MIN)
                .expect("held"),
            None
        );
        // Read once it has passed, it is stored as passed, though its note
        // time is unknown since the clock went back.
        assert_eq!(
            stored(&db, GateScope::Account).map(|e| e.not_before_ms),
            Some(i64::MIN)
        );
        // A success after the jump lifts it.
        gates
            .succeeded_at("acc", Some(Family::Calendars), back + MIN, back + 2 * MIN)
            .expect("lift");
        assert!(rows(&db).is_empty());
    }

    #[test]
    fn the_gates_go_with_their_account() {
        let (_dir, db, gates) = gates();
        with_account(&db, "other");
        gates
            .note_at(
                "acc",
                Some(Family::Tasks),
                &busy(BusyReach::Account, 10),
                NOW,
            )
            .expect("note");
        gates
            .note_at(
                "other",
                Some(Family::Tasks),
                &busy(BusyReach::Family, 10),
                NOW,
            )
            .expect("note");
        db.with_conn(|c| c.execute("DELETE FROM accounts WHERE id = 'acc'", []))
            .expect("delete account");
        assert_eq!(rows(&db), vec![("other".to_owned(), "tasks".to_owned())]);
    }
}
