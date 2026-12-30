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

import { AccountEditDialog } from './AccountEditDialog';
import { accountDone, accountRow, caldavForm, outcome } from '@aperio/shared/testing/accounts';
import { words } from '@aperio/shared/testing/removals';

const asked = (call: string) => invokeMock.mock.calls.filter(([name]) => name === call);

const onClose = vi.fn();
const onSaved = vi.fn();
beforeEach(() => {
  for (const call of Object.keys(answers)) delete answers[call];
  for (const mock of [announce, onClose, onSaved, invokeMock]) mock.mockClear();
  const form = caldavForm({ name: 'Mein CalDAV', notes: [words('Leer behält das alte.')] });
  form.fields[0].value = 'https://dav.example.org';
  form.fields[1].value = 'toni';
  form.fields[2].required = false;
  answers.account_form = () => form;
});
afterEach(() => {
  document.body.innerHTML = '';
});

async function show() {
  render(<AccountEditDialog account={accountRow()} onClose={onClose} onSaved={onSaved} />);
  await screen.findByLabelText('Server-URL');
}

describe('AccountEditDialog', () => {
  it('shows the form as the core filled it in, in the language of the app', async () => {
    await show();
    expect(screen.getByLabelText('Anzeigename')).toHaveValue('Mein CalDAV');
    expect(screen.getByLabelText('Server-URL')).toHaveValue('https://dav.example.org');
    expect(screen.getByLabelText('Benutzername')).toHaveValue('toni');
    expect(screen.getByLabelText('Passwort')).toHaveValue('');
    expect(screen.getByText('Leer behält das alte.')).toHaveAttribute('tabindex', '0');
    expect(asked('account_form')).toEqual([
      ['account_form', { form: { opens: 'account', account_id: 'acc-1' }, lang: 'de' }],
    ]);
  });

  it('saves what it holds, says so and closes', async () => {
    answers.save_account = () => accountDone('Büro gespeichert.');
    await show();
    const name = screen.getByLabelText('Anzeigename');
    fireEvent.change(name, { target: { value: 'Büro' } });
    await act(async () => void fireEvent.submit(name.closest('form')!));
    const save = {
      form: { opens: 'account', account_id: 'acc-1' },
      name: 'Büro',
      values: { server_url: 'https://dav.example.org', username: 'toni', secret: '' },
    };
    expect(asked('save_account')).toEqual([['save_account', { save, lang: 'de' }]]);
    expect(announce).toHaveBeenCalledWith('Büro gespeichert.');
    expect(onSaved).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('stays open and lands on the reason where a test does not get through', async () => {
    answers.test_account = () => outcome('Der Anbieter ist gerade ausgelastet.', 'nothing');
    await show();
    const test = screen.getByRole('button', { name: 'Verbindung prüfen' });
    await act(async () => void fireEvent.click(test));
    const why = screen.getByRole('alert');
    expect(why.textContent).toBe('Der Anbieter ist gerade ausgelastet.');
    expect(document.activeElement).toBe(why);
    answers.test_account = () => outcome('Verbindung erfolgreich.');
    await act(async () => void fireEvent.click(test));
    expect(screen.queryByRole('alert')).toBeNull();
    expect(announce).toHaveBeenCalledWith('Verbindung erfolgreich.');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('says why there is no form', async () => {
    answers.account_form = () => null;
    render(<AccountEditDialog account={accountRow()} onClose={onClose} onSaved={onSaved} />);
    const why = await screen.findByRole('alert');
    expect(why.textContent).toBe('Kein installierter Adapter bedient dieses Konto.');
  });
});
