// The accounts there are, what one can be added for, and what the system allows of the
// device's own calendars. What is done with an account is in `useAccountActions`.

import {
  hostCall,
  type AccountRow,
  type AdapterKindInfo,
  type OsAccessReport,
} from '@aperio/shared';

import CalFfi from '../../modules/cal-ffi';

export type { Account, AccountRow, AdapterKind, AdapterKindInfo } from '@aperio/shared';

/** The device's own calendar + reminders. Never synced. */
export const ADAPTER_KIND_DEVICE_CALENDAR = 'device_calendar';

/** All persisted accounts, in creation order. */
export const listAccounts = async (lang?: string): Promise<AccountRow[]> =>
  hostCall('list_accounts', { lang });

/** Run the OS calendar/reminders permission prompt — the add-account "grant
 *  access" step, and the start check's question. Resolves `true` iff every
 *  requested entity was granted. */
export const requestDeviceCalendarAccess = async (
  events: boolean,
  reminders: boolean,
): Promise<boolean> => hostCall('request_device_calendar_access', { events, reminders });

/** Note that Aperio asked for Android's calendar permission on this device
 *  (decision 172), so the start check asks once per device. A no-op on iOS. */
export const noteDeviceCalendarAsked = (): void => {
  try {
    CalFfi.noteDeviceCalendarAsked();
  } catch {
    // A record that could not be written asks once more at the next start.
  }
};

/** What the OS allows for the device calendars and reminders, and whether to
 *  ask now (decision 166). Asks nobody. */
export const deviceCalendarAccess = async (): Promise<OsAccessReport> =>
  hostCall('device_calendar_access');

/** External accounts whose required keychain secret is absent — a token that
 *  expired, or a row synced from another device without its device-local
 *  secret. The data behind the "reconnect" banner. (iCal feeds + the local
 *  account are never flagged.) */
export const listAccountsMissingCredentials = async (
  lang?: string,
): Promise<AccountRow[]> =>
  hostCall('list_accounts_missing_credentials', { lang });

/** Every adapter this build can connect an account for.
 *
 *  Asked of the host rather than written into the UI: which adapters exist is
 *  decided by which plugins are embedded. The built-in store and the phone's own
 *  device store ARE included: an account row is not named from this list, but a
 *  picker still has to be able to describe them.
 *
 *  `lang` names the kinds. Each adapter names its own, so the answer is only as
 *  good as the language it was asked in — pass `i18n.language`. */
export const listAdapterKinds = async (
  lang?: string,
): Promise<AdapterKindInfo[]> =>
  hostCall('list_adapter_kinds', { lang });
