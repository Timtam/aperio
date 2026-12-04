//! `sync-engine` — Aperio's platform-agnostic synchronisation engine.
//!
//! The cross-device sync model lives in [`sync_core`] (the on-disk shape,
//! the `SyncAdapter` storage-backend trait, event log, snapshot, meta).
//! This crate holds the *orchestration* of that model — the writer, applier,
//! orchestrator, compactor and snapshot builder — extracted out of the Tauri
//! desktop app so the **same engine** can run on the desktop and on mobile
//! (via UniFFI).
//!
//! The engine reaches the platform only through the traits below. Desktop and
//! mobile each provide their own implementations:
//!
//! - [`SyncStore`] — the local SQLite store + sync metadata *(added with the
//!   applier; see DESIGN-sync-engine.md §3.1)*.
//! - [`SyncBlobStore`] — the local sync working files (pending logs, sound
//!   assets).
//! - [`SecretStore`] — the platform credential store (keychain / keystore).
//! - [`Clock`] — injectable wall-clock time.
//! - [`SyncProgressReporter`] — status / conflict / log callbacks (replaces the
//!   desktop's direct `app.emit`).
//!
//! This is built up incrementally, desktop-first, keeping the desktop test
//! suite green at every step (DESIGN-sync-engine.md §5).

use std::collections::BTreeMap;

use adapter_local::{SnapshotApplyReport, SnapshotDump};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

mod applier;
mod compactor;
// Cross-component round-trip tests (two orchestrator stacks over one
// shared local-FS remote) — test-only, so a plain `mod tests` inside a
// single component file can't host them.
#[cfg(test)]
mod coverage_round_tests;
#[cfg(test)]
mod growth_refetch_tests;
mod orchestrator;
pub mod pushed;
mod snapshot;
mod writer;
pub use applier::{
    conflict_still_genuine, lift_rule_zone, take_remote_event_field, ApplyReport, EventLogApplier,
    PassContext,
};
pub use compactor::{
    CompactionReport, Compactor, DEFAULT_MAX_AGE_DAYS, DEFAULT_MAX_BYTES, DEFAULT_MAX_LOGS,
    PREF_BYTES_SINCE_SNAPSHOT, PREF_LOGS_SINCE_SNAPSHOT, PREF_MAX_AGE_DAYS, PREF_MAX_BYTES,
    PREF_MAX_LOGS,
};
pub use orchestrator::{
    merge_applied_log_lengths, LeftoversCutoff, RoundHold, SyncOrchestrator, SyncRoundHooks,
    UnreadableLogs, CATCH_UP_RETRY, HOLD_ROUNDS_WAIT, SYNC_APPLIED_LOG_LENGTHS_PREF_KEY,
    SYNC_CATCH_UP_TRIED_AT_PREF_KEY, SYNC_COVERAGE_EXACT_SINCE_PREF_KEY, SYNC_CURSOR_PREF_KEY,
    SYNC_LAST_ROUND_PREF_KEY, SYNC_LEFTOVERS_CUTOFF_PREF_KEY, SYNC_LEFTOVERS_SETTLED_PREF_KEY,
    SYNC_LEFTOVERS_TRIED_AT_PREF_KEY, SYNC_LEFTOVER_TAILS_PREF_KEY, SYNC_OWN_NEWEST_LOG_PREF_KEY,
    SYNC_TORN_SEEN_PREF_KEY, SYNC_UNREADABLE_LOGS_PREF_KEY,
};
pub use snapshot::{
    AperioSnapshotBody, SnapshotAccount, SnapshotApplyOutcome, SnapshotBuilder, SnapshotCredential,
    SnapshotRowClock,
};
pub use writer::{written_lines, EventLogWriter};

pub mod whitelist;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

/// `user_prefs` key holding this device's human-readable name (surfaced
/// in `meta.json`'s device registry). Defined here — the canonical
/// engine-level sync pref — and re-exported by the desktop onboarding
/// module, which owns the UI that sets it.
pub const PREF_DEVICE_NAME: &str = "sync.deviceName";

