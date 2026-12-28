//! Cross-device sync commands (DESIGN.md §19, Phases Sd–Sf).
//!
//! Verbs exposed to the frontend, among others:
//!
//!   - `select_sync_account(accountId)` — point this device at an account it
//!     already has and sync through it. The settings panel's verb.
//!   - `disconnect_sync()` — stop syncing and let go of the target: a
//!     sync-only account goes, the built-in store and an account that also
//!     holds calendars stay.
//!   - `sync_now()` — manual trigger. Returns a `SyncRoundReport`
//!     so the dialogue can show "12 events applied" without a
//!     follow-up status fetch.
//!   - `get_sync_status()` — read-only snapshot for the status
//!     indicator.
//!   - `set_sync_interval(minutes)` — the one refresh interval
//!     (Einstellungen → Allgemein, "Aktualisierungs-Intervall"): the sync
//!     loop, the refresh of external data, contacts and the reminder
//!     planner.
//!   - `preview_sync_target_values(kind, values)` — Phase Sf. Reads
//!     `meta.json` at the target the wizard's form describes WITHOUT touching
//!     the live orchestrator. Frontend uses the result to drive the
//!     onboarding dialog.
//!   - `accept_remote_dataset_values(kind, values, deviceName, passphrase)` —
//!     Phase Sf.
//!     "Datensatz übernehmen". Configures the adapter, pulls every log,
//!     applies, registers this device in meta.json, and only then writes the
//!     account row this device syncs through.
//!   - `adopt_local_dataset_values(kind, values, deviceName, passphrase)` —
//!     Phase Sf. "Neu beginnen". Starts a fresh dataset that names only this
//!     device. The wizard calls it only after the preview found an empty
//!     target; on one that holds a dataset it would delete that dataset's
//!     logs.
//!
//! Adapter configuration values DO NOT propagate via the event log
//! (per §19.2.1) — they're device-local. The target is an account row
//! now, and a sync-only account is excluded from both the event path
//! and the snapshot (`accounts::travels_between_devices`); the pointer
//! naming it, the encryption flag and the SFTP host-key pins are excluded
//! by the user_prefs whitelist.

use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::CalendarFeature;
use host_core::operations::Operations;
use host_core::sync_target::{
    Described, HostKeyPinInfo, HostKeyPreview, Refusal, Rewritten, SyncTargetSummary,
};
use serde::Serialize;
use tauri::State;

use super::writes::sync_target;
use super::{CommandError, CommandResult};
use crate::accounts::AccountsRepo;
use crate::cache::CacheRefresher;
use crate::db::{DbHandle, SharedConn};
use crate::event_log::{
    CompactionReport, DeviceSummary, OnboardingReport, SyncOrchestrator, SyncPreview,
    SyncRoundReport, SyncScheduler, SyncStatus,
};
use crate::registry::AdapterRegistry;
use crate::sync_log::{SyncLogEntry, SyncLogRepo, MAX_LOG_ROWS};
use crate::user_prefs::UserPrefsRepo;

/// Whether this looks like a FRESH instance that should be offered the
/// first-launch wizard (§19.11): no EXTERNAL account configured, no sync
/// target set, and an empty local store (no task lists, no calendars).
///
/// DATA-based on purpose, not a stored flag: an established install that
/// already has real data — or that already set up sync/accounts — must never
/// be re-prompted. The implicit `local` account (migration 0003) is always
/// present and doesn't count. The frontend pairs this with a device-local
/// "already shown" marker so an empty instance that dismissed the wizard
/// isn't offered it again.
#[tauri::command]
pub async fn is_fresh_instance(
    db: State<'_, DbHandle>,
    adapter: State<'_, LocalAdapter>,
) -> CommandResult<bool> {
    let shared = db.shared();

    // Any non-local account → not fresh.
    let accounts = AccountsRepo::new(&shared).list()?;
    if accounts.iter().any(|a| a.adapter_kind != "local") {
        return Ok(false);
    }

    // A sync target chosen. The built-in store counts too: a folder target is
    // the `local` account itself, which the check above does not see.
    if host_core::sync_target::selected_account_id(&UserPrefsRepo::new(&shared)).is_some() {
        return Ok(false);
    }

    // Any local task list or calendar → the user has already created data.
    if !adapter.list_task_lists_sync()?.is_empty() {
        return Ok(false);
    }
    if !adapter.list_calendars().await?.is_empty() {
        return Ok(false);
    }

    Ok(true)
}

