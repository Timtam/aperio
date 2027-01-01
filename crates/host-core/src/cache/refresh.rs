//! Background warm + periodic refresh of the external-adapter snapshot
//! cache (CACHE-3).
//!
//! CACHE-1/2 made every external read stale-while-revalidate: serve the
//! snapshot, refresh the touched container in the background. This module
//! adds the proactive half:
//!
//!   - **Startup warm** — shortly after boot, pull every external
//!     account's containers + a WIDE event window (−3…+12 months) into
//!     the cache, so the *next* app start paints instantly and in-window
//!     month/week/day navigation is a cache hit instead of a cold fetch.
//!   - **Periodic refresh** — repeat on the one refresh interval
//!     (`sync.intervalMinutes`, Einstellungen → Allgemein; Toni,
//!     2026-11-09) so an open app stays current without the user touching
//!     anything. A change of the interval re-times the wait at once
//!     ([`CacheRefresher::interval_changed`]), without an extra pass.
//!   - **Manual refresh** — `trigger` kicks an immediate pass.
//!
//! Every container write notifies the host via
//! [`CacheObserver::cache_updated`] (the frontend invalidates the
//! matching view); pass start/end go through
//! [`CacheObserver::refresh_status`] so the toolbar can show a spinner +
//! "last updated". Refreshes are deduplicated against the per-read SWR
//! path via the shared [`RefreshCoordinator`].
//!
//! Construction ([`CacheRefresher::new`]) is deliberately split from the
//! scheduler ([`CacheRefresher::start_periodic`]): a host that does nothing
//! by itself, as in a test, builds the refresher without ever starting the
//! background loop.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Timelike, Utc};
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinSet;
use tracing::{debug, info, warn};

use cal_core::account_gate::{self as gate, Family, GateEntry, GateScope};
use cal_core::{CalendarFeature, ContactsFeature, DateRange, TasksFeature};

use super::{
    swr, tell_refreshed, Attempt, CacheObserver, CacheRefreshStatus, CacheStore, FailingAccount,
    PassOutcome, RefreshCoordinator, SyncScope,
};
use crate::account_traffic::for_a_refresh;
use crate::contact_sync::{ContactSyncCore, ContactSyncObserver};
use crate::db::SharedConn;
use crate::front::FrontWatch;
use crate::operations::Operations;
use crate::registry::AdapterRegistry;
use crate::user_prefs::UserPrefsRepo;

/// Rolling event window the warm pass preloads, relative to "now".
/// `pub(crate)` because the SWR full-resync path widens its fetch to this
/// same window (see [`swr::refresh_events`]) so a view-sized full fetch
/// can't clobber the warm cache down to a month.
pub(crate) const WINDOW_PAST_DAYS: i64 = 92; // ~3 months back
pub(crate) const WINDOW_FUTURE_DAYS: i64 = 366; // ~12 months ahead

/// Let the UI settle before the first (network-heavy, write-heavy) warm
/// pass. The first view already serves from the persisted cache, so there
/// is no rush — and the read pool means a view never blocks on the warm
/// pass's writes anyway. Delaying past the plugin-load + sync-adapter
/// restore burst keeps the user's first interactions on a clear runway.
const APP_START_DELAY: StdDuration = StdDuration::from_secs(8);

/// How many reads of one account a pass has on their way at once. They begin at the
/// account's pace ([`crate::account_traffic`]), so a longer gap leaves one at a time;
/// a container that hangs holds up neither the others nor the pass for long.
const ACCOUNT_READS: usize = 3;

/// `user_prefs` key: when the last pass finished.
pub const PREF_CACHE_LAST_REFRESHED_AT: &str = "cache.lastRefreshedAt";

pub struct CacheRefresher {
    registry: Arc<AdapterRegistry>,
    cache: Arc<CacheStore>,
    coord: Arc<RefreshCoordinator>,
    db: SharedConn,
    /// Who hears of the refresh's progress.
    observer: Arc<dyn CacheObserver>,
    /// Wakes the periodic loop for a manual / settings-driven pass.
    notify: Arc<Notify>,
    /// Wakes the periodic loop to measure its wait again, without a pass:
    /// the interval changed ([`Self::interval_changed`]).
    reschedule: Arc<Notify>,
    /// `true` while a pass runs, and across the queued follow-ups after it.
    /// A plain [`Self::warm_all`] while it is set does nothing when the
    /// running pass reads all it asks for ([`PassScope::covers`]); a
    /// [`Self::warm_all_queued`] records one follow-up instead.
    in_flight: Arc<Mutex<bool>>,
    /// How many passes were asked for that may not have begun ([`Asked`]).
    asked: AtomicUsize,
    /// Said as [`Self::in_flight`] is cleared, and once a pass that was asked for ran.
    idle: Notify,
    /// Sticky "a USER asked for the next pass" latch. `Notify` holds at
    /// most ONE permit, so a user's `trigger_account` and an automatic
    /// `trigger_background` arriving before the worker wakes collapse into
    /// a single pass — hence a latch that only the former SETS and the pass
    /// CONSUMES, never a value the later caller overwrites. Collapsing
    /// therefore resolves in the user's favour (forced), and forced-ness
    /// can never leak into a later, unrelated wake. Which accounts it
    /// forces ([`Forcing`]): collapsed requests force every account either
    /// forced.
    next_trigger: Arc<Mutex<Forcing>>,
    /// The accounts the CURRENT pass runs forced for (a manual refresh: all;
    /// an account change: that account). Set at the start of every pass, a
    /// queued follow-up included; read by the enumerate/refresh failure
    /// paths so a forced failure surfaces at once (see
    /// `CacheStore::mark_failure`). Single-flight makes this stable for a
    /// pass's duration; the concurrent per-read SWR path never touches it.
    pass_forcing: Arc<Mutex<Forcing>>,
    /// The accounts the CURRENT pass runs forced for in its contact reads
    /// alone: "Sync contacts now" asks for the address books, so a calendar
    /// that a follow-up merged with it reads is not forced by it.
    pass_contacts_forcing: Arc<Mutex<Forcing>>,
    /// The (account, family) pairs a busy provider turned away in the
    /// CURRENT pass (decision 271): the pass asks none of that family's
    /// remaining containers, and records nothing for them. As far as the
    /// answer reached: one about the whole account turns all its families
    /// away. Reset as each pass begins, so the next one asks again.
    busy_families: Arc<Mutex<std::collections::HashSet<(String, Family)>>>,
    /// Whether the running pass read anything successfully: a listing, or a
    /// container. Reset at the start of every pass; "nothing could be
    /// updated" is said only when it stayed false, not because every account
    /// has SOME failing container.
    pass_succeeded: Arc<AtomicBool>,
    /// Whether the running pass asked any account. Reset at the start of
    /// every pass.
    pass_asked: Arc<AtomicBool>,
    /// Whether the running pass left a family or a container unasked because
    /// the account gate held it: such a round counts like one the busy
    /// provider turned away (G15), so a pass that held every account ends
    /// as one that met the busy provider. With [`Self::pass_asked`], whether
    /// the pass could fail to update at all: a contacts-only pass with no
    /// address book asked and held nothing. Reset at the start of every
    /// pass.
    pass_held: Arc<AtomicBool>,
    /// A pass asked for through [`Self::warm_all_queued`] while another ran:
    /// `Some(forcing)` runs once more when the running pass ends. Bounded to
    /// one: any number of requests during a pass collapse into a single
    /// follow-up, forced for every account any of them forced.
    follow_up: Arc<Mutex<Option<PassRequest>>>,
    /// What the running pass reads. Set under `in_flight`'s lock whenever a
    /// pass is about to start, so a request that finds a pass running can
    /// tell whether that pass stands in for it ([`PassScope::covers`]).
    running_scope: Arc<Mutex<PassScope>>,
    /// Where a pass reports the contacts it read: "last synced" and the
    /// done signal of the contacts sync, which IS this refresh (Toni,
    /// 2026-11-09). Installed by the host ([`Self::set_contact_sync`]).
    contact_sync: Arc<Mutex<Option<ContactSync>>>,
    /// Last successful pass, kept in memory + mirrored to prefs.
    last_refreshed: Arc<Mutex<Option<DateTime<Utc>>>>,
}

/// Held until a pass that was asked for ran.
pub struct Asked(Arc<CacheRefresher>);

impl Drop for Asked {
    fn drop(&mut self) {
        self.0.asked.fetch_sub(1, Ordering::SeqCst);
        self.0.idle.notify_waiters();
    }
}

/// Which accounts a warm pass runs forced for: the user asked for them. A
/// manual refresh forces every account; a change of one account forces only
/// that one (Toni, 2026-10-23); the rest count as an automatic round. A
/// failure of a forced account shows at once instead of waiting for a
/// confirming second round (decision 271), and a wait the provider named
/// does not hold it (G5, G13, Toni 2026-12-19/20): a pass the user started
/// asks anyway.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Forcing {
    #[default]
    None,
    All,
    Accounts(std::collections::BTreeSet<String>),
}

impl Forcing {
    /// Forced for one account.
    pub fn account(id: &str) -> Self {
        Self::Accounts(std::collections::BTreeSet::from([id.to_string()]))
    }

    /// Two requests collapsed into one pass: forced for every account
    /// either forced.
    pub fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::All, _) | (_, Self::All) => Self::All,
            (Self::None, other) | (other, Self::None) => other,
            (Self::Accounts(mut one), Self::Accounts(two)) => {
                one.extend(two);
                Self::Accounts(one)
            }
        }
    }

    /// Whether a failure of `account` shows at once.
    pub fn covers(&self, account: &str) -> bool {
        match self {
            Self::None => false,
            Self::All => true,
            Self::Accounts(accounts) => accounts.contains(account),
        }
    }
}

impl From<bool> for Forcing {
    fn from(forced: bool) -> Self {
        if forced {
            Self::All
        } else {
            Self::None
        }
    }
}

/// What ended the periodic loop's wait ([`CacheRefresher::next_wake`]).
#[derive(Debug, PartialEq, Eq)]
enum Wake {
    Tick,
    /// The app is back in front.
    Back,
    Trigger,
    Retime,
}

/// What a pass reads. Every pass reads the contact lists; a contacts-only
/// one ("sync contacts now") reads nothing else. The read-only directories
/// (a GAL, Google's directory, Suggested People) are large and often have no
/// delta: a periodic pass reads them only when the user asked for it
/// (`contacts.includeReadOnlyOnSync`); the app-start pass, a manual refresh
/// and a change of an account read them as ever, and so does opening one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassScope {
    pub only_contacts: bool,
    pub read_only_directories: bool,
}

impl PassScope {
    /// Everything, directories included.
    pub const FULL: Self = Self {
        only_contacts: false,
        read_only_directories: true,
    };

    /// Two requests collapsed into one pass: it reads what either asked for.
    pub fn merge(self, other: Self) -> Self {
        Self {
            only_contacts: self.only_contacts && other.only_contacts,
            read_only_directories: self.read_only_directories || other.read_only_directories,
        }
    }

    /// Whether a pass of this scope reads everything `wanted` asks for.
    pub fn covers(self, wanted: Self) -> bool {
        (!self.only_contacts || wanted.only_contacts)
            && (self.read_only_directories || !wanted.read_only_directories)
    }

    /// What of `wanted` a running pass of this scope leaves out, or `None`
    /// when it reads it all. A pass that reads the calendars can only miss
    /// the directories, and a contacts-only pass with them makes up for
    /// that; a contacts-only pass misses whatever else `wanted` asks for.
    pub fn remainder(self, wanted: Self) -> Option<Self> {
        if self.covers(wanted) {
            None
        } else if self.only_contacts {
            Some(wanted)
        } else {
            Some(Self {
                only_contacts: true,
                read_only_directories: true,
            })
        }
    }
}

/// One asked-for pass: what it reads, and whose failures it shows at once.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PassRequest {
    scope: PassScope,
    /// Forced in every read ([`Forcing`]).
    forcing: Forcing,
    /// Forced in the contact reads alone ("Sync contacts now").
    contacts_forcing: Forcing,
}

impl PassRequest {
    fn new(forcing: Forcing, scope: PassScope) -> Self {
        Self {
            scope,
            forcing,
            contacts_forcing: Forcing::None,
        }
    }

    /// Two requests collapsed into one pass: it reads what either asked for,
    /// forced where either was.
    fn merge(self, other: Self) -> Self {
        Self {
            scope: self.scope.merge(other.scope),
            forcing: self.forcing.merge(other.forcing),
            contacts_forcing: self.contacts_forcing.merge(other.contacts_forcing),
        }
    }
}

impl RefreshTarget {
    /// The account a target belongs to, and the family of its reads.
    fn account_family(&self) -> (&str, Family) {
        match self {
            Self::Events { account, .. } => (account, Family::Calendars),
            Self::Tasks { account, .. } | Self::Sections { account, .. } => {
                (account, Family::Tasks)
            }
            Self::Contacts { account, .. } => (account, Family::Contacts),
        }
    }

    /// Whether its adapter is still the account's: another one may have come with
    /// other settings since the pass began, and is read in the pass after it.
    fn is_current(&self, registry: &AdapterRegistry) -> bool {
        match self {
            Self::Events {
                account, adapter, ..
            } => is_same(registry.calendar_adapter(account), adapter),
            Self::Tasks {
                account, adapter, ..
            }
            | Self::Sections {
                account, adapter, ..
            } => is_same(registry.task_adapter(account), adapter),
            Self::Contacts {
                account, adapter, ..
            } => is_same(registry.contact_adapter(account), adapter),
        }
    }

    /// The scope and container a target reads.
    fn scope_container(&self) -> (SyncScope, &str) {
        match self {
            Self::Events { cal_id, .. } => (SyncScope::Events, cal_id),
            Self::Tasks { list_id, .. } => (SyncScope::Tasks, list_id),
            Self::Sections { list_id, .. } => (SyncScope::Sections, list_id),
            Self::Contacts { list_id, .. } => (SyncScope::Contacts, list_id),
        }
    }
}

/// Whether `now`, the adapter the registry has, is `adapter` still.
fn is_same<A: ?Sized>(now: Option<Arc<A>>, adapter: &Arc<A>) -> bool {
    now.is_some_and(|now| Arc::ptr_eq(&now, adapter))
}

/// A host's contacts-sync status holder and its done-signal sink.
type ContactSync = (Arc<ContactSyncCore>, Arc<dyn ContactSyncObserver>);

/// One container queued for an items refresh in a warm pass. Collected during a
/// cheap enumeration pass so the TOTAL is known up front (for "fetched X of N"
/// progress) and the set can be refreshed concurrently.
enum RefreshTarget {
    Events {
        account: String,
        adapter: Arc<dyn CalendarFeature>,
        cal_id: String,
    },
    Tasks {
        account: String,
        adapter: Arc<dyn TasksFeature>,
        list_id: String,
    },
    /// A task list's SECTIONS. Shares the list's `TasksFeature` adapter
    /// (sections are enumerated via `list_sections` on the same trait), so
    /// it's queued right beside the list's `Tasks` target.
    Sections {
        account: String,
        adapter: Arc<dyn TasksFeature>,
        list_id: String,
    },
    Contacts {
        account: String,
        adapter: Arc<dyn ContactsFeature>,
        list_id: String,
    },
}

/// The adapters of one account a pass reads.
#[derive(Default)]
struct Order {
    calendars: Option<Arc<dyn CalendarFeature>>,
    tasks: Option<Arc<dyn TasksFeature>>,
    contacts: Option<Arc<dyn ContactsFeature>>,
}

