// Mobile accounts api-client — the engine-reuse boundary for the account
// surface (the Host: statically-embedded adapter plugins + the keychain-bridged
// SecretStore). Mirrors the desktop's account command shapes so ported logic
// reads the same; each body is JSON passthrough over a `CalFfi.*` Host call.
//
// The JSON wire is the `cal_core`/desktop serde shape (snake_case), so the
// payloads match the desktop's Tauri commands exactly. `Account` is defined
// here; the desktop keeps its own in `src/api/types.ts`.

import {
  hostCall,
  type Account,
  type AccountFormSpec,
  type AccountRow,
  type AdapterKind,
  type AdapterKindInfo,
  type FormValues,
  type NewAccount,
  type OsAccessReport,
  type Redirect,
  type SignInPage,
} from '@aperio/shared';

import CalFfi from '../../modules/cal-ffi';

import { scheduleBackgroundPush } from './syncTriggers';

export type { Account, AccountRow, AdapterKind, AdapterKindInfo } from '@aperio/shared';

/** The device's own calendar + reminders. Never synced. */
export const ADAPTER_KIND_DEVICE_CALENDAR = 'device_calendar';

/** All persisted accounts, in creation order. */
export const listAccounts = async (lang?: string): Promise<AccountRow[]> =>
  hostCall('list_accounts', { lang });

/** Add the device's own calendars as an account. The permission is asked for
 *  before; the account stays on this device, so nothing is pushed. */
export const addDeviceCalendar = async (displayName: string): Promise<Account> =>
  hostCall('add_device_calendar', { display_name: displayName });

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

/** Force a FULL cold re-sync of one external account: clear its delta tokens +
 *  cached window, then kick a warm pass so each container re-bootstraps from the
 *  provider. Cached rows stay as an offline fallback until replaced; credentials
 *  are untouched. The recovery action for a "stuck" external cache. */
export const resetAccountSync = async (accountId: string): Promise<void> => {
  await hostCall('reset_account_sync', { account_id: accountId });
};

/** Delete an account (unregister adapter + clear secrets + drop row). Rejects
 *  when deleting the implicit local account. */
export const deleteAccount = async (id: string): Promise<void> => {
  await hostCall('delete_account', { id });
  scheduleBackgroundPush();
};

/** Rename an account's display name (syncs the change). Rejects on an empty
 *  name / unknown id; returns the updated `Account`. */
export const renameAccount = async (
  id: string,
  newName: string,
): Promise<Account> => {
  const updated = await hostCall('rename_account', { id, new_name: newName });
  scheduleBackgroundPush();
  return updated;
};

// ── Credential repair ────────────────────────────────────────────────────────

/** External accounts whose required keychain secret is absent — a token that
 *  expired, or a row synced from another device without its device-local
 *  secret. The data behind the "reconnect" banner. (iCal feeds + the local
 *  account are never flagged.) */
export const listAccountsMissingCredentials = async (
  lang?: string,
): Promise<AccountRow[]> =>
  hostCall('list_accounts_missing_credentials', { lang });

/** (Re-)enter the secret for a NON-OAuth account — the CalDAV/EWS password or
 *  the Vikunja/Todoist API token — then re-register its adapter so it's live
 *  again without an app restart. Rejects the local account, OAuth accounts
 *  (Google/Microsoft must reconnect via the OAuth flow), and an unknown id. */
export const setAccountSecret = async (
  accountId: string,
  secret: string,
): Promise<void> => {
  await hostCall('set_account_secret', { account_id: accountId, secret });
  scheduleBackgroundPush();
};

// ── Schema-driven accounts ──────────────────────────────────────────────────
//
// The generic path: an adapter declares its connect form in its `plugin.json`
// and the host executes the declaration. Nothing here names a provider, and
// adding an adapter adds no code — the desktop half is identical, and both call
// the same Rust.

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

/** The connect form an adapter declares, or `null` when it declares none —
 *  as a plugin without accounts does. */
/**
 * Probe an adapter that declares a schema, from the form's own values. The
 * host splits them with that schema — the same split the connect call uses, so
 * a test and a connect cannot disagree about what a field means.
 */
export const testAccountValues = async (
  adapter_kind: AdapterKind,
  values: FormValues,
  /** Edit form: probe with the stored credential when a secret field is
   *  blank, so testing a changed URL needs no retyped password. */
  account_id?: string,
): Promise<void> => {
  await hostCall('test_account', { request: { adapter_kind, values, account_id } });
};

/**
 * Run one action the adapter declared on its connect form. Resolves to the
 * values the form should now carry, keyed by FIELD key — a field the action did
 * not produce is absent rather than blanked.
 */
export const runAccountAction = async (
  adapter_kind: AdapterKind,
  action_key: string,
  values: FormValues,
): Promise<FormValues> =>
  hostCall('run_account_action', { request: { adapter_kind, action_key, values } });

export const accountFormSpec = async (
  kind: AdapterKind,
  lang?: string,
): Promise<AccountFormSpec | null> =>
  hostCall('account_form_spec', { adapter_kind: kind, lang });

/** Begin a schema-driven OAuth sign-in. The host reads the credential pair out
 *  of the form's values, decides whether this is the build's own registration
 *  or the user's, and returns the consent URL for a native auth session.
 *
 *  The posture is deliberately NOT remembered between this call and
 *  {@link connectAccount}: the host re-derives it from the same values, so it
 *  holds no credential state across the round trip. */
export const beginAccountOauth = async (
  kind: AdapterKind,
  values: FormValues,
): Promise<SignInPage> =>
  hostCall('begin_account_oauth', { adapter_kind: kind, values });

/** Create an account from its form's values; `redirect` finishes the sign-in
 *  of an adapter that has one. */
export const connectAccount = async (request: NewAccount): Promise<Account> => {
  const created = await hostCall('connect_account', { request });
  scheduleBackgroundPush();
  return created;
};

/** Save the form of an account that is there. A secret field left blank keeps
 *  what is stored. */
export const updateAccount = async (
  account_id: string,
  display_name: string,
  values: FormValues,
): Promise<Account> => {
  const updated = await hostCall('update_account', { account_id, display_name, values });
  scheduleBackgroundPush();
  return updated;
};

/** Begin a re-sign-in for an EXISTING account.
 *
 *  Takes only the id. The client, the redirect and whether there is a client
 *  secret at all come off the account row and its adapter's schema, host-side —
 *  so a reconnect needs no form and the caller carries no credential. */
export const beginAccountReconnect = async (
  accountId: string,
): Promise<SignInPage> =>
  hostCall('begin_account_reconnect', { account_id: accountId });

/** Finish a re-sign-in: fresh tokens land under the EXISTING account id, so its
 *  calendars, colours and overrides survive. Works for every adapter that
 *  declares an OAuth block — the pair it replaces knew only Google and
 *  Microsoft Graph by name. */
export const completeAccountReconnect = async (
  account_id: string,
  redirect: Redirect,
  /** Typed on a device that does not hold the secret of the user's own client
   *  (see reconnectOAuthAccount). */
  client_secret?: string,
): Promise<Account> =>
  hostCall('complete_account_reconnect', { account_id, redirect, client_secret });

