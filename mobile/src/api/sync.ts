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

import CalFfi from '../../modules/cal-ffi';
import { notifyDataReload } from '../state/cacheObserver';
import { notifyDayMarkersChanged } from '../state/dayMarkersChanged';
import { withSyncActivity } from '../state/syncActivity';

/** The active sync target. Mirrors the desktop `SyncAdapterConfig` enum; the
 *  password-only network kinds (webdav, ftp) + the OAuth kinds (dropbox,
 *  googledrive) join the local-filesystem kind. SFTP (host-key trust flow)
 *  follows. `password` is optional on re-edit: omit/empty to reuse the stored
 *  secret. The OAuth kinds require a prior {@link completeSyncOauth} (the refresh
 *  token is read from the keychain at configure time). */
export type SyncAdapterConfig =
  | { kind: 'local'; path: string }
  | { kind: 'webdav'; url: string; user: string; password?: string }
  | {
      kind: 'ftp';
      host: string;
      port?: number;
      user: string;
      path?: string;
      /** TLS handshake timing: `'explicit'` (default), `'implicit'`, `'plain'`. */
      mode?: 'explicit' | 'implicit' | 'plain';
      password?: string;
    }
  | { kind: 'dropbox'; client_id: string; client_secret?: string; path?: string }
  | {
      kind: 'googledrive';
      client_id: string;
      client_secret: string;
      folder_name?: string;
    }
  | {
      kind: 'sftp';
      host: string;
      port?: number;
      user: string;
      path: string;
      /** `'password'` (default) or `'key'` (SSH private key). */
      auth_method?: 'password' | 'key';
      /** password-auth: omit/empty to reuse the stored secret. */
      password?: string;
      /** key-auth: path to the private key file on the device. */
      key_path?: string;
      /** key-auth: the key's passphrase; omit/empty to reuse the stored one. */
      key_passphrase?: string;
    };

/** §19.5 host-key preview: the freshly-probed SFTP fingerprint + how it relates
 *  to the device's pin store. The UI shows the trust dialog per `status`. */
export interface HostKeyPreview {
  host_port: string;
  fingerprint: string;
  status:
    | { kind: 'new' }
    | { kind: 'unchanged' }
    | { kind: 'changed'; stored: string };
}

/** Probe an SFTP server's SHA256 host-key fingerprint and classify it against
 *  the device's pin store (network). On `new`/`changed` show the §19.5 trust
 *  dialog, then {@link trustSftpHostKey}; on `unchanged` configure directly. */
export const previewSftpHostKey = async (
  host: string,
  port: number,
): Promise<HostKeyPreview> =>
  JSON.parse(
    await CalFfi.previewSftpHostKeyJson(JSON.stringify({ host, port })),
  ) as HostKeyPreview;

/** Pin a user-confirmed fingerprint for `hostPort` (first-use or key-change). */
export const trustSftpHostKey = (
  hostPort: string,
  fingerprint: string,
): Promise<void> => CalFfi.trustSftpHostKey(hostPort, fingerprint);

/** Drop the pinned fingerprint for `hostPort` (the next connect re-prompts). */
export const forgetSftpHostKey = (hostPort: string): Promise<void> =>
  CalFfi.forgetSftpHostKey(hostPort);

/** The pinned fingerprint for `hostPort`, or null. No network. */
export const pinnedSftpHostKey = (hostPort: string): Promise<string | null> =>
  CalFfi.pinnedSftpHostKey(hostPort);

/** Read-only engine state (the desktop `SyncStatus` shape). */
export interface SyncStatus {
  configured: boolean;
  in_flight: boolean;
  last_synced_at: string | null;
  interval_minutes: number;
  e2e_enabled: boolean;
  schema_too_old: boolean;
  min_app_version_required: string | null;
  sustained_failure: boolean;
  stale_device_since: string | null;
  /** The latched error code from the last failed round (the desktop
   *  `last_error_code`). `'encryption_required'` means a peer turned on E2E and
   *  this device must {@link adoptRemoteEncryption} with the passphrase. */
  last_error_code: string | null;
}