/// How far a pass is.
struct Progress {
    /// When the pass before it ended.
    last: Option<String>,
    counts: Mutex<Counts>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Counts {
    /// The accounts whose containers are still being listed: until then nobody
    /// knows how many there are.
    listing: usize,
    total: u32,
    fetched: u32,
}

impl Progress {
    fn counts(&self) -> MutexGuard<'_, Counts> {
        self.counts.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// An account listed `containers` to read.
    fn listed(&self, containers: usize) {
        let mut counts = self.counts();
        counts.listing -= 1;
        counts.total += containers as u32;
    }

    fn fetched(&self) {
        self.counts().fetched += 1;
    }
}

impl CacheRefresher {
    /// Construct the refresher WITHOUT starting any background worker.
    /// The returned `Arc` is shared with the host so a manual-refresh
    /// command can drive a pass through the same in-flight guard. Call
    /// [`Self::start_periodic`] to enable the loop that reads by itself.
    pub fn new(
        registry: Arc<AdapterRegistry>,
        cache: Arc<CacheStore>,
        coord: Arc<RefreshCoordinator>,
        db: SharedConn,
        observer: Arc<dyn CacheObserver>,
    ) -> Arc<Self> {
        let initial_last = {
            let repo = UserPrefsRepo::new(&db);
            repo.get(PREF_CACHE_LAST_REFRESHED_AT)
                .ok()
                .flatten()
                .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                .map(|d| d.with_timezone(&Utc))
        };

        registry.set_cache(Arc::clone(&cache));
        Arc::new(Self {
            registry,
            cache,
            coord,
            db,
            observer,
            notify: Arc::new(Notify::new()),
            reschedule: Arc::new(Notify::new()),
            in_flight: Arc::new(Mutex::new(false)),
            asked: AtomicUsize::new(0),
            idle: Notify::new(),
            pass_forcing: Arc::new(Mutex::new(Forcing::None)),
            pass_contacts_forcing: Arc::new(Mutex::new(Forcing::None)),
            busy_families: Arc::new(Mutex::new(std::collections::HashSet::new())),
            pass_succeeded: Arc::new(AtomicBool::new(false)),
            pass_asked: Arc::new(AtomicBool::new(false)),
            pass_held: Arc::new(AtomicBool::new(false)),
            follow_up: Arc::new(Mutex::new(None)),
            running_scope: Arc::new(Mutex::new(PassScope::FULL)),
            contact_sync: Arc::new(Mutex::new(None)),
            // Unset until `trigger_account` latches it.
            next_trigger: Arc::new(Mutex::new(Forcing::None)),
            last_refreshed: Arc::new(Mutex::new(initial_last)),
        })
    }

    /// Start the background worker: a warm pass after `APP_START_DELAY`, or once
    /// the app comes to the front, then a `tokio::select!` loop that re-warms on
    /// the prefs-driven interval, on every return to the front, or whenever
    /// [`Self::trigger_account`] fires. Away from the front only the last of these
    /// does. Spawned onto `rt` so it never blocks a command.
    pub fn start_periodic(self: &Arc<Self>, rt: &tokio::runtime::Handle, mut front: FrontWatch) {
        let worker = self.clone();
        rt.spawn(async move {
            // Let the UI settle before the first (network-heavy) warm pass — but a
            // trigger short-circuits the wait, so a cache-generation reset or an
            // account signed in to in these first seconds is read AT ONCE instead
            // of after the full delay. A frontend that says when it is in front
            // has its first screen by then.
            let before = *worker
                .last_refreshed
                .lock()
                .expect("cache refresher poisoned");
            let there = front.is();
            let woken = tokio::select! {
                _ = tokio::time::sleep(APP_START_DELAY), if there => false,
                () = front.until(true), if !there => false,
                _ = worker.notify.notified() => true,
            };
            info!(target: "aperio::cache", woken, "running app-start cache warm pass");
            // The app-start pass is NOT forced on its own: it is the one most
            // prone to a network-not-ready blip, so its failures must be
            // confirmed by a second attempt before they surface. Unless
            // `trigger_account` cut the delay short: THIS pass then serves it,
            // and runs forced for that account. CONSUME the latch, so it cannot
            // force an unrelated later pass. Automatic wakes
            // (`trigger_background`, the cache-generation reset at launch)
            // never set it.
            if woken || !there {
                // Queued, like every wake below: a pass another caller runs
                // ("sync contacts now" on the command's task) must not swallow
                // it, nor one the system let a phone make hours ago.
                worker.warm_all_queued(worker.take_trigger()).await;
            } else if *worker
                .last_refreshed
                .lock()
                .expect("cache refresher poisoned")
                == before
            {
                // A pass somebody asked for meanwhile ("refresh now", an account
                // that arrived through sync) read everything: it stands in for
                // this one, whether it is through or still under way.
                worker.warm_all(Forcing::None).await;
            }

            loop {
                match worker.next_wake(&mut front).await {
                    Wake::Tick => {
                        debug!(target: "aperio::cache", "periodic cache warm tick");
                        worker.warm_periodic().await;
                    }
                    // Queued: a pass from before the app left may still hang.
                    Wake::Back => {
                        debug!(target: "aperio::cache", "cache warm on the return to the front");
                        worker.warm_periodic_queued().await;
                    }
                    // The interval changed: measure the wait again.
                    Wake::Retime => continue,
                    Wake::Trigger => {
                        // Forced only when the wake came from a USER action
                        // (`trigger_account`); an automatic wake (`trigger_background`,
                        // e.g. accounts that just arrived over sync) still
                        // needs its failures confirmed.
                        // CONSUME the latch: a collapsed forced+background
                        // pair resolves as forced, and the flag can't leak
                        // into the next automatic wake.
                        // Queued: a trigger means the data changed after a
                        // running pass may have read past it — that pass,
                        // run by another caller, never stands in for it.
                        let forcing = worker.take_trigger();
                        debug!(target: "aperio::cache", ?forcing, "cache warm trigger");
                        worker.warm_all_queued(forcing).await;
                    }
                }
            }
        });
    }

    /// What ends the periodic loop's wait: the interval ran out or the app is
    /// back in front, a pass was asked for, or the interval changed (or the app
    /// left) and the wait is measured again.
    async fn next_wake(&self, front: &mut FrontWatch) -> Wake {
        let interval = crate::user_prefs::sync_interval(&self.db);
        let there = front.is();
        tokio::select! {
            _ = tokio::time::sleep(interval), if there => Wake::Tick,
            () = front.until(!there) => if there { Wake::Retime } else { Wake::Back },
            _ = self.notify.notified() => Wake::Trigger,
            _ = self.reschedule.notified() => Wake::Retime,
        }
    }

    /// The refresh interval changed (here, or on another device): the
    /// periodic loop measures its wait again from now, without a pass.
    pub fn interval_changed(&self) {
        self.reschedule.notify_one();
    }

    /// Wake the worker for an immediate pass after a change of ONE account
    /// (added, edited, reconnected): it runs forced for that account, so its
    /// failures surface at once instead of waiting for a confirming second
    /// attempt, and counts as an automatic round for the others (Toni,
    /// 2026-10-23), so an unchanged account the provider is busy for does not
    /// warn after one round (decision 271).
    pub fn trigger_account(&self, account_id: &str) {
        self.latch(Forcing::account(account_id));
        self.notify.notify_one();
    }

    fn latch(&self, forcing: Forcing) {
        let mut next = self.next_trigger.lock().expect("cache refresher poisoned");
        let before = std::mem::take(&mut *next);
        *next = before.merge(forcing);
    }

    /// CONSUME the latch, so it cannot force an unrelated later pass.
    fn take_trigger(&self) -> Forcing {
        std::mem::take(&mut *self.next_trigger.lock().expect("cache refresher poisoned"))
    }

    /// Wake the worker for an immediate pass that is NOT a user action —
    /// e.g. accounts that just arrived over sync and need their first
    /// listing. Runs UN-forced: a network blip during it must still be
    /// confirmed by a second attempt before it surfaces, exactly like the
    /// app-start / periodic pass (auth failures surface immediately
    /// either way).
    pub fn trigger_background(&self) {
        // Deliberately does NOT touch the latch: it must never downgrade a
        // user request that is already waiting for the same wake.
        self.notify.notify_one();
    }

    pub fn status(&self) -> CacheRefreshStatus {
        CacheRefreshStatus {
            refreshing: *self.in_flight.lock().expect("cache refresher poisoned"),
            last_refreshed_at: self
                .last_refreshed
                .lock()
                .expect("cache refresher poisoned")
                .map(|d| d.to_rfc3339()),
            // Live progress rides the refresh_status STREAM during a pass; a
            // point-in-time query carries no target counts, and no outcome
            // (the error surface is the lasting record of what failed).
            total_targets: None,
            fetched_targets: None,
            outcome: None,
        }
    }

    /// One full warm pass over every external account: enumerate the containers,
    /// then refresh their items with bounded concurrency so a slow provider can't
    /// gate the rest. Dedup-guarded; runs on the background runtime so it never
    /// blocks a command.
    /// `forcing` = which accounts an explicit user action asked for
    /// ([`Forcing`]): every one after a manual refresh, the listed ones after
    /// a change of an account, none on the app-start or periodic schedule.
    /// A forced account's failures surface on the error screen at once
    /// instead of waiting for a confirming second attempt; every other
    /// account counts as an automatic round (see `CacheStore::mark_failure`).
    pub async fn warm_all(self: &Arc<Self>, forcing: impl Into<Forcing>) {
        self.warm_scoped(PassRequest::new(forcing.into(), PassScope::FULL))
            .await;
    }

    /// A pass on the refresh interval's schedule: everything but the read-only
    /// directories, unless the user asked for those too.
    pub async fn warm_periodic(self: &Arc<Self>) {
        self.warm_scoped(PassRequest::new(Forcing::None, self.periodic_scope()))
            .await;
    }

    /// [`Self::warm_periodic`] for the phone's OS background round and its return
    /// to the front, which must not be lost (see [`Self::warm_all_queued`]).
    pub async fn warm_periodic_queued(self: &Arc<Self>) {
        self.queued(
            PassRequest::new(Forcing::None, self.periodic_scope()),
            false,
        )
        .await;
    }

    /// For a pass that is about to run on a task of its own: from here on until it ran,
    /// [`Self::settled`] waits for it.
    pub fn asked(self: &Arc<Self>) -> Asked {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Asked(Arc::clone(self))
    }

    /// Until every account was asked: with a pass of the interval's kind, which joins one that
    /// is running, or without (`reads`) only until those that run are through. One that did
    /// not answer stands as it was read before. `false` where that takes longer than `within`;
    /// the pass goes on.
    pub async fn settled(self: &Arc<Self>, reads: bool, within: StdDuration) -> bool {
        let refresher = Arc::clone(self);
        let pass = tokio::spawn(async move {
            if reads {
                refresher.warm_periodic().await;
            }
        });
        let through = async {
            if let Err(err) = pass.await {
                warn!(target: "aperio::cache", %err, "a pass broke off");
            }
            loop {
                let idle = self.idle.notified();
                tokio::pin!(idle);
                // Before the look: said between the two it would be missed.
                idle.as_mut().enable();
                let is_asked = self.asked.load(Ordering::SeqCst) > 0;
                if !is_asked && !self.status().refreshing {
                    return;
                }
                idle.await;
            }
        };
        tokio::time::timeout(within, through).await.is_ok()
    }

    fn periodic_scope(&self) -> PassScope {
        PassScope {
            only_contacts: false,
            read_only_directories: crate::contact_sync::include_read_only_on_sync(&self.db),
        }
    }

    /// "Sync contacts now": the contact lists alone, the read-only
    /// directories with them when `include_read_only` says so. Forced in its
    /// contact reads, as a user action is, and queued behind a running pass,
    /// never dropped — the user pressed a button. `true` when its pass ran
    /// within this call, `false` when it waits behind the running one; its
    /// `contacts_synced` follows either way. A pass others queued meanwhile
    /// runs on afterwards without holding up the caller.
    pub async fn warm_contacts(self: &Arc<Self>, include_read_only: bool) -> bool {
        let request = PassRequest {
            scope: PassScope {
                only_contacts: true,
                read_only_directories: include_read_only,
            },
            forcing: Forcing::None,
            contacts_forcing: Forcing::All,
        };
        self.queued(request, true).await
    }

    /// Single-flight: a request that lands while a pass is still running
    /// bails when that pass reads everything it asks for; otherwise only
    /// what the running one leaves out ([`PassScope::remainder`]: the
    /// directories, or all but the contacts) follows it as the queued pass.
    async fn warm_scoped(self: &Arc<Self>, request: PassRequest) {
        {
            let mut guard = self.in_flight.lock().expect("cache refresher poisoned");
            if *guard {
                let running = *self.running_scope.lock().expect("cache refresher poisoned");
                if let Some(rest) = running.remainder(request.scope) {
                    self.queue_follow_up(PassRequest {
                        scope: rest,
                        ..request
                    });
                }
                return;
            }
            *guard = true;
            *self.running_scope.lock().expect("cache refresher poisoned") = request.scope;
        }
        self.run_passes(request, false).await;
    }

    /// Record a pass to run once the running one ends, merged into one
    /// already waiting. The caller holds `in_flight`'s lock.
    fn queue_follow_up(&self, request: PassRequest) {
        let mut follow_up = self.follow_up.lock().expect("cache refresher poisoned");
        *follow_up = Some(match follow_up.take() {
            Some(waiting) => waiting.merge(request),
            None => request,
        });
    }

    /// Install where a pass reports the contacts it read (see
    /// [`ContactSyncCore`]): each host does, once, after construction.
    pub fn set_contact_sync(
        &self,
        core: Arc<ContactSyncCore>,
        observer: Arc<dyn ContactSyncObserver>,
    ) {
        *self.contact_sync.lock().expect("cache refresher poisoned") = Some((core, observer));
    }

    /// Install the changes that wait: each host does, once, after construction.
    /// A pass over the calendars and tasks sends what waits for an account that
    /// is forced ([`Operations::go_along`]), and has the others looked at once it
    /// read them.
    pub fn set_operations(&self, operations: Arc<Operations>) {
        self.coord.set_operations(operations);
    }

    /// [`Self::warm_all`] for a request that must not be lost.
    ///
    /// `warm_all` drops a request that arrives while a pass runs, which is
    /// right for a periodic tick and wrong for "the data just changed": that
    /// request is about data the running pass may already have read past. A
    /// wake of the worker is kept by its `Notify`; a manual refresh, an account
    /// reset or a fresh OS grant that landed during the launch pass simply never
    /// happened. Here the request waits, and the running pass runs once more
    /// when it ends.
    ///
    /// The worker's next pass is a whole interval from now, whoever asked.
    pub async fn warm_all_queued(self: &Arc<Self>, forcing: impl Into<Forcing>) {
        self.reschedule.notify_one();
        self.queued(PassRequest::new(forcing.into(), PassScope::FULL), false)
            .await;
    }

    /// [`Self::warm_all_queued`] for any request: queued requests collapse
    /// into one follow-up that reads what any of them asked for. `true` when
    /// the pass ran within this call, `false` when it was queued.
    /// `hand_off`: the passes queued during this one run on a task of their
    /// own instead of within the call.
    async fn queued(self: &Arc<Self>, request: PassRequest, hand_off: bool) -> bool {
        {
            let mut guard = self.in_flight.lock().expect("cache refresher poisoned");
            if *guard {
                self.queue_follow_up(request);
                return false;
            }
            *guard = true;
            *self.running_scope.lock().expect("cache refresher poisoned") = request.scope;
        }
        self.run_passes(request, hand_off).await;
        true
    }

