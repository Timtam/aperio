//! Sync scheduler — Phase Se's automatic-trigger layer for the
//! orchestrator built in Phase Sd.
//!
//! Phase Sd shipped a manual `sync_now` command. Phase Se covers the
//! other four triggers DESIGN.md §19.8 names:
//!
//! | Trigger     | How this module fires it                                 |
//! |-------------|----------------------------------------------------------|
//! | App start   | Single delayed kick (`APP_START_DELAY`) after boot.      |
//! | Periodic    | `tokio::time::sleep(interval)` loop on the one refresh    |
//! |             | interval (`sync.intervalMinutes`, Einstellungen →         |
//! |             | Allgemein), default 5 min; see [`interval_changed`].      |
//! | On mutation | `EventLogWriter::append` pings a shared `Notify`; the    |
//! |             | scheduler debounces a `DEBOUNCE_WINDOW` and then pushes. |
//! | App exit    | `lib.rs` blocks on a final push via the orchestrator's    |
//! |             | `push_pending` path on `RunEvent::ExitRequested`.        |
//! | Manual      | Already covered by the `sync_now` Tauri command — the    |
//! |             | scheduler doesn't intercept manual triggers, just resets |
//! |             | the interval clock so the next periodic tick measures    |
//! |             | from the manual round.                                    |
//!
//! ## Why one extra layer on top of the orchestrator?
//!
//! The orchestrator is `async`-friendly but doesn't own a timer.
//! Putting the periodic / debounce logic into a dedicated scheduler
//! mirrors the cache refresher's driver and keeps each
//! component testable in isolation: the orchestrator can be exercised
//! against fake adapters without spinning a real-time clock, and the
//! scheduler's policy decisions (when to sync) live in one place.
//!
//! ## In-flight dedupe
//!
//! The orchestrator already has its own in-flight guard
//! (`SyncOrchestrator::sync_now` returns `SyncError::AlreadyRunning`
//! when called concurrently). A round of the scheduler waits for the
//! end of the one that runs, or of a hold (`round_over`): what asked
//! for it may have come too late for that one. Concurrent kicks
//! coalesce in the debounce window.
//!
//! ## What the scheduler does NOT do
//!
//! - **Network detection.** "Bei jeder Änderung … sofern Verbindung
//!   vorhanden" (§19.8) is honoured implicitly: the adapter's
//!   `push_log` returns an `Io` error when the path is unreachable,
//!   the scheduler logs + moves on, and the next kick / periodic tick
//!   retries. A proper online/offline indicator lives in Phase Si.
//! - **Backoff.** Failed rounds don't slow the next attempt. Phase Sj
//!   (WebDAV) needs proper exponential backoff against rate limits;
//!   the LocalFsSyncAdapter doesn't.
//! - **Snapshot generation.** Phase Sg.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use host_core::operations::Operations;
use host_core::sync::FailureStreak;
use serde::Serialize;
use sync_core::{SyncError, SyncResult};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::sync::Notify;
use tracing::{debug, info, warn};

use crate::accounts::AccountsRepo;
use crate::cache::{CacheRefresher, CacheUpdatedPayload, SyncScope};
use crate::db::SharedConn;
use crate::event_log::{SyncOrchestrator, SyncRoundReport, SyncStatus};
use crate::registry::AdapterRegistry;
use crate::sync_log::{SyncLogRepo, SyncTrigger};
use crate::user_prefs::UserPrefsRepo;

/// The sync-interval pref key + its default now live in the reusable
/// `sync-engine` crate (the orchestrator reads them for `SyncStatus`);
/// re-exported here because the desktop scheduler reads them to time its
/// loop and `read_interval_minutes` resolves against them.
pub use sync_engine::{DEFAULT_SYNC_INTERVAL_MINUTES, PREF_SYNC_INTERVAL_MINUTES};

/// How long after app start the first sync round kicks off. Lets the
/// Tauri main thread finish wiring everything up + the UI paint before
/// we start consuming bandwidth. Kept short: the round runs on a
/// background task and never blocks the UI, so there's little reason to
/// defer the user's local changes reaching the remote much past the
/// initial paint.
const APP_START_DELAY: Duration = Duration::from_secs(2);

