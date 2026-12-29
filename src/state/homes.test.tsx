import { invoke } from '@tauri-apps/api/core';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import {
  homesOf,
  keepLastUsed,
  lastUsedNow,
  noteUsed,
  readHomeForNew,
  taskActions,
  type TaskActions,
  UNASKED,
} from '@aperio/shared';

import { storedSettings } from '../testing/settings';
import { stored } from '../testing/settingsHost';
import { useHomes } from './useHomes';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

/** Where something new goes, and what a form offers (`cal_core::home` has the rule). */

const LISTED = [
  { id: 'feed', read_only: true },
  { id: 'home', read_only: false },
  { id: 'work', read_only: false },
  { id: 'old', read_only: false },
];
const SHOWN = new Set(['feed', 'home', 'work']);
const ids = (rows: { id: string }[]) => rows.map(({ id }) => id);

beforeEach(() => storedSettings({ showHiddenCalendarTargets: false }));

describe('homesOf', () => {
  it('offers what can be written to and is shown, and the one the item is in', () => {
    const homes = homesOf(LISTED, { shown: SHOWN, hiddenToo: false });
    expect(ids(homes.offered())).toEqual(['home', 'work']);
    expect(ids(homes.offered('old'))).toEqual(['home', 'work', 'old']);
    expect(ids(homes.offered('feed'))).toEqual(['feed', 'home', 'work']);
  });

  it('takes the one asked for before anything is listed', () => {
    const homes = homesOf([], { shown: new Set(), hiddenToo: false });
    expect(homes.forNew('work')).toBe('work');
    expect(homes.forNew()).toBeNull();
  });
});

describe('useHomes', () => {
  it('follows what was used last and what is set', async () => {
    stored.lastUsed = { calendars: 'work' };
    const { result } = renderHook(() => useHomes('calendars', LISTED, SHOWN));
    await waitFor(() => expect(result.current.forNew()).toBe('work'));
    act(() => noteUsed('calendars', 'old'));
    expect(result.current.forNew()).toBe('home');
    await waitFor(() => expect(stored.lastUsed).toEqual({ calendars: 'old' }));
    await act(() => storedSettings({ showHiddenCalendarTargets: true }));
    expect(result.current.forNew()).toBe('old');
  });
});

describe('what was used last', () => {
  it('is known to whatever opens, once the app has asked for it', async () => {
    stored.lastUsed = { calendars: 'work' };
    const stop = keepLastUsed();
    await waitFor(() => expect(lastUsedNow()).toEqual({ calendars: 'work' }));
    const { result } = renderHook(() => useHomes('calendars', LISTED, SHOWN).forNew());
    expect(result.current).toBe('work');
    stop();
  });

  it('is no list a subtask went to: nobody chose that', async () => {
    const made = { step: 'done', said: [], stands: 'whole', task: null, to_create: [] };
    vi.mocked(invoke).mockResolvedValue(made);
    const { create } = taskActions((key) => key, 'de');
    const plain: Parameters<TaskActions['create']>[0]['task'] = {
      title: 'Milch',
      status: 'open',
      priority: 'medium',
      reminders: [],
    };
    await create({ list_id: 'shop', task: { ...plain, parent_id: 'above' } }, UNASKED);
    expect(stored.lastUsed).toEqual({});
    await create({ list_id: 'shop', task: plain }, UNASKED);
    await waitFor(() => expect(stored.lastUsed).toEqual({ tasks: 'shop' }));
  });
});

describe('readHomeForNew', () => {
  it('goes by what this device shows and used last', async () => {
    stored.visibility.calendars = { old: false };
    expect(await readHomeForNew('calendars', LISTED)).toBe('home');
    stored.lastUsed = { calendars: 'work' };
    expect(await readHomeForNew('calendars', LISTED)).toBe('work');
    expect(await readHomeForNew('calendars', LISTED, 'home')).toBe('home');
    expect(await readHomeForNew('calendars', LISTED.slice(0, 1))).toBeNull();
  });
});