    /// Run passes while one is queued behind the current one. `in_flight`
    /// stays set across them, and the indicator hears "finished" once.
    /// `hand_off`: after the first pass, the queued ones run on a task of
    /// their own (see [`Self::spawn_passes`]) and this call returns.
    async fn run_passes(self: &Arc<Self>, mut request: PassRequest, hand_off: bool) {
        loop {
            let (total, contacts) = self.pass(&request).await;
            // Before the lock below: a read here must not widen the gap
            // between clearing `in_flight` and saying "finished".
            let outcome = self.pass_outcome();
            // Under the same lock that queues a follow-up, so a request is
            // either taken here or finds the flag cleared and runs itself.
            let next = {
                let mut in_flight = self.in_flight.lock().expect("cache refresher poisoned");
                let next = self
                    .follow_up
                    .lock()
                    .expect("cache refresher poisoned")
                    .take();
                match &next {
                    Some(queued) => {
                        *self.running_scope.lock().expect("cache refresher poisoned") =
                            queued.scope;
                    }
                    None => {
                        *in_flight = false;
                        self.idle.notify_waiters();
                    }
                }
                next
            };
            // The contacts sync is this pass: say so where its status lives
            // — still running when the next pass, which reads them too,
            // follows at once.
            if let Some((core, observer)) = contacts {
                core.finish_pass(next.is_some(), &*observer);
            }
            match next {
                Some(queued) => {
                    debug!(target: "aperio::cache", request = ?queued, "a queued cache warm pass follows");
                    if hand_off {
                        self.spawn_passes(queued);
                        return;
                    }
                    request = queued;
                }
                None => {
                    // A contacts-only pass leaves "last updated" as it was.
                    let last = self.status().last_refreshed_at;
                    self.emit_status(false, last, Some(total), Some(total), outcome);
                    debug!(target: "aperio::cache", "cache warm pass complete");
                    return;
                }
            }
        }
    }

    /// Run `request` and whatever queues behind it on a task of its own;
    /// `in_flight` stays set across the hand-over.
    fn spawn_passes(self: &Arc<Self>, request: PassRequest) {
        let me = Arc::clone(self);
        tokio::spawn(async move { me.run_passes(request, false).await });
    }

    /// One pass; the caller holds `in_flight`. Returns the number of
    /// containers it read and, when installed, where its contacts report.
    async fn pass(self: &Arc<Self>, request: &PassRequest) -> (u32, Option<ContactSync>) {
        let scope = request.scope;
        let contact_sync = self
            .contact_sync
            .lock()
            .expect("cache refresher poisoned")
            .clone();
        if let Some((core, _)) = &contact_sync {
            core.begin_pass();
        }
        // Record the pass's forced-ness for the failure paths. Safe under
        // single-flight: only this pass writes it, and the concurrent SWR
        // path records its own failures through `mark_failure` with
        // `Attempt::Read`, where a busy answer does not count and pauses the
        // container (`busy_paused`).
        *self.pass_forcing.lock().expect("cache refresher poisoned") = request.forcing.clone();
        *self
            .pass_contacts_forcing
            .lock()
            .expect("cache refresher poisoned") = request.contacts_forcing.clone();
        self.pass_succeeded.store(false, Ordering::Relaxed);
        self.pass_asked.store(false, Ordering::Relaxed);
        self.pass_held.store(false, Ordering::Relaxed);
        self.busy_families
            .lock()
            .expect("busy families poisoned")
            .clear();
        let last = self.status().last_refreshed_at;
        // Spinner on immediately; the target total isn't known until the cheap
        // enumeration below completes.
        self.emit_status(true, last.clone(), None, None, None);

        // Whole-second endpoints: the window crosses the mobile FFI as
        // RFC-3339 strings and the iOS EventKit bridge's ISO-8601 parser
        // rejects fractional seconds (a raw Utc::now() endpoint made every
        // device-calendar warm fetch throw "invalid event range").
        let now = Utc::now().with_nanosecond(0).unwrap_or_else(Utc::now);
        let window = DateRange::new(
            now - Duration::days(WINDOW_PAST_DAYS),
            now + Duration::days(WINDOW_FUTURE_DAYS),
        );

        // The accounts go beside one another: none waits for a slow one. The
        // total is known once each has listed its containers, and the indicator
        // reports "fetched X of N" from then on.
        if !scope.only_contacts {
            if let Some(operations) = self.coord.operations() {
                operations.go_along(&request.forcing);
            }
        }
        let accounts = self.accounts_to_read(scope);
        let progress = Arc::new(Progress {
            last,
            counts: Mutex::new(Counts {
                listing: accounts.len(),
                ..Counts::default()
            }),
        });
        self.emit_progress(&progress);
        let mut orders = JoinSet::new();
        for (account, order) in accounts {
            let me = Arc::clone(self);
            let progress = Arc::clone(&progress);
            orders.spawn(async move {
                me.refresh_account(&account, order, scope, window, &progress)
                    .await;
            });
        }
        while orders.join_next().await.is_some() {}
        let total = progress.counts().total;

        // Stamp completion (in memory + prefs so the indicator survives a
        // restart with a meaningful "last updated"). Not after a
        // contacts-only pass: the calendars and task lists were not read.
        if !scope.only_contacts {
            let completed = Utc::now();
            *self
                .last_refreshed
                .lock()
                .expect("cache refresher poisoned") = Some(completed);
            let repo = UserPrefsRepo::new(&self.db);
            let _ = repo.set(PREF_CACHE_LAST_REFRESHED_AT, &completed.to_rfc3339());
        }
        (total, contact_sync)
    }

    /// What a pass reads, by account.
    fn accounts_to_read(&self, scope: PassScope) -> BTreeMap<String, Order> {
        let mut accounts: BTreeMap<String, Order> = BTreeMap::new();
        if !scope.only_contacts {
            for (account, adapter) in self.registry.snapshot_calendar_adapters() {
                accounts.entry(account).or_default().calendars = Some(adapter);
            }
            for (account, adapter) in self.registry.snapshot_task_adapters() {
                accounts.entry(account).or_default().tasks = Some(adapter);
            }
        }
        for (account, adapter) in self.registry.snapshot_contact_adapters() {
            accounts.entry(account).or_default().contacts = Some(adapter);
        }
        accounts
    }

    /// The order "refresh this account" (E2): its containers are listed (cheap
    /// calls, which name what is to be read) and then read, a few at once. The
    /// shared [`RefreshCoordinator`] still dedups against any per-read SWR refresh.
    async fn refresh_account(
        self: &Arc<Self>,
        account: &str,
        order: Order,
        scope: PassScope,
        window: DateRange,
        progress: &Arc<Progress>,
    ) {
        let mut targets = Vec::new();
        if let Some(adapter) = order.calendars {
            let listing = self.enumerate_calendars(account, adapter, &mut targets);
            self.paced(account, Family::Calendars, listing).await;
        }
        if let Some(adapter) = order.tasks {
            let listing = self.enumerate_task_lists(account, adapter, &mut targets);
            self.paced(account, Family::Tasks, listing).await;
        }
        if let Some(adapter) = order.contacts {
            let directories = scope.read_only_directories;
            let listing = self.enumerate_contact_lists(account, adapter, directories, &mut targets);
            self.paced(account, Family::Contacts, listing).await;
        }
        progress.listed(targets.len());
        self.emit_progress(progress);

        let reads = Arc::new(Semaphore::new(ACCOUNT_READS));
        let mut set = JoinSet::new();
        for target in targets {
            let me = Arc::clone(self);
            let (reads, progress) = (Arc::clone(&reads), Arc::clone(progress));
            set.spawn(async move {
                // Bound in-flight refreshes; the permit is held for the fetch.
                let Ok(_permit) = reads.acquire_owned().await else {
                    return;
                };
                let (account, family) = target.account_family();
                let account = account.to_owned();
                let read = me.refresh_one(target, window);
                me.paced(&account, family, read).await;
                progress.fetched();
                me.emit_progress(&progress);
            });
        }
        while set.join_next().await.is_some() {}
        // A read that arrived ended the account's pause.
        if !scope.only_contacts {
            self.coord.look_at_what_waits();
        }
    }

    /// `read` at the account's pace, and not beside its changes on their way
    /// ([`crate::account_traffic`]). It claims its container only once these are
    /// through: until then a view may read it, and what is sent now is not taken
    /// for a change that came after the read.
    async fn paced<T>(&self, account: &str, family: Family, read: impl Future<Output = T>) -> T {
        drop(self.cache.traffic(account).to_read().await);
        for_a_refresh(self.by_hand(account, family), read).await
    }

    async fn enumerate_calendars(
        &self,
        account: &str,
        adapter: Arc<dyn CalendarFeature>,
        out: &mut Vec<RefreshTarget>,
    ) {
        if self.turned_away(account, Family::Calendars)
            || self.held_round(account, Family::Calendars)
        {
            return;
        }
        self.pass_asked.store(true, Ordering::Relaxed);
        // Taken before the fetch: a write landing while it runs must not
        // be paused by its busy answer (decision 271).
        let generation = self
            .cache
            .refresh_generation(account, SyncScope::Calendars, "");
        let listed = adapter.list_calendars().await;
        if !is_same(self.registry.calendar_adapter(account), &adapter) {
            return;
        }
        match listed {
            Ok(cals) => {
                self.pass_succeeded.store(true, Ordering::Relaxed);
                for c in &cals {
                    self.registry.note_calendar_route(&c.id, account);
                }
                // Only notify when the listing actually changed — a
                // no-op warm pass must not trigger frontend reloads.
                if self
                    .cache
                    .replace_calendars_if_current(account, &cals, generation)
                    .unwrap_or(true)
                {
                    self.emit_updated(SyncScope::Calendars, account, "");
                }
                for cal in cals {
                    out.push(RefreshTarget::Events {
                        account: account.to_owned(),
                        adapter: adapter.clone(),
                        cal_id: cal.id,
                    });
                }
            }
            Err(err) => {
                self.failed(account, SyncScope::Calendars, "", &err, generation);
            }
        }
    }

    async fn enumerate_task_lists(
        &self,
        account: &str,
        adapter: Arc<dyn TasksFeature>,
        out: &mut Vec<RefreshTarget>,
    ) {
        if self.turned_away(account, Family::Tasks) || self.held_round(account, Family::Tasks) {
            return;
        }
        self.pass_asked.store(true, Ordering::Relaxed);
        // Taken before the fetch: a write landing while it runs must not
        // be paused by its busy answer (decision 271).
        let generation = self
            .cache
            .refresh_generation(account, SyncScope::TaskLists, "");
        let listed = adapter.list_task_lists().await;
        if !is_same(self.registry.task_adapter(account), &adapter) {
            return;
        }
        match listed {
            Ok(lists) => {
                self.pass_succeeded.store(true, Ordering::Relaxed);
                for l in &lists {
                    self.registry.note_task_list_route(&l.id, account);
                }
                if self
                    .cache
                    .replace_task_lists_if_current(account, &lists, generation)
                    .unwrap_or(true)
                {
                    self.emit_updated(SyncScope::TaskLists, account, "");
                }
                for list in lists {
                    // Warm the list's tasks AND its sections — both ride the
                    // same TasksFeature adapter, so a section warm costs one
                    // extra `list_sections` per external list.
                    out.push(RefreshTarget::Tasks {
                        account: account.to_owned(),
                        adapter: adapter.clone(),
                        list_id: list.id.clone(),
                    });
                    out.push(RefreshTarget::Sections {
                        account: account.to_owned(),
                        adapter: adapter.clone(),
                        list_id: list.id,
                    });
                }
            }
            Err(err) => {
                self.failed(account, SyncScope::TaskLists, "", &err, generation);
            }
        }
    }

    async fn enumerate_contact_lists(
        &self,
        account: &str,
        adapter: Arc<dyn ContactsFeature>,
        read_only_directories: bool,
        out: &mut Vec<RefreshTarget>,
    ) {
        // Unasked, its contacts are neither synced nor failed.
        if self.turned_away(account, Family::Contacts) || self.held_round(account, Family::Contacts)
        {
            return;
        }
        self.pass_asked.store(true, Ordering::Relaxed);
        // Taken before the fetch: a write landing while it runs must not
        // be paused by its busy answer (decision 271).
        let generation = self
            .cache
            .refresh_generation(account, SyncScope::ContactLists, "");
        let listed = adapter.list_contact_lists().await;
        if !is_same(self.registry.contact_adapter(account), &adapter) {
            return;
        }
        match listed {
            Ok(lists) => {
                self.pass_succeeded.store(true, Ordering::Relaxed);
                for l in &lists {
                    self.registry.note_contact_list_route(&l.id, account);
                }
                if self
                    .cache
                    .replace_contact_lists_if_current(account, &lists, generation)
                    .unwrap_or(true)
                {
                    self.emit_updated(SyncScope::ContactLists, account, "");
                }
                for list in lists {
                    // A read-only directory is listed, but its contents
                    // are read only when this pass asks for them.
                    if list.read_only && !read_only_directories {
                        continue;
                    }
                    out.push(RefreshTarget::Contacts {
                        account: account.to_owned(),
                        adapter: adapter.clone(),
                        list_id: list.id,
                    });
                }
            }
            Err(err) => {
                self.failed(account, SyncScope::ContactLists, "", &err, generation);
            }
        }
    }

