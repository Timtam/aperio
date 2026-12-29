import { beforeEach, describe, expect, it } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import { homesOf, noteUsed, readHomeForNew } from '@aperio/shared';

import { storedSettings } from '../testing/settings';
import { stored } from '../testing/settingsHost';
import { useHomes } from './useHomes';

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
