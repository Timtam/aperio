import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { hostTold } from '@aperio/shared';

import { AnnouncerProvider } from '../a11y/Announcer';
import '../i18n';
import { outcome } from '@aperio/shared/testing/accounts';
import { asks, words } from '@aperio/shared/testing/removals';
import { aLine } from '@aperio/shared/testing/syncPage';
import { SyncProtocolSection } from './SyncProtocolSection';

const h = vi.hoisted(() => ({ lines: [] as unknown, fails: false }));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (command: string, taken: unknown) => {
    if (h.fails) throw { code: 'internal', message: 'locked' };
    if (command === 'sync_log') return h.lines;
    if (command !== 'clear_sync_log') return null;
    const { answers } = (taken as { said: { answers: object } }).said;
    if (!('sure' in answers)) {
      return { ...asks('sure', 'Leeren?', { yes: '!Ja, leeren' }), then: { in_steps: false } };
    }
    return { step: 'done', ...outcome('Sync-Protokoll geleert.') };
  },
}));

const show = () =>
  render(
    <AnnouncerProvider>
      <SyncProtocolSection headingId="proto-h" />
    </AnnouncerProvider>,
  );

beforeEach(() => {
  h.fails = false;
  h.lines = [
    aLine(2, { trigger: words('Manuell') }),
    aLine(1, { success: false, summary: words('Fehlgeschlagen: boom') }),
  ];
});
afterEach(() => {
  document.body.innerHTML = '';
});

describe('SyncProtocolSection', () => {
  it('renders the log as a single-tab-stop listbox of option rows', async () => {
    show();
    const listbox = await screen.findByRole('listbox');
    // ONE tab stop for the whole list.
    expect(listbox).toHaveAttribute('tabindex', '0');
    const options = screen.getAllByRole('option');
    expect(options).toHaveLength(2);
    // Each folds its whole round into its name, so that an arrow key reads it.
    expect(options[0]).toHaveAccessibleName(/, Manuell, 42 ms, 1 gesendet$/);
    expect(options[1]).toHaveAccessibleName(/Fehlgeschlagen: boom/);
  });

  it('moves the active option with the arrow keys, gated on focus', async () => {
    show();
    const listbox = await screen.findByRole('listbox');
    // Before focus, nothing is active — else NVDA reads row 1 the moment the
    // list enters the a11y tree while focus is still on the Settings tab.
    expect(listbox).not.toHaveAttribute('aria-activedescendant');

    fireEvent.focus(listbox);
    const options = screen.getAllByRole('option');
    expect(listbox).toHaveAttribute('aria-activedescendant', options[0].id);

    fireEvent.keyDown(listbox, { key: 'ArrowDown' });
    expect(listbox).toHaveAttribute('aria-activedescendant', options[1].id);
    expect(options[1]).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(listbox, { key: 'Home' });
    expect(listbox).toHaveAttribute('aria-activedescendant', options[0].id);
  });

  it('shows a round as it is added', async () => {
    show();
    await screen.findByRole('listbox');
    h.lines = [aLine(3, { trigger: words('App-Start') }), aLine(2), aLine(1)];
    act(() => hostTold({ kind: 'sync_log' }));
    expect(await screen.findByRole('option', { name: /App-Start/ })).toBeTruthy();
    expect(screen.getAllByRole('option')).toHaveLength(3);
  });

  it('shows the empty hint (no listbox) when there are no rounds', async () => {
    h.lines = [];
    show();
    expect(await screen.findByText('Noch keine Sync-Runden.')).toBeTruthy();
    expect(screen.queryByRole('listbox')).toBeNull();
  });

  it('says why it cannot be read, rather than that it is empty', async () => {
    h.fails = true;
    show();
    await waitFor(() => expect(document.querySelector('.form__error')).not.toBeNull());
    expect(screen.queryByText('Noch keine Sync-Runden.')).toBeNull();
  });

  it('is emptied once asked, and the focus stays in the section', async () => {
    show();
    fireEvent.click(await screen.findByRole('button', { name: 'Verlauf leeren' }));
    const question = await screen.findByRole('dialog');
    fireEvent.click(within(question).getByRole('button', { name: 'Ja, leeren' }));
    const empty = await screen.findByText('Noch keine Sync-Runden.');
    await waitFor(() => expect(document.activeElement).toBe(empty));
  });
});
