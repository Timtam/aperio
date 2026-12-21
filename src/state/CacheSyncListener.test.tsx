import { describe, expect, it, vi } from 'vitest';
import { render, waitFor } from '@testing-library/react';

/**
 * The warm pass names each list whose sections it changed (`cache-updated`,
 * scope `sections`). A list a view already read, or tried to and was told
 * of a wait, is read again, so what a wait served from the cache, or the
 * wait itself, does not stay for the session; a list no view asked for
 * stays unread (review rounds 1 and 2 of #345). A list whose read met a busy
 * provider is read again at the end of every pass, which names no list it
 * found unchanged; one that failed otherwise is not (rounds 3 and 4).
 */

const BUSY = vi.hoisted(() => new Error('busy'));

const state = vi.hoisted(() => ({
  listeners: {} as Record<string, (event: { payload: unknown }) => void>,
  loadSections: vi.fn(async () => []),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    state.listeners[name] = handler;
    return () => {};
  },
}));
vi.mock('@aperio/shared', async (original) => ({
  ...(await original<object>()),
  isProviderBusy: (err: unknown) => err === BUSY,
}));
vi.mock('../api/client', () => ({
  getCacheRefreshStatus: async () => ({ refreshing: false }),
}));
vi.mock('./calendarStoreContext', () => ({
  useCalendarStore: () => ({
    refreshCalendars: async () => {},
    refreshTaskLists: async () => {},
    refreshContactLists: async () => {},
    sectionsByList: { L1: [] },
    sectionsReadFailure: { L2: BUSY, L3: new Error('offline') },
    loadSections: state.loadSections,
  }),
}));
vi.mock('./dialogStateContext', () => ({
  useDialogState: () => ({ invalidateData: () => {} }),
}));

import { CacheSyncListener } from './CacheSyncListener';

describe('CacheSyncListener and sections', () => {
  it('reads again the sections a view read, when the warm pass changed them', async () => {
    render(<CacheSyncListener />);
    await waitFor(() => expect(state.listeners['cache-updated']).toBeDefined());
    const updated = state.listeners['cache-updated']!;
    for (const list of ['L1', 'L2', 'L9']) {
      updated({ payload: { scope: 'sections', account_id: 'acc', container_id: list } });
    }
    await waitFor(() => expect(state.loadSections).toHaveBeenCalledTimes(2));
    expect(state.loadSections.mock.calls).toEqual([['L1'], ['L2']]);
  });

  it('reads again a list whose read met a busy provider at the end of every pass', async () => {
    state.loadSections.mockClear();
    render(<CacheSyncListener />);
    await waitFor(() => expect(state.listeners['cache-refresh-status']).toBeDefined());
    const status = state.listeners['cache-refresh-status']!;
    status({ payload: { refreshing: true } });
    expect(state.loadSections).not.toHaveBeenCalled();
    status({ payload: { refreshing: false } });
    expect(state.loadSections.mock.calls).toEqual([['L2']]);
  });
});
