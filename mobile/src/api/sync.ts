// Mobile sync api-client — the on-device cross-device sync surface (a full
// desktop peer: the same sync-engine, over the statically-embedded sync
// adapters, credentials via the keychain bridge). JSON passthrough over the
// Host's sync methods, wire shapes identical to the desktop.

// Already in the native build — `expo` depends on it and autolinking picks it
// up — so declaring it in package.json makes the import legitimate without
// changing a byte of the binary. Used for one thing: `Constants.deviceName`,
// what the user called this phone in its own settings, offered as the starting
// point for its name in the sync device list.
import Constants from 'expo-constants';

import { notifyDataReload } from '../state/cacheObserver';
import { notifyDayMarkersChanged } from '../state/dayMarkersChanged';
import { withSyncActivity } from '../state/syncActivity';

/** Probe an SFTP server's SHA256 host-key fingerprint and classify it against
 *  the device's pin store (network). On `new`/`changed` show the §19.5 trust
 *  dialog, then {@link trustSftpHostKey}; on `unchanged` go on directly. */
export const previewSftpHostKey = async (
  host: string,
  port: number,
): Promise<HostKeyPreview> =>
  hostCall('preview_sftp_host_key', { host_name: host, port });

/** Pin a user-confirmed fingerprint for `hostPort` (first-use or key-change). */
export const trustSftpHostKey = (
  hostPort: string,
  fingerprint: string,
): Promise<void> => hostCall('trust_sftp_host_key', { host_port: hostPort, fingerprint });

/** Drop the pinned fingerprint for `hostPort` (the next connect re-prompts). */
export const forgetSftpHostKey = (hostPort: string): Promise<void> =>
  hostCall('forget_sftp_host_key', { host_port: hostPort });

/** Read the account this device syncs through, or `null`. */
export const getSyncAdapterSummary = async (): Promise<SyncTargetSummary | null> =>
  hostCall('get_sync_adapter_summary');

/** Point this device at an account it ALREADY has, and sync through it.
 *
 *  The sync settings' one verb. The account was added under Settings →
 *  Accounts (or arrived with a restored dataset), so nothing here carries a
 *  host, a path or a password — the row already holds them.
 *
 *  Probes the target and checks the dataset's compatibility + encryption before
 *  writing anything down, so a refusal leaves this device syncing exactly where
 *  it did. An account whose protocol pins host keys is refused until this
 *  device has confirmed the server's fingerprint —
 *  {@link previewSyncAccountHostKey} + {@link trustSftpHostKey} are the repair.
 *
 *  `passphrase` answers an `encryption_key_mismatch`: this device holds a key
 *  from an earlier setup that does not open the dataset. */
export const selectSyncAccount = (accountId: string, passphrase?: string): Promise<void> =>
  hostCall('select_sync_account', { account_id: accountId, passphrase });

/** What is on the target an account reaches, before it is chosen as the sync
 *  target: empty, or a dataset with its snapshot time and devices. Writes
 *  nothing; refuses as {@link selectSyncAccount} would. Mirrors the desktop
 *  `previewSyncAccount`. */
export const previewSyncAccount = async (accountId: string): Promise<SyncPreview> =>
  hostCall('preview_sync_account', { account_id: accountId });

/** The §19.5 probe for an account the user is about to sync through, which
 *  {@link selectSyncAccount} refused with `host_key_not_trusted`.
 *
 *  Takes an account id rather than a host and a port because the sync settings
 *  have neither: the row holds them, and WHICH of its fields they are is the
 *  adapter's own `host_key_pin` declaration.
 *
 *  Accepting commits through the same {@link trustSftpHostKey} as
 *  the connect form: one pin store keyed by `host:port`, so a fingerprint
 *  confirmed on either path is confirmed for both. */
export const previewSyncAccountHostKey = async (accountId: string): Promise<HostKeyPreview> =>
  hostCall('preview_sync_account_host_key', { account_id: accountId });

/** What this device has confirmed about an account's server, WITHOUT touching
 *  the network.
 *
 *  The probe above asks what the server is presenting now; this asks what the
 *  user already decided. That is what a screen offering to REVOKE the decision
 *  needs — asking the network for it would mean the trust cannot be withdrawn
 *  while the server is unreachable, which is exactly when withdrawing it
 *  matters.
 *
 *  `null` when the account's adapter pins no host keys. A `host_port` of `null`
 *  inside a value means the row does not say which server — a different thing,
 *  with a different repair. */
export const syncAccountHostKeyPin = async (
  accountId: string,
): Promise<HostKeyPinInfo | null> =>
  hostCall('sync_account_host_key_pin', { account_id: accountId });