    /// Refresh one container's items, deduped against the per-read SWR path via
    /// the shared coordinator. A claim miss means a per-read refresh is already
    /// handling it — skip without releasing (we never claimed).
    async fn refresh_one(&self, target: RefreshTarget, window: DateRange) {
        if !target.is_current(&self.registry) {
            return;
        }
        // A busy provider turned this family of the account away earlier in
        // the pass: asking its other containers now would only be turned away
        // too (decision 271).
        if self.family_busy(&target) {
            return;
        }
        // Nor while the gate holds it: a wait named since the listing, in
        // this pass or by a read beside it (G1). Unasked, the round counts as
        // one that met the busy provider (G15), and as that one would: on
        // the first container held, the rest of what the wait reaches spared
        // (review round 2 of #344), save a family the pass reads by hand,
        // which the gate does not hold (G5, review round 3). The first is
        // the one that spares its family: targets of the family that passed
        // the check above at once count no more (review round 4). Never on a
        // list's sections: they are read beside its tasks, of no provider
        // where the adapter has none.
        let (account, family) = target.account_family();
        if let Some((gate, entry)) = self.held(account, family) {
            self.pass_held.store(true, Ordering::Relaxed);
            let (scope, container) = target.scope_container();
            if scope == SyncScope::Sections {
                return;
            }
            let spared: Vec<Family> = gate
                .families()
                .into_iter()
                .filter(|family| !self.by_hand(account, *family))
                .collect();
            let first = {
                let mut busy = self.busy_families.lock().expect("busy families poisoned");
                let first = !busy.contains(&(account.to_string(), family));
                for family in spared {
                    busy.insert((account.to_string(), family));
                }
                first
            };
            if !first {
                return;
            }
            if let Err(err) = self
                .cache
                .held_container(account, scope, container, gate, &entry)
            {
                warn!(target: "aperio::cache", account, error = %err, "a held round could not be counted");
            }
            return;
        }
        match target {
            RefreshTarget::Events {
                account,
                adapter,
                cal_id,
            } => {
                let key = format!("events:{account}:{cal_id}");
                // Generation-aware: a refresh started before the container
                // changed cannot answer for the change (see `RefreshCoordinator::claim`).
                let generation =
                    self.cache
                        .refresh_generation(&account, SyncScope::Events, &cal_id);
                let Some(_claim) = self.coord.claim(&key, generation, window, None) else {
                    return;
                };
                match swr::refresh_events(&self.cache, adapter.as_ref(), &account, &cal_id, window)
                    .await
                {
                    // `false` = content identical — skip the notification so a
                    // no-op warm pass stays UI-silent.
                    Ok(changed) => {
                        self.pass_succeeded.store(true, Ordering::Relaxed);
                        if changed {
                            self.emit_updated(SyncScope::Events, &account, &cal_id);
                        }
                    }
                    Err(err) => {
                        self.failed(&account, SyncScope::Events, &cal_id, &err, generation);
                    }
                }
            }
            RefreshTarget::Tasks {
                account,
                adapter,
                list_id,
            } => {
                let key = format!("tasks:{account}:{list_id}");
                // Generation-aware: a refresh started before the container
                // changed cannot answer for the change (see `RefreshCoordinator::claim`).
                let generation =
                    self.cache
                        .refresh_generation(&account, SyncScope::Tasks, &list_id);
                let Some(_claim) = self.coord.claim(&key, generation, window, None) else {
                    return;
                };
                match swr::refresh_tasks(&self.cache, adapter.as_ref(), &account, &list_id).await {
                    Ok(changed) => {
                        self.pass_succeeded.store(true, Ordering::Relaxed);
                        if changed {
                            self.emit_updated(SyncScope::Tasks, &account, &list_id);
                        }
                    }
                    Err(err) => {
                        self.failed(&account, SyncScope::Tasks, &list_id, &err, generation);
                    }
                }
            }
            RefreshTarget::Sections {
                account,
                adapter,
                list_id,
            } => {
                let key = format!("sections:{account}:{list_id}");
                // Generation-aware: a refresh started before the container
                // changed cannot answer for the change (see `RefreshCoordinator::claim`).
                let generation =
                    self.cache
                        .refresh_generation(&account, SyncScope::Sections, &list_id);
                let Some(_claim) = self.coord.claim(&key, generation, window, None) else {
                    return;
                };
                match swr::refresh_sections(&self.cache, adapter.as_ref(), &account, &list_id).await
                {
                    Ok(changed) => {
                        self.pass_succeeded.store(true, Ordering::Relaxed);
                        if changed {
                            self.emit_updated(SyncScope::Sections, &account, &list_id);
                        }
                    }
                    Err(err) => {
                        self.failed(&account, SyncScope::Sections, &list_id, &err, generation);
                    }
                }
            }
            RefreshTarget::Contacts {
                account,
                adapter,
                list_id,
            } => {
                let key = format!("contacts:{account}:{list_id}");
                // Generation-aware: a refresh started before the container
                // changed cannot answer for the change (see `RefreshCoordinator::claim`).
                let generation =
                    self.cache
                        .refresh_generation(&account, SyncScope::Contacts, &list_id);
                let Some(_claim) = self.coord.claim(&key, generation, window, None) else {
                    return;
                };
                match swr::refresh_contacts(&self.cache, adapter.as_ref(), &account, &list_id).await
                {
                    Ok(changed) => {
                        self.pass_succeeded.store(true, Ordering::Relaxed);
                        if changed {
                            self.emit_updated(SyncScope::Contacts, &account, &list_id);
                            // A contacts change can also change the CALENDAR
                            // LISTING: §10.3 birthday calendars are synthesised
                            // per contact list that has at least one contact
                            // with a birthday, and for external accounts
                            // `list_birthday_calendars` reads the CACHE only.
                            // Without this the freshly-cached contacts never
                            // reach the calendar list — the birthday calendar
                            // stayed missing for the whole session and only
                            // appeared one app start LATER (when the startup
                            // listing finally saw the cached contacts).
                            // Account-wide signal, so no container id.
                            self.emit_updated(SyncScope::Calendars, &account, "");
                        }
                    }
                    Err(err) => {
                        self.failed(&account, SyncScope::Contacts, &list_id, &err, generation);
                    }
                }
            }
        }
    }

    /// Whether a busy provider turned this target's family of its account
    /// away earlier in the pass.
    fn family_busy(&self, target: &RefreshTarget) -> bool {
        let (account, family) = target.account_family();
        self.turned_away(account, family)
    }

    /// Whether a busy provider turned `family` of `account` away earlier in
    /// the pass: an answer about the whole account spares the listings of
    /// its other families too, and records nothing for them (decision 271).
    fn turned_away(&self, account: &str, family: Family) -> bool {
        self.busy_families
            .lock()
            .expect("busy families poisoned")
            .contains(&(account.to_string(), family))
    }

    /// Whether the pass runs by hand for `family` of `account`: forced for
    /// it in every read, or in its contact reads alone ("Sync contacts
    /// now"), so a calendar that a follow-up merged with that request reads
    /// is not.
    fn by_hand(&self, account: &str, family: Family) -> bool {
        self.pass_forcing
            .lock()
            .expect("cache refresher poisoned")
            .covers(account)
            || (family == Family::Contacts
                && self
                    .pass_contacts_forcing
                    .lock()
                    .expect("cache refresher poisoned")
                    .covers(account))
    }

    /// What the account gate holds of `family` at `account` for this pass:
    /// `None` where it holds nothing, or the pass runs by hand for it (G5,
    /// G13).
    fn held(&self, account: &str, family: Family) -> Option<(GateScope, GateEntry)> {
        if self.by_hand(account, family) {
            return None;
        }
        self.cache.held_family(account, family)
    }

    /// Whether the gate holds `family` of `account` for this pass ([`Self::held`]).
    /// A held family is not asked, and the round counts as one that met the
    /// busy provider (G15).
    fn held_round(&self, account: &str, family: Family) -> bool {
        let Some((scope, entry)) = self.held(account, family) else {
            return false;
        };
        self.pass_held.store(true, Ordering::Relaxed);
        debug!(
            target: "aperio::cache",
            account,
            family = family.word(),
            "the provider named a wait; this round does not ask",
        );
        if let Err(err) = self.cache.held_round(account, family, scope, &entry) {
            warn!(target: "aperio::cache", account, error = %err, "a held round could not be counted");
        }
        true
    }

    /// Record a failed attempt of this pass, and log it when it is news:
    /// the container was not failing, or fails differently now. An account
    /// that keeps failing the same way says so once, not on every pass.
    ///
    /// `generation` is the one the attempt was claimed at; a listing, which
    /// is not claimed, gives the one it had when its fetch started.
    fn failed(
        &self,
        account: &str,
        scope: SyncScope,
        container: &str,
        err: &cal_core::Error,
        generation: u64,
    ) {
        let family = super::family_of(scope);
        let attempt = if self.by_hand(account, family) {
            Attempt::Forced { generation }
        } else {
            Attempt::Background { generation }
        };
        if let Some(reach) = gate::busy_scope(err, Some(family)) {
            let mut busy = self.busy_families.lock().expect("busy families poisoned");
            for family in reach.families() {
                busy.insert((account.to_string(), family));
            }
        }
        let news = self
            .cache
            .mark_failure(account, scope, container, err, attempt)
            .unwrap_or(true);
        if news {
            tracing::warn!(
                target: "aperio::cache",
                scope = scope.as_str(),
                account,
                container,
                %err,
                "refresh failed",
            );
        }
    }

    fn emit_updated(&self, scope: SyncScope, account: &str, container: &str) {
        tell_refreshed(&*self.observer, &self.cache, scope, account, container);
    }

    fn emit_progress(&self, progress: &Progress) {
        // Held while it is said, so what is said later is never less.
        let counts = progress.counts();
        let total = (counts.listing == 0).then_some(counts.total);
        let fetched = total.map(|_| counts.fetched);
        self.emit_status(true, progress.last.clone(), total, fetched, None);
    }

    fn emit_status(
        &self,
        refreshing: bool,
        last_refreshed_at: Option<String>,
        total_targets: Option<u32>,
        fetched_targets: Option<u32>,
        outcome: Option<PassOutcome>,
    ) {
        self.observer.refresh_status(&CacheRefreshStatus {
            refreshing,
            last_refreshed_at,
            total_targets,
            fetched_targets,
            outcome,
        });
    }

    /// What the pass left undone, named for the sentence that ends it: the
    /// accounts the error surface shows ([`CacheStore::refresh_errors`],
    /// so a first network blip of an unforced pass is not named before it
    /// is confirmed), and whether the pass, asking at least one account,
    /// read nothing at all. `None` when either could not be read; the
    /// surfaces then say a sentence that claims neither.
    fn pass_outcome(&self) -> Option<PassOutcome> {
        let errors = self
            .cache
            .refresh_errors()
            .map_err(|e| warn!(target: "aperio::cache", error = %e, "pass outcome: refresh errors unreadable"))
            .ok()?;
        let names = self
            .cache
            .account_names()
            .map_err(|e| warn!(target: "aperio::cache", error = %e, "pass outcome: account names unreadable"))
            .ok()?;
        // Dropped: an account deleted while the pass ran.
        let failing: Vec<FailingAccount> = errors
            .iter()
            .filter_map(|acc| {
                names.get(&acc.account_id).map(|name| FailingAccount {
                    account_id: acc.account_id.clone(),
                    name: name.clone(),
                    cause: acc.cause,
                })
            })
            .collect();
        // Not "every account has a failure": one failing calendar of six, or
        // a withheld calendar next to readable reminders, still updated
        // something, and "except: …" says what it did not. Only what this
        // pass asked or held counts: a contacts-only one asked no calendar
        // or task account, and a round the gate held counts as one the busy
        // provider turned away (G15), never as "updated".
        let all_failed = (self.pass_asked.load(Ordering::Relaxed)
            || self.pass_held.load(Ordering::Relaxed))
            && !self.pass_succeeded.load(Ordering::Relaxed);
        Some(PassOutcome {
            failing,
            all_failed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::CacheUpdatedPayload;
    use crate::db::DbHandle;
    use crate::front::Front;
    use async_trait::async_trait;
    use cal_core::{Calendar, Event, FreeBusy, NewEvent};
    use std::sync::atomic::AtomicU32;

    /// A calendar account one of whose listings waits until the test lets it
    /// go, so a second request can arrive while a pass is running.
    struct Gated {
        listings: AtomicU32,
        /// Which of them waits for `release`, counted from none.
        hangs: AtomicU32,
        /// A reading of events waits for it too.
        holds_events: AtomicBool,
        entered: Notify,
        release: Notify,
    }

    #[async_trait]
    impl CalendarFeature for Gated {
        async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
            let before = self.listings.fetch_add(1, Ordering::SeqCst);
            if before == self.hangs.load(Ordering::SeqCst) {
                self.entered.notify_one();
                self.release.notified().await;
            }
            Ok(Vec::new())
        }
        async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
            if self.holds_events.load(Ordering::SeqCst) {
                self.entered.notify_one();
                self.release.notified().await;
            }
            Ok(Vec::new())
        }
        async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
            unreachable!()
        }
    }

    /// Every status the indicator was told, in order.
    #[derive(Default)]
    struct Statuses(Mutex<Vec<CacheRefreshStatus>>);

    impl CacheObserver for Statuses {
        fn cache_updated(&self, _: &CacheUpdatedPayload) {}
        fn refresh_status(&self, status: &CacheRefreshStatus) {
            self.0.lock().unwrap().push(status.clone());
        }
        fn pending_changed(&self) {}
    }

    impl Statuses {
        /// The outcome on the status that ended the last passes.
        fn last_outcome(&self) -> PassOutcome {
            let all = self.0.lock().unwrap();
            let last = all.last().expect("a status was emitted");
            assert!(!last.refreshing, "the passes ended");
            last.outcome.clone().expect("the end carries an outcome")
        }
    }

    /// A change of the refresh interval ends the wait at once, so it is
    /// measured again.
    #[tokio::test]
    async fn a_changed_interval_ends_the_wait_at_once() {
        let (refresher, _gated, _) = refresher();
        crate::user_prefs::UserPrefsRepo::new(&refresher.db)
            .set(cal_core::settings::REFRESH_MINUTES, "240")
            .unwrap();
        let waiting = {
            let refresher = Arc::clone(&refresher);
            tokio::spawn(async move {
                let mut front = Front::new(true).watch();
                refresher.next_wake(&mut front).await
            })
        };
        tokio::task::yield_now().await;
        refresher.interval_changed();
        let wake = tokio::time::timeout(StdDuration::from_secs(2), waiting)
            .await
            .expect("the wait ends at once, not after 240 minutes")
            .unwrap();
        assert_eq!(wake, Wake::Retime);
    }

    /// And so does a pass somebody asked for beside the loop: the loop's next
    /// one is a whole interval away.
    #[tokio::test]
    async fn a_pass_beside_the_loop_measures_the_wait_again() {
        let (refresher, gated, _) = refresher();
        gated.release.notify_one();
        refresher.warm_all_queued(false).await;
        let mut front = Front::new(true).watch();
        let next = refresher.next_wake(&mut front);
        let wake = tokio::time::timeout(StdDuration::from_secs(2), next)
            .await
            .expect("the wait begins anew");
        assert_eq!(wake, Wake::Retime);
    }

    /// An adapter that goes while the pass asks it writes nothing more: what it
    /// lists is of the server before.
    #[tokio::test]
    async fn an_adapter_that_went_meanwhile_writes_nothing() {
        for replaced in [false, true] {
            let (refresher, gated, _) = refresher();
            let known = vec![crate::cache::tests::calendar("known")];
            refresher.cache.replace_calendars("acc-1", &known).unwrap();
            let pass = {
                let refresher = Arc::clone(&refresher);
                tokio::spawn(async move { refresher.warm_all(true).await })
            };
            gated.entered.notified().await;
            if replaced {
                refresher.registry.unregister("acc-1");
            }
            gated.release.notify_one();
            pass.await.unwrap();
            let left = refresher.cache.read_calendars("acc-1").unwrap();
            assert_eq!(left.len(), usize::from(replaced));
        }
    }

    /// This app added a calendar while the pass asked for the listing: that one
    /// does not know it, and does not take it away again.
    #[tokio::test]
    async fn a_listing_from_before_a_change_here_is_not_written() {
        let (refresher, gated, _) = refresher();
        let pass = {
            let refresher = Arc::clone(&refresher);
            tokio::spawn(async move { refresher.warm_all(true).await })
        };
        gated.entered.notified().await;
        let added = vec![crate::cache::tests::calendar("added")];
        refresher
            .cache
            .invalidate("acc-1", SyncScope::Calendars, "")
            .unwrap();
        refresher.cache.replace_calendars("acc-1", &added).unwrap();
        gated.release.notify_one();
        pass.await.unwrap();
        let left = refresher.cache.read_calendars("acc-1").unwrap();
        assert_eq!(left.len(), 1);
    }

    /// A calendar account whose reads take a moment each.
    #[derive(Default)]
    struct Several {
        calendars: usize,
        asked: AtomicU32,
        now: AtomicU32,
        most: AtomicU32,
    }