/// Coalescing window for mutation-triggered kicks. A burst of
/// mutations (paste-many-events, bulk delete, drag-multiple) pings
/// the kick `Notify` rapidly — the scheduler waits this long after
/// the latest kick before actually running the round. Keeps a one-
/// shot pile of edits inside a single push instead of N small ones.
const DEBOUNCE_WINDOW: Duration = Duration::from_secs(2);

/// Upper bound on the exponential backoff between failed rounds.
/// Failed rounds double the wait (2x, 4x, 8x …) up to this cap so
/// a remote that's been down for hours doesn't keep slamming the
/// network every few minutes. We pick 30 minutes as the ceiling —
/// large enough to noticeably back off, short enough that a
/// recovered network gets picked up within "one coffee break".
const MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);

/// Frontend payload emitted on the `sync-status` channel. Sent
/// before + after every sync round so the status indicator can flip
/// between "↑ Wird hochgeladen…" and "✓ Synchronisiert" without
/// polling.
///
/// The payload mirrors [`SyncStatus`] plus an optional
/// [`SyncRoundReport`] for the post-round emit. Pre-round emits set
/// `report = None`.
#[derive(Debug, Clone, Serialize)]
pub struct SyncStatusPayload {
    #[serde(flatten)]
    pub status: SyncStatus,
    /// Counters from the just-completed sync round, when this emit
    /// follows a `sync_now`. `None` on the "round started" emit.
    pub report: Option<SyncRoundReport>,
    /// Set when the round failed at the orchestrator level (no
    /// adapter, network error). Tolerated per-phase failures don't land
    /// here — they're counted in `report.apply_failures` /
    /// `push_failures` / `fetch_failures`.
    pub error: Option<String>,
}

/// The scheduler itself. One per process, stored as managed state so
/// the `sync_now` / `set_sync_interval` commands can interact with it.
pub struct SyncScheduler {
    orchestrator: Arc<SyncOrchestrator>,
    db: SharedConn,
    /// Adapter registry, so a round that APPLIED foreign events can bring
    /// up adapters for accounts that arrived through sync (see
    /// [`Self::register_synced_accounts`]). The applier can't do this
    /// itself — it is deliberately handle-free.
    registry: Arc<AdapterRegistry>,
    /// External-cache warm pass, kicked when the round above actually
    /// registered something: a brand-new adapter has no cached containers,
    /// so without a warm the sidebar would stay empty until the periodic
    /// tick.
    cache_refresher: Arc<CacheRefresher>,
    /// Kick channel shared with the [`EventLogWriter`]. The writer's
    /// `append()` calls `notify_one`; the scheduler's loop wakes,
    /// debounces, and triggers a round.
    kick: Arc<Notify>,
    /// Track whether the periodic loop has finished its initial
    /// app-start kick. Used by tests so they don't have to wait the
    /// `APP_START_DELAY` to assert behaviour.
    started: Arc<Mutex<bool>>,
    /// How the last rounds ended, a manual one too: it drives the backoff and the
    /// `sustained_failure` / `last_error_code` of `SyncStatus`.
    streak: FailureStreak,
    /// Ends the loop's wait so it is measured again, without a round: the
    /// refresh interval changed ([`interval_changed`]).
    retime: Arc<Notify>,
}

