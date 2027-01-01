//! The handle itself: what it is made of, how it opens, and what each area of
//! calls works on.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use adapter_device_calendar::DeviceCalendarProvider;
use adapter_local::LocalAdapter;
use cal_core::licences::Licences;
use cal_core::{CalendarFeature, TasksFeature};
use host_core::account_host::AccountHost;
use host_core::accounts::AccountsRepo;
use host_core::cache::{CacheRefresher, CacheStore, Forcing, RefreshCoordinator};
use host_core::contact_save::ContactWriteHost;
use host_core::contact_sync::ContactSyncCore;
use host_core::containers::ContainerHost;
use host_core::db::SharedConn;
use host_core::event_anew::EventMoves;
use host_core::event_links::EventLinks;
use host_core::event_log::OnboardingService;
use host_core::event_meetings::EventMeetings;
use host_core::event_save::EventWriteHost;
use host_core::front::Front;
use host_core::operations::{Left, Operations};
use host_core::reads::ReadHost;
use host_core::registry::{AdapterRegistry, LOCAL_ID};
use host_core::startup::Opened;
use host_core::sync_target::SyncHost;
use host_core::task_actions::TaskActions;
use host_core::task_write::TaskWriteHost;
use host_core::user_prefs::UserPrefsRepo;
use host_core::write_notice::WriteNotice;
use host_core::DbHandle;
use plugin_core::PluginManager;
use sync_engine::{EventLogWriter, SecretStore};

use crate::calls::day_start::InVain;
use crate::event::Teller;
use crate::failures::Failures;
use crate::reminder_clock::{Bell, ReminderClock};
use crate::rounds::Rounds;
use crate::{HostError, HostObserver, HostResult};

/// The log of the process the host runs in, which its frontend set up: one
/// process has one, however many hosts it opens.
pub trait LogSink: Send + Sync {
    /// Where the log files are; `None` where there is no log.
    fn dir(&self) -> Option<PathBuf>;
    /// Write what `level` lets through from now on.
    fn set_level(&self, level: &str);
}

/// What a frontend hands over to open a host.
pub struct Setup {
    /// The database file. What else Aperio keeps lies beside it.
    pub db_path: PathBuf,
    /// Where passwords and tokens are kept, never in the database.
    pub secrets: Arc<dyn SecretStore>,
    /// The adapters this build has, already registered.
    pub plugins: Arc<PluginManager>,
    pub logs: Arc<dyn LogSink>,
    /// Is told what is another now.
    pub observer: Arc<dyn HostObserver>,
    /// What the build script of the app wrote of its libraries (`licence_list::List::write`).
    pub licences: &'static str,
}

pub struct Host {
    pub(crate) db: DbHandle,
    /// The store of this device, on the one connection that writes.
    pub(crate) adapter: LocalAdapter,
    pub(crate) registry: Arc<AdapterRegistry>,
    pub(crate) secret_store: Arc<dyn SecretStore>,
    /// Where refreshes and the pending changes run on their own.
    pub(crate) runtime: tokio::runtime::Handle,
    /// Takes a change of this device's own data for the next sync round. One of
    /// an account goes to its provider and is not written here.
    pub(crate) writer: Arc<EventLogWriter>,
    pub(crate) rounds: Rounds,
    /// Whether somebody has the app in front.
    pub(crate) front: Front,
    /// Held while a day begins: it does so once. What it holds then was tried last.
    pub(crate) day_begins: tokio::sync::Mutex<Option<InVain>>,
    onboarding: Arc<OnboardingService>,
    pub(crate) plugin_manager: Arc<PluginManager>,
    pub(crate) cache: Arc<CacheStore>,
    coord: Arc<RefreshCoordinator>,
    pub(crate) teller: Teller,
    /// Rings what is due, where the frontend has it ([`Host::start_reminders`]).
    pub(crate) clock: Arc<ReminderClock>,
    /// Hears of every write: the clock.
    pub(crate) notice: Arc<dyn WriteNotice>,
    pub(crate) cache_refresher: Arc<CacheRefresher>,
    /// The changes that wait for their provider on this device.
    pub(crate) operations: Arc<Operations>,
    /// How the contacts stand ("last synced"). The refresher's passes read them.
    pub(crate) contact_sync: Arc<ContactSyncCore>,
    /// The device's own calendars and reminders, once the frontend handed them
    /// over ([`Host::set_device_provider`]).
    device_provider: RwLock<Option<Arc<dyn DeviceCalendarProvider>>>,
    /// The sounds you imported, by the hash of what is in them.
    pub(crate) sounds_dir: PathBuf,
    pub(crate) logs: Arc<dyn LogSink>,
    licences: &'static str,
}

