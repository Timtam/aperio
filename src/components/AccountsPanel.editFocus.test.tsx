import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';

const answers = vi.hoisted(() => ({}) as Record<string, (taken: never) => unknown>);
const invokeMock = vi.hoisted(() =>
  vi.fn(async (cmd: string, taken?: unknown) => answers[cmd]?.(taken as never) ?? null),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: () => Promise.resolve(() => {}),
  emit: () => Promise.resolve(),
}));
const h = vi.hoisted(() => ({ announce: vi.fn(), refresh: vi.fn(() => Promise.resolve()) }));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => h.announce }));
vi.mock('../state/calendarStoreContext', () => ({
  useCalendarStore: () => ({
    refreshCalendars: h.refresh,
    refreshTaskLists: h.refresh,
    refreshContactLists: h.refresh,
    refreshAccounts: h.refresh,
  }),
}));
vi.mock('../state/dialogStateContext', () => ({
  useDialogState: () => ({
    openSyncAccountsConnect: () => {},
    dataVersion: 0,
  }),
}));
vi.mock('../state/useRefreshFailures', () => ({
  useRefreshFailures: () => new Map(),
}));

import type { AccountToSave, PrivacyNotice, Said } from '@aperio/shared';

import { AccountsPanel } from './AccountsPanel';
import {
  accountDone,
  accountRefused,
  accountRow,
  caldavForm,
  outcome,
} from '@aperio/shared/testing/accounts';
import { asks, words } from '@aperio/shared/testing/removals';

const LOCAL = accountRow({
  id: 'local',
  display_name: 'Lokal',
  adapter_kind: 'local',
  offers: ['rename'],
  repair: null,
});

beforeEach(() => {
  h.announce.mockClear();
  invokeMock.mockClear();
  for (const call of Object.keys(answers)) delete answers[call];
  Object.assign(answers, {
    list_accounts: () => [accountRow()],
    list_accounts_missing_credentials: () => [],
    list_adapter_kinds: () => [
      { kind: 'caldav', name: 'CalDAV', offered: true },
      { kind: 'local', name: 'Lokal', offered: false },
    ],
    account_form: () => caldavForm(),
  });
});

afterEach(() => {
  document.body.innerHTML = '';
});

/** What the host was asked under `call`. */
const taken = (call: string) =>
  invokeMock.mock.calls.filter(([name]) => name === call).map(([, with_]) => with_);

/** The panel with its list and its form in place. */
async function show() {
  await act(async () => {
    render(<AccountsPanel />);
  });
  await screen.findByLabelText('Server-URL');
}

/** The form to add an account, `typed` by the names of its fields and sent. */
async function adds(typed: Record<string, string>) {
  for (const [label, value] of Object.entries(typed)) {
    fireEvent.change(screen.getByLabelText(label), { target: { value } });
  }
  const add = screen.getByRole('button', { name: 'Konto hinzufügen' });
  await act(async () => void fireEvent.submit(add.closest('form')!));
}

/**
 * Regression: pressing "„…“ bearbeiten" in Settings → Konten opened the
 * edit dialog, but StrictMode's double-invoked Modal mount effect queued
 * a focus-restore to the trigger button — inside the (non-inert) Settings
 * dialog, that restore WON, so focus never entered the edit dialog and a
 * screen reader announced nothing at all ("es passiert gar nichts").
 */
describe('AccountsPanel edit button', () => {
  it('opens the edit dialog for a caldav account and moves focus into it', async () => {
    // StrictMode, like the dev build: the double-invoked Modal mount
    // effect is exactly what yanked focus back out of the edit dialog.
    await act(async () => {
      render(
        <StrictMode>
          <AccountsPanel />
        </StrictMode>,
      );
    });
    const edit = await screen.findByRole('button', {
      name: '„Mein CalDAV“ bearbeiten',
    });
    await screen.findByLabelText('Server-URL');
    // Async act: opening the dialog moves focus in a microtask cascade
    // (Modal's open effect, the listbox's blur bookkeeping) — flushed
    // inside act so no update lands outside it.
    await act(async () => {
      edit.focus();
      fireEvent.click(edit);
    });
    const dialog = await screen.findByRole('dialog');
    // The form of the dialog; the add form behind it carries the same labels.
    await within(dialog).findByLabelText('Server-URL');
    // The whole point for a screen-reader user: focus must have moved
    // INTO the dialog, or opening it is indistinguishable from nothing.
    await waitFor(() => {
      expect(dialog.contains(document.activeElement)).toBe(true);
    });
  });
});

describe('AccountsPanel rename', () => {
  it('keeps the field open where the name is not taken, to try again', async () => {
    await show();
    const list = screen.getByText('Mein CalDAV').closest('ul')!;
    await act(async () => void fireEvent.keyDown(list, { key: 'F2' }));
    const name = screen.getByRole('textbox', { name: /Mein CalDAV/ });
    answers.rename_account = () => outcome('Bitte gib einen Namen ein.', 'nothing');
    await act(async () => void fireEvent.keyDown(name, { key: 'Enter' }));
    expect(screen.getByRole('alert').textContent).toBe('Bitte gib einen Namen ein.');
    expect(document.activeElement).toBe(name);
    answers.rename_account = () => outcome('Umbenannt.');
    await act(async () => void fireEvent.keyDown(name, { key: 'Enter' }));
    expect(name.isConnected).toBe(false);
    expect(document.activeElement).toBe(list);
    expect(screen.queryByRole('alert')).toBeNull();
  });
});