impl SyncScheduler {
    /// Construct + spawn the background worker. The returned `Arc`
    /// is registered into Tauri State by `lib.rs` so commands can
    /// borrow it.
    ///
    /// Splitting the scheduler from the writer keeps both
    /// independently testable: the writer doesn't need a tokio
    /// runtime, and the scheduler doesn't need a real disk path.
    pub fn spawn<R: Runtime>(
        orchestrator: Arc<SyncOrchestrator>,
        db: SharedConn,
        kick: Arc<Notify>,
        registry: Arc<AdapterRegistry>,
        cache_refresher: Arc<CacheRefresher>,
        app: AppHandle<R>,
    ) -> Arc<Self> {
        let scheduler = Arc::new(Self {
            orchestrator,
            db,
            kick,
            registry,
            cache_refresher,
            started: Arc::new(Mutex::new(false)),
            streak: FailureStreak::default(),
            retime: Arc::new(Notify::new()),
        });

        let worker = scheduler.clone();
        tauri::async_runtime::spawn(async move {
            // App-start kick — wait for the UI to paint before pulling.
            // Skip if no adapter is configured: there's nothing to do
            // and the orchestrator would return "not configured"
            // straight away. The next periodic tick re-checks; once
            // the user configures an adapter, the configure command
            // explicitly kicks us.
            tokio::time::sleep(APP_START_DELAY).await;
            {
                let mut g = worker.started.lock().expect("started mutex poison");
                *g = true;
            }
            if worker.orchestrator.status().configured {
                info!("running app-start sync round");
                worker.run_round(&app, SyncTrigger::AppStart).await;
            } else {
                debug!("app-start sync skipped — no adapter configured");
            }

            // Main loop. tokio::select! wakes up when the rounds are no
            // longer held, when the interval changes, and for a round:
            //   - the periodic timer fires → full round
            //   - the kick `Notify` fires → debounce, then round
            //   - both fire close together → handle the first one;
            //     the second remains pending and wakes the next
            //     iteration immediately (Notify is a one-shot
            //     latch, so a single kick is enough)
            loop {
                let interval = worker.interval_duration();
                tokio::select! {
                    _ = tokio::time::sleep(interval) => {
                        if !worker.orchestrator.status().configured {
                            debug!("periodic sync skipped — no adapter configured");
                            continue;
                        }
                        debug!(?interval, "periodic sync tick");
                        worker.run_round(&app, SyncTrigger::Periodic).await;
                    }
                    // Whoever read the status meanwhile was told of a
                    // round, and none ends to say otherwise.
                    _ = worker.orchestrator.hold_ended() => {
                        worker.emit_status(&app, None, None);
                    }
                    _ = worker.retime.notified() => {
                        // The refresh interval changed: measure the
                        // wait again from now, without a round.
                        debug!("sync interval re-timed");
                        continue;
                    }
                    _ = worker.kick.notified() => {
                        // Debounce. Sleep a short window, draining
                        // any further kicks that come in via
                        // `notified().now_or_never()` — we only
                        // care that *something* changed, not how
                        // many times.
                        tokio::time::sleep(DEBOUNCE_WINDOW).await;
                        if !worker.orchestrator.status().configured {
                            debug!("kick-triggered sync skipped — no adapter configured");
                            continue;
                        }
                        debug!("mutation-triggered sync round");
                        worker.run_round(&app, SyncTrigger::Kick).await;
                    }
                }
            }
        });
        scheduler
    }