/** Disconnect the configured sync target: stops syncing on this device. A
 *  sync-only account goes with its credentials and its device-local half;
 *  the built-in store keeps its row and its folder, and an account that
 *  also holds calendars stays as it is. The dataset's end-to-end encryption
 *  key is kept — it belongs to the dataset, not to the target. */
export const disconnectSync = (): Promise<void> => hostCall('disconnect_sync');

/** The current engine status (no round). */
export const syncStatus = async (): Promise<SyncStatus> =>
  hostCall('get_sync_status');

/** Run one sync round (push + fetch + apply); rejects "not configured" until a
 *  target is set. `trigger` (default `'manual'`) tags the round in the log. */
export const syncNow = async (
  trigger: SyncTrigger = 'manual',
): Promise<SyncRoundReport> => {
  // withSyncActivity surfaces "uploading" on the status indicator for the
  // round's duration (the 30s status poll can't catch the in-flight window).
  const report = await withSyncActivity(
    async () => hostCall('sync_now', { trigger }),
  );
  // A round applies a peer's changes straight to the local store — that path
  // doesn't go through the Host's external onCacheUpdated push, so nudge the open
  // screens to reload, else the data only shows after a restart.
  if (report.applied > 0) notifyDataReload();
  // Day markers ride their own signal rather than `notifyDataReload`'s three
  // categories: nothing in the calendar/tasks/contacts reload path re-reads
  // them, so without this a day ticked on the desktop stayed invisible here
  // until the app was restarted.
  if (report.day_markers_touched === true) notifyDayMarkersChanged();
  return report;
};

/** Push local pending logs without fetching (call on app background). `trigger`
 *  (default `'kick'`) tags the round in the log. */
export const pushNow = (trigger: SyncTrigger = 'kick'): Promise<number> =>
  hostCall('push_now', { trigger });

// ── Sync log (Protokoll) ──
// Every sync round records a row (mobile has no scheduler, so sync_now/push_now
// self-record). The viewer lists recent rounds; clearing scrubs the history.

/** Recent sync-log rows (newest first), capped at `limit` (default 100). */
export const listSyncLog = async (limit = 100): Promise<SyncLogEntry[]> =>
  hostCall('list_sync_log_entries', { limit });

/** Clear the sync-log history. */
export const clearSyncLog = (): Promise<void> => hostCall('clear_sync_log');

/** Run a compaction round now: snapshot the local state + GC log files older
 *  than the new horizon. Rejects when no sync target is configured. Compaction
 *  also runs automatically at the §19.10 thresholds; this is the manual
 *  override. The outcome is also recorded in the sync log. */
export const compactNow = async (): Promise<CompactionReport> =>
  hostCall('compact_now');

// ── External cache (SWR) controls ──
// External reads already serve stale-while-revalidate + self-warm on a
// cold/stale read; these are the explicit controls (the desktop's cache surface):
// a manual "refresh now", a "last updated" status, and an on-foreground warm.

/** The external-cache warm-pass status, generated from host-core
 *  (`cache::CacheRefreshStatus`). `outcome` rides only the status that ends a
 *  run of passes. */
import {
  hostCall,
  type AccountRefreshErrors,
  type CacheRefreshStatus,
  type CompactionReport,
  type ConflictRecord,
  type DeviceSummary,
  type FormValues,
  type HostKeyPinInfo,
  type HostKeyPreview,
  type OnboardingReport,
  type ResolutionChoice,
  type Rewritten,
  type SyncLogEntry,
  type SyncPreview,
  type SyncRoundReport,
  type SyncStatus,
  type SyncTargetSummary,
  type SyncTrigger,
} from '@aperio/shared';

export type {
  AccountRefreshErrors,
  CacheRefreshStatus,
  CompactionReport,
  ConflictRecord,
  ContainerRefreshError,
  DeviceSummary,
  HostKeyPinInfo,
  HostKeyPreview,
  OnboardingReport,
  ResolutionChoice,
  SyncLogEntry,
  SyncPreview,
  SyncRoundReport,
  SyncStatus,
  SyncTargetSummary,
  SyncTrigger,
} from '@aperio/shared';

/** Kick an immediate warm pass over every external account's containers (the
 *  manual "refresh now"). Fire-and-forget — poll {@link cacheRefreshStatus} for
 *  completion, or refocus the view to pick up the warmed data. */
export const refreshExternalCache = (): Promise<void> =>
  hostCall('refresh_external_cache');

/** {@link refreshExternalCache} after a change of one account (added, edited,
 *  signed in again): forced for that account only, an automatic round for the
 *  others (decision 271). */
export const refreshAccountCache = (accountId: string): Promise<void> =>
  hostCall('refresh_account_cache', { account_id: accountId });

