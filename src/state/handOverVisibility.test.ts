import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { stored } from '@aperio/shared/testing/settingsHost';
import { handOverVisibility } from './handOverVisibility';

/** What was hidden before the host kept it stays hidden, in both apps. */

const phone = vi.hoisted(() => new Map<string, string>());
const storage = vi.hoisted(() => () => ({
  default: {
    getItem: async (key: string) => phone.get(key) ?? null,
    removeItem: async (key: string) => void phone.delete(key),
  },
}));
vi.mock('@react-native-async-storage/async-storage', storage);
vi.mock('../../mobile/node_modules/@react-native-async-storage/async-storage', storage);
vi.mock('../../mobile/src/api/logs', () => ({ logLine: async () => {} }));

beforeEach(() => {
  vi.spyOn(console, 'error').mockImplementation(() => {});
});
afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
  phone.clear();
});

describe('what was hidden before', () => {
  it('is handed over once on the desktop', async () => {
    const old = {
      calendars: ['work'],
      knownCalendarIds: ['work', 'home'],
      taskLists: ['chores'],
      knownTaskListIds: ['chores'],
      contactLists: ['friends', 'everybody'],
      knownContactListIds: ['friends', 'everybody', 'old'],
    };
    localStorage.setItem('aperio.selection.v1', JSON.stringify(old));
    stored.refusal = { code: 'internal', message: 'the disk is full' };
    await handOverVisibility();
    expect(localStorage.length).toBe(1);

    await handOverVisibility();
    expect(stored.visibility).toEqual({
      calendars: { home: false },
      tasks: {},
      // A directory waits until you show it, and this one was shown.
      contacts: { old: false, friends: true, everybody: true },
    });
    expect(localStorage.length).toBe(0);
  });

  it('is handed over once on the phone', async () => {
    const path = '../../mobile/src/state/handOverVisibility';
    const { handOverVisibility: handOver } = (await import(
      /* @vite-ignore */ path
    )) as typeof import('./handOverVisibility');
    const old = { taskLists: ['chores'], knownTaskListIds: ['chores', 'later'] };
    phone.set('aperio.calendars.hidden.v1', '["home"]');
    phone.set('aperio.contacts.hiddenBooks.v1', '["old"]');
    phone.set('aperio.selection.v1', JSON.stringify(old));
    await handOver();
    expect(stored.visibility).toEqual({
      calendars: { home: false },
      tasks: { later: false },
      contacts: { old: false },
    });
    expect(phone.size).toBe(0);
  });
});