    /// Run one sync round through the orchestrator and emit a
    /// `sync-status` event before + after. Errors don't bubble — the
    /// status emit carries the message instead.
    ///
    /// Where a round runs already or the rounds are held, this one waits
    /// for the end: what asked for it may have come too late for that one.
    /// Where another began first after all (`SyncError::AlreadyRunning`),
    /// this one did nothing, so it neither counts nor is it logged.
    ///
    /// Also appends one row to the §19.9 Sync-Protokoll table —
    /// the Settings → Synchronisation → Protokoll list reads from
    /// there. `trigger` tags WHY this round ran so the user can
    /// filter manual / periodic / startup attempts apart in the
    /// rare bug-report scenario where it matters.
    async fn run_round<R: Runtime>(&self, app: &AppHandle<R>, trigger: SyncTrigger) {
        if self.orchestrator.round_over().await.is_err() || !self.orchestrator.status().configured {
            debug!("no round now: one lasts too long, or the target is gone");
            return;
        }
        self.emit_status(app, None, None);
        let started = Instant::now();
        let interval_before = self.read_interval_minutes();
        let result = self.orchestrator.sync_now().await;
        if matches!(result, Err(SyncError::AlreadyRunning)) {
            debug!("a sync round is running already");
            return;
        }
        let took = started.elapsed();
        self.streak.heard(&result);
        match &result {
            Ok(report) => {
                info!(
                    pushed = report.pushed_logs,
                    fetched = report.fetched_logs,
                    applied = report.applied,
                    conflicts = report.conflicts,
                    "scheduled sync round completed",
                );
                self.emit_status(app, Some(report.clone()), None);
                // New conflicts landed during this round — kick
                // the frontend's conflict-count fetch so the
                // status badge updates without polling. (The
                // applier writes to `sync_conflicts` but doesn't
                // emit the event itself; doing it here keeps the
                // applier handle-free.)
                if report.conflicts > 0 {
                    if let Err(err) = app.emit("sync-conflicts-changed", ()) {
                        warn!(?err, "failed to emit sync-conflicts-changed");
                    }
                }
                Self::emit_settings_changed(app, report);
                self.follow_interval(app, interval_before, report);
                Self::emit_day_markers_changed(app, report);
                // The round may have created external ACCOUNTS (a restore
                // into a fresh install, or an account added on another
                // device). Same reasoning as the conflicts emit above: the
                // applier only writes rows, so the host layer has to bring
                // the adapters up.
                //
                // Deliberately UNconditional — `report.applied` counts only
                // applied LOG events, and the two paths that matter most
                // here restore accounts from a SNAPSHOT instead: the §19.10
                // inline auto-resume inside the round (its OnboardingReport
                // is discarded before the round's report is built) and a
                // join. Gating on `applied > 0` silently skipped both.
                // `register_synced_accounts` is self-gating: it costs one
                // indexed query and returns immediately when nothing new
                // showed up.
                self.register_synced_accounts(app);
            }
            Err(err) => {
                warn!(?err, "scheduled sync round failed");
                self.emit_status(app, None, Some(err.to_string()));
            }
        }
        self.write_sync_log(app, trigger, &result, took);
    }

    /// Bring up adapters for external accounts that arrived through sync, and
    /// drop those of accounts deleted through it.
    ///
    /// Accounts created on another device (or restored into a fresh install
    /// by the onboarding wizard) land in the `accounts` table via the
    /// event-log applier — they never pass through the add-account commands
    /// that register an adapter. Without this, the account exists (the
    /// sidebar reads the DB and shows its name) but has no adapter, so it
    /// lists no calendars / task lists / address books and shows no items
    /// until the next app start runs `bootstrap`. An account deleted on
    /// another device is the mirror case: its row is gone, its adapter was
    /// not, so its calendars stayed readable and its reminders kept ringing
    /// until the next app start.
    ///
    /// Only ADAPTER-LESS accounts are registered: rebuilding a live
    /// account's adapter would drop the plugin instance's in-memory
    /// provider state and force a cold re-drain of everything.
    ///
    /// Nothing new ⇒ nothing else happens. This runs after every applying
    /// round, so a spurious warm pass / event burst here would be constant
    /// background noise.
    pub(crate) fn register_synced_accounts<R: Runtime>(&self, app: &AppHandle<R>) {
        let (registered, removed) = {
            let repo = AccountsRepo::new(&self.db);
            (
                self.registry.register_missing(&repo),
                self.registry.unregister_removed(&repo),
            )
        };
        // An account that never opened here may be gone too, and its changes with it.
        if let Some(operations) = app.try_state::<Arc<Operations>>() {
            operations.accounts_synced();
        }
        if registered == 0 && removed == 0 {
            return;
        }
        if removed > 0 {
            info!(
                removed,
                "unregistered adapters for accounts deleted through sync",
            );
            // Their reminders go now, not when the planner next reads.
            if let Some(reminders) = app.try_state::<crate::reminders::SchedulerHandle>() {
                reminders.accounts_changed();
            }
        }
        if registered > 0 {
            info!(
                registered,
                "registered adapters for accounts that arrived through sync",
            );
            // A fresh adapter has nothing cached, so warm it: the pass
            // enumerates the new accounts' containers and fills their items.
            // UN-forced — this warm is a consequence of a background sync,
            // not a user asking, so a network blip during it must still be
            // confirmed before it surfaces (auth failures surface either way).
            self.cache_refresher.trigger_background();
        }
        // …and tell the frontend to re-read its catalogs NOW instead of
        // waiting out the pass.
        broadcast_account_listings(app);
    }

