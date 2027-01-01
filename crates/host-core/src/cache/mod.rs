//! Persistent snapshot cache for EXTERNAL adapters.
//!
//! This is the host-owned, adapter-independent store that backs the
//! stale-while-revalidate read path (CACHE-1+). It mirrors the last
//! snapshot an external provider handed us (events, tasks, contacts and
//! their container listings) into `cache_*` tables (migration 0019) so a
//! fresh app start can paint INSTANTLY instead of waiting on the network.
//!
//! It is deliberately a *cache*, not a source of truth:
//!   - Only external-account data lives here. The local adapter's
//!     `source='local'` tables and the event-log applier never touch it.
//!   - Rows carry `account_id` (FK → accounts, ON DELETE CASCADE), so a
//!     deleted account wipes its cache automatically and two accounts
//!     can never collide on a shared native id.
//!   - The full `cal_core` struct round-trips through a JSON `payload`
//!     column; only the fields we actually query (event start/end) are
//!     surfaced as columns. A cache-shape change is a drop+rewarm, never
//!     a data migration.
//!
//! What a view, a search or a split shows of an external account comes out of
//! the reads here, and a host gets at them only through the core
//! ([`crate::reads`]): a change that waits will be laid over them
//! (DESIGN-write-operations.md §9.5, stage 3). A reminder is not among them: it
//! rings from what the provider answers, and from here only where that fails
//! (`crate::reminders`). Who reads rows inside the core, and what for, stands
//! in the test `only_these_read_rows`.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;

use cal_core::{Calendar, Contact, ContactList, DateRange, Event, Section, Task, TaskList};
use tracing::{debug, info};

use crate::account_gate::AccountGates;
use crate::db::{DbError, DbHandle, DbResult};
use crate::operations::{Operations, WaitingChanges};
use crate::overrides::ContainerKind;
use crate::task_reminders::Kept;
use cal_core::account_gate::{Family, GateEntry, GateScope};
use cal_core::operation::OperationState;

mod event_rows;
mod observer;
mod own_identity;
mod own_saves;
mod refresh;
mod search;
mod series;
mod swr;

#[cfg(test)]
pub(crate) mod tests;

/// Bumped whenever the adapter event-mapping changes in a way that requires
/// RE-FETCHING already-cached external events — i.e. when the same provider data
/// would now map to a different `Event`. A normal delta sync doesn't re-fetch
/// unchanged events, so without a bump a fix would never reach them.
/// [`reconcile_cache_generation`] re-bootstraps every external account once when
/// this device's recorded generation is older.
///
/// 1: the recurrence-timezone fix — cached payloads lacked `recurrence.tzid`.
/// 2: the organizer is never an invitee (decision 67a), and whether someone else
///    organizes an event is read (`organized_elsewhere`, decision 70a). An
///    Exchange account then re-drains its folders from scratch, once.
/// 3: CalDAV recognises the account by every href of its
///    calendar-user-address-set and shows a principal-path calendar user by its
///    EMAIL, so an iCloud meeting the account organizes no longer reads as
///    someone else's (live round 5). Calendars carry
///    `always_notifies_attendees` (decisions 76a, 82b); re-bootstrapping reads
///    the calendar listings again too.
/// 4: Calendars carry `invitations_reply_only`, so the editors show a meeting
///    someone else organizes on a scheduling CalDAV server read-only
///    (decision 77a). A listing stored under generation 3 has no such flag,
///    and the test devices already applied 3, so this needs its own
///    generation rather than a note on that one.
/// 5: events carry `scheduling_silenced` — the resource's own
///    `SCHEDULE-AGENT` (RFC 6638 §7.1), so a dialog promises a message only
///    where the server sends one (live round 6). A row cached under
///    generation 4 has no such field and would read as "the server sends",
///    which for the measured invitation is exactly the wrong answer.
/// 6: calendars carry `stores_occurrence_exceptions`, so "only this
///    occurrence" writes a real exception where the provider can hold one
///    instead of carving the occurrence out of its series (decision 79b). A
///    listing stored under an earlier generation has no such flag and would
///    keep carving out until the next re-bootstrap.
/// 7: an Exchange all-day single change names its slot by the local midnight of
///    its day, as its series' own exception does (decision 215). A row cached
///    under 6 carries the raw "some-zone midnight", which the views and the
///    reminders read as the neighbouring day where the mailbox's zone lies more
///    than twelve hours from the device's.
/// 8: events carry their iCalendar UID (`ical_uid`, file import I4), by which
///    an import finds what a calendar already holds. A row cached under 7 has
///    none, and an unchanged event would never be fetched again to get one.
/// 9: calendars carry `invitation_import` (file import I6) and `keeps_uid`
///    (review round 1 of #129), which the import's editor and list read. A
///    listing stored under 8 has neither and would read every calendar as one
///    that keeps no invitation and no file's UID until the next re-bootstrap.
/// 10: a series' end reads on the clock it repeats on (DESIGN-series-time-zone.md,
///    101b): "through 5 November" on a New York series at 20:00 reaches
///    6 November 01:00 UTC, past the end of the UTC day a row's reach stood
///    at, and a range starting in between dropped that last occurrence.
/// 11: CalDAV, iCal subscriptions and files read the zones of the start and
///    end of every event with times but a changed occurrence (decision F1),
///    not only a series' start (DESIGN-event-time-zone.md, T3, T7). A row cached under 10 carries none on a single event and the
///    start's zone at a series' end, so the first save of it would write UTC
///    over the server's zone, and an end zone of its own would be lost. Until
///    a calendar is read again, a save from such a row is compared with the
///    server's fresh copy, which has zones: a save that changes nothing writes
///    the same instants in UTC, and a reminder added to someone else's
///    invitation is refused as a change of its zone. The first read replaces
///    every row of the calendar.
/// 12: Google (`start.timeZone`, `end.timeZone`) and Microsoft 365
///    (`originalStartTimeZone`, `originalEndTimeZone`, through the
///    `microsoft-zones` rule) read the zones of both edges of every event with
///    times (DESIGN-event-time-zone.md, T3, T7), but a changed occurrence at
///    Google and any occurrence or exception at Microsoft 365, whose reads
///    return no series master (decision F1). A row cached under 11 carries none on a single event, and
///    neither adapter compares a save with the server's copy, so until the
///    calendar is read again such a row writes what 11 wrote: `Etc/UTC` at
///    Google where it writes start and end, `UTC` at Microsoft 365. The reset
///    also drops Google's sync tokens and Graph's delta links.
///
/// A new field on `Calendar` (a container listing) needs no bump: every
/// refresh pass lists the calendars again and replaces what changed
/// (`replace_listing`), so the field reaches every reachable account on the
/// next pass. The notes on 4, 6 and 9, and the calendar half of 3, predate
/// that reading (DESIGN-event-time-zone.md, T8, 4a).
///
/// Nor does a change in one adapter's reading that its events token names
/// (CalDAV's `zone_reading`, Google's and Microsoft 365's `READING_RULE`):
/// raising that reads only that adapter's calendars again
/// (DESIGN-event-time-zone.md, G3, P4, H4). Exchange's `READ_RULE` only
/// re-emits the items its adapter has cached, without asking Exchange. A
/// field its item parser did not keep needs `ITEM_PARSER` (adapter-ews
/// `api.rs`) and `READ_RULE` together: the parser drains the folders again
/// but is not in the events token, and the reminder scan's read shares the
/// folder state and can drain first, after which the host's next delta
/// emits only what changed unless the token's `READ_RULE` changed too.
pub const CACHE_GENERATION: u32 = 12;

/// `user_prefs` key holding the cache generation last applied on this device.
pub const CACHE_GENERATION_KEY: &str = "cache.generation";

/// One-time, idempotent cache-generation reconcile, run at startup by both the
/// desktop and mobile hosts right after the cache is opened. When this device
/// hasn't yet applied [`CACHE_GENERATION`], clear every EXTERNAL account's sync
/// state (token + window + freshness) so the next refresh re-bootstraps and
/// re-maps its events with the current adapter code — exactly what the per-account
/// "Re-sync from scratch" action does, but automatic on upgrade. Cached rows
/// survive as an offline fallback until the cold fetch replaces them.
///
/// Local + DeviceCalendar accounts own their data and have no provider to
/// re-fetch from (`plugin_id() == None`), so they're skipped. The new generation
/// is recorded only after every reset succeeds, so a mid-run failure simply
/// retries on the next start. Returns the number of sync-state rows reset (0 when
/// already up to date). Best-effort: callers log and continue on `Err`.
pub fn reconcile_cache_generation(
    cache: &CacheStore,
    accounts: &[crate::accounts::Account],
    prefs: &crate::user_prefs::UserPrefsRepo,
) -> Result<usize, String> {
    let applied = prefs
        .get(CACHE_GENERATION_KEY)
        .map_err(|e| e.to_string())?
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    if applied >= CACHE_GENERATION {
        return Ok(0);
    }
    let mut reset = 0;
    for acc in accounts {
        if acc.adapter_kind.is_host_internal() {
            continue; // Local / DeviceCalendar — nothing to re-fetch.
        }
        reset += cache
            .reset_account_sync(&acc.id)
            .map_err(|e| e.to_string())?;
    }
    prefs
        .set(CACHE_GENERATION_KEY, &CACHE_GENERATION.to_string())
        .map_err(|e| e.to_string())?;
    Ok(reset)
}

/// Discard the cached data of every family an account's loaded adapter no
/// longer serves: its rows and its sync state, tokens and errors included.
///
/// An adapter can drop a family — a new version of its plugin that stops
/// declaring tasks, say — and nothing else would ever clear what the cache
/// holds for it. The refreshers walk only the registered surfaces, so the
/// rows are never listed again and never replaced: they would turn up as
/// search hits that open nothing, and a sync error recorded for them before
/// would be read out as a failing account after every refresh, for good.
///
/// Only an account whose adapter IS loaded is judged. One without an adapter
/// (its plugin removed, switched off or not loading, its credentials absent on
/// this device) keeps everything: its adapter may come back, and nothing says
/// what it would serve. Host-internal accounts (the local store, the device
/// calendar) are left to their hosts, which register their surfaces at their
/// own moment. What the user set for a container (names, colours, prefs) is
/// not cache and stays, as it does when an account is deleted.
///
/// Both hosts call this at startup, after the registry's bootstrap. Returns
/// the number of families discarded across all accounts.
pub fn drop_unserved_caches(
    cache: &CacheStore,
    registry: &crate::registry::AdapterRegistry,
    accounts: &[crate::accounts::Account],
) -> Result<usize, String> {
    let mut dropped = 0;
    for acc in accounts {
        if acc.adapter_kind.is_host_internal() {
            continue;
        }
        let Some(served) = registry.served_families(&acc.id) else {
            continue;
        };
        for family in cache
            .drop_unserved_families(&acc.id, served)
            .map_err(|e| e.to_string())?
        {
            info!(
                target: "aperio::cache",
                account_id = %acc.id,
                family,
                "discarded the cache of a family the account's adapter no longer serves",
            );
            dropped += 1;
        }
    }
    Ok(dropped)
}

pub(crate) use event_rows::{
    created_event, drop_event, drop_occurrences, event_key, event_row, events_at,
    has_occurrences_apart, names_the_same, occurrences_apart, put_event, respell_events, series_of,
};
pub(crate) use observer::tell_refreshed;
pub use observer::{CacheObserver, CacheRefreshStatus, FailingAccount, PassOutcome};
pub(crate) use own_identity::own_person_asked;
use own_identity::LastLookup;
pub use own_identity::{own_address, own_person, Lookup};
pub(crate) use own_saves::{same_event, OwnCopy};
pub use refresh::{CacheRefresher, Forcing, PREF_CACHE_LAST_REFRESHED_AT};
pub(crate) use series::{dates_are_rows, kept_series_rows, prefix_end};
pub use series::{series_rows, SeriesReach, SeriesRows};
pub(crate) use swr::{changes_since, read_key, reread_contacts, reread_tasks};
pub use swr::{
    covers, event_self_warm, has_snapshot, is_stale, refresh_contacts, refresh_events,
    refresh_sections, refresh_tasks, spawn_item_refresh, spawn_read_refresh, ReadRefresh,
    SWR_TTL_SECS,
};

/// The "unbounded" snapshot window recorded for folder-complete containers
/// (their cache holds the WHOLE collection, so any view range is covered).
///
/// It must NOT use `DateTime::<Utc>::MIN_UTC`/`MAX_UTC`: those years
/// (−262143 / +262142) format to non-4-digit RFC 3339 strings
/// (`-262143-…`, `+262142-…`) that `parse_from_rfc3339` rejects, so the
/// window would fail to round-trip through the cache's text timestamps —
/// `get_sync_state` would error, `covers` would never be true, and the read
/// would fall into the cold path forever (a refresh → `cache_updated` →
/// re-read → refresh loop). Year 1 … 9999 spans every realistic event and
/// is valid RFC 3339.
pub fn unbounded_window() -> DateRange {
    DateRange::new(
        Utc.with_ymd_and_hms(1, 1, 1, 0, 0, 0)
            .single()
            .expect("year 1"),
        Utc.with_ymd_and_hms(9999, 12, 31, 23, 59, 59)
            .single()
            .expect("year 9999"),
    )
}