impl Host {
    /// Open the database, bring it up to date, and open every account in it.
    /// Called inside the runtime the host then lives in.
    pub fn open(setup: Setup) -> HostResult<Arc<Self>> {
        Self::open_noticed(setup, |clock| clock)
    }

    /// [`Host::open`], with who hears of the writes instead of the clock.
    pub(crate) fn open_noticed(
        setup: Setup,
        notice: impl FnOnce(Arc<ReminderClock>) -> Arc<dyn WriteNotice>,
    ) -> HostResult<Arc<Self>> {
        let Setup {
            db_path,
            secrets,
            plugins,
            logs,
            observer,
            licences,
        } = setup;
        let db = DbHandle::open(&db_path).map_err(HostError::internal)?;
        if let Ok(Some(level)) =
            UserPrefsRepo::new(&db.shared()).get(host_core::logging::PREF_LOG_LEVEL)
        {
            logs.set_level(&level);
        }
        // `.` for a bare file name.
        let data_dir = db_path
            .parent()
            .map_or_else(|| PathBuf::from("."), PathBuf::from);
        let adapter = LocalAdapter::new(db.shared()).with_read_pool(Arc::new(db.clone()));
        let Opened {
            registry,
            cache,
            coord,
            sync: graph,
            cache_reset,
        } = host_core::startup::open(&db, &data_dir, &secrets, &plugins);
        let clock = Arc::new(ReminderClock::new(
            db.shared(),
            Arc::clone(&registry),
            Arc::clone(&cache),
            Arc::clone(&observer),
        ));
        let teller = Teller {
            observer,
            clock: Arc::clone(&clock),
            failures: Failures::new(),
        };
        let cache_refresher = CacheRefresher::new(
            Arc::clone(&registry),
            Arc::clone(&cache),
            Arc::clone(&coord),
            db.shared(),
            Arc::new(teller.clone()),
        );
        let operations = Arc::new(Operations::new(
            Arc::clone(&registry),
            Arc::clone(&cache),
            db.clone(),
            Arc::clone(&graph.writer),
            Arc::new(teller.clone()),
        ));
        cache_refresher.set_operations(Arc::clone(&operations));
        let contact_sync = ContactSyncCore::new(db.shared());
        cache_refresher.set_contact_sync(Arc::clone(&contact_sync), Arc::new(teller.clone()));
        if cache_reset {
            // The next pass of [`Host::run_by_itself`] does not wait then.
            cache_refresher.trigger_background();
        }

        let host = Arc::new(Self {
            db,
            adapter,
            registry,
            secret_store: secrets,
            runtime: tokio::runtime::Handle::current(),
            writer: graph.writer,
            rounds: Rounds::new(graph.orchestrator, graph.kick),
            front: Front::new(false),
            day_begins: tokio::sync::Mutex::new(None),
            onboarding: graph.onboarding,
            plugin_manager: plugins,
            cache,
            coord,
            teller,
            notice: notice(Arc::clone(&clock)),
            clock,
            cache_refresher,
            operations,
            contact_sync,
            device_provider: RwLock::new(None),
            sounds_dir: host_core::sound_assets::sounds_dir_under(&data_dir),
            logs,
            licences,
        });
        host.place_opened();
        Ok(host)
    }

    /// Do from now on, for as long as the app runs, what nobody asks for: send the
    /// changes that wait for their provider, read the accounts again, and sync
    /// ([`crate::rounds`]). Called once, when the host is opened to be used.
    ///
    /// `in_front`: a desktop's app is there for as long as it runs. A phone says when
    /// it is (`app_in_front`), and until then nothing is read or fetched.
    pub fn run_by_itself(self: &Arc<Self>, in_front: bool) {
        self.front.set(in_front);
        let operations = Arc::clone(&self.operations);
        self.runtime.spawn(operations.keep_running());
        self.cache_refresher
            .start_periodic(&self.runtime, self.front.watch());
        let host = Arc::clone(self);
        self.runtime.spawn(async move { host.keep_syncing().await });
        let host = Arc::clone(self);
        self.runtime
            .spawn(async move { host.keep_telling_failures().await });
    }

    /// Ring from now on what is due, and what waited for this start. Once. A frontend whose
    /// system rings by itself hands the list over instead (`upcoming_reminders`).
    pub fn start_reminders(&self, bell: Arc<dyn Bell>) {
        self.clock.start(bell, &self.runtime);
    }

    /// Send what waits, for at most `within`, and say what is left: for an app
    /// the system is about to put to sleep, or woke for a moment.
    pub async fn send_pending_within(&self, within: std::time::Duration) -> HostResult<Left> {
        let left = self.operations.send_within(within).await;
        left.map_err(HostError::internal)
    }

