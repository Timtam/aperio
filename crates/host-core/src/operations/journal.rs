//! The rows of the waiting changes (migrations 0056 to 0058). Every function works
//! on the connection it is given, so that reading a change, deciding and writing
//! it back stay one transaction of the caller's.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::Duration;

use cal_core::account_gate::GateEntry;
use cal_core::operation::{hold, Hold, OperationKind, OperationState, TaskChange};
use cal_core::task_diff::TaskField;
use cal_core::{Error, Task, WriteError};
use plugin_core::PluginManager;
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::account_setup::{declared_schema, settings_digest};
use crate::db::{DbError, DbResult};

/// The form of the three JSON columns this build writes, and the only one it
/// reads.
const VERSION: u32 = 1;

/// How many changes that arrived stay in the list.
pub(super) const ARRIVED_KEPT: i64 = 50;

/// A change that waits, is on its way, or is over and still in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Operation {
    pub id: String,
    pub account: String,
    pub list: String,
    /// The provider's own id of the task, which stays the same from one version
    /// to the next ([`crate::cache::native_id`]).
    pub item: String,
    pub kind: OperationKind,
    pub state: OperationState,
    /// The task's title, to name a change this build cannot read.
    pub title: String,
    /// What it changes; `None` for one another build wrote in a form this one
    /// does not know. It is never sent, and waits for your decision.
    pub change: Option<TaskChange>,
    /// Whether it was put aside. `false` while the save itself still waits for
    /// its first answer: nothing shows it then.
    pub queued: bool,
    /// A request went out whose answer never came, and nobody has looked since.
    pub unsure: bool,
    /// The provider said it has another version, and nobody has looked since.
    pub outdated: bool,
    /// You saved the task again after the request of this deletion went out: you
    /// keep the task. Or you discarded this check-off after its request went out.
    /// It is not sent once more, only looked for.
    pub taken_back: bool,
    /// Aperio made it by itself, and nothing you wanted is in it.
    pub by_itself: bool,
    /// The change of the same task that has to arrive first.
    pub after: Option<String>,
    /// Failures in a row that were this change's own.
    pub failures: u32,
    /// Aperio's own pause after the last of them.
    pub pause: Option<GateEntry>,
    /// The running Aperio whose request is on its way.
    pub sent_by: Option<String>,
    /// What the provider said last, as facts without its text.
    pub last_error: Option<WriteError>,
    /// What the account was when the change was made ([`account_state`]).
    pub made_for: Option<String>,
    /// You were told that it is over, or needs you.
    pub announced: bool,
    /// The account's name, once that is gone.
    pub account_name: Option<String>,
    pub created_at_ms: i64,
    pub changed_at_ms: i64,
}

impl Operation {
    /// A change of the task `item` that has not been sent.
    pub(super) fn new(account: &str, list: &str, item: &str, change: TaskChange, now: i64) -> Self {
        let mut op = Self {
            id: uuid::Uuid::new_v4().to_string(),
            account: account.to_owned(),
            list: list.to_owned(),
            item: item.to_owned(),
            kind: change.kind(),
            state: OperationState::Waiting,
            title: String::new(),
            change: None,
            queued: true,
            unsure: false,
            outdated: false,
            taken_back: false,
            by_itself: false,
            after: None,
            failures: 0,
            pause: None,
            sent_by: None,
            last_error: None,
            made_for: None,
            announced: false,
            account_name: None,
            created_at_ms: now,
            changed_at_ms: now,
        };
        op.set_change(change);
        op
    }

    /// Give it another change, from the start.
    pub(super) fn set_change(&mut self, change: TaskChange) {
        self.kind = change.kind();
        self.title = change.over(&change.base).title;
        self.change = Some(change);
    }

    /// What the last failure of its own would have it wait for.
    pub(super) fn hold(&self) -> Option<Hold> {
        hold(&Error::from(self.last_error.clone()?))
    }

    /// Whether its list wants a sign-in: it did the last time, and nothing got
    /// through since, which would have ended the pause ([`super::list_was_read`]).
    pub(super) fn wants_sign_in(&self) -> bool {
        self.hold() == Some(Hold::SignIn) && self.pause.is_some()
    }