/** {@link refreshAccountCache} for several accounts in one pass, so the others
 *  are asked once, not once per account. */
export const refreshAccountsCache = (accountIds: readonly string[]): Promise<void> =>
  hostCall('refresh_accounts_cache', { account_ids: accountIds });

/** The OS background round's warm pass: automatic, so un-forced — a busy
 *  provider or a blip needs a second round before it warns (decision 271) —
 *  and queued, so it is not lost while another pass runs. */
export const refreshExternalCacheInBackground = (): Promise<void> =>
  hostCall('refresh_external_cache_in_background');

/** The external-cache warm status — drives a "refreshing…" spinner + a "last
 *  updated" line. */
export const cacheRefreshStatus = async (): Promise<CacheRefreshStatus> =>
  hostCall('get_cache_refresh_status');

/** The per-account refresh-error surface, generated from host-core
 *  (`cache::AccountRefreshErrors`). */

/** Every account's currently-failing containers. Empty = all healthy. */
export const refreshErrors = async (): Promise<AccountRefreshErrors[]> =>
  hostCall('get_refresh_errors');

/** Warm the external cache at launch, the read-only contact directories
 *  included. Fire-and-forget. */
export const warmCacheOnForeground = (): Promise<void> =>
  hostCall('warm_cache_on_foreground');

/** Warm the external cache on the refresh interval's schedule (the foreground
 *  timer, a return to the foreground): the read-only contact directories only
 *  when the user asked for them (`contacts.includeReadOnlyOnSync`). */
export const warmCacheOnInterval = (): Promise<void> =>
  hostCall('warm_cache_on_interval');

// ── Sync conflicts ──
// Field-level conflicts the applier recorded (a field edited differently on two
// devices). The values are JSON-encoded scalars — decode with JSON.parse for
// display. Resolution is per-device bookkeeping + (take_remote) a local write.

/** Count of unresolved conflicts (the entry-point badge). */
export const syncConflictCount = (): Promise<number> => hostCall('get_sync_conflicts_count');

/** Resume a device flagged stale (`status.stale_device_since` set): re-onboard
 *  from the configured target + clear the stale flag. Returns the
 *  OnboardingReport; rejects when no target is configured. */
export const resumeStaleDevice = async (): Promise<OnboardingReport> => {
  const report = await withSyncActivity(
    async () => hostCall('resume_stale_device'),
  );
  if ((report.applied ?? 0) > 0) {
    notifyDataReload();
    // A join/resume applies a whole SNAPSHOT, which carries the day-marker
    // vocabulary and every logged day — there is no per-event flag to read
    // on this path, and a snapshot that applied anything applied those too.
    notifyDayMarkersChanged();
  }
  return report;
};

/** Every unresolved conflict. */
export const listSyncConflicts = async (): Promise<ConflictRecord[]> =>
  hostCall('list_sync_conflicts');

/** Apply a resolution. `take_remote` writes the remote value + emits an update
 *  SyncEvent (carried out on the next push/round). */
export const resolveSyncConflict = (
  id: number,
  choice: ResolutionChoice,
): Promise<void> => hostCall('resolve_sync_conflict', { id, choice });

/** Enable end-to-end encryption (§19.7) on the configured sync target: mint a
 *  fresh passphrase-protected key, write the encrypted dataset, and encrypt
 *  every subsequent round. The key is device-local (never synced). Irreversible
 *  without the passphrase — losing it means losing the data. */
export const enableSyncEncryption = async (passphrase: string): Promise<void> => {
  await hostCall('enable_sync_encryption', { new_passphrase: passphrase });
};

/** Adopt encryption a PEER turned on (§19.7): when a sync round fails because
 *  another device enabled E2E (status `last_error_code === 'encryption_required'`),
 *  call this with the dataset passphrase to derive the key, switch this device to
 *  encrypted mode, and unblock syncing. Mirrors the desktop `adopt_remote_encryption`. */
export const adoptRemoteEncryption = async (passphrase: string): Promise<void> => {
  await hostCall('adopt_remote_encryption', { passphrase });
};

/** Disable E2E on the configured (encrypted) target: verify the passphrase, then
 *  rewrite every log + snapshot as plaintext (stripping account secrets), flip
 *  the dataset metadata to plaintext, and drop this device's key. Irreversible
 *  for the cluster — every OTHER device must re-onboard afterwards. */
export const disableSyncEncryption = async (
  passphrase: string,
): Promise<Rewritten> =>
  hostCall('disable_sync_encryption', { current_passphrase: passphrase });

/** Rotate the E2E passphrase on the configured (encrypted) target: verify the
 *  current passphrase, re-wrap the SAME data key under a fresh new-passphrase
 *  key, and push the updated dataset metadata. The data itself is untouched —
 *  devices already syncing keep working; only devices that JOIN from here on
 *  need the new passphrase. Rejects when the target isn't encrypted. */