/// `user_prefs` key holding the ONE refresh interval, in minutes (Toni,
/// 2026-11-09). Shown as "Aktualisierungs-Intervall" under Einstellungen →
/// Allgemein, synced across devices, and read whether or not a sync target
/// is set up. It paces the device sync round, the refresh of external
/// calendars, task lists and contacts, and the desktop reminder planner's own
/// safety read. The key keeps its old name: it always was this setting's.
pub const PREF_SYNC_INTERVAL_MINUTES: &str = "sync.intervalMinutes";

/// The interval (minutes) when the pref is unset or unreadable.
pub const DEFAULT_SYNC_INTERVAL_MINUTES: u32 = 5;

/// The shortest interval: a stray "0" must not busy-loop.
pub const MIN_SYNC_INTERVAL_MINUTES: u32 = 1;

/// The longest interval, a day: beyond it nothing would ever refresh while
/// the app is open.
pub const MAX_SYNC_INTERVAL_MINUTES: u32 = 1440;

/// The interval a stored value means, for every reader: parsed as minutes,
/// held to [`MIN_SYNC_INTERVAL_MINUTES`]..=[`MAX_SYNC_INTERVAL_MINUTES`], the
/// default when absent or not a number.
pub fn resolve_sync_interval_minutes(raw: Option<&str>) -> u32 {
    raw.and_then(|s| s.trim().parse::<u32>().ok())
        .map(|m| m.clamp(MIN_SYNC_INTERVAL_MINUTES, MAX_SYNC_INTERVAL_MINUTES))
        .unwrap_or(DEFAULT_SYNC_INTERVAL_MINUTES)
}

#[cfg(test)]
mod interval_tests {
    use super::*;

    #[test]
    fn a_stored_interval_reads_as_minutes_within_bounds() {
        assert_eq!(
            resolve_sync_interval_minutes(None),
            DEFAULT_SYNC_INTERVAL_MINUTES
        );
        assert_eq!(resolve_sync_interval_minutes(Some("30")), 30);
        assert_eq!(resolve_sync_interval_minutes(Some("0")), 1);
        assert_eq!(
            resolve_sync_interval_minutes(Some("abc")),
            DEFAULT_SYNC_INTERVAL_MINUTES
        );
        assert_eq!(resolve_sync_interval_minutes(Some("1440")), 1440);
        assert_eq!(resolve_sync_interval_minutes(Some("100000")), 1440);
    }

    #[test]
    fn the_default_is_five_minutes() {
        assert_eq!(DEFAULT_SYNC_INTERVAL_MINUTES, 5);
    }
}

// ─────────────────────────── round report / status ─────────────────────────
// Moved verbatim from src-tauri/src/event_log/orchestrator.rs so both the
// desktop app and the engine share one definition.

/// Result of one `sync_now()` invocation. Surfaced to the UI so the user can
/// see "12 events applied" or "no new changes".
#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
pub struct SyncRoundReport {
    /// Pending log files successfully pushed to the remote.
    pub pushed_logs: usize,
    /// Log files pulled from the remote (after cursor + own-device filtering).
    pub fetched_logs: usize,
    /// Aggregate apply count across every fetched log.
    pub applied: usize,
    pub skipped_own: usize,
    pub skipped_already_applied: usize,
    pub skipped_unsupported: usize,
    /// Envelopes older than their row's clock: a newer change already won.
    pub skipped_older: usize,
    /// Per-envelope apply failures (non-fatal; the round still succeeds).
    pub apply_failures: usize,
    /// Push failures logged but tolerated (one bad file shouldn't sink a round).
    pub push_failures: usize,
    /// Fetch-phase failures logged but tolerated (the round still surfaces
    /// what its push phase managed). Counted apart from `push_failures` so
    /// a pull outage can't masquerade as a push problem in diagnostics.
    pub fetch_failures: usize,
    /// Field-level conflicts recorded this round (DESIGN.md §19.3).
    pub conflicts: usize,
    /// `user_prefs` keys this round wrote, de-duplicated. The desktop turns a
    /// non-empty list into a `user-prefs-changed` event so the running app
    /// re-reads exactly those settings instead of showing a value another
    /// device already changed until the next launch.
    pub settings_keys: Vec<String>,
    /// Whether this round brought in a day marker or a day's log from another
    /// device. Both frontends turn it into their own "reload the day markers"
    /// signal, so a day ticked on the phone shows up on the desktop within the
    /// round instead of at the next launch.
    #[serde(default)]
    pub day_markers_touched: bool,
}

