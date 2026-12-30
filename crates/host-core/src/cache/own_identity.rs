//! Who you are at each account, as it answered last (stage 1b-1b-5a, Toni
//! 2026-12-21): your own person in its task lists and your own address at
//! its calendars, kept on this device (`account_own_identity`, migration
//! 0055). While a wait the provider named holds the account, Aperio's own
//! reads answer from here instead of asking (G1), and a lookup that fails
//! (offline, a server error) answers from here too, so "assigned to me"
//! stays right after a restart or without a network.
//!
//! One rule for both devices: the desktop's and the phone's commands, and
//! the reminder scan (stage 1b-1b-5a-2), call [`own_person`] and
//! [`own_address`]. What is kept holds for the account row it was noted for
//! (`accounts.updated_at`): an account edited or renamed since reads as never
//! noted, and is asked again once the gate lets go.

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use cal_core::account_gate::held_answer;
use cal_core::{CalendarFeature, TaskUser, TasksFeature, WriteError};
use rusqlite::{params, OptionalExtension};
use tokio::sync::{Mutex, OwnedMutexGuard};

use super::{to_json, CacheStore, SyncScope};
use crate::account_traffic::for_something_waited_for;
use crate::db::{DbError, DbResult};

/// How a lookup treats an account the gate holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    /// Aperio's own read for something that is drawn again and again (the calendar
    /// views, the badge, the widgets, the day start): what was noted is good enough, and only an
    /// account that nothing was noted of is asked, unless it is held.
    OnlyUnknown,
    /// Aperio's own read (the task view, the reminder scan): a held
    /// account answers what was noted, and the wait where nothing was (G1).
    Waits,
    /// What the user opened or pressed that needs the value to offer or do
    /// something (the task editor, a status change while self-assign is on,
    /// the reply-address suggestions, Toni 2026-12-21,
    /// Q4): a held account answers what was noted, and is asked where
    /// nothing was (G14). The answer is noted, so a later wait answers it.
    WaitsUnlessUnknown,
    /// What the user opened asks for itself: asks, held or not (G14).
    Asks,
}

impl Lookup {
    /// The lookup of your own person for a task list: what the user
    /// `opened` or pressed (the task editor, a status change while self-assign
    /// is on)
    /// asks where nothing is noted, every other read waits (G1, G14; review
    /// rounds 1 and 2 of #347). One rule for both devices' commands.
    pub fn for_task_user(opened: bool) -> Self {
        if opened {
            Self::WaitsUnlessUnknown
        } else {
            Self::Waits
        }
    }
}

/// Aperio's own last lookup of your person at an account, locked while one is on
/// its way.
pub(super) type LastLookup = Arc<Mutex<Option<Answered>>>;

/// What an account answered to a lookup of your person.
pub(super) struct Answered {
    at: Instant,
    /// The account row it was asked for.
    row: Option<String>,
    answer: Result<Option<TaskUser>, WriteError>,
}

/// One column pair of `account_own_identity`.
#[derive(Clone, Copy)]
enum Kept {
    Person,
    Address,
}

impl Kept {
    fn columns(self) -> (&'static str, &'static str) {
        match self {
            Self::Person => ("person", "person_noted_at_ms"),
            Self::Address => ("address", "address_noted_at_ms"),
        }
    }
}

impl CacheStore {
    /// Your own person at `account` as noted last: `None` where it was
    /// never noted, or the account was edited since (another server or
    /// user); `Some(None)` where the account answered it has none.
    pub fn noted_person(&self, account: &str) -> DbResult<Option<Option<TaskUser>>> {
        Ok(match self.noted(account, Kept::Person)? {
            None => None,
            Some(None) => Some(None),
            // A row this build cannot read stands for nothing noted.
            Some(Some(json)) => serde_json::from_str::<TaskUser>(&json).ok().map(Some),
        })
    }

    /// Note your own person at `account` (`None`: it has none), for the
    /// account row as it is now.
    pub fn note_person(&self, account: &str, person: Option<&TaskUser>) -> DbResult<()> {
        self.note_person_for(account, None, person)
    }

    /// [`Self::note_person`] for the account row `noted_for` names (its
    /// `updated_at` when the lookup began; `None`: as it is now). Nothing is
    /// noted where the account was edited since: the answer may come from
    /// the adapter of before the edit.
    fn note_person_for(
        &self,
        account: &str,
        noted_for: Option<&str>,
        person: Option<&TaskUser>,
    ) -> DbResult<()> {
        let json = person
            .map(|person| to_json(person, "account_own_identity"))
            .transpose()?;
        self.note(account, Kept::Person, json.as_deref(), noted_for)
    }

