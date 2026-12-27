import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import i18n from '../i18n';

/** The button for the external data names what has not reached its provider yet and when it
 *  goes next, as the phone's does (E4). */

const host = vi.hoisted(() => ({
  changes: [] as unknown[],
  changed: null as null | (() => void),
  status: null as null | ((event: { payload: unknown }) => void),
  asked: 0,
  fails: false,
  announce: vi.fn(),
}));
const IDLE = vi.hoisted(() => ({
  refreshing: false,
  last_refreshed_at: null,
  total_targets: null as number | null,
  fetched_targets: null as number | null,
  outcome: null as unknown,
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string) => {
    if (cmd === 'pending_changes') return { changes: [...host.changes], accounts: [] };
    if (cmd === 'refresh_external_cache') {
      host.asked += 1;
      if (host.fails) throw new Error('no');
      return null;
    }
    return IDLE;
  },
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, tell: (event?: unknown) => void) => {
    if (name === 'pending-changes') host.changed = tell;
    if (name === 'cache-refresh-status') host.status = tell;
    return () => {};
  },
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => host.announce }));

import { CacheRefreshIndicator } from './CacheRefreshIndicator';

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));
const NEVER = 'Externe Daten noch nicht aktualisiert';
const said = () => host.announce.mock.calls.map(([text]) => text as string);

beforeEach(async () => {
  Object.assign(host, { changes: [], asked: 0, fails: false });
  host.announce.mockClear();
  await i18n.changeLanguage('de');
});

describe('the button for the external data', () => {
  it('says what waits, when it goes next, and what needs you', async () => {
    render(<CacheRefreshIndicator />);
    await settle();
    const button = screen.getByRole('button');
    expect(button).toHaveAccessibleName(NEVER);
    expect(button.textContent).toBe('⟳');

    const at = new Date();
    at.setHours(23, 58, 0, 0);
    host.changes = [
      { id: 'a', state: 'waiting', next_at_ms: at.getTime() + 60_000 * 60 * 48 },
      { id: 'b', state: 'waiting', next_at_ms: at.getTime() },
      { id: 'c', state: 'question', next_at_ms: null },
      { id: 'd', state: 'refused', next_at_ms: null },
      { id: 'e', state: 'landed', next_at_ms: null },
    ];
    act(() => host.changed?.());
    await settle();
    const name = button.title;
    expect(button).toHaveAccessibleName(name);
    expect(name).toContain(`${NEVER}. 2 Änderungen stehen aus. `);
    expect(name).toContain('23:58');
    expect(name).toContain('1 Änderung wartet auf deine Entscheidung.');
    expect(name).toContain('1 Änderung ist fehlgeschlagen.');
    // Two need you, for whoever sees the button.
    expect(button.textContent?.trim()).toBe('⟳2');

    host.changes = [];
    act(() => host.changed?.());
    await settle();
    expect(button).toHaveAccessibleName(NEVER);
  });

  it('refreshes on F5 from anywhere, and says that it begins and that it is over', async () => {
    render(
      <>
        <CacheRefreshIndicator />
        <input aria-label="Titel" />
      </>,
    );
    await settle();
    const field = screen.getByRole('textbox');
    field.focus();
    // No page is loaded anew, not by a key held down either.
    expect(fireEvent.keyDown(field, { key: 'F5' })).toBe(false);
    expect(fireEvent.keyDown(field, { key: 'F5', repeat: true })).toBe(false);
    await settle();
    expect(host.asked).toBe(1);
    expect(said()).toEqual(['Externe Daten werden aktualisiert …']);
    expect(field).toHaveFocus();

    // Once more while it runs: how far it is, and no second pass.
    act(() =>
      host.status?.({ payload: { ...IDLE, refreshing: true, total_targets: 7, fetched_targets: 3 } }),
    );
    fireEvent.keyDown(field, { key: 'F5' });
    await settle();
    expect(host.asked).toBe(1);
    expect(said().at(-1)).toBe('Externe Daten: 3 von 7 aktualisiert …');
    act(() => host.status?.({ payload: { ...IDLE, outcome: { failing: [], all_failed: false } } }));
    await settle();
    expect(said().at(-1)).toBe('Externe Daten aktualisiert.');
    expect(said()).toHaveLength(3);
  });

  it('says the end of a pass that ran by itself only where you pressed F5 meanwhile', async () => {
    const runs = (refreshing: boolean) =>
      act(() =>
        host.status?.({
          payload: { ...IDLE, refreshing, outcome: refreshing ? null : { failing: [], all_failed: false } },
        }),
      );
    render(<CacheRefreshIndicator />);
    await settle();
    runs(true);
    runs(false);
    await settle();
    expect(said()).toEqual([]);
    runs(true);
    fireEvent.keyDown(document.body, { key: 'F5' });
    runs(false);
    await settle();
    expect(host.asked).toBe(0);
    expect(said()).toEqual(['Externe Daten werden aktualisiert …', 'Externe Daten aktualisiert.']);
  });

  it('leaves F5 with another key alone, and says where it cannot begin', async () => {
    render(<CacheRefreshIndicator />);
    await settle();
    fireEvent.keyDown(document.body, { key: 'F5', altKey: true });
    await settle();
    expect(host.asked).toBe(0);
    host.fails = true;
    fireEvent.keyDown(document.body, { key: 'F5' });
    await settle();
    expect(said().at(-1)).toBe('Externe Daten konnten nicht aktualisiert werden.');
  });
});
