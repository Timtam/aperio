//! The sync assembly graph — shared by the desktop backend and the mobile
//! UniFFI host.
//!
//! Both platforms stand up the SAME `sync-engine` components in the SAME order
//! (device id → writer → store → applier → snapshot builder → compactor →
//! onboarding → round hooks → orchestrator). [`build_orchestrator`] is that one
//! construction path; the desktop and the mobile host each call it with their
//! own injected [`SecretStore`] (OS keyring vs. the Keychain/Keystore bridge)
//! and drive the returned orchestrator differently (the desktop `SyncScheduler`
//! vs. the mobile JS-driven triggers).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use adapter_local::LocalAdapter;
use chrono::{DateTime, Utc};
use sync_core::{DeviceId, SyncError, SyncResult};
use sync_engine::{
    Compactor, EventLogApplier, EventLogWriter, SecretStore, SnapshotBuilder, SyncOrchestrator,
    SyncStatus, SyncStore,
};
use tokio::sync::Notify;

use crate::db::SharedConn;
use crate::event_log::{
    load_or_mint_device_id, DesktopSyncRoundHooks, DesktopSyncStore, OnboardingService,
};
use crate::sound_assets::sounds_dir_under;

/// The assembled sync stack. The caller wires the parts into its own surface:
/// the desktop into Tauri State + the `SyncScheduler`; the mobile host into the
/// `Host` object + the JS-driven trigger model.
pub struct SyncGraph {
    /// Runs a sync round (push + fetch + apply + compaction audit).
    pub orchestrator: Arc<SyncOrchestrator>,
    /// Appends local mutations to the pending event log; the caller appends a
    /// `SyncEvent` after every local write.
    pub writer: Arc<EventLogWriter>,
    /// Snapshot consume/produce + `meta.json` heartbeats (preview/accept/adopt).
    pub onboarding: Arc<OnboardingService>,
    /// Rolls the session file + sweeps snapshotted pending files.
    pub compactor: Arc<Compactor>,
    /// This device's stable id (already moved into the orchestrator; a clone
    /// for the caller's logging / status surface).
    pub device_id: DeviceId,
    /// The writer pings this on every append; a scheduler awaits it to debounce
    /// a sync round. The desktop scheduler awaits it; the mobile host drives
    /// rounds from JS instead, but still holds it for parity.
    pub kick: Arc<Notify>,
}

/// Build the full sync graph against `db` + `data_dir`, reading/writing secrets
/// through the injected `secret_store`. `boot_at` MUST be a single instant
/// captured once by the caller and is threaded to BOTH the writer (which names
/// its session file with it) and the orchestrator (its stale-stub cleanup
/// guard) — see [`EventLogWriter::spawn_with_kick`].
///
/// MUST be called inside a Tokio runtime context: the writer starts its drain
/// task with `tokio::spawn`.
pub fn build_orchestrator(
    db: SharedConn,
    data_dir: PathBuf,
    secret_store: Arc<dyn SecretStore>,
    plugins: Arc<plugin_core::PluginManager>,
    app_version: &str,
    boot_at: DateTime<Utc>,
) -> SyncGraph {
    let device_id = load_or_mint_device_id(&db);

    // The writer + a (future) scheduler share this Notify so a local mutation
    // can kick a debounced round.
    let kick = Arc::new(Notify::new());

    let writer = EventLogWriter::spawn_with_kick(
        data_dir.clone(),
        device_id.clone(),
        Some(Arc::clone(&kick)),
        boot_at,
    );

    // The applier/snapshot/compactor reach local storage through two seams: the
    // SQLite-backed SyncStore (via its own LocalAdapter on the same SharedConn)
    // and the injected SecretStore. One store, cloned across all three.
    // DELIBERATELY without the WAL read pool: the applier's reads are
    // write-adjacent (read-then-write inside apply flows), and a pooled
    // reader only sees COMMITTED state — it must not miss rows the apply
    // wrote moments (or a transaction) earlier on the writer connection.
    let applier_adapter = Arc::new(LocalAdapter::new(db.clone()));
    // The manager reaches the store so a snapshot can tell an account that
    // travels from one that stays on this device. Without it the snapshot would
    // publish a sync target's address — and, with encryption on, its password —
    // into a file on the very server it names.
    let sync_store: Arc<dyn SyncStore> = Arc::new(
        DesktopSyncStore::new(db.clone(), Arc::clone(&applier_adapter)).with_plugins(plugins),
    );
    // This device's own changes advance their row's clock as they are written
    // (DESIGN-sync-snapshot-coverage.md).
    writer.set_row_clock(Arc::clone(&sync_store));
    let applier = Arc::new(EventLogApplier::new(
        Arc::clone(&sync_store),
        Arc::clone(&secret_store),
        Arc::clone(&applier_adapter),
        device_id.clone(),
    ));
    let snapshot_builder = Arc::new(SnapshotBuilder::new(
        Arc::clone(&sync_store),
        Arc::clone(&secret_store),
        app_version,
    ));

    let pending_dir = data_dir.join("sync").join("log").join("pending");
    let compactor = Arc::new(Compactor::new(
        Arc::clone(&sync_store),
        Arc::clone(&snapshot_builder),
        device_id.clone(),
        app_version,
        Some(Arc::clone(&writer)),
        Some(pending_dir.clone()),
    ));

    let sounds_dir = sounds_dir_under(&data_dir);
    let onboarding = Arc::new(OnboardingService::new(
        db.clone(),
        device_id.clone(),
        Arc::clone(&applier),
        Arc::clone(&snapshot_builder),
        pending_dir.clone(),
        sounds_dir.clone(),
        app_version,
    ));
    let round_hooks = Arc::new(DesktopSyncRoundHooks::new(
        db,
        Arc::clone(&onboarding),
        sounds_dir,
    ));
    let orchestrator = Arc::new(SyncOrchestrator::new(
        Arc::clone(&sync_store),
        pending_dir,
        device_id.clone(),
        applier,
        round_hooks,
        Arc::clone(&compactor),
        boot_at,
    ));

    SyncGraph {
        orchestrator,
        writer,
        onboarding,
        compactor,
        device_id,
        kick,
    }
}