/// Translate a [`sync_core::SyncError`] into a [`CommandError`]
/// with a stable code the frontend can pattern-match.
///
/// Critical mapping for Phase Sf: `NotFound` becomes `not_found`,
/// which the onboarding dialog uses to decide whether to flip from
/// "übernehmen" to "neu beginnen" without surfacing a stack trace.
fn sync_err(err: sync_core::SyncError) -> CommandError {
    CommandError {
        code: err.code(),
        message: err.to_string(),
    }
}

/// A refusal keeps its code: the panels answer some with a gesture.
impl From<Refusal> for CommandError {
    fn from(refusal: Refusal) -> Self {
        CommandError {
            code: refusal.code,
            message: refusal.message,
        }
    }
}

fn internal(err: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "internal",
        message: err.to_string(),
    }
}

/// Stop syncing on this device and let go of the target: a sync-only account goes, the
/// built-in store and an account that also holds calendars stay.
#[tauri::command]
pub async fn disconnect_sync(app: tauri::AppHandle, db: State<'_, DbHandle>) -> CommandResult<()> {
    Ok(sync_target(&app, &db.shared()).disconnect()?)
}

/// Point this device at an account it ALREADY has, and sync through it. The settings panel's
/// whole question, in one call; [`SyncHost::select`] says what it refuses and with which
/// code. `passphrase` is only ever sent as the answer to an `encryption_key_mismatch`.
///
/// [`SyncHost::select`]: host_core::sync_target::SyncHost::select
#[tauri::command]
pub async fn select_sync_account(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    scheduler: State<'_, Arc<SyncScheduler>>,
    account_id: String,
    passphrase: Option<String>,
) -> CommandResult<()> {
    let shared = db.shared();
    let target = sync_target(&app, &shared);
    target.select(&account_id, passphrase.as_deref()).await?;
    scheduler.another_target();
    Ok(())
}

/// What is on the target `account_id` reaches, before the user chooses it as the sync
/// target.
#[tauri::command]
pub async fn preview_sync_account(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    account_id: String,
) -> CommandResult<SyncPreview> {
    let shared = db.shared();
    Ok(sync_target(&app, &shared).preview(&account_id).await?)
}

/// Set the one refresh interval (in minutes; "Aktualisierungs-Intervall",
/// Einstellungen → Allgemein). Held to 1..=1440 minutes so a typo can't pin
/// a loop hot or stop it for a day. Works without a sync target: it paces
/// the refresh of external data, contacts and the reminder planner too, and
/// every one of them measures its wait again at once. Returns the value
/// actually persisted so the Settings UI can echo it back.
#[tauri::command]
pub async fn set_sync_interval(
    app: tauri::AppHandle,
    scheduler: State<'_, Arc<SyncScheduler>>,
    event_log: State<'_, Arc<crate::event_log::EventLogWriter>>,
    minutes: u32,
) -> CommandResult<u32> {
    let clamped = scheduler
        .set_interval_minutes(minutes)
        .map_err(|err| CommandError {
            code: "internal",
            message: err,
        })?;

    // `sync.intervalMinutes` is on the sync whitelist — it is meant to be one
    // setting across a user's devices, not a per-device one. But the scheduler
    // writes it straight through `UserPrefsRepo`, which persists the row and
    // appends nothing, so changing it here never reached the other devices. The
    // generic `set_user_pref` command does emit for whitelisted keys; this one
    // bypassed it to reach the scheduler's clamping and its wake-up.
    //
    // Emit the same event that path would. The value goes over as a JSON
    // number, which is what the generic path produces too — it parses the
    // stored string as JSON before falling back to a string — so both writers
    // put the same shape on the wire.
    event_log.append(sync_core::SyncEvent::SettingsUpdated(
        sync_core::SettingsPayload {
            key: sync_engine::PREF_SYNC_INTERVAL_MINUTES.to_string(),
            value: serde_json::Value::from(clamped),
        },
    ));
    crate::event_log::scheduler::interval_changed(&app);

    Ok(clamped)
}

