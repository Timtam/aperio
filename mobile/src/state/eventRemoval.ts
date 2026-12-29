import { askAndRemoveEvent, type Removal, type RemovalReach } from '@aperio/shared';

import type { CalendarEvent } from '../api/calendar';
import { scheduleBackgroundPush } from '../api/syncTriggers';
import { askQuestions } from './askQuestion';
import { notifyCalendarChanged } from './calendarMutations';

/** Delete `event` with every question the core has about it. `reach` is how much of the
 *  series an editor was opened for. `null` where it was called off. */
export async function askAndDeleteEvent(
  event: CalendarEvent,
  t: (key: string, vars?: Record<string, unknown>) => string,
  language: string,
  reach?: RemovalReach,
): Promise<Removal> {
  const removal = await askAndRemoveEvent(event, {
    ask: askQuestions(t, language),
    t,
    language,
    reach,
  });
  // One that failed may have landed in part.
  if (removal != null) {
    scheduleBackgroundPush();
    notifyCalendarChanged();
  }
  return removal;
}
