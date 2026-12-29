// The reminders of a form (`cal_core::reminder_rows`): what its rows show, and what a change
// makes of them.

import { coreRule } from './core';
import { localTimeZone } from './recurrence';
import type { PlacedReminder, RemindersChange, RemindersOf, RemindersShown } from './types';

export const remindersShown = (
  reminders: readonly PlacedReminder[],
  of: RemindersOf,
): RemindersShown => coreRule('reminders_shown', [...reminders], of, localTimeZone());

export const remindersWith = (
  reminders: readonly PlacedReminder[],
  of: RemindersOf,
  change: RemindersChange,
): PlacedReminder[] =>
  coreRule('reminders_with', [...reminders], of, change, {
    now: new Date().toISOString(),
    device: localTimeZone(),
  });

/** Those of a calendar's own reminders that go into a new event of it. */
export const defaultsAttached = (
  defaults: readonly PlacedReminder[],
  allDay: boolean,
): PlacedReminder[] => coreRule('defaults_attached', [...defaults], allDay);