/// Host-owned snapshot cache over the main SQLite database.
#[derive(Clone)]
pub struct CacheStore {
    db: DbHandle,
    /// In-memory per-(account, scope, container) refresh generation.
    /// [`Self::invalidate`] (and any local mutation that invalidates a container)
    /// bumps it; a background refresh captures it BEFORE its slow fetch and drops
    /// its write if it changed — so a warm pass whose fetch predates a local
    /// mutation can't overwrite that mutation by writing stale provider data back
    /// over the invalidation. In-memory (reset on restart) — the race is within a
    /// session. Keyed by `scope.as_str()` so the `Copy` enum needn't be hashed.
    /// `Arc`-shared so `CacheStore` clones (which share the DB) also share the
    /// counter — an invalidate on one handle is seen by a refresh on another.
    refresh_generations: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<(String, &'static str, String), u64>>,
    >,
    /// Decision 106: per (account, calendar), the refresh generation at which
    /// the last event refresh that re-read the whole calendar BEGAN its fetch,
    /// and how many event writes of this app are in flight there. See
    /// [`Self::events_proven`]. In-memory like the generations it is compared
    /// with: after a restart nothing is proven until the first refresh.
    event_proofs:
        std::sync::Arc<std::sync::Mutex<std::collections::HashMap<(String, String), EventProof>>>,
    /// What this app's own event saves left, until their calendar has been read
    /// again ([`Self::note_own_save`]). In-memory as the proofs: after a restart
    /// the first read shows it.
    own_saves: own_saves::OwnSaves,
    /// How many adapters each account has had that are gone by now
    /// ([`Self::adapter_replaced`]); counted into every refresh generation of
    /// the account.
    adapters_gone: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, u64>>>,
    /// Decision 271: per container, the refresh generation a refresh that
    /// failed for a busy provider was CLAIMED at. While the container's row
    /// still says busy and its generation has not moved, the per-read
    /// refreshes pause ([`Self::busy_paused`]); Aperio's own write bumps the
    /// generation and lets one read through. In-memory: after a restart an
    /// unknown generation is 0, like the generations themselves, so the pause
    /// a stored busy row means outlives the restart.
    busy_generations: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<(String, &'static str, String), u64>>,
    >,
    /// The containers whose last busy failure the account gate governs,
    /// not decision 271's pause: one met while the provider named a wait (an
    /// answer naming it, or a round the gate held, stage 1b-1b-4). The gate
    /// holds the reads while the wait runs; once its entry is gone, passed
    /// and dropped or lifted by a success, the next read asks. A round the
    /// gate held over a container still paused by a busy answer without a
    /// wait leaves that pause as it was: unmarked, the pause outlasts the
    /// gate (review round 2 of #344). In memory: after a restart a stored
    /// busy row pauses as decision 271 says, until the warm pass asks it.
    gate_marks:
        std::sync::Arc<std::sync::Mutex<std::collections::HashSet<(String, &'static str, String)>>>,
    /// Per container, the busy pause's generation and the ranges its
    /// snapshot did not reach that a read asked for during it and met the
    /// busy provider again ([`Self::ask_uncovered`]): each is asked once per
    /// pause. A new pause starts empty. In memory, like the pause.
    uncovered_asks: std::sync::Arc<
        std::sync::Mutex<
            std::collections::HashMap<(String, &'static str, String), (u64, Vec<DateRange>)>,
        >,
    >,
    /// When each container's last COUNTED automatic round failed: rounds
    /// less than [`ROUND_SPAN`] apart count as one (Toni, 2026-10-23). In
    /// memory; a restart starts afresh.
    counted_rounds: std::sync::Arc<
        std::sync::Mutex<
            std::collections::HashMap<(String, &'static str, String), std::time::Instant>,
        >,
    >,
    /// Per account, the last lookup of who you are there ([`own_person`]).
    person_lookups: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, LastLookup>>>,
    /// Per account, the turn to ask for your address behind an answer
    /// ([`Self::turn_to_ask_for_address`]).
    address_turns: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>,
    >,
    /// The account gate (stage 1b-1b-4): while a wait the provider named
    /// holds a family of an account, Aperio's own reads of it do not ask
    /// ([`Self::held`]), and decision 271's busy pause gives way to it
    /// ([`Self::busy_paused`]). Kept in the database, so every handle on it
    /// agrees.
    gates: AccountGates,
}

/// Where a refresh attempt came from, which decides how its failure counts
/// toward the warning (decision 271), and the refresh generation it was
/// claimed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attempt {
    /// A read's own background refresh. A busy provider's failure does not
    /// count, and pauses the container's further reads.
    Read { generation: u64 },
    /// An automatic round (a warm pass): it counts, but rounds less than
    /// [`ROUND_SPAN`] apart count once.
    Background { generation: u64 },
    /// A round someone started: its failure shows at once.
    Forced { generation: u64 },
}

impl Attempt {
    fn generation(self) -> u64 {
        match self {
            Self::Read { generation }
            | Self::Background { generation }
            | Self::Forced { generation } => generation,
        }
    }
}

/// The bit of a refresh generation from which on it counts the account's adapters.
const ADAPTERS_FROM: u32 = 32;

/// Who decides when a container that failed busy is read again (stage
/// 1b-1b-4): decision 271's pause or the account gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Governs {
    /// Decision 271's pause: the answer named no wait.
    Pause,
    /// The account gate: the answer named a wait.
    Gate,
    /// A round the gate held: whoever governed the container's last busy
    /// failure, and the gate where its last attempt was no busy failure.
    Held,
}

/// Automatic rounds less than this apart count as one round toward the
/// warning (Toni, 2026-10-23): one opening of the phone starts two or three
/// within seconds, and a minute is the shortest refresh interval the desktop
/// allows.
pub const ROUND_SPAN: std::time::Duration = std::time::Duration::from_secs(60);

/// See [`CacheStore::events_proven`].
#[derive(Debug, Default, Clone, Copy)]
struct EventProof {
    /// What [`CacheStore::event_proof_mark`] said when the last
    /// whole-calendar refresh began.
    refreshed_from: Option<(u64, u64)>,
    /// Event writes ended so far, however they ended. One in flight is
    /// `writes_in_flight`; together the two cover any refresh that read
    /// before a write had landed.
    writes_seen: u64,
    /// Event writes begun and not yet ended.
    writes_in_flight: u32,
}

/// Which logical container/item-set a [`SyncState`] row describes.
///
/// The three listing scopes are account-wide (`container_id == ""`); the
/// three item scopes are per-container (`container_id` is the calendar /
/// list id).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncScope {
    Calendars,
    TaskLists,
    ContactLists,
    Events,
    Tasks,
    Contacts,
    /// The sections (Vikunja buckets / Todoist sections) of one task list —
    /// per-container like `Tasks`, keyed by the same `list_id`.
    Sections,
}

/// Where the containers of a kind are listed.
impl From<ContainerKind> for SyncScope {
    fn from(kind: ContainerKind) -> Self {
        match kind {
            ContainerKind::Calendar => SyncScope::Calendars,
            ContainerKind::TaskList => SyncScope::TaskLists,
            ContainerKind::ContactList => SyncScope::ContactLists,
        }
    }
}

impl SyncScope {
    /// Stable wire string (also the `scope` of `HostEvent::CacheUpdated`).
    pub fn as_str(self) -> &'static str {
        match self {
            SyncScope::Calendars => "calendars",
            SyncScope::TaskLists => "task_lists",
            SyncScope::ContactLists => "contact_lists",
            SyncScope::Events => "events",
            SyncScope::Tasks => "tasks",
            SyncScope::Contacts => "contacts",
            SyncScope::Sections => "sections",
        }
    }
}

/// Delta token + covered window + freshness diagnostics for one
/// (account, scope, container) tuple. All fields are optional: a row
/// that was only ever full-refreshed has no `sync_token`; only the
/// `Events` scope fills the window bounds. The table's `ctag` column is
/// unused: CalDAV keeps its CTag in `sync_token`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncState {
    pub sync_token: Option<String>,
    pub window_start: Option<DateTime<Utc>>,
    pub window_end: Option<DateTime<Utc>>,
    pub last_refreshed_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

/// One container whose most recent background refresh FAILED — the raw
/// material of the per-account error surface (a container that silently
/// serves stale cached data, e.g. after an iCloud app-password revoke,
/// is invisible to the user without this). `last_error` is written by
/// `mark_failure` on every failed refresh and cleared by every successful
/// write, so presence == "the latest attempt failed".
#[derive(Debug, Clone)]
pub struct ContainerRefreshError {
    /// The [`SyncScope`] wire string ("events", "tasks", "calendars", …).
    pub scope: String,
    /// Container id, or `""` for an account-level listing failure.
    pub container_id: String,
    /// Human-readable container name resolved from the cached listing,
    /// when the listing has the container. `None` for listing-scope
    /// failures and containers the listing doesn't (yet) know.
    pub container_name: Option<String>,
    /// The recorded provider error text.
    pub error: String,
    /// Last SUCCESSFUL refresh (RFC 3339) — how stale the data the user
    /// currently sees is. `None`: never refreshed successfully.
    pub last_success_at: Option<String>,
    /// Why this container failed: a withheld grant (its family's listing
    /// row, since a withheld family appears once), a login problem, or
    /// anything else.
    pub cause: RefreshCause,
}

/// Every failing container of one account, and why it fails. Surfaces word
/// it by `cause` (the "re-enter password" hint only for `Auth`). A withheld
/// grant shows each blocked family once, as its listing.
#[derive(Debug, Clone)]
pub struct AccountRefreshErrors {
    pub account_id: String,
    /// What the surface leads with: the most severe of its rows' causes.
    pub cause: RefreshCause,
    pub errors: Vec<ContainerRefreshError>,
}

/// Why a refresh fails, in the order the surfaces lead with it: a withheld
/// grant (only the system settings help), then a login problem (only the
/// user's credentials help), then a busy provider (nothing to do: it heals
/// by itself, and the surfaces say when Aperio tries again, decision 272),
/// then everything else. Declared from least to most severe, so `Ord` is the
/// severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum RefreshCause {
    Other,
    Busy,
    Auth,
    Access,
}

/// What a failed refresh was, as recorded in `cache_sync_state.failure_kind`.
/// Decided from the error's kind and facts; `None` for every other failure,
/// whose row the text heuristic ([`is_auth_shaped`]) reads, as it reads an
/// older row recorded without a kind.
/// A busy provider's refusal wins over the kind of error that carries it
/// (decision 270): its text may hold "403" and must never read as a login
/// problem.
pub fn failure_kind(err: &cal_core::Error) -> Option<&'static str> {
    if err.is_provider_busy() {
        return Some(FAILURE_BUSY);
    }
    if err.refusal() == Some(cal_core::WriteRefusal::AccessNotGranted) {
        return Some(FAILURE_ACCESS);
    }
    (err.class() == cal_core::ErrorClass::Auth).then_some(FAILURE_AUTH)
}

const FAILURE_ACCESS: &str = "access";
const FAILURE_AUTH: &str = "auth";
/// The provider was busy (decision 270): it heals by itself.
const FAILURE_BUSY: &str = "busy";

/// How many asked ranges [`CacheStore::ask_uncovered`] keeps per container
/// and generation: one forgotten is asked once more, nothing worse.
const UNCOVERED_ASKS_KEPT: usize = 32;

/// The listing a container scope belongs to: an access failure blocks the
/// whole family, and the family's listing row is where that is recorded.
fn listing_of(scope: SyncScope) -> SyncScope {
    match scope {
        SyncScope::Calendars | SyncScope::Events => SyncScope::Calendars,
        SyncScope::TaskLists | SyncScope::Tasks | SyncScope::Sections => SyncScope::TaskLists,
        SyncScope::ContactLists | SyncScope::Contacts => SyncScope::ContactLists,
    }
}

/// The family of the account gate a scope's reads belong to.
pub(crate) fn family_of(scope: SyncScope) -> Family {
    match scope {
        SyncScope::Calendars | SyncScope::Events => Family::Calendars,
        SyncScope::TaskLists | SyncScope::Tasks | SyncScope::Sections => Family::Tasks,
        SyncScope::ContactLists | SyncScope::Contacts => Family::Contacts,
    }
}

/// The scopes of a family: its listing first.
fn scopes_of(family: Family) -> &'static [SyncScope] {
    match family {
        Family::Calendars => &[SyncScope::Calendars, SyncScope::Events],
        Family::Tasks => &[SyncScope::TaskLists, SyncScope::Tasks, SyncScope::Sections],
        Family::Contacts => &[SyncScope::ContactLists, SyncScope::Contacts],
    }
}

/// Consecutive failed refresh attempts a NON-auth (network) error must
/// reach before the error surface shows it. Confirms a real outage vs. a
/// one-off cold-start blip (whose next attempt succeeds and resets the
/// count) without any wall-clock window. Auth-shaped failures bypass this
/// (they never self-heal); a user-forced pass floors the count here so a
/// manual refresh's result shows at once.
const CONFIRM_THRESHOLD: i64 = 2;

/// The login-failure heuristic, in the core with its tests (`cal_core::is_auth_shaped`).
pub use cal_core::is_auth_shaped;

/// Outcome of an incremental sync the host hands to [`CacheStore`].
#[derive(Debug, Clone, Default)]
pub struct Delta<T> {
    /// Created or updated rows to upsert.
    pub changes: Vec<T>,
    /// Native ids to remove from the cache.
    pub deletions: Vec<String>,
    /// New opaque token to persist for the next round.
    pub new_token: Option<String>,
}

/// Deduplication guard for background refreshes (CACHE-1+). Keyed by an
/// opaque string like `"events:{account}:{calendar}"` so two concurrent
/// reads of the same container don't stack redundant network refreshes.
#[derive(Default)]
pub struct RefreshCoordinator {
    reads: std::sync::Mutex<Reads>,
    /// The changes that wait for the accounts that are read
    /// ([`refresh::CacheRefresher::set_operations`]).
    operations: std::sync::Mutex<Option<std::sync::Arc<Operations>>>,
}

#[derive(Default)]
struct Reads {
    running: HashMap<String, Running>,
    /// What was read of a container within [`READ_LATELY`], at which refresh generation.
    lately: HashMap<String, Vec<(tokio::time::Instant, u64, DateRange)>>,
}

/// A read that runs.
struct Running {
    /// The container's refresh generation when the claim was taken.
    generation: u64,
    range: DateRange,
    /// The ranges asked for meanwhile that it does not read, the last one asked for last.
    waiting: Vec<(DateRange, Again)>,
}

/// Asks for a range again, once the read that kept it from being read is over.
pub type Again = Box<dyn FnOnce(DateRange) + Send>;

/// How long a range counts as just read. What is told of one read makes the views read
/// again: two ranges so far apart that only one of them fits the snapshot would otherwise
/// push each other out of it at once, and again.
const READ_LATELY: std::time::Duration = std::time::Duration::from_secs(5);

/// The longest stretch waiting ranges that touch are read in at once.
const WAITING_AT_ONCE: chrono::Duration = chrono::Duration::days(400);

/// The longest stretch read in one with what was read just now: this year, the one before and
/// the one after, whichever of them comes first.
const LATELY_AT_ONCE: chrono::Duration = chrono::Duration::days(1200);

/// Ranges this close touch: a view ends its month a millisecond before the next begins.
const TOUCHING: chrono::Duration = chrono::Duration::seconds(1);

/// How many ranges wait at most. Whoever turned more pages has left the first of them.
const WAITING: usize = 3;

/// The right to read a container, until it is dropped. What had to wait for it is asked
/// for then.
#[must_use]
pub struct ReadClaim {
    coord: std::sync::Arc<RefreshCoordinator>,
    key: String,
    generation: u64,
    range: DateRange,
}

impl ReadClaim {
    /// What it was claimed for is read.
    pub fn done(&self) {
        let now = tokio::time::Instant::now();
        let mut reads = self.coord.reads();
        let lately = reads.lately.entry(self.key.clone()).or_default();
        lately.retain(|(at, ..)| now.duration_since(*at) < READ_LATELY);
        lately.push((now, self.generation, self.range));
    }
}

impl Drop for ReadClaim {
    fn drop(&mut self) {
        let waiting = {
            let mut reads = self.coord.reads();
            // A newer read took over, and with it what waits.
            if reads
                .running
                .get(&self.key)
                .is_none_or(|running| running.generation != self.generation)
            {
                return;
            }
            reads.running.remove(&self.key)
        };
        if std::thread::panicking() {
            return;
        }
        // What was asked for last is on the screen. The others wait for it in turn, and are
        // mostly read with it.
        let mut waiting = waiting.map(|running| running.waiting).unwrap_or_default();
        for (range, again) in waiting.pop().into_iter().chain(waiting) {
            again(range);
        }
    }
}

impl RefreshCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    fn reads(&self) -> std::sync::MutexGuard<'_, Reads> {
        self.reads.lock().expect("refresh coordinator poisoned")
    }

    /// Claim `key` for a refresh of `range` starting at container generation
    /// `generation`; `None` if one that runs already answers it.
    ///
    /// Deduplication is per GENERATION, not per key. A second refresh of a
    /// container nothing has changed is genuinely redundant and is refused —
    /// that is what stops two concurrent reads stacking network fetches. But a
    /// refresh requested AFTER the container was invalidated is not redundant
    /// at all: the running one was started before the change and its write
    /// will be discarded by the generation guard, so refusing the new one left
    /// the fresh data unfetched entirely.
    ///
    /// That is the "I created something and had to wait for it" shape: the
    /// create invalidates, the read that follows finds a claim already held,
    /// spawns nothing — and the change only surfaced when something unrelated
    /// (a warm pass, a navigation) happened to refresh later.
    ///
    /// Nor does one that runs answer for a range it does not read: that waits for it and is
    /// asked for `again` as it ends. Without that a month opened meanwhile stayed empty
    /// until something else read it.
    pub fn claim(
        self: &std::sync::Arc<Self>,
        key: &str,
        generation: u64,
        range: DateRange,
        again: Option<Again>,
    ) -> Option<ReadClaim> {
        let mut reads = self.reads();
        let waiting = match reads.running.get_mut(key) {
            Some(running) if running.generation >= generation => {
                let within = running.range.start <= range.start && running.range.end >= range.end;
                if let (false, Some(again)) = (within, again) {
                    wait(&mut running.waiting, range, again);
                }
                return None;
            }
            // What is running is already stale: what waits for it waits for this one.
            Some(running) => std::mem::take(&mut running.waiting),
            None => Vec::new(),
        };
        let running = Running {
            generation,
            range,
            waiting,
        };
        reads.running.insert(key.to_string(), running);
        Some(ReadClaim {
            coord: std::sync::Arc::clone(self),
            key: key.to_string(),
            generation,
            range,
        })
    }

    /// How much longer all of `range` counts as just read. `None` where it does not, or
    /// something changed the container since.
    pub(crate) fn read_lately(
        &self,
        key: &str,
        generation: u64,
        range: DateRange,
    ) -> Option<std::time::Duration> {
        let reads = self.reads();
        let lately = reads.lately.get(key)?.iter();
        let of_it = lately.filter(|(_, of, read)| {
            *of == generation && read.start <= range.start && read.end >= range.end
        });
        let left = of_it.filter_map(|(at, ..)| READ_LATELY.checked_sub(at.elapsed()));
        left.filter(|left| !left.is_zero()).max()
    }

    /// `range` in one with what was read of `key` just now, as far as [`LATELY_AT_ONCE`]
    /// allows. The snapshot holds one stretch: read alone, `range` would take the other from
    /// whoever went back to that.
    pub(crate) fn with_lately(&self, key: &str, range: DateRange) -> DateRange {
        let reads = self.reads();
        let lately = reads.lately.get(key).into_iter().flatten();
        let lately = lately.filter(|(at, ..)| at.elapsed() < READ_LATELY);
        lately.fold(range, |range, (_, _, read)| {
            let both = in_one(range, *read);
            match both.end - both.start <= LATELY_AT_ONCE {
                true => both,
                false => range,
            }
        })
    }

    pub(crate) fn set_operations(&self, operations: std::sync::Arc<Operations>) {
        *self
            .operations
            .lock()
            .expect("refresh coordinator poisoned") = Some(operations);
    }

    /// The changes that wait. `None` until the host has installed them.
    pub(crate) fn operations(&self) -> Option<std::sync::Arc<Operations>> {
        let installed = self.operations.lock();
        installed.expect("refresh coordinator poisoned").clone()
    }

    /// What was read may let something go that waits.
    pub(crate) fn look_at_what_waits(&self) {
        if let Some(operations) = self.operations() {
            operations.look_again();
        }
    }
}

/// The stretch that holds both.
fn in_one(one: DateRange, other: DateRange) -> DateRange {
    DateRange::new(one.start.min(other.start), one.end.max(other.end))
}

/// Let `range` wait, in one with those it touches: somebody who turns the pages meanwhile
/// asks for one month after the other.
fn wait(waiting: &mut Vec<(DateRange, Again)>, range: DateRange, again: Again) {
    let mut range = range;
    waiting.retain(|(other, _)| {
        let both = in_one(range, *other);
        let joins = other.start <= range.end + TOUCHING
            && range.start <= other.end + TOUCHING
            && both.end - both.start <= WAITING_AT_ONCE;
        if joins {
            range = both;
        }
        !joins
    });
    waiting.push((range, again));
    if waiting.len() > WAITING {
        drop(waiting.remove(0));
    }
}

/// What `HostEvent::CacheUpdated` carries. A background refresh
/// tells this after writing fresh data for one container so the
/// frontend can invalidate the matching view (stale-while-revalidate).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CacheUpdatedPayload {
    /// One of [`SyncScope::as_str`] — which kind of data changed.
    pub scope: String,
    pub account_id: String,
    /// Calendar / list id, or `""` for the account-wide listing scopes.
    pub container_id: String,
}

