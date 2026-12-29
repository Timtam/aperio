import { describe, expect, it, vi } from 'vitest';
import { render, waitFor } from '@testing-library/react';

import { hostTold } from '@aperio/shared';

/**
 * The warm pass names each list whose sections it changed (`cache_updated`,
 * scope `sections`). A list a view already read, or tried to and was told
 * of a wait, is read again, so what a wait served from the cache, or the
 * wait itself, does not stay for the session; a list no view asked for
 * stays unread (review rounds 1 and 2 of #345). A list whose read met a busy
 * provider is read again at the end of every pass, which names no list it
 * found unchanged; one that failed otherwise is not (rounds 3 and 4).
 */

const BUSY = vi.hoisted(() => new Error('busy'));

const state = vi.hoisted(() => ({
  loadSections: vi.fn(async () => []),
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
    for (const list of ['L1', 'L2', 'L9']) {
      hostTold({
        kind: 'cache_updated',
        of: { scope: 'sections', account_id: 'acc', container_id: list },
      });
    }
    await waitFor(() => expect(state.loadSections).toHaveBeenCalledTimes(2));
    expect(state.loadSections.mock.calls).toEqual([['L1'], ['L2']]);
  });

  it('reads again a list whose read met a busy provider at the end of every pass', async () => {
    state.loadSections.mockClear();
    render(<CacheSyncListener />);
    const pass = (refreshing: boolean) =>
      hostTold({
        kind: 'cache_refresh',
        of: {
          refreshing,
          last_refreshed_at: null,
          total_targets: null,
          fetched_targets: null,
          outcome: null,
        },
      });
    pass(true);
    expect(state.loadSections).not.toHaveBeenCalled();
    pass(false);
    expect(state.loadSections.mock.calls).toEqual([['L2']]);
  });
});
