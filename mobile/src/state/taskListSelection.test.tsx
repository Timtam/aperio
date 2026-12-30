import type { ComponentType, ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';

import { stored } from '@aperio/shared/testing/settingsHost';

/**
 * Which task lists the phone shows (`taskStore.tsx`): one you hid
 * stays hidden, also after a refresh its account did not answer.
 */

const phone = vi.hoisted(() => ({ lists: [] as { id: string; account_id: string }[] }));
vi.mock('../api/client', () => ({
  listTaskLists: async () => phone.lists,
}));
vi.mock('../api/colorLabels', () => ({ listColorLabels: async () => [] }));
vi.mock('./cacheObserver', () => ({ useCacheReload: () => {} }));
vi.mock('./handOverVisibility', () => ({ handOverVisibility: async () => {} }));
vi.mock('../a11y/said', () => ({ sayAfterFocusMoveEverywhere: () => {} }));

const HOME = { id: 'home', account_id: 'local' };
const SHOWN = { id: 'shown', account_id: 'work' };
const HIDDEN = { id: 'hidden', account_id: 'work' };

describe('the task lists shown on the phone', () => {
  it('leave out a hidden one while its account does not answer, and after', async () => {
    const { TaskStoreProvider } = await import('./taskStore');
    const { useTaskStore } = await import('./taskStoreContext');
    stored.visibility.tasks = { hidden: false };
    phone.lists = [HOME];
    const { result } = renderHook(() => useTaskStore(), { wrapper: TaskStoreProvider });
    await waitFor(() => expect(result.current.taskListsLoading).toBe(false));
    const refresh = async (lists: typeof phone.lists) => {
      phone.lists = lists;
      await act(async () => result.current.refreshTaskLists());
    };
    const selected = () => [...result.current.selectedTaskListIds];
    expect(selected()).toEqual(['home']);
    await refresh([HOME, SHOWN, HIDDEN]);
    expect(selected()).toEqual(['home', 'shown']);
    await refresh([HOME]);
    await refresh([HOME, SHOWN, HIDDEN]);
    expect(selected()).toEqual(['home', 'shown']);
  });
});