/** Outcome of one sync round (the desktop `SyncRoundReport` shape). */
export interface SyncRoundReport {
  pushed_logs: number;
  fetched_logs: number;
  applied: number;
  skipped_own: number;
  skipped_already_applied: number;
  skipped_unsupported: number;
  /** Older than their row's clock: a newer change already won. */
  skipped_older: number;
  apply_failures: number;
  push_failures: number;
  fetch_failures: number;
  conflicts: number;
  /** Whether the round carried a day marker or a day's log. Optional so a
   *  report minted by an older core still parses. */
  day_markers_touched?: boolean;
}

/** Set the active sync target (persists + probes the connection). */
export const configureSyncAdapter = (config: SyncAdapterConfig): Promise<void> =>
  CalFfi.configureSyncAdapterJson(JSON.stringify(config));

/** A non-secret summary of the configured sync target (kind + a human detail
 *  string), for the "connected" card. `null` when nothing is configured. */
export interface SyncAdapterSummary {
  kind: string;
  detail: string;
  /** The account row this device syncs through. `null` on a device still
   *  reading the legacy `sync.adapter.*` preferences. The sync settings mark
   *  the chosen row in their account list by ID rather than by name — two
   *  accounts may carry the same display name. */
  account_id: string | null;
}

/** Read the configured target's non-secret summary (kind + detail), or `null`. */
export const getSyncAdapterSummary = async (): Promise<SyncAdapterSummary | null> =>
  JSON.parse(await CalFfi.getSyncAdapterSummaryJson()) as SyncAdapterSummary | null;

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
 *  {@link previewSyncAccountHostKey} + {@link trustSftpHostKey} are the repair. */
export const selectSyncAccount = (accountId: string): Promise<void> =>
  CalFfi.selectSyncAccount(accountId);

/** What is on the target an account reaches, before it is chosen as the sync
 *  target: empty, or a dataset with its snapshot time and devices. Writes
 *  nothing; refuses as {@link selectSyncAccount} would. Mirrors the desktop
 *  `previewSyncAccount`. */
export const previewSyncAccount = async (accountId: string): Promise<SyncPreview> =>
  JSON.parse(await CalFfi.previewSyncAccountJson(accountId)) as SyncPreview;

/** The §19.5 probe for an account the user is about to sync through, for when
 *  {@link selectSyncAccount} refused.
 *
 *  Takes an account id rather than a host and a port because the sync settings
 *  have neither: the row holds them, and WHICH of its fields they are is the
 *  adapter's own `host_key_pin` declaration.
 *
 *  Resolves `null` — without touching the network — for an account whose
 *  adapter pins no host key, which is the answer to "did the refusal even have
 *  this shape". Accepting commits through the same {@link trustSftpHostKey} as
 *  the connect form: one pin store keyed by `host:port`, so a fingerprint
 *  confirmed on either path is confirmed for both. */
export const previewSyncAccountHostKey = async (
  accountId: string,
): Promise<HostKeyPreview | null> =>
  JSON.parse(
    await CalFfi.previewSyncAccountHostKeyJson(accountId),
  ) as HostKeyPreview | null;

/** One account's host-key pin, as this device holds it. */
export interface HostKeyPinInfo {
  /** The host the row names, empty when it names none. */
  host: string;
  /** The port as text — a number in newer rows, a string in older ones. */
  port: string;
  /** The `host:port` the pin is keyed by, `null` when the row does not say. */
  host_port: string | null;
  /** The confirmed fingerprint, `null` when this device has confirmed none. */
  fingerprint: string | null;
}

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
  JSON.parse(
    await CalFfi.syncAccountHostKeyPinJson(accountId),
  ) as HostKeyPinInfo | null;

/** Disconnect the configured sync target: stops syncing on this device AND
 *  removes the account row it synced through, with its credentials and its
 *  device-local half. The dataset's end-to-end encryption key is kept — it
 *  belongs to the dataset, not to the target. Reconnecting means adding the
 *  account again under Settings → Accounts. */
export const disconnectSync = (): Promise<void> => CalFfi.disconnectSync();

/** The current engine status (no round). */
export const syncStatus = async (): Promise<SyncStatus> =>
  JSON.parse(await CalFfi.syncStatusJson()) as SyncStatus;

/** What kicked off a sync round — recorded in the sync log (the desktop
 *  `SyncTrigger`). Mobile has no scheduler, so the caller tags the context:
 *  `'manual'` (the Settings button), `'app_start'`/`'periodic'` (launch /
 *  foreground full rounds), `'background'` (an OS background-sync round),
 *  `'kick'` (debounced push after a mutation), `'app_exit'` (the background
 *  flush). */