impl CacheStore {
    pub fn new(db: DbHandle) -> Self {
        Self {
            gates: AccountGates::new(db.clone()),
            db,
            refresh_generations: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashMap::new(),
            )),
            adapters_gone: std::sync::Arc::default(),
            event_proofs: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashMap::new(),
            )),
            busy_generations: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashMap::new(),
            )),
            gate_marks: std::sync::Arc::new(
                std::sync::Mutex::new(std::collections::HashSet::new()),
            ),
            uncovered_asks: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashMap::new(),
            )),
            counted_rounds: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashMap::new(),
            )),
            own_saves: Default::default(),
            person_lookups: std::sync::Arc::default(),
            address_turns: std::sync::Arc::default(),
        }
    }

    /// Current refresh generation for a container (0 when never invalidated). A
    /// background refresh captures this before its fetch; if it differs at
    /// write-time a local mutation invalidated the container mid-fetch, or the
    /// account got another adapter ([`Self::adapter_replaced`]), so the fetched
    /// snapshot is stale and the write must be dropped.
    ///
    /// Its upper half counts the adapters the account had before this one.
    pub fn refresh_generation(&self, account: &str, scope: SyncScope, container: &str) -> u64 {
        let adapters = self.adapters_gone(account) << ADAPTERS_FROM;
        let container = *self
            .refresh_generations
            .lock()
            .expect("cache refresh-generation poisoned")
            .get(&(account.to_string(), scope.as_str(), container.to_string()))
            .unwrap_or(&0);
        adapters | container
    }

    /// How many adapters the account had before the one it has now.
    fn adapters_gone(&self, account: &str) -> u64 {
        let gone = self.adapters_gone.lock().expect("cache adapters poisoned");
        gone.get(account).copied().unwrap_or_default()
    }

    /// The adapter of `account` is gone from the registry, or another one took its
    /// place: what it is still reading is not kept any more. Where that is for
    /// `another` server or user, nothing it brought stays either.
    pub(crate) fn adapter_replaced(&self, account: &str, another: bool) {
        *self
            .adapters_gone
            .lock()
            .expect("cache adapters poisoned")
            .entry(account.to_owned())
            .or_default() += 1;
        if another {
            if let Err(err) = self.prune_account(account) {
                tracing::warn!(account, %err, "what is cached of the account before could not be dropped");
            }
        }
    }

    /// Bump a container's refresh generation. Called from [`Self::invalidate`] so
    /// any in-flight background refresh of that container drops its (now stale)
    /// write rather than clobbering the invalidation.
    fn bump_refresh_generation(&self, account: &str, scope: SyncScope, container: &str) {
        *self
            .refresh_generations
            .lock()
            .expect("cache refresh-generation poisoned")
            .entry((account.to_string(), scope.as_str(), container.to_string()))
            .or_insert(0) += 1;
    }

    /// Whether every cached event of `calendar` was read from the provider
    /// AFTER this app's last write there — begun and ended — with no write in
    /// flight now (decision 106). Only then does a cached row stand for the
    /// copy an editor opened, rather than for one from before a save the user
    /// may be undoing.
    ///
    /// The proof is a MARK, compared when asked: `Self::event_proof_mark` as
    /// it stood when the last whole-calendar refresh began its fetch, against
    /// the mark now. The mark moves with every invalidation (the refresh
    /// generation) and with every event write's begin and end, however the
    /// write ends ([`crate::event_write::EventWriteTicket`]). So a refresh that
    /// fetched before or during a write proves nothing, whichever of the two
    /// reaches the database last; and a refresh can only write under the mark
    /// it began with ([`Self::replace_calendar_events_if_current`]), so an
    /// older one never lands after a newer one.
    pub fn events_proven(&self, account: &str, calendar: &str) -> bool {
        let generation = self.refresh_generation(account, SyncScope::Events, calendar);
        let proof = self
            .event_proofs
            .lock()
            .expect("cache event proof poisoned")
            .get(&(account.to_string(), calendar.to_string()))
            .copied()
            .unwrap_or_default();
        proof.writes_in_flight == 0 && proof.refreshed_from == Some((generation, proof.writes_seen))
    }

    /// The calendar's refresh generation and the event writes seen so far. A
    /// refresh takes it BEFORE its fetch and hands it to
    /// [`Self::mark_events_refreshed`] once it has written every row.
    pub(crate) fn event_proof_mark(&self, account: &str, calendar: &str) -> (u64, u64) {
        let generation = self.refresh_generation(account, SyncScope::Events, calendar);
        let writes = self
            .event_proofs
            .lock()
            .expect("cache event proof poisoned")
            .get(&(account.to_string(), calendar.to_string()))
            .map_or(0, |proof| proof.writes_seen);
        (generation, writes)
    }

    /// A refresh that began at `mark` has just written every event of
    /// `calendar` it knows of. Only for a refresh that re-read the whole
    /// calendar: a range, or a replace that carried rows it did not fetch,
    /// proves nothing about the rows it left alone.
    pub(crate) fn mark_events_refreshed(&self, account: &str, calendar: &str, mark: (u64, u64)) {
        self.event_proofs
            .lock()
            .expect("cache event proof poisoned")
            .entry((account.to_string(), calendar.to_string()))
            .or_default()
            .refreshed_from = Some(mark);
        self.own_saves_read(account, calendar, mark.1);
    }

    /// An event write in `calendar` begins: whatever a refresh has read so far
    /// may predate it. Counted in the proof's own mark, not in the refresh
    /// generation: a write that fails must not throw away a refresh that is
    /// running meanwhile, since nothing would start another one.
    pub(crate) fn begin_event_write(&self, account: &str, calendar: &str) {
        let mut proofs = self
            .event_proofs
            .lock()
            .expect("cache event proof poisoned");
        let proof = proofs
            .entry((account.to_string(), calendar.to_string()))
            .or_default();
        proof.writes_in_flight += 1;
    }

    /// The write begun by [`Self::begin_event_write`] has ended, whether or not
    /// it succeeded: a failure may still have reached the provider.
    pub(crate) fn end_event_write(&self, account: &str, calendar: &str) {
        let mut proofs = self
            .event_proofs
            .lock()
            .expect("cache event proof poisoned");
        let proof = proofs
            .entry((account.to_string(), calendar.to_string()))
            .or_default();
        proof.writes_seen += 1;
        proof.writes_in_flight = proof.writes_in_flight.saturating_sub(1);
    }

    // ── Events ───────────────────────────────────────────────────────

    /// Read cached events for `calendar` overlapping `range` (half-open).
    pub(crate) fn read_events(
        &self,
        account: &str,
        calendar: &str,
        range: DateRange,
    ) -> DbResult<Vec<Event>> {
        let start = ts(&range.start);
        let end = ts(&range.end);
        let events: Vec<Event> = self.db.with_read_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT payload FROM cache_events
                 WHERE account_id = ?1 AND calendar_id = ?2
                   AND start_utc < ?3 AND end_utc > ?4
                 ORDER BY start_utc",
            )?;
            let rows = stmt.query_map(params![account, calendar, end, start], |r| {
                r.get::<_, String>(0)
            })?;
            rows_to_structs(rows, "cache_events")
        })?;
        // Diagnostic: how many suppressing `::rid::` cancelled overrides came back
        // for this calendar+range. A deleted recurring occurrence only stays hidden
        // if its override is here; if this logs 0 overrides while the occurrence
        // still ghosts, the override was dropped upstream (sync/cache write), not in
        // the expander. Only logs when the result actually holds cancelled rows.
        let cancelled = events.iter().filter(|e| e.cancelled).count();
        if cancelled > 0 {
            let rid_overrides = events.iter().filter(|e| e.id.contains("::rid::")).count();
            debug!(
                calendar,
                total = events.len(),
                cancelled,
                rid_overrides,
                "read_events cache result"
            );
        }
        Ok(events)
    }

    /// Every cached event, in any account and calendar, whose iCalendar UID
    /// is `uid`: what a guest's answer from a reply file finds its meeting by
    /// (DESIGN-invitation-file.md, stage 6). Only what the cache holds — a
    /// meeting outside every window read so far is not found.
    pub(crate) fn read_events_by_uid(&self, uid: &str) -> DbResult<Vec<Event>> {
        self.db.with_read_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT payload FROM cache_events
                 WHERE json_extract(payload, '$.ical_uid') = ?1
                 ORDER BY start_utc",
            )?;
            let rows = stmt.query_map(params![uid], |r| r.get::<_, String>(0))?;
            rows_to_structs(rows, "cache_events")
        })
    }

    /// Cached rows for `calendar` whose provider-native id is in
    /// `natives` — used by the full-resync path to PRESERVE resources
    /// the adapter reported as `unfetched` (enumerated but unservable,
    /// e.g. CalDAV multiget skips): their rows would otherwise be
    /// dropped by the wholesale replace even though nothing suggests
    /// they were deleted.
    pub(crate) fn read_events_by_native(
        &self,
        account: &str,
        calendar: &str,
        natives: &[String],
    ) -> DbResult<Vec<Event>> {
        let mut out = Vec::new();
        self.db.with_read_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT payload FROM cache_events
                 WHERE account_id = ?1 AND calendar_id = ?2 AND native_id = ?3",
            )?;
            for native in natives {
                let rows = stmt.query_map(params![account, calendar, native], |r| {
                    r.get::<_, String>(0)
                })?;
                out.extend(rows_to_structs::<Event, _>(rows, "cache_events")?);
            }
            Ok::<(), DbError>(())
        })?;
        Ok(out)
    }

    /// Every account's currently-failing containers (rows whose latest
    /// refresh attempt recorded `last_error`), grouped per account with
    /// container names resolved from the cached listings. Powers the
    /// per-account error surface on both platforms. Cheap: errors are
    /// rare, the scan is one indexed SELECT plus a name lookup per hit.
    pub fn refresh_errors(&self) -> DbResult<Vec<AccountRefreshErrors>> {
        struct Row {
            account: String,
            scope: String,
            container: String,
            error: String,
            last_success: Option<String>,
            failures: i64,
            kind: Option<String>,
        }
        let rows: Vec<Row> = self.db.with_read_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT account_id, scope, container_id, last_error,
                        COALESCE(last_refreshed_at, last_success_at),
                        consecutive_failures, failure_kind
                 FROM cache_sync_state
                 WHERE last_error IS NOT NULL
                 ORDER BY account_id, scope, container_id",
            )?;
            let mapped = stmt.query_map([], |r| {
                Ok(Row {
                    account: r.get(0)?,
                    scope: r.get(1)?,
                    container: r.get(2)?,
                    error: r.get(3)?,
                    last_success: r.get(4)?,
                    failures: r.get(5)?,
                    kind: r.get(6)?,
                })
            })?;
            mapped.collect::<rusqlite::Result<Vec<_>>>()
        })?;
        // CONFIRM the failure before surfacing it. A non-auth (network)
        // failure shows only once it has recurred (>= CONFIRM_THRESHOLD
        // consecutive attempts) — a cold-start blip's next attempt clears
        // it, so it is never shown or announced. Auth-shaped failures
        // never self-heal, so they surface at the first attempt regardless
        // of the count. A user-forced pass floors the count at the
        // threshold (see `mark_error`), so a manual refresh's result shows
        // immediately.
        let auth = |r: &Row| match r.kind.as_deref() {
            Some(FAILURE_AUTH) => true,
            Some(_) => false,
            None => is_auth_shaped(&r.error),
        };
        let access = |r: &Row| r.kind.as_deref() == Some(FAILURE_ACCESS);
        // A family the OS withheld is one fact, said once: as its listing.
        // Its containers failed for the same reason, and listing each by
        // its id (the device's calendars and lists, 13 rows on Toni's
        // phone) said nothing more. Every container row of the family goes,
        // whatever its kind: one recorded before the block (before
        // migration 46, or another error before the grant was lost) is
        // never written again while the block holds, since nothing reads
        // the family, and would stay listed until access came back.
        let blocked: std::collections::HashSet<(String, String)> = rows
            .iter()
            .filter(|r| access(r) && r.container.is_empty())
            .map(|r| (r.account.clone(), r.scope.clone()))
            .collect();
        let rows: Vec<Row> = rows
            .into_iter()
            .filter(|r| r.failures >= CONFIRM_THRESHOLD || auth(r) || access(r))
            .filter(|r| {
                r.container.is_empty()
                    || !blocked.contains(&(r.account.clone(), listing_of_str(&r.scope).to_string()))
            })
            .collect();

        // Resolve container identity from the cached listings. `None`
        // means the row is ORPHANED: the listing authoritatively does
        // not contain this container (deleted server-side; the
        // sync-state row was re-created by a refresh against a stale
        // persisted selection) — surfacing it would be a permanent
        // unnamed warning the user can never clear. Authority means
        // either the listing has OTHER containers, or it is empty but
        // has succeeded at least once (last_refreshed_at set — its last
        // success returned the empty set). A cold listing keeps the row.
        // The name prefers the user's rename override — the name every
        // other surface shows — over the raw listing payload. Every
        // lookup degrades FAIL-OPEN (keep the row, name unknown): a
        // transient read error must dim the surface, never blank it,
        // and orphaning needs positive confirmation.
        let resolve = |scope: &str, account: &str, container: &str| -> Option<Option<String>> {
            if container.is_empty() {
                return Some(None);
            }
            let (table, kind, listing_scope) = match scope {
                "events" => ("cache_calendars", "calendar", "calendars"),
                "tasks" | "sections" => ("cache_task_lists", "task_list", "task_lists"),
                "contacts" => ("cache_contact_lists", "contact_list", "contact_lists"),
                _ => return Some(None),
            };
            self.db.with_read_conn(|c| {
                let payload: Option<String> = match c
                    .query_row(
                        &format!("SELECT payload FROM {table} WHERE account_id = ?1 AND id = ?2"),
                        params![account, container],
                        |r| r.get(0),
                    )
                    .optional()
                {
                    Ok(p) => p,
                    Err(_) => return Some(None),
                };
                if payload.is_none() {
                    let listed: i64 = match c.query_row(
                        &format!("SELECT COUNT(*) FROM {table} WHERE account_id = ?1"),
                        params![account],
                        |r| r.get(0),
                    ) {
                        Ok(n) => n,
                        Err(_) => return Some(None),
                    };
                    if listed > 0 {
                        return None;
                    }
                    let listing_succeeded = c
                        .query_row(
                            "SELECT 1 FROM cache_sync_state
                             WHERE account_id = ?1 AND scope = ?2 AND container_id = ''
                               AND last_refreshed_at IS NOT NULL",
                            params![account, listing_scope],
                            |r| r.get::<_, i64>(0),
                        )
                        .optional()
                        .ok()
                        .flatten()
                        .is_some();
                    if listing_succeeded {
                        return None;
                    }
                }
                let override_name: Option<String> = c
                    .query_row(
                        "SELECT name FROM container_name_overrides
                         WHERE container_id = ?1 AND kind = ?2",
                        params![container, kind],
                        |r| r.get(0),
                    )
                    .optional()
                    .ok()
                    .flatten();
                let name = override_name.or_else(|| {
                    payload
                        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                        .and_then(|v| v.get("name").and_then(|n| n.as_str().map(str::to_string)))
                });
                Some(name)
            })
        };

        let mut out: Vec<AccountRefreshErrors> = Vec::new();
        for row in rows {
            let Some(container_name) = resolve(&row.scope, &row.account, &row.container) else {
                continue;
            };
            let row_auth = auth(&row);
            let row_access = access(&row);
            let cause = if row_access {
                RefreshCause::Access
            } else if row_auth {
                RefreshCause::Auth
            } else if row.kind.as_deref() == Some(FAILURE_BUSY) {
                RefreshCause::Busy
            } else {
                RefreshCause::Other
            };
            let entry = ContainerRefreshError {
                container_name,
                scope: row.scope,
                container_id: row.container,
                error: row.error,
                last_success_at: row.last_success,
                cause,
            };
            match out.last_mut() {
                Some(acc) if acc.account_id == row.account => {
                    acc.cause = acc.cause.max(cause);
                    acc.errors.push(entry);
                }
                _ => out.push(AccountRefreshErrors {
                    account_id: row.account,
                    cause,
                    errors: vec![entry],
                }),
            }
        }
        Ok(out)
    }

    /// Every account's display name by id, from the read pool: the pass-end
    /// status names the accounts it could not update, and must not wait
    /// behind the writer to do so.
    pub fn account_names(&self) -> DbResult<HashMap<String, String>> {
        let names = self.db.with_read_conn(|c| {
            let mut stmt = c.prepare("SELECT id, display_name FROM accounts")?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.collect::<rusqlite::Result<HashMap<_, _>>>()
        })?;
        Ok(names)
    }

    /// Full-refresh write: replace the entire cached set for `calendar`
    /// with `events` and record `range` as the covered window. Keeps any
    /// existing delta token (a full fetch doesn't invalidate it).
    ///
    /// Returns whether the cached CONTENT actually changed. A refresh that
    /// re-fetches the identical set skips the row churn entirely (only the
    /// window/freshness bookkeeping is stamped) and reports `false`, so
    /// callers can suppress the `cache_updated` notification — a no-op
    /// warm pass must not trigger frontend reload waves.
    pub fn replace_calendar_events(
        &self,
        account: &str,
        calendar: &str,
        range: DateRange,
        events: &[Event],
    ) -> DbResult<bool> {
        Ok(self
            .replace_calendar_events_checked(account, calendar, range, events, None)?
            .unwrap_or(false))
    }

    /// [`Self::replace_calendar_events`] for a refresh whose fetch began at
    /// refresh generation `generation`: written only if nothing invalidated
    /// the calendar since, asked INSIDE the write transaction, under the
    /// database's writer lock. `Ok(None)` when it was not written. Asked only
    /// before the lock, a refresh that fetched before a save could pass the
    /// question, wait for the lock, and land after the save's invalidation —
    /// and after a newer refresh that already holds the save.
    pub fn replace_calendar_events_if_current(
        &self,
        account: &str,
        calendar: &str,
        range: DateRange,
        events: &[Event],
        generation: u64,
    ) -> DbResult<Option<bool>> {
        self.replace_calendar_events_checked(account, calendar, range, events, Some(generation))
    }

    fn replace_calendar_events_checked(
        &self,
        account: &str,
        calendar: &str,
        range: DateRange,
        events: &[Event],
        generation: Option<u64>,
    ) -> DbResult<Option<bool>> {
        let now = now_ts();
        let (ws, we) = (ts(&range.start), ts(&range.end));
        let mut incoming = HashMap::with_capacity(events.len());
        for ev in events {
            incoming.insert(ev.id.as_str(), to_json(ev, "cache_events")?);
        }
        self.db.with_tx(|tx| {
            if generation.is_some_and(|generation| {
                self.refresh_generation(account, SyncScope::Events, calendar) != generation
            }) {
                return Ok(None);
            }
            let unchanged = rows_match(
                tx,
                "SELECT id, payload FROM cache_events
                 WHERE account_id = ?1 AND calendar_id = ?2",
                params![account, calendar],
                &incoming,
            )?;
            // Even when the content is byte-identical, REWRITE the rows if
            // this container has no recorded freshness — that is the state a
            // cache-generation reset (or "Re-sync from scratch") leaves
            // behind, and those resets exist precisely to recompute what
            // insert_event derives from the payload (start_utc/end_utc via
            // the recurrence-reach logic). Skipping the write there would
            // freeze the OLD derived columns forever for rows whose payload
            // the provider still serves unchanged. The `unchanged` VALUE
            // (what the UI is told) still reflects content equality.
            let force_rewrite = unchanged && !has_freshness(tx, account, "events", calendar)?;
            if !unchanged || force_rewrite {
                tx.execute(
                    "DELETE FROM cache_events WHERE account_id = ?1 AND calendar_id = ?2",
                    params![account, calendar],
                )?;
                for ev in events {
                    insert_event(tx, account, calendar, ev, &now)?;
                }
            }
            tx.execute(
                "INSERT INTO cache_sync_state
                   (account_id, scope, container_id, window_start, window_end, last_refreshed_at, last_error)
                 VALUES (?1, 'events', ?2, ?3, ?4, ?5, NULL)
                 ON CONFLICT(account_id, scope, container_id) DO UPDATE SET
                   window_start = excluded.window_start,
                   window_end = excluded.window_end,
                   last_refreshed_at = excluded.last_refreshed_at,
                   last_error = NULL,
                   consecutive_failures = 0",
                params![account, calendar, ws, we, now],
            )?;
            Ok(Some(!unchanged))
        })
    }

    /// Range-scoped refresh write for adapters WITHOUT delta support
    /// (device EventKit, iCal): replace only the cached rows overlapping
    /// `range` with `events`, leaving rows outside untouched, and record
    /// the window as the UNION of the existing window and `range` when
    /// they overlap or touch (a disjoint fetch records just `range` — a
    /// union across a gap would claim coverage of dates never fetched).
    ///
    /// This is what lets a view-sized refresh on a no-delta adapter stay
    /// view-sized: a full replace would clobber the warm −3…+12-month
    /// cache down to the view, and always fetching wide instead costs a
    /// 15-month provider expansion on every stale read. Out-of-range
    /// provider-side deletions are reconciled by the warm pass's wide
    /// fetch. Returns whether cached content changed (see
    /// [`Self::replace_calendar_events`]), and `None` where the calendar
    /// changed since `generation` (see
    /// [`Self::replace_calendar_events_if_current`]).
    pub fn replace_calendar_events_in_range(
        &self,
        account: &str,
        calendar: &str,
        range: DateRange,
        events: &[Event],
        generation: u64,
    ) -> DbResult<Option<bool>> {
        let now = now_ts();
        let (rs, re) = (ts(&range.start), ts(&range.end));
        let mut incoming = HashMap::with_capacity(events.len());
        for ev in events {
            incoming.insert(ev.id.as_str(), to_json(ev, "cache_events")?);
        }
        self.db.with_tx(|tx| {
            if self.refresh_generation(account, SyncScope::Events, calendar) != generation {
                return Ok(None);
            }
            // A series reaches over months it has no date in: no read of such a month
            // names it, and its dates in the others still need it.
            let kept = heads_of_others(tx, (account, calendar), (&rs, &re))?;
            let kept: Vec<_> = kept
                .iter()
                .filter(|id| !incoming.contains_key(id.as_str()))
                .collect();
            let kept = serde_json::to_string(&kept).unwrap_or_default();
            // Compare against the rows the same half-open overlap query the
            // reader uses would return for `range`.
            let unchanged = rows_match(
                tx,
                "SELECT id, payload FROM cache_events
                 WHERE account_id = ?1 AND calendar_id = ?2
                   AND start_utc < ?3 AND end_utc > ?4
                   AND id NOT IN (SELECT value FROM json_each(?5))",
                params![account, calendar, re, rs, kept],
                &incoming,
            )?;
            let force_rewrite = unchanged && !has_freshness(tx, account, "events", calendar)?;
            if !unchanged || force_rewrite {
                tx.execute(
                    "DELETE FROM cache_events
                     WHERE account_id = ?1 AND calendar_id = ?2
                       AND start_utc < ?3 AND end_utc > ?4
                       AND id NOT IN (SELECT value FROM json_each(?5))",
                    params![account, calendar, re, rs, kept],
                )?;
                for ev in events {
                    insert_event(tx, account, calendar, ev, &now)?;
                }
            }
            // Window union (or plain `range` when there is no existing /
            // an entirely disjoint window).
            let existing: Option<(Option<String>, Option<String>)> = tx
                .query_row(
                    "SELECT window_start, window_end FROM cache_sync_state
                     WHERE account_id = ?1 AND scope = 'events' AND container_id = ?2",
                    params![account, calendar],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (ws, we) = match existing {
                Some((Some(ews), Some(ewe))) if ews <= re && ewe >= rs => {
                    (ews.min(rs.clone()), ewe.max(re.clone()))
                }
                _ => (rs.clone(), re.clone()),
            };
            tx.execute(
                "INSERT INTO cache_sync_state
                   (account_id, scope, container_id, window_start, window_end, last_refreshed_at, last_error)
                 VALUES (?1, 'events', ?2, ?3, ?4, ?5, NULL)
                 ON CONFLICT(account_id, scope, container_id) DO UPDATE SET
                   window_start = excluded.window_start,
                   window_end = excluded.window_end,
                   last_refreshed_at = excluded.last_refreshed_at,
                   last_error = NULL,
                   consecutive_failures = 0",
                params![account, calendar, ws, we, now],
            )?;
            Ok(Some(!unchanged))
        })
    }

    /// Incremental write: upsert `delta.changes`, remove
    /// `delta.deletions`, persist the new token. Window is untouched.
    ///
    /// Returns whether cached content changed: `false` for the routine
    /// empty delta (token advanced, nothing else — the dominant no-op a
    /// steady-state warm pass produces) and for deletions that matched no
    /// cached row; the token/freshness bookkeeping is stamped either way.
    pub fn apply_events_delta(
        &self,
        account: &str,
        calendar: &str,
        delta: &Delta<Event>,
    ) -> DbResult<bool> {
        Ok(self
            .apply_events_delta_checked(account, calendar, delta, None)?
            .unwrap_or(false))
    }

    /// [`Self::apply_events_delta`] for a refresh whose fetch began at refresh
    /// generation `generation`, under the same rule as
    /// [`Self::replace_calendar_events_if_current`]. `Ok(None)` when it was not
    /// written, token included.
    pub fn apply_events_delta_if_current(
        &self,
        account: &str,
        calendar: &str,
        delta: &Delta<Event>,
        generation: u64,
    ) -> DbResult<Option<bool>> {
        self.apply_events_delta_checked(account, calendar, delta, Some(generation))
    }

    fn apply_events_delta_checked(
        &self,
        account: &str,
        calendar: &str,
        delta: &Delta<Event>,
        generation: Option<u64>,
    ) -> DbResult<Option<bool>> {
        let now = now_ts();
        self.db.with_tx(|tx| {
            if generation.is_some_and(|generation| {
                self.refresh_generation(account, SyncScope::Events, calendar) != generation
            }) {
                return Ok(None);
            }
            let mut changed = !delta.changes.is_empty();
            // Clear the native group of every incoming change BEFORE
            // upserting. An updated provider resource keeps its native id
            // but can mint a different composite cal-core id — EWS rotates
            // the ChangeKey embedded in the id on every edit — so a plain
            // upsert-by-id would leave the stale pre-update row behind as a
            // duplicate. Purging the whole native group first also drops
            // occurrence overrides a recurring master no longer carries
            // (their cal-core id is derived from the master's native id, so
            // they share the group). The fresh `changes` for that resource
            // — master plus its current overrides — are re-inserted below.
            let mut purged: std::collections::HashSet<&str> = std::collections::HashSet::new();
            for ev in &delta.changes {
                let native = native_id(&ev.id);
                if purged.insert(native) {
                    tx.execute(
                        "DELETE FROM cache_events
                         WHERE account_id = ?1 AND calendar_id = ?2 AND native_id = ?3",
                        params![account, calendar, native],
                    )?;
                }
            }
            for ev in &delta.changes {
                insert_event(tx, account, calendar, ev, &now)?;
            }
            for native in &delta.deletions {
                // A delta deletion carries the provider-native id, not
                // the composite cal-core id — match on `native_id`. This
                // also fans out correctly when several cached rows share
                // one native resource (e.g. a recurring master's
                // occurrences).
                let deleted = tx.execute(
                    "DELETE FROM cache_events
                     WHERE account_id = ?1 AND calendar_id = ?2 AND native_id = ?3",
                    params![account, calendar, native],
                )?;
                changed |= deleted > 0;
            }
            tx.execute(
                "INSERT INTO cache_sync_state
                   (account_id, scope, container_id, sync_token, last_refreshed_at, last_error)
                 VALUES (?1, 'events', ?2, ?3, ?4, NULL)
                 ON CONFLICT(account_id, scope, container_id) DO UPDATE SET
                   sync_token = excluded.sync_token,
                   last_refreshed_at = excluded.last_refreshed_at,
                   last_error = NULL,
                   consecutive_failures = 0",
                params![account, calendar, delta.new_token, now],
            )?;
            Ok(Some(changed))
        })
    }

    // ── Tasks ────────────────────────────────────────────────────────

    /// The rows as the provider had them: what a write is compared with. What
    /// is shown is [`Self::shown_tasks`].
    pub(crate) fn read_tasks(&self, account: &str, list: &str) -> DbResult<Vec<Task>> {
        self.read_by_list("cache_tasks", account, list)
    }

    /// The tasks of a list as they are shown: the provider's rows with the
    /// changes that wait laid over them ([`crate::operations`]), and with the reminders
    /// only Aperio has ([`crate::task_reminders`]). All is read
    /// at one moment, so a change that arrives meanwhile shows either way.
    pub(crate) fn shown_tasks(&self, account: &str, list: &str) -> DbResult<Vec<Task>> {
        self.db.with_read_conn(|c| {
            let tx = c.unchecked_transaction()?;
            let rows = task_rows(&tx, account, list)?;
            let shown = WaitingChanges::of(&tx, account, list)?.laid_over(rows);
            let kept = Kept::of(&tx, list)?;
            Ok(shown.into_iter().map(|row| kept.laid_over(row)).collect())
        })
    }

    /// The contacts of a book as they are shown, as [`Self::shown_tasks`].
    pub(crate) fn shown_contacts(&self, account: &str, list: &str) -> DbResult<Vec<Contact>> {
        self.db.with_read_conn(|c| {
            let tx = c.unchecked_transaction()?;
            let rows = contact_rows(&tx, account, list)?;
            Ok(WaitingChanges::of(&tx, account, list)?.laid_over(rows))
        })
    }

    /// `rows`, contacts of any book of the account their provider found a moment
    /// ago, as they are shown. As they came where the changes that wait cannot be
    /// read.
    pub(crate) fn shown_over_found(&self, account: &str, rows: Vec<Contact>) -> Vec<Contact> {
        let mut books: HashMap<String, Option<WaitingChanges<Contact>>> = HashMap::new();
        let lay = |row: Contact| {
            let waiting = books.entry(row.list_id.clone()).or_insert_with(|| {
                let waiting = |c: &Connection| WaitingChanges::of(c, account, &row.list_id);
                let waiting = self.db.with_read_conn(waiting);
                let unread =
                    |err| tracing::warn!(account, %err, "the changes that wait could not be read");
                waiting.map_err(unread).ok()
            });
            match waiting {
                // It is not shown beside the copy that waits to take its place.
                Some(waiting) if waiting.gives_way(&row.id) => None,
                Some(waiting) => Some(waiting.laid_over_one(row)),
                None => Some(row),
            }
        };
        rows.into_iter().filter_map(lay).collect()
    }

    /// `rows`, read from the provider a moment ago, as they are shown. As they
    /// came where the changes that wait cannot be read.
    pub(crate) fn shown_over(&self, account: &str, list: &str, rows: Vec<Task>) -> Vec<Task> {
        let laid = self.db.with_read_conn(|c| {
            let waiting = WaitingChanges::of(c, account, list)?;
            DbResult::Ok((waiting, Kept::of(c, list)?))
        });
        match laid {
            Ok((waiting, kept)) => {
                let rows = waiting.laid_over(rows).into_iter();
                rows.map(|row| kept.laid_over(row)).collect()
            }
            Err(err) => {
                tracing::warn!(account, %err, "the changes that wait could not be read");
                rows
            }
        }
    }

    pub fn replace_list_tasks(&self, account: &str, list: &str, tasks: &[Task]) -> DbResult<bool> {
        self.replace_by_list("cache_tasks", SyncScope::Tasks, account, list, tasks, |t| {
            t.id.as_str()
        })
    }

    /// [`Self::replace_list_tasks`] for a read that began at refresh generation
    /// `generation`, asked inside the transaction as
    /// [`Self::replace_sections_if_current`] asks: a read from before a change
    /// landed must not bring the old task back. `Ok(None)` when it was not
    /// written.
    pub fn replace_list_tasks_if_current(
        &self,
        account: &str,
        list: &str,
        tasks: &[Task],
        generation: u64,
    ) -> DbResult<Option<bool>> {
        self.replace_by_list_checked(
            "cache_tasks",
            SyncScope::Tasks,
            account,
            list,
            tasks,
            |t| t.id.as_str(),
            Some(generation),
        )
    }

    /// A delta that began at refresh generation `generation`, on the same terms
    /// as [`Self::replace_list_tasks_if_current`].
    pub fn apply_tasks_delta_if_current(
        &self,
        account: &str,
        list: &str,
        delta: &Delta<Task>,
        generation: u64,
    ) -> DbResult<Option<bool>> {
        self.apply_by_list_delta(
            "cache_tasks",
            SyncScope::Tasks,
            account,
            list,
            delta,
            |t| t.id.as_str(),
            Some(generation),
        )
    }

    /// Change what the store holds of a list's tasks, in one transaction, and
    /// mark the list stale with it. A refresh whose read began before that finds
    /// the generation moved, whichever of the two gets the writer first.
    pub(crate) fn changing_tasks<R>(
        &self,
        account: &str,
        list: &str,
        change: impl FnOnce(&Connection) -> DbResult<R>,
    ) -> DbResult<R> {
        self.changing(SyncScope::Tasks, account, list, change)
    }

    /// [`Self::changing_tasks`] for what a container holds of any `scope`.
    pub(crate) fn changing<R>(
        &self,
        scope: SyncScope,
        account: &str,
        list: &str,
        change: impl FnOnce(&Connection) -> DbResult<R>,
    ) -> DbResult<R> {
        self.db.with_immediate_tx(|tx| {
            let out = change(tx)?;
            self.bump_refresh_generation(account, scope, list);
            mark_stale(tx, account, scope, list)?;
            Ok(out)
        })
    }

    // ── Sections ─────────────────────────────────────────────────────
    // A task list's sections are per-container like its tasks, but have no
    // provider delta path (`TasksFeature::list_sections` returns the full
    // set), so only the full-replace + read are cached — no delta apply.

    pub(crate) fn read_sections(&self, account: &str, list: &str) -> DbResult<Vec<Section>> {
        self.read_by_list("cache_sections", account, list)
    }

    pub fn replace_sections(
        &self,
        account: &str,
        list: &str,
        sections: &[Section],
    ) -> DbResult<bool> {
        self.replace_by_list(
            "cache_sections",
            SyncScope::Sections,
            account,
            list,
            sections,
            |s| s.id.as_str(),
        )
    }

    /// [`Self::replace_sections`] for a read that began at refresh
    /// generation `generation`: written only if no write of this app changed
    /// the list since, asked inside the write transaction, under the
    /// database's writer lock (as [`Self::replace_calendar_events_if_current`]
    /// asks). `Ok(None)` when it was not written. Asked only before the lock,
    /// a read from before a section write could pass the question and land
    /// over the row the write kept (review round 2 of #345).
    pub fn replace_sections_if_current(
        &self,
        account: &str,
        list: &str,
        sections: &[Section],
        generation: u64,
    ) -> DbResult<Option<bool>> {
        self.replace_by_list_checked(
            "cache_sections",
            SyncScope::Sections,
            account,
            list,
            sections,
            |s| s.id.as_str(),
            Some(generation),
        )
    }

    /// A section this app created or renamed at the provider, written
    /// through to the list's snapshot, which is marked stale first: a read
    /// the gate holds afterwards, even after a restart, serves the section as
    /// written, not as it was (decision 277, review rounds 1 and 2 of #345),
    /// and a read already under way cannot land over it
    /// ([`Self::replace_sections_if_current`]). A list never read keeps it too:
    /// it is shown, and why the others are missing is said beside it
    /// ([`crate::reads::ReadHost::listed_sections`]).
    pub fn write_through_section(
        &self,
        account: &str,
        list: &str,
        section: &Section,
    ) -> DbResult<()> {
        self.invalidate(account, SyncScope::Sections, list)?;
        self.upsert_by_list("cache_sections", account, list, section, &section.id)
    }

    /// Delete-side twin of [`Self::write_through_section`]: the row goes, so
    /// a read the gate holds cannot bring the section back.
    pub fn write_through_section_removal(
        &self,
        account: &str,
        list: &str,
        id: &str,
        takes_tasks: bool,
    ) -> DbResult<()> {
        self.invalidate(account, SyncScope::Sections, list)?;
        self.invalidate(account, SyncScope::Tasks, list)?;
        self.remove_by_list("cache_sections", account, list, id)?;
        if !takes_tasks {
            return Ok(());
        }
        let tasks: Vec<Task> = self.read_by_list("cache_tasks", account, list)?;
        let mut going: std::collections::HashSet<&str> = std::collections::HashSet::new();
        loop {
            let goes = |task: &&Task| {
                let is_below = task
                    .parent_id
                    .as_deref()
                    .is_some_and(|above| going.contains(above));
                let is_in_it = task.section_id.as_deref() == Some(id);
                (is_in_it || is_below) && !going.contains(&*task.id)
            };
            let more: Vec<&str> = tasks.iter().filter(goes).map(|task| &*task.id).collect();
            if more.is_empty() {
                break;
            }
            going.extend(more);
        }
        for task in going {
            self.remove_by_list("cache_tasks", account, list, task)?;
        }
        Ok(())
    }

    // ── Contacts ─────────────────────────────────────────────────────

    /// The rows as the provider had them: what a write is compared with. What
    /// is shown is [`Self::shown_contacts`].
    pub(crate) fn read_contacts(&self, account: &str, list: &str) -> DbResult<Vec<Contact>> {
        self.read_by_list("cache_contacts", account, list)
    }

    pub fn replace_list_contacts(
        &self,
        account: &str,
        list: &str,
        contacts: &[Contact],
    ) -> DbResult<bool> {
        self.replace_by_list(
            "cache_contacts",
            SyncScope::Contacts,
            account,
            list,
            contacts,
            |c| c.id.as_str(),
        )
    }

    /// [`Self::replace_list_contacts`] on the terms of
    /// [`Self::replace_list_tasks_if_current`].
    pub fn replace_list_contacts_if_current(
        &self,
        account: &str,
        list: &str,
        contacts: &[Contact],
        generation: u64,
    ) -> DbResult<Option<bool>> {
        self.replace_by_list_checked(
            "cache_contacts",
            SyncScope::Contacts,
            account,
            list,
            contacts,
            |c| c.id.as_str(),
            Some(generation),
        )
    }

    /// A delta that began at refresh generation `generation`, on the same terms.
    pub fn apply_contacts_delta_if_current(
        &self,
        account: &str,
        list: &str,
        delta: &Delta<Contact>,
        generation: u64,
    ) -> DbResult<Option<bool>> {
        self.apply_by_list_delta(
            "cache_contacts",
            SyncScope::Contacts,
            account,
            list,
            delta,
            |c| c.id.as_str(),
            Some(generation),
        )
    }

    // ── Container listings ───────────────────────────────────────────

    pub(crate) fn read_calendars(&self, account: &str) -> DbResult<Vec<Calendar>> {
        self.read_listing("cache_calendars", account)
    }

    pub fn replace_calendars(&self, account: &str, calendars: &[Calendar]) -> DbResult<bool> {
        let listing = Listing::of(ContainerKind::Calendar);
        self.replace_listing(&listing, account, calendars, |c| c.id.as_str(), None)
    }

    /// [`Self::replace_calendars`] for a listing asked for at refresh generation
    /// `generation`. `false` also where this app created, renamed or deleted one since: the
    /// read that follows brings the listing, and this one would take the change back. Asked
    /// inside the transaction, as [`Self::replace_sections_if_current`] asks.
    pub fn replace_calendars_if_current(
        &self,
        account: &str,
        calendars: &[Calendar],
        generation: u64,
    ) -> DbResult<bool> {
        let listing = Listing::of(ContainerKind::Calendar);
        let is_for = Some(generation);
        self.replace_listing(&listing, account, calendars, |c| c.id.as_str(), is_for)
    }

    pub(crate) fn read_task_lists(&self, account: &str) -> DbResult<Vec<TaskList>> {
        self.read_listing("cache_task_lists", account)
    }

    pub fn replace_task_lists(&self, account: &str, lists: &[TaskList]) -> DbResult<bool> {
        let listing = Listing::of(ContainerKind::TaskList);
        self.replace_listing(&listing, account, lists, |l| l.id.as_str(), None)
    }

    /// [`Self::replace_calendars_if_current`] for the task lists.
    pub fn replace_task_lists_if_current(
        &self,
        account: &str,
        lists: &[TaskList],
        generation: u64,
    ) -> DbResult<bool> {
        let listing = Listing::of(ContainerKind::TaskList);
        let is_for = Some(generation);
        self.replace_listing(&listing, account, lists, |l| l.id.as_str(), is_for)
    }

    pub(crate) fn read_contact_lists(&self, account: &str) -> DbResult<Vec<ContactList>> {
        self.read_listing("cache_contact_lists", account)
    }

    #[cfg(test)]
    pub fn replace_contact_lists(&self, account: &str, lists: &[ContactList]) -> DbResult<bool> {
        let listing = Listing::of(ContainerKind::ContactList);
        self.replace_listing(&listing, account, lists, |l| l.id.as_str(), None)
    }

    /// [`Self::replace_calendars_if_current`] for the address books.
    pub fn replace_contact_lists_if_current(
        &self,
        account: &str,
        lists: &[ContactList],
        generation: u64,
    ) -> DbResult<bool> {
        let listing = Listing::of(ContainerKind::ContactList);
        let is_for = Some(generation);
        self.replace_listing(&listing, account, lists, |l| l.id.as_str(), is_for)
    }

    // What this app wrote about a container itself at its provider shows at once, also
    // while a read of the listing is held (decision 277). The listing is marked stale
    // first, so that a read already under way cannot land over it.

    /// A task list was created.
    pub fn write_through_task_list(&self, account: &str, list: &TaskList) -> DbResult<()> {
        let Listing { table, scope, .. } = Listing::of(ContainerKind::TaskList);
        let json = to_json(list, table)?;
        self.invalidate(account, scope, "")?;
        let put = format!(
            "INSERT INTO {table} (account_id, id, payload, cached_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account_id, id) DO UPDATE SET
               payload = excluded.payload, cached_at = excluded.cached_at"
        );
        self.db.with_conn(|c| {
            c.execute(&put, params![account, list.id, json, now_ts()])?;
            Ok(())
        })
    }

    /// The container `id` is called `name`.
    pub fn write_through_name(
        &self,
        account: &str,
        kind: ContainerKind,
        id: &str,
        name: &str,
    ) -> DbResult<()> {
        let listing = Listing::of(kind);
        let name = name.to_owned();
        match kind {
            ContainerKind::Calendar => {
                self.change_listed(&listing, account, id, |it: &mut Calendar| it.name = name)
            }
            ContainerKind::TaskList => {
                self.change_listed(&listing, account, id, |it: &mut TaskList| it.name = name)
            }
            ContainerKind::ContactList => {
                self.change_listed(&listing, account, id, |it: &mut ContactList| {
                    it.name = name;
                    it.name_key = None;
                })
            }
        }
    }

    /// Containers are gone, with all they held.
    pub fn write_through_removal(
        &self,
        account: &str,
        kind: ContainerKind,
        ids: &[&str],
    ) -> DbResult<()> {
        let listing = Listing::of(kind);
        self.invalidate(account, listing.scope, "")?;
        for id in ids {
            for (_, _, scope) in listing.children {
                self.invalidate(account, *scope, id)?;
            }
        }
        let own = [(listing.table, "id")].into_iter();
        let held = listing.children.iter().map(|(table, fk, _)| (*table, *fk));
        let tables: Vec<_> = own.chain(held).collect();
        self.db.with_tx(|tx| {
            for (table, column) in tables {
                let gone = format!("DELETE FROM {table} WHERE account_id = ?1 AND {column} = ?2");
                for id in ids {
                    tx.execute(&gone, params![account, id])?;
                }
            }
            Ok(())
        })
    }

    /// Change one row of a listing, where the listing has it.
    fn change_listed<T: Serialize + DeserializeOwned>(
        &self,
        listing: &Listing,
        account: &str,
        id: &str,
        change: impl FnOnce(&mut T),
    ) -> DbResult<()> {
        let table = listing.table;
        self.invalidate(account, listing.scope, "")?;
        let find = format!("SELECT payload FROM {table} WHERE account_id = ?1 AND id = ?2");
        let put = format!("UPDATE {table} SET payload = ?3 WHERE account_id = ?1 AND id = ?2");
        self.db.with_tx(|tx| {
            let listed: Option<T> = {
                let mut stmt = tx.prepare(&find)?;
                let rows = stmt.query_map(params![account, id], |r| r.get::<_, String>(0))?;
                rows_to_structs(rows, table)?.pop()
            };
            if let Some(mut listed) = listed {
                change(&mut listed);
                tx.execute(&put, params![account, id, to_json(&listed, table)?])?;
            }
            Ok(())
        })
    }

    // ── Single rows ──────────────────────────────────────────────────
    // Reading one cached event by its id, and writing a change through
    // (a saved series, one task) after an aperio-side mutation succeeds
    // against an external provider, so the snapshot reflects it at once
    // instead of showing stale data until the next background refresh.

    /// [`contact_row`] on a reader of its own.
    pub(crate) fn read_contact(
        &self,
        account: &str,
        list: &str,
        id: &str,
    ) -> DbResult<Option<Contact>> {
        self.db
            .with_read_conn(|c| contact_row(c, account, list, id))
    }

    /// The cached row of one event, by its id, if the cache holds it.
    ///
    /// An EWS id carries the item's ChangeKey (`S:item|ck`, an override the
    /// master's), and Exchange changes that key with every change on the
    /// server; the cache follows (see [`Self::apply_events_delta`]). An editor
    /// opened before such a change still holds the old id. So when the exact
    /// id is missing, the one row of the same native item and the same
    /// occurrence slot counts: the same id without its ChangeKey.
    pub(crate) fn read_event(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
    ) -> DbResult<Option<Event>> {
        let events: Vec<Event> = self.db.with_read_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT payload FROM cache_events
                 WHERE account_id = ?1 AND calendar_id = ?2 AND id = ?3",
            )?;
            let rows = stmt.query_map(params![account, calendar, id], |r| r.get::<_, String>(0))?;
            rows_to_structs(rows, "cache_events")
        })?;
        if let Some(event) = events.into_iter().next() {
            return Ok(Some(event));
        }
        let wanted = without_change_key(id);
        let mut same = self
            .read_events_by_native(account, calendar, &[native_id(id).to_string()])?
            .into_iter()
            .filter(|ev| without_change_key(&ev.id) == wanted);
        Ok(match (same.next(), same.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        })
    }

    /// The row `id` names among `rows`, a calendar's cached events as a
    /// by-id lookup read them (colours resolved): the exact id, or else the
    /// row [`Self::read_event`] resolves — the one of the same item whose id
    /// differs only by the version a provider folds into it (Exchange's
    /// ChangeKey).
    ///
    /// An editor, a group dialog or a meeting command still holding the id
    /// from before a save or a refresh re-minted it finds its event: a saved
    /// event takes the place of the old row at once
    /// ([`event_rows::put_event`]), so an exact match alone
    /// found nothing, and "remove meeting" right after "create meeting"
    /// deleted the meeting but left its link in the event (review of the
    /// group fix, 2026-11-28).
    pub(crate) fn pick_event(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
        rows: Vec<Event>,
    ) -> Option<Event> {
        if let Some(at) = rows.iter().position(|ev| ev.id == id) {
            return rows.into_iter().nth(at);
        }
        let resolved = match self.read_event(account, calendar, id) {
            Ok(found) => found?,
            Err(err) => {
                tracing::warn!(?err, "reading a cached event by its id failed");
                return None;
            }
        };
        let resolved_id = resolved.id.clone();
        rows.into_iter()
            .find(|ev| ev.id == resolved_id)
            .or(Some(resolved))
    }

    fn upsert_by_list<T: Serialize>(
        &self,
        table: &str,
        account: &str,
        list: &str,
        item: &T,
        id: &str,
    ) -> DbResult<()> {
        let now = now_ts();
        let json = to_json(item, table)?;
        let sql = format!(
            "INSERT INTO {table} (account_id, list_id, id, native_id, payload, cached_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(account_id, list_id, id) DO UPDATE SET
               native_id = excluded.native_id,
               payload = excluded.payload, cached_at = excluded.cached_at"
        );
        self.db.with_conn(|c| {
            c.execute(&sql, params![account, list, id, native_id(id), json, now])?;
            Ok(())
        })
    }

    fn remove_by_list(&self, table: &str, account: &str, list: &str, id: &str) -> DbResult<()> {
        let sql = format!("DELETE FROM {table} WHERE account_id = ?1 AND list_id = ?2 AND id = ?3");
        self.db.with_conn(|c| {
            c.execute(&sql, params![account, list, id])?;
            Ok(())
        })
    }

    // ── Sync state ───────────────────────────────────────────────────

    pub fn get_sync_state(
        &self,
        account: &str,
        scope: SyncScope,
        container: &str,
    ) -> DbResult<Option<SyncState>> {
        self.db.with_read_conn(|c| {
            c.query_row(
                "SELECT sync_token, window_start, window_end, last_refreshed_at, last_error
                   FROM cache_sync_state
                  WHERE account_id = ?1 AND scope = ?2 AND container_id = ?3",
                params![account, scope.as_str(), container],
                |r| {
                    Ok(SyncState {
                        sync_token: r.get(0)?,
                        window_start: opt_ts(r.get::<_, Option<String>>(1)?)?,
                        window_end: opt_ts(r.get::<_, Option<String>>(2)?)?,
                        last_refreshed_at: opt_ts(r.get::<_, Option<String>>(3)?)?,
                        last_error: r.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(DbError::from)
        })
    }

    /// Whether a refresh ever landed for a container: its rows are a read
    /// of the provider, even where an invalidate has marked them stale since
    /// (it moves `last_refreshed_at` into `last_success_at`). A container
    /// never read has no rows to serve while a wait the provider named holds
    /// its account (stage 1b-1b-5).
    pub fn ever_loaded(&self, account: &str, scope: SyncScope, container: &str) -> DbResult<bool> {
        self.db.with_read_conn(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM cache_sync_state
                  WHERE account_id = ?1 AND scope = ?2 AND container_id = ?3
                    AND (last_refreshed_at IS NOT NULL OR last_success_at IS NOT NULL)",
                params![account, scope.as_str(), container],
                |r| r.get::<_, i64>(0),
            )
            .map(|rows| rows > 0)
            .map_err(DbError::from)
        })
    }

    /// Persist a delta token + freshness for a container without touching
    /// its cached rows or event window. Used by the full-resync branch of
    /// a delta refresh (the rows were just replaced; this records the
    /// fresh token to continue incrementally next round).
    pub fn set_token(
        &self,
        account: &str,
        scope: SyncScope,
        container: &str,
        token: Option<&str>,
    ) -> DbResult<()> {
        let now = now_ts();
        self.db.with_conn(|c| {
            c.execute(
                "INSERT INTO cache_sync_state
                   (account_id, scope, container_id, sync_token, last_refreshed_at, last_error)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL)
                 ON CONFLICT(account_id, scope, container_id) DO UPDATE SET
                   sync_token = excluded.sync_token,
                   last_refreshed_at = excluded.last_refreshed_at,
                   last_error = NULL,
                   consecutive_failures = 0",
                params![account, scope.as_str(), container, token, now],
            )?;
            Ok(())
        })
    }

    /// Force the next read of a container to go cold (re-fetch from the
    /// provider) by clearing the freshness markers: `last_refreshed_at`
    /// (gates tasks/contacts/listings) and the event window (gates
    /// events). The cached rows themselves stay as an offline fallback.
    /// Used after an aperio-side mutation whose exact row delta is
    /// awkward to apply surgically (e.g. a cross-container move).
    pub fn invalidate(&self, account: &str, scope: SyncScope, container: &str) -> DbResult<()> {
        // Bump the generation first so any refresh whose fetch is already in
        // flight sees the change and drops its now-stale write (rather than
        // re-freshening the cache over the invalidation we're about to make).
        self.bump_refresh_generation(account, scope, container);
        self.db
            .with_conn(|c| mark_stale(c, account, scope, container))
    }

    /// [`Self::invalidate`] after an event was CREATED in `calendar`, keeping
    /// what decision 106 proved about the rows already there.
    ///
    /// A create adds a row and changes none the cache holds, so a calendar
    /// whose rows were read from the provider after this app's last write
    /// stays proven for them. Dropping the proof made the next update of an
    /// existing event there write every field it carries, not only the ones it
    /// changed: splitting a series creates the new series first and truncates
    /// the old one right after (decision 136), and on Exchange that truncate
    /// then wrote this device's copy back over a change another device had
    /// made. The invalidation itself still happens — the next read must fetch
    /// the new row, and a refresh in flight must not land over it. The proof
    /// survives only if no other write of this app in the calendar began or
    /// ended meanwhile.
    pub fn invalidate_after_create(&self, account: &str, calendar: &str) -> DbResult<()> {
        let key = (account.to_string(), calendar.to_string());
        let proven_with = {
            let generation = self.refresh_generation(account, SyncScope::Events, calendar);
            self.event_proofs
                .lock()
                .expect("cache event proof poisoned")
                .get(&key)
                .copied()
                .filter(|proof| {
                    proof.writes_in_flight == 0
                        && proof.refreshed_from == Some((generation, proof.writes_seen))
                })
                .map(|proof| proof.writes_seen)
        };
        self.invalidate(account, SyncScope::Events, calendar)?;
        if let Some(writes) = proven_with {
            let generation = self.refresh_generation(account, SyncScope::Events, calendar);
            let mut proofs = self
                .event_proofs
                .lock()
                .expect("cache event proof poisoned");
            let proof = proofs.entry(key).or_default();
            if proof.writes_seen == writes && proof.writes_in_flight == 0 {
                proof.refreshed_from = Some((generation, writes));
            }
        }
        Ok(())
    }

    /// Force a FULL cold re-sync of EVERY container owned by `account` —
    /// across all scopes (events, tasks, contacts + their listings): clear the
    /// delta token, the covered window and the freshness markers, so the next
    /// refresh of each re-bootstraps from the provider. The cached rows stay as
    /// an offline fallback until the cold fetch replaces them; credentials are
    /// untouched. Powers the user-facing "force full re-sync" recovery action —
    /// e.g. a CalDAV bootstrap that enumerated an INCOMPLETE resource set yet
    /// persisted a sync-token, so later deltas reported "no changes" over
    /// permanently-missing events. Returns the number of containers reset.
    pub fn reset_account_sync(&self, account: &str) -> DbResult<usize> {
        self.db.with_conn(|c| {
            let n = c.execute(
                "UPDATE cache_sync_state
                    SET sync_token = NULL, window_start = NULL, window_end = NULL,
                        last_success_at = COALESCE(last_refreshed_at, last_success_at),
                        last_refreshed_at = NULL
                  WHERE account_id = ?1",
                params![account],
            )?;
            Ok(n)
        })
    }

    /// Record a failed refresh of one container from its text alone, with
    /// no kind: only tests call it now, and the refreshers use
    /// [`Self::mark_failure`]. Stamps `last_error` and leaves the rest
    /// (including the still-valid cached data + window) intact. Bumps the
    /// consecutive-failure counter (reset to 0 by any success), which the
    /// error surface uses to CONFIRM a non-auth failure before showing it
    /// — a one-off blip's next attempt succeeds and resets the count, so
    /// it never surfaces. `forced` = the failure came from a user-driven
    /// pass (manual refresh); bump straight to `CONFIRM_THRESHOLD` so
    /// the result of an explicit action shows at once instead of waiting
    /// for a second attempt.
    pub fn mark_error(
        &self,
        account: &str,
        scope: SyncScope,
        container: &str,
        message: &str,
        forced: bool,
    ) -> DbResult<()> {
        self.db
            .with_conn(|c| {
                record_failure(c, account, scope, container, message, None, forced, true)
            })
            .map(|_| ())
    }

    /// [`Self::mark_error`] from the error itself, recording its kind
    /// ([`failure_kind`]). Returns whether this is news — the container was
    /// not failing, or failed differently — so the caller logs a change
    /// once instead of every identical retry.
    ///
    /// An access failure is the account's, not the container's: it also
    /// marks the family's listing row, which stops the per-read refreshes
    /// for the whole family ([`Self::access_withheld`]) until a warm pass
    /// lists it again. It is confirmed at once, like a forced failure: it
    /// never heals by retrying.
    ///
    /// How the failure counts toward the warning depends on where the
    /// attempt came from (decision 271): a read's busy failure does not
    /// count, and pauses the container's reads ([`Self::busy_paused`]);
    /// automatic rounds less than [`ROUND_SPAN`] apart count once; a forced
    /// round shows at once. A busy failure whose answer named a wait pauses
    /// nothing: the account gate governs it ([`Self::busy_paused`]).
    pub fn mark_failure(
        &self,
        account: &str,
        scope: SyncScope,
        container: &str,
        err: &cal_core::Error,
        attempt: Attempt,
    ) -> DbResult<bool> {
        let governs = if cal_core::account_gate::wait_of(err, Some(family_of(scope))).is_some() {
            Governs::Gate
        } else {
            Governs::Pause
        };
        self.mark_failure_as(account, scope, container, err, attempt, governs)
    }

    /// [`Self::mark_failure`], `governs` saying who decides when a busy
    /// failure is read again.
    fn mark_failure_as(
        &self,
        account: &str,
        scope: SyncScope,
        container: &str,
        err: &cal_core::Error,
        attempt: Attempt,
        governs: Governs,
    ) -> DbResult<bool> {
        // What the adapter before met says nothing about the one the account has
        // now, which may ask another server.
        if attempt.generation() >> ADAPTERS_FROM != self.adapters_gone(account) {
            return Ok(false);
        }
        // The log text without the wait the provider named (stage 2-3g): a
        // busy provider naming another wait each time is the same failure.
        let message = err.text_without_wait();
        let kind = failure_kind(err);
        let access = kind == Some(FAILURE_ACCESS);
        let busy = kind == Some(FAILURE_BUSY);
        let key = (account.to_string(), scope.as_str(), container.to_string());
        // Whether this failure starts a pause, or meets the one already on.
        let pausing_again = busy && self.busy_paused(account, scope, container);
        // A round the gate held leaves a container that failed busy to
        // whoever governed it: a pause of decision 271 from before the wait
        // governs again once the gate lets go (review round 2 of #344).
        let kept = busy && governs == Governs::Held && self.busy_row(account, scope, container);
        let counts = match attempt {
            Attempt::Read { .. } => !busy,
            Attempt::Forced { .. } => true,
            Attempt::Background { .. } => {
                let mut rounds = self.counted_rounds.lock().expect("counted rounds poisoned");
                let now = std::time::Instant::now();
                let fresh = rounds
                    .get(&key)
                    .is_none_or(|last| now.saturating_duration_since(*last) >= ROUND_SPAN);
                if fresh {
                    rounds.insert(key.clone(), now);
                }
                fresh
            }
        };
        {
            let mut generations = self
                .busy_generations
                .lock()
                .expect("busy generations poisoned");
            let mut asks = self.uncovered_asks.lock().expect("uncovered asks poisoned");
            let mut marks = self.gate_marks.lock().expect("gate marks poisoned");
            if kept {
                // Counted below; the pause, its generation and its mark stay.
            } else if busy {
                // An older attempt's busy answer never moves a newer pause
                // back: two reads of a container can be in flight across one
                // of Aperio's writes, and their answers come in either order.
                // The pause, and what it noted, stay at the newest generation
                // an attempt was claimed at (decision 271).
                let newer = generations
                    .get(&key)
                    .is_some_and(|stored| *stored > attempt.generation());
                if !newer {
                    generations.insert(key.clone(), attempt.generation());
                    if governs == Governs::Pause {
                        marks.remove(&key);
                    } else {
                        marks.insert(key.clone());
                    }
                    // A new pause starts with nothing asked. So does one this
                    // process has no note of: a pause stored before a restart
                    // outlives it, and its never-loaded ranges are asked once
                    // too.
                    let noted = asks
                        .get(&key)
                        .is_some_and(|(at, _)| *at == attempt.generation());
                    if !pausing_again || !noted {
                        asks.insert(key, (attempt.generation(), Vec::new()));
                    }
                }
            } else {
                generations.remove(&key);
                asks.remove(&key);
                marks.remove(&key);
            }
        }
        let forced = matches!(attempt, Attempt::Forced { .. });
        self.db.with_tx(|tx| {
            let news = record_failure(
                tx,
                account,
                scope,
                container,
                &message,
                kind,
                forced || access,
                counts,
            )?;
            let listing = listing_of(scope);
            if access && (listing != scope || !container.is_empty()) {
                record_failure(tx, account, listing, "", &message, kind, true, true)?;
            }
            Ok(news)
        })
    }

    /// What the account gate holds of `scope`'s family at `account`: the
    /// scope of the wait and its entry; `None` where nothing holds. Aperio's
    /// own reads do not ask while it holds, not even for what was never
    /// loaded (G1, Toni 2026-12-19); what the user starts asks anyway (G5,
    /// G13, G14). A gate that cannot be read holds nothing, and the log says
    /// so.
    pub fn held(&self, account: &str, scope: SyncScope) -> Option<(GateScope, GateEntry)> {
        self.held_family(account, family_of(scope))
    }

    /// Whether you are asked about a task of `list`, or of any (`None`;
    /// [`crate::operations::Operations::list`]).
    pub(crate) fn asks_about(&self, account: &str, list: Option<&str>) -> bool {
        crate::operations::asks_about(&self.db, account, list).unwrap_or_else(|err| {
            tracing::warn!(target: "aperio::cache", %err, "the pending changes could not be read");
            false
        })
    }

    /// The turns and the lane of `account` ([`crate::account_traffic`]).
    pub(crate) fn traffic(
        &self,
        account: &str,
    ) -> std::sync::Arc<crate::account_traffic::AccountTraffic> {
        self.db.traffic(account)
    }

    /// [`Self::held`] for a family.
    pub(crate) fn held_family(
        &self,
        account: &str,
        family: Family,
    ) -> Option<(GateScope, GateEntry)> {
        self.gates.held(account, family).unwrap_or_else(|err| {
            tracing::warn!(
                target: "aperio::cache",
                account,
                family = family.word(),
                error = %err,
                "the account gate could not be read; the read asks",
            );
            None
        })
    }

    /// A round of the warm pass that left `family` of `account` unasked
    /// because the gate held it for `scope` (G15, Toni 2026-12-20): it
    /// counts like a round that met the busy provider, with the answer the
    /// gate kept ([`cal_core::account_gate::held_answer`]), where such a
    /// round counted: on every container of the family whose last failure
    /// was a busy one, else on the family's listing. So the account says
    /// the provider is busy from the second automatic round, as ever;
    /// rounds less than [`ROUND_SPAN`] apart count once.
    pub fn held_round(
        &self,
        account: &str,
        family: Family,
        gate: GateScope,
        entry: &GateEntry,
    ) -> DbResult<()> {
        let scopes = scopes_of(family);
        let mut busy: Vec<(SyncScope, String)> = Vec::new();
        self.db.with_read_conn(|c| {
            let mut stmt = c.prepare(
                "SELECT container_id FROM cache_sync_state
                 WHERE account_id = ?1 AND scope = ?2
                   AND last_error IS NOT NULL AND failure_kind = ?3
                 ORDER BY container_id",
            )?;
            for scope in scopes {
                let containers = stmt
                    .query_map(params![account, scope.as_str(), FAILURE_BUSY], |r| {
                        r.get::<_, String>(0)
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                busy.extend(containers.into_iter().map(|c| (*scope, c)));
            }
            Ok::<_, rusqlite::Error>(())
        })?;
        if busy.is_empty() {
            busy.push((scopes[0], String::new()));
        }
        for (scope, container) in busy {
            self.held_container(account, scope, &container, gate, entry)?;
        }
        Ok(())
    }

    /// A container of `account` that the gate held for `gate` in a round of
    /// the warm pass: the round counts there like one that met the busy
    /// provider (G15), with the answer the gate kept, and pauses nothing
    /// under decision 271 ([`Self::busy_paused`]). A container whose last
    /// attempt failed busy already stays with whoever governed it: one that
    /// decision 271 paused before the wait is paused again once the gate
    /// lets go.
    pub fn held_container(
        &self,
        account: &str,
        scope: SyncScope,
        container: &str,
        gate: GateScope,
        entry: &GateEntry,
    ) -> DbResult<()> {
        let err = cal_core::account_gate::held_answer(gate, entry);
        let generation = self.refresh_generation(account, scope, container);
        self.mark_failure_as(
            account,
            scope,
            container,
            &err,
            Attempt::Background { generation },
            Governs::Held,
        )
        .map(|_| ())
    }

    /// Whether a busy provider pauses the per-read refreshes of this
    /// container (decision 271): its last attempt failed busy, and nothing of
    /// Aperio's has changed it since (its generation is the one that attempt
    /// was claimed at). Any success, any other failure, or Aperio's own write
    /// lifts it; the warm pass is never paused. Where the provider named a
    /// wait, the account gate decides instead (stage 1b-1b-4): nothing asks
    /// while it holds ([`Self::held`]). A busy failure met under a named
    /// wait, or a round the gate held, pauses nothing, so once the gate's
    /// entry is gone, passed and dropped or lifted by a success, the next
    /// read asks; save a round held over a container still paused by an
    /// answer without a wait, which keeps that pause. A container paused
    /// before by an answer without a wait asks too while an entry of its
    /// family or the account is kept and no longer holds, until a busy
    /// answer without a wait drops the entry.
    pub fn busy_paused(&self, account: &str, scope: SyncScope, container: &str) -> bool {
        if !self.busy_row(account, scope, container) {
            return false;
        }
        let key = (account.to_string(), scope.as_str(), container.to_string());
        if self
            .gate_marks
            .lock()
            .expect("gate marks poisoned")
            .contains(&key)
        {
            return false;
        }
        if self
            .gates
            .names_wait(account, family_of(scope))
            .unwrap_or(false)
        {
            return false;
        }
        let claimed = self
            .busy_generations
            .lock()
            .expect("busy generations poisoned")
            .get(&key)
            .copied()
            .unwrap_or(0);
        claimed == self.refresh_generation(account, scope, container)
    }

    /// Whether the last attempt of a container failed busy. A row that
    /// cannot be read did not.
    fn busy_row(&self, account: &str, scope: SyncScope, container: &str) -> bool {
        self.db
            .with_read_conn(|c| {
                c.query_row(
                    "SELECT 1 FROM cache_sync_state
                     WHERE account_id = ?1 AND scope = ?2 AND container_id = ?3
                       AND last_error IS NOT NULL AND failure_kind = 'busy'",
                    params![account, scope.as_str(), container],
                    |_| Ok(()),
                )
                .optional()
            })
            .ok()
            .flatten()
            .is_some()
    }

    /// Whether a read of a range the container's snapshot does not reach may
    /// ask the provider (decision 271). Outside a busy pause it always may.
    /// During one, each range is asked once (Toni, 2026-10-23): a failed ask
    /// writes no window, so without [`Self::note_uncovered_busy`] every read
    /// of that week asked the busy provider again — also after Aperio's own
    /// write, which clears the window and lets one read through.
    pub fn ask_uncovered(
        &self,
        account: &str,
        scope: SyncScope,
        container: &str,
        range: DateRange,
    ) -> bool {
        if !self.busy_paused(account, scope, container) {
            return true;
        }
        let generation = self.refresh_generation(account, scope, container);
        let asks = self.uncovered_asks.lock().expect("uncovered asks poisoned");
        !asks
            .get(&(account.to_string(), scope.as_str(), container.to_string()))
            .is_some_and(|(at, ranges)| {
                *at == generation
                    && ranges
                        .iter()
                        .any(|asked| asked.start <= range.start && asked.end >= range.end)
            })
    }

    /// Note that a read of `range`, claimed at `generation`, met the busy
    /// provider: during that pause it is not asked again
    /// ([`Self::ask_uncovered`]). Called after [`Self::mark_failure`], which
    /// starts the pause.
    pub fn note_uncovered_busy(
        &self,
        account: &str,
        scope: SyncScope,
        container: &str,
        generation: u64,
        range: DateRange,
    ) {
        let mut asks = self.uncovered_asks.lock().expect("uncovered asks poisoned");
        let Some((at, ranges)) =
            asks.get_mut(&(account.to_string(), scope.as_str(), container.to_string()))
        else {
            return;
        };
        if *at != generation {
            return;
        }
        if ranges.len() >= UNCOVERED_ASKS_KEPT {
            ranges.remove(0);
        }
        ranges.push(range);
    }

    /// Lets the tests age a container's last counted round past
    /// [`ROUND_SPAN`] without waiting a minute.
    #[cfg(test)]
    pub(crate) fn age_counted_round(&self, account: &str, scope: SyncScope, container: &str) {
        let mut rounds = self.counted_rounds.lock().expect("counted rounds poisoned");
        if let Some(last) =
            rounds.get_mut(&(account.to_string(), scope.as_str(), container.to_string()))
        {
            *last = last
                .checked_sub(ROUND_SPAN + std::time::Duration::from_secs(1))
                .unwrap_or(*last);
        }
    }

    /// Whether the operating system has withheld this scope's family from
    /// `account` as of its last attempt. The per-read refreshes do not ask
    /// while it has: every one would fail the same way, at once, in bursts.
    /// The warm pass still lists the family, so a grant is noticed.
    pub fn access_withheld(&self, account: &str, scope: SyncScope) -> bool {
        self.db
            .with_read_conn(|c| {
                c.query_row(
                    "SELECT 1 FROM cache_sync_state
                     WHERE account_id = ?1 AND scope = ?2 AND container_id = ''
                       AND last_error IS NOT NULL AND failure_kind = 'access'",
                    params![account, listing_of(scope).as_str()],
                    |_| Ok(()),
                )
                .optional()
            })
            .ok()
            .flatten()
            .is_some()
    }

    // ── Pruning ──────────────────────────────────────────────────────

    /// Drop every cached row + sync-state for one account (credential
    /// reset, or belt-and-braces on account
    /// removal — the FK cascade already handles the delete path).
    pub fn prune_account(&self, account: &str) -> DbResult<()> {
        self.db.with_tx(|tx| Ok(drop_account(tx, account)?))
    }

    /// Drop the contacts stored of every external address book, as if none had been read
    /// yet, and answer which books that were. The books themselves stay listed. A contact
    /// with a change that has not arrived stays too: the change is told by it.
    pub(crate) fn forget_contacts(&self) -> DbResult<Vec<(String, String)>> {
        let books = self.db.with_tx(|tx| {
            let books = "SELECT account_id, list_id FROM cache_contacts
                         UNION
                         SELECT account_id, container_id FROM cache_sync_state WHERE scope = ?1";
            let scope = SyncScope::Contacts.as_str();
            let books = tx
                .prepare(books)?
                .query_map([scope], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
            tx.execute(
                "DELETE FROM cache_contacts WHERE NOT EXISTS (
                     SELECT 1 FROM write_operations AS op
                      WHERE op.account_id = cache_contacts.account_id
                        AND op.list_id = cache_contacts.list_id
                        AND op.item_id = cache_contacts.native_id
                        AND op.state <> ?1)",
                [OperationState::Landed.word()],
            )?;
            tx.execute("DELETE FROM cache_sync_state WHERE scope = ?1", [scope])?;
            Ok(books)
        })?;
        // A read that is under way must not bring back what it began with.
        for (account, book) in &books {
            self.bump_refresh_generation(account, SyncScope::Contacts, book);
        }
        Ok(books)
    }

    /// Drop every cached row and sync-state row of the families `served`
    /// says the account's adapter does not provide (see
    /// [`drop_unserved_caches`]). Returns the families that had something to
    /// drop, so a family that was never cached costs no log line.
    pub fn drop_unserved_families(
        &self,
        account: &str,
        served: crate::registry::ServedFamilies,
    ) -> DbResult<Vec<&'static str>> {
        // Children before their containers, as in `prune_account`.
        let families: [(&'static str, bool, &[&str], &[SyncScope]); 3] = [
            (
                "calendars",
                served.calendars,
                &["cache_events", "cache_calendars"],
                &[SyncScope::Events, SyncScope::Calendars],
            ),
            (
                "tasks",
                served.tasks,
                &["cache_tasks", "cache_sections", "cache_task_lists"],
                &[SyncScope::Tasks, SyncScope::Sections, SyncScope::TaskLists],
            ),
            (
                "contacts",
                served.contacts,
                &["cache_contacts", "cache_contact_lists"],
                &[SyncScope::Contacts, SyncScope::ContactLists],
            ),
        ];
        self.db.with_tx(|tx| {
            let mut dropped = Vec::new();
            for (family, is_served, tables, scopes) in families {
                if is_served {
                    continue;
                }
                let mut rows = 0;
                for table in tables {
                    rows += tx.execute(
                        &format!("DELETE FROM {table} WHERE account_id = ?1"),
                        params![account],
                    )?;
                }
                for scope in scopes {
                    rows += tx.execute(
                        "DELETE FROM cache_sync_state WHERE account_id = ?1 AND scope = ?2",
                        params![account, scope.as_str()],
                    )?;
                }
                if rows > 0 {
                    dropped.push(family);
                }
            }
            Ok(dropped)
        })
    }

    // ── Generic helpers (JSON-blob tables) ───────────────────────────

    fn read_listing<T: DeserializeOwned>(&self, table: &str, account: &str) -> DbResult<Vec<T>> {
        let sql = format!("SELECT payload FROM {table} WHERE account_id = ?1 ORDER BY id");
        self.db.with_conn(|c| {
            let mut stmt = c.prepare(&sql)?;
            let rows = stmt.query_map(params![account], |r| r.get::<_, String>(0))?;
            rows_to_structs(rows, table)
        })
    }

    /// A container that a
    /// successfully fetched listing does not name is gone, so its item rows
    /// (and sync-state rows) are pruned in the same transaction — otherwise a
    /// deleted calendar's cached events would keep being served to any code
    /// still holding the id (e.g. a persisted selection), and found by the
    /// search. Not only those the listing before named, nor only where the
    /// listing changed: a read that was under way may have written its rows since.
    fn replace_listing<T: Serialize>(
        &self,
        &Listing {
            table,
            scope,
            children,
        }: &Listing,
        account: &str,
        items: &[T],
        id_of: impl Fn(&T) -> &str,
        generation: Option<u64>,
    ) -> DbResult<bool> {
        let now = now_ts();
        let sel = format!("SELECT id, payload FROM {table} WHERE account_id = ?1");
        let sel_ids = format!("SELECT id FROM {table} WHERE account_id = ?1");
        let del = format!("DELETE FROM {table} WHERE account_id = ?1");
        let ins = format!(
            "INSERT INTO {table} (account_id, id, payload, cached_at) VALUES (?1, ?2, ?3, ?4)"
        );
        let mut incoming = HashMap::with_capacity(items.len());
        for item in items {
            incoming.insert(id_of(item), to_json(item, table)?);
        }
        self.db.with_tx(|tx| {
            if generation
                .is_some_and(|generation| self.refresh_generation(account, scope, "") != generation)
            {
                return Ok(false);
            }
            let unchanged = rows_match(tx, &sel, params![account], &incoming)?;
            if unchanged {
                // A listing that failed before and now lists exactly what
                // the cache held is the answer after a phone move when the OS
                // kept its ids — said once, on the recovery, not every pass.
                let failed_before: bool = tx
                    .query_row(
                        "SELECT last_error IS NOT NULL FROM cache_sync_state
                         WHERE account_id = ?1 AND scope = ?2 AND container_id = ''",
                        params![account, scope.as_str()],
                        |r| r.get(0),
                    )
                    .optional()?
                    .unwrap_or(false);
                if failed_before {
                    info!(
                        target: "aperio::cache",
                        table,
                        account,
                        kept = incoming.len(),
                        dropped = 0,
                        added = 0,
                        "container listing recovered unchanged"
                    );
                }
            }
            if !unchanged {
                let old: Vec<String> = {
                    let mut stmt = tx.prepare(&sel_ids)?;
                    let rows = stmt.query_map(params![account], |r| r.get::<_, String>(0))?;
                    rows.filter_map(|r| r.ok()).collect()
                };
                let delta = listing_delta(&old, incoming.keys().copied());
                // Counts and ids, never names. After a phone move this line,
                // or the "recovered unchanged" one above, tells whether the OS
                // kept its container ids: none dropped means every
                // per-container setting still applies.
                info!(
                    target: "aperio::cache",
                    table,
                    account,
                    kept = delta.kept,
                    dropped = delta.dropped.len(),
                    added = delta.added.len(),
                    dropped_ids = ?delta.dropped,
                    added_ids = ?delta.added,
                    "container listing changed"
                );
                tx.execute(&del, params![account])?;
                for item in items {
                    let json = to_json(item, table)?;
                    tx.execute(&ins, params![account, id_of(item), json, now])?;
                }
            }
            let listed = format!("(SELECT id FROM {table} WHERE account_id = ?1)");
            for (child, fk, scope) in children {
                tx.execute(
                    &format!("DELETE FROM {child} WHERE account_id = ?1 AND {fk} NOT IN {listed}"),
                    params![account],
                )?;
                tx.execute(
                    &format!(
                        "DELETE FROM cache_sync_state
                          WHERE account_id = ?1 AND scope = ?2 AND container_id NOT IN {listed}"
                    ),
                    params![account, scope.as_str()],
                )?;
            }
            mark_refreshed(tx, account, scope, "", &now)?;
            Ok(!unchanged)
        })
    }

    fn read_by_list<T: DeserializeOwned>(
        &self,
        table: &str,
        account: &str,
        list: &str,
    ) -> DbResult<Vec<T>> {
        self.db
            .with_read_conn(|c| rows_by_list(c, table, account, list))
    }

    fn replace_by_list<T: Serialize>(
        &self,
        table: &str,
        scope: SyncScope,
        account: &str,
        list: &str,
        items: &[T],
        id_of: impl Fn(&T) -> &str,
    ) -> DbResult<bool> {
        Ok(self
            .replace_by_list_checked(table, scope, account, list, items, id_of, None)?
            .unwrap_or(false))
    }

    /// [`Self::replace_by_list`], written only where `generation` is the
    /// container's refresh generation still; asked inside the transaction.
    /// `Ok(None)` when it was not written.
    #[allow(clippy::too_many_arguments)]
    fn replace_by_list_checked<T: Serialize>(
        &self,
        table: &str,
        scope: SyncScope,
        account: &str,
        list: &str,
        items: &[T],
        id_of: impl Fn(&T) -> &str,
        generation: Option<u64>,
    ) -> DbResult<Option<bool>> {
        let now = now_ts();
        let sel = format!("SELECT id, payload FROM {table} WHERE account_id = ?1 AND list_id = ?2");
        let del = format!("DELETE FROM {table} WHERE account_id = ?1 AND list_id = ?2");
        let ins = format!(
            "INSERT INTO {table} (account_id, list_id, id, native_id, payload, cached_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
        );
        let mut incoming = HashMap::with_capacity(items.len());
        for item in items {
            incoming.insert(id_of(item), to_json(item, table)?);
        }
        self.db.with_tx(|tx| {
            if generation.is_some_and(|generation| {
                self.refresh_generation(account, scope, list) != generation
            }) {
                return Ok(None);
            }
            let unchanged = rows_match(tx, &sel, params![account, list], &incoming)?;
            if !unchanged {
                tx.execute(&del, params![account, list])?;
                for item in items {
                    let id = id_of(item);
                    let json = to_json(item, table)?;
                    tx.execute(&ins, params![account, list, id, native_id(id), json, now])?;
                }
            }
            mark_refreshed(tx, account, scope, list, &now)?;
            Ok(Some(!unchanged))
        })
    }

    /// Written only where `generation`, if given, is the container's refresh
    /// generation still, as [`Self::replace_by_list_checked`] asks.
    #[allow(clippy::too_many_arguments)]
    fn apply_by_list_delta<T: Serialize>(
        &self,
        table: &str,
        scope: SyncScope,
        account: &str,
        list: &str,
        delta: &Delta<T>,
        id_of: impl Fn(&T) -> &str,
        generation: Option<u64>,
    ) -> DbResult<Option<bool>> {
        let now = now_ts();
        let upsert = format!(
            "INSERT INTO {table} (account_id, list_id, id, native_id, payload, cached_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(account_id, list_id, id) DO UPDATE SET
               native_id = excluded.native_id,
               payload = excluded.payload, cached_at = excluded.cached_at"
        );
        // A delta deletion names the provider-native id (the CalDAV href; a
        // plain id where the cal-core id is the native one), which is what
        // `native_id` holds — so one deletion also takes every composite id
        // minted from the same resource.
        let del = format!(
            "DELETE FROM {table}
             WHERE account_id = ?1 AND list_id = ?2 AND native_id = ?3"
        );
        self.db.with_tx(|tx| {
            if generation.is_some_and(|generation| {
                self.refresh_generation(account, scope, list) != generation
            }) {
                return Ok(None);
            }
            let mut changed = !delta.changes.is_empty();
            for item in &delta.changes {
                let id = id_of(item);
                let json = to_json(item, table)?;
                tx.execute(
                    &upsert,
                    params![account, list, id, native_id(id), json, now],
                )?;
            }
            for native in &delta.deletions {
                let deleted = tx.execute(&del, params![account, list, native])?;
                changed |= deleted > 0;
            }
            tx.execute(
                "INSERT INTO cache_sync_state
                   (account_id, scope, container_id, sync_token, last_refreshed_at, last_error)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL)
                 ON CONFLICT(account_id, scope, container_id) DO UPDATE SET
                   sync_token = excluded.sync_token,
                   last_refreshed_at = excluded.last_refreshed_at,
                   last_error = NULL,
                   consecutive_failures = 0",
                params![account, scope.as_str(), list, delta.new_token, now],
            )?;
            Ok(Some(changed))
        })
    }
}

/// Drop all that is cached for one account; see [`CacheStore::prune_account`].
pub(crate) fn drop_account(c: &Connection, account: &str) -> rusqlite::Result<()> {
    for table in CACHE_TABLES {
        c.execute(
            &format!("DELETE FROM {table} WHERE account_id = ?1"),
            params![account],
        )?;
    }
    Ok(())
}

/// Tables wiped by [`drop_account`].
const CACHE_TABLES: &[&str] = &[
    "cache_events",
    "cache_tasks",
    "cache_sections",
    "cache_contacts",
    "cache_calendars",
    "cache_task_lists",
    "cache_contact_lists",
    "cache_sync_state",
];

// ── Free helpers ─────────────────────────────────────────────────────

fn rows_by_list<T: DeserializeOwned>(
    c: &Connection,
    table: &str,
    account: &str,
    list: &str,
) -> DbResult<Vec<T>> {
    let sql =
        format!("SELECT payload FROM {table} WHERE account_id = ?1 AND list_id = ?2 ORDER BY id");
    let mut stmt = c.prepare(&sql)?;
    let rows = stmt.query_map(params![account, list], |r| r.get::<_, String>(0))?;
    rows_to_structs(rows, table)
}

/// The provider's rows of a task list, but for those the store cannot read.
pub(crate) fn task_rows(c: &Connection, account: &str, list: &str) -> DbResult<Vec<Task>> {
    rows_by_list(c, "cache_tasks", account, list)
}

/// The provider's rows of an address book, as [`task_rows`].
pub(crate) fn contact_rows(c: &Connection, account: &str, list: &str) -> DbResult<Vec<Contact>> {
    rows_by_list(c, "cache_contacts", account, list)
}

/// The provider's row of the task `id` names, by its native id; `None` where the
/// store has none, or cannot read it.
pub(crate) fn task_row(
    c: &Connection,
    account: &str,
    list: &str,
    id: &str,
) -> DbResult<Option<Task>> {
    row_by_native(c, "cache_tasks", account, list, id)
}

/// The provider's row of the contact `id` names, by its native id: an Exchange id
/// carries the version of its contact, which moves with every save.
pub(crate) fn contact_row(
    c: &Connection,
    account: &str,
    list: &str,
    id: &str,
) -> DbResult<Option<Contact>> {
    row_by_native(c, "cache_contacts", account, list, id)
}

fn row_by_native<T: DeserializeOwned>(
    c: &Connection,
    table: &str,
    account: &str,
    list: &str,
    id: &str,
) -> DbResult<Option<T>> {
    let mut stmt = c.prepare(&format!(
        "SELECT payload FROM {table}
          WHERE account_id = ?1 AND list_id = ?2 AND native_id = ?3
          ORDER BY cached_at DESC LIMIT 1"
    ))?;
    let rows = stmt.query_map(params![account, list, native_id(id)], |r| r.get(0))?;
    Ok(rows_to_structs(rows, table)?.into_iter().next())
}

/// Put `task`, as the provider answered a save of it, in the place of the rows
/// with its native id. An adapter may give it another id with every version (the
/// ChangeKey of an Exchange id): replaced by the whole id, the old row would
/// stay beside the new one.
///
/// Never for a task that was just created: the id its creation answers may not
/// be the one a read gives it (CalDAV's bare uid against `{href}|{uid}`), and
/// the row would stay as a second one.
///
/// Nothing for a list without rows: a lone row would pass for the whole list.
pub(crate) fn put_task(c: &Connection, account: &str, list: &str, task: &Task) -> DbResult<()> {
    put_row(c, "cache_tasks", (account, list, &task.id), task)
}

/// [`put_task`] for a contact. Until its book has been read again a surface would
/// show it from before the save, and a second change of it would be made from a
/// version that is over.
pub(crate) fn put_contact(
    c: &Connection,
    account: &str,
    list: &str,
    contact: &Contact,
) -> DbResult<()> {
    put_row(c, "cache_contacts", (account, list, &contact.id), contact)
}

fn put_row<T: Serialize>(
    c: &Connection,
    table: &str,
    (account, list, id): (&str, &str, &str),
    item: &T,
) -> DbResult<()> {
    let has_rows: bool = c.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE account_id = ?1 AND list_id = ?2)"),
        params![account, list],
        |r| r.get(0),
    )?;
    if !has_rows {
        return Ok(());
    }
    drop_row(c, table, account, list, id)?;
    insert_row(c, table, (account, list, id), item)
}

