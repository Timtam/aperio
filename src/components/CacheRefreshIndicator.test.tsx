import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { hostTold, type CacheRefreshStatus } from '@aperio/shared';

import i18n from '../i18n';
import { listOf } from '@aperio/shared/testing/pendingChanges';
import { keyed, words } from '@aperio/shared/testing/removals';

/** The button for the external data names what has not reached its provider yet and when it
 *  goes next, as the phone's does (E4). */

const host = vi.hoisted(() => ({
  pending: null as unknown,
  asked: 0,
  fails: false,
  end: null as unknown,
  announce: vi.fn(),
}));
const IDLE = vi.hoisted(() => ({
  refreshing: false,
  last_refreshed_at: null,
  total_targets: null as number | null,
  fetched_targets: null as number | null,
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string) => {
    if (cmd === 'pending_changes') return host.pending;
    if (cmd === 'refresh_end') return host.end;
    if (cmd === 'refresh_external_cache') {
      host.asked += 1;
      if (host.fails) throw new Error('no');
      return null;
    }
    return IDLE;
  },
}));
vi.mock('../a11y/announcerContext', () => ({ useAnnouncer: () => host.announce }));

import { CacheRefreshIndicator } from './CacheRefreshIndicator';

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)));
const NEVER = 'Externe Daten noch nicht aktualisiert';
const NOTHING = { ...listOf(), status: [] };
const refresh = (status: Partial<CacheRefreshStatus>) =>
  hostTold({ kind: 'cache_refresh', of: { ...IDLE, ...status } });
const DONE = { ended: keyed('cacheRefresh.done'), warning: [] };
const WARNING = keyed('refreshErrors.announceAuth');
const said = () => host.announce.mock.calls.map(([text]) => text as string);

beforeEach(async () => {
  Object.assign(host, { pending: NOTHING, asked: 0, fails: false, end: DONE });
  host.announce.mockClear();
  await i18n.changeLanguage('de');
});

describe('the button for the external data', () => {
  it('says what waits, and shows how many of it need you', async () => {
    render(<CacheRefreshIndicator />);
    await settle();
    const button = screen.getByRole('button');
    expect(button).toHaveAccessibleName(NEVER);
    expect(button.textContent).toBe('⟳');

    const status = '2 Änderungen stehen aus, die nächste geht um 23:58 Uhr.';
    host.pending = { ...listOf(), status: words(status), needs_you: 2 };
    act(() => hostTold({ kind: 'pending_changes' }));
    await settle();
    expect(button.title).toBe(`${NEVER}. ${status}`);
    expect(button).toHaveAccessibleName(button.title);
    // For whoever sees the button.
    expect(button.textContent?.trim()).toBe('⟳2');

    host.pending = NOTHING;
    act(() => hostTold({ kind: 'pending_changes' }));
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
      refresh({ refreshing: true, total_targets: 7, fetched_targets: 3 }),
    );
    fireEvent.keyDown(field, { key: 'F5' });
    await settle();
    expect(host.asked).toBe(1);
    expect(said().at(-1)).toBe('Externe Daten: 3 von 7 aktualisiert …');
    act(() => refresh({}));
    await settle();
    expect(said().at(-1)).toBe('Externe Daten aktualisiert.');
    expect(said()).toHaveLength(3);
  });

  it('says the end of a pass that ran by itself only where you pressed F5 meanwhile', async () => {
    const runs = (refreshing: boolean) => act(() => refresh({ refreshing }));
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

  /** The live region keeps only the last of two sentences written in one moment. */
  it('says a warning about an account in one breath with the end of your pass', async () => {
    const warning =
      'Achtung: Die Aktualisierung mindestens eines Kontos schlägt fehl, vermutlich ein ' +
      'Anmeldeproblem. Details unter Einstellungen, Konten.';
    render(<CacheRefreshIndicator />);
    await settle();
    act(() => hostTold({ kind: 'refresh_failures', of: WARNING }));
    await settle();
    expect(said()).toEqual([warning]);
    act(() => hostTold({ kind: 'refresh_failures', of: [] }));
    fireEvent.keyDown(document.body, { key: 'F5' });
    await settle();
    host.end = { ended: keyed('cacheRefresh.failed'), warning: WARNING };
    act(() => refresh({}));
    await settle();
    expect(said().slice(2)).toEqual([
      `Externe Daten konnten nicht aktualisiert werden. ${warning}`,
    ]);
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