    /// Append one row to the §19.9 sync_log table + emit a
    /// `sync-log-changed` event so the Protokoll component in
    /// Settings refreshes without polling.
    ///
    /// Exposed via [`Self::record_manual_outcome`] so the manual
    /// `sync_now` Tauri command + the app-exit `push_now` path
    /// (which run through the orchestrator directly, not via the
    /// scheduler loop) can also contribute to the protocol.
    fn write_sync_log<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        trigger: SyncTrigger,
        result: &SyncResult<SyncRoundReport>,
        took: Duration,
    ) {
        SyncLogRepo::new(&self.db).round(trigger, result, took);
        Self::emit_log_changed(app);
    }

    /// The Protokoll list reads itself anew.
    pub fn emit_log_changed<R: Runtime>(app: &AppHandle<R>) {
        if let Err(err) = app.emit("sync-log-changed", ()) {
            warn!(?err, "failed to emit sync-log-changed event");
        }
    }

    /// Tell the frontend which preferences this round wrote.
    ///
    /// The providers that own the settings read them ONCE, at startup, and
    /// hold them in memory — so without this a value changed on another
    /// device sat in SQLite while the running app went on showing the old
    /// one, until the next launch. The applier only writes rows (it holds no
    /// app handle), which is why the announcement happens up here, exactly
    /// like `sync-conflicts-changed`.
    ///
    /// Silent when nothing settings-shaped landed, which is almost every
    /// round. The payload names the keys so a listener re-reads its own and
    /// ignores the rest.
    ///
    /// KNOWN GAP: a SNAPSHOT apply (a join, or the §19.10 stale-resume) can
    /// rewrite preferences too, and its outcome is discarded before the
    /// round's report is built — so those still need a restart to show.
    /// Both paths already restart or onboard around here; worth closing if
    /// that ever stops being true.
    fn emit_settings_changed<R: Runtime>(app: &AppHandle<R>, report: &SyncRoundReport) {
        if report.settings_keys.is_empty() {
            return;
        }
        if let Err(err) = app.emit("user-prefs-changed", &report.settings_keys) {
            warn!(?err, "failed to emit user-prefs-changed");
        }
        Self::refresh_reminders_for_settings(app, report);
        // The refresh interval set on another device paces this one too.
        if interval_arrived(&report.settings_keys) {
            interval_changed(app);
        }
    }

    /// Make an arrived preference reach the REMINDER worker, not just the UI.
    ///
    /// The worker sleeps until its next known trigger and answers external
    /// events from a snapshot that lives one refresh interval (up to a day),
    /// so a default reminder set on the
    /// other device would otherwise sit in SQLite until that snapshot aged out
    /// AND something happened to wake the worker — and a trigger that should
    /// fire before its next wake-up would be missed outright. Every LOCAL
    /// settings write already does this pair (see
    /// `useCalendarDefaultReminders`); a synced write is the same change, it
    /// just arrived from elsewhere.
    ///
    /// Which keys could matter is not worth splitting hairs over: a round that
    /// applied any preference at all is rare, and a recompute is one scan.
    fn refresh_reminders_for_settings<R: Runtime>(app: &AppHandle<R>, report: &SyncRoundReport) {
        let Some(reminders) = app.try_state::<crate::reminders::SchedulerHandle>() else {
            // No reminder worker in this process (a test harness). Nothing to
            // wake, and nothing the user could act on.
            debug!(
                keys = report.settings_keys.len(),
                "no reminder scheduler registered; skipping the post-sync refresh",
            );
            return;
        };
        reminders.invalidate_external_cache();
        reminders.invalidate();
    }

    /// Tell the frontend that a day marker or a day's log arrived.
    ///
    /// Payload-free, unlike `user-prefs-changed`: the vocabulary is a handful
    /// of rows and a view's summaries come from one range query, so every
    /// listener re-reads all of its own data anyway and naming what moved
    /// would buy nothing.
    ///
    /// Silent when the round carried none, which is almost every round.
    fn emit_day_markers_changed<R: Runtime>(app: &AppHandle<R>, report: &SyncRoundReport) {
        if !report.day_markers_touched {
            return;
        }
        if let Err(err) = app.emit("day-markers-changed", ()) {
            warn!(?err, "failed to emit day-markers-changed");
        }
    }

    /// Public counterpart of `Self::write_sync_log` for the
    /// manual `sync_now` Tauri command + the app-exit push path.
    /// The scheduler loop uses `write_sync_log` directly; callers
    /// that don't go through the loop call this so their outcome
    /// still shows up in the Settings Protokoll.
    pub fn record_manual_outcome<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        trigger: SyncTrigger,
        result: &SyncResult<SyncRoundReport>,
        took: Duration,
    ) {
        self.streak.heard(result);
        self.write_sync_log(app, trigger, result, took);
        // Mirror the scheduler-loop bookkeeping: emit a fresh
        // `sync-status` so the frontend's listener sees
        // `in_flight = false` and the matching `report` /
        // `error` payload. Without this, the manual-sync path
        // optimistically sets `in_flight` in the frontend on
        // click and never gets the clearing event back — the
        // Sync now button stayed stuck on "Synchronisiert …".
        match result {
            Ok(report) => {
                self.emit_status(app, Some(report.clone()), None);
                Self::emit_settings_changed(app, report);
                Self::emit_day_markers_changed(app, report);
            }
            Err(err) => self.emit_status(app, None, Some(err.to_string())),
        }
    }

    fn emit_status<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        report: Option<SyncRoundReport>,
        error: Option<String>,
    ) {
        let payload = SyncStatusPayload {
            status: self.current_status(),
            report,
            error,
        };
        if let Err(err) = app.emit("sync-status", &payload) {
            warn!(?err, "failed to emit sync-status event");
        }
    }

    /// Augmented [`SyncStatus`] snapshot: orchestrator's view +
    /// the scheduler's `sustained_failure` decoration. Used by
    /// both the emit path and the `get_sync_status` Tauri
    /// command so the frontend gets the same picture whether it
    /// polls or listens.
    pub fn current_status(&self) -> SyncStatus {
        self.streak.told(self.orchestrator.status())
    }

    /// Read the configured interval from `user_prefs`. Defaults to
    /// [`DEFAULT_SYNC_INTERVAL_MINUTES`] when missing or unparseable.
    /// Values below 1 minute clamp to 1 so a typo (`0`) can't pin
    /// the worker into a hot loop.
    pub fn read_interval_minutes(&self) -> u32 {
        host_core::user_prefs::sync_interval_minutes(&self.db)
    }

    /// Convert the configured interval into a `Duration`. When
    /// consecutive failures are non-zero, the base interval is
    /// shifted left by `min(failures, 5)` bits — yielding 1x, 2x,
    /// 4x, 8x, 16x, 32x — then capped at [`MAX_BACKOFF`]. The cap
    /// matters more than the exponent: it's what stops a remote
    /// that's been unreachable for a day from sleeping forever.
    ///
    /// We compute the multiplier as `1u32.checked_shl(n)`; any `n`
    /// beyond 31 would otherwise overflow and silently wrap to
    /// zero. The 5-bit ceiling keeps the math comfortably inside
    /// safe range AND already saturates at the MAX_BACKOFF cap for
    /// any base interval we'd realistically configure.
    fn interval_duration(&self) -> Duration {
        let base = Duration::from_secs(u64::from(self.read_interval_minutes()) * 60);
        backoff_duration(base, self.streak.failures())
    }

    /// This device syncs through another target from now on: a first round at
    /// once, instead of at the next interval, and what the last rounds met says
    /// nothing of it.
    pub fn another_target(&self) {
        self.streak.starts_anew();
        self.kick.notify_one();
    }

    /// Update the configured interval. Wakes the loop so the new
    /// interval applies on the next sleep, not at the end of the
    /// current one.
    ///
    /// Returns the clamped value actually persisted, so the frontend
    /// can echo it back into the settings UI.
    pub fn set_interval_minutes(&self, minutes: u32) -> Result<u32, String> {
        let clamped = minutes.clamp(
            sync_engine::MIN_SYNC_INTERVAL_MINUTES,
            sync_engine::MAX_SYNC_INTERVAL_MINUTES,
        );
        UserPrefsRepo::new(&self.db)
            .set(PREF_SYNC_INTERVAL_MINUTES, &clamped.to_string())
            .map_err(|err| err.to_string())?;
        // No kick here: the caller (`set_sync_interval`) appends the
        // SettingsUpdated event, whose kick wakes the loop once to push it,
        // and `interval_changed` re-times the wait. A kick of its own here
        // stored a permit and ran a second, empty round.
        Ok(clamped)
    }

    /// The refresh interval changed while it was being measured.
    pub fn retime(&self) {
        self.retime.notify_one();
    }

    /// After a round: a refresh interval that arrived WITHOUT naming its key
    /// — a snapshot the round resumed from writes preferences but reports
    /// none — re-times the loops too. One named in the report already did,
    /// through `emit_settings_changed`.
    pub fn follow_interval<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        before: u32,
        report: &SyncRoundReport,
    ) {
        if self.read_interval_minutes() != before && !interval_arrived(&report.settings_keys) {
            interval_changed(app);
        }
    }
}