/// Read-only snapshot of the engine's state, surfaced by `get_sync_status`.
#[derive(Debug, Clone, Serialize)]
pub struct SyncStatus {
    pub configured: bool,
    pub in_flight: bool,
    pub last_synced_at: Option<String>,
    pub interval_minutes: u32,
    pub e2e_enabled: bool,
    pub schema_too_old: bool,
    pub min_app_version_required: Option<String>,
    /// Decorated by the scheduler (the engine defaults it to `false`).
    #[serde(default)]
    pub sustained_failure: bool,
    pub stale_device_since: Option<String>,
    /// Decorated by the scheduler; matches `sync_core::SyncError::code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error_code: Option<String>,
}

// ─────────────────────────────────── secrets ───────────────────────────────

/// One logical slot per account (DESIGN.md §6.6). The on-disk service name is
/// the platform impl's concern; this enum + the sync allowlist are shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretSlot {
    /// Short-lived OAuth2 access token.
    AccessToken,
    /// OAuth2 refresh token (long-lived).
    RefreshToken,
    /// Generic password (Basic Auth: CalDAV, WebDAV, …).
    Password,
    /// API token (Vikunja, Todoist, …).
    ApiToken,
    /// 32-byte AES-256 key for cross-device E2E (base64 in the store).
    SyncEncryptionKey,
    /// An OAuth CLIENT secret, as opposed to a user credential.
    ///
    /// Some providers will not issue tokens to a client that cannot present
    /// one — Cisco Webex refuses even under PKCE, verified against a live
    /// account. It has to live somewhere, and the somewhere may not be the
    /// account's `config_json`: that column is documented as non-secret and the
    /// sync engine appends it to the event log unencrypted whenever
    /// end-to-end encryption is off, so a secret there would travel to the
    /// user's own sync target in the clear.
    ///
    /// Syncable, since 2026-08: for a bring-your-own registration this secret
    /// exists ONLY on the device that connected the account — there is no
    /// "resolves its own" for a value the user pasted once — and without it the
    /// refresh token that already travels is unusable, which left a synced
    /// Google account permanently dead on every second device. The build's own
    /// secret is not at risk: the built-in posture never persists this slot
    /// (`persist_secret` is false there), so only user-owned values can ever
    /// reach the wire, and only under E2E like every other credential.
    OauthClientSecret,

    /// Passphrase for a private key file — SFTP key auth.
    ///
    /// Separate from [`Self::Password`] so an adapter offering both password
    /// and key authentication can hold both without one clobbering the other.
    ///
    /// Deliberately NOT in [`Self::syncable_from_wire`]. It unlocks a file that
    /// exists on one machine at one path; sending it to a device that has no
    /// such file puts a credential on the wire in exchange for nothing.
    KeyPassphrase,
}