/** Removing an account gives up what has not arrived there (E9): the question
 *  before it says so as it opens. */
describe('AccountsPanel delete', () => {
  const removal = asks('sure', 'Dort fehlt noch 1 Änderung.', { yes: '!Entfernen' });

  it('asks first, says what became of it and comes back to the list', async () => {
    answers.delete_account = ({ said }: { said: Said }) =>
      said.answers.sure === undefined
        ? removal
        : { step: 'done', ...outcome('Mein CalDAV gelöscht.') };
    await show();
    const list = screen.getByRole('listbox');
    await act(async () => {
      list.focus();
      fireEvent.keyDown(list, { key: 'Delete' });
    });
    const question = await screen.findByRole('dialog');
    expect(question.textContent).toContain('Dort fehlt noch 1 Änderung.');
    answers.list_accounts = () => [LOCAL];
    const yes = within(question).getByRole('button', { name: 'Entfernen' });
    await act(async () => void fireEvent.click(yes));
    expect(h.announce).toHaveBeenCalledWith('Mein CalDAV gelöscht.');
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('listbox')));
  });

  it('leaves it where the question is closed', async () => {
    answers.delete_account = () => removal;
    await show();
    const list = screen.getByRole('listbox');
    await act(async () => void fireEvent.keyDown(list, { key: 'Delete' }));
    const question = await screen.findByRole('dialog');
    const no = within(question).getByRole('button', { name: 'Abbrechen' });
    await act(async () => void fireEvent.click(no));
    expect(taken('delete_account')).toHaveLength(1);
    expect(h.announce).not.toHaveBeenCalled();
  });

  it('is not offered for the one Aperio brings along', async () => {
    answers.list_accounts = () => [LOCAL];
    await show();
    await act(async () => void fireEvent.keyDown(screen.getByRole('listbox'), { key: 'Delete' }));
    expect(taken('delete_account')).toHaveLength(0);
    expect(h.announce).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('button', { name: /Lokal/ })).toBeNull();
  });
});

describe('AccountsPanel add', () => {
  const notice: PrivacyNotice = {
    title: words('Hinweis'),
    lines: [words('Kontakte liegen hier.'), words('Mehr dazu:')],
    link: { label: words('Seite öffnen'), url: 'https://example.org/privacy' },
    close: words('Verstanden'),
  };

  it('sends what is typed, and says it with the notice that comes along', async () => {
    answers.save_account = () => accountDone('Büro hinzugefügt.', { notice });
    await show();
    await adds({ Anzeigename: 'Büro', 'Server-URL': 'https://dav.example.org' });
    const save: AccountToSave = {
      form: { opens: 'new', adapter_kind: 'caldav' },
      name: 'Büro',
      values: { server_url: 'https://dav.example.org', username: '', secret: '' },
    };
    expect(taken('save_account')).toEqual([{ save, lang: 'de' }]);
    expect(h.announce).toHaveBeenCalledWith('Büro hinzugefügt.');
    // The form is as it opened.
    expect(screen.getByLabelText('Server-URL')).toHaveValue('');
    const shown = await screen.findByRole('dialog', { name: 'Hinweis' });
    // Every line can be read with the arrow keys off: each is a stop of its own.
    expect(within(shown).getByText('Kontakte liegen hier.')).toHaveAttribute('tabindex', '0');
    expect(within(shown).getByRole('link', { name: 'Seite öffnen' })).toHaveAttribute(
      'href',
      'https://example.org/privacy',
    );
    const close = within(shown).getByRole('button', { name: 'Verstanden' });
    await act(async () => void fireEvent.click(close));
    expect(taken('close_privacy_notice')).toHaveLength(1);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('keeps what was typed where it is refused, and lands on the reason', async () => {
    answers.save_account = () => accountRefused('Bitte fülle „Passwort“ aus.');
    await show();
    await adds({ Anzeigename: 'Büro', 'Server-URL': 'https://dav.example.org' });
    const why = screen.getByRole('alert');
    expect(why.textContent).toBe('Bitte fülle „Passwort“ aus.');
    expect(document.activeElement).toBe(why);
    expect(screen.getByLabelText('Server-URL')).toHaveValue('https://dav.example.org');
    expect(h.announce).not.toHaveBeenCalled();
  });

  it('puts into the form what a button of the adapter found', async () => {
    const find = { key: 'find', label: 'Server suchen', busy_label: 'Sucht …', hint: 'Fragt nach.' };
    answers.account_form = () => caldavForm({ actions: [find] });
    let found: (done: unknown) => void = () => {};
    answers.run_account_action = () => new Promise((resolve) => (found = resolve));
    await show();
    const button = screen.getByRole('button', { name: 'Server suchen' });
    expect(button).toHaveAccessibleDescription('Fragt nach.');
    await act(async () => void fireEvent.click(button));
    // One at a time, and the one at work says so.
    screen.getByRole('button', { name: 'Sucht …' });
    fireEvent.click(screen.getByRole('button', { name: 'Verbindung prüfen' }));
    expect(taken('test_account')).toHaveLength(0);
    const values = { server_url: 'https://found.example.org' };
    await act(async () => found({ ...outcome('Gefunden.'), values }));
    expect(screen.getByLabelText('Server-URL')).toHaveValue('https://found.example.org');
    expect(h.announce).toHaveBeenCalledWith('Gefunden.');
  });
});
