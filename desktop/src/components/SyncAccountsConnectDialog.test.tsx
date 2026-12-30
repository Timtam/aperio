import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

const answers = vi.hoisted(() => ({}) as Record<string, () => unknown>);
const invokeMock = vi.hoisted(() =>
  vi.fn(async (cmd: string, _taken?: unknown) => answers[cmd]?.() ?? null),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
const announce = vi.hoisted(() => vi.fn());
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => announce }));

import { SyncAccountsConnectDialog } from './SyncAccountsConnectDialog';
import { accountDone, accountRefused, accountRow, googleRow } from '@aperio/shared/testing/accounts';
import { Facts, coreError } from '@aperio/shared/testing/coreErrors';

const asked = (call: string) =>
  invokeMock.mock.calls.filter(([name]) => name === call).map(([, taken]) => taken);

beforeEach(() => {
  for (const call of Object.keys(answers)) delete answers[call];
  announce.mockClear();
  invokeMock.mockClear();
});
afterEach(() => {
  document.body.innerHTML = '';
});

const onClose = vi.fn();
const show = (...accounts: ReturnType<typeof accountRow>[]) =>
  render(<SyncAccountsConnectDialog isOpen onClose={onClose} accounts={accounts} />);
const press = (name: string) =>
  act(async () => void fireEvent.click(screen.getByRole('button', { name })));

describe('an account whose password is typed again', () => {
  it('names the field as its adapter does, and goes once it is right', async () => {
    const vikunja = accountRow({
      id: 'acc-v',
      display_name: 'Vikunja',
      repair: { how: 'enter', label: 'API-Token' },
    });
    show(vikunja, googleRow());
    fireEvent.change(screen.getByLabelText('API-Token'), { target: { value: 'tk' } });
    answers.set_account_secret = () => accountRefused('Der Schlüsselbund ist gesperrt.');
    await press('Speichern');
    expect(screen.getByRole('alert').textContent).toBe('Der Schlüsselbund ist gesperrt.');
    expect(screen.getByLabelText('API-Token')).toHaveValue('tk');
    answers.set_account_secret = () => accountDone('Zugangsdaten für Vikunja aktualisiert.');
    await press('Speichern');
    expect(asked('set_account_secret')).toEqual(
      Array(2).fill({ account_id: 'acc-v', secret: 'tk', lang: 'de' }),
    );
    expect(announce).toHaveBeenCalledWith('Zugangsdaten für Vikunja aktualisiert.');
    expect(screen.queryByText('Vikunja')).toBeNull();
    screen.getByText('Mein Google');
  });
});

describe('an account that signs in with its provider', () => {
  const signIn = () => press('Im Browser anmelden');

  /** What the row says after the sign-in failed with `refusal`. */
  async function refusedWith(refusal: unknown) {
    answers.reconnect_account = () => Promise.reject(refusal);
    show(googleRow());
    await signIn();
    return screen.getByRole('alert').textContent;
  }

  // A busy token endpoint comes under `forbidden`, as a busy provider does everywhere, and
  // is not told as refused credentials (decision 270).
  it('says a busy token endpoint is busy', async () => {
    expect(await refusedWith(coreError(Facts.busy()))).toContain('ausgelastet');
  });

  it('says that it did not get through, and why', async () => {
    const why = await refusedWith({ code: 'auth', message: 'plugin status 3: invalid_grant' });
    expect(why).toContain('invalid_grant');
    expect(why).toMatch(/^Das hat nicht geklappt: /);
  });

  it('asks for the client secret this device does not know, and takes it along', async () => {
    const code = 'client_secret_required';
    expect(await refusedWith({ code, message: 'no secret' })).toContain('OAuth-Client-Secret');
    fireEvent.change(screen.getByLabelText(/^OAuth-Client-Secret/), {
      target: { value: ' geheim ' },
    });
    answers.reconnect_account = () => null;
    answers.account_signed_in = () => accountDone('Zugangsdaten für Mein Google aktualisiert.');
    await signIn();
    expect(asked('reconnect_account')).toEqual([
      { accountId: 'acc-g', clientSecret: null },
      { accountId: 'acc-g', clientSecret: 'geheim' },
    ]);
    expect(announce).toHaveBeenCalledWith('Zugangsdaten für Mein Google aktualisiert.');
  });
});
