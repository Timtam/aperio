import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { AccountToSave } from '@aperio/shared';

const answers = vi.hoisted(() => ({}) as Record<string, () => unknown>);
const invokeMock = vi.hoisted(() =>
  vi.fn(async (cmd: string, _taken?: unknown) => answers[cmd]?.() ?? null),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

import { browserSignIn } from './browserSignIn';
import { accountDone, googleRow } from '@aperio/shared/testing/accounts';
import { words } from '@aperio/shared/testing/removals';

const save = (adapter_kind: string, values: AccountToSave['values']): AccountToSave => ({
  form: { opens: 'new', adapter_kind },
  name: 'Büro',
  values,
});
/** The commands of the desktop that were called, with what they were given. */
const signedInWith = () =>
  invokeMock.mock.calls.filter(([name]) => /^(re)?connect_/.test(name));

const done = accountDone('Büro hinzugefügt.');
beforeEach(() => {
  for (const call of Object.keys(answers)) delete answers[call];
  invokeMock.mockClear();
  for (const call of ['google_account', 'microsoft_account', 'account']) {
    answers[`connect_${call}`] = () => googleRow();
  }
  answers.account_signed_in = () => done;
});

describe('adding an account in the browser', () => {
  it('opens none for a form that lacks something', async () => {
    answers.account_refused = () => words('Bitte fülle „Client-ID“ aus.');
    const told = await browserSignIn('de').add(save('google', {}));
    expect(told).toMatchObject({ said: words('Bitte fülle „Client-ID“ aus.'), stands: 'nothing' });
    expect(signedInWith()).toEqual([]);
  });

  it('takes the command of its provider, and says what the host does', async () => {
    const client = { client_id: ' id ', client_secret: 'geheim', authority: '' };
    expect(await browserSignIn('de').add(save('google', client))).toEqual(done);
    await browserSignIn('de').add(save('microsoft_graph', client));
    await browserSignIn('de').add(save('webex', { site: '' }));
    const display_name = 'Büro';
    expect(signedInWith()).toEqual([
      [
        'connect_google_account',
        { request: { client_id: 'id', client_secret: 'geheim', display_name } },
      ],
      [
        'connect_microsoft_account',
        { request: { client_id: 'id', authority: null, display_name } },
      ],
      ['connect_account', { request: { adapter_kind: 'webex', display_name, values: { site: '' } } }],
    ]);
    expect(invokeMock).toHaveBeenLastCalledWith('account_signed_in', {
      account_id: 'acc-g',
      is_new: true,
      lang: 'de',
    });
  });
});

describe('signing in again in the browser', () => {
  it('asks for a client secret this device does not know, and passes on anything else', async () => {
    const refusal = (code: string) => () => Promise.reject({ code, message: 'nein' });
    answers.reconnect_account = refusal('client_secret_required');
    const told = await browserSignIn('de').again('acc-g', null);
    expect(told).toMatchObject({ stands: 'nothing', needs_client_secret: true });
    answers.reconnect_account = refusal('auth');
    await expect(browserSignIn('de').again('acc-g', null)).rejects.toMatchObject({ code: 'auth' });
  });
});