fn insert_row<T: Serialize>(
    c: &Connection,
    table: &str,
    (account, list, id): (&str, &str, &str),
    item: &T,
) -> DbResult<()> {
    c.execute(
        &format!(
            "INSERT INTO {table} (account_id, list_id, id, native_id, payload, cached_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
        ),
        params![
            account,
            list,
            id,
            native_id(id),
            to_json(item, table)?,
            now_ts()
        ],
    )?;
    Ok(())
}

/// Take the rows with the native id of `id` out of the store.
pub(crate) fn drop_task(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<()> {
    drop_row(c, "cache_tasks", account, list, id)
}

/// [`drop_task`] for a contact.
pub(crate) fn drop_contact(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<()> {
    drop_row(c, "cache_contacts", account, list, id)
}

fn drop_row(c: &Connection, table: &str, account: &str, list: &str, id: &str) -> DbResult<()> {
    c.execute(
        &format!("DELETE FROM {table} WHERE account_id = ?1 AND list_id = ?2 AND native_id = ?3"),
        params![account, list, native_id(id)],
    )?;
    Ok(())
}

/// Clear what makes a container count as fresh; see [`CacheStore::invalidate`].
fn mark_stale(c: &Connection, account: &str, scope: SyncScope, container: &str) -> DbResult<()> {
    c.execute(
        "UPDATE cache_sync_state
            SET window_start = NULL, window_end = NULL,
                last_success_at = COALESCE(last_refreshed_at, last_success_at),
                last_refreshed_at = NULL
          WHERE account_id = ?1 AND scope = ?2 AND container_id = ?3",
        params![account, scope.as_str(), container],
    )?;
    Ok(())
}

fn insert_event(
    tx: &Connection,
    account: &str,
    calendar: &str,
    ev: &Event,
    now: &str,
) -> DbResult<()> {
    let json = to_json(ev, "cache_events")?;
    tx.execute(
        "INSERT INTO cache_events
           (account_id, calendar_id, id, native_id, start_utc, end_utc, etag, payload, cached_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(account_id, calendar_id, id) DO UPDATE SET
           native_id = excluded.native_id,
           start_utc = excluded.start_utc,
           end_utc = excluded.end_utc,
           etag = excluded.etag,
           payload = excluded.payload,
           cached_at = excluded.cached_at",
        params![
            account,
            calendar,
            ev.id,
            native_id(&ev.id),
            ts(&ev.start),
            ts(&range_end_utc(ev)),
            ev.etag,
            json,
            now
        ],
    )?;
    Ok(())
}

/// The "latest time this event matters for a range query" — what goes in
/// the `end_utc` column the half-open overlap query in [`read_events`]
/// tests against.
///
/// For a one-off event that's simply its end. For a RECURRING master it's
/// the recurrence's *reach*: the parsed `UNTIL`, or a far-future sentinel
/// for open-ended / `COUNT`-based series. Without this, the column would
/// hold the master's FIRST occurrence end, so a weekly meeting that began
/// last year (`start`/`end` in the past) would be filtered out of this
/// month's view even though it recurs into it — its occurrences come only
/// from the master itself (`cal_core::expand`). The `payload`
/// still stores the true event, so display is unaffected; only row
/// selection changes.
fn range_end_utc(ev: &Event) -> DateTime<Utc> {
    let Some(recurrence) = &ev.recurrence else {
        return ev.end;
    };
    let Some(until) = recurrence_until(&recurrence.rrule) else {
        return far_future_utc();
    };
    // The end as the views read it, on the series' clock
    // (`cal_core::read_series_end`, 101b): "through 5 November" in New York
    // lasts until 6 November 04:59:59 UTC. A series of days reads its digits on
    // the device's days, which this store does not know, so its last day may
    // begin up to fourteen hours after them (UTC+14); the last occurrence then
    // lasts as long as the series' own. Generous on purpose: a reach too short
    // drops an occurrence from every range that starts after it.
    let on_clock = cal_core::series_end_on_clock(
        &recurrence.rrule,
        ev.start,
        ev.all_day,
        ev.series_zone(),
        None,
    )
    .and_then(|end| end.at)
    .and_then(|at| at.parse::<DateTime<Utc>>().ok());
    let length = (ev.end - ev.start).max(chrono::Duration::zero());
    (until.max(on_clock.unwrap_or(until)) + chrono::Duration::hours(14) + length)
        // Guard against a degenerate `UNTIL` before the first occurrence.
        .max(ev.end)
}

/// Parse the `UNTIL=…` bound out of an RRULE string, if present. RRULE is
/// a `;`-separated list of `KEY=VALUE`; the value is an iCalendar date or
/// date-time (`YYYYMMDD`, `YYYYMMDDTHHMMSS`, or the UTC `…Z` form).
/// Returns `None` when there's no `UNTIL` (open-ended / `COUNT`-based) or
/// the value can't be parsed — the caller then keeps the series alive
/// with the far-future sentinel.
fn recurrence_until(rrule: &str) -> Option<DateTime<Utc>> {
    let value = rrule.split(';').find_map(|part| {
        let (key, val) = part.split_once('=')?;
        key.trim().eq_ignore_ascii_case("UNTIL").then(|| val.trim())
    })?;
    // UTC date-time (the common form): 20270101T100000Z
    if let Ok(dt) = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%SZ") {
        return Some(Utc.from_utc_datetime(&dt));
    }
    // Floating date-time without a zone — treat as UTC.
    if let Ok(dt) = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%S") {
        return Some(Utc.from_utc_datetime(&dt));
    }
    // Date-only UNTIL — include the whole day.
    if let Ok(d) = NaiveDate::parse_from_str(value, "%Y%m%d") {
        return Some(Utc.from_utc_datetime(&d.and_hms_opt(23, 59, 59)?));
    }
    None
}

/// Sentinel "end" for open-ended recurrences. Year 9999 keeps the stored
/// timestamp 4-digit so it stays lexicographically ordered against real
/// dates — the cache compares the RFC-3339 strings directly in SQL.
fn far_future_utc() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(9999, 12, 31, 23, 59, 59).unwrap()
}