/// Trigger one sync round (push pending logs + fetch & apply
/// new ones). On success, clears the scheduler's failure latch —
/// so a user who clicks "Sync now" after a transient hiccup is
/// out of the warning state immediately, not on the next
/// periodic tick.
///
/// Records the outcome in the §19.9 Sync-Protokoll so manual
/// triggers show up alongside periodic ones in the Settings
/// history list.
#[tauri::command]
pub async fn sync_now(
    app: tauri::AppHandle,
    orchestrator: State<'_, Arc<SyncOrchestrator>>,
    scheduler: State<'_, Arc<SyncScheduler>>,
) -> CommandResult<SyncRoundReport> {
    let started = std::time::Instant::now();
    let interval_before = scheduler.read_interval_minutes();
    let result = orchestrator.sync_now().await;
    // The running round reports for itself.
    if let Err(err @ sync_core::SyncError::AlreadyRunning) = result {
        return Err(sync_err(err));
    }
    let manual = crate::sync_log::SyncTrigger::Manual;
    scheduler.record_manual_outcome(&app, manual, &result, started.elapsed());
    let report = result.map_err(sync_err)?;
    // A refresh interval that arrived through a snapshot names no key.
    scheduler.follow_interval(&app, interval_before, &report);
    // A manual round applies foreign events (and can auto-resume a stale
    // device from a snapshot) exactly like the scheduled one, so it can
    // bring in ACCOUNTS whose adapters nobody has built yet. This command
    // bypasses `run_round`, so it has to do the same post-round work or
    // "Sync now" leaves the new accounts dead until the next app start.
    // Self-gating: a no-op when nothing new arrived.
    scheduler.register_synced_accounts(&app);
    // If new conflicts landed during this manual round, kick
    // the frontend's conflict-count refetch + notification
    // path. Same logic as the periodic scheduler's `run_round`.
    if report.conflicts > 0 {
        if let Err(err) = tauri::Emitter::emit(&app, "sync-conflicts-changed", ()) {
            tracing::warn!(
                ?err,
                "failed to emit sync-conflicts-changed after manual sync",
            );
        }
    }
    Ok(report)
}

/// Read-only status snapshot for the status indicator. Returns
/// the scheduler-decorated status so `sustained_failure` and
/// any future scheduler-level flags are visible to the frontend.
#[tauri::command]
pub async fn get_sync_status(
    scheduler: State<'_, Arc<SyncScheduler>>,
) -> CommandResult<SyncStatus> {
    Ok(scheduler.current_status())
}

/// The account this device syncs through, for the Settings → Sync panel's compact
/// "Verbunden mit X" card, or `None` when it points at nothing or at a row that is gone.
#[tauri::command]
pub fn get_sync_adapter_summary(
    db: State<'_, DbHandle>,
) -> CommandResult<Option<SyncTargetSummary>> {
    let shared = db.shared();
    let (prefs, accounts) = (UserPrefsRepo::new(&shared), AccountsRepo::new(&shared));
    Ok(host_core::sync_target::summary(&prefs, &accounts))
}

/// Compact the dataset now (Phase Sg, §19.10), as a round does at the thresholds: the
/// "user got impatient" override. Returns counters the Settings UI can render directly.
#[tauri::command]
pub async fn compact_now(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
) -> CommandResult<CompactionReport> {
    let result = sync_target(&app, &db.shared()).compact().await;
    SyncScheduler::emit_log_changed(&app);
    Ok(result?)
}

// ---------------------------------------------------------------------------
// Phase Sf — onboarding commands.
// ---------------------------------------------------------------------------

/// Probe a target without committing to it, asked with a kind and the shared
/// schema form's values. Reads `meta.json` and returns a [`SyncPreview`] the
/// onboarding dialog renders ("found existing data — join it?").
#[tauri::command]
pub async fn preview_sync_target_values(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    kind: String,
    values: serde_json::Map<String, serde_json::Value>,
) -> CommandResult<SyncPreview> {
    let shared = db.shared();
    let target = Described {
        kind: &kind,
        values: &values,
    };
    let host = sync_target(&app, &shared);
    Ok(host.preview_described(target).await?)
}

