//! Adapter registry — routing layer between the host's calls and the
//! concrete adapter crates.
//!
//! It:
//!
//!   1. Constructs one adapter instance per persisted account (its
//!      `CalendarFeature` / `TasksFeature` / `ContactsFeature` surfaces)
//!      and keeps it alive for the lifetime of the app.
//!   2. Holds a reverse map `calendar_id → account_id` (and the
//!      same for task lists) so a single string identifier on the
//!      wire is enough to route a write back to the originating
//!      account.
//!   3. Aggregates the read side of the CalendarFeature /
//!      TasksFeature traits across all accounts so the existing
//!      command surface (`list_calendars`, `list_task_lists`)
//!      stays single-shot from the frontend's point of view.
//!
//! The local adapter is *not* registered here. It already lives in
//! Tauri state as a typed `LocalAdapter` and the commands call it
//! directly for the `local` account. External adapters all sit
//! behind `Arc<dyn CalendarFeature>` / `Arc<dyn TasksFeature>` so
//! the registry can grow new adapter kinds without changing the
//! routing code.
//!
//! ## Plugin routing (ABI v2)
//!
//! Every `register_*` fn loads the matching plugin via
//! [`plugin_core::PluginManager`] and opens a fresh per-account
//! instance with the account's JSON config + the secrets pulled
//! from the platform keychain. The host wraps that instance in
//! [`plugin_core::shim::FfiCalendarAdapter`] / `FfiTasksAdapter` /
//! `FfiContactsAdapter` so the rest of the host sees the same
//! `Arc<dyn CalendarFeature>` trait surface as before.
//!
//! The desktop loads the bundled plugins and the ones a user installed from
//! folders ([`plugin_core::PluginManager::scan_dir`]); the phone links the bundled
//! ones in and registers them with
//! [`plugin_core::PluginManager::register_linked`].

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use cal_core::{CalendarFeature, ContactsFeature, TasksFeature};
use plugin_core::shim::{FfiCalendarAdapter, FfiContactsAdapter, FfiTasksAdapter, FfiVcAdapter};
use plugin_core::{LoadedInstance, LoadedPlugin, PluginManager};
use serde_json::Value;
use sync_engine::SecretStore;
use tracing::warn;
use vc_core::VcAdapter;

use crate::account_gate::AccountGates;
use crate::account_setup::settings_digest;
use crate::accounts::{Account, AccountsRepo, AdapterKind, LOCAL_ACCOUNT_ID};
use crate::cache::CacheStore;
use crate::gate_observer::{ObservedCalendar, ObservedContacts, ObservedTasks, ObservedVc};

/// Account-id used for the implicit local adapter. Mirrors the value
/// the `accounts` table seeds during migration 0003.
pub const LOCAL_ID: &str = LOCAL_ACCOUNT_ID;

/// Tracks which account a calendar / task-list came from so writes
/// can find their way home. Filled lazily during the first
/// `list_calendars` / `list_task_lists` call after startup and
/// refreshed on every subsequent one.
#[derive(Debug, Default)]
struct Routes {
    calendar_to_account: HashMap<String, String>,
    list_to_account: HashMap<String, String>,
    /// Contact-list id → account id. Same shape as the others;
    /// filled lazily during the first `list_contact_lists` call
    /// and refreshed on every subsequent one.
    contact_list_to_account: HashMap<String, String>,
}

/// Reads this device's confirmed host-key pins.
///
/// A second small trait rather than a method on [`DeviceLocalRead`], because
/// the two answer different questions: one is keyed by account and follows the
/// schema, the other is keyed by `host:port` and is shared by every account
/// that talks to the same machine. Merging them would make the second look like
/// per-account state, which it is not — reconnecting a target you already
/// trusted must not ask you to confirm its fingerprint again.
pub trait HostKeyPins: Send + Sync {
    /// The confirmed fingerprint for `host_port`, or `None` if the user has not
    /// been shown one yet.
    fn peek(&self, host_port: &str) -> Option<String>;
}

/// Reads the values an adapter marked `device_local` for one account.
///
/// A seam rather than a concrete store, for the same reason `SecretStore` is
/// one: where these live is the host's business — `user_prefs` on both of
/// today's hosts, via `account_local` — and the registry only needs them to
/// arrive in time to open a plugin with.
pub trait DeviceLocalRead: Send + Sync {
    /// The stored values for `account_id`, restricted to `fields`. A field with
    /// nothing stored is simply absent; the adapter's own default then applies,
    /// which is the same thing that happens on a device where it was never set.
    fn load(
        &self,
        account_id: &str,
        fields: &[String],
    ) -> serde_json::Map<String, serde_json::Value>;
}

/// The data families one account's loaded adapter serves (see
/// [`AdapterRegistry::served_families`]). Meetings have no cache of their
/// own, so they are not a family here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServedFamilies {
    pub calendars: bool,
    pub tasks: bool,
    pub contacts: bool,
}

/// Process-wide registry of all non-local adapter instances.
pub struct AdapterRegistry {
    /// External adapters with CalendarFeature, keyed by account_id.
    external_cal: RwLock<HashMap<String, Arc<dyn CalendarFeature>>>,
    /// External adapters with TasksFeature, keyed by account_id.
    external_tasks: RwLock<HashMap<String, Arc<dyn TasksFeature>>>,
    /// External adapters with ContactsFeature, keyed by account_id.
    external_contacts: RwLock<HashMap<String, Arc<dyn ContactsFeature>>>,
    /// Videoconference adapters, keyed by account_id. A separate map rather
    /// than a slot on the cal/tasks/contacts shape because a meeting provider
    /// need not be a calendar: Zoom and Webex have their own accounts and their
    /// own sign-ins. An adapter that is BOTH — a provider whose calendar and
    /// meetings share one account — lands here and in `external_cal` from the
    /// same instance, which is what the capability list is for.
    external_vc: RwLock<HashMap<String, Arc<dyn VcAdapter>>>,
    /// Reverse lookup for routing writes back to the right adapter.
    routes: Mutex<Routes>,
    /// Accounts whose registration has already failed and been warned
    /// about. The post-sync sweep retries them every round (credentials
    /// can arrive at any time), so this keeps that retry from spamming a
    /// WARN per round; cleared for an account the moment it registers.
    unregisterable: Mutex<HashSet<String>>,
    /// The `config_json` each live adapter was REGISTERED with, keyed by
    /// account id. The post-sync sweep compares it against the persisted row:
    /// a synced `account.updated` (an edit made on another device) lands as a
    /// row update only, and without this the live adapter kept running the
    /// old server URL until the next app start. A mismatch triggers a rebuild
    /// for exactly that account.
    registered_config: Mutex<HashMap<String, Registered>>,
    /// How often another device sent an account another credential
    /// ([`Self::credential_changed`]).
    credential_changes: Mutex<HashMap<String, u64>>,
    /// The accounts whose adapter went because it did not open with their new
    /// settings, until [`Self::unregister_removed`] tells the host.
    lost_adapter: Mutex<HashSet<String>>,
    /// Hears of every adapter that goes or is replaced, so that what it is still
    /// reading is not kept ([`CacheStore::adapter_replaced`]). Set by the
    /// refresher, which is given both.
    cache: OnceLock<Arc<CacheStore>>,
    /// Loaded plugins keyed by their canonical id. Every
    /// `register_*` fn pulls the matching plugin out of here +
    /// opens a fresh per-account instance against it. Empty on
    /// the test path (in which case `register_*` calls fail
    /// cleanly with `RegistryError::PluginMissing`).
    plugin_manager: Arc<PluginManager>,
    /// Root for plugin-side persistent state — per-account
    /// `<data_dir>/plugin_state/<plugin>/<account_id>/` directories
    /// are computed off this and spliced into the InitConfig at
    /// open-instance time. Plugins that opt into a `state_dir`
    /// field (EWS, today) get a stable per-account location for
    /// caches, sync cookies, etc. Other plugins ignore the field.
    /// `None` on the test path so legacy `AdapterRegistry::new`
    /// call sites keep working without plumbing a temp dir.
    data_dir: Option<std::path::PathBuf>,
    /// Platform secret store (the injected seam). Desktop passes a
    /// keyring-backed impl; mobile passes a Keychain/Keystore bridge.
    /// The `register_*` builders read each account's credentials
    /// through this instead of a hard-coded keyring call, so the
    /// registry stays Tauri-/platform-free.
    secret_store: Arc<dyn SecretStore>,

    /// Reads this device's half of an account — the values its adapter marked
    /// `device_local`, which never travel on the account row.
    ///
    /// Set after construction rather than taken as a constructor argument.
    /// `register` receives only an `Account`, so these values have to reach it
    /// some other way, and threading a database handle through both hosts'
    /// setup for a feature no bundled adapter uses yet would be a wide change
    /// bought for a narrow thing. Absent means "no local half", which is
    /// exactly today's behaviour — a host that has not wired it is unchanged,
    /// not degraded.
    device_local: RwLock<Option<Arc<dyn DeviceLocalRead>>>,

    /// Set alongside [`Self::device_local`]. Absent means no adapter that
    /// declares a pin can be opened at all — which is the safe direction: a
    /// host that has not wired this refuses rather than connects unverified.
    host_key_pins: RwLock<Option<Arc<dyn HostKeyPins>>>,
    /// Host-channel capability tokens, keyed by account id.
    ///
    /// A token retires the moment it is dropped, so it has to outlive the
    /// instance it was minted for; parking it here ties its life to the
    /// registration. Re-registering an account replaces its token, which
    /// retires the old one into the grace ring where a report that was already
    /// in flight can still land.
    scope_tokens: Mutex<HashMap<String, plugin_core::host_channel::ScopeToken>>,
    /// The account gate every provider call tells what it met (stage
    /// 1b-1b-3): each adapter registered from a plugin is placed behind its
    /// observer ([`crate::gate_observer`]). Given at construction, so no
    /// such adapter is ever stored unwatched; `None` on the test path
    /// ([`Self::new`]). [`Self::probe_account`] opens one unwatched, on
    /// purpose: it asks with a form's values, which may name another
    /// server. A host's own adapter (the device calendar,
    /// [`Self::register_host_adapter`]) asks no provider and goes in as it
    /// is.
    gates: Option<AccountGates>,
}

/// What an adapter was registered with.
struct Registered {
    /// The account's `config_json`.
    config: String,
    /// Which server and user that names ([`settings_digest`]).
    digest: String,
    /// How many changes of its credentials there had been before it was opened
    /// ([`AdapterRegistry::credential_changed`]): with another number it has an old one.
    credentials: u64,
}

impl AdapterRegistry {
    /// Give the registry a way to read this device's half of an account.
    ///
    /// Safe to call before or after accounts are registered: an adapter already
    /// open keeps the configuration it was opened with until it is
    /// re-registered, which is the rule every other change to an account
    /// follows too.
    pub fn set_device_local_store(&self, store: Arc<dyn DeviceLocalRead>) {
        *self.device_local.write().expect("registry poisoned") = Some(store);
    }