/// Derive the provider-native resource id from a cal-core id, so a delta
/// sync's deletions (which only carry the native id) can be applied.
///
/// Universal rule: strip a leading one-char `X:` kind prefix (EWS
/// `S:`/`O:`/`E:`/`M:`), then take the substring before the first `|`
/// (CalDAV `href|uid`, EWS `item_id|change_key`). Adapters whose id is
/// already the native resource id (Google, Graph, Vikunja, local) have
/// neither marker, so the id passes through unchanged.
/// The provider item an event id names, without the version a provider folds
/// into its ids. Only an Exchange id carries one (`S:ItemId|ChangeKey`, the
/// kind `S`, `M`, `O` or `E`): its ChangeKey comes off, its kind stays, and an
/// override keeps its slot. Any other id is its own key. A CalDAV `href|uid`
/// or an iCal UID may hold a `|` that folds no version, and two such ids are
/// two appointments.
///
/// The rule [`CacheStore::read_event`] falls back on (`without_change_key`),
/// kind included, so the healing and the surfaces' lookups agree on which ids
/// are one item. Handed to the anchors' healing (`cal_core::plan_repairs_with`)
/// so a group member, a colour, a meeting or a private reminder follows its
/// item when the same change renamed or moved the appointment (TODO A9,
/// 2026-11-28). A single that became a series changed its kind: its
/// signature finds it, as before.
pub fn item_key(id: &str) -> String {
    let head = id
        .find(cal_core::OVERRIDE_ID_MARKER)
        .map_or(id, |at| &id[..at]);
    if is_exchange_id(head) {
        without_change_key(id)
    } else {
        id.to_string()
    }
}