/// Bring up adapters for external accounts an onboarding pass just
/// materialised, then warm their cache.
///
/// Onboarding creates external accounts as ROWS: it applies the remote
/// snapshot + logs straight to SQLite and never passes through the
/// add-account commands that call `AdapterRegistry::register`. Without this
/// the accounts show up in the sidebar by name but list no calendars, task
/// lists or address books — and nothing fixes it until the next app start
/// runs `bootstrap` (exactly the "restart made it work" report).
///
/// Only ADAPTER-LESS accounts are registered — rebuilding a live account's
/// adapter would throw away its in-memory provider state and force a cold
/// re-drain. Called unconditionally rather than gated on `report.applied`:
/// a compacted dataset restores its accounts through the SNAPSHOT, which
/// that log-event counter doesn't see.
///
/// The warm pass runs either way: the boot pass already ran before these
/// accounts existed, so their containers would otherwise stay unfetched.
fn register_onboarded_accounts<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    shared: &SharedConn,
    registry: &AdapterRegistry,
    refresher: &CacheRefresher,
) {
    let (registered, removed) = {
        let repo = AccountsRepo::new(shared);
        (
            registry.register_missing(&repo),
            registry.unregister_removed(&repo),
        )
    };
    if registered > 0 {
        tracing::info!(
            registered,
            "registered adapters for accounts restored by onboarding",
        );
    }
    // A resume replays what other devices did meanwhile, deletions of
    // accounts included: their adapters go, and their reminders with them —
    // as after a sync round (`SyncScheduler::register_synced_accounts`).
    if removed > 0 {
        tracing::info!(
            removed,
            "unregistered adapters for accounts deleted while this device was away",
        );
        if let Some(reminders) = tauri::Manager::try_state::<crate::reminders::SchedulerHandle>(app)
        {
            reminders.accounts_changed();
        }
        crate::event_log::scheduler::broadcast_account_listings(app);
    }
    // An account that never opened here may be gone too, and its changes with it.
    if let Some(operations) = tauri::Manager::try_state::<Arc<Operations>>(app) {
        operations.accounts_synced();
    }
    // UN-forced, matching the mobile path: the restored accounts' first
    // warm is automatic bookkeeping, so a network blip during it must be
    // confirmed by a second attempt before it surfaces. A wrong/missing
    // credential is auth-shaped and still surfaces at once.
    refresher.trigger_background();
}

/// "Datensatz übernehmen" path of the §19.11 onboarding flow, asked with a kind
/// and the shared form's values. On success the scheduler is kicked so the next
/// round emits the post-onboarding heartbeat.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn accept_remote_dataset_values(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    scheduler: State<'_, Arc<SyncScheduler>>,
    refresher: State<'_, Arc<CacheRefresher>>,
    registry: State<'_, Arc<AdapterRegistry>>,
    kind: String,
    values: serde_json::Map<String, serde_json::Value>,
    device_name: Option<String>,
    passphrase: Option<String>,
) -> CommandResult<OnboardingReport> {
    let shared = db.shared();
    let target = Described {
        kind: &kind,
        values: &values,
    };
    let report = sync_target(&app, &shared)
        .accept(target, device_name.as_deref(), passphrase.as_deref())
        .await?;
    scheduler.another_target();
    register_onboarded_accounts(&app, &shared, &registry, &refresher);
    // The joined dataset's refresh interval came in with its snapshot,
    // which names no key: re-time every loop to it.
    crate::event_log::scheduler::interval_changed(&app);
    Ok(report)
}

/// "Neu beginnen" path of the §19.11 onboarding flow, asked with a kind and the
/// shared form's values.
///
/// The wizard calls it only after the preview found an empty target. On a
/// target that holds a dataset it OVERWRITES it.
#[tauri::command]
pub async fn adopt_local_dataset_values(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    scheduler: State<'_, Arc<SyncScheduler>>,
    kind: String,
    values: serde_json::Map<String, serde_json::Value>,
    device_name: Option<String>,
    passphrase: Option<String>,
) -> CommandResult<OnboardingReport> {
    let shared = db.shared();
    let target = Described {
        kind: &kind,
        values: &values,
    };
    let report = sync_target(&app, &shared)
        .adopt(target, device_name.as_deref(), passphrase.as_deref())
        .await?;
    scheduler.another_target();
    Ok(report)
}

/// §19.7 — give the dataset another passphrase.
#[tauri::command]
pub async fn change_sync_passphrase(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    old_passphrase: String,
    new_passphrase: String,
) -> CommandResult<()> {
    let shared = db.shared();
    let host = sync_target(&app, &shared);
    Ok(host
        .change_passphrase(&old_passphrase, &new_passphrase)
        .await?)
}

/// §19.7 — turn off end-to-end encryption on the dataset. The other devices have to join
/// anew afterwards; the UI asks before.
#[tauri::command]
pub async fn disable_sync_encryption(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    current_passphrase: String,
) -> CommandResult<Rewritten> {
    let shared = db.shared();
    let host = sync_target(&app, &shared);
    Ok(host.disable_encryption(&current_passphrase).await?)
}

