import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  accountActions,
  installHost,
  noticeWords,
  signInOnPage,
  type AccountToSave,
  type SignIn,
} from '@aperio/shared';

import i18n from '../i18n';
import { accountDone, accountRefused, accountRow, caldavForm } from '@aperio/shared/testing/accounts';
import { hostThat } from '@aperio/shared/testing/host';
import { words } from '@aperio/shared/testing/removals';

/** What both apps ask of accounts (`shared/accountActions.ts`). What the core makes of it is
 *  tested in `host_core::account_actions`. */

const t = (key: string, values?: Record<string, unknown>) =>
  i18n.t(key, { ...values, lng: 'de' }) as string;

const door = installHost(null);
afterEach(() => void installHost(door));

const save: AccountToSave = {
  form: { opens: 'new', adapter_kind: 'google' },
  name: 'Büro',
  values: {},
};
const nowhere: SignIn = {
  add: () => Promise.reject(new Error('no sign-in here')),
  again: () => Promise.reject(new Error('no sign-in here')),
};

describe('signing in on a page the app opens', () => {
  const page = { step: 'open', authorize_url: 'https://p/auth', pkce_verifier: 'v', state: 's' };
  const done = accountDone('Büro hinzugefügt.', { account: accountRow() });

  it('hands over the address it came back to as it is, with what it was opened with', async () => {
    const finished = vi.fn(() => done);
    installHost(hostThat({ begin_sign_in: () => page, finish_sign_in: finished }));
    const open = vi.fn(() => Promise.resolve('aperio://oauth-callback?code=a%2Fb&state=s'));
    expect(await signInOnPage(open, 'de').add(save)).toEqual(done);
    expect(open).toHaveBeenCalledWith('https://p/auth');
    expect(finished).toHaveBeenCalledWith({
      to: { to: 'add', save },
      redirect: {
        url: 'aperio://oauth-callback?code=a%2Fb&state=s',
        pkce_verifier: 'v',
        state: 's',
      },
      lang: 'de',
    });
  });

  it('says that it was closed the way the host does', async () => {
    const finished = vi.fn(() => accountRefused('Anmeldung abgebrochen.'));
    installHost(hostThat({ begin_sign_in: () => page, finish_sign_in: finished }));
    const signIn = signInOnPage(() => Promise.resolve(null), 'de');
    const told = await accountActions(t, 'de', signIn).signInAgain('acc-g', 'geheim');
    expect(told.said).toBe('Anmeldung abgebrochen.');
    expect(told.stands).toBe('nothing');
    expect(finished).toHaveBeenCalledWith({
      to: { to: 'renew', account_id: 'acc-g', client_secret: 'geheim' },
      redirect: { url: null, pkce_verifier: 'v', state: 's' },
      lang: 'de',
    });
  });

  it('opens nothing for what is refused before', async () => {
    const refused = { step: 'done', ...accountRefused('Bitte gib einen Namen ein.') };
    installHost(hostThat({ begin_sign_in: () => refused }));
    const open = vi.fn(() => Promise.resolve(null));
    const told = await accountActions(t, 'de', signInOnPage(open, 'de')).save(save, true);
    expect(told.said).toBe('Bitte gib einen Namen ein.');
    expect(open).not.toHaveBeenCalled();
  });
});

describe('the form of an account', () => {
  const formed = (answer: () => unknown) => {
    installHost(hostThat({ account_form: answer }));
    return accountActions(t, 'de', nowhere).form({ opens: 'account', account_id: 'acc-1' });
  };

  it('is there, or says why it is not', async () => {
    const form = caldavForm();
    expect(await formed(() => form)).toEqual({ form, said: '' });
    expect(await formed(() => null)).toEqual({
      form: null,
      said: 'Kein installierter Adapter bedient dieses Konto.',
    });
    const failed = await formed(() => {
      throw new Error('kaputt');
    });
    expect(failed.form).toBeNull();
    expect(failed.said).toContain('kaputt');
  });
});

it('saves without a sign-in where the form says none is needed', async () => {
  const saved = vi.fn(() => accountDone('Büro hinzugefügt.'));
  installHost(hostThat({ save_account: saved }));
  const told = await accountActions(t, 'de', nowhere).save(save, false);
  expect(told).toMatchObject({ said: 'Büro hinzugefügt.', stands: 'whole' });
  expect(saved).toHaveBeenCalledWith({ save, lang: 'de' });
});

it('says the notice in words, with its link where it has one', () => {
  const notice = {
    title: words('Hinweis'),
    lines: [words('Eins.'), words('Zwei.')],
    link: null,
    close: words('Verstanden'),
  };
  expect(noticeWords(notice, t, 'de')).toEqual({
    title: 'Hinweis',
    lines: ['Eins.', 'Zwei.'],
    link: null,
    close: 'Verstanden',
  });
  const link = { label: words('Seite öffnen'), url: 'https://example.org' };
  expect(noticeWords({ ...notice, link }, t, 'de').link).toEqual({
    label: 'Seite öffnen',
    url: 'https://example.org',
  });
});