export const changeSyncPassphrase = async (
  oldPassphrase: string,
  newPassphrase: string,
): Promise<void> => {
  await hostCall('change_sync_passphrase', {
    old_passphrase: oldPassphrase,
    new_passphrase: newPassphrase,
  });
};

/** What this device calls itself, plus what it would suggest calling itself.
 *
 *  The core always answers `suggested: null` — a phone's own name is an OS
 *  question and the Rust side deliberately does not ask it. {@link
 *  syncDeviceName} fills the suggestion in from `expo-constants`. */
export interface DeviceNameInfo {
  configured: string | null;
  suggested: string | null;
}

/** This device's published name, with the phone's own name as a suggestion.
 *
 *  `Constants.deviceName` is what the user called their phone in its own
 *  settings ("Tonis iPhone"), which is a far better starting point than a hex
 *  id — and it is only a SUGGESTION: nothing is stored until the user saves. */
export const syncDeviceName = async (): Promise<DeviceNameInfo> => {
  const info = await hostCall('sync_device_name');
  const suggested = Constants.deviceName?.trim();
  return { ...info, suggested: suggested ? suggested : null };
};

/** Rename this device; a blank name clears it. Reaches the other devices on
 *  the next sync round, when the heartbeat notices the difference. */
export const setSyncDeviceName = (name: string): Promise<void> =>
  hostCall('set_sync_device_name', { name });

/** Every device registered on the dataset this one syncs through. Rejects
 *  with `unsupported` when this device syncs nowhere. */
export const listSyncDevices = async (): Promise<DeviceSummary[]> =>
  hostCall('list_sync_devices');

/** Drop a device's registry entry.
 *
 *  Not a revocation: it removes the claim that the device still participates,
 *  which is what lets the compactor collect logs nobody will read. The device's
 *  log files stay, and one that still runs re-registers on its next round.
 *  Rejects for this device's own id. */
export const forgetSyncDevice = (deviceId: string): Promise<void> =>
  hostCall('forget_sync_device', { device_id: deviceId });

// ── Onboarding (§19.11), asked with the shared schema form's values ──
//
// These take the adapter kind plus the form's own values and commit to an
// ACCOUNT ROW plus this device's pointer at it: preview, then join or start
// fresh.

/** Probe a target described by the schema form's values, WITHOUT committing:
 *  returns Empty (fresh) or Existing (a dataset is already present).
 *  Side-effect-free — join when `kind` is existing (asking for the passphrase
 *  first when `e2e_enabled`), start fresh when it is empty. Rejects with the
 *  `host_key_not_trusted` code for a server whose fingerprint this device has
 *  not confirmed; the caller answers that with the fingerprint probe and the
 *  trust gesture rather than with a message. */
export const previewSyncTargetValues = async (
  adapter_kind: string,
  values: FormValues,
): Promise<SyncPreview> =>
  hostCall('preview_sync_target_values', { kind: adapter_kind, values });

/** Join the EXISTING dataset on a target described by the form's values. Pass
 *  `passphrase` when the preview said `e2e_enabled` — it is how this device
 *  derives the key, and there is no other way in. */
export const acceptRemoteDatasetValues = async (
  adapter_kind: string,
  values: FormValues,
  deviceName: string | null,
  passphrase: string | null,
): Promise<OnboardingReport> => {
  const report = await withSyncActivity(
    async () =>
      hostCall('accept_remote_dataset_values', {
        kind: adapter_kind,
        values,
        device_name: deviceName,
        passphrase,
      }),
  );
  // Joining applied the peer dataset to the local store; reload the open screens
  // so it shows without a restart.
  if ((report.applied ?? 0) > 0) {
    notifyDataReload();
    // A join/resume applies a whole SNAPSHOT, which carries the day-marker
    // vocabulary and every logged day — there is no per-event flag to read
    // on this path, and a snapshot that applied anything applied those too.
    notifyDayMarkersChanged();
  }
  return report;
};

/** Start a FRESH dataset on a target described by the form's values: overwrite
 *  its meta.json so it names only this device, minting E2E from `passphrase`
 *  when one is given (null/blank = plaintext). The unified Connect button uses
 *  it to INITIALISE an empty target. */
export const adoptLocalDatasetValues = async (
  adapter_kind: string,
  values: FormValues,
  deviceName: string | null,
  passphrase: string | null = null,
): Promise<OnboardingReport> =>
  withSyncActivity(
    async () =>
      hostCall('adopt_local_dataset_values', {
        kind: adapter_kind,
        values,
        device_name: deviceName,
        passphrase,
      }),
  );
