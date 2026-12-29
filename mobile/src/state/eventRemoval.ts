import { askAndRemoveEvent, type Removal, type RemovalReach } from '@aperio/shared';

import type { CalendarEvent } from '../api/calendar';
import { scheduleBackgroundPush } from '../api/syncTriggers';
import { beginQuestions } from './askQuestion';
import { notifyCalendarChanged } from './calendarMutations';

/** Delete `event` with every question the core has about it. `reach` is how much of the
 *  series an editor was opened for, `tellsGuests` what the entry of a menu said of its
 *  guests. `null` where it was called off, or another one is being asked about. */
export async function askAndDeleteEvent(
  event: CalendarEvent,
  t: (key: string, vars?: Record<string, unknown>) => string,
  language: string,
  { reach, tellsGuests }: { reach?: RemovalReach; tellsGuests?: boolean } = {},
): Promise<Removal> {
  const asker = beginQuestions(t, language);
  if (asker === null) return null;
  const removal = await askAndRemoveEvent(event, {
    asker,
    t,
    language,
    reach,
    tellsGuests,
  });
  // One that failed may have landed in part.
  if (removal != null) {
    scheduleBackgroundPush();
    notifyCalendarChanged();
  }
  return removal;
}