    /// Your own address at `account` as noted last; read as
    /// [`Self::noted_person`].
    pub fn noted_address(&self, account: &str) -> DbResult<Option<Option<String>>> {
        self.noted(account, Kept::Address)
    }

    /// Note your own address at `account` (`None`: it has none), for the
    /// account row as it is now.
    pub fn note_address(&self, account: &str, address: Option<&str>) -> DbResult<()> {
        self.note(account, Kept::Address, address, None)
    }

    fn last_lookup(&self, account: &str) -> LastLookup {
        let mut lookups = self
            .person_lookups
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        lookups.entry(account.to_owned()).or_default().clone()
    }

    /// The turn of who asks `account` for your address without anybody waiting for it; `None`
    /// while another does.
    pub(crate) fn turn_to_ask_for_address(&self, account: &str) -> Option<OwnedMutexGuard<()>> {
        let mut turns = self.address_turns.lock().unwrap_or_else(|e| e.into_inner());
        let turn = Arc::clone(turns.entry(account.to_owned()).or_default());
        turn.try_lock_owned().ok()
    }

    /// The account row's `updated_at`, which what is noted holds for;
    /// `None` where the account is gone or cannot be read.
    fn account_row(&self, account: &str) -> Option<String> {
        self.db
            .with_read_conn(|c| {
                c.query_row(
                    "SELECT updated_at FROM accounts WHERE id = ?1",
                    params![account],
                    |row| row.get::<_, String>(0),
                )
                .optional()
            })
            .ok()
            .flatten()
    }

    fn noted(&self, account: &str, kept: Kept) -> DbResult<Option<Option<String>>> {
        let (value, noted_at) = kept.columns();
        let sql = format!(
            "SELECT i.{value} FROM account_own_identity i
               JOIN accounts a ON a.id = i.account_id
              WHERE i.account_id = ?1 AND i.noted_for = a.updated_at
                AND i.{noted_at} IS NOT NULL"
        );
        self.db.with_read_conn(|c| {
            Ok::<_, DbError>(
                c.query_row(&sql, params![account], |row| {
                    row.get::<_, Option<String>>(0)
                })
                .optional()?,
            )
        })
    }

    /// Note one half; the other half stays where the account is the one it
    /// was noted for, and is dropped where it was edited since. An account
    /// without a row notes nothing, nor one whose row is no longer
    /// `noted_for` (when given).
    fn note(
        &self,
        account: &str,
        kept: Kept,
        value: Option<&str>,
        noted_for: Option<&str>,
    ) -> DbResult<()> {
        let (column, noted_at) = kept.columns();
        let (other, other_noted_at) = match kept {
            Kept::Person => Kept::Address.columns(),
            Kept::Address => Kept::Person.columns(),
        };
        let sql = format!(
            "INSERT INTO account_own_identity (account_id, noted_for, {column}, {noted_at})
             SELECT id, updated_at, ?2, ?3 FROM accounts
              WHERE id = ?1 AND (?4 IS NULL OR updated_at = ?4)
             ON CONFLICT(account_id) DO UPDATE SET
                {column} = excluded.{column},
                {noted_at} = excluded.{noted_at},
                {other} = CASE WHEN noted_for = excluded.noted_for THEN {other} END,
                {other_noted_at} =
                    CASE WHEN noted_for = excluded.noted_for THEN {other_noted_at} END,
                noted_for = excluded.noted_for"
        );
        let now = crate::account_gate::now_ms();
        self.db.with_conn(|c| {
            c.execute(&sql, params![account, value, now, noted_for])?;
            Ok::<_, DbError>(())
        })
    }

    /// What was noted, logged and dropped where the table cannot be read.
    fn noted_or_log<T>(&self, account: &str, what: &str, read: DbResult<Option<T>>) -> Option<T> {
        read.unwrap_or_else(|err| {
            tracing::warn!(
                target: "aperio::cache",
                account,
                what,
                error = %err,
                "what the account answered last could not be read; it is asked",
            );
            None
        })
    }
}

/// Your own person at `account`'s task lists (`TasksFeature::current_user`).
/// A held account answers what was noted (see [`Lookup`]); a lookup that
/// fails answers what was noted, and its error where nothing was. What the
/// account answers is noted.
pub async fn own_person(
    cache: &CacheStore,
    ext: &dyn TasksFeature,
    account: &str,
    lookup: Lookup,
) -> cal_core::Result<Option<TaskUser>> {
    own_person_asked(cache, ext, account, lookup).await.0
}

