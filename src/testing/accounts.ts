// Accounts and their forms as the core answers them, for tests of the surfaces that show
// them. What it fills in, asks, writes and says is tested in `host_core::account_actions`.

import type {
  AccountDone,
  AccountForm,
  AccountFormField,
  AccountRow,
  Outcome,
} from '@aperio/shared';

import { words } from './removals';

export const field = (
  key: string,
  label: string,
  more: Partial<AccountFormField> = {},
): AccountFormField => ({
  key,
  label,
  kind: 'text',
  hint: null,
  required: true,
  options: [],
  value: '',
  ...more,
});

export const accountForm = (more: Partial<AccountForm> = {}): AccountForm => ({
  name: '',
  notes: [],
  fields: [],
  actions: [],
  can_test: true,
  signs_in: false,
  ...more,
});

/** A server with a name and a password. */
export const caldavForm = (more: Partial<AccountForm> = {}): AccountForm =>
  accountForm({
    fields: [
      field('server_url', 'Server-URL', { kind: 'url' }),
      field('username', 'Benutzername'),
      field('secret', 'Passwort', { kind: 'secret' }),
    ],
    ...more,
  });

/** An account whose password can be typed again. */
export const accountRow = (more: Partial<AccountRow> = {}): AccountRow => ({
  id: 'acc-1',
  display_name: 'Mein CalDAV',
  adapter_kind: 'caldav',
  config_json: '{}',
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  kind_name: 'CalDAV',
  kind_short_name: 'CalDAV',
  plugin_loaded: true,
  is_videoconference: false,
  holds_data: true,
  takes_new_task_lists: false,
  offers: ['rename', 'edit', 'resync', 'remove'],
  repair: { how: 'enter', label: 'Passwort' },
  ...more,
});

/** One that signs in with its provider. */
export const googleRow = (more: Partial<AccountRow> = {}): AccountRow =>
  accountRow({
    id: 'acc-g',
    display_name: 'Mein Google',
    adapter_kind: 'google',
    kind_name: 'Google',
    kind_short_name: 'Google',
    repair: { how: 'sign_in' },
    ...more,
  });

export const outcome = (text: string, stands: Outcome['stands'] = 'whole'): Outcome => ({
  said: text === '' ? [] : words(text),
  stands,
});

/** It is done, said with `text`. */
export const accountDone = (text: string, more: Partial<AccountDone> = {}): AccountDone => ({
  ...outcome(text),
  account: null,
  needs_client_secret: false,
  notice: null,
  ...more,
});

/** Nothing became of it, for the reason `text`. */
export const accountRefused = (text: string, more: Partial<AccountDone> = {}): AccountDone =>
  accountDone(text, { stands: 'nothing', ...more });
