import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { AnnouncerProvider } from '../../a11y/Announcer';
import '../../i18n';
import { outcome } from '@aperio/shared/testing/accounts';
import { asks, words } from '@aperio/shared/testing/removals';
import { aPage, aPlace, chosen, notChosen } from '@aperio/shared/testing/syncPage';
import { SyncTargetAccountPicker } from './SyncTargetAccountPicker';

/**
 * Choosing another account as the place of the dataset. What is asked before it is, the host
 * decides (`host_core::sync_actions`): the fingerprint of its server, and whether to join a
 * dataset that is already there. Here: that nothing happens without an answer, and where the
 * focus goes.
 */

const h = vi.hoisted(() => ({ answer: (_: string, __: unknown): unknown => null }));
const invokeMock = vi.hoisted(() =>
  vi.fn(async (command: string, taken: unknown) => h.answer(command, taken)),
);
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
const goes = vi.hoisted(() => vi.fn());
vi.mock('../../state/useGoToSettingsTab', () => ({ useGoToSettingsTab: () => goes }));

interface Choice {
  passphrase: string;
  said: { answers: Record<string, string>; go: boolean };
}
/** What the host answers to a choice. */
const choosing = (by: (choice: Choice) => unknown) => {
  h.answer = (command, taken) =>
    command === 'choose_sync_place' ? by(taken as Choice) : null;
};
const JOIN = {
  ...asks('join', 'Mit diesem Datensatz zusammenführen?', { yes: 'Verbinden' }),
  then: { in_steps: false },
};

function show(place = aPlace()) {
  const onChanged = vi.fn(async () => {});
  render(
    <AnnouncerProvider>
      <SyncTargetAccountPicker page={aPage([place])} loadError={null} onChanged={onChanged} />
    </AnnouncerProvider>,
  );
  const use = screen.getByRole('button', { name: 'Über Nextcloud synchronisieren' });
  act(() => use.focus());
  return { use, onChanged };
}

afterEach(() => {
  document.body.innerHTML = '';
  invokeMock.mockClear();
});

describe('SyncTargetAccountPicker', () => {
  it('changes nothing where a question is left, and gives the focus back', async () => {
    choosing(() => JOIN);
    const { use, onChanged } = show();
    fireEvent.click(use);
    const question = await screen.findByRole('dialog');
    fireEvent.click(within(question).getByRole('button', { name: 'Abbrechen' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(use));
    expect(onChanged).not.toHaveBeenCalled();
    expect(use.getAttribute('aria-disabled')).toBe('false');
  });

  it('lands on the status once this device syncs through it', async () => {
    choosing(({ said }) =>
      'join' in said.answers ? chosen('Synchronisiert jetzt.', { joined: true }) : JOIN,
    );
    const { use, onChanged } = show();
    fireEvent.click(use);
    const question = await screen.findByRole('dialog');
    fireEvent.click(within(question).getByRole('button', { name: 'Verbinden' }));
    await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1));
    const status = screen.getByText('Dieses Gerät synchronisiert über kein Konto.');
    await waitFor(() => expect(document.activeElement).toBe(status));
  });

  it('lands on why it cannot, each time', async () => {
    choosing(() => notChosen('Der Host-Schlüssel hat sich geändert.'));
    const { use, onChanged } = show();
    for (const _ of [1, 2]) {
      act(() => use.focus());
      fireEvent.click(use);
      await waitFor(() =>
        expect(document.activeElement?.textContent).toBe('Der Host-Schlüssel hat sich geändert.'),
      );
    }
    expect(onChanged).not.toHaveBeenCalled();
    expect(screen.queryByLabelText(/Passphrase/)).toBeNull();
  });

  it('asks for the passphrase of an encrypted dataset, until one opens it', async () => {
    const sent: string[] = [];
    choosing(({ passphrase }) => {
      sent.push(passphrase);
      if (passphrase === 'richtig') return chosen('Synchronisiert jetzt.');
      const why = passphrase === '' ? 'Verschlüsselt.' : 'Falsche Sync-Passphrase.';
      return notChosen(why, { asks_passphrase: true });
    });
    const { use, onChanged } = show();
    fireEvent.click(use);
    const field = await screen.findByLabelText('Passphrase des Datensatzes auf diesem Ziel');
    const open = screen.getByRole('button', { name: 'Diese Passphrase für Nextcloud verwenden' });
    expect(open.getAttribute('aria-disabled')).toBe('true');
    fireEvent.change(field, { target: { value: 'falsch' } });
    fireEvent.click(open);
    await screen.findByText('Falsche Sync-Passphrase.');
    expect(field.isConnected).toBe(true);
    expect((field as HTMLInputElement).value).toBe('');
    fireEvent.change(field, { target: { value: 'richtig' } });
    fireEvent.click(open);
    await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1));
    expect(sent).toEqual(['', 'falsch', 'richtig']);
    await waitFor(() => expect(field.isConnected).toBe(false));
  });

  it('forgets the fingerprint of a server once asked', async () => {
    h.answer = (command, taken) => {
      if (command !== 'forget_sync_server') return null;
      const { said } = taken as Choice;
      return 'sure' in said.answers
        ? { step: 'done', ...outcome('Fingerprint verworfen.') }
        : { ...asks('sure', 'Verwerfen?', { yes: '!Ja, verwerfen' }), then: { in_steps: false } };
    };
    const { onChanged } = show(aPlace({ fingerprint: words('Gespeicherter Fingerprint: AB') }));
    screen.getByText('Gespeicherter Fingerprint: AB');
    fireEvent.click(screen.getByRole('button', { name: 'Pin verwerfen' }));
    const question = await screen.findByRole('dialog');
    fireEvent.click(within(question).getByRole('button', { name: 'Ja, verwerfen' }));
    await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1));
    expect(invokeMock.mock.calls.at(-1)?.[1]).toMatchObject({ account_id: 'acc-nc' });
  });

  it('lands on the status where this device was let go', async () => {
    const page = (current: string | null) => (
      <AnnouncerProvider>
        <SyncTargetAccountPicker
          page={aPage([aPlace()], { current })}
          loadError={null}
          onChanged={async () => {}}
        />
      </AnnouncerProvider>
    );
    const { rerender } = render(page('acc-nc'));
    rerender(page(null));
    const status = screen.getByText('Dieses Gerät synchronisiert über kein Konto.');
    await waitFor(() => expect(document.activeElement).toBe(status));
  });
});
