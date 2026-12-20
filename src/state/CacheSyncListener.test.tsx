import { describe, expect, it, vi } from 'vitest';
import { render, waitFor } from '@testing-library/react';

/**
 * The warm pass names each list whose sections it changed (`cache-updated`,
 * scope `sections`). A list a view already read is read again, so what a
 * wait served from the cache does not stay for the session; a list no view
 * read stays unread (review round 1 of #345).
 */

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
vi.mock('../api/client', () => ({
  getCacheRefreshStatus: async () => ({ refreshing: false }),
}));
vi.mock('./calendarStoreContext', () => ({
  useCalendarStore: () => ({
    refreshCalendars: async () => {},
    refreshTaskLists: async () => {},
    refreshContactLists: async () => {},
    sectionsByList: { L1: [] },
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
    for (const list of ['L1', 'L9']) {
      updated({ payload: { scope: 'sections', account_id: 'acc', container_id: list } });
    }
    await waitFor(() => expect(state.loadSections).toHaveBeenCalled());
    expect(state.loadSections.mock.calls).toEqual([['L1']]);
  });
});
