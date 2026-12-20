//! The account gate's entries (stage 1b-1b, `DESIGN-write-operations.md`
//! §9.4.5a): the wait a provider named, kept per account and scope in
//! `account_gates` (migration 0054). They stay on this device (never
//! synced), go with their account, and outlive a restart. The rules are the
//! core's ([`cal_core::account_gate`]); this reads the clock and keeps the
//! entries. A handle keeps nothing in memory, so every handle on one
//! database agrees.

use cal_core::account_gate::{self, Family, GateEntry, GateScope};
use rusqlite::{params, Connection, OptionalExtension};

use crate::db::{DbHandle, DbResult};

/// The account gate of every account on one database.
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
    /// wait. A wait over an hour is cut to one, and the log says so (G12).
    pub fn note(
        &self,
        account: &str,
        call: Option<Family>,
        err: &cal_core::Error,
    ) -> DbResult<Option<GateScope>> {
        self.note_at(account, call, err, now_ms())
    }

    /// [`Self::note`] at `now_ms`.
    pub fn note_at(
        &self,
        account: &str,
        call: Option<Family>,
        err: &cal_core::Error,
        now_ms: i64,
    ) -> DbResult<Option<GateScope>> {
        let Some(note) = account_gate::wait_of(err, call) else {
            return Ok(None);
        };
        if note.cut {
            tracing::info!(
                account,
                scope = note.scope.word(),
                "the provider named a wait over an hour; the account waits an hour"
            );
        }
        self.db.with_tx(|tx| {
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
        self.succeeded_at(account, call, started_ms, now_ms())
    }

    /// [`Self::succeeded`] at `now_ms`.
    pub fn succeeded_at(
        &self,
        account: &str,
        call: Option<Family>,
        started_ms: i64,
        now_ms: i64,
    ) -> DbResult<()> {
        let scopes = GateScope::lifted_by(call);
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
        self.db.with_tx(|tx| {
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

    /// Whether the gate holds a read of `family` at `account`: the scope and
    /// the entry that hold it longest, the whole account's or the family's;
    /// `None` where neither does.
    pub fn held(&self, account: &str, family: Family) -> DbResult<Option<(GateScope, GateEntry)>> {
        self.held_at(account, family, now_ms())
    }

    /// [`Self::held`] at `now_ms`. An entry that reads otherwise at `now_ms`
    /// (a clock set back) is written back as it reads, so its wait runs on
    /// from there.
    pub fn held_at(
        &self,
        account: &str,
        family: Family,
        now_ms: i64,
    ) -> DbResult<Option<(GateScope, GateEntry)>> {
        let scopes = GateScope::holding(family);
        let stored = self.db.with_read_conn(|c| {
            let mut stored = Vec::new();
            for scope in scopes {
                if let Some(kept) = entry(c, account, scope)? {
                    stored.push((scope, kept));
                }
            }
            Ok::<_, rusqlite::Error>(stored)
        })?;
        let mut read = Vec::with_capacity(stored.len());
        for (scope, kept) in stored {
            let now = kept.at(now_ms);
            if now != kept {
                self.db.with_conn(|c| {
                    // Only the entry this read saw: a note since stays.
                    c.execute(
                        "UPDATE account_gates SET not_before_ms = ?3, noted_at_ms = ?4
                         WHERE account_id = ?1 AND scope = ?2
                           AND not_before_ms = ?5 AND noted_at_ms = ?6",
                        params![
                            account,
                            scope.word(),
                            now.not_before_ms,
                            now.noted_at_ms,
                            kept.not_before_ms,
                            kept.noted_at_ms
                        ],
                    )
                })?;
            }
            read.push((scope, now));
        }
        Ok(account_gate::holding(read, now_ms))
    }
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
        "SELECT not_before_ms, noted_at_ms, detail FROM account_gates
         WHERE account_id = ?1 AND scope = ?2",
        params![account, scope.word()],
        |r| {
            let detail: Option<String> = r.get(2)?;
            Ok(GateEntry {
                not_before_ms: r.get(0)?,
                noted_at_ms: r.get(1)?,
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
        "INSERT INTO account_gates (account_id, scope, not_before_ms, noted_at_ms, detail)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(account_id, scope) DO UPDATE SET
           not_before_ms = excluded.not_before_ms,
           noted_at_ms = excluded.noted_at_ms,
           detail = excluded.detail",
        params![
            account,
            scope.word(),
            entry.not_before_ms,
            entry.noted_at_ms,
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

    fn gates() -> (DbHandle, AccountGates) {
        let db = DbHandle::open_in_memory().expect("db");
        with_account(&db, "acc");
        let gates = AccountGates::new(db.clone());
        (db, gates)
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
        let (_db, gates) = gates();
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
        let (db, gates) = gates();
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
        // The entry stays until a success lifts it.
        assert_eq!(rows(&db), vec![("acc".to_owned(), "account".to_owned())]);
    }

    #[test]
    fn an_error_without_a_wait_keeps_nothing() {
        let (db, gates) = gates();
        let unnamed = Error::provider_busy(BusyDetail::ServerBusy, BusyReach::Account);
        assert_eq!(
            gates.note_at("acc", None, &unnamed, NOW).expect("note"),
            None
        );
        assert!(rows(&db).is_empty());
    }

    #[test]
    fn a_success_lifts_its_family_and_the_account_but_no_other_family() {
        let (db, gates) = gates();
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
        let (db, gates) = gates();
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
        let (db, gates) = gates();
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
        // A success after the jump lifts it.
        gates
            .succeeded_at("acc", Some(Family::Calendars), back + MIN, back + 2 * MIN)
            .expect("lift");
        assert!(rows(&db).is_empty());
    }

    #[test]
    fn the_gates_go_with_their_account() {
        let (db, gates) = gates();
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
