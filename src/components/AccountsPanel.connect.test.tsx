import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';

const field = (key: string, kind: string, label: string, required: boolean) => ({
  key,
  kind,
  label,
  hint: null,
  required,
  default_bool: null,
  default_text: null,
  options: [],
  device_local: false,
});

/** What the host answers for a provider with a sign-in, in a build that carries
 *  a registration of its own: the client fields may stay empty then. */
const FORMS: Record<string, unknown> = {
  google: {
    fields: [
      field('client_id', 'text', 'Client-ID', false),
      field('client_secret', 'secret', 'Client-Secret', false),
    ],
  },
  microsoft_graph: {
    fields: [
      field('client_id', 'text', 'Client-ID', false),
      field('authority', 'text', 'Kontotyp', true),
    ],
  },
};

const kindOf = (kind: string, name: string) => ({
  kind,
  offered: true,
  implicit: false,
  single_instance: false,
  name,
  owns_containers: true,
  declares_account_schema: true,
  declares_oauth: true,
  holds_data: true,
  can_sync: false,
});

const invokeMock = vi.hoisted(() => vi.fn());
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
  useDialogState: () => ({ openSyncAccountsConnect: () => {}, dataVersion: 0 }),
}));
vi.mock('../state/useRefreshErrors', () => ({
  useRefreshErrors: () => ({ errorsByAccount: new Map() }),
}));

import { AccountsPanel } from './AccountsPanel';

invokeMock.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
  switch (cmd) {
    case 'list_accounts':
    case 'list_accounts_missing_credentials':
      return Promise.resolve([]);
    case 'list_adapter_kinds':
      return Promise.resolve([kindOf('google', 'Google'), kindOf('microsoft_graph', 'Microsoft')]);
    case 'account_form_spec': {
      const form = FORMS[String(args?.adapterKind)];
      const common = {
        plugin_id: 'p',
        actions: [],
        oauth: { client_id_field: 'client_id', builtin: true },
        owns_containers: true,
        supports_credential_test: false,
      };
      return Promise.resolve(form ? { ...common, ...form } : null);
    }
    case 'connect_account':
      return Promise.resolve({ id: 'a', display_name: 'Arbeit', adapter_kind: 'x' });
    case 'pending_changes':
      return Promise.resolve({ accounts: [], changes: [] });
    default:
      return Promise.resolve(null);
  }
});

afterEach(() => {
  document.body.innerHTML = '';
});

/** Google and Microsoft are added like every other account: the whole form goes to
 *  the one command, also where its client fields stay empty. */
describe('AccountsPanel adding an account with a sign-in', () => {
  it.each([
    ['google', 'Client-Secret', 'geheim', { client_secret: 'geheim' }],
    ['microsoft_graph', 'Kontotyp', 'contoso', { authority: 'contoso' }],
  ])('hands %s the whole form', async (kind, label, typed, expected) => {
    await act(async () => {
      render(<AccountsPanel />);
    });
    await act(async () => {
      fireEvent.change(await screen.findByRole('combobox'), { target: { value: kind } });
    });
    const input = await screen.findByLabelText(new RegExp(label));
    fireEvent.change(input, { target: { value: typed } });
    const name = document.querySelector('form input[type="text"]') as HTMLInputElement;
    fireEvent.change(name, { target: { value: 'Arbeit' } });
    await act(async () => {
      fireEvent.submit(input.closest('form')!);
    });
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith('connect_account', {
        request: {
          adapter_kind: kind,
          display_name: 'Arbeit',
          values: expect.objectContaining(expected),
        },
      });
    });
    await act(async () => {});
  });
});