/// §19.7 — turn on end-to-end encryption for the dataset this device syncs through. The
/// other devices are asked for the passphrase at their next round.
#[tauri::command]
pub async fn enable_sync_encryption(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    new_passphrase: String,
) -> CommandResult<Rewritten> {
    let shared = db.shared();
    let host = sync_target(&app, &shared);
    Ok(host.enable_encryption(&new_passphrase).await?)
}

/// §19.7 — go along with an encryption that was activated on another device. Triggered from
/// the UI banner that appears when `sync_now` fails with
/// `last_error_code = encryption_required`.
#[tauri::command]
pub async fn adopt_remote_encryption(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    passphrase: String,
) -> CommandResult<()> {
    let shared = db.shared();
    let host = sync_target(&app, &shared);
    Ok(host.adopt_encryption(&passphrase).await?)
}

// ---------------------------------------------------------------------------
// Phase Sm — SFTP host-key trust dialog support.
// ---------------------------------------------------------------------------

/// The SHA256 fingerprint an SFTP server presents, WITHOUT pinning it. The first-launch
/// wizard asks when `preview_sync_target_values` refuses a target with
/// `host_key_not_trusted`, and shows the §19.5 question the status calls for.
#[tauri::command]
pub async fn preview_sftp_host_key(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    host: String,
    port: u16,
) -> CommandResult<HostKeyPreview> {
    let shared = db.shared();
    Ok(sync_target(&app, &shared).host_key(&host, port).await?)
}

/// The §19.5 trust gesture for an account the user is about to sync through, which
/// [`select_sync_account`] refused with `host_key_not_trusted`.
#[tauri::command]
pub async fn preview_sync_account_host_key(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    account_id: String,
) -> CommandResult<HostKeyPreview> {
    let shared = db.shared();
    Ok(sync_target(&app, &shared).host_key_of(&account_id).await?)
}

/// What this device has confirmed about an account's server — no network. `null` for an
/// account whose adapter pins no host keys; a `host_port` of `null` inside a value means the
/// row does not say which server, which has a different repair.
#[tauri::command]
pub async fn sync_account_host_key_pin(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    account_id: String,
) -> CommandResult<Option<HostKeyPinInfo>> {
    Ok(sync_target(&app, &db.shared()).host_key_pin_of(&account_id)?)
}

/// Commit a trust the user has explicitly confirmed in the dialog, for a first key and for a
/// changed one. Pinning a fingerprint is always a user gesture (§19.5).
#[tauri::command]
pub async fn trust_sftp_host_key(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    host_port: String,
    fingerprint: String,
) -> CommandResult<()> {
    Ok(sync_target(&app, &db.shared()).trust_host_key(&host_port, &fingerprint)?)
}

// ---------------------------------------------------------------------------
// §19.10 — stale-device resume.
// ---------------------------------------------------------------------------

/// Re-pull the current snapshot after the user confirmed the
/// §19.10 "this device was offline for a while" dialog. Applies
/// the snapshot to local SQLite, replays any post-snapshot logs,
/// clears our `stale` flag in meta.json. Clears the orchestrator
/// latch on success so the next sync round proceeds normally.
///
/// Returns the resume's apply counts so the frontend can show
/// "12 events applied" after the dialog closes — same payload
/// shape as the onboarding `accept_remote_dataset_values` command.
#[tauri::command]
pub async fn resume_stale_device(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    scheduler: State<'_, Arc<SyncScheduler>>,
    registry: State<'_, Arc<AdapterRegistry>>,
    refresher: State<'_, Arc<CacheRefresher>>,
) -> CommandResult<OnboardingReport> {
    let report = sync_target(&app, &db.shared()).resume().await?;
    // Frontend listens to `sync-status` to refresh its `stale_device_since`
    // mirror. Emit a synthetic status update so the resume dialog
    // closes promptly without waiting for the next periodic round.
    let status = scheduler.current_status();
    if let Err(err) = tauri::Emitter::emit(
        &app,
        "sync-status",
        crate::event_log::SyncStatusPayload {
            status,
            report: None,
            error: None,
        },
    ) {
        tracing::warn!(?err, "failed to emit post-resume sync-status");
    }
    // A stale-resume re-onboards from the target, so it can materialise
    // accounts this device never saw — same registration gap as a join.
    register_onboarded_accounts(&app, &db.shared(), &registry, &refresher);
    Ok(report)
}

// ---------------------------------------------------------------------------
// Phase Sm follow-up — §19.9 "Detailliertes Sync-Protokoll".
// ---------------------------------------------------------------------------

