import { ADAPTER_KIND_DEVICE_CALENDAR, listAccounts } from '../api/accounts';
import { refreshAccountsCache, refreshExternalCacheInBackground } from '../api/sync';

/**
 * The reload after the system granted (or showed) access to the device's
 * calendars: a pass forced for the device's own accounts, an automatic round
 * for the others (stage 1b-1b-5c). A forced pass over every account asked an
 * account waiting out a wait its provider named too, and showed another
 * account's busy provider after one round instead of two (decision 271).
 * Every device account in one pass: two of them (an older version could add
 * "This device" twice) ran two passes, and the second asked every other
 * account once more (review rounds 1 and 2 of #346). Without a device
 * account the pass is an automatic one.
 */
export async function refreshDeviceAccountCaches(): Promise<void> {
  const device = (await listAccounts()).filter(
    (account) => account.adapter_kind === ADAPTER_KIND_DEVICE_CALENDAR,
  );
  if (device.length === 0) {
    await refreshExternalCacheInBackground();
    return;
  }
  await refreshAccountsCache(device.map((account) => account.id));
}
