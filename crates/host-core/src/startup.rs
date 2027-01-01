//! Opening the core's parts, in the order they need each other. The plugins are loaded
//! before; what watches, refreshes and sends is started by the host afterwards.

use std::path::Path;
use std::sync::Arc;

use plugin_core::PluginManager;
use sync_engine::SecretStore;

use crate::account_gate::AccountGates;
use crate::account_local::PrefsDeviceLocal;
use crate::accounts::AccountsRepo;
use crate::cache::{
    drop_unserved_caches, reconcile_cache_generation, CacheStore, RefreshCoordinator,
    CACHE_GENERATION,
};
use crate::credential_sync::{backfill_new_syncable_slots, SyncedSecrets};
use crate::db::DbHandle;
use crate::event_log::before_join;
use crate::plugin_channel::HostChannel;
use crate::registry::AdapterRegistry;
use crate::settings_backfill::backfill_newly_synced_settings;
use crate::sftp_host_keys::UserPrefsHostKeyVerifier;
use crate::sync::{build_orchestrator, SyncGraph};
use crate::sync_target::{restore_sync_target, LoadedPlugins};
use crate::user_prefs::{plugin_switched_off_key, UserPrefsRepo};

/// What [`open`] opened.
pub struct Opened {
    /// The accounts' adapters.
    pub registry: Arc<AdapterRegistry>,
    /// What was last read of the external accounts.
    pub cache: Arc<CacheStore>,
    /// Sees to it that nothing is read twice at once.
    pub coord: Arc<RefreshCoordinator>,
    /// The sync, going on where it was configured to.
    pub sync: SyncGraph,
    /// This version reads the providers' data otherwise than the one before, so everything
    /// is to be read again. A host that would wait before its first pass should not.
    pub cache_reset: bool,
}

/// Opens the accounts, their cache and the sync over `db`.
///
/// MUST be called inside a Tokio runtime: the event-log writer starts its task here
/// ([`build_orchestrator`]). Nothing here fails: an account that does not open says so where
/// it is listed, a sync target that does not open leaves the sync unconfigured, and what
/// could not be tidied is tried again at the next start.
pub fn open(
    db: &DbHandle,
    data_dir: &Path,
    secrets: &Arc<dyn SecretStore>,
    plugins: &Arc<PluginManager>,
) -> Opened {
    let shared = db.shared();
    // Before anything is read: the accounts of a dataset that does not stand are not opened.
    if let Err(err) = before_join::put_back(&shared, secrets.as_ref()) {
        tracing::error!(?err, "a join that was not finished could not be taken back");
    }
    let accounts = AccountsRepo::new(&shared);
    let prefs = UserPrefsRepo::new(&shared);

    switch_off(plugins, &prefs);

    // Before any plugin instance is opened. One that reported before a handler existed would
    // be told FAILED and keep a rotated credential in memory, which the channel exists to
    // prevent.
    HostChannel::install(Arc::clone(secrets));
    let registry = Arc::new(AdapterRegistry::with_data_dir(
        Arc::clone(plugins),
        Arc::clone(secrets),
        Some(data_dir.to_path_buf()),
        AccountGates::new(db.clone()),
    ));
    // Before `bootstrap`, so that it already sees this device's half of every account and
    // the host keys trusted here. An adapter that pins host keys does not open without them:
    // refusing to connect can be repaired, connecting unverified can not.
    registry.set_device_local_store(Arc::new(PrefsDeviceLocal::new(shared.clone())));
    let pins = UserPrefsHostKeyVerifier::new(shared.clone());
    registry.set_host_key_pins(Arc::new(pins.clone()));
    registry.bootstrap(&accounts);

    let cache = Arc::new(CacheStore::new(db.clone()));
    let cache_reset = tidied(&cache, &registry, &accounts, &prefs);

    let synced = SyncedSecrets {
        db: shared.clone(),
        secrets: Arc::clone(secrets),
        registry: Arc::clone(&registry),
    };
    // One boot instant, for the writer (which names its session file with it) and the
    // orchestrator (which cleans up older ones).
    let sync = build_orchestrator(
        shared.clone(),
        data_dir.to_path_buf(),
        Arc::new(synced),
        Arc::clone(plugins),
        chrono::Utc::now(),
    );
    // Nothing else runs yet.
    if let Err(err) = futures::executor::block_on(sync.onboarding.give_up()) {
        tracing::error!(
            ?err,
            "a join that was not finished is not wholly taken back"
        );
    }
    // Whatever began to sync after it was written, told once: credentials from before their
    // slot could, and settings from before their key was on the list.
    backfill_new_syncable_slots(&sync.writer, &shared, plugins, secrets.as_ref());
    backfill_newly_synced_settings(&sync.writer, &shared);
    // It comes back wrapped where this device encrypts. Wrapping it here once more would
    // encrypt twice, which no other device could read.
    let plugins = LoadedPlugins(plugins);
    // With part of another dataset over its own rows, this device syncs with nobody.
    let target = sync
        .onboarding
        .stands()
        .then(|| restore_sync_target(&prefs, &accounts, secrets.as_ref(), &pins, &plugins));
    if let Some(target) = target.flatten() {
        sync.orchestrator.configure(target);
    }

    Opened {
        registry,
        cache,
        coord: Arc::new(RefreshCoordinator::new()),
        sync,
        cache_reset,
    }
}

/// Switches off the plugins that are switched off on this device, before an account is
/// opened with one: to everything that asks for it, it is not there.
fn switch_off(plugins: &PluginManager, prefs: &UserPrefsRepo<'_>) {
    for plugin in plugins.all() {
        let id = &plugin.manifest.id;
        match prefs.get(&plugin_switched_off_key(id)) {
            Ok(off) if off.as_deref() == Some("true") => {
                plugins.set_enabled(id, false);
            }
            Ok(_) => {}
            Err(err) => {
                tracing::warn!(plugin_id = %id, ?err, "is the plugin switched off? It stays on");
            }
        }
    }
}

/// Clears what this version of the app or of a plugin cannot use of the cache. Answers
/// whether everything is to be read again.
fn tidied(
    cache: &CacheStore,
    registry: &AdapterRegistry,
    accounts: &AccountsRepo<'_>,
    prefs: &UserPrefsRepo<'_>,
) -> bool {
    let accounts = match accounts.list() {
        Ok(accounts) => accounts,
        Err(err) => {
            tracing::warn!(?err, "tidying the cache: couldn't list accounts");
            return false;
        }
    };
    let reset = match reconcile_cache_generation(cache, &accounts, prefs) {
        Ok(0) => false,
        Ok(containers) => {
            tracing::info!(
                target: "aperio::cache",
                containers,
                generation = CACHE_GENERATION,
                "cache generation upgrade: cleared external sync state for a one-time re-bootstrap",
            );
            true
        }
        Err(err) => {
            tracing::warn!(%err, "cache generation reconcile failed; will retry next boot");
            false
        }
    };
    // Of a family an adapter no longer serves: never listed, so never replaced, and still
    // found by the search.
    if let Err(err) = drop_unserved_caches(cache, registry, &accounts) {
        tracing::warn!(%err, "dropping unserved caches failed; will retry next boot");
    }
    reset
}
