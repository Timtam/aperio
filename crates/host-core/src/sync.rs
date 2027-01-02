//! The sync assembly graph: device id → writer → store → applier → snapshot
//! builder → compactor → onboarding → round hooks → orchestrator.
//! [`build_orchestrator`] is the one construction path, called with the app's own
//! [`SecretStore`] (OS keyring, or the Keychain/Keystore bridge). When a round
//! runs is the host's (`aperio-host`) or, on a phone, JavaScript's.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use adapter_local::LocalAdapter;
use cal_core::sync_failure::NOT_SENT;
use chrono::{DateTime, Utc};
use sync_core::{DeviceId, SyncError, SyncResult};
use sync_engine::{
    Compactor, EventLogApplier, EventLogWriter, SecretStore, SnapshotBuilder, SyncOrchestrator,
    SyncRoundReport, SyncStatus, SyncStore,
};
use tokio::sync::Notify;

use crate::db::SharedConn;
use crate::event_log::{
    load_or_mint_device_id, DesktopSyncRoundHooks, DesktopSyncStore, OnboardingService,
};
use crate::sound_assets::sounds_dir_under;

/// The assembled sync stack.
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
    /// The writer pings this on every append; whoever starts rounds by itself
    /// awaits it, for one round after several changes.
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
    boot_at: DateTime<Utc>,
) -> SyncGraph {
    let device_id = load_or_mint_device_id(&db);

    // The writer pings it, so a local mutation can bring a debounced round.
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
        cal_core::VERSION,
    ));

    let pending_dir = data_dir.join("sync").join("log").join("pending");
    let compactor = Arc::new(Compactor::new(
        Arc::clone(&sync_store),
        Arc::clone(&snapshot_builder),
        device_id.clone(),
        cal_core::VERSION,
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
        cal_core::VERSION,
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

/// How the last rounds ended. The engine knows one round at a time, so its status says
/// nothing of it.
#[derive(Debug, Default)]
pub struct FailureStreak(Mutex<Streak>);

#[derive(Debug, Default, Clone)]
struct Streak {
    /// How many failed in a row.
    failures: u32,
    /// What the last one could not do, by its code and in the words of the engine.
    why: Option<(&'static str, String)>,
    /// It reached the place, and could not read what is new elsewhere.
    unread: bool,
}

impl FailureStreak {
    /// A round is over. One that worked ends the streak; one that found another running did
    /// nothing and counts for nothing. One that could not read what is new elsewhere failed.
    /// One that only could not send everything says so, and is no reason to wait longer for
    /// what the others have.
    pub fn heard(&self, result: &SyncResult<SyncRoundReport>) {
        let mut streak = self.0.lock().expect("sync streak poisoned");
        let failures = streak.failures.saturating_add(1);
        *streak = match result {
            Err(SyncError::AlreadyRunning) => return,
            Err(err) => Streak {
                failures,
                why: Some((err.code(), err.to_string())),
                unread: false,
            },
            Ok(SyncRoundReport {
                not_fetched: Some(why),
                ..
            }) => Streak {
                failures,
                why: Some((why.code, why.message.clone())),
                unread: true,
            },
            Ok(report) => Streak {
                why: (report.not_sent.as_ref()).map(|why| (NOT_SENT, why.message.clone())),
                ..Streak::default()
            },
        };
    }

    /// What was new here was sent, and nothing else done: that it worked says nothing of what
    /// a round could not read, nor of a sound it could not send.
    pub fn heard_sending(&self, result: &SyncResult<SyncRoundReport>) {
        let stays = {
            let streak = self.0.lock().expect("sync streak poisoned");
            let fell_short = streak
                .why
                .as_ref()
                .is_some_and(|(code, _)| *code == NOT_SENT);
            streak.unread || fell_short
        };
        if result.is_err() || !stays {
            self.heard(result);
        }
    }

    /// Another target: what the last rounds met says nothing of it.
    pub fn starts_anew(&self) {
        *self.0.lock().expect("sync streak poisoned") = Streak::default();
    }

    pub fn failures(&self) -> u32 {
        self.0.lock().expect("sync streak poisoned").failures
    }

    /// `status` with what is known of the last rounds, and what the last one said if it
    /// failed. Where nothing is synced any more, they say nothing.
    pub fn told(&self, mut status: SyncStatus) -> (SyncStatus, Option<String>) {
        let Streak { failures, why, .. } = match status.configured {
            true => self.0.lock().expect("sync streak poisoned").clone(),
            false => Streak::default(),
        };
        status.sustained_failure = failures >= LASTING;
        let (code, words) = why.unzip();
        status.last_error_code = code.map(str::to_owned);
        (status, words)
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
            e2e_enabled: false,
            schema_too_old: false,
            min_app_version_required: None,
            sustained_failure: false,
            stale_device_since: None,
            last_error_code: None,
            refused: None,
        }
    }

    /// What did not go up is told, though the round is no failure; what could not be read is
    /// one.
    #[test]
    fn a_round_that_fell_short_says_so() {
        let streak = FailureStreak::default();
        let short = |code: &'static str| {
            Some(sync_engine::Shortfall {
                code,
                message: "why".into(),
            })
        };
        let heard = |not_fetched, not_sent| {
            streak.heard(&Ok(SyncRoundReport {
                not_fetched,
                not_sent,
                ..SyncRoundReport::default()
            }));
            let (status, words) = streak.told(status());
            (streak.failures(), status.last_error_code, words)
        };
        let told = |failures, code: &str| (failures, Some(code.to_owned()), Some("why".to_owned()));
        assert_eq!(heard(None, short("io")), told(0, "not_sent"));
        assert_eq!(heard(short("network"), None), told(1, "network"));
        assert_eq!(heard(short("auth"), short("auth")), told(2, "auth"));
        assert_eq!(heard(None, short("io")), told(0, "not_sent"));
        assert_eq!(heard(None, None), (0, None, None));
    }

    /// Who only sends reads nothing: what a round could not read stays told, and counts on.
    #[test]
    fn what_was_sent_says_nothing_of_what_was_not_read() {
        let streak = FailureStreak::default();
        let code = || streak.told(status()).0.last_error_code;
        let sent = || Ok(SyncRoundReport::default());
        streak.heard(&Ok(SyncRoundReport {
            not_fetched: Some(SyncError::Network("reset".into()).into()),
            ..SyncRoundReport::default()
        }));
        streak.heard_sending(&sent());
        assert_eq!((streak.failures(), code()), (1, Some("network".into())));
        // That the place could not be reached is over once something was sent.
        streak.heard_sending(&Err(SyncError::Network("reset".into())));
        assert_eq!((streak.failures(), code()), (2, Some("network".into())));
        streak.heard_sending(&sent());
        assert_eq!((streak.failures(), code()), (0, None));
        // Nor does it send the sounds, one of which may be what did not go up.
        streak.heard(&Ok(SyncRoundReport {
            not_sent: Some(SyncError::Network("too large".into()).into()),
            ..SyncRoundReport::default()
        }));
        streak.heard_sending(&sent());
        assert_eq!(code(), Some("not_sent".into()));
        streak.heard(&sent());
        assert_eq!(code(), None);
    }

    /// The third failure in a row lasts, a round that found another running counts for
    /// nothing, and one that works ends it all.
    #[test]
    fn three_failures_in_a_row_last() {
        let streak = FailureStreak::default();
        let told = || {
            let (status, _) = streak.told(status());
            (status.sustained_failure, status.last_error_code)
        };
        let lost = || Err(SyncError::Network("reset".into()));
        assert_eq!(told(), (false, None));

        streak.heard(&lost());
        streak.heard(&lost());
        streak.heard(&Err(SyncError::AlreadyRunning));
        assert_eq!(streak.failures(), 2);
        assert_eq!(told(), (false, Some("network".into())));

        streak.heard(&Err(SyncError::Io("disk".into())));
        assert_eq!(told(), (true, Some("io".into())));
        let words = streak.told(status()).1.expect("why it failed");
        assert!(words.contains("disk"), "{words}");

        let gone = SyncStatus {
            configured: false,
            ..status()
        };
        let (gone, words) = streak.told(gone);
        assert_eq!(words, None);
        assert_eq!(
            (gone.sustained_failure, gone.last_error_code),
            (false, None)
        );

        streak.heard(&Ok(SyncRoundReport::default()));
        assert_eq!(streak.failures(), 0);
        streak.heard(&lost());
        streak.starts_anew();
        assert_eq!(streak.failures(), 0);
        assert_eq!(told(), (false, None));
    }
}
