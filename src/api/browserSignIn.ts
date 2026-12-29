// Signing in with a provider on the desktop: commands of its own open the browser and wait
// for the answer.

import { invoke } from '@tauri-apps/api/core';

import { hostCall, type Account, type AccountDone, type AccountToSave, type SignIn } from '@aperio/shared';

import { isCommandError } from './client';

const refused = (why: AccountDone['said'], needs_client_secret = false): AccountDone => ({
  said: why,
  stands: 'nothing',
  account: null,
  needs_client_secret,
  notice: null,
});

/** Its account, once somebody has signed in. Google and Microsoft have commands of their
 *  own. */
function connected(kind: string, { name, values = {} }: AccountToSave): Promise<Account> {
  const display_name = name ?? '';
  const typed = (key: string) => String(values[key] ?? '').trim();
  switch (kind) {
    case 'google':
      return invoke('connect_google_account', {
        request: {
          client_id: typed('client_id'),
          client_secret: typed('client_secret'),
          display_name,
        },
      });
    case 'microsoft_graph':
      return invoke('connect_microsoft_account', {
        request: {
          client_id: typed('client_id'),
          display_name,
          authority: typed('authority') || null,
        },
      });
    default:
      return invoke('connect_account', { request: { adapter_kind: kind, display_name, values } });
  }
}

/** What is said stands in `lang`. */
export const browserSignIn = (lang: string): SignIn => ({
  async add(save) {
    // Before a browser opens for nothing.
    const why = await hostCall('account_refused', { save, lang });
    if (why !== null || save.form.opens !== 'new') return refused(why ?? []);
    const { id: account_id } = await connected(save.form.adapter_kind, save);
    return hostCall('account_signed_in', { account_id, is_new: true, lang });
  },
  async again(accountId, clientSecret) {
    try {
      await invoke('reconnect_account', { accountId, clientSecret });
    } catch (err) {
      if (!isCommandError(err) || err.code !== 'client_secret_required') throw err;
      return refused([{ key: 'dialogs.accounts.clientSecretNeeded', slots: {} }], true);
    }
    return hostCall('account_signed_in', { account_id: accountId, is_new: false, lang });
  },
});