/// [`own_person`], and whether the account was asked and failed: the reminder
/// scan then reads the rest of the account's tasks from the cache as after
/// any failed read (stage 1b-1b-5a-2, Q2).
///
/// Both apps ask for every list of the account, many at once. Whoever comes while
/// a lookup is on its way takes the answer to it, so the lists of one account cost
/// one call; an adapter that knows no users costs none (stage 4-4).
pub(crate) async fn own_person_asked(
    cache: &CacheStore,
    ext: &dyn TasksFeature,
    account: &str,
    lookup: Lookup,
) -> (cal_core::Result<Option<TaskUser>>, bool) {
    if !ext.offers_current_user() {
        return (Ok(None), false);
    }
    let noted = cache.noted_or_log(account, "person", cache.noted_person(account));
    if let (Lookup::OnlyUnknown, Some(person)) = (lookup, &noted) {
        return (Ok(person.clone()), false);
    }
    if let Some(answer) = while_held(cache, account, SyncScope::Tasks, lookup, &noted) {
        return (answer, false);
    }
    let came = Instant::now();
    let lookups = cache.last_lookup(account);
    let mut last = match lookup {
        Lookup::OnlyUnknown | Lookup::Waits => Some(lookups.lock().await),
        Lookup::WaitsUnlessUnknown | Lookup::Asks => None,
    };
    let row = cache.account_row(account);
    let answered = last.as_deref().and_then(Option::as_ref);
    let answer = match answered.filter(|answered| answered.at >= came && answered.row == row) {
        Some(answered) => answered.answer.clone(),
        None => {
            let answer = asked(lookup, &noted, ext.current_user()).await;
            if let Ok(person) = &answer {
                if noted.as_ref() != Some(person) {
                    let row = row.as_deref();
                    if let Err(err) = cache.note_person_for(account, row, person.as_ref()) {
                        note_failed(account, "person", &err);
                    }
                }
            }
            let answer = answer.map_err(|err| err.to_write_error());
            if let Some(last) = &mut last {
                **last = Some(Answered {
                    at: Instant::now(),
                    row,
                    answer: answer.clone(),
                });
            }
            answer
        }
    };
    match answer {
        Ok(person) => (Ok(person), false),
        Err(err) => (noted.ok_or_else(|| err.into()), true),
    }
}

/// Your own address at `account`'s calendars
/// (`CalendarFeature::current_user_email`), by the rule of [`own_person`].
pub async fn own_address(
    cache: &CacheStore,
    ext: &dyn CalendarFeature,
    account: &str,
    lookup: Lookup,
) -> cal_core::Result<Option<String>> {
    let noted = cache.noted_or_log(account, "address", cache.noted_address(account));
    if let (Lookup::OnlyUnknown, Some(address)) = (lookup, &noted) {
        return Ok(address.clone());
    }
    if let Some(answer) = while_held(cache, account, SyncScope::Events, lookup, &noted) {
        return answer;
    }
    let row = cache.account_row(account);
    match asked(lookup, &noted, ext.current_user_email()).await {
        Ok(address) => {
            if noted.as_ref() != Some(&address) {
                if let Err(err) =
                    cache.note(account, Kept::Address, address.as_deref(), row.as_deref())
                {
                    note_failed(account, "address", &err);
                }
            }
            Ok(address)
        }
        Err(err) => noted.ok_or(err),
    }
}

/// What the account answers to `call`. One that nobody pressed anything for heeds a
/// wait the provider names while it stands in line for its turn (stage 4-4): the
/// same ones [`while_held`] answers.
async fn asked<T, A>(
    lookup: Lookup,
    noted: &Option<T>,
    call: impl Future<Output = cal_core::Result<A>>,
) -> cal_core::Result<A> {
    let pressed = match lookup {
        Lookup::OnlyUnknown | Lookup::Waits => false,
        Lookup::WaitsUnlessUnknown => noted.is_none(),
        Lookup::Asks => true,
    };
    if pressed {
        return call.await;
    }
    for_something_waited_for(call).await
}

/// The answer while the gate holds `scope`'s family at `account`: what was
/// noted, or the wait where nothing was and the lookup waits. `None`: ask.
fn while_held<T: Clone>(
    cache: &CacheStore,
    account: &str,
    scope: SyncScope,
    lookup: Lookup,
    noted: &Option<T>,
) -> Option<cal_core::Result<T>> {
    if lookup == Lookup::Asks {
        return None;
    }
    let (gate, entry) = cache.held(account, scope)?;
    match (noted, lookup) {
        (Some(value), _) => Some(Ok(value.clone())),
        (None, Lookup::OnlyUnknown | Lookup::Waits) => Some(Err(held_answer(gate, &entry))),
        (None, _) => None,
    }
}

fn note_failed(account: &str, what: &str, err: &DbError) {
    tracing::warn!(
        target: "aperio::cache",
        account,
        what,
        error = %err,
        "what the account answered could not be kept",
    );
}