/// Pure backoff calculation. Pulled out of
/// [`SyncScheduler::interval_duration`] so the tests can exercise
/// the math without spinning up a full scheduler.
///
/// `base` is the configured interval; `failures` is the count of
/// consecutive failed rounds since the last success. The result
/// is `base << min(failures, 5)`, capped at [`MAX_BACKOFF`]. The
/// 5-bit shift cap keeps the math inside `u32` range; the
/// MAX_BACKOFF cap is what actually bounds the sleep duration for
/// long-running outages.
fn backoff_duration(base: Duration, failures: u32) -> Duration {
    if failures == 0 {
        return base;
    }
    let shift = failures.min(5);
    let multiplier = 1u32 << shift;
    let scaled = base.saturating_mul(multiplier);
    scaled.min(MAX_BACKOFF)
}

/// Whether a round applied the refresh interval from another device.
fn interval_arrived(keys: &[String]) -> bool {
    keys.iter().any(|key| key == PREF_SYNC_INTERVAL_MINUTES)
}

/// The accounts with an adapter changed (some arrived or went through sync or
/// onboarding): tell the frontend to re-read its catalogs NOW. `cache-updated`
/// on the three listing scopes is the channel the app already uses for "the
/// container lists changed" (CacheSyncListener.tsx re-runs refreshCalendars /
/// refreshTaskLists / refreshContactLists and invalidates the data hooks). The
/// listener keys off `scope` alone; the ids stay empty because this signal is
/// account-wide, not per-container.
pub(crate) fn broadcast_account_listings<R: Runtime>(app: &AppHandle<R>) {
    for scope in [
        SyncScope::Calendars,
        SyncScope::TaskLists,
        SyncScope::ContactLists,
    ] {
        let payload = CacheUpdatedPayload {
            scope: scope.as_str().to_string(),
            account_id: String::new(),
            container_id: String::new(),
        };
        if let Err(err) = app.emit("cache-updated", &payload) {
            warn!(?err, "failed to emit cache-updated after an account change");
        }
    }
}