export type SyncTrigger =
  | 'manual'
  | 'app_start'
  | 'periodic'
  | 'background'
  | 'kick'
  | 'app_exit';

/** Run one sync round (push + fetch + apply); rejects "not configured" until a
 *  target is set. `trigger` (default `'manual'`) tags the round in the log. */
export const syncNow = async (
  trigger: SyncTrigger = 'manual',
): Promise<SyncRoundReport> => {
  // withSyncActivity surfaces "uploading" on the status indicator for the
  // round's duration (the 30s status poll can't catch the in-flight window).
  const report = await withSyncActivity(
    async () => JSON.parse(await CalFfi.syncNowJson(trigger)) as SyncRoundReport,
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
  CalFfi.pushNow(trigger);

// ── Sync log (Protokoll) ──
// Every sync round records a row (mobile has no scheduler, so sync_now/push_now
// self-record). The viewer lists recent rounds; clearing scrubs the history.

/** One recorded sync round (the desktop `SyncLogEntry` shape). Success rows
 *  carry the counters; a failed row carries `error` instead. */
export interface SyncLogEntry {
  id: number;
  recorded_at: string;
  trigger: string;
  success: boolean;
  pushed_logs: number | null;
  fetched_logs: number | null;
  applied: number | null;
  conflicts: number | null;
  duration_ms: number | null;
  error: string | null;
}

/** Recent sync-log rows (newest first), capped at `limit` (default 100). */
export const listSyncLog = async (limit = 100): Promise<SyncLogEntry[]> =>
  JSON.parse(await CalFfi.listSyncLogJson(limit)) as SyncLogEntry[];

/** Clear the sync-log history. */
export const clearSyncLog = (): Promise<void> => CalFfi.clearSyncLog();

/** Outcome of a compaction round (§19.10) — the counters the UI renders. */
export interface CompactionReport {
  snapshot_timestamp: string | null;
  deleted_logs: number;
  failed_deletes: number;
  stale_devices: number;
  snapshot_rows: number;
  snapshot_settings: number;
  /** Whether the snapshot names the events it holds. */
  snapshot_coverage: boolean;
  /** Devices (names, else ids) that have not caught up yet: no log file was
   *  deleted while they still need them. */
  gc_waiting_for: string[];
}

/** Run a compaction round now: snapshot the local state + GC log files older
 *  than the new horizon. Rejects when no sync target is configured. Compaction
 *  also runs automatically at the §19.10 thresholds; this is the manual
 *  override. The outcome is also recorded in the sync log. */
export const compactNow = async (): Promise<CompactionReport> =>
  JSON.parse(await CalFfi.compactNowJson()) as CompactionReport;

// ── External cache (SWR) controls ──
// External reads already serve stale-while-revalidate + self-warm on a
// cold/stale read; these are the explicit controls (the desktop's cache surface):
// a manual "refresh now", a "last updated" status, and an on-foreground warm.

/** The external-cache warm-pass status, generated from host-core
 *  (`cache::CacheRefreshStatus`). `outcome` rides only the status that ends a
 *  run of passes. */
export type { CacheRefreshStatus } from '@aperio/shared';
import type { CacheRefreshStatus, AccountRefreshErrors } from '@aperio/shared';

/** Kick an immediate warm pass over every external account's containers (the
 *  manual "refresh now"). Fire-and-forget — poll {@link cacheRefreshStatus} for
 *  completion, or refocus the view to pick up the warmed data. */
export const refreshExternalCache = (): Promise<void> =>
  CalFfi.refreshExternalCache();

/** {@link refreshExternalCache} after a change of one account (added, edited,
 *  signed in again): forced for that account only, an automatic round for the
 *  others (decision 271). */
export const refreshAccountCache = (accountId: string): Promise<void> =>
  CalFfi.refreshAccountCache(accountId);

/** The OS background round's warm pass: automatic, so un-forced — a busy
 *  provider or a blip needs a second round before it warns (decision 271) —
 *  and queued, so it is not lost while another pass runs. */
export const refreshExternalCacheInBackground = (): Promise<void> =>
  CalFfi.refreshExternalCacheInBackground();

/** The external-cache warm status — drives a "refreshing…" spinner + a "last
 *  updated" line. */
export const cacheRefreshStatus = async (): Promise<CacheRefreshStatus> =>
  JSON.parse(await CalFfi.getCacheRefreshStatusJson()) as CacheRefreshStatus;

/** The per-account refresh-error surface, generated from host-core
 *  (`cache::AccountRefreshErrors`). */
export type { AccountRefreshErrors, ContainerRefreshError } from '@aperio/shared';

/** Every account's currently-failing containers. Empty = all healthy. */
export const refreshErrors = async (): Promise<AccountRefreshErrors[]> =>
  JSON.parse(await CalFfi.refreshErrorsJson()) as AccountRefreshErrors[];

/** Warm the external cache at launch, the read-only contact directories
 *  included. Fire-and-forget. */
export const warmCacheOnForeground = (): Promise<void> =>
  CalFfi.warmCacheOnForeground();

/** Warm the external cache on the refresh interval's schedule (the foreground
 *  timer, a return to the foreground): the read-only contact directories only
 *  when the user asked for them (`contacts.includeReadOnlyOnSync`). */
export const warmCacheOnInterval = (): Promise<void> =>
  CalFfi.warmCacheOnInterval();

// ── Sync conflicts ──
// Field-level conflicts the applier recorded (a field edited differently on two
// devices). The values are JSON-encoded scalars — decode with JSON.parse for
// display. Resolution is per-device bookkeeping + (take_remote) a local write.

export type SyncResolutionChoice = 'keep_local' | 'take_remote' | 'save_both';

export interface SyncConflict {
  id: number;
  detected_at: string;
  row_kind: 'event' | 'task' | 'task_list' | 'calendar' | 'color_label';
  row_id: string;
  field: string;
  local_value: string | null;
  remote_value: string | null;
  remote_device_id: string;
  remote_timestamp: string;
  resolved: boolean;
  resolution: SyncResolutionChoice | null;
  resolved_at: string | null;
}

/** Count of unresolved conflicts (the entry-point badge). */
export const syncConflictCount = (): Promise<number> => CalFfi.syncConflictCount();

/** Resume a device flagged stale (`status.stale_device_since` set): re-onboard
 *  from the configured target + clear the stale flag. Returns the
 *  OnboardingReport; rejects when no target is configured. */
export const resumeStaleDevice = async (): Promise<OnboardingReport> => {
  const report = await withSyncActivity(
    async () => JSON.parse(await CalFfi.resumeStaleDeviceJson()) as OnboardingReport,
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
export const listSyncConflicts = async (): Promise<SyncConflict[]> =>
  JSON.parse(await CalFfi.listSyncConflictsJson()) as SyncConflict[];

/** Apply a resolution. `take_remote` writes the remote value + emits an update
 *  SyncEvent (carried out on the next push/round); `save_both` rejects. */
export const resolveSyncConflict = (
  id: number,
  choice: SyncResolutionChoice,
): Promise<void> => CalFfi.resolveSyncConflict(id, choice);

/** Enable end-to-end encryption (§19.7) on the configured sync target: mint a
 *  fresh passphrase-protected key, write the encrypted dataset, and encrypt
 *  every subsequent round. The key is device-local (never synced). Irreversible
 *  without the passphrase — losing it means losing the data. */
export const enableSyncEncryption = async (passphrase: string): Promise<void> => {
  await CalFfi.enableSyncEncryptionJson(passphrase);
};

/** Adopt encryption a PEER turned on (§19.7): when a sync round fails because
 *  another device enabled E2E (status `last_error_code === 'encryption_required'`),
 *  call this with the dataset passphrase to derive the key, switch this device to
 *  encrypted mode, and unblock syncing. Mirrors the desktop `adopt_remote_encryption`. */
export const adoptRemoteEncryption = async (passphrase: string): Promise<void> => {
  await CalFfi.adoptRemoteEncryptionJson(passphrase);
};

/** Counters from {@link disableSyncEncryption} (the desktop `DisableE2eReport`):
 *  how much of the dataset was rewritten as plaintext. */
export interface DisableE2eReport {
  logs_rewritten: number;
  snapshot_rewritten: boolean;
}

/** Disable E2E on the configured (encrypted) target: verify the passphrase, then
 *  rewrite every log + snapshot as plaintext (stripping account secrets), flip
 *  the dataset metadata to plaintext, and drop this device's key. Irreversible
 *  for the cluster — every OTHER device must re-onboard afterwards. */
export const disableSyncEncryption = async (
  passphrase: string,
): Promise<DisableE2eReport> =>
  JSON.parse(
    await CalFfi.disableSyncEncryptionJson(passphrase),
  ) as DisableE2eReport;

/** Rotate the E2E passphrase on the configured (encrypted) target: verify the
 *  current passphrase, re-wrap the SAME data key under a fresh new-passphrase
 *  key, and push the updated dataset metadata. The data itself is untouched —
 *  devices already syncing keep working; only devices that JOIN from here on
 *  need the new passphrase. Rejects when the target isn't encrypted. */
export const changeSyncPassphrase = async (
  oldPassphrase: string,
  newPassphrase: string,
): Promise<void> => {
  await CalFfi.changeSyncPassphraseJson(oldPassphrase, newPassphrase);
};

/** One device row in an Existing {@link SyncPreview} (the desktop
 *  `DeviceSummary`). */
export interface SyncDeviceSummary {
  id: string;
  name: string | null;
  /** The device's CONTENT horizon — the newest log it holds. NOT when it was
   *  last here: on a quiet dataset this does not move however often the device
   *  syncs. Use {@link last_seen} for that. */
  last_seen_log: string;
  /** When the device last completed a round, or `null` on a dataset whose
   *  registry predates the field. `null` means unknown, never a very old
   *  date. */
  last_seen: string | null;
  app_version: string;
  stale: boolean;
  is_this_device: boolean;
}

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
  const info = JSON.parse(await CalFfi.syncDeviceNameJson()) as DeviceNameInfo;
  const suggested = Constants.deviceName?.trim();
  return { ...info, suggested: suggested ? suggested : null };
};

/** Rename this device; a blank name clears it. Reaches the other devices on
 *  the next sync round, when the heartbeat notices the difference. */
export const setSyncDeviceName = (name: string): Promise<void> =>
  CalFfi.setSyncDeviceName(name);

/** Every device registered on the dataset this one syncs through. Rejects
 *  with `unsupported` when this device syncs nowhere. */
export const listSyncDevices = async (): Promise<SyncDeviceSummary[]> =>
  JSON.parse(await CalFfi.listSyncDevicesJson()) as SyncDeviceSummary[];

/** Drop a device's registry entry.
 *
 *  Not a revocation: it removes the claim that the device still participates,
 *  which is what lets the compactor collect logs nobody will read. The device's
 *  log files stay, and one that still runs re-registers on its next round.
 *  Rejects for this device's own id. */
export const forgetSyncDevice = (deviceId: string): Promise<void> =>
  CalFfi.forgetSyncDevice(deviceId);

/** How the running build relates to a dataset's version requirements (the
 *  desktop `Compatibility`). Anything but `ok` gates the join. */
export type SyncCompatibility =
  | { kind: 'ok' }
  | { kind: 'app_too_old'; required: string; running: string }
  | { kind: 'schema_ahead'; remote: number; local: number };

/** Outcome of probing a target ({@link previewSyncTarget}) — the desktop
 *  `SyncPreview`. `empty` = you're the first device (offer "start fresh");
 *  `existing` = a dataset is already there (offer "join" — pass the passphrase
 *  when `e2e_enabled`). */
export type SyncPreview =
  | { kind: 'empty' }
  | {
      kind: 'existing';
      schema_version: number;
      min_app_version: string;
      snapshot_timestamp: string | null;
      e2e_enabled: boolean;
      devices: SyncDeviceSummary[];
      compatibility: SyncCompatibility;
    };

/** Outcome of joining a dataset ({@link acceptRemoteDataset}) — the desktop
 *  `OnboardingReport` (no push counts; onboarding adopts, never pushes). */
export interface OnboardingReport {
  fetched_logs: number;
  applied: number;
  skipped_already_applied: number;
  skipped_unsupported: number;
  apply_failures: number;
  remote_was_empty: boolean;
  device_count: number;
}

/** Probe a target WITHOUT committing: returns Empty (fresh) or Existing (a
 *  dataset is already present). Side-effect-free — render the join-vs-overwrite
 *  choice from `kind`, and require a passphrase before joining when
 *  `e2e_enabled`. */
export const previewSyncTarget = async (
  config: SyncAdapterConfig,
): Promise<SyncPreview> =>
  JSON.parse(
    await CalFfi.previewSyncTargetJson(JSON.stringify(config)),
  ) as SyncPreview;

/** Join an EXISTING dataset: pull + apply its snapshot + logs, register this
 *  device, then activate + persist the target. Pass `passphrase` when the
 *  dataset is end-to-end encrypted — it's how this device derives the key (a
 *  fresh device can't read an encrypted target any other way). */
export const acceptRemoteDataset = async (
  config: SyncAdapterConfig,
  deviceName: string | null,
  passphrase: string | null,
): Promise<OnboardingReport> => {
  const report = await withSyncActivity(
    async () =>
      JSON.parse(
        await CalFfi.acceptRemoteDatasetJson(
          JSON.stringify(config),
          deviceName,
          passphrase,
        ),
      ) as OnboardingReport,
  );
  // Joining pulls + applies the peer dataset to the local store; reload the open
  // screens so it shows without a restart.
  if ((report.applied ?? 0) > 0) {
    notifyDataReload();
    // A join/resume applies a whole SNAPSHOT, which carries the day-marker
    // vocabulary and every logged day — there is no per-event flag to read
    // on this path, and a snapshot that applied anything applied those too.
    notifyDayMarkersChanged();
  }
  return report;
};

/** "Start fresh" (§19.11): overwrite the target's meta.json so it names ONLY
 *  this device, optionally enabling end-to-end encryption from `passphrase`
 *  (null/blank = a plaintext fresh dataset — the key is minted at creation when
 *  a passphrase is given), then activate + persist. The unified Connect button
 *  uses it to INITIALISE an empty target; the destructive "overwrite" action
 *  (behind a confirm) uses it on an existing target with `passphrase = null`. */
export const adoptLocalDataset = async (
  config: SyncAdapterConfig,
  deviceName: string | null,
  passphrase: string | null = null,
): Promise<OnboardingReport> =>
  withSyncActivity(
    async () =>
      JSON.parse(
        await CalFfi.adoptLocalDatasetJson(
          JSON.stringify(config),
          deviceName,
          passphrase,
        ),
      ) as OnboardingReport,
  );

// ── The same three, asked with the shared schema form's values (§19.11 on the
// unified path) ──
//
// The typed twins above take a `SyncAdapterConfig` and commit to `sync.adapter.*`
// preferences; these take the adapter kind plus the form's own values and commit
// to an ACCOUNT ROW plus this device's pointer at it. Same flow, same three
// steps — preview, then join or start fresh — and the difference is only what
// the device is left holding, which is the whole point of the unification.

/** Probe a target described by the schema form's values, WITHOUT committing.
 *  Rejects with the `host_key_not_trusted` code for a server whose fingerprint
 *  this device has not confirmed; the caller answers that with the fingerprint
 *  probe and the trust gesture rather than with a message. */
export const previewSyncTargetValues = async (
  adapter_kind: string,
  values: Record<string, string | boolean>,
): Promise<SyncPreview> =>
  JSON.parse(
    await CalFfi.previewSyncTargetValuesJson(
      JSON.stringify({ adapter_kind, values }),
    ),
  ) as SyncPreview;

/** Join the EXISTING dataset on a target described by the form's values. Pass
 *  `passphrase` when the preview said `e2e_enabled` — it is how this device
 *  derives the key, and there is no other way in. */
export const acceptRemoteDatasetValues = async (
  adapter_kind: string,
  values: Record<string, string | boolean>,
  deviceName: string | null,
  passphrase: string | null,
): Promise<OnboardingReport> => {
  const report = await withSyncActivity(
    async () =>
      JSON.parse(
        await CalFfi.acceptRemoteDatasetValuesJson(
          JSON.stringify({ adapter_kind, values }),
          deviceName,
          passphrase,
        ),
      ) as OnboardingReport,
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
 *  when one is given (null/blank = plaintext). */
export const adoptLocalDatasetValues = async (
  adapter_kind: string,
  values: Record<string, string | boolean>,
  deviceName: string | null,
  passphrase: string | null = null,
): Promise<OnboardingReport> =>
  withSyncActivity(
    async () =>
      JSON.parse(
        await CalFfi.adoptLocalDatasetValuesJson(
          JSON.stringify({ adapter_kind, values }),
          deviceName,
          passphrase,
        ),
      ) as OnboardingReport,
  );