impl SecretSlot {
    /// Every slot, so nothing has to hand-write the list again.
    ///
    /// Two places used to: the dev exporter and the desktop's `delete_all`,
    /// which is what removes an account's credentials from the keychain when
    /// the account is deleted. A slot missing from that second list is a
    /// credential left behind on the machine after the user asked for it to be
    /// gone — and adding a variant is exactly when someone forgets. The test
    /// beside this one matches exhaustively, so a new variant breaks the build
    /// rather than the promise.
    pub const ALL: &'static [SecretSlot] = &[
        SecretSlot::AccessToken,
        SecretSlot::RefreshToken,
        SecretSlot::Password,
        SecretSlot::ApiToken,
        SecretSlot::SyncEncryptionKey,
        SecretSlot::OauthClientSecret,
        SecretSlot::KeyPassphrase,
    ];

    /// Public wire name — used as the keychain service suffix and as the slot
    /// name in `credential.set` events.
    pub fn wire_name(self) -> &'static str {
        match self {
            SecretSlot::AccessToken => "access_token",
            SecretSlot::RefreshToken => "refresh_token",
            SecretSlot::Password => "password",
            SecretSlot::ApiToken => "api_token",
            SecretSlot::SyncEncryptionKey => "sync_encryption_key",
            SecretSlot::OauthClientSecret => "oauth_client_secret",
            SecretSlot::KeyPassphrase => "key_passphrase",
        }
    }

    /// Map a wire slot name back to a slot, but ONLY for slots allowed to
    /// travel through cross-device credential sync. The short-lived access
    /// token (re-derived per device) and the E2E key itself (syncing it would
    /// defeat E2E) are deliberately rejected — the single allowlist that
    /// decides what a received credential event may write.
    ///
    /// The OAuth client secret is in the list because for a bring-your-own
    /// registration it exists on exactly one device and the refresh token —
    /// the strictly more powerful credential — already travels; excluding it
    /// protected nothing and stranded the account on every other device.
    pub fn syncable_from_wire(name: &str) -> Option<SecretSlot> {
        match name {
            "password" => Some(SecretSlot::Password),
            "refresh_token" => Some(SecretSlot::RefreshToken),
            "api_token" => Some(SecretSlot::ApiToken),
            "oauth_client_secret" => Some(SecretSlot::OauthClientSecret),
            _ => None,
        }
    }
}

#[cfg(test)]
mod secret_slot_tests {
    use super::SecretSlot;

    /// The match is the point. Adding a variant fails to compile here, which is
    /// the only reliable way to make someone remember `ALL` — and `ALL` is what
    /// deletes an account's credentials from the keychain.
    #[test]
    fn all_holds_every_slot() {
        for slot in SecretSlot::ALL.iter().copied() {
            match slot {
                SecretSlot::AccessToken
                | SecretSlot::RefreshToken
                | SecretSlot::Password
                | SecretSlot::ApiToken
                | SecretSlot::SyncEncryptionKey
                | SecretSlot::OauthClientSecret
                | SecretSlot::KeyPassphrase => {}
            }
        }
        assert_eq!(
            SecretSlot::ALL.len(),
            7,
            "a variant was added but not listed"
        );
        let mut names: Vec<&str> = SecretSlot::ALL.iter().map(|s| s.wire_name()).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "two slots share a keychain name");
    }

    /// A key passphrase unlocks a file that exists on one machine at one path.
    /// Sending it to a device with no such file is exposure for nothing.
    #[test]
    fn a_key_passphrase_never_arrives_from_another_device() {
        assert!(SecretSlot::syncable_from_wire("key_passphrase").is_none());
    }

    /// The bring-your-own OAuth client secret DOES travel. It exists on exactly
    /// one device, and the refresh token it unlocks already syncs — refusing it
    /// left a synced Google account permanently dead on every second device.
    #[test]
    fn the_oauth_client_secret_travels() {
        assert_eq!(
            SecretSlot::syncable_from_wire("oauth_client_secret"),
            Some(SecretSlot::OauthClientSecret)
        );
    }

    /// The access token and the E2E key stay device-local, whatever else moves.
    #[test]
    fn the_short_lived_and_the_key_never_travel() {
        assert!(SecretSlot::syncable_from_wire("access_token").is_none());
        assert!(SecretSlot::syncable_from_wire("sync_encryption_key").is_none());
    }
}

#[derive(Debug, Error)]
pub enum SecretError {
    #[error("no secret stored for this account/slot")]
    NotFound,
    #[error("keychain error: {0}")]
    Backend(String),
}

/// Platform credential store (keychain / keystore). Desktop: the `keyring`
/// crate; mobile: iOS Keychain / Android Keystore over the FFI boundary.
pub trait SecretStore: Send + Sync {
    /// Persist `value` for `(account_id, slot)`, overwriting any prior value.
    fn store(&self, account_id: &str, slot: SecretSlot, value: &str) -> Result<(), SecretError>;
    /// Read the value for `(account_id, slot)`; `NotFound` when absent.
    fn retrieve(&self, account_id: &str, slot: SecretSlot) -> Result<String, SecretError>;
    /// Best-effort removal; a missing entry is `Ok(())`.
    fn delete(&self, account_id: &str, slot: SecretSlot) -> Result<(), SecretError>;
    /// Clear every slot tied to `account_id`.
    fn delete_all(&self, account_id: &str) -> Result<(), SecretError>;
}