    /// Whether the running Aperio `holder` waits for the answer to it.
    pub(super) fn is_sent_by(&self, holder: &str) -> bool {
        self.state == OperationState::Sending && self.sent_by.as_deref() == Some(holder)
    }
}

/// What holds all changes of an account.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lane {
    /// You stopped it.
    pub paused: bool,
    /// Failures in a row that would have met any change of the account.
    pub failures: u32,
    /// Aperio's own pause after the last of them. A wait the provider named is
    /// the account gate's.
    pub pause: Option<GateEntry>,
    pub last_error: Option<WriteError>,
}

impl Lane {
    /// Why the last failure met every change of the account.
    pub fn hold(&self) -> Option<Hold> {
        hold(&Error::from(self.last_error.clone()?))
    }

    /// Whether the account wants a sign-in, as [`Operation::wants_sign_in`]
    /// ([`super::reached`]).
    pub(super) fn wants_sign_in(&self) -> bool {
        self.hold() == Some(Hold::SignIn) && self.pause.is_some()
    }

    /// Whether a new save waits too instead of being tried: you stopped the
    /// account, or its provider said it is busy. Without a connection or a
    /// sign-in it is tried, as that may be over by now.
    pub(super) fn keeps_saves(&self, now: i64) -> bool {
        self.paused || (self.hold() == Some(Hold::Busy) && self.holds(now))
    }

    /// Whether Aperio's own pause goes on.
    pub(super) fn holds(&self, now: i64) -> bool {
        self.pause.is_some_and(|pause| pause.at(now).holds(now))
    }
}

/// A pause of `ms` milliseconds from `now`.
pub(super) fn pause_until(now: i64, pause: std::time::Duration) -> GateEntry {
    let ms = i64::try_from(pause.as_millis()).unwrap_or(i64::MAX);
    entry(now.saturating_add(ms), now)
}

fn entry(not_before_ms: i64, anchored_at_ms: i64) -> GateEntry {
    GateEntry {
        not_before_ms,
        noted_at_ms: None,
        anchored_at_ms,
        detail: None,
    }
}

const COLUMNS: &str = "id, account_id, list_id, item_id, kind, state, title, version, base_json,
    target_json, fields_json, queued, unsure, outdated, after_id, failures, not_before_ms,
    anchored_at_ms, sent_by, last_error, made_for, account_name, announced, created_at_ms,
    changed_at_ms, taken_back, by_itself";

