import type { ComponentType, ReactNode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, renderHook, waitFor } from '@testing-library/react';

/**
 * Which task lists the phone shows (`mobile/src/state/taskStore.tsx`): a list
 * the user hid stays hidden, also after a refresh its account did not answer.
 * The phone has no test runner of its own, so its store runs here, through a
 * path the type checker does not follow.
 */
const PHONE_STORE = '../../mobile/src/state/taskStore';
const PHONE_CONTEXT = '../../mobile/src/state/taskStoreContext';

const phone = vi.hoisted(() => ({
  stored: new Map<string, string>(),
  lists: [] as { id: string; account_id: string }[],
  accounts: ['local', 'work'],
}));
const storage = vi.hoisted(() => () => ({
  default: {
    getItem: async (key: string) => phone.stored.get(key) ?? null,
    setItem: async (key: string, value: string) => {
      phone.stored.set(key, value);
    },
  },
}));
vi.mock('@react-native-async-storage/async-storage', storage);
vi.mock('../../mobile/node_modules/@react-native-async-storage/async-storage', storage);
vi.mock('../../mobile/src/api/client', () => ({
  listTaskLists: async () => phone.lists,
  getSections: async () => [],
}));
vi.mock('../../mobile/src/api/accounts', () => ({
  listAccounts: async () => phone.accounts.map((id) => ({ id })),
}));
vi.mock('../../mobile/src/api/colorLabels', () => ({ listColorLabels: async () => [] }));
vi.mock('../../mobile/src/state/cacheObserver', () => ({ useCacheReload: () => {} }));

interface Store {
  selectedTaskListIds: Set<string>;
  toggleTaskList: (id: string) => void;
  refreshTaskLists: () => Promise<void>;
  taskListsLoading: boolean;
}

const HOME = { id: 'home', account_id: 'local' };
const SHOWN = { id: 'shown', account_id: 'work' };
const HIDDEN = { id: 'hidden', account_id: 'work' };

async function started() {
  const { TaskStoreProvider } = (await import(/* @vite-ignore */ PHONE_STORE)) as {
    TaskStoreProvider: ComponentType<{ children: ReactNode }>;
  };
  const { useTaskStore } = (await import(/* @vite-ignore */ PHONE_CONTEXT)) as {
    useTaskStore: () => Store;
  };
  const { result } = renderHook(() => useTaskStore(), { wrapper: TaskStoreProvider });
  await waitFor(() => expect(result.current.taskListsLoading).toBe(false));
  const refresh = async (lists: typeof phone.lists) => {
    phone.lists = lists;
    await act(async () => result.current.refreshTaskLists());
  };
  const selected = () => [...result.current.selectedTaskListIds].sort();
  return { result, refresh, selected };
}

afterEach(() => {
  cleanup();
  phone.stored.clear();
  phone.accounts = ['local', 'work'];
});

describe('the task lists shown on the phone', () => {
  it('keeps a hidden list hidden while its account does not answer', async () => {
    phone.lists = [HOME, SHOWN, HIDDEN];
    const { result, refresh, selected } = await started();
    act(() => result.current.toggleTaskList('hidden'));
    expect(selected()).toEqual(['home', 'shown']);

    await refresh([HOME]);
    await refresh([HOME, SHOWN, HIDDEN]);
    expect(selected()).toEqual(['home', 'shown']);

    // Also where the app was started while the account did not answer.
    cleanup();
    phone.lists = [HOME];
    const again = await started();
    await again.refresh([HOME, SHOWN, HIDDEN]);
    expect(again.selected()).toEqual(['home', 'shown']);
  });

  it('lets go of the lists of an account that was removed', async () => {
    phone.lists = [HOME, SHOWN];
    const { refresh, selected } = await started();
    phone.accounts = ['local'];
    await refresh([HOME]);
    expect(selected()).toEqual(['home']);
  });
});
