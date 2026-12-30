// Mobile sync api-client: the on-device cross-device sync (a full desktop
// peer: the same sync-engine, over the statically-embedded sync adapters,
// credentials via the keychain bridge).

// Already in the native build — `expo` depends on it and autolinking picks it
// up — so declaring it in package.json makes the import legitimate without
// changing a byte of the binary. Used for one thing: `Constants.deviceName`,
// what the user called this phone in its own settings, offered as the starting
// point for its name in the sync device list.
import Constants from 'expo-constants';

import {
  hostCall,
  type CacheRefreshStatus,
  type SyncRoundReport,
  type SyncTrigger,
} from '@aperio/shared';

/** One round: send what is new here, take over what is new elsewhere. `trigger` tags it in
 *  the log. How it goes, the host tells (`sync_status`). */
export const syncNow = (trigger: SyncTrigger = 'manual'): Promise<SyncRoundReport> =>
  hostCall('sync_now', { trigger });

/** What the header button and a pull ask for: what is new at the accounts, and a round
 *  where this device syncs. Neither fails here: the host tells how they go. */
export async function updateNow(): Promise<void> {
  const round = async () => {
    if ((await hostCall('get_sync_status')).configured) await syncNow();
  };
  await Promise.allSettled([round(), refreshExternalCache()]);
}

// ── External cache (SWR) controls ──
// External reads already serve stale-while-revalidate + self-warm on a
// cold/stale read; these are the explicit controls (the desktop's cache surface):
// a manual "refresh now", a "last updated" status, and an on-foreground warm.

/** Kick an immediate warm pass over every external account's containers (the
 *  manual "refresh now"). Fire-and-forget — poll {@link cacheRefreshStatus} for
 *  completion, or refocus the view to pick up the warmed data. */
export const refreshExternalCache = (): Promise<void> =>
  hostCall('refresh_external_cache');

/** {@link refreshExternalCache} for these accounts only, in one pass; an
 *  automatic round for the others (decision 271). The host does it itself for
 *  an account that is added, edited or signed in to again. */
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

/** Longest to wait for the accounts before going on with what is known. */
export const ACCOUNTS_WAIT_MS = 60_000;

/** Wait until every account was read, `within_ms` at most: with a pass of the refresh
 *  interval, or without (`reads`) only until those that were asked for are through. Whether
 *  they are. */
export const accountsRead = (reads: boolean, within_ms = ACCOUNTS_WAIT_MS): Promise<boolean> =>
  hostCall('settle_cache', { reads, within_ms }).catch(() => false);

/** What this device calls itself, plus what it would suggest calling itself.
 *  The suggestion is the phone's own name, which only the phone knows. */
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
  const configured = await hostCall('sync_device_name');
  return { configured, suggested: Constants.deviceName?.trim() || null };
};
