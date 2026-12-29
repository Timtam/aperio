/** What a tap on a notification opens, or a row in the list of reminders (DESIGN §14.3).
 *  The rule is the core's (`cal_core::reminder_tap`). */

import { hostCall } from './hostCall';
import { localTimeZone } from './recurrence';
import type { Tap, TapOpens } from './types';

/** An instant as the occurrences of the calendar spell it. */
const spelled = (at: string | null): string | null => at && new Date(at).toISOString();

export async function tapOpens(tap: Tap): Promise<TapOpens> {
  const opens = await hostCall('tap_opens', { tap, device: localTimeZone() });
  if (opens.kind !== 'event') return opens;
  return {
    ...opens,
    occurrence: spelled(opens.occurrence),
    shown_occurrence: spelled(opens.shown_occurrence),
  };
}