/// Whether `id` has the shape the Exchange adapter mints: a kind letter, a
/// colon, the ItemId, a `|` and the ChangeKey.
fn is_exchange_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() > 3
        && matches!(bytes[0], b'S' | b'M' | b'O' | b'E')
        && bytes[1] == b':'
        && id[2..].contains('|')
}

/// Whether two ids name the same contact, whatever version of it.
pub(crate) fn same_contact(a: &str, b: &str) -> bool {
    native_id(a) == native_id(b)
}

pub(crate) fn native_id(id: &str) -> &str {
    let bytes = id.as_bytes();
    let stripped = if bytes.len() >= 2 && bytes[1] == b':' {
        &id[2..]
    } else {
        id
    };
    match stripped.split_once('|') {
        Some((native, _)) => native,
        None => stripped,
    }
}

/// An id without the part [`native_id`] drops after `|` (the EWS ChangeKey,
/// the CalDAV UID), keeping its kind prefix and an override's
/// `::rid::<slot>`: one event of one native resource, whatever version of
/// the resource the id was minted from.
fn without_change_key(id: &str) -> String {
    let (head, slot) = match id.find(cal_core::OVERRIDE_ID_MARKER) {
        Some(at) => id.split_at(at),
        None => (id, ""),
    };
    let head = head.split_once('|').map_or(head, |(before, _)| before);
    format!("{head}{slot}")
}