// ──────────────────────────────────── store ────────────────────────────────

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("store error: {0}")]
    Backend(String),
}

/// The local store seam used by the snapshot builder (and, later, the
/// applier / compactor / orchestrator): the calendar/event/task rows,
/// the whitelisted `user_prefs` settings, the non-secret account rows,
/// and the cross-device E2E flag.
///
/// Desktop implements this over its SQLite (`LocalAdapter` for the rows,
/// `UserPrefsRepo` + ad-hoc SQL for settings/accounts); mobile over the
/// same `LocalAdapter` plus its own settings/account storage. Secrets are
/// a separate seam ([`SecretStore`]) because they live in the platform
/// keychain, never in the SQLite store.
pub trait SyncStore: Send + Sync {
    /// Dump every local calendar/event/task/list/label row for a
    /// snapshot body, preserving wire ids (so `apply_snapshot_dump`
    /// round-trips them).
    fn dump_for_snapshot(&self) -> Result<SnapshotDump, StoreError>;
    /// Restore a snapshot's rows; the returned report carries the
    /// per-section applied/failed counts.
    fn apply_snapshot_dump(&self, dump: &SnapshotDump) -> Result<SnapshotApplyReport, StoreError>;
    /// The whitelisted `user_prefs` rows (key → value). Only keys that
    /// pass [`whitelist::is_synced_key`] are returned.
    fn dump_synced_settings(&self) -> Result<BTreeMap<String, String>, StoreError>;
    /// Read one `user_prefs` row, `None` when absent. Used for the
    /// engine's own device-local state — compaction counters and
    /// thresholds, the device name, the sync cursor.
    fn get_pref(&self, key: &str) -> Result<Option<String>, StoreError>;
    /// Write one `user_prefs` row WITHOUT emitting an event-log event
    /// (the snapshot apply + compaction paths must not loop back through
    /// the writer). Whether a key is a *synced* setting is the caller's
    /// policy (the whitelist gate), not this primitive's.
    fn set_pref(&self, key: &str, value: &str) -> Result<(), StoreError>;
    /// Every external account row (excludes the implicit `local` one).
    fn dump_accounts(&self) -> Result<Vec<SnapshotAccount>, StoreError>;
    /// Insert-or-update one account row from a snapshot (skips `local`).
    fn upsert_account(&self, account: &SnapshotAccount) -> Result<(), StoreError>;
    /// Whether cross-device end-to-end encryption is enabled on this
    /// device — gates whether account secrets ride along in the body.
    fn e2e_enabled(&self) -> bool;

    // --- applier seam (DESIGN-sync-engine.md §3.1) -----------------------