    /// What is left of the changes that wait, now.
    pub fn pending_left(&self) -> HostResult<Left> {
        self.operations.left().map_err(HostError::internal)
    }

    /// The libraries this app is built from.
    pub fn licences(&self) -> Licences {
        Licences::read(self.licences)
    }

    /// Whether this device syncs with others.
    pub fn syncs(&self) -> bool {
        self.rounds.orchestrator.status().configured
    }

    // ── What a frontend in Rust works on itself ─────────────────────────────

    pub fn db(&self) -> &DbHandle {
        &self.db
    }

    pub fn registry(&self) -> &Arc<AdapterRegistry> {
        &self.registry
    }

    pub fn cache(&self) -> &Arc<CacheStore> {
        &self.cache
    }

    pub fn writer(&self) -> &Arc<EventLogWriter> {
        &self.writer
    }

    pub fn refresher(&self) -> &Arc<CacheRefresher> {
        &self.cache_refresher
    }

    // ── What the calls work on ──────────────────────────────────────────────

    /// The external account that has the calendar `calendar_id`, or `None` for
    /// one of this device. An id nobody knows counts as this device's; one of
    /// an account that is not open is an error.
    ///
    /// Which account a calendar belongs to is learned by listing them, so a
    /// frontend lists the calendars before it asks for events.
    pub(crate) fn route(&self, calendar_id: &str) -> HostResult<Option<Arc<dyn CalendarFeature>>> {
        let account = self
            .registry
            .account_for_calendar(calendar_id)
            .unwrap_or_else(|| LOCAL_ID.to_string());
        if account == LOCAL_ID {
            return Ok(None);
        }
        let adapter = self.registry.calendar_adapter(&account);
        let missing = || host_core::registry::calendar_not_routable(calendar_id);
        Ok(Some(adapter.ok_or_else(missing)?))
    }

    /// [`Host::route`] for a task list.
    pub(crate) fn route_task_list(
        &self,
        list_id: &str,
    ) -> HostResult<Option<Arc<dyn TasksFeature>>> {
        let account = self
            .registry
            .account_for_task_list(list_id)
            .unwrap_or_else(|| LOCAL_ID.to_string());
        if account == LOCAL_ID {
            return Ok(None);
        }
        let adapter = self.registry.task_adapter(&account);
        let missing = || host_core::registry::task_list_not_routable(list_id);
        Ok(Some(adapter.ok_or_else(missing)?))
    }

