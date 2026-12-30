import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen } from '@testing-library/react';

import { keyed } from '@aperio/shared/testing/removals';

const answers = vi.hoisted(() => ({}) as Record<string, () => unknown>);
const invokeMock = vi.hoisted(() => vi.fn(async (cmd: string) => answers[cmd]?.() ?? null));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => () => {} }));
vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => ({
    refreshCalendars: () => Promise.resolve(),
    refreshTaskLists: () => Promise.resolve(),
    refreshContactLists: () => Promise.resolve(),
    refreshAccounts: () => Promise.resolve(),
  }),
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    openSyncAccountsConnect: () => {},
    dataVersion: 0,
  }),
}));
const busy = {
  account_id: 'acc-1',
  cause: 'busy',
  row: keyed('refreshErrors.rowBusy'),
  heading: [{ key: 'refreshErrors.heading', slots: { name: 'Arbeit' } }],
  note: keyed('refreshErrors.busyHint'),
  entries: [
    {
      key: 'events cal-familie',
      said: [
        {
          key: 'refreshErrors.entry',
          slots: { container: 'Familie', error: keyed('refreshErrors.busyEntry') },
        },
        ...keyed('refreshErrors.neverSucceeded'),
      ],
    },
  ],
};
vi.mock('../state/useRefreshFailures', () => ({
  useRefreshFailures: () => new Map([['acc-1', busy]]),
}));

import { AccountsPanel } from './AccountsPanel';
import { accountRow } from '@aperio/shared/testing/accounts';

answers.list_accounts = () => [accountRow()];
answers.list_accounts_missing_credentials = () => [];
answers.list_adapter_kinds = () => [];

afterEach(() => {
  document.body.innerHTML = '';
});

/** A busy provider asks nothing of anybody (decision 272): the account says so, and offers
 *  no sign-in. */
describe('AccountsPanel with a busy provider', () => {
  it('says to wait, offers no reconnect, and words the row', async () => {
    await act(async () => {
      render(<AccountsPanel />);
    });
    await screen.findByText(/Aperio versucht es von selbst erneut/);
    expect(screen.queryByRole('button', { name: /Passwort|anmelden/i })).toBeNull();
    // The settings are an application: what cannot be focused is not read there.
    const entry = screen.getByText(/^Familie: Der Anbieter ist ausgelastet\./);
    expect(entry).toHaveAttribute('tabindex', '0');
    screen.getByRole('option', { name: /weil der Anbieter gerade ausgelastet ist/ });
  });
});
