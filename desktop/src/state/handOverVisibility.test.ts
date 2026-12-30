import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { stored } from '@aperio/shared/testing/settingsHost';
import { handOverVisibility } from './handOverVisibility';

/** What was hidden before the host kept it stays hidden. */

beforeEach(() => {
  vi.spyOn(console, 'error').mockImplementation(() => {});
});
afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

describe('what was hidden before', () => {
  it('is handed over once', async () => {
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
});