    /// What the views show, read from the cache and the local store.
    pub(crate) fn reads(&self) -> ReadHost<'_> {
        ReadHost {
            local: &self.adapter,
            registry: &self.registry,
            cache: &self.cache,
            coord: &self.coord,
            db: &self.db,
            event_log: &self.writer,
            runtime: self.runtime.clone(),
            observer: Arc::new(self.teller.clone()),
        }
    }

    pub(crate) fn task_writes(&self) -> TaskWriteHost<'_> {
        TaskWriteHost {
            db: &self.db,
            local: &self.adapter,
            registry: &self.registry,
            cache: &self.cache,
            event_log: &self.writer,
            operations: &self.operations,
            notice: &*self.notice,
        }
    }

    pub(crate) fn event_writes(&self) -> EventWriteHost<'_> {
        EventWriteHost {
            local: &self.adapter,
            registry: &self.registry,
            cache: &self.cache,
            db: &self.db,
            plugins: &self.plugin_manager,
            event_log: &self.writer,
            operations: &self.operations,
            notice: &*self.notice,
        }
    }

    pub(crate) fn contact_writes(&self) -> ContactWriteHost<'_> {
        ContactWriteHost {
            local: &self.adapter,
            registry: &self.registry,
            cache: &self.cache,
            coord: &self.coord,
            operations: &self.operations,
            runtime: self.runtime.clone(),
            observer: Arc::new(self.teller.clone()),
            notice: &*self.notice,
        }
    }

    /// Calendars, task lists, their sections, and address books.
    pub(crate) fn containers(&self) -> ContainerHost<'_> {
        ContainerHost {
            db: &self.db,
            local: &self.adapter,
            registry: &self.registry,
            cache: &self.cache,
            event_log: &self.writer,
            operations: &self.operations,
            notice: &*self.notice,
            observer: &self.teller,
        }
    }

    /// What you do with tasks.
    pub(crate) fn task_actions(&self) -> TaskActions<'_> {
        TaskActions {
            reads: self.reads(),
            writes: self.task_writes(),
        }
    }

    pub(crate) fn meetings(&self) -> EventMeetings<'_> {
        EventMeetings {
            reads: self.reads(),
            writes: self.event_writes(),
        }
    }

    /// Takes events elsewhere.
    pub(crate) fn event_moves(&self) -> EventMoves<'_> {
        EventMoves {
            reads: self.reads(),
            writes: self.event_writes(),
        }
    }

    /// An event's group and its private reminders.
    pub(crate) fn event_links(&self) -> EventLinks<'_> {
        EventLinks::new(&self.db, &self.writer)
    }

    pub fn accounts<'a>(&'a self, shared: &'a SharedConn) -> AccountHost<'a> {
        AccountHost {
            db: shared,
            secrets: self.secret_store.as_ref(),
            plugins: &self.plugin_manager,
            registry: &self.registry,
            event_log: &self.writer,
        }
    }

    pub(crate) fn sync_target<'a>(&'a self, shared: &'a SharedConn) -> SyncHost<'a> {
        SyncHost {
            db: shared,
            secrets: self.secret_store.as_ref(),
            plugins: &self.plugin_manager,
            orchestrator: &self.rounds.orchestrator,
            onboarding: &self.onboarding,
            event_log: &self.writer,
        }
    }

    // ── The device's own calendars ──────────────────────────────────────────

    pub(crate) fn device_provider(&self) -> Option<Arc<dyn DeviceCalendarProvider>> {
        self.device_provider.read().ok().and_then(|g| g.clone())
    }

    /// Hand over the device's calendars and reminders. An account that shows
    /// them opens with it.
    pub fn set_device_provider(&self, provider: Arc<dyn DeviceCalendarProvider>) {
        if let Ok(mut held) = self.device_provider.write() {
            *held = Some(Arc::clone(&provider));
        }
        for (account_id, _) in self.device_accounts() {
            self.register_device_adapter(&account_id, Arc::clone(&provider));
        }
    }

    // ── Refreshing ──────────────────────────────────────────────────────────

    /// Run `pass` on its own. The caller hears of it from the observer.
    pub(crate) fn refresh<F>(&self, pass: impl FnOnce(Arc<CacheRefresher>) -> F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let asked = self.cache_refresher.asked();
        let pass = pass(Arc::clone(&self.cache_refresher));
        self.runtime.spawn(async move {
            pass.await;
            drop(asked);
        });
    }

    /// A pass forced for `accounts`, an automatic round for the others
    /// (decision 271); queued behind a pass under way, never dropped.
    pub(crate) fn refresh_accounts(&self, accounts: BTreeSet<String>) {
        self.refresh(|refresher| async move {
            refresher.warm_all_queued(Forcing::Accounts(accounts)).await;
        });
    }

    /// Open what came through the sync, and close what went: an account made
    /// or deleted on another device is only a row here until then, without
    /// calendars, or with calendars that still show and reminders that still
    /// ring.
    ///
    /// Only accounts that have no adapter are opened, and those that were
    /// changed or signed in anew on another device: opening one throws away
    /// what its adapter knows and has it read everything again. One whose
    /// credentials are not on this device does not open; the screen to sign in
    /// again covers it.
    ///
    /// Called after every round, whatever its report says: a round that joins
    /// or resumes a dataset takes accounts from a SNAPSHOT, which the report
    /// does not count. It costs one query where there is nothing new.
    pub(crate) fn register_synced_accounts(&self) {
        let (registered, removed) = {
            let shared = self.db.shared();
            let repo = AccountsRepo::new(&shared);
            (
                self.registry.register_missing(&repo),
                self.registry.unregister_removed(&repo),
            )
        };
        // An account that never opened here may be gone too, and its changes with it.
        self.operations.accounts_synced();
        if registered.is_empty() && removed == 0 {
            return;
        }
        for account_id in &registered {
            self.synced_through_anew(account_id);
        }
        tracing::info!(
            target: "aperio::registry",
            registered = registered.len(),
            removed,
            "opened and closed adapters for accounts that came or went through sync",
        );
        if !registered.is_empty() {
            // An automatic pass: a network that is not there yet, right after
            // the start, is not reported before a second attempt. Queued: the
            // pass of the start may already have looked which accounts there are.
            self.refresh(|refresher| async move {
                refresher.warm_all_queued(false).await;
            });
        }
        // Now rather than after the pass.
        self.accounts_changed();
    }

    /// Accounts came or went with their calendars, lists and address books: the
    /// views read those anew, and nothing rings that belongs to one that went.
    pub fn accounts_changed(&self) {
        self.notice.accounts_changed();
        self.teller.listings_changed();
    }
}
