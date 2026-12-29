import type { ComponentType, ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';

import { stored } from '../testing/settingsHost';

/**
 * Which task lists the phone shows (`mobile/src/state/taskStore.tsx`): one you hid stays
 * hidden, also after a refresh its account did not answer. The phone has no test runner of
 * its own, so its store runs here, through a path the type checker does not follow.
 */
const PHONE_STORE = '../../mobile/src/state/taskStore';
const PHONE_CONTEXT = '../../mobile/src/state/taskStoreContext';

const phone = vi.hoisted(() => ({ lists: [] as { id: string; account_id: string }[] }));
vi.mock('../../mobile/src/api/client', () => ({
  listTaskLists: async () => phone.lists,
  getSections: async () => [],
}));
vi.mock('../../mobile/src/api/colorLabels', () => ({ listColorLabels: async () => [] }));
vi.mock('../../mobile/src/state/cacheObserver', () => ({ useCacheReload: () => {} }));
vi.mock('../../mobile/src/state/handOverVisibility', () => ({ handOverVisibility: async () => {} }));
vi.mock('../../mobile/src/a11y/said', () => ({ sayAfterFocusMoveEverywhere: () => {} }));
vi.mock('../../mobile/src/reminders/scheduler', () => ({ refreshRemindersSoon: () => {} }));

interface Store {
  selectedTaskListIds: ReadonlySet<string>;
  refreshTaskLists: () => Promise<void>;
  taskListsLoading: boolean;
}

const HOME = { id: 'home', account_id: 'local' };
const SHOWN = { id: 'shown', account_id: 'work' };
const HIDDEN = { id: 'hidden', account_id: 'work' };

describe('the task lists shown on the phone', () => {
  it('leave out a hidden one while its account does not answer, and after', async () => {
    const { TaskStoreProvider } = (await import(/* @vite-ignore */ PHONE_STORE)) as {
      TaskStoreProvider: ComponentType<{ children: ReactNode }>;
    };
    const { useTaskStore } = (await import(/* @vite-ignore */ PHONE_CONTEXT)) as {
      useTaskStore: () => Store;
    };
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