/// Read recent sync rounds from the `sync_log` table, newest
/// first. `limit` caps the returned set; values above the
/// retention ceiling are silently clamped (no error — the user
/// just gets whatever's in the table).
///
/// The Settings → Synchronisation → Protokoll list calls this
/// on mount and on every `sync-log-changed` event the scheduler
/// emits after a round.
#[tauri::command]
pub async fn list_sync_log_entries(
    db: State<'_, DbHandle>,
    limit: Option<u32>,
) -> CommandResult<Vec<SyncLogEntry>> {
    let shared = db.shared();
    let repo = SyncLogRepo::new(&shared);
    // Default to the full retention cap; the table prunes itself
    // so this is the natural upper bound.
    let n = limit.unwrap_or(MAX_LOG_ROWS).min(MAX_LOG_ROWS);
    repo.list(n).map_err(internal)
}

/// Drop every row from `sync_log`. The Protokoll component's
/// "Verlauf leeren" button calls this when the user wants to
/// scrub history before sharing a screen recording / bug report.
#[tauri::command]
pub async fn clear_sync_log(db: State<'_, DbHandle>) -> CommandResult<()> {
    let shared = db.shared();
    let repo = SyncLogRepo::new(&shared);
    repo.clear().map_err(internal)
}

/// Drop the pinned fingerprint for a host_port. Used by the
/// SyncPanel's "Pin vergessen" gesture — when a user knows
/// their server's key has rotated, they can clear the old pin
/// proactively rather than waiting for the next connect to fail
/// with a mismatch dialog. The next connect goes through the
/// first-use trust dialog again.
#[tauri::command]
pub async fn forget_sftp_host_key(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    host_port: String,
) -> CommandResult<()> {
    Ok(sync_target(&app, &db.shared()).forget_host_key(&host_port)?)
}

/// The name this device publishes to the rest of the dataset.
///
/// `configured` is what the user has actually set; `suggested` is this
/// machine's host name, offered as a starting point on a device that has never
/// been named. Both in one call because the panel needs both to render one
/// field, and asking twice would let them disagree across a round trip.
#[derive(Debug, Serialize)]
pub struct DeviceNameInfo {
    pub configured: Option<String>,
    /// `None` when the host name cannot be read — a container with no
    /// `/etc/hostname`, a locked-down environment. Not an error: the field just
    /// starts empty, and a name is optional anyway.
    pub suggested: Option<String>,
}

/// What this device calls itself, and what it would suggest calling itself.
#[tauri::command]
pub async fn sync_device_name(db: State<'_, DbHandle>) -> CommandResult<DeviceNameInfo> {
    let shared = db.shared();
    let prefs = UserPrefsRepo::new(&shared);
    Ok(DeviceNameInfo {
        configured: host_core::device_names::local_device_name(&prefs),
        suggested: hostname::get()
            .ok()
            .and_then(|raw| raw.into_string().ok())
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty()),
    })
}

/// Rename this device. Blank clears the name.
///
/// Nothing is pushed here. The heartbeat compares the stored name against the
/// one in this device's `meta.json` record and pushes when they differ, so the
/// rename reaches the other devices on the next round — which is also the only
/// ordering that cannot leave the two disagreeing.
#[tauri::command]
pub async fn set_sync_device_name(db: State<'_, DbHandle>, name: String) -> CommandResult<()> {
    let shared = db.shared();
    let prefs = UserPrefsRepo::new(&shared);
    host_core::device_names::set_local_device_name(&prefs, &name).map_err(internal)
}

/// Every device registered on the dataset this one syncs through.
///
/// A live read of `meta.json`, so it needs a configured target — a device that
/// syncs nowhere has no registry to show, and `not_configured` is what the
/// panel renders as "no target chosen" rather than as a failure.
#[tauri::command]
pub async fn list_sync_devices(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
) -> CommandResult<Vec<DeviceSummary>> {
    let shared = db.shared();
    Ok(sync_target(&app, &shared).devices().await?)
}

/// Drop a device's registry entry: a tidy-up, not a revocation, and the UI says so.
#[tauri::command]
pub async fn forget_sync_device(
    app: tauri::AppHandle,
    db: State<'_, DbHandle>,
    device_id: String,
) -> CommandResult<()> {
    let shared = db.shared();
    Ok(sync_target(&app, &shared).forget_device(&device_id).await?)
}