/// The one refresh interval changed, here or on another device: every loop
/// it paces measures its wait again from now — the sync loop
/// ([`SyncScheduler::retime`]) and the refresh of external data, which reads
/// the contacts too, neither with an extra pass. The reminder planner
/// plans again at once: a snapshot older than a shortened interval is read
/// again then, and its empty-horizon retry follows the new value.
pub fn interval_changed<R: Runtime>(app: &AppHandle<R>) {
    if let Some(sync) = app.try_state::<Arc<SyncScheduler>>() {
        sync.retime();
    }
    if let Some(refresher) = app.try_state::<Arc<CacheRefresher>>() {
        refresher.interval_changed();
    }
    if let Some(reminders) = app.try_state::<crate::reminders::SchedulerHandle>() {
        reminders.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbHandle;
    use tempfile::TempDir;

    fn fresh_db() -> (TempDir, DbHandle) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("test.sqlite");
        let db = DbHandle::open(&path).unwrap();
        (dir, db)
    }

    #[test]
    fn only_the_refresh_interval_retimes_the_loops() {
        assert!(interval_arrived(&[
            "calendar.x.defaultReminders".to_string(),
            PREF_SYNC_INTERVAL_MINUTES.to_string(),
        ]));
        assert!(!interval_arrived(&[
            "calendar.x.defaultReminders".to_string()
        ]));
        assert!(!interval_arrived(&[]));
    }

    #[test]
    fn read_interval_minutes_defaults_to_five() {
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        assert_eq!(
            host_core::user_prefs::sync_interval_minutes(&shared),
            DEFAULT_SYNC_INTERVAL_MINUTES,
        );
    }

    #[test]
    fn read_interval_minutes_honours_user_pref() {
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        UserPrefsRepo::new(&shared)
            .set(PREF_SYNC_INTERVAL_MINUTES, "30")
            .unwrap();
        assert_eq!(host_core::user_prefs::sync_interval_minutes(&shared), 30);
    }

    #[test]
    fn read_interval_minutes_clamps_zero_to_one() {
        // Defensive: a typo of `0` mustn't pin the worker into a
        // hot loop. We promote it to 1 so the round runs once a
        // minute at worst.
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        UserPrefsRepo::new(&shared)
            .set(PREF_SYNC_INTERVAL_MINUTES, "0")
            .unwrap();
        assert_eq!(host_core::user_prefs::sync_interval_minutes(&shared), 1);
    }

    #[test]
    fn read_interval_minutes_falls_back_on_garbage() {
        let (_tmp, db) = fresh_db();
        let shared = db.shared();
        UserPrefsRepo::new(&shared)
            .set(PREF_SYNC_INTERVAL_MINUTES, "not-a-number")
            .unwrap();
        assert_eq!(
            host_core::user_prefs::sync_interval_minutes(&shared),
            DEFAULT_SYNC_INTERVAL_MINUTES,
        );
    }

    // -----------------------------------------------------------------
    // backoff_duration
    // -----------------------------------------------------------------

    #[test]
    fn backoff_zero_failures_returns_base_unchanged() {
        let base = Duration::from_secs(300); // 5 min
        assert_eq!(backoff_duration(base, 0), base);
    }

    #[test]
    fn backoff_doubles_per_failure() {
        let base = Duration::from_secs(60); // 1 min
        assert_eq!(backoff_duration(base, 1), Duration::from_secs(120));
        assert_eq!(backoff_duration(base, 2), Duration::from_secs(240));
        assert_eq!(backoff_duration(base, 3), Duration::from_secs(480));
    }

    #[test]
    fn backoff_caps_at_max_backoff() {
        // 5-min base, 5 failures → 5 * 32 = 160 min, way above
        // the 30-min cap.
        let base = Duration::from_secs(5 * 60);
        assert_eq!(backoff_duration(base, 5), MAX_BACKOFF);
        // Big shift cap: 100 failures still respects the cap.
        assert_eq!(backoff_duration(base, 100), MAX_BACKOFF);
    }

    #[test]
    fn backoff_doesnt_undershoot_with_tiny_base() {
        // 1-min base × 2 failures → 4 min, well below cap.
        let base = Duration::from_secs(60);
        assert_eq!(backoff_duration(base, 2), Duration::from_secs(240));
    }

    #[test]
    fn backoff_caps_when_shift_overflow_would_lose_precision() {
        // Guard the saturating_mul + cap interaction: with a base
        // large enough that even a single doubling exceeds the
        // cap, we still get the cap back, not zero.
        let big_base = MAX_BACKOFF; // 30 min
        assert_eq!(backoff_duration(big_base, 1), MAX_BACKOFF);
    }
}