    /// Has the event with this id already been integrated? Backed by the
    /// `sync_applied_events` idempotency table — re-fetches and
    /// overlapping log files both resolve to `true` here and are skipped.
    fn is_event_applied(&self, event_id: &str) -> Result<bool, StoreError>;
    /// Record that the event with this id has been integrated, so a later
    /// pass skips it. Idempotent (INSERT OR IGNORE).
    fn mark_event_applied(&self, event_id: &str) -> Result<(), StoreError>;
    /// Record a batch of event ids as integrated at once — the events a
    /// snapshot names as held (DESIGN-sync-snapshot-coverage.md), hundreds
    /// per snapshot. All or none: a half-recorded batch would let a later
    /// pass re-apply events the snapshot's rows already hold.
    fn mark_events_applied(&self, event_ids: &[String]) -> Result<(), StoreError>;
    /// The row's clock (`sync_row_clock`, DESIGN-sync-snapshot-coverage.md),
    /// or `None` before any change stamped it.
    fn row_clock(&self, key: &sync_core::RowKey) -> Result<Option<RowClock>, StoreError>;
    /// Move the row's clock forward to `at` — its whole-row time too when
    /// the change wrote the whole row, and whether that was a delete; never
    /// back.
    fn advance_row_clock(
        &self,
        key: &sync_core::RowKey,
        at: DateTime<Utc>,
        write: RowWrite,
    ) -> Result<(), StoreError>;
    /// As [`Self::advance_row_clock`] for a row of unknown time that holds a
    /// change this device had applied: the clock is marked
    /// [`RowClock::seeded`]. A clock already known stays known.
    fn seed_row_clock(
        &self,
        key: &sync_core::RowKey,
        at: DateTime<Utc>,
        write: RowWrite,
    ) -> Result<(), StoreError>;
    /// Every row's clock, for the snapshot. A kind this version does not
    /// know is left out.
    fn row_clocks(&self) -> Result<Vec<(sync_core::RowKey, RowClock)>, StoreError>;
    /// Move many rows' clocks forward at once — a snapshot's, all or none;
    /// each time never back.
    fn advance_row_clocks(
        &self,
        clocks: &[(sync_core::RowKey, RowClock)],
    ) -> Result<(), StoreError>;
    /// Persist a field-level conflict the applier couldn't auto-merge,
    /// superseding any prior unresolved conflict on the same
    /// (kind, row, field) (DESIGN.md §19.3).
    fn record_conflict(&self, conflict: &NewConflict) -> Result<(), StoreError>;
    /// Delete one `user_prefs` row (the `settings.updated` apply path
    /// encodes a JSON-null value as "remove the key").
    fn delete_pref(&self, key: &str) -> Result<(), StoreError>;
    /// Remove one external account row (an `account.deleted` event from
    /// another device). The implicit `local` account is never touched.
    fn delete_account(&self, id: &str) -> Result<(), StoreError>;
    /// Mirror a remote plugin announcement (`plugin.installed` /
    /// `plugin.updated`) into the local store so the Settings → Plugins
    /// panel can surface "needed plugins" (DESIGN.md §20.8).
    fn upsert_remote_plugin(
        &self,
        id: &str,
        name: Option<&str>,
        version: &str,
        plugin_type: Option<&str>,
        source: Option<&str>,
        announced_by_device: &str,
    ) -> Result<(), StoreError>;
    /// Drop a remote plugin announcement (`plugin.uninstalled`).
    fn delete_remote_plugin(&self, id: &str) -> Result<(), StoreError>;
}

// ──────────────────────────────────── clock ────────────────────────────────

/// Injectable wall-clock. Real impls return `Utc::now()`; tests can freeze it.
/// Needed for the session-file-timestamp / `boot_at` invariants
/// (DESIGN-sync-engine.md §4).
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

// ────────────────────────────────── blob store ─────────────────────────────

#[derive(Debug, Error)]
pub enum BlobError {
    #[error("blob store error: {0}")]
    Backend(String),
}

/// One entry returned by [`SyncBlobStore::list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobEntry {
    /// Logical path relative to the blob root (e.g. `pending/<ts>_<dev>.jsonl`).
    pub path: String,
    pub size: u64,
}

/// The local sync working files: the pending event logs and the sound assets
/// (the *remote* logs/snapshot/meta belong to the [`sync_core::SyncAdapter`]).
/// Desktop: `tokio::fs` over the data dir; mobile: the app sandbox.
#[async_trait::async_trait]
pub trait SyncBlobStore: Send + Sync {
    /// Write `data` at `path`, creating parent directories as needed.
    async fn write(&self, path: &str, data: &[u8]) -> Result<(), BlobError>;
    /// Read the bytes at `path`.
    async fn read(&self, path: &str) -> Result<Vec<u8>, BlobError>;
    /// List entries under `prefix`.
    async fn list(&self, prefix: &str) -> Result<Vec<BlobEntry>, BlobError>;
    /// Delete a file (missing file is `Ok(())`).
    async fn delete(&self, path: &str) -> Result<(), BlobError>;
    /// Atomically rename (used by the writer's session rotation).
    async fn rename(&self, from: &str, to: &str) -> Result<(), BlobError>;
}