/// Whether a container has a recorded freshness stamp. `false` right
/// after a cache-generation reset / "Re-sync from scratch" (those NULL
/// the whole sync-state row) — the replace writes use this to force a
/// row rewrite even for byte-identical content, so payload-derived
/// columns are recomputed with current code (see
/// [`CacheStore::replace_calendar_events`]).
fn has_freshness(tx: &Connection, account: &str, scope: &str, container: &str) -> DbResult<bool> {
    let stamp: Option<Option<String>> = tx
        .query_row(
            "SELECT last_refreshed_at FROM cache_sync_state
             WHERE account_id = ?1 AND scope = ?2 AND container_id = ?3",
            params![account, scope, container],
            |r| r.get(0),
        )
        .optional()?;
    Ok(matches!(stamp, Some(Some(_))))
}

/// How a container listing changed: how many ids stayed, and which went and
/// came. Sorted, so the same change always logs the same way.
#[derive(Debug, PartialEq, Eq)]
struct ListingDelta {
    kept: usize,
    dropped: Vec<String>,
    added: Vec<String>,
}

fn listing_delta<'a>(old: &[String], incoming: impl Iterator<Item = &'a str>) -> ListingDelta {
    let incoming: std::collections::BTreeSet<&str> = incoming.collect();
    let old_set: std::collections::BTreeSet<&str> = old.iter().map(String::as_str).collect();
    ListingDelta {
        kept: old_set.intersection(&incoming).count(),
        dropped: old_set
            .difference(&incoming)
            .map(|s| s.to_string())
            .collect(),
        added: incoming
            .difference(&old_set)
            .map(|s| s.to_string())
            .collect(),
    }
}

