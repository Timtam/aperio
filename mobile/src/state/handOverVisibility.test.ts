import { expect, it, vi } from 'vitest';

import { stored } from '@aperio/shared/testing/settingsHost';

import { handOverVisibility } from './handOverVisibility';

const kept = vi.hoisted(() => new Map<string, string>());
vi.mock('@react-native-async-storage/async-storage', () => ({
  default: {
    getItem: async (key: string) => kept.get(key) ?? null,
    removeItem: async (key: string) => void kept.delete(key),
  },
}));
vi.mock('../api/logs', () => ({ logLine: async () => {} }));

it('hands over once what was hidden before the host kept it', async () => {
  const old = { taskLists: ['chores'], knownTaskListIds: ['chores', 'later'] };
  kept.set('aperio.calendars.hidden.v1', '["home"]');
  kept.set('aperio.contacts.hiddenBooks.v1', '["old"]');
  kept.set('aperio.selection.v1', JSON.stringify(old));
  await handOverVisibility();
  expect(stored.visibility).toEqual({
    calendars: { home: false },
    tasks: { later: false },
    contacts: { old: false },
  });
  expect(kept.size).toBe(0);
});