// ──────────────────────────────── progress reporter ────────────────────────

/// Status / conflict / log callbacks. Replaces the desktop's direct
/// `app.emit(...)`. Desktop: a Tauri emitter; mobile: an FFI callback to JS.
pub trait SyncProgressReporter: Send + Sync {
    /// Fired before and after each round; `report` is `Some` on completion.
    fn on_status_changed(&self, status: &SyncStatus, report: Option<&SyncRoundReport>);
    /// Fired when a round recorded new field-level conflicts.
    fn on_conflicts_detected(&self, count: usize);
    /// Fired when the sync-log audit trail changed (settings panel refresh).
    fn on_sync_log_updated(&self);
}

// ───────────────────────────────── conflicts ───────────────────────────────

/// Which row kind a field-level conflict belongs to (DESIGN.md §19.3).
/// One entry per synchronisable table that produces diff-style updates —
/// sections are full-row last-write-wins, so they never appear here.
/// Consumed by [`SyncStore::record_conflict`]. The desktop conflict
/// repository (and its `sync_conflicts` table) round-trips it via
/// [`ConflictKind::as_str`] / [`ConflictKind::from_str`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    Event,
    Task,
    TaskList,
    Calendar,
    ColorLabel,
}

impl ConflictKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ConflictKind::Event => "event",
            ConflictKind::Task => "task",
            ConflictKind::TaskList => "task_list",
            ConflictKind::Calendar => "calendar",
            ConflictKind::ColorLabel => "color_label",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "event" => Some(ConflictKind::Event),
            "task" => Some(ConflictKind::Task),
            "task_list" => Some(ConflictKind::TaskList),
            "calendar" => Some(ConflictKind::Calendar),
            "color_label" => Some(ConflictKind::ColorLabel),
            _ => None,
        }
    }
}

/// A synced row's clock (`sync_row_clock`, DESIGN-sync-snapshot-coverage.md):
/// an older change does not win over a newer one, even when it arrives later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowClock {
    /// The newest change the row has seen, of any kind.
    pub changed: DateTime<Utc>,
    /// The newest change that wrote the whole row — a create, a whole-row
    /// update or a delete. `None` while only field merges touched it.
    pub written: Option<DateTime<Utc>>,
    /// That newest whole-row write was a delete. A row gone without one —
    /// its list, calendar or parent task was deleted and took it along — is
    /// not deleted itself, and an edit moving it elsewhere still applies
    /// (review rounds 3 and 5 of #130).
    pub deleted: bool,
    /// Only seeded: a change this device had applied set it, on a row of
    /// unknown time ([`SyncStore::seed_row_clock`]). The row holds that
    /// change or a newer one, so the next catch-up holds an applied change
    /// here too; the first newer change taken on the row makes its time
    /// known (review round 5 of #130).
    pub seeded: bool,
}

/// How a change writes its row, for the row's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowWrite {
    /// A field merge: the change time only.
    Fields,
    /// The whole row: a create or a whole-row update.
    Whole,
    /// A delete.
    Delete,
}

impl RowWrite {
    /// How `event` writes its row.
    pub fn of(event: &sync_core::SyncEvent) -> Self {
        if event.is_delete() {
            RowWrite::Delete
        } else if event.merges_fields() {
            RowWrite::Fields
        } else {
            RowWrite::Whole
        }
    }
}

/// Insert-side shape for a field-level conflict — the values the applier
/// hands to [`SyncStore::record_conflict`] when it can't auto-merge a
/// field (DESIGN.md §19.3). Both value strings are JSON-encoded. The
/// stored/read shape (with `id`, `detected_at`, resolution columns) stays
/// desktop-side in the conflict repository.
#[derive(Debug, Clone)]
pub struct NewConflict {
    pub row_kind: ConflictKind,
    pub row_id: String,
    pub field: String,
    pub local_value: Option<String>,
    pub remote_value: Option<String>,
    pub remote_device_id: String,
    pub remote_timestamp: DateTime<Utc>,
}