/// Of the series whose dates are rows of their own (`EventRecurrence::dates_are_rows`), those
/// that have one outside the range from `first` to `last`.
fn heads_of_others(
    c: &Connection,
    (account, calendar): (&str, &str),
    (first, last): (&str, &str),
) -> DbResult<Vec<String>> {
    let mut heads = c.prepare_cached(
        r#"SELECT id FROM cache_events
            WHERE account_id = ?1 AND calendar_id = ?2
              AND start_utc < ?4 AND end_utc > ?3
              AND payload LIKE '%"dates_are_rows":true%'"#,
    )?;
    let heads = heads.query_map([account, calendar, first, last], |r| r.get(0))?;
    let mut has_others = c.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM cache_events
                        WHERE account_id = ?1 AND calendar_id = ?2
                          AND id >= ?5 AND id < ?6
                          AND NOT (start_utc < ?4 AND end_utc > ?3))",
    )?;
    let mut kept = Vec::new();
    for head in heads {
        let head: String = head?;
        let from = format!("{head}{}", cal_core::OVERRIDE_ID_MARKER);
        let until = prefix_end(&from);
        let of_it = params![account, calendar, first, last, from, until];
        if has_others.query_row(of_it, |r| r.get(0))? {
            kept.push(head);
        }
    }
    Ok(kept)
}

/// Whether a container's cached rows are exactly the incoming
/// (id → payload) set — the change-detection behind the `replace_*`
/// writes. Compares the serialized payload byte-for-byte: identical
/// content produced by the same serializer matches, anything else
/// (including a payload written by an older schema) conservatively
/// counts as changed and gets rewritten.
fn rows_match(
    tx: &Connection,
    select: &str,
    scope_params: &[&dyn rusqlite::ToSql],
    incoming: &HashMap<&str, String>,
) -> DbResult<bool> {
    let mut stmt = tx.prepare(select)?;
    let mut rows = stmt.query(scope_params)?;
    let mut matched = 0usize;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let payload: String = row.get(1)?;
        match incoming.get(id.as_str()) {
            Some(want) if *want == payload => matched += 1,
            _ => return Ok(false),
        }
    }
    Ok(matched == incoming.len())
}

/// The listing a scope's wire string belongs to (see [`listing_of`]).
fn listing_of_str(scope: &str) -> &'static str {
    match scope {
        "calendars" | "events" => "calendars",
        "task_lists" | "tasks" | "sections" => "task_lists",
        "contact_lists" | "contacts" => "contact_lists",
        _ => "",
    }
}

/// Record one failed attempt; see [`CacheStore::mark_error`]. Returns whether
/// the row's error or kind changed (it was not failing, or failed otherwise).
/// A row keeps its error without the wait the provider named
/// ([`CacheStore::mark_failure`]), so another wait is no change.
/// An attempt that does not `count` (decision 271) writes its error and kind
/// and leaves the counter as it was.
#[allow(clippy::too_many_arguments)]
fn record_failure(
    c: &Connection,
    account: &str,
    scope: SyncScope,
    container: &str,
    message: &str,
    kind: Option<&str>,
    forced: bool,
    counts: bool,
) -> DbResult<bool> {
    // Floor the counter for a forced failure so it crosses the confirm
    // threshold on the first try; automatic failures just increment.
    let floor: i64 = if forced { CONFIRM_THRESHOLD } else { 0 };
    let step: i64 = i64::from(counts);
    let initial: i64 = floor.max(step);
    let before: Option<(Option<String>, Option<String>)> = c
        .query_row(
            "SELECT last_error, failure_kind FROM cache_sync_state
             WHERE account_id = ?1 AND scope = ?2 AND container_id = ?3",
            params![account, scope.as_str(), container],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    c.execute(
        "INSERT INTO cache_sync_state
           (account_id, scope, container_id, last_error, consecutive_failures, failure_kind)
         VALUES (?1, ?2, ?3, ?4, ?5, ?7)
         ON CONFLICT(account_id, scope, container_id) DO UPDATE SET
           last_error = excluded.last_error,
           failure_kind = excluded.failure_kind,
           consecutive_failures = max(consecutive_failures + ?8, ?6)",
        params![
            account,
            scope.as_str(),
            container,
            message,
            initial,
            floor,
            kind,
            step
        ],
    )?;
    Ok(match before {
        Some((Some(prev), prev_kind)) => prev != message || prev_kind.as_deref() != kind,
        _ => true,
    })
}

/// Stamp last_refreshed + clear last_error for a listing/by-list scope
/// inside an existing transaction. Leaves token/window untouched.
fn mark_refreshed(
    tx: &Connection,
    account: &str,
    scope: SyncScope,
    container: &str,
    now: &str,
) -> DbResult<()> {
    tx.execute(
        "INSERT INTO cache_sync_state
           (account_id, scope, container_id, last_refreshed_at, last_error)
         VALUES (?1, ?2, ?3, ?4, NULL)
         ON CONFLICT(account_id, scope, container_id) DO UPDATE SET
           last_refreshed_at = excluded.last_refreshed_at,
           last_error = NULL,
           consecutive_failures = 0",
        params![account, scope.as_str(), container, now],
    )?;
    Ok(())
}

/// Where the containers of an account are kept as it last listed them.
struct Listing {
    table: &'static str,
    scope: SyncScope,
    /// The tables of what they hold: the table, its column that names the container, and
    /// the scope it is read in.
    children: &'static [(&'static str, &'static str, SyncScope)],
}

impl Listing {
    fn of(kind: ContainerKind) -> Self {
        let (table, children): (_, &'static [_]) = match kind {
            ContainerKind::Calendar => (
                "cache_calendars",
                &[("cache_events", "calendar_id", SyncScope::Events)],
            ),
            ContainerKind::TaskList => (
                "cache_task_lists",
                &[
                    ("cache_tasks", "list_id", SyncScope::Tasks),
                    ("cache_sections", "list_id", SyncScope::Sections),
                ],
            ),
            ContainerKind::ContactList => (
                "cache_contact_lists",
                &[("cache_contacts", "list_id", SyncScope::Contacts)],
            ),
        };
        Self {
            table,
            scope: kind.into(),
            children,
        }
    }
}

/// The calendar `id` as its account last listed it.
pub(crate) fn calendar_row(c: &Connection, account: &str, id: &str) -> DbResult<Option<Calendar>> {
    let mut stmt =
        c.prepare_cached("SELECT payload FROM cache_calendars WHERE account_id = ?1 AND id = ?2")?;
    let rows = stmt.query_map(params![account, id], |r| r.get::<_, String>(0))?;
    Ok(rows_to_structs(rows, "cache_calendars")?.pop())
}

/// The address book `id` as it was last read.
pub(crate) fn contact_list_row(
    c: &Connection,
    account: &str,
    id: &str,
) -> DbResult<Option<ContactList>> {
    let mut stmt = c.prepare_cached(
        "SELECT payload FROM cache_contact_lists WHERE account_id = ?1 AND id = ?2",
    )?;
    let rows = stmt.query_map(params![account, id], |r| r.get::<_, String>(0))?;
    Ok(rows_to_structs(rows, "cache_contact_lists")?.pop())
}

fn rows_to_structs<T, F>(rows: rusqlite::MappedRows<'_, F>, table: &str) -> DbResult<Vec<T>>
where
    T: DeserializeOwned,
    F: FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<String>,
{
    let mut out = Vec::new();
    for row in rows {
        let json = row?;
        match serde_json::from_str::<T>(&json) {
            Ok(item) => out.push(item),
            // One undeserialisable payload (schema drift, corruption) must
            // not blank the WHOLE container — failing the vector here made a
            // single bad row render its calendar/list as empty on every read
            // until a background refresh happened to rewrite it. Skip the row
            // loudly; the rest of the container stays served.
            Err(e) => {
                tracing::warn!(
                    target: "aperio::cache",
                    table,
                    error = %e,
                    "skipping undeserialisable cache payload row",
                );
            }
        }
    }
    Ok(out)
}

fn to_json<T: Serialize>(value: &T, table: &str) -> DbResult<String> {
    serde_json::to_string(value)
        .map_err(|e| DbError::Invariant(format!("cache {table} payload not serialisable: {e}")))
}

/// Fixed-width RFC3339 (`…Z`, seconds precision) for the indexed
/// start/end/window columns so lexical comparison matches chronological
/// order.
fn ts(dt: &DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Millisecond-precision stamp for the diagnostic `cached_at` /
/// `last_refreshed_at` columns (never range-compared).
fn now_ts() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn opt_ts(raw: Option<String>) -> rusqlite::Result<Option<DateTime<Utc>>> {
    match raw {
        None => Ok(None),
        Some(s) => DateTime::parse_from_rfc3339(&s)
            .map(|d| Some(d.with_timezone(&Utc)))
            .map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            }),
    }
}