/// The changes that match `filter`, the oldest first.
fn select(
    c: &Connection,
    filter: &str,
    values: &[&dyn rusqlite::ToSql],
) -> DbResult<Vec<Operation>> {
    let sql = format!("SELECT {COLUMNS} FROM write_operations WHERE {filter} ORDER BY seq");
    let mut stmt = c.prepare_cached(&sql)?;
    let rows = stmt.query_map(values, read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The states whose changes a task shows: the ones that may still arrive, and
/// one that was turned away.
fn shown_states() -> String {
    words(|state| state.is_open() || state == OperationState::Refused)
}

/// The states `wanted` names.
fn words(wanted: impl Fn(OperationState) -> bool) -> String {
    let states = OperationState::ALL.into_iter();
    let states = states.filter(|state| wanted(*state));
    quoted(states.map(OperationState::word))
}

/// Leaves out what is to be created: the task beside which it is shows nothing of
/// that, and no change of it has to do with that.
fn of_the_task() -> String {
    format!("kind NOT IN {}", kinds(OperationKind::creates))
}

/// The kinds `wanted` names.
fn kinds(wanted: impl Fn(OperationKind) -> bool) -> String {
    let kinds = OperationKind::ALL.into_iter().filter(|kind| wanted(*kind));
    quoted(kinds.map(OperationKind::word))
}

/// `words` as a list of SQL.
fn quoted(words: impl Iterator<Item = &'static str>) -> String {
    let words: Vec<String> = words.map(|word| format!("'{word}'")).collect();
    format!("({})", words.join(", "))
}

/// Every change the list shows. A save still waiting for its first answer is
/// none.
pub(super) fn every(c: &Connection) -> DbResult<Vec<Operation>> {
    select(c, "queued = 1", params![])
}

/// The saves by hand on their way, which the list does not show.
pub(super) fn by_hand(c: &Connection) -> DbResult<Vec<Operation>> {
    let sent = OperationState::Sending.word();
    select(c, "queued = 0 AND state = ?1", params![sent])
}

/// The changes you took back and that are looked up once more, which the list does not
/// show either.
pub(super) fn dropped(c: &Connection) -> DbResult<Vec<Operation>> {
    let waits = OperationState::Waiting.word();
    let what = "queued = 0 AND taken_back = 1 AND state = ?1";
    select(c, what, params![waits])
}

/// The changes that need you, or are over, and of which you were not told. One
/// this build cannot read needs you, whatever its row says.
pub(super) fn untold(c: &Connection) -> DbResult<Vec<Operation>> {
    let mut ops = select(c, "queued = 1 AND announced = 0", params![])?;
    ops.retain(|op| op.state.is_news());
    Ok(ops)
}

/// You were told of the change `id` as it stands now. Nothing else of its row is
/// touched, as another build may know more of it.
pub(super) fn told(c: &Connection, id: &str) -> DbResult<()> {
    c.execute(
        "UPDATE write_operations SET announced = 1 WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

/// The accounts with a change in the list that may still arrive.
pub(super) fn open_accounts(c: &Connection) -> DbResult<BTreeSet<String>> {
    // What this build cannot read is open ([`read`]).
    let sql = format!(
        "SELECT DISTINCT account_id FROM write_operations WHERE queued = 1 AND state NOT IN {}",
        words(|state| !state.is_open())
    );
    let mut stmt = c.prepare_cached(&sql)?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// What the tasks of a list show of their changes.
pub(super) fn of_list(c: &Connection, account: &str, list: &str) -> DbResult<Vec<Operation>> {
    let filter = format!(
        "account_id = ?1 AND list_id = ?2 AND state IN {} AND {}",
        shown_states(),
        of_the_task()
    );
    select(c, &filter, params![account, list])
}

/// Whether you are asked about a task of the list, or of any (`None`).
pub(super) fn asks_about(c: &Connection, account: &str, list: Option<&str>) -> DbResult<bool> {
    let sql = "SELECT EXISTS(SELECT 1 FROM write_operations
                              WHERE account_id = ?1 AND list_id = COALESCE(?2, list_id)
                                AND state = ?3)";
    let question = OperationState::Question.word();
    Ok(c.query_row(sql, params![account, list, question], |r| r.get(0))?)
}

/// [`of_list`] for every list.
pub(super) fn of_every_list(c: &Connection) -> DbResult<Vec<Operation>> {
    let filter = format!("state IN {} AND {}", shown_states(), of_the_task());
    select(c, &filter, params![])
}

/// What one task shows of its changes.
pub(super) fn of_item(
    c: &Connection,
    account: &str,
    list: &str,
    item: &str,
) -> DbResult<Vec<Operation>> {
    let filter = format!(
        "account_id = ?1 AND list_id = ?2 AND item_id = ?3 AND state IN {} AND {}",
        shown_states(),
        of_the_task()
    );
    select(c, &filter, params![account, list, item])
}

/// What is still to be created since a turn of the task was completed, or was
/// turned away.
pub(super) fn to_create(
    c: &Connection,
    account: &str,
    list: &str,
    item: &str,
) -> DbResult<Vec<Operation>> {
    let filter = format!(
        "account_id = ?1 AND list_id = ?2 AND item_id = ?3 AND state IN {} AND kind IN {}",
        shown_states(),
        kinds(OperationKind::creates)
    );
    select(c, &filter, params![account, list, item])
}

/// The changes of an account that may still arrive.
pub(super) fn open_of(c: &Connection, account: &str) -> DbResult<Vec<Operation>> {
    let open = words(OperationState::is_open);
    let filter = format!("account_id = ?1 AND state IN {open}");
    select(c, &filter, params![account])
}

/// What the account is now, to tell whether it still is the one a change was
/// made for; `None` for one without a row.
pub(super) fn account_state(
    c: &Connection,
    plugins: &PluginManager,
    account: &str,
) -> DbResult<Option<String>> {
    let found: Option<(String, String)> = c
        .query_row(
            "SELECT adapter_kind, config_json FROM accounts WHERE id = ?1",
            [account],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(found.map(|(kind, config)| {
        let schema = declared_schema(plugins, &kind);
        settings_digest(schema.as_ref(), &config)
    }))
}

/// The accounts with a change that waits to be sent.
pub(super) fn waiting_accounts(c: &Connection) -> DbResult<Vec<String>> {
    let mut stmt = c.prepare_cached(
        "SELECT DISTINCT account_id FROM write_operations WHERE state = ?1 ORDER BY account_id",
    )?;
    let rows = stmt.query_map([OperationState::Waiting.word()], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Whether a request is marked as on its way, whoever sent it.
pub(super) fn is_any_sent(c: &Connection) -> DbResult<bool> {
    let sql = "SELECT EXISTS (SELECT 1 FROM write_operations WHERE state = ?1)";
    Ok(c.query_row(sql, [OperationState::Sending.word()], |r| r.get(0))?)
}

/// The change with this id.
pub(super) fn get(c: &Connection, id: &str) -> DbResult<Option<Operation>> {
    Ok(select(c, "id = ?1", params![id])?.into_iter().next())
}

/// The change that waits for `id` to arrive. One that is over waits for none.
pub(super) fn follower(c: &Connection, id: &str) -> DbResult<Option<Operation>> {
    Ok(select(c, "after_id = ?1", params![id])?.into_iter().next())
}

/// Store a change, a new one or in the place of its earlier version. One this
/// build cannot read keeps what it says.
pub(super) fn put(c: &Connection, op: &Operation) -> DbResult<()> {
    let pause = op.pause.as_ref();
    let done = c.execute(
        "UPDATE write_operations SET
            state = ?2, queued = ?3, unsure = ?4, outdated = ?5, after_id = ?6, failures = ?7,
            not_before_ms = ?8, anchored_at_ms = ?9, sent_by = ?10, last_error = ?11,
            made_for = ?12, changed_at_ms = ?13, announced = ?14, taken_back = ?15,
            by_itself = ?16
          WHERE id = ?1",
        params![
            op.id,
            op.state.word(),
            op.queued,
            op.unsure,
            op.outdated,
            op.after,
            op.failures,
            pause.map(|p| p.not_before_ms),
            pause.map(|p| p.anchored_at_ms),
            op.sent_by,
            op.last_error.as_ref().map(json).transpose()?,
            op.made_for,
            op.changed_at_ms,
            op.announced,
            op.taken_back,
            op.by_itself,
        ],
    )?;
    let Some(change) = &op.change else {
        return Ok(());
    };
    let fields: Vec<&str> = change.fields.iter().map(|field| field.token()).collect();
    let (base, target) = (
        json(&change.base)?,
        change.target.as_ref().map(json).transpose()?,
    );
    if done > 0 {
        c.execute(
            "UPDATE write_operations SET
                kind = ?2, title = ?3, version = ?4, base_json = ?5, target_json = ?6,
                fields_json = ?7
              WHERE id = ?1",
            params![
                op.id,
                op.kind.word(),
                op.title,
                VERSION,
                base,
                target,
                json(&fields)?
            ],
        )?;
        return Ok(());
    }
    c.execute(
        "INSERT INTO write_operations
            (id, account_id, list_id, item_id, kind, state, title, version, base_json,
             target_json, fields_json, queued, unsure, outdated, after_id, failures,
             not_before_ms, anchored_at_ms, sent_by, last_error, made_for, created_at_ms,
             changed_at_ms, announced, taken_back, by_itself)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                 ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)",
        params![
            op.id,
            op.account,
            op.list,
            op.item,
            op.kind.word(),
            op.state.word(),
            op.title,
            VERSION,
            base,
            target,
            json(&fields)?,
            op.queued,
            op.unsure,
            op.outdated,
            op.after,
            op.failures,
            pause.map(|p| p.not_before_ms),
            pause.map(|p| p.anchored_at_ms),
            op.sent_by,
            op.last_error.as_ref().map(json).transpose()?,
            op.made_for,
            op.created_at_ms,
            op.changed_at_ms,
            op.announced,
            op.taken_back,
            op.by_itself,
        ],
    )?;
    Ok(())
}

pub(super) fn remove(c: &Connection, id: &str) -> DbResult<()> {
    c.execute("DELETE FROM write_operations WHERE id = ?1", [id])?;
    Ok(())
}

/// Keep only the newest changes that arrived, and those you were not told of.
pub(super) fn trim_arrived(c: &Connection) -> DbResult<()> {
    c.execute(
        "DELETE FROM write_operations WHERE seq IN (
            SELECT seq FROM write_operations WHERE state = ?1 AND announced = 1
             ORDER BY changed_at_ms DESC, seq DESC LIMIT -1 OFFSET ?2)",
        params![OperationState::Landed.word(), ARRIVED_KEPT],
    )?;
    Ok(())
}

const LANE: &str = "paused, failures, not_before_ms, anchored_at_ms, last_error";

fn read_lane(r: &Row<'_>) -> rusqlite::Result<Lane> {
    Ok(Lane {
        paused: r.get(0)?,
        failures: r.get(1)?,
        pause: pause_of(r, 2, 3)?,
        last_error: error_of(r, 4)?,
    })
}

pub(super) fn lane(c: &Connection, account: &str) -> DbResult<Lane> {
    let sql = format!("SELECT {LANE} FROM write_lanes WHERE account_id = ?1");
    let lane = c.query_row(&sql, [account], read_lane).optional()?;
    Ok(lane.unwrap_or_default())
}

/// What holds the accounts, by account; one nothing holds may be missing.
pub(super) fn lanes(c: &Connection) -> DbResult<BTreeMap<String, Lane>> {
    let mut stmt = c.prepare_cached(&format!("SELECT {LANE}, account_id FROM write_lanes"))?;
    let rows = stmt.query_map([], |r| Ok((r.get(5)?, read_lane(r)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(super) fn put_lane(c: &Connection, account: &str, lane: &Lane) -> DbResult<()> {
    if *lane == Lane::default() {
        c.execute("DELETE FROM write_lanes WHERE account_id = ?1", [account])?;
        return Ok(());
    }
    c.execute(
        "INSERT INTO write_lanes
            (account_id, paused, failures, not_before_ms, anchored_at_ms, last_error)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(account_id) DO UPDATE SET
            paused = excluded.paused, failures = excluded.failures,
            not_before_ms = excluded.not_before_ms, anchored_at_ms = excluded.anchored_at_ms,
            last_error = excluded.last_error",
        params![
            account,
            lane.paused,
            lane.failures,
            lane.pause.as_ref().map(|p| p.not_before_ms),
            lane.pause.as_ref().map(|p| p.anchored_at_ms),
            lane.last_error.as_ref().map(json).transpose()?,
        ],
    )?;
    Ok(())
}

/// Something reached the account, or it became another: nothing holds its changes
/// but you.
pub(crate) fn clear_lane(c: &Connection, account: &str) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM write_lanes WHERE account_id = ?1 AND NOT paused",
        [account],
    )?;
    c.execute(
        "UPDATE write_lanes
            SET failures = 0, not_before_ms = NULL, anchored_at_ms = NULL, last_error = NULL
          WHERE account_id = ?1",
        [account],
    )?;
    Ok(())
}

/// How long a running Aperio may send without saying that it still does.
pub(super) const LEASE: Duration = Duration::from_secs(90);

/// Take the right to send for `holder`, or keep it: `false` while another
/// running Aperio on this database has it. An end further away than the right
/// ever lasts was set by a clock that ran ahead, and counts as passed.
pub(super) fn take_lease(c: &Connection, holder: &str, now: i64) -> DbResult<bool> {
    let lasts = lease_ms();
    let held: Option<(String, i64)> = c
        .query_row("SELECT holder, expires_at_ms FROM write_lease", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    let mine = held.as_ref().is_some_and(|(by, _)| by == holder);
    let running = held.is_some_and(|(_, ends)| ends > now && ends <= now.saturating_add(lasts));
    if !mine && running {
        return Ok(false);
    }
    c.execute(
        "INSERT INTO write_lease (one, holder, expires_at_ms) VALUES (1, ?1, ?2)
         ON CONFLICT(one) DO UPDATE SET
            holder = excluded.holder, expires_at_ms = excluded.expires_at_ms",
        params![holder, now.saturating_add(lasts)],
    )?;
    Ok(true)
}

fn lease_ms() -> i64 {
    i64::try_from(LEASE.as_millis()).unwrap_or(i64::MAX)
}

/// How long until the request of `op`, sent by another running Aperio, counts as
/// one nobody waits for any more: none takes longer than the right to send lasts.
pub(super) fn lost_in(op: &Operation, now: i64) -> Duration {
    LEASE.saturating_sub(Duration::from_millis(now.abs_diff(op.changed_at_ms)))
}

/// The requests nobody waits for any more: those of `holder` that are not in
/// `flying`, and another's that went out too long ago ([`lost_in`]). Whether they
/// arrived nobody knows, so they are looked up. The tasks lists, with their
/// accounts, that show it.
pub(super) fn free_lost(
    c: &Connection,
    holder: &str,
    flying: &HashSet<String>,
    now: i64,
) -> DbResult<BTreeSet<(String, String)>> {
    let mut lists = BTreeSet::new();
    let sent = OperationState::Sending.word();
    for mut op in select(c, "state = ?1", params![sent])? {
        let lost = if op.is_sent_by(holder) {
            !flying.contains(&op.id)
        } else {
            lost_in(&op, now).is_zero()
        };
        if lost {
            op.rest(OperationState::Waiting, now);
            op.unsure = true;
            op.queued = true;
            put(c, &op)?;
            lists.insert((op.account, op.list));
        }
    }
    Ok(lists)
}

/// The clock may have been set back: a pause that began later than now starts
/// again from now, once ([`GateEntry::at`]).
pub(super) fn settle_clock(c: &Connection, now: i64) -> DbResult<()> {
    for (table, key) in [("write_lanes", "account_id"), ("write_operations", "id")] {
        let mut stmt = c.prepare_cached(&format!(
            "SELECT {key}, not_before_ms, anchored_at_ms FROM {table} WHERE anchored_at_ms > ?1"
        ))?;
        let later = stmt.query_map([now], |r| Ok((r.get(0)?, pause_of(r, 1, 2)?)))?;
        let later: Vec<(String, Option<GateEntry>)> = later.collect::<Result<_, _>>()?;
        for (id, pause) in later {
            let Some(pause) = pause.map(|pause| pause.at(now)) else {
                continue;
            };
            c.execute(
                &format!(
                    "UPDATE {table} SET not_before_ms = ?2, anchored_at_ms = ?3 WHERE {key} = ?1"
                ),
                params![id, pause.not_before_ms, pause.anchored_at_ms],
            )?;
        }
    }
    Ok(())
}

/// Let another running Aperio send at once.
pub(super) fn end_lease(c: &Connection, holder: &str) -> DbResult<()> {
    c.execute(
        "UPDATE write_lease SET expires_at_ms = 0 WHERE holder = ?1",
        [holder],
    )?;
    Ok(())
}

/// The account goes: what has not arrived never will, and stays readable (E9),
/// with the account's name. Asked before the account's row goes, and once more
/// where another device deleted the account too.
pub(crate) fn give_up_account(c: &Connection, account: &str) -> rusqlite::Result<()> {
    // A save still waiting for its first answer says itself how it ended.
    c.execute(
        "DELETE FROM write_operations WHERE account_id = ?1 AND queued = 0",
        [account],
    )?;
    let sql = format!(
        "UPDATE write_operations
            SET state = ?2, sent_by = NULL, after_id = NULL,
                -- What was turned away before, and told, ends no other way now.
                announced = CASE WHEN state = '{refused}' THEN announced ELSE 0 END
          WHERE account_id = ?1 AND state IN {shown}",
        refused = OperationState::Refused.word(),
        shown = shown_states()
    );
    c.execute(&sql, params![account, OperationState::GivenUp.word()])?;
    c.execute(
        "UPDATE write_operations
            SET account_name = COALESCE(
                (SELECT display_name FROM accounts WHERE id = ?1), account_name)
          WHERE account_id = ?1",
        [account],
    )?;
    c.execute("DELETE FROM write_lanes WHERE account_id = ?1", [account])?;
    Ok(())
}

fn json<T: serde::Serialize>(value: &T) -> DbResult<String> {
    serde_json::to_string(value)
        .map_err(|err| DbError::Invariant(format!("a waiting change is not serialisable: {err}")))
}

fn read(r: &Row<'_>) -> rusqlite::Result<Operation> {
    let (kind, state): (String, String) = (r.get(4)?, r.get(5)?);
    let (kind, state) = (
        OperationKind::from_word(&kind),
        OperationState::from_word(&state),
    );
    let change = match (kind, r.get::<_, u32>(7)?) {
        (Some(kind), VERSION) => change_of(r)?.filter(|change| change.kind() == kind),
        _ => None,
    };
    // Unread, nothing of it can be sent: it is yours to decide.
    let state = match state {
        Some(state) if change.is_some() || !state.is_open() => state,
        _ => OperationState::Question,
    };
    Ok(Operation {
        id: r.get(0)?,
        account: r.get(1)?,
        list: r.get(2)?,
        item: r.get(3)?,
        kind: kind.unwrap_or(OperationKind::EditTask),
        state,
        title: r.get(6)?,
        change,
        queued: r.get(11)?,
        unsure: r.get(12)?,
        outdated: r.get(13)?,
        after: r.get(14)?,
        failures: r.get(15)?,
        pause: pause_of(r, 16, 17)?,
        sent_by: r.get(18)?,
        last_error: error_of(r, 19)?,
        made_for: r.get(20)?,
        account_name: r.get(21)?,
        announced: r.get(22)?,
        created_at_ms: r.get(23)?,
        changed_at_ms: r.get(24)?,
        taken_back: r.get(25)?,
        by_itself: r.get(26)?,
    })
}

/// The change of a row, or `None` where this build cannot read all of it: a
/// field left out would be sent as if you had not changed it.
fn change_of(r: &Row<'_>) -> rusqlite::Result<Option<TaskChange>> {
    let (base, target, fields): (String, Option<String>, String) =
        (r.get(8)?, r.get(9)?, r.get(10)?);
    let parsed = || -> Option<TaskChange> {
        let base: Task = serde_json::from_str(&base).ok()?;
        let target = match &target {
            Some(target) => Some(serde_json::from_str(target).ok()?),
            None => None,
        };
        let fields: Vec<String> = serde_json::from_str(&fields).ok()?;
        let fields = fields
            .iter()
            .map(|token| TaskField::from_token(token))
            .collect::<Option<_>>()?;
        Some(TaskChange {
            base,
            target,
            fields,
        })
    };
    Ok(parsed())
}

fn pause_of(r: &Row<'_>, ends: usize, anchor: usize) -> rusqlite::Result<Option<GateEntry>> {
    let (ends, anchor): (Option<i64>, Option<i64>) = (r.get(ends)?, r.get(anchor)?);
    Ok(ends.zip(anchor).map(|(ends, anchor)| entry(ends, anchor)))
}

/// What the provider said last. Another build may have written it in a form this
/// one does not know: the change waits just as well without its reason.
fn error_of(r: &Row<'_>, column: usize) -> rusqlite::Result<Option<WriteError>> {
    let text: Option<String> = r.get(column)?;
    Ok(text.and_then(|text| serde_json::from_str(&text).ok()))
}