    #[async_trait]
    impl CalendarFeature for Several {
        async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
            let ids = (0..self.calendars).map(|n| format!("cal-{n}"));
            Ok(ids.map(|id| crate::cache::tests::calendar(&id)).collect())
        }
        async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(StdDuration::from_millis(20)).await;
            self.now.fetch_sub(1, Ordering::SeqCst);
            Ok(Vec::new())
        }
        async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
            unreachable!()
        }
    }

    /// An account whose provider takes its time holds up no other. Each has a few
    /// reads on their way at once, and how many there are is said once every
    /// account has listed what it has.
    #[tokio::test]
    async fn a_slow_account_holds_up_no_other() {
        let (refresher, gated, statuses) = refresher();
        let several = Arc::new(Several {
            calendars: 7,
            ..Several::default()
        });
        refresher.registry.register_host_adapter(
            "acc-2",
            Some(Arc::clone(&several) as Arc<dyn CalendarFeature>),
            None,
        );
        let pass = {
            let refresher = Arc::clone(&refresher);
            tokio::spawn(async move { refresher.warm_all(false).await })
        };
        gated.entered.notified().await;
        while several.asked.load(Ordering::SeqCst) < 7 || several.now.load(Ordering::SeqCst) > 0 {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
        assert_eq!(several.most.load(Ordering::SeqCst), ACCOUNT_READS as u32);
        let said = |statuses: &Statuses| -> Vec<(Option<u32>, Option<u32>)> {
            let all = statuses.0.lock().unwrap();
            all.iter()
                .map(|s| (s.total_targets, s.fetched_targets))
                .collect()
        };
        assert!(said(&statuses).iter().all(|said| *said == (None, None)));
        gated.release.notify_one();
        pass.await.unwrap();
        assert_eq!(said(&statuses).last(), Some(&(Some(7), Some(7))));
    }

    /// Says its first word slowly.
    #[derive(Default)]
    struct Slow {
        began: AtomicBool,
        said: Mutex<Vec<Option<u32>>>,
    }

    impl CacheObserver for Slow {
        fn cache_updated(&self, _: &CacheUpdatedPayload) {}
        fn refresh_status(&self, status: &CacheRefreshStatus) {
            if !self.began.swap(true, Ordering::SeqCst) {
                std::thread::sleep(StdDuration::from_millis(100));
            }
            self.said.lock().unwrap().push(status.fetched_targets);
        }
        fn pending_changed(&self) {}
    }

    /// How far a pass is never goes back: what counts next is said next.
    #[tokio::test]
    async fn the_progress_is_said_in_order() {
        let (mut refresher, ..) = refresher();
        let slow = Arc::new(Slow::default());
        Arc::get_mut(&mut refresher).expect("the only one").observer = slow.clone();
        let progress = Progress {
            last: None,
            counts: Mutex::new(Counts {
                listing: 1,
                ..Counts::default()
            }),
        };
        std::thread::scope(|threads| {
            threads.spawn(|| refresher.emit_progress(&progress));
            while !slow.began.load(Ordering::SeqCst) {
                std::thread::yield_now();
            }
            progress.listed(2);
            progress.fetched();
            refresher.emit_progress(&progress);
        });
        assert_eq!(*slow.said.lock().unwrap(), [None, Some(1)]);
    }

    /// While the changes of the account are being sent, a pass that waits for them
    /// does not keep a view from reading a container.
    #[tokio::test]
    async fn a_pass_claims_no_container_while_the_changes_are_sent() {
        let (refresher, gated, _) = refresher();
        let lane = refresher.cache.traffic("acc-1").to_send().await;
        let read = {
            let refresher = Arc::clone(&refresher);
            let target = RefreshTarget::Events {
                account: "acc-1".into(),
                adapter: gated,
                cal_id: "cal".into(),
            };
            tokio::spawn(async move {
                let read = refresher.refresh_one(target, crate::cache::unbounded_window());
                refresher.paced("acc-1", Family::Calendars, read).await;
            })
        };
        tokio::time::sleep(StdDuration::from_millis(50)).await;
        let key = "events:acc-1:cal";
        let view = refresher
            .coord
            .claim(key, 0, crate::cache::unbounded_window(), None);
        assert!(view.is_some(), "a view reads it");
        drop(view);
        drop(lane);
        read.await.unwrap();
        let loaded = refresher
            .cache
            .ever_loaded("acc-1", SyncScope::Events, "cal");
        assert!(loaded.unwrap());
    }

    /// A month a view opens while a pass reads the calendar is asked for after it.
    #[tokio::test]
    async fn a_month_outside_the_pass_is_asked_for_after_it() {
        let (refresher, gated, _) = refresher();
        gated.holds_events.store(true, Ordering::SeqCst);
        let read = {
            let refresher = Arc::clone(&refresher);
            let target = RefreshTarget::Events {
                account: "acc-1".into(),
                adapter: gated.clone(),
                cal_id: "cal".into(),
            };
            let now = Utc::now();
            let window = DateRange::new(now, now + chrono::Duration::days(30));
            tokio::spawn(async move { refresher.refresh_one(target, window).await })
        };
        gated.entered.notified().await;
        let asked = Arc::new(AtomicU32::new(0));
        let again = Arc::clone(&asked);
        let claim = refresher.coord.claim(
            "events:acc-1:cal",
            0,
            crate::cache::unbounded_window(),
            Some(Box::new(move |_| {
                again.fetch_add(1, Ordering::SeqCst);
            })),
        );
        assert!(claim.is_none(), "the pass reads it");
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        gated.release.notify_one();
        read.await.unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    /// In the running loop, the re-timed wait runs no pass of its own: only
    /// the interval's own tick or a request does.
    #[tokio::test]
    async fn a_changed_interval_runs_no_pass_in_the_loop() {
        let (refresher, gated, statuses) = refresher();
        crate::user_prefs::UserPrefsRepo::new(&refresher.db)
            .set(cal_core::settings::REFRESH_MINUTES, "240")
            .unwrap();
        refresher.start_periodic(&tokio::runtime::Handle::current(), Front::new(true).watch());
        // Cut the start delay short, and let the first pass through.
        refresher.trigger_background();
        gated.entered.notified().await;
        gated.release.notify_one();
        let ended = |statuses: &Statuses| {
            statuses
                .0
                .lock()
                .unwrap()
                .iter()
                .filter(|s| !s.refreshing)
                .count()
        };
        while ended(&statuses) == 0 {
            tokio::time::sleep(StdDuration::from_millis(10)).await;
        }
        refresher.interval_changed();
        tokio::time::sleep(StdDuration::from_millis(200)).await;
        assert_eq!(gated.listings.load(Ordering::SeqCst), 1, "no second pass");
        assert_eq!(ended(&statuses), 1);
    }

    fn refresher() -> (Arc<CacheRefresher>, Arc<Gated>, Arc<Statuses>) {
        let db = DbHandle::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES ('acc-1', 'server', 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
        })
        .unwrap();
        let registry = Arc::new(AdapterRegistry::new(
            Arc::new(plugin_core::PluginManager::new("0.1.0")),
            Arc::new(sync_engine::test_support::FakeSecrets::default()),
        ));
        let gated = Arc::new(Gated {
            listings: AtomicU32::new(0),
            hangs: AtomicU32::new(0),
            holds_events: AtomicBool::new(false),
            entered: Notify::new(),
            release: Notify::new(),
        });
        registry.register_host_adapter(
            "acc-1",
            Some(Arc::clone(&gated) as Arc<dyn CalendarFeature>),
            None,
        );
        let statuses = Arc::new(Statuses::default());
        let refresher = CacheRefresher::new(
            registry,
            Arc::new(CacheStore::new(db.clone())),
            Arc::new(RefreshCoordinator::new()),
            db.shared(),
            Arc::clone(&statuses) as Arc<dyn CacheObserver>,
        );
        (refresher, gated, statuses)
    }

    /// A calendar account the OS withholds until `granted` is set.
    struct Withheld {
        listings: AtomicU32,
        granted: std::sync::atomic::AtomicBool,
    }

    #[async_trait]
    impl CalendarFeature for Withheld {
        async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
            self.listings.fetch_add(1, Ordering::SeqCst);
            if self.granted.load(Ordering::SeqCst) {
                Ok(Vec::new())
            } else {
                Err(cal_core::Error::AccessNotGranted(
                    "calendars: Denied".into(),
                ))
            }
        }
        async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
            Ok(Vec::new())
        }
        async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
            unreachable!()
        }
    }

    #[tokio::test]
    async fn the_warm_pass_still_asks_a_withheld_account_and_a_grant_lifts_the_block() {
        let (refresher, _gated, _) = refresher();
        let withheld = Arc::new(Withheld {
            listings: AtomicU32::new(0),
            granted: std::sync::atomic::AtomicBool::new(false),
        });
        refresher.registry.register_host_adapter(
            "acc-1",
            Some(Arc::clone(&withheld) as Arc<dyn CalendarFeature>),
            None,
        );
        refresher.warm_all(false).await;
        assert!(refresher.cache.access_withheld("acc-1", SyncScope::Events));
        withheld.granted.store(true, Ordering::SeqCst);
        refresher.warm_all(false).await;
        assert_eq!(
            withheld.listings.load(Ordering::SeqCst),
            2,
            "the pass asked again"
        );
        assert!(!refresher.cache.access_withheld("acc-1", SyncScope::Events));
    }

    /// A calendar account whose listing always fails with a network error.
    struct Down;

    #[async_trait]
    impl CalendarFeature for Down {
        async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
            Err(cal_core::Error::Network("offline".into()))
        }
        async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
            unreachable!()
        }
        async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
            unreachable!()
        }
    }

    /// A calendar account with two calendars, one of which always fails.
    struct HalfDown;

    #[async_trait]
    impl CalendarFeature for HalfDown {
        async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
            Ok(["cal-ok", "cal-down"]
                .into_iter()
                .map(|id| Calendar {
                    color_label: None,
                    supports_scheduling: false,
                    supports_event_color: false,
                    always_notifies_attendees: false,
                    invitations_reply_only: false,
                    stores_occurrence_exceptions: false,
                    notifier_name: None,
                    invites_by_file: false,
                    id: id.into(),
                    name: id.into(),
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
                })
                .collect())
        }
        async fn get_events(&self, calendar: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
            if calendar == "cal-down" {
                Err(cal_core::Error::Network("calendar unreachable".into()))
            } else {
                Ok(Vec::new())
            }
        }
        async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
            unreachable!()
        }
    }

    /// An account whose ten calendars all answer that the provider is busy,
    /// as far as `reach` says, and whose one task list answers; it counts
    /// what was asked. With `listing_busy`, the listing of its calendars
    /// answers so already.
    struct Throttled {
        events_asked: AtomicU32,
        tasks_asked: AtomicU32,
        calendar_listings: AtomicU32,
        task_listings: AtomicU32,
        reach: cal_core::BusyReach,
        listing_busy: bool,
    }

    fn throttled(reach: cal_core::BusyReach, listing_busy: bool) -> Arc<Throttled> {
        Arc::new(Throttled {
            events_asked: AtomicU32::new(0),
            tasks_asked: AtomicU32::new(0),
            calendar_listings: AtomicU32::new(0),
            task_listings: AtomicU32::new(0),
            reach,
            listing_busy,
        })
    }

    impl Throttled {
        fn busy(&self) -> cal_core::Error {
            cal_core::Error::provider_busy(cal_core::BusyDetail::TooManyRequests, self.reach)
        }
    }

    #[async_trait]
    impl CalendarFeature for Throttled {
        async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
            self.calendar_listings.fetch_add(1, Ordering::SeqCst);
            if self.listing_busy {
                return Err(self.busy());
            }
            Ok((0..10)
                .map(|n| Calendar {
                    color_label: None,
                    supports_scheduling: false,
                    supports_event_color: false,
                    always_notifies_attendees: false,
                    invitations_reply_only: false,
                    stores_occurrence_exceptions: false,
                    notifier_name: None,
                    invites_by_file: false,
                    id: format!("cal-{n}"),
                    name: format!("Calendar {n}"),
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
                })
                .collect())
        }
        async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
            self.events_asked.fetch_add(1, Ordering::SeqCst);
            Err(self.busy())
        }
        async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
            unreachable!()
        }
    }

    #[async_trait]
    impl TasksFeature for Throttled {
        async fn list_task_lists(&self) -> cal_core::Result<Vec<cal_core::TaskList>> {
            self.task_listings.fetch_add(1, Ordering::SeqCst);
            Ok(vec![cal_core::TaskList {
                id: "list-1".into(),
                name: "Inbox".into(),
                color: None,
                read_only: false,
                parent_id: None,
                color_label: None,
                default_sound: None,
                embedded_in_calendar: None,
            }])
        }
        async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<cal_core::Task>> {
            self.tasks_asked.fetch_add(1, Ordering::SeqCst);
            Ok(Vec::new())
        }
        async fn create_task(
            &self,
            _: &str,
            _: cal_core::NewTask,
        ) -> cal_core::Result<cal_core::Task> {
            unreachable!()
        }
        async fn update_task(&self, _: cal_core::Task) -> cal_core::Result<cal_core::Task> {
            unreachable!()
        }
        async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
            unreachable!()
        }
    }

    /// A task list made while the listing is fetched moves the listing's
    /// generation on; the fetch's busy answer pauses at the generation it
    /// started at, so the new list's next read goes through (decision 271).
    struct ListsWrittenMidFetch {
        cache: Arc<CacheStore>,
    }

    #[async_trait]
    impl TasksFeature for ListsWrittenMidFetch {
        async fn list_task_lists(&self) -> cal_core::Result<Vec<cal_core::TaskList>> {
            self.cache
                .invalidate("acc-1", SyncScope::TaskLists, "")
                .unwrap();
            Err(cal_core::Error::provider_busy(
                cal_core::BusyDetail::TooManyRequests,
                cal_core::BusyReach::Account,
            ))
        }
        async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<cal_core::Task>> {
            unreachable!()
        }
        async fn create_task(
            &self,
            _: &str,
            _: cal_core::NewTask,
        ) -> cal_core::Result<cal_core::Task> {
            unreachable!()
        }
        async fn update_task(&self, _: cal_core::Task) -> cal_core::Result<cal_core::Task> {
            unreachable!()
        }
        async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
            unreachable!()
        }
    }

    #[tokio::test]
    async fn a_listing_written_during_its_busy_fetch_is_not_paused() {
        let (refresher, _gated, _statuses) = refresher();
        // Without the gated calendars, which would hold the pass.
        refresher.registry.unregister("acc-1");
        refresher.registry.register_host_adapter(
            "acc-1",
            None,
            Some(Arc::new(ListsWrittenMidFetch {
                cache: Arc::clone(&refresher.cache),
            }) as Arc<dyn TasksFeature>),
        );
        refresher.warm_all(false).await;
        assert!(!refresher
            .cache
            .busy_paused("acc-1", SyncScope::TaskLists, ""));
    }

    /// Once a calendar of an account answers busy for its calendars, the
    /// pass asks none of the account's other calendars (decision 271),
    /// records nothing for them, and still asks its task lists; the next
    /// pass, forced or not, asks again.
    #[tokio::test]
    async fn a_busy_answer_spares_the_rest_of_its_family_in_that_pass() {
        let (refresher, _gated, _statuses) = refresher();
        let throttled = throttled(cal_core::BusyReach::Family, false);
        refresher.registry.register_host_adapter(
            "acc-1",
            Some(Arc::clone(&throttled) as Arc<dyn CalendarFeature>),
            Some(Arc::clone(&throttled) as Arc<dyn TasksFeature>),
        );
        let failing_rows = |refresher: &CacheRefresher| -> u32 {
            refresher
                .db
                .lock()
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM cache_sync_state
                     WHERE account_id = 'acc-1' AND scope = 'events' AND last_error IS NOT NULL",
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        refresher.warm_all(false).await;
        let asked = throttled.events_asked.load(Ordering::SeqCst);
        assert!((1..10).contains(&asked), "asked {asked} of 10 calendars");
        assert_eq!(
            failing_rows(&refresher),
            asked,
            "the spared calendars record nothing"
        );
        assert_eq!(throttled.tasks_asked.load(Ordering::SeqCst), 1);
        // The next pass asks again, a forced one too.
        refresher.warm_all(true).await;
        let again = throttled.events_asked.load(Ordering::SeqCst) - asked;
        assert!(
            (1..10).contains(&again),
            "asked {again} of 10 calendars again"
        );
        assert_eq!(throttled.tasks_asked.load(Ordering::SeqCst), 2);
    }

    /// A busy answer reaches in the pass as far as it says: one about the
    /// whole account spares its other families too, their listings with
    /// them, and records nothing for them; one about its family does not.
    /// The next pass asks again.
    #[tokio::test]
    async fn a_busy_answer_spares_as_far_as_it_reaches() {
        for (reach, listed) in [
            (cal_core::BusyReach::Family, 1),
            (cal_core::BusyReach::Account, 0),
        ] {
            let (refresher, _gated, _statuses) = refresher();
            let throttled = throttled(reach, true);
            refresher.registry.register_host_adapter(
                "acc-1",
                Some(Arc::clone(&throttled) as Arc<dyn CalendarFeature>),
                Some(Arc::clone(&throttled) as Arc<dyn TasksFeature>),
            );
            refresher.warm_all(false).await;
            assert_eq!(throttled.calendar_listings.load(Ordering::SeqCst), 1);
            assert_eq!(
                throttled.task_listings.load(Ordering::SeqCst),
                listed,
                "{reach:?}"
            );
            assert_eq!(
                throttled.tasks_asked.load(Ordering::SeqCst),
                listed,
                "{reach:?}"
            );
            let task_rows: u32 = refresher
                .db
                .lock()
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM cache_sync_state
                     WHERE account_id = 'acc-1' AND scope IN ('task_lists', 'tasks')
                       AND last_error IS NOT NULL",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(task_rows, 0, "the spared family records nothing");
            refresher.warm_all(false).await;
            assert_eq!(throttled.calendar_listings.load(Ordering::SeqCst), 2);
        }
    }

    /// A busy answer of `reach` that names a wait of ten minutes.
    fn named_wait(reach: cal_core::BusyReach) -> cal_core::Error {
        cal_core::Error::provider_busy_waiting(
            cal_core::BusyDetail::TooManyRequests,
            reach,
            Some(StdDuration::from_secs(600)),
        )
    }

    /// While a wait the provider named holds a family, the automatic pass
    /// asks none of it, not even its listing, and the round counts like one
    /// that met the busy provider: the account says so from the second
    /// round (G1, G15). The other family is asked as ever, so the pass
    /// updated something.
    #[tokio::test]
    async fn a_held_family_is_not_asked_and_its_round_counts_as_busy() {
        let (refresher, _gated, statuses) = refresher();
        let throttled = throttled(cal_core::BusyReach::Family, false);
        refresher.registry.register_host_adapter(
            "acc-1",
            Some(Arc::clone(&throttled) as Arc<dyn CalendarFeature>),
            Some(Arc::clone(&throttled) as Arc<dyn TasksFeature>),
        );
        refresher
            .cache
            .gates
            .note(
                "acc-1",
                Some(Family::Calendars),
                &named_wait(cal_core::BusyReach::Family),
            )
            .unwrap();
        let shown = |refresher: &CacheRefresher| {
            refresher
                .cache
                .refresh_errors()
                .unwrap()
                .into_iter()
                .find(|a| a.account_id == "acc-1")
                .map(|a| a.cause)
        };
        refresher.warm_all(false).await;
        assert_eq!(throttled.calendar_listings.load(Ordering::SeqCst), 0);
        assert_eq!(throttled.events_asked.load(Ordering::SeqCst), 0);
        assert_eq!(throttled.task_listings.load(Ordering::SeqCst), 1);
        assert_eq!(throttled.tasks_asked.load(Ordering::SeqCst), 1);
        assert!(!statuses.last_outcome().all_failed);
        assert_eq!(shown(&refresher), None, "a first round is not shown");
        refresher
            .cache
            .age_counted_round("acc-1", SyncScope::Calendars, "");
        refresher.warm_all(false).await;
        assert_eq!(throttled.calendar_listings.load(Ordering::SeqCst), 0);
        assert_eq!(
            shown(&refresher),
            Some(super::super::RefreshCause::Busy),
            "the second round says the provider is busy"
        );
    }

    /// A pass that held every account read nothing: it ends as one the
    /// busy provider turned away, never as "updated", and says the account
    /// from the second round (G15).
    #[tokio::test]
    async fn a_pass_that_held_every_account_ends_as_a_busy_one() {
        let (refresher, _gated, statuses) = refresher();
        let throttled = throttled(cal_core::BusyReach::Account, false);
        refresher.registry.register_host_adapter(
            "acc-1",
            Some(Arc::clone(&throttled) as Arc<dyn CalendarFeature>),
            Some(Arc::clone(&throttled) as Arc<dyn TasksFeature>),
        );
        refresher
            .cache
            .gates
            .note(
                "acc-1",
                Some(Family::Calendars),
                &named_wait(cal_core::BusyReach::Account),
            )
            .unwrap();
        refresher.warm_all(false).await;
        assert_eq!(throttled.calendar_listings.load(Ordering::SeqCst), 0);
        assert_eq!(throttled.task_listings.load(Ordering::SeqCst), 0);
        let outcome = statuses.last_outcome();
        assert!(outcome.all_failed, "nothing was updated");
        assert!(outcome.failing.is_empty(), "a first round is not shown");
        for scope in [SyncScope::Calendars, SyncScope::TaskLists] {
            refresher.cache.age_counted_round("acc-1", scope, "");
        }
        refresher.warm_all(false).await;
        let outcome = statuses.last_outcome();
        assert!(outcome.all_failed);
        let failing: Vec<_> = outcome
            .failing
            .iter()
            .map(|account| account.account_id.as_str())
            .collect();
        assert_eq!(failing, ["acc-1"]);
    }

    /// A pass the user started asks an account the gate holds, and only the
    /// accounts it was started for: a refresh by hand every one, a change
    /// of an account that one (G5, G13).
    #[tokio::test]
    async fn a_pass_by_hand_asks_a_held_account() {
        let (refresher, _gated, _statuses) = refresher();
        refresher
            .cache
            .db
            .with_conn(|c| {
                c.execute(
                    "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                     VALUES ('acc-2', 'server', 'Home', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    [],
                )
            })
            .unwrap();
        let (one, two) = (withheld(true), withheld(true));
        for (account, adapter) in [("acc-1", &one), ("acc-2", &two)] {
            refresher.registry.register_host_adapter(
                account,
                Some(Arc::clone(adapter) as Arc<dyn CalendarFeature>),
                None,
            );
            refresher
                .cache
                .gates
                .note(
                    account,
                    Some(Family::Calendars),
                    &named_wait(cal_core::BusyReach::Account),
                )
                .unwrap();
        }
        let listed = || {
            (
                one.listings.load(Ordering::SeqCst),
                two.listings.load(Ordering::SeqCst),
            )
        };
        refresher.warm_all(false).await;
        assert_eq!(listed(), (0, 0), "an automatic pass waits");
        refresher.warm_all(Forcing::account("acc-1")).await;
        assert_eq!(listed(), (1, 0), "the changed account is asked");
        refresher.warm_all(true).await;
        assert_eq!(listed(), (2, 1), "a refresh by hand asks every one");
    }

    /// A calendar account whose listing, as it answers, finds a wait for the
    /// whole account named meanwhile, as a read beside the pass may name
    /// one.
    struct NamedWhileListing {
        cache: Arc<CacheStore>,
        events_asked: AtomicU32,
        /// How many calendars the listing names, `cal-1` on.
        calendars: u32,
    }

    #[async_trait]
    impl CalendarFeature for NamedWhileListing {
        async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
            self.cache
                .gates
                .note(
                    "acc-1",
                    Some(Family::Calendars),
                    &named_wait(cal_core::BusyReach::Account),
                )
                .unwrap();
            Ok((1..=self.calendars)
                .map(|n| Calendar {
                    color_label: None,
                    supports_scheduling: false,
                    supports_event_color: false,
                    always_notifies_attendees: false,
                    invitations_reply_only: false,
                    stores_occurrence_exceptions: false,
                    notifier_name: None,
                    invites_by_file: false,
                    id: format!("cal-{n}"),
                    name: "Calendar".into(),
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
                })
                .collect())
        }
        async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
            self.events_asked.fetch_add(1, Ordering::SeqCst);
            Ok(Vec::new())
        }
        async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
            unreachable!()
        }
        async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
            unreachable!()
        }
        async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
            unreachable!()
        }
    }

    #[async_trait]
    impl TasksFeature for NamedWhileListing {
        async fn list_task_lists(&self) -> cal_core::Result<Vec<cal_core::TaskList>> {
            Ok(["list-1", "list-2", "list-3"]
                .into_iter()
                .map(|id| cal_core::TaskList {
                    id: id.into(),
                    name: id.into(),
                    color: None,
                    read_only: false,
                    parent_id: None,
                    color_label: None,
                    default_sound: None,
                    embedded_in_calendar: None,
                })
                .collect())
        }
        async fn get_tasks(&self, _: &str) -> cal_core::Result<Vec<cal_core::Task>> {
            // A read beside the pass names a wait while the first list is
            // read: the sections read beside that list are held next.
            if self.events_asked.fetch_add(1, Ordering::SeqCst) == 0 {
                self.cache
                    .gates
                    .note(
                        "acc-1",
                        Some(Family::Tasks),
                        &named_wait(cal_core::BusyReach::Family),
                    )
                    .unwrap();
            }
            Ok(Vec::new())
        }
        async fn create_task(
            &self,
            _: &str,
            _: cal_core::NewTask,
        ) -> cal_core::Result<cal_core::Task> {
            unreachable!()
        }
        async fn update_task(&self, _: cal_core::Task) -> cal_core::Result<cal_core::Task> {
            unreachable!()
        }
        async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
            unreachable!()
        }
    }

    /// A wait named after the listing holds the rest of an automatic pass,
    /// not one by hand (G1, G5); the container it held counts its round
    /// there, as one that met the busy provider (G15).
    #[tokio::test]
    async fn a_wait_named_during_the_pass_holds_its_rest() {
        for (forced, asked) in [(false, 0), (true, 1)] {
            let (refresher, _gated, _statuses) = refresher();
            let named = Arc::new(NamedWhileListing {
                cache: Arc::clone(&refresher.cache),
                events_asked: AtomicU32::new(0),
                calendars: 1,
            });
            refresher.registry.register_host_adapter(
                "acc-1",
                Some(Arc::clone(&named) as Arc<dyn CalendarFeature>),
                None,
            );
            refresher.warm_all(forced).await;
            assert_eq!(
                named.events_asked.load(Ordering::SeqCst),
                asked,
                "forced: {forced}"
            );
            let busy: i64 = refresher
                .cache
                .db
                .with_conn(|c| {
                    c.query_row(
                        "SELECT COUNT(*) FROM cache_sync_state
                         WHERE account_id = 'acc-1' AND scope = ?1
                           AND container_id = 'cal-1' AND failure_kind = 'busy'",
                        [SyncScope::Events.as_str()],
                        |r| r.get(0),
                    )
                })
                .unwrap();
            assert_eq!(busy, 1 - i64::from(asked), "forced: {forced}");
        }
    }

    /// A wait named during the pass counts the round once, as a busy answer
    /// would: on the first list it held, never on the sections read beside a
    /// list, which an adapter without sections asks of no provider (review
    /// round 2 of #344).
    #[tokio::test]
    async fn a_wait_named_during_the_pass_counts_its_round_once() {
        let (refresher, _gated, _statuses) = refresher();
        let named = Arc::new(NamedWhileListing {
            cache: Arc::clone(&refresher.cache),
            events_asked: AtomicU32::new(0),
            calendars: 1,
        });
        // A tasks account alone: the gated calendars would hold the pass.
        refresher.registry.unregister("acc-1");
        refresher.registry.register_host_adapter(
            "acc-1",
            None,
            Some(Arc::clone(&named) as Arc<dyn TasksFeature>),
        );
        refresher.warm_all(false).await;
        assert_eq!(
            named.events_asked.load(Ordering::SeqCst),
            1,
            "only the first list asked"
        );
        let busy = |scope: SyncScope| -> i64 {
            refresher
                .cache
                .db
                .with_conn(|c| {
                    c.query_row(
                        "SELECT COUNT(*) FROM cache_sync_state
                         WHERE account_id = 'acc-1' AND scope = ?1 AND failure_kind = 'busy'",
                        [scope.as_str()],
                        |r| r.get(0),
                    )
                })
                .unwrap()
        };
        assert_eq!(
            busy(SyncScope::Tasks),
            1,
            "the second list counts the round"
        );
        assert_eq!(busy(SyncScope::Sections), 0, "never the sections");
    }

    /// The targets a pass runs at once count a wait named since the listing
    /// once between them, also on a runtime with several workers, where they
    /// run side by side (review round 4 of #344).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn targets_held_side_by_side_count_their_round_once() {
        let (refresher, _gated, _statuses) = refresher();
        let named = Arc::new(NamedWhileListing {
            cache: Arc::clone(&refresher.cache),
            events_asked: AtomicU32::new(0),
            calendars: 24,
        });
        refresher.registry.register_host_adapter(
            "acc-1",
            Some(Arc::clone(&named) as Arc<dyn CalendarFeature>),
            None,
        );
        refresher.warm_all(false).await;
        assert_eq!(named.events_asked.load(Ordering::SeqCst), 0);
        let busy: i64 = refresher
            .cache
            .db
            .with_conn(|c| {
                c.query_row(
                    "SELECT COUNT(*) FROM cache_sync_state
                     WHERE account_id = 'acc-1' AND scope = ?1 AND failure_kind = 'busy'",
                    [SyncScope::Events.as_str()],
                    |r| r.get(0),
                )
            })
            .unwrap();
        assert_eq!(busy, 1, "one container counts the round");
    }

    #[tokio::test]
    async fn one_failing_calendar_is_named_not_all_failed() {
        // Five of six calendars updated: "updated, except: Work", never
        // "nothing could be updated".
        let (refresher, _gated, statuses) = refresher();
        refresher.registry.register_host_adapter(
            "acc-1",
            Some(Arc::new(HalfDown) as Arc<dyn CalendarFeature>),
            None,
        );
        refresher.warm_all(true).await;
        let outcome = statuses.last_outcome();
        assert_eq!(
            outcome
                .failing
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Work"]
        );
        assert!(!outcome.all_failed, "one calendar was read");
    }

    fn withheld(granted: bool) -> Arc<Withheld> {
        Arc::new(Withheld {
            listings: AtomicU32::new(0),
            granted: std::sync::atomic::AtomicBool::new(granted),
        })
    }

    #[tokio::test]
    async fn the_end_of_a_pass_names_the_accounts_it_could_not_update() {
        // "Externe Daten aktualisiert, außer: Work." (decision 180).
        let (refresher, _gated, statuses) = refresher();
        let work = withheld(false);
        refresher.registry.register_host_adapter(
            "acc-1",
            Some(Arc::clone(&work) as Arc<dyn CalendarFeature>),
            None,
        );
        refresher.warm_all(false).await;
        assert_eq!(
            statuses.last_outcome(),
            PassOutcome {
                failing: vec![FailingAccount {
                    account_id: "acc-1".into(),
                    name: "Work".into(),
                    cause: super::super::RefreshCause::Access,
                }],
                // Work was the only account the pass tried.
                all_failed: true,
            }
        );
        // Only the end carries it.
        assert!(statuses
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.refreshing)
            .all(|s| s.outcome.is_none()));

        work.granted.store(true, Ordering::SeqCst);
        refresher.warm_all(false).await;
        assert_eq!(
            statuses.last_outcome(),
            PassOutcome {
                failing: Vec::new(),
                all_failed: false
            }
        );
    }

    #[tokio::test]
    async fn one_failing_account_among_others_is_not_all_failed() {
        let (refresher, _gated, statuses) = refresher();
        refresher
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES ('acc-2', 'server', 'Home', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .unwrap();
        refresher.registry.register_host_adapter(
            "acc-1",
            Some(withheld(false) as Arc<dyn CalendarFeature>),
            None,
        );
        refresher.registry.register_host_adapter(
            "acc-2",
            Some(withheld(true) as Arc<dyn CalendarFeature>),
            None,
        );
        refresher.warm_all(false).await;
        let outcome = statuses.last_outcome();
        assert_eq!(
            outcome
                .failing
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Work"]
        );
        assert!(!outcome.all_failed, "Home was updated");
    }

    #[tokio::test]
    async fn an_unconfirmed_blip_is_not_named_but_a_forced_failure_is() {
        // The sentence names what the error surface shows: an unforced
        // pass's first network failure is not confirmed yet.
        let (refresher, _gated, statuses) = refresher();
        refresher.registry.register_host_adapter(
            "acc-1",
            Some(Arc::new(Down) as Arc<dyn CalendarFeature>),
            None,
        );
        refresher.warm_all(false).await;
        let blip = statuses.last_outcome();
        assert!(blip.failing.is_empty());
        // Nothing was read; the surfaces only say that the refresh ended,
        // since no failure is confirmed.
        assert!(blip.all_failed);
        refresher.warm_all(true).await;
        let outcome = statuses.last_outcome();
        assert_eq!(outcome.failing.len(), 1);
        assert_eq!(outcome.failing[0].cause, super::super::RefreshCause::Other);
        assert!(outcome.all_failed);
    }

    /// A change of one account forces only that account (Toni, 2026-10-23):
    /// an unchanged account that fails in the same pass counts as an
    /// automatic round and is not named after one.
    #[tokio::test]
    async fn an_account_change_forces_only_that_account() {
        let (refresher, _gated, statuses) = refresher();
        refresher
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES ('acc-2', 'server', 'Home', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .unwrap();
        for account in ["acc-1", "acc-2"] {
            refresher.registry.register_host_adapter(
                account,
                Some(Arc::new(Down) as Arc<dyn CalendarFeature>),
                None,
            );
        }
        refresher.warm_all(Forcing::account("acc-1")).await;
        let outcome = statuses.last_outcome();
        assert_eq!(
            outcome
                .failing
                .iter()
                .map(|f| f.account_id.as_str())
                .collect::<Vec<_>>(),
            vec!["acc-1"]
        );
    }

    /// Requests collapsed into one pass force every account either forced.
    #[test]
    fn forcing_merges_and_covers() {
        let one = Forcing::account("a").merge(Forcing::account("b"));
        assert!(one.covers("a") && one.covers("b") && !one.covers("c"));
        assert_eq!(
            Forcing::None.merge(Forcing::account("a")),
            Forcing::account("a")
        );
        assert_eq!(Forcing::account("a").merge(Forcing::All), Forcing::All);
        assert!(!Forcing::None.covers("a"));
        assert!(Forcing::All.covers("a"));
        assert_eq!(Forcing::from(true), Forcing::All);
        assert_eq!(Forcing::from(false), Forcing::None);
    }

    /// Whoever waits for the accounts waits for a pass that has only been asked for too, and
    /// not for ever.
    #[tokio::test(start_paused = true)]
    async fn the_accounts_are_read_once_nothing_runs_and_nothing_is_to_run() {
        let within = StdDuration::from_secs(60);
        let (refresher, gated, _statuses) = refresher();
        gated.hangs.store(1, Ordering::SeqCst);
        assert!(refresher.settled(false, within).await, "nobody reads");
        assert_eq!(gated.listings.load(Ordering::SeqCst), 0);
        assert!(refresher.settled(true, within).await);
        assert_eq!(gated.listings.load(Ordering::SeqCst), 1);

        let asked = refresher.asked();
        assert!(
            !refresher.settled(false, within).await,
            "it is still to run"
        );
        let waits = tokio::spawn({
            let refresher = Arc::clone(&refresher);
            async move { refresher.settled(false, within).await }
        });
        let pass = tokio::spawn({
            let refresher = Arc::clone(&refresher);
            async move {
                refresher.warm_all(true).await;
                drop(asked);
            }
        });
        gated.entered.notified().await;
        assert!(!refresher.settled(false, within).await, "a provider hangs");
        assert!(!waits.await.unwrap());
        let waits = tokio::spawn({
            let refresher = Arc::clone(&refresher);
            async move { refresher.settled(false, within).await }
        });
        gated.release.notify_one();
        pass.await.unwrap();
        assert!(waits.await.unwrap());
    }

    /// A queued request for one account and one for another run as one
    /// follow-up, forced for both.
    #[tokio::test]
    async fn queued_account_changes_collapse_into_one_follow_up() {
        let (refresher, gated, _statuses) = refresher();
        let running = tokio::spawn({
            let refresher = Arc::clone(&refresher);
            async move { refresher.warm_all(false).await }
        });
        gated.entered.notified().await;
        refresher.warm_all_queued(Forcing::account("acc-1")).await;
        refresher.warm_all_queued(Forcing::account("acc-2")).await;
        gated.release.notify_one();
        running.await.unwrap();
        let ran = refresher.pass_forcing.lock().unwrap().clone();
        assert!(ran.covers("acc-1") && ran.covers("acc-2"), "{ran:?}");
        assert!(!ran.covers("acc-3"), "{ran:?}");
    }

    /// The first pass of the desktop worker, woken by `wake` before the
    /// start delay ran out, against an account whose listing is down.
    async fn first_pass_woken_by(wake: fn(&CacheRefresher)) -> PassOutcome {
        let (refresher, _gated, statuses) = refresher();
        refresher.registry.register_host_adapter(
            "acc-1",
            Some(Arc::new(Down) as Arc<dyn CalendarFeature>),
            None,
        );
        refresher.start_periodic(&tokio::runtime::Handle::current(), Front::new(true).watch());
        wake(&refresher);
        loop {
            if statuses.0.lock().unwrap().iter().any(|s| !s.refreshing) {
                break;
            }
            tokio::time::sleep(StdDuration::from_millis(10)).await;
        }
        statuses.last_outcome()
    }

    #[tokio::test]
    async fn an_account_changed_in_the_first_seconds_is_forced_in_the_first_pass() {
        let outcome = first_pass_woken_by(|refresher| refresher.trigger_account("acc-1")).await;
        assert_eq!(outcome.failing.len(), 1);
    }

    /// "Refresh now" in the first seconds reads everything at once: the pass of the start
    /// does not read it all again, whether that one is through by then or still runs.
    #[tokio::test(start_paused = true)]
    async fn a_refresh_in_the_first_seconds_stands_in_for_the_first_pass() {
        for ends_before in [true, false] {
            let (refresher, gated, _) = refresher();
            refresher.start_periodic(&tokio::runtime::Handle::current(), Front::new(true).watch());
            tokio::task::yield_now().await;
            let asked = tokio::spawn({
                let refresher = Arc::clone(&refresher);
                async move { refresher.warm_all_queued(true).await }
            });
            gated.entered.notified().await;
            if ends_before {
                gated.release.notify_one();
            }
            tokio::time::sleep(APP_START_DELAY + StdDuration::from_secs(1)).await;
            gated.release.notify_one();
            asked.await.unwrap();
            tokio::time::sleep(StdDuration::from_secs(1)).await;
            assert_eq!(gated.listings.load(Ordering::SeqCst), 1, "{ends_before}");
        }
    }

    /// Nobody asked for anything: the start reads everything by itself.
    #[tokio::test(start_paused = true)]
    async fn the_first_pass_comes_by_itself() {
        let (refresher, gated, _) = refresher();
        gated.release.notify_one();
        refresher.start_periodic(&tokio::runtime::Handle::current(), Front::new(true).watch());
        tokio::time::sleep(APP_START_DELAY + StdDuration::from_secs(1)).await;
        assert_eq!(gated.listings.load(Ordering::SeqCst), 1);
    }

    /// A phone's app: read once somebody has it in front, and at each return, but not on
    /// the interval while it is away.
    #[tokio::test(start_paused = true)]
    async fn the_accounts_are_read_while_the_app_is_in_front() {
        let (refresher, gated, _) = refresher();
        crate::user_prefs::UserPrefsRepo::new(&refresher.db)
            .set(cal_core::settings::REFRESH_MINUTES, "15")
            .unwrap();
        let front = Front::new(false);
        refresher.start_periodic(&tokio::runtime::Handle::current(), front.watch());
        let read = |minutes: u64| {
            let gated = &gated;
            async move {
                let before = gated.listings.load(Ordering::SeqCst);
                gated.release.notify_one();
                tokio::time::sleep(StdDuration::from_secs(minutes * 60)).await;
                gated.listings.load(Ordering::SeqCst) - before
            }
        };
        assert_eq!(read(60).await, 0, "nobody opened it yet");
        front.set(true);
        assert_eq!(read(1).await, 1, "at once");
        assert_eq!(read(15).await, 1, "and on the interval");
        front.set(false);
        assert_eq!(read(60).await, 0, "away again");
        front.set(true);
        assert_eq!(read(1).await, 1, "back");
        front.set(false);
        refresher.trigger_background();
        assert_eq!(
            read(1).await,
            1,
            "what is asked for is read wherever the app is"
        );
    }

    /// What the system let the app read while nobody looked is old by the time somebody
    /// does, and a pass that hangs since then stands in for none.
    #[tokio::test(start_paused = true)]
    async fn a_stay_begins_with_a_pass_whatever_runs_already() {
        let (refresher, gated, _) = refresher();
        let listings = || gated.listings.load(Ordering::SeqCst);
        let front = Front::new(false);
        refresher.start_periodic(&tokio::runtime::Handle::current(), front.watch());
        for (hangs, stay) in [(0, "the first stay"), (2, "the second one")] {
            gated.hangs.store(hangs, Ordering::SeqCst);
            let running = tokio::spawn({
                let refresher = Arc::clone(&refresher);
                async move { refresher.warm_all(false).await }
            });
            gated.entered.notified().await;
            front.set(false);
            front.set(true);
            tokio::time::sleep(StdDuration::from_secs(1)).await;
            assert_eq!(listings(), hangs + 1, "{stay} waits for its turn");
            gated.release.notify_one();
            running.await.unwrap();
            tokio::time::sleep(StdDuration::from_secs(1)).await;
            assert_eq!(listings(), hangs + 2, "{stay}");
        }
    }

    #[tokio::test]
    async fn an_automatic_wake_in_the_first_seconds_stays_unforced() {
        // The cache-generation reset at launch: a blip is confirmed first.
        let outcome = first_pass_woken_by(CacheRefresher::trigger_background).await;
        assert!(outcome.failing.is_empty());
    }

    #[test]
    fn a_point_in_time_status_has_no_outcome() {
        let (refresher, _gated, _) = refresher();
        assert!(refresher.status().outcome.is_none());
    }

    #[tokio::test]
    async fn a_queued_request_runs_after_the_running_pass() {
        let (refresher, gated, statuses) = refresher();
        let running = tokio::spawn({
            let refresher = Arc::clone(&refresher);
            async move { refresher.warm_all(false).await }
        });
        gated.entered.notified().await;

        // Two requests while the pass runs: one follow-up, forced if either was.
        refresher.warm_all_queued(true).await;
        refresher.warm_all_queued(false).await;
        gated.release.notify_one();
        running.await.unwrap();

        assert_eq!(
            gated.listings.load(Ordering::SeqCst),
            2,
            "the follow-up listed again"
        );
        assert_eq!(
            *refresher.pass_forcing.lock().unwrap(),
            Forcing::All,
            "the follow-up ran forced"
        );
        let finished = statuses
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|s| !s.refreshing)
            .count();
        assert_eq!(finished, 1, "the indicator heard 'finished' once");
        assert!(!refresher.status().refreshing);
    }

    #[tokio::test]
    async fn a_plain_request_during_a_pass_is_still_dropped() {
        let (refresher, gated, _) = refresher();
        let running = tokio::spawn({
            let refresher = Arc::clone(&refresher);
            async move { refresher.warm_all(false).await }
        });
        gated.entered.notified().await;
        refresher.warm_all(true).await;
        gated.release.notify_one();
        running.await.unwrap();
        assert_eq!(gated.listings.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_queued_request_with_nothing_running_runs_at_once() {
        let (refresher, gated, _) = refresher();
        gated.release.notify_one();
        refresher.warm_all_queued(false).await;
        assert_eq!(gated.listings.load(Ordering::SeqCst), 1);
        assert!(!refresher.status().refreshing);
    }

    /// An address book account: a writable book and a read-only directory.
    /// Records which lists a pass read; `fail` makes the book's read throw,
    /// `hold` holds the first read until the test lets it go.
    #[derive(Default)]
    struct Book {
        reads: Mutex<Vec<String>>,
        fail: std::sync::atomic::AtomicBool,
        hold: std::sync::atomic::AtomicBool,
        entered: Notify,
        release: Notify,
    }

    impl Book {
        fn reads(&self) -> Vec<String> {
            let mut reads = self.reads.lock().unwrap().clone();
            reads.sort();
            reads
        }
    }

    #[async_trait]
    impl ContactsFeature for Book {
        async fn list_contact_lists(&self) -> cal_core::Result<Vec<cal_core::ContactList>> {
            let list = |id: &str, read_only| cal_core::ContactList {
                name_key: None,
                id: id.into(),
                name: id.into(),
                color: None,
                color_label: None,
                read_only,
                limits: Default::default(),
            };
            Ok(vec![list("book", false), list("directory", true)])
        }
        async fn get_contacts(&self, list_id: &str) -> cal_core::Result<Vec<cal_core::Contact>> {
            if self.hold.swap(false, Ordering::SeqCst) {
                self.entered.notify_one();
                self.release.notified().await;
            }
            self.reads.lock().unwrap().push(list_id.to_string());
            if list_id == "book" && self.fail.load(Ordering::SeqCst) {
                return Err(cal_core::Error::Network("down".into()));
            }
            Ok(Vec::new())
        }
        async fn search_contacts(&self, _: &str) -> cal_core::Result<Vec<cal_core::Contact>> {
            Ok(Vec::new())
        }
        async fn create_contact(
            &self,
            _: &str,
            _: cal_core::NewContact,
        ) -> cal_core::Result<cal_core::Contact> {
            unreachable!()
        }
        async fn update_contact(
            &self,
            _: cal_core::Contact,
        ) -> cal_core::Result<cal_core::Contact> {
            unreachable!()
        }
        async fn delete_contact(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
            unreachable!()
        }
    }

    /// Every `contacts_synced`, in order.
    #[derive(Default)]
    struct Synced(Mutex<Vec<crate::contact_sync::ContactsSyncedPayload>>);

    impl ContactSyncObserver for Synced {
        fn contacts_synced(&self, payload: &crate::contact_sync::ContactsSyncedPayload) {
            self.0.lock().unwrap().push(payload.clone());
        }
    }

    struct BookSetUp {
        refresher: Arc<CacheRefresher>,
        calendars: Arc<Withheld>,
        book: Arc<Book>,
        contacts: Arc<ContactSyncCore>,
        synced: Arc<Synced>,
        statuses: Arc<Statuses>,
    }

    /// One account with a calendar (counted, never held) and an address book,
    /// and the contacts' status installed.
    fn book_refresher() -> BookSetUp {
        let db = DbHandle::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES ('acc-1', 'server', 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
        })
        .unwrap();
        let registry = Arc::new(AdapterRegistry::new(
            Arc::new(plugin_core::PluginManager::new("0.1.0")),
            Arc::new(sync_engine::test_support::FakeSecrets::default()),
        ));
        let calendars = Arc::new(Withheld {
            listings: AtomicU32::new(0),
            granted: std::sync::atomic::AtomicBool::new(true),
        });
        registry.register_host_adapter(
            "acc-1",
            Some(Arc::clone(&calendars) as Arc<dyn CalendarFeature>),
            None,
        );
        let book = Arc::new(Book::default());
        registry.register_host_contacts("acc-1", Arc::clone(&book) as Arc<dyn ContactsFeature>);
        let statuses = Arc::new(Statuses::default());
        let refresher = CacheRefresher::new(
            registry,
            Arc::new(CacheStore::new(db.clone())),
            Arc::new(RefreshCoordinator::new()),
            db.shared(),
            Arc::clone(&statuses) as Arc<dyn CacheObserver>,
        );
        let contacts = ContactSyncCore::new(db.shared());
        let synced = Arc::new(Synced::default());
        refresher.set_contact_sync(
            Arc::clone(&contacts),
            Arc::clone(&synced) as Arc<dyn ContactSyncObserver>,
        );
        BookSetUp {
            refresher,
            calendars,
            book,
            contacts,
            synced,
            statuses,
        }
    }

    #[test]
    fn pass_scopes_merge_and_cover() {
        let contacts = |read_only_directories| PassScope {
            only_contacts: true,
            read_only_directories,
        };
        let periodic = PassScope {
            only_contacts: false,
            read_only_directories: false,
        };
        assert_eq!(contacts(true).merge(periodic), PassScope::FULL);
        assert_eq!(contacts(false).merge(contacts(false)), contacts(false));
        assert!(PassScope::FULL.covers(periodic));
        assert!(PassScope::FULL.covers(contacts(true)));
        assert!(periodic.covers(contacts(false)));
        assert!(
            !periodic.covers(contacts(true)),
            "the directories were left out"
        );
        assert!(
            !contacts(true).covers(periodic),
            "the calendars were not read"
        );
        // What a running pass leaves out is all that follows it.
        assert_eq!(PassScope::FULL.remainder(periodic), None);
        assert_eq!(periodic.remainder(PassScope::FULL), Some(contacts(true)));
        assert_eq!(periodic.remainder(contacts(true)), Some(contacts(true)));
        assert_eq!(contacts(false).remainder(periodic), Some(periodic));
        assert_eq!(
            contacts(false).remainder(contacts(true)),
            Some(contacts(true))
        );
    }

    /// Wait until the refresher's passes, handed-off ones included, ended.
    async fn settled(refresher: &CacheRefresher) {
        tokio::time::timeout(StdDuration::from_secs(5), async {
            while refresher.status().refreshing {
                tokio::time::sleep(StdDuration::from_millis(5)).await;
            }
        })
        .await
        .expect("the passes end");
    }

    /// A pass on the interval's schedule reads the read-only directory only
    /// when the switch is on; the app-start and a manual pass read it always.
    #[tokio::test]
    async fn a_periodic_pass_leaves_out_the_directories_unless_asked() {
        let set_up = book_refresher();
        set_up.refresher.warm_periodic().await;
        assert_eq!(set_up.book.reads(), vec!["book"]);

        set_up.book.reads.lock().unwrap().clear();
        set_up.refresher.warm_all(false).await;
        assert_eq!(set_up.book.reads(), vec!["book", "directory"]);

        set_up.book.reads.lock().unwrap().clear();
        crate::user_prefs::UserPrefsRepo::new(&set_up.refresher.db)
            .set(crate::contact_sync::PREF_INCLUDE_READ_ONLY_ON_SYNC, "true")
            .unwrap();
        set_up.refresher.warm_periodic().await;
        assert_eq!(set_up.book.reads(), vec!["book", "directory"]);
        assert_eq!(set_up.calendars.listings.load(Ordering::SeqCst), 3);
    }

    /// "Sync contacts now" reads the address books and nothing else, leaves
    /// "last updated" of the external data alone, and is the contacts sync:
    /// "last synced", and the done signal.
    #[tokio::test]
    async fn sync_contacts_now_reads_only_contacts_and_reports_them() {
        let set_up = book_refresher();
        assert!(
            set_up.refresher.warm_contacts(false).await,
            "it ran at once"
        );
        assert_eq!(set_up.calendars.listings.load(Ordering::SeqCst), 0);
        assert_eq!(set_up.book.reads(), vec!["book"]);
        assert_eq!(set_up.refresher.status().last_refreshed_at, None);
        let status = set_up.contacts.status();
        assert!(!status.in_flight);
        let synced = set_up.synced.0.lock().unwrap();
        assert_eq!(synced.len(), 1);
        assert_eq!(
            Some(synced[0].last_synced_at.clone()),
            status.last_synced_at
        );
        assert!(!set_up.statuses.last_outcome().all_failed);
    }

    /// A full pass says "synced" too, and which book it could not read, the
    /// refresh errors say.
    #[tokio::test]
    async fn an_unreadable_book_is_a_refresh_error_of_its_account() {
        let set_up = book_refresher();
        set_up.book.fail.store(true, Ordering::SeqCst);
        set_up.refresher.warm_all(false).await;
        assert_eq!(set_up.synced.0.lock().unwrap().len(), 1);
        let state = (set_up.refresher.cache)
            .get_sync_state("acc-1", SyncScope::Contacts, "book")
            .unwrap();
        assert!(state.is_some_and(|state| state.last_error.is_some()));
    }

    /// "Sync contacts now" asks an address book the gate holds; an
    /// automatic pass asks none of the account and ends as one the busy
    /// provider turned away (G5, G15).
    #[tokio::test]
    async fn sync_contacts_now_asks_a_held_book() {
        let set_up = book_refresher();
        set_up
            .refresher
            .cache
            .gates
            .note(
                "acc-1",
                Some(Family::Contacts),
                &named_wait(cal_core::BusyReach::Account),
            )
            .unwrap();
        set_up.refresher.warm_all(false).await;
        assert!(set_up.book.reads().is_empty());
        assert_eq!(set_up.calendars.listings.load(Ordering::SeqCst), 0);
        assert!(set_up.statuses.last_outcome().all_failed);
        set_up.refresher.warm_contacts(false).await;
        assert_eq!(set_up.book.reads(), vec!["book"]);
        assert_eq!(set_up.calendars.listings.load(Ordering::SeqCst), 0);
    }

    /// A pass that merged "Sync contacts now" with an automatic one asks
    /// the held address book by hand, not the held calendars it reads
    /// beside it (G1, G5).
    #[tokio::test]
    async fn a_merged_pass_asks_only_the_contacts_by_hand() {
        let set_up = book_refresher();
        set_up
            .refresher
            .cache
            .gates
            .note(
                "acc-1",
                Some(Family::Contacts),
                &named_wait(cal_core::BusyReach::Account),
            )
            .unwrap();
        set_up
            .refresher
            .warm_scoped(PassRequest {
                scope: PassScope::FULL,
                forcing: Forcing::None,
                contacts_forcing: Forcing::All,
            })
            .await;
        assert_eq!(set_up.book.reads(), vec!["book", "directory"]);
        assert_eq!(set_up.calendars.listings.load(Ordering::SeqCst), 0);
    }

    /// A wait for the whole account, named after the listing, spares the
    /// rest of what it reaches, but not the address books a merged pass
    /// reads by hand (G5, review round 3 of #344).
    #[tokio::test]
    async fn a_wait_named_during_a_merged_pass_spares_not_the_contacts_by_hand() {
        let set_up = book_refresher();
        let named = Arc::new(NamedWhileListing {
            cache: Arc::clone(&set_up.refresher.cache),
            events_asked: AtomicU32::new(0),
            calendars: 1,
        });
        set_up.refresher.registry.register_host_adapter(
            "acc-1",
            Some(Arc::clone(&named) as Arc<dyn CalendarFeature>),
            None,
        );
        set_up
            .refresher
            .warm_scoped(PassRequest {
                scope: PassScope::FULL,
                forcing: Forcing::None,
                contacts_forcing: Forcing::All,
            })
            .await;
        assert_eq!(
            named.events_asked.load(Ordering::SeqCst),
            0,
            "the calendars wait"
        );
        assert_eq!(set_up.book.reads(), vec!["book", "directory"]);
    }

    /// A contacts-only pass with calendar accounts and no address book asked
    /// nothing of those accounts: it is not "nothing could be updated".
    #[tokio::test]
    async fn a_contacts_pass_without_books_is_not_all_failed() {
        let (refresher, gated, statuses) = refresher();
        refresher.warm_contacts(false).await;
        assert_eq!(gated.listings.load(Ordering::SeqCst), 0);
        assert!(!statuses.last_outcome().all_failed);
    }

    /// A tick that lands during a contacts-only pass is not dropped: that pass
    /// reads no calendars, so the tick's pass follows it.
    #[tokio::test]
    async fn a_tick_during_a_contacts_pass_follows_it() {
        let set_up = book_refresher();
        set_up.book.hold.store(true, Ordering::SeqCst);
        let running = tokio::spawn({
            let refresher = Arc::clone(&set_up.refresher);
            async move { refresher.warm_contacts(false).await }
        });
        set_up.book.entered.notified().await;
        set_up.refresher.warm_periodic().await;
        set_up.book.release.notify_one();
        assert!(running.await.unwrap());
        settled(&set_up.refresher).await;
        assert_eq!(
            set_up.calendars.listings.load(Ordering::SeqCst),
            1,
            "the tick's pass followed"
        );
        assert!(set_up.refresher.status().last_refreshed_at.is_some());
        assert_eq!(set_up.synced.0.lock().unwrap().len(), 2);
    }

    /// "Sync contacts now" during a running pass waits for it and runs after.
    #[tokio::test]
    async fn sync_contacts_now_during_a_pass_follows_it() {
        let set_up = book_refresher();
        set_up.book.hold.store(true, Ordering::SeqCst);
        let running = tokio::spawn({
            let refresher = Arc::clone(&set_up.refresher);
            async move { refresher.warm_periodic().await }
        });
        set_up.book.entered.notified().await;
        assert!(
            set_up.contacts.status().in_flight,
            "the pass reads the books"
        );
        assert!(!set_up.refresher.warm_contacts(false).await, "queued");
        set_up.book.release.notify_one();
        running.await.unwrap();
        assert_eq!(set_up.book.reads(), vec!["book", "book"]);
        assert_eq!(set_up.calendars.listings.load(Ordering::SeqCst), 1);
        assert_eq!(set_up.synced.0.lock().unwrap().len(), 2);
        assert!(!set_up.contacts.status().in_flight);
    }

    /// A full request during a pass on the interval's schedule adds only
    /// what that pass leaves out — the directories — not a second pass over
    /// every calendar.
    #[tokio::test]
    async fn a_full_request_during_a_periodic_pass_adds_only_the_directories() {
        let set_up = book_refresher();
        set_up.book.hold.store(true, Ordering::SeqCst);
        let running = tokio::spawn({
            let refresher = Arc::clone(&set_up.refresher);
            async move { refresher.warm_periodic().await }
        });
        set_up.book.entered.notified().await;
        set_up.refresher.warm_all(false).await;
        set_up.book.release.notify_one();
        running.await.unwrap();
        assert_eq!(set_up.calendars.listings.load(Ordering::SeqCst), 1);
        assert_eq!(set_up.book.reads(), vec!["book", "book", "directory"]);
    }

    /// "Sync now" merged into a follow-up with an automatic request forces
    /// the contact reads only: a calendar failure there still needs its
    /// confirming round (decision 271).
    #[tokio::test]
    async fn sync_now_forces_only_the_contacts_in_a_merged_follow_up() {
        let set_up = book_refresher();
        set_up.book.hold.store(true, Ordering::SeqCst);
        let running = tokio::spawn({
            let refresher = Arc::clone(&set_up.refresher);
            async move { refresher.warm_periodic().await }
        });
        set_up.book.entered.notified().await;
        assert!(!set_up.refresher.warm_contacts(false).await);
        set_up.refresher.warm_all_queued(false).await;
        set_up.book.release.notify_one();
        running.await.unwrap();
        assert_eq!(set_up.calendars.listings.load(Ordering::SeqCst), 2);
        assert_eq!(
            *set_up.refresher.pass_forcing.lock().unwrap(),
            Forcing::None,
            "the calendars ran unforced"
        );
        assert_eq!(
            *set_up.refresher.pass_contacts_forcing.lock().unwrap(),
            Forcing::All,
            "the books ran forced"
        );
    }

    /// "Sync now" returns once its own pass is done: a pass another caller
    /// queued meanwhile runs on by itself, and the contacts stay "syncing"
    /// until it ends.
    #[tokio::test]
    async fn sync_now_returns_after_its_own_pass() {
        let (refresher, gated, _) = refresher();
        let book = Arc::new(Book::default());
        refresher
            .registry
            .register_host_contacts("acc-1", Arc::clone(&book) as Arc<dyn ContactsFeature>);
        let contacts = ContactSyncCore::new(refresher.db.clone());
        let synced = Arc::new(Synced::default());
        refresher.set_contact_sync(
            Arc::clone(&contacts),
            Arc::clone(&synced) as Arc<dyn ContactSyncObserver>,
        );
        book.hold.store(true, Ordering::SeqCst);
        let sync_now = tokio::spawn({
            let refresher = Arc::clone(&refresher);
            async move { refresher.warm_contacts(false).await }
        });
        book.entered.notified().await;
        refresher.warm_all_queued(false).await;
        book.release.notify_one();
        // The follow-up waits in the gated calendar listing meanwhile.
        let ran = tokio::time::timeout(StdDuration::from_secs(2), sync_now)
            .await
            .expect("sync now does not wait for the follow-up")
            .unwrap();
        assert!(ran);
        gated.entered.notified().await;
        assert!(refresher.status().refreshing);
        assert!(
            contacts.status().in_flight,
            "the follow-up reads the books too"
        );
        assert!(synced.0.lock().unwrap()[0].in_flight);
        gated.release.notify_one();
        settled(&refresher).await;
        assert!(!contacts.status().in_flight);
        let synced = synced.0.lock().unwrap();
        assert_eq!(synced.len(), 2);
        assert!(!synced[1].in_flight);
    }

    /// A wake of the worker (an account change, a manual refresh) during a
    /// pass another caller runs follows that pass instead of being taken as
    /// answered by it.
    #[tokio::test]
    async fn a_worker_wake_during_another_callers_pass_follows_it() {
        let set_up = book_refresher();
        set_up
            .refresher
            .start_periodic(&tokio::runtime::Handle::current(), Front::new(true).watch());
        // The app-start pass, cut short.
        set_up.refresher.trigger_background();
        while set_up.calendars.listings.load(Ordering::SeqCst) < 1 {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
        settled(&set_up.refresher).await;
        set_up.book.hold.store(true, Ordering::SeqCst);
        let running = tokio::spawn({
            let refresher = Arc::clone(&set_up.refresher);
            async move { refresher.warm_all(false).await }
        });
        set_up.book.entered.notified().await;
        set_up.refresher.trigger_account("acc-1");
        // Let the worker take the wake while the pass is still held.
        tokio::time::sleep(StdDuration::from_millis(200)).await;
        set_up.book.release.notify_one();
        running.await.unwrap();
        settled(&set_up.refresher).await;
        assert_eq!(
            set_up.calendars.listings.load(Ordering::SeqCst),
            3,
            "app start, the held pass, and the wake's pass"
        );
    }

    /// "Sync now" is a user action for the books it reads: a book that could
    /// not be read is named at once, not after a confirming round.
    #[tokio::test]
    async fn sync_now_names_a_book_failure_at_once() {
        let set_up = book_refresher();
        set_up.book.fail.store(true, Ordering::SeqCst);
        set_up.refresher.warm_contacts(false).await;
        let outcome = set_up.statuses.last_outcome();
        assert_eq!(outcome.failing.len(), 1, "the book's failure is named");
        assert_eq!(outcome.failing[0].account_id, "acc-1");
    }
}