    /// Give the registry this device's confirmed host-key pins.
    pub fn set_host_key_pins(&self, pins: Arc<dyn HostKeyPins>) {
        *self.host_key_pins.write().expect("registry poisoned") = Some(pins);
    }

    /// Write the confirmed fingerprint into the config, or refuse.
    ///
    /// Refusing is the whole point, and it cannot become a warning. An adapter
    /// handed an empty pin does not fail — it builds a verifier that accepts
    /// whatever key the network presents and remembers it, with nothing logged.
    /// The user would see a working connection.
    fn apply_host_key_pin(
        &self,
        schema: &plugin_core::account_schema::AccountSchema,
        config: &str,
    ) -> Result<Option<(String, String)>, RegistryError> {
        let Some(pin) = schema.host_key_pin.as_ref() else {
            return Ok(None);
        };
        let parsed: serde_json::Value = serde_json::from_str(config)
            .map_err(|e| RegistryError::Config(format!("malformed account config: {e}")))?;
        // Rendered rather than formatted from a JSON value, so a port that
        // arrives as a number and one that arrives as a string produce the same
        // lookup key — otherwise a pin confirmed under one shape would be
        // invisible under the other.
        let text_of = |key: &str| match parsed.get(key) {
            Some(serde_json::Value::String(s)) => s.trim().to_string(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        let host = text_of(&pin.host_field);
        let port = text_of(&pin.port_field);
        if host.is_empty() || port.is_empty() {
            return Err(RegistryError::Config(format!(
                "`{}` and `{}` are needed before this host's key can be verified",
                pin.host_field, pin.port_field
            )));
        }
        let host_port = format!("{host}:{port}");

        let pins = self.host_key_pins.read().expect("registry poisoned");
        let fingerprint = pins
            .as_ref()
            .and_then(|store| store.peek(&host_port))
            .unwrap_or_default();
        if fingerprint.trim().is_empty() {
            return Err(RegistryError::HostKeyNotTrusted { host_port });
        }
        Ok(Some((pin.field.clone(), fingerprint)))
    }

    /// This account's device-local values, or an empty map when nothing is
    /// wired or the schema marks no field.
    fn device_local_values(
        &self,
        account_id: &str,
        schema: &plugin_core::account_schema::AccountSchema,
    ) -> serde_json::Map<String, serde_json::Value> {
        // Secrets are excluded: they are device-local by living in the keychain,
        // and `init_config` already reads them from there. Asking this store for
        // them would be asking the wrong one.
        let fields: Vec<String> = schema
            .fields
            .iter()
            .filter(|f| f.device_local && !f.is_secret())
            .map(|f| f.key.clone())
            .collect();
        if fields.is_empty() {
            return serde_json::Map::new();
        }
        match self
            .device_local
            .read()
            .expect("registry poisoned")
            .as_ref()
        {
            Some(store) => store.load(account_id, &fields),
            None => serde_json::Map::new(),
        }
    }

    /// Construct a registry against the host's plugin manager.
    /// Production callers pass the `Arc<PluginManager>` built at
    /// app startup, with the plugins loaded; tests can pass an empty
    /// `PluginManager::new("0.1.0")` when they don't exercise the
    /// register / bootstrap path.
    pub fn new(plugin_manager: Arc<PluginManager>, secret_store: Arc<dyn SecretStore>) -> Self {
        Self::build(plugin_manager, secret_store, None, None)
    }

    /// Variant that records the host's data directory so per-
    /// account plugin state (sync cookies + cached items) can be
    /// persisted across restarts. Production startup uses this;
    /// tests can still call `new(plugin_manager)` and accept the
    /// "no persistence" fallback. `gates` is the account gate every
    /// provider call tells what it met (stage 1b-1b-3).
    pub fn with_data_dir(
        plugin_manager: Arc<PluginManager>,
        secret_store: Arc<dyn SecretStore>,
        data_dir: Option<std::path::PathBuf>,
        gates: AccountGates,
    ) -> Self {
        Self::build(plugin_manager, secret_store, data_dir, Some(gates))
    }

    fn build(
        plugin_manager: Arc<PluginManager>,
        secret_store: Arc<dyn SecretStore>,
        data_dir: Option<std::path::PathBuf>,
        gates: Option<AccountGates>,
    ) -> Self {
        Self {
            device_local: RwLock::new(None),
            host_key_pins: RwLock::new(None),
            external_cal: RwLock::new(HashMap::new()),
            external_tasks: RwLock::new(HashMap::new()),
            external_contacts: RwLock::new(HashMap::new()),
            external_vc: RwLock::new(HashMap::new()),
            routes: Mutex::new(Routes::default()),
            unregisterable: Mutex::new(HashSet::new()),
            registered_config: Mutex::new(HashMap::new()),
            credential_changes: Mutex::default(),
            lost_adapter: Mutex::default(),
            cache: OnceLock::new(),
            plugin_manager,
            data_dir,
            secret_store,
            scope_tokens: Mutex::new(HashMap::new()),
            gates,
        }
    }

    /// `adapter` behind the account gate's observer, where the registry
    /// has a gate.
    fn watched_calendar(
        &self,
        account_id: &str,
        adapter: Arc<dyn CalendarFeature>,
    ) -> Arc<dyn CalendarFeature> {
        match &self.gates {
            Some(gates) => Arc::new(ObservedCalendar::new(account_id, gates.clone(), adapter)),
            None => adapter,
        }
    }

    /// [`Self::watched_calendar`] for a task adapter.
    fn watched_tasks(
        &self,
        account_id: &str,
        adapter: Arc<dyn TasksFeature>,
    ) -> Arc<dyn TasksFeature> {
        match &self.gates {
            Some(gates) => Arc::new(ObservedTasks::new(account_id, gates.clone(), adapter)),
            None => adapter,
        }
    }

    /// [`Self::watched_calendar`] for a contacts adapter.
    fn watched_contacts(
        &self,
        account_id: &str,
        adapter: Arc<dyn ContactsFeature>,
    ) -> Arc<dyn ContactsFeature> {
        match &self.gates {
            Some(gates) => Arc::new(ObservedContacts::new(account_id, gates.clone(), adapter)),
            None => adapter,
        }
    }

    /// [`Self::watched_calendar`] for a meeting provider. The calendar of
    /// its meetings is built on the watched adapter, so its reads are
    /// watched there, for the whole account.
    fn watched_vc(&self, account_id: &str, adapter: Arc<dyn VcAdapter>) -> Arc<dyn VcAdapter> {
        match &self.gates {
            Some(gates) => Arc::new(ObservedVc::new(account_id, gates.clone(), adapter)),
            None => adapter,
        }
    }

    /// Compute the per-account state directory for `plugin_id`,
    /// creating it on disk if it doesn't exist yet. Returns
    /// `None` when the registry was built without a data_dir
    /// (test path) or when directory creation fails — the
    /// adapter then falls back to in-memory state, exactly as
    /// before the persistence work landed.
    fn plugin_state_dir(&self, plugin_id: &str, account_id: &str) -> Option<std::path::PathBuf> {
        let root = self.data_dir.as_ref()?;
        let dir = root.join("plugin_state").join(plugin_id).join(account_id);
        if let Err(err) = std::fs::create_dir_all(&dir) {
            tracing::warn!(
                ?err,
                path = %dir.display(),
                "couldn't create plugin state dir; persistence disabled",
            );
            return None;
        }
        Some(dir)
    }

    /// Build adapters for every persisted external account. Failures
    /// per account are logged and skipped so one broken row doesn't
    /// stop the rest of the app from booting.
    pub fn bootstrap(&self, repo: &AccountsRepo<'_>) {
        self.register_persisted(repo, false);
    }

    /// Register adapters for persisted accounts that currently have NO
    /// adapter, and return how many were newly registered.
    ///
    /// Accounts that arrive through SYNC (a restore into a fresh install,
    /// or an account added on another device) are written straight into
    /// the `accounts` table by the event-log applier — they never pass
    /// through the add-account commands that call [`Self::register`], so
    /// their adapter only ever comes up at the next [`Self::bootstrap`].
    /// Until then the sidebar shows the account name with no containers
    /// and no items. Hosts call this after a sync round that applied
    /// something to close that gap without an app restart.
    ///
    /// Deliberately NOT a blanket re-bootstrap: re-registering a live
    /// account rebuilds its plugin instance and throws away the adapter's
    /// in-memory provider state, so e.g. EWS would cold-start and re-drain
    /// every item. Only adapter-less accounts are touched. Accounts whose
    /// credentials don't exist on this device fail `try_register` — that's
    /// expected (the reconnect wizard covers them); they're logged and
    /// skipped, exactly as at bootstrap.
    pub fn register_missing(&self, repo: &AccountsRepo<'_>) -> Vec<String> {
        self.register_persisted(repo, true)
    }

    /// Another device sent a credential for `account_id`, and it is not the one that was here.
    /// The adapter was given that one when it opened and would go on being refused with it, so
    /// the next [`Self::register_missing`] opens it anew.
    pub(crate) fn credential_changed(&self, account_id: &str) {
        let mut changes = self.credential_changes.lock().expect("registry poisoned");
        *changes.entry(account_id.to_owned()).or_default() += 1;
    }

    fn credential_changes(&self, account_id: &str) -> u64 {
        let changes = self.credential_changes.lock().expect("registry poisoned");
        changes.get(account_id).copied().unwrap_or_default()
    }

    /// The other half of [`Self::register_missing`]: drop the adapter of every
    /// account whose row is gone — deleted on another device, the deletion
    /// applied by a sync round. Without this its calendars, lists and address
    /// books stay readable, and its reminders keep ringing, until the next app
    /// start. Returns the number of accounts without an adapter since the last
    /// time, those whose new settings did not open among them; nothing when the
    /// rows cannot be read (a failed read is not a deletion).
    pub fn unregister_removed(&self, repo: &AccountsRepo<'_>) -> usize {
        // The adapters first, the rows after: every registration commits its
        // row before it inserts the adapter, so an adapter seen here has its
        // row in the list below unless the row is really gone. The other
        // order would take an account created in between for a deleted one.
        let mut registered: HashSet<String> = HashSet::new();
        registered.extend(
            self.external_cal
                .read()
                .expect("registry cal poison")
                .keys()
                .cloned(),
        );
        registered.extend(
            self.external_tasks
                .read()
                .expect("registry tasks poison")
                .keys()
                .cloned(),
        );
        registered.extend(
            self.external_contacts
                .read()
                .expect("registry contacts poison")
                .keys()
                .cloned(),
        );
        registered.extend(
            self.external_vc
                .read()
                .expect("registry vc poison")
                .keys()
                .cloned(),
        );
        let accounts: HashSet<String> = match repo.list() {
            Ok(rows) => rows.into_iter().map(|account| account.id).collect(),
            Err(err) => {
                warn!(?err, "failed to list accounts; nothing unregistered");
                return 0;
            }
        };
        let lost = std::mem::take(&mut *self.lost_adapter.lock().expect("registry poisoned"));
        let mut removed = lost.len();
        for id in registered.difference(&accounts) {
            self.unregister(id);
            removed += 1;
        }
        removed
    }

    /// Shared body of [`Self::bootstrap`] + [`Self::register_missing`].
    /// `only_missing` skips accounts that already have an adapter.
    /// Returns the number of accounts newly registered.
    fn register_persisted(&self, repo: &AccountsRepo<'_>, only_missing: bool) -> Vec<String> {
        let phase = if only_missing {
            "post-sync"
        } else {
            "bootstrap"
        };
        let accounts = match repo.list() {
            Ok(a) => a,
            Err(err) => {
                warn!(?err, phase, "failed to list accounts");
                return Vec::new();
            }
        };
        let mut registered = Vec::new();
        for account in accounts {
            // Local is host-internal; DeviceCalendar is built + inserted by
            // `aperio-host` once the phone hands its store over. Neither registers here.
            if account.adapter_kind.is_host_internal() {
                continue;
            }
            // A storage backend has nothing to place, so `has_adapter` is
            // false for it forever — and without this it would be counted as
            // newly registered on EVERY pass. Both hosts read a non-zero count
            // as "new accounts arrived" and answer with a full warm pass and a
            // three-scope cache broadcast, so a single WebDAV account would
            // have meant a network fetch for every container of every account,
            // and list churn on both frontends, after every sync round.
            if self.is_sync_only(&account.adapter_kind) {
                continue;
            }
            if only_missing && self.has_adapter(&account.id) {
                // A live adapter is left alone — rebuilding drops the plugin
                // instance's in-memory state — UNLESS the persisted config no
                // longer matches what it was registered with: then a synced
                // `account.updated` (an edit from another device) changed the
                // row under it, and the rebuild is exactly what's wanted. So it
                // is where a credential came from there. The rebuild counts as
                // a registration so the hosts answer with their warm pass,
                // fetching from the new endpoint.
                // An adapter with NO recorded fingerprint (registered through
                // a non-schema path) is treated as current — the pre-existing
                // "never rebuild a live adapter" behaviour — because a missing
                // entry misread as "changed" would rebuild it every round and
                // answer each with a full warm pass.
                let credentials = self.credential_changes(&account.id);
                let unchanged = self
                    .registered_config
                    .lock()
                    .expect("registry poisoned")
                    .get(&account.id)
                    .is_none_or(|with| {
                        with.config == account.config_json && with.credentials == credentials
                    });
                if unchanged {
                    continue;
                }
            }
            match self.try_register(&account) {
                Ok(()) => {
                    registered.push(account.id.clone());
                    self.unregisterable
                        .lock()
                        .expect("registry poisoned")
                        .remove(&account.id);
                    // INFO-level so a user diagnosing "calendar X
                    // shows no events" can verify the adapter
                    // actually came up for that account.
                    tracing::info!(
                        target: "aperio::registry",
                        account_id = %account.id,
                        kind = ?account.adapter_kind,
                        display_name = %account.display_name,
                        phase,
                        "registered external account adapter",
                    );
                }
                Err(err) => {
                    // An account that CANNOT register (credentials absent on
                    // this device — the §19.11 reconnect wizard's job) fails
                    // again on every single pass. `bootstrap` runs once, so
                    // it warns; the post-sync sweep runs after every round,
                    // so warning each time would be pure log spam. Warn once
                    // per account, then drop to debug until it succeeds (a
                    // successful registration removes it from the set, so a
                    // later regression warns again).
                    let first = self
                        .unregisterable
                        .lock()
                        .expect("registry poisoned")
                        .insert(account.id.clone());
                    if first {
                        warn!(
                            account_id = %account.id,
                            kind = ?account.adapter_kind,
                            ?err,
                            phase,
                            "skipping account"
                        );
                    } else {
                        tracing::debug!(
                            account_id = %account.id,
                            kind = ?account.adapter_kind,
                            ?err,
                            phase,
                            "still skipping account"
                        );
                    }
                }
            }
        }
        registered
    }

    /// Whether this adapter places nothing here — its only capability is sync.
    ///
    /// Read off the manifests directly rather than through `adapter_kinds()`,
    /// which hides disabled plugins: switching one off must not change what the
    /// sweep does with its accounts.
    fn is_sync_only(&self, adapter_kind: &crate::accounts::AdapterKind) -> bool {
        self.plugin_manager
            .any_plugin_for_adapter_kind(adapter_kind.as_str())
            .is_some_and(|p| p.manifest.only_syncs())
    }

    /// Whether ANY adapter map holds an instance for this account. All four are
    /// asked because the surfaces an account fills depend on its kind (VC
    /// accounts only ever land in `external_vc`, Todoist only in
    /// `external_tasks`, …). Public so a command can refuse honestly instead of
    /// no-opping: "re-sync from scratch" on an account whose adapter never
    /// registered wipes nothing, fetches nothing, and used to say nothing.
    pub fn has_adapter(&self, account_id: &str) -> bool {
        self.external_cal
            .read()
            .expect("registry cal poison")
            .contains_key(account_id)
            || self
                .external_tasks
                .read()
                .expect("registry tasks poison")
                .contains_key(account_id)
            || self
                .external_contacts
                .read()
                .expect("registry contacts poison")
                .contains_key(account_id)
            || self
                .external_vc
                .read()
                .expect("registry vc poison")
                .contains_key(account_id)
    }

    /// Which data families the loaded adapter of `account_id` serves, or
    /// `None` when the account has no adapter at all: its plugin is missing,
    /// switched off or did not open (credentials absent on this device).
    ///
    /// Read off the adapter maps, which a registration fills from the
    /// plugin's declared capabilities and nothing else. So an adapter that
    /// stops declaring a family — a new version of its plugin — shows up
    /// here as a family it no longer serves, while an account whose adapter
    /// is simply not there says nothing about what it would serve.
    pub fn served_families(&self, account_id: &str) -> Option<ServedFamilies> {
        if !self.has_adapter(account_id) {
            return None;
        }
        Some(ServedFamilies {
            calendars: self
                .external_cal
                .read()
                .expect("registry cal poison")
                .contains_key(account_id),
            tasks: self
                .external_tasks
                .read()
                .expect("registry tasks poison")
                .contains_key(account_id),
            contacts: self
                .external_contacts
                .read()
                .expect("registry contacts poison")
                .contains_key(account_id),
        })
    }

    /// Register a single account at runtime. Used by
    /// `create_account` after a successful authentication smoke
    /// test so the new adapter becomes routable immediately
    /// without an app restart.
    pub fn register(&self, account: &Account) -> Result<(), RegistryError> {
        self.try_register(account)
    }

    /// Insert a host-constructed (non-plugin) adapter's feature surfaces
    /// directly under `account_id`. The mobile device-calendar adapter is built
    /// in `aperio-host` over the store the phone hands in, so it can't come
    /// through the plugin manager, and is registered here.
    /// `cal` and `tasks` are usually clones of the same `Arc<DeviceAdapter>`
    /// coerced to each trait object (it implements both). Re-registering an
    /// account id overwrites the prior entry. Routes are filled lazily by the
    /// next `list_calendars` / `list_task_lists`, as for plugin adapters.
    pub fn register_host_adapter(
        &self,
        account_id: &str,
        cal: Option<Arc<dyn CalendarFeature>>,
        tasks: Option<Arc<dyn TasksFeature>>,
    ) {
        if let Some(cal) = cal {
            self.external_cal
                .write()
                .expect("registry cal poison")
                .insert(account_id.to_string(), cal);
        }
        if let Some(tasks) = tasks {
            self.external_tasks
                .write()
                .expect("registry tasks poison")
                .insert(account_id.to_string(), tasks);
        }
    }

    /// Insert a host-constructed contacts surface under `account_id`, as
    /// [`Self::register_host_adapter`] does for calendars and tasks: for a
    /// host's own adapter, and for the hosts' tests of what a contact write
    /// does to the cache. Re-registering an account id overwrites the prior
    /// entry.
    pub fn register_host_contacts(&self, account_id: &str, contacts: Arc<dyn ContactsFeature>) {
        self.external_contacts
            .write()
            .expect("registry contacts poison")
            .insert(account_id.to_string(), contacts);
    }

    /// Drop the adapter for `account_id`. Called from
    /// `delete_account` so the registry doesn't hand out a stale
    /// reference after deletion.
    pub fn unregister(&self, account_id: &str) {
        self.drop_adapters(account_id);
        self.registered_config
            .lock()
            .expect("registry poisoned")
            .remove(account_id);
        let mut routes = self.routes.lock().expect("registry routes poison");
        routes
            .calendar_to_account
            .retain(|_, owner| owner != account_id);
        routes
            .list_to_account
            .retain(|_, owner| owner != account_id);
        routes
            .contact_list_to_account
            .retain(|_, owner| owner != account_id);
    }

    /// Take `account_id` out of every adapter map.
    fn drop_adapters(&self, account_id: &str) {
        self.external_cal
            .write()
            .expect("registry cal poison")
            .remove(account_id);
        self.external_tasks
            .write()
            .expect("registry tasks poison")
            .remove(account_id);
        self.external_contacts
            .write()
            .expect("registry contacts poison")
            .remove(account_id);
        self.external_vc
            .write()
            .expect("registry vc poison")
            .remove(account_id);
        self.adapter_replaced(account_id, false);
    }

    /// Tell `cache` of every adapter that goes or is replaced from here on.
    pub(crate) fn set_cache(&self, cache: Arc<CacheStore>) {
        let _ = self.cache.set(cache);
    }

    fn adapter_replaced(&self, account_id: &str, another: bool) {
        if let Some(cache) = self.cache.get() {
            cache.adapter_replaced(account_id, another);
        }
    }

    /// What the account was when its adapter was registered
    /// ([`settings_digest`]); `None` for a host's own adapter.
    pub(crate) fn registered_as(&self, account_id: &str) -> Option<String> {
        let registered = self.registered_config.lock().expect("registry poisoned");
        registered.get(account_id).map(|with| with.digest.clone())
    }

    /// Let the adapter of `account_id` count as registered with `config`.
    #[cfg(test)]
    pub(crate) fn note_registered(&self, account_id: &str, config: &str) {
        let with = Registered {
            config: config.to_owned(),
            digest: settings_digest(None, config),
            credentials: self.credential_changes(account_id),
        };
        let mut registered = self.registered_config.lock().expect("registry poisoned");
        registered.insert(account_id.to_owned(), with);
    }

    /// Run `place`, which fills the adapter maps for `account_id`, and take
    /// out whatever it placed if it fails part-way. A plugin can declare a
    /// family whose surface this host cannot open (a sub-vtable of an unknown
    /// revision, or one without its minimum methods) while the families before
    /// it opened fine. Left in, those would make a half-registered account
    /// look like a loaded adapter that serves fewer families
    /// ([`Self::served_families`]), and the cache of the families it still
    /// declares would be discarded at the next start. A failed registration
    /// leaves no adapter behind: the account is one whose adapter did not
    /// load, which keeps everything and is retried by the next sweep.
    fn placed_whole<T>(
        &self,
        account_id: &str,
        place: impl FnOnce() -> Result<T, RegistryError>,
    ) -> Result<T, RegistryError> {
        place().inspect_err(|_| self.drop_adapters(account_id))
    }

    /// Look up the account-id that owns `calendar_id`. Returns
    /// `None` when the id has not been seen by `list_calendars`
    /// since startup — in that case the calling command can fall
    /// back to "assume local".
    pub fn account_for_calendar(&self, calendar_id: &str) -> Option<String> {
        self.routes
            .lock()
            .expect("registry routes poison")
            .calendar_to_account
            .get(calendar_id)
            .cloned()
    }

    pub fn account_for_task_list(&self, list_id: &str) -> Option<String> {
        self.routes
            .lock()
            .expect("registry routes poison")
            .list_to_account
            .get(list_id)
            .cloned()
    }

    pub fn account_for_contact_list(&self, list_id: &str) -> Option<String> {
        self.routes
            .lock()
            .expect("registry routes poison")
            .contact_list_to_account
            .get(list_id)
            .cloned()
    }

    /// Snapshot every registered CalendarFeature adapter together with
    /// its owning account id. The lock is dropped before the caller
    /// awaits anything on the adapters, so a slow adapter doesn't
    /// block concurrent `register` / `unregister` calls from
    /// `create_account` / `delete_account`.
    pub fn snapshot_calendar_adapters(&self) -> Vec<(String, Arc<dyn CalendarFeature>)> {
        self.external_cal
            .read()
            .expect("registry cal poison")
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    pub fn snapshot_task_adapters(&self) -> Vec<(String, Arc<dyn TasksFeature>)> {
        self.external_tasks
            .read()
            .expect("registry tasks poison")
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    pub fn snapshot_contact_adapters(&self) -> Vec<(String, Arc<dyn ContactsFeature>)> {
        self.external_contacts
            .read()
            .expect("registry contacts poison")
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Whether this account moves an event between its calendars itself.
    pub fn moves_events(&self, account_id: &str) -> bool {
        self.calendar_adapter(account_id)
            .is_some_and(|adapter| adapter.moves_events())
    }

    pub fn calendar_adapter(&self, account_id: &str) -> Option<Arc<dyn CalendarFeature>> {
        self.external_cal
            .read()
            .expect("registry cal poison")
            .get(account_id)
            .cloned()
    }

    pub fn task_adapter(&self, account_id: &str) -> Option<Arc<dyn TasksFeature>> {
        self.external_tasks
            .read()
            .expect("registry tasks poison")
            .get(account_id)
            .cloned()
    }

    pub fn contact_adapter(&self, account_id: &str) -> Option<Arc<dyn ContactsFeature>> {
        self.external_contacts
            .read()
            .expect("registry contacts poison")
            .get(account_id)
            .cloned()
    }

    /// Borrow the registered videoconference adapter for
    /// `account_id`, or `None` when nothing is registered.
    /// Used by the meeting commands (attach, detach, inspect;
    /// desktop and aperio-host) and by `register` to build a
    /// meeting-backed calendar.
    pub fn vc_adapter(&self, account_id: &str) -> Option<Arc<dyn VcAdapter>> {
        self.external_vc
            .read()
            .expect("registry vc poison")
            .get(account_id)
            .cloned()
    }

    /// Snapshot every registered VcAdapter. Drives the
    /// AccountsDialog's "which providers do I have signed in?"
    /// rendering when the user picks "Generate meeting link"
    /// on a new event.
    pub fn snapshot_vc_adapters(&self) -> Vec<(String, Arc<dyn VcAdapter>)> {
        self.external_vc
            .read()
            .expect("registry vc poison")
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Record that a calendar id has been observed against
    /// `account_id`. Used by `list_calendars` to register the
    /// local adapter's rows so subsequent get_events calls can
    /// route them home the same way external rows are routed.
    pub fn note_calendar_route(&self, calendar_id: &str, account_id: &str) {
        self.routes
            .lock()
            .expect("registry routes poison")
            .calendar_to_account
            .insert(calendar_id.to_string(), account_id.to_string());
    }

    pub fn note_task_list_route(&self, list_id: &str, account_id: &str) {
        self.routes
            .lock()
            .expect("registry routes poison")
            .list_to_account
            .insert(list_id.to_string(), account_id.to_string());
    }

    pub fn note_contact_list_route(&self, list_id: &str, account_id: &str) {
        self.routes
            .lock()
            .expect("registry routes poison")
            .contact_list_to_account
            .insert(list_id.to_string(), account_id.to_string());
    }

    // ─────────────────────────────────────────────────────────────
    // Plugin-routing helpers
    // ─────────────────────────────────────────────────────────────

    /// The plugins the accounts are served by.
    pub(crate) fn plugins(&self) -> &PluginManager {
        &self.plugin_manager
    }

    /// Resolve a plugin by id or surface a clear `PluginMissing`
    /// error. The §20.8 "Plugin fehlt" UX hook is what surfaces
    /// these to the user.
    fn require_plugin(&self, plugin_id: &str) -> Result<Arc<LoadedPlugin>, RegistryError> {
        self.plugin_manager
            .get(plugin_id)
            .ok_or_else(|| RegistryError::PluginMissing(plugin_id.to_string()))
    }

    /// Open an instance of the named plugin with the supplied JSON
    /// config. Maps plugin-side errors into the registry error
    /// type so callers can handle them uniformly.
    /// Park a capability token for the lifetime of this account's
    /// registration. Replacing one retires its predecessor.
    fn retain_scope(&self, account_id: &str, scope: plugin_core::host_channel::ScopeToken) {
        self.scope_tokens
            .lock()
            .expect("scope token map poisoned")
            .insert(account_id.to_string(), scope);
    }

    fn open_plugin_instance(
        &self,
        plugin_id: &str,
        config_json: String,
    ) -> Result<Arc<LoadedInstance>, RegistryError> {
        let plugin = self.require_plugin(plugin_id)?;
        self.plugin_manager
            .open_instance(plugin, &config_json)
            .map_err(|err| RegistryError::Construct(err.to_string()))
    }

    /// Smoke-test entered credentials WITHOUT persisting: open an EPHEMERAL
    /// instance from (kind + config + secret) — the same per-kind config the
    /// `register_*` paths build — run the kind's read probe (list_calendars /
    /// list_task_lists), then drop it. `Ok(())` = the credentials work.
    /// `Unsupported` for kinds with no credential probe: the callers report it
    /// as an error, and the forms offer no test for such a kind
    /// ([`crate::account_setup::supports_credential_test`]).
    pub async fn probe_account(
        &self,
        adapter_kind: &AdapterKind,
        config_json: &str,
        secret: Option<&str>,
    ) -> Result<(), RegistryError> {
        // Everything this needs is declared. Which plugin serves the kind, which
        // field is the credential and under which key it belongs in the config,
        // and whether the probe should list calendars or task lists — the
        // manifest answers all three, so there is no per-kind arm here any more
        // and a new adapter needs no edit to this file.
        let plugin = self
            .plugin_manager
            .plugin_for_adapter_kind(adapter_kind.as_str())
            .ok_or_else(|| RegistryError::Unsupported(adapter_kind.as_str().to_string()))?;
        let schema = plugin
            .manifest
            .account
            .clone()
            .ok_or_else(|| RegistryError::Unsupported(adapter_kind.as_str().to_string()))?;

        // Nothing the form could authenticate with — see
        // `account_setup::supports_credential_test`. Refused here as
        // UNSUPPORTED, which is the answer this function's own contract
        // promised and could never reach: construction failed first, and its
        // message named the built-in `client_id` that the user never enters and
        // the account never carries.
        if !crate::account_setup::supports_credential_test(&schema) {
            return Err(RegistryError::Unsupported(
                adapter_kind.as_str().to_string(),
            ));
        }

        // A probe never persists, so it reads the secret straight from the
        // caller rather than from the keychain: the account does not exist yet.
        // An adapter whose credential is genuinely optional — a public iCal
        // feed — gets `None` and says so through its own schema rather than
        // through a special case here.
        let mut config = crate::account_setup::init_config(&schema, config_json, |_slot| {
            secret
                .map(str::to_string)
                .ok_or(sync_engine::SecretError::NotFound)
        })
        .map_err(|err| RegistryError::Construct(err.to_string()))?;

        // The confirmed host key, exactly as `register_from_schema` merges it
        // below. This was the ONE opener in the tree that skipped it, and the
        // omission was invisible for as long as the plugin tolerated a missing
        // pin: the probe opened an adapter whose verifier would have accepted
        // any key, and for a sync-only plugin — which has no listing to run —
        // that open IS the whole test, so the button answered "fine" without
        // ever consulting the pin it was implicitly relying on.
        //
        // Merging it here makes the test agree with what the account will
        // actually do: a confirmed host passes, an unconfirmed one is refused
        // by `HostKeyNotTrusted`, which both frontends already recognise and
        // translate — rather than by a message from inside the plugin that
        // nothing up here can act on.
        if let Some((key, fingerprint)) = self.apply_host_key_pin(&schema, &config)? {
            config = merge_account_config(&config, &[(&key, Value::String(fingerprint))])?;
        }

        let instance = self.open_plugin_instance(&plugin.manifest.id, config)?;

        // Prefer the calendar surface when the plugin has one: it is the
        // cheaper listing on every adapter that offers both.
        let caps = &plugin.manifest.capabilities;
        if caps.contains(&plugin_core::Capability::Calendar) {
            let adapter = FfiCalendarAdapter::new(instance).ok_or_else(|| {
                RegistryError::Construct("plugin doesn't expose the CalendarFeature surface".into())
            })?;
            adapter
                .list_calendars()
                .await
                .map(|_| ())
                .map_err(RegistryError::Probe)
        } else if caps.contains(&plugin_core::Capability::Tasks) {
            let adapter = FfiTasksAdapter::new(instance).ok_or_else(|| {
                RegistryError::Construct("plugin doesn't expose the TasksFeature surface".into())
            })?;
            adapter
                .list_task_lists()
                .await
                .map(|_| ())
                .map_err(RegistryError::Probe)
        } else {
            // Nothing cheap to list. Opening the instance already exercised the
            // config, which is most of what a probe is for, so this is a pass
            // rather than a failure.
            Ok(())
        }
    }

    /// Insert the calendar slot for `account_id`. Wraps the
    /// FfiAdapter::new failure mode into a clear error so
    /// downstream callers (the AccountsDialog "this account
    /// can't be loaded" hint) see why.
    fn insert_calendar(
        &self,
        account_id: &str,
        instance: Arc<LoadedInstance>,
    ) -> Result<(), RegistryError> {
        let adapter = FfiCalendarAdapter::new(instance).ok_or_else(|| {
            RegistryError::Construct("plugin doesn't expose the CalendarFeature surface".into())
        })?;
        let adapter = self.watched_calendar(account_id, Arc::new(adapter));
        self.external_cal
            .write()
            .expect("registry cal poison")
            .insert(account_id.to_string(), adapter);
        Ok(())
    }

    fn insert_tasks(
        &self,
        account_id: &str,
        instance: Arc<LoadedInstance>,
    ) -> Result<(), RegistryError> {
        let adapter = FfiTasksAdapter::new(instance).ok_or_else(|| {
            RegistryError::Construct("plugin doesn't expose the TasksFeature surface".into())
        })?;
        let adapter = self.watched_tasks(account_id, Arc::new(adapter));
        self.external_tasks
            .write()
            .expect("registry tasks poison")
            .insert(account_id.to_string(), adapter);
        Ok(())
    }

    fn insert_contacts(
        &self,
        account_id: &str,
        instance: Arc<LoadedInstance>,
    ) -> Result<(), RegistryError> {
        let adapter = FfiContactsAdapter::new(instance).ok_or_else(|| {
            RegistryError::Construct("plugin doesn't expose the ContactsFeature surface".into())
        })?;
        let adapter = self.watched_contacts(account_id, Arc::new(adapter));
        self.external_contacts
            .write()
            .expect("registry contacts poison")
            .insert(account_id.to_string(), adapter);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn place_vc_for_tests(&self, account_id: &str, adapter: Arc<dyn VcAdapter>) {
        let mut accounts = self.external_vc.write().expect("registry vc poison");
        accounts.insert(account_id.to_string(), adapter);
    }

    fn insert_vc(
        &self,
        account_id: &str,
        instance: Arc<LoadedInstance>,
    ) -> Result<(), RegistryError> {
        let adapter = FfiVcAdapter::new(instance).ok_or_else(|| {
            RegistryError::Construct("plugin doesn't expose the VcAdapter surface".into())
        })?;
        let adapter = self.watched_vc(account_id, Arc::new(adapter));
        self.external_vc
            .write()
            .expect("registry vc poison")
            .insert(account_id.to_string(), adapter);
        Ok(())
    }

    fn try_register(&self, account: &Account) -> Result<(), RegistryError> {
        // Host-internal kinds have no plugin and never did: the local store is
        // built in, and the device calendar is built in `aperio-host` over
        // the store the phone hands in. Both are inserted by their own host code.
        if account.adapter_kind.is_host_internal() {
            return Ok(());
        }

        // Which plugin serves this kind is the PLUGIN's statement, read from
        // the loaded manifests. The host carries no table — that table was what
        // forced an edit to the core before any adapter could exist.
        let plugin = self
            .plugin_manager
            .plugin_for_adapter_kind(account.adapter_kind.as_str());

        // A plugin that also declares an account schema registers generically:
        // the schema says which secrets it wants and what to call them, so an
        // adapter Aperio has never seen opens exactly like one it ships.
        if let Some(plugin) = &plugin {
            if let Some(schema) = plugin.manifest.account.clone() {
                let digest = settings_digest(Some(&schema), &account.config_json);
                let before = self.registered_as(&account.id);
                let another = before.is_some_and(|before| before != digest);
                // Before the keychain is read: one that comes after that is not in this adapter.
                let credentials = self.credential_changes(&account.id);
                let opened =
                    self.register_from_schema(account, &plugin.manifest.id.clone(), &schema);
                if let Err(err) = opened {
                    // The adapter from before serves the server the account had. Left
                    // in, it would show that one's tasks under the new settings, and
                    // send yours there.
                    if another && self.has_adapter(&account.id) {
                        let mut lost = self.lost_adapter.lock().expect("registry poisoned");
                        lost.insert(account.id.clone());
                        drop(lost);
                        self.drop_adapters(&account.id);
                        self.adapter_replaced(&account.id, true);
                    }
                    return Err(err);
                }
                // Remember what this adapter was built FROM, so the post-sync
                // sweep can tell a live-but-stale adapter (a synced config
                // edit) from a live-and-current one.
                let with = Registered {
                    config: account.config_json.clone(),
                    digest,
                    credentials,
                };
                self.registered_config
                    .lock()
                    .expect("registry poisoned")
                    .insert(account.id.clone(), with);
                self.adapter_replaced(&account.id, another);
                return Ok(());
            }
        }

        // Nothing else to try. Host-internal kinds returned above, and every
        // adapter reaches its account through the schema it declares — there is
        // no second route and no list of names to fall back on. So this is a
        // plugin that is missing or switched off, including an account synced
        // from a device carrying an adapter this build does not have, and the
        // Accounts panel already renders exactly that. The row is kept.
        Err(RegistryError::PluginMissing(format!(
            "no plugin serves adapter kind `{}`",
            account.adapter_kind.as_str()
        )))
    }

    /// Open an instance for any plugin that declared an [`AccountSchema`].
    ///
    /// Everything provider-specific comes out of the schema: which keychain
    /// slots to read, what to call each value in the init config, and whether
    /// there is an OAuth client to resolve. The host contributes only the two
    /// things a plugin cannot do for itself — reaching the platform keychain,
    /// and minting the capability token that lets an instance report a rotated
    /// credential back and be believed about which account it speaks for.
    /// Move a credential an older build left in the account row into the
    /// keychain, where this build looks for it.
    ///
    /// Before the schema-driven connect path, a secret typed into a connect
    /// form was written into `config_json` — the Google flow put `client_id`
    /// and `client_secret` in the row side by side. The schema path moved
    /// secrets to the keychain and nothing migrated the values already
    /// written, so the first launch of a newer build finds an empty slot for
    /// an account that has worked for months, and drops it: no calendars, no
    /// tasks, and an error naming nothing the user can act on. It is not
    /// recoverable by hand either — the secret belongs to an OAuth
    /// registration the user may never have seen.
    ///
    /// Runs before every schema registration because that is the first moment
    /// this build touches the account, and it is idempotent: a populated slot
    /// is left exactly as it is, so this is a no-op from the second launch on.
    ///
    /// COPY, not move. The row keeps its value on purpose: another device may
    /// still be running the older build, which reads the secret from there and
    /// nowhere else, and `config_json` is the half that travels between
    /// devices. Stripping it here would fix this device by breaking that one.
    /// Clearing the column is a separate step, for when no old build is left —
    /// and it is worth taking, because that column rides the sync log
    /// unencrypted when end-to-end encryption is off.
    ///
    /// Best-effort: a keychain that refuses the write is logged and the
    /// registration continues, because the read path falls back to the same
    /// value in the row (`account_setup::legacy_config_secret`). The account
    /// works either way; only the tidying is lost.
    fn adopt_legacy_config_secrets(
        &self,
        account: &Account,
        schema: &plugin_core::account_schema::AccountSchema,
    ) {
        let Ok(Value::Object(config)) = serde_json::from_str::<Value>(&account.config_json) else {
            return;
        };
        for field in &schema.fields {
            let Some(slot) = field.secret_slot else {
                continue;
            };
            let Some(value) = crate::account_setup::legacy_config_secret(&config, &field.key)
            else {
                continue;
            };
            let slot = crate::account_setup::host_slot(slot);
            // Only an ABSENT slot is filled. A keychain that will not answer
            // is not an empty one, and overwriting a stored credential with a
            // row's older copy is how a rotated secret gets undone.
            if let Err(sync_engine::SecretError::NotFound) =
                self.secret_store.retrieve(&account.id, slot)
            {
                match self.secret_store.store(&account.id, slot, &value) {
                    Ok(()) => tracing::info!(
                        account_id = %account.id,
                        slot = ?slot,
                        field = %field.key,
                        "adopted a credential an older build left in the account row",
                    ),
                    Err(err) => tracing::warn!(
                        account_id = %account.id,
                        slot = ?slot,
                        ?err,
                        "could not adopt the credential from the account row",
                    ),
                }
            }
        }
    }

    fn register_from_schema(
        &self,
        account: &Account,
        plugin_id: &str,
        schema: &plugin_core::account_schema::AccountSchema,
    ) -> Result<(), RegistryError> {
        self.adopt_legacy_config_secrets(account, schema);
        let local = self.device_local_values(&account.id, schema);
        let mut plugin_config = crate::account_setup::init_config_with_local(
            schema,
            &account.config_json,
            &local,
            |slot| self.secret_store.retrieve(&account.id, slot),
        )
        .map_err(|e| match e {
            crate::account_setup::AccountSetupError::Secret(m) => RegistryError::Secret(m),
            other => RegistryError::Config(other.to_string()),
        })?;

        // A writable directory of its own, for an adapter that asked for one.
        // Declared, so the host never has to know that a particular adapter
        // keeps a sync cookie: it knows only that this one named a key.
        //
        // Absent is fine and must stay fine — no data dir on the test path,
        // and directory creation can fail — so the plugin's own field is
        // optional and it falls back to in-memory state.
        if let Some(key) = schema.state_dir_field.as_deref() {
            if let Some(dir) = self.plugin_state_dir(plugin_id, &account.id) {
                plugin_config = merge_account_config(
                    &plugin_config,
                    &[(key, Value::String(dir.to_string_lossy().into_owned()))],
                )?;
            }
        }

        // A confirmed host key, for an adapter whose protocol pins one. Beside
        // the state dir because it is the same kind of value: one the plugin
        // needs, only the host can produce, and the manifest names the key for.
        if let Some((key, fingerprint)) = self.apply_host_key_pin(schema, &plugin_config)? {
            plugin_config =
                merge_account_config(&plugin_config, &[(&key, Value::String(fingerprint))])?;
        }

        // The capability token rides the TRANSIENT merged config only — never
        // the persisted row — and must outlive the instance, since dropping it
        // retires the scope. Parking it beside the registration ties the two
        // lifetimes together.
        let scope = schema
            .host_channel
            .then(|| plugin_core::host_channel::mint_scope(&account.id, plugin_id));
        if let Some(scope) = &scope {
            plugin_config = merge_account_config(
                &plugin_config,
                &[(
                    plugin_core::abi::HOST_TOKEN_CONFIG_KEY,
                    Value::String(scope.as_str().to_string()),
                )],
            )?;
        }

        let instance = self.open_plugin_instance(plugin_id, plugin_config)?;
        if let Some(scope) = scope {
            self.retain_scope(&account.id, scope);
        }

        // Which maps the instance lands in follows from the plugin's declared
        // capabilities, and from nothing else. One plugin can name several, so
        // these are independent `if`s rather than arms of a match — the shape
        // that lets one library be a provider's calendar AND its meetings.
        let manifest = self
            .plugin_manager
            .get(plugin_id)
            .ok_or_else(|| RegistryError::PluginMissing(plugin_id.to_string()))?
            .manifest
            .clone();
        let registered = self.placed_whole(&account.id, || {
            self.place_surfaces(account, &manifest, &instance)
        })?;
        // A sync target has nothing to place here. It holds no calendars, no
        // task lists, no contacts and no meetings — the orchestrator opens it
        // against its own configuration, not through this path.
        //
        // This used to be an error, and saying so beat registering nothing in
        // silence, because a sync-only account could not exist. One can now:
        // storage backends are accounts you add. Left as an error, every one of
        // them would sit in the sweep failing on every round, get parked as
        // unregisterable, and show the user a permanent fault for an account
        // that is working exactly as intended.
        let sync_only = manifest.only_syncs();
        // `has_data_family()` would be the wrong test here: it excludes
        // meetings, so a videoconference plugin that failed to place its
        // adapter would fall silent instead of reporting.
        if !registered && sync_only {
            return Ok(());
        }
        if !registered {
            return Err(RegistryError::Construct(format!(
                "plugin `{plugin_id}` declares no capability this account can use: {:?}",
                manifest.capabilities
            )));
        }
        drop(instance);
        Ok(())
    }

    /// Put `instance` into the map of every family the plugin declares, and
    /// say whether it went anywhere. Called through [`Self::placed_whole`],
    /// which takes back what a failure part-way already placed.
    fn place_surfaces(
        &self,
        account: &Account,
        manifest: &plugin_core::PluginManifest,
        instance: &Arc<LoadedInstance>,
    ) -> Result<bool, RegistryError> {
        let mut registered = false;
        // Before the first call can take its turn.
        if let Some(gates) = &self.gates {
            gates.traffic(&account.id).declare(manifest.min_call_gap_ms);
        }
        if manifest.has_capability(&plugin_core::Capability::Calendar) {
            self.insert_calendar(&account.id, instance.clone())?;
            registered = true;
        }
        if manifest.has_capability(&plugin_core::Capability::Tasks) {
            self.insert_tasks(&account.id, instance.clone())?;
            registered = true;
        }
        if manifest.has_capability(&plugin_core::Capability::Contacts) {
            self.insert_contacts(&account.id, instance.clone())?;
            registered = true;
        }
        if manifest.has_capability(&plugin_core::Capability::Videoconference) {
            self.insert_vc(&account.id, instance.clone())?;
            registered = true;
            // An adapter that can enumerate its meetings also gets a read-only
            // calendar built from them, so meetings created in the provider's
            // own web UI — which have no calendar entry anywhere — become
            // visible. Whether it can is decided by the adapter: `list_meetings`
            // answers Unsupported when the slot is NULL, and then there is
            // simply no such calendar.
            //
            // A plugin that serves BOTH families keeps its real calendar: the
            // meeting-backed one is only inserted when nothing else claimed the
            // slot, because an adapter that already lists calendars has no use
            // for a synthetic one.
            if let Some(vc) = self.vc_adapter(&account.id) {
                if vc.can_list_meetings()
                    && !manifest.has_capability(&plugin_core::Capability::Calendar)
                {
                    let calendar =
                        crate::vc_calendar::VcCalendar::new(&account.id, &account.display_name, vc);
                    self.external_cal
                        .write()
                        .expect("registry cal poison")
                        .insert(account.id.clone(), Arc::new(calendar));
                }
            }
        }
        Ok(registered)
    }

    /// Test hook for [`Self::placed_whole`]: a registration that fails after
    /// placing some surfaces, simulated by `place`.
    #[cfg(test)]
    pub(crate) fn place_for_tests<T>(
        &self,
        account_id: &str,
        place: impl FnOnce() -> Result<T, RegistryError>,
    ) -> Result<T, RegistryError> {
        self.placed_whole(account_id, place)
    }
}

/// A calendar no live adapter serves: its account was removed while a
/// screen still showed it. Not found, in the words both shells say it in
/// (stage 2-3a), so they live here once.
pub fn calendar_not_routable(calendar_id: &str) -> cal_core::Error {
    cal_core::Error::NotFound(format!("calendar '{calendar_id}' is not routable"))
}

/// [`calendar_not_routable`] for a task list.
pub fn task_list_not_routable(list_id: &str) -> cal_core::Error {
    cal_core::Error::NotFound(format!("task list '{list_id}' is not routable"))
}

/// [`calendar_not_routable`] for a contact list.
pub fn contact_list_not_routable(list_id: &str) -> cal_core::Error {
    cal_core::Error::NotFound(format!("contact list '{list_id}' is not routable"))
}

/// [`calendar_not_routable`] for an account, where a request names no
/// calendar or list yet (a new task list).
pub fn account_not_routable(account_id: &str) -> cal_core::Error {
    cal_core::Error::NotFound(format!("account '{account_id}' is not routable"))
}

/// [`calendar_not_routable`] for a meeting provider's account (adding or
/// removing a meeting).
pub fn meeting_account_not_routable(account_id: &str) -> cal_core::Error {
    cal_core::Error::NotFound(format!("meeting account '{account_id}' is not routable"))
}

/// Merge keychain-sourced secret fields into the account's
/// persisted JSON config + return the resulting string.
///
/// `account_config_json` MUST be a JSON object — every adapter's
/// `AccountConfig` is a struct, so this is always true in
/// practice; non-object payloads are surfaced as
/// `RegistryError::Config`.
///
/// Replaced the per-adapter "parse typed struct → re-encode as
/// plugin JSON" round-trip from the pre-plugin-routing era.
/// Each plugin's `InitConfig` deserialiser carries the field
/// names + types it expects; the registry just needs to make
/// sure the right secret value ends up in the right field. By
/// treating the persisted config as opaque JSON we eliminate
/// the host's compile-time knowledge of each adapter crate's
/// `AccountConfig` shape.
fn merge_account_config(
    account_config_json: &str,
    secrets: &[(&str, Value)],
) -> Result<String, RegistryError> {
    let mut parsed: Value = serde_json::from_str(account_config_json)
        .map_err(|e| RegistryError::Config(e.to_string()))?;
    let obj = parsed.as_object_mut().ok_or_else(|| {
        RegistryError::Config("account config_json must be a JSON object".to_string())
    })?;
    for (key, val) in secrets {
        obj.insert((*key).to_string(), val.clone());
    }
    Ok(parsed.to_string())
}

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("adapter not supported: {0}")]
    Unsupported(String),
    #[error("invalid config: {0}")]
    Config(String),
    #[error("secret missing: {0}")]
    Secret(String),
    #[error("adapter construction failed: {0}")]
    Construct(String),
    /// A credential smoke-test reached the adapter but its read probe failed —
    /// bad auth, an unreachable host, a protocol error, a busy provider. The
    /// adapter's error itself, so the shells say it by its kind and its facts
    /// (decision 273): a busy provider is no failed probe of the credentials.
    #[error("{0}")]
    Probe(cal_core::Error),
    /// The plugin id referenced by the account isn't loaded into
    /// the host's [`PluginManager`] — typically because the user's
    /// other device installed a community plugin Aperio doesn't
    /// have a copy of yet (DESIGN.md §20.8). The UI surfaces this
    /// as a "Plugin fehlt" affordance.
    #[error("plugin not installed: {0}")]
    PluginMissing(String),
    /// The adapter pins host keys and this device has not confirmed one for
    /// this host yet. The frontends turn this into the fingerprint dialog; it
    /// is a step in the flow, not a fault.
    #[error("the host key for {host_port} has not been confirmed on this device")]
    HostKeyNotTrusted { host_port: String },
}

#[cfg(test)]
mod tests {
    /// What a calendar, task list, contact list or account no live adapter
    /// serves is called: not found, in the words both shells say it in.
    #[test]
    fn what_no_adapter_serves_is_not_found_in_one_set_of_words() {
        for (err, text) in [
            (
                super::calendar_not_routable("K1"),
                "calendar 'K1' is not routable",
            ),
            (
                super::task_list_not_routable("L1"),
                "task list 'L1' is not routable",
            ),
            (
                super::contact_list_not_routable("C1"),
                "contact list 'C1' is not routable",
            ),
            (
                super::account_not_routable("A1"),
                "account 'A1' is not routable",
            ),
            (
                super::meeting_account_not_routable("W1"),
                "meeting account 'W1' is not routable",
            ),
        ] {
            assert_eq!(
                (err.code(), err.message().to_owned()),
                ("not_found", text.to_string())
            );
        }
    }

    use super::*;
    use crate::db::DbHandle;
    use plugin_core::manifest::PluginManifest;

    /// The REAL manifest, parsed from the plugin's own `plugin.json`.
    ///
    /// It used to be a hand-written twin, and the twin drifted the moment the
    /// adapter declared an `account` block: the twin still said `adapter_kind:
    /// None`, so `plugin_for_adapter_kind` found nothing and registration fell
    /// through to a per-kind arm that no longer exists. A copy of a manifest is
    /// a manifest that will disagree with the manifest.
    fn ical_manifest() -> PluginManifest {
        PluginManifest::from_bytes(adapter_ical_plugin::MANIFEST)
            .expect("the shipped iCal manifest parses")
    }

    /// Registry backed by exactly one real plugin. iCal needs no keychain
    /// secret and opens its instance without touching the network, so the
    /// register path runs for real without any fixture server.
    fn ical_registry() -> AdapterRegistry {
        let manager = Arc::new(PluginManager::new("0.1.0"));
        let descriptor = unsafe { adapter_ical_plugin::build_descriptor() };
        manager
            .register_static(ical_manifest(), descriptor, adapter_ical_plugin::DESTROY_FN)
            .expect("register the static iCal plugin");
        AdapterRegistry::new(
            manager,
            Arc::new(sync_engine::test_support::FakeSecrets::default()),
        )
    }

    /// The iCal plugin, registered under a manifest whose account schema
    /// declares a host-key pin.
    ///
    /// A real pin-declaring plugin (SFTP) cannot be used here — host-core must
    /// not depend on a sync adapter, which is exactly why the probe's missing
    /// merge went unnoticed by every test in this crate. Borrowing iCal's
    /// descriptor and giving it a pinned schema tests the REGISTRY's rule,
    /// which is the part that was wrong; the plugin behind it is irrelevant to
    /// the question and never gets opened in the refusing case.
    fn ical_registry_with_pinned_schema() -> AdapterRegistry {
        let mut manifest = ical_manifest();
        let mut schema = manifest.account.clone().expect("iCal declares a schema");
        schema.host_key_pin = Some(plugin_core::account_schema::AccountHostKeyPin {
            field: "pinned_fingerprint".into(),
            host_field: "host".into(),
            port_field: "port".into(),
        });
        manifest.account = Some(schema);

        let manager = Arc::new(PluginManager::new("0.1.0"));
        let descriptor = unsafe { adapter_ical_plugin::build_descriptor() };
        manager
            .register_static(manifest, descriptor, adapter_ical_plugin::DESTROY_FN)
            .expect("register the static iCal plugin");
        AdapterRegistry::new(
            manager,
            Arc::new(sync_engine::test_support::FakeSecrets::default()),
        )
    }

    fn ical_config(url: &str) -> String {
        serde_json::json!({ "feed_url": url, "username": Value::Null }).to_string()
    }

    /// The calendar adapter currently registered for `account_id`, if any.
    fn cal_adapter(
        registry: &AdapterRegistry,
        account_id: &str,
    ) -> Option<Arc<dyn CalendarFeature>> {
        registry
            .snapshot_calendar_adapters()
            .into_iter()
            .find(|(id, _)| id == account_id)
            .map(|(_, adapter)| adapter)
    }

    // ── the videoconference account's meetings calendar ────────────────────

    /// Registry backed by the real Webex plugin, with the two credentials it
    /// opens against already in the (fake) keychain.
    fn webex_registry() -> (AdapterRegistry, Arc<sync_engine::test_support::FakeSecrets>) {
        webex_registry_watched(None)
    }

    /// [`webex_registry`], its adapters watched by `gates` where given.
    fn webex_registry_watched(
        gates: Option<crate::account_gate::AccountGates>,
    ) -> (AdapterRegistry, Arc<sync_engine::test_support::FakeSecrets>) {
        let manager = Arc::new(PluginManager::new("0.1.0"));
        let descriptor = unsafe { adapter_webex_plugin::build_descriptor() };
        manager
            .register_static(
                PluginManifest::from_bytes(adapter_webex_plugin::MANIFEST)
                    .expect("the shipped Webex manifest parses"),
                descriptor,
                adapter_webex_plugin::DESTROY_FN,
            )
            .expect("register the static Webex plugin");
        let secrets = Arc::new(sync_engine::test_support::FakeSecrets::default());
        let store = Arc::clone(&secrets) as Arc<dyn SecretStore>;
        let registry = match gates {
            Some(gates) => AdapterRegistry::with_data_dir(manager, store, None, gates),
            None => AdapterRegistry::new(manager, store),
        };
        (registry, secrets)
    }

    /// A videoconference account contributes a read-only calendar of its own
    /// meetings — the one that makes a meeting created in the provider's web UI
    /// visible at all (`vc_calendar`).
    ///
    /// Asked of the REAL plugin on purpose: the calendar exists only when the
    /// adapter can enumerate its meetings, and for a plugin that is decided by
    /// whether it exports the `list_meetings` vtable slot. Nothing short of the
    /// shipped library can answer that.
    #[test]
    fn a_videoconference_account_brings_its_meetings_calendar() {
        meetings_calendar_of_a_videoconference_account(false);
    }

    /// With the account gate's observer in place, the meetings calendar
    /// still comes (stage 1b-1b-3): left to the trait default,
    /// `can_list_meetings` would answer `false`, and the calendar would be
    /// gone without a word. That every surface is put behind the observer
    /// is checked from the sources (`host-plugins/tests/gate_observer.rs`).
    #[test]
    fn a_watched_videoconference_account_still_brings_its_meetings_calendar() {
        meetings_calendar_of_a_videoconference_account(true);
    }

    fn meetings_calendar_of_a_videoconference_account(watched: bool) {
        let db = DbHandle::open_in_memory().expect("in-memory db");
        let shared = db.shared();
        let repo = AccountsRepo::new(&shared);
        let gates = watched.then(|| crate::account_gate::AccountGates::new(db.clone()));
        let (registry, secrets) = webex_registry_watched(gates);

        let account = repo
            .create(
                AdapterKind::new("webex"),
                "Webex",
                &serde_json::json!({ "client_id": "cid", "site_url": Value::Null }).to_string(),
            )
            .expect("create the account");
        secrets
            .store(
                &account.id,
                sync_engine::SecretSlot::OauthClientSecret,
                "shh",
            )
            .expect("store the client secret");
        secrets
            .store(&account.id, sync_engine::SecretSlot::RefreshToken, "RT")
            .expect("store the refresh token");

        registry.register(&account).expect("register the account");
        // The gap between its calls is the one its manifest declares (stage 4-4).
        let manifest = PluginManifest::from_bytes(adapter_webex_plugin::MANIFEST).expect("parses");
        let declared = if watched { manifest.min_call_gap_ms } else { 0 };
        assert_eq!(db.traffic(&account.id).declared_ms(), declared);
        assert!(!watched || declared > 0);

        let adapter = cal_adapter(&registry, &account.id)
            .expect("a videoconference account contributes a calendar");
        let cals = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime")
            .block_on(adapter.list_calendars())
            .expect("listing the meetings calendar touches no network");
        assert_eq!(cals.len(), 1, "one calendar, for this account's meetings");
        assert_eq!(cals[0].name, "Webex", "named after the account");
        assert!(cals[0].read_only, "it shows what exists at the provider");
    }

    /// Every adapter the registry opens from a plugin is watched by the
    /// account gate (stage 1b-1b-3): a real iCal feed that answers 429 with
    /// a wait closes the gate for the account, and its next read of the
    /// feed's events opens it again.
    #[test]
    fn a_registered_adapter_tells_the_gate_what_it_met() {
        use cal_core::account_gate::Family;

        let mut server = mockito::Server::new();
        let busy = server
            .mock("GET", "/f.ics")
            .with_status(429)
            .with_header("Retry-After", "600")
            .create();
        let db = DbHandle::open_in_memory().expect("in-memory db");
        let shared = db.shared();
        let repo = AccountsRepo::new(&shared);
        let url = format!("{}/f.ics", server.url());
        let account = repo
            .create(AdapterKind::new("ical"), "Feed", &ical_config(&url))
            .expect("create the account");
        let gates = crate::account_gate::AccountGates::new(db.clone());
        let manager = Arc::new(PluginManager::new("0.1.0"));
        let descriptor = unsafe { adapter_ical_plugin::build_descriptor() };
        manager
            .register_static(ical_manifest(), descriptor, adapter_ical_plugin::DESTROY_FN)
            .expect("register the static iCal plugin");
        let secrets = Arc::new(sync_engine::test_support::FakeSecrets::default());
        let registry = AdapterRegistry::with_data_dir(manager, secrets, None, gates.clone());
        registry.register(&account).expect("register the account");
        let adapter = cal_adapter(&registry, &account.id).expect("a calendar");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");

        let err = runtime
            .block_on(adapter.list_calendars())
            .expect_err("the feed is busy");
        assert!(err.is_provider_busy(), "{err}");
        let held = gates.held(&account.id, Family::Calendars).expect("held");
        assert!(held.is_some(), "the busy feed closed the gate");

        busy.remove();
        let answers = server
            .mock("GET", "/f.ics")
            .with_status(200)
            .with_body("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n")
            .expect(1)
            .create();
        // Listing the calendars may answer from memory: it opens nothing.
        let calendars = runtime
            .block_on(adapter.list_calendars())
            .expect("the feed answers");
        let held = gates.held(&account.id, Family::Calendars).expect("held");
        assert!(held.is_some(), "a listing opened the gate");
        // Reading the events answers from the body the feed sent after its
        // busy answer (the plugin keeps it for half a minute, never past a
        // busy answer): the feed's own answer, which opens the gate.
        let start = chrono::Utc::now();
        let range = cal_core::DateRange {
            start,
            end: start + chrono::Duration::days(7),
        };
        runtime
            .block_on(adapter.get_events(&calendars[0].id, range))
            .expect("the feed answers");
        let held = gates.held(&account.id, Family::Calendars).expect("held");
        assert!(held.is_none(), "a success at the feed opened the gate");
        answers.assert();
    }

    /// The upgrade must not cost a working account.
    ///
    /// An account created by a build that wrote the client secret into
    /// `config_json` has an empty keychain slot. Registration used to fail on
    /// that — every calendar of that account gone, with an error naming
    /// nothing the user could act on. The value is right there in the row, so
    /// the registry takes it and puts it where this build looks.
    #[test]
    fn a_client_secret_left_in_the_row_is_adopted_into_the_keychain() {
        let db = DbHandle::open_in_memory().expect("in-memory db");
        let shared = db.shared();
        let repo = AccountsRepo::new(&shared);
        let (registry, secrets) = webex_registry();

        let account = repo
            .create(
                AdapterKind::new("webex"),
                "Webex",
                // Exactly what the older connect path wrote: the secret beside
                // the client id, in the row.
                &serde_json::json!({
                    "client_id": "cid",
                    "client_secret": "FROM-THE-ROW",
                    "site_url": Value::Null,
                })
                .to_string(),
            )
            .expect("create the account");
        // The keychain has the token that travelled, and nothing else.
        secrets
            .store(&account.id, sync_engine::SecretSlot::RefreshToken, "RT")
            .expect("store the refresh token");

        registry
            .register(&account)
            .expect("an account whose secret is still in the row must register");

        assert_eq!(
            secrets
                .retrieve(&account.id, sync_engine::SecretSlot::OauthClientSecret)
                .expect("the slot is populated after registration"),
            "FROM-THE-ROW",
            "the credential moved to where this build reads it",
        );
    }

    /// A stored credential is never overwritten by the row's older copy —
    /// that is how a rotated secret would get undone.
    #[test]
    fn adoption_leaves_a_populated_slot_alone() {
        let db = DbHandle::open_in_memory().expect("in-memory db");
        let shared = db.shared();
        let repo = AccountsRepo::new(&shared);
        let (registry, secrets) = webex_registry();

        let account = repo
            .create(
                AdapterKind::new("webex"),
                "Webex",
                &serde_json::json!({
                    "client_id": "cid",
                    "client_secret": "STALE",
                    "site_url": Value::Null,
                })
                .to_string(),
            )
            .expect("create the account");
        secrets
            .store(
                &account.id,
                sync_engine::SecretSlot::OauthClientSecret,
                "CURRENT",
            )
            .expect("store the current secret");
        secrets
            .store(&account.id, sync_engine::SecretSlot::RefreshToken, "RT")
            .expect("store the refresh token");

        registry.register(&account).expect("register the account");

        assert_eq!(
            secrets
                .retrieve(&account.id, sync_engine::SecretSlot::OauthClientSecret)
                .expect("still there"),
            "CURRENT",
        );
    }

    // ── host-key pins ──────────────────────────────────────────────────────

    fn pin_schema() -> plugin_core::account_schema::AccountSchema {
        use plugin_core::account_schema::*;
        AccountSchema {
            fields: vec![
                AccountField {
                    key: "host".into(),
                    label: "Host".into(),
                    ..Default::default()
                },
                AccountField {
                    key: "port".into(),
                    kind: AccountFieldKind::Number,
                    label: "Port".into(),
                    ..Default::default()
                },
            ],
            host_key_pin: Some(AccountHostKeyPin {
                field: "pinned_fingerprint".into(),
                host_field: "host".into(),
                port_field: "port".into(),
            }),
            ..Default::default()
        }
    }

    struct Pins(Option<String>);
    impl HostKeyPins for Pins {
        fn peek(&self, _host_port: &str) -> Option<String> {
            self.0.clone()
        }
    }

    /// The whole reason this exists. An adapter handed an empty pin does not
    /// fail — it accepts whatever key the network presents and remembers it,
    /// with nothing logged. So the refusal has to happen here, before the
    /// plugin is opened.
    #[test]
    fn an_unconfirmed_host_key_refuses_to_open() {
        let registry = ical_registry();
        registry.set_host_key_pins(Arc::new(Pins(None)));
        let err = registry
            .apply_host_key_pin(&pin_schema(), r#"{"host":"files.example.com","port":22}"#)
            .expect_err("must refuse");
        match err {
            RegistryError::HostKeyNotTrusted { host_port } => {
                assert_eq!(host_port, "files.example.com:22");
            }
            other => panic!("wrong refusal: {other}"),
        }
    }

    /// The probe used to be the ONE opener that never merged the pin, and the
    /// omission hid behind the plugin tolerating a missing one.
    ///
    /// For a sync-only adapter there is no listing to run, so opening the
    /// instance IS the whole test — which meant "Verbindung testen" answered
    /// "fine" for a host whose key had never been confirmed, and would have
    /// gone on answering "fine" while the adapter underneath accepted whatever
    /// key the network offered. The moment the plugin started refusing an empty
    /// pin, the same button flipped to always-failing, including for accounts
    /// that were pinned and syncing. Both readings came from the same missing
    /// merge.
    #[tokio::test]
    async fn the_probe_refuses_a_host_whose_key_is_not_confirmed() {
        let registry = ical_registry_with_pinned_schema();
        registry.set_host_key_pins(Arc::new(Pins(None)));
        let err = registry
            .probe_account(
                &crate::accounts::AdapterKind::new("ical"),
                r#"{"feed_url":"https://files.example.com/f.ics","username":null,"host":"files.example.com","port":22}"#,
                None,
            )
            .await
            .expect_err("an unconfirmed host must not be probed");
        match err {
            RegistryError::HostKeyNotTrusted { host_port } => {
                // The error both frontends already know how to translate and
                // offer a "check the fingerprint" button for — not a sentence
                // from inside the plugin that nothing up here can act on.
                assert_eq!(host_port, "files.example.com:22");
            }
            other => panic!("wrong refusal: {other}"),
        }
    }

    /// And the other half, which is the direction a user actually feels: a
    /// host that HAS been confirmed gets PAST the gate.
    ///
    /// The probe then goes on to do whatever that adapter's probe does — here
    /// iCal fetches its feed, so the call still ends in a network error
    /// against a host that does not exist. That is the assertion: the failure
    /// must no longer be `HostKeyNotTrusted`. Without the merge above, a
    /// pinned, syncing account was told its host key was unconfirmed.
    #[tokio::test]
    async fn a_confirmed_host_key_gets_past_the_gate() {
        let registry = ical_registry_with_pinned_schema();
        registry.set_host_key_pins(Arc::new(Pins(Some("SHA256:abc".into()))));
        let err = registry
            .probe_account(
                &crate::accounts::AdapterKind::new("ical"),
                r#"{"feed_url":"https://files.example.invalid/f.ics","username":null,"host":"files.example.com","port":22}"#,
                None,
            )
            .await
            .expect_err("the feed host does not resolve");
        assert!(
            !matches!(err, RegistryError::HostKeyNotTrusted { .. }),
            "a confirmed pin was not merged: {err}"
        );
    }

    /// A host that has never wired the store is in the same position as one
    /// with no pin: refusing, not connecting.
    #[test]
    fn no_pin_store_at_all_refuses_too() {
        let registry = ical_registry();
        registry
            .apply_host_key_pin(&pin_schema(), r#"{"host":"h","port":22}"#)
            .expect_err("must refuse");
    }

    /// The port arrives as a JSON number now that it is a `number` field, and
    /// as a string on any path that predates that. Both must produce the same
    /// lookup key, or a pin confirmed under one shape is invisible under the
    /// other and the user is asked to confirm a host they already trusted.
    #[test]
    fn a_numeric_and_a_textual_port_look_up_the_same_pin() {
        let registry = ical_registry();
        registry.set_host_key_pins(Arc::new(Pins(Some("SHA256:abc".into()))));
        for config in [
            r#"{"host":"files.example.com","port":22}"#,
            r#"{"host":"files.example.com","port":"22"}"#,
        ] {
            let (key, fingerprint) = registry
                .apply_host_key_pin(&pin_schema(), config)
                .expect("must resolve")
                .expect("must produce a pin");
            assert_eq!(key, "pinned_fingerprint");
            assert_eq!(fingerprint, "SHA256:abc");
        }
    }

    /// A schema that declares no pin is untouched — most adapters.
    #[test]
    fn an_adapter_without_a_pin_is_left_alone() {
        let registry = ical_registry();
        let schema = plugin_core::account_schema::AccountSchema::default();
        assert!(registry
            .apply_host_key_pin(&schema, "{}")
            .expect("no pin declared, no refusal")
            .is_none());
    }

    /// Whatever an adapter still reads as it goes is not kept, and nothing of the
    /// server before stays where the new one is for another.
    #[test]
    fn the_cache_hears_of_an_adapter_that_goes() {
        let db = DbHandle::open_in_memory().expect("in-memory db");
        let shared = db.shared();
        let repo = AccountsRepo::new(&shared);
        let registry = ical_registry();
        let cache = Arc::new(CacheStore::new(db.clone()));
        registry.set_cache(Arc::clone(&cache));
        let kind = AdapterKind::new("ical");
        let mut account = repo
            .create(kind, "Feed", &ical_config("https://one.example/f.ics"))
            .unwrap();
        let lists = || cache.read_task_lists(&account.id).unwrap().len();
        let generation =
            || cache.refresh_generation(&account.id, crate::cache::SyncScope::Events, "c");
        registry.register(&account).unwrap();
        let list = cal_core::TaskList {
            id: "l".into(),
            ..crate::cache::tests::task_list("l")
        };
        cache.replace_task_lists(&account.id, &[list]).unwrap();
        let before = generation();
        registry.register(&account).unwrap();
        let again = generation();
        assert!(again > before);
        assert_eq!(lists(), 1, "the same server");
        let mut another = account.clone();
        another.config_json = ical_config("https://two.example/f.ics");
        registry.register(&another).unwrap();
        assert!(generation() > again);
        assert_eq!(lists(), 0);
        let before = generation();
        registry.unregister(&account.id);
        assert!(generation() > before);
        account.config_json = another.config_json;
    }

    /// The account names another server that cannot be opened: the adapter for the
    /// one before goes all the same. Where nothing else changed it stays, as the
    /// account may only be out of reach of its keychain just now.
    #[test]
    fn an_adapter_goes_with_the_server_it_was_for() {
        let db = DbHandle::open_in_memory().expect("in-memory db");
        let shared = db.shared();
        let repo = AccountsRepo::new(&shared);
        let registry = ical_registry();
        let cache = Arc::new(CacheStore::new(db.clone()));
        registry.set_cache(Arc::clone(&cache));
        let kind = AdapterKind::new("ical");
        let mut account = repo
            .create(kind, "Feed", &ical_config("https://one.example/f.ics"))
            .unwrap();
        registry.register(&account).unwrap();
        let known = [crate::cache::tests::calendar("known")];
        cache.replace_calendars(&account.id, &known).unwrap();
        account.config_json = ical_config("no address");
        assert!(registry.register(&account).is_err());
        assert!(cal_adapter(&registry, &account.id).is_none());
        assert!(cache.read_calendars(&account.id).unwrap().is_empty());
        account.config_json = ical_config("https://two.example/f.ics");
        registry.register(&account).unwrap();
        assert!(cal_adapter(&registry, &account.id).is_some());
    }

    #[test]
    fn register_missing_registers_only_adapter_less_accounts() {
        let db = DbHandle::open_in_memory().expect("in-memory db");
        let shared = db.shared();
        let repo = AccountsRepo::new(&shared);
        let registry = ical_registry();

        // `live` stands in for an account added through the normal command
        // path (already registered); `synced` for one the event-log applier
        // wrote during a sync round — its row exists, its adapter doesn't.
        let live = repo
            .create(
                AdapterKind::new("ical"),
                "Live",
                &ical_config("https://example.invalid/live.ics"),
            )
            .expect("create live account");
        let synced = repo
            .create(
                AdapterKind::new("ical"),
                "Synced",
                &ical_config("https://example.invalid/synced.ics"),
            )
            .expect("create synced account");

        registry.register(&live).expect("register the live account");
        let before = cal_adapter(&registry, &live.id).expect("live adapter present");
        assert!(
            cal_adapter(&registry, &synced.id).is_none(),
            "the synced account starts adapter-less — that IS the bug",
        );

        assert_eq!(
            registry.register_missing(&repo),
            std::slice::from_ref(&synced.id),
            "only the adapter-less account is registered",
        );

        // The live account's adapter instance must be the SAME Arc: rebuilding
        // it would drop the plugin's in-memory provider state (delta cursors,
        // caches) and force a cold re-drain.
        let after = cal_adapter(&registry, &live.id).expect("live adapter still present");
        assert!(
            Arc::ptr_eq(&before, &after),
            "an already-registered account must not be rebuilt",
        );
        assert!(
            cal_adapter(&registry, &synced.id).is_some(),
            "the synced account now has an adapter",
        );

        // Idempotent: a second round applies nothing new, so nothing registers.
        assert!(registry.register_missing(&repo).is_empty());
    }

    #[test]
    fn register_missing_skips_local_and_device_calendar_accounts() {
        let db = DbHandle::open_in_memory().expect("in-memory db");
        let shared = db.shared();
        let repo = AccountsRepo::new(&shared);
        let registry = ical_registry();

        // Migration 0003 seeds the implicit local account; the device
        // calendar is built by `aperio-host` over the phone's store.
        // Neither may be registered here — and neither counts as "newly
        // registered", so a round with only these must not kick a warm pass.
        repo.create(AdapterKind::new("device_calendar"), "Phone", "{}")
            .expect("create device-calendar account");
        assert!(registry.register_missing(&repo).is_empty());
        assert!(cal_adapter(&registry, LOCAL_ID).is_none());
    }

    #[test]
    fn unregister_removed_drops_only_accounts_whose_row_is_gone() {
        let db = DbHandle::open_in_memory().expect("in-memory db");
        let shared = db.shared();
        let repo = AccountsRepo::new(&shared);
        let registry = ical_registry();
        let kept = repo
            .create(
                AdapterKind::new("ical"),
                "Kept",
                &ical_config("https://example.invalid/kept.ics"),
            )
            .expect("create kept account");
        let gone = repo
            .create(
                AdapterKind::new("ical"),
                "Gone",
                &ical_config("https://example.invalid/gone.ics"),
            )
            .expect("create gone account");
        registry.register(&kept).expect("register kept");
        registry.register(&gone).expect("register gone");
        // Deleted on another device: the applier removed the row.
        repo.delete(&gone.id).expect("delete the row");

        assert_eq!(registry.unregister_removed(&repo), 1);
        assert!(
            cal_adapter(&registry, &gone.id).is_none(),
            "its adapter is gone"
        );
        assert!(
            cal_adapter(&registry, &kept.id).is_some(),
            "the other stays"
        );
        // Idempotent: nothing more to drop.
        assert_eq!(registry.unregister_removed(&repo), 0);

        // New settings that do not open take the adapter along: told once.
        let unusable = Account {
            config_json: "{}".into(),
            ..kept
        };
        registry.register(&unusable).expect_err("it names no feed");
        assert!(cal_adapter(&registry, &unusable.id).is_none());
        assert_eq!(registry.unregister_removed(&repo), 1);
        assert_eq!(registry.unregister_removed(&repo), 0);
    }
}
