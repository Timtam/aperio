import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { AnnouncerProvider } from '../../a11y/Announcer';
import '../../i18n';
import { accountForm, field } from '@aperio/shared/testing/accounts';
import { asks, refused } from '@aperio/shared/testing/removals';
import { chosen, notChosen } from '@aperio/shared/testing/syncPage';
import { SyncTargetSchemaForm } from './SyncTargetSchemaForm';

/**
 * The first-launch wizard's sync step. What is asked before this device joins a dataset that
 * is already there, the host decides (`host_core::sync_actions`). Here: what is sent, that
 * nothing happens without an answer, and where the focus goes.
 */

const h = vi.hoisted(() => ({ form: null as unknown, choice: (_: unknown): unknown => null }));
const invokeMock = vi.hoisted(() =>
  vi.fn(async (command: string, taken: unknown) => {
    switch (command) {
      case 'list_adapter_kinds':
        return [
          { kind: 'webdav', name: 'WebDAV', offered: true, implicit: false, can_sync: true },
          { kind: 'google', name: 'Google', offered: true, implicit: false, can_sync: false },
        ];
      case 'account_form':
        return h.form;
      case 'choose_sync_place':
        return h.choice(taken);
      default:
        return null;
    }
  }),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

const answered = (taken: unknown) =>
  (taken as { said: { answers: Record<string, string> } }).said.answers;
const JOIN = {
  ...asks('join', 'Diesem Datensatz beitreten?', { yes: 'Beitreten' }),
  then: { in_steps: false },
};
const PASSPHRASE = 'Passphrase des Datensatzes';

async function show() {
  h.form = accountForm({ fields: [field('url', 'Adresse', { kind: 'url' })] });
  const onConnected = vi.fn();
  render(
    <AnnouncerProvider>
      <SyncTargetSchemaForm onConnected={onConnected} />
    </AnnouncerProvider>,
  );
  // The adapter's form is in: a press before it does nothing.
  const url = await screen.findByLabelText('Adresse');
  const connect = screen.getByRole('button', { name: 'Dieses Ziel verbinden' });
  return { connect, onConnected, url };
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
});

describe('SyncTargetSchemaForm', () => {
  it('offers only what can hold a dataset', async () => {
    await show();
    const kinds = screen.getAllByRole('option').map((it) => it.textContent);
    expect(kinds).toEqual(['WebDAV']);
  });

  it('joins nothing where the question is left', async () => {
    h.choice = () => JOIN;
    const { connect, onConnected } = await show();
    fireEvent.click(connect);
    const question = await screen.findByRole('dialog');
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(onConnected).not.toHaveBeenCalled();
    expect(screen.getByRole('button', { name: 'Dieses Ziel verbinden' })).toBe(connect);
  });

  it('sends the form and joins once the answer is yes', async () => {
    h.choice = (taken) =>
      'join' in answered(taken) ? chosen('Beigetreten.', { joined: true }) : JOIN;
    const { connect, onConnected, url } = await show();
    fireEvent.change(url, { target: { value: 'https://nc.example' } });
    fireEvent.change(screen.getByLabelText(/^Gerätename/), { target: { value: 'Laptop' } });
    fireEvent.click(connect);
    const question = await screen.findByRole('dialog');
    fireEvent.click(within(question).getByRole('button', { name: 'Beitreten' }));
    await waitFor(() =>
      expect(onConnected).toHaveBeenCalledWith(expect.objectContaining({ joined: true })),
    );
    const sent = invokeMock.mock.calls.filter(([command]) => command === 'choose_sync_place');
    const place = {
      at: 'new',
      adapter_kind: 'webdav',
      values: { url: 'https://nc.example' },
      device_name: 'Laptop',
    };
    expect(sent.at(-1)?.[1]).toMatchObject({ place, passphrase: '', lang: 'de' });
  });

  it('lands on what the form lacks', async () => {
    h.choice = () => refused('Bitte fülle „Adresse“ aus.');
    const { connect, onConnected } = await show();
    fireEvent.click(connect);
    const why = await screen.findByText('Bitte fülle „Adresse“ aus.');
    await waitFor(() => expect(document.activeElement).toBe(why));
    expect(onConnected).not.toHaveBeenCalled();
  });

  it('lands on the passphrase where that is missing, which says so', async () => {
    h.choice = () => notChosen('Dieser Datensatz ist verschlüsselt.', { asks_passphrase: true });
    const { connect } = await show();
    fireEvent.click(connect);
    const why = await screen.findByText('Dieser Datensatz ist verschlüsselt.');
    const passphrase = screen.getByLabelText(new RegExp(`^${PASSPHRASE}`));
    await waitFor(() => expect(document.activeElement).toBe(passphrase));
    expect(passphrase.getAttribute('aria-describedby')).toBe(why.id);
    expect(passphrase.getAttribute('aria-invalid')).toBe('true');
  });
});