/// How many failures in a row make one that lasts. Two are ordinary noise; at the third
/// the surfaces say so.
const LASTING: u32 = 3;

/// How the last rounds ended: how many failed in a row, and why the last one did. The
/// engine knows one round at a time, so its status says nothing of it.
#[derive(Debug, Default)]
pub struct FailureStreak(Mutex<(u32, Option<&'static str>)>);

impl FailureStreak {
    /// A round is over. One that worked ends the streak; one that found another running
    /// did nothing and counts for nothing.
    pub fn heard<T>(&self, result: &SyncResult<T>) {
        let mut streak = self.0.lock().expect("sync streak poisoned");
        match result {
            Ok(_) => *streak = (0, None),
            Err(SyncError::AlreadyRunning) => {}
            Err(err) => *streak = (streak.0.saturating_add(1), Some(err.code())),
        }
    }

    /// Another target: what the last rounds met says nothing of it.
    pub fn starts_anew(&self) {
        *self.0.lock().expect("sync streak poisoned") = (0, None);
    }

    pub fn failures(&self) -> u32 {
        self.0.lock().expect("sync streak poisoned").0
    }

    /// `status` with what is known of the last rounds. Where nothing is synced any more,
    /// they say nothing.
    pub fn told(&self, mut status: SyncStatus) -> SyncStatus {
        let (failures, code) = match status.configured {
            true => *self.0.lock().expect("sync streak poisoned"),
            false => (0, None),
        };
        status.sustained_failure = failures >= LASTING;
        status.last_error_code = code.map(str::to_owned);
        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbHandle;
    use sync_engine::test_support::FakeSecrets;

    #[test]
    fn builds_an_unconfigured_graph() {
        let dir = tempfile::tempdir().unwrap();
        let db = DbHandle::open(dir.path().join("aperio.sqlite")).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let secret_store: Arc<dyn SecretStore> = Arc::new(FakeSecrets::default());
        let graph = rt.block_on(async {
            build_orchestrator(
                db.shared(),
                dir.path().to_path_buf(),
                secret_store,
                Arc::new(plugin_core::PluginManager::new("0.1.0")),
                "0.1.0-test",
                Utc::now(),
            )
        });
        // No adapter configured yet → status reports unconfigured + a sync_now
        // refuses cleanly rather than panicking.
        assert!(!graph.orchestrator.status().configured);
        let err = rt
            .block_on(async { graph.orchestrator.sync_now().await })
            .unwrap_err();
        assert!(
            err.to_string().to_lowercase().contains("adapter")
                || err.to_string().to_lowercase().contains("configured"),
            "expected a no-adapter error, got: {err}",
        );
    }

    fn status() -> SyncStatus {
        SyncStatus {
            configured: true,
            in_flight: false,
            last_synced_at: None,
            interval_minutes: 5,
            e2e_enabled: false,
            schema_too_old: false,
            min_app_version_required: None,
            sustained_failure: false,
            stale_device_since: None,
            last_error_code: None,
        }
    }

    /// The third failure in a row lasts, a round that found another running counts for
    /// nothing, and one that works ends it all.
    #[test]
    fn three_failures_in_a_row_last() {
        let streak = FailureStreak::default();
        let told = || {
            let status = streak.told(status());
            (status.sustained_failure, status.last_error_code)
        };
        let lost = || Err::<(), _>(SyncError::Network("reset".into()));
        assert_eq!(told(), (false, None));

        streak.heard(&lost());
        streak.heard(&lost());
        streak.heard(&Err::<(), _>(SyncError::AlreadyRunning));
        assert_eq!(streak.failures(), 2);
        assert_eq!(told(), (false, Some("network".into())));

        streak.heard(&Err::<(), _>(SyncError::Io("disk".into())));
        assert_eq!(told(), (true, Some("io".into())));

        let gone = SyncStatus {
            configured: false,
            ..status()
        };
        let gone = streak.told(gone);
        assert_eq!(
            (gone.sustained_failure, gone.last_error_code),
            (false, None)
        );

        streak.heard(&Ok(()));
        assert_eq!(streak.failures(), 0);
        streak.heard(&lost());
        streak.starts_anew();
        assert_eq!(streak.failures(), 0);
        assert_eq!(told(), (false, None));
    }
}
