import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import type { Account } from '../api/types';

const answer = vi.hoisted(() => ({ reconnect: null as unknown }));
const invokeMock = vi.hoisted(() =>
  vi.fn((cmd: string) => {
    switch (cmd) {
      case 'list_adapter_kinds':
        return Promise.resolve([
          {
            kind: 'google',
            offered: true,
            implicit: false,
            single_instance: false,
            name: 'Google',
            short_name: 'Google',
            plugin_id: 'com.aperio.cal-adapter-google',
            owns_containers: true,
            declares_account_schema: true,
            declares_oauth: true,
            holds_data: true,
            can_sync: false,
          },
        ]);
      case 'reconnect_account':
        return Promise.reject(answer.reconnect);
      default:
        return Promise.resolve(null);
    }
  }),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));

import { SyncAccountsConnectDialog } from './SyncAccountsConnectDialog';
import { Facts, coreError } from '../testing/coreErrors';

const GOOGLE = {
  id: 'acc-g',
  display_name: 'Mein Google',
  adapter_kind: 'google',
  config_json: '{}',
  plugin_loaded: true,
} as Account;

afterEach(() => {
  document.body.innerHTML = '';
  vi.restoreAllMocks();
});

/** What the row says after the host refused its sign-in with `refusal`. */
async function signInRefused(refusal: unknown): Promise<void> {
  answer.reconnect = refusal;
  vi.spyOn(console, 'warn').mockImplementation(() => {});
  render(<SyncAccountsConnectDialog isOpen onClose={() => {}} accounts={[GOOGLE]} />);
  fireEvent.click(await screen.findByRole('button', { name: 'Im Browser anmelden' }));
}

/**
 * A sign-in the provider refused, as the row says it. A busy token endpoint
 * comes as the core error it is, under `forbidden` as a busy provider does
 * everywhere (stage 2-3b), and still says the provider is busy, not that the
 * credentials were refused (decision 270).
 */
describe('SyncAccountsConnectDialog after a failed sign-in', () => {
  it('says a busy token endpoint is busy', async () => {
    await signInRefused(coreError(Facts.busy()));
    expect(
      await screen.findByText('Der Anbieter ist gerade ausgelastet. Versuche es später noch einmal.'),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Zugangsdaten wurden abgelehnt/)).toBeNull();
  });

  it('says a refused sign-in as refused credentials', async () => {
    await signInRefused({ code: 'auth', message: 'plugin status 3: invalid_grant' });
    expect(
      await screen.findByText('Die Zugangsdaten wurden abgelehnt. Bitte prüfen und erneut versuchen.'),
    ).toBeInTheDocument();
  });
});
